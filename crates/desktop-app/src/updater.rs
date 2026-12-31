//! Pure-Rust Ed25519 signed auto-updater (ported from Go `desktop/updater*.go`).
//! Eliminates temporary Bash/PowerShell scripts completely by running a detached
//! copy of the current Rust binary with `--apply-staged-update`.

use crate::models::AppUpdateStatus;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
const MAX_ARTIFACT_BYTES: u64 = 512 * 1024 * 1024;
const DEFAULT_CHANNEL: &str = "stable";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateConfig {
    #[serde(default, alias = "updateManifestUrl")]
    manifest_url: String,
    #[serde(default, alias = "updatePublicKey")]
    public_key: String,
    #[serde(default, alias = "updateChannel")]
    channel: String,
}

#[derive(Debug, Deserialize)]
struct SignedEnvelope {
    payload: String,
    signature: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateManifest {
    version: String,
    channel: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    artifacts: Vec<UpdateArtifact>,
}

#[derive(Debug, Clone, Deserialize)]
struct UpdateArtifact {
    platform: String,
    arch: String,
    kind: String,
    file: String,
    url: String,
    bytes: u64,
    sha256: String,
}

pub struct AppUpdater {
    inner: Mutex<UpdaterInner>,
    config: UpdateConfig,
    current_ver: String,
    platform: String,
    arch: String,
    data_dir: PathBuf,
    exe_path: PathBuf,
}

struct UpdaterInner {
    status: AppUpdateStatus,
    manifest: Option<UpdateManifest>,
    artifact: Option<UpdateArtifact>,
    staged_path: Option<PathBuf>,
    downloading: bool,
}

impl AppUpdater {
    pub fn new(current_version: &str, resources_dir: &Path, data_dir: &Path) -> Arc<Self> {
        let cfg = resolve_update_config(resources_dir);
        let platform = match env::consts::OS {
            "windows" => "windows",
            "macos" => "darwin",
            _ => "linux",
        }
        .to_owned();
        let arch = match env::consts::ARCH {
            "x86_64" => "amd64",
            "aarch64" => "arm64",
            other => other,
        }
        .to_owned();
        let configured = !cfg.manifest_url.is_empty() && !cfg.public_key.is_empty();
        let mut status = AppUpdateStatus {
            state: if configured { "idle" } else { "unconfigured" }.into(),
            current_version: current_version.to_owned(),
            channel: cfg.channel.clone(),
            platform: platform.clone(),
            arch: arch.clone(),
            message: if configured {
                String::new()
            } else {
                "当前版本尚未配置签名更新源".into()
            },
            configured,
            ..Default::default()
        };

        let err_file = data_dir.join("updates").join("last-install-error.txt");
        if let Ok(raw) = fs::read_to_string(&err_file) {
            let _ = fs::remove_file(&err_file);
            let msg = raw.trim();
            if !msg.is_empty() {
                status.state = "error".into();
                status.message = format!("上次更新安装未完成，已保留当前版本：{msg}");
            }
        }

        let exe_path = env::current_exe().unwrap_or_default();
        Arc::new(Self {
            inner: Mutex::new(UpdaterInner {
                status,
                manifest: None,
                artifact: None,
                staged_path: None,
                downloading: false,
            }),
            config: cfg,
            current_ver: current_version.to_owned(),
            platform,
            arch,
            data_dir: data_dir.to_path_buf(),
            exe_path,
        })
    }

    pub fn status(&self, running_browsers: usize) -> AppUpdateStatus {
        let mut st = self.inner.lock().unwrap().status.clone();
        st.running_browsers = running_browsers;
        st
    }

    pub fn defer_install(&self, running_browsers: usize) -> AppUpdateStatus {
        let mut guard = self.inner.lock().unwrap();
        if guard.staged_path.is_some() {
            guard.status.state = "deferred".into();
            guard.status.message = format!(
                "已推迟安装 v{}，可随时重新启动更新",
                guard.status.available_version
            );
        }
        let mut st = guard.status.clone();
        st.running_browsers = running_browsers;
        st
    }

