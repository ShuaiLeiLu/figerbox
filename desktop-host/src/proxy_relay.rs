use base64::{engine::general_purpose::STANDARD, Engine};
use fingerbox_host::native_launch::{NativeProxy, ProxyCredentials, Scheme};
use http_body_util::{combinators::UnsyncBoxBody, BodyExt, Full};
use hyper::{
    body::{Bytes, Incoming},
    client::conn::http1 as client_http,
    header::{self, HeaderName, HeaderValue},
    server::conn::http1 as server_http,
    service::service_fn,
    upgrade::{self, OnUpgrade},
    HeaderMap, Method, Request, Response, StatusCode, Uri, Version,
};
use hyper_util::{
    client::legacy::connect::proxy::{SocksV5, Tunnel},
    rt::{TokioIo, TokioTimer},
};
use std::{
    convert::Infallible,
    future::Future,
    io,
    net::{Ipv4Addr, TcpListener as StdListener},
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, OnceLock,
    },
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{self as async_io, AsyncRead, AsyncWrite},
    net::{TcpListener, TcpStream},
    sync::{Notify, OwnedSemaphorePermit, Semaphore},
    time::timeout,
};
use tower_service::Service;

type Body = UnsyncBoxBody<Bytes, hyper::Error>;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Single process-wide lightweight Tokio runtime shared by all proxy relays and SSH tunnels.
/// Eliminates spawning a dedicated OS thread + event loop per opened browser window.
fn shared_relay_runtime() -> io::Result<&'static tokio::runtime::Runtime> {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    if let Some(rt) = RT.get() {
        return Ok(rt);
    }
    let built = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("fb-proxy-io")
        .thread_stack_size(512 * 1024)
        .enable_all()
        .build()?;
    let _ = RT.set(built);
    Ok(RT.get().expect("shared relay runtime initialized"))
}

pub(super) struct SshTunnel {
    port: u16,
    stopped: Arc<AtomicBool>,
    shutdown: Arc<Notify>,
}

impl SshTunnel {
    pub(super) fn start(
        proxy: &NativeProxy,
        credentials: Option<&ProxyCredentials>,
        cancelled: &dyn Fn() -> bool,
    ) -> io::Result<Self> {
        if let Some(credentials) = credentials {
            credentials
                .validate(&proxy.scheme)
                .map_err(io::Error::other)?;
        }
        let address: Uri = proxy.to_string().parse().map_err(io::Error::other)?;
        let config = crate::proxy::ProxyConfig {
            proxy_type: "ssh".into(),
            host: address
                .host()
                .ok_or_else(|| io::Error::other("缺少 SSH 主机"))?
                .to_owned(),
            port: proxy.port.get(),
            username: credentials.map_or_else(String::new, |value| value.username.clone()),
            password: String::new(),
        };
        let rt = shared_relay_runtime()?;
        let stopped = Arc::new(AtomicBool::new(false));
        let shutdown = Arc::new(Notify::new());
        let worker = Arc::clone(&stopped);
        let worker_notify = Arc::clone(&shutdown);
        let (ready, result) = std::sync::mpsc::sync_channel(1);
        rt.spawn(async move {
            let interval = Duration::from_millis(100);
            let mut open = Box::pin(timeout(
                CONNECT_TIMEOUT,
                crate::proxy::spawn_ssh_socks5_tunnel(&config),
            ));
            let (port, mut process) = loop {
                if worker.load(Ordering::Acquire) {
                    worker.store(true, Ordering::Release);
                    return;
                }
                let Ok(state) = timeout(interval, open.as_mut()).await else {
                    continue;
                };
                match state {
                    Ok(Ok(tunnel)) => break tunnel,
                    Ok(Err(err)) => {
                        let _ = ready.send(Err(io::Error::other(err)));
                        worker.store(true, Ordering::Release);
                        return;
                    }
                    Err(_) => {
                        let _ = ready.send(Err(io::Error::other("等待 SSH 隧道超时")));
                        worker.store(true, Ordering::Release);
                        return;
                    }
                }
            };
            if ready.send(Ok(port)).is_ok() {
                tokio::select! {
                    _ = worker_notify.notified() => {}
                    _ = process.wait() => {}
                }
            }
            let _ = process.kill().await;
            worker.store(true, Ordering::Release);
        });
        loop {
            if cancelled() {
                stopped.store(true, Ordering::Release);
                shutdown.notify_waiters();
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "已取消 SSH 启动",
                ));
            }
            match result.recv_timeout(Duration::from_millis(100)) {
                Ok(port) => {
                    return Ok(Self {
                        port: port?,
                        stopped,
                        shutdown,
                    })
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => (),
                Err(_) => return Err(io::Error::other("本机 SSH 后台已退出")),
            }
        }
    }

    pub(crate) fn url(&self) -> String {
        format!("socks5://127.0.0.1:{}", self.port)
    }

    pub(super) fn port(&self) -> u16 {
        self.port
    }

    pub(super) fn running(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
    }
}

