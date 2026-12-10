use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use percent_encoding::percent_decode_str;
use serde::{de::DeserializeOwned, Deserialize, Deserializer, Serialize};
use sha2::Sha256;
use std::{
    env,
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const ORIGIN: &str = "chrome-extension://inlbophljggohmpdjjaljbbppohlmfkl/";
use fingerbox_host::window_options::MANUAL_TAB_ENV;
const MAGIC: &[u8; 4] = b"FBT1";
pub(super) const MAX_MANUAL_URLS: usize = 32;
const MAX_SCROLL_POSITION: u32 = 10_000;
const AUTH_TIMEOUT: Duration = Duration::from_secs(3);
const MESSAGE_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_FRAME: usize = 64 * 1024;

type Sha256Mac = Hmac<Sha256>;
type Key = [u8; 32];

pub(super) fn relay_if_requested() -> Option<io::Result<()>> {
    let mut args = env::args_os().skip(1);
    let origin = args.next();
    if !origin
        .as_ref()
        .and_then(|arg| arg.to_str())
        .is_some_and(|arg| arg.starts_with("chrome-extension://"))
    {
        return None;
    }
    if origin.as_ref().and_then(|arg| arg.to_str()) != Some(ORIGIN) {
        return Some(Err(auth_failed()));
    }
    #[cfg(windows)]
    if let Some(arg) = args.next() {
        let valid = arg
            .to_str()
            .and_then(|arg| arg.strip_prefix("--parent-window="))
            .is_some_and(|value| {
                value.bytes().all(|byte| byte.is_ascii_digit()) && value.parse::<usize>().is_ok()
            });
        if !valid {
            return Some(Err(auth_failed()));
        }
    }
    if args.next().is_some() {
        return Some(Err(auth_failed()));
    }
    let config = env::var_os(MANUAL_TAB_ENV);
    let config = config.as_ref().and_then(|value| value.to_str());
    Some(config.ok_or_else(auth_failed).and_then(relay))
}

pub(super) fn accept(
    stream: &mut TcpStream,
    lookup_key: impl FnOnce(&str) -> Option<[u8; 32]>,
) -> io::Result<String> {
    let localhost = IpAddr::V4(Ipv4Addr::LOCALHOST);
    if stream.peer_addr()?.ip() != localhost || stream.local_addr()?.ip() != localhost {
        return Err(auth_failed());
    }
    stream.set_nodelay(true)?;
    with_deadline(stream, Instant::now() + AUTH_TIMEOUT, |channel| {
        let mut hello = [0; 68];
        channel.read_exact(&mut hello)?;
        let id = std::str::from_utf8(&hello[4..36]).map_err(|_| auth_failed())?;
        if &hello[..4] != MAGIC || !valid_id(id) {
            return Err(auth_failed());
        }
        let key = lookup_key(id).ok_or_else(auth_failed)?;
        let server_nonce = nonce()?;
        let mut challenge = [0; 64];
        challenge[..32].copy_from_slice(&server_nonce);
        let proof = mac(&key, b"server", &hello, &server_nonce)
            .finalize()
            .into_bytes();
        challenge[32..].copy_from_slice(&proof);
        channel.write_all(&challenge)?;
        let mut proof = [0; 32];
        channel.read_exact(&mut proof)?;
        mac(&key, b"relay", &hello, &server_nonce)
            .verify_slice(&proof)
            .map_err(|_| auth_failed())?;
        Ok(id.to_owned())
    })
}

fn connect(config: &str) -> io::Result<TcpStream> {
    let mut parts = config.split(':');
    let (Some(port), Some(id), Some(key), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(auth_failed());
    };
    if port.len() > 5 || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(auth_failed());
    }
    let port = port
        .parse::<u16>()
        .ok()
        .filter(|port| *port != 0)
        .ok_or_else(auth_failed)?;
    if !valid_id(id) || key.len() != 43 {
        return Err(auth_failed());
    }
    let key: Key = URL_SAFE_NO_PAD
        .decode(key)
        .map_err(|_| auth_failed())?
        .try_into()
        .map_err(|_| auth_failed())?;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, AUTH_TIMEOUT)?;
    stream.set_nodelay(true)?;
    with_deadline(&mut stream, Instant::now() + AUTH_TIMEOUT, |channel| {
        let mut hello = [0; 68];
        hello[..4].copy_from_slice(MAGIC);
        hello[4..36].copy_from_slice(id.as_bytes());
        hello[36..].copy_from_slice(&nonce()?);
        channel.write_all(&hello)?;
        let mut challenge = [0; 64];
        channel.read_exact(&mut challenge)?;
        mac(&key, b"server", &hello, &challenge[..32])
            .verify_slice(&challenge[32..])
            .map_err(|_| auth_failed())?;
        let proof = mac(&key, b"relay", &hello, &challenge[..32])
            .finalize()
            .into_bytes();
        channel.write_all(&proof)
    })?;
    Ok(stream)
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn auth_failed() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "本机标签页通道认证失败")
}

