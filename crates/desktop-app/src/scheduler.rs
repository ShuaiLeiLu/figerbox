//! Pure-Rust background RPA Cron scheduler (ported from Go `desktop/rpa_scheduler.go`).

use crate::api::BackendClient;
use chrono::{Datelike, Local, Timelike};
use fingerbox_host::EmbeddedHost;
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

struct CronSpec {
    minute: [bool; 60],
    hour: [bool; 24],
    dom: [bool; 32],
    month: [bool; 13],
    dow: [bool; 7],
    dom_star: bool,
    dow_star: bool,
}

fn parse_field(field: &str, min: usize, max: usize) -> Option<Vec<usize>> {
    if field.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for part in field.split(',') {
        let mut pieces = part.split('/');
        let base = pieces.next()?;
        let step: usize = match pieces.next() {
            Some(s) => {
                let n = s.parse().ok()?;
                if n < 1 {
                    return None;
                }
                n
            }
            None => 1,
        };
        if pieces.next().is_some() {
            return None;
        }
        let (start, end) = if base == "*" {
            (min, max)
        } else if let Some((a, b)) = base.split_once('-') {
            let a: usize = a.parse().ok()?;
            let b: usize = b.parse().ok()?;
            if a < min || b > max || a > b {
                return None;
            }
            (a, b)
        } else {
            let v: usize = base.parse().ok()?;
            if v < min || v > max {
                return None;
            }
            (v, if part.contains('/') { max } else { v })
        };
        let mut cur = start;
        while cur <= end {
            out.push(cur);
            cur += step;
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

fn parse_cron(expr: &str) -> Option<CronSpec> {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    if fields.len() != 5 {
        return None;
    }
    let m = parse_field(fields[0], 0, 59)?;
    let h = parse_field(fields[1], 0, 23)?;
    let dom = parse_field(fields[2], 1, 31)?;
    let mon = parse_field(fields[3], 1, 12)?;
    let dow = parse_field(fields[4], 0, 7)?;
    let mut spec = CronSpec {
        minute: [false; 60],
        hour: [false; 24],
        dom: [false; 32],
        month: [false; 13],
        dow: [false; 7],
        dom_star: fields[2] == "*",
        dow_star: fields[4] == "*",
    };
    for v in m { spec.minute[v] = true; }
    for v in h { spec.hour[v] = true; }
    for v in dom { spec.dom[v] = true; }
    for v in mon { spec.month[v] = true; }
    for v in dow { spec.dow[v % 7] = true; }
    Some(spec)
}

impl CronSpec {
    fn matches(&self, now: chrono::DateTime<Local>) -> bool {
        if !self.month[now.month() as usize]
            || !self.hour[now.hour() as usize]
            || !self.minute[now.minute() as usize]
        {
            return false;
        }
        let dom_ok = self.dom[now.day() as usize];
        let dow_ok = self.dow[now.weekday().num_days_from_sunday() as usize];
        match (self.dom_star, self.dow_star) {
            (true, true) => true,
            (true, false) => dow_ok,
            (false, true) => dom_ok,
            (false, false) => dom_ok || dow_ok,
        }
    }
}

pub struct RpaSchedulerHandle {
    stopped: Arc<AtomicBool>,
}

impl RpaSchedulerHandle {
    pub fn start(api: Arc<BackendClient>, host: EmbeddedHost) -> Self {
        let stopped = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stopped);
        let _ = thread::Builder::new()
            .name("rpa-cron-scheduler".into())
            .spawn(move || {
                let mut fired: HashMap<String, String> = HashMap::new();
                while !flag.load(Ordering::Acquire) {
                    for _ in 0..100 {
                        if flag.load(Ordering::Acquire) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                    let token = api.token();
                    if token.is_empty() {
                        continue;
                    }
                    let Ok(tasks) = api.list_rpa_tasks() else {
                        continue;
                    };
                    let now = Local::now();
                    let minute_key = now.format("%Y-%m-%dT%H:%M").to_string();
                    fired.retain(|_, v| v == &minute_key);
                    for task in tasks {
                        if !matches!(task.frequency.as_str(), "daily" | "weekly" | "cron") {
                            continue;
                        }
                        if matches!(task.status.as_str(), "running" | "paused") {
                            continue;
                        }
                        let Some(spec) = parse_cron(task.cron_expr.trim()) else {
                            continue;
                        };
                        if !spec.matches(now) || fired.get(&task.id) == Some(&minute_key) {
                            continue;
                        }
                        fired.insert(task.id.clone(), minute_key.clone());
                        if let Ok(task_val) = serde_json::to_value(&task) {
                            let _ = host.invoke(
                                "runRpaTask",
                                json!({ "task": task_val }),
                                &token,
                                "",
                            );
                        }
                    }
                }
            });
        Self { stopped }
    }
}

impl Drop for RpaSchedulerHandle {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
    }
}
