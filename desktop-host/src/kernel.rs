use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
pub struct UnixArchive {
    pub url: String,
    pub bytes: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub major: String,
    pub version: String,
    pub size_mb: u32,
    pub url: String,
    #[serde(default)]
    pub sha256: HashMap<String, String>,
    #[serde(default)]
    pub unix_archives: HashMap<String, UnixArchive>,
}

pub fn catalog() -> Result<Vec<Entry>, serde_json::Error> {
    serde_json::from_str(include_str!("../../config/kernel-catalog.json"))
}

#[cfg(windows)]
fn registered_install_dirs() -> Vec<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr};
    use windows_sys::{core::w, Win32::System::Registry::*};

    // The full and online Electron installers share this NSIS app ID.
    // Keep the current user's installation first when both hives have kernels.
    let mut buffer = vec![0u16; 32768];
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .filter_map(|hive| {
            let mut bytes = (buffer.len() * 2) as u32;
            // RegGetValueW takes the buffer size in bytes, including the terminator.
            let error = unsafe {
                RegGetValueW(
                    hive,
                    w!(r"Software\ef40c122-5c45-5293-800e-929878d981cf"),
                    w!("InstallLocation"),
                    RRF_SUBKEY_WOW6464KEY | RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
                    ptr::null_mut(),
                    buffer.as_mut_ptr().cast(),
                    &mut bytes,
                )
            };
            if error != 0 || bytes % 2 != 0 {
                return None;
            }
            let value = &buffer[..bytes as usize / 2];
            let path = OsString::from_wide(value.strip_suffix(&[0])?);
            Some(PathBuf::from(path))
        })
        .collect()
}

pub fn legacy_kernel_roots() -> Vec<PathBuf> {
    let installs = match std::env::var_os("FINGERBOX_LEGACY_INSTALL_DIR") {
        Some(dir) => vec![PathBuf::from(dir)],
        #[cfg(target_os = "linux")]
        None => vec![PathBuf::from("/opt/智纹浏览器")],
        #[cfg(target_os = "macos")]
        None => {
            let mut apps = Vec::new();
            if let Some(home) = std::env::var_os("HOME") {
                apps.push(PathBuf::from(home).join("Applications/智纹浏览器.app"));
            }
            apps.push(PathBuf::from("/Applications/智纹浏览器.app"));
            apps
        }
        #[cfg(windows)]
        None => registered_install_dirs(),
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        None => Vec::new(),
    };
    let resources = if cfg!(target_os = "macos") {
        "Contents/Resources"
    } else {
        "resources"
    };
    installs
        .into_iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(resources).join("runtime").join("chrome-bin"))
        .collect()
}

pub(super) fn offline_archive(directory: &Path, major: &str) -> Option<PathBuf> {
    if !cfg!(unix) || !(2..=3).contains(&major.len()) || !major.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let path = directory.join(format!("{major}.archive"));
    match path.symlink_metadata() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        _ => Some(path),
    }
}

pub fn lock_version(root: &Path, major: &str) -> std::io::Result<fs::File> {
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(format!(".install-{major}.lock")))?;
    lock.try_lock()
        .map_err(|e| std::io::Error::other(format!("此内核正在使用或无法锁定：{e}")))?;
    Ok(lock)
}

pub fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    metadata.is_file()
}

pub fn executable(dir: &Path, depth: usize) -> Option<PathBuf> {
    find_executable(dir, depth, is_executable)
}

pub(super) fn compatible_executable(dir: &Path, depth: usize) -> Option<PathBuf> {
    find_executable(dir, depth, |path| {
        if !is_executable(path) {
            return false;
        }
        #[cfg(target_os = "macos")]
        return fs::File::open(path)
            .and_then(check_macos_architecture)
            .is_ok();
        #[cfg(not(target_os = "macos"))]
        true
    })
}

fn find_executable(dir: &Path, depth: usize, accepts: fn(&Path) -> bool) -> Option<PathBuf> {
    let candidates: &[&str] = if cfg!(windows) {
        &["chrome.exe"]
    } else if cfg!(target_os = "macos") {
        &[
            "Chromium.app/Contents/MacOS/Chromium",
            "Google Chrome.app/Contents/MacOS/Google Chrome",
            "Contents/MacOS/Chromium",
            "Contents/MacOS/Google Chrome",
            "Chromium",
            "chrome",
        ]
    } else {
        &["chrome", "chromium", "chromium-browser"]
    };
    for name in candidates {
        let path = dir.join(name);
        if accepts(&path) {
            return Some(path);
        }
    }
    if depth == 0 {
        return None;
    }
    let mut children: Vec<_> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    children.sort();
    children
        .into_iter()
        .find_map(|path| find_executable(&path, depth - 1, accepts))
}

