use http_body_util::Full;
mod bulk_profiles;
mod group_mutations;
mod lookup;
mod metadata;
mod profile_lifecycle;
mod profile_mutations;
mod windows;
use hyper::{
    body::{Bytes, Incoming},
    header,
    server::conn::http1,
    service::service_fn,
    Method, Request, Response, StatusCode,
};
use hyper_util::rt::TokioIo;
use serde_json::{json, Value};
use std::{
    convert::Infallible,
    io,
    net::{IpAddr, Ipv4Addr, TcpListener},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

const DEFAULT_PORT: u16 = 54345;

#[derive(Default)]
struct DesktopSession {
    token: String,
    cache_directory: String,
    generation: u64,
}

pub struct LocalApi {
    host: std::sync::OnceLock<std::sync::Weak<crate::Host>>,
    session: Mutex<DesktopSession>,
    quitting: AtomicBool,
    port: u16,
    error: Mutex<String>,
    logged_in: AtomicBool,
    opened: AtomicUsize,
}

impl LocalApi {
    pub fn start(setting: Option<String>, backend: &str) -> Arc<Self> {
        let port = setting
            .as_deref()
            .map_or(Some(DEFAULT_PORT), |value| value.parse::<u16>().ok());
        let initial = match port {
            None => "INVALID_PORT",
            Some(0) => "DISABLED",
            Some(port) if backend_conflicts(backend, port) => "BACKEND_CONFLICT",
            Some(_) => "STARTING",
        };
        let api = Arc::new(Self {
            host: Default::default(),
            session: Default::default(),
            quitting: AtomicBool::new(false),
            port: port.unwrap_or(DEFAULT_PORT),
            error: Mutex::new(initial.into()),
            logged_in: AtomicBool::new(false),
            opened: AtomicUsize::new(0),
        });
        if initial == "STARTING" {
            let worker = api.clone();
            if let Err(e) = std::thread::Builder::new()
                .name("local-api".into())
                .spawn(move || {
                    if let Err(e) = worker.serve() {
                        *worker.error.lock().unwrap() = e.to_string();
                    }
                })
            {
                *api.error.lock().unwrap() = e.to_string();
            }
        }
        api
    }

    pub fn set_logged_in(&self, value: bool) {
        self.logged_in.store(value, Ordering::Relaxed);
    }

    pub(super) fn attach(&self, host: &Arc<crate::Host>) {
        let _ = self.host.set(Arc::downgrade(host));
    }

    pub(super) fn set_session(&self, token: &str, cache_directory: &str) {
        let mut session = self.session.lock().unwrap();
        if session.token != token {
            if let Some(host) = self.host.get().and_then(|host| host.upgrade()) {
                host.jobs.cancel(&session.token, None);
            }
            session.generation = session.generation.wrapping_add(1);
            token.clone_into(&mut session.token);
        }
        if session.cache_directory != cache_directory {
            cache_directory.clone_into(&mut session.cache_directory);
        }
    }

    pub(super) fn set_quitting(&self, quitting: bool) {
        let _session = self.session.lock().unwrap();
        self.quitting.store(quitting, Ordering::Release);
    }

    pub fn set_opened_count(&self, value: usize) {
        self.opened.store(value, Ordering::Relaxed);
    }

    pub fn status(&self) -> Value {
        let error = self.error.lock().unwrap();
        json!({"port": self.port, "listening": error.is_empty(), "error": *error})
    }

    fn serve(self: &Arc<Self>) -> io::Result<()> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let listener = loop {
                match TcpListener::bind((Ipv4Addr::LOCALHOST, self.port)) {
                    Ok(listener) => break listener,
                    Err(e) if e.kind() == io::ErrorKind::AddrInUse => {
                        *self.error.lock().unwrap() = "EADDRINUSE".into();
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                    Err(e) => return Err(e),
                }
            };
            listener.set_nonblocking(true)?;
            let listener = tokio::net::TcpListener::from_std(listener)?;
            self.error.lock().unwrap().clear();
            let slots = Arc::new(tokio::sync::Semaphore::new(16));
            loop {
                let permit = slots
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(io::Error::other)?;
                let (stream, _) = listener.accept().await?;
                let api = self.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let service = service_fn(move |req| {
                        let api = api.clone();
                        async move { Ok::<_, Infallible>(api.reply(req).await) }
                    });
                    let mut http = http1::Builder::new();
                    http.keep_alive(false)
                        .max_buf_size(8192)
                        .timer(hyper_util::rt::TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(5));
                    let _ = http.serve_connection(TokioIo::new(stream), service).await;
                });
            }
        })
    }

    async fn reply(self: &Arc<Self>, request: Request<Incoming>) -> Response<Full<Bytes>> {
        let host = request
            .headers()
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .unwrap_or("");
        let origin = request.headers().get(header::ORIGIN);
        let local = host == format!("127.0.0.1:{}", self.port)
            || host == format!("localhost:{}", self.port);
        let path = request.uri().path().trim_end_matches('/').to_owned();
        let (code, body) = if !local
            || origin.is_some_and(|o| o.as_bytes() != format!("http://{host}").as_bytes())
            || request
                .headers()
                .get("sec-fetch-site")
                .is_some_and(|v| v == "cross-site")
        {
            (
                StatusCode::FORBIDDEN,
                json!({"success": false, "msg": "仅限本机同源访问"}),
            )
        } else if path == "/mcp" {
            self.handle_mcp(request).await
        } else if !matches!(path.as_str(), "/health" | "/status") {
            windows::route(self, request, path).await
        } else if !matches!(*request.method(), Method::GET | Method::POST | Method::HEAD) {
            (
                StatusCode::METHOD_NOT_ALLOWED,
                json!({"success": false, "msg": "不支持此请求方法"}),
            )
        } else {
            (
                StatusCode::OK,
                json!({"success":true,"data":{"service":"fingerbox-desktop-local-api","compatible":"bitbrowser",
                "port":self.port, "loggedIn":self.logged_in.load(Ordering::Relaxed),
                "openedCount":self.opened.load(Ordering::Relaxed), "capabilities":capabilities()}}),
            )
        };
        Response::builder()
            .status(code)
            .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-store")
            .body(Full::new(Bytes::from(body.to_string())))
            .unwrap()
    }

    async fn handle_mcp(self: &Arc<Self>, request: Request<Incoming>) -> (StatusCode, Value) {
        use http_body_util::{BodyExt, Limited};
        if *request.method() == Method::GET {
            let Some(host) = self.host.get().and_then(|h| h.upgrade()) else {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    json!({ "success": false, "msg": "本机后台尚未就绪" }),
                );
            };
            return (StatusCode::OK, crate::mcp_server::info(&host));
        }
        if *request.method() != Method::POST {
            return (
                StatusCode::METHOD_NOT_ALLOWED,
                json!({ "jsonrpc": "2.0", "id": Value::Null, "error": { "code": -32600, "message": "MCP 仅支持 POST/GET" } }),
            );
        }
        let bearer = request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")))
            .map(str::trim)
            .map(str::to_owned);
        let query = request.uri().query().unwrap_or("").to_owned();
        let mut toolset = crate::mcp_server::Toolset::Full;
        let mut draft_only = false;
        for kv in query.split('&') {
            if let Some((k, v)) = kv.split_once('=') {
                if k == "toolset" {
                    toolset = crate::mcp_server::Toolset::parse(Some(v));
                } else if k == "draftOnly" && matches!(v, "1" | "true" | "yes") {
                    draft_only = true;
                }
            }
        }
        let Ok(collected) = Limited::new(request.into_body(), 2 * 1024 * 1024).collect().await else {
            return (
                StatusCode::BAD_REQUEST,
                json!({ "jsonrpc": "2.0", "id": Value::Null, "error": { "code": -32700, "message": "请求体读取失败或过大" } }),
            );
        };
        let bytes = collected.to_bytes();
        let Ok(msg) = serde_json::from_slice::<Value>(&bytes) else {
            return (
                StatusCode::BAD_REQUEST,
                json!({ "jsonrpc": "2.0", "id": Value::Null, "error": { "code": -32700, "message": "无效的 JSON-RPC 请求体" } }),
            );
        };
        let Some(host) = self.host.get().and_then(|h| h.upgrade()) else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                json!({ "jsonrpc": "2.0", "id": msg.get("id").cloned().unwrap_or(Value::Null), "error": { "code": -32000, "message": "本机后台尚未就绪" } }),
            );
        };
        match crate::agent_store::verify_mcp_bearer_token(&host.data_dir, bearer.as_deref()) {
            Ok(Some((tok_ts, tok_draft))) => {
                // Scoped token can only restrict permissions (never escalate beyond requested toolset).
                let allowed_ts = crate::mcp_server::Toolset::parse(Some(&tok_ts));
                toolset = match (toolset, allowed_ts) {
                    (crate::mcp_server::Toolset::Safe, _) | (_, crate::mcp_server::Toolset::Safe) => {
                        crate::mcp_server::Toolset::Safe
                    }
                    (crate::mcp_server::Toolset::Core, _) | (_, crate::mcp_server::Toolset::Core) => {
                        crate::mcp_server::Toolset::Core
                    }
                    _ => crate::mcp_server::Toolset::Full,
                };
                if tok_draft {
                    draft_only = true;
                }
            }
            Ok(None) => {}
            Err(reason) => {
                return (
                    StatusCode::UNAUTHORIZED,
                    json!({
                        "jsonrpc": "2.0",
                        "id": msg.get("id").cloned().unwrap_or(Value::Null),
                        "error": { "code": -32001, "message": reason }
                    }),
                );
            }
        }
        let (session, cache_dir) = {
            let cur = self.session.lock().unwrap();
            (cur.token.clone(), cur.cache_directory.clone())
        };
        match tokio::task::spawn_blocking(move || {
            crate::mcp_server::handle_jsonrpc_with_options(
                &host, &session, &cache_dir, msg, toolset, draft_only,
            )
        })
        .await
        {
            Ok(Some(reply)) => (StatusCode::OK, reply),
            Ok(None) => (StatusCode::ACCEPTED, json!({})),
            Err(err) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "jsonrpc": "2.0", "id": Value::Null, "error": { "code": -32603, "message": format!("MCP 执行线程异常: {err}") } }),
            ),
        }
    }
}

