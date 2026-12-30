//! The bowls: round pools seen from above, porcelain that floats on them, and what the
//! pointer does there. How the water moves and what clinks is `harpulse_engine::bowls`; that
//! has pools with a radius of 1, this has the window's coordinates.

use std::f64::consts::{PI, TAU};
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;

use harpulse_engine::bowls::{Clink, MOST, POOLS, RIM, Rings, Scenery, Touch};
use harpulse_engine::tables::note_name;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::editor::ui::{Basin, Curve, Drift, Pond, Vessel, View};
use crate::editor::{AppWindow, Frame, Model, colour, sync, to_f32};
use crate::paint::{mix, rgb};
use crate::rain::circle;
use crate::shared::Look;
use crate::snow::{keys, odd, rung};

type P = [f64; 2];

/// The stone around the water, as wide as `Basin.rim`.
const EDGE: f64 = 10.0;
/// Bowls with a radius of so many pixels have room for the name of their note.
const ROOM: f64 = 14.0;
/// Lines of the current in a pool.
const STREAKS: usize = 110;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pool {
    p: P,
    r: f64,
}

/// Where the pools are, and how big, for each number of them.
fn pools(count: usize, whole: bool) -> Vec<Pool> {
    // The middle of the picture, the radius, and places from there.
    let (c, r, at): (P, f64, &[P]) = match (count, whole) {
        (0 | 1, false) => ([438.0, 416.0], 304.0, &[[0.0, 0.0]]),
        (2, false) => ([438.0, 416.0], 196.0, &[[-184.0, -111.0], [184.0, 111.0]]),
        (3, false) => ([438.0, 416.0], 163.0, &[[-217.0, 143.0], [0.0, -143.0], [217.0, 143.0]]),
        (4, false) => ([438.0, 416.0], 146.0, &[[-196.0, -162.0], [172.0, -162.0], [-172.0, 162.0], [196.0, 162.0]]),
        (_, false) => {
            ([438.0, 416.0], 136.0, &[[-242.0, -170.0], [242.0, -170.0], [0.0, 0.0], [-242.0, 170.0], [242.0, 170.0]])
        }
        (0 | 1, true) => ([640.0, 419.0], 336.0, &[[0.0, 0.0]]),
        (2, true) => ([640.0, 419.0], 276.0, &[[-304.0, -58.0], [304.0, 58.0]]),
        (3, true) => ([640.0, 419.0], 208.0, &[[-374.0, 128.0], [0.0, -128.0], [374.0, 128.0]]),
        (4, true) => ([640.0, 419.0], 184.0, &[[-396.0, -154.0], [-132.0, 154.0], [132.0, -154.0], [396.0, 154.0]]),
        (_, true) => {
            ([640.0, 419.0], 174.0, &[[-406.0, -162.0], [-203.0, 162.0], [0.0, -162.0], [203.0, 162.0], [406.0, -162.0]])
        }
    };
    at.iter().map(|p| Pool { p: [c[0] + p[0], c[1] + p[1]], r }).collect()
}

impl Pool {
    fn at(&self, p: P) -> P {
        [self.p[0] + p[0] * self.r, self.p[1] + p[1] * self.r]
    }
    fn from(&self, p: P) -> P {
        [(p[0] - self.p[0]) / self.r, (p[1] - self.p[1]) / self.r]
    }
}

/// Something that floats with the water and shows how it moves.
#[derive(Clone, Copy, Default)]
struct Streak {
    p: P,
    /// Beats, and how many it has.
    age: f64,
    life: f64,
}

/// What a bowl does after it was struck.
#[derive(Clone, Copy, Default)]
struct Struck {
    lit: f64,
    tilt: P,
}

enum Hold {
    /// A bowl, where it was taken in parts of the pool, and where the pointer went down.
    Bowl { pool: usize, bowl: usize, off: P, from: P, moved: bool },
    /// The water; where the pointer was last.
    Water { pool: usize, last: P, from: P, moved: bool },
}

