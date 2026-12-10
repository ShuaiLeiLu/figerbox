use super::{invoke_cancellable, recovery, Host, Request};
#[cfg(unix)]
use crate::process_identity_unix::ProcessIdentity;
use crate::{
    launch_journal,
    tab_control::{self, Action},
    tab_transport::{valid_manual_text, valid_rpa_selector},
    ServiceResponseError,
};
#[cfg(windows)]
use fingerbox_host::profile_windows::ProcessIdentity;
use fingerbox_host::{profile_selection::valid_id, window_options::user_page_url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    io,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Condvar, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct Runs {
    jobs: Mutex<HashMap<String, Arc<Run>>>,
    claimed_windows: Mutex<HashSet<String>>,
}

struct WindowReservation<'a> {
    held: &'a Mutex<HashSet<String>>,
    ids: &'a [String],
}

struct Run {
    id: String,
    session: String,
    run_id: String,
    cache_dir: Value,
    browser_ids: Vec<String>,
    state: Mutex<Progress>,
    changed: Condvar,
}

#[derive(Default)]
struct Progress {
    cancelled: bool,
    step: usize,
    total: usize,
    finished: Option<Instant>,
    result: Option<&'static str>,
    message: String,
    pending_finish: bool,
    revision: Option<String>,
    journal_namespace: Option<String>,
    browser_cancels: HashMap<String, Arc<AtomicBool>>,
    completed_windows: usize,
    failed_windows: usize,
    stopped_windows: usize,
}