#[cfg(target_os = "macos")]
fn check_macos_architecture(mut file: fs::File) -> std::io::Result<()> {
    use std::io::{self, Read};

    // CPU_TYPE_X86_64 and CPU_TYPE_ARM64 from the Mach-O header.
    let native = match std::env::consts::ARCH {
        "x86_64" => 0x01000007,
        "aarch64" => 0x0100000c,
        _ => return Err(io::Error::other("当前 macOS 架构不支持内核检查")),
    };
    let invalid = || io::Error::other("内核程序架构与本机 macOS 不匹配");
    let mut header = [0; 8];
    file.read_exact(&mut header)?;
    let number = |bytes: &[u8]| u32::from_be_bytes(bytes.try_into().expect("four bytes"));
    let (stride, read_number): (usize, fn([u8; 4]) -> u32) = match number(&header[..4]) {
        // MH_MAGIC_64, read as the opposite byte order.
        0xcffaedfe if u32::from_le_bytes(header[4..8].try_into().unwrap()) == native => {
            return Ok(())
        }
        0xcafebabe => (20, u32::from_be_bytes),
        0xcafebabf => (32, u32::from_be_bytes),
        0xbebafeca => (20, u32::from_le_bytes),
        0xbfbafeca => (32, u32::from_le_bytes),
        _ => return Err(invalid()),
    };
    let count = read_number(header[4..8].try_into().unwrap());
    if count == 0 || count > 32 {
        return Err(invalid());
    }
    let mut slice = [0; 32];
    for _ in 0..count {
        file.read_exact(&mut slice[..stride])?;
        if read_number(slice[..4].try_into().unwrap()) == native {
            return Ok(());
        }
    }
    Err(invalid())
}

#[derive(Default, Clone)]
pub struct Progress {
    pub failed: bool,
    pub downloading: bool,
    pub percent: u8,
    pub message: String,
}

pub struct InstalledKernel {
    pub source: &'static str,
    pub directory: PathBuf,
    pub(crate) path: PathBuf,
    version: String,
}

fn full_version(path: &Path) -> Option<String> {
    path.iter()
        .rev()
        .filter_map(|name| name.to_str())
        .find_map(|name| {
            name.split(|c: char| !c.is_ascii_digit() && c != '.')
                .find(|token| {
                    let mut parts = token.split('.');
                    let major = parts.next().unwrap_or("");
                    (2..=3).contains(&major.len())
                        && parts.clone().count() == 3
                        && parts.all(|p| !p.is_empty())
                })
                .map(str::to_owned)
        })
}

pub fn inventory(
    catalog: &[Entry],
    user_root: &Path,
    bundled_roots: &[PathBuf],
) -> BTreeMap<String, InstalledKernel> {
    let mut installed = BTreeMap::new();
    let roots = std::iter::once((user_root, "downloaded"))
        .chain(bundled_roots.iter().map(|p| (p.as_path(), "bundled")));
    for (root, source) in roots {
        let mut dirs: Vec<_> = fs::read_dir(root).into_iter().flatten().flatten().collect();
        dirs.sort_by_key(|dir| dir.file_name());
        for dir in dirs {
            let name = dir.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !dir.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let Some(path) = compatible_executable(&dir.path(), 4) else {
                continue;
            };
            let detected = path.strip_prefix(root).ok().and_then(full_version);
            let prefix = name
                .split(|c: char| !c.is_ascii_digit())
                .next()
                .unwrap_or("");
            let major = if (2..=3).contains(&prefix.len()) {
                prefix
            } else if let Some((m, _)) = detected.as_deref().and_then(|v| v.split_once('.')) {
                m
            } else {
                continue;
            };
            let major = major.to_owned();
            let version = detected.unwrap_or_else(|| {
                catalog
                    .iter()
                    .find(|e| e.major == major)
                    .map_or_else(|| major.clone(), |e| e.version.clone())
            });
            installed.entry(major).or_insert(InstalledKernel {
                source,
                directory: dir.path(),
                path,
                version,
            });
        }
    }
    installed
}

pub(super) enum LaunchKernel {
    Installed(PathBuf, u32, Option<String>),
    Download(String),
}

