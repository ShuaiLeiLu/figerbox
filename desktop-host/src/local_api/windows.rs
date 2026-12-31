use super::{DesktopSession, LocalApi};
use crate::{native_windows, Host, Request as HostRequest};
use http_body_util::{BodyExt, Limited};
use hyper::{body::Incoming, header, HeaderMap, Method, Request, StatusCode};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    sync::{atomic::Ordering, Arc, MutexGuard},
};

pub(super) type Error = (StatusCode, String);

fn denied(message: &str) -> Error {
    (StatusCode::FORBIDDEN, message.into())
}
pub(super) fn unavailable() -> Error {
    (StatusCode::BAD_GATEWAY, "无法核对服务端窗口状态".into())
}

fn active_session<'a>(
    api: &'a LocalApi,
    token: &str,
    generation: u64,
) -> Result<MutexGuard<'a, DesktopSession>, Error> {
    let current = api.session.lock().unwrap();
    if current.token != token
        || current.generation != generation
        || api.quitting.load(Ordering::Acquire)
    {
        return Err(denied("桌面正在退出或登录会话已切换"));
    }
    Ok(current)
}

fn remote(host: &Host, path: &str, auth: &HeaderMap) -> Result<Value, Error> {
    fetch_from_backend(host, path, auth, None, "无权读取运行窗口")
}

