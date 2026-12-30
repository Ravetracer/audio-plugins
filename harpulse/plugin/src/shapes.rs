//! The shapes: a frame with zones in it, what drifts through them, the lines between, what
//! the pointer does there, and the settings of the zone that is selected. How shapes move and
//! what they play is `harpulse_engine::shapes`; that has a frame of height 1, this has the
//! window's coordinates.

use std::collections::VecDeque;
use std::f64::consts::TAU;
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::Ordering::Relaxed;

use aura::prelude::*;
use harpulse_engine::shapes::{
    EACH, Edge, Kind, LEAST, MOST, MOST_CORNERS, MOST_ZONES, NONE, Pulse, Scenery, Shape, Sketch, Sound, Touch, WIDE,
    Zone, corners, rung,
};
use harpulse_engine::tables::note_name;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::bank::{self, Step};
use crate::editor::ui::{Area, Curve, Drift, Drifting, Glow, View};
use crate::editor::{AppWindow, Frame, Model, colour, sync, to_f32};
use crate::paint::mix;
use crate::params::{PluginParams, id, infos};
use crate::rain::circle;
use crate::shared::Look;
use crate::snow::keys;

type P = [f64; 2];

/// Shapes with a radius of so many pixels have room for the name of their note.
const ROOM: f64 = 19.0;
/// How near the pointer has to be to an edge.
const NEAR: f64 = 7.0;
/// Trails: seconds between two places, and how many.
const PACE: f64 = 0.035;
const LONG: usize = 18;

fn add(a: P, b: P, by: f64) -> P {
    [a[0] + b[0] * by, a[1] + b[1] * by]
}
fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn far(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn go(d: &mut String, how: char, p: P) {
    let _ = write!(d, "{how}{:.1} {:.1}", p[0], p[1]);
}

/// Where the frame is in the window, and how high.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    p: P,
    high: f64,
}

impl Default for Place {
    fn default() -> Self {
        Self::of(false)
    }
}

impl Place {
    fn of(whole: bool) -> Self {
        if whole { Self { p: [226.0, 72.0], high: 690.0 } } else { Self { p: [59.0, 100.0], high: 632.0 } }
    }
    fn at(self, p: P) -> P {
        add(self.p, p, self.high)
    }
    fn from(self, p: P) -> P {
        let d = sub(p, self.p);
        [d[0] / self.high, d[1] / self.high]
    }
}

// ---- the zone that is selected ---------------------------------------------

/// Settings of a zone, which the editor's rows treat like parameters, see `rain.rs`.
pub const PROPS: u32 = 1200;
const PLAYS: u32 = PROPS;
const OCTAVE: u32 = PROPS + 1;
const CHANNEL: u32 = PROPS + 2;

pub fn is_prop(id: u32) -> bool {
    (PLAYS..=CHANNEL).contains(&id)
}

pub fn info(id: u32) -> Option<&'static ParamInfo> {
    static ALL: OnceLock<Vec<ParamInfo>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let one = |id, name, min, max| {
            let range = ParamRange::Discrete { min, max };
            ParamInfo { id, name, range, kind: ParamValueKind::Int, default_plain: 0.0, ..infos()[0].clone() }
        };
        vec![one(PLAYS, "Plays", 0, 2), one(OCTAVE, "Octaves", -3, 3), one(CHANNEL, "Channel", 0, 16)]
    });
    all.iter().find(|i| i.id == id)
}

fn picked(p: &PluginParams) -> Option<usize> {
    p.shared.picked_zone().filter(|n| *n < p.shared.sketch().zone_count)
}

