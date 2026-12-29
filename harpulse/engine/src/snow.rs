//! Snow: flakes sink to the ground and play when they get there.
//!
//! When a flake lands comes first, and the way down is worked out from that: it
//! can sway as it likes and still touch the ground on its note. Time is in quarter
//! notes. Places are from 0 to 1, across from the left and down from the top of the
//! sky to the bare ground; the depth of snow is in parts of that height.
//!
//! A beat has [`CELLS`] places for a flake. Whether one falls there, and everything
//! about it, comes from a hash of its number, so more snow adds flakes to those there
//! were, and the same place in the song always plays the same. The ground changes only
//! when something happens on it (a flake lands, the plough passes), never because a
//! block ends. After a jump the snow since the last plough is let fall again; without
//! one [`MEMORY`] is enough, since snow settles.
//!
//! Nothing here allocates once a [`Snow`] exists.

use crate::rain::{mix, unit};

/// Places for a flake in a beat.
const CELLS: f64 = 16.0;
/// The most flakes a beat, before gusts.
pub const MOST: f64 = 8.0;
/// Beats from the sky to the ground, at 100 %.
const FALL: f64 = 4.0;
/// The slowest there is, and how much longer than others the slowest flakes take.
const SLOWEST: f64 = 0.5;
const LAGGARD: f64 = 1.6;
/// Enough for the most snow at the slowest fall in the strongest gusts, and for a
/// hundred by hand.
pub const MAX_FLAKES: usize = 400;
/// Across the field in a beat, at full wind.
const WIND: f64 = 0.12;
/// Beats a gust made by hand lasts, about.
const PUFF: f64 = 0.8;

/// The ground, in columns.
pub const COLUMNS: usize = 128;
/// No snow gets deeper.
pub const DEEPEST: f64 = 0.26;
/// The steepest slope that holds, from one column to the next.
const STEEP: f64 = 0.0055;
/// Beats in which snow settles to a third of its depth.
const SETTLE: f64 = 24.0;
/// Snow older than this has settled away.
const MEMORY: f64 = 6.0 * SETTLE;
/// It settles a little every so many beats.
const SETTLES: f64 = 0.25;

/// Where the plough is parked: its blade is there, and to the left lies no snow.
pub const PARK: f64 = 0.06;
/// Parts of the ground that remember what fell there last.
pub const PATCHES: usize = 16;
/// Less snow than this makes the plough no sound.
const DUSTING: f64 = 0.004;
/// How far the plough goes on after the field, in parts of the way across it, and the
/// beats in which it comes back.
const OUT: f64 = 0.3;
const BACK: f64 = 2.0;
/// When it comes by chance: every so many beats, that often.
const TURN: f64 = 16.0;
const TURNS: f64 = 0.35;

/// Rounding allowance, at both ends of a block alike.
const EPS: f64 = 1e-6;
const LANDED: usize = 64;
/// Marks of what has been decided, by number; more than are ever open at once.
const MARKS: i64 = 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Plough {
    Never,
    #[default]
    Chance,
    /// Every so many beats.
    Every(u16),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    pub seed: u32,
    /// Flakes a beat.
    pub rate: f64,
    /// 0 is mostly small ones, 1 mostly big ones.
    pub size: f64,
    /// 1 takes four beats from sky to ground.
    pub fall: f64,
    /// How much some flakes are faster than others, 0..1.
    pub spread: f64,
    pub flutter: f64,
    /// To the right, or to the left below zero.
    pub wind: f64,
    /// 0 is an even wind and an even snowfall.
    pub gusts: f64,
    /// How far notes move to the grid, 0..1.
    pub quantize: f64,
    /// In beats. None is a sixteenth, or a thirty-second in heavy snow.
    pub grid: Option<f64>,
    /// The same flakes again after so many beats, an even number.
    pub repeat: Option<u16>,
    /// Other snow at every start.
    pub fresh: bool,
    /// How much deep snow takes from a note, 0..1.
    pub muffle: f64,
    pub plough: Plough,
    /// Beats the plough takes across the field.
    pub time: f64,
    /// Whether it plays what lies there.
    pub plays: bool,
}

