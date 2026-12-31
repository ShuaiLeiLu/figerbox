use super::{tab_urls, Host, Request, Windows};
use crate::{
    cdp_client, tab_control,
    tab_transport::{valid_manual_text, MAX_MANUAL_URLS},
};
use serde_json::{json, Value};
use std::{
    io,
    time::{Duration, Instant},
};

const PREVIEW_LIFETIME: Duration = Duration::from_secs(90);
const SYNC_WORLD: &str = "fingerbox_sync";

#[derive(PartialEq, Eq)]
struct WindowInstance {
    id: String,
    launch_id: Option<String>,
    pid: Option<u32>,
}

struct Target {
    instance: WindowInstance,
    seq: i64,
    http_endpoint: String,
    ws_endpoint: String,
}

enum CdpAction {
    CloseOthers,
    CloseBlank,
    OpenUrls(Vec<String>),
    InsertText { text: String, clear_before: bool },
}

pub(super) struct MasterPreview {
    ticket: String,
    session: String,
    address: String,
    master_id: String,
    scope: Vec<WindowInstance>,
    require_group: bool,
    expires: Instant,
}

impl Target {
    fn collect(windows: &Windows, ids: Vec<String>) -> io::Result<Vec<Self>> {
        ids.into_iter()
            .map(|id| {
                let window = windows
                    .entries
                    .get(&id)
                    .ok_or_else(|| io::Error::other("同步窗口已关闭"))?;
                Ok(Self {
                    instance: WindowInstance {
                        id,
                        launch_id: window.launch_id.clone(),
                        pid: window.pid,
                    },
                    seq: window.seq,
                    http_endpoint: window.http_endpoint.clone(),
                    ws_endpoint: window.ws_endpoint.clone(),
                })
            })
            .collect()
    }
}

pub(super) fn invoke(host: &Host, request: &Request) -> io::Result<Value> {
    match request.method.as_str() {
        "nativePreviewMasterTab" => preview(host, request),
        "nativeApplyMasterTab" => apply(host, request),
        "nativeInsertSyncText" => {
            let actions = text_actions(&request.params)?;
            let targets = selected(host, request)?;
            perform(targets.into_iter().zip(actions.iter().cycle()))
        }
        "nativeManualTabs" => {
            let action = manual_action(&request.params)?;
            let targets = selected(host, request)?;
            perform(targets.into_iter().zip(std::iter::repeat(&action)))
        }
        _ => Err(io::Error::other("不支持的标签页操作")),
    }
}

fn selected(host: &Host, request: &Request) -> io::Result<Vec<Target>> {
    let mut windows = host.windows.lock().unwrap();
    let ids = windows.sync_targets(request)?;
    Target::collect(&windows, ids)
}

fn manual_action(params: &Value) -> io::Result<CdpAction> {
    match params["action"].as_str() {
        Some("close_others") => Ok(CdpAction::CloseOthers),
        Some("close_blank") => Ok(CdpAction::CloseBlank),
        Some("open_urls") if params["openFirstInCurrent"].as_bool() == Some(true) => {
            let urls = tab_urls(params)?;
            if urls.len() > MAX_MANUAL_URLS || urls.iter().any(|url| url.as_str().len() > 4096) {
                return Err(io::Error::other("当前标签页操作每次最多接收 32 个网址"));
            }
            Ok(CdpAction::OpenUrls(
                urls.into_iter().map(|url| url.to_string()).collect(),
            ))
        }
        _ => Err(io::Error::other("不支持的标签页操作")),
    }
}

