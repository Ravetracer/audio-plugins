//! Wheels: toothed wheels roll round inside a ring, each with a pen in one of its holes. A pen
//! plays when it crosses a hoop, and when it crosses a line that is already on the paper.
//!
//! Time is in quarter notes, the ring's radius is 1 and its middle is at 0, 0; y grows
//! downwards. Where a pen is follows from the time alone, so there are no stretches here as the
//! bowls have them (see [`crate::bowls`]): any place in the song is as good as another. What it
//! draws is worked out in steps, [`SUB`] to a turn of its wheel, that begin at fixed places in
//! the song. A step is a straight line, and what a pen crosses is crossed by that line, so
//! blocks make no difference and what is seen is what is heard.
//!
//! A wheel with `t` teeth is back where it began after `t / gcd(RING, t)` laps. Then the figure
//! is closed, and the pen begins on clean paper.
//!
//! Notes meet the grid as those of the shapes do: a pen catches the hoop it crosses, draws it
//! out like a string and lets go of it at the grid's next line.
//!
//! Nothing here allocates once [`Wheels`] exist.

use std::f64::consts::TAU;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::rain::{mix, unit};
pub use crate::shapes::Edge;

pub const PENS: usize = 4;
pub const MOST_HOOPS: usize = 10;
/// Teeth on the inside of the ring.
pub const RING: usize = 96;
/// Those the wheels can have.
pub const TEETH: [u8; 20] = [24, 28, 30, 32, 35, 36, 40, 42, 45, 48, 52, 54, 56, 60, 63, 64, 72, 75, 80, 84];
/// Steps in a turn of a wheel.
pub const SUB: usize = 64;
/// The most steps until a figure is closed.
pub const LONGEST: usize = RING * SUB;
/// The smallest and the biggest a hoop can be either way.
pub const LEAST: f64 = 0.05;
pub const MOST: f64 = 1.0;
/// The most notes up the side of a hoop.
pub const SPAN: u8 = 14;

/// A pen that is moved by no more than this draws on, one that is moved further is lifted.
const GLIDE: f64 = 0.05;
/// Half as long as a step can be, a little more.
const HALF: f64 = 0.055;
/// The paper is divided into squares, to find what is near.
const CELL: f64 = 0.1;
const SIDE: usize = 22;
/// The most notes a pen gets from lines at one line of the grid.
const CROWD: u8 = 2;
/// What stands for the grid when notes do not move to it, in beats.
const LOOSE: f64 = 0.125;

const EPS: f64 = 1e-6;
/// Nobody, nothing; as a hoop, a line.
pub const NONE: u8 = u8::MAX;
const SOUNDS: usize = 96;
const MOST_DUE: usize = 256;

pub type P = [f64; 2];

/// Without the last digits, which are not the same on every system, see the bowls.
fn sure(x: f64) -> f64 {
    const PART: f64 = (1u64 << 32) as f64;
    (x * PART).round() / PART
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// What the lines of a pen play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ink {
    #[default]
    Silent,
    /// The pen, when it crosses its own.
    Own,
    /// And when it crosses that of others.
    Every,
}

/// A wheel and the pen in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pen {
    pub on: bool,
    pub teeth: u8,
    /// How far the hole is from the middle of the wheel, 1 is its edge.
    pub far: f64,
    /// Which way, in turns.
    pub turn: f64,
    /// It plays the hoops.
    pub hoops: bool,
    pub ink: Ink,
}

impl Default for Pen {
    fn default() -> Self {
        Self { on: false, teeth: 36, far: 0.85, turn: 0.0, hoops: true, ink: Ink::Silent }
    }
}

/// Where a wheel is and what is in it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub middle: P,
    pub r: f64,
    /// How far it has turned, in radians; 0 is with the hole of a pen that is not turned up.
    pub turn: f64,
    pub pen: P,
}