impl Default for Weather {
    fn default() -> Self {
        Self {
            seed: 0,
            rate: 2.0,
            size: 0.35,
            fall: 1.0,
            spread: 0.6,
            flutter: 0.5,
            wind: 0.25,
            gusts: 0.4,
            quantize: 1.0,
            grid: None,
            repeat: None,
            fresh: false,
            muffle: 0.6,
            plough: Plough::Chance,
            time: 4.0,
            plays: true,
        }
    }
}

/// Something to play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub t: f64,
    /// 0 is the smallest flake and the highest note, 1 the biggest and the lowest.
    pub size: f64,
    pub loud: f64,
    /// Random, 0..1, the same whenever this comes round.
    pub dice: [f64; 2],
    pub by_hand: bool,
    pub plough: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flake {
    id: i64,
    pub born: f64,
    pub land: f64,
    /// Where the wind has carried it by [`Snow::time`], see [`Flake::across`].
    x: f64,
    /// Where it starts.
    top: f64,
    pub size: f64,
    /// How fast it is among its kind, 0..1.
    pub haste: f64,
    /// How far it sways, how often in a beat, and where in that it starts.
    sway: [f64; 3],
    dice: [f64; 2],
    by_hand: bool,
}

impl Flake {
    /// Across the field at `t`, when the wind has taken it `drift` further than it was.
    #[must_use]
    pub fn across(&self, t: f64, drift: f64) -> f64 {
        let [far, often, from] = self.sway;
        let x = self.x + drift + far * (std::f64::consts::TAU * (often * (t - self.born) + from)).sin();
        // Out on one side, in on the other, both out of sight.
        (x + 0.02).rem_euclid(1.04) - 0.02
    }
    /// How far down it is, 1 on the ground.
    #[must_use]
    pub fn down(&self, t: f64) -> f64 {
        let p = ((t - self.born) / (self.land - self.born).max(1e-9)).clamp(0.0, 1.0);
        // It hovers and sinks; at the end it is where it has to be.
        let turn = 3.0 * std::f64::consts::TAU;
        self.top + (1.0 - self.top) * (p - (self.sway[0] * 12.0).min(0.6) * (turn * p).sin() / turn)
    }
}

/// A run of the plough.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub start: f64,
    /// Beats across the field.
    pub time: f64,
    /// The patch it comes to next.
    next: usize,
    /// Columns it has cleared.
    swept: usize,
    by_hand: bool,
}

impl Run {
    /// Where its blade is.
    #[must_use]
    pub fn blade(&self, t: f64) -> f64 {
        PARK + (1.0 - PARK) * (t - self.start) / self.time
    }
    /// Back from its round.
    #[must_use]
    pub fn over(&self, t: f64) -> bool {
        t >= self.start + self.time * (1.0 + OUT) + BACK
    }
    /// How far it is on its way back to where it parks, once it is out of the field.
    #[must_use]
    pub fn back(&self, t: f64) -> Option<f64> {
        let p = (t - self.start - self.time * (1.0 + OUT)) / BACK;
        (p >= 0.0).then_some(p.min(1.0))
    }
    fn strike(&self) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let n = self.next as f64;
        if self.next < PATCHES { self.start + self.time * n / PATCHES as f64 } else { f64::INFINITY }
    }
}

/// What reached the ground, for the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Landed {
    pub t: f64,
    pub x: f64,
    /// Of the snow there.
    pub depth: f64,
    pub size: f64,
    /// 0 when it made no sound.
    pub loud: f64,
    pub plough: bool,
}

