//! The wheels: a toothed ring, what rolls round in it and draws, the hoops that hang there, what
//! the pointer does with them, and the settings of the hoop that is selected. How wheels turn
//! and what they play is `harpulse_engine::wheels`; that has a ring of radius 1 round 0, 0, this
//! has the window's coordinates.

use std::f64::consts::TAU;
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::Ordering::Relaxed;

use aura::prelude::*;
use harpulse_engine::tables::{LAPS, LASTS, note_name};
use harpulse_engine::wheels::{Edge, Hit, Hoop, Hoops, Ink, LEAST, Line, MOST, MOST_HOOPS, NONE, PENS, Pen, RING, SPAN, Scenery, TEETH, Touch, rung};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::bank::{self, Step};
use crate::editor::ui::{Curve, Drift, Rolling, View};
use crate::editor::{AppWindow, Frame, Model, colour, sync, to_f32};
use crate::paint::mix;
use crate::params::{PluginParams, id, infos, pen_id};
use crate::rain::circle;
use crate::shared::Look;
use crate::snow::keys;

type P = [f64; 2];

/// How near the pointer has to be to an edge, and to a handle.
const NEAR: f64 = 7.0;
const GRIP: f64 = 10.0;
/// How far the handle that tilts a hoop is from its edge.
const STALK: f64 = 20.0;
/// Where the wheel of the pen that is set up is shown among its settings, and how big.
const DIAL: P = [966.0, 226.0];
const DIAL_R: f64 = 78.0;

fn add(a: P, b: P, by: f64) -> P {
    [a[0] + b[0] * by, a[1] + b[1] * by]
}
fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn far(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
/// So far that way, 0 being up and going clockwise.
fn way(turn: f64, r: f64) -> P {
    [r * turn.sin(), -r * turn.cos()]
}
fn go(d: &mut String, how: char, p: P) {
    let _ = write!(d, "{how}{:.1} {:.1}", p[0], p[1]);
}
fn int(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(0)
}
#[allow(clippy::cast_precision_loss)]
fn real(n: usize) -> f64 {
    n as f64
}

/// Where the ring is in the window, and its radius.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    p: P,
    r: f64,
    whole: bool,
}

impl Default for Place {
    fn default() -> Self {
        Self::of(false)
    }
}

impl Place {
    fn of(whole: bool) -> Self {
        if whole { Self { p: [640.0, 417.0], r: 326.0, whole } } else { Self { p: [438.0, 416.0], r: 300.0, whole } }
    }
    fn at(self, p: P) -> P {
        add(self.p, p, self.r)
    }
    fn from(self, p: P) -> P {
        let d = sub(p, self.p);
        [d[0] / self.r, d[1] / self.r]
    }
}

// ---- the hoop that is selected ---------------------------------------------

/// Settings of a hoop, which the editor's rows treat like parameters, see `rain.rs`.
pub const PROPS: u32 = 1300;
const WIDTH: u32 = PROPS;
const HEIGHT: u32 = PROPS + 1;
const TILT: u32 = PROPS + 2;
const NOTES: u32 = PROPS + 3;
const PLAYS: u32 = PROPS + 4;
const CHANNEL: u32 = PROPS + 5;

pub fn is_prop(id: u32) -> bool {
    (WIDTH..=CHANNEL).contains(&id)
}

pub fn info(id: u32) -> Option<&'static ParamInfo> {
    static ALL: OnceLock<Vec<ParamInfo>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let one = |id, name, min, max| {
            let range = ParamRange::Discrete { min, max };
            ParamInfo { id, name, range, kind: ParamValueKind::Int, default_plain: 0.0, ..infos()[0].clone() }
        };
        vec![
            one(WIDTH, "Width", 5, 100),
            one(HEIGHT, "Height", 5, 100),
            one(TILT, "Tilt", 0, 179),
            one(NOTES, "Notes", 0, SPAN.into()),
            one(PLAYS, "Plays", 0, 2),
            one(CHANNEL, "Channel", 0, 16),
        ]
    });
    all.iter().find(|i| i.id == id)
}

fn picked(p: &PluginParams) -> Option<usize> {
    p.shared.picked_hoop().filter(|n| *n < p.shared.hoops().count)
}

pub fn value(p: &PluginParams, id: u32) -> f64 {
    let h = picked(p).map_or_else(Hoop::default, |n| p.shared.hoops().list[n]);
    match id {
        WIDTH => h.size[0] * 100.0,
        HEIGHT => h.size[1] * 100.0,
        TILT => h.tilt,
        NOTES => h.span.into(),
        PLAYS => f64::from(h.plays as u8),
        _ => h.channel.into(),
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn entry(id: u32, v: f64) -> String {
    match id {
        WIDTH | HEIGHT => format!("{v:.0} %"),
        TILT => format!("{v:.0}\u{b0}"),
        NOTES => format!("{:.0}", v + 1.0),
        PLAYS => ["Coming in", "Going out", "Both ways"][(v.max(0.0).round() as usize).min(2)].into(),
        CHANNEL if v < 0.5 => "The pen's".into(),
        _ => format!("{v:.0}"),
    }
}
pub fn text(p: &PluginParams, id: u32) -> String {
    entry(id, value(p, id))
}
pub fn entries(id: u32) -> Vec<(f64, String)> {
    let to = match id {
        PLAYS => 2,
        CHANNEL => 16,
        NOTES => i32::from(SPAN),
        _ => return Vec::new(),
    };
    (0..=to).map(|n| (f64::from(n), entry(id, f64::from(n)))).collect()
}
pub fn parse(id: u32, text: &str) -> Option<f64> {
    let t = text.trim();
    if let Some(e) = entries(id).into_iter().find(|e| e.1.eq_ignore_ascii_case(t)) {
        return Some(e.0);
    }
    t.trim_end_matches(['%', '\u{b0}', ' ']).replace(',', ".").parse().ok()
}
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn put(p: &PluginParams, id: u32, v: f64) {
    let Some(n) = picked(p) else { return };
    let mut s = p.shared.hoops();
    let h = &mut s.list[n];
    match id {
        WIDTH => h.size[0] = v / 100.0,
        HEIGHT => h.size[1] = v / 100.0,
        TILT => h.tilt = v,
        NOTES => h.span = v.max(0.0).round() as u8,
        PLAYS => h.plays = [Edge::In, Edge::Out, Edge::Both][(v.max(0.0).round() as usize).min(2)],
        _ => h.channel = v.max(0.0).round() as u8,
    }
    s.tidy();
    p.shared.set_hoops(&s);
}

// ---- the picture -----------------------------------------------------------

/// What of a hoop is taken.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Inside,
    Edge,
    /// The end of its width, or of its height.
    End(usize),
    Tilt,
}

/// What is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot {
    None,
    /// In the ring, where no hoop is.
    Free,
    Hoop(usize, Part),
}

