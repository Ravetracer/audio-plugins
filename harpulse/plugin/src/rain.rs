//! The rain: taps in a beam, strings in the space below them, what the pointer
//! does there, and the settings of what is selected. How drops fall is
//! `harpulse_engine::rain`; that works in parts of the field's width, this in
//! the window's coordinates.
//!
//! What is selected has settings that the editor's rows treat like parameters:
//! they have ids from [`PROPS`] up, which no host ever sees.

use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::OnceLock;

use aura::prelude::*;
use harpulse_engine::rain::{
    Answer, HEIGHT, LONGEST, LOWEST_TAP, Layout, Line, MAX_LINES, MAX_TAPS, Rain, SHORTEST, Sky, Sound, Tap, Weather,
    crossing,
};
use harpulse_engine::seq::{FIRST_TAP, Length};
use harpulse_engine::tables::{note_name, parse_note};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::editor::ui::{Curve, Handle, LineName, Rainfall, TapView};
use crate::editor::{AppWindow, Frame, Model, Rng, colour, sync, to_f32};
use crate::params::{PluginParams, infos};
use crate::bank::{self, Step};

// The field in the window.
const LEFT: f64 = 46.0;
const TOP: f64 = 136.0;
const WIDE: f64 = 784.0;
/// The beam the taps are in.
const BEAM: (f64, f64) = (94.0, 114.0);
/// Room for a tap's head.
const HEAD: f64 = 24.0;

type P = [f64; 2];

fn px(p: P) -> P {
    [LEFT + WIDE * p[0], TOP + WIDE * p[1]]
}
fn field(x: f32, y: f32) -> P {
    [(f64::from(x) - LEFT) / WIDE, (f64::from(y) - TOP) / WIDE]
}
fn far(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn mid(a: P, b: P, t: f64) -> P {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// How far `p` is from the line from `a` to `b`, and where along it.
fn beside(p: P, a: P, b: P) -> (f64, f64) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let long = d[0] * d[0] + d[1] * d[1];
    let t = if long > 0.0 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / long).clamp(0.0, 1.0) } else { 0.0 };
    (far(p, mid(a, b, t)), t)
}

// ---- what is selected ------------------------------------------------------

pub const PROPS: u32 = 1000;

/// Settings of taps, then of strings.
pub mod prop {
    pub const RATE: u32 = 1000;
    pub const DROPS: u32 = 1001;
    pub const BEATS: u32 = 1002;
    pub const LATE: u32 = 1003;
    pub const PUSH: u32 = 1004;
    pub const AIM: u32 = 1005;
    pub const PLAYS: u32 = 1006;
    pub const OF: u32 = 1007;
    pub const CHANCE: u32 = 1008;
    pub const CHANNEL: u32 = 1009;
    pub const LOCKED: u32 = 1010;
    pub const ON: u32 = 1011;

    pub const SOUND: u32 = 1020;
    pub const KEY: u32 = 1021;
    pub const LENGTH: u32 = 1022;
    pub const ANGLE: u32 = 1023;
    pub const LINE_PLAYS: u32 = 1024;
    pub const LINE_OF: u32 = 1025;
    pub const LINE_CHANNEL: u32 = 1026;
    pub const LINE_LOCKED: u32 = 1027;
}

/// Drops in beats, from the slowest.
const RATES: [(u8, u8); 16] = [
    (1, 16),
    (1, 8),
    (1, 6),
    (1, 4),
    (1, 3),
    (1, 2),
    (2, 3),
    (3, 4),
    (1, 1),
    (4, 3),
    (3, 2),
    (2, 1),
    (3, 1),
    (4, 1),
    (6, 1),
    (8, 1),
];

/// The rate in the list that is nearest.
fn nearest_rate(t: &Tap) -> usize {
    let speed = |d: u8, b: u8| (f64::from(d) / f64::from(b)).ln();
    let now = speed(t.drops, t.beats);
    let off = |n: &usize| (speed(RATES[*n].0, RATES[*n].1) - now).abs();
    (0..RATES.len()).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(0)
}

/// As musicians write it where they can.
pub fn rate_text(drops: u8, beats: u8) -> String {
    let (d, b) = (u32::from(drops), u32::from(beats));
    // A straight, a dotted and a triplet note of a whole's `n`th part.
    for n in [1, 2, 4, 8, 16, 32, 64] {
        for (num, den, mark) in [(1, 1, ""), (3, 2, "."), (2, 3, "T")] {
            if b * n * den == 4 * num * d && !(n == 1 && den != 1) {
                return format!("1/{n}{mark}");
            }
        }
    }
    if b.is_multiple_of(4 * d) { format!("{}/1", b / (4 * d)) } else { format!("{d} in {b}") }
}

fn percent(v: f64) -> String {
    format!("{:.0} %", v * 100.0)
}

/// Their names, ranges and defaults, in the shape of parameters.
pub fn info(id: u32) -> Option<&'static ParamInfo> {
    static ALL: OnceLock<Vec<ParamInfo>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        use ParamValueKind::{Bool, Float, Int};
        let (tap, line) = (Tap::default(), Line::default());
        #[allow(clippy::cast_precision_loss)]
        let last = (RATES.len() - 1) as f64;
        let mut v = Vec::new();
        let mut add = |id, name, kind, min, max, or| {
            let range = match kind {
                _ if id == prop::LENGTH => ParamRange::Logarithmic { min, max },
                Float => ParamRange::Linear { min, max },
                #[allow(clippy::cast_possible_truncation)]
                _ => ParamRange::Discrete { min: min as i64, max: max as i64 },
            };
            v.push(ParamInfo { id, name, range, kind, default_plain: or, ..infos()[0].clone() });
        };
        add(prop::RATE, "Rate", Int, 0.0, last, 8.0);
        add(prop::DROPS, "Drops", Int, 1.0, 64.0, 1.0);
        add(prop::BEATS, "In Beats", Int, 1.0, 64.0, 1.0);
        add(prop::LATE, "Later", Float, 0.0, 1.0, tap.late);
        add(prop::PUSH, "Push", Float, 0.0, 1.0, tap.push);
        add(prop::AIM, "Aim", Float, -90.0, 90.0, tap.aim);
        add(prop::PLAYS, "Falls", Int, 1.0, 16.0, 1.0);
        add(prop::OF, "Of", Int, 1.0, 16.0, 1.0);
        add(prop::CHANCE, "Chance", Float, 0.0, 1.0, tap.chance);
        add(prop::CHANNEL, "Channel", Int, 0.0, 16.0, 0.0);
        add(prop::LOCKED, "Locked", Bool, 0.0, 1.0, 0.0);
        add(prop::ON, "On", Bool, 0.0, 1.0, 1.0);
        add(prop::SOUND, "Drops here", Int, 0.0, 2.0, 0.0);
        add(prop::KEY, "Note", Int, -1.0, 127.0, -1.0);
        add(prop::LENGTH, "Length", Float, SHORTEST, LONGEST, line.length);
        // 90 is -90 again.
        add(prop::ANGLE, "Angle", Float, -90.0, 89.9, line.angle);
        add(prop::LINE_PLAYS, "Plays", Int, 1.0, 16.0, 1.0);
        add(prop::LINE_OF, "Of", Int, 1.0, 16.0, 1.0);
        add(prop::LINE_CHANNEL, "Channel", Int, 1.0, 16.0, 1.0);
        add(prop::LINE_LOCKED, "Locked", Bool, 0.0, 1.0, 0.0);
        v
    });
    all.iter().find(|i| i.id == id)
}

