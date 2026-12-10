use super::{invoke_with_kernel, Host, Request};
use fingerbox_host::profile_selection::valid_id;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    io,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Condvar, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

pub(crate) const DEFAULT_BATCH_INTERVAL_MS: u64 = 1500;

#[derive(Default)]
pub(crate) struct Jobs(Mutex<HashMap<String, Arc<Job>>>);

struct Job {
    session: String,
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    pending: HashMap<String, Arc<AtomicBool>>,
    messages: HashMap<String, String>,
    opened: Vec<Value>,
    errors: Vec<Value>,
    finished: Option<Instant>,
}

impl Job {
    fn cancel(&self, id: Option<&str>) {
        let state = self.state.lock().unwrap();
        for (key, flag) in &state.pending {
            if id.is_none_or(|id| key == id) {
                flag.store(true, Ordering::Release);
            }
        }
        self.changed.notify_all();
    }
}

impl Jobs {
    pub(crate) fn wait_for_one(&self, session: &str, ticket: &str) -> io::Result<Value> {
        let job = self.0.lock().unwrap().get(ticket).filter(|job| job.session == session).cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::Interrupted, "启动队列已结束或登录会话已切换"))?;
        let state = job.changed.wait_while(job.state.lock().unwrap(), |s| s.finished.is_none()).unwrap();
        let result = state.opened.first().cloned().ok_or_else(|| {
            let msg = state.errors.first().and_then(|e| e["message"].as_str()).unwrap_or("未确认窗口启动");
            io::Error::other(msg.to_owned())
        });
        drop(state);
        self.0.lock().unwrap().remove(ticket);
        result
    }
    pub(super) fn pending_ids(&self, session: &str) -> HashSet<String> {
        let mut ids = HashSet::new();
        for job in self
            .0
            .lock()
            .unwrap()
            .values()
            .filter(|job| job.session == session)
        {
            ids.extend(job.state.lock().unwrap().pending.keys().cloned());
        }
        ids
    }
    pub(super) fn is_pending(&self, session: &str, id: &str) -> bool {
        self.0
            .lock()
            .unwrap()
            .values()
            .any(|job| job.session == session && job.state.lock().unwrap().pending.contains_key(id))
    }
    pub(crate) fn reset(&self) {
        for (_, job) in self.0.lock().unwrap().drain() {
            job.cancel(None);
        }
    }

    pub(crate) fn cancel(&self, session: &str, id: Option<&str>) {
        for job in self
            .0
            .lock()
            .unwrap()
            .values()
            .filter(|job| job.session == session)
        {
            job.cancel(id);
        }
    }

}

pub(crate) fn dispatch(host: &Arc<Host>, req: &Request) -> io::Result<Value> {
    if req.session.is_empty() {
        return Err(io::Error::other("请先登录桌面客户端"));
    }
    if req.method == "nativeStopOpening" {
        let id = req.params["id"]
            .as_str()
            .filter(|id| valid_id(id))
            .ok_or_else(|| io::Error::other("窗口 ID 无效"))?;
        host.jobs.cancel(&req.session, Some(id));
        return Ok(json!({}));
    }
    if req.method == "nativeOpeningProgress" {
        let ticket = req.params["ticket"].as_str().unwrap_or("");
        let mut jobs = host.jobs.0.lock().unwrap();
        let job = jobs
            .get(ticket)
            .filter(|job| job.session == req.session)
            .ok_or_else(|| io::Error::other("启动队列已结束或登录会话已切换"))?;
        let state = job.state.lock().unwrap();
        let done = state.finished.is_some();
        let reply = if done {
            json!({"pending":[],"done":true,"opened":state.opened,"errors":state.errors})
        } else {
            json!({"pending":state.pending.keys().collect::<Vec<_>>(),"messages":state.messages,"done":false})
        };
        drop(state);
        if done {
            jobs.remove(ticket);
        }
        return Ok(reply);
    }
    let use_ordinary_settings = req.method == "nativeQueueOpenOrdinary";
    if use_ordinary_settings {
        let id = req.params.as_object().filter(|fields| fields.len() == 1)
            .and_then(|fields| fields.get("id")).and_then(Value::as_str)
            .filter(|id| valid_id(id))
            .ok_or_else(|| io::Error::other("请选择一个有效的窗口"))?;
        let ticket = enqueue(host, req, vec![id.to_owned()], 0, false, true)?;
        return Ok(json!({"ticket":ticket}));
    }
    let mut ids: Vec<String> = serde_json::from_value(req.params["ids"].clone())?;
    if ids.is_empty() || ids.iter().any(|id| !valid_id(id)) {
        return Err(io::Error::other("请选择有效的窗口"));
    }
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    let interval = batch_interval_ms(host, &req.session, ids.len())?;
    let ticket = enqueue(host, req, ids, interval, false, false)?;
    Ok(json!({"ticket":ticket}))
}

