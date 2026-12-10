use super::{auth_routes::AuthUser, AppState};
use crate::browser::WindowBoundsRequest;
use crate::models::ApiResponse;
use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

const COMMAND_LIMIT: usize = 64;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(150);

pub(super) type ApiError = (StatusCode, Json<ApiResponse<Value>>);

pub(super) fn api_error(status: StatusCode, message: impl Into<String>) -> ApiError {
    (status, Json(ApiResponse::err(message)))
}

#[derive(Serialize)]
#[serde(tag = "operation", rename_all = "camelCase")]
pub(super) enum Command {
    Open { id: String, args: Vec<String> },
    BatchOpen { ids: Vec<String> },
    StopOpening { id: String },
    Close { id: String },
    CloseMany { ids: Vec<String> },
    BringToFront { id: String },
    ArrangeCustom { layout: WindowBoundsRequest },
    ArrangeFlexable { ids: Vec<String>, #[serde(rename = "orderBy")] order_by: String },
}

#[derive(Serialize)]
struct CommandFrame {
    request_id: String,
    #[serde(flatten)]
    command: Command,
}

type Reply = Result<Value, String>;

struct Desktop {
    id: String,
    session: String,
    commands: mpsc::Sender<CommandFrame>,
    pending: Mutex<HashMap<String, oneshot::Sender<Reply>>>,
}

#[derive(Clone, Default)]
pub struct DesktopBridge {
    desktops: Arc<Mutex<HashMap<String, Arc<Desktop>>>>,
}

struct CommandStream {
    bridge: DesktopBridge,
    user_id: String,
    desktop_id: String,
    commands: mpsc::Receiver<CommandFrame>,
}

impl Drop for CommandStream {
    fn drop(&mut self) {
        let mut desktops = self.bridge.desktops.lock().unwrap();
        if desktops.get(&self.user_id).is_some_and(|d| d.id == self.desktop_id) {
            if let Some(desktop) = desktops.remove(&self.user_id) {
                desktop.pending.lock().unwrap().clear();
            }
        }
    }
}

struct PendingReply {
    desktop: Arc<Desktop>,
    id: String,
}

impl Drop for PendingReply {
    fn drop(&mut self) {
        self.desktop.pending.lock().unwrap().remove(&self.id);
    }
}

impl DesktopBridge {
    pub(super) async fn call(&self, user_id: &str, command: Command) -> Result<Value, ApiError> {
        let desktop = self.desktops.lock().unwrap().get(user_id).cloned()
            .ok_or_else(|| api_error(StatusCode::SERVICE_UNAVAILABLE, "请先启动桌面客户端并登录当前账号"))?;
        let id = Uuid::new_v4().simple().to_string();
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = desktop.pending.lock().unwrap();
            if pending.len() >= COMMAND_LIMIT {
                return Err(api_error(StatusCode::TOO_MANY_REQUESTS, "桌面端操作过多，请稍后重试"));
            }
            pending.insert(id.clone(), tx);
        }
        let _pending = PendingReply { desktop: desktop.clone(), id: id.clone() };
        if let Err(err) = desktop.commands.try_send(CommandFrame { request_id: id, command }) {
            return Err(match err {
                mpsc::error::TrySendError::Full(_) => {
                    api_error(StatusCode::TOO_MANY_REQUESTS, "桌面端操作过多，请稍后重试")
                }
                mpsc::error::TrySendError::Closed(_) => {
                    api_error(StatusCode::SERVICE_UNAVAILABLE, "桌面端连接已断开")
                }
            });
        }
        match tokio::time::timeout(COMMAND_TIMEOUT, rx).await {
            Ok(Ok(Ok(value))) => Ok(value),
            Ok(Ok(Err(message))) => Err(api_error(StatusCode::CONFLICT, message)),
            Ok(Err(_)) => Err(api_error(StatusCode::SERVICE_UNAVAILABLE, "桌面端连接已断开")),
            Err(_) => Err(api_error(StatusCode::GATEWAY_TIMEOUT, "等待桌面端操作超时")),
        }
    }
}

#[derive(Deserialize)]
pub(super) struct DesktopSnapshot {
    windows: Vec<super::EventOpenedReq>,
}