impl Drop for SshTunnel {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        self.shutdown.notify_waiters();
    }
}

/// One loopback listener per launched browser, multiplexed onto the shared Tokio runtime.
pub(crate) struct Relay {
    port: u16,
    shutdown: Arc<Notify>,
    task: tokio::task::JoinHandle<()>,
}

impl Relay {
    #[allow(dead_code)]
    pub(crate) fn start(proxy: &NativeProxy, credentials: ProxyCredentials) -> io::Result<Self> {
        Self::start_with_pre_proxy(proxy, Some(credentials), None)
    }

    pub(super) fn start_with_pre_proxy(
        proxy: &NativeProxy,
        credentials: Option<ProxyCredentials>,
        pre_proxy: Option<crate::pre_proxy::PreProxyConfig>,
    ) -> io::Result<Self> {
        if let Some(ref creds) = credentials {
            creds.validate(&proxy.scheme).map_err(io::Error::other)?;
        }
        let tls = if proxy.scheme == Scheme::Https {
            let mut root_store = rustls::RootCertStore::empty();
            root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            #[allow(deprecated)] // Intentional: pure-Rust ring avoids CMake/C++ aws-lc build deps
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let cfg = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_root_certificates(root_store)
            .with_no_client_auth();
            Some(tokio_rustls::TlsConnector::from(Arc::new(cfg)))
        } else {
            None
        };
        let address: Uri = proxy.to_string().parse().map_err(io::Error::other)?;
        let active_pre = pre_proxy.filter(|p| {
            address
                .host()
                .is_some_and(|h| p.is_active_for_target(h))
        });
        let upstream = match proxy.scheme {
            Scheme::Socks5 => {
                let base = SocksV5::new(address, Connector { tls: None, pre_proxy: active_pre });
                let socks = match credentials {
                    Some(c) => base.with_auth(c.username, c.password),
                    None => base,
                };
                Upstream::Socks(socks)
            }
            Scheme::Http | Scheme::Https => {
                let auth = match credentials {
                    Some(c) => {
                        let encoded = STANDARD.encode(format!("{}:{}", c.username, c.password));
                        let mut h = HeaderValue::from_str(&format!("Basic {encoded}"))
                            .map_err(io::Error::other)?;
                        h.set_sensitive(true);
                        Some(h)
                    }
                    None => None,
                };
                Upstream::Http {
                    address,
                    connector: Connector { tls, pre_proxy: active_pre },
                    auth,
                }
            }
            Scheme::Ssh => return Err(io::Error::other("SSH 需要使用本机隧道")),
        };
        let listener = StdListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let rt = shared_relay_runtime()?;
        let listener = {
            let _entered = rt.enter();
            TcpListener::from_std(listener)?
        };
        let shutdown = Arc::new(Notify::new());
        let shutdown_worker = Arc::clone(&shutdown);
        let task = rt.spawn(async move {
            serve(listener, Arc::new(upstream), shutdown_worker).await;
        });
        Ok(Self {
            port,
            shutdown,
            task,
        })
    }

