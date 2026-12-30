//! The snow: a winter's night with flakes that sink, hills that grow and a plough that
//! clears them away, and what the pointer does there. When flakes fall and what they
//! play is `harpulse_engine::snow`; that has places from 0 to 1, this has the window's
//! coordinates.

use std::f64::consts::{PI, TAU};
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;

use harpulse_engine::snow::{COLUMNS, DEEPEST, Flake, PARK, Scenery, Touch};
use harpulse_engine::tables::note_name;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::editor::ui::{Curve, Drift, Lorry, View, Winter};
use crate::editor::{AppWindow, Frame, Model, colour, sync, to_f32};
use crate::paint::mix;
use crate::rain::circle;
use crate::shared::Look;

type P = [f64; 2];

/// Where the picture is in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Field {
    left: f64,
    top: f64,
    wide: f64,
    /// The road, and the picture's lower edge.
    road: f64,
    bottom: f64,
}

const SMALL: Field = Field { left: 46.0, top: 96.0, wide: 784.0, road: 712.0, bottom: 736.0 };
/// With nothing else in the window.
const WHOLE: Field = Field { left: 46.0, top: 62.0, wide: 1188.0, road: 746.0, bottom: 776.0 };
/// Flakes come from a little above the picture.
const ABOVE: f64 = 16.0;

impl Field {
    fn x(&self, x: f64) -> f64 {
        self.left + self.wide * x
    }
    fn high(&self) -> f64 {
        self.road - self.top + ABOVE
    }
    /// Something `down` its way to the ground, where snow lies `deep` pixels.
    fn y(&self, down: f64, deep: f64) -> f64 {
        self.top - ABOVE + down * (self.high() - deep)
    }
    fn holds(&self, p: P) -> bool {
        (self.left..=self.left + self.wide).contains(&p[0]) && (self.top..=self.bottom).contains(&p[1])
    }
}

/// The plough's size in the picture; its blade is at its right end.
const LORRY: P = [150.0, 80.0];

/// A bit of snow whirled up.
struct Bit {
    p: P,
    v: P,
    r: f64,
    age: f64,
}

enum Hold {
    /// A flake that grows at the pointer until it is let go.
    Grow { at: P, from: P, size: f64 },
    /// Wind made by hand; where the pointer was last.
    Blow { x: f64 },
}

#[derive(Default)]
pub struct Scene {
    glows: Rc<VecModel<Curve>>,
    dots: Rc<VecModel<Curve>>,
    stars: Rc<VecModel<Curve>>,
    names: Rc<VecModel<Drift>>,
    puffs: Rc<VecModel<Curve>>,
    field: Option<(Field, Look)>,
    hold: Option<Hold>,
    scenery: Scenery,
    /// The ground as it is drawn: it follows, or it would leap.
    depth: Vec<f64>,
    bits: Vec<Bit>,
    /// The latest landing seen.
    seen: f64,
    /// Where the wind's own lines have got to.
    blown: f64,
    /// Snow before the blade, in pixels.
    heap: f64,
    /// Seconds.
    time: f64,
    /// Beats that went by while the snow's own time stood still.
    lull: f64,
    chance: u32,
}

/// Something random about number `n`, 0..1, always the same.
pub fn odd(n: u32) -> f64 {
    let x = n.wrapping_mul(0x9E37_79B9) ^ 0x5A5A_1234;
    let x = (x ^ x >> 15).wrapping_mul(0x2C1B_3C6D);
    let x = (x ^ x >> 12).wrapping_mul(0x297A_2D39);
    f64::from((x ^ x >> 15) >> 8) / f64::from(1u32 << 24)
}

/// How big a flake is drawn, from its middle to its tips.
fn radius(size: f64) -> f64 {
    2.4 + 10.6 * size
}

