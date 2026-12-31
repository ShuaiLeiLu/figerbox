use crate::{
    cdp_client, kernel,
    native_launch::{Host as ProxyHost, NativeProxy, ProxyCredentials, Scheme, WindowFlag},
    window_options::WindowOptions,
};
use serde_json::{json, Value};
use std::{
    env, fs, io,
    num::NonZeroU16,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone)]
pub(super) struct KernelInfo {
    pub(super) path: PathBuf,
    pub(super) version_text: String,
    pub(super) major: u32,
    pub(super) full_version: Option<String>,
    pub(super) is_fingerprint_chromium: bool,
    pub(super) kind: String,
}

pub(super) fn discover_kernel(explicit: Option<&Path>) -> io::Result<PathBuf> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
        return Err(io::Error::other(format!(
            "指定的内核文件不存在: {}",
            p.display()
        )));
    }
    if let Ok(env_path) = env::var("FINGERBOX_VERIFY_KERNEL") {
        let p = PathBuf::from(env_path.trim());
        if p.is_file() {
            return Ok(p);
        }
    }

    // 1. Check FingerBox installed kernels
    let mut search_roots = Vec::new();
    if let Some(data_dir) = env::var_os("FINGERBOX_DATA_DIR") {
        search_roots.push(PathBuf::from(data_dir).join("chrome-bin"));
    }
    if let Some(home) = env::var_os("HOME") {
        let h = PathBuf::from(home);
        search_roots.push(h.join(".local/share/fingerbox/chrome-bin"));
        search_roots.push(h.join(".config/fingerbox/chrome-bin"));
        search_roots.push(h.join("Library/Application Support/FingerBox/chrome-bin"));
    }
    #[cfg(windows)]
    if let Some(appdata) = env::var_os("APPDATA") {
        search_roots.push(PathBuf::from(appdata).join("FingerBox/chrome-bin"));
    }
    search_roots.extend(kernel::legacy_kernel_roots());

    if let Ok(catalog) = kernel::catalog() {
        for root in &search_roots {
            for entry in &catalog {
                for sub in [entry.version.as_str(), entry.major.as_str()] {
                    let candidate_dir = root.join(sub);
                    if let Some(exe) = kernel::executable(&candidate_dir, 4) {
                        return Ok(exe);
                    }
                }
            }
            if let Some(exe) = kernel::executable(root, 4) {
                return Ok(exe);
            }
        }
    }

    // 2. Fallback to system Chromium / Chrome binaries
    let candidates: &[&str] = if cfg!(target_os = "macos") {
        &[
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        ]
    } else if cfg!(windows) {
        &[
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        ]
    } else {
        &[
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/usr/bin/google-chrome",
            "/usr/bin/google-chrome-stable",
            "/opt/google/chrome/chrome",
        ]
    };
    for c in candidates {
        let p = Path::new(c);
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
    }

    Err(io::Error::other(
        "未检测到可用浏览器内核，请通过 --kernel <path> 指定 fingerprint-chromium 或 Chromium 可执行文件",
    ))
}

pub(super) fn inspect_kernel(path: &Path) -> KernelInfo {
    let version_text = Command::new(path)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".into());

    let mut full_version = None;
    let mut major = 148u32;
    for tok in version_text.split_whitespace() {
        let parts: Vec<&str> = tok.split('.').collect();
        if parts.len() == 4
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        {
            full_version = Some(tok.to_owned());
            if let Ok(m) = parts[0].parse::<u32>() {
                major = m;
            }
            break;
        }
    }

    let lower_path = path.display().to_string().to_ascii_lowercase();
    let lower_ver = version_text.to_ascii_lowercase();
    let mut is_fp = lower_path.contains("fingerprint")
        || lower_path.contains("ungoogled")
        || lower_path.contains("chrome-bin");

    // Stream-scan binary in 64 KiB chunks instead of loading ~200 MB into memory.
    if !is_fp
        && !lower_ver.contains("google chrome")
        && binary_contains_needle(path, b"--fingerprint-platform")
    {
        is_fp = true;
    }

    let kind = if is_fp {
        "fingerprint-chromium".to_owned()
    } else {
        "stock-chromium".to_owned()
    };

    KernelInfo {
        path: path.to_path_buf(),
        version_text,
        major,
        full_version,
        is_fingerprint_chromium: is_fp,
        kind,
    }
}

