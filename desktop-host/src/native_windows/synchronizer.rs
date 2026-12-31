use super::{scroll_sync::ScrollSync, Window};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    io,
};

#[derive(Default)]
pub(super) struct Synchronizer {
    groups: HashMap<String, Group>,
}

struct Group {
    master_id: String,
    follower_ids: Vec<String>,
    paused: bool,
    scroll: Option<ScrollSync>,
    scroll_start_error: Option<String>,
}

impl Synchronizer {
    pub(super) fn master_id(&self, session: &str) -> Option<&str> {
        self.groups
            .get(session)
            .map(|group| group.master_id.as_str())
    }

    pub(super) fn run(
        &mut self,
        method: &str,
        session: &str,
        params: &Value,
        opened: &HashSet<String>,
        entries: &HashMap<String, Window>,
    ) -> io::Result<Value> {
        require_session(session)?;
        match method {
            "nativeSyncStatus" => {
                self.prune(session, opened);
            }
            "nativeStartSync" => {
                let mut group = Group::new(params, opened)?;
                self.groups.remove(session);
                if params["syncScroll"].as_bool() == Some(true) {
                    match group.start_scrolling(entries) {
                        Ok(sync) => group.scroll = Some(sync),
                        Err(error) => group.scroll_start_error = Some(error.to_string()),
                    }
                }
                self.groups.insert(session.to_owned(), group);
            }
            "nativeStopSync" => {
                self.groups.remove(session);
            }
            "nativePauseSync" => {
                let paused = params
                    .as_bool()
                    .or_else(|| params["paused"].as_bool())
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidInput, "缺少分组暂停状态")
                    })?;
                self.prune(session, opened);
                let group = self
                    .groups
                    .get_mut(session)
                    .ok_or_else(|| io::Error::other("分组已结束，请重新选择窗口"))?;
                group.paused = paused;
                if let Some(scroll) = &group.scroll {
                    scroll.pause(paused);
                }
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "不支持的窗口分组操作",
                ))
            }
        }
        Ok(self.status(session))
    }

    pub(super) fn targets(
        &mut self,
        session: &str,
        opened: &HashSet<String>,
    ) -> io::Result<Option<Vec<String>>> {
        require_session(session)?;
        if self.prune(session, opened) {
            // The command started with a group. Do not widen it to all windows
            // if the selected group expired during that command.
            return Err(io::Error::other("分组窗口已关闭，请重新选择窗口"));
        }
        let Some(group) = self.groups.get(session) else {
            return Ok(None);
        };
        if group.paused {
            return Err(io::Error::other("窗口分组已暂停，请恢复后重试"));
        }
        let targets = std::iter::once(group.master_id.clone())
            .chain(group.follower_ids.iter().cloned())
            .collect();
        Ok(Some(targets))
    }

    pub(super) fn reset(&mut self) {
        self.groups.clear();
    }

    /// Return true when a previously active group expired.
    fn prune(&mut self, session: &str, opened: &HashSet<String>) -> bool {
        let Some(group) = self.groups.get_mut(session) else {
            return false;
        };
        group.follower_ids.retain(|id| opened.contains(id));
        if opened.contains(&group.master_id) && !group.follower_ids.is_empty() {
            return false;
        }
        self.groups.remove(session);
        true
    }

    fn status(&self, session: &str) -> Value {
        match self.groups.get(session) {
            Some(group) => json!({
                "active": true,
                "paused": group.paused,
                "masterId": group.master_id,
                "followerIds": group.follower_ids,
                "syncScroll": group.scroll.as_ref().is_some_and(ScrollSync::active),
                "scrollWarning": group.scroll_start_error.clone()
                    .or_else(|| group.scroll.as_ref().and_then(ScrollSync::warning)),
            }),
            None => {
                json!({"active":false,"paused":false,"masterId":"","followerIds":[],"syncScroll":false})
            }
        }
    }
}

impl Group {
    fn new(params: &Value, opened: &HashSet<String>) -> io::Result<Self> {
        let master_id = params["masterId"]
            .as_str()
            .filter(|id| opened.contains(*id))
            .ok_or_else(|| io::Error::other("主控窗口未在当前会话中打开"))?;
        let followers = params["followerIds"]
            .as_array()
            .filter(|ids| !ids.is_empty() && ids.len() < opened.len())
            .ok_or_else(|| io::Error::other("请至少选择一个已打开的被控窗口"))?;
        let mut selected = HashSet::from([master_id]);
        let mut follower_ids = Vec::with_capacity(followers.len());
        for follower in followers {
            let id = follower
                .as_str()
                .filter(|id| opened.contains(*id))
                .ok_or_else(|| io::Error::other("被控窗口未在当前会话中打开"))?;
            if !selected.insert(id) {
                return Err(io::Error::other("分组窗口不能重复"));
            }
            follower_ids.push(id.to_owned());
        }
        Ok(Self {
            master_id: master_id.to_owned(),
            follower_ids,
            paused: false,
            scroll: None,
            scroll_start_error: None,
        })
    }

    fn start_scrolling(&self, entries: &HashMap<String, Window>) -> io::Result<ScrollSync> {
        let targets = std::iter::once(&self.master_id)
            .chain(self.follower_ids.iter())
            .map(|id| {
                let window = entries
                    .get(id)
                    .ok_or_else(|| io::Error::other("同步窗口已关闭"))?;
                if window.http_endpoint.is_empty() {
                    return Err(io::Error::other(format!(
                        "窗口 #{} 未连接 CDP 调试端口，无法启用滚动同步",
                        window.seq
                    )));
                }
                Ok((window.seq, window.http_endpoint.clone()))
            })
            .collect::<io::Result<_>>()?;
        ScrollSync::start(targets)
    }
}

fn require_session(session: &str) -> io::Result<()> {
    if session.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "请先登录桌面客户端",
        ));
    }
    Ok(())
}