/// What the picture needs of one moment.
#[derive(Clone, Debug)]
pub struct Scenery {
    pub time: f64,
    pub flakes: Vec<Flake>,
    pub depth: [f32; COLUMNS],
    /// The latest anywhere in here.
    pub landed: [Landed; LANDED],
    pub run: Option<Run>,
    /// How hard it blows, 0..2 and more, and across the field in a beat.
    pub air: f64,
    pub drift: f64,
}

impl Default for Scenery {
    fn default() -> Self {
        Self {
            time: 0.0,
            flakes: Vec::with_capacity(MAX_FLAKES),
            depth: [0.0; COLUMNS],
            landed: [Landed::default(); LANDED],
            run: None,
            air: 1.0,
            drift: 0.0,
        }
    }
}

/// Something done to the picture by hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch {
    /// A flake let go there, of that size.
    Flake { x: f64, y: f64, size: f64 },
    /// A gust, across the field in a beat.
    Blow(f64),
    /// The plough sent out.
    Plough,
}

/// From 0 to 1 without a corner, and what lies under that up to `x`.
fn ease(x: f64) -> f64 {
    x * x * (3.0 - 2.0 * x)
}
fn under(x: f64) -> f64 {
    x * x * x * (1.0 - x / 2.0)
}

/// The middle of a column.
#[allow(clippy::cast_precision_loss)]
fn place(column: usize) -> f64 {
    (column as f64 + 0.5) / COLUMNS as f64
}
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn column(x: f64) -> usize {
    ((x.clamp(0.0, 1.0) * COLUMNS as f64) as usize).min(COLUMNS - 1)
}
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn patch(x: f64) -> usize {
    (((x - PARK) / (1.0 - PARK)).clamp(0.0, 1.0) * PATCHES as f64) as usize
}

impl Weather {
    fn grid(&self) -> f64 {
        self.grid.unwrap_or(if self.rate > 4.0 { 0.125 } else { 0.25 }).max(1e-3)
    }
    fn quantized(&self, t: f64) -> f64 {
        let grid = self.grid();
        t + ((t / grid).round() * grid - t) * self.quantize.clamp(0.0, 1.0)
    }
    /// Beats a flake takes down the whole sky.
    fn sinks(&self, haste: f64) -> f64 {
        FALL / self.fall.clamp(SLOWEST, 8.0) * (LAGGARD - 2.0 * (LAGGARD - 1.0) * haste)
    }
    /// When the plough comes: every so many beats, and how often then.
    fn turns(&self) -> Option<(f64, f64)> {
        match self.plough {
            Plough::Never => None,
            Plough::Chance => Some((TURN, TURNS)),
            Plough::Every(n) => Some((f64::from(n.max(4)), 1.0)),
        }
    }
}

pub struct Snow {
    weather: Weather,
    salt: u64,
    /// Where the last block ended.
    time: f64,
    flakes: Vec<Flake>,
    /// Numbers before this one are done with.
    first: i64,
    decided: [u64; (MARKS / 64) as usize],
    /// Whether what is in the air has been worked out since the last jump.
    begun: bool,
    /// The seed that `salt` is made of.
    seed: u32,
    /// A gust made by hand, across the field in a beat.
    puff: f64,
    by_hand: i64,

    depth: [f64; COLUMNS],
    /// When the snow last settled.
    settled: f64,
    /// How much of the snow stays where, for the present hills.
    hills: [f64; COLUMNS],
    /// The size of what fell last on each patch.
    last: [Option<f64>; PATCHES],
    run: Option<Run>,
    landed: [Landed; LANDED],
    lands: usize,
}

impl Default for Snow {
    fn default() -> Self {
        Self {
            weather: Weather::default(),
            salt: 0,
            time: 0.0,
            flakes: Vec::with_capacity(MAX_FLAKES),
            first: 0,
            decided: [0; (MARKS / 64) as usize],
            begun: false,
            seed: 0,
            puff: 0.0,
            by_hand: 0,
            depth: [0.0; COLUMNS],
            settled: 0.0,
            hills: [1.0; COLUMNS],
            last: [None; PATCHES],
            run: None,
            landed: [Landed::default(); LANDED],
            lands: 0,
        }
    }
}

