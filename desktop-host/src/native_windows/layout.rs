use super::{Request, Windows};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashSet, io};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::RECT,
    UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA},
};

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Layout {
    #[serde(rename = "type")]
    kind: String,
    start_x: i32,
    start_y: i32,
    width: i32,
    height: i32,
    col: i32,
    space_x: i32,
    space_y: i32,
    offset_x: i32,
    offset_y: i32,
    ids: HashSet<String>,
    seqlist: HashSet<i64>,
    order_by: String,
}

fn grid(n: usize) -> (usize, usize) {
    if n <= 2 {
        return (n.max(1), 1);
    }
    let mut best = None;
    for cols in 2usize..=32 {
        for rows in cols.saturating_sub(2).max(1)..=cols {
            let capacity = rows * cols;
            if capacity >= n && best.is_none_or(|(c, r)| capacity <= c * r) {
                best = Some((cols, rows));
            }
        }
    }
    best.unwrap_or_else(|| {
        let cols = (n as f64).sqrt().ceil() as usize;
        (cols, n.div_ceil(cols))
    })
}

fn default_if_zero(n: i32, default: i32) -> i32 {
    if n == 0 {
        default
    } else {
        n
    }
}

#[cfg(windows)]
fn work_area() -> io::Result<[i32; 4]> {
    let mut work = RECT::default();
    // The Rust host has the default Windows logical coordinate space.
    if unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok([
        work.left,
        work.top,
        work.right - work.left,
        work.bottom - work.top,
    ])
}
#[cfg(target_os = "linux")]
use crate::linux_window::work_area;
#[cfg(target_os = "macos")]
use crate::macos_window::work_area;

pub(super) fn arrange(
    windows: &mut Windows,
    request: &Request,
    authorized: impl Fn(&str, u32) -> bool,
) -> io::Result<Value> {
    let mut layout: Layout = serde_json::from_value(request.params.clone())?;
    let mut selected = Vec::new();
    for (id, w) in &mut windows.entries {
        let included = if layout.ids.is_empty() {
            layout.seqlist.is_empty() || layout.seqlist.contains(&w.seq)
        } else {
            layout.ids.contains(id)
        };
        if included
            && w.session == request.session
            && w.registered
            && w.pid.is_some_and(|pid| authorized(id, pid))
            && w.process.running()?
        {
            selected.push(w);
        }
    }
    if selected.is_empty() {
        return Ok(json!({"arranged":0}));
    }
    selected.sort_by_key(|w| w.seq);
    if layout.order_by.eq_ignore_ascii_case("desc") {
        selected.reverse();
    }
    let [left, top, area_width, area_height] = work_area()?;
    if request.method == "arrangeFlexable" {
        let (cols, rows) = grid(selected.len());
        layout.col = cols as i32;
        layout.width = area_width / layout.col;
        layout.height = area_height / rows as i32;
    }
    let cols = i64::from(default_if_zero(layout.col, 3).max(1));
    let width = default_if_zero(layout.width, 640).max(300);
    let height = default_if_zero(layout.height, 480).max(200);
    let mut arranged = 0;
    let mut first_error = None;
    for (index, window) in selected.into_iter().enumerate() {
        let i = index as i64;
        let (dx, dy) = if layout.kind == "diagonal" {
            (
                i * i64::from(default_if_zero(layout.offset_x, 50)),
                i * i64::from(default_if_zero(layout.offset_y, 50)),
            )
        } else {
            (
                i % cols * (i64::from(width) + i64::from(layout.space_x)),
                i / cols * (i64::from(height) + i64::from(layout.space_y)),
            )
        };
        let x = i32::try_from(i64::from(left) + i64::from(layout.start_x) + dx);
        let y = i32::try_from(i64::from(top) + i64::from(layout.start_y) + dy);
        if let (Ok(x), Ok(y)) = (x, y) {
            match window.process.place([x, y, width, height]) {
                Ok(true) => arranged += 1,
                Ok(false) if first_error.is_none() => {
                    first_error = Some(io::Error::other(format!(
                        "窗口 #{} 未确认目标位置或尺寸",
                        window.seq
                    )));
                }
                Err(err) if first_error.is_none() => first_error = Some(err),
                _ => (),
            }
        }
    }
    if let Some(err) = first_error {
        return Err(io::Error::other(format!("已排列 {arranged} 个窗口。{err}")));
    }
    Ok(json!({"arranged":arranged}))
}

#[cfg(test)]
mod tests {
    #[test]
    fn flexible_grid_preserves_legacy_breakpoints() {
        for (n, grid) in [
            (1, (1, 1)),
            (2, (2, 1)),
            (3, (3, 1)),
            (4, (2, 2)),
            (5, (3, 2)),
            (7, (4, 2)),
            (9, (3, 3)),
            (1025, (33, 32)),
        ] {
            assert_eq!(super::grid(n), grid);
        }
    }
}