fn is_tap(id: u32) -> bool {
    id < prop::SOUND
}
fn has_line(s: u128, n: usize) -> bool {
    s & (1 << n) != 0
}
fn has_tap(s: u128, n: usize) -> bool {
    s & (1 << (FIRST_TAP + n)) != 0
}
const ALL_LINES: u128 = (1 << MAX_LINES) - 1;

/// The first tap and the first string that are selected, or what new ones are
/// like, and that string's number.
fn one(p: &PluginParams) -> (Tap, Line, usize) {
    let (l, s) = (p.shared.layout(), p.shared.selected());
    let tap = l.taps().iter().enumerate().find(|t| has_tap(s, t.0)).map(|t| *t.1);
    let line = l.lines().iter().enumerate().find(|t| has_line(s, t.0));
    (tap.unwrap_or_default(), line.map(|t| *t.1).unwrap_or_default(), line.map_or(0, |t| t.0))
}

pub fn value(p: &PluginParams, id: u32) -> f64 {
    let (t, s, _) = one(p);
    let flag = |b| f64::from(u8::from(b));
    match id {
        #[allow(clippy::cast_precision_loss)]
        prop::RATE => nearest_rate(&t) as f64,
        prop::DROPS => t.drops.into(),
        prop::BEATS => t.beats.into(),
        prop::LATE => t.late,
        prop::PUSH => t.push,
        prop::AIM => t.aim,
        prop::PLAYS => t.plays.into(),
        prop::OF => t.of.into(),
        prop::CHANCE => t.chance,
        prop::CHANNEL => t.channel.into(),
        prop::LOCKED => flag(t.locked),
        prop::ON => flag(t.on),
        prop::SOUND => f64::from(s.sound as u8),
        prop::KEY => s.key.map_or(-1.0, f64::from),
        prop::LENGTH => s.length,
        prop::ANGLE => s.angle,
        prop::LINE_PLAYS => s.plays.into(),
        prop::LINE_OF => s.of.into(),
        prop::LINE_CHANNEL => s.channel.into(),
        prop::LINE_LOCKED => flag(s.locked),
        _ => 0.0,
    }
}

/// The value as text; for the note, what the string plays now.
pub fn text(p: &PluginParams, id: u32) -> String {
    let (t, _, n) = one(p);
    match id {
        prop::RATE => rate_text(t.drops, t.beats),
        prop::KEY if value(p, id) < 0.0 => {
            format!("{} by length", note_name(p.shared.pitch[n].load(std::sync::atomic::Ordering::Relaxed)))
        }
        _ => entry(id, value(p, id)),
    }
}

fn entry(id: u32, v: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = v.max(0.0).round() as u8;
    match id {
        prop::RATE => RATES.get(usize::from(n)).map(|r| rate_text(r.0, r.1)).unwrap_or_default(),
        prop::LATE | prop::PUSH | prop::CHANCE => percent(v),
        prop::LENGTH => percent(v / LONGEST),
        prop::AIM | prop::ANGLE => format!("{v:.1}\u{b0}").replace("-0.0", "0.0"),
        prop::CHANNEL if n == 0 => "Strings'".into(),
        prop::SOUND => ["Play it", "Bounce", "Fall through"][usize::from(n.min(2))].into(),
        prop::KEY if v < 0.0 => "By its length".into(),
        prop::KEY => note_name(n),
        _ => n.to_string(),
    }
}

/// What a list has to offer; nothing for numbers.
pub fn entries(id: u32) -> Vec<(f64, String)> {
    let from = |v: Vec<f64>| v.into_iter().map(|v| (v, entry(id, v))).collect();
    let whole = |a: i32, b: i32| (a..=b).map(f64::from).collect::<Vec<_>>();
    match id {
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        prop::RATE => from(whole(0, RATES.len() as i32 - 1)),
        prop::CHANNEL => from(whole(0, 16)),
        prop::LINE_CHANNEL => from(whole(1, 16)),
        prop::SOUND => from(whole(0, 2)),
        prop::KEY => from([vec![-1.0], whole(24, 108)].concat()),
        _ => Vec::new(),
    }
}

pub fn parse(id: u32, text: &str) -> Option<f64> {
    let t = text.trim().trim_end_matches(['%', '\u{b0}']).trim().replace(',', ".");
    let v = if id == prop::KEY { f64::from(parse_note(&t)?) } else { t.parse::<f64>().ok()? };
    Some(match id {
        prop::LATE | prop::PUSH | prop::CHANCE => v / 100.0,
        prop::LENGTH => v / 100.0 * LONGEST,
        _ => v,
    })
}

/// Sets it for everything selected.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn put(p: &PluginParams, id: u32, v: f64) {
    let mut l = *p.shared.layout();
    let sel = p.shared.selected();
    let n = v.max(0.0).round() as u8;
    let on = v > 0.5;
    if is_tap(id) {
        for (_, t) in l.taps.iter_mut().enumerate().take(l.tap_count).filter(|t| has_tap(sel, t.0)) {
            match id {
                prop::RATE => (t.drops, t.beats) = RATES[usize::from(n).min(RATES.len() - 1)],
                prop::DROPS => t.drops = n,
                prop::BEATS => t.beats = n,
                prop::LATE => t.late = v,
                prop::PUSH => t.push = v,
                prop::AIM => t.aim = v,
                prop::PLAYS => (t.plays, t.of) = (n, t.of.max(n)),
                prop::OF => (t.plays, t.of) = (t.plays.min(n), n),
                prop::CHANCE => t.chance = v,
                prop::CHANNEL => t.channel = n,
                prop::LOCKED => t.locked = on,
                prop::ON => t.on = on,
                _ => {}
            }
        }
    } else {
        for (_, s) in l.lines.iter_mut().enumerate().take(l.line_count).filter(|t| has_line(sel, t.0)) {
            match id {
                prop::SOUND => s.sound = [Sound::On, Sound::Silent, Sound::Open][usize::from(n.min(2))],
                prop::KEY => s.key = (v >= 0.0).then_some(n),
                prop::LENGTH => s.length = v,
                prop::ANGLE => s.angle = v,
                prop::LINE_PLAYS => (s.plays, s.of) = (n, s.of.max(n)),
                prop::LINE_OF => (s.plays, s.of) = (s.plays.min(n), n),
                prop::LINE_CHANNEL => s.channel = n,
                prop::LINE_LOCKED => s.locked = on,
                _ => {}
            }
        }
    }
    l.tidy();
    p.shared.set_layout(&l);
}