pub(super) fn select_for_profile(
    host: &crate::Host,
    requested: &str,
    minimum: u32,
    preferred: Option<&Path>,
) -> std::io::Result<LaunchKernel> {
    let requested = requested
        .trim()
        .split('.')
        .next()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(148);
    let target = requested.max(minimum);
    let inventory = inventory(&host.catalog, &host.root, &host.bundled);
    let installed = |path: &Path, major: u32, _version: Option<String>| -> std::io::Result<LaunchKernel> {
        #[cfg(windows)]
        let (major, version) = {
            let v = crate::custom_kernel::product_version(path)?;
            let actual = v[0];
            if major != actual {
                return Err(std::io::Error::other(format!(
                    "内核目录标记为 Chrome {major}，文件实际版本为 {actual}，请修复内核"
                )));
            }
            (actual, Some(format!("{}.{}.{}.{}", v[0], v[1], v[2], v[3])))
        };
        #[cfg(not(windows))]
        let version = _version;
        fingerbox_host::profile_version::require_compatible(minimum, major)?;
        Ok(LaunchKernel::Installed(path.to_owned(), major, version))
    };
    let target_key = target.to_string();
    let entry = host.catalog.iter().find(|entry| entry.major == target_key);
    let available = entry.is_some_and(|entry| crate::download::archive_for_platform(entry).is_some());
    let bundled_archive = available && offline_archive(&host.offline_kernels, &target_key).is_some();
    if let Some(exact) = inventory.get(&target_key) {
        if exact.source == "bundled" && bundled_archive {
            return Ok(LaunchKernel::Download(target_key));
        }
        return installed(&exact.path, target, Some(exact.version.clone()));
    }
    let mut preferred_error = None;
    if let Some(path) = preferred.filter(|p| !p.as_os_str().is_empty()) {
        if let Some((major, entry)) = inventory.iter().find(|(_, entry)| entry.path == path) {
            return installed(
                &entry.path,
                major.parse().map_err(std::io::Error::other)?,
                Some(entry.version.clone()),
            );
        }
        match crate::custom_kernel::selected(&host.data_dir, Some(path)).and_then(
            |(path, version)| {
                fingerbox_host::profile_version::require_compatible(minimum, version[0])?;
                let ver_str = format!("{}.{}.{}.{}", version[0], version[1], version[2], version[3]);
                Ok(LaunchKernel::Installed(path, version[0], Some(ver_str)))
            },
        ) {
            Ok(kernel) => return Ok(kernel),
            Err(error) => preferred_error = Some(error),
        }
    }
    if available {
        return Ok(LaunchKernel::Download(target_key));
    }
    // For versions outside the distribution catalog the original client prefers
    // 148, then the newest installed version, subject to the profile's minimum.
    if entry.is_none() {
        let fallback = inventory
            .iter()
            .filter_map(|(major, entry)| {
                let major: u32 = major.parse().ok()?;
                (major >= minimum).then_some((major, entry))
            })
            .max_by_key(|(major, _)| (*major == 148, *major));
        if let Some((major, entry)) = fallback {
            return installed(&entry.path, major, Some(entry.version.clone()));
        }
    }
    Err(preferred_error.unwrap_or_else(|| {
        std::io::Error::other(format!(
            "请在内核设置中安装 Chrome {target} 或选择兼容的本机内核"
        ))
    }))
}