#[derive(Deserialize, Serialize)]
struct RunReceipt {
    manual_revision: String,
    owner_process: ProcessIdentity,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedTask {
    id: String,
    task_type: String,
    browser_ids: Vec<String>,
    timeout_sec: Option<u64>,
    concurrency: Option<usize>,
    steps: Vec<SavedStep>,
    manual_revision: String,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
enum SavedStep {
    OpenUrl {
        url: String,
        #[serde(rename = "waitMs")]
        wait_ms: Option<u64>,
    },
    Delay {
        ms: u64,
    },
    Scroll {
        pixels: i32,
    },
    Click {
        selector: String,
    },
    Input {
        selector: String,
        text: String,
    },
}

enum StepAction {
    Open(reqwest::Url),
    Wait,
    Tab(Action),
}

struct Step {
    action: StepAction,
    wait: Duration,
}

enum BrowseMode {
    Ordinary,
    AuthorizedTab { origin: Option<String> },
}

struct Plan {
    steps: Vec<Step>,
    mode: BrowseMode,
    timeout: Duration,
    concurrency: usize,
}

struct Browser {
    id: String,
    pid: u32,
    seq: i64,
    launch_id: Option<String>,
    opened_here: bool,
}

struct BrowserOutcome {
    index: usize,
    seq: i64,
    result: io::Result<()>,
}

impl SavedTask {
    fn parse(value: Value, id: &str) -> io::Result<Self> {
        let task: Self = serde_json::from_value(value)?;
        if task.id != id
            || task.task_type != "rpa"
            || !valid_browser_ids(&task.browser_ids)
            || task.steps.is_empty()
            || task.steps.len() > 100
            || !valid_revision(&task.manual_revision)
        {
            return Err(io::Error::other(
                "手动任务须绑定 1 至 100 个不同窗口，并保存有效步骤",
            ));
        }
        Ok(task)
    }

    fn matches_plan(&self, other: &Self) -> bool {
        self.browser_ids == other.browser_ids
            && self.steps == other.steps
            && self.timeout_sec == other.timeout_sec
            && self.concurrency == other.concurrency
    }

    fn plan(&self) -> io::Result<Plan> {
        let steps: Vec<_> = self
            .steps
            .iter()
            .map(|step| {
                let (action, ms) = match step {
                    SavedStep::OpenUrl { url, wait_ms } => {
                        let url = user_page_url(url)
                            .filter(|url| url.as_str().len() <= 4096)
                            .ok_or_else(|| io::Error::other("任务包含无效的 HTTP 或 HTTPS 网址"))?;
                        (StepAction::Open(url), wait_ms.unwrap_or(2000).max(1000))
                    }
                    SavedStep::Delay { ms } => (StepAction::Wait, (*ms).max(200)),
                    SavedStep::Scroll { pixels }
                        if *pixels != 0 && pixels.unsigned_abs() <= 5000 =>
                    {
                        (StepAction::Tab(Action::ScrollRpaTab(*pixels)), 800)
                    }
                    SavedStep::Scroll { .. } => {
                        return Err(io::Error::other("单步滚动须为非零整数且不超过 5000 像素"))
                    }
                    SavedStep::Click { selector } if valid_rpa_selector(selector) => (
                        StepAction::Tab(Action::ClickRpaElement(selector.clone())),
                        600,
                    ),
                    SavedStep::Input { selector, text }
                        if valid_rpa_selector(selector) && valid_manual_text(text, true) =>
                    {
                        (
                            StepAction::Tab(Action::FillRpaField {
                                selector: selector.clone(),
                                text: text.clone(),
                            }),
                            500,
                        )
                    }
                    SavedStep::Click { .. } | SavedStep::Input { .. } => {
                        return Err(io::Error::other("元素选择器或文本格式超出任务限制"));
                    }
                };
                Ok(Step {
                    action,
                    wait: Duration::from_millis(ms),
                })
            })
            .collect::<io::Result<_>>()?;
        let mode = if steps
            .iter()
            .any(|step| matches!(step.action, StepAction::Tab(_)))
        {
            let mut origins = steps.iter().filter_map(|step| match &step.action {
                StepAction::Open(url) => Some(url.origin()),
                _ => None,
            });
            let first = origins.next();
            if origins.any(|origin| Some(&origin) != first.as_ref()) {
                return Err(io::Error::other(
                    "包含网页操作的任务只能访问当前授权站点，请将跨站步骤拆分运行",
                ));
            }
            BrowseMode::AuthorizedTab {
                origin: first.map(|origin| origin.ascii_serialization()),
            }
        } else {
            BrowseMode::Ordinary
        };
        Ok(Plan {
            steps,
            mode,
            timeout: Duration::from_secs(self.timeout_sec.unwrap_or(120).clamp(10, 3600)),
            concurrency: self.concurrency.unwrap_or(2).clamp(1, 10),
        })
    }
}

impl Browser {
    fn current(host: &Host, session: &str, id: &str) -> io::Result<Self> {
        let mut windows = host.windows.lock().unwrap();
        let window = windows
            .entries
            .get_mut(id)
            .filter(|window| window.session == session && window.registered)
            .ok_or_else(|| io::Error::other("请先手动打开这个任务绑定的窗口"))?;
        let pid = window
            .pid
            .ok_or_else(|| io::Error::other("任务绑定的窗口尚未就绪"))?;
        if !window.process.running()? {
            return Err(io::Error::other("任务绑定的窗口已退出"));
        }
        Ok(Self {
            id: id.to_owned(),
            pid,
            seq: window.seq,
            launch_id: window.launch_id.clone(),
            opened_here: false,
        })
    }

    fn acquire(
        host: &Arc<Host>,
        run: &Run,
        id: &str,
        mode: &BrowseMode,
        cancelled: &AtomicBool,
        deadline: Instant,
    ) -> io::Result<Self> {
        run.remaining_for(cancelled, deadline)?;
        let current = Self::current(host, &run.session, id);
        if current.is_ok() || matches!(mode, BrowseMode::AuthorizedTab { .. }) {
            return current;
        }
        let request = Request {
            id: String::new(),
            method: "nativeOpenForRpa".into(),
            params: json!({"id": id,"chosenCacheDir": run.cache_dir}),
            session: run.session.clone(),
            logged_in: true,
            cache_grant: String::new(),
        };
        let exceeded = AtomicBool::new(false);
        let opened = invoke_cancellable(host, &request, Some(cancelled), &|_| {
            if Instant::now() >= deadline {
                exceeded.store(true, Ordering::Release);
                cancelled.store(true, Ordering::Release);
            }
        });
        if exceeded.load(Ordering::Acquire) && opened.is_err() {
            return Err(timeout_error());
        }
        let opened = opened?;
        let mut browser = Self::current(host, &run.session, id)?;
        let created = opened["openedHere"].as_bool() == Some(true);
        if opened["id"].as_str() != Some(id)
            || opened["pid"].as_u64() != Some(u64::from(browser.pid))
            || (created && opened["launchId"].as_str() != browser.launch_id.as_deref())
        {
            return Err(io::Error::other("任务启动的窗口实例已变化"));
        }
        browser.opened_here = created;
        Ok(browser)
    }

    fn matches(&self, session: &str, window: &super::Window) -> bool {
        window.session == session
            && window.registered
            && window.pid == Some(self.pid)
            && window.launch_id == self.launch_id
    }

    fn ensure_running(&self, host: &Host, session: &str) -> io::Result<()> {
        let mut windows = host.windows.lock().unwrap();
        let window = windows
            .entries
            .get_mut(&self.id)
            .filter(|window| self.matches(session, window))
            .ok_or_else(|| io::Error::other("任务绑定的窗口已关闭或重新打开"))?;
        if !window.process.running()? {
            return Err(io::Error::other("任务绑定的窗口已退出"));
        }
        Ok(())
    }

    fn open_url(
        &self,
        host: &Host,
        run: &Run,
        url: &reqwest::Url,
        cancelled: &AtomicBool,
        deadline: Instant,
    ) -> io::Result<()> {
        let mut windows = host.windows.lock().unwrap();
        let window = windows
            .entries
            .get_mut(&self.id)
            .filter(|window| self.matches(&run.session, window))
            .ok_or_else(|| io::Error::other("任务绑定的窗口已关闭或重新打开"))?;
        let remaining = run.remaining_for(cancelled, deadline)?;
        window.process.open_urls(
            std::slice::from_ref(url),
            remaining.min(Duration::from_secs(1)),
        )
    }

    fn tab_action(
        &self,
        host: &Host,
        run: &Run,
        action: &Action,
        cancelled: &AtomicBool,
        deadline: Instant,
    ) -> io::Result<()> {
        let peer = {
            let windows = host.windows.lock().unwrap();
            windows
                .entries
                .get(&self.id)
                .filter(|window| self.matches(&run.session, window))
                .ok_or_else(|| io::Error::other("任务绑定的窗口已关闭或重新打开"))?
                .manual_tabs
                .clone()
                .ok_or_else(tab_control::not_connected)?
        };
        let (completed, failed) = peer.perform(
            action,
            run.remaining_for(cancelled, deadline)?
                .min(Duration::from_secs(4)),
        )?;
        if completed == 1 && failed == 0 {
            Ok(())
        } else {
            Err(io::Error::other("浏览器未确认此步骤"))
        }
    }

    fn close_if_opened(&self, host: &Host, session: &str) -> io::Result<()> {
        if !self.opened_here {
            return Ok(());
        }
        let mut windows = host.windows.lock().unwrap();
        let Some(window) = windows
            .entries
            .get_mut(&self.id)
            .filter(|window| self.matches(session, window))
        else {
            return Ok(());
        };
        super::require_closed(window.close(host, &self.id)?)?;
        windows.entries.remove(&self.id);
        Ok(())
    }
}

impl Run {
    fn payload(&self, revision: &str) -> Value {
        json!({"id":self.id,"runId":self.run_id,"manualRevision":revision})
    }

    fn remaining(&self, deadline: Instant) -> io::Result<Duration> {
        if self.state.lock().unwrap().cancelled {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "已停止任务"));
        }
        deadline
            .checked_duration_since(Instant::now())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(timeout_error)
    }

