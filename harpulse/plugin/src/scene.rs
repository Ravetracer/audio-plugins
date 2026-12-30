//! The harp: where everything on it is, in the window's coordinates, and what
//! the pointer does there.
//!
//! Every note is a string, the lowest on the left and the longest. A bead
//! climbs each string once a turn. The bars are frets across all strings, each
//! at the same part of every string's length, so they fan out to the left. A
//! bead that crosses a fret that is on plucks its string.

use std::fmt::Write as _;
use std::rc::Rc;

use aura::prelude::ParamInfo;
use harpulse_engine::seq::{Length, Mode, Settings};
use harpulse_engine::{BARS, bar_place, tables};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::editor::ui::{Bead, Curve, Fret, Picture, StringEnd};
use crate::editor::{AppWindow, Frame, Model, colour, sync, to_f32};
use crate::paint::mix;
use crate::params::{PluginParams, bar_id, id};
use crate::{bowls, life, rain, shapes, wheels};
use crate::bank::{self, Step};
use crate::shared::Look;

/// What is selected has settings of its own, see there.
pub use crate::rain::PROPS;
pub use crate::life::before;

pub fn info(id: u32) -> Option<&'static ParamInfo> {
    if id == life::DENSITY { Some(life::info()) } else if shapes::is_prop(id) { shapes::info(id) } else if wheels::is_prop(id) { wheels::info(id) } else { rain::info(id) }
}
pub fn value(p: &PluginParams, id: u32) -> f64 {
    if id == life::DENSITY { life::value(p) } else if shapes::is_prop(id) { shapes::value(p, id) } else if wheels::is_prop(id) { wheels::value(p, id) } else { rain::value(p, id) }
}
pub fn text(p: &PluginParams, id: u32) -> String {
    if id == life::DENSITY { life::text(p) } else if shapes::is_prop(id) { shapes::text(p, id) } else if wheels::is_prop(id) { wheels::text(p, id) } else { rain::text(p, id) }
}
pub fn parse(id: u32, text: &str) -> Option<f64> {
    if id == life::DENSITY { life::parse(text) } else if shapes::is_prop(id) { shapes::parse(id, text) } else if wheels::is_prop(id) { wheels::parse(id, text) } else { rain::parse(id, text) }
}
pub fn put(p: &PluginParams, id: u32, v: f64) {
    if id == life::DENSITY { life::put(p, v) } else if shapes::is_prop(id) { shapes::put(p, id, v) } else if wheels::is_prop(id) { wheels::put(p, id, v) } else { rain::put(p, id, v) }
}

pub fn entries(id: u32) -> Vec<(f64, String)> {
    if shapes::is_prop(id) { shapes::entries(id) } else if wheels::is_prop(id) { wheels::entries(id) } else { rain::entries(id) }
}

/// The outermost strings.
const LEFT: f32 = 196.0;
const RIGHT: f32 = 1212.0;
/// How far above the soundboard the first fret lies, in turns.
const FIRST: f64 = 1.0 / 24.0;

// `t` is a place between the first string (0) and the last (1), `f` one
// between the soundboard (0) and the neck (1).

fn x_at(t: f32) -> f32 {
    LEFT + (RIGHT - LEFT) * t
}
fn board(t: f32) -> f32 {
    668.0 - 104.0 * t
}
fn length(t: f32) -> f32 {
    548.0 * (0.27 + 0.73 * (1.0 - t).max(0.0).powf(1.55))
}
fn neck(t: f32) -> f32 {
    board(t) - length(t)
}
fn y_at(t: f32, f: f32) -> f32 {
    board(t) - length(t) * f
}
/// The middle of the pin in the neck.
fn pin(t: f32) -> f32 {
    neck(t) - 13.0
}

/// Where on its string something at `turn` is.
fn along(turn: f64) -> f32 {
    to_f32((turn + FIRST).rem_euclid(1.0))
}

#[allow(clippy::cast_precision_loss)]
fn t_of(i: usize, count: usize) -> f32 {
    if count < 2 { 0.0 } else { i as f32 / (count - 1) as f32 }
}