    pub fn check(&self, running_browsers: usize) -> Result<AppUpdateStatus, String> {
        {
            let mut guard = self.inner.lock().unwrap();
            if !guard.status.configured {
                return Err("当前尚未配置签名更新源".into());
            }
            if guard.downloading {
                let mut st = guard.status.clone();
                st.running_browsers = running_browsers;
                return Ok(st);
            }
            guard.status.state = "checking".into();
            guard.status.message = "正在检查签名更新清单...".into();
        }

        let res = self.do_check();
        match res {
            Ok((manifest, artifact)) => {
                let mut guard = self.inner.lock().unwrap();
                match artifact {
                    None => {
                        guard.manifest = Some(manifest.clone());
                        guard.artifact = None;
                        guard.status.state = "up_to_date".into();
                        guard.status.available_version = manifest.version;
                        guard.status.release_notes = manifest.notes;
                        guard.status.published_at = manifest.published_at;
                        guard.status.message = format!("当前已是最新版本 v{}", self.current_ver);
                    }
                    Some(art) => {
                        let stage_path = self
                            .data_dir
                            .join("updates")
                            .join(&manifest.version)
                            .join(&art.file);
                        let ready = verify_file_sha256(&stage_path, art.bytes, &art.sha256).is_ok();
                        guard.manifest = Some(manifest.clone());
                        guard.artifact = Some(art.clone());
                        guard.status.available_version = manifest.version.clone();
                        guard.status.release_notes = manifest.notes;
                        guard.status.published_at = manifest.published_at;
                        guard.status.total_bytes = art.bytes;
                        if ready {
                            guard.staged_path = Some(stage_path);
                            guard.status.state = "ready".into();
                            guard.status.download_bytes = art.bytes;
                            guard.status.download_percent = 100;
                            guard.status.message =
                                format!("v{} 已下载并校验通过，可立即重启更新", manifest.version);
                        } else {
                            guard.staged_path = None;
                            guard.status.state = "available".into();
                            guard.status.download_bytes = 0;
                            guard.status.download_percent = 0;
                            guard.status.message = format!("发现新版本 v{}", manifest.version);
                        }
                    }
                }
                let mut st = guard.status.clone();
                st.running_browsers = running_browsers;
                Ok(st)
            }
            Err(err) => {
                let mut guard = self.inner.lock().unwrap();
                guard.status.state = "error".into();
                guard.status.message = err.clone();
                Err(err)
            }
        }
    }

    fn do_check(&self) -> Result<(UpdateManifest, Option<UpdateArtifact>), String> {
        let vk = parse_pub_key(&self.config.public_key)?;
        validate_url(&self.config.manifest_url)?;
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| e.to_string())?;
        let resp = client
            .get(&self.config.manifest_url)
            .send()
            .map_err(|e| format!("无法连接更新源：{e}"))?;
        if !resp.status().is_success() {
            return Err(format!("更新源返回异常 HTTP {}", resp.status().as_u16()));
        }
        let raw = resp.bytes().map_err(|e| e.to_string())?;
        if raw.len() > MAX_MANIFEST_BYTES {
            return Err("更新清单体积超过限制".into());
        }
        let env: SignedEnvelope =
            serde_json::from_slice(&raw).map_err(|_| "更新清单格式无效".to_owned())?;
        let payload = B64
            .decode(&env.payload)
            .map_err(|_| "更新清单载荷编码无效".to_owned())?;
        let sig_raw = B64
            .decode(&env.signature)
            .map_err(|_| "更新清单签名格式无效".to_owned())?;
        let sig_arr: [u8; 64] = sig_raw
            .try_into()
            .map_err(|_| "更新清单签名长度无效".to_owned())?;
        vk.verify(&payload, &Signature::from_bytes(&sig_arr))
            .map_err(|_| "更新清单 Ed25519 签名校验失败，已拒绝".to_owned())?;
        let manifest: UpdateManifest =
            serde_json::from_slice(&payload).map_err(|_| "更新清单内容解析失败".to_owned())?;
        if manifest.channel.trim() != self.config.channel.trim() {
            return Err(format!(
                "更新渠道不匹配（期望 {}，清单为 {}）",
                self.config.channel, manifest.channel
            ));
        }
        if compare_semver(&manifest.version, &self.current_ver)? <= 0 {
            return Ok((manifest, None));
        }
        let art = manifest
            .artifacts
            .iter()
            .find(|a| a.platform == self.platform && a.arch == self.arch)
            .cloned()
            .ok_or_else(|| format!("缺少适配当前系统架构的安装包 ({}/{})", self.platform, self.arch))?;
        if art.bytes == 0 || art.bytes > MAX_ARTIFACT_BYTES || art.sha256.len() != 64 {
            return Err("更新包元数据校验失败".into());
        }
        validate_url(&art.url)?;
        Ok((manifest, Some(art)))
    }

