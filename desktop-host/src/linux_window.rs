// X11 and XWayland expose managed windows through EWMH. Resolve the local
// client PID through the X server (X-Resource 1.2) before acting on an XID.
use anyhow::{anyhow, ensure, Context, Result};
use std::{
    io, thread,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        randr::ConnectionExt as _,
        res::{ClientIdMask, ClientIdSpec, ConnectionExt as _},
        xproto::{
            Atom, AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, MapState, Window,
        },
    },
    rust_connection::RustConnection,
};

struct Desktop {
    conn: RustConnection,
    root: Window,
    screen: usize,
    scale: f64,
}
impl Desktop {
    fn connect() -> Result<Self> {
        let (conn, screen) = x11rb::connect(None)
            .context("无法连接 X11 显示服务；原生 Wayland 窗口需由桌面环境管理")?;
        let root = conn.setup().roots[screen].root;
        let resources = conn
            .get_property(
                false,
                root,
                AtomEnum::RESOURCE_MANAGER,
                AtomEnum::STRING,
                0,
                65536,
            )?
            .reply()?;
        let dpi = String::from_utf8_lossy(&resources.value)
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                if name.trim() == "Xft.dpi" {
                    value.trim().parse::<f64>().ok()
                } else {
                    None
                }
            });
        let scale = std::env::var("GDK_SCALE")
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|n| *n > 0)
            .map(f64::from)
            .or_else(|| dpi.map(|dpi| dpi / 96.0))
            .filter(|s| s.is_finite() && *s > 0.0)
            .unwrap_or(1.0);
        Ok(Self {
            conn,
            root,
            screen,
            scale,
        })
    }
    fn logical(&self, rect: [i32; 4]) -> [i32; 4] {
        rect.map(|v| (f64::from(v) / self.scale).round() as i32)
    }
    fn atom(&self, name: &str) -> Result<Atom> {
        Ok(self.conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
    }
    fn values(&self, win: Window, key: &str, kind: AtomEnum) -> Result<Vec<u32>> {
        let reply = self
            .conn
            .get_property(false, win, self.atom(key)?, kind, 0, 65536)?
            .reply()?;
        ensure!(reply.bytes_after == 0, "窗口属性超过读取范围");
        Ok(reply.value32().into_iter().flatten().collect())
    }
    fn supports(&self, key: &str) -> Result<()> {
        ensure!(
            self.values(self.root, "_NET_SUPPORTED", AtomEnum::ATOM)?
                .contains(&self.atom(key)?),
            "当前窗口管理器不支持此操作"
        );
        Ok(())
    }
    fn window(&self, pid: u32) -> Result<Window> {
        let version = self
            .conn
            .res_query_version(1, 2)?
            .reply()
            .context("显示服务不能确认本机窗口的进程归属")?;
        ensure!(
            (version.server_major, version.server_minor) >= (1, 2),
            "显示服务不能确认本机窗口的进程归属"
        );
        let mut ids = self.values(self.root, "_NET_CLIENT_LIST_STACKING", AtomEnum::WINDOW)?;
        if ids.is_empty() {
            ids = self.values(self.root, "_NET_CLIENT_LIST", AtomEnum::WINDOW)?;
        }
        let normal = self.atom("_NET_WM_WINDOW_TYPE_NORMAL")?;
        for win in ids.into_iter().rev() {
            if !self
                .values(win, "_NET_WM_PID", AtomEnum::CARDINAL)
                .is_ok_and(|p| p.first() == Some(&pid))
            {
                continue;
            }
            let types = self.values(win, "_NET_WM_WINDOW_TYPE", AtomEnum::ATOM)?;
            if !types.is_empty() && !types.contains(&normal) {
                continue;
            }
            let reply = self
                .conn
                .res_query_client_ids(&[ClientIdSpec {
                    client: win,
                    mask: ClientIdMask::LOCAL_CLIENT_PID,
                }])?
                .reply()?;
            if reply.ids.iter().any(|id| {
                id.spec.mask == ClientIdMask::LOCAL_CLIENT_PID && id.value.as_slice() == [pid]
            }) {
                return Ok(win);
            }
        }
        Err(anyhow!(
            "未找到该进程的 X11 窗口；原生 Wayland 窗口需由桌面环境管理"
        ))
    }
    fn event(&self, win: Window, key: &str, data: [u32; 5]) -> Result<()> {
        let event = ClientMessageEvent::new(32, win, self.atom(key)?, data);
        self.conn
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
                event,
            )?
            .check()?;
        self.conn.flush()?;
        Ok(())
    }
    fn extents(&self, win: Window) -> Result<[i32; 4]> {
        let values = self.values(win, "_NET_FRAME_EXTENTS", AtomEnum::CARDINAL)?;
        match values.as_slice() {
            [] => Ok([0; 4]),
            [l, r, t, b] if [l, r, t, b].into_iter().all(|n| *n <= u32::from(u16::MAX)) => {
                Ok([*l as i32, *r as i32, *t as i32, *b as i32])
            }
            _ => Err(anyhow!("无法读取窗口边框尺寸")),
        }
    }
    fn rect(&self, win: Window) -> Result<[i32; 4]> {
        let g = self.conn.get_geometry(win)?.reply()?;
        let pos = self
            .conn
            .translate_coordinates(win, self.root, 0, 0)?
            .reply()?;
        ensure!(pos.same_screen, "窗口位于其他显示服务");
        let [l, r, t, b] = self.extents(win)?;
        Ok([
            i32::from(pos.dst_x) - l,
            i32::from(pos.dst_y) - t,
            i32::from(g.width) + l + r,
            i32::from(g.height) + t + b,
        ])
    }
    fn area(&self) -> Result<[i32; 4]> {
        let screen = &self.conn.setup().roots[self.screen];
        let mut rect = [
            0,
            0,
            i32::from(screen.width_in_pixels),
            i32::from(screen.height_in_pixels),
        ];
        if let Ok(cookie) = self.conn.randr_get_monitors(self.root, true) {
            if let Ok(reply) = cookie.reply() {
                if let Some(m) = reply
                    .monitors
                    .iter()
                    .find(|m| m.primary)
                    .or(reply.monitors.first())
                {
                    rect = [
                        i32::from(m.x),
                        i32::from(m.y),
                        i32::from(m.width),
                        i32::from(m.height),
                    ];
                }
            }
        }
        let desktop = self
            .values(self.root, "_NET_CURRENT_DESKTOP", AtomEnum::CARDINAL)?
            .first()
            .copied()
            .unwrap_or(0);
        let areas = self.values(self.root, "_NET_WORKAREA", AtomEnum::CARDINAL)?;
        if let Some(area) = areas.chunks_exact(4).nth(desktop as usize) {
            let x = area[0] as i32;
            let y = area[1] as i32;
            let left = x.max(rect[0]);
            let top = y.max(rect[1]);
            let right = (rect[0] + rect[2]).min(x.saturating_add(i32::try_from(area[2])?));
            let bottom = (rect[1] + rect[3]).min(y.saturating_add(i32::try_from(area[3])?));
            ensure!(right > left && bottom > top, "主显示器没有可用工作区");
            rect = [left, top, right - left, bottom - top];
        }
        Ok(self.logical(rect))
    }
}