#[allow(clippy::cast_precision_loss)]
fn gap(count: usize) -> f32 {
    (RIGHT - LEFT) / count.saturating_sub(1).max(1) as f32
}

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn nearest(x: f32, count: usize) -> usize {
    let i = ((x - LEFT) / gap(count)).round().max(0.0) as usize;
    i.min(count.saturating_sub(1))
}

#[allow(clippy::cast_precision_loss)]
fn fret(b: usize) -> f32 {
    along(bar_place(b) as f64 / BARS as f64)
}

/// A curve that keeps its place on every string.
fn across(d: &mut String, f: f32) {
    #[allow(clippy::cast_precision_loss)]
    for k in 0..=24 {
        let t = k as f32 / 24.0;
        let x = LEFT - 22.0 + (RIGHT - LEFT + 36.0) * t;
        let _ = write!(d, "{}{x:.1} {:.1}", if k == 0 { 'M' } else { 'L' }, y_at(t, f));
    }
}

/// Soundboard, neck and pillar.
fn wood() -> [String; 3] {
    let (l, r) = (LEFT, RIGHT);
    let soundboard = format!(
        "M{} {}L{} {}Q{} {} {} {}L{} {}Z",
        l - 70.0,
        board(0.0) + 4.0,
        r + 22.0,
        board(1.0) - 2.0,
        r + 44.0,
        board(1.0) + 14.0,
        r + 22.0,
        board(1.0) + 30.0,
        l - 70.0,
        board(0.0) + 44.0
    );
    let mut top = format!("M{} {}", l - 70.0, neck(0.0) - 2.0);
    #[allow(clippy::cast_precision_loss)]
    let steps = (0..=48).map(|k| k as f32 / 48.0);
    for t in steps.clone() {
        let _ = write!(top, "L{:.1} {:.1}", x_at(t), neck(t));
    }
    let end = neck(1.0);
    let _ = write!(top, "L{} {}Q{} {} {} {}", r + 22.0, end + 2.0, r + 40.0, end - 16.0, r + 20.0, end - 24.0);
    for t in steps.rev() {
        let _ = write!(top, "L{:.1} {:.1}", x_at(t), neck(t) - 24.0 - 8.0 * (std::f32::consts::PI * (1.0 - t)).sin());
    }
    let start = neck(0.0);
    let _ = write!(top, "Q{} {} {} {}Z", l - 40.0, start - 34.0, l - 70.0, start - 22.0);
    let pillar = format!(
        "M{} {}L{} {}Q{} 400 {} {}L{} {}Q{} 400 {} {}Z",
        l - 70.0,
        start - 22.0,
        l - 32.0,
        start - 26.0,
        l - 40.0,
        l - 32.0,
        board(0.0) + 20.0,
        l - 70.0,
        board(0.0) + 44.0,
        l - 62.0,
        l - 70.0,
        start - 22.0
    );
    [soundboard, top, pillar]
}

/// What the lowest string is to the others: the scale's first note where a
/// scale filters them, or the lowest itself.
fn tonic(s: &Settings, keys: &[u8]) -> u8 {
    if s.scale == 0xFFF { keys.first().map_or(0, |k| k % 12) } else { s.root % 12 }
}

/// 0 for a root, 1 for a fifth, 2 for the rest. Where there are no fifths,
/// fourths take their colour.
fn kinds(s: &Settings, keys: &[u8]) -> Vec<u8> {
    let root = tonic(s, keys);
    let above = |k: u8| (k % 12 + 12 - root) % 12;
    let second = if keys.iter().any(|k| above(*k) == 7) { 7 } else { 5 };
    keys.iter()
        .map(|k| match above(*k) {
            0 => 0,
            n if n == second => 1,
            _ => 2,
        })
        .collect()
}

/// The same for strings in any order, with the lowest note there is.
pub fn line_kinds(s: &Settings, lowest: u8, keys: &[u8]) -> Vec<u8> {
    kinds(s, &[&[lowest], keys].concat()).split_off(1)
}

pub fn string_colour(look: &Look, kind: u8) -> u32 {
    match kind {
        0 => look.inner,
        1 => look.outer,
        _ => mix(look.back, look.main, 0.6),
    }
}