    pub(crate) fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub(super) fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.shutdown.notify_waiters();
        self.task.abort();
    }
}

trait Duplex: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Duplex for T {}
type Stream = TokioIo<Box<dyn Duplex>>;

#[derive(Clone)]
struct Connector {
    tls: Option<tokio_rustls::TlsConnector>,
    pre_proxy: Option<crate::pre_proxy::PreProxyConfig>,
}

impl Service<Uri> for Connector {
    type Response = Stream;
    type Error = io::Error;
    type Future = Pin<Box<dyn Future<Output = io::Result<Stream>> + Send>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, address: Uri) -> Self::Future {
        let tls = self.tls.clone();
        let pre_proxy = self.pre_proxy.clone();
        Box::pin(async move {
            let host = address
                .host()
                .ok_or_else(|| io::Error::other("缺少代理主机"))?;
            let host = host.trim_start_matches('[').trim_end_matches(']');
            let port = address
                .port_u16()
                .ok_or_else(|| io::Error::other("缺少代理端口"))?;
            let stream = match pre_proxy {
                Some(ref pre) if pre.is_active_for_target(host) => {
                    crate::pre_proxy::dial_via_pre_proxy(pre, host, port).await?
                }
                _ => TcpStream::connect((host, port)).await?,
            };
            let stream: Box<dyn Duplex> = if let Some(tls) = tls {
                let server_name = rustls::pki_types::ServerName::try_from(host.to_owned())
                    .map_err(io::Error::other)?;
                Box::new(tls.connect(server_name, stream).await.map_err(io::Error::other)?)
            } else {
                Box::new(stream)
            };
            Ok(TokioIo::new(stream))
        })
    }
}

enum Upstream {
    Socks(SocksV5<Connector>),
    Http {
        address: Uri,
        connector: Connector,
        auth: Option<HeaderValue>,
    },
}

impl Upstream {
    async fn connect(&self, destination: Uri, tunnel: bool) -> io::Result<Stream> {
        timeout(CONNECT_TIMEOUT, async {
            match self {
                Self::Socks(connector) => connector
                    .clone()
                    .call(destination)
                    .await
                    .map_err(io::Error::other),
                Self::Http {
                    address,
                    connector,
                    auth,
                } if tunnel => {
                    let mut t = Tunnel::new(address.clone(), connector.clone());
                    if let Some(a) = auth {
                        t = t.with_auth(a.clone());
                    }
                    t.call(destination).await.map_err(io::Error::other)
                }
                Self::Http {
                    address, connector, ..
                } => connector.clone().call(address.clone()).await,
            }
        })
        .await
        .map_err(|_| io::Error::other("连接代理超时"))?
    }
}

async fn serve(listener: TcpListener, upstream: Arc<Upstream>, shutdown: Arc<Notify>) {
    let capacity = Arc::new(Semaphore::new(128));
    loop {
        let socket = tokio::select! {
            _ = shutdown.notified() => break,
            accepted = listener.accept() => match accepted {
                Ok((socket, _)) => socket,
                Err(_) => break,
            },
        };
        let _ = socket.set_nodelay(true);
        let Ok(permit) = capacity.clone().try_acquire_owned() else {
            continue;
        };
        let permit = Arc::new(permit);
        let upstream = Arc::clone(&upstream);
        tokio::spawn(async move {
            let service = service_fn(move |request| {
                let upstream = Arc::clone(&upstream);
                let permit = Arc::clone(&permit);
                async move { Ok::<_, Infallible>(forward(request, upstream, permit).await) }
            });
            let _ = server_http::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(Duration::from_secs(10))
                .max_buf_size(64 * 1024)
                .serve_connection(TokioIo::new(socket), service)
                .with_upgrades()
                .await;
        });
    }
}