pub(super) fn fetch_from_backend(
    host: &Host,
    path: &str,
    auth: &HeaderMap,
    body: Option<&Value>,
    denied_message: &str,
) -> Result<Value, Error> {
    use std::io::Read;
    let url = format!("{}{path}", host.backend);
    let request = match body {
        Some(body) => host.client.post(url).json(body),
        None => host.client.get(url),
    };
    let response = request
        .headers(auth.clone())
        .send()
        .map_err(|_| unavailable())?;
    let status = response.status();
    if status == StatusCode::UNAUTHORIZED {
        return Err((status, "调用凭证无效".into()));
    }
    if status == StatusCode::FORBIDDEN {
        return Err(denied(denied_message));
    }
    if matches!(status, StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY) {
        return Err((StatusCode::BAD_REQUEST, "服务端拒绝了请求参数，请核对输入".into()));
    }
    if status == StatusCode::CONFLICT {
        return Err((status, "请求与当前资料状态或窗口额度冲突".into()));
    }
    if status == StatusCode::NOT_FOUND {
        if response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .is_some_and(|value| value.as_bytes().starts_with(b"application/json"))
        {
            return Err((status, "所请求的资料不存在或无权访问".into()));
        }
        return Err((StatusCode::BAD_GATEWAY, "服务端尚未提供所需接口，请升级服务端后重试".into()));
    }
    if !status.is_success() {
        return Err(unavailable());
    }
    const MAX_RESPONSE: u64 = 64 * 1024 * 1024;
    let mut bytes = Vec::new();
    response.take(MAX_RESPONSE + 1).read_to_end(&mut bytes).map_err(|_| unavailable())?;
    if bytes.len() as u64 > MAX_RESPONSE {
        return Err((StatusCode::BAD_GATEWAY, "服务端响应过大，请缩小分页范围".into()));
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
    if value["success"] != true {
        return Err(denied(denied_message));
    }
    Ok(value["data"].clone())
}

fn handle_request(
    api: &LocalApi,
    mut auth: HeaderMap,
    path: &str,
    body: Value,
) -> Result<Value, Error> {
    let (session, generation) = {
        let current = api.session.lock().unwrap();
        (current.token.clone(), current.generation)
    };
    if session.is_empty() {
        return Err((StatusCode::UNAUTHORIZED, "请先登录桌面客户端".into()));
    }
    drop(active_session(api, &session, generation)?);
    let host = api
        .host
        .get()
        .and_then(|h| h.upgrade())
        .ok_or_else(unavailable)?;
    let mut desktop_auth = HeaderMap::new();
    desktop_auth.insert(
        header::AUTHORIZATION,
        format!("Bearer {session}")
            .parse()
            .map_err(|_| denied("桌面凭证无效"))?,
    );
    let has_caller_credential = !auth.is_empty();
    if !has_caller_credential {
        auth = desktop_auth.clone();
    }
    if auth != desktop_auth {
        let caller = remote(&host, "/auth/me", &auth)?;
        let desktop = remote(&host, "/auth/me", &desktop_auth)?;
        if caller["id"].as_str().filter(|id| !id.is_empty()).is_none()
            || caller["id"] != desktop["id"]
        {
            return Err(denied("此凭证与当前桌面账号不匹配"));
        }
    } else if matches!(path, "/checkagent" | "/kernel/status") {
        remote(&host, "/auth/me", &auth)?;
    }
    if matches!(path, "/browser/list" | "/browser/detail" | "/group/list" | "/kernel/status") {
        let data = super::metadata::read(&host, &session, &auth, path, &body)?;
        drop(active_session(api, &session, generation)?);
        return Ok(data);
    }
    if super::lookup::ROUTES.contains(&path) {
        let data = super::lookup::read(&host, &auth, path, &body)?;
        drop(active_session(api, &session, generation)?);
        return Ok(data);
    }
    if matches!(path, "/group/add" | "/group/edit" | "/group/delete" | "/group/delete/ids") {
        let _current = active_session(api, &session, generation)?;
        return super::group_mutations::run(&host, &auth, path, &body);
    }
    if matches!(path, "/browser/batch-add" | "/browser/import") {
        let _current = active_session(api, &session, generation)?;
        return super::bulk_profiles::run(&host, &auth, path, &body);
    }
    if path == "/recycle/list" {
        let data = super::profile_lifecycle::run(&host, &auth, path, &body)?;
        drop(active_session(api, &session, generation)?);
        return Ok(data);
    }
    if super::profile_lifecycle::ROUTES.contains(&path) {
        let _current = active_session(api, &session, generation)?;
        return super::profile_lifecycle::run(&host, &auth, path, &body);
    }
    if matches!(path, "/browser/delete" | "/browser/delete/ids" | "/recycle/delete" | "/recycle/delete/all") {
        let current = active_session(api, &session, generation)?;
        return delete_profiles(&host, &auth, session, &current.cache_directory, path, &body);
    }
    if matches!(
        path,
        "/browser/add"
            | "/browser/update"
            | "/browser/clone"
            | "/browser/group/update"
            | "/browser/remark/update"
            | "/browser/remark/batch"
            | "/browser/favorite"
    ) {
        let _current = active_session(api, &session, generation)?;
        return super::profile_mutations::write(&host, &auth, path, body);
    }
    if matches!(path, "/cache/clear" | "/cache/clear/exceptExtensions" | "/cookies/clear") {
        return clear_profiles(
            api,
            &host,
            session,
            generation,
            (auth != desktop_auth).then_some(&auth),
            path,
            &body,
        );
    }
    if path == "/browser/batch-open" {
        return batch_open(
            api,
            &host,
            session,
            generation,
            has_caller_credential.then_some(&auth),
            &body,
        );
    }
    if path == "/browser/stop-opening" {
        let id = body["id"]
            .as_str()
            .filter(|id| id.len() <= 128 && fingerbox_host::profile_selection::valid_id(id))
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "窗口 ID 无效".into()))?;
        let selection = json!({"ids":[id]});
        for credential in std::iter::once(&auth).chain((auth != desktop_auth).then_some(&desktop_auth)) {
            let receipt = fetch_from_backend(
                &host,
                "/browser/close/authorize",
                credential,
                Some(&selection),
                "无权取消所选窗口的启动",
            )?;
            if receipt["ids"] != selection["ids"] {
                return Err(denied("无权取消所选窗口的启动"));
            }
        }
        let _current = active_session(api, &session, generation)?;
        host.jobs.cancel(&session, Some(id));
        return Ok(Value::Null);
    }
    if path == "/browser/open" {
        let id = body["id"]
            .as_str()
            .filter(|id| fingerbox_host::profile_selection::valid_id(id))
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "窗口 ID 无效".into()))?;
        if auth != desktop_auth {
            let response = host
                .client
                .post(format!("{}/browser/open/authorize", host.backend))
                .headers(auth)
                .json(&json!({"id":id}))
                .send()
                .map_err(|_| unavailable())?;
            if !response.status().is_success() {
                return Err(denied("调用凭证无权启动该窗口"));
            }
            let receipt: Value = response.json().map_err(|_| unavailable())?;
            if receipt["success"] != true || receipt["data"]["id"].as_str() != Some(id) {
                return Err(denied("未确认调用凭证的窗口权限"));
            }
        }
        let current = active_session(api, &session, generation)?;
        let request = HostRequest {
            id: String::new(),
            method: "nativeQueueOpen".into(),
            params: json!({"ids":[id],"chosenCacheDir":current.cache_directory,"args":body["args"]}),
            session,
            logged_in: true,
            cache_grant: String::new(),
        };
        let queued = native_windows::queue::dispatch(&host, &request)
            .map_err(|err| (StatusCode::BAD_REQUEST, err.to_string()))?;
        drop(current);
        let ticket = queued["ticket"].as_str().ok_or_else(unavailable)?;
        let result = host.jobs.wait_for_one(&request.session, ticket);
        drop(active_session(api, &request.session, generation)?);
        return result.map_err(|err| (StatusCode::BAD_REQUEST, err.to_string()));
    }
    if path == "/checkagent" {
        drop(active_session(api, &session, generation)?);
        let data = crate::proxy_check::check(&host.data_dir, body)
            .map_err(|err| (StatusCode::BAD_REQUEST, err.to_string()))?;
        drop(active_session(api, &session, generation)?);
        return Ok(data);
    }
    if path == "/browser/close/all" {
        let _ = native_windows::restore_session_windows(&host, &session, None);
        let _current = active_session(api, &session, generation)?;
        return native_windows::local_close_all(&host, &session, |ids| {
            let receipt: Value = host
                .client
                .post(format!("{}/browser/close/authorize", host.backend))
                .headers(auth)
                .json(&json!({"ids":ids}))
                .send()
                .and_then(|r| r.error_for_status())
                .and_then(|r| r.json())
                .map_err(|_| std::io::Error::other("未能确认本次关闭权限"))?;
            if receipt["success"] != true {
                return Err(std::io::Error::other("未能确认本次关闭权限"));
            }
            Ok(serde_json::from_value(receipt["data"]["ids"].clone())?)
        })
        .map_err(|err| (StatusCode::CONFLICT, err.to_string()));
    }
    let allowed = remote(&host, "/browser/opened/list", &auth)?;
    let allowed: HashSet<_> = allowed
        .as_array()
        .ok_or_else(unavailable)?
        .iter()
        .filter_map(|v| Some((v["id"].as_str()?, v["pid"].as_u64()?)))
        .collect();
    let mut request = HostRequest {
        id: String::new(),
        method: "nativeListOpened".into(),
        params: Value::Null,
        session: session.clone(),
        logged_in: true,
        cache_grant: String::new(),
    };
    let action = match path {
        "/windowbounds" => Some("arrangeCustom"),
        "/windowbounds/flexable" => Some("arrangeFlexable"),
        "/browser/bring-to-front" => Some("nativeBringToFront"),
        "/browser/close" => Some("nativeCloseWindow"),
        "/browser/close/byseqs" => Some("closeBySequences"),
        _ => None,
    };
    if let Some(action) = action {
        let _current = active_session(api, &session, generation)?;
        if matches!(action, "nativeBringToFront" | "nativeCloseWindow")
            && !body["id"]
                .as_str()
                .is_some_and(fingerbox_host::profile_selection::valid_id)
        {
            return Err((StatusCode::BAD_REQUEST, "缺少窗口 id".into()));
        }
        if action == "arrangeFlexable" && body["ids"].as_array().is_some_and(Vec::is_empty) {
            return Ok(json!({"arranged":0}));
        }
        request.method = action.into();
        request.params = body;
        return native_windows::local_window_action(&host, &request, |id, pid| {
            allowed.contains(&(id, u64::from(pid)))
        })
        .map_err(|err| (StatusCode::BAD_REQUEST, err.to_string()));
    }
    #[derive(serde::Deserialize)]
    struct Selection {
        #[serde(default)]
        ids: HashSet<String>,
    }
    let Selection { ids } = serde_json::from_value(body)
        .map_err(|_| (StatusCode::BAD_REQUEST, "请选择有效的窗口".into()))?;
    let local = native_windows::invoke(&host, &request).map_err(|_| unavailable())?;
    let selected = local["windows"]
        .as_array()
        .ok_or_else(unavailable)?
        .iter()
        .filter(|item| {
            item["id"]
                .as_str()
                .zip(item["pid"].as_u64())
                .is_some_and(|(id, pid)| {
                    allowed.contains(&(id, pid)) && (path != "/browser/pids" || ids.contains(id))
                })
        });
    drop(active_session(api, &session, generation)?);
    if path == "/browser/opened" {
        return Ok(Value::Array(selected.cloned().collect()));
    }
    Ok(Value::Object(
        selected
            .map(|item| (item["id"].as_str().unwrap().to_owned(), item["pid"].clone()))
            .collect(),
    ))
}