impl Pen {
    /// How many petals its figure has, and in how many laps.
    #[must_use]
    pub fn figure(&self) -> (usize, usize) {
        let t = usize::from(self.teeth.max(1));
        let g = gcd(RING, t);
        (RING / g, t / g)
    }
    /// Steps until the figure is closed.
    #[must_use]
    pub fn steps(&self) -> i64 {
        i64::try_from(self.figure().0 * SUB).unwrap_or(1)
    }
    #[must_use]
    pub fn radius(&self) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let ring = RING as f64;
        f64::from(self.teeth) / ring
    }
    /// Laps in a step.
    #[must_use]
    pub fn stride(&self) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let sub = SUB as f64;
        self.radius() / sub
    }
    /// After so many steps. It starts at the top and goes round clockwise.
    #[must_use]
    pub fn place(&self, step: f64) -> Place {
        #[allow(clippy::cast_precision_loss)]
        let (r, turns) = (self.radius(), step.rem_euclid(self.steps() as f64) / SUB as f64);
        let way = TAU * turns * r;
        // It turns the other way than it goes round.
        let turn = way - TAU * turns;
        let (hole, l) = (turn + TAU * self.turn, self.far.clamp(0.0, 1.0) * r);
        let middle = [(1.0 - r) * way.sin(), -(1.0 - r) * way.cos()];
        let pen = [sure(middle[0] + l * hole.sin()), sure(middle[1] - l * hole.cos())];
        Place { middle, r, turn, pen }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub pens: [Pen; PENS],
    /// Beats a wheel takes to get round the ring.
    pub lap: f64,
    /// Laps after which a line is gone, if the figure is not closed before.
    pub last: Option<u16>,
    /// The note of a line is higher the higher up it is crossed, not the further out.
    pub rising: bool,
    /// How often a crossing plays, 0..1.
    pub chance: f64,
    /// How far notes move to the grid, 0..1.
    pub quantize: f64,
    /// In beats. None is a sixteenth.
    pub grid: Option<f64>,
}

impl Default for Rules {
    fn default() -> Self {
        let mut pens = [Pen::default(); PENS];
        pens[0].on = true;
        Self { pens, lap: 4.0, last: None, rising: false, chance: 1.0, quantize: 1.0, grid: None }
    }
}

impl Rules {
    fn lap(&self) -> f64 {
        self.lap.clamp(0.25, 256.0)
    }
    /// Beats in a step of a pen.
    #[must_use]
    pub fn step(&self, pen: usize) -> f64 {
        self.lap() * self.pens[pen].stride()
    }
    /// Beats after which a line is gone.
    #[must_use]
    pub fn fade(&self) -> f64 {
        self.last.map_or(f64::INFINITY, |n| f64::from(n.max(1)) * self.lap())
    }
    fn grid(&self) -> f64 {
        self.grid.unwrap_or(0.25).max(1e-3)
    }
    /// When something that happens at `t` is heard.
    fn due(&self, t: f64) -> f64 {
        let grid = self.grid();
        t + (((t / grid - EPS).ceil() * grid).max(t) - t) * self.quantize.clamp(0.0, 1.0)
    }
    /// What of the time counts as one moment.
    fn moment(&self) -> f64 {
        if self.quantize >= 0.5 { self.grid() } else { LOOSE }
    }
}

/// A circle or an ellipse that plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hoop {
    pub p: P,
    /// From its middle to its edge, along it and across.
    pub size: P,
    /// In degrees.
    pub tilt: f64,
    /// How many notes it is from its lowest place to its highest.
    pub span: u8,
    pub plays: Edge,
    /// 1..16, or 0 for that of the pen.
    pub channel: u8,
}

impl Default for Hoop {
    fn default() -> Self {
        Self { p: [0.0; 2], size: [0.2; 2], tilt: 0.0, span: 4, plays: Edge::Both, channel: 0 }
    }
}