    pub fn download(&self, running_browsers: usize) -> Result<AppUpdateStatus, String> {
        let (ver, art) = {
            let mut guard = self.inner.lock().unwrap();
            if guard.downloading {
                let mut st = guard.status.clone();
                st.running_browsers = running_browsers;
                return Ok(st);
            }
            let Some(m) = guard.manifest.clone() else {
                return Err("请先检查更新".into());
            };
            let Some(a) = guard.artifact.clone() else {
                return Err("当前没有可下载的更新包".into());
            };
            guard.downloading = true;
            guard.status.state = "downloading".into();
            guard.status.download_bytes = 0;
            guard.status.total_bytes = a.bytes;
            guard.status.download_percent = 0;
            guard.status.message = format!("正在下载 v{}...", m.version);
            (m.version, a)
        };

        let stage_dir = self.data_dir.join("updates").join(&ver);
        let target_path = stage_dir.join(&art.file);
        let part_path = stage_dir.join(format!("{}.part", art.file));

        let dl_result: Result<PathBuf, String> = (|| {
            fs::create_dir_all(&stage_dir).map_err(|e| format!("无法创建更新目录：{e}"))?;
            if verify_file_sha256(&target_path, art.bytes, &art.sha256).is_ok() {
                return Ok(target_path.clone());
            }
            let client = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(600))
                .build()
                .map_err(|e| e.to_string())?;
            let mut resp = client
                .get(&art.url)
                .send()
                .map_err(|e| format!("下载更新包失败：{e}"))?;
            if !resp.status().is_success() {
                return Err(format!("下载返回异常 HTTP {}", resp.status().as_u16()));
            }
            let mut out = File::create(&part_path).map_err(|e| e.to_string())?;
            let mut hasher = Sha256::new();
            let mut buf = [0u8; 64 * 1024];
            let mut written = 0u64;
            loop {
                let n = resp.read(&mut buf).map_err(|e| format!("下载中断：{e}"))?;
                if n == 0 {
                    break;
                }
                written += n as u64;
                if written > art.bytes {
                    let _ = fs::remove_file(&part_path);
                    return Err("更新包大小超出清单声明，已中止".into());
                }
                out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                hasher.update(&buf[..n]);
                let pct = ((written * 100) / art.bytes).min(99) as u32;
                let mut guard = self.inner.lock().unwrap();
                guard.status.download_bytes = written;
                guard.status.download_percent = pct;
                guard.status.message = format!("正在下载 v{ver} · {pct}%");
            }
            out.sync_all().map_err(|e| e.to_string())?;
            drop(out);
            if written != art.bytes {
                let _ = fs::remove_file(&part_path);
                return Err("更新包大小不匹配".into());
            }
            let digest = hex::encode(hasher.finalize());
            if !digest.eq_ignore_ascii_case(&art.sha256) {
                let _ = fs::remove_file(&part_path);
                return Err("更新包 SHA-256 校验失败，已保留当前版本".into());
            }
            fs::rename(&part_path, &target_path).map_err(|e| e.to_string())?;
            Ok(target_path)
        })();

