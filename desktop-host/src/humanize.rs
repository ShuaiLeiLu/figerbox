//! Behavioral biometrics humanization engine (ported from Moltskin-Browser MIT `humanize.py`):
//! - Per-window/tab cursor position memory (prevents robotic `(0,0)` teleportation)
//! - Fitts's Law duration scaling + Flash & Hogan minimum-jerk velocity profile
//! - Cubic Bézier forearm/wrist arc + damped 8-12 Hz physiological tremor + secondary overshoot
//! - Inertial momentum wheel scrolling
//! - Keystroke dwell + digraph flight cadence

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Copy)]
pub struct MouseSample {
    pub x: f64,
    pub y: f64,
    pub dt_ms: u64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct CursorSnapshot {
    pub x: f64,
    pub y: f64,
    pub viewport_w: f64,
    pub viewport_h: f64,
    pub updated_ms: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct ScrollStep {
    pub delta_x: i64,
    pub delta_y: i64,
    pub dt_ms: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct KeyCadence {
    pub flight_ms: u64,
    pub dwell_ms: u64,
}

struct XorShift64(u64);

impl XorShift64 {
    fn from_clock(salt: u64) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15);
        let seed = (nanos ^ salt.wrapping_mul(0x517c_c1b7_2722_0a95)) | 1;
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
        let unit = (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64);
        lo + (hi - lo) * unit
    }

    fn gauss(&mut self, mean: f64, std_dev: f64) -> f64 {
        let u1 = self.uniform(1e-6, 1.0);
        let u2 = self.uniform(0.0, 1.0);
        let z0 = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
        mean + z0 * std_dev
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

static CURSOR_MEM: OnceLock<Mutex<HashMap<String, CursorSnapshot>>> = OnceLock::new();

fn cursor_mem() -> &'static Mutex<HashMap<String, CursorSnapshot>> {
    CURSOR_MEM.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cursor_key(window_id: &str, target_id: &str) -> String {
    format!("{window_id}::{target_id}")
}

pub fn get_or_seed_cursor(
    window_id: &str,
    target_id: &str,
    viewport_w: f64,
    viewport_h: f64,
) -> (f64, f64) {
    let key = cursor_key(window_id, target_id);
    let mut map = cursor_mem().lock().unwrap();
    if let Some(cur) = map.get(&key) {
        return (cur.x, cur.y);
    }
    let mut rng = XorShift64::from_clock(map.len() as u64 + 17);
    let vw = viewport_w.max(320.0);
    let vh = viewport_h.max(240.0);
    let sx = (vw * rng.uniform(0.22, 0.76)).round();
    let sy = (vh * rng.uniform(0.14, 0.54)).round();
    map.insert(
        key,
        CursorSnapshot {
            x: sx,
            y: sy,
            viewport_w: vw,
            viewport_h: vh,
            updated_ms: now_ms(),
        },
    );
    if map.len() > 256 {
        let oldest_key = map
            .iter()
            .min_by_key(|(_, v)| v.updated_ms)
            .map(|(k, _)| k.clone());
        if let Some(k) = oldest_key {
            map.remove(&k);
        }
    }
    (sx, sy)
}

pub fn update_cursor(
    window_id: &str,
    target_id: &str,
    x: f64,
    y: f64,
    viewport_w: f64,
    viewport_h: f64,
) {
    let key = cursor_key(window_id, target_id);
    let mut map = cursor_mem().lock().unwrap();
    map.insert(
        key,
        CursorSnapshot {
            x,
            y,
            viewport_w: viewport_w.max(320.0),
            viewport_h: viewport_h.max(240.0),
            updated_ms: now_ms(),
        },
    );
}

pub fn last_cursor_for_window(window_id: &str) -> Option<CursorSnapshot> {
    let prefix = format!("{window_id}::");
    let map = cursor_mem().lock().unwrap();
    map.iter()
        .filter(|(k, _)| k.starts_with(&prefix))
        .max_by_key(|(_, v)| v.updated_ms)
        .map(|(_, v)| *v)
}

/// Flash & Hogan (1985) minimum-jerk trajectory profile: `s(u) = 10u^3 - 15u^4 + 6u^5`.
fn min_jerk(u: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    u * u * u * (10.0 + u * (-15.0 + 6.0 * u))
}

fn cubic_bezier(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    s: f64,
) -> (f64, f64) {
    let inv = 1.0 - s;
    let b0 = inv * inv * inv;
    let b1 = 3.0 * inv * inv * s;
    let b2 = 3.0 * inv * s * s;
    let b3 = s * s * s;
    (
        b0 * p0.0 + b1 * p1.0 + b2 * p2.0 + b3 * p3.0,
        b0 * p0.1 + b1 * p1.1 + b2 * p2.1 + b3 * p3.1,
    )
}

fn segment_samples(
    start: (f64, f64),
    end: (f64, f64),
    duration_sec: f64,
    arc_scale: f64,
    tremor_px: f64,
    rng: &mut XorShift64,
) -> Vec<MouseSample> {
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    let dist = dx.hypot(dy);
    if dist < 1.2 {
        return vec![MouseSample {
            x: end.0.round(),
            y: end.1.round(),
            dt_ms: ((duration_sec * 1000.0).round() as u64).max(8),
        }];
    }

    let avg_dt = rng.uniform(0.009, 0.013);
    let steps = ((duration_sec / avg_dt).round() as usize).clamp(5, 42);
    let ux = dx / dist;
    let uy = dy / dist;
    let nx = -uy;
    let ny = ux;

    let bow_sign = if rng.uniform(0.0, 1.0) < 0.5 { -1.0 } else { 1.0 };
    let bow1 = dist * arc_scale * bow_sign * rng.uniform(0.7, 1.25);
    let bow2 = dist
        * arc_scale
        * bow_sign
        * if rng.uniform(0.0, 1.0) < 0.75 {
            rng.uniform(0.45, 1.05)
        } else {
            rng.uniform(-0.45, 0.25)
        };

    let t1 = rng.uniform(0.24, 0.38);
    let t2 = rng.uniform(0.62, 0.78);
    let p1 = (start.0 + dx * t1 + nx * bow1, start.1 + dy * t1 + ny * bow1);
    let p2 = (start.0 + dx * t2 + nx * bow2, start.1 + dy * t2 + ny * bow2);

    let skew = rng.uniform(0.82, 0.92);
    let tremor_freq = rng.uniform(7.5, 11.5) * 2.0 * std::f64::consts::PI * duration_sec;
    let ph_x = rng.uniform(0.0, 2.0 * std::f64::consts::PI);
    let ph_y = rng.uniform(0.0, 2.0 * std::f64::consts::PI);

    let base_dt = duration_sec / steps as f64;
    let mut raw_dts = Vec::with_capacity(steps);
    let mut sum_dt = 0.0;
    for _ in 0..steps {
        let dt = rng.gauss(base_dt, base_dt * 0.14).max(0.005);
        sum_dt += dt;
        raw_dts.push(dt);
    }
    let scale = duration_sec / sum_dt.max(1e-4);

    let mut samples = Vec::with_capacity(steps);
    let mut elapsed = 0.0;
    let mut pending_sec = 0.0;
    let mut last_xy = (start.0.round(), start.1.round());

    for (i, raw_dt) in raw_dts.into_iter().enumerate() {
        let idx = i + 1;
        let dt = raw_dt * scale;
        elapsed += dt;
        pending_sec += dt;
        let tau = if idx == steps {
            1.0
        } else {
            (elapsed / duration_sec).min(1.0)
        };
        let s = min_jerk(tau.powf(skew));
        let (mut bx, mut by) = cubic_bezier(start, p1, p2, end, s);
        if idx < steps && tremor_px > 0.0 {
            let env = (std::f64::consts::PI * tau).sin() * (1.0 - 0.35 * tau);
            bx += tremor_px * env * (tremor_freq * tau + ph_x).sin();
            by += tremor_px * env * (tremor_freq * 0.87 * tau + ph_y).cos();
        }
        let xy = if idx == steps {
            (end.0.round(), end.1.round())
        } else {
            (bx.round(), by.round())
        };
        if xy == last_xy && idx < steps {
            continue;
        }
        samples.push(MouseSample {
            x: xy.0,
            y: xy.1,
            dt_ms: ((pending_sec * 1000.0).round() as u64).max(5),
        });
        last_xy = xy;
        pending_sec = 0.0;
    }

    if samples
        .last()
        .is_none_or(|s| (s.x - end.0.round()).abs() > 0.5 || (s.y - end.1.round()).abs() > 0.5)
    {
        samples.push(MouseSample {
            x: end.0.round(),
            y: end.1.round(),
            dt_ms: ((pending_sec * 1000.0).round() as u64).max(6),
        });
    }
    samples
}

/// Generate a biomechanically grounded mouse trajectory from `start` to `end`
/// with Fitts's Law timing, minimum-jerk velocity bell, cubic Bézier curvature,
/// physiological tremor, and occasional secondary corrective overshoot.
pub fn generate_mouse_trajectory(
    start: (f64, f64),
    end: (f64, f64),
    target_width: f64,
    allow_overshoot: bool,
) -> Vec<MouseSample> {
    let mut rng = XorShift64::from_clock((start.0 as u64) ^ ((end.1 as u64) << 16));
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    let dist = dx.hypot(dy);
    if dist < 2.0 {
        return vec![MouseSample {
            x: end.0.round(),
            y: end.1.round(),
            dt_ms: 10,
        }];
    }

    // Fitts's Law: MT = a + b * log2(1 + D/W), clamped to keep interactive tasks responsive.
    let id = (1.0 + dist / target_width.max(12.0)).log2();
    let duration = (0.075 + 0.068 * id * rng.uniform(0.88, 1.14)).clamp(0.11, 0.52);

    // Occasional natural overshoot on medium/long sweeps (> 140 px)
    if allow_overshoot && dist > 140.0 && rng.uniform(0.0, 1.0) < 0.34 {
        let ux = dx / dist;
        let uy = dy / dist;
        let nx = -uy;
        let ny = ux;
        let over_dist = rng.uniform(5.0, 14.0).min(dist * 0.07);
        let lat = rng.uniform(-5.0, 5.0);
        let overshoot_pt = (
            (end.0 + ux * over_dist + nx * lat).max(2.0),
            (end.1 + uy * over_dist + ny * lat).max(2.0),
        );
        let mut main_seg = segment_samples(start, overshoot_pt, duration * 0.84, 0.085, 0.9, &mut rng);
        let corr_seg = segment_samples(overshoot_pt, end, (duration * 0.24).clamp(0.045, 0.11), 0.04, 0.25, &mut rng);
        main_seg.extend(corr_seg);
        return main_seg;
    }

    segment_samples(start, end, duration, 0.09, 0.85, &mut rng)
}

/// Generate inertial momentum mouse-wheel steps that accelerate briefly then decay exponentially.
pub fn generate_scroll_steps(delta_x: i64, delta_y: i64) -> Vec<ScrollStep> {
    let total = delta_x.abs().max(delta_y.abs());
    if total < 40 {
        return vec![ScrollStep {
            delta_x,
            delta_y,
            dt_ms: 0,
        }];
    }
    let mut rng = XorShift64::from_clock(total as u64 + 31);
    let n = ((total as f64 / 95.0).round() as usize).clamp(4, 14);
    let mut weights = Vec::with_capacity(n);
    let mut w_sum = 0.0;
    for i in 0..n {
        let u = i as f64 / (n - 1).max(1) as f64;
        // Quick ramp up then smooth inertial decay
        let w = (0.35 + (std::f64::consts::PI * u.powf(0.68)).sin() * 1.15) * rng.uniform(0.86, 1.14);
        w_sum += w;
        weights.push(w);
    }

    let mut steps = Vec::with_capacity(n);
    let mut acc_x = 0i64;
    let mut acc_y = 0i64;
    for (i, w) in weights.into_iter().enumerate() {
        let is_last = i + 1 == n;
        let sx = if is_last {
            delta_x - acc_x
        } else {
            ((delta_x as f64) * (w / w_sum)).round() as i64
        };
        let sy = if is_last {
            delta_y - acc_y
        } else {
            ((delta_y as f64) * (w / w_sum)).round() as i64
        };
        acc_x += sx;
        acc_y += sy;
        let dt_ms = if i == 0 {
            0
        } else {
            rng.uniform(16.0, 38.0).round() as u64
        };
        if sx != 0 || sy != 0 {
            steps.push(ScrollStep {
                delta_x: sx,
                delta_y: sy,
                dt_ms,
            });
        }
    }
    steps
}

/// Sample human keystroke flight (pre-key pause) and dwell (keyDown->keyUp hold) timings.
pub fn sample_key_cadence(prev: Option<char>, curr: char, idx: usize) -> KeyCadence {
    let mut rng = XorShift64::from_clock((curr as u64).wrapping_mul(131) ^ idx as u64);
    let base_flight = if prev == Some(curr) {
        // Repeated key takes slightly longer for same-finger lift
        rng.uniform(62.0, 108.0)
    } else if matches!(curr, ' ' | ',' | '.' | '!' | '?' | '\n') {
        rng.uniform(55.0, 125.0)
    } else if curr.is_ascii_uppercase() {
        rng.uniform(52.0, 96.0)
    } else {
        rng.uniform(34.0, 82.0)
    };
    let dwell = rng.uniform(28.0, 68.0);
    KeyCadence {
        flight_ms: base_flight.round() as u64,
        dwell_ms: dwell.round() as u64,
    }
}

pub fn sample_click_hold_ms() -> u64 {
    let mut rng = XorShift64::from_clock(73);
    rng.uniform(38.0, 88.0).round() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_memory_persists_per_window_tab_and_trajectory_ends_at_target() {
        let (sx, sy) = get_or_seed_cursor("w_hum", "t_1", 1280.0, 800.0);
        assert!(sx >= 200.0 && sy >= 100.0);
        update_cursor("w_hum", "t_1", 420.0, 310.0, 1280.0, 800.0);
        assert_eq!(get_or_seed_cursor("w_hum", "t_1", 1280.0, 800.0), (420.0, 310.0));
        assert_eq!(last_cursor_for_window("w_hum").unwrap().x, 420.0);

        let traj = generate_mouse_trajectory((420.0, 310.0), (960.0, 620.0), 40.0, true);
        assert!(traj.len() >= 5);
        let last = traj.last().unwrap();
        assert_eq!((last.x, last.y), (960.0, 620.0));
    }

    #[test]
    fn inertial_scroll_preserves_exact_total_delta() {
        let steps = generate_scroll_steps(0, 640);
        assert!(steps.len() >= 4);
        let sum_y: i64 = steps.iter().map(|s| s.delta_y).sum();
        assert_eq!(sum_y, 640);
    }
}