fn preview(host: &Host, request: &Request) -> io::Result<Value> {
    let require_group = request.params["requireGroup"].as_bool() == Some(true);
    let (master_id, targets) = {
        let mut windows = host.windows.lock().unwrap();
        windows.master_tab_preview = None;
        let ids = windows.sync_targets_in(&request.session, require_group)?;
        if ids.len() < 2 {
            return Err(io::Error::other("需要主控窗口和至少一个目标窗口"));
        }
        let master_id = windows
            .synchronizer
            .master_id(&request.session)
            .or_else(|| {
                request.params["masterId"]
                    .as_str()
                    .filter(|id| !id.is_empty())
            })
            .unwrap_or(&ids[0])
            .to_owned();
        if !ids.contains(&master_id) {
            return Err(io::Error::other("所选主控窗口已关闭，请重新选择"));
        }
        (master_id, Target::collect(&windows, ids)?)
    };
    let master = targets
        .iter()
        .find(|target| target.instance.id == master_id)
        .ok_or_else(|| io::Error::other("未找到主控窗口"))?;
    if master.http_endpoint.is_empty() {
        return Err(io::Error::other("主控窗口未连接 CDP 调试端口"));
    }
    let page = cdp_client::first_page(&master.http_endpoint)?
        .ok_or_else(|| io::Error::other("主控窗口当前没有活动页面"))?;
    let address = page
        .get("url")
        .and_then(Value::as_str)
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
        .ok_or_else(|| io::Error::other("主控窗口当前页不是有效的网页地址"))?
        .to_owned();
    let ticket = tab_control::new_nonce()?;
    let count = targets.len() - 1;
    host.windows.lock().unwrap().master_tab_preview = Some(MasterPreview {
        ticket: ticket.clone(),
        session: request.session.clone(),
        address: address.clone(),
        master_id,
        scope: targets.into_iter().map(|target| target.instance).collect(),
        require_group,
        expires: Instant::now() + PREVIEW_LIFETIME,
    });
    Ok(json!({"address": address, "ticket": ticket, "targets": count}))
}

fn apply(host: &Host, request: &Request) -> io::Result<Value> {
    let (address, targets) = {
        let mut windows = host.windows.lock().unwrap();
        let valid = windows.master_tab_preview.as_ref().is_some_and(|preview| {
            preview.session == request.session
                && request.params["ticket"].as_str() == Some(preview.ticket.as_str())
        });
        if !valid {
            return Err(io::Error::other("找不到本次同步预览，请重新打开"));
        }
        let preview = windows
            .master_tab_preview
            .take()
            .filter(|preview| Instant::now() < preview.expires)
            .ok_or_else(|| io::Error::other("同步预览已过期，请重新打开"))?;
        let ids = windows.sync_targets_in(&request.session, preview.require_group)?;
        let targets = Target::collect(&windows, ids)?;
        if !targets
            .iter()
            .map(|target| &target.instance)
            .eq(preview.scope.iter())
        {
            return Err(io::Error::other("同步窗口已变化，请重新查看范围后确认"));
        }
        let targets: Vec<_> = targets
            .into_iter()
            .filter(|target| target.instance.id != preview.master_id)
            .collect();
        (preview.address, targets)
    };
    let action = CdpAction::OpenUrls(vec![address]);
    perform(targets.into_iter().zip(std::iter::repeat(&action)))
}

fn text_actions(params: &Value) -> io::Result<Vec<CdpAction>> {
    let clear_before = params["clearBefore"].as_bool() == Some(true);
    let invalid = || io::Error::other("请输入有效的普通文本，每条最多 16 KiB");
    let action = |text: &str| {
        if !valid_manual_text(text, clear_before) {
            return Err(invalid());
        }
        Ok(CdpAction::InsertText {
            text: text.to_owned(),
            clear_before,
        })
    };
    match params["mode"].as_str() {
        Some("unified") => {
            let text = params["text"].as_str().ok_or_else(invalid)?;
            Ok(vec![action(text)?])
        }
        Some("diff") => {
            let lines = params["lines"]
                .as_array()
                .filter(|lines| (1..=500).contains(&lines.len()))
                .ok_or_else(|| io::Error::other("请输入 1 至 500 条差异文本"))?;
            let mut bytes = 0usize;
            lines
                .iter()
                .map(|line| {
                    let text = line.as_str().ok_or_else(invalid)?;
                    bytes = bytes.saturating_add(text.len());
                    if bytes > 64 * 1024 {
                        return Err(io::Error::other("批量文本总大小超出限制，请分批发送"));
                    }
                    action(text)
                })
                .collect()
        }
        _ => Err(io::Error::other("不支持的同步文本方式")),
    }
}