#[derive(Default)]
pub struct Scene {
    ponds: Rc<VecModel<Pond>>,
    vessels: Rc<VecModel<Vessel>>,
    streaks: Rc<VecModel<Curve>>,
    ripples: Rc<VecModel<Curve>>,
    names: Rc<VecModel<Drift>>,
    drawn: Option<(usize, bool, Look)>,
    pools: Vec<Pool>,
    scenery: Scenery,
    /// Where bowls are drawn, in the pool.
    shown: [[P; MOST]; POOLS],
    /// What is left of a leap, which is seen as a glide.
    glide: [[P; MOST]; POOLS],
    leaps: u32,
    floats: [Vec<Streak>; POOLS],
    hold: Option<Hold>,
    /// The clinks known so far and when they were, by `time`: the water's own time stands
    /// still between those made by hand.
    known: Vec<(Clink, f64)>,
    /// Seconds.
    time: f64,
    chance: u32,
}

struct Paint {
    stone: [u32; 2],
    water: [u32; 3],
    foam: u32,
    china: [u32; 2],
    ink: u32,
}

/// The water is blue in every look and leans a little towards its colours.
fn colours(look: &Look) -> Paint {
    let dark = look.dark();
    let tint = |c: u32| mix(c, look.outer, 0.1);
    let bright = if dark { 0.62 } else { 0.86 };
    let night = if dark { look.back } else { look.main };
    let light = if dark { look.main } else { look.back };
    let stone = if dark { [mix(night, light, 0.42), mix(night, light, 0.2)] } else { [mix(light, 0xFF_FFFF, 0.72), mix(light, night, 0.16)] };
    let china = if dark { [0xEE_F1F2, 0xB4_C4CE] } else { [0xFF_FFFF, 0xC3_D5DE] };
    Paint {
        stone,
        water: [tint(rgb(0.53, 0.62, bright)), tint(rgb(0.552, 0.78, bright * 0.86)), tint(rgb(0.575, 0.86, bright * 0.64))],
        foam: mix(light, 0xFF_FFFF, 0.8),
        china,
        ink: mix(rgb(0.58, 0.8, 0.22), night, 0.3),
    }
}

/// As much of a circle as is in the pool, as an open line.
fn ripple(d: &mut String, pool: &Pool, c: P, r: f64) {
    let (off, most) = ((c[0] - pool.p[0]).hypot(c[1] - pool.p[1]), pool.r);
    if r < 0.5 || r >= off + most {
        return;
    }
    if off + r <= most {
        circle(d, c, r);
        return;
    }
    // What is inside lies around the way to the middle.
    let half = ((off * off + r * r - most * most) / (2.0 * off * r)).clamp(-1.0, 1.0).acos();
    let mid = (pool.p[1] - c[1]).atan2(pool.p[0] - c[0]);
    if half <= 0.02 {
        return;
    }
    let at = |a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin()];
    let (a, b) = (at(mid - half), at(mid + half));
    let large = u8::from(half > PI / 2.0);
    let _ = write!(d, "M{:.1} {:.1}A{r:.1} {r:.1} 0 {large} 1 {:.1} {:.1}", a[0], a[1], b[0], b[1]);
}

impl Scene {
    pub fn attach(&self, ui: &AppWindow) {
        let g = ui.global::<Basin>();
        g.set_ponds(ModelRc::from(Rc::clone(&self.ponds)));
        g.set_vessels(ModelRc::from(Rc::clone(&self.vessels)));
        g.set_streaks(ModelRc::from(Rc::clone(&self.streaks)));
        g.set_ripples(ModelRc::from(Rc::clone(&self.ripples)));
        g.set_names(ModelRc::from(Rc::clone(&self.names)));
    }