/// A crystal of six arms, those of big ones with branches.
fn crystal(d: &mut String, c: P, r: f64, turn: f64, kind: usize) {
    for arm in 0..6 {
        let a = turn + f64::from(arm) * PI / 3.0;
        let at = |far: f64, a: f64| [c[0] + far * a.cos(), c[1] + far * a.sin()];
        if arm < 3 {
            let (p, q) = (at(r, a), at(-r, a));
            let _ = write!(d, "M{:.1} {:.1}L{:.1} {:.1}", p[0], p[1], q[0], q[1]);
        }
        if r < 5.5 {
            continue;
        }
        let branches: &[(f64, f64)] = match kind {
            0 => &[(0.55, 0.36)],
            1 => &[(0.38, 0.24), (0.68, 0.28)],
            _ => &[(0.62, 0.42)],
        };
        for (from, long) in branches {
            let s = at(r * from, a);
            for side in [-1.0, 1.0] {
                let b = a + side * PI / 3.4;
                let _ = write!(
                    d,
                    "M{:.1} {:.1}L{:.1} {:.1}",
                    s[0],
                    s[1],
                    s[0] + r * long * b.cos(),
                    s[1] + r * long * b.sin()
                );
            }
        }
    }
}

/// Hills against the sky: how far above the road they are at `x`, in parts of the sky.
fn hill(x: f64, far: bool) -> f64 {
    if far {
        0.23 + 0.05 * (x * 5.1 + 0.6).sin() + 0.028 * (x * 11.7 + 2.0).sin() + 0.01 * (x * 29.0).sin()
    } else {
        0.12 + 0.035 * (x * 4.3 + 3.9).sin() + 0.016 * (x * 9.1 + 1.0).sin()
    }
}

fn hills(f: &Field, far: bool) -> String {
    let mut d = format!("M{:.1} {:.1}", f.left, f.bottom);
    for k in 0..=60 {
        let x = f64::from(k) / 60.0;
        let _ = write!(d, "L{:.1} {:.1}", f.x(x), f.road - hill(x, far) * f.high());
    }
    let _ = write!(d, "L{:.1} {:.1}Z", f.x(1.0), f.bottom);
    d
}

/// Firs on the nearer hills, and the snow on them.
fn firs(f: &Field) -> [String; 2] {
    let (mut trees, mut caps) = (String::new(), String::new());
    let count = if f.wide > 1000.0 { 26 } else { 17 };
    for n in 0..count {
        let x = (f64::from(n) + 0.2 + 0.6 * odd(n * 3 + 1)) / f64::from(count);
        if odd(n * 3 + 2) < 0.28 {
            continue;
        }
        let high = 34.0 + 44.0 * odd(n * 3 + 3);
        let foot = f.road - hill(x, false) * f.high() + 5.0;
        let c = f.x(x);
        for (level, wide) in [(0.0, 0.25), (0.28, 0.2), (0.55, 0.14)] {
            let (y, top, w) = (foot - high * level, foot - high * (level + 0.45), high * wide);
            let _ = write!(
                trees,
                "M{c:.1} {top:.1}L{:.1} {y:.1}Q{c:.1} {:.1} {:.1} {y:.1}Z",
                c + w,
                y - high * 0.05,
                c - w
            );
            // On the side of the moon.
            let _ = write!(
                caps,
                "M{c:.1} {top:.1}L{:.1} {:.1}Q{:.1} {:.1} {:.1} {:.1}Z",
                c + w * 0.62,
                y - (y - top) * 0.38,
                c + w * 0.2,
                y - (y - top) * 0.42,
                c - w * 0.1,
                y - (y - top) * 0.62
            );
        }
    }
    [trees, caps]
}

fn stars(f: &Field) -> String {
    let mut d = String::new();
    for n in 0..46 {
        let p = [f.x(odd(n * 2 + 500)), f.top + (f.road - f.top) * 0.55 * odd(n * 2 + 501).powf(1.4)];
        circle(&mut d, p, 0.5 + 0.6 * odd(n + 900));
    }
    d
}

/// Night, light, white, and the sky down at the hills.
fn colours(look: &Look) -> [u32; 4] {
    let (night, light) = if look.dark() { (look.back, look.main) } else { (look.main, look.back) };
    [night, light, mix(light, 0xFF_FFFF, 0.65), mix(mix(night, light, 0.3), look.outer, 0.22)]
}