        let mut guard = self.inner.lock().unwrap();
        guard.downloading = false;
        match dl_result {
            Ok(path) => {
                guard.staged_path = Some(path);
                guard.status.state = "ready".into();
                guard.status.download_bytes = art.bytes;
                guard.status.download_percent = 100;
                guard.status.message = format!("v{ver} 已校验通过，可立即重启并更新");
                let mut st = guard.status.clone();
                st.running_browsers = running_browsers;
                Ok(st)
            }
            Err(err) => {
                guard.status.state = "error".into();
                guard.status.message = err.clone();
                Err(err)
            }
        }
    }

    pub fn apply(&self, running_browsers: usize, force: bool) -> Result<AppUpdateStatus, String> {
        let (ver, art, staged) = {
            let guard = self.inner.lock().unwrap();
            let Some(m) = guard.manifest.clone() else {
                return Err("请先下载更新包".into());
            };
            let Some(a) = guard.artifact.clone() else {
                return Err("请先下载更新包".into());
            };
            let Some(p) = guard.staged_path.clone() else {
                return Err("请先下载并校验更新包".into());
            };
            (m.version, a, p)
        };
        if running_browsers > 0 && !force {
            return Err(format!(
                "当前有 {running_browsers} 个浏览器窗口正在运行，请确认后再更新"
            ));
        }
        verify_file_sha256(&staged, art.bytes, &art.sha256)?;

        // Copy current pure-Rust binary to a temp helper and spawn it detached.
        let helper_path = env::temp_dir().join(format!(
            "fingerbox-updater-{}{}",
            std::process::id(),
            if cfg!(windows) { ".exe" } else { "" }
        ));
        fs::copy(&self.exe_path, &helper_path)
            .map_err(|e| format!("无法准备更新助手：{e}"))?;
        let install_dir = self
            .exe_path
            .parent()
            .ok_or_else(|| "无法定位安装目录".to_owned())?;
        let err_log = self.data_dir.join("updates").join("last-install-error.txt");

        Command::new(&helper_path)
            .arg("--apply-staged-update")
            .arg(std::process::id().to_string())
            .arg(&staged)
            .arg(&art.kind)
            .arg(install_dir)
            .arg(&self.exe_path)
            .arg(&err_log)
            .spawn()
            .map_err(|e| format!("启动纯 Rust 更新助手失败：{e}"))?;

        let mut guard = self.inner.lock().unwrap();
        guard.status.state = "installing".into();
        guard.status.message = format!("正在退出并安装 v{ver}，稍后自动重启...");
        let mut st = guard.status.clone();
        st.running_browsers = running_browsers;
        Ok(st)
    }
}

/// Runs when invoked as `fingerbox --apply-staged-update <pid> <staged> <kind> <install_dir> <exe> <err_log>`
pub fn run_cli_if_requested() -> bool {
    let args: Vec<String> = env::args().collect();
    if args.get(1).map(String::as_str) == Some("--version") {
        println!("{}", crate::shell::APP_VERSION);
        return true;
    }
    if args.get(1).map(String::as_str) != Some("--apply-staged-update") {
        return false;
    }
    if args.len() < 8 {
        return true;
    }
    let parent_pid: u32 = args[2].parse().unwrap_or(0);
    let staged = PathBuf::from(&args[3]);
    let kind = &args[4];
    let install_dir = PathBuf::from(&args[5]);
    let exe_path = PathBuf::from(&args[6]);
    let err_log = PathBuf::from(&args[7]);

    // Wait up to 20s for parent process to exit
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline && process_alive(parent_pid) {
        thread::sleep(Duration::from_millis(200));
    }

    let res: io::Result<()> = match kind.as_str() {
        "tar.gz" => apply_tar_gz(&staged, &install_dir),
        _ => Err(io::Error::other(format!("暂不支持就地安装的更新包类型：{kind}"))),
    };
    if let Err(err) = res {
        let _ = fs::write(&err_log, err.to_string());
    } else if env::var("FINGERBOX_UPDATE_NO_RELAUNCH").as_deref() != Ok("1") {
        let _ = Command::new(&exe_path).spawn();
    }
    true
}