async fn forward(
    mut request: Request<Incoming>,
    upstream: Arc<Upstream>,
    permit: Arc<OwnedSemaphorePermit>,
) -> Response<Body> {
    let tunnel = request.method() == Method::CONNECT;
    let Some(authority) = request
        .uri()
        .authority()
        .cloned()
        .filter(|value| !value.as_str().contains('@'))
    else {
        return reply(StatusCode::BAD_REQUEST);
    };
    let port = request
        .uri()
        .port_u16()
        .unwrap_or(if tunnel { 0 } else { 80 });
    if port == 0
        || (tunnel && request.uri().scheme().is_some())
        || (!tunnel && !matches!(request.uri().scheme_str(), Some("http" | "ws")))
    {
        return reply(StatusCode::BAD_REQUEST);
    }
    let destination = Uri::builder()
        .scheme("http")
        .authority(format!("{}:{port}", authority.host()))
        .path_and_query("/")
        .build();
    let Ok(destination) = destination else {
        return reply(StatusCode::BAD_REQUEST);
    };
    let Ok(stream) = upstream.connect(destination, tunnel).await else {
        return reply(StatusCode::BAD_GATEWAY);
    };
    if tunnel {
        let client = upgrade::on(&mut request);
        tokio::spawn(async move {
            let _permit = permit;
            if let Ok(Ok(client)) = timeout(CONNECT_TIMEOUT, client).await {
                let _ = async_io::copy_bidirectional(
                    &mut TokioIo::new(client),
                    &mut stream.into_inner(),
                )
                .await;
            }
        });
        return reply(StatusCode::OK);
    }

    let websocket = request
        .headers()
        .get(header::UPGRADE)
        .is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(b"websocket"));
    let downstream = websocket.then(|| upgrade::on(&mut request));
    let path = request
        .uri()
        .path_and_query()
        .map_or("/", |value| value.as_str());
    let target = match upstream.as_ref() {
        Upstream::Socks(_) => path.parse().ok(),
        Upstream::Http { .. } => Uri::builder()
            .scheme("http")
            .authority(authority.clone())
            .path_and_query(path)
            .build()
            .ok(),
    };
    let Some(target) = target else {
        return reply(StatusCode::BAD_REQUEST);
    };
    *request.uri_mut() = target;
    *request.version_mut() = Version::HTTP_11;
    strip_connection_headers(request.headers_mut());
    let Ok(host) = HeaderValue::from_str(authority.as_str()) else {
        return reply(StatusCode::BAD_REQUEST);
    };
    request.headers_mut().insert(header::HOST, host);
    if let Upstream::Http { auth: Some(auth), .. } = upstream.as_ref() {
        request
            .headers_mut()
            .insert(header::PROXY_AUTHORIZATION, auth.clone());
    }
    if websocket {
        upgrade_headers(request.headers_mut());
    } else {
        request
            .headers_mut()
            .insert(header::CONNECTION, HeaderValue::from_static("close"));
    }
    let Ok(Ok((mut sender, connection))) =
        timeout(CONNECT_TIMEOUT, client_http::handshake(stream)).await
    else {
        return reply(StatusCode::BAD_GATEWAY);
    };
    tokio::spawn(async move {
        let _ = connection.with_upgrades().await;
    });
    let Ok(Ok(mut response)) =
        timeout(Duration::from_secs(120), sender.send_request(request)).await
    else {
        return reply(StatusCode::BAD_GATEWAY);
    };
    if response.status() == StatusCode::PROXY_AUTHENTICATION_REQUIRED {
        return reply(StatusCode::BAD_GATEWAY);
    }
    if response.status() == StatusCode::SWITCHING_PROTOCOLS {
        let Some(downstream) = downstream else {
            return reply(StatusCode::BAD_GATEWAY);
        };
        let upstream = upgrade::on(&mut response);
        tokio::spawn(async move {
            let _permit = permit;
            let _ = bridge_websocket(downstream, upstream).await;
        });
        strip_connection_headers(response.headers_mut());
        upgrade_headers(response.headers_mut());
    } else {
        strip_connection_headers(response.headers_mut());
    }
    response.map(BodyExt::boxed_unsync)
}

