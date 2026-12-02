use crate::db::Database;
use crate::models::{KernelStatus, SseMessage};
use anyhow::{anyhow, Result};
use futures_util::StreamExt;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};
use tracing::info;

#[derive(Default)]
struct DownloadState {
    downloading: bool,
    percent: f64,
    message: String,
}

#[derive(Clone)]
pub struct KernelManager {
    app_root: PathBuf,
    data_dir: PathBuf,
    db: Arc<Database>,
    sse_tx: broadcast::Sender<SseMessage>,
    dl_state: Arc<Mutex<DownloadState>>,
}

impl KernelManager {
    pub fn new(
        app_root: PathBuf,
        data_dir: PathBuf,
        db: Arc<Database>,
        sse_tx: broadcast::Sender<SseMessage>,
    ) -> Self {
        Self {
            app_root,
            data_dir,
            db,
            sse_tx,
            dl_state: Arc::new(Mutex::new(DownloadState::default())),
        }
    }

    pub fn find_chrome_executable(&self) -> Option<PathBuf> {
        // 1. User-configured path in settings
        if let Some(custom) = self.db.get_setting("kernel_path") {
            let p = PathBuf::from(custom.trim());
            if p.is_file() {
                return Some(p);
            }
        }

        // 2. Search <app_root>/runtime/chrome-bin and <data_dir>/Chrome-bin recursively for chrome.exe
        let candidates = [
            self.app_root.join("runtime").join("chrome-bin"),
            self.data_dir.join("Chrome-bin"),
        ];
        for base in candidates {
            if let Some(found) = find_file_recursive(&base, "chrome.exe", 4) {
                return Some(found);
            }
        }
        None
    }

