use crate::tab_control::{self, Action, Peer};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const POLL_INTERVAL: Duration = Duration::from_millis(240);
const REPLY_TIMEOUT: Duration = Duration::from_millis(750);
const FOLLOWER_CHECK_INTERVAL: Duration = Duration::from_secs(2);

pub(super) struct ScrollSync(Arc<State>);

#[derive(Default)]
struct State {
    stopped: AtomicBool,
    paused: AtomicBool,
    warning: Mutex<Option<String>>,
}

struct Target {
    sequence: i64,
    peer: Arc<Peer>,
}

impl ScrollSync {
    pub(super) fn start(peers: Vec<(i64, Arc<Peer>)>) -> io::Result<Self> {
        let binding = tab_control::new_nonce()?;
        let targets: Vec<_> = peers
            .into_iter()
            .map(|(sequence, peer)| Target { sequence, peer })
            .collect();
        let state = Arc::new(State::default());
        let worker = Arc::clone(&state);
        thread::Builder::new()
            .name("scroll-sync".into())
            .spawn(move || {
                if let Err(error) = worker.run(&targets, &binding) {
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

    fn wait_until_ready(&self) -> bool {
        while !self.stopped() && self.paused.load(Ordering::Acquire) {
            thread::sleep(POLL_INTERVAL);
        }
        !self.stopped()
    }

    fn run(&self, targets: &[Target], binding: &str) -> io::Result<()> {
        let (master, followers) = targets
            .split_first()
            .ok_or_else(|| io::Error::other("未找到滚动同步的主控窗口"))?;
        let bind = Action::BindScrollSync(binding.to_owned());
        for target in targets {
            if !self.wait_until_ready() {
                return Ok(());
            }
            target.perform(&bind)?;
        }
        let mut last_position = None;
        let mut checked_at = Instant::now();
        while !self.stopped() {
            if self.paused.load(Ordering::Acquire) {
                last_position = None;
                thread::sleep(POLL_INTERVAL);
                continue;
            }
            let position = master.position(binding)?;
            let changed = last_position
                .replace(position)
                .is_some_and(|last| last != position);
            let check = checked_at.elapsed() >= FOLLOWER_CHECK_INTERVAL;
            if changed || check {
                let action = Action::ApplyScrollSync {
                    binding: binding.to_owned(),
                    position,
                };
                for target in followers {
                    if self.stopped() || self.paused.load(Ordering::Acquire) {
                        break;
                    }
                    if changed {
                        target.perform(&action)?;
                    } else {
                        target.position(binding)?;
                    }
                }
                checked_at = Instant::now();
            }
            thread::sleep(POLL_INTERVAL);
        }
        Ok(())
    }
}

impl Target {
    fn perform(&self, action: &Action) -> io::Result<()> {
        self.peer
            .perform(action, REPLY_TIMEOUT)
            .and_then(|counts| {
                if counts == (1, 0) {
                    Ok(())
                } else {
                    Err(io::Error::other("浏览器未确认滚动同步"))
                }
            })
            .map_err(|error| self.error(error))
    }

    fn position(&self, binding: &str) -> io::Result<u32> {
        self.peer
            .scroll_position(binding, REPLY_TIMEOUT)
            .map_err(|error| self.error(error))
    }

    fn error(&self, error: io::Error) -> io::Error {
        io::Error::other(format!("窗口 #{} 的滚动同步已停止。{error}", self.sequence))
    }
}