pub(super) fn binary_contains_needle(path: &Path, needle: &[u8]) -> bool {
    use std::io::Read;
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let overlap = needle.len().saturating_sub(1);
    let mut buf = vec![0u8; 64 * 1024 + overlap];
    let mut carry = 0usize;
    loop {
        let Ok(n) = file.read(&mut buf[carry..]) else {
            return false;
        };
        if n == 0 {
            return false;
        }
        let total = carry + n;
        if buf[..total].windows(needle.len()).any(|w| w == needle) {
            return true;
        }
        if total >= overlap && overlap > 0 {
            buf.copy_within(total - overlap..total, 0);
            carry = overlap;
        } else {
            carry = 0;
        }
    }
}

pub(super) struct VerifyBrowser {
    child: Child,
    pub(super) browser_ws: String,
    pub(super) http_endpoint: String,
    pub(super) launched_args: Vec<String>,
}

impl VerifyBrowser {
    pub(super) fn launch(
        kernel: &KernelInfo,
        profile_dir: &Path,
        url: &str,
        mut options: WindowOptions,
        headless: bool,
        no_sandbox: bool,
    ) -> io::Result<Self> {
        fs::create_dir_all(profile_dir.join("Default"))?;
        let port = cdp_client::pick_free_port()?;
        options.debug_port = Some(port);

        let try_spawn = |use_no_sandbox: bool| -> io::Result<Self> {
            let mut cmd_opts = WindowOptions::default();
            cmd_opts.fingerprint_args = options.fingerprint_args.clone();
            cmd_opts.proxy_relay_url = options.proxy_relay_url.clone();
            cmd_opts.proxy = options.proxy.clone();
            cmd_opts.proxy_bypass_list = options.proxy_bypass_list.clone();
            cmd_opts.extension_paths = options.extension_paths.clone();
            cmd_opts.debug_port = Some(port);
            let mut extra_flags: Vec<String> = Vec::new();
            if headless {
                extra_flags.push("--headless=new".into());
            }
            if use_no_sandbox {
                extra_flags.push("--no-sandbox".into());
                extra_flags.push("--disable-setuid-sandbox".into());
            }
            extra_flags.push("--disable-dev-shm-usage".into());
            extra_flags.push("--window-size=1280,820".into());
            for f in extra_flags {
                if let Ok(wf) = WindowFlag::try_from(f) {
                    cmd_opts.flags.push(wf);
                }
            }

            let parsed_url = reqwest::Url::parse(url).map_err(io::Error::other)?;
            let mut cmd = cmd_opts.command(&kernel.path, profile_dir, &[parsed_url]);
            let launched_args: Vec<String> = cmd
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();

            // Redirect stderr to a profile-local log file (never an unread pipe, which can deadlock Chromium at 64 KiB).
            let stderr_path = profile_dir.join("verify-stderr.log");
            let stderr_stdio = fs::File::create(&stderr_path)
                .map(Stdio::from)
                .unwrap_or_else(|_| Stdio::null());

            let child = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(stderr_stdio)
                .spawn()?;

            let child_cell = std::cell::RefCell::new(child);
            let deadline = Instant::now() + Duration::from_secs(18);
            let wait_res = cdp_client::wait_for_cdp(port, &|| {
                Instant::now() >= deadline
                    || child_cell
                        .borrow_mut()
                        .try_wait()
                        .ok()
                        .flatten()
                        .is_some()
            });
            let mut child = child_cell.into_inner();
            match wait_res {
                Ok((browser_ws, http_endpoint)) => Ok(Self {
                    child,
                    browser_ws,
                    http_endpoint,
                    launched_args,
                }),
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let tail = fs::read_to_string(&stderr_path)
                        .ok()
                        .map(|s| {
                            s.lines()
                                .rev()
                                .take(5)
                                .collect::<Vec<_>>()
                                .into_iter()
                                .rev()
                                .collect::<Vec<_>>()
                                .join(" | ")
                        })
                        .filter(|s| !s.is_empty());
                    match tail {
                        Some(msg) => Err(io::Error::other(format!("{err} (stderr: {msg})"))),
                        None => Err(err),
                    }
                }
            }
        };