/// A piece of a vibrating string from `a` to `b`, bent aside by `by`.
fn bow(d: &mut String, x: f32, a: f32, b: f32, by: f32) {
    let q = by * 1.33;
    let k = (b - a) * 0.3;
    let _ = write!(d, "M{x:.1} {a:.1}C{:.1} {:.1} {:.1} {:.1} {x:.1} {b:.1}", x + q, a + k, x + q, b - k);
}

/// The same, there on one side and back on the other: what the eye sees.
fn lens(d: &mut String, x: f32, a: f32, b: f32, by: f32) {
    let q = by * 1.33;
    let k = (b - a) * 0.3;
    bow(d, x, a, b, by);
    let _ = write!(d, "C{:.1} {:.1} {:.1} {:.1} {x:.1} {a:.1}Z", x - q, b - k, x - q, a + k);
}

/// What a drag across the strings changes.
const TOOLS: [u32; 4] = [id::FREE, id::EVEN, id::SPEED, id::GLOBAL];

enum Hold {
    /// Bending the pattern: parameter, its value then, string, where it was
    /// taken, where the pointer was last, how far up the bead is by now in
    /// parts of its string, whether it has moved.
    Shape { id: u32, from: f64, i: usize, start: f32, y: f32, up: f64, moved: bool },
    /// Switching strings on or off along the neck.
    Pins { on: bool, i: usize, before: Step },
    /// Playing on the soundboard.
    Play { i: usize },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Zone {
    None,
    Strings,
    Pins,
    Names,
}

pub struct Scene {
    pub rain: crate::rain::Scene,
    pub snow: crate::snow::Scene,
    pub life: life::Scene,
    pub bowls: bowls::Scene,
    pub shapes: shapes::Scene,
    pub wheels: wheels::Scene,
    beads: Rc<VecModel<Bead>>,
    ends: Rc<VecModel<StringEnd>>,
    frets: Rc<VecModel<Fret>>,
    still: Rc<VecModel<Curve>>,
    glows: Rc<VecModel<Curve>>,
    edges: Rc<VecModel<Curve>>,
    tool: usize,
    hold: Option<Hold>,
    count: usize,
    keys: Vec<u8>,
    /// How far each string swings, and where it is held.
    swing: Vec<f32>,
    node: Vec<f32>,
    time: f64,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            rain: crate::rain::Scene::default(),
            snow: crate::snow::Scene::default(),
            life: life::Scene::default(),
            bowls: bowls::Scene::default(),
            shapes: shapes::Scene::default(),
            wheels: wheels::Scene::default(),
            beads: Rc::default(),
            ends: Rc::default(),
            frets: Rc::default(),
            still: Rc::default(),
            glows: Rc::default(),
            edges: Rc::default(),
            tool: 0,
            hold: None,
            count: 1,
            keys: Vec::new(),
            swing: vec![0.0; harpulse_engine::MAX_NOTES],
            node: vec![0.0; harpulse_engine::MAX_NOTES],
            time: 0.0,
        }
    }
}

impl Scene {
    pub fn attach(&self, ui: &AppWindow) {
        let g = ui.global::<Picture>();
        g.set_beads(ModelRc::from(Rc::clone(&self.beads)));
        g.set_ends(ModelRc::from(Rc::clone(&self.ends)));
        g.set_frets(ModelRc::from(Rc::clone(&self.frets)));
        g.set_still(ModelRc::from(Rc::clone(&self.still)));
        g.set_glows(ModelRc::from(Rc::clone(&self.glows)));
        g.set_edges(ModelRc::from(Rc::clone(&self.edges)));
        let [soundboard, neck, pillar] = wood();
        g.set_soundboard(soundboard.into());
        g.set_neck(neck.into());
        g.set_pillar(pillar.into());
        self.rain.attach(ui);
        self.snow.attach(ui);
        self.life.attach(ui);
        self.bowls.attach(ui);
        self.shapes.attach(ui);
        self.wheels.attach(ui);
    }