fn clear_profiles(
    api: &LocalApi,
    host: &Host,
    session: String,
    generation: u64,
    caller: Option<&HeaderMap>,
    path: &str,
    body: &Value,
) -> Result<Value, Error> {
    let Some(input) = body["ids"].as_array() else {
        return Ok(json!([]));
    };
    let mut requested = HashSet::with_capacity(input.len());
    let mut ids = Vec::with_capacity(input.len());
    for id in input {
        let id = id.as_str()
            .filter(|id| fingerbox_host::profile_selection::valid_id(id))
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "窗口 ID 无效".into()))?;
        if requested.insert(id.to_owned()) {
            ids.push(id.to_owned());
        }
    }
    let cookie_only = path == "/cookies/clear";
    if let Some(auth) = caller.filter(|_| !ids.is_empty()) {
        let plan = if cookie_only { "/browser/cookies/clear-plan" } else { "/cache/clear/plan" };
        let result = fetch_from_backend(host, plan, auth, Some(&json!({"ids":ids})), "无权清理所选窗口")?;
        let allowed: Vec<String> = serde_json::from_value(result["ids"].clone()).map_err(|_| unavailable())?;
        let mut selected = HashSet::with_capacity(allowed.len());
        if allowed.into_iter().any(|id| !requested.contains(&id) || !selected.insert(id)) {
            return Err(unavailable());
        }
        ids.retain(|id| selected.contains(id));
    }
    let current = active_session(api, &session, generation)?;
    if ids.is_empty() {
        return Ok(json!([]));
    }
    let request = HostRequest {
        id: String::new(),
        method: if cookie_only { "clearCookies" } else { "clearCache" }.into(),
        params: json!({"ids":ids,"chosenCacheDir":current.cache_directory,
            "exceptExtensions":path == "/cache/clear/exceptExtensions"}),
        session,
        logged_in: true,
        cache_grant: String::new(),
    };
    let result = host.clear_local_profiles(&request)
        .map_err(|err| (StatusCode::CONFLICT, err.to_string()))?;
    result.get("ids").filter(|value| value.is_array()).cloned().ok_or_else(unavailable)
}