pub fn status(
    catalog: &[Entry],
    data_dir: &Path,
    user_root: &Path,
    bundled_roots: &[PathBuf],
    offline_dir: Option<&Path>,
    preferred: Option<&Path>,
    progress: &BTreeMap<String, Progress>,
) -> Value {
    let installed = inventory(catalog, user_root, bundled_roots);
    let mut majors: Vec<_> = catalog
        .iter()
        .map(|e| e.major.as_str())
        .chain(installed.keys().map(String::as_str))
        .collect();
    majors.sort_unstable_by_key(|m| std::cmp::Reverse(m.parse::<u32>().unwrap_or(0)));
    majors.dedup();
    let mut kernels = Vec::new();
    let mut versions = Vec::new();
    for major in majors {
        let entry = catalog.iter().find(|e| e.major == major);
        let local = installed.get(major);
        if local.is_some() {
            versions.push(major);
        }
        let dl = progress.get(major).cloned().unwrap_or_default();
        kernels.push(json!({
            "major": major,
            "version": local.map(|k|k.version.as_str()).or_else(||entry.map(|e|e.version.as_str())).unwrap_or(major),
            "sizeMb": entry.map_or(0, |entry| crate::download::archive_for_platform(entry)
                .map_or(u64::from(entry.size_mb), |archive| archive.bytes.div_ceil(1024 * 1024))),
            "downloadable": entry.is_some_and(|entry| crate::download::archive_for_platform(entry).is_some()),
            "offlineAvailable": offline_dir.is_some_and(|dir| offline_archive(dir, major).is_some())
                && entry.is_some_and(|entry| crate::download::archive_for_platform(entry).is_some()),
            "installed": local.is_some(),
            "executablePath": local.map(|k|k.path.to_string_lossy()).unwrap_or_default(),
            "source": local.map_or("",|k|k.source),
            "downloading": dl.downloading,
            "downloadFailed": dl.failed,
            "downloadPercent": dl.percent,
            "downloadMessage": dl.message
        }));
    }
    let fallback = installed
        .get("148")
        .or_else(|| versions.first().and_then(|m| installed.get(*m)));
    let custom = preferred
        .filter(|path| !installed.values().any(|k| k.path == *path))
        .and_then(|path| crate::custom_kernel::selected(data_dir, Some(path)).ok());
    let preferred =
        preferred.filter(|p| installed.values().any(|k| k.path == *p) || custom.is_some());
    let selected = preferred
        .filter(|p| is_executable(p))
        .or_else(|| fallback.map(|k| k.path.as_path()));
    let version = match (selected, custom) {
        (Some(selected), Some((path, [a, b, c, d]))) if selected == path.as_path() => {
            format!("{a}.{b}.{c}.{d}")
        }
        (Some(selected), _) => installed
            .values()
            .find(|kernel| kernel.path == selected)
            .map(|kernel| kernel.version.clone())
            .unwrap_or_default(),
        (None, _) => String::new(),
    };
    let active = progress.iter().find(|(_, p)| p.downloading);
    let last = active.or_else(|| progress.iter().next_back());
    json!({"ready":selected.is_some(),"version":version,"executablePath":selected.map(|p|p.to_string_lossy()).unwrap_or_default(),
        "downloading":active.is_some(),"downloadingMajor":active.map_or("",|(m,_)|m),"downloadPercent":last.map_or(0,|(_,p)|p.percent),
        "downloadMessage":last.map_or("",|(_,p)|p.message.as_str()),"installedCount":versions.len(),"installedVersions":versions,"kernels":kernels})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_versioned_folders_and_custom_patch_versions_are_reused() -> std::io::Result<()> {
        let temp = tempfile::tempdir()?;
        let user = temp.path().join("user");
        let bundled = temp.path().join("distribution");
        for dir in [
            user.join("ungoogled-chromium_148.0.7778.219_win64"),
            bundled.join("148"),
            user.join(".install-150-partial"),
            user.join("unrelated"),
        ] {
            fs::create_dir_all(&dir)?;
            let exe = dir.join(if cfg!(windows) {
                "chrome.exe"
            } else {
                "chrome"
            });
            #[cfg(target_os = "macos")]
            fs::copy(std::env::current_exe()?, &exe)?;
            #[cfg(not(target_os = "macos"))]
            fs::write(&exe, b"fixture")?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(exe, fs::Permissions::from_mode(0o755))?;
            }
        }
        let catalog = catalog()?;
        let report = status(
            &catalog,
            temp.path(),
            &user,
            &[bundled],
            None,
            None,
            &BTreeMap::new(),
        );
        assert_eq!(report["installedVersions"], json!(["148"]));
        assert_eq!(report["version"], "148.0.7778.219");
        let selected = report["kernels"]
            .as_array()
            .unwrap()
            .iter()
            .find(|k| k["major"] == "148")
            .unwrap();
        assert_eq!(selected["source"], "downloaded");
        assert_eq!(selected["version"], "148.0.7778.219");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn incomplete_copy_is_not_a_ready_kernel() -> std::io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir()?;
        let dir = root.path().join("148");
        fs::create_dir(&dir)?;
        let file = dir.join("chrome");
        fs::write(&file, b"fixture")?;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644))?;
        let report = status(
            &catalog()?,
            root.path(),
            root.path(),
            &[],
            None,
            Some(&file),
            &BTreeMap::new(),
        );
        assert_eq!(report["ready"], false);
        assert_eq!(report["installedCount"], 0);
        Ok(())
    }
}