    pub async fn status(&self) -> KernelStatus {
        let exe = self.find_chrome_executable();
        let dl = self.dl_state.lock().await;
        let version = exe
            .as_ref()
            .and_then(|p| {
                p.to_string_lossy()
                    .split(['\\', '/'])
                    .find(|seg| seg.starts_with("150") || seg.starts_with("14") || seg.starts_with("13"))
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| "148".into());

        KernelStatus {
            ready: exe.is_some(),
            version,
            executable_path: exe
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            downloading: dl.downloading,
            download_percent: dl.percent,
            download_message: dl.message.clone(),
        }
    }

    pub fn set_kernel_path(&self, path: &str) -> Result<String> {
        let p = PathBuf::from(path.trim());
        if !p.is_file() {
            return Err(anyhow!("内核可执行文件不存在: {}", path));
        }
        let s = p.to_string_lossy().into_owned();
        self.db.set_setting("kernel_path", &s)?;
        Ok(s)
    }

    pub async fn start_download_latest(&self) -> Result<()> {
        {
            let mut dl = self.dl_state.lock().await;
            if dl.downloading {
                return Err(anyhow!("内核正在下载中"));
            }
            dl.downloading = true;
            dl.percent = 0.0;
            dl.message = "正在获取最新 fingerprint-chromium 版本...".into();
        }

        let this = self.clone();
        tokio::spawn(async move {
            let res = this.download_inner().await;
            let mut dl = this.dl_state.lock().await;
            dl.downloading = false;
            match res {
                Ok(exe_path) => {
                    dl.percent = 100.0;
                    dl.message = format!("内核就绪: {}", exe_path.to_string_lossy());
                    let _ = this.sse_tx.send(SseMessage {
                        event: "kernel-download-progress".into(),
                        data: json!({
                            "percent": 100.0,
                            "done": true,
                            "executablePath": exe_path.to_string_lossy(),
                            "message": "内核下载并解压完成"
                        }),
                    });
                }
                Err(e) => {
                    dl.message = format!("下载失败: {}", e);
                    let _ = this.sse_tx.send(SseMessage {
                        event: "kernel-download-progress".into(),
                        data: json!({
                            "percent": 0.0,
                            "done": false,
                            "error": e.to_string(),
                            "message": format!("下载失败: {}", e)
                        }),
                    });
                }
            }
        });

        Ok(())
    }

    async fn download_inner(&self) -> Result<PathBuf> {
        let client = reqwest::Client::builder()
            .user_agent("BitBrowser-Lite/7.2.0")
            .build()?;

        let rel: serde_json::Value = client
            .get("https://api.github.com/repos/adryfish/fingerprint-chromium/releases/tags/148.0.7778.215")
            .send()
            .await?
            .json()
            .await?;

        let tag = rel["tag_name"].as_str().unwrap_or("148").to_string();
        let asset = rel["assets"]
            .as_array()
            .and_then(|arr| {
                arr.iter().find(|a| {
                    let name = a["name"].as_str().unwrap_or("");
                    name.contains("windows_x64") && name.ends_with(".zip")
                })
            })
            .ok_or_else(|| anyhow!("未找到 Windows x64 ZIP 发布包"))?;

        let url = asset["browser_download_url"]
            .as_str()
            .ok_or_else(|| anyhow!("下载地址为空"))?;
        let total = asset["size"].as_u64().unwrap_or(0);

        let target_dir = self.app_root.join("runtime").join("chrome-bin").join(&tag);
        std::fs::create_dir_all(&target_dir)?;
        let zip_path = target_dir.join("kernel.zip");

        info!("Downloading fingerprint-chromium {} from {}", tag, url);
        let resp = client.get(url).send().await?;
        let mut stream = resp.bytes_stream();
        let mut file = tokio::fs::File::create(&zip_path).await?;
        let mut downloaded: u64 = 0;
        let mut last_emit = std::time::Instant::now();

        while let Some(chunk) = stream.next().await {
            let bytes = chunk?;
            tokio::io::AsyncWriteExt::write_all(&mut file, &bytes).await?;
            downloaded += bytes.len() as u64;
            if last_emit.elapsed().as_millis() >= 300 {
                let pct = if total > 0 {
                    (downloaded as f64 / total as f64 * 90.0).min(90.0)
                } else {
                    0.0
                };
                {
                    let mut dl = self.dl_state.lock().await;
                    dl.percent = pct;
                    dl.message = format!(
                        "正在下载内核 {} ({:.1}MB / {:.1}MB)",
                        tag,
                        downloaded as f64 / 1_048_576.0,
                        total as f64 / 1_048_576.0
                    );
                }
                let _ = self.sse_tx.send(SseMessage {
                    event: "kernel-download-progress".into(),
                    data: json!({
                        "percent": pct,
                        "downloaded": downloaded,
                        "total": total,
                        "message": "正在下载内核..."
                    }),
                });
                last_emit = std::time::Instant::now();
            }
        }
        drop(file);

        {
            let mut dl = self.dl_state.lock().await;
            dl.percent = 92.0;
            dl.message = "正在解压 Chromium 指纹内核...".into();
        }
        let _ = self.sse_tx.send(SseMessage {
            event: "kernel-download-progress".into(),
            data: json!({ "percent": 92.0, "message": "正在解压 Chromium 指纹内核..." }),
        });

        let zp = zip_path.clone();
        let td = target_dir.clone();
        tokio::task::spawn_blocking(move || extract_zip(&zp, &td)).await??;
        let _ = std::fs::remove_file(&zip_path);

        let exe = find_file_recursive(&target_dir, "chrome.exe", 4)
            .ok_or_else(|| anyhow!("解压完成但未找到 chrome.exe"))?;
        self.db
            .set_setting("kernel_path", &exe.to_string_lossy())?;
        Ok(exe)
    }
}

fn extract_zip(zip_path: &Path, dest: &Path) -> Result<()> {
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let out_path = match entry.enclosed_name() {
            Some(p) => dest.join(p),
            None => continue,
        };
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut outfile = std::fs::File::create(&out_path)?;
            std::io::copy(&mut entry, &mut outfile)?;
        }
    }
    Ok(())
}

fn find_file_recursive(dir: &Path, filename: &str, max_depth: usize) -> Option<PathBuf> {
    if !dir.exists() || max_depth == 0 {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                if name.eq_ignore_ascii_case(filename) {
                    return Some(p);
                }
            }
        } else if p.is_dir() {
            if let Some(found) = find_file_recursive(&p, filename, max_depth - 1) {
                return Some(found);
            }
        }
    }
    None
}