pub(crate) fn batch_interval_ms(host: &Host, session: &str, count: usize) -> io::Result<u64> {
    if count <= 1 {
        return Ok(0);
    }
    Ok(host.settings(session, None)?["batchOpenIntervalMs"]
        .as_u64()
        .filter(|ms| *ms > 0)
        .unwrap_or(DEFAULT_BATCH_INTERVAL_MS)
        .max(200))
}

pub(crate) fn enqueue_local_batch(
    host: &Arc<Host>,
    req: &Request,
    ids: Vec<String>,
    interval: u64,
) -> io::Result<()> {
    enqueue(host, req, ids, interval, true, false).map(|_| ())
}

fn enqueue(
    host: &Arc<Host>,
    req: &Request,
    mut ids: Vec<String>,
    interval: u64,
    local_batch: bool,
    use_ordinary_settings: bool,
) -> io::Result<Option<String>> {
    let mut jobs = host.jobs.0.lock().unwrap();
    jobs.retain(|_, job| {
        job.state
            .lock()
            .unwrap()
            .finished
            .is_none_or(|t| t.elapsed() < Duration::from_secs(600))
    });
    let mut pending = HashSet::new();
    for job in jobs.values().filter(|job| job.session == req.session) {
        pending.extend(job.state.lock().unwrap().pending.keys().cloned());
    }
    if local_batch {
        // Another request already owns the launch of these IDs. Continue with
        // the rest of this batch in its original order.
        ids.retain(|id| !pending.contains(id));
        if ids.is_empty() {
            return Ok(None);
        }
    } else if ids.iter().any(|id| pending.contains(id)) {
        return Err(io::Error::other("所选窗口已在启动队列中"));
    }
    let job = Arc::new(Job {
        session: req.session.clone(),
        state: Mutex::new(State {
            pending: ids.iter().map(|id| (id.clone(), Arc::default())).collect(),
            messages: HashMap::new(),
            opened: Vec::new(),
            errors: Vec::new(),
            finished: None,
        }),
        changed: Condvar::new(),
    });
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let ticket = format!("{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed));
    let (cache, args) = if use_ordinary_settings {
        (json!(req.cache_grant), Value::Null)
    } else {
        (req.params["chosenCacheDir"].clone(), req.params["args"].clone())
    };
    let host = Arc::clone(host);
    let worker = Arc::clone(&job);
    thread::Builder::new().spawn(move || {
        let mut last_start: Option<Instant> = None;
        for id in ids {
            let state = worker.state.lock().unwrap();
            let flag = Arc::clone(&state.pending[&id]);
            if let Some(last) = last_start {
                let wait = Duration::from_millis(interval).saturating_sub(last.elapsed());
                drop(
                    worker
                        .changed
                        .wait_timeout_while(state, wait, |_| !flag.load(Ordering::Acquire))
                        .unwrap(),
                );
            } else {
                drop(state);
            }
            let result = if flag.load(Ordering::Acquire) {
                Err(io::Error::new(io::ErrorKind::Interrupted, "已取消启动"))
            } else {
                last_start = Some(Instant::now());
                let request = Request {
                    id: String::new(),
                    session: worker.session.clone(),
                    logged_in: true,
                    cache_grant: String::new(),
                    method: "nativeOpenExisting".into(),
                    params: json!({"id":id,"chosenCacheDir":cache,"args":args}),
                };
                invoke_with_kernel(&host, &request, Some(&flag), true, use_ordinary_settings, &|message| {
                    let mut state = worker.state.lock().unwrap();
                    state.messages.insert(id.clone(), message);
                })
            };
            let mut state = worker.state.lock().unwrap();
            match result {
                Ok(window) => state.opened.push(window),
                Err(err) => state
                    .errors
                    .push(json!({"id":id,"message":err.to_string(),"cancelled":err.kind() == io::ErrorKind::Interrupted})),
            }
            state.pending.remove(&id);
            state.messages.remove(&id);
            if state.pending.is_empty() {
                state.finished = Some(Instant::now());
                worker.changed.notify_all();
            }
        }
    })?;
    jobs.insert(ticket.clone(), job);
    Ok(Some(ticket))
}