// ---- the picture -----------------------------------------------------------

/// What the pointer is on. The numbers are the picture's `zone`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    Nothing,
    Line(usize),
    /// An end of a string, the left one or the right.
    End(usize, usize),
    Tap(usize),
    /// The beam, where there is no tap.
    Beam,
    Free,
}

enum Hold {
    /// Drawing a string from here; it is there once it is long enough.
    Draw { from: P, line: Option<usize>, before: Step },
    /// Everything selected, from where it was.
    Move { from: P, layout: Box<Layout>, moved: bool, before: Step },
    /// One end of a string, the other staying where it is.
    Stretch { line: usize, fixed: P, end: usize, before: Step },
}

#[derive(Default)]
pub struct Scene {
    curves: [Rc<VecModel<Curve>>; 4],
    taps: Rc<VecModel<TapView>>,
    names: Rc<VecModel<LineName>>,
    handles: Rc<VecModel<Handle>>,
    hold: Option<Hold>,
    hover: Option<u32>,
    sky: Sky,
    /// How far each string swings, and where it was hit.
    swing: Vec<f32>,
    node: Vec<f64>,
    time: f64,
}

pub fn circle(d: &mut String, c: P, r: f64) {
    // Four curves: as an arc of two halves it would be drawn with corners.
    let k = 0.5523 * r;
    let _ = write!(d, "M{:.1} {:.1}", c[0] - r, c[1]);
    for [a, b, to] in [[[-r, -k], [-k, -r], [0.0, -r]], [[k, -r], [r, -k], [r, 0.0]], [[r, k], [k, r], [0.0, r]], [[-k, r], [-r, k], [-r, 0.0]]] {
        let at = |p: P| [c[0] + p[0], c[1] + p[1]];
        let (a, b, to) = (at(a), at(b), at(to));
        let _ = write!(d, "C{:.1} {:.1} {:.1} {:.1} {:.1} {:.1}", a[0], a[1], b[0], b[1], to[0], to[1]);
    }
    d.push('Z');
}

fn straight(d: &mut String, a: P, b: P) {
    let _ = write!(d, "M{:.1} {:.1}L{:.1} {:.1}", a[0], a[1], b[0], b[1]);
}

/// A string from `a` to `b`, bent aside by `by`.
fn bow(d: &mut String, a: P, b: P, by: f64) {
    let long = far(a, b).max(1e-6);
    let n = [-(b[1] - a[1]) / long * by * 1.33, (b[0] - a[0]) / long * by * 1.33];
    let (p, q) = (mid(a, b, 0.3), mid(a, b, 0.7));
    let _ = write!(
        d,
        "M{:.1} {:.1}C{:.1} {:.1} {:.1} {:.1} {:.1} {:.1}",
        a[0],
        a[1],
        p[0] + n[0],
        p[1] + n[1],
        q[0] + n[0],
        q[1] + n[1],
        b[0],
        b[1]
    );
}

/// A bar around the line from `a` to `b`.
fn bar(d: &mut String, a: P, b: P, r: f64) {
    let long = far(a, b).max(1e-6);
    let n = [-(b[1] - a[1]) / long * r, (b[0] - a[0]) / long * r];
    let _ = write!(
        d,
        "M{:.1} {:.1}L{:.1} {:.1}A{r:.1} {r:.1} 0 0 0 {:.1} {:.1}L{:.1} {:.1}A{r:.1} {r:.1} 0 0 0 {:.1} {:.1}Z",
        a[0] + n[0],
        a[1] + n[1],
        b[0] + n[0],
        b[1] + n[1],
        b[0] - n[0],
        b[1] - n[1],
        a[0] - n[0],
        a[1] - n[1],
        a[0] + n[0],
        a[1] + n[1]
    );
}

/// A drop, its tip pointing to where it comes from.
fn tear(d: &mut String, c: P, v: P, r: f64) {
    let speed = v[0].hypot(v[1]);
    if speed < 0.02 {
        circle(d, c, r);
        return;
    }
    let u = [v[0] / speed, v[1] / speed];
    let tip = r * (1.0 + (speed * 1.8).min(1.5));
    let _ = write!(
        d,
        "M{:.1} {:.1}L{:.1} {:.1}A{r:.1} {r:.1} 0 0 0 {:.1} {:.1}Z",
        c[0] - u[0] * tip,
        c[1] - u[1] * tip,
        c[0] - u[1] * r,
        c[1] + u[0] * r,
        c[0] + u[1] * r,
        c[1] - u[0] * r
    );
}

/// Seconds a ripple is seen for.
const RIPPLE: f64 = 0.55;

impl Scene {
    pub fn attach(&self, ui: &AppWindow) {
        let g = ui.global::<Rainfall>();
        let model = |n: usize| ModelRc::from(Rc::clone(&self.curves[n]));
        g.set_fills(model(0));
        g.set_strokes(model(1));
        g.set_ripples(model(2));
        g.set_flashes(model(3));
        g.set_taps(ModelRc::from(Rc::clone(&self.taps)));
        g.set_names(ModelRc::from(Rc::clone(&self.names)));
        g.set_handles(ModelRc::from(Rc::clone(&self.handles)));
        let mut beam = String::new();
        let half = (BEAM.1 - BEAM.0) / 2.0;
        bar(&mut beam, [LEFT + half, BEAM.0 + half], [LEFT + WIDE - half, BEAM.0 + half], half);
        g.set_beam(beam.into());
    }

