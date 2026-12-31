use crate::tab_transport::{
    accept, read_frame_before, valid_sanitized_address, write_frame_before, Command, Ready, Reply,
    ReplyStatus,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use std::{
    collections::HashMap,
    io,
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
    thread,
    time::{Duration, Instant},
};

const VERSION: u32 = 1;

#[derive(Default)]
pub(super) struct TabControl(Mutex<Option<Arc<Listener>>>);

struct Listener {
    address: SocketAddr,
    peers: Mutex<HashMap<String, Weak<Peer>>>,
}

pub(super) struct Peer {
    id: String,
    key: [u8; 32],
    port: u16,
    active: AtomicBool,
    connection: Mutex<Option<Connection>>,
}

struct Connection {
    stream: TcpStream,
    last_id: u32,
}

#[allow(dead_code)]
pub(super) enum Action {
    CloseOthers,
    CloseBlank,
    OpenUrls(Vec<String>),
    InsertText { text: String, clear_before: bool },
    ReadActiveAddress,
    BindScrollSync(String),
    ReadScrollSync(String),
    ApplyScrollSync { binding: String, position: u32 },
    CheckRpaTab(Option<String>),
    NavigateRpaTab(String),
    ScrollRpaTab(i32),
    ClickRpaElement(String),
    FillRpaField { selector: String, text: String },
}

impl TabControl {
    pub(super) fn new_peer(&self) -> io::Result<Arc<Peer>> {
        let mut listener = self.0.lock().unwrap();
        if listener.is_none() {
            *listener = Some(Listener::start()?);
        }
        let listener = listener
            .as_ref()
            .ok_or_else(|| io::Error::other("标签页管理监听未就绪"))?;
        let id = new_nonce()?;
        let peer = Arc::new(Peer {
            id: id.clone(),
            key: random()?,
            port: listener.address.port(),
            active: AtomicBool::new(true),
            connection: Mutex::default(),
        });
        let mut peers = listener.peers.lock().unwrap();
        peers.retain(|_, peer| peer.strong_count() != 0);
        if peers.contains_key(&id) {
            return Err(io::Error::other("无法分配标签页连接编号"));
        }
        peers.insert(id, Arc::downgrade(&peer));
        Ok(peer)
    }
}

impl Listener {
    fn start() -> io::Result<Arc<Self>> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let listener = Arc::new(Self {
            address: socket.local_addr()?,
            peers: Mutex::default(),
        });
        let weak = Arc::downgrade(&listener);
        thread::Builder::new()
            .name("manual-tab-listener".into())
            .spawn(move || {
                for stream in socket.incoming() {
                    let Some(listener) = weak.upgrade() else {
                        break;
                    };
                    match stream {
                        Ok(stream) => {
                            let _ = listener.attach(stream);
                        }
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
            })?;
        Ok(listener)
    }

    fn peer(&self, id: &str) -> Option<Arc<Peer>> {
        self.peers
            .lock()
            .unwrap()
            .get(id)?
            .upgrade()
            .filter(|peer| peer.active.load(Ordering::Acquire))
    }

    fn attach(&self, mut stream: TcpStream) -> io::Result<()> {
        let id = accept(&mut stream, |id| self.peer(id).map(|peer| peer.key))?;
        let ready =
            read_frame_before::<Ready>(&mut stream, Instant::now() + Duration::from_secs(2))?;
        if !ready.is_some_and(|ready| ready.version == VERSION) {
            return Err(io::Error::other("浏览器扩展未确认就绪"));
        }
        let peer = self
            .peer(&id)
            .ok_or_else(|| io::Error::other("浏览器进程已退出"))?;
        let mut slot = peer
            .connection
            .try_lock()
            .map_err(|_| io::Error::other("标签页操作正在运行"))?;
        if peer.active.load(Ordering::Acquire) {
            *slot = Some(Connection { stream, last_id: 0 });
        }
        Ok(())
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // Accept holds only a Weak handle while waiting for a connection.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_millis(30));
    }
}

impl Peer {
    pub(super) fn environment(&self) -> String {
        format!(
            "{}:{}:{}",
            self.port,
            self.id,
            URL_SAFE_NO_PAD.encode(self.key)
        )
    }

    pub(super) fn disable(&self) {
        self.active.store(false, Ordering::Release);
        if let Ok(mut connection) = self.connection.try_lock() {
            connection.take();
        }
    }

    pub(super) fn perform(&self, action: &Action, timeout: Duration) -> io::Result<(u32, u32)> {
        let reply = self.request(action, timeout)?;
        Ok((reply.completed, reply.failed))
    }

    #[allow(dead_code)]
    pub(super) fn active_address(&self, timeout: Duration) -> io::Result<String> {
        self.request(&Action::ReadActiveAddress, timeout)?
            .address
            .filter(|value| valid_sanitized_address(value))
            .ok_or_else(|| io::Error::other("无法读取主控窗口的普通网页地址"))
    }

    #[allow(dead_code)]
    pub(super) fn scroll_position(&self, binding: &str, timeout: Duration) -> io::Result<u32> {
        self.request(&Action::ReadScrollSync(binding.to_owned()), timeout)?
            .position
            .ok_or_else(|| io::Error::other("浏览器未确认滚动位置"))
    }

    fn request(&self, action: &Action, timeout: Duration) -> io::Result<Reply> {
        let mut slot = self.connection.lock().unwrap();
        if !self.active.load(Ordering::Acquire) {
            return Err(io::Error::other("浏览器进程已退出"));
        }
        let connection = slot.as_mut().ok_or_else(not_connected)?;
        let result = connection.send(action, Instant::now() + timeout);
        if result.is_err() || !self.active.load(Ordering::Acquire) {
            slot.take();
        }
        let reply = result
            .map_err(|_| io::Error::other("扩展回执未确认，请核对窗口并重新开启标签页管理"))?;
        match reply.status {
            ReplyStatus::Ok => Ok(reply),
            ReplyStatus::Busy => Err(io::Error::other("浏览器仍在处理上一项标签页操作")),
            ReplyStatus::Limit => Err(io::Error::other("待处理的标签页过多，请分批处理")),
            ReplyStatus::PermissionRequired => Err(io::Error::other(match action {
                Action::CloseBlank => {
                    "请在浏览器工具栏点「FingerBox 手动标签管理」并允许识别空白标签页"
                }
                Action::ReadActiveAddress
                | Action::InsertText { .. }
                | Action::BindScrollSync(_)
                | Action::ReadScrollSync(_)
                | Action::ApplyScrollSync { .. } => {
                    "请在要操作的标签页点击工具栏的「FingerBox 手动标签管理」"
                }
                Action::CheckRpaTab(_)
                | Action::NavigateRpaTab(_)
                | Action::ScrollRpaTab(_)
                | Action::ClickRpaElement(_)
                | Action::FillRpaField { .. } => {
                    "请在任务使用的当前标签页点击「FingerBox 手动标签管理」授权"
                }
                _ => "目标浏览器尚未授权此项操作",
            })),
            ReplyStatus::InvalidRequest => Err(io::Error::other("浏览器未接受此项标签页操作")),
            ReplyStatus::Unavailable => Err(io::Error::other(match action {
                Action::InsertText { .. } => "请在目标标签页选中普通文本输入框后重试",
                Action::ReadActiveAddress => "主控标签页没有可同步的普通网页地址",
                Action::BindScrollSync(_)
                | Action::ReadScrollSync(_)
                | Action::ApplyScrollSync { .. } => "滚动同步的网页不可用，请重新选定标签页",
                Action::CheckRpaTab(_) | Action::NavigateRpaTab(_) | Action::ScrollRpaTab(_) => {
                    "RPA 标签页或站点已变化，无法继续此窗口的步骤"
                }
                Action::ClickRpaElement(_) | Action::FillRpaField { .. } => {
                    "页面已变化，或未找到唯一、可见且能操作的普通元素"
                }
                _ => "扩展未找到可用的普通浏览器窗口",
            })),
        }
    }
}

impl Connection {
    fn send(&mut self, action: &Action, deadline: Instant) -> io::Result<Reply> {
        self.last_id = self.last_id.checked_add(1).ok_or_else(not_connected)?;
        let id = self.last_id;
        let command = match action {
            Action::CloseOthers => Command::CloseOthers {
                version: VERSION,
                id,
            },
            Action::CloseBlank => Command::CloseBlank {
                version: VERSION,
                id,
            },
            Action::OpenUrls(urls) => Command::OpenUrls {
                version: VERSION,
                id,
                urls: urls.clone(),
                open_first_in_current: true,
            },
            Action::InsertText { text, clear_before } => Command::InsertText {
                version: VERSION,
                id,
                text: text.clone(),
                clear_before: *clear_before,
            },
            Action::ReadActiveAddress => Command::ReadActiveAddress {
                version: VERSION,
                id,
            },
            Action::BindScrollSync(binding) => Command::BindScrollSync {
                version: VERSION,
                id,
                binding: binding.clone(),
            },
            Action::ReadScrollSync(binding) => Command::ReadScrollSync {
                version: VERSION,
                id,
                binding: binding.clone(),
            },
            Action::ApplyScrollSync { binding, position } => Command::ApplyScrollSync {
                version: VERSION,
                id,
                binding: binding.clone(),
                position: *position,
            },
            Action::CheckRpaTab(origin) => Command::CheckRpaTab {
                version: VERSION,
                id,
                origin: origin.clone(),
            },
            Action::NavigateRpaTab(url) => Command::NavigateRpaTab {
                version: VERSION,
                id,
                url: url.clone(),
            },
            Action::ScrollRpaTab(pixels) => Command::ScrollRpaTab {
                version: VERSION,
                id,
                pixels: *pixels,
            },
            Action::ClickRpaElement(selector) => Command::ClickRpaElement {
                version: VERSION,
                id,
                selector: selector.clone(),
            },
            Action::FillRpaField { selector, text } => Command::FillRpaField {
                version: VERSION,
                id,
                selector: selector.clone(),
                text: text.clone(),
            },
        };
        let (_, reply_kind) = command.validate()?;
        write_frame_before(&mut self.stream, &command, deadline)?;
        let reply = read_frame_before::<Reply>(&mut self.stream, deadline)?
            .filter(|reply| reply.version == VERSION && reply.id == id)
            .ok_or_else(|| io::Error::other("标签页操作回执不匹配"))?;
        reply.validate_for(id, reply_kind)?;
        let count = reply.completed.saturating_add(reply.failed);
        let valid = match action {
            Action::OpenUrls(urls) if matches!(reply.status, ReplyStatus::Ok) => {
                count as usize == urls.len()
            }
            Action::OpenUrls(urls) => count as usize <= urls.len(),
            Action::CloseOthers | Action::CloseBlank => count <= 512,
            Action::InsertText { .. } => count <= 1,
            Action::ReadActiveAddress
            | Action::BindScrollSync(_)
            | Action::ReadScrollSync(_)
            | Action::ApplyScrollSync { .. } => true,
            Action::CheckRpaTab(_)
            | Action::NavigateRpaTab(_)
            | Action::ScrollRpaTab(_)
            | Action::ClickRpaElement(_)
            | Action::FillRpaField { .. } => {
                count <= 1 && (!matches!(reply.status, ReplyStatus::Ok) || reply.completed == 1)
            }
        };
        if !valid {
            return Err(io::Error::other("标签页回执数量无效"));
        }
        Ok(reply)
    }
}

pub(super) fn not_connected() -> io::Error {
    io::Error::other("请在目标浏览器工具栏点「FingerBox 手动标签管理」以连接扩展")
}

fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| io::Error::other("无法分配标签页连接凭据"))?;
    Ok(bytes)
}

pub(super) fn new_nonce() -> io::Result<String> {
    Ok(format!("{:032x}", u128::from_be_bytes(random()?)))
}