fn apply_tar_gz(archive: &Path, install_dir: &Path) -> io::Result<()> {
    let f = File::open(archive)?;
    let gz = flate2::read::GzDecoder::new(f);
    let mut tar = tar::Archive::new(gz);
    let tmp = install_dir
        .parent()
        .unwrap_or(install_dir)
        .join(format!(".fingerbox-stage-{}", std::process::id()));
    fs::create_dir_all(&tmp)?;
    tar.unpack(&tmp)?;
    // Copy extracted entries over install_dir
    let entries: Vec<_> = fs::read_dir(&tmp)?.filter_map(|e| e.ok()).collect();
    let src_root = if entries.len() == 1 && entries[0].path().is_dir() {
        entries[0].path()
    } else {
        tmp.clone()
    };
    copy_dir_recursive(&src_root, install_dir)?;
    let _ = fs::remove_dir_all(&tmp);
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

fn resolve_update_config(resources_dir: &Path) -> UpdateConfig {
    let mut cfg = UpdateConfig {
        channel: DEFAULT_CHANNEL.into(),
        ..Default::default()
    };
    if let Ok(raw) = fs::read_to_string(resources_dir.join("production.json")) {
        if let Ok(parsed) = serde_json::from_str::<UpdateConfig>(&raw) {
            if !parsed.manifest_url.trim().is_empty() {
                cfg.manifest_url = parsed.manifest_url.trim().to_owned();
            }
            if !parsed.public_key.trim().is_empty() {
                cfg.public_key = parsed.public_key.trim().to_owned();
            }
            if !parsed.channel.trim().is_empty() {
                cfg.channel = parsed.channel.trim().to_owned();
            }
        }
    }
    if let Ok(v) = env::var("FINGERBOX_UPDATE_MANIFEST_URL") {
        if !v.trim().is_empty() {
            cfg.manifest_url = v.trim().to_owned();
        }
    }
    if let Ok(v) = env::var("FINGERBOX_UPDATE_PUBLIC_KEY") {
        if !v.trim().is_empty() {
            cfg.public_key = v.trim().to_owned();
        }
    }
    if let Ok(v) = env::var("FINGERBOX_UPDATE_CHANNEL") {
        if !v.trim().is_empty() {
            cfg.channel = v.trim().to_owned();
        }
    }
    cfg
}

fn parse_pub_key(encoded: &str) -> Result<VerifyingKey, String> {
    let trimmed = encoded.trim();
    if trimmed.len() == 64 {
        if let Ok(raw) = hex::decode(trimmed) {
            if let Ok(arr) = <[u8; 32]>::try_from(raw) {
                return VerifyingKey::from_bytes(&arr).map_err(|_| "验签公钥无效".into());
            }
        }
    }
    if let Ok(raw) = B64.decode(trimmed) {
        if let Ok(arr) = <[u8; 32]>::try_from(raw) {
            return VerifyingKey::from_bytes(&arr).map_err(|_| "验签公钥无效".into());
        }
    }
    Err("发行验签公钥格式无效".into())
}

fn validate_url(raw: &str) -> Result<(), String> {
    let u = url::Url::parse(raw.trim()).map_err(|_| "更新地址无效".to_owned())?;
    if u.scheme() == "https" {
        return Ok(());
    }
    if u.scheme() == "http"
        && matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "::1"))
    {
        return Ok(());
    }
    Err("正式更新源必须使用 HTTPS".into())
}

fn parse_semver(v: &str) -> Result<[u32; 3], String> {
    let clean = v
        .trim()
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()
        .unwrap_or("");
    let parts: Vec<&str> = clean.split('.').collect();
    if parts.len() != 3 {
        return Err(format!("版本号 {v:?} 格式无效"));
    }
    Ok([
        parts[0].parse().map_err(|_| format!("版本号 {v:?} 无效"))?,
        parts[1].parse().map_err(|_| format!("版本号 {v:?} 无效"))?,
        parts[2].parse().map_err(|_| format!("版本号 {v:?} 无效"))?,
    ])
}

fn compare_semver(a: &str, b: &str) -> Result<i32, String> {
    let va = parse_semver(a)?;
    let vb = parse_semver(b)?;
    Ok(match va.cmp(&vb) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    })
}

fn verify_file_sha256(path: &Path, expected_bytes: u64, expected_hex: &str) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() != expected_bytes {
        return Err("更新包文件大小不匹配".into());
    }
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    if hex::encode(h.finalize()).eq_ignore_ascii_case(expected_hex) {
        Ok(())
    } else {
        Err("更新包 SHA-256 摘要不匹配".into())
    }
}