enum Hold {
    Hoop { n: usize, part: Part, was: Hoop, from: P, before: Step, moved: bool },
    /// A new one, from here, once it is one.
    Draw { from: P, before: Step, n: Option<usize> },
    /// The pen, in the wheel that is shown among the settings.
    Pen { pen: usize, before: Step },
}

/// Steps of a wheel that are one piece of its line, and how many of them one curve is.
const PIECE: usize = 32;
const PART: usize = 4;
/// Shades of ink that dries.
const SHADES: usize = 6;
/// Seconds a figure that was closed is still seen.
const GONE: f64 = 1.4;

/// The line of a pen as it is drawn, in pieces that stay as they are.
#[derive(Default)]
struct Drawing {
    number: u32,
    pieces: Vec<String>,
    /// The one before, and when it was closed.
    old: String,
    closed: f64,
    /// The whole figure in pencil, and what it is of.
    pencil: slint::SharedString,
    of: Option<(u8, u64, u64)>,
}

#[derive(Default)]
pub struct Scene {
    pencils: Rc<VecModel<Curve>>,
    lines: Rc<VecModel<Curve>>,
    fills: Rc<VecModel<Curve>>,
    edges: Rc<VecModel<Curve>>,
    wheels: Rc<VecModel<Curve>>,
    dots: Rc<VecModel<Curve>>,
    rings: Rc<VecModel<Curve>>,
    names: Rc<VecModel<Drift>>,
    pops: Rc<VecModel<Drift>>,
    place: Place,
    /// The place the ring was drawn for.
    ring: Option<Place>,
    scenery: Scenery,
    hoops: Hoops,
    drawings: [Drawing; PENS],
    hold: Option<Hold>,
    hover: Option<usize>,
    /// The pen the settings are shown of.
    pen: usize,
    /// What is known so far and when it is heard, by `time`, see `bowls.rs`.
    heard: Vec<(Hit, f64)>,
    /// Seconds.
    time: f64,
}

/// A toothed edge: `teeth` round `c`, the first in the direction `turn`. `out` is how far they
/// stand out, inwards if it is less than 0. Those that point inwards go round the other way, so
/// that they cut a hole.
fn toothed(d: &mut String, c: P, r: f64, teeth: usize, turn: f64, out: f64) {
    let sense = if out < 0.0 { -1.0 } else { 1.0 };
    let part = TAU / real(teeth);
    for n in 0..teeth {
        let mid = turn + sense * part * real(n);
        for (k, (at, up)) in [(-0.3, -0.5), (-0.16, 0.5), (0.16, 0.5), (0.3, -0.5)].into_iter().enumerate() {
            let p = add(c, way(mid + sense * at * part, r + up * out), 1.0);
            go(d, if n == 0 && k == 0 { 'M' } else { 'L' }, p);
        }
    }
    d.push('Z');
}

/// Which way something is from the middle of a hoop, as its edge goes round.
fn along(h: &Hoop, p: P) -> f64 {
    let q = h.inner(p);
    q[1].atan2(q[0])
}

/// The edge of a hoop, moved outwards by so many pixels there.
fn hoop_path(d: &mut String, place: Place, h: &Hoop, by: impl Fn(f64) -> f64) {
    const SIDES: usize = 80;
    for n in 0..SIDES {
        let a = TAU * real(n) / real(SIDES);
        let q = [a.cos(), a.sin()];
        let (p, off) = (place.at(h.outer(q)), by(a));
        let p = if off == 0.0 {
            p
        } else {
            // Straight out from the edge, whichever way it leans there.
            let n = sub(h.outer([q[0] / h.size[0].powi(2), q[1] / h.size[1].powi(2)]), h.p);
            add(p, n, off / n[0].hypot(n[1]).max(1e-9))
        };
        go(d, if n == 0 { 'M' } else { 'L' }, p);
    }
    d.push('Z');
}