    #[allow(clippy::too_many_lines)]
    pub fn draw(&mut self, ui: &AppWindow, f: &Frame) {
        match f.settings.mode {
            Mode::Rings => {}
            Mode::Rain => return self.rain.draw(ui, f),
            Mode::Snow => return self.snow.draw(ui, f),
            Mode::Life => return self.life.draw(ui, f),
            Mode::Bowls => return self.bowls.draw(ui, f),
            Mode::Shapes => return self.shapes.draw(ui, f),
            Mode::Wheels => return self.wheels.draw(ui, f),
        }
        let g = ui.global::<Picture>();
        let (s, look, n) = (f.settings, f.look, f.count);
        self.count = n;
        self.keys = f.p.shared.pitch[..n].iter().map(|k| k.load(std::sync::atomic::Ordering::Relaxed)).collect();
        let kinds = kinds(s, &self.keys);
        let on = |i: usize| s.enabled & (1 << i) != 0;
        self.time = (self.time + f.dt) % 1000.0;

        // Frets.
        let sixteen = f.p.sixteen.value();
        let (mut lit, mut dark) = (String::new(), String::new());
        for b in 0..if sixteen { BARS } else { 8 } {
            if s.bars[b].active {
                across(&mut lit, fret(b));
            } else if f.show.show_orbits {
                across(&mut dark, fret(b));
            }
        }
        g.set_lit(lit.into());
        g.set_dark(dark.into());
        sync(
            &self.frets,
            (0..if sixteen { BARS } else { 8 })
                .map(|b| {
                    let bar = &s.bars[b];
                    let octave = if bar.random {
                        "any".to_owned()
                    } else if bar.octave == 0 {
                        if bar.channel == 0 { "+0".into() } else { String::new() }
                    } else {
                        format!("{:+} oct", bar.octave / 12)
                    };
                    let channel = if bar.channel == 0 { String::new() } else { format!("ch {} ", bar.channel + 1) };
                    Fret {
                        y: y_at(0.0, fret(b)),
                        on: bar.active,
                        glow: f.bar_glow[b],
                        text: format!("{channel}{octave}").trim().into(),
                    }
                })
                .collect(),
        );

        // Strings: which ones swing, and how far.
        let ring = match s.length {
            Length::Seconds(v) => v,
            Length::Loop(part) => part * s.loop_beats * 60.0 / f.p.shared.tempo().max(1.0),
        };
        let fade = to_f32((-f.dt / (ring * 0.45).clamp(0.05, 4.0)).exp());
        let at: Vec<f32> = (0..n).map(|i| along(s.position(i, f.phase))).collect();
        for i in 0..n {
            if f.glow[i] >= 1.0 {
                self.swing[i] = 1.0;
                // Held at the fret the bead is at, if it is at one.
                self.node[i] = (0..BARS)
                    .filter(|b| s.bars[*b].active)
                    .map(fret)
                    .filter(|y| (y - at[i]).abs() < 0.04)
                    .min_by(|a, b| (a - at[i]).abs().total_cmp(&(b - at[i]).abs()))
                    .unwrap_or(0.0);
            } else {
                self.swing[i] *= fade;
            }
        }

        let gap = gap(n);
        let mut still = vec![String::new(); 9];
        let mut muted = String::new();
        let (mut fill, mut edge) = (vec![String::new(); 3], vec![String::new(); 3]);
        #[allow(clippy::cast_precision_loss)]
        for i in 0..n {
            let t = t_of(i, n);
            let (x, a, c, m) = (x_at(t), y_at(t, 0.0), y_at(t, 1.0), y_at(t, self.node[i]));
            let kind = usize::from(kinds[i]);
            let line = &mut still[kind * 3 + if t < 0.34 { 0 } else { usize::from(t >= 0.67) + 1 }];
            if !on(i) {
                let _ = write!(muted, "M{x:.1} {a:.1}V{c:.1}");
            } else if self.swing[i] < 0.02 {
                let _ = write!(line, "M{x:.1} {a:.1}V{c:.1}");
            } else {
                let wide = (gap * 0.46).min(15.0) * self.swing[i];
                let beat = (self.time * (38.0 + i as f64)).sin();
                for (p, q) in [(a, m), (m, c)] {
                    let long = (p - q).abs();
                    if long < 4.0 {
                        continue;
                    }
                    let by = wide * (0.35 + long / 260.0).min(1.0);
                    lens(&mut fill[kind], x, p, q, by);
                    bow(&mut edge[kind], x, p, q, by);
                    bow(&mut edge[kind], x, p, q, -by);
                    bow(line, x, p, q, by * to_f32(beat));
                }
            }
        }
        let curves = |d: Vec<String>, alpha: f32| {
            d.into_iter()
                .zip(0u8..)
                .map(|(d, k)| Curve { path: d.into(), colour: colour(string_colour(&look, k)).with_alpha(alpha), width: 1.0 })
                .collect::<Vec<_>>()
        };
        sync(&self.glows, curves(fill, 0.2));
        sync(&self.edges, curves(edge, 0.7));
        sync(
            &self.still,
            still
                .into_iter()
                .zip(0u8..)
                .map(|(d, k)| Curve {
                    path: d.into(),
                    colour: colour(string_colour(&look, k / 3)),
                    width: [2.6, 1.8, 1.1][usize::from(k % 3)],
                })
                .collect(),
        );
        g.set_muted(muted.into());

        // The thread from bead to bead, but not where one has gone round.
        let mut thread = String::new();
        if f.show.show_lines {
            for i in 1..n {
                if (at[i] - at[i - 1]).abs() < 0.5 {
                    let (p, q) = (t_of(i - 1, n), t_of(i, n));
                    let _ = write!(
                        thread,
                        "M{:.1} {:.1}L{:.1} {:.1}",
                        x_at(p),
                        y_at(p, at[i - 1]),
                        x_at(q),
                        y_at(q, at[i])
                    );
                }
            }
        }
        g.set_thread(thread.into());

        sync(
            &self.beads,
            (0..n)
                .map(|i| {
                    let t = t_of(i, n);
                    let c = if kinds[i] == 2 { look.main } else { string_colour(&look, kinds[i]) };
                    Bead {
                        x: x_at(t),
                        y: y_at(t, at[i]),
                        r: (gap * 0.32).min(6.5) + 2.5 * self.swing[i] * (gap / 20.0).min(1.0),
                        colour: colour(c),
                        on: on(i),
                    }
                })
                .collect(),
        );
        // Names: every one where there is room, else the roots.
        let mut last = f32::MIN;
        sync(
            &self.ends,
            (0..n)
                .map(|i| {
                    let t = t_of(i, n);
                    let (x, root) = (x_at(t), kinds[i] == 0);
                    let k = self.keys[i];
                    let name = if gap <= 31.0 && (!root || x - last < 34.0) {
                        SharedString::new()
                    } else {
                        last = x;
                        if root { tables::note_name(k).into() } else { tables::NOTE_NAMES[usize::from(k % 12)].into() }
                    };
                    StringEnd { x, pin: pin(t), foot: board(t) + 20.0, r: (gap * 0.3).min(5.0), on: on(i), name, root }
                })
                .collect(),
        );
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        g.set_tool(self.tool as i32);
    }