impl Hoop {
    fn axes(&self) -> P {
        let a = self.tilt.to_radians();
        [a.cos(), a.sin()]
    }
    /// Seen from its middle, with its edge at 1.
    #[must_use]
    pub fn inner(&self, p: P) -> P {
        let ([c, s], d) = (self.axes(), [p[0] - self.p[0], p[1] - self.p[1]]);
        [(d[0] * c + d[1] * s) / self.size[0], (d[1] * c - d[0] * s) / self.size[1]]
    }
    /// The way back.
    #[must_use]
    pub fn outer(&self, q: P) -> P {
        let ([c, s], d) = (self.axes(), [q[0] * self.size[0], q[1] * self.size[1]]);
        [self.p[0] + d[0] * c - d[1] * s, self.p[1] + d[0] * s + d[1] * c]
    }
    #[must_use]
    pub fn holds(&self, p: P) -> bool {
        let q = self.inner(p);
        q[0] * q[0] + q[1] * q[1] < 1.0
    }
    /// From its middle to its highest place.
    #[must_use]
    pub fn half(&self) -> f64 {
        let [c, s] = self.axes();
        (self.size[0] * s).hypot(self.size[1] * c)
    }
    /// How far up its side something is, 0..1.
    #[must_use]
    pub fn up(&self, y: f64) -> f64 {
        let half = self.half().max(1e-9);
        ((self.p[1] + half - y) / (2.0 * half)).clamp(0.0, 1.0)
    }
    /// 0 is the smallest and the highest note, 1 the biggest and the lowest.
    #[must_use]
    pub fn depth(&self) -> f64 {
        sure((((self.size[0] * self.size[1]).sqrt() - LEAST) / (MOST - LEAST)).clamp(0.0, 1.0).powf(0.7))
    }
    fn tidy(&mut self) {
        let sane = |v: f64, or: f64| if v.is_finite() { v } else { or };
        for n in 0..2 {
            self.p[n] = sane(self.p[n], 0.0).clamp(-1.0, 1.0);
            self.size[n] = sane(self.size[n], 0.2).clamp(LEAST, MOST);
        }
        self.tilt = sane(self.tilt, 0.0).rem_euclid(180.0);
        self.span = self.span.min(SPAN);
        self.channel = self.channel.min(16);
    }
    /// Where a line from `a` to `b` goes in and out, in parts of it, and whether that is in.
    fn crossings(&self, a: P, b: P) -> [Option<(f64, bool)>; 2] {
        let (a, b) = (self.inner(a), self.inner(b));
        let d = [b[0] - a[0], b[1] - a[1]];
        let (dd, ad, aa) = (d[0] * d[0] + d[1] * d[1], a[0] * d[0] + a[1] * d[1], a[0] * a[0] + a[1] * a[1] - 1.0);
        let root = ad * ad - dd * aa;
        // The ends decide, so that the next line begins where this one leaves off.
        let (was, is) = (aa < 0.0, b[0] * b[0] + b[1] * b[1] < 1.0);
        if dd < 1e-18 || root <= 0.0 {
            return [None; 2];
        }
        let root = root.sqrt();
        let (first, second) = (((-ad - root) / dd).clamp(0.0, 1.0), ((-ad + root) / dd).clamp(0.0, 1.0));
        match (was, is) {
            (false, true) => [Some((first, true)), None],
            (true, false) => [Some((second, false)), None],
            // In and out again within one step.
            (false, false) if first > 0.0 && second < 1.0 && first < second => [Some((first, true)), Some((second, false))],
            _ => [None; 2],
        }
    }
}

/// Those there are. The first are the ones furthest down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hoops {
    pub list: [Hoop; MOST_HOOPS],
    pub count: usize,
}

impl Hoops {
    #[must_use]
    pub fn new(hoops: &[Hoop]) -> Self {
        let mut s = Self::default();
        for h in hoops {
            s.add(*h);
        }
        s
    }
    #[must_use]
    pub fn all(&self) -> &[Hoop] {
        &self.list[..self.count.min(MOST_HOOPS)]
    }
    /// Its number, if there is room.
    pub fn add(&mut self, mut h: Hoop) -> Option<usize> {
        let n = self.count;
        if n >= MOST_HOOPS {
            return None;
        }
        h.tidy();
        self.list[n] = h;
        self.count += 1;
        Some(n)
    }
    pub fn remove(&mut self, n: usize) {
        if n < self.count {
            self.list.copy_within(n + 1..self.count, n);
            self.count -= 1;
            self.list[self.count] = Hoop::default();
        }
    }
    pub fn tidy(&mut self) {
        self.count = self.count.min(MOST_HOOPS);
        self.list.iter_mut().for_each(Hoop::tidy);
    }
}