        match try_spawn(no_sandbox) {
            Ok(b) => Ok(b),
            Err(first_err) if cfg!(target_os = "linux") && !no_sandbox => {
                try_spawn(true).map_err(|_| first_err)
            }
            Err(err) => Err(err),
        }
    }

    pub(super) fn pid(&self) -> u32 {
        self.child.id()
    }

    pub(super) fn wait_dataset_json(&self, attr_key: &str, timeout: Duration) -> io::Result<Value> {
        let deadline = Instant::now() + timeout;
        let expr = format!(
            "(() => document.documentElement && document.documentElement.dataset && document.documentElement.dataset[{:?}] || '')()",
            attr_key
        );
        loop {
            if let Ok(val) = eval_isolated_value(&self.http_endpoint, &expr) {
                if let Some(s) = val.as_str().filter(|s| !s.is_empty()) {
                    if let Ok(parsed) = serde_json::from_str::<Value>(s) {
                        return Ok(parsed);
                    }
                }
            }
            if Instant::now() >= deadline {
                return Err(io::Error::other(format!(
                    "等待页面探针数据超时 (dataset.{attr_key})"
                )));
            }
            thread::sleep(Duration::from_millis(80));
        }
    }

    pub(super) fn wait_selector(&self, selector: &str, timeout: Duration) -> io::Result<()> {
        let deadline = Instant::now() + timeout;
        let expr = format!(
            "(() => document.readyState !== 'loading' && !!document.querySelector({:?}))()",
            selector
        );
        loop {
            if eval_isolated_value(&self.http_endpoint, &expr)
                .ok()
                .and_then(|v| v.as_bool())
                == Some(true)
            {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(io::Error::other(format!(
                    "等待页面元素就绪超时 ({selector})"
                )));
            }
            thread::sleep(Duration::from_millis(40));
        }
    }

    pub(super) fn dispatch_doc_event(
        &self,
        event_name: &str,
        set_dataset: Option<(&str, &str)>,
    ) -> io::Result<()> {
        let set_stmt = match set_dataset {
            Some((k, v)) => format!("document.documentElement.dataset[{:?}] = {:?};", k, v),
            None => String::new(),
        };
        let expr = format!(
            "(() => {{ {set_stmt} document.dispatchEvent(new Event({:?})); return true; }})()",
            event_name
        );
        let _ = eval_isolated_value(&self.http_endpoint, &expr)?;
        Ok(())
    }

    pub(super) fn close(mut self) {
        // Request graceful Chromium shutdown via CDP `Browser.close` so LevelDB (localStorage/IndexedDB)
        // flushes cleanly to disk before process exit; fall back to SIGKILL if it does not exit in time.
        let _ = cdp_client::cdp_send(
            &self.browser_ws,
            "Browser.close",
            json!({}),
            Duration::from_secs(3),
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for VerifyBrowser {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(super) fn eval_isolated_value(http_endpoint: &str, expression: &str) -> io::Result<Value> {
    let raw = cdp_client::eval_isolated_on_page(http_endpoint, "fingerbox_verify", expression)?;
    Ok(raw
        .pointer("/result/value")
        .cloned()
        .unwrap_or(Value::Null))
}

pub(super) fn read_process_cmdline(pid: u32) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        fs::read(format!("/proc/{pid}/cmdline"))
            .ok()
            .map(|bytes| {
                bytes
                    .split(|&b| b == 0)
                    .map(|part| String::from_utf8_lossy(part).into_owned())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        None
    }
}

pub(super) fn parse_optional_proxy(
    raw: &str,
) -> io::Result<(NativeProxy, Option<ProxyCredentials>)> {
    let url = reqwest::Url::parse(raw).map_err(io::Error::other)?;
    let scheme = match url.scheme().to_ascii_lowercase().as_str() {
        "http" => Scheme::Http,
        "https" => Scheme::Https,
        "socks5" | "socks5h" => Scheme::Socks5,
        other => return Err(io::Error::other(format!("不支持的代理协议: {other}"))),
    };
    let host_str = url
        .host_str()
        .ok_or_else(|| io::Error::other("代理 URL 缺少主机名"))?
        .to_owned();
    let port = url
        .port()
        .and_then(NonZeroU16::new)
        .ok_or_else(|| io::Error::other("代理 URL 缺少有效端口"))?;
    let creds = if !url.username().is_empty() || url.password().is_some() {
        Some(ProxyCredentials {
            username: url.username().to_owned(),
            password: url.password().unwrap_or("").to_owned(),
        })
    } else {
        None
    };
    let host = ProxyHost::try_from(host_str).map_err(io::Error::other)?;
    Ok((NativeProxy { scheme, host, port }, creds))
}