    fn remaining_for(&self, cancelled: &AtomicBool, deadline: Instant) -> io::Result<Duration> {
        if cancelled.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "已停止此窗口的任务",
            ));
        }
        self.remaining(deadline)
    }

    fn wait(&self, delay: Duration, cancelled: &AtomicBool, deadline: Instant) -> io::Result<()> {
        let remaining = self.remaining_for(cancelled, deadline)?;
        let state = self.state.lock().unwrap();
        drop(
            self.changed
                .wait_timeout_while(state, delay.min(remaining), |state| {
                    !state.cancelled && !cancelled.load(Ordering::Acquire)
                })
                .unwrap(),
        );
        self.remaining_for(cancelled, deadline)?;
        Ok(())
    }

    fn stop(&self) {
        let mut state = self.state.lock().unwrap();
        state.cancelled = true;
        for flag in state.browser_cancels.values() {
            flag.store(true, Ordering::Release);
        }
        self.changed.notify_all();
    }

    fn stop_browser(&self, id: &str) {
        let state = self.state.lock().unwrap();
        if state.finished.is_none() {
            if let Some(flag) = state.browser_cancels.get(id) {
                flag.store(true, Ordering::Release);
                self.changed.notify_all();
            }
        }
    }

    fn progress(&self) -> Value {
        let state = self.state.lock().unwrap();
        json!({"taskId":self.id,"runId":self.run_id,"done":state.finished.is_some(),
            "step":state.step,"total":state.total,"result":state.result,"message":state.message,
            "finishPending":state.pending_finish,"completedWindows":state.completed_windows,
            "failedWindows":state.failed_windows,"stoppedWindows":state.stopped_windows})
    }

    fn finish(&self, host: &Host) -> io::Result<()> {
        let revision = self
            .state
            .lock()
            .unwrap()
            .revision
            .clone()
            .ok_or_else(|| io::Error::other("缺少任务领取版本"))?;
        send_finish(host, &self.session, &self.id, &self.run_id, &revision)?;
        self.remove_receipt();
        self.state.lock().unwrap().pending_finish = false;
        Ok(())
    }

    fn remove_receipt(&self) {
        let namespace = self.state.lock().unwrap().journal_namespace.clone();
        if let Some(namespace) = namespace {
            if let Err(error) = recovery::root()
                .and_then(|root| launch_journal::remove(&root, &namespace, &self.id, &self.run_id))
            {
                eprintln!("无法移除已处理的手动任务回执：{error}");
            }
        }
    }

    fn run_steps(
        &self,
        host: &Host,
        browser: &Browser,
        plan: &Plan,
        cancelled: &AtomicBool,
        deadline: Instant,
    ) -> io::Result<()> {
        if let BrowseMode::AuthorizedTab { origin } = &plan.mode {
            browser.tab_action(
                host,
                self,
                &Action::CheckRpaTab(origin.clone()),
                cancelled,
                deadline,
            )?;
        }
        for step in &plan.steps {
            self.remaining_for(cancelled, deadline)?;
            match &step.action {
                StepAction::Open(url) if matches!(&plan.mode, BrowseMode::AuthorizedTab { .. }) => {
                    browser.tab_action(
                        host,
                        self,
                        &Action::NavigateRpaTab(url.to_string()),
                        cancelled,
                        deadline,
                    )?;
                }
                StepAction::Open(url) => browser.open_url(host, self, url, cancelled, deadline)?,
                StepAction::Tab(action) => {
                    browser.tab_action(host, self, action, cancelled, deadline)?
                }
                StepAction::Wait => (),
            }
            self.wait(step.wait, cancelled, deadline)?;
            browser.ensure_running(host, &self.session)?;
            self.state.lock().unwrap().step += 1;
        }
        Ok(())
    }

    fn run_window(&self, host: &Arc<Host>, id: &str, index: usize, plan: &Plan) -> BrowserOutcome {
        let flag = Arc::clone(
            self.state
                .lock()
                .unwrap()
                .browser_cancels
                .entry(id.into())
                .or_default(),
        );
        let deadline = Instant::now() + plan.timeout;
        match Browser::acquire(host, self, id, &plan.mode, &flag, deadline) {
            Ok(browser) => {
                let result = self.run_steps(host, &browser, plan, &flag, deadline);
                let cleanup = browser.close_if_opened(host, &self.session);
                let result = match (result, cleanup) {
                    (Ok(()), cleanup) => cleanup,
                    (Err(error), Ok(())) => Err(error),
                    (Err(error), Err(cleanup)) => Err(io::Error::other(format!(
                        "{error}。窗口关闭未确认：{cleanup}"
                    ))),
                };
                BrowserOutcome {
                    index,
                    seq: browser.seq,
                    result,
                }
            }
            Err(error) => BrowserOutcome {
                index,
                seq: 0,
                result: Err(error),
            },
        }
    }

    fn run_windows(&self, host: &Arc<Host>, ids: &[String], plan: &Plan) -> Vec<BrowserOutcome> {
        let next = AtomicUsize::new(0);
        let outcomes = Mutex::new(Vec::with_capacity(ids.len()));
        let worker = || loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(id) = ids.get(index) else {
                break;
            };
            let outcome = self.run_window(host, id, index, plan);
            {
                let mut state = self.state.lock().unwrap();
                state.browser_cancels.remove(id);
                match &outcome.result {
                    Ok(()) => state.completed_windows += 1,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                        state.stopped_windows += 1
                    }
                    Err(_) => state.failed_windows += 1,
                }
            }
            outcomes.lock().unwrap().push(outcome);
        };
        thread::scope(|scope| {
            for _ in 1..plan.concurrency.min(ids.len()) {
                if thread::Builder::new().spawn_scoped(scope, &worker).is_err() {
                    break;
                }
            }
            worker();
        });
        let mut outcomes = outcomes.into_inner().unwrap();
        outcomes.sort_unstable_by_key(|outcome| outcome.index);
        outcomes
    }

    fn execute(&self, host: &Arc<Host>) {
        let mut claim_attempted = false;
        let result = (|| -> io::Result<(Vec<String>, Vec<BrowserOutcome>)> {
            let namespace = journal_namespace(host, &self.session)?;
            recover_exited_runs(host, &self.session, &namespace, &self.id)?;
            let initial = host.service_request(
                &self.session,
                "/rpa/manual/task",
                Some(json!({"id":self.id})),
            )?;
            let initial = SavedTask::parse(initial, &self.id)?;
            // The renderer's IDs register pending closes only. The service is authoritative.
            if initial.browser_ids != self.browser_ids {
                return Err(io::Error::other("任务绑定的窗口已修改，请刷新任务后重试"));
            }
            let plan = initial.plan()?;
            let reservation = host.manual_rpa.reserve_windows(&initial.browser_ids)?;
            {
                let mut state = self.state.lock().unwrap();
                if state.cancelled {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "任务已取消启动"));
                }
                state.total = plan.steps.len() * initial.browser_ids.len();
            }
            let receipt = RunReceipt {
                manual_revision: initial.manual_revision.clone(),
                owner_process: ProcessIdentity::capture_current()?,
            };
            launch_journal::write(
                &recovery::root()?,
                &namespace,
                &self.id,
                &self.run_id,
                &receipt,
            )?;
            {
                let mut state = self.state.lock().unwrap();
                state.revision = Some(initial.manual_revision.clone());
                state.journal_namespace = Some(namespace);
                if state.cancelled
                    || state
                        .browser_cancels
                        .values()
                        .all(|flag| flag.load(Ordering::Acquire))
                {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "任务已取消启动"));
                }
            }
            claim_attempted = true;
            let claimed = host
                .service_request(
                    &self.session,
                    "/rpa/manual/claim",
                    Some(self.payload(&initial.manual_revision)),
                )
                .map_err(|error| {
                    if matches!(
                        status(&error),
                        Some(
                            reqwest::StatusCode::BAD_REQUEST
                                | reqwest::StatusCode::UNAUTHORIZED
                                | reqwest::StatusCode::FORBIDDEN
                                | reqwest::StatusCode::CONFLICT
                        )
                    ) {
                        claim_attempted = false;
                    }
                    error
                })?;
            let task = SavedTask::parse(claimed, &self.id)?;
            if !initial.matches_plan(&task) {
                return Err(io::Error::other("任务窗口或步骤已修改，请重新运行"));
            }
            let outcomes = self.run_windows(host, &initial.browser_ids, &plan);
            drop(reservation);
            Ok((initial.browser_ids, outcomes))
        })();
        let (outcome, message) = match &result {
            Ok((ids, outcomes)) => {
                let state = self.state.lock().unwrap();
                let status = if state.failed_windows != 0 {
                    "error"
                } else if state.stopped_windows != 0 {
                    "stopped"
                } else {
                    "success"
                };
                let mut message = format!(
                    "完成 {} 个窗口，失败 {} 个，停止 {} 个",
                    state.completed_windows, state.failed_windows, state.stopped_windows
                );
                if let Some((window, error)) = outcomes
                    .iter()
                    .filter_map(|window| {
                        window
                            .result
                            .as_ref()
                            .err()
                            .filter(|error| error.kind() != io::ErrorKind::Interrupted)
                            .map(|error| (window, error))
                    })
                    .next()
                {
                    let label = if window.seq > 0 {
                        format!("#{}", window.seq)
                    } else {
                        ids[window.index].clone()
                    };
                    message.push_str(&format!("。窗口 {label}：{error}"));
                }
                (status, message)
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                ("stopped", error.to_string())
            }
            Err(error) => ("error", error.to_string()),
        };
        // A successful claim can lose its HTTP reply. Finish matches only our run ID.
        let pending_finish = claim_attempted && self.finish(host).is_err();
        if !claim_attempted {
            self.remove_receipt();
        }
        if let Ok((ids, outcomes)) = result {
            let log_deadline = Instant::now() + Duration::from_secs(8);
            for window in outcomes {
                if Instant::now() >= log_deadline {
                    break;
                }
                let (status, content) = match window.result {
                    Ok(()) => ("success", "任务步骤已执行".to_owned()),
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                        ("stopped", error.to_string())
                    }
                    Err(error) => ("error", error.to_string()),
                };
                if host
                    .service_request(
                        &self.session,
                        "/rpa/log/add",
                        Some(json!({
                            "taskId":self.id,"browserId":ids[window.index],"browserSeq":window.seq,
                            "status":status,"content":content,
                        })),
                    )
                    .is_err()
                {
                    break;
                }
            }
        }
        let mut state = self.state.lock().unwrap();
        state.result = Some(outcome);
        state.message = message;
        state.pending_finish = pending_finish;
        state.finished = Some(Instant::now());
        self.changed.notify_all();
    }
}