    fn zone(&self, x: f32, y: f32) -> (Zone, usize) {
        let i = nearest(x, self.count);
        let t = ((x - LEFT) / (RIGHT - LEFT)).clamp(0.0, 1.0);
        let zone = if !(LEFT - 24.0..=RIGHT + 20.0).contains(&x) {
            Zone::None
        } else if (y - pin(t)).abs() <= 15.0 {
            Zone::Pins
        } else if y > neck(t) && y < board(t) {
            Zone::Strings
        } else if y >= board(t) && y < board(t) + 42.0 {
            Zone::Names
        } else {
            Zone::None
        };
        (zone, i)
    }
}

/// The strings from one to another, whichever comes first, without the first.
/// A fast pointer skips some; the hand it stands for does not.
fn between(from: usize, to: usize) -> u128 {
    (from.min(to)..=from.max(to)).filter(|i| *i != from).fold(0, |s, i| s | 1 << i)
}

fn paint(m: &Model, which: u128, on: bool) {
    let now = m.p.shared.enabled();
    m.p.shared.set_enabled(if on { now | which } else { now & !which });
}


pub fn press(m: &mut Model, x: f32, y: f32, shift: bool) {
    match m.p.shared.mode() {
        Mode::Rings => {}
        Mode::Rain => return crate::rain::press(m, x, y, shift),
        Mode::Snow => return crate::snow::press(m, x, y),
        Mode::Life => return life::press(m, x, y),
        Mode::Bowls => return bowls::press(m, x, y),
        Mode::Shapes => return shapes::press(m, x, y, shift),
        Mode::Wheels => return wheels::press(m, x, y, shift),
    }
    let (zone, i) = m.scene.zone(x, y);
    m.scene.hold = match zone {
        Zone::None => None,
        Zone::Strings => {
            let id = TOOLS[m.scene.tool];
            m.begin(id);
            Some(Hold::Shape { id, from: m.get(id), i, start: y, y, up: 0.0, moved: false })
        }
        Zone::Pins => {
            let on = m.p.shared.enabled() & (1 << i) == 0;
            let before = bank::here(&m.p);
            paint(m, 1 << i, on);
            Some(Hold::Pins { on, i, before })
        }
        Zone::Names => {
            m.p.shared.pluck(1 << i);
            Some(Hold::Play { i })
        }
    };
}