fn mac(key: &Key, role: &[u8], hello: &[u8], server_nonce: &[u8]) -> Sha256Mac {
    let mut proof = Sha256Mac::new_from_slice(key).expect("HMAC accepts a 32-byte key");
    proof.update(b"fingerbox/manual-tabs/v1\0");
    proof.update(role);
    proof.update(b"\0");
    proof.update(hello);
    proof.update(server_nonce);
    proof
}

fn nonce() -> io::Result<[u8; 32]> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| io::Error::other("无法生成本机通道认证随机数"))?;
    Ok(bytes)
}

pub(super) fn read_frame<T: DeserializeOwned>(reader: &mut impl Read) -> io::Result<Option<T>> {
    match first_byte(reader)? {
        Some(first) => read_frame_tail(reader, first).map(Some),
        None => Ok(None),
    }
}

fn first_byte(reader: &mut impl Read) -> io::Result<Option<u8>> {
    let mut data = [0];
    loop {
        match reader.read(&mut data) {
            Ok(0) => return Ok(None),
            Ok(_) => return Ok(Some(data[0])),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => (),
            Err(error) => return Err(error),
        }
    }
}

fn read_frame_tail<T: DeserializeOwned>(reader: &mut impl Read, first: u8) -> io::Result<T> {
    let mut header = [first, 0, 0, 0];
    reader.read_exact(&mut header[1..])?;
    let length = u32::from_le_bytes(header) as usize;
    if !(1..=MAX_FRAME).contains(&length) {
        return Err(invalid_message());
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    serde_json::from_slice(&body).map_err(|_| invalid_message())
}

pub(super) fn write_frame<T: Serialize>(writer: &mut impl Write, value: &T) -> io::Result<()> {
    let body = serde_json::to_vec(value).map_err(|_| invalid_message())?;
    if !(1..=MAX_FRAME).contains(&body.len()) {
        return Err(invalid_message());
    }
    writer.write_all(&(body.len() as u32).to_le_bytes())?;
    writer.write_all(&body)?;
    writer.flush()
}

fn invalid_message() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "本机标签页通道消息无效")
}

pub(super) fn read_frame_before<T: DeserializeOwned>(
    stream: &mut TcpStream,
    deadline: Instant,
) -> io::Result<Option<T>> {
    with_deadline(stream, deadline, |channel| read_frame(channel))
}

pub(super) fn write_frame_before<T: Serialize>(
    stream: &mut TcpStream,
    value: &T,
    deadline: Instant,
) -> io::Result<()> {
    with_deadline(stream, deadline, |channel| write_frame(channel, value))
}

fn with_deadline<T>(
    stream: &mut TcpStream,
    deadline: Instant,
    operation: impl FnOnce(&mut DeadlineStream<'_>) -> io::Result<T>,
) -> io::Result<T> {
    let read_timeout = stream.read_timeout()?;
    let write_timeout = stream.write_timeout()?;
    let result = operation(&mut DeadlineStream { stream, deadline });
    let restore_read = stream.set_read_timeout(read_timeout);
    let restore_write = stream.set_write_timeout(write_timeout);
    let value = result?;
    restore_read?;
    restore_write?;
    Ok(value)
}

struct DeadlineStream<'a> {
    stream: &'a mut TcpStream,
    deadline: Instant,
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    let duration = deadline.saturating_duration_since(Instant::now());
    if duration.is_zero() {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "本机标签页通道响应超时",
        ));
    }
    Ok(duration)
}

impl Read for DeadlineStream<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.stream
            .set_read_timeout(Some(remaining(self.deadline)?))?;
        self.stream.read(buffer)
    }
}