fn status(error: &io::Error) -> Option<reqwest::StatusCode> {
    error
        .get_ref()?
        .downcast_ref::<ServiceResponseError>()
        .map(|error| error.status)
}

fn timeout_error() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "任务执行超时")
}

fn valid_browser_ids(ids: &[String]) -> bool {
    (1..=100).contains(&ids.len())
        && ids.iter().all(|id| id.len() <= 128 && valid_id(id))
        && ids.iter().collect::<HashSet<_>>().len() == ids.len()
}

fn valid_revision(revision: &str) -> bool {
    revision.len() == 64 && revision.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn journal_namespace(host: &Host, session: &str) -> io::Result<String> {
    let user = host.service_request(session, "/auth/me", None)?;
    let id = user["id"].as_str().filter(|id| !id.is_empty());
    let (Some(id), Some(team)) = (id, user["teamId"].as_str()) else {
        return Err(io::Error::other("无法核对当前任务账号"));
    };
    let mut hash = Sha256::new();
    hash.update(b"mygo-manual-rpa-v1");
    for field in [host.backend.as_str(), team, id] {
        hash.update((field.len() as u64).to_be_bytes());
        hash.update(field.as_bytes());
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn send_finish(
    host: &Host,
    session: &str,
    id: &str,
    run_id: &str,
    revision: &str,
) -> io::Result<()> {
    match host.service_request(
        session,
        "/rpa/manual/finish",
        Some(json!({
            "id":id,"runId":run_id,"manualRevision":revision
        })),
    ) {
        Ok(_) => Ok(()),
        // A stale revision cannot be claimed after this response.
        Err(error) if status(&error) == Some(reqwest::StatusCode::CONFLICT) => Ok(()),
        Err(error) => Err(error),
    }
}

fn recover_exited_runs(host: &Host, session: &str, namespace: &str, id: &str) -> io::Result<bool> {
    let root = recovery::root()?;
    let mut recovered = 0;
    for run_id in launch_journal::list_ids(&root, namespace, id)? {
        let Some(receipt) = launch_journal::read::<RunReceipt>(&root, namespace, id, &run_id)?
        else {
            continue;
        };
        if !valid_revision(&receipt.manual_revision) {
            return Err(io::Error::other("本地任务回执的版本无效"));
        }
        if matches!(receipt.owner_process.original_exited(), Ok(true)) {
            send_finish(host, session, id, &run_id, &receipt.manual_revision)?;
            launch_journal::remove(&root, namespace, id, &run_id)?;
            recovered += 1;
            if recovered == 3 {
                break;
            }
        }
    }
    Ok(recovered != 0)
}

impl Runs {
    pub(super) fn reserves_window(&self, id: &str) -> bool {
        self.claimed_windows.lock().unwrap().contains(id)
    }

    fn reserve_windows<'a>(&'a self, ids: &'a [String]) -> io::Result<WindowReservation<'a>> {
        let mut held = self.claimed_windows.lock().unwrap();
        if ids.iter().any(|id| held.contains(id)) {
            return Err(io::Error::other("部分绑定窗口正在执行其他任务"));
        }
        held.extend(ids.iter().cloned());
        Ok(WindowReservation {
            held: &self.claimed_windows,
            ids,
        })
    }

    pub(crate) fn cancel_all(&self) {
        for run in self.jobs.lock().unwrap().values() {
            run.stop();
        }
    }

    pub(super) fn cancel_session(&self, session: &str, id: Option<&str>) {
        for run in self
            .jobs
            .lock()
            .unwrap()
            .values()
            .filter(|run| run.session == session)
        {
            match id {
                Some(id) if id.len() <= 128 && valid_id(id) => run.stop_browser(id),
                Some(_) => (),
                None => run.stop(),
            }
        }
    }

    pub(super) fn pending_ids(&self, session: &str) -> HashSet<String> {
        let mut pending = HashSet::new();
        for run in self
            .jobs
            .lock()
            .unwrap()
            .values()
            .filter(|run| run.session == session)
        {
            let state = run.state.lock().unwrap();
            if state.finished.is_none() {
                pending.extend(
                    state
                        .browser_cancels
                        .iter()
                        .filter(|(_, flag)| !flag.load(Ordering::Acquire))
                        .map(|(id, _)| id.clone()),
                );
            }
        }
        pending
    }

    pub(crate) fn wait_finished(&self, limit: Duration) {
        let deadline = Instant::now() + limit;
        let runs: Vec<_> = self.jobs.lock().unwrap().values().cloned().collect();
        for run in runs {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let state = run.state.lock().unwrap();
            drop(
                run.changed
                    .wait_timeout_while(state, remaining, |state| state.finished.is_none())
                    .unwrap(),
            );
        }
    }
}

impl Drop for WindowReservation<'_> {
    fn drop(&mut self) {
        let mut held = self.held.lock().unwrap();
        for id in self.ids {
            held.remove(id);
        }
    }
}

fn random_run_id() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let text = format!("{:032x}", u128::from_be_bytes(bytes));
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &text[..8],
        &text[8..12],
        &text[12..16],
        &text[16..20],
        &text[20..]
    ))
}