/// Something to play, and what the picture needs of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// When it is heard.
    pub t: f64,
    /// When the pen got there.
    pub since: f64,
    pub p: P,
    pub loud: f64,
    /// Random, 0..1, the same whenever this comes round.
    pub dice: f64,
    pub pen: u8,
    /// Or [`NONE`] for a line.
    pub hoop: u8,
    /// 0 is the highest there is, 1 the lowest.
    pub depth: f64,
    /// How far up a side that has so many notes.
    pub up: f64,
    pub span: u8,
    /// 1..16, or 0 for that of the pen.
    pub channel: u8,
    pub by_hand: bool,
    /// No two that follow each other have the same.
    pub number: u32,
}

impl Default for Hit {
    fn default() -> Self {
        Self {
            t: 0.0,
            since: 0.0,
            p: [0.0; 2],
            loud: 0.0,
            dice: 0.0,
            pen: 0,
            hoop: NONE,
            depth: 0.0,
            up: 0.0,
            span: 0,
            channel: 0,
            by_hand: false,
            number: 0,
        }
    }
}

impl Hit {
    fn on_hoop(n: usize, h: &Hoop, p: P) -> Self {
        let hoop = u8::try_from(n).unwrap_or(NONE);
        Self { p, hoop, depth: h.depth(), up: h.up(p[1]), span: h.span, channel: h.channel, ..Self::default() }
    }
    /// The place in the scale it plays, out of `count`.
    #[must_use]
    pub fn rung(&self, count: usize) -> usize {
        rung(self.depth, self.up, self.span, count)
    }
}

/// The place in the scale of something this deep, so far up a side that has so many notes,
/// out of `count`. The biggest hoop begins at the bottom, the smallest ends at the top.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, clippy::cast_sign_loss)]
pub fn rung(depth: f64, up: f64, span: u8, count: usize) -> usize {
    let last = count.saturating_sub(1);
    let span = usize::from(span).min(last);
    let low = ((1.0 - depth).clamp(0.0, 1.0) * (last - span) as f64).round() as usize;
    (low + (up.clamp(0.0, 1.0) * span as f64).round() as usize).min(last)
}

/// How deep a line is where it is crossed: low in the middle and high at the ring, or low
/// down there and high up here.
fn ink_depth(p: P, rising: bool) -> f64 {
    let up = if rising { f64::midpoint(1.0, -p[1]) } else { p[0].hypot(p[1]) };
    1.0 - (0.1 + 0.8 * up.clamp(0.0, 1.0))
}

/// Something done by hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch {
    /// A hoop plucked, there.
    Pluck { hoop: usize, p: P },
}

/// Where a step of a pen ends.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dot {
    pub p: [f32; 2],
    /// It is not drawn to: the pen was lifted.
    pub lifted: bool,
}

/// What a pen has drawn, for the picture. `dots` is as long as it can ever get; the first is
/// where it began.
#[derive(Clone, Debug)]
pub struct Line {
    pub dots: Vec<Dot>,
    pub count: usize,
    /// The step it began with.
    pub first: i64,
    /// Another one begins with another number.
    pub number: u32,
    /// It began because the one before was closed.
    pub anew: bool,
}

impl Default for Line {
    fn default() -> Self {
        Self { dots: vec![Dot::default(); LONGEST + 1], count: 0, first: 0, number: 0, anew: false }
    }
}

/// What the picture needs of one moment.
#[derive(Clone, Debug)]
pub struct Scenery {
    pub lines: [Line; PENS],
    /// The latest, anywhere in here.
    pub sounds: [Hit; SOUNDS],
    /// Where the wheels stand, if they do.
    pub stands: Option<f64>,
}

impl Default for Scenery {
    fn default() -> Self {
        Self { lines: Default::default(), sounds: [Hit::default(); SOUNDS], stands: Some(0.0) }
    }
}

/// A step of a pen, as it is on the paper.
#[derive(Clone, Copy)]
struct Seg {
    a: P,
    b: P,
    /// The next older one in the same square, or [`END`].
    next: u16,
}
const END: u16 = u16::MAX;

/// Numbers of [`Line`]s, for all there are: another engine must not have the same.
static LINES: AtomicU32 = AtomicU32::new(1);

/// The ink of a pen.
struct Paper {
    segs: Vec<Seg>,
    lifted: Vec<bool>,
    squares: [u16; SIDE * SIDE],
    first: i64,
    number: u32,
    anew: bool,
}