impl Write for DeadlineStream<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.stream
            .set_write_timeout(Some(remaining(self.deadline)?))?;
        self.stream.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Command {
    CloseOthers {
        version: u32,
        id: u32,
    },
    CloseBlank {
        version: u32,
        id: u32,
    },
    ReadActiveAddress {
        version: u32,
        id: u32,
    },
    BindScrollSync {
        version: u32,
        id: u32,
        binding: String,
    },
    ReadScrollSync {
        version: u32,
        id: u32,
        binding: String,
    },
    ApplyScrollSync {
        version: u32,
        id: u32,
        binding: String,
        position: u32,
    },
    CheckRpaTab {
        version: u32,
        id: u32,
        origin: Option<String>,
    },
    NavigateRpaTab {
        version: u32,
        id: u32,
        url: String,
    },
    ScrollRpaTab {
        version: u32,
        id: u32,
        pixels: i32,
    },
    ClickRpaElement {
        version: u32,
        id: u32,
        selector: String,
    },
    FillRpaField {
        version: u32,
        id: u32,
        selector: String,
        text: String,
    },
    InsertText {
        version: u32,
        id: u32,
        text: String,
        #[serde(rename = "clearBefore")]
        clear_before: bool,
    },
    OpenUrls {
        version: u32,
        id: u32,
        urls: Vec<String>,
        #[serde(rename = "openFirstInCurrent")]
        open_first_in_current: bool,
    },
}

pub(super) enum ReplyKind {
    Counts,
    ActiveAddress,
    ScrollPosition,
    ScrollMutation,
}

impl Command {
    pub(super) fn validate(&self) -> io::Result<(u32, ReplyKind)> {
        let (version, id) = match self {
            Self::CloseOthers { version, id }
            | Self::CloseBlank { version, id }
            | Self::ReadActiveAddress { version, id } => (*version, *id),
            Self::BindScrollSync {
                version,
                id,
                binding,
            }
            | Self::ReadScrollSync {
                version,
                id,
                binding,
            } => {
                if !valid_id(binding) {
                    return Err(invalid_message());
                }
                (*version, *id)
            }
            Self::ApplyScrollSync {
                version,
                id,
                binding,
                position,
            } => {
                if !valid_id(binding) || *position > MAX_SCROLL_POSITION {
                    return Err(invalid_message());
                }
                (*version, *id)
            }
            Self::CheckRpaTab {
                version,
                id,
                origin,
            } => {
                if let Some(origin) = origin {
                    let valid =
                        fingerbox_host::window_options::user_page_url(origin).is_some_and(|url| {
                            origin.len() <= 4096
                                && url.origin().ascii_serialization() == origin.as_str()
                        });
                    if !valid {
                        return Err(invalid_message());
                    }
                }
                (*version, *id)
            }
            Self::NavigateRpaTab { version, id, url } => {
                if !is_canonical_web_url(url) {
                    return Err(invalid_message());
                }
                (*version, *id)
            }
            Self::ScrollRpaTab {
                version,
                id,
                pixels,
            } => {
                if *pixels == 0 || pixels.unsigned_abs() > 5000 {
                    return Err(invalid_message());
                }
                (*version, *id)
            }
            Self::ClickRpaElement {
                version,
                id,
                selector,
            } => {
                if !valid_rpa_selector(selector) {
                    return Err(invalid_message());
                }
                (*version, *id)
            }
            Self::FillRpaField {
                version,
                id,
                selector,
                text,
            } => {
                if !valid_rpa_selector(selector) || !valid_manual_text(text, true) {
                    return Err(invalid_message());
                }
                (*version, *id)
            }
            Self::InsertText {
                version,
                id,
                text,
                clear_before,
            } => {
                if !valid_manual_text(text, *clear_before) {
                    return Err(invalid_message());
                }
                (*version, *id)
            }
            Self::OpenUrls {
                version,
                id,
                urls,
                open_first_in_current,
            } => {
                if !*open_first_in_current || !(1..=MAX_MANUAL_URLS).contains(&urls.len()) {
                    return Err(invalid_message());
                }
                let mut size = 0;
                for raw in urls {
                    size += raw.len() + 3;
                    if !is_canonical_web_url(raw) || size > 16_000 {
                        return Err(invalid_message());
                    }
                }
                (*version, *id)
            }
        };
        if version != 1 || id == 0 {
            return Err(invalid_message());
        }
        let reply_kind = match self {
            Self::ReadActiveAddress { .. } => ReplyKind::ActiveAddress,
            Self::ReadScrollSync { .. } => ReplyKind::ScrollPosition,
            Self::BindScrollSync { .. } | Self::ApplyScrollSync { .. } => ReplyKind::ScrollMutation,
            _ => ReplyKind::Counts,
        };
        Ok((id, reply_kind))
    }
}