    fn at(&self, l: &Layout, x: f32, y: f32) -> At {
        let p = [f64::from(x), f64::from(y)];
        let q = field(x, y);
        if !(-0.02..=1.02).contains(&q[0]) || p[1] < BEAM.0 - 6.0 || q[1] > HEIGHT {
            return At::Nothing;
        }
        // The nearest tap: its head, or its place in the beam.
        let tap = (0..l.tap_count)
            .map(|i| {
                let t = px([l.taps[i].x, l.taps[i].y]);
                let head = far(p, [t[0], t[1] - HEAD / 2.0]);
                let place = if p[1] <= BEAM.1 { (p[0] - t[0]).abs() } else { f64::INFINITY };
                (head.min(place), i)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((d, i)) = tap
            && d < 15.0
        {
            return At::Tap(i);
        }
        if p[1] < BEAM.1 + 4.0 {
            return At::Beam;
        }
        let line = (0..l.line_count)
            .map(|i| {
                let [a, b] = l.lines[i].ends().map(px);
                let (d, t) = beside(p, a, b);
                (d, i, t, far(a, b))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        match line {
            Some((d, i, t, long)) if d < 10.0 => {
                let reach = (11.0 / long).min(0.3);
                if t < reach || t > 1.0 - reach { At::End(i, usize::from(t > 0.5)) } else { At::Line(i) }
            }
            _ => At::Free,
        }
    }

    #[allow(clippy::too_many_lines)]
    pub fn draw(&mut self, ui: &AppWindow, f: &Frame) {
        let g = ui.global::<Rainfall>();
        let shared = &f.p.shared;
        let (s, look) = (f.settings, f.look);
        let l = *shared.layout();
        let sel = shared.selected();
        let bars = shared.style() == 1;
        self.time = (self.time + f.dt) % 1000.0;
        if let Ok(sky) = shared.sky.try_lock() {
            self.sky.clone_from(&sky);
        }
        self.swing.resize(MAX_LINES, 0.0);
        self.node.resize(MAX_LINES, 0.5);

        let keys: Vec<u8> =
            shared.pitch[..l.line_count].iter().map(|k| k.load(std::sync::atomic::Ordering::Relaxed)).collect();
        let kinds = crate::scene::line_kinds(s, shared.lowest.load(std::sync::atomic::Ordering::Relaxed), &keys);
        let tempo = shared.tempo().max(1.0);
        let ring = match s.length {
            Length::Seconds(v) => v,
            Length::Loop(part) => part * 240.0 / tempo,
        };
        let fade = to_f32((-f.dt / (ring * 0.45).clamp(0.05, 4.0)).exp());

        // Strings.
        let ends: Vec<[P; 2]> = l.lines().iter().map(|s| s.ends().map(px)).collect();
        // By kind and thickness, then the silent ones and those drops fall
        // through.
        let mut lines = vec![String::new(); 12];
        let answers = s.weather.resonance.answer != Answer::Never;
        let (mut fills, mut flashes) = (vec![String::new(); 4], Vec::new());
        let mut halo = String::new();
        for (i, line) in l.lines().iter().enumerate() {
            let [a, b] = ends[i];
            let kind = usize::from(kinds[i]);
            if has_line(sel, i) {
                straight(&mut halo, a, b);
            }
            if f.glow[i] >= 1.0 {
                self.swing[i] = 1.0;
                let last = self.sky.splashes.iter().filter(|p| usize::from(p.line) == i && p.loud > 0.0);
                self.node[i] =
                    last.max_by(|a, b| a.t.total_cmp(&b.t)).map_or(0.5, |p| beside(px(p.p), a, b).1).clamp(0.0, 1.0);
            } else {
                self.swing[i] *= fade;
            }
            let swing = self.swing[i];
            match line.sound {
                Sound::Silent if bars => bar(&mut lines[9], a, b, 4.0),
                Sound::Open if bars && swing < 0.02 => bar(&mut lines[10], a, b, 4.0),
                Sound::Silent => straight(&mut lines[9], a, b),
                Sound::Open if swing < 0.02 => straight(&mut lines[10], a, b),
                // One that drops fall through can ring too.
                _ if bars => {
                    bar(&mut fills[kind], a, b, 4.0);
                    if swing >= 0.02 {
                        let mut d = String::new();
                        bar(&mut d, a, b, 4.0 + 5.0 * f64::from(swing));
                        let c = colour(crate::scene::string_colour(&look, kinds[i]));
                        flashes.push(Curve { path: d.into(), colour: c.with_alpha(0.45 * swing), width: 0.0 });
                    }
                }
                _ => {
                    let thick = if line.length > 0.24 { 0 } else { usize::from(line.length < 0.11) + 1 };
                    let d = &mut lines[kind * 3 + thick];
                    if swing < 0.02 {
                        straight(d, a, b);
                    } else {
                        #[allow(clippy::cast_precision_loss)]
                        let beat = (self.time * (38.0 + (i % 24) as f64)).sin();
                        let m = mid(a, b, self.node[i]);
                        let c = colour(crate::scene::string_colour(&look, kinds[i]));
                        let (mut inside, mut edge) = (String::new(), String::new());
                        for (p, q) in [(a, m), (m, b)] {
                            let long = far(p, q);
                            if long < 4.0 {
                                straight(d, p, q);
                                continue;
                            }
                            let by = 11.0 * f64::from(swing) * (0.3 + long / 160.0).min(1.0);
                            bow(d, p, q, by * beat);
                            for by in [by, -by] {
                                bow(&mut edge, p, q, by);
                                bow(&mut inside, p, q, by);
                                inside.push('Z');
                            }
                        }
                        flashes.push(Curve { path: inside.into(), colour: c.with_alpha(0.2), width: 0.0 });
                        flashes.push(Curve { path: edge.into(), colour: c.with_alpha(0.7), width: 1.0 });
                    }
                }
            }
            if !bars && line.sound != Sound::Open {
                circle(&mut fills[3], a, 3.6);
                circle(&mut fills[3], b, 3.6);
            }
        }
        if answers {
            // Where a hit is passed on.
            for (i, a) in l.lines().iter().enumerate().filter(|a| a.1.sound != Sound::Silent) {
                for b in l.lines()[..i].iter().filter(|b| b.sound != Sound::Silent) {
                    if let Some(p) = crossing(a, b) {
                        circle(&mut lines[11], px(p), 5.0);
                    }
                }
            }
        }
        let main = colour(look.main);
        sync(
            &self.curves[0],
            fills
                .into_iter()
                .zip(0u8..)
                .map(|(d, k)| Curve {
                    path: d.into(),
                    colour: if k == 3 { main } else { colour(crate::scene::string_colour(&look, k)) },
                    width: 0.0,
                })
                .collect(),
        );
        sync(
            &self.curves[1],
            lines
                .into_iter()
                .zip(0u8..)
                .map(|(d, k)| match k {
                    9 => Curve { path: d.into(), colour: main.with_alpha(0.5), width: 1.4 },
                    10 => Curve { path: d.into(), colour: main.with_alpha(0.2), width: 1.2 },
                    11 => Curve { path: d.into(), colour: main.with_alpha(0.6), width: 1.2 },
                    _ => Curve {
                        path: d.into(),
                        colour: colour(crate::scene::string_colour(&look, k / 3)),
                        width: [3.0, 2.2, 1.5][usize::from(k % 3)],
                    },
                })
                .collect(),
        );
        sync(&self.curves[3], flashes);
        g.set_halo(halo.into());

        // Drops, where each has just been, and the ripples where they hit.
        let now = f.phase;
        let (mut drops, mut trails) = (String::new(), String::new());
        let r = if bars { 4.4 } else { 5.4 };
        for d in &self.sky.drops {
            if now < d.path.t - 0.1 {
                continue;
            }
            let t = now.clamp(d.path.t, d.until.max(d.path.t));
            let (c, v) = (px(d.path.at(t)), d.path.speed(t));
            if c[1] > TOP + WIDE * HEIGHT + 4.0 || c[0] < 12.0 || c[0] > LEFT + WIDE + 30.0 {
                continue;
            }
            tear(&mut drops, c, v, r);
            let from = (t - 0.22).max(d.path.t);
            if t - from > 0.01 {
                let (a, u) = (d.path.at(from), d.path.speed(from));
                let by = (t - from) / 2.0;
                let (a, m) = (px(a), px([a[0] + u[0] * by, a[1] + u[1] * by]));
                let _ = write!(trails, "M{:.1} {:.1}Q{:.1} {:.1} {:.1} {:.1}", a[0], a[1], m[0], m[1], c[0], c[1]);
            }
        }
        g.set_drops(drops.into());
        g.set_trails(if f.show.show_orbits { trails } else { String::new() }.into());
        let mut ripples = vec![String::new(); 5];
        if f.show.show_notes {
            for s in &self.sky.splashes {
                let age = (now - s.t) * 60.0 / tempo;
                if s.loud > 0.0 && (0.0..RIPPLE).contains(&age) {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let step = (age / RIPPLE * 5.0) as usize;
                    circle(&mut ripples[step.min(4)], px(s.p), 4.0 + (10.0 + 22.0 * s.loud) * age / RIPPLE);
                }
            }
        }
        sync(
            &self.curves[2],
            ripples
                .into_iter()
                .zip([0.6, 0.45, 0.3, 0.18, 0.08])
                .map(|(d, alpha)| Curve { path: d.into(), colour: main.with_alpha(alpha), width: 1.2 })
                .collect(),
        );

        sync(
            &self.taps,
            l.taps()
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let p = px([t.x, t.y]);
                    TapView {
                        x: to_f32(p[0]),
                        y: to_f32(p[1]),
                        text: rate_text(t.drops, t.beats).into(),
                        on: t.on,
                        picked: has_tap(sel, i),
                        locked: t.locked,
                        glow: f.bar_glow[i],
                        aim: to_f32(if t.push > 0.0 { t.aim } else { 0.0 }),
                    }
                })
                .collect(),
        );
        let names = f.show.show_lines;
        sync(
            &self.names,
            l.lines()
                .iter()
                .enumerate()
                .map(|(i, line)| {
                    let m = mid(ends[i][0], ends[i][1], 0.5);
                    let up = line.along();
                    let shown = names && (line.sound == Sound::On || answers && line.sound == Sound::Open);
                    let every =
                        if line.of > 1 && shown { format!(" {}/{}", line.plays, line.of) } else { String::new() };
                    LineName {
                        // Below it, square to it.
                        x: to_f32(m[0] - up[1] * 15.0),
                        y: to_f32(m[1] + up[0] * 15.0),
                        text: if shown { format!("{}{every}", note_name(keys[i])) } else { String::new() }.into(),
                        root: kinds[i] == 0,
                        fixed: line.key.is_some(),
                    }
                })
                .collect(),
        );
        let hovered = self.hover;
        sync(
            &self.handles,
            l.lines()
                .iter()
                .enumerate()
                .filter(|(i, line)| (has_line(sel, *i) || hovered == u32::try_from(*i).ok()) && !line.locked)
                .flat_map(|(i, _)| ends[i].map(|p| Handle { x: to_f32(p[0]), y: to_f32(p[1]) }))
                .collect(),
        );
        let taps = (0..l.tap_count).filter(|i| has_tap(sel, *i)).count();
        let picked = (0..l.line_count).filter(|i| has_line(sel, *i)).count();
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        {
            g.set_picked_taps(taps as i32);
            g.set_picked_lines(picked as i32);
        }
        g.set_bars(bars);
        g.set_empty(l.line_count == 0 || l.tap_count == 0);
    }
}

fn change(m: &Model, f: impl FnOnce(&mut Layout)) {
    let mut l = *m.p.shared.layout();
    f(&mut l);
    l.tidy();
    m.p.shared.set_layout(&l);
}

fn select(m: &mut Model, bit: usize, add: bool) {
    let (now, bit) = (m.p.shared.selected(), 1u128 << bit);
    m.p.shared.select(match (add, now & bit != 0) {
        (true, _) => now ^ bit,
        // Taken along with the rest of the selection.
        (false, true) => now,
        (false, false) => bit,
    });
}

pub fn press(m: &mut Model, x: f32, y: f32, shift: bool) {
    let l = *m.p.shared.layout();
    let at = m.scene.rain.at(&l, x, y);
    let before = bank::here(&m.p);
    let from = field(x, y);
    let mv = |before| Some(Hold::Move { from, layout: Box::new(l), moved: false, before });
    m.scene.rain.hold = match at {
        At::Nothing => None,
        At::Free => {
            m.p.shared.select(0);
            Some(Hold::Draw { from, line: None, before })
        }
        At::Beam => {
            let mut n = None;
            change(m, |l| n = l.add_tap(Tap { x: from[0], ..Tap::default() }));
            if let Some(n) = n {
                m.p.shared.select(1 << (FIRST_TAP + n));
                let l = Box::new(*m.p.shared.layout());
                Some(Hold::Move { from, layout: l, moved: true, before })
            } else {
                m.say(&format!("There is room for {MAX_TAPS} taps."));
                None
            }
        }
        At::Tap(i) => {
            select(m, FIRST_TAP + i, shift);
            mv(before)
        }
        At::Line(i) => {
            select(m, i, shift);
            mv(before)
        }
        At::End(i, end) => {
            select(m, i, false);
            if l.lines[i].locked {
                None
            } else {
                Some(Hold::Stretch { line: i, fixed: l.lines[i].ends()[1 - end], end, before })
            }
        }
    };
}

/// `to`, or as far from `from` in its direction as a string can be long.
fn reach(from: P, to: P) -> P {
    let d = far(from, to);
    if d < 1e-9 { [from[0] + SHORTEST, from[1]] } else { mid(from, to, d.clamp(SHORTEST, LONGEST) / d) }
}

pub fn move_to(m: &mut Model, x: f32, y: f32, shift: bool) {
    let to = field(x, y);
    let l = *m.p.shared.layout();
    let sel = m.p.shared.selected();
    let mut hold = m.scene.rain.hold.take();
    match &mut hold {
        None => {
            let at = m.scene.rain.at(&l, x, y);
            let (zone, hover) = match at {
                At::Nothing => (0, None),
                At::Line(i) => (if l.lines[i].locked { 6 } else { 1 }, Some(i)),
                At::End(i, _) => (if l.lines[i].locked { 6 } else { 2 }, Some(i)),
                At::Tap(_) => (3, None),
                At::Beam => (4, None),
                At::Free => (5, None),
            };
            m.scene.rain.hover = hover.and_then(|i| u32::try_from(i).ok());
            m.with(|ui| ui.global::<Rainfall>().set_zone(zone));
        }
        Some(Hold::Draw { from, line, .. }) => {
            if line.is_none() && far(*from, to) * WIDE > 9.0 {
                let mut new = Line::default();
                new.span(*from, reach(*from, to));
                change(m, |l| *line = l.add_line(new));
                match *line {
                    Some(n) => m.p.shared.select(1 << n),
                    None => m.say(&format!("There is room for {MAX_LINES} strings.")),
                }
            } else if let Some(n) = *line {
                let from = *from;
                change(m, |l| l.lines[n].span(from, reach(from, to)));
            }
        }
        Some(Hold::Move { from, layout, moved, .. }) => {
            *moved |= far(*from, to) * WIDE > 3.0;
            if *moved {
                let by = [to[0] - from[0], to[1] - from[1]];
                let was = **layout;
                change(m, |l| shift_by(l, &was, sel, by));
            }
        }
        Some(Hold::Stretch { line, fixed, end, .. }) => {
            let (n, fixed) = (*line, *fixed);
            let mut to = reach(fixed, to);
            if shift {
                // Only its length.
                let d = l.lines[n].along();
                let d = if *end == 1 { d } else { [-d[0], -d[1]] };
                let long = ((to[0] - fixed[0]) * d[0] + (to[1] - fixed[1]) * d[1]).clamp(SHORTEST, LONGEST);
                to = [fixed[0] + d[0] * long, fixed[1] + d[1] * long];
            }
            change(m, |l| l.lines[n].span(fixed, to));
            // The end in the hand may have become the other one.
            let ends = m.p.shared.layout().lines[n].ends();
            *end = usize::from(far(ends[1], to) < far(ends[0], to));
        }
    }
    m.scene.rain.hold = hold;
}

/// Moves what is selected from where it was, but nothing that is locked.
fn shift_by(l: &mut Layout, was: &Layout, sel: u128, by: P) {
    for i in (0..l.tap_count.min(was.tap_count)).filter(|i| has_tap(sel, *i) && !was.taps[*i].locked) {
        let y = was.taps[i].y + by[1];
        l.taps[i].x = was.taps[i].x + by[0];
        // It stays in the beam until it is really pulled out.
        l.taps[i].y = if y < 0.03 { 0.0 } else { y.min(LOWEST_TAP) };
    }
    for i in (0..l.line_count.min(was.line_count)).filter(|i| has_line(sel, *i) && !was.lines[*i].locked) {
        l.lines[i].x = was.lines[i].x + by[0];
        l.lines[i].y = was.lines[i].y + by[1];
    }
}

pub fn release(m: &mut Model) {
    match m.scene.rain.hold.take() {
        Some(Hold::Draw { before, .. } | Hold::Move { before, .. } | Hold::Stretch { before, .. }) => m.done(before),
        None => {}
    }
}

/// A string plays, a tap lets one drop fall.
pub fn pluck(m: &mut Model, x: f32, y: f32) {
    let l = *m.p.shared.layout();
    match m.scene.rain.at(&l, x, y) {
        At::Tap(i) => m.p.shared.pluck(1 << (FIRST_TAP + i)),
        At::Line(i) | At::End(i, _) => m.p.shared.pluck(1 << i),
        _ => {}
    }
}

/// The scroll wheel: a tap drips faster, a string turns.
fn wheel(m: &mut Model, up: bool, fine: bool) {
    let sel = m.p.shared.selected();
    m.edit(|m| {
        change(m, |l| {
            for (_, t) in l.taps.iter_mut().enumerate().take(l.tap_count).filter(|t| has_tap(sel, t.0)) {
                let n = nearest_rate(t);
                (t.drops, t.beats) = RATES[if up { (n + 1).min(RATES.len() - 1) } else { n.saturating_sub(1) }];
            }
            let by = if up { 1.0 } else { -1.0 } * if fine { 0.5 } else { 5.0 };
            for (_, s) in l.lines.iter_mut().enumerate().take(l.line_count).filter(|t| has_line(sel, t.0)) {
                s.angle += if s.locked { 0.0 } else { by };
            }
        });
    });
}

/// How near two strings come to each other.
fn apart(a: &Line, b: &Line) -> f64 {
    let (p, q) = (a.ends(), b.ends());
    let near = |s: [P; 2], t: [P; 2]| {
        (0..=8).map(|k| beside(mid(s[0], s[1], f64::from(k) / 8.0), t[0], t[1]).0).fold(1.0, f64::min)
    };
    near(p, q).min(near(q, p))
}

/// Other strings, about as many as there were, in the places of those that are
/// not locked.
pub fn dice_lines(l: &mut Layout, r: &mut Rng, crossed: bool) {
    let old: Vec<Line> = l.lines().to_vec();
    let mut new: Vec<Line> = old.iter().filter(|s| s.locked).copied().collect();
    let free = old.len() - new.len();
    let want = if free < 3 { 8 + r.below(5) } else { free };
    let channel = old.iter().find(|s| !s.locked).map_or(1, |s| s.channel);
    // Rather fewer than strings through one another.
    for _ in 0..want * 40 {
        if new.len() >= (old.len() - free + want).min(MAX_LINES) {
            break;
        }
        let length = 0.06 * (0.3f64 / 0.06).powf(r.unit());
        let angle = (r.range(-1.0, 1.0) * 6.0).round() * 5.0;
        // Where strings answer each other, about half are hung across another.
        let over = (crossed && !new.is_empty() && r.unit() < 0.5).then(|| new[r.below(new.len())]);
        let at = match over {
            Some(o) => mid(o.ends()[0], o.ends()[1], r.range(0.1, 0.9)),
            None => [r.range(0.1, 0.9), r.range(0.13, HEIGHT - 0.06)],
        };
        let angle = over.map_or(angle, |o| o.angle + r.range(40.0, 140.0));
        let s = Line {
            x: at[0],
            y: at[1],
            length,
            angle: if angle == 0.0 { 5.0 } else { angle },
            channel,
            ..Line::default()
        };
        let free = |o: &Line| apart(o, &s) > 0.055 || over == Some(*o);
        if new.iter().all(free) && s.ends().iter().all(|e| (0.02..0.98).contains(&e[0])) {
            new.push(s);
        }
    }
    let seed = l.seed;
    *l = Layout::new(l.taps(), &new);
    l.seed = seed;
}

/// Other taps with other rates; the locked ones stay.
pub fn dice_taps(l: &mut Layout, r: &mut Rng) {
    let mut taps: Vec<Tap> = l.taps().iter().filter(|t| t.locked).copied().collect();
    let count = (taps.len() + 1 + r.below(3)).min(MAX_TAPS);
    while taps.len() < count {
        let x = r.range(0.08, 0.92);
        if taps.iter().all(|t| (t.x - x).abs() > 0.08) {
            let (drops, beats) = RATES[3 + r.below(10)];
            let of = if r.unit() < 0.3 { 3 + u8::try_from(r.below(3)).unwrap_or(0) } else { 1 };
            taps.push(Tap { x, drops, beats, of, plays: if of > 1 { of - 1 } else { 1 }, ..Tap::default() });
        }
    }
    let seed = l.seed;
    *l = Layout::new(&taps, l.lines());
    l.seed = seed;
}

/// How well an arrangement plays: the part of its strings that are hit within
/// four bars, less what one string takes for itself.
fn worth(rain: &mut Rain, l: &Layout, w: &Weather) -> f64 {
    rain.clear();
    rain.set_layout(l);
    rain.seek(w, 0.0, 0);
    let (mut hits, mut count) = (Vec::with_capacity(2048), [0u32; MAX_LINES]);
    // It never lets the list grow.
    for beat in 1..=16 {
        rain.run(w, true, f64::from(beat), |_| {}, &mut hits);
    }
    for h in &hits {
        count[usize::from(h.line)] += 1;
    }
    let most =
        f64::from(count.iter().copied().max().unwrap_or(0)) / f64::from(u32::try_from(hits.len().max(1)).unwrap_or(1));
    #[allow(clippy::cast_precision_loss)]
    let heard = count.iter().filter(|c| **c > 0).count() as f64 / l.line_count.max(1) as f64;
    heard - 0.5 * most
}

/// The best of some rolls: chance alone hangs most strings where no drop ever
/// comes.
pub fn rolled(from: &Layout, w: &Weather, taps: bool, lines: bool, r: &mut Rng) -> Layout {
    let mut rain = Rain::default();
    let mut best = (f64::MIN, *from);
    for _ in 0..24 {
        let mut l = *from;
        if lines {
            dice_lines(&mut l, r, w.resonance.answer != Answer::Never);
        }
        if taps {
            dice_taps(&mut l, r);
        }
        l.seed = u32::try_from(r.below(u32::MAX as usize)).unwrap_or(1);
        l.tidy();
        let worth = worth(&mut rain, &l, w);
        if worth > best.0 {
            best = (worth, l);
        }
    }
    best.1
}

pub fn dice(m: &mut Model, taps: bool, lines: bool) {
    let l = rolled(&m.p.shared.layout().clone(), &m.p.settings().weather, taps, lines, &mut m.rng);
    m.p.shared.set_layout(&l);
    m.p.shared.select(0);
}

/// Copies of what is selected, a little aside.
fn duplicate(l: &mut Layout, sel: u128) -> u128 {
    let was = *l;
    let mut new = 0;
    for (_, t) in was.taps().iter().enumerate().filter(|t| has_tap(sel, t.0)) {
        let x = if t.x > 0.9 { t.x - 0.06 } else { t.x + 0.06 };
        new |= l.add_tap(Tap { x, locked: false, ..*t }).map_or(0, |n| 1 << (FIRST_TAP + n));
    }
    for (_, s) in was.lines().iter().enumerate().filter(|t| has_line(sel, t.0)) {
        let y = if s.y > HEIGHT - 0.08 { s.y - 0.05 } else { s.y + 0.05 };
        new |= l.add_line(Line { x: s.x + 0.02, y, locked: false, ..*s }).map_or(0, |n| 1 << n);
    }
    new
}

fn remove(l: &mut Layout, sel: u128) {
    for i in (0..l.tap_count).rev().filter(|i| has_tap(sel, *i)) {
        l.remove_tap(i);
    }
    for i in (0..l.line_count).rev().filter(|i| has_line(sel, *i)) {
        l.remove_line(i);
    }
}

pub fn command(m: &mut Model, c: &str, n: usize) -> bool {
    let sel = m.p.shared.selected();
    match c {
        "rain-wheel" => wheel(m, n & 1 != 0, n & 2 != 0),
        "rain-hover" => {
            // The wheel turns what the pointer is on.
            if let Some(i) = m.scene.rain.hover
                && !has_line(sel, i as usize)
            {
                m.p.shared.select(1 << i);
            }
        }
        "rain-remove" if sel != 0 => {
            m.edit(|m| change(m, |l| remove(l, sel)));
            m.p.shared.select(0);
        }
        "rain-duplicate" if sel != 0 => m.edit(|m| {
            let mut new = 0;
            change(m, |l| new = duplicate(l, sel));
            m.p.shared.select(new);
        }),
        "rain-all" => {
            let l = *m.p.shared.layout();
            m.p.shared.select(((1u128 << l.line_count) - 1) | ((1u128 << l.tap_count) - 1) << FIRST_TAP);
        }
        "rain-none" => m.p.shared.select(0),
        "rain-clear" => {
            m.edit(|m| change(m, |l| (l.tap_count, l.line_count) = (0, 0)));
            m.p.shared.select(0);
            m.say("Everything is gone. Undo brings it back.");
        }
        "rain-lines" => m.edit(|m| dice(m, false, true)),
        "rain-taps" => m.edit(|m| dice(m, true, false)),
        // Double click: a string goes silent, then open; a tap shuts.
        "rain-next" => m.edit(|m| {
            change(m, |l| {
                for i in (0..l.line_count).filter(|i| has_line(sel, *i)) {
                    l.lines[i].sound = match l.lines[i].sound {
                        Sound::On => Sound::Silent,
                        Sound::Silent => Sound::Open,
                        Sound::Open => Sound::On,
                    };
                }
                for i in (0..l.tap_count).filter(|i| has_tap(sel, *i)) {
                    l.taps[i].on ^= true;
                }
            });
        }),
        // Left, right, up, down; with 4 finely.
        "rain-nudge" if sel != 0 => {
            let by = if n & 4 != 0 { 1.0 } else { 6.0 } / WIDE;
            let by = [[-by, 0.0], [by, 0.0], [0.0, -by], [0.0, by]][n & 3];
            m.edit(|m| {
                change(m, |l| {
                    let was = *l;
                    // Along the beam only, or a tap would have to be torn off.
                    shift_by(l, &was, sel & ALL_LINES, by);
                    shift_by(l, &was, sel & !ALL_LINES, [by[0], 0.0]);
                });
            });
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_read_like_notes() {
        let t: Vec<_> = RATES.iter().map(|r| rate_text(r.0, r.1)).collect();
        let want = [
            "4/1", "2/1", "1/1.", "1/1", "1/2.", "1/2", "1/4.", "1/2T", "1/4", "1/8.", "1/4T", "1/8", "1/8T", "1/16",
            "1/16T", "1/32",
        ];
        for (t, w) in t.iter().zip(want) {
            assert!(t == w || (w == "1/1." && t == "1 in 6"), "{t} {w}");
        }
        assert_eq!(
            (rate_text(5, 4).as_str(), rate_text(2, 2).as_str(), rate_text(7, 8).as_str()),
            ("5 in 4", "1/4", "7 in 8")
        );
        for (n, r) in RATES.iter().enumerate() {
            assert_eq!(nearest_rate(&Tap { drops: r.0, beats: r.1, ..Tap::default() }), n);
        }
    }

    #[test]
    fn settings_of_what_is_selected() {
        let p = PluginParams::default();
        let sel = 1 << 2 | 1 << 4 | 1 << FIRST_TAP;
        p.shared.select(sel);
        for id in (prop::RATE..=prop::ON).chain(prop::SOUND..=prop::LINE_LOCKED) {
            let i = info(id).unwrap();
            if id == prop::DROPS {
                // Or it would be more than may fall in a beat.
                put(&p, prop::BEATS, 64.0);
            }
            for n in 0..=10 {
                let v = i.range.denormalize(f64::from(n) / 10.0);
                put(&p, id, v);
                let back = value(&p, id);
                assert!((back - v).abs() < 0.011, "{}: {v} became {back}", i.name);
                if entries(id).is_empty() && i.kind != ParamValueKind::Bool {
                    let read = parse(id, &text(&p, id)).unwrap();
                    assert!((read - back).abs() < 0.06, "{}: {read}", i.name);
                }
            }
        }
        let l = *p.shared.layout();
        assert_eq!((l.lines[2].channel, l.lines[4].channel, l.lines[3].channel), (16, 16, 1));
        assert!(l.taps[0].locked && !l.taps[1].locked);
        // "3 of 2" cannot be.
        put(&p, prop::LINE_OF, 2.0);
        put(&p, prop::LINE_PLAYS, 3.0);
        assert_eq!((value(&p, prop::LINE_PLAYS), value(&p, prop::LINE_OF)), (3.0, 3.0));
    }

    #[test]
    fn the_pointer_finds_things() {
        let s = Scene::default();
        let l = crate::product::first_rain();
        let at = |p: P, dy: f64| s.at(&l, to_f32(p[0]), to_f32(p[1] + dy));
        for (i, line) in l.lines().iter().enumerate() {
            let [a, b] = line.ends().map(px);
            assert_eq!((at(a, 0.0), at(b, 0.0), at(mid(a, b, 0.5), 3.0)), (At::End(i, 0), At::End(i, 1), At::Line(i)));
        }
        let t = px([l.taps[0].x, 0.0]);
        assert_eq!((at(t, -10.0), at(t, -35.0)), (At::Tap(0), At::Tap(0)));
        assert_eq!(at([t[0] + 60.0, 100.0], 0.0), At::Beam);
        assert_eq!(s.at(&l, 1000.0, 400.0), At::Nothing);
    }

    #[test]
    fn dice_leave_what_is_locked_and_keep_strings_apart() {
        let mut r = Rng::new();
        for _ in 0..30 {
            let mut l = crate::product::first_rain();
            l.lines[1].locked = true;
            l.taps[1].locked = true;
            let (line, tap) = (l.lines[1], l.taps[1]);
            dice_lines(&mut l, &mut r, false);
            dice_taps(&mut l, &mut r);
            assert!(l.lines().contains(&line) && l.taps().contains(&tap));
            assert!(
                (5..=8).contains(&l.line_count) && (2..=4).contains(&l.tap_count),
                "{} {}",
                l.line_count,
                l.tap_count
            );
            for (i, a) in l.lines().iter().enumerate() {
                assert!(l.lines()[..i].iter().all(|b| apart(a, b) > 0.05));
            }
        }
    }

    #[test]
    fn dice_find_what_plays() {
        let mut r = Rng::new();
        let w = PluginParams::default().settings().weather;
        let t = std::time::Instant::now();
        let mut heard = 0.0;
        for _ in 0..20 {
            let l = rolled(&crate::product::first_rain(), &w, true, true, &mut r);
            heard += worth(&mut Rain::default(), &l, &w) / 20.0;
        }
        println!("worth {heard:.2}, {:.1} ms a roll", t.elapsed().as_secs_f64() * 50.0);
        assert!(heard > 0.4, "{heard}");
    }

    /// How often every string is heard in 128 beats.
    fn heard(l: &Layout, w: &Weather) -> Vec<u32> {
        let mut rain = Rain::default();
        rain.set_layout(l);
        rain.seek(w, 0.0, 0);
        let (mut hits, mut count) = (Vec::with_capacity(1 << 14), vec![0; l.line_count]);
        for step in 1..=512 {
            rain.run(w, true, f64::from(step) / 4.0, |_| {}, &mut hits);
        }
        for h in &hits {
            count[usize::from(h.line)] += 1;
        }
        count
    }

    #[test]
    fn the_dice_cross_strings_that_answer() {
        let mut r = Rng::new();
        let across = |l: &Layout| {
            let s = l.lines();
            (0..s.len()).flat_map(|i| (0..i).map(move |j| (i, j))).filter(|(i, j)| crossing(&s[*i], &s[*j]).is_some()).count()
        };
        let from = crate::product::first_rain();
        let mut w = Weather::default();
        let mut count = |w: &Weather| (0..20).map(|_| across(&rolled(&from, w, false, true, &mut r))).sum::<usize>();
        assert_eq!(count(&w), 0);
        w.resonance.answer = Answer::AtOnce;
        w.resonance.strength = 0.7;
        assert!(count(&w) > 40);
    }

    #[test]
    fn every_string_of_the_factory_presets_is_heard() {
        let mut wet = 0;
        for (file, text) in crate::library::FACTORY {
            let s = crate::state::read_preset(text.as_bytes()).unwrap().snapshot;
            if s.mode != harpulse_engine::seq::Mode::Rain {
                continue;
            }
            wet += 1;
            let p = PluginParams::default();
            crate::state::apply(&p, &s);
            let count = heard(&s.layout, &p.settings().weather);
            assert!(count.iter().all(|c| *c > 1), "{file}: {count:?}");
        }
        assert!(wet > 10);
    }

    #[test]
    fn copies_and_removals() {
        let mut l = crate::product::first_rain();
        let was = l;
        let new = duplicate(&mut l, 0b11 | 1 << FIRST_TAP);
        assert_eq!((l.line_count, l.tap_count, new), (10, 3, 0b11 << 8 | 1 << (FIRST_TAP + 2)));
        remove(&mut l, new);
        assert_eq!(l, was);
    }
}