pub fn value(p: &PluginParams, id: u32) -> f64 {
    let z = picked(p).map_or_else(Zone::default, |n| p.shared.sketch().zones[n]);
    match id {
        PLAYS => f64::from(z.plays as u8),
        OCTAVE => z.octave.into(),
        _ => z.channel.into(),
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn entry(id: u32, v: f64) -> String {
    match id {
        PLAYS => ["Coming in", "Going out", "Both ways"][(v.max(0.0).round() as usize).min(2)].into(),
        OCTAVE if v > 0.5 => format!("+{v:.0}"),
        CHANNEL if v < 0.5 => "The shape's".into(),
        _ => format!("{:.0}", v + 0.0),
    }
}
pub fn text(p: &PluginParams, id: u32) -> String {
    entry(id, value(p, id))
}
pub fn entries(id: u32) -> Vec<(f64, String)> {
    let (from, to) = match id {
        PLAYS => (0, 2),
        OCTAVE => (-3, 3),
        _ => (0, 16),
    };
    (from..=to).map(|n| (f64::from(n), entry(id, f64::from(n)))).collect()
}
pub fn parse(id: u32, text: &str) -> Option<f64> {
    let t = text.trim();
    t.parse().ok().or_else(|| entries(id).into_iter().find(|e| e.1.eq_ignore_ascii_case(t)).map(|e| e.0))
}
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn put(p: &PluginParams, id: u32, v: f64) {
    let Some(n) = picked(p) else { return };
    let mut s = p.shared.sketch();
    let z = &mut s.zones[n];
    match id {
        PLAYS => z.plays = [Edge::In, Edge::Out, Edge::Both][(v.max(0.0).round() as usize).min(2)],
        OCTAVE => z.octave = v.round() as i8,
        _ => z.channel = v.max(0.0).round() as u8,
    }
    s.tidy();
    p.shared.set_sketch(&s);
}

// ---- the picture -----------------------------------------------------------

/// What is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot {
    None,
    /// In the frame, where nothing is.
    Free,
    Shape(usize),
    /// A zone, and which way its left or right and its upper or lower edge are taken.
    Zone(usize, [i8; 2]),
}

enum Hold {
    /// Where it was taken, from its middle, and where the pointer went down.
    Shape { shape: usize, off: P, from: P, moved: bool },
    /// A zone or some of its edges.
    Zone { n: usize, edge: [i8; 2], was: Zone, from: P, before: Step, moved: bool },
    /// A new one, from here, once it is one.
    Draw { from: P, before: Step, n: Option<usize> },
    /// A line from a shape to the pointer.
    Link { shape: usize, to: P },
}

#[derive(Default)]
pub struct Scene {
    areas: Rc<VecModel<Area>>,
    edges: Rc<VecModel<Curve>>,
    trails: Rc<VecModel<Curve>>,
    links: Rc<VecModel<Curve>>,
    glows: Rc<VecModel<Glow>>,
    bodies: Rc<VecModel<Curve>>,
    faces: Rc<VecModel<Curve>>,
    lights: Rc<VecModel<Curve>>,
    dots: Rc<VecModel<Curve>>,
    rings: Rc<VecModel<Curve>>,
    names: Rc<VecModel<Drift>>,
    pops: Rc<VecModel<Drift>>,
    place: Place,
    scenery: Scenery,
    sketch: Sketch,
    /// As they are drawn, in the frame.
    shown: Vec<Shape>,
    /// What is left of a leap, which is seen as a glide: the way and the turn.
    glide: Vec<(P, f64)>,
    leaps: u32,
    trail: Vec<VecDeque<[P; MOST_CORNERS]>>,
    trail_at: f64,
    hold: Option<Hold>,
    hover: Option<usize>,
    /// Shapes are joined by dragging, not moved.
    linking: bool,
    /// What is known so far and when it is heard, by `time`, see `bowls.rs`.
    heard: Vec<(Sound, f64)>,
    pulses: Vec<(Pulse, f64)>,
    /// Seconds.
    time: f64,
}

/// A shape with its corners a little rounded, `by` as big.
fn outline(d: &mut String, place: Place, kind: Kind, s: &Shape, by: f64) {
    let c = place.at(s.p);
    if kind == Kind::Circle {
        circle(d, c, s.r * by * place.high);
        return;
    }
    let at = corners(kind, &Shape { r: s.r * by, ..*s });
    let n = kind.corners();
    let mut all = [[0.0; 2]; 2 * MOST_CORNERS];
    let mut count = n;
    if kind == Kind::Star {
        let inner = corners(kind, &Shape { r: s.r * by * 0.52, turn: s.turn + TAU / 10.0, ..*s });
        for k in 0..n {
            (all[2 * k], all[2 * k + 1]) = (at[k], inner[k]);
        }
        count = 2 * n;
    } else {
        all[..n].copy_from_slice(&at[..n]);
    }
    for k in 0..count {
        let (a, b, z) = (all[(k + count - 1) % count], all[k], all[(k + 1) % count]);
        let near = |to: P| place.at(add(b, sub(to, b), (5.0 / place.high / far(to, b).max(1e-6)).min(0.3)));
        go(d, if k == 0 { 'M' } else { 'L' }, near(a));
        let (q, e) = (place.at(b), near(z));
        let _ = write!(d, "Q{:.1} {:.1} {:.1} {:.1}", q[0], q[1], e[0], e[1]);
    }
    d.push('Z');
}

/// Shapes are ink on paper: which colour to write on them.
fn on(fill: u32, look: &Look) -> u32 {
    let light = |c: u32| 3 * (c >> 16 & 0xFF) + 6 * (c >> 8 & 0xFF) + (c & 0xFF);
    let off = |c: u32| light(c).abs_diff(light(fill));
    if off(look.back) >= off(look.main) { look.back } else { look.main }
}

fn step<const N: usize>(v: f64) -> usize {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
    let n = (v.clamp(0.0, 0.999) * N as f64) as usize;
    n
}

impl Scene {
    pub fn attach(&self, ui: &AppWindow) {
        let g = ui.global::<Drifting>();
        g.set_areas(ModelRc::from(Rc::clone(&self.areas)));
        g.set_edges(ModelRc::from(Rc::clone(&self.edges)));
        g.set_trails(ModelRc::from(Rc::clone(&self.trails)));
        g.set_links(ModelRc::from(Rc::clone(&self.links)));
        g.set_glows(ModelRc::from(Rc::clone(&self.glows)));
        g.set_bodies(ModelRc::from(Rc::clone(&self.bodies)));
        g.set_faces(ModelRc::from(Rc::clone(&self.faces)));
        g.set_lights(ModelRc::from(Rc::clone(&self.lights)));
        g.set_dots(ModelRc::from(Rc::clone(&self.dots)));
        g.set_rings(ModelRc::from(Rc::clone(&self.rings)));
        g.set_names(ModelRc::from(Rc::clone(&self.names)));
        g.set_pops(ModelRc::from(Rc::clone(&self.pops)));
    }

    pub fn draw(&mut self, ui: &AppWindow, f: &Frame) {
        let g = ui.global::<Drifting>();
        let shared = &f.p.shared;
        if let Ok(s) = shared.drift.try_lock() {
            self.scenery.clone_from(&s);
        }
        self.sketch = shared.sketch();
        self.place = Place::of(ui.global::<View>().get_focus_mode());
        self.time += f.dt;
        self.learn(f.phase, shared.tempo().max(1.0));
        self.follow(f.phase, f.dt);

        let keys = keys(f);
        let kinds = crate::scene::line_kinds(f.settings, shared.lowest.load(Relaxed), &keys);
        let sizes = self.scenery.shapes.map(|s| s.size);
        let at = |i: usize, k: usize| rung(sizes[i], i32::try_from(k).unwrap_or(0) * f.settings.corner_step, keys.len());
        let paint = |r: usize| crate::scene::string_colour(&f.look, kinds[r]);

        self.zones(&g, f, &paint, &at);
        self.lines(&g, f);
        self.trace(f);
        self.shapes(f, &keys, &kinds, &at);
        self.sounds(f, &keys, &kinds, &at);

        let (o, high) = (self.place.p, self.place.high);
        g.set_left(to_f32(o[0]));
        g.set_top(to_f32(o[1]));
        g.set_high(to_f32(high));
        g.set_wide(to_f32(high * WIDE));
        g.set_linking(self.linking);
        g.set_count(i32::try_from(self.sketch.zone_count).unwrap_or(0));
        g.set_joined(!self.sketch.links().is_empty());
        g.set_picked(picked(f.p).map_or(0, |n| i32::try_from(n + 1).unwrap_or(0)));
    }

    /// Finds out when those sounds are that have not been seen before.
    fn learn(&mut self, now: f64, tempo: f64) {
        let when = |t: f64| self.time - (now - t) * 60.0 / tempo;
        self.heard.resize(self.scenery.sounds.len(), (Sound::default(), 0.0));
        for (known, s) in self.heard.iter_mut().zip(&self.scenery.sounds) {
            if known.0 != *s {
                *known = (*s, when(s.t));
            }
        }
        self.pulses.resize(self.scenery.pulses.len(), (Pulse::default(), 0.0));
        for (known, s) in self.pulses.iter_mut().zip(&self.scenery.pulses) {
            if known.0 != *s {
                *known = (*s, when(s.from));
            }
        }
    }

    /// Where the shapes are now: the engine is a little ahead.
    fn follow(&mut self, now: f64, dt: f64) {
        let s = &self.scenery;
        self.shown.resize(MOST, Shape::default());
        self.glide.resize(MOST, ([0.0; 2], 0.0));
        self.trail.resize(MOST, VecDeque::new());
        let leapt = s.leaps != self.leaps;
        self.leaps = s.leaps;
        let left = (-dt * 7.0).exp();
        for i in 0..MOST {
            if i % EACH >= s.count[i / EACH] {
                self.shown[i] = Shape::default();
                self.trail[i].clear();
                continue;
            }
            let b = s.shapes[i];
            // One that waits has gone nowhere since.
            let ahead = if s.still { 0.0 } else { (s.time - now.max(s.until[i])).clamp(-0.1, 0.15) };
            let ahead = if s.until[i] > s.time { 0.0 } else { ahead };
            let mut to = Shape { p: add(b.p, b.v, -ahead), turn: b.turn - b.spin * ahead, ..b };
            let was = self.shown[i];
            let glide = &mut self.glide[i];
            *glide = if was.r == 0.0 {
                ([0.0; 2], 0.0)
            } else if leapt {
                let sides = if Kind::of(i) == Kind::Circle { TAU } else { TAU / f64::from(u8::try_from(Kind::of(i).corners()).unwrap_or(1)) };
                let turn = was.turn - to.turn;
                (sub(was.p, to.p), turn - sides * (turn / sides).round())
            } else {
                ([glide.0[0] * left, glide.0[1] * left], glide.1 * left)
            };
            to.p = add(to.p, glide.0, 1.0);
            to.turn += glide.1;
            self.shown[i] = to;
        }
    }

    fn there(&self) -> impl Iterator<Item = usize> + use<> {
        self.scenery.all()
    }

    /// Zones and their edges, which bend where a corner has hold of them, and swing after.
    fn zones(&self, g: &Drifting, f: &Frame, paint: &impl Fn(usize) -> u32, at: &impl Fn(usize, usize) -> usize) {
        let place = self.place;
        let sel = picked(f.p);
        let mut areas = Vec::new();
        let mut lines = vec![(String::new(), f.look.outer, 0.75, 1.6)];
        let mut handles = String::new();
        for (n, z) in self.sketch.zones().iter().enumerate() {
            let (a, b) = (place.at(z.p), place.at(add(z.p, z.size, 1.0)));
            areas.push(Area {
                x: to_f32(a[0]),
                y: to_f32(a[1]),
                w: to_f32(b[0] - a[0]),
                h: to_f32(b[1] - a[1]),
                picked: sel == Some(n),
                text: zone_text(z).into(),
            });
            let ends = [[a, [a[0], b[1]]], [a, [b[0], a[1]]], [[b[0], a[1]], b], [[a[0], b[1]], b]];
            let hidden = [z.p[0] < 0.003, z.p[1] < 0.003, z.p[0] + z.size[0] > WIDE - 0.003, z.p[1] + z.size[1] > 0.997];
            if sel == Some(n) {
                for p in [a, b, [a[0], b[1]], [b[0], a[1]]] {
                    circle(&mut handles, p, 4.0);
                }
            }
            for side in (0..4).filter(|s| !hidden[*s]) {
                let along = ends[side];
                let mut held: Vec<(P, u32)> = Vec::new();
                let mut swing: Option<(f64, f64, u32)> = None;
                for (s, t) in &self.heard {
                    let i = usize::from(s.shape);
                    if s.loud <= 0.0 || usize::from(s.zone) != n || usize::from(s.side) != side || i >= MOST || self.shown[i].r == 0.0 {
                        continue;
                    }
                    let age = self.time - t;
                    let k = usize::from(s.corner);
                    if age < 0.0 {
                        let since = (s.t - s.since) * 60.0 / f.p.shared.tempo().max(1.0);
                        if age > -since {
                            let c = place.at(corners(Kind::of(i), &self.shown[i])[k.min(MOST_CORNERS - 1)]);
                            held.push((c, paint(at(i, k))));
                        }
                    } else if age < 1.2 {
                        let wide = (3.0 + 8.0 * s.loud) * (-age * 3.6).exp();
                        if swing.is_none_or(|w| wide > w.0) {
                            swing = Some((wide, age, paint(at(i, k))));
                        }
                    }
                }
                // Along the edge first, across it second.
                let up = side % 2 == 0;
                let turn = |p: P| if up { [p[1], p[0]] } else { p };
                let (from, to) = (turn(along[0]), turn(along[1]));
                let mut d = String::new();
                if let Some((wide, age, paint)) = swing.filter(|w| w.0 > 0.4) {
                    // A string that swings, there and back at once, and where it is.
                    for by in [wide, -wide, wide * (age * 55.0).cos()] {
                        go(&mut d, 'M', along[0]);
                        let q = |t: f64| turn([from[0] + (to[0] - from[0]) * t, from[1] + by * 1.33]);
                        let (x, y) = (q(0.3), q(0.7));
                        let _ = write!(d, "C{:.1} {:.1} {:.1} {:.1} {:.1} {:.1}", x[0], x[1], y[0], y[1], along[1][0], along[1][1]);
                    }
                    let lit = (wide / 7.0).min(1.0);
                    lines.push((d, mix(f.look.outer, paint, to_f32(lit)), 0.55 + 0.45 * lit, 1.4));
                    continue;
                }
                if held.is_empty() {
                    go(&mut lines[0].0, 'M', along[0]);
                    go(&mut lines[0].0, 'L', along[1]);
                    continue;
                }
                held.sort_by(|a, b| turn(a.0)[0].total_cmp(&turn(b.0)[0]));
                go(&mut d, 'M', along[0]);
                for (p, _) in &held {
                    let p = turn(*p);
                    // It gives, but not for ever.
                    let by = p[1] - from[1];
                    go(&mut d, 'L', turn([p[0].clamp(from[0], to[0]), from[1] + 70.0 * (by / 70.0).tanh()]));
                }
                go(&mut d, 'L', along[1]);
                lines.push((d, held[0].1, 1.0, 1.8));
            }
        }
        sync(&self.areas, areas);
        sync(&self.edges, lines.into_iter().map(|(d, c, a, w)| Curve { path: d.into(), colour: colour(c).with_alpha(a as f32), width: w }).collect());
        g.set_handles(handles.into());
    }

    /// Lines between shapes, and what runs along them.
    fn lines(&self, g: &Drifting, f: &Frame) {
        let place = self.place;
        let (mut lines, mut lit) = (String::new(), [const { String::new() }; 4]);
        let mut sparks = String::new();
        let there = |i: u8| self.shown.get(usize::from(i)).filter(|s| s.r > 0.0).map(|s| place.at(s.p));
        for [a, b] in self.sketch.links() {
            if let (Some(a), Some(b)) = (there(*a), there(*b)) {
                go(&mut lines, 'M', a);
                go(&mut lines, 'L', b);
            }
        }
        let tempo = f.p.shared.tempo().max(1.0);
        for (p, from) in &self.pulses {
            let long = ((p.to - p.from) * 60.0 / tempo).max(0.001);
            let t = (self.time - from) / long;
            if p.loud <= 0.0 || !(0.0..1.0).contains(&t) || self.sketch.linked(p.a, p.b).is_none() {
                continue;
            }
            if let (Some(a), Some(b)) = (there(p.a), there(p.b)) {
                let at = |t: f64| add(a, sub(b, a), t);
                // With a tail of so many pixels.
                let tail = 46.0 / far(a, b).max(1.0);
                for (n, d) in lit.iter_mut().enumerate() {
                    #[allow(clippy::cast_precision_loss)]
                    let part = |k: usize| (t - tail * k as f64 / 4.0).max(0.0);
                    go(d, 'M', at(part(n)));
                    go(d, 'L', at(part(n + 1)));
                }
                circle(&mut sparks, at(t), 2.6 + 3.4 * p.loud);
            }
        }
        let main = f.look.main;
        let faint = if f.settings.shapes.answer == harpulse_engine::shapes::Answer::Never { 0.2 } else { 0.4 };
        let mut all = vec![Curve { path: lines.into(), colour: colour(main).with_alpha(faint), width: 1.4 }];
        all.extend(lit.into_iter().zip([1.0, 0.7, 0.4, 0.18]).map(|(d, a)| Curve { path: d.into(), colour: colour(f.look.inner).with_alpha(a), width: 3.0 }));
        sync(&self.links, all);
        g.set_sparks(sparks.into());
        let mut d = String::new();
        if let Some(Hold::Link { shape, to }) = &self.hold
            && let Some(a) = u8::try_from(*shape).ok().and_then(there)
        {
            go(&mut d, 'M', a);
            go(&mut d, 'L', *to);
        }
        g.set_link(d.into());
    }

    /// Where the corners have been.
    fn trace(&mut self, f: &Frame) {
        let mut lines = [const { String::new() }; 4];
        let shown = f.show.show_orbits;
        let many = self.there().count();
        let next = self.time - self.trail_at >= PACE;
        if next {
            self.trail_at = self.time;
        }
        for i in self.there() {
            let trail = &mut self.trail[i];
            if !shown || many > 24 {
                trail.clear();
                continue;
            }
            let kind = Kind::of(i);
            let now = corners(kind, &self.shown[i]);
            if next {
                trail.push_front(now);
                trail.truncate(LONG);
            }
            for k in 0..kind.corners() {
                let mut last = now[k];
                for (n, p) in trail.iter().enumerate() {
                    if far(last, p[k]) > 0.0012 {
                        let d = &mut lines[n * 4 / LONG];
                        go(d, 'M', self.place.at(last));
                        go(d, 'L', self.place.at(p[k]));
                    }
                    last = p[k];
                }
            }
        }
        let c = colour(f.look.main);
        sync(&self.trails, lines.into_iter().zip([0.3, 0.2, 0.12, 0.05]).map(|(d, a)| Curve { path: d.into(), colour: c.with_alpha(a), width: 1.2 }).collect());
    }

    fn shapes(&self, f: &Frame, keys: &[u8], kinds: &[u8], at: &impl Fn(usize, usize) -> usize) {
        let place = self.place;
        let fills = [0u8, 1, 2].map(|k| crate::scene::string_colour(&f.look, k));
        let class = |r: usize| usize::from(kinds[r].min(2));
        let (mut bodies, mut faces) = ([const { String::new() }; 3], [const { String::new() }; 3]);
        let mut dots = [const { String::new() }; 3];
        let mut names = Vec::new();
        let mut linked = String::new();
        for i in self.there() {
            let (kind, s) = (Kind::of(i), self.shown[i]);
            let n = class(at(i, 0));
            outline(&mut bodies[n], place, kind, &s, 1.0);
            outline(&mut faces[n], place, kind, &s, 0.8);
            if kind != Kind::Circle {
                for (k, p) in corners(kind, &s)[..kind.corners()].iter().enumerate() {
                    circle(&mut dots[class(at(i, k))], place.at(*p), 3.4);
                }
            }
            let from = matches!(self.hold, Some(Hold::Link { shape, .. }) if shape == i);
            if from || self.hover == Some(i) {
                outline(&mut linked, place, kind, &s, 1.0);
            }
            let r = s.r * place.high * if kind == Kind::Triangle { 0.8 } else { 1.0 };
            if f.show.show_lines && r >= ROOM {
                let p = place.at(s.p);
                let k = at(i, 0);
                names.push(Drift { x: to_f32(p[0]), y: to_f32(p[1]), text: note_name(keys[k]).into(), colour: colour(on(fills[n], &f.look)), bold: kinds[k] == 0 });
            }
        }
        sync(&self.names, names);
        let paint = |d: [String; 3], c: [u32; 3]| d.into_iter().zip(c).map(|(d, c)| Curve { path: d.into(), colour: colour(c), width: 0.0 }).collect();
        sync(&self.bodies, paint(bodies, fills));
        sync(&self.faces, paint(faces, fills.map(|c| mix(c, on(c, &f.look), 0.09))));
        let mut all: Vec<Curve> = paint(dots, fills.map(|c| mix(c, f.look.main, if c == fills[2] { 0.7 } else { 0.0 })));
        all.push(Curve { path: linked.into(), colour: colour(f.look.main), width: 1.6 });
        sync(&self.dots, all);
    }

    /// Rings where corners play, their names, and the light on those that do.
    fn sounds(&self, f: &Frame, keys: &[u8], kinds: &[u8], at: &impl Fn(usize, usize) -> usize) {
        const SEEN: f64 = 1.0;
        let place = self.place;
        let mut lit = [0.0f64; MOST];
        let (mut rings, mut pops) = ([const { [const { String::new() }; 4] }; 3], Vec::new());
        let fills = [0u8, 1, 2].map(|k| crate::scene::string_colour(&f.look, k));
        for (s, t) in &self.heard {
            let (age, i) = (self.time - t, usize::from(s.shape));
            if s.loud <= 0.0 || !(0.0..SEEN).contains(&age) || i >= MOST || self.shown[i].r == 0.0 {
                continue;
            }
            lit[i] = lit[i].max((0.35 + 0.65 * s.loud) * (1.0 - age / 0.6).max(0.0).powi(2));
            let whole = s.corner == NONE;
            let k = if whole { 0 } else { usize::from(s.corner) };
            let r = at(i, k);
            let c = usize::from(kinds[r].min(2));
            let shown = self.shown[i];
            let p = place.at(if whole { shown.p } else { corners(Kind::of(i), &shown)[k.min(MOST_CORNERS - 1)] });
            if f.show.show_notes {
                let from = if whole { shown.r * place.high } else { 4.0 };
                let wide = from + (8.0 + 26.0 * s.loud) * (1.0 - (-age * 4.0).exp());
                circle(&mut rings[c][step::<4>(age / SEEN)], p, wide);
            }
            if f.show.show_lines && age < 0.8 {
                // Outwards from the middle of the shape.
                let mid = place.at(shown.p);
                let d = sub(p, mid);
                let long = d[0].hypot(d[1]);
                let out = if long < 1.0 { [0.0, -1.0] } else { [d[0] / long, d[1] / long] };
                let from = if long < 1.0 { mid } else { p };
                let to = add(from, out, if long < 1.0 { shown.r * place.high + 13.0 + 10.0 * age } else { 15.0 + 10.0 * age });
                let octave = self.sketch.zones().get(usize::from(s.zone)).map_or(0, |z| i16::from(z.octave));
                let key = (i16::from(keys[r]) + 12 * octave).clamp(0, 127);
                pops.push(Drift {
                    x: to_f32(to[0]),
                    y: to_f32(to[1]),
                    text: note_name(u8::try_from(key).unwrap_or(0)).into(),
                    colour: colour(if c < 2 { fills[c] } else { f.look.main }).with_alpha(to_f32((1.0 - age / 0.8).powf(0.7))),
                    bold: kinds[r] == 0,
                });
            }
        }
        sync(&self.pops, pops);
        let shades = [0.75, 0.45, 0.24, 0.09];
        let all = rings.into_iter().zip(fills).flat_map(|(r, c)| r.into_iter().zip(shades).map(move |(d, a)| (d, c, a)));
        sync(&self.rings, all.map(|(d, c, a)| Curve { path: d.into(), colour: colour(c).with_alpha(a), width: 1.8 }).collect());
        let mut lights = [const { String::new() }; 4];
        let mut glows = Vec::new();
        for i in self.there().filter(|i| lit[*i] > 0.02) {
            let s = &self.shown[i];
            outline(&mut lights[step::<4>(lit[i])], place, Kind::of(i), s, 1.0);
            let p = place.at(s.p);
            let paint = fills[usize::from(kinds[at(i, 0)].min(2))];
            glows.push(Glow { x: to_f32(p[0]), y: to_f32(p[1]), r: to_f32(s.r * place.high), colour: colour(paint), lit: to_f32(lit[i]) });
        }
        sync(&self.glows, glows);
        let white = mix(if f.look.dark() { f.look.main } else { f.look.back }, 0xFF_FFFF, 0.5);
        sync(&self.lights, lights.into_iter().zip([0.08, 0.22, 0.36, 0.5]).map(|(d, a)| Curve { path: d.into(), colour: colour(white).with_alpha(a), width: 0.0 }).collect());
    }

    fn shape_at(&self, p: P) -> Option<usize> {
        let near = |i: usize| far(self.place.at(self.shown[i].p), p);
        // Small ones are easier to take than they look.
        let reach = |i: usize| (self.shown[i].r * self.place.high * if Kind::of(i) == Kind::Triangle { 0.8 } else { 0.95 }).max(13.0);
        self.there().filter(|i| i < &self.shown.len() && near(*i) <= reach(*i)).min_by(|a, b| (near(*a) / reach(*a)).total_cmp(&(near(*b) / reach(*b))))
    }

    /// What is at a place in the window. The one that is selected is on top.
    fn find(&self, p: P, sel: Option<usize>) -> Spot {
        if let Some(i) = self.shape_at(p) {
            return Spot::Shape(i);
        }
        let zones = self.sketch.zones();
        let order = || sel.into_iter().chain((0..zones.len()).rev().filter(move |n| Some(*n) != sel)).filter(|n| *n < zones.len());
        for n in order() {
            let (a, b) = (self.place.at(zones[n].p), self.place.at(add(zones[n].p, zones[n].size, 1.0)));
            if (0..2).any(|k| p[k] < a[k] - NEAR || p[k] > b[k] + NEAR) {
                continue;
            }
            // Of a small one there is some left to take it by.
            let edge = [0, 1].map(|k| {
                let near = NEAR.min((b[k] - a[k]) * 0.25);
                if p[k] < a[k] + near { -1 } else if p[k] > b[k] - near { 1 } else { 0 }
            });
            if edge != [0, 0] {
                return Spot::Zone(n, edge);
            }
        }
        let at = self.place.from(p);
        if let Some(n) = order().find(|n| zones[*n].holds(at)) {
            return Spot::Zone(n, [0, 0]);
        }
        let inside = (0.0..=WIDE).contains(&at[0]) && (0.0..=1.0).contains(&at[1]);
        if inside { Spot::Free } else { Spot::None }
    }
}

/// What is special about a zone.
fn zone_text(z: &Zone) -> String {
    let mut t = Vec::new();
    match z.plays {
        Edge::In => {}
        Edge::Out => t.push("out".into()),
        Edge::Both => t.push("in, out".into()),
    }
    if z.octave != 0 {
        t.push(format!("{:+} oct", z.octave));
    }
    if z.channel > 0 {
        t.push(format!("ch {}", z.channel));
    }
    t.join("  ")
}

/// To the frame, if that is near.
fn snap(v: f64, most: f64) -> f64 {
    if v < 0.014 { 0.0 } else if v > most - 0.014 { most } else { v }
}

/// A zone with some of its edges moved, or all of it. `by` is in the frame.
fn moved(was: &Zone, edge: [i8; 2], by: P) -> Zone {
    let mut z = *was;
    for (k, most) in [(0, WIDE), (1, 1.0)] {
        let (a, b) = (was.p[k], was.p[k] + was.size[k]);
        let (mut x, mut y) = (a, b);
        match edge {
            [0, 0] => {
                let to = (a + by[k]).clamp(0.0, most - was.size[k]);
                x = if to + was.size[k] > most - 0.014 { most - was.size[k] } else { snap(to, most) };
                y = x + was.size[k];
            }
            e if e[k] < 0 => x = snap(a + by[k], most).clamp(0.0, b - LEAST),
            e if e[k] > 0 => y = snap(b + by[k], most).clamp(a + LEAST, most),
            _ => {}
        }
        (z.p[k], z.size[k]) = (x, y - x);
    }
    z
}

/// The zone between two places in the frame.
fn between(a: P, b: P) -> Zone {
    let mut z = Zone::default();
    for (k, most) in [(0, WIDE), (1, 1.0)] {
        let (x, y) = (snap(a[k].min(b[k]).max(0.0), most), snap(a[k].max(b[k]).min(most), most));
        (z.p[k], z.size[k]) = (x, (y - x).max(LEAST));
    }
    z
}

fn change(m: &Model, f: impl FnOnce(&mut Sketch)) {
    let mut s = m.p.shared.sketch();
    f(&mut s);
    s.tidy();
    m.p.shared.set_sketch(&s);
}

pub fn press(m: &mut Model, x: f32, y: f32, shift: bool) {
    let from = [f64::from(x), f64::from(y)];
    let sel = picked(&m.p);
    m.scene.shapes.sketch = m.p.shared.sketch();
    let s = &m.scene.shapes;
    let hold = match s.find(from, sel) {
        Spot::None => None,
        Spot::Shape(shape) if shift || s.linking => Some(Hold::Link { shape, to: from }),
        Spot::Shape(shape) => Some(Hold::Shape { shape, off: sub(s.shown[shape].p, s.place.from(from)), from, moved: false }),
        Spot::Zone(n, edge) if !shift => {
            Some(Hold::Zone { n, edge, was: s.sketch.zones[n], from, before: bank::here(&m.p), moved: false })
        }
        Spot::Zone(..) | Spot::Free => Some(Hold::Draw { from, before: bank::here(&m.p), n: None }),
    };
    match hold {
        Some(Hold::Zone { n, .. }) => m.p.shared.pick_zone(Some(n)),
        Some(Hold::Draw { .. }) => m.p.shared.pick_zone(None),
        _ => {}
    }
    m.scene.shapes.hold = hold;
}

pub fn move_to(m: &mut Model, x: f32, y: f32) {
    let p = [f64::from(x), f64::from(y)];
    let sel = picked(&m.p);
    let s = &mut m.scene.shapes;
    let place = s.place;
    match &mut s.hold {
        None => {
            let spot = s.find(p, sel);
            s.hover = if let Spot::Shape(i) = spot { Some(i) } else { None };
            let zone = match spot {
                Spot::None => 0,
                Spot::Free => 1,
                Spot::Shape(_) => 2,
                Spot::Zone(_, [0, 0]) => 3,
                Spot::Zone(_, [_, 0]) => 4,
                Spot::Zone(_, [0, _]) => 5,
                Spot::Zone(_, [a, b]) if a == b => 6,
                Spot::Zone(..) => 7,
            };
            m.with(|ui| ui.global::<Drifting>().set_zone(zone));
        }
        Some(Hold::Shape { shape, off, from, moved }) => {
            *moved |= far(p, *from) > 4.0;
            let touch = moved.then(|| Touch::Carry { shape: *shape, to: add(place.from(p), *off, 1.0) });
            if let Some(t) = touch {
                m.p.shared.touch_shapes(t);
            }
        }
        Some(Hold::Zone { n, edge, was, from, moved: far_enough, .. }) => {
            *far_enough |= far(p, *from) > 3.0;
            if *far_enough {
                let d = sub(p, *from);
                let (n, z) = (*n, moved(was, *edge, [d[0] / place.high, d[1] / place.high]));
                change(m, |s| s.zones[n] = z);
            }
        }
        Some(Hold::Draw { from, n, .. }) => {
            if n.is_none() && far(p, *from) < 9.0 {
                return;
            }
            let z = between(place.from(*from), place.from(p));
            let mut new = *n;
            let old = new;
            change(m, |s| match new {
                Some(n) => s.zones[n] = z,
                None => new = s.add_zone(z),
            });
            if new.is_none() {
                m.scene.shapes.hold = None;
                m.say(&format!("{MOST_ZONES} zones are the most there can be"));
                return;
            }
            if old.is_none() {
                m.p.shared.pick_zone(new);
            }
            if let Some(Hold::Draw { n, .. }) = &mut m.scene.shapes.hold {
                *n = new;
            }
        }
        Some(Hold::Link { shape, to }) => {
            *to = p;
            let from = *shape;
            s.hover = s.shape_at(p).filter(|i| *i != from);
        }
    }
}

pub fn release(m: &mut Model) {
    match m.scene.shapes.hold.take() {
        Some(Hold::Shape { moved: true, .. }) => m.p.shared.touch_shapes(Touch::LetGo),
        Some(Hold::Shape { shape, .. }) => m.p.shared.touch_shapes(Touch::Tap(shape)),
        Some(Hold::Zone { before, .. } | Hold::Draw { before, .. }) => m.done(before),
        Some(Hold::Link { shape, to }) => {
            let other = m.scene.shapes.shape_at(to).filter(|i| *i != shape);
            let (Ok(a), Some(Ok(b))) = (u8::try_from(shape), other.map(u8::try_from)) else { return };
            let mut full = false;
            m.edit(|m| {
                change(m, |s| match s.linked(a, b) {
                    Some(n) => s.cut(n),
                    None => full = !s.link(a, b),
                });
            });
            if full {
                m.say("There are no more lines");
            }
        }
        None => {}
    }
}

pub fn pluck(m: &Model, x: f32, y: f32) {
    if let Some(i) = m.scene.shapes.shape_at([f64::from(x), f64::from(y)]) {
        m.p.shared.touch_shapes(Touch::Tap(i));
    }
}

/// Other sizes and other ways. Zones and lines stay.
pub fn dice(m: &mut Model) {
    let seed = u32::try_from(m.rng.below(u32::MAX as usize)).unwrap_or(1);
    m.p.shared.set_shape_seed(seed);
    if m.p.shared.sketch().sizes.iter().any(Option::is_some) {
        change(m, |s| s.sizes = [None; MOST]);
    }
}

pub fn command(m: &mut Model, c: &str, n: usize) -> bool {
    let sel = picked(&m.p);
    match c {
        "shapes-new" => m.edit(dice),
        "shapes-link" => m.scene.shapes.linking = !m.scene.shapes.linking,
        // From the biggest to the smallest: a note that goes on climbs.
        "shapes-join" => m.edit(|m| {
            let count = m.p.settings().shapes.count;
            let mut all: Vec<_> = (0..MOST).filter(|i| i % EACH < count[i / EACH]).collect();
            let size = m.scene.shapes.scenery.shapes.map(|s| s.size);
            all.sort_by(|a, b| size[*b].total_cmp(&size[*a]));
            change(m, |s| {
                s.link_count = 0;
                for w in all.windows(2) {
                    s.link(u8::try_from(w[0]).unwrap_or(0), u8::try_from(w[1]).unwrap_or(0));
                }
            });
        }),
        "shapes-cut" => m.edit(|m| change(m, |s| s.link_count = 0)),
        "zone-new" => {
            // Where there is room for it, more or less.
            let k = f64::from(u8::try_from(m.p.shared.sketch().zone_count).unwrap_or(0) % 4);
            let mut new = None;
            m.edit(|m| change(m, |s| new = s.add_zone(Zone { p: [0.08 + 0.26 * k, 0.12 + 0.1 * k], size: [0.24, 0.34], ..Zone::default() })));
            match new {
                Some(_) => m.p.shared.pick_zone(new),
                None => m.say(&format!("{MOST_ZONES} zones are the most there can be")),
            }
        }
        "zone-remove" => {
            if let Some(n) = sel {
                m.p.shared.pick_zone(None);
                m.edit(|m| change(m, |s| s.remove_zone(n)));
            }
        }
        "zone-none" => {
            m.scene.shapes.linking = false;
            m.p.shared.pick_zone(None);
        }
        // Left, right, up, down; from 4 on a small step.
        "zone-nudge" => {
            if let Some(z) = sel {
                let by = if n >= 4 { 0.002 } else { 0.01 };
                let d = [[-by, 0.0], [by, 0.0], [0.0, -by], [0.0, by]][n % 4];
                m.edit(|m| {
                    change(m, |s| {
                        let old = s.zones[z];
                        s.zones[z].p = add(old.p, d, 1.0);
                    });
                });
            }
        }
        // Bit 0 is up, bit 1 is fine. On a shape its size, elsewhere how fast they all are.
        "shapes-wheel" => {
            let (up, fine) = (n & 1 != 0, n & 2 != 0);
            let Some(i) = m.scene.shapes.hover else {
                m.step(id::SHAPE_SPEED, if up { 1 } else { -1 }, fine);
                return true;
            };
            let by = if fine { 0.01 } else { 0.05 } * if up { 1.0 } else { -1.0 };
            let size = m.scene.shapes.scenery.shapes[i].size;
            m.edit(|m| change(m, |s| s.sizes[i] = Some(((s.sizes[i].unwrap_or(size) + by) * 1000.0).round() / 1000.0)));
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use harpulse_engine::shapes::KINDS;

    #[test]
    fn zones_are_moved_and_stretched() {
        let z = Zone { p: [0.3, 0.3], size: [0.4, 0.2], ..Zone::default() };
        let near = |z: Zone, p: P, size: P| assert!(far(z.p, p) < 1e-9 && far(z.size, size) < 1e-9, "{z:?}");
        near(moved(&z, [0, 0], [0.1, -0.1]), [0.4, 0.2], [0.4, 0.2]);
        near(moved(&z, [0, 0], [5.0, 5.0]), [WIDE - 0.4, 0.8], [0.4, 0.2]);
        near(moved(&z, [-1, 0], [0.1, 0.5]), [0.4, 0.3], [0.3, 0.2]);
        near(moved(&z, [-1, 0], [3.0, 0.0]), [0.7 - LEAST, 0.3], [LEAST, 0.2]);
        near(moved(&z, [1, 1], [0.495, 0.495]), [0.3, 0.3], [0.9, 0.7]);
        near(moved(&z, [0, -1], [0.0, -0.29]), [0.3, 0.0], [0.4, 0.5]);
        near(between([0.5, 0.5], [0.2, 2.0]), [0.2, 0.5], [0.3, 0.5]);
    }

    #[test]
    fn what_is_under_the_pointer() {
        let zone = |x: f64, w: f64| Zone { p: [x, 0.2], size: [w, 0.5], ..Zone::default() };
        let mut s = Scene { sketch: Sketch::new(&[zone(0.2, 0.8), zone(0.5, 0.2)], &[]), shown: vec![Shape::default(); MOST], ..Scene::default() };
        s.scenery.count = [1; KINDS];
        for i in s.scenery.all() {
            s.shown[i] = Shape { p: [0.1, 0.9], r: 0.04, ..Shape::default() };
        }
        let at = |x: f64, y: f64, sel| s.find(s.place.at([x, y]), sel);
        assert!(matches!(at(0.1, 0.9, None), Spot::Shape(_)));
        assert_eq!(at(0.6, 0.4, None), Spot::Zone(1, [0, 0]));
        // The one that is selected comes first.
        assert_eq!(at(0.6, 0.4, Some(0)), Spot::Zone(0, [0, 0]));
        assert_eq!(at(0.2, 0.4, None), Spot::Zone(0, [-1, 0]));
        assert_eq!(at(0.7, 0.7, None), Spot::Zone(1, [1, 1]));
        assert_eq!((at(1.1, 0.1, None), at(1.3, 0.5, None)), (Spot::Free, Spot::None));
        assert_eq!(at(0.6, 0.4, Some(7)), Spot::Zone(1, [0, 0]));
    }

    #[test]
    fn settings_of_a_zone() {
        assert!((PLAYS..=CHANNEL).all(|id| crate::rain::info(id).is_none() && id != crate::life::DENSITY && !bank::is_ours(id)));
        let p = PluginParams::default();
        assert_eq!(value(&p, PLAYS), 0.0);
        put(&p, PLAYS, 1.0);
        assert_eq!(p.shared.sketch(), crate::product::first_sketch());
        p.shared.pick_zone(Some(0));
        for id in PLAYS..=CHANNEL {
            let i = info(id).unwrap();
            assert_eq!((entries(id)[0].0, entries(id).last().unwrap().0), (i.range.min(), i.range.max()));
            for (v, t) in entries(id) {
                put(&p, id, v);
                assert_eq!((value(&p, id), text(&p, id), parse(id, &t)), (v, t.clone(), Some(v)));
            }
        }
        assert_eq!(zone_text(&p.shared.sketch().zones[0]), "in, out  +3 oct  ch 16");
    }
}