fn wait_for(mut check: impl FnMut() -> Result<bool>) -> Result<bool> {
    let until = Instant::now() + Duration::from_millis(600);
    loop {
        if check()? {
            return Ok(true);
        }
        if Instant::now() >= until {
            return Ok(false);
        }
        thread::sleep(Duration::from_millis(25));
    }
}

pub(super) fn work_area() -> io::Result<[i32; 4]> {
    Desktop::connect()
        .and_then(|d| d.area())
        .map_err(io::Error::other)
}
pub(super) fn bounds(pid: u32) -> io::Result<[i32; 4]> {
    Desktop::connect()
        .and_then(|d| {
            let win = d.window(pid)?;
            ensure!(
                d.conn.get_window_attributes(win)?.reply()?.map_state == MapState::VIEWABLE,
                "窗口当前不可见"
            );
            Ok(d.logical(d.rect(win)?))
        })
        .map_err(io::Error::other)
}
pub(super) fn activate(pid: u32) -> io::Result<bool> {
    Desktop::connect()
        .and_then(|d| {
            let win = d.window(pid)?;
            d.supports("_NET_ACTIVE_WINDOW")?;
            d.event(win, "_NET_ACTIVE_WINDOW", [2, 0, 0, 0, 0])?;
            wait_for(|| {
                Ok(d.values(d.root, "_NET_ACTIVE_WINDOW", AtomEnum::WINDOW)?
                    .first()
                    == Some(&win))
            })
        })
        .map_err(io::Error::other)
}
pub(super) fn place(pid: u32, bounds: [i32; 4]) -> io::Result<bool> {
    Desktop::connect()
        .and_then(|d| {
            let win = d.window(pid)?;
            d.supports("_NET_MOVERESIZE_WINDOW")?;
            if d.conn.get_window_attributes(win)?.reply()?.map_state != MapState::VIEWABLE {
                d.conn.map_window(win)?.check()?;
            }
            let current = d.values(win, "_NET_WM_STATE", AtomEnum::ATOM)?;
            let mut cleared = Vec::new();
            for key in [
                "_NET_WM_STATE_FULLSCREEN",
                "_NET_WM_STATE_MAXIMIZED_HORZ",
                "_NET_WM_STATE_MAXIMIZED_VERT",
            ] {
                let atom = d.atom(key)?;
                if current.contains(&atom) {
                    d.event(win, "_NET_WM_STATE", [0, atom, 0, 2, 0])?;
                    cleared.push(atom);
                }
            }
            if !cleared.is_empty()
                && !wait_for(|| {
                    let state = d.values(win, "_NET_WM_STATE", AtomEnum::ATOM)?;
                    Ok(cleared.iter().all(|atom| !state.contains(atom)))
                })?
            {
                return Ok(false);
            }
            let [l, r, t, b] = d.extents(win)?;
            let [x, y, w, h] = bounds.map(|v| (f64::from(v) * d.scale).round() as i32);
            ensure!(w > l + r && h > t + b, "指定尺寸小于窗口边框");
            // NorthWest gravity, all four fields present, source = pager.
            d.event(
                win,
                "_NET_MOVERESIZE_WINDOW",
                [
                    1 | (15 << 8) | (2 << 12),
                    x as u32,
                    y as u32,
                    (w - l - r) as u32,
                    (h - t - b) as u32,
                ],
            )?;
            wait_for(|| Ok(d.logical(d.rect(win)?) == bounds))
        })
        .map_err(io::Error::other)
}
