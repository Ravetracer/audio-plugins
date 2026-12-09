//! The envelope editor (Zest's `Envelope` widget): the plot of an
//! `EnvelopeParams`' points and the drag of one of them.
//!
//! The points are read from the free-form arrays (`envdtN`, `PenvvalN`),
//! which the engine keeps in step with the ADSR knobs while free mode is
//! off. A drag in free mode writes the arrays; with free mode off it
//! writes the knob the point stands for, as Zest does, since the engine
//! would overwrite the arrays from the knobs.

use std::fmt::Write as _;

use ferrozyn_engine::globals::MAX_ENVELOPE_POINTS;
use ferrozyn_engine::ports::Value;

use super::model::Model;

/// An envelope's points as Zest holds them: times in milliseconds, values
/// in -1..1.
pub struct Points {
    pub ms: Vec<f32>,
    pub y: Vec<f32>,
    pub sustain: i32,
    pub free: bool,
    pub mode: i32,
}

pub fn read(m: &mut Model, base: &str) -> Points {
    let n = m.value(&format!("{base}Penvpoints")).map_or(4, |v| v.as_i());
    #[allow(clippy::cast_sign_loss)]
    let n = n.clamp(2, MAX_ENVELOPE_POINTS as i32) as usize;
    let mut ms = Vec::with_capacity(n + 1);
    let mut y = Vec::with_capacity(n);
    // Zest's total time adds one time past the last point; keep it.
    for i in 0..=n.min(MAX_ENVELOPE_POINTS - 1) {
        ms.push(m.value(&format!("{base}envdt{i}")).map_or(0.0, |v| v.as_f()) * 1000.0);
    }
    for i in 0..n {
        #[allow(clippy::cast_precision_loss)]
        let v = m.value(&format!("{base}Penvval{i}")).map_or(64, |v| v.as_i()) as f32;
        y.push(2.0 * v / 127.0 - 1.0);
    }
    Points {
        ms,
        y,
        sustain: m.value(&format!("{base}Penvsustain")).map_or(-1, |v| v.as_i()),
        free: m.value(&format!("{base}Pfreemode")).is_some_and(|v| v.as_t()),
        mode: m.value(&format!("{base}Envmode")).map_or(1, |v| v.as_i()),
    }
}

impl Points {
    pub fn len(&self) -> usize {
        self.y.len()
    }

    /// `get_x_points`: the normalised running sum of the times, from 0 to
    /// 1, each at least 0.0001 past the one before.
    pub fn xs(&self) -> Vec<f32> {
        let n = self.len();
        let mut sum = 0.0;
        let mut xs: Vec<f32> = self.ms[..n]
            .iter()
            .map(|t| {
                sum += t;
                sum
            })
            .collect();
        let lo = xs.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let span = if hi > lo { hi - lo } else { 1.0 };
        for x in &mut xs {
            *x = (*x - lo) / span;
        }
        xs[0] = 0.0;
        xs[n - 1] = 1.0;
        let mut prev = -99.0;
        for x in &mut xs {
            if *x - prev < 0.0001 {
                *x = prev + 0.0001;
            }
            prev = *x;
        }
        xs
    }

    /// The length shown under the editor (`update_time`).
    pub fn total(&self) -> String {
        let t: f32 = self.ms.iter().sum();
        let (v, unit) = if t > 1000.0 { (t / 1000.0, "  sec") } else { (t, " msec") };
        let mut s = format!("{v}");
        s.truncate(5);
        s + unit
    }
}

/// The plot in pixels of a `w` x `h` box: the line, the two fills, the
/// points and the sustain line's x.
pub struct Plot {
    pub line: String,
    pub over: String,
    pub under: String,
    pub points: Vec<(f32, f32)>,
    pub sustain_x: f32,
}