pub(crate) fn invoke(host: &Arc<Host>, request: &Request) -> io::Result<Value> {
    if request.session.is_empty() {
        return Err(io::Error::other("请先登录桌面客户端"));
    }
    let id = request.params["id"]
        .as_str()
        .filter(|id| id.len() <= 128 && valid_id(id))
        .ok_or_else(|| io::Error::other("任务 ID 无效"))?;
    let mut runs = host.manual_rpa.jobs.lock().unwrap();
    if request.method == "nativeRunRpa" {
        let browser_ids: Vec<String> = serde_json::from_value(request.params["browserIds"].clone())
            .map_err(|_| io::Error::other("请刷新任务后选择要运行的窗口"))?;
        if !valid_browser_ids(&browser_ids) {
            return Err(io::Error::other("手动任务须绑定 1 至 100 个不同窗口"));
        }
        runs.retain(|_, run| {
            let state = run.state.lock().unwrap();
            state.pending_finish
                || state
                    .finished
                    .is_none_or(|finished| finished.elapsed() < Duration::from_secs(600))
        });
        if runs.get(id).is_some_and(|run| {
            let state = run.state.lock().unwrap();
            state.finished.is_none() || state.pending_finish
        }) {
            return Err(io::Error::other("该任务正在运行或等待服务端确认结束"));
        }
        let browser_cancels = browser_ids
            .iter()
            .cloned()
            .map(|id| (id, Arc::new(AtomicBool::new(false))))
            .collect();
        let run = Arc::new(Run {
            id: id.into(),
            session: request.session.clone(),
            run_id: random_run_id()?,
            cache_dir: request.params["chosenCacheDir"].clone(),
            browser_ids,
            state: Mutex::new(Progress {
                browser_cancels,
                ..Progress::default()
            }),
            changed: Condvar::new(),
        });
        let handle = Arc::clone(host);
        let worker = Arc::clone(&run);
        thread::Builder::new().spawn(move || worker.execute(&handle))?;
        let progress = run.progress();
        runs.insert(id.into(), run);
        return Ok(progress);
    }
    let run = runs
        .get(id)
        .filter(|run| run.session == request.session)
        .cloned();
    drop(runs);
    let Some(run) = run else {
        if request.method == "nativeStopRpa" {
            let namespace = journal_namespace(host, &request.session)?;
            if recover_exited_runs(host, &request.session, &namespace, id)? {
                return Ok(
                    json!({"taskId":id,"runId":"","done":true,"step":0,"total":0,
                    "result":"stopped","message":"已确认上次的任务结束","finishPending":false}),
                );
            }
        }
        return Err(io::Error::other("任务未在当前客户端运行"));
    };
    if request.method == "nativeStopRpa" {
        let pending = run.state.lock().unwrap().pending_finish;
        if pending {
            run.finish(host)?;
        } else {
            run.stop();
        }
    } else if request.params["runId"].as_str() != Some(run.run_id.as_str()) {
        return Err(io::Error::other("任务运行编号已变化"));
    }
    Ok(run.progress())
}