    /// What only changes with the pools and the colours.
    fn backdrop(&mut self, g: &Basin, count: usize, whole: bool, look: Look) {
        if self.drawn == Some((count, whole, look)) {
            return;
        }
        self.drawn = Some((count, whole, look));
        self.pools = pools(count, whole);
        let ponds = self.pools.iter().map(|p| Pond { x: to_f32(p.p[0]), y: to_f32(p.p[1]), r: to_f32(p.r) });
        sync(&self.ponds, ponds.collect());
        let c = colours(&look);
        g.set_rim(to_f32(EDGE));
        g.set_stone(colour(c.stone[0]));
        g.set_stone_shade(colour(c.stone[1]));
        g.set_shallow(colour(c.water[0]));
        g.set_water(colour(c.water[1]));
        g.set_deep(colour(c.water[2]));
        g.set_foam(colour(c.foam));
        g.set_china(colour(c.china[0]));
        g.set_china_shade(colour(c.china[1]));
        g.set_ink(colour(c.ink));
    }

    fn odd(&mut self) -> f64 {
        self.chance = self.chance.wrapping_add(1);
        odd(self.chance)
    }

    pub fn draw(&mut self, ui: &AppWindow, f: &Frame) {
        let g = ui.global::<Basin>();
        let shared = &f.p.shared;
        if let Ok(s) = shared.basin.try_lock() {
            self.scenery.clone_from(&s);
        }
        let count = f.settings.bowls.pools.clamp(1, POOLS);
        self.backdrop(&g, count, ui.global::<View>().get_focus_mode(), f.look);
        self.time += f.dt;
        let tempo = shared.tempo().max(1.0);
        let runs = shared.rate() != 0.0;
        let beats = if runs { f.dt * tempo / 60.0 } else { 0.0 };

        self.learn(f.phase, tempo);
        self.follow(f.phase, f.dt);
        self.current(beats, f.dt, f.show.show_orbits, f.look);
        self.gleams(&g);
        let struck = self.clinks(f);
        self.bowls(&g, f, &struck);
    }

    /// Finds out when those clinks were that have not been seen before.
    fn learn(&mut self, now: f64, tempo: f64) {
        // After a jump the same may come again.
        if self.scenery.leaps != self.leaps {
            self.known.clear();
        }
        self.known.resize(self.scenery.clinks.len(), (Clink::default(), 0.0));
        for (known, c) in self.known.iter_mut().zip(&self.scenery.clinks) {
            if known.0 != *c {
                *known = (*c, self.time - (now - c.t) * 60.0 / tempo);
            }
        }
    }

    /// Where the bowls are now: the engine is a little ahead.
    fn follow(&mut self, now: f64, dt: f64) {
        let s = &self.scenery;
        let ahead = if s.still { 0.0 } else { (s.time - now).clamp(-0.1, 0.15) };
        let leapt = s.leaps != self.leaps;
        self.leaps = s.leaps;
        let left = (-dt * 7.0).exp();
        for n in 0..s.pools {
            for i in 0..s.count[n] {
                let b = &s.bowls[n][i];
                let to = [b.p[0] - b.v[0] * ahead, b.p[1] - b.v[1] * ahead];
                let (was, glide) = (self.shown[n][i], &mut self.glide[n][i]);
                *glide = if leapt { [was[0] - to[0], was[1] - to[1]] } else { [glide[0] * left, glide[1] * left] };
                // Seen before it was anywhere.
                if was == [0.0; 2] {
                    *glide = [0.0; 2];
                }
                self.shown[n][i] = [to[0] + glide[0], to[1] + glide[1]];
            }
            self.shown[n][s.count[n]..].fill([0.0; 2]);
        }
    }

