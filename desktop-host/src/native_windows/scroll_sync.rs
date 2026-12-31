use crate::cdp_client;
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

const POLL_INTERVAL: Duration = Duration::from_millis(180);
const SYNC_WORLD: &str = "fingerbox_sync";

pub(super) struct ScrollSync(Arc<State>);

#[derive(Default)]
struct State {
    stopped: AtomicBool,
    paused: AtomicBool,
    warning: Mutex<Option<String>>,
}

struct Target {
    sequence: i64,
    http_endpoint: String,
}

impl ScrollSync {
    pub(super) fn start(targets_in: Vec<(i64, String)>) -> io::Result<Self> {
        let targets: Vec<_> = targets_in
            .into_iter()
            .map(|(sequence, http_endpoint)| Target {
                sequence,
                http_endpoint,
            })
            .collect();
        let state = Arc::new(State::default());
        let worker = Arc::clone(&state);
        thread::Builder::new()
            .name("cdp-scroll-sync".into())
            .spawn(move || {
                if let Err(error) = worker.run(&targets) {
                    *worker.warning.lock().unwrap() = Some(error.to_string());
                }
                worker.stopped.store(true, Ordering::Release);
            })?;
        Ok(Self(state))
    }

    pub(super) fn pause(&self, paused: bool) {
        self.0.paused.store(paused, Ordering::Release);
    }

    pub(super) fn active(&self) -> bool {
        !self.0.stopped.load(Ordering::Acquire)
    }

    pub(super) fn warning(&self) -> Option<String> {
        self.0.warning.lock().unwrap().clone()
    }
}

impl Drop for ScrollSync {
    fn drop(&mut self) {
        self.0.stopped.store(true, Ordering::Release);
    }
}

impl State {
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn run(&self, targets: &[Target]) -> io::Result<()> {
        let (master, followers) = targets
            .split_first()
            .ok_or_else(|| io::Error::other("未找到滚动同步的主控窗口"))?;
        let mut last_ratio: Option<f64> = None;
        while !self.stopped() {
            if self.paused.load(Ordering::Acquire) {
                last_ratio = None;
                thread::sleep(POLL_INTERVAL);
                continue;
            }
            if let Ok(ratio) = master.read_scroll_ratio() {
                let changed = last_ratio.is_none_or(|prev| (prev - ratio).abs() > 0.002);
                last_ratio = Some(ratio);
                if changed {
                    for target in followers {
                        if self.stopped() || self.paused.load(Ordering::Acquire) {
                            break;
                        }
                        let _ = target.apply_scroll_ratio(ratio);
                    }
                }
            }
            thread::sleep(POLL_INTERVAL);
        }
        Ok(())
    }
}

impl Target {
    fn read_scroll_ratio(&self) -> io::Result<f64> {
        let val = cdp_client::eval_isolated_on_page(
            &self.http_endpoint,
            SYNC_WORLD,
            "(() => { const max = Math.max(1, document.documentElement.scrollHeight - window.innerHeight); return window.scrollY / max; })()",
        )
        .map_err(|e| io::Error::other(format!("窗口 #{} 读取滚动位置失败：{e}", self.sequence)))?;
        Ok(val.as_f64().unwrap_or(0.0).clamp(0.0, 1.0))
    }

    fn apply_scroll_ratio(&self, ratio: f64) -> io::Result<()> {
        let script = format!(
            "(() => {{ const max = Math.max(0, document.documentElement.scrollHeight - window.innerHeight); window.scrollTo(0, Math.round(max * {ratio:.6})); return true; }})()"
        );
        cdp_client::eval_isolated_on_page(&self.http_endpoint, SYNC_WORLD, &script).map(|_| ())
    }
}