fn batch_open(
    api: &LocalApi,
    host: &Arc<Host>,
    session: String,
    generation: u64,
    caller_auth: Option<&HeaderMap>,
    body: &Value,
) -> Result<Value, Error> {
    let input = body["ids"]
        .as_array()
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "窗口 ids 必须为数组".into()))?;
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    for entry in input {
        let id = entry
            .as_str()
            .filter(|id| id.len() <= 128 && fingerbox_host::profile_selection::valid_id(id))
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "窗口 ID 无效".into()))?;
        if seen.insert(id) {
            ids.push(id.to_owned());
        }
    }
    if let Some(auth) = caller_auth.filter(|_| !ids.is_empty()) {
        let receipt = fetch_from_backend(
            host,
            "/browser/batch-open/authorize",
            auth,
            Some(&json!({"ids": &ids})),
            "调用凭证无权启动所选窗口",
        )?;
        let allowed: Vec<String> =
            serde_json::from_value(receipt["ids"].clone()).map_err(|_| unavailable())?;
        let mut requested = ids.iter();
        if !allowed.iter().all(|id| requested.any(|requested| requested == id)) {
            return Err(unavailable());
        }
        if allowed.is_empty() {
            return Err(denied("调用凭证无权启动所选窗口"));
        }
        ids = allowed;
    }
    let interval = native_windows::queue::batch_interval_ms(host, &session, ids.len())
        .unwrap_or(native_windows::queue::DEFAULT_BATCH_INTERVAL_MS);
    // A session update and queue submission share this lock so no old batch
    // can be inserted after the update has cancelled its predecessor jobs.
    let current = active_session(api, &session, generation)?;
    if !ids.is_empty() {
        let request = HostRequest {
            id: String::new(),
            method: "nativeQueueOpen".into(),
            params: json!({"chosenCacheDir":current.cache_directory}),
            session,
            logged_in: true,
            cache_grant: String::new(),
        };
        native_windows::queue::enqueue_local_batch(host, &request, ids, interval)
            .map_err(|err| (StatusCode::BAD_REQUEST, err.to_string()))?;
    }
    Ok(json!({}))
}