impl Snow {
    #[must_use]
    pub fn time(&self) -> f64 {
        self.time
    }
    /// Nothing moves any more.
    #[must_use]
    pub fn still(&self) -> bool {
        self.flakes.is_empty() && self.run.is_none()
    }

    /// Allocates only if `s` has no room for [`MAX_FLAKES`].
    pub fn show(&self, s: &mut Scenery) {
        s.time = self.time;
        s.flakes.clear();
        s.flakes.extend_from_slice(&self.flakes);
        let settled = (-(self.time - self.settled).max(0.0) / SETTLE).exp();
        #[allow(clippy::cast_possible_truncation)]
        for (to, h) in s.depth.iter_mut().zip(&self.depth) {
            *to = (h * settled) as f32;
        }
        s.landed = self.landed;
        s.run = self.run;
        s.air = self.air(self.time) + self.puff.abs() / WIND;
        s.drift = WIND * self.weather.wind * self.air(self.time) + self.puff;
    }

    /// Goes on under another weather: what is in the air stays, and what comes is the other's.
    pub fn carry(&mut self, w: &Weather, salt: u64) {
        self.seed = w.seed;
        self.salt = mix(u64::from(w.seed) ^ if w.fresh { salt } else { 0 });
    }

    /// Takes away what was in the air of itself, and leaves what was let go by hand and
    /// the snow that lies.
    pub fn hush(&mut self) {
        self.flakes.retain(|f| f.by_hand);
        self.run = self.run.filter(|r| r.by_hand);
    }

    /// A clear sky over bare ground.
    pub fn clear(&mut self) {
        self.start(0.0);
    }

    fn start(&mut self, t: f64) {
        self.time = t;
        self.flakes.clear();
        self.first = Self::number(t);
        self.decided.fill(0);
        self.begun = false;
        self.puff = 0.0;
        self.depth.fill(0.0);
        self.settled = (t / SETTLES).floor() * SETTLES;
        self.last.fill(None);
        self.run = None;
        self.landed.fill(Landed::default());
        self.pile_up(self.hills_at(t));
    }

    /// The first number that may still land after `t`: notes move by half a beat at most.
    #[allow(clippy::cast_possible_truncation)]
    fn number(t: f64) -> i64 {
        ((t - 1.0) * CELLS).floor() as i64
    }

    fn hash(&self, what: u64, n: i64) -> u64 {
        mix(mix(self.salt ^ what << 40) ^ n.cast_unsigned())
    }

    // ---- the air -----------------------------------------------------------

    /// What the gusts are at the start of the `n`th stretch of two beats, 0..2.
    fn knot(&self, n: i64) -> f64 {
        let n = self.weather.repeat.map_or(n, |r| n.rem_euclid(i64::from(r / 2).max(1)));
        2.0 * unit(self.hash(1, n))
    }

    /// How hard it blows and how thickly it snows, about 1.
    fn air(&self, t: f64) -> f64 {
        let gusts = self.weather.gusts.clamp(0.0, 1.0);
        let n = (t / 2.0).floor();
        #[allow(clippy::cast_possible_truncation)]
        let (a, b) = (self.knot(n as i64), self.knot(n as i64 + 1));
        1.0 - gusts + gusts * (a + (b - a) * ease(t / 2.0 - n))
    }