// The desktop uses a login session. API keys are only for calling the public API.
fn require_session(auth: &AuthUser, headers: &HeaderMap) -> Result<(), ApiError> {
    let bearer = headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok());
    if !bearer.is_some_and(|value| value.starts_with("Bearer ") || value.starts_with("bearer "))
        || auth.is_api_key()
    {
        return Err(api_error(StatusCode::UNAUTHORIZED, "桌面连接需要有效的登录会话"));
    }
    if !auth.has_perm("browser:open") {
        return Err(api_error(StatusCode::FORBIDDEN, "无操作浏览器窗口权限"));
    }
    Ok(())
}

pub(super) async fn connect(
    State(st): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    Json(snapshot): Json<DesktopSnapshot>,
) -> Result<Response, ApiError> {
    require_session(&auth, &headers)?;
    let mut windows: Vec<_> = snapshot.windows.into_iter()
        .filter_map(super::EventOpenedReq::into_running).collect();
    if !windows.is_empty() {
        let ids = windows.iter().map(|window| window.id.clone()).collect::<Vec<_>>();
        let visible: HashSet<_> = st.db.visible_profile_ids(&auth.user, &ids, true)
            .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE, "无法核对桌面窗口权限，请重试连接"))?
            .into_iter().collect();
        windows.retain(|window| visible.contains(&window.id));
    }
    st.browser.sync_external_windows(&auth.user.id, windows).await;

    let id = Uuid::new_v4().simple().to_string();
    let (commands, receiver) = mpsc::channel(COMMAND_LIMIT);
    let desktop = Arc::new(Desktop {
        id: id.clone(),
        session: auth.token,
        commands,
        pending: Mutex::new(HashMap::new()),
    });
    let previous = st.desktop.desktops.lock().unwrap().insert(auth.user.id.clone(), desktop);
    if let Some(previous) = previous {
        previous.pending.lock().unwrap().clear();
    }

    let stream = CommandStream {
        bridge: st.desktop,
        user_id: auth.user.id,
        desktop_id: id.clone(),
        commands: receiver,
    };
    let frames = futures_util::stream::unfold((stream, true), |(mut stream, ready)| async move {
        if ready {
            return Some((Ok::<_, std::convert::Infallible>("{}\n".to_string()), (stream, false)));
        }
        let line = match tokio::time::timeout(Duration::from_secs(15), stream.commands.recv()).await {
            Ok(Some(frame)) => format!("{}\n", serde_json::to_string(&frame).ok()?),
            Ok(None) => return None,
            Err(_) => "{}\n".into(),
        };
        Some((Ok(line), (stream, false)))
    });
    Ok((
        [(header::CONTENT_TYPE.as_str(), "application/x-ndjson"), ("x-desktop-connection-id", &id)],
        Body::from_stream(frames),
    ).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CommandReply {
    connection_id: String,
    request_id: String,
    success: bool,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    error: String,
}

pub(super) async fn reply(
    State(st): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    Json(reply): Json<CommandReply>,
) -> Result<StatusCode, ApiError> {
    require_session(&auth, &headers)?;
    let desktop = st.desktop.desktops.lock().unwrap().get(&auth.user.id).cloned()
        .filter(|desktop| desktop.id == reply.connection_id && desktop.session == auth.token)
        .ok_or_else(|| api_error(StatusCode::CONFLICT, "桌面端连接已失效"))?;
    let pending = desktop.pending.lock().unwrap().remove(&reply.request_id);
    if let Some(pending) = pending {
        let _ = pending.send(if reply.success { Ok(reply.value) } else { Err(reply.error) });
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::Command;
    use crate::browser::WindowBoundsRequest;
    use serde_json::{json, to_value};

    #[test]
    fn arrangement_commands_preserve_the_selected_windows_and_layout() {
        let layout: WindowBoundsRequest = serde_json::from_value(json!({
            "ids": ["qa1"], "type": "diagonal", "startX": 12, "orderBy": "desc"
        }))
        .unwrap();
        let custom = to_value(Command::ArrangeCustom { layout }).unwrap();
        assert_eq!(custom["operation"], "arrangeCustom");
        assert_eq!(custom["layout"]["ids"], json!(["qa1"]));
        assert_eq!(custom["layout"]["startX"], 12);
        assert_eq!(custom["layout"]["orderBy"], "desc");

        let flexable = to_value(Command::ArrangeFlexable {
            ids: vec!["qa2".into()],
            order_by: "desc".into(),
        })
        .unwrap();
        assert_eq!(
            flexable,
            json!({"operation":"arrangeFlexable","ids":["qa2"],"orderBy":"desc"})
        );
    }
}