impl Scene {
    pub fn attach(&self, ui: &AppWindow) {
        let g = ui.global::<Winter>();
        g.set_glows(ModelRc::from(Rc::clone(&self.glows)));
        g.set_dots(ModelRc::from(Rc::clone(&self.dots)));
        g.set_crystals(ModelRc::from(Rc::clone(&self.stars)));
        g.set_names(ModelRc::from(Rc::clone(&self.names)));
        g.set_puffs(ModelRc::from(Rc::clone(&self.puffs)));
    }

    /// What only changes with the picture's size and colours.
    fn backdrop(&mut self, g: &Winter, field: Field, look: Look) {
        if self.field == Some((field, look)) {
            return;
        }
        self.field = Some((field, look));
        let [night, light, white, low] = colours(&look);
        g.set_left(to_f32(field.left));
        g.set_top(to_f32(field.top));
        g.set_wide(to_f32(field.wide));
        g.set_high(to_f32(field.bottom - field.top));
        g.set_road(to_f32(field.road));
        g.set_sky_top(colour(mix(night, 0, 0.25)));
        g.set_sky_low(colour(low));
        g.set_night(colour(mix(night, 0, 0.2)));
        g.set_white(colour(white));
        g.set_shade(colour(mix(white, low, 0.26)));
        g.set_light(colour(light));
        g.set_far(hills(&field, true).into());
        g.set_far_colour(colour(mix(low, white, 0.16)));
        g.set_near(hills(&field, false).into());
        g.set_near_colour(colour(mix(low, white, 0.36)));
        let [trees, caps] = firs(&field);
        g.set_trees(trees.into());
        g.set_tree_colour(colour(mix(night, low, 0.35)));
        g.set_caps(caps.into());
        g.set_stars(stars(&field).into());
    }

    fn field(&self) -> Field {
        self.field.map_or(SMALL, |f| f.0)
    }

    /// How deep the snow at `x` is drawn, in pixels.
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn deep(&self, x: f64) -> f64 {
        let at = (x * COLUMNS as f64 - 0.5).clamp(0.0, COLUMNS as f64 - 1.0);
        let i = (at as usize).min(COLUMNS - 2);
        let (a, b) = (self.depth[i], self.depth[i + 1]);
        (a + (b - a) * (at - i as f64)) * self.field().high()
    }

    fn whirl(&mut self, p: P, v: P, r: f64) {
        if self.bits.len() < 220 {
            self.bits.push(Bit { p, v, r, age: 0.0 });
        }
    }
    fn odd(&mut self) -> f64 {
        self.chance = self.chance.wrapping_add(1);
        odd(self.chance)
    }

    pub fn draw(&mut self, ui: &AppWindow, f: &Frame) {
        let g = ui.global::<Winter>();
        let shared = &f.p.shared;
        let look = f.look;
        self.backdrop(&g, if ui.global::<View>().get_focus_mode() { WHOLE } else { SMALL }, look);
        let field = self.field();
        self.time = (self.time + f.dt) % 10_000.0;
        if let Ok(s) = shared.scenery.try_lock() {
            self.scenery.clone_from(&s);
        }
        let now = f.phase;
        let (tempo, late) = (shared.tempo().max(1.0), (now - self.scenery.time).clamp(-0.5, 0.5));
        let beats = if shared.rate() == 0.0 { 0.0 } else { f.dt * tempo / 60.0 };

        self.lull = if shared.rate() == 0.0 { self.lull + f.dt * tempo / 60.0 } else { 0.0 };

        self.settle(f.dt);
        self.ground(&g, field);
        let blade = self.lorry(&g, field, now, f.dt);
        self.flakes(&g, f, field, now, late);
        self.landings(&g, f, field, now, tempo);
        self.bits(f.dt, field);
        let mut d = String::new();
        for b in &self.bits {
            circle(&mut d, b.p, b.r * (1.0 - b.age * 0.7));
        }
        g.set_bits(d.into());
        self.wind(&g, field, beats, f.show.show_orbits);
        g.set_blade(to_f32(blade));
    }

    fn settle(&mut self, dt: f64) {
        let by = 1.0 - (-dt * 13.0).exp();
        self.depth.resize(COLUMNS, 0.0);
        for (d, to) in self.depth.iter_mut().zip(&self.scenery.depth) {
            *d += (f64::from(*to) - *d) * by;
        }
    }