pub fn move_to(m: &mut Model, x: f32, y: f32, fine: bool) {
    match m.p.shared.mode() {
        Mode::Rings => {}
        Mode::Rain => return crate::rain::move_to(m, x, y, fine),
        Mode::Snow => return crate::snow::move_to(m, x, y),
        Mode::Life => return life::move_to(m, x, y),
        Mode::Bowls => return bowls::move_to(m, x, y),
        Mode::Shapes => return shapes::move_to(m, x, y),
        Mode::Wheels => return wheels::move_to(m, x, y, fine),
    }
    let count = m.scene.count;
    let i = nearest(x, count);
    let mut value = None;
    let mut pluck = 0;
    let mut pins = None;
    match &mut m.scene.hold {
        None => {
            let zone = m.scene.zone(x, y).0;
            m.with(|ui| {
                ui.global::<Picture>().set_zone(match zone {
                    Zone::None => 0,
                    Zone::Strings => 1,
                    Zone::Pins => 2,
                    Zone::Names => 3,
                });
            });
        }
        Some(Hold::Shape { id, from, i, start, y: last, up, moved }) => {
            *moved |= (*start - y).abs() > 3.0;
            // Bit by bit: Shift may go down or up on the way.
            *up += f64::from((*last - y) / length(t_of(*i, count))) * if fine { 0.1 } else { 1.0 };
            *last = y;
            if *moved {
                value = Some((*id, bent(*id, *from, *up, *i)));
            }
        }
        Some(Hold::Pins { on, i: now, .. }) => {
            pins = Some((*on, between(*now, i)));
            *now = i;
        }
        Some(Hold::Play { i: now }) => {
            pluck = between(*now, i);
            *now = i;
        }
    }
    if let Some((id, v)) = value {
        m.put(id, v);
    }
    if let Some((on, which)) = pins {
        paint(m, which, on);
    }
    // Across the soundboard: a glissando.
    m.p.shared.pluck(pluck);
}

/// A shape parameter after the bead of string `i` was dragged `up` by that
/// part of its string.
fn bent(id: u32, from: f64, up: f64, i: usize) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    match id {
        id::FREE => from - up / i.max(1) as f64,
        id::GLOBAL => (from - up).rem_euclid(1.0),
        id::SPEED => from + 0.8 * up,
        _ => from - up,
    }
}

pub fn release(m: &mut Model) {
    // Whichever of them has something in its hand.
    crate::rain::release(m);
    crate::snow::release(m);
    life::release(m);
    bowls::release(m);
    shapes::release(m);
    wheels::release(m);
    match m.scene.hold.take() {
        Some(Hold::Shape { id, i, moved, .. }) => {
            m.end(id);
            if !moved {
                m.p.shared.pluck(1 << i);
            }
        }
        Some(Hold::Pins { before, .. }) => m.done(before),
        Some(Hold::Play { .. }) | None => {}
    }
}