/// How near two directions are, 0..PI.
fn apart(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

fn dot(line: &Line, place: Place, n: usize) -> P {
    place.at(line.dots[n].p.map(f64::from))
}

/// A line from one of its dots to another, as curves.
fn stroke(d: &mut String, line: &Line, place: Place, from: usize, to: usize) {
    let at = |n: usize| dot(line, place, n);
    let mut n = from;
    go(d, 'M', at(n));
    while n < to {
        let next = n + PART;
        if next > to || line.dots[n + 1..=next].iter().any(|d| d.lifted) {
            n += 1;
            go(d, if line.dots[n].lifted { 'M' } else { 'L' }, at(n));
            continue;
        }
        // Which way it goes at a dot, from those beside it.
        let lean = |n: usize| {
            let (a, b) = (if n > 0 && !line.dots[n].lifted { n - 1 } else { n }, (n + 1).min(line.count));
            let b = if line.dots[b].lifted { n } else { b };
            let s = sub(at(b), at(a));
            let k = real(PART) / 3.0 / real((b - a).max(1));
            [s[0] * k, s[1] * k]
        };
        let (p, q) = (at(n), at(next));
        let (a, b) = (add(p, lean(n), 1.0), add(q, lean(next), -1.0));
        let _ = write!(d, "C{:.1} {:.1} {:.1} {:.1} {:.1} {:.1}", a[0], a[1], b[0], b[1], q[0], q[1]);
        n = next;
    }
}

/// What each pen draws with.
fn inks(look: &Look) -> [u32; PENS] {
    [look.inner, look.outer, mix(look.back, look.main, 0.85), mix(look.inner, look.outer, 0.5)]
}

/// A figure in words.
fn facts(pen: &Pen, lap: f64) -> String {
    let (petals, laps) = pen.figure();
    let s = |n: usize| if n == 1 { "" } else { "s" };
    let beats = lap * real(laps);
    format!("{petals} petal{} in {laps} lap{}: comes round every {beats:.0} beat{}", s(petals), s(laps), if beats == 1.0 { "" } else { "s" })
}

impl Scene {
    pub fn attach(&self, ui: &AppWindow) {
        let g = ui.global::<Rolling>();
        g.set_pencils(ModelRc::from(Rc::clone(&self.pencils)));
        g.set_lines(ModelRc::from(Rc::clone(&self.lines)));
        g.set_fills(ModelRc::from(Rc::clone(&self.fills)));
        g.set_edges(ModelRc::from(Rc::clone(&self.edges)));
        g.set_wheels(ModelRc::from(Rc::clone(&self.wheels)));
        g.set_dots(ModelRc::from(Rc::clone(&self.dots)));
        g.set_rings(ModelRc::from(Rc::clone(&self.rings)));
        g.set_names(ModelRc::from(Rc::clone(&self.names)));
        g.set_pops(ModelRc::from(Rc::clone(&self.pops)));
    }

    pub fn draw(&mut self, ui: &AppWindow, f: &Frame) {
        let g = ui.global::<Rolling>();
        let shared = &f.p.shared;
        if let Ok(s) = shared.paper.try_lock() {
            // Only what is new.
            for (to, from) in self.scenery.lines.iter_mut().zip(&s.lines) {
                let old = if to.number == from.number { to.count.min(from.count) } else { 0 };
                (to.number, to.first, to.anew, to.count) = (from.number, from.first, from.anew, from.count);
                to.dots[old..=from.count].copy_from_slice(&from.dots[old..=from.count]);
            }
            self.scenery.sounds = s.sounds;
            self.scenery.stands = s.stands;
        }
        self.hoops = shared.hoops();
        let place = Place::of(ui.global::<View>().get_focus_mode());
        if place != self.place {
            self.drawings = Default::default();
        }
        self.place = place;
        self.time += f.dt;
        let now = self.scenery.stands.unwrap_or(f.phase);
        self.learn(now, shared.tempo().max(1.0));

        if self.ring != Some(place) {
            self.ring = Some(place);
            let mut d = String::new();
            circle(&mut d, place.p, place.r + 15.0);
            toothed(&mut d, place.p, place.r, RING, 0.0, -7.0);
            g.set_ring(d.into());
        }
        let keys = keys(f);
        let kinds = crate::scene::line_kinds(f.settings, shared.lowest.load(Relaxed), &keys);
        let pens = f.settings.wheels.pens;
        self.write(f, now);
        self.hang(&g, f, &keys, now);
        self.roll(&g, f, now);
        self.sounds(f, &keys, &kinds);

        let pen = pens[self.pen];
        g.set_pen(int(self.pen));
        g.set_facts(facts(&pen, f.settings.wheels.lap).into());
        // With one lap to a figure a line only ever meets its own end.
        g.set_alone(pen.on && pen.ink == Ink::Own && pen.figure().1 == 1);
        g.set_count(int(self.hoops.count));
        g.set_picked(picked(f.p).map_or(0, |n| int(n + 1)));
    }

    /// Finds out when those sounds are that have not been seen before.
    fn learn(&mut self, now: f64, tempo: f64) {
        self.heard.resize(self.scenery.sounds.len(), (Hit::default(), 0.0));
        for (known, s) in self.heard.iter_mut().zip(&self.scenery.sounds) {
            if known.0.number != s.number {
                *known = (*s, self.time - (now - s.t) * 60.0 / tempo);
            }
        }
    }

    /// What the pens have drawn, and in pencil what they are going to.
    fn write(&mut self, f: &Frame, now: f64) {
        let (place, rules) = (self.place, &f.settings.wheels);
        let inks = inks(&f.look);
        let fade = rules.fade();
        let (mut pencils, mut lines) = (Vec::new(), Vec::new());
        for n in 0..PENS {
            let (pen, line, d) = (rules.pens[n], &self.scenery.lines[n], &mut self.drawings[n]);
            let of = (pen.teeth, pen.far.to_bits(), pen.turn.to_bits());
            if pen.on && f.show.show_orbits && d.of != Some(of) {
                let mut path = String::new();
                let steps = usize::try_from(pen.steps()).unwrap_or(0) / 3;
                for k in 0..steps {
                    go(&mut path, if k == 0 { 'M' } else { 'L' }, place.at(pen.place(3.0 * real(k)).pen));
                }
                path.push('Z');
                (d.pencil, d.of) = (path.into(), Some(of));
            }
            let pencil = if pen.on && f.show.show_orbits { d.pencil.clone() } else { slint::SharedString::new() };
            pencils.push(Curve { path: pencil, colour: colour(inks[n]).with_alpha(0.16), width: 1.0 });

            if d.number != line.number {
                let old = std::mem::take(&mut d.pieces);
                if line.anew && pen.on {
                    (d.old, d.closed) = (old.concat(), self.time);
                }
                d.number = line.number;
            }
            let mut shades = [const { String::new() }; SHADES];
            if pen.on {
                let step = rules.step(n);
                #[allow(clippy::cast_precision_loss)]
                let since = now / step - line.first as f64;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let count = (since.max(0.0) as usize).min(line.count);
                while (d.pieces.len() + 1) * PIECE < line.count {
                    let from = d.pieces.len() * PIECE;
                    let mut piece = String::new();
                    stroke(&mut piece, line, place, from, from + PIECE);
                    d.pieces.push(piece);
                }
                let shade = |k: usize| {
                    let age = (since - real(k)) * step / fade;
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let s = (age.max(0.0) * real(SHADES)) as usize;
                    s
                };
                for (k, piece) in d.pieces.iter().enumerate().take(count / PIECE) {
                    if let Some(s) = shades.get_mut(shade((k + 1) * PIECE)) {
                        s.push_str(piece);
                    }
                }
                if line.count > 0 {
                    let tip = &mut shades[0];
                    stroke(tip, line, place, count / PIECE * PIECE, count);
                    let at = place.at(pen.place(now / step).pen);
                    if far(at, dot(line, place, count)) < 40.0 {
                        go(tip, 'L', at);
                    }
                }
            }
            #[allow(clippy::cast_precision_loss)]
            for (k, path) in shades.into_iter().enumerate() {
                let alpha = 1.0 - 0.9 * (k as f32 / SHADES as f32).powf(1.2);
                lines.push(Curve { path: path.into(), colour: colour(inks[n]).with_alpha(alpha), width: 1.9 });
            }
            let left = 1.0 - (self.time - d.closed) / GONE;
            if left <= 0.0 && !d.old.is_empty() {
                d.old = String::new();
            }
            lines.push(Curve { path: d.old.as_str().into(), colour: colour(inks[n]).with_alpha(to_f32(left.clamp(0.0, 1.0).powi(2))), width: 1.9 });
        }
        sync(&self.pencils, pencils);
        sync(&self.lines, lines);
    }

    /// The hoops, which a pen draws out like a string, and which swing after.
    fn hang(&self, g: &Rolling, f: &Frame, keys: &[u8], now: f64) {
        let place = self.place;
        let sel = picked(f.p);
        let (mut plain, mut chosen) = (String::new(), String::new());
        let mut still = String::new();
        let mut lines = Vec::new();
        let mut names = Vec::new();
        let tempo = f.p.shared.tempo().max(1.0);
        let inks = inks(&f.look);
        for (n, h) in self.hoops.all().iter().enumerate() {
            hoop_path(if sel == Some(n) { &mut chosen } else { &mut plain }, place, h, |_| 0.0);
            let (mut swing, mut held): (Option<(f64, f64, f64, u8)>, Option<(f64, f64, u8)>) = (None, None);
            for (s, t) in self.heard.iter().filter(|s| s.0.loud > 0.0 && usize::from(s.0.hoop) == n) {
                let age = self.time - t;
                let pen = s.pen;
                if age < 0.0 {
                    if !s.by_hand && age > -(s.t - s.since) * 60.0 / tempo {
                        let rules = &f.settings.wheels;
                        let who = usize::from(pen) % PENS;
                        let p = rules.pens[who].place(now / rules.step(who)).pen;
                        let q = h.inner(p);
                        let long = q[0].hypot(q[1]).max(1e-6);
                        let off = far(place.at(p), place.at(h.outer([q[0] / long, q[1] / long])));
                        // It gives, but not for ever.
                        let off = 46.0 * (off / 46.0).tanh() * if long < 1.0 { -1.0 } else { 1.0 };
                        held = Some((along(h, p), off, pen));
                    }
                } else if age < 1.4 {
                    let wide = (2.5 + 7.0 * s.loud) * (-age * 3.2).exp();
                    if swing.is_none_or(|w| wide > w.0) {
                        swing = Some((wide, age, along(h, s.p), pen));
                    }
                }
            }
            if let Some((at, off, pen)) = held {
                let mut d = String::new();
                hoop_path(&mut d, place, h, |a| off * (-(apart(a, at) / 0.42).powi(2)).exp());
                lines.push(Curve { path: d.into(), colour: colour(inks[usize::from(pen) % PENS]), width: 2.0 });
            } else if let Some((wide, age, at, pen)) = swing.filter(|w| w.0 > 0.35) {
                let paint = inks[usize::from(pen) % PENS];
                let mut d = String::new();
                for by in [wide, -wide] {
                    hoop_path(&mut d, place, h, |a| by * (3.0 * (a - at)).cos());
                }
                lines.push(Curve { path: d.into(), colour: colour(paint).with_alpha(to_f32((wide / 9.0).min(0.6))), width: 1.0 });
                let mut d = String::new();
                hoop_path(&mut d, place, h, |a| wide * (age * 52.0).cos() * (3.0 * (a - at)).cos());
                lines.push(Curve { path: d.into(), colour: colour(mix(f.look.main, paint, to_f32((wide / 5.0).min(1.0)))), width: 1.9 });
            } else {
                hoop_path(&mut still, place, h, |_| 0.0);
            }
            if f.show.show_lines && !keys.is_empty() && h.half() * place.r > 17.0 {
                let p = place.at(h.p);
                let [low, high] = [0.0, 1.0].map(|up| keys[rung(h.depth(), up, h.span, keys.len())]);
                let name = if low == high { note_name(low) } else { format!("{} \u{2013} {}", note_name(low), note_name(high)) };
                // Or only the lowest, where there is no room.
                let name = if h.size[0].min(h.size[1]) * place.r < 34.0 { note_name(low) } else { name };
                let paint = colour(f.look.main).with_alpha(if sel == Some(n) { 0.95 } else { 0.7 });
                // Below the name of another hoop with the same middle.
                let (x, mut y) = (to_f32(p[0]), to_f32(p[1]));
                while names.iter().any(|a: &Drift| (a.x - x).abs() < 50.0 && (a.y - y).abs() < 16.0) {
                    y += 18.0;
                }
                names.push(Drift { x, y, text: name.into(), colour: paint, bold: sel == Some(n) });
            }
        }
        lines.push(Curve { path: still.into(), colour: colour(f.look.main).with_alpha(0.72), width: 1.7 });
        sync(&self.edges, lines);
        sync(
            &self.fills,
            vec![
                Curve { path: plain.into(), colour: colour(f.look.main).with_alpha(0.06), width: 0.0 },
                Curve { path: chosen.into(), colour: colour(f.look.outer).with_alpha(0.16), width: 0.0 },
            ],
        );
        sync(&self.names, names);
        let (mut handles, mut stalk) = (String::new(), String::new());
        if let Some(h) = sel.and_then(|n| self.hoops.all().get(n)) {
            for (p, _) in self.handles(h) {
                circle(&mut handles, p, 4.5);
            }
            go(&mut stalk, 'M', place.at(h.outer([0.0, -1.0])));
            go(&mut stalk, 'L', self.handles(h)[4].0);
        }
        g.set_handles(handles.into());
        g.set_stalk(stalk.into());
    }

    /// Where the hoop that is selected can be taken, and what that does.
    fn handles(&self, h: &Hoop) -> [(P, Part); 5] {
        let at = |q: P| self.place.at(h.outer(q));
        let top = at([0.0, -1.0]);
        let out = sub(top, self.place.at(h.p));
        [
            (at([1.0, 0.0]), Part::End(0)),
            (at([-1.0, 0.0]), Part::End(0)),
            (top, Part::End(1)),
            (at([0.0, 1.0]), Part::End(1)),
            (add(top, out, STALK / out[0].hypot(out[1]).max(1.0)), Part::Tilt),
        ]
    }

    /// The wheels where they are now, and the one among the settings.
    fn roll(&self, g: &Rolling, f: &Frame, now: f64) {
        let (place, rules) = (self.place, &f.settings.wheels);
        let inks = inks(&f.look);
        let (mut wheels, mut dots) = (Vec::new(), Vec::new());
        for (n, pen) in rules.pens.iter().enumerate() {
            let (mut d, mut arm, mut tip) = (String::new(), String::new(), String::new());
            if pen.on {
                let w = pen.place(now / rules.step(n));
                let (c, r, p) = (place.at(w.middle), w.r * place.r, place.at(w.pen));
                // A gap where the ring has a tooth.
                let half = TAU / f64::from(pen.teeth) / 2.0;
                toothed(&mut d, c, r, usize::from(pen.teeth), w.turn + half, 7.0);
                go(&mut arm, 'M', c);
                go(&mut arm, 'L', p);
                circle(&mut arm, c, 3.0);
                circle(&mut tip, p, 5.5);
            }
            wheels.push(Curve { path: d.into(), colour: colour(inks[n]), width: 1.2 });
            wheels.push(Curve { path: arm.into(), colour: colour(inks[n]).with_alpha(0.55), width: 0.0 });
            dots.push(Curve { path: tip.into(), colour: colour(inks[n]), width: 0.0 });
        }
        sync(&self.wheels, wheels);
        sync(&self.dots, dots);

        let pen = rules.pens[self.pen];
        let (mut dial, mut marks, mut hole) = (String::new(), String::new(), String::new());
        toothed(&mut dial, DIAL, DIAL_R, usize::from(pen.teeth), TAU / f64::from(pen.teeth) / 2.0, 5.0);
        circle(&mut marks, DIAL, DIAL_R * 0.25);
        circle(&mut marks, DIAL, DIAL_R * 0.5);
        circle(&mut marks, DIAL, DIAL_R * 0.75);
        go(&mut marks, 'M', DIAL);
        let p = add(DIAL, way(TAU * pen.turn, DIAL_R * pen.far.clamp(0.0, 1.0)), 1.0);
        go(&mut marks, 'L', p);
        circle(&mut hole, p, 7.0);
        g.set_dial(dial.into());
        g.set_marks(marks.into());
        g.set_hole(hole.into());
        g.set_ink(colour(inks[self.pen]));
    }

    /// Rings where pens play, and the names of the notes.
    fn sounds(&self, f: &Frame, keys: &[u8], kinds: &[u8]) {
        const SEEN: f64 = 1.0;
        let (mut rings, mut pops) = ([const { [const { String::new() }; 4] }; 3], Vec::new());
        let paints = [0u8, 1, 2].map(|k| crate::scene::string_colour(&f.look, k));
        for (s, t) in &self.heard {
            let age = self.time - t;
            if s.loud <= 0.0 || !(0.0..SEEN).contains(&age) || keys.is_empty() {
                continue;
            }
            let r = s.rung(keys.len());
            let c = usize::from(kinds[r].min(2));
            let p = self.place.at(s.p);
            if f.show.show_notes {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let shade = ((age / SEEN * 4.0) as usize).min(3);
                // Lines are finer than hoops.
                let most = if s.hoop == NONE { 5.0 + 15.0 * s.loud } else { 8.0 + 26.0 * s.loud };
                circle(&mut rings[c][shade], p, 4.0 + most * (1.0 - (-age * 4.0).exp()));
            }
            if f.show.show_lines && age < 0.8 {
                let octave = f.settings.pen_octaves[usize::from(s.pen) % PENS];
                let key = (i16::from(keys[r]) + 12 * i16::from(octave)).clamp(0, 127);
                pops.push(Drift {
                    x: to_f32(p[0]),
                    y: to_f32(p[1] - 17.0 - 10.0 * age),
                    text: note_name(u8::try_from(key).unwrap_or(0)).into(),
                    colour: colour(if c < 2 { paints[c] } else { f.look.main }).with_alpha(to_f32((1.0 - age / 0.8).powf(0.7))),
                    bold: kinds[r] == 0,
                });
            }
        }
        sync(&self.pops, pops);
        let shades = [0.8, 0.5, 0.26, 0.1];
        let all = rings.into_iter().zip(paints).flat_map(|(r, c)| r.into_iter().zip(shades).map(move |(d, a)| (d, c, a)));
        sync(&self.rings, all.map(|(d, c, a)| Curve { path: d.into(), colour: colour(c).with_alpha(a), width: 2.0 }).collect());
    }

    /// What is at a place in the window. The one that is selected is on top, then the smallest.
    fn find(&self, p: P, sel: Option<usize>) -> Spot {
        let all = self.hoops.all();
        if let Some(n) = sel.filter(|n| *n < all.len())
            && let Some((_, part)) = self.handles(&all[n]).into_iter().find(|(at, _)| far(*at, p) <= GRIP)
        {
            return Spot::Hoop(n, part);
        }
        let at = self.place.from(p);
        let mut order: Vec<usize> = (0..all.len()).collect();
        order.sort_by(|a, b| {
            let big = |n: usize| if Some(n) == sel { 0.0 } else { all[n].size[0] * all[n].size[1] };
            big(*a).total_cmp(&big(*b))
        });
        let off = |n: usize| {
            let q = all[n].inner(at);
            let long = q[0].hypot(q[1]);
            // In the very middle every way out is as good.
            let (q, long) = if long < 1e-6 { ([1.0, 0.0], 1.0) } else { (q, long) };
            far(self.place.at(all[n].outer([q[0] / long, q[1] / long])), p)
        };
        // Of a small one there is some left to take it by.
        let near = |n: usize| NEAR.min(all[n].size[0].min(all[n].size[1]) * self.place.r * if all[n].holds(at) { 0.35 } else { 1.0 });
        if let Some(n) = order.iter().find(|n| off(**n) <= near(**n)) {
            return Spot::Hoop(*n, Part::Edge);
        }
        if let Some(n) = order.iter().find(|n| all[**n].holds(at)) {
            return Spot::Hoop(*n, Part::Inside);
        }
        if at[0].hypot(at[1]) < 1.0 { Spot::Free } else { Spot::None }
    }
}

/// To the middle, if that is near.
fn snap(p: P) -> P {
    if p[0].hypot(p[1]) < 0.025 { [0.0; 2] } else { p }
}

/// A hoop with a part of it moved from one place in the ring to another.
fn moved(was: &Hoop, part: Part, from: P, to: P) -> Hoop {
    let mut h = *was;
    match part {
        Part::Inside => {
            h.p = snap(add(was.p, sub(to, from), 1.0));
            // Its middle stays in the ring.
            let long = h.p[0].hypot(h.p[1]);
            if long > 1.0 {
                h.p = [h.p[0] / long, h.p[1] / long];
            }
        }
        Part::Edge => {
            let long = |p: P| {
                let q = was.inner(p);
                q[0].hypot(q[1])
            };
            let (small, big) = (was.size[0].min(was.size[1]), was.size[0].max(was.size[1]));
            // As big as it can be without another shape.
            let by = (long(to) / long(from).max(0.1)).clamp(LEAST / small, (MOST / big).max(LEAST / small));
            h.size = was.size.map(|s| s * by);
        }
        Part::End(k) => {
            let by = was.inner(to)[k].abs() / was.inner(from)[k].abs().max(0.1);
            h.size[k] = (was.size[k] * by).clamp(LEAST, MOST);
            // A circle is easy to find again.
            if (h.size[k] - h.size[1 - k]).abs() < 0.012 {
                h.size[k] = h.size[1 - k];
            }
        }
        Part::Tilt => {
            let angle = |p: P| (p[1] - was.p[1]).atan2(p[0] - was.p[0]).to_degrees();
            let tilt = (was.tilt + angle(to) - angle(from)).rem_euclid(180.0);
            let step = (tilt / 15.0).round() * 15.0;
            h.tilt = if (tilt - step).abs() < 2.0 { step } else { tilt }.rem_euclid(180.0);
        }
    }
    h
}

/// Where a place on the dial puts the pen: how far out in per cent, and which way in degrees.
fn hole(p: P, fine: bool) -> (f64, f64) {
    let d = sub(p, DIAL);
    let out = (d[0].hypot(d[1]) / DIAL_R).min(1.0) * 100.0;
    let turn = d[0].atan2(-d[1]).to_degrees();
    if fine {
        return ((out * 10.0).round() / 10.0, (turn * 10.0).round() / 10.0);
    }
    let step = (turn / 15.0).round() * 15.0;
    (out.round(), if (turn - step).abs() < 3.0 { step } else { turn.round() })
}

fn change(m: &Model, f: impl FnOnce(&mut Hoops)) {
    let mut s = m.p.shared.hoops();
    f(&mut s);
    s.tidy();
    m.p.shared.set_hoops(&s);
}

fn full(m: &mut Model) {
    m.say(&format!("{MOST_HOOPS} hoops are the most there can be"));
}

pub fn press(m: &mut Model, x: f32, y: f32, shift: bool) {
    let from = [f64::from(x), f64::from(y)];
    let sel = picked(&m.p);
    m.scene.wheels.hoops = m.p.shared.hoops();
    let s = &m.scene.wheels;
    if !s.place.whole && x > 850.0 {
        if far(from, DIAL) <= DIAL_R + 10.0 {
            let (pen, before) = (s.pen, bank::here(&m.p));
            for first in [id::PEN_DISTANCE, id::PEN_ANGLE] {
                m.gesture(pen_id(first, pen), true);
            }
            m.scene.wheels.hold = Some(Hold::Pen { pen, before });
            move_to(m, x, y, shift);
        }
        return;
    }
    let hold = match s.find(from, sel) {
        Spot::Hoop(n, part) if !shift => Some(Hold::Hoop { n, part, was: s.hoops.list[n], from, before: bank::here(&m.p), moved: false }),
        Spot::None => None,
        _ => Some(Hold::Draw { from, before: bank::here(&m.p), n: None }),
    };
    m.p.shared.pick_hoop(if let Some(Hold::Hoop { n, .. }) = hold { Some(n) } else { None });
    m.scene.wheels.hold = hold;
}

pub fn move_to(m: &mut Model, x: f32, y: f32, fine: bool) {
    let p = [f64::from(x), f64::from(y)];
    let sel = picked(&m.p);
    let s = &mut m.scene.wheels;
    let place = s.place;
    match &mut s.hold {
        None => {
            let spot = s.find(p, sel);
            s.hover = if let Spot::Hoop(n, _) = spot { Some(n) } else { None };
            let zone = match spot {
                Spot::None => 0,
                Spot::Free => 1,
                Spot::Hoop(_, Part::Inside) => 2,
                Spot::Hoop(_, Part::Edge | Part::End(_)) => 3,
                Spot::Hoop(_, Part::Tilt) => 4,
            };
            m.with(|ui| ui.global::<Rolling>().set_zone(zone));
        }
        Some(Hold::Hoop { n, part, was, from, moved: far_enough, .. }) => {
            *far_enough |= far(p, *from) > 3.0;
            if *far_enough {
                let (n, h) = (*n, moved(was, *part, place.from(*from), place.from(p)));
                change(m, |s| s.list[n] = h);
            }
        }
        Some(Hold::Draw { from, n, .. }) => {
            if n.is_none() && far(p, *from) < 9.0 {
                return;
            }
            let r = (far(p, *from) / place.r).clamp(LEAST, MOST);
            let h = Hoop { p: snap(place.from(*from)), size: [r; 2], ..Hoop::default() };
            let mut new = *n;
            let old = new;
            change(m, |s| match new {
                Some(n) => s.list[n] = h,
                None => new = s.add(h),
            });
            if new.is_none() {
                m.scene.wheels.hold = None;
                full(m);
                return;
            }
            if old.is_none() {
                m.p.shared.pick_hoop(new);
            }
            if let Some(Hold::Draw { n, .. }) = &mut m.scene.wheels.hold {
                *n = new;
            }
        }
        Some(Hold::Pen { pen, .. }) => {
            let pen = *pen;
            let (out, turn) = hole(p, fine);
            m.put(pen_id(id::PEN_DISTANCE, pen), out);
            // In the very middle there is no direction.
            if out > 2.0 {
                m.put(pen_id(id::PEN_ANGLE, pen), turn);
            }
        }
    }
}

pub fn release(m: &mut Model) {
    match m.scene.wheels.hold.take() {
        Some(Hold::Hoop { moved: false, n, from, .. }) => {
            let p = m.scene.wheels.place.from(from);
            m.p.shared.touch_wheels(Touch::Pluck { hoop: n, p });
        }
        Some(Hold::Hoop { before, .. } | Hold::Draw { before, .. }) => m.done(before),
        Some(Hold::Pen { pen, before }) => {
            for first in [id::PEN_DISTANCE, id::PEN_ANGLE] {
                m.gesture(pen_id(first, pen), false);
            }
            m.done(before);
        }
        None => {}
    }
}

pub fn pluck(m: &Model, x: f32, y: f32) {
    let p = [f64::from(x), f64::from(y)];
    if let Spot::Hoop(hoop, _) = m.scene.wheels.find(p, None) {
        m.p.shared.touch_wheels(Touch::Pluck { hoop, p: m.scene.wheels.place.from(p) });
    }
}

/// Other hoops, somewhere a pen gets to.
pub fn dice(m: &mut Model) {
    let mut s = Hoops::default();
    for _ in 0..2 + m.rng.below(4) {
        let r = m.rng.range(0.12, 0.42);
        let flat = if m.rng.below(3) == 0 { m.rng.range(0.4, 0.8) } else { 1.0 };
        // Not two of them in the same place, if that can be had.
        let mut p = [0.0; 2];
        for _ in 0..20 {
            p = way(m.rng.range(0.0, TAU), m.rng.range(0.15, (0.98 - r).min(0.7)));
            if s.all().iter().all(|o| far(o.p, p) > 0.55 * (r + o.size[0])) {
                break;
            }
        }
        let plays = if m.rng.below(4) == 0 { Edge::In } else { Edge::Both };
        let tilt = if flat < 1.0 { (m.rng.range(0.0, 12.0)).floor() * 15.0 } else { 0.0 };
        let two = |v: f64| (v * 1000.0).round() / 1000.0;
        s.add(Hoop {
            p: p.map(two),
            size: [r, r * flat].map(two),
            tilt,
            span: 2 + u8::try_from(m.rng.below(5)).unwrap_or(0),
            plays,
            channel: 0,
        });
    }
    m.p.shared.set_hoops(&s);
    m.p.shared.pick_hoop(None);
}

pub fn command(m: &mut Model, c: &str, n: usize) -> bool {
    let sel = picked(&m.p);
    match c {
        "wheels-pen" => {
            let n = n.min(PENS - 1);
            m.scene.wheels.pen = n;
        }
        // Other wheels and other holes for the pens that are there.
        "wheels-new" => m.edit(|m| {
            for pen in (0..PENS).filter(|n| m.is_on(pen_id(id::PEN_ON, *n))).collect::<Vec<_>>() {
                let teeth = m.rng.below(TEETH.len());
                m.set(pen_id(id::PEN_WHEEL, pen), real(teeth));
                let (out, turn) = (m.rng.range(45.0, 100.0).round(), (m.rng.range(-12.0, 12.0)).round() * 15.0);
                m.set(pen_id(id::PEN_DISTANCE, pen), out);
                m.set(pen_id(id::PEN_ANGLE, pen), turn);
            }
        }),
        "hoops-new" => m.edit(dice),
        "hoops-clear" => {
            m.p.shared.pick_hoop(None);
            m.edit(|m| m.p.shared.set_hoops(&Hoops::default()));
        }
        "hoop-new" => {
            // One after the other round the middle.
            let k = real(m.p.shared.hoops().count);
            let mut new = None;
            m.edit(|m| change(m, |s| new = s.add(Hoop { p: way(TAU * k * 0.382, 0.45), ..Hoop::default() })));
            match new {
                Some(_) => m.p.shared.pick_hoop(new),
                None => full(m),
            }
        }
        "hoop-remove" => {
            if let Some(n) = sel {
                m.p.shared.pick_hoop(None);
                m.edit(|m| change(m, |s| s.remove(n)));
            }
        }
        "hoop-none" => m.p.shared.pick_hoop(None),
        // Left, right, up, down; from 4 on a small step.
        "hoop-nudge" => {
            if let Some(h) = sel {
                let by = if n >= 4 { 0.002 } else { 0.01 };
                let d = [[-by, 0.0], [by, 0.0], [0.0, -by], [0.0, by]][n % 4];
                m.edit(|m| change(m, |s| s.list[h].p = add(s.list[h].p, d, 1.0)));
            }
        }
        // Bit 0 is up, bit 1 is fine. On a hoop its size, elsewhere how fast the wheels are.
        "wheels-wheel" => {
            let (up, fine) = (n & 1 != 0, n & 2 != 0);
            let Some(i) = m.scene.wheels.hover.filter(|i| *i < m.p.shared.hoops().count) else {
                m.step(id::LAP, if up { -1 } else { 1 }, fine);
                return true;
            };
            let by = if fine { 0.005 } else { 0.03 } * if up { 1.0 } else { -1.0 };
            m.edit(|m| {
                change(m, |s| {
                    let h = s.list[i];
                    // As if its edge was taken where it is widest.
                    let long = usize::from(h.size[1] > h.size[0]);
                    let to = |r: f64| h.outer(if long == 0 { [r, 0.0] } else { [0.0, r] });
                    s.list[i] = moved(&h, Part::Edge, to(1.0), to(1.0 + by / h.size[long]));
                });
            });
        }
        _ => return false,
    }
    true
}

/// How long a figure is with these settings, for the tests of the presets.
#[cfg(test)]
pub fn beats(p: &PluginParams, pen: usize) -> f64 {
    let s = p.settings().wheels;
    s.lap * real(s.pens[pen].figure().1)
}

const _: () = assert!(LAPS.len() == 12 && LASTS.len() == 7 && TEETH.len() == 20);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hoops_are_moved_and_stretched() {
        let h = Hoop { p: [0.3, 0.2], size: [0.4, 0.2], ..Hoop::default() };
        let near = |a: P, b: P| assert!(far(a, b) < 1e-9, "{a:?} {b:?}");
        near(moved(&h, Part::Inside, [0.3, 0.2], [0.4, 0.1]).p, [0.4, 0.1]);
        near(moved(&h, Part::Inside, [0.3, 0.2], [0.01, 0.01]).p, [0.0, 0.0]);
        let out = moved(&h, Part::Inside, [0.3, 0.2], [9.0, 0.2]).p;
        assert!((out[0].hypot(out[1]) - 1.0).abs() < 1e-9 && out[0] > 0.99);
        near(moved(&h, Part::Edge, [0.7, 0.2], [0.9, 0.2]).size, [0.6, 0.3]);
        near(moved(&h, Part::Edge, [0.7, 0.2], [9.0, 0.2]).size, [1.0, 0.5]);
        near(moved(&h, Part::Edge, [0.7, 0.2], [0.3, 0.2]).size, [0.1, 0.05]);
        near(moved(&h, Part::End(1), [0.3, 0.4], [0.6, 0.5]).size, [0.4, 0.3]);
        near(moved(&h, Part::End(1), [0.3, 0.4], [0.3, 0.595]).size, [0.4, 0.4]);
        assert!((moved(&h, Part::Tilt, [0.3, 0.0], [0.5, 0.2]).tilt - 90.0).abs() < 1e-9);
        assert!((moved(&h, Part::Tilt, [0.7, 0.2], [0.7, 0.62]).tilt - 45.0).abs() < 1.5);
    }

    #[test]
    fn what_is_under_the_pointer() {
        let hoop = |x: f64, r: f64| Hoop { p: [x, 0.0], size: [r; 2], ..Hoop::default() };
        let s = Scene { hoops: Hoops::new(&[hoop(0.0, 0.6), hoop(0.3, 0.2)]), ..Scene::default() };
        let at = |x: f64, y: f64, sel| s.find(s.place.at([x, y]), sel);
        assert_eq!(at(0.3, 0.0, None), Spot::Hoop(1, Part::Inside));
        // The one that is selected comes first.
        assert_eq!(at(0.3, 0.0, Some(0)), Spot::Hoop(0, Part::Inside));
        assert_eq!(at(-0.6, 0.0, None), Spot::Hoop(0, Part::Edge));
        assert_eq!(at(-0.6, 0.0, Some(0)), Spot::Hoop(0, Part::End(0)));
        assert_eq!(at(0.0, -0.6 - STALK / s.place.r, Some(0)), Spot::Hoop(0, Part::Tilt));
        assert_eq!((at(0.0, 0.8, None), at(0.9, 0.9, None)), (Spot::Free, Spot::None));
        assert_eq!(at(0.3, 0.0, Some(7)), Spot::Hoop(1, Part::Inside));
    }

    #[test]
    fn the_dial_puts_the_pen_where_it_is_shown() {
        for (turn, out) in [(0.0, 50.0), (90.0, 80.0), (-135.0, 100.0), (37.0, 33.0)] {
            let p = add(DIAL, way(f64::to_radians(turn), DIAL_R * out / 100.0), 1.0);
            assert_eq!(hole(p, false), (out, turn));
        }
        assert_eq!(hole(add(DIAL, [0.0, 500.0], 1.0), true).0, 100.0);
    }

    #[test]
    fn settings_of_a_hoop() {
        let other = |id| crate::rain::info(id).is_some() || id == crate::life::DENSITY || crate::shapes::is_prop(id) || bank::is_ours(id);
        assert!(!(WIDTH..=CHANNEL).any(other));
        let p = PluginParams::default();
        put(&p, PLAYS, 1.0);
        assert_eq!(p.shared.hoops(), crate::product::first_hoops());
        p.shared.pick_hoop(Some(0));
        for id in WIDTH..=CHANNEL {
            let i = info(id).unwrap();
            for v in [i.range.min(), (i.range.max() / 2.0).ceil(), i.range.max()] {
                put(&p, id, v);
                assert!((value(&p, id) - v).abs() < 1e-9, "{id}");
                assert_eq!(parse(id, &text(&p, id)), Some(v), "{id}");
            }
            if let Some(last) = entries(id).last() {
                assert_eq!(last.0, i.range.max());
            }
        }
        let h = p.shared.hoops().list[0];
        assert_eq!((h.size, h.tilt, h.span, h.plays, h.channel), ([1.0; 2], 179.0, 14, Edge::Both, 16));
    }

    #[test]
    fn figures_in_words() {
        let pen = |teeth| Pen { teeth, ..Pen::default() };
        assert_eq!(facts(&pen(36), 4.0), "8 petals in 3 laps: comes round every 12 beats");
        assert_eq!(facts(&pen(32), 1.0), "3 petals in 1 lap: comes round every 1 beat");
        assert_eq!(beats(&PluginParams::default(), 0), 12.0);
    }
}