    fn ground(&self, g: &Winter, field: Field) {
        #[allow(clippy::cast_precision_loss)]
        let at = |i: usize| {
            // Two columns either side: snow has no corners.
            let near = [i.saturating_sub(1), i, (i + 1).min(COLUMNS - 1)];
            let d = near.iter().map(|k| self.depth[*k]).sum::<f64>() / 3.0;
            let deep = d * field.high();
            // What is hardly there is behind the road.
            [field.x((i as f64 + 0.5) / COLUMNS as f64), field.road + 7.0 * (1.0 - deep / 6.0).max(0.0) - deep]
        };
        let mut line = format!("M{:.1} {:.1}", field.left - 4.0, at(0)[1]);
        let mut was = [field.left - 4.0, at(0)[1]];
        for i in 0..COLUMNS {
            let p = at(i);
            let _ = write!(
                line,
                "Q{:.1} {:.1} {:.1} {:.1}",
                was[0],
                was[1],
                f64::midpoint(was[0], p[0]),
                f64::midpoint(was[1], p[1])
            );
            was = p;
        }
        let _ = write!(line, "L{:.1} {:.1}", field.x(1.0) + 4.0, was[1]);
        let snow = format!("{line}L{:.1} {:.1}L{:.1} {:.1}Z", field.x(1.0) + 4.0, field.road + 12.0, field.left - 4.0, field.road + 12.0);
        g.set_snow(snow.into());
        g.set_crest(line.into());
    }

    /// The plough; returns where its blade is.
    fn lorry(&mut self, g: &Winter, field: Field, now: f64, dt: f64) -> f64 {
        let run = self.scenery.run.filter(|r| now >= r.start && !r.over(now));
        let at = match run {
            None => PARK,
            // Round the block, and back to where it stands.
            Some(r) => match r.back(now) {
                Some(p) => -0.04 + (PARK + 0.04) * (1.0 - (1.0 - p).powi(2)),
                None => r.blade(now),
            },
        };
        let x = field.x(at);
        let across = run.is_some_and(|r| r.back(now).is_none()) && at < 1.02;
        // What it pushes.
        let ahead = if across {
            (1..=5).map(|k| self.deep((at + f64::from(k) * 0.012).min(1.0))).sum::<f64>() / 5.0
        } else {
            0.0
        };
        self.heap += (if across { (ahead * 0.7 + 7.0).min(70.0) } else { 0.0 } - self.heap) * (1.0 - (-dt * 9.0).exp());
        let mut d = String::new();
        if across && self.heap > 2.0 {
            let (h, y) = (self.heap, field.road + 2.0);
            let _ = write!(
                d,
                "M{:.1} {y:.1}Q{:.1} {:.1} {:.1} {:.1}Q{:.1} {:.1} {:.1} {y:.1}Z",
                x - 4.0,
                x - 6.0,
                y - h * 0.8,
                x + h * 0.35,
                y - h,
                x + h * 0.95,
                y - h * 0.75,
                x + h * 1.5
            );
            let many = (ahead / field.high() / DEEPEST * 160.0 + 14.0) * dt;
            let mut left = many;
            while left > 0.0 {
                if left >= 1.0 || self.odd() < left {
                    let (a, b, c) = (self.odd(), self.odd(), self.odd());
                    let p = [x + h * 0.4 * a, y - h * (0.6 + 0.4 * b)];
                    let v = [80.0 + 260.0 * b, -(70.0 + 220.0 * c)];
                    self.whirl(p, v, 1.0 + 2.4 * a * a);
                }
                left -= 1.0;
            }
        }
        g.set_heap(d.into());
        let shakes = if run.is_some() { (self.time * 41.0).sin() * 0.7 } else { 0.0 };
        g.set_lorry(Lorry {
            x: to_f32(x - LORRY[0]),
            y: to_f32(field.road + 7.0 - LORRY[1] + shakes),
            turn: to_f32((x / 13.0).to_degrees() % 360.0),
            works: run.is_some(),
            flash: to_f32(if run.is_some() { (self.time * TAU * 1.6).sin().max(0.0) } else { 0.0 }),
        });
        x
    }