fn is_canonical_web_url(address: &str) -> bool {
    address.len() <= 4096
        && fingerbox_host::window_options::user_page_url(address)
            .is_some_and(|url| url.as_str() == address)
}

pub(super) fn valid_manual_text(text: &str, clear_before: bool) -> bool {
    text.len() <= 16 * 1024
        && (!text.is_empty() || clear_before)
        && text
            .chars()
            .all(|character| !character.is_control() || matches!(character, '\n' | '\r' | '\t'))
}

pub(super) fn valid_rpa_selector(selector: &str) -> bool {
    !selector.is_empty()
        && selector.len() <= 512
        && selector.trim() == selector
        && !selector.chars().any(char::is_control)
}

pub(super) fn valid_sanitized_address(address: &str) -> bool {
    address.len() <= 4096
        && fingerbox_host::window_options::user_page_url(address).is_some_and(|url| {
            url.as_str() == address
                && url.query().is_none()
                && url.fragment().is_none()
                && ordinary_path(url.path())
        })
}

fn ordinary_path(path: &str) -> bool {
    const CREDENTIAL_ROUTES: &[&str] = &[
        "auth",
        "authenticate",
        "authorization",
        "authorize",
        "credential",
        "credentials",
        "login",
        "logout",
        "magiclink",
        "mfa",
        "oauth",
        "oauth2",
        "oidc",
        "otp",
        "passcode",
        "password",
        "recover",
        "recovery",
        "saml",
        "secret",
        "session",
        "sessionid",
        "signin",
        "signout",
        "sso",
        "token",
        "tokens",
        "totp",
        "2fa",
    ];
    const TOKEN_ROUTES: &[&str] = &[
        "activate",
        "activation",
        "callback",
        "challenge",
        "confirm",
        "confirmation",
        "invite",
        "invitation",
        "redeem",
        "reset",
        "share",
        "sharing",
        "verification",
        "verify",
    ];
    const TOKEN_MARKERS: &[&str] = &[
        "account", "code", "key", "link", "otp", "secret", "session", "token", "tokens",
    ];
    let mut last_word = None::<String>;
    for raw in path.split('/') {
        let Ok(part) = percent_decode_str(raw).decode_utf8() else {
            return false;
        };
        if part
            .chars()
            .any(|ch| ch.is_control() || "\\/?#%;=".contains(ch))
            || opaque_path_segment(&part)
        {
            return false;
        }
        let mut words = String::with_capacity(part.len());
        let mut lower_before = false;
        for ch in part.chars() {
            if lower_before && ch.is_ascii_uppercase() {
                words.push(' ');
            }
            lower_before = ch.is_ascii_lowercase();
            words.push(ch.to_ascii_lowercase());
        }
        let words: Vec<_> = words
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect();
        if CREDENTIAL_ROUTES.contains(&words.concat().as_str()) {
            return false;
        }
        for word in words {
            if CREDENTIAL_ROUTES.contains(&word) {
                return false;
            }
            if last_word.as_deref().is_some_and(|last| {
                (TOKEN_ROUTES.contains(&last) && TOKEN_MARKERS.contains(&word))
                    || (TOKEN_ROUTES.contains(&word) && TOKEN_MARKERS.contains(&last))
            }) {
                return false;
            }
            last_word = Some(word.to_owned());
        }
    }
    true
}