    /// How far the wind takes a flake from `a` to `b`, or back.
    fn drift(&self, a: f64, b: f64) -> f64 {
        if self.weather.wind == 0.0 {
            return 0.0;
        }
        let (from, to, sign) = if a <= b { (a / 2.0, b / 2.0, 1.0) } else { (b / 2.0, a / 2.0, -1.0) };
        let gusts = self.weather.gusts.clamp(0.0, 1.0);
        let mut sum = 0.0;
        if gusts > 0.0 {
            let mut n = from.floor();
            while n < to {
                #[allow(clippy::cast_possible_truncation)]
                let (a, b) = (self.knot(n as i64), self.knot(n as i64 + 1));
                let up_to = |x: f64| a * x + (b - a) * under(x);
                sum += up_to((to - n).min(1.0)) - up_to((from - n).max(0.0));
                n += 1.0;
            }
        }
        sign * WIND * self.weather.wind * ((1.0 - gusts) * (to - from) + gusts * sum) * 2.0
    }

    /// How far a gust made by hand takes a flake from the last block's end to `t`.
    fn puffed(&self, t: f64) -> f64 {
        self.puff * PUFF * (1.0 - (-(t - self.time) / PUFF).exp())
    }

    // ---- flakes ------------------------------------------------------------

    /// Lets go everything whose time has come by `to`.
    fn let_go(&mut self, to: f64) {
        let first = Self::number(self.time);
        if first - self.first >= MARKS || first < self.first {
            self.decided.fill(0);
        } else {
            for n in self.first..first {
                let (i, bit) = Self::mark(n);
                self.decided[i] &= !bit;
            }
        }
        self.first = first;
        let w = self.weather;
        let last = Self::number(to + w.sinks(0.0) + 2.0) + 1;
        for n in first..last.min(first + MARKS) {
            let (mark, bit) = Self::mark(n);
            if self.decided[mark] & bit != 0 {
                continue;
            }
            // Numbers that repeat are the same flake again.
            let own = w.repeat.map_or(n, |r| n.rem_euclid(i64::from(r.max(2)) * 16));
            let seed = self.hash(2, own);
            let dice = |k: u64| unit(mix(seed ^ k));
            #[allow(clippy::cast_precision_loss)]
            let land = w.quantized((n as f64 + dice(0)) / CELLS);
            let haste = 0.5 + (dice(1) - 0.5) * w.spread.clamp(0.0, 1.0);
            let born = land - w.sinks(haste);
            if born > to {
                continue;
            }
            self.decided[mark] |= bit;
            // The song starts with the first one that lands.
            if land < self.time - EPS || land < -EPS {
                continue;
            }
            let thick = w.rate.clamp(0.0, MOST) * (self.air(land) + self.puff.abs() / WIND * 0.5).min(2.0) / CELLS;
            if dice(2) >= thick || self.flakes.len() >= MAX_FLAKES {
                continue;
            }
            let flake = Flake {
                id: n,
                // One that should have been on its way for long, as the snow has just
                // become slower, starts now.
                born: if self.begun { born.max(self.time) } else { born },
                land,
                x: dice(3) * 1.04 + self.drift(born, self.time),
                top: 0.0,
                size: dice(4).powf(2f64.powf(4.0 * (0.5 - w.size.clamp(0.0, 1.0)))),
                haste,
                sway: [w.flutter * 0.03 * (0.5 + dice(5)), 0.2 + 0.4 * dice(6), dice(7)],
                // Which of them play is another matter every time.
                dice: [unit(self.hash(3, n)), dice(8)],
                by_hand: false,
            };
            self.flakes.push(flake);
        }
    }