    fn flakes(&mut self, g: &Winter, f: &Frame, field: Field, now: f64, late: f64) {
        let shared = &f.p.shared;
        let look = f.look;
        let [_, _, white, _] = colours(&look);
        let keys = keys(f);
        let kinds = crate::scene::line_kinds(f.settings, shared.lowest.load(Relaxed), &keys);
        // By the colour of the note: root, fifth, the rest.
        let tints = [mix(look.inner, white, 0.42), mix(look.outer, white, 0.42), white];
        let (mut glows, mut dots) = ([const { String::new() }; 3], [const { String::new() }; 3]);
        let mut stars = [const { String::new() }; 6];
        let mut put = |p: P, size: f64, turn: f64, kind: usize| {
            let r = radius(size);
            let tint = usize::from(kinds[rung(size, keys.len())]);
            if r < 4.4 {
                circle(&mut dots[tint], p, r * 0.8);
            } else {
                circle(&mut glows[tint], p, r * 1.25);
                crystal(&mut stars[tint * 2 + usize::from(r > 8.0)], p, r, turn, kind);
            }
        };
        for k in &self.scenery.flakes {
            if now < k.born || now > k.land + 0.02 {
                continue;
            }
            let x = k.across(now, self.scenery.drift * late);
            let p = [field.x(x), field.y(k.down(now), self.deep(x))];
            put(p, k.size, spin(k, now), kind(k));
        }
        let mut held = String::new();
        if let Some(Hold::Grow { at, size, .. }) = &mut self.hold {
            *size = (*size + f.dt / 1.6).min(1.0);
            put(*at, *size, self.time * 0.8, 1);
            held = note_name(keys[rung(*size, keys.len())]);
            g.set_held_x(to_f32(at[0]));
            g.set_held_y(to_f32(at[1] - radius(*size)));
        }
        g.set_held(held.into());
        let curve = |d: String, c: u32, alpha: f32, width: f32| Curve { path: d.into(), colour: colour(c).with_alpha(alpha), width };
        sync(&self.glows, glows.into_iter().zip(tints).map(|(d, c)| curve(d, c, 0.13, 0.0)).collect());
        sync(&self.dots, dots.into_iter().zip(tints).map(|(d, c)| curve(d, c, 0.95, 0.0)).collect());
        let lines = stars.into_iter().enumerate();
        sync(&self.stars, lines.map(|(i, d)| curve(d, tints[i / 2], 0.95, if i % 2 == 0 { 1.3 } else { 1.8 })).collect());
    }

    /// Puffs and names where something has just landed.
    fn landings(&mut self, g: &Winter, f: &Frame, field: Field, now: f64, tempo: f64) {
        const SEEN: f64 = 1.1;
        let keys = keys(f);
        let kinds = crate::scene::line_kinds(f.settings, f.p.shared.lowest.load(Relaxed), &keys);
        let [_, _, white, _] = colours(&f.look);
        let landed = self.scenery.landed;
        let (mut names, mut rings) = (Vec::new(), [const { String::new() }; 4]);
        let mut latest = self.seen;
        for l in landed {
            let age = (now + self.lull - l.t) * 60.0 / tempo;
            if !(0.0..SEEN).contains(&age) || l.t <= 0.0 && l.size == 0.0 {
                continue;
            }
            let p = [field.x(l.x), field.road - l.depth * field.high()];
            if l.t > self.seen {
                latest = latest.max(l.t);
                if f.show.show_notes && !l.plough {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    for _ in 0..3 + (l.size * 7.0) as usize {
                        let (a, b, c) = (self.odd(), self.odd(), self.odd());
                        let hard = 0.5 + l.loud;
                        self.whirl(p, [(a - 0.5) * 110.0 * hard, -(25.0 + 90.0 * b) * hard], 0.7 + 1.3 * c);
                    }
                }
            }
            if l.loud <= 0.0 {
                continue;
            }
            let i = rung(l.size, keys.len());
            if f.show.show_notes && !l.plough && age < 0.5 {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let step = ((age * 8.0) as usize).min(3);
                let r = 5.0 + (12.0 + 34.0 * l.loud) * age * 2.0;
                let _ = write!(
                    rings[step],
                    "M{:.1} {:.1}a{r:.1} {:.1} 0 0 1 {:.1} 0",
                    p[0] - r,
                    p[1],
                    r * 0.42,
                    2.0 * r
                );
            }
            if f.show.show_lines {
                let up = if l.plough { 74.0 } else { 15.0 };
                names.push(Drift {
                    x: to_f32(p[0]),
                    y: to_f32(p[1] - up - 30.0 * age),
                    text: note_name(keys[i]).into(),
                    colour: colour(match kinds[i] {
                        0 => mix(f.look.inner, white, 0.35),
                        1 => mix(f.look.outer, white, 0.35),
                        _ => white,
                    })
                    .with_alpha(to_f32((1.0 - age / SEEN).powf(0.7))),
                    bold: l.plough || kinds[i] == 0,
                });
            }
        }
        // Back in the song: what is there has been before.
        self.seen = if latest > now + 1.0 { now } else { latest };
        sync(&self.names, names);
        let rings = rings.into_iter().zip([0.75, 0.5, 0.28, 0.12]);
        sync(
            &self.puffs,
            rings.map(|(d, a)| Curve { path: d.into(), colour: colour(white).with_alpha(a), width: 1.6 }).collect(),
        );
        g.set_still(self.scenery.flakes.is_empty() && self.hold.is_none());
    }