    /// Lines that go along with the water.
    fn current(&mut self, beats: f64, dt: f64, shown: bool, look: Look) {
        let mut lines = [const { String::new() }; 3];
        for n in 0..POOLS {
            let mut all = std::mem::take(&mut self.floats[n]);
            if !shown || n >= self.pools.len().min(self.scenery.pools) {
                self.floats[n] = Vec::new();
                continue;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let many = (STREAKS as f64 * (self.pools[n].r / 300.0).powf(1.2)) as usize;
            let new = all.is_empty();
            all.resize(many, Streak::default());
            let stream = self.scenery.streams[n];
            for k in &mut all {
                k.age += beats.max(dt * 0.3);
                if k.age >= k.life {
                    let (far, turn) = (0.96 * self.odd().sqrt(), TAU * self.odd());
                    let life = 3.0 + 5.0 * self.odd();
                    let age = if new { life * self.odd() } else { 0.0 };
                    *k = Streak { p: [far * turn.cos(), far * turn.sin()], age, life };
                }
                let v = stream.at(k.p);
                k.p = [k.p[0] + v[0] * beats, k.p[1] + v[1] * beats];
                let far = k.p[0].hypot(k.p[1]);
                if far > 0.975 {
                    k.p = [k.p[0] * 0.975 / far, k.p[1] * 0.975 / far];
                }
                let fast = v[0].hypot(v[1]);
                if fast < 0.012 {
                    continue;
                }
                // Comes and goes softly.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let step = ((k.age.min(k.life - k.age) * 1.6) as usize).min(2);
                let d = &mut lines[step];
                let at = self.pools[n].at(k.p);
                let _ = write!(d, "M{:.1} {:.1}", at[0], at[1]);
                // Back along the way it came, bent as the water is.
                let long = (0.04 + fast * 0.75).min(0.36) / 5.0;
                let mut p = k.p;
                for _ in 0..5 {
                    let u = stream.at(p);
                    let by = long / u[0].hypot(u[1]).max(1e-4);
                    p = [p[0] - u[0] * by, p[1] - u[1] * by];
                    let far = p[0].hypot(p[1]);
                    if far > 0.985 {
                        break;
                    }
                    let at = self.pools[n].at(p);
                    let _ = write!(d, "L{:.1} {:.1}", at[0], at[1]);
                }
            }
            self.floats[n] = all;
        }
        let foam = colours(&look).foam;
        let curves = lines.into_iter().zip([0.07, 0.16, 0.27]);
        sync(&self.streaks, curves.map(|(d, a)| Curve { path: d.into(), colour: colour(foam).with_alpha(a), width: 1.5 }).collect());
    }

    /// Light on the water: a few wide bows that hardly move.
    fn gleams(&self, g: &Basin) {
        let mut d = String::new();
        for (n, pool) in (0u32..).zip(&self.pools) {
            for k in 0..5u32 {
                let i = n * 16 + k * 3;
                let far = 0.25 + 0.62 * odd(i + 300);
                let turn = TAU * odd(i + 301) + 0.12 * (self.time * 0.23 + f64::from(i)).sin();
                let half = 0.16 + 0.24 * odd(i + 302);
                let at = |a: f64| pool.at([far * a.cos(), far * a.sin()]);
                let (a, b, r) = (at(turn - half), at(turn + half), far * pool.r * 0.7);
                let _ = write!(d, "M{:.1} {:.1}A{r:.1} {r:.1} 0 0 1 {:.1} {:.1}", a[0], a[1], b[0], b[1]);
            }
        }
        g.set_gleams(d.into());
    }

    /// Ripples where bowls have just met, names of small ones, and how those that rang look.
    fn clinks(&self, f: &Frame) -> [[Struck; MOST]; POOLS] {
        const SEEN: f64 = 1.5;
        let mut struck = [[Struck::default(); MOST]; POOLS];
        let (mut rings, mut names) = ([const { String::new() }; 5], Vec::new());
        let keys = keys(f);
        let kinds = crate::scene::line_kinds(f.settings, f.p.shared.lowest.load(Relaxed), &keys);
        let foam = colours(&f.look).foam;
        for (c, at) in &self.known {
            let age = self.time - at;
            let n = usize::from(c.pool);
            if c.loud <= 0.0 || !(0.0..SEEN).contains(&age) || n >= self.pools.len().min(self.scenery.pools) {
                continue;
            }
            let pool = &self.pools[n];
            if f.show.show_notes {
                for (late, much) in [(0.0, 1.0), (0.16, 0.7)] {
                    let age = age - late;
                    if age <= 0.0 {
                        continue;
                    }
                    let r = pool.r.sqrt() * (2.2 + 7.0 * c.loud * much) * (1.0 - (-age * 1.7).exp());
                    let faint = (age / (SEEN - 0.16) + 0.35 * (1.0 - c.loud * much)).clamp(0.0, 0.99);
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    ripple(&mut rings[(faint * 5.0) as usize], pool, pool.at(c.p), r);
                }
            }
            for i in self.rang(c, f.settings.bowls.rings) {
                let b = &self.scenery.bowls[n][i];
                let s = &mut struck[n][i];
                // What chance leaves out is seen to touch, and does not light up.
                if c.dice < f.settings.probability {
                    s.lit = s.lit.max((0.35 + 0.65 * c.loud) * (1.0 - age / 0.7).max(0.0).powi(2));
                    let p = pool.at(self.shown[n][i]);
                    let r = b.r * pool.r;
                    if f.show.show_lines && r < ROOM && age < 1.0 {
                        let k = rung(b.size, keys.len());
                        names.push(Drift {
                            x: to_f32(p[0]),
                            y: to_f32(p[1] - r - 12.0 - 14.0 * age),
                            text: note_name(keys[k]).into(),
                            colour: colour(foam).with_alpha(to_f32((1.0 - age).powf(0.7))),
                            bold: kinds[k] == 0,
                        });
                    }
                }
            }
            for i in c.who.map(usize::from) {
                if i >= self.scenery.count[n] {
                    continue;
                }
                let d = [self.shown[n][i][0] - c.p[0], self.shown[n][i][1] - c.p[1]];
                let far = d[0].hypot(d[1]).max(1e-6);
                let sway = c.loud * (age * 17.0).sin() * (-age * 3.2).exp() * if far < 0.01 { 0.0 } else { 0.3 / far };
                let t = &mut struck[n][i].tilt;
                *t = [t[0] + d[0] * sway, t[1] + d[1] * sway];
            }
        }
        sync(&self.names, names);
        let curves = rings.into_iter().zip([0.62, 0.42, 0.26, 0.14, 0.06]);
        sync(&self.ripples, curves.map(|(d, a)| Curve { path: d.into(), colour: colour(foam).with_alpha(a), width: 1.8 }).collect());
        struck
    }

    /// Those of a pair that are heard.
    fn rang(&self, c: &Clink, rings: Rings) -> impl Iterator<Item = usize> + use<> {
        let n = usize::from(c.pool);
        let count = self.scenery.count[n];
        let [a, b] = c.who.map(usize::from);
        let size = |i: usize| self.scenery.bowls[n].get(i).map_or(0.0, |b| b.size);
        let pair = c.who[1] != RIM && a != b;
        let first = size(a) >= size(b);
        let both = match rings {
            Rings::Bigger if pair => [first, !first],
            Rings::Smaller if pair => [!first, first],
            _ => [true, pair],
        };
        [a, b].into_iter().zip(both).filter(move |(i, on)| *on && *i < count).map(|(i, _)| i)
    }

    fn bowls(&self, g: &Basin, f: &Frame, struck: &[[Struck; MOST]; POOLS]) {
        let keys = keys(f);
        let kinds = crate::scene::line_kinds(f.settings, f.p.shared.lowest.load(Relaxed), &keys);
        let c = colours(&f.look);
        let (mut shadows, mut soft) = (String::new(), String::new());
        let mut all = Vec::new();
        for (n, pool) in self.pools.iter().enumerate().take(self.scenery.pools) {
            for i in 0..self.scenery.count[n] {
                let b = &self.scenery.bowls[n][i];
                let (p, r) = (pool.at(self.shown[n][i]), b.r * pool.r);
                circle(&mut soft, [p[0] + r * 0.2, p[1] + r * 0.3], r * 1.09);
                circle(&mut shadows, [p[0] + r * 0.13, p[1] + r * 0.2], r * 1.01);
                let k = rung(b.size, keys.len());
                let s = &struck[n][i];
                let named = f.show.show_lines && r >= ROOM;
                all.push(Vessel {
                    x: to_f32(p[0]),
                    y: to_f32(p[1]),
                    r: to_f32(r),
                    line: colour(match kinds[k] {
                        0 => f.look.inner,
                        1 => f.look.outer,
                        _ => mix(c.china[1], c.water[1], 0.3),
                    }),
                    thick: to_f32(if kinds[k] < 2 { (r * 0.09).clamp(1.2, 3.0) } else { 1.0 }),
                    lit: to_f32(s.lit),
                    tx: to_f32((s.tilt[0] * r).clamp(-0.3 * r, 0.3 * r)),
                    ty: to_f32((s.tilt[1] * r).clamp(-0.3 * r, 0.3 * r)),
                    name: if named { note_name(keys[k]).into() } else { slint::SharedString::default() },
                });
            }
        }
        sync(&self.vessels, all);
        g.set_shadows(shadows.into());
        g.set_soft(soft.into());
    }

    /// The pool at a place in the window, that place in it, and the bowl there.
    fn find(&self, p: P) -> Option<(usize, P, Option<usize>)> {
        self.pools.iter().enumerate().take(self.scenery.pools).find_map(|(n, pool)| {
            let at = pool.from(p);
            let near = |i: usize| (at[0] - self.shown[n][i][0]).hypot(at[1] - self.shown[n][i][1]);
            // Small ones are easier to take than they look.
            let reach = |i: usize| self.scenery.bowls[n][i].r.max(9.0 / pool.r);
            let there = (0..self.scenery.count[n]).filter(|i| near(*i) <= reach(*i));
            let bowl = there.min_by(|a, b| (near(*a) / reach(*a)).total_cmp(&(near(*b) / reach(*b))));
            (at[0].hypot(at[1]) <= 1.0).then_some((n, at, bowl))
        })
    }
}

fn far(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub fn press(m: &mut Model, x: f32, y: f32) {
    let from = [f64::from(x), f64::from(y)];
    let s = &mut m.scene.bowls;
    s.hold = s.find(from).map(|(pool, at, bowl)| match bowl {
        Some(bowl) => {
            let b = s.shown[pool][bowl];
            Hold::Bowl { pool, bowl, off: [b[0] - at[0], b[1] - at[1]], from, moved: false }
        }
        None => Hold::Water { pool, last: at, from, moved: false },
    });
}

pub fn move_to(m: &mut Model, x: f32, y: f32) {
    let p = [f64::from(x), f64::from(y)];
    let s = &mut m.scene.bowls;
    let touch = match &mut s.hold {
        None => {
            let zone = s.find(p).map_or(0, |f| if f.2.is_some() { 2 } else { 1 });
            m.with(|ui| ui.global::<Basin>().set_zone(zone));
            None
        }
        Some(Hold::Bowl { pool, bowl, off, from, moved }) => {
            *moved |= far(p, *from) > 4.0;
            let at = s.pools.get(*pool).map(|k| k.from(p));
            at.filter(|_| *moved).map(|at| Touch::Carry { pool: *pool, bowl: *bowl, to: [at[0] + off[0], at[1] + off[1]] })
        }
        Some(Hold::Water { pool, last, from, moved }) => {
            *moved |= far(p, *from) > 5.0;
            let at = s.pools.get(*pool).map(|k| k.from(p));
            at.filter(|_| *moved).map(|at| {
                let by = [at[0] - last[0], at[1] - last[1]];
                *last = at;
                Touch::Stir { pool: *pool, at, by }
            })
        }
    };
    if let Some(t) = touch {
        m.p.shared.touch_bowls(t);
    }
}

pub fn release(m: &mut Model) {
    let touch = match m.scene.bowls.hold.take() {
        Some(Hold::Bowl { moved: true, .. }) => Touch::LetGo,
        Some(Hold::Bowl { pool, bowl, .. }) => Touch::Tap { pool, bowl },
        Some(Hold::Water { pool, last, moved: false, .. }) => Touch::Splash { pool, at: last },
        _ => return,
    };
    m.p.shared.touch_bowls(touch);
}

pub fn pluck(m: &Model, x: f32, y: f32) {
    if let Some((pool, _, Some(bowl))) = m.scene.bowls.find([f64::from(x), f64::from(y)]) {
        m.p.shared.touch_bowls(Touch::Tap { pool, bowl });
    }
}

pub fn dice(m: &mut Model) {
    let seed = u32::try_from(m.rng.below(u32::MAX as usize)).unwrap_or(1);
    m.p.shared.set_water_seed(seed);
}

pub fn command(m: &mut Model, c: &str) -> bool {
    if c == "bowls-new" {
        m.edit(dice);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One struck by hand is seen, however long the water has been still and whether or not
    /// anybody looked while it moved.
    #[test]
    fn every_clink_is_seen() {
        let mut s = Scene { time: 500.0, ..Scene::default() };
        s.learn(0.0, 120.0);
        let tap = |t: f64| Clink { t, loud: 0.8, ..Clink::default() };
        s.scenery.clinks[0] = tap(0.0);
        s.learn(0.02, 120.0);
        assert!((s.known[0].1 - 499.99).abs() < 1e-9);
        // The next one does not bring the first back.
        s.time = 503.0;
        s.scenery.clinks[1] = tap(0.02);
        s.learn(0.04, 120.0);
        assert!((s.known[0].1 - 499.99).abs() < 1e-9 && (s.known[1].1 - 502.99).abs() < 1e-9);
        // One that is played a moment ahead waits for its time, also after a jump.
        s.scenery.leaps = 7;
        s.scenery.clinks[1] = tap(4.1);
        s.learn(4.0, 120.0);
        assert!((s.known[1].1 - 503.05).abs() < 1e-9);
    }

    #[test]
    fn pools_have_room() {
        for (whole, field) in [(false, [46.0, 92.0, 830.0, 740.0]), (true, [40.0, 58.0, 1240.0, 780.0])] {
            for count in 1..=POOLS {
                let all = pools(count, whole);
                assert_eq!(all.len(), count);
                for (i, a) in all.iter().enumerate() {
                    let r = a.r + EDGE;
                    let [x, y] = a.p;
                    assert!(x - r >= field[0] && x + r <= field[2] && y - r >= field[1] && y + r <= field[3], "{count} {whole} {a:?}");
                    for b in &all[..i] {
                        assert!(far(a.p, b.p) >= 2.0 * r + 3.0, "{count} pools, {whole}: {a:?} {b:?}");
                    }
                }
            }
        }
    }

    /// Ripples stay in the pool.
    #[test]
    fn ripples_end_at_the_rim() {
        let pool = Pool { p: [100.0, 100.0], r: 50.0 };
        let mut d = String::new();
        ripple(&mut d, &pool, [100.0, 100.0], 20.0);
        assert!(d.ends_with('Z') && !d.contains('A'));
        for (x, r) in [(140.0, 20.0), (149.0, 60.0), (100.5, 50.0), (150.0, 3.0)] {
            d.clear();
            ripple(&mut d, &pool, [x, 100.0], r);
            let n: Vec<f64> = d.split(['M', 'A', ' ']).filter_map(|s| s.parse().ok()).collect();
            let ends = [[n[0], n[1]], [n[n.len() - 2], n[n.len() - 1]]];
            assert!(ends.iter().all(|e| (far(*e, pool.p) - 50.0).abs() < 0.2 && (far(*e, [x, 100.0]) - r).abs() < 0.2), "{d}");
        }
        d.clear();
        ripple(&mut d, &pool, [140.0, 100.0], 95.0);
        assert!(d.is_empty());
    }

    #[test]
    fn water_is_blue_in_every_look() {
        for look in crate::product::LOOKS {
            let c = colours(&look.1);
            for w in c.water {
                let (h, s, _) = crate::paint::hsv(w);
                assert!((0.45..0.7).contains(&h) && s > 0.4, "{}: {h} {s}", look.0);
            }
            let v = |c: u32| crate::paint::hsv(c).2;
            assert!(v(c.water[2]) < v(c.water[1]) && v(c.water[1]) < v(c.water[0]) && v(c.china[0]) > 0.9, "{}", look.0);
        }
    }
}