impl Paper {
    fn new() -> Self {
        Self {
            segs: Vec::with_capacity(LONGEST),
            lifted: Vec::with_capacity(LONGEST),
            squares: [END; SIDE * SIDE],
            first: 0,
            number: 0,
            anew: false,
        }
    }
    fn wipe(&mut self, first: i64, anew: bool) {
        self.segs.clear();
        self.lifted.clear();
        self.squares.fill(END);
        (self.first, self.anew) = (first, anew);
        self.number = LINES.fetch_add(1, Relaxed);
    }
    fn lay(&mut self, a: P, b: P, lifted: bool) {
        if self.segs.len() < LONGEST {
            let at = square(f64::midpoint(a[1], b[1])) * SIDE + square(f64::midpoint(a[0], b[0]));
            #[allow(clippy::cast_possible_truncation)]
            let n = self.segs.len() as u16;
            self.segs.push(Seg { a, b, next: self.squares[at] });
            self.lifted.push(lifted);
            self.squares[at] = n;
        }
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn square(v: f64) -> usize {
    (((v + 1.1) / CELL).max(0.0) as usize).min(SIDE - 1)
}

pub struct Wheels {
    rules: Rules,
    hoops: Hoops,
    /// Where the last block ended.
    time: f64,
    /// The next step of each pen, and where it is before that.
    step: [i64; PENS],
    at: [P; PENS],
    papers: [Paper; PENS],
    /// The moment each pen last crossed lines in, how often, and how deep.
    crowd: [(i64, u8, f64); PENS],
    /// What is to be played, in order.
    due: Vec<Hit>,
    moving: bool,
    sounds: [Hit; SOUNDS],
    sound: usize,
    number: u32,
}

impl Default for Wheels {
    fn default() -> Self {
        let mut w = Self {
            rules: Rules::default(),
            hoops: Hoops::default(),
            time: 0.0,
            step: [0; PENS],
            at: [[0.0; 2]; PENS],
            papers: std::array::from_fn(|_| Paper::new()),
            crowd: [(i64::MIN, 0, 0.0); PENS],
            due: Vec::with_capacity(MOST_DUE),
            moving: false,
            sounds: [Hit::default(); SOUNDS],
            sound: 0,
            number: 0,
        };
        w.redraw(0.0);
        w
    }
}

#[allow(clippy::cast_possible_truncation)]
fn whole(v: f64) -> i64 {
    v as i64
}
#[allow(clippy::cast_precision_loss)]
fn real(n: i64) -> f64 {
    n as f64
}

impl Wheels {
    #[must_use]
    pub fn time(&self) -> f64 {
        self.time
    }
    /// Nothing moves, and nothing is still to be heard.
    #[must_use]
    pub fn still(&self) -> bool {
        !self.moving && self.due.is_empty()
    }

    /// Only what is new is written: `s` has to be what the last call left.
    pub fn show(&self, s: &mut Scenery) {
        for (line, p) in s.lines.iter_mut().zip(&self.papers) {
            let from = if line.number == p.number { line.count.min(p.segs.len()) } else { 0 };
            (line.number, line.first, line.anew, line.count) = (p.number, p.first, p.anew, p.segs.len());
            #[allow(clippy::cast_possible_truncation)]
            let small = |p: P| [p[0] as f32, p[1] as f32];
            if let (0, Some(s)) = (from, p.segs.first()) {
                line.dots[0] = Dot { p: small(s.a), lifted: true };
            }
            for n in from..p.segs.len() {
                line.dots[n + 1] = Dot { p: small(p.segs[n].b), lifted: p.lifted[n] };
            }
        }
        s.sounds = self.sounds;
        s.stands = (!self.moving).then_some(self.time);
    }

    /// Other hoops. One that is moved over a pen, or away from it, is played by it.
    pub fn set_hoops(&mut self, s: &Hoops) {
        let was = std::mem::replace(&mut self.hoops, *s);
        if !self.moving || s.count < was.count {
            return;
        }
        for n in 0..was.count.min(MOST_HOOPS) {
            let (a, b) = (was.list[n], s.list[n]);
            if a.p == b.p && a.size == b.size && a.tilt == b.tilt {
                continue;
            }
            for pen in 0..PENS {
                let p = self.at[pen];
                let (from, to) = (a.holds(p), b.holds(p));
                let p_on = self.rules.pens[pen].on && self.rules.pens[pen].hoops;
                if p_on && from != to && heeds(b.plays, to) {
                    let h = Hit { since: self.time, loud: 0.5, dice: 0.5, ..Hit::on_hoop(n, &b, p) };
                    self.catch(pen, h);
                }
            }
        }
    }

    /// Other hoops, in silence.
    pub fn hang(&mut self, s: &Hoops) {
        self.hoops = *s;
    }

    /// Goes on under other rules.
    pub fn carry(&mut self, w: &Rules, s: &Hoops) {
        self.hoops = *s;
        self.adapt(w);
    }

    /// Everything stops at once, and what was caught is let go of in silence.
    pub fn hush(&mut self) {
        if self.moving {
            self.moving = false;
            self.forget(f64::NEG_INFINITY);
        }
    }

    /// As it was before anything happened.
    pub fn clear(&mut self) {
        self.moving = false;
        self.due.clear();
        self.sounds.fill(Hit::default());
        self.time = 0.0;
        self.redraw(0.0);
    }

    /// Drops what a pen would have got to after `t`.
    fn forget(&mut self, t: f64) {
        self.due.retain(|h| h.by_hand || h.since <= t);
        let now = self.time;
        self.sounds.iter_mut().filter(|h| !h.by_hand && h.t > now && h.since > t).for_each(|h| *h = Hit::default());
    }

    // ---- the paper ---------------------------------------------------------

    /// Everything that is on the paper at `t`, in silence.
    fn redraw(&mut self, t: f64) {
        for n in 0..PENS {
            self.redraw_one(n, t);
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn redraw_one(&mut self, n: usize, t: f64) {
        let (pen, step) = (self.rules.pens[n], self.rules.step(n));
        // Steps that begin before `t` have been done.
        let to = whole((t / step - EPS).ceil());
        let mut from = (to - 1).div_euclid(pen.steps()) * pen.steps();
        if self.rules.last.is_some() {
            from = from.max(to - 1 - whole((self.rules.fade() / step).ceil()));
        }
        if to <= 0 {
            from = from.max(to);
        }
        if t >= 0.0 {
            from = from.max(0);
        }
        self.papers[n].wipe(from, false);
        self.step[n] = to.max(from);
        let mut a = pen.place(real(from)).pen;
        if pen.on {
            for k in from..self.step[n] {
                let b = pen.place(real(k + 1)).pen;
                self.papers[n].lay(a, b, false);
                a = b;
            }
        } else {
            a = pen.place(real(self.step[n])).pen;
        }
        self.at[n] = a;
        self.crowd[n] = (i64::MIN, 0, 0.0);
    }

    /// Takes on other rules. A pen that is moved draws on from there; other wheels draw what
    /// they would have drawn.
    fn adapt(&mut self, w: &Rules) {
        if self.rules == *w {
            return;
        }
        let was = std::mem::replace(&mut self.rules, *w);
        for n in 0..PENS {
            let (a, b) = (was.pens[n], w.pens[n]);
            let moved = a.far != b.far || a.turn != b.turn;
            if a.on != b.on || a.teeth != b.teeth || was.lap() != w.lap() || was.last != w.last || moved && !self.moving {
                self.redraw_one(n, self.time);
            }
        }
    }

    // ---- what is crossed ---------------------------------------------------

    /// Something a pen got to, to be heard when the grid says so.
    fn catch(&mut self, pen: usize, h: Hit) {
        if self.due.len() >= MOST_DUE {
            return;
        }
        self.number = self.number.wrapping_add(1);
        #[allow(clippy::cast_possible_truncation)]
        let h = Hit { t: self.rules.due(h.since).max(self.time), pen: pen as u8, number: self.number, ..h };
        let at = self.due.partition_point(|d| d.t <= h.t);
        self.due.insert(at, h);
        self.sounds[self.sound] = h;
        self.sound = (self.sound + 1) % SOUNDS;
    }

    fn dice(pen: usize, step: i64, what: u64) -> u64 {
        mix(mix(what << 8 | pen as u64) ^ step.cast_unsigned())
    }

    /// The next step of a pen.
    fn draw(&mut self, n: usize) {
        let (pen, step, k) = (self.rules.pens[n], self.rules.step(n), self.step[n]);
        if k.rem_euclid(pen.steps()) == 0 && self.papers[n].first != k {
            self.papers[n].wipe(k, true);
        }
        let start = pen.place(real(k)).pen;
        let b = pen.place(real(k + 1)).pen;
        let gap = (start[0] - self.at[n][0]).hypot(start[1] - self.at[n][1]);
        let lifted = gap > GLIDE;
        let a = if lifted { start } else { self.at[n] };
        self.step[n] = k + 1;
        self.at[n] = b;
        // The most there is where the wheel goes one way and the hole the same.
        let most = pen.stride() * TAU * (1.0 - pen.radius()) * (1.0 + pen.far.clamp(0.0, 1.0));
        let loud = ((b[0] - a[0]).hypot(b[1] - a[1]) / most).clamp(0.0, 1.0);
        let begin = real(k) * step;
        if pen.hoops {
            for i in 0..self.hoops.count.min(MOST_HOOPS) {
                let h = self.hoops.list[i];
                for (u, inwards) in h.crossings(a, b).into_iter().flatten() {
                    let seed = Self::dice(n, k, 1 + 2 * i as u64 + u64::from(inwards));
                    if heeds(h.plays, inwards) && unit(seed) < self.rules.chance {
                        let p = [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
                        let hit = Hit { since: begin + u * step, loud, dice: unit(mix(seed)), ..Hit::on_hoop(i, &h, p) };
                        self.catch(n, hit);
                    }
                }
            }
        }
        self.papers[n].lay(a, b, lifted);
        if self.rules.pens.iter().any(|p| p.on && p.ink != Ink::Silent) {
            self.meet(n, k, a, b, loud);
        }
    }

    /// Every line that is crossed by a step. The pen that gets there last plays.
    #[allow(clippy::many_single_char_names)]
    fn meet(&mut self, n: usize, k: i64, a: P, b: P, loud: f64) {
        let (step, fade) = (self.rules.step(n), self.rules.fade());
        let (begin, whole_figure) = (real(k) * step, self.rules.pens[n].steps());
        let d = [b[0] - a[0], b[1] - a[1]];
        let low = |i: usize| square(a[i].min(b[i]) - HALF);
        let high = |i: usize| square(a[i].max(b[i]) + HALF);
        for m in 0..PENS {
            let other = self.rules.pens[m];
            let own = m == n;
            let mine = self.rules.pens[n].ink;
            if !other.on || own && mine == Ink::Silent || !own && mine != Ink::Every && other.ink != Ink::Every {
                continue;
            }
            let long = self.rules.step(m);
            let first = self.papers[m].first;
            for y in low(1)..=high(1) {
                for x in low(0)..=high(0) {
                    let mut i = self.papers[m].squares[y * SIDE + x];
                    while i != END {
                        let s = self.papers[m].segs[usize::from(i)];
                        let j = first + i64::from(i);
                        i = s.next;
                        let from = real(j) * long;
                        if begin - from - long > fade {
                            break;
                        }
                        // Those beside it, and the end of a figure at its beginning.
                        if own && !(3..=whole_figure - 3).contains(&(k - j)) {
                            continue;
                        }
                        let e = [s.b[0] - s.a[0], s.b[1] - s.a[1]];
                        let det = d[0] * e[1] - d[1] * e[0];
                        if det.abs() < 1e-12 {
                            continue;
                        }
                        let w = [s.a[0] - a[0], s.a[1] - a[1]];
                        let (u, v) = ((w[0] * e[1] - w[1] * e[0]) / det, (w[0] * d[1] - w[1] * d[0]) / det);
                        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                            continue;
                        }
                        let (t, drawn) = (begin + u * step, from + v * long);
                        if (t - drawn).abs() > fade {
                            continue;
                        }
                        let (who, when) = if t >= drawn { (n, k) } else { (m, j) };
                        let ink = self.rules.pens[who].ink;
                        if ink == Ink::Every || own && ink == Ink::Own {
                            let p = [a[0] + d[0] * u, a[1] + d[1] * u];
                            self.cross(who, when, t.max(drawn), p, loud);
                        }
                    }
                }
            }
        }
    }

    /// A line crossed, unless there are too many in this moment already.
    fn cross(&mut self, pen: usize, step: i64, t: f64, p: P, loud: f64) {
        let moment = whole((t / self.rules.moment() - EPS).ceil());
        let (out, depth) = (p[0].hypot(p[1]), sure(ink_depth(p, self.rules.rising)));
        let (at, count, last) = self.crowd[pen];
        let count = if at == moment { count } else { 0 };
        if count >= CROWD || count > 0 && (depth - last).abs() < 0.008 {
            return;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let seed = Self::dice(pen, step, 64 + (out * 4096.0) as u64);
        if unit(seed) >= self.rules.chance {
            return;
        }
        self.crowd[pen] = (moment, count + 1, depth);
        self.catch(pen, Hit { since: t, p, loud: loud * 0.75, dice: unit(mix(seed)), depth, ..Hit::default() });
    }

    // ---- time --------------------------------------------------------------

    /// Everything as if it had been like this all along until `from`.
    pub fn seek(&mut self, w: &Rules, from: f64) {
        self.rules = *w;
        self.due.retain(|h| h.by_hand);
        self.moving = true;
        // What was crossed shortly before may be heard only now.
        let long = (0..PENS).map(|n| w.step(n)).fold(0.0, f64::max);
        let mut start = from - 2.0 * (w.moment().max(w.grid()) + long);
        if from >= 0.0 {
            start = start.max(0.0);
        }
        self.time = start;
        self.redraw(start);
        self.steps(from);
        self.time = from;
        self.due.retain(|h| h.by_hand || h.t >= from - EPS);
        self.due.iter_mut().for_each(|h| h.t = h.t.max(from));
        self.sounds.iter_mut().filter(|h| h.t < from).for_each(|h| *h = Hit::default());
    }

    /// All steps that begin before `to`, in their order.
    fn steps(&mut self, to: f64) {
        loop {
            let next = (0..PENS)
                .filter(|n| self.rules.pens[*n].on)
                .map(|n| (real(self.step[n]) * self.rules.step(n), n))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match next {
                Some((t, n)) if t < to - 1e-9 => self.draw(n),
                _ => break,
            }
        }
    }

    /// The wheels are not turning: whatever is changed is seen.
    pub fn idle(&mut self, w: &Rules) {
        self.moving = false;
        self.adapt(w);
    }

    pub fn touch(&mut self, what: Touch) {
        let Touch::Pluck { hoop, p } = what;
        let Some(h) = self.hoops.all().get(hoop).copied() else { return };
        // As the first pen that plays hoops would.
        let pen = self.rules.pens.iter().position(|p| p.on && p.hoops).unwrap_or(0);
        self.catch(pen, Hit { since: self.time, loud: 0.8, dice: 0.8, by_hand: true, ..Hit::on_hoop(hoop, &h, p) });
        // At once, whatever the grid.
        let number = self.number;
        if let Some(i) = self.due.iter().position(|h| h.number == number) {
            let h = Hit { t: self.time, ..self.due.remove(i) };
            self.due.insert(0, h);
            self.sounds[(self.sound + SOUNDS - 1) % SOUNDS] = h;
        }
    }

    /// On to `to`. If not `open` the wheels stand still, and with them the time; only what a
    /// pen has caught is still let go of.
    pub fn run(&mut self, w: &Rules, open: bool, to: f64, out: &mut Vec<Hit>) {
        self.adapt(w);
        if open {
            self.moving = true;
            self.steps(to);
        } else if self.moving {
            self.moving = false;
            self.forget(self.time);
        }
        let from = self.time;
        let n = self.due.partition_point(|h| h.t < to - 1e-9);
        for h in self.due.drain(..n) {
            if out.len() < out.capacity() {
                out.push(Hit { t: h.t.max(from), ..h });
            }
        }
        if open {
            self.time = to;
            return;
        }
        // The wheels stay where they are; it is what is still to come that comes nearer.
        let gone = to - from;
        for h in self.due.iter_mut().chain(&mut self.sounds) {
            h.t -= gone;
            h.since -= gone;
        }
    }
}

/// Whether a hoop is played by a pen on its way in, or out.
fn heeds(plays: Edge, inwards: bool) -> bool {
    match plays {
        Edge::In => inwards,
        Edge::Out => !inwards,
        Edge::Both => true,
    }
}