    fn bits(&mut self, dt: f64, field: Field) {
        let blow = self.scenery.drift * field.wide * 1.5;
        for b in &mut self.bits {
            b.age += dt * 1.3;
            b.v[0] += (blow - b.v[0]) * dt * 2.0;
            b.v[1] += 420.0 * dt;
            b.p = [b.p[0] + b.v[0] * dt, b.p[1] + b.v[1] * dt];
        }
        self.bits.retain(|b| b.age < 1.0 && b.p[1] < field.road + 4.0);
    }

    /// The wind's own lines, the plainer the harder it blows.
    fn wind(&mut self, g: &Winter, field: Field, beats: f64, shown: bool) {
        self.blown = (self.blown + self.scenery.drift * beats * 2.2) % 1000.0;
        let hard = (self.scenery.drift.abs() / 0.12).min(2.0);
        let mut d = String::new();
        if shown && hard > 0.05 {
            for n in 0..8 {
                let long = (70.0 + 120.0 * odd(n + 40)) * (0.4 + hard * 0.5);
                let x = field.x((odd(n + 60) + self.blown * (0.8 + 0.5 * odd(n + 80))).rem_euclid(1.4) - 0.2);
                let y = field.top + 40.0 + (field.road - field.top) * 0.72 * (f64::from(n) + odd(n + 20)) / 8.0;
                let bend = 7.0 * (self.time * 0.7 + f64::from(n)).sin();
                let _ = write!(
                    d,
                    "M{:.1} {:.1}C{:.1} {:.1} {:.1} {:.1} {:.1} {:.1}",
                    x - long / 2.0,
                    y,
                    x - long / 6.0,
                    y - bend,
                    x + long / 6.0,
                    y + bend,
                    x + long / 2.0,
                    y
                );
            }
        }
        g.set_wind(d.into());
        g.set_wind_strength(to_f32((hard * 0.24).min(0.42)));
    }

    /// 0 outside, 1 the sky, 2 the plough where it stands.
    fn zone(&self, p: P) -> i32 {
        let f = self.field();
        let parked = self.scenery.run.is_none_or(|r| r.over(self.scenery.time));
        if !f.holds(p) {
            0
        } else if parked && p[0] < f.x(PARK) + 14.0 && p[1] > f.road - LORRY[1] {
            2
        } else {
            i32::from(p[1] < f.road)
        }
    }
}

/// Which of the notes something of that size plays, as the engine has it.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn rung(size: f64, count: usize) -> usize {
    (((1.0 - size).max(0.0) * count.saturating_sub(1) as f64).round() as usize).min(count.saturating_sub(1))
}

pub fn keys(f: &Frame) -> Vec<u8> {
    let shared = &f.p.shared;
    let count = usize::from(shared.rungs.load(Relaxed)).clamp(1, shared.pitch.len());
    shared.pitch[..count].iter().map(|k| k.load(Relaxed)).collect()
}