pub fn pluck(m: &mut Model, x: f32, y: f32) {
    match m.p.shared.mode() {
        Mode::Rings => {}
        Mode::Rain => return crate::rain::pluck(m, x, y),
        Mode::Snow => return,
        Mode::Life => return life::pluck(m, x, y),
        Mode::Bowls => return bowls::pluck(m, x, y),
        Mode::Shapes => return shapes::pluck(m, x, y),
        Mode::Wheels => return wheels::pluck(m, x, y),
    }
    let (zone, i) = m.scene.zone(x, y);
    if zone != Zone::None {
        m.p.shared.pluck(1 << i);
    }
}

pub fn command(m: &mut Model, c: &str, n: usize) -> bool {
    match c {
        "tool" => m.scene.tool = n.min(TOOLS.len() - 1),
        // Bit 0 is up, bit 1 is fine.
        "bend" => m.step(TOOLS[m.scene.tool], if n & 1 == 0 { -1 } else { 1 }, n & 2 != 0),
        "straighten" => {
            m.scene.tool = n.min(TOOLS.len() - 1);
            let id = TOOLS[m.scene.tool];
            m.edit(|m| m.set(id, 0.0));
        }
        "fret-octave" => {
            let id = bar_id(id::BAR_OCTAVE, n);
            // Up one, down one, and as it is.
            let v = match crate::params::octave(m.get(id)) {
                0 => 12.0,
                12 => -12.0,
                _ => 0.0,
            };
            m.edit(|m| m.set(id, v));
        }
        _ => return crate::rain::command(m, c, n) || crate::snow::command(m, c) || life::command(m, c, n) || bowls::command(m, c) || shapes::command(m, c, n) || wheels::command(m, c, n),
    }
    true
}

/// What the big dice rolls beside parameters.
pub fn dice(m: &mut Model) {
    match m.p.shared.mode() {
        Mode::Rings => {}
        Mode::Rain => crate::rain::dice(m, true, true),
        Mode::Snow => crate::snow::dice(m),
        Mode::Life => life::dice(m),
        Mode::Bowls => bowls::dice(m),
        Mode::Shapes => shapes::dice(m),
        Mode::Wheels => wheels::dice(m),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frets_lie_in_order_and_on_the_strings() {
        let mut f: Vec<f32> = (0..BARS).map(fret).collect();
        assert!(f.iter().all(|f| (0.0..1.0).contains(f)));
        assert!(f[0] < f[8] && f[8] < f[1] && f[7] < f[15]);
        f.sort_by(f32::total_cmp);
        assert!(f.windows(2).all(|w| w[1] - w[0] > 0.06));
        for k in 0..=20u8 {
            let t = f32::from(k) / 20.0;
            assert!(pin(t) < neck(t) && neck(t) + 140.0 < board(t));
        }
    }

    #[test]
    fn a_dragged_bead_stays_under_the_pointer() {
        for id in [id::FREE, id::EVEN, id::GLOBAL] {
            let i = 7;
            let mut s = Settings { step: 1, free: 0.1, even: 0.1, global: 0.1, ..Settings::default() };
            let before = s.position(i, 0.0);
            let v = bent(id, 0.1, 0.05, i);
            match id {
                id::FREE => s.free = v,
                id::EVEN => s.even = v,
                _ => s.global = v,
            }
            assert!((s.position(i, 0.0) - before - 0.05).abs() < 1e-9, "parameter {id}");
        }
    }

    #[test]
    fn roots_and_fifths_have_their_colours() {
        let s = Settings::default();
        assert_eq!(kinds(&s, &[36, 39, 41, 43, 46, 48]), [0, 2, 2, 1, 2, 0]);
        // No fifths: the fourths.
        assert_eq!(kinds(&s, &[36, 41, 46]), [0, 1, 2]);
        let d = Settings { root: 2, scale: 0b10_1011_0101, ..s };
        assert_eq!(kinds(&d, &[36, 38, 45]), [2, 0, 1]);
    }

    #[test]
    fn a_fast_pointer_skips_no_string() {
        assert_eq!((between(3, 3), between(3, 6), between(6, 3)), (0, 0b111_0000, 0b11_1000));
    }

    #[test]
    fn the_nearest_string() {
        assert_eq!((nearest(0.0, 24), nearest(LEFT + 1.0, 24), nearest(2000.0, 24), nearest(700.0, 1)), (0, 0, 23, 0));
    }
}