fn opaque_path_segment(part: &str) -> bool {
    let bytes = part.as_bytes();
    let uuid_like = bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                *byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        });
    if uuid_like
        || (bytes.len() >= 24 && bytes.iter().all(u8::is_ascii_hexdigit))
        || (bytes.len() >= 22
            && bytes.iter().all(u8::is_ascii_alphanumeric)
            && bytes.iter().any(u8::is_ascii_alphabetic)
            && bytes.iter().any(u8::is_ascii_digit))
    {
        return true;
    }
    let components: Vec<_> = part.split('.').collect();
    matches!(components.as_slice(), [head, body, signature]
        if head.len() >= 24 && body.len() >= 12 && signature.len() >= 12
            && components.iter().all(|part|
                part.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ready {
    pub(super) version: u32,
    #[serde(rename = "type")]
    kind: ReadyKind,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ReadyKind {
    Ready,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reply {
    pub(super) version: u32,
    pub(super) id: u32,
    pub(super) status: ReplyStatus,
    pub(super) completed: u32,
    pub(super) failed: u32,
    #[serde(
        default,
        deserialize_with = "present_value",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) address: Option<String>,
    #[serde(
        default,
        deserialize_with = "present_value",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) position: Option<u32>,
}

fn present_value<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    // An omitted result field is allowed. An explicit null is not a result.
    T::deserialize(deserializer).map(Some)
}

impl Reply {
    pub(super) fn validate_for(&self, id: u32, kind: ReplyKind) -> io::Result<()> {
        if self.version != 1 || self.id != id || self.completed.checked_add(self.failed).is_none() {
            return Err(invalid_message());
        }
        let no_result = self.address.is_none() && self.position.is_none();
        let single_success = self.completed == 1 && self.failed == 0;
        let valid = match (kind, self.status) {
            (ReplyKind::Counts, _) => no_result,
            (ReplyKind::ActiveAddress, ReplyStatus::Ok) => {
                single_success
                    && self.address.as_deref().is_some_and(valid_sanitized_address)
                    && self.position.is_none()
            }
            (ReplyKind::ScrollPosition, ReplyStatus::Ok) => {
                single_success
                    && self.address.is_none()
                    && self
                        .position
                        .is_some_and(|position| position <= MAX_SCROLL_POSITION)
            }
            (ReplyKind::ScrollMutation, ReplyStatus::Ok) => single_success && no_result,
            _ => self.completed == 0 && self.failed <= 1 && no_result,
        };
        if !valid {
            return Err(invalid_message());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ReplyStatus {
    Ok,
    InvalidRequest,
    Busy,
    Unavailable,
    Limit,
    PermissionRequired,
}

fn relay(config: &str) -> io::Result<()> {
    let mut stream = connect(config)?;
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let (request_tx, request_rx) =
        mpsc::sync_channel::<(Command, mpsc::SyncSender<io::Result<Reply>>)>(1);
    // Bound the Chromium-side read/write even when its native stdio cannot be polled.
    thread::Builder::new()
        .name("native-tab-messaging".to_owned())
        .spawn(move || {
            let mut input = io::stdin().lock();
            let mut output = io::stdout().lock();
            let ready =
                read_frame::<Ready>(&mut input).and_then(|ready| ready.ok_or_else(disconnected));
            if ready_tx.send(ready).is_err() {
                return;
            }
            while let Ok((command, reply_tx)) = request_rx.recv() {
                let reply = write_frame(&mut output, &command)
                    .and_then(|()| read_frame::<Reply>(&mut input))
                    .and_then(|reply| reply.ok_or_else(disconnected));
                if reply_tx.send(reply).is_err() {
                    return;
                }
            }
        })?;
    let ready = receive(&ready_rx)?;
    if ready.version != 1 {
        return Err(invalid_message());
    }
    write_frame_before(&mut stream, &ready, Instant::now() + MESSAGE_TIMEOUT)?;
    // Idle time is unbounded. Start the frame deadline when its first byte arrives.
    while let Some(first) = first_byte(&mut stream)? {
        let deadline = Instant::now() + MESSAGE_TIMEOUT;
        let command = with_deadline(&mut stream, deadline, |channel| {
            read_frame_tail::<Command>(channel, first)
        })?;
        let (id, reply_kind) = command.validate()?;
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        request_tx
            .send((command, reply_tx))
            .map_err(|_| disconnected())?;
        let reply = receive_until(&reply_rx, deadline)?;
        reply.validate_for(id, reply_kind)?;
        write_frame_before(&mut stream, &reply, deadline)?;
    }
    Ok(())
}

fn receive<T>(channel: &mpsc::Receiver<io::Result<T>>) -> io::Result<T> {
    receive_until(channel, Instant::now() + MESSAGE_TIMEOUT)
}

fn receive_until<T>(channel: &mpsc::Receiver<io::Result<T>>, deadline: Instant) -> io::Result<T> {
    channel
        .recv_timeout(remaining(deadline)?)
        .map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => {
                io::Error::new(io::ErrorKind::TimedOut, "浏览器未确认标签页操作")
            }
            mpsc::RecvTimeoutError::Disconnected => disconnected(),
        })?
}

fn disconnected() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "浏览器标签页通道已断开")
}