pub fn plot(p: &Points, w: f32, h: f32) -> Plot {
    let xs = p.xs();
    let pts: Vec<(f32, f32)> = xs.iter().zip(&p.y).map(|(x, y)| (w * x, h / 2.0 * (1.0 - y))).collect();
    let mut line = String::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        let _ = write!(line, "{}{x:.2} {y:.2} ", if i == 0 { "M " } else { "L " });
    }
    let body = pts.iter().fold(String::new(), |mut s, (x, y)| {
        let _ = write!(s, "L {x:.2} {y:.2} ");
        s
    });
    let over = format!("M 0 {h:.2} {body}L {w:.2} {h:.2} Z");
    let under = format!("M 0 0 {body}L {w:.2} 0 Z");
    #[allow(clippy::cast_sign_loss)]
    let sustain_x = usize::try_from(p.sustain).ok().and_then(|s| pts.get(s)).map_or(-1.0, |pt| pt.0.round());
    Plot { line, over, under, points: pts, sustain_x }
}

/// The nearest point to (`mx`, `my`) in a `w` x `h` plot.
pub fn pick(p: &Points, w: f32, h: f32, mx: f32, my: f32) -> i32 {
    let xs = p.xs();
    let mut best = (0, f32::INFINITY);
    for (i, (x, y)) in xs.iter().zip(&p.y).enumerate() {
        let d = (mx - w * x).powi(2) + (my - (h / 2.0 - h / 2.0 * y)).powi(2);
        if d < best.1 {
            best = (i, d);
        }
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    let i = best.0 as i32;
    i
}

/// A drag of one point (`onMouseMove`), from a snapshot taken at the press.
pub struct Drag {
    pub base: String,
    pub sel: usize,
    pub points: Points,
}

/// `cvt_x`: milliseconds to seconds on the old 0..127 time grid.
fn cvt_x(ms: f32) -> f32 {
    let f = ((ms / 10.0 + 1.0).log2() * 127.0 / 12.0).clamp(0.0, 127.0);
    (2f32.powf(12.0 * f / 127.0) - 1.0) / 100.0
}

/// `cvt_y`: -1..1 to 0..127.
fn cvt_y(y: f32) -> i32 {
    #[allow(clippy::cast_possible_truncation)]
    let v = (127.0 * (y + 1.0) / 2.0).clamp(0.0, 127.0) as i32;
    v
}

impl Drag {
    /// Moves the point by (`dx`, `dy`) pixels of a `w` x `h` plot and
    /// writes what changed.
    pub fn moved(&mut self, m: &mut Model, w: f32, h: f32, dx: f32, dy: f32) {
        let p = &mut self.points;
        let n = p.len();
        let s = self.sel;
        if s >= n {
            return;
        }
        let scalex = 4.0 * (p.ms[s] + 10.0);
        let dt = scalex * dx / w.max(1.0);
        let dv = 2.0 * dy / h.max(1.0);
        let ends = s == 0 || s == n - 1;
        if !ends {
            p.ms[s] = (p.ms[s] + dt).clamp(0.0, 40950.0);
        }
        p.y[s] = (p.y[s] - dv).clamp(-1.0, 1.0);
        let b = &self.base;
        if p.free {
            if !ends {
                m.set(&format!("{b}envdt{s}"), Value::F(p.ms[s] / 1000.0));
            }
            #[allow(clippy::cast_possible_truncation)]
            let v = ((p.y[s] + 1.0) / 2.0 * 127.0).round().clamp(0.0, 127.0) as i32;
            m.set(&format!("{b}Penvval{s}"), Value::I(v));
            return;
        }
        // Not free: the point stands for a knob, or for nothing.
        let dts: &[&str] = match p.mode {
            1 | 2 | 4 => &["", "A_dt", "D_dt", "R_dt"],
            3 | 5 => &["", "A_dt", "R_dt"],
            _ => &[],
        };
        let vals: &[&str] = match p.mode {
            1 | 2 => &["", "", "PS_val", ""],
            3 | 5 => &["PA_val", "", "PR_val"],
            4 => &["PA_val", "PD_val", "", "PR_val"],
            _ => &[],
        };
        if !ends
            && dx != 0.0
            && let Some(name) = dts.get(s).filter(|n| !n.is_empty())
        {
            m.set(&format!("{b}{name}"), Value::F(cvt_x(p.ms[s])));
        }
        if let Some(name) = vals.get(s).filter(|n| !n.is_empty()) {
            m.set(&format!("{b}{name}"), Value::I(cvt_y(p.y[s])));
        }
    }
}