    /// Where it is marked that a number has been decided.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn mark(n: i64) -> (usize, u64) {
        ((n.rem_euclid(MARKS) / 64) as usize, 1 << n.rem_euclid(64))
    }

    /// What was done by hand since the last block.
    pub fn touch(&mut self, w: &Weather, what: Touch) {
        self.weather = *w;
        match what {
            Touch::Flake { x, y, size } => {
                if self.flakes.len() >= MAX_FLAKES {
                    return;
                }
                self.by_hand += 1;
                let seed = self.hash(4, self.by_hand);
                let (y, size) = (y.clamp(0.0, 0.98), size.clamp(0.0, 1.0));
                let (haste, grid) = (0.7, w.grid());
                let born = self.time;
                let mut land = born + (w.sinks(haste) * (1.0 - y)).max(0.1);
                land += ((land / grid).ceil() * grid - land) * w.quantize.clamp(0.0, 1.0);
                let from = unit(mix(seed));
                let sway = [w.flutter * 0.03, 0.4, from];
                let mut f = Flake { born, land, x, top: y, size, haste, sway, by_hand: true, ..Flake::default() };
                // Under the pointer, wherever its sway begins.
                f.x -= sway[0] * (std::f64::consts::TAU * from).sin();
                f.id = i64::MAX / 2 + self.by_hand;
                f.dice = [0.0, haste];
                self.flakes.push(f);
            }
            Touch::Blow(by) => self.puff = (self.puff + by).clamp(-0.6, 0.6),
            Touch::Plough => {
                if self.run.is_none_or(|r| r.over(self.time)) {
                    let start = (self.time / 0.25 - EPS).ceil() * 0.25;
                    self.run = Some(Run { start, time: w.time.max(0.5), next: 0, swept: 0, by_hand: true });
                }
            }
        }
    }

    // ---- the ground --------------------------------------------------------

    /// Other places for the hills, number `n`.
    fn pile_up(&mut self, n: i64) {
        const KNOTS: f64 = 7.0;
        let at = |k: f64| {
            #[allow(clippy::cast_possible_truncation)]
            let v = unit(self.hash(5, n * 64 + k as i64));
            0.15 + 2.0 * v * v
        };
        let mut hills = [0.0; COLUMNS];
        for (i, h) in hills.iter_mut().enumerate() {
            let x = place(i) * KNOTS;
            let k = x.floor();
            *h = at(k) + (at(k + 1.0) - at(k)) * ease(x - k);
        }
        self.hills = hills;
    }

    /// Snow gets less deep by itself, and the plough has got to where it is at `t`.
    fn age(&mut self, t: f64) {
        // At the same moments wherever the song was started, and not at every flake.
        let now = (t / SETTLES).floor() * SETTLES;
        if now > self.settled {
            let by = (-(now - self.settled) / SETTLE).exp();
            self.depth.iter_mut().for_each(|h| *h *= by);
            self.settled = now;
        }
        self.sweep(t);
    }

    /// Clears each column once, as the blade passes: what falls behind it stays.
    fn sweep(&mut self, t: f64) {
        if let Some(r) = &mut self.run
            && t >= r.start
        {
            let blade = r.blade(t);
            while r.swept < COLUMNS && place(r.swept) < blade {
                self.depth[r.swept] = 0.0;
                r.swept += 1;
            }
        }
    }

    /// Snow where a flake has landed.
    fn lay(&mut self, x: f64, size: f64, t: f64) {
        if x < PARK {
            return;
        }
        let much = 0.0023 * (0.4 + 2.2 * size) * (2.0 / self.weather.rate.clamp(0.25, MOST)).powf(0.6);
        let wide = 0.02 + 0.035 * size;
        let middle = column(x);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
        let reach = (wide * 2.0 * COLUMNS as f64) as usize + 1;
        let (from, to) = (middle.saturating_sub(reach).max(column(PARK) + 1), (middle + reach).min(COLUMNS - 1));
        for i in from..=to {
            let d = (place(i) - x) / wide;
            let more = much * self.hills[i] / (wide * 1.77) * (-d * d).exp();
            self.depth[i] += more * (1.0 - self.depth[i] / DEEPEST).max(0.0);
        }
        // What is too steep slides, but not through the plough.
        let blade = self.run.filter(|r| t >= r.start).map_or(0.0, |r| r.blade(t));
        let (from, to) = (from.saturating_sub(8).max(column(PARK) + 1), (to + 8).min(COLUMNS - 1));
        for _ in 0..4 {
            let mut slid = false;
            for i in from..to {
                if place(i) < blade && place(i + 1) >= blade {
                    continue;
                }
                let d = self.depth[i + 1] - self.depth[i];
                if d.abs() <= STEEP {
                    continue;
                }
                let slides = (d.abs() - STEEP) / 2.0 * d.signum();
                self.depth[i] += slides;
                self.depth[i + 1] -= slides;
                slid = true;
            }
            if !slid {
                break;
            }
        }
    }

    fn remember(&mut self, l: Landed) {
        self.landed[self.lands] = l;
        self.lands = (self.lands + 1) % LANDED;
    }

    /// A flake reaches the ground.
    fn land(&mut self, f: &Flake, out: &mut impl FnMut(Hit)) {
        let t = f.land;
        self.age(t);
        let x = f.across(t, self.drift(self.time, t) + self.puffed(t)).clamp(0.0, 1.0);
        let depth = self.depth[column(x)];
        let muffled = 1.0 - 0.9 * self.weather.muffle.clamp(0.0, 1.0) * (depth / DEEPEST * 1.6).min(1.0);
        let blows = 0.7 + 0.3 * self.air(t);
        let loud = ((0.35 + 0.65 * f.haste) * blows).min(1.0) * muffled;
        self.remember(Landed { t, x, depth, size: f.size, loud, plough: false });
        out(Hit { t, size: f.size, loud, dice: f.dice, by_hand: f.by_hand, plough: false });
        self.lay(x, f.size, t);
        if x >= PARK {
            self.last[patch(x).min(PATCHES - 1)] = Some(f.size);
        }
    }

    /// The plough gets to the next patch.
    fn strike(&mut self, r: Run, out: &mut impl FnMut(Hit)) {
        let (t, i) = (r.strike(), r.next);
        self.age(t);
        #[allow(clippy::cast_precision_loss)]
        let from = PARK + (1.0 - PARK) * i as f64 / PATCHES as f64;
        let to = from + (1.0 - PARK) / PATCHES as f64;
        let (mut sum, mut count) = (0.0, 0.0);
        for h in self.depth.iter().enumerate().filter(|(i, _)| (from..to).contains(&place(*i))).map(|h| h.1) {
            sum += h;
            count += 1.0;
        }
        let depth = sum / f64::max(count, 1.0);
        if let Some(size) = self.last[i].take()
            && depth > DUSTING
        {
            let plays = self.weather.plays;
            let loud = if plays { 0.5 + 0.5 * (depth / DEEPEST * 2.0).min(1.0) } else { 0.0 };
            self.remember(Landed { t, x: from, depth, size, loud, plough: true });
            if plays {
                #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
                let seed = self.hash(6, (r.start * 4.0) as i64 * 16 + i as i64);
                let dice = [unit(seed), unit(mix(seed))];
                out(Hit { t, size, loud, dice, by_hand: r.by_hand, plough: true });
            }
        }
        if let Some(r) = &mut self.run {
            r.next += 1;
        }
    }

    // ---- time --------------------------------------------------------------

    /// Whether the plough sets out at the `k`th of its turns.
    fn sets_out(&self, k: i64, often: f64) -> bool {
        k > 0 && (often >= 1.0 || unit(self.hash(7, k)) < often)
    }

    /// The first turn at `t` or later.
    #[allow(clippy::cast_possible_truncation)]
    fn turn(t: f64, every: f64) -> i64 {
        ((t - EPS) / every).ceil() as i64
    }

    /// The plough's last turn before `t`, which gave the hills their places.
    fn hills_at(&self, t: f64) -> i64 {
        let Some((every, often)) = self.weather.turns() else { return 0 };
        let last = Self::turn(t, every) - 1;
        // By chance or not, it has been here within so many turns.
        (last - 64..=last).rev().find(|k| self.sets_out(*k, often)).unwrap_or(0)
    }

    /// Where to begin for the ground to be right at `t`.
    fn since(&self, t: f64) -> f64 {
        let oldest = (t - MEMORY).max(0.0);
        let Some((every, often)) = self.weather.turns() else { return oldest };
        let mut k = Self::turn(t + 2.0 * EPS, every) - 1;
        loop {
            #[allow(clippy::cast_precision_loss)]
            let start = k as f64 * every;
            if start <= oldest {
                return oldest;
            }
            // Once it has got across there is nothing left of what was before.
            if self.sets_out(k, often) && start + self.crossing(every) <= t {
                return start;
            }
            k -= 1;
        }
    }

    fn crossing(&self, every: f64) -> f64 {
        self.weather.time.clamp(0.5, every / 2.0)
    }

    /// To `t` in the song: flakes are in the air and snow on the ground as they would be.
    pub fn seek(&mut self, w: &Weather, t: f64, salt: u64) {
        self.weather = *w;
        self.seed = w.seed;
        self.salt = mix(u64::from(w.seed) ^ if w.fresh { salt } else { 0 });
        let from = if t > 0.0 { self.since(t) } else { t };
        self.start(from);
        while self.time < t {
            let to = (self.time + 8.0).min(t);
            self.go(true, to, &mut |_| {});
        }
        if from >= t {
            self.let_go(t);
        }
        self.begun = true;
    }

    /// From where the last call ended to `to`; what is to be played goes to `out`, in
    /// order. With the sky shut, only what is in the air goes on.
    pub fn run(&mut self, w: &Weather, open: bool, to: f64, out: &mut Vec<Hit>) {
        // With the sky shut there is nothing to replace; a start looks after itself.
        if open && w.seed != self.seed && !w.fresh {
            self.seek(w, self.time, 0);
        }
        self.weather = *w;
        self.go(open, to, &mut |h| {
            if out.len() < out.capacity() {
                out.push(h);
            }
        });
    }

    fn go(&mut self, open: bool, to: f64, out: &mut impl FnMut(Hit)) {
        if open {
            self.let_go(to);
        }
        let turns = self.weather.turns().filter(|_| open);
        let mut k = turns.map_or(0, |(every, _)| Self::turn(self.time, every));
        let end = to - EPS;
        loop {
            let next = self.flakes.iter().enumerate();
            let next = next.min_by(|(_, a), (_, b)| a.land.total_cmp(&b.land).then(a.id.cmp(&b.id)));
            let (falls, which) = next.map_or((f64::INFINITY, 0), |(i, f)| (f.land, i));
            let strikes = self.run.map_or(f64::INFINITY, |r| r.strike());
            #[allow(clippy::cast_precision_loss)]
            let leaves = turns.map_or(f64::INFINITY, |(every, _)| k as f64 * every);
            if falls.min(strikes).min(leaves) >= end {
                break;
            }
            if leaves <= strikes.min(falls)
                && let Some((every, often)) = turns
            {
                if self.sets_out(k, often) && self.run.is_none_or(|r| r.next >= PATCHES) {
                    self.age(leaves);
                    self.run = Some(Run { start: leaves, time: self.crossing(every), next: 0, swept: 0, by_hand: false });
                    self.pile_up(k);
                }
                k += 1;
            } else if strikes <= falls
                && let Some(r) = self.run
            {
                self.strike(r, out);
            } else {
                let f = self.flakes.swap_remove(which);
                self.land(&f, out);
            }
        }
        let by = self.drift(self.time, to) + self.puffed(to);
        self.flakes.iter_mut().for_each(|f| f.x += by);
        self.puff *= (-(to - self.time) / PUFF).exp();
        if self.puff.abs() < 1e-4 {
            self.puff = 0.0;
        }
        self.sweep(to);
        self.time = to;
        self.begun = true;
        if self.run.is_some_and(|r| r.over(to)) {
            self.run = None;
        }
    }
}