fn backend_conflicts(backend: &str, port: u16) -> bool {
    let Ok(url) = reqwest::Url::parse(backend) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https") || url.port_or_known_default() != Some(port) {
        return false;
    }
    url.host_str().is_some_and(|host| {
        host.trim_end_matches('.').eq_ignore_ascii_case("localhost")
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|address| address.to_canonical().is_loopback())
    })
}

fn capabilities() -> &'static [&'static str] {
    &[
        "health",
        "status",
        "browser/opened",
        "browser/list",
        "browser/detail",
        "browser/add",
        "browser/update",
        "browser/batch-add",
        "browser/import",
        "browser/clone",
        "browser/group/update",
        "browser/remark/update",
        "browser/remark/batch",
        "browser/favorite",
        "browser/delete",
        "browser/delete/ids",
        "browser/recycle",
        "recycle/list",
        "recycle/recover",
        "recycle/recover/all",
        "recycle/delete",
        "recycle/delete/all",
        "group/list",
        "group/detail",
        "group/add",
        "group/edit",
        "group/delete",
        "group/delete/ids",
        "proxy/list",
        "kernel/status",
        "browser/pids",
        "browser/pids/all",
        "browser/pids/alive",
        "browser/open",
        "browser/batch-open",
        "browser/stop-opening",
        "browser/close",
        "browser/close/byseqs",
        "browser/close/all",
        "cache/clear",
        "cache/clear/exceptExtensions",
        "cookies/clear",
        "checkagent",
        "browser/bring-to-front",
        "windowbounds",
        "windowbounds/flexable",
        "mcp",
    ]
}