fn spin(k: &Flake, now: f64) -> f64 {
    let way = if k.haste > 0.5 { 1.0 } else { -1.0 };
    k.land * 7.0 + way * (now - k.born) * (0.35 + 0.5 * k.haste)
}
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn kind(k: &Flake) -> usize {
    (k.haste * 97.0) as usize % 3
}

pub fn press(m: &mut Model, x: f32, y: f32) {
    let p = [f64::from(x), f64::from(y)];
    m.scene.snow.hold = match m.scene.snow.zone(p) {
        1 => Some(Hold::Grow { at: p, from: p, size: 0.04 }),
        2 => {
            m.p.shared.touch_snow(Touch::Plough);
            None
        }
        _ => None,
    };
}

pub fn move_to(m: &mut Model, x: f32, y: f32) {
    let p = [f64::from(x), f64::from(y)];
    let wide = m.scene.snow.field().wide;
    match &mut m.scene.snow.hold {
        None => {
            let zone = m.scene.snow.zone(p);
            m.with(|ui| ui.global::<Winter>().set_zone(zone));
        }
        Some(Hold::Grow { from, .. }) => {
            if (p[0] - from[0]).hypot(p[1] - from[1]) > 9.0 {
                m.scene.snow.hold = Some(Hold::Blow { x: p[0] });
            }
        }
        Some(Hold::Blow { x }) => {
            let by = (p[0] - *x) / wide;
            *x = p[0];
            m.p.shared.touch_snow(Touch::Blow(by * 0.9));
        }
    }
}

pub fn release(m: &mut Model) {
    if let Some(Hold::Grow { at, size, .. }) = m.scene.snow.hold.take() {
        let s = &m.scene.snow;
        let f = s.field();
        let x = (at[0] - f.left) / f.wide;
        let y = (at[1] - f.y(0.0, 0.0)) / (f.high() - s.deep(x));
        m.p.shared.touch_snow(Touch::Flake { x, y, size });
    }
}

pub fn dice(m: &mut Model) {
    let seed = u32::try_from(m.rng.below(u32::MAX as usize)).unwrap_or(1);
    m.p.shared.set_snow_seed(seed);
}

pub fn command(m: &mut Model, c: &str) -> bool {
    match c {
        "snow-new" => m.edit(dice),
        "snow-plough" => m.p.shared.touch_snow(Touch::Plough),
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_has_its_place() {
        for f in [SMALL, WHOLE] {
            assert!(f.y(0.0, 0.0) < f.top && (f.y(1.0, 0.0) - f.road).abs() < 1e-9);
            // The deepest snow leaves most of the sky, and covers no hills.
            assert!(DEEPEST * f.high() < 0.3 * (f.road - f.top));
            for k in 0..=50 {
                let x = f64::from(k) / 50.0;
                // Both show above the road; the far ones may hide behind the near.
                assert!(hill(x, false) > 0.05 && hill(x, true) > 0.05);
            }
            let s = Scene { field: Some((f, Look::default())), ..Scene::default() };
            let at = |x: f64, y: f64| s.zone([x, y]);
            assert_eq!((at(f.left + 300.0, f.top + 50.0), at(f.left + 20.0, f.road - 20.0)), (1, 2));
            assert_eq!((at(f.left - 9.0, 300.0), at(f.left + 300.0, f.bottom + 9.0)), (0, 0));
        }
        assert_eq!((rung(0.0, 24), rung(1.0, 24), rung(0.5, 1)), (23, 0, 0));
    }

    /// The name at a flake is the note it plays.
    #[test]
    fn notes_are_those_of_the_engine() {
        let l = harpulse_engine::rain::Ladder::new(&std::array::from_fn(|i| 30 + (i as u8 % 40)));
        for k in 0..=100 {
            let size = f64::from(k) / 100.0;
            assert_eq!(l.at(1.0 - size), l.keys()[rung(size, l.keys().len())]);
        }
    }

    #[test]
    fn snow_is_bright_in_every_look() {
        for look in crate::product::LOOKS {
            let [night, light, white, low] = colours(&look.1);
            let v = |c: u32| crate::paint::hsv(c).2;
            assert!(v(night) < v(low) && v(low) < v(white) && v(light) <= v(white), "{}", look.0);
        }
    }
}