async fn bridge_websocket(downstream: OnUpgrade, upstream: OnUpgrade) -> io::Result<()> {
    let mut downstream = TokioIo::new(
        timeout(CONNECT_TIMEOUT, downstream)
            .await?
            .map_err(io::Error::other)?,
    );
    let mut upstream = TokioIo::new(
        timeout(CONNECT_TIMEOUT, upstream)
            .await?
            .map_err(io::Error::other)?,
    );
    async_io::copy_bidirectional(&mut downstream, &mut upstream).await?;
    Ok(())
}

fn upgrade_headers(headers: &mut HeaderMap) {
    headers.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
    headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
}

fn strip_connection_headers(headers: &mut HeaderMap) {
    let named: Vec<_> = headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|name| HeaderName::from_bytes(name.trim().as_bytes()).ok())
        .collect();
    for name in named {
        headers.remove(name);
    }
    for name in [
        "connection",
        "proxy-connection",
        "proxy-authorization",
        "proxy-authenticate",
        "keep-alive",
        "upgrade",
        "te",
        "trailer",
        "transfer-encoding",
    ] {
        headers.remove(name);
    }
}

fn reply(status: StatusCode) -> Response<Body> {
    let mut response = Response::new(
        Full::new(Bytes::new())
            .map_err(|never| match never {})
            .boxed_unsync(),
    );
    *response.status_mut() = status;
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::io::{BufRead, BufReader, Read, Write};

    #[test]
    fn forwards_absolute_requests_with_only_the_configured_proxy_credentials() -> io::Result<()> {
        let upstream = StdListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = upstream.local_addr()?.port();
        let proxy = NativeProxy {
            scheme: Scheme::Http,
            host: "127.0.0.1"
                .to_owned()
                .try_into()
                .map_err(io::Error::other)?,
            port: port.try_into().map_err(io::Error::other)?,
        };
        let credentials = ProxyCredentials {
            username: "fixture".into(),
            password: "secret".into(),
        };
        let relay = Relay::start(&proxy, credentials)?;
        let mut browser = std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, relay.port))?;
        browser.set_read_timeout(Some(Duration::from_secs(4)))?;
        browser.write_all(b"GET http://example.invalid/check HTTP/1.1\r\nHost: example.invalid\r\nProxy-Authorization: Basic untrusted\r\nConnection: close\r\n\r\n")?;
        upstream.set_nonblocking(true)?;
        let deadline = std::time::Instant::now() + Duration::from_secs(4);
        let mut socket = loop {
            match upstream.accept() {
                Ok((socket, _)) => break socket,
                Err(err)
                    if err.kind() == io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(err) => return Err(err),
            }
        };
        socket.set_read_timeout(Some(Duration::from_secs(4)))?;
        let mut input = BufReader::new(&socket);
        let mut target = String::new();
        input.read_line(&mut target)?;
        assert_eq!(
            target.trim_end(),
            "GET http://example.invalid/check HTTP/1.1"
        );
        let mut received = Vec::new();
        for line in input.lines() {
            let line = line?;
            if line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                if name.eq_ignore_ascii_case("proxy-authorization") {
                    received.push(value.trim().to_owned());
                }
            }
        }
        assert_eq!(
            received,
            [format!("Basic {}", STANDARD.encode("fixture:secret"))]
        );
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")?;
        let mut response = String::new();
        browser.read_to_string(&mut response)?;
        assert!(response.ends_with("\r\n\r\nok"));
        Ok(())
    }
}