fn delete_profiles(
    host: &Host,
    auth: &HeaderMap,
    session: String,
    cache_directory: &str,
    path: &str,
    body: &Value,
) -> Result<Value, Error> {
    let invalid = || (StatusCode::BAD_REQUEST, "请选择有效的窗口".into());
    let (method, ids) = match path {
        "/browser/delete" => (
            "deleteProfiles",
            vec![body["id"].as_str().ok_or_else(invalid)?.to_owned()],
        ),
        "/browser/delete/ids" | "/recycle/delete" => {
            let ids = serde_json::from_value(body["ids"].clone()).map_err(|_| invalid())?;
            let method = if path == "/recycle/delete" { "deleteRecycledProfiles" } else { "deleteProfiles" };
            (method, ids)
        }
        "/recycle/delete/all" => ("emptyRecycleBin", Vec::new()),
        _ => return Err((StatusCode::NOT_FOUND, "未支持此删除操作".into())),
    };
    if ids.iter().any(|id| id.len() > 128 || !fingerbox_host::profile_selection::valid_id(id)) {
        return Err(invalid());
    }
    let request = HostRequest {
        id: String::new(),
        method: method.into(),
        params: json!({"ids":ids,"chosenCacheDir":cache_directory}),
        session,
        logged_in: true,
        cache_grant: String::new(),
    };
    let receipt = crate::delete_profiles::run_with_service(host, &request, |endpoint, payload| {
        fetch_from_backend(host, endpoint, auth, Some(&payload), "无权删除所选窗口或窗口仍在运行")
            .map_err(|(status, message)| std::io::Error::other(crate::ServiceResponseError { status, message }))
    })
    .map_err(|err| {
        let status = err.get_ref()
            .and_then(|source| source.downcast_ref::<crate::ServiceResponseError>())
            .map_or(StatusCode::CONFLICT, |source| source.status);
        (status, err.to_string())
    })?;
    let deleted = receipt["ids"].as_array().ok_or_else(unavailable)?;
    if path == "/browser/delete" && deleted.is_empty() {
        return Err(denied("窗口不存在或无权删除"));
    }
    let mut data = if path.starts_with("/recycle/") {
        json!({"ids":deleted,"count":deleted.len()})
    } else if body["includeDeletedIds"] == true && path == "/browser/delete/ids" {
        json!({"ids":deleted})
    } else {
        Value::Null
    };
    if let Some(warning) = receipt["cacheWarning"].as_str() {
        data["cacheWarning"] = json!(warning);
    }
    Ok(data)
}

pub(super) async fn route(
    api: &Arc<LocalApi>,
    req: Request<Incoming>,
    path: String,
) -> (StatusCode, Value) {
    let failure = |status, message: &str| (status, json!({"success":false,"msg":message}));
    if !super::capabilities().contains(&path.trim_start_matches('/')) {
        return failure(StatusCode::NOT_FOUND, "未支持此本机接口");
    }
    let takes_body = !matches!(
        path.as_str(),
        "/browser/opened" | "/browser/pids/all" | "/browser/pids/alive" | "/kernel/status"
    );
    if req.method() != Method::POST && !(req.method() == Method::GET && !takes_body) {
        return failure(StatusCode::METHOD_NOT_ALLOWED, "不支持此请求方法");
    }
    let mut auth = HeaderMap::new();
    for key in [
        header::AUTHORIZATION,
        header::HeaderName::from_static("x-api-key"),
    ] {
        for value in req.headers().get_all(&key) {
            if !auth.is_empty() || value.as_bytes().is_empty() {
                return failure(StatusCode::BAD_REQUEST, "请提供单一有效凭证");
            }
            auth.insert(key.clone(), value.clone());
        }
    }
    let mut body = json!({});
    if takes_body {
        let Ok(Ok(data)) = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            Limited::new(req.into_body(), 1024 * 1024).collect(),
        )
        .await
        else {
            return failure(StatusCode::BAD_REQUEST, "请求内容过大或不完整");
        };
        let bytes = data.to_bytes();
        if !bytes.is_empty() {
            match serde_json::from_slice(&bytes) {
                Ok(value @ Value::Object(_)) => body = value,
                _ => return failure(StatusCode::BAD_REQUEST, "请求参数必须为 JSON 对象"),
            }
        }
    }
    let api = api.clone();
    match tokio::task::spawn_blocking(move || handle_request(&api, auth, &path, body)).await {
        Ok(Ok(data)) => (StatusCode::OK, json!({"success":true,"data":data})),
        Ok(Err((status, message))) => failure(status, &message),
        Err(_) => failure(StatusCode::INTERNAL_SERVER_ERROR, "无法读取本机窗口状态"),
    }
}