fn execute_cdp(target: &Target, action: &CdpAction) -> io::Result<(u32, u32)> {
    if target.http_endpoint.is_empty() {
        return Err(io::Error::other("窗口未连接 CDP 调试端口"));
    }
    match action {
        CdpAction::OpenUrls(urls) => {
            let mut done = 0u32;
            let mut pending = 0u32;
            for (idx, u) in urls.iter().enumerate() {
                let res = if idx == 0 {
                    cdp_client::navigate_page(&target.http_endpoint, u).map(|_| ())
                } else if !target.ws_endpoint.is_empty() {
                    cdp_client::cdp_send(
                        &target.ws_endpoint,
                        "Target.createTarget",
                        json!({ "url": u }),
                        Duration::from_secs(5),
                    )
                    .map(|_| ())
                } else {
                    Err(io::Error::other("缺少 CDP WebSocket 地址"))
                };
                if res.is_ok() {
                    done += 1;
                } else {
                    pending += 1;
                }
            }
            Ok((done, pending))
        }
        CdpAction::CloseOthers | CdpAction::CloseBlank => {
            let pages = cdp_client::list_pages(&target.http_endpoint)?;
            let mut done = 0u32;
            if pages.len() > 1 && !target.ws_endpoint.is_empty() {
                for (idx, page) in pages.iter().enumerate() {
                    let url = page.get("url").and_then(Value::as_str).unwrap_or("");
                    let close = match action {
                        CdpAction::CloseOthers => idx > 0,
                        CdpAction::CloseBlank => {
                            url == "about:blank"
                                || url == "chrome://newtab/"
                                || url == "chrome://new-tab-page/"
                        }
                        _ => false,
                    };
                    if close {
                        if let Some(tid) = page.get("id").and_then(Value::as_str) {
                            if cdp_client::cdp_send(
                                &target.ws_endpoint,
                                "Target.closeTarget",
                                json!({ "targetId": tid }),
                                Duration::from_secs(4),
                            )
                            .is_ok()
                            {
                                done += 1;
                            }
                        }
                    }
                }
            }
            Ok((done, 0))
        }
        CdpAction::InsertText { text, clear_before } => {
            let val_json = serde_json::to_string(text).map_err(io::Error::other)?;
            let prefix = if *clear_before { "\"\"" } else { "(el.value || '')" };
            let script = format!(
                r#"(() => {{
                  const el = (document.activeElement && (document.activeElement.tagName === 'INPUT' || document.activeElement.tagName === 'TEXTAREA' || document.activeElement.isContentEditable))
                    ? document.activeElement
                    : document.querySelector('input:not([type=hidden]),textarea');
                  if (!el) return false;
                  el.focus();
                  const nextVal = {prefix} + {val_json};
                  if ('value' in el) el.value = nextVal;
                  else el.textContent = nextVal;
                  el.dispatchEvent(new Event('input', {{ bubbles: true }}));
                  el.dispatchEvent(new Event('change', {{ bubbles: true }}));
                  return true;
                }})()"#
            );
            cdp_client::eval_isolated_on_page(&target.http_endpoint, SYNC_WORLD, &script)?;
            Ok((1, 0))
        }
    }
}

fn perform<'a>(targets: impl IntoIterator<Item = (Target, &'a CdpAction)>) -> io::Result<Value> {
    let mut confirmed = 0;
    let mut failed = 0;
    let mut completed = 0u32;
    let mut unconfirmed = 0u32;
    let mut first_failure = None;
    for (target, action) in targets {
        match execute_cdp(&target, action) {
            Ok((done, pending)) => {
                confirmed += 1;
                completed = completed.saturating_add(done);
                unconfirmed = unconfirmed.saturating_add(pending);
            }
            Err(error) => {
                failed += 1;
                first_failure.get_or_insert_with(|| format!("窗口 #{}：{error}", target.seq));
            }
        }
    }
    Ok(json!({
        "confirmed": confirmed,
        "failed": failed,
        "completed": completed,
        "unconfirmed": unconfirmed,
        "firstFailure": first_failure
    }))
}
