//! Shapes: they drift about in a frame, spin, bounce off each other, and play when their
//! corners get into the zones drawn there.
//!
//! Time is in quarter notes, the frame is [`WIDE`] wide and 1 high. As with the bowls (see
//! [`crate::bowls`]) all of it is worked out in steps that begin at fixed places in the song,
//! and the song is divided into stretches that begin with an arrangement of their own, so
//! blocks make no difference and the same place always plays the same.
//!
//! Notes meet the grid without a trick: a corner catches the edge of a zone as it crosses it,
//! draws it out like a string and lets go of it at the grid's next line, and that is when it
//! is heard. Shapes that are to be heard when they hit each other stay together until then.
//!
//! Lines lead from shape to shape. When one plays, a pulse runs along each of its lines, and
//! who is at the other end answers when it gets there.
//!
//! Nothing here allocates once a [`Shapes`] exists.

use std::f64::consts::TAU;

use crate::rain::{mix, unit};

/// How wide the frame is; it is 1 high.
pub const WIDE: f64 = 1.2;
pub const KINDS: usize = 6;
/// The most of a kind.
pub const EACH: usize = 8;
/// The `i`th of a kind is number `kind * EACH + i`.
pub const MOST: usize = KINDS * EACH;
pub const MOST_CORNERS: usize = 6;
pub const MOST_ZONES: usize = 8;
pub const MOST_LINKS: usize = 64;
/// The smallest a zone can be either way.
pub const LEAST: f64 = 0.04;

/// What a shape covers in a beat, at 100 %.
const CRUISE: f64 = 0.15;
/// How far a shape turns in a beat with all the spin there is.
const WHIRL: f64 = 0.3 * TAU;
/// Beats a line takes from top to bottom.
const LINE: f64 = 2.0;
/// Shapes that rest against each other stay silent below this.
const NUDGE: f64 = 0.01;
/// They have to part by this before they can hit each other again.
const APART: f64 = 0.004;
/// Beats in which everything calms down to a third after a stop.
const CALM: f64 = 1.2;
/// Slower than this is not moving.
const STILL: f64 = 0.004;
/// The fastest a hand can throw something, in a beat.
const FLING: f64 = 0.9;
/// Pulses softer than this end where they are.
const FAINT: f64 = 0.06;

const EPS: f64 = 1e-6;
/// Nobody, nothing.
pub const NONE: u8 = u8::MAX;
const SOUNDS: usize = 96;
const PULSES: usize = 96;
const MOST_HITS: usize = 512;
const MOST_DUE: usize = 256;
const ORIGINS: usize = 256;

pub type P = [f64; 2];

fn add(a: P, b: P, by: f64) -> P {
    [a[0] + b[0] * by, a[1] + b[1] * by]
}
fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn long(a: P) -> f64 {
    dot(a, a).sqrt()
}
/// Without the last digits, which are not the same on every system, see the bowls.
fn sure(x: f64) -> f64 {
    const PART: f64 = (1 << 24) as f64;
    (x * PART).round() / PART
}
fn ease(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Kinds of shapes, in the order of their numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Circle,
    Triangle,
    Square,
    Pentagon,
    Hexagon,
    Star,
}

impl Kind {
    pub const ALL: [Self; KINDS] = [Self::Circle, Self::Triangle, Self::Square, Self::Pentagon, Self::Hexagon, Self::Star];

    #[must_use]
    pub fn of(shape: usize) -> Self {
        Self::ALL[(shape / EACH).min(KINDS - 1)]
    }
    /// Those that play. That of a circle is its middle.
    #[must_use]
    pub fn corners(self) -> usize {
        [1, 3, 4, 5, 6, 5][self as usize]
    }
    /// How far out they are, for shapes that look equally big.
    fn reach(self) -> f64 {
        [0.88, 1.24, 1.1, 1.03, 1.0, 1.2][self as usize]
    }
}

/// When a zone is played.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edge {
    /// By corners on their way in.
    #[default]
    In,
    Out,
    Both,
}

/// Which hits are heard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hits {
    #[default]
    Never,
    /// Of shapes with each other.
    Shapes,
    /// And with the frame.
    All,
}

/// How far a note goes on along the lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    Never,
    /// To the next shape.
    #[default]
    Next,
    /// From there on, softer and softer.
    On,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub seed: u32,
    /// Of each kind.
    pub count: [usize; KINDS],
    /// 0 is mostly small ones, 1 mostly big ones.
    pub size: f64,
    /// 1 as a rule.
    pub speed: f64,
    /// 0..1.
    pub spin: f64,
    /// How much their ways curve, 0..1.
    pub bend: f64,
    pub hits: Hits,
    pub answer: Answer,
    /// How fast pulses run, 1 as a rule.
    pub pace: f64,
    /// What is left of a note after every line, 0..1.
    pub strength: f64,
    /// How often a corner plays, 0..1.
    pub chance: f64,
    /// How far notes move to the grid, 0..1.
    pub quantize: f64,
    /// In beats. None is a sixteenth.
    pub grid: Option<f64>,
    /// The same again after so many beats.
    pub repeat: Option<u16>,
    /// Something else at every start.
    pub fresh: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            seed: 0,
            count: [1, 2, 1, 1, 0, 0],
            size: 0.45,
            speed: 1.0,
            spin: 0.4,
            bend: 0.2,
            hits: Hits::Never,
            answer: Answer::Next,
            pace: 1.0,
            strength: 0.7,
            chance: 1.0,
            quantize: 1.0,
            grid: None,
            repeat: None,
            fresh: false,
        }
    }
}

impl Rules {
    fn speed(&self) -> f64 {
        self.speed.clamp(0.1, 4.0)
    }
    /// Beats from one arrangement to the next, see [`crate::bowls::Rules::stretch`].
    #[must_use]
    pub fn stretch(&self) -> f64 {
        match self.repeat {
            Some(n) => f64::from(n.max(2)),
            None if self.speed() < 0.5 => 64.0,
            None if self.speed() <= 1.5 => 32.0,
            None => 16.0,
        }
    }
    fn step(&self) -> f64 {
        if self.speed() > 1.5 {
            1.0 / 32.0
        } else if self.speed() < 0.5 {
            1.0 / 8.0
        } else {
            1.0 / 16.0
        }
    }
    /// When something that happens at `t` is heard.
    fn due(&self, t: f64) -> f64 {
        let grid = self.grid.unwrap_or(0.25).max(1e-3);
        t + (((t / grid - EPS).ceil() * grid).max(t) - t) * self.quantize.clamp(0.0, 1.0)
    }
}

/// A rectangle that plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    /// Its upper left corner, and how wide and high it is.
    pub p: P,
    pub size: P,
    pub plays: Edge,
    /// Octaves up or down.
    pub octave: i8,
    /// 1..16, or 0 for that of the shape.
    pub channel: u8,
}

impl Default for Zone {
    fn default() -> Self {
        Self { p: [0.0; 2], size: [0.2; 2], plays: Edge::In, octave: 0, channel: 0 }
    }
}

impl Zone {
    /// Left, top, right, bottom. One that ends at the frame goes on behind it, where no corner
    /// gets.
    #[must_use]
    fn sides(&self) -> [f64; 4] {
        let far = |v: f64, most: f64| if v > most - 0.003 { most + 1.0 } else { v };
        let near = |v: f64| if v < 0.003 { -1.0 } else { v };
        [near(self.p[0]), near(self.p[1]), far(self.p[0] + self.size[0], WIDE), far(self.p[1] + self.size[1], 1.0)]
    }
    #[must_use]
    pub fn holds(&self, p: P) -> bool {
        let [a, b, c, d] = self.sides();
        p[0] >= a && p[0] < c && p[1] >= b && p[1] < d
    }
    fn tidy(&mut self) {
        for (n, most) in [(0, WIDE), (1, 1.0)] {
            let sane = |v: f64, or: f64| if v.is_finite() { v } else { or };
            self.size[n] = sane(self.size[n], 0.2).clamp(LEAST, most);
            self.p[n] = sane(self.p[n], 0.0).clamp(0.0, most - self.size[n]);
        }
        self.octave = self.octave.clamp(-3, 3);
        self.channel = self.channel.min(16);
    }
    /// Where a corner on its way from `a` to `b` crosses its edge, in parts of that way, and
    /// which side that is. If it does not and the zone has moved instead, at once and the
    /// nearest.
    fn crossing(&self, a: P, b: P, inwards: bool) -> (f64, u8) {
        let s = self.sides();
        // Backwards, out is in.
        let (a, b) = if inwards { (a, b) } else { (b, a) };
        let mut last: Option<(f64, u8)> = None;
        for (side, &edge) in (0u8..).zip(&s) {
            let n = usize::from(side & 1);
            let out = if side < 2 { a[n] < edge } else { a[n] >= edge };
            if out && (b[n] - a[n]).abs() > 1e-12 {
                let u = (edge - a[n]) / (b[n] - a[n]);
                if (0.0..=1.0).contains(&u) && last.is_none_or(|l| u > l.0) {
                    last = Some((u, side));
                }
            }
        }
        if let Some((u, side)) = last {
            return (if inwards { u } else { 1.0 - u }, side);
        }
        let off = |side: u8| (a[usize::from(side & 1)] - s[usize::from(side)]).abs();
        (0.0, (0..4).min_by(|x, y| off(*x).total_cmp(&off(*y))).unwrap_or(0))
    }
}

/// What is drawn by hand: zones, lines between shapes, and shapes of another size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sketch {
    pub zones: [Zone; MOST_ZONES],
    pub zone_count: usize,
    /// The smaller number first.
    pub links: [[u8; 2]; MOST_LINKS],
    pub link_count: usize,
    /// 0..1, for those that were given one.
    pub sizes: [Option<f64>; MOST],
}

impl Default for Sketch {
    fn default() -> Self {
        Self { zones: [Zone::default(); MOST_ZONES], zone_count: 0, links: [[0; 2]; MOST_LINKS], link_count: 0, sizes: [None; MOST] }
    }
}

impl Sketch {
    #[must_use]
    pub fn new(zones: &[Zone], links: &[[u8; 2]]) -> Self {
        let mut s = Self::default();
        for z in zones {
            s.add_zone(*z);
        }
        for l in links {
            s.link(l[0], l[1]);
        }
        s
    }
    #[must_use]
    pub fn zones(&self) -> &[Zone] {
        &self.zones[..self.zone_count.min(MOST_ZONES)]
    }
    #[must_use]
    pub fn links(&self) -> &[[u8; 2]] {
        &self.links[..self.link_count.min(MOST_LINKS)]
    }
    /// Its number, if there is room.
    pub fn add_zone(&mut self, mut z: Zone) -> Option<usize> {
        let n = self.zone_count;
        if n >= MOST_ZONES {
            return None;
        }
        z.tidy();
        self.zones[n] = z;
        self.zone_count += 1;
        Some(n)
    }
    pub fn remove_zone(&mut self, n: usize) {
        if n < self.zone_count {
            self.zones.copy_within(n + 1..self.zone_count, n);
            self.zone_count -= 1;
            self.zones[self.zone_count] = Zone::default();
        }
    }
    /// The number of the line between two shapes.
    #[must_use]
    pub fn linked(&self, a: u8, b: u8) -> Option<usize> {
        self.links().iter().position(|l| *l == [a.min(b), a.max(b)])
    }
    /// Draws a line. The answer is no if there is one or if there cannot be one.
    pub fn link(&mut self, a: u8, b: u8) -> bool {
        let ok = a != b && usize::from(a.max(b)) < MOST && self.link_count < MOST_LINKS && self.linked(a, b).is_none();
        if ok {
            self.links[self.link_count] = [a.min(b), a.max(b)];
            self.link_count += 1;
        }
        ok
    }
    pub fn cut(&mut self, n: usize) {
        if n < self.link_count {
            self.links.copy_within(n + 1..self.link_count, n);
            self.link_count -= 1;
            self.links[self.link_count] = [0; 2];
        }
    }
    pub fn tidy(&mut self) {
        self.zone_count = self.zone_count.min(MOST_ZONES);
        self.link_count = self.link_count.min(MOST_LINKS);
        self.zones.iter_mut().for_each(Zone::tidy);
        for s in &mut self.sizes {
            *s = s.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0));
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    pub p: P,
    /// In a beat.
    pub v: P,
    /// How far it has turned, and turns in a beat.
    pub turn: f64,
    pub spin: f64,
    /// 0 is the smallest and the highest note, 1 the biggest and the lowest.
    pub size: f64,
    /// From its middle to a corner.
    pub r: f64,
}

/// The first corner is up, the others follow clockwise.
#[must_use]
pub fn corners(kind: Kind, s: &Shape) -> [P; MOST_CORNERS] {
    // From one corner to the next.
    let [cos, sin] = match kind {
        Kind::Circle => return [s.p; MOST_CORNERS],
        Kind::Triangle => [-0.5, 0.866_025_403_784_438_6],
        Kind::Square => [0.0, 1.0],
        Kind::Pentagon | Kind::Star => [0.309_016_994_374_947_45, 0.951_056_516_295_153_5],
        Kind::Hexagon => [0.5, 0.866_025_403_784_438_6],
    };
    let mut to = [sure(s.turn.sin()), -sure(s.turn.cos())];
    std::array::from_fn(|_| {
        let p = add(s.p, to, s.r);
        to = [to[0] * cos - to[1] * sin, to[0] * sin + to[1] * cos];
        p
    })
}

/// The place in the scale that a corner plays, out of `count`. `up` is from the first corner
/// on; what goes over an end comes back from there.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, clippy::cast_sign_loss, clippy::cast_possible_wrap)]
pub fn rung(size: f64, up: i32, count: usize) -> usize {
    let last = count.saturating_sub(1) as i32;
    if last == 0 {
        return 0;
    }
    let i = ((1.0 - size).clamp(0.0, 1.0) * f64::from(last)).round() as i32 + up;
    let i = i.rem_euclid(2 * last);
    (if i > last { 2 * last - i } else { i }) as usize
}

/// Something to play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub t: f64,
    pub size: f64,
    pub shape: u8,
    pub corner: u8,
    pub loud: f64,
    /// Random, 0..1, the same whenever this comes round.
    pub dice: f64,
    pub octave: i8,
    /// 1..16, or 0 for that of the shape.
    pub channel: u8,
    pub by_hand: bool,
}

/// A note, for the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    /// When it is heard, which may be yet to come.
    pub t: f64,
    /// Since when a corner has had hold of an edge.
    pub since: f64,
    /// Where that was, or where the corner is.
    pub p: P,
    pub loud: f64,
    pub shape: u8,
    /// [`NONE`] for all of it.
    pub corner: u8,
    /// Or [`NONE`].
    pub zone: u8,
    /// Left, top, right, bottom.
    pub side: u8,
}

impl Default for Sound {
    fn default() -> Self {
        Self { t: 0.0, since: 0.0, p: [0.0; 2], loud: 0.0, shape: 0, corner: 0, zone: NONE, side: 0 }
    }
}

/// Something that runs along a line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pulse {
    pub from: f64,
    pub to: f64,
    pub a: u8,
    pub b: u8,
    pub loud: f64,
}

/// Something done by hand. Places are in the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch {
    /// A shape struck.
    Tap(usize),
    /// A shape taken along.
    Carry { shape: usize, to: P },
    LetGo,
}

/// What the picture needs of one moment.
#[derive(Clone, Debug)]
pub struct Scenery {
    pub count: [usize; KINDS],
    pub shapes: [Shape; MOST],
    /// Those that wait for the grid, and until when.
    pub until: [f64; MOST],
    /// Where they are at this time; a little ahead of what has been played.
    pub time: f64,
    /// The latest anywhere in here.
    pub sounds: [Sound; SOUNDS],
    pub pulses: [Pulse; PULSES],
    /// Goes up when shapes are somewhere else all of a sudden.
    pub leaps: u32,
    /// Nothing moves.
    pub still: bool,
    /// The one in somebody's hand.
    pub hand: Option<usize>,
}

impl Default for Scenery {
    fn default() -> Self {
        Self {
            count: [0; KINDS],
            shapes: [Shape::default(); MOST],
            until: [0.0; MOST],
            time: 0.0,
            sounds: [Sound::default(); SOUNDS],
            pulses: [Pulse::default(); PULSES],
            leaps: 0,
            still: true,
            hand: None,
        }
    }
}

impl Scenery {
    /// The numbers of those there are.
    pub fn all(&self) -> impl Iterator<Item = usize> + use<> {
        numbers(self.count)
    }
}

fn numbers(count: [usize; KINDS]) -> impl Iterator<Item = usize> + Clone {
    (0..MOST).filter(move |i| i % EACH < count[i / EACH])
}

/// What does not change about a shape while the rules are the same.
#[derive(Clone, Copy, Default)]
struct Ways {
    /// How fast it is, how much it spins, in parts of what all do; and how often its way
    /// bends in a round and from where.
    pace: f64,
    whirl: f64,
    bend: P,
}

/// Something that will be heard.
#[derive(Clone, Copy)]
struct Due {
    t: f64,
    shape: u8,
    corner: u8,
    octave: i8,
    channel: u8,
    loud: f64,
    dice: f64,
    /// How many lines it has come along, and which of [`Shapes::origins`] it comes from.
    hops: u8,
    origin: u8,
    /// Seen as soon as it is known, or when it is heard.
    seen: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Made {
    salt: u64,
    count: [usize; KINDS],
    size: f64,
    sizes: [Option<f64>; MOST],
}

/// How two shapes, or a shape and the frame, touch.
#[derive(Clone, Copy)]
struct Contact {
    /// How far they are apart, below 0 if they are not.
    gap: f64,
    /// From the first to the second.
    dir: P,
    p: P,
}

pub struct Shapes {
    rules: Rules,
    sketch: Sketch,
    salt: u64,
    /// The seed that `salt` is made of.
    seed: u32,
    made: Option<Made>,
    /// Where the last block ended.
    time: f64,
    /// Where the shapes have got to.
    ahead: f64,
    count: [usize; KINDS],
    shapes: [Shape; MOST],
    /// Where they are now, and where they were when it was last looked who is in which zone.
    now: [[P; MOST_CORNERS]; MOST],
    corners: [[P; MOST_CORNERS]; MOST],
    /// Bits of the zones each corner is in.
    inside: [[u8; MOST_CORNERS]; MOST],
    until: [f64; MOST],
    /// Bits of those a shape has hit and not yet parted from; the sides of the frame are the
    /// last ones.
    met: [u64; MOST],
    due: Vec<Due>,
    /// Whom the latest notes have been to: each goes to every shape only once.
    origins: [u64; ORIGINS],
    origin: usize,
    /// What is to be played, in order.
    hits: Vec<Hit>,
    home: [Shape; MOST],
    home_at: Option<f64>,
    ways: [Ways; MOST],
    way: Option<(u64, Option<u16>)>,
    moving: bool,
    /// By hand, while nothing runs.
    stirred: bool,
    hand: Option<(usize, P)>,
    sounds: [Sound; SOUNDS],
    sound: usize,
    pulses: [Pulse; PULSES],
    pulse: usize,
    leaps: u32,
}

impl Default for Shapes {
    fn default() -> Self {
        Self {
            rules: Rules::default(),
            sketch: Sketch::default(),
            salt: 0,
            seed: 0,
            made: None,
            time: 0.0,
            ahead: 0.0,
            count: [0; KINDS],
            shapes: [Shape::default(); MOST],
            now: [[[0.0; 2]; MOST_CORNERS]; MOST],
            corners: [[[0.0; 2]; MOST_CORNERS]; MOST],
            inside: [[0; MOST_CORNERS]; MOST],
            until: [0.0; MOST],
            met: [0; MOST],
            due: Vec::with_capacity(MOST_DUE),
            origins: [0; ORIGINS],
            origin: 0,
            hits: Vec::with_capacity(MOST_HITS),
            home: [Shape::default(); MOST],
            home_at: None,
            ways: [Ways::default(); MOST],
            way: None,
            moving: false,
            stirred: false,
            hand: None,
            sounds: [Sound::default(); SOUNDS],
            sound: 0,
            pulses: [Pulse::default(); PULSES],
            pulse: 0,
            leaps: 0,
        }
    }
}

/// The corner of `at` that is deepest beyond an edge with this normal, or the middle of the
/// two that are, as far as they lie beside it; and how far that is.
fn deepest(at: &[P], edge: [P; 2], out: P) -> (f64, P) {
    let far = |p: &P| dot(sub(*p, edge[0]), out);
    let least = at.iter().map(far).fold(f64::INFINITY, f64::min);
    let mut two = at.iter().filter(|p| far(p) < least + 0.002);
    let Some(a) = two.next() else { return (least, edge[0]) };
    let Some(b) = two.next() else { return (least, *a) };
    let along = sub(edge[1], edge[0]);
    let part = |p: &P| (dot(sub(*p, edge[0]), along) / dot(along, along)).clamp(0.0, 1.0);
    let mid = f64::midpoint(part(a), part(b));
    (least, add(add(edge[0], along, mid), out, least))
}

/// Of two shapes with corners, seen from the first one's edges.
fn from_edges(a: &[P], mid: P, b: &[P]) -> Contact {
    let mut best = Contact { gap: f64::NEG_INFINITY, dir: [1.0, 0.0], p: mid };
    for i in 0..a.len() {
        let edge = [a[i], a[(i + 1) % a.len()]];
        let along = sub(edge[1], edge[0]);
        let by = 1.0 / long(along).max(1e-12);
        let mut out = [along[1] * by, -along[0] * by];
        if dot(sub(edge[0], mid), out) < 0.0 {
            out = [-out[0], -out[1]];
        }
        let (gap, p) = deepest(b, edge, out);
        if gap > best.gap {
            best = Contact { gap, dir: out, p };
        }
    }
    best
}

/// Of a round thing and one with corners, from the latter.
fn round(a: &[P], mid: P, c: P, r: f64) -> Contact {
    let edges = from_edges(a, mid, &[c]);
    if edges.gap <= 0.0 {
        return Contact { gap: edges.gap - r, p: add(c, edges.dir, -r), ..edges };
    }
    // The nearest place on its outline.
    let mut best = (f64::INFINITY, a[0]);
    for i in 0..a.len() {
        let (p, along) = (a[i], sub(a[(i + 1) % a.len()], a[i]));
        let part = (dot(sub(c, p), along) / dot(along, along).max(1e-12)).clamp(0.0, 1.0);
        let near = add(p, along, part);
        let d = long(sub(c, near));
        if d < best.0 {
            best = (d, near);
        }
    }
    let dir = sub(c, best.1);
    Contact { gap: best.0 - r, dir: [dir[0] / best.0.max(1e-12), dir[1] / best.0.max(1e-12)], p: best.1 }
}

/// Moves shapes apart until none overlap and all are in the frame, as if they were round.
fn spread(p: &mut [P], r: &[f64], gap: f64) {
    for _ in 0..80 {
        let mut moved = false;
        for i in 0..p.len() {
            for j in i + 1..p.len() {
                let d = sub(p[j], p[i]);
                let (far, need) = (long(d), r[i] + r[j] + gap);
                if far >= need {
                    continue;
                }
                let n = if far > 1e-9 { [d[0] / far, d[1] / far] } else { [1.0, 0.0] };
                let by = (need - far) * 0.52;
                p[i] = add(p[i], n, -by);
                p[j] = add(p[j], n, by);
                moved = true;
            }
            let edge = r[i] + gap * 0.5;
            p[i] = [p[i][0].clamp(edge, WIDE - edge), p[i][1].clamp(edge, 1.0 - edge)];
        }
        if !moved {
            break;
        }
    }
}

impl Shapes {
    #[must_use]
    pub fn time(&self) -> f64 {
        self.time
    }
    /// Nothing moves any more, and nothing is still to be heard.
    #[must_use]
    pub fn still(&self) -> bool {
        !self.moving && self.hits.is_empty() && self.due.is_empty() && self.hand.is_none()
    }

    pub fn show(&self, s: &mut Scenery) {
        s.count = self.count;
        s.shapes = self.shapes;
        s.until = self.until;
        s.time = self.ahead;
        s.sounds = self.sounds;
        s.pulses = self.pulses;
        s.leaps = self.leaps;
        s.still = self.still();
        s.hand = self.hand.map(|h| h.0);
    }

    fn hash(&self, what: u64, n: i64) -> u64 {
        mix(mix(self.salt ^ what << 40) ^ n.cast_unsigned())
    }

    /// Another drawing. An edge that is moved over a corner is played by it; zones that are
    /// new or have another number begin with what is in them.
    pub fn set_sketch(&mut self, s: &Sketch) {
        let was = self.sketch.zone_count;
        self.sketch = *s;
        let new = if s.zone_count < was { u8::MAX } else { u8::MAX.checked_shl(u32::try_from(was).unwrap_or(8)).unwrap_or(0) };
        if new != 0 {
            self.look_around(new);
        }
    }

    /// Which of these zones the corners are in, without a sound.
    fn look_around(&mut self, zones: u8) {
        for i in numbers(self.count) {
            self.now[i] = corners(Kind::of(i), &self.shapes[i]);
            self.corners[i] = self.now[i];
            for k in 0..Kind::of(i).corners() {
                let now = self.within(self.corners[i][k]);
                self.inside[i][k] = self.inside[i][k] & !zones | now & zones;
            }
        }
    }
    fn within(&self, p: P) -> u8 {
        self.sketch.zones().iter().enumerate().fold(0, |m, (n, z)| m | u8::from(z.holds(p)) << n)
    }

    /// Goes on under other rules: the shapes stay where they are.
    pub fn carry(&mut self, w: &Rules, s: &Sketch, salt: u64) {
        self.reseed(w, salt);
        self.sketch = *s;
        self.look_around(u8::MAX);
        self.home_at = None;
    }

    fn reseed(&mut self, w: &Rules, salt: u64) {
        self.seed = w.seed;
        self.salt = mix(u64::from(w.seed) ^ if w.fresh { salt } else { 0 });
    }

    /// Everything stands still at once, unless it was moved by hand.
    pub fn hush(&mut self) {
        if self.stirred || !self.moving {
            return;
        }
        self.calm();
        self.forget();
    }

    /// What was to be heard no longer is, nor seen.
    fn forget(&mut self) {
        self.due.clear();
        self.hits.clear();
        self.until = [0.0; MOST];
        let now = self.time;
        self.sounds.iter_mut().filter(|s| s.t > now).for_each(|s| *s = Sound::default());
        self.pulses.iter_mut().filter(|p| p.to > now).for_each(|p| *p = Pulse::default());
    }

    fn calm(&mut self) {
        for s in &mut self.shapes {
            (s.v, s.spin) = ([0.0; 2], 0.0);
        }
        self.moving = false;
        self.stirred = false;
    }

    /// As it was before anything happened.
    pub fn clear(&mut self) {
        self.calm();
        self.time = 0.0;
        self.ahead = 0.0;
        self.forget();
        self.hand = None;
        self.made = None;
        self.wipe();
        self.leaps = self.leaps.wrapping_add(1);
    }

    fn wipe(&mut self) {
        self.sounds.fill(Sound::default());
        self.pulses.fill(Pulse::default());
    }

    // ---- shapes ------------------------------------------------------------

    /// Shapes as the rules want them. Returns whether they are others than before.
    fn measure(&mut self) -> bool {
        let w = self.rules;
        self.plot();
        let count = w.count.map(|n| n.min(EACH));
        let made = Made { salt: self.salt, count, size: w.size, sizes: self.sketch.sizes };
        if self.made == Some(made) {
            return false;
        }
        self.made = Some(made);
        self.home_at = None;
        let skew = sure(2f64.powf(4.0 * (0.5 - w.size.clamp(0.0, 1.0))));
        let from = unit(self.hash(1, 0));
        #[allow(clippy::cast_precision_loss)]
        for (i, s) in self.shapes.iter_mut().enumerate() {
            // Far from each other, and one more changes none.
            let n = i % EACH * KINDS + i / EACH;
            let u = (from + n as f64 * 0.618_033_988_75).fract();
            s.size = self.sketch.sizes[i].unwrap_or_else(|| sure(u.powf(skew)));
            s.r = (0.036 + 0.062 * s.size) * Kind::of(i).reach();
        }
        // Few are bigger, and many must still have room.
        let all: usize = count.iter().sum();
        let full: f64 = numbers(count).map(|i| self.shapes[i].r * self.shapes[i].r).sum();
        #[allow(clippy::cast_precision_loss)]
        let few = sure((9.0 / all.max(1) as f64).powf(0.2).clamp(0.8, 1.25));
        let by = few.min((0.11 / full.max(1e-9)).sqrt());
        self.shapes.iter_mut().for_each(|s| s.r *= by);

        // New ones appear where there is room for them.
        let was = std::mem::replace(&mut self.count, count);
        let new = numbers(count).filter(|i| i % EACH >= was[i / EACH]);
        if new.clone().next().is_some() {
            let at = self.arrangement(self.start_of(self.ahead));
            for i in new {
                let s = &mut self.shapes[i];
                (s.p, s.turn) = (at[i].p, at[i].turn);
                (s.v, s.spin) = if self.moving { (at[i].v, at[i].spin) } else { ([0.0; 2], 0.0) };
                (self.until[i], self.met[i]) = (0.0, 0);
            }
        }
        // Those that are gone have nothing to say.
        let there = |i: u8| usize::from(i) % EACH < count[usize::from(i) / EACH];
        self.due.retain(|d| there(d.shape));
        self.hand = self.hand.filter(|h| h.0 % EACH < count[h.0 / EACH]);
        self.look_around(u8::MAX);
        true
    }

    /// The beginning of the stretch `t` is in.
    fn start_of(&self, t: f64) -> f64 {
        let long = self.rules.stretch();
        (t / long + EPS).floor() * long
    }

    /// Where the shapes are, and where they are going, when a stretch begins at `t`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    fn arrangement(&self, t: f64) -> [Shape; MOST] {
        let n = if self.rules.repeat.is_some() { 0 } else { t.round() as i64 };
        let seed = self.hash(2, n);
        let mut all = self.shapes;
        let (mut p, mut r, mut count) = ([[0.0; 2]; MOST], [0.0; MOST], 0);
        for i in numbers(self.count) {
            let dice = |k: u64| unit(mix(seed ^ (i as u64 * 8 + k)));
            r[count] = all[i].r;
            p[count] = [r[count] + (WIDE - 2.0 * r[count]) * dice(0), r[count] + (1.0 - 2.0 * r[count]) * dice(1)];
            count += 1;
            let way = TAU * dice(2);
            let fast = CRUISE * self.rules.speed() * self.ways[i].pace;
            all[i].v = [fast * sure(way.cos()), fast * sure(way.sin())];
            all[i].turn = TAU * dice(3);
            all[i].spin = if dice(4) < 0.5 { 1.0 } else { -1.0 } * self.whirl(i);
        }
        spread(&mut p[..count], &r[..count], 0.02);
        for (i, p) in numbers(self.count).zip(p) {
            all[i].p = p;
        }
        all
    }

    fn whirl(&self, i: usize) -> f64 {
        WHIRL * self.rules.spin.clamp(0.0, 1.0) * self.rules.speed() * self.ways[i].whirl
    }

    /// Every shape to its place at the beginning of a stretch.
    fn lay(&mut self, t: f64) {
        let at = if self.home_at == Some(t) { self.home } else { self.arrangement(t) };
        for i in numbers(self.count) {
            if self.hand.is_none_or(|h| h.0 != i) {
                self.shapes[i] = at[i];
                (self.met[i], self.until[i]) = (0, 0.0);
            }
        }
        self.look_around(u8::MAX);
        self.origin = 0;
        self.leaps = self.leaps.wrapping_add(1);
    }

    /// What makes each of them different.
    #[allow(clippy::cast_possible_wrap)]
    fn plot(&mut self) {
        let what = Some((self.salt, self.rules.repeat));
        if self.way == what {
            return;
        }
        self.way = what;
        for i in 0..MOST {
            let dice = |k: usize| unit(self.hash(3, (i * 8 + k) as i64));
            // Whole numbers: it bends as before when everything begins again.
            let often = if self.rules.repeat.is_some() { 1.0 } else { 2.0 + (dice(2) * 4.0).floor() };
            self.ways[i] = Ways { pace: 0.75 + 0.5 * dice(0), whirl: 0.6 + 0.8 * dice(1), bend: [often, dice(3)] };
        }
    }

    // ---- how they move -----------------------------------------------------

    /// One step, from [`Self::ahead`] on.
    fn step(&mut self, open: bool) {
        let w = self.rules;
        let from = self.ahead;
        // Steps end at multiples of their length, whatever was before.
        let h = w.step();
        let to = ((from / h + EPS).floor() + 1.0) * h;
        let end = if open { self.start_of(from) + w.stretch() } else { f64::INFINITY };
        let last = (w.stretch() / 4.0).max((w.stretch() / 2.0).min(8.0));
        // How much they heed where they have to be.
        let homing = if open { ease((from - (end - last)) / (last * 0.6)) } else { 0.0 };
        if homing > 0.0 && self.home_at != Some(end) {
            self.home = self.arrangement(end);
            self.home_at = Some(end);
        }
        self.steer(from, to - from, open, homing, end);
        for i in numbers(self.count) {
            let s = &mut self.shapes[i];
            // One that waits goes on from there.
            let h = to - from.max(self.until[i]);
            if h > 0.0 {
                s.p = add(s.p, s.v, h);
                s.turn += s.spin * h;
            }
            self.now[i] = corners(Kind::of(i), &self.shapes[i]);
        }
        self.collide(from, to, end);
        self.frame(from, to, end);
        let first = self.hits.len();
        self.pass(from, to, end);
        self.speak(to, end);
        self.hits[first..].sort_unstable_by(|a, b| a.t.total_cmp(&b.t).then(b.size.total_cmp(&a.size)).then(a.corner.cmp(&b.corner)));
        self.ahead = to;
        if open && to >= end - EPS {
            self.lay(end);
        }
    }

    /// Every shape keeps its own speed, whatever has hit it.
    fn steer(&mut self, t: f64, h: f64, open: bool, homing: f64, end: f64) {
        let w = self.rules;
        let speed = w.speed();
        let round = w.repeat.map_or(64.0, |n| f64::from(n.max(2)));
        let soon = 1.0 - sure((-h * 0.7 * speed).exp());
        let calm = sure((-h / CALM).exp());
        for i in numbers(self.count) {
            if let Some((_, to)) = self.hand.filter(|n| n.0 == i) {
                let s = &mut self.shapes[i];
                let v = sub(to, s.p);
                let by = (1.0 / h).min(3.0 / long(v).max(1e-9));
                s.v = [v[0] * by, v[1] * by];
                s.spin *= calm;
                self.until[i] = 0.0;
                continue;
            }
            if self.until[i] > t {
                continue;
            }
            let whirl = self.whirl(i);
            let (ways, home, s) = (self.ways[i], self.home[i], &mut self.shapes[i]);
            if !open {
                s.v = [s.v[0] * calm, s.v[1] * calm];
                s.spin *= calm;
                continue;
            }
            let cruise = CRUISE * speed * ways.pace;
            let fast = long(s.v);
            let mut v = if fast > 1e-6 { s.v } else { home.v };
            let round = TAU * (ways.bend[0] * t / round + ways.bend[1]);
            let bend = w.bend.clamp(0.0, 1.0) * 1.3 * speed * h * sure(round.sin());
            v = add(v, [-v[1], v[0]], bend);
            let by = 1.0 + (cruise / long(v).max(1e-6) - 1.0) * soon;
            v = [v[0] * by, v[1] * by];
            let way = if s.spin < 0.0 { -1.0 } else { 1.0 };
            let mut spin = s.spin + (way * whirl - s.spin) * soon;
            if homing > 0.0 {
                // To its place, and in the direction it leaves it in.
                let left = (end - t).max(h);
                let off = sub(add(home.p, home.v, -0.6 * left), s.p);
                let to = add([home.v[0] * 0.6, home.v[1] * 0.6], off, 1.0 / left);
                let by = (2.2 * CRUISE * speed.max(0.6) / long(to).max(1e-9)).min(1.0) * homing;
                v = add([v[0] * (1.0 - homing), v[1] * (1.0 - homing)], to, by);
                let off = home.turn - s.turn;
                let off = off - TAU * (off / TAU).round();
                spin += (off / left - spin) * homing;
            }
            (s.v, s.spin) = (v, spin);
        }
    }

    /// How two shapes touch, if they are near enough to.
    fn contact(&self, i: usize, j: usize) -> Option<Contact> {
        let (a, b) = (&self.shapes[i], &self.shapes[j]);
        let d = sub(b.p, a.p);
        let near = a.r + b.r + APART;
        if d[0].abs().max(d[1].abs()) > near {
            return None;
        }
        let far = long(d);
        if far > near {
            return None;
        }
        let (ka, kb) = (Kind::of(i), Kind::of(j));
        let (pa, pb) = (&self.now[i][..ka.corners()], &self.now[j][..kb.corners()]);
        let turned = |c: Contact| Contact { dir: [-c.dir[0], -c.dir[1]], ..c };
        Some(match (ka == Kind::Circle, kb == Kind::Circle) {
            (true, true) => {
                let dir = if far > 1e-9 { [d[0] / far, d[1] / far] } else { [1.0, 0.0] };
                Contact { gap: far - a.r - b.r, dir, p: add(a.p, dir, a.r) }
            }
            (true, false) => turned(round(pb, b.p, a.p, a.r)),
            (false, true) => round(pa, a.p, b.p, b.r),
            (false, false) => {
                let (x, y) = (from_edges(pa, a.p, pb), from_edges(pb, b.p, pa));
                if x.gap >= y.gap { x } else { turned(y) }
            }
        })
    }

    /// Shapes off each other. The heavier one gives way less, and a hand not at all, nor one
    /// that waits.
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    fn collide(&mut self, from: f64, to: f64, end: f64) {
        let seed = self.hash(4, (from * 32.0).round() as i64);
        for i in numbers(self.count) {
            for j in numbers(self.count).filter(|j| *j > i) {
                let c = self.contact(i, j).filter(|c| c.gap < APART);
                let Some(c) = c else {
                    self.met[i] &= !(1 << j);
                    continue;
                };
                if c.gap >= 0.0 {
                    continue;
                }
                let fixed = |k: usize| self.until[k] > from || self.hand.is_some_and(|h| h.0 == k);
                let light = |k: usize| if fixed(k) { 0.0 } else { 1.0 / (self.shapes[k].r * self.shapes[k].r) };
                let (ma, mb) = (light(i), light(j));
                if ma + mb <= 0.0 {
                    continue;
                }
                let (a, b) = (self.shapes[i], self.shapes[j]);
                let still = |k: usize, v: P| if self.until[k] > from { [0.0; 2] } else { v };
                let (ra, rb) = (sub(c.p, a.p), sub(c.p, b.p));
                let at = |v: P, spin: f64, r: P| add(v, [-r[1], r[0]], spin);
                let va = at(still(i, a.v), if fixed(i) { 0.0 } else { a.spin }, ra);
                let vb = at(still(j, b.v), if fixed(j) { 0.0 } else { b.spin }, rb);
                let blow = dot(sub(va, vb), c.dir);
                if blow > 0.0 {
                    let (la, lb) = (cross(ra, c.dir), cross(rb, c.dir));
                    // A disc's, more or less.
                    let (ia, ib) = (ma * 2.2 / (a.r * a.r), mb * 2.2 / (b.r * b.r));
                    let push = 1.95 * blow / (ma + mb + la * la * ia + lb * lb * ib);
                    let (x, y) = (&mut self.shapes[i], push);
                    x.v = add(x.v, c.dir, -y * ma);
                    x.spin -= la * ia * y;
                    let x = &mut self.shapes[j];
                    x.v = add(x.v, c.dir, y * mb);
                    x.spin += lb * ib * y;
                    self.slow(i);
                    self.slow(j);
                }
                self.shift(i, c.dir, c.gap * ma / (ma + mb));
                self.shift(j, c.dir, -c.gap * mb / (ma + mb));
                if blow > NUDGE && self.met[i] & 1 << j == 0 {
                    self.met[i] |= 1 << j;
                    if self.rules.hits != Hits::Never {
                        let t = from + (to - from) * (1.0 + c.gap / (blow * (to - from))).clamp(0.0, 1.0);
                        self.knock(&[i, j], t, blow, mix(seed ^ (i * MOST + j) as u64), end);
                    }
                }
            }
        }
    }

    fn shift(&mut self, i: usize, dir: P, by: f64) {
        self.shapes[i].p = add(self.shapes[i].p, dir, by);
        self.now[i].iter_mut().for_each(|p| *p = add(*p, dir, by));
    }

    /// No faster than anybody could follow.
    fn slow(&mut self, i: usize) {
        let most = 5.0 * CRUISE * self.rules.speed().max(1.0);
        let s = &mut self.shapes[i];
        let by = (most / long(s.v).max(1e-9)).min(1.0);
        s.v = [s.v[0] * by, s.v[1] * by];
        let most = 1.5 * WHIRL * self.rules.speed().max(1.0);
        s.spin = s.spin.clamp(-most, most);
    }

    /// A hit that is to be heard: who is in it waits for its time.
    #[allow(clippy::cast_possible_truncation)]
    fn knock(&mut self, who: &[usize], t: f64, blow: f64, seed: u64, end: f64) {
        let due = self.rules.due(t);
        if due >= end - EPS || unit(seed) >= self.rules.chance {
            return;
        }
        let loud = (0.15 + 0.85 * sure((blow / (3.2 * CRUISE * self.rules.speed())).powf(0.7))).clamp(0.0, 1.0);
        let dice = unit(mix(seed));
        for &i in who {
            if self.hand.is_none_or(|h| h.0 != i) {
                self.until[i] = self.until[i].max(due);
            }
            let d = Due { t: due, shape: i as u8, corner: 0, octave: 0, channel: 0, loud, dice, hops: 0, origin: 0, seen: true };
            if self.expect(d) {
                self.log(Sound { t: due, since: due, p: self.shapes[i].p, loud, shape: i as u8, corner: NONE, ..Sound::default() });
            }
        }
    }

    /// Off the frame.
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    fn frame(&mut self, from: f64, to: f64, end: f64) {
        let seed = self.hash(5, (from * 32.0).round() as i64);
        for i in numbers(self.count) {
            let kind = Kind::of(i);
            for (side, dir, edge) in [(0, [-1.0, 0.0], 0.0), (1, [0.0, -1.0], 0.0), (2, [1.0, 0.0], WIDE), (3, [0.0, 1.0], 1.0)] {
                let s = self.shapes[i];
                let bit = 1u64 << (MOST + side);
                let ahead = dot(s.p, dir) + s.r - edge;
                if ahead < -APART {
                    self.met[i] &= !bit;
                    continue;
                }
                let c = if kind == Kind::Circle {
                    (-ahead, add(s.p, dir, s.r))
                } else {
                    let at = self.now[i];
                    let wall = [[dir[0] * edge, dir[1] * edge], [dir[0] * edge - dir[1], dir[1] * edge + dir[0]]];
                    let back = [-dir[0], -dir[1]];
                    // The wall is long: the middle of two corners counts wherever they are.
                    let far = |p: &P| dot(sub(*p, wall[0]), back);
                    let least = at[..kind.corners()].iter().map(far).fold(f64::INFINITY, f64::min);
                    let (sum, n) = at[..kind.corners()]
                        .iter()
                        .filter(|p| far(p) < least + 0.002)
                        .fold(([0.0; 2], 0.0), |(sum, n), p| (add(sum, *p, 1.0), n + 1.0));
                    (least, [sum[0] / n, sum[1] / n])
                };
                if c.0 > APART {
                    self.met[i] &= !bit;
                }
                if c.0 >= 0.0 {
                    continue;
                }
                self.shift(i, dir, c.0);
                if self.until[i] > from {
                    continue;
                }
                let r = sub(c.1, s.p);
                let blow = dot(add(s.v, [-r[1], r[0]], s.spin), dir);
                if blow > 0.0 {
                    let l = cross(r, dir);
                    let light = 2.2 / (s.r * s.r);
                    let push = 1.95 * blow / (1.0 + l * l * light);
                    let x = &mut self.shapes[i];
                    x.v = add(x.v, dir, -push);
                    x.spin -= l * light * push;
                    self.slow(i);
                }
                if blow > NUDGE && self.met[i] & bit == 0 {
                    self.met[i] |= bit;
                    if self.rules.hits == Hits::All {
                        let t = from + (to - from) * (1.0 + c.0 / (blow * (to - from))).clamp(0.0, 1.0);
                        self.knock(&[i], t, blow, mix(seed ^ (i * 4 + side) as u64), end);
                    }
                }
            }
        }
    }

    // ---- what is heard -----------------------------------------------------

    /// Corners that have crossed the edge of a zone.
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    fn pass(&mut self, from: f64, to: f64, end: f64) {
        let w = self.rules;
        let seed = self.hash(6, (from * 32.0).round() as i64);
        for i in numbers(self.count) {
            let kind = Kind::of(i);
            for k in 0..kind.corners() {
                let b = self.now[i][k];
                let a = std::mem::replace(&mut self.corners[i][k], b);
                let inside = self.within(b);
                let mut other = inside ^ std::mem::replace(&mut self.inside[i][k], inside);
                while other != 0 {
                    let n = other.trailing_zeros() as usize;
                    other &= other - 1;
                    let z = self.sketch.zones[n];
                    let inwards = inside >> n & 1 == 1;
                    if matches!((z.plays, inwards), (Edge::In, false) | (Edge::Out, true)) {
                        continue;
                    }
                    let (u, side) = z.crossing(a, b, inwards);
                    let t = from + (to - from) * u;
                    let due = w.due(t);
                    let seed = mix(seed ^ ((i * MOST_CORNERS + k) * 32 + n * 2 + usize::from(inwards)) as u64);
                    // What would be heard in the next stretch would be missing after a jump.
                    if due >= end - EPS || unit(seed) >= w.chance {
                        continue;
                    }
                    let p = add(a, sub(b, a), u);
                    let loud = 0.08 + 0.92 * (1.0 - p[1]).clamp(0.0, 1.0);
                    let (shape, corner) = (i as u8, k as u8);
                    let d = Due { t: due, shape, corner, octave: z.octave, channel: z.channel, loud, dice: unit(mix(seed)), hops: 0, origin: 0, seen: true };
                    if self.expect(d) {
                        self.log(Sound { t: due, since: t, p, loud, shape, corner, zone: n as u8, side });
                    }
                }
            }
        }
    }

    fn expect(&mut self, d: Due) -> bool {
        let ok = self.due.len() < MOST_DUE;
        if ok {
            self.due.push(d);
        }
        ok
    }

    /// What is due before `to` is played, and goes on along the lines.
    fn speak(&mut self, to: f64, end: f64) {
        loop {
            // In time, or a pulse would come after what it sets off.
            let next = (0..self.due.len()).filter(|n| self.due[*n].t < to - EPS).min_by(|a, b| {
                let (a, b) = (&self.due[*a], &self.due[*b]);
                a.t.total_cmp(&b.t).then((a.shape, a.corner, a.hops).cmp(&(b.shape, b.corner, b.hops)))
            });
            let Some(n) = next else { return };
            let d = self.due.swap_remove(n);
            let i = usize::from(d.shape);
            if self.hits.len() < MOST_HITS {
                self.hits.push(self.hit(&d, false));
            }
            if !d.seen {
                let p = self.now[i][usize::from(d.corner)];
                self.log(Sound { t: d.t, since: d.t, p, loud: d.loud, shape: d.shape, corner: d.corner, ..Sound::default() });
            }
            self.pass_on(&d, end);
        }
    }

    fn hit(&self, d: &Due, by_hand: bool) -> Hit {
        let size = self.shapes[usize::from(d.shape)].size;
        Hit { t: d.t, size, shape: d.shape, corner: d.corner, loud: d.loud, dice: d.dice, octave: d.octave, channel: d.channel, by_hand }
    }

    /// Pulses to all it is linked with that this note has not been to yet.
    #[allow(clippy::cast_possible_truncation)]
    fn pass_on(&mut self, d: &Due, end: f64) {
        let w = self.rules;
        let loud = d.loud * w.strength.clamp(0.0, 1.0);
        if w.answer == Answer::Never || w.answer == Answer::Next && d.hops > 0 || loud < FAINT {
            return;
        }
        let origin = if d.hops == 0 {
            self.origin = (self.origin + 1) % ORIGINS;
            self.origins[self.origin] = 1 << d.shape;
            self.origin
        } else {
            usize::from(d.origin)
        };
        for n in 0..self.sketch.link_count {
            let [a, b] = self.sketch.links[n];
            let other = if a == d.shape { b } else if b == d.shape { a } else { continue };
            let i = usize::from(other);
            if self.origins[origin] >> other & 1 == 1 || i % EACH >= self.count[i / EACH] {
                continue;
            }
            let far = long(sub(self.shapes[i].p, self.shapes[usize::from(d.shape)].p));
            let t = w.due(d.t + (far * LINE / w.pace.clamp(0.1, 10.0)).max(0.03));
            if t >= end - EPS {
                continue;
            }
            self.origins[origin] |= 1 << other;
            let corner = d.corner % Kind::of(i).corners() as u8;
            let dice = unit(mix(d.dice.to_bits() ^ u64::from(other)));
            if self.expect(Due { t, shape: other, corner, octave: 0, channel: 0, loud, dice, hops: d.hops + 1, origin: origin as u8, seen: false }) {
                self.pulses[self.pulse] = Pulse { from: d.t, to: t, a: d.shape, b: other, loud };
                self.pulse = (self.pulse + 1) % PULSES;
            }
        }
    }

    fn log(&mut self, s: Sound) {
        self.sounds[self.sound] = s;
        self.sound = (self.sound + 1) % SOUNDS;
    }

    // ---- by hand -----------------------------------------------------------

    /// What was done by hand since the last block.
    #[allow(clippy::cast_possible_truncation)]
    pub fn touch(&mut self, w: &Rules, what: Touch) {
        self.idle(w);
        let count = self.count;
        let there = |i: usize| i < MOST && i % EACH < count[i / EACH];
        match what {
            Touch::Tap(i) if there(i) => {
                let d = Due { t: self.time, shape: i as u8, corner: 0, octave: 0, channel: 0, loud: 0.8, dice: 0.8, hops: 0, origin: 0, seen: true };
                if self.hits.len() < MOST_HITS {
                    self.hits.insert(0, self.hit(&d, true));
                }
                self.log(Sound { t: d.t, since: d.t, p: self.shapes[i].p, loud: 0.8, shape: i as u8, corner: NONE, ..Sound::default() });
                let end = if self.moving && !self.stirred { self.start_of(self.ahead) + self.rules.stretch() } else { f64::INFINITY };
                self.pass_on(&d, end);
                return;
            }
            Touch::Carry { shape, to } if there(shape) => {
                let r = self.shapes[shape].r;
                self.hand = Some((shape, [to[0].clamp(r, WIDE - r), to[1].clamp(r, 1.0 - r)]));
            }
            Touch::LetGo => {
                let Some((i, _)) = self.hand.take() else { return };
                let v = &mut self.shapes[i].v;
                let by = (FLING / long(*v).max(1e-9)).min(1.0);
                *v = [v[0] * by, v[1] * by];
            }
            _ => return,
        }
        if !self.moving {
            self.stirred = true;
        }
        self.moving = true;
    }

    // ---- time --------------------------------------------------------------

    /// While nothing runs: the shapes there are to be, at rest.
    pub fn idle(&mut self, w: &Rules) {
        let new = self.made.is_none();
        let other = new || (w.seed != self.seed && !w.fresh);
        self.rules = *w;
        if other {
            self.reseed(w, 0);
        }
        let changed = self.measure();
        if !self.moving {
            // Nobody hears an edge that is moved while nothing runs.
            self.look_around(u8::MAX);
        }
        if !changed {
            return;
        }
        if other {
            self.wipe();
            self.lay(self.start_of(self.ahead));
            self.calm();
        } else if !self.moving {
            let (mut p, mut r, mut n) = ([[0.0; 2]; MOST], [0.0; MOST], 0);
            for i in numbers(self.count) {
                (p[n], r[n]) = (self.shapes[i].p, self.shapes[i].r);
                n += 1;
            }
            spread(&mut p[..n], &r[..n], 0.004);
            for (i, p) in numbers(self.count).zip(p) {
                self.shapes[i].p = p;
            }
            self.look_around(u8::MAX);
            self.leaps = self.leaps.wrapping_add(1);
        }
    }

    /// To `t` in the song: everything is where it would be.
    pub fn seek(&mut self, w: &Rules, t: f64, salt: u64) {
        self.rules = *w;
        self.reseed(w, salt);
        self.measure();
        self.home_at = None;
        self.ahead = self.start_of(t);
        self.time = self.ahead;
        self.forget();
        self.wipe();
        self.hand = None;
        self.lay(self.ahead);
        while self.ahead < t - EPS {
            self.step(true);
            self.hits.retain(|h| h.t >= t - EPS);
        }
        // What was heard on the way there is over.
        self.sounds.iter_mut().filter(|s| s.t < t - EPS).for_each(|s| *s = Sound::default());
        self.pulses.iter_mut().filter(|p| p.to < t - EPS).for_each(|p| *p = Pulse::default());
        self.time = t;
        self.moving = true;
        self.stirred = false;
        self.leaps = self.leaps.wrapping_add(1);
    }

    /// From where the last call ended to `to`; what is to be played goes to `out`, in order.
    /// When it is not `open`, what still moves goes on until it lies still.
    pub fn run(&mut self, w: &Rules, open: bool, to: f64, out: &mut Vec<Hit>) {
        if open && w.seed != self.seed && !w.fresh {
            self.seek(w, self.time, 0);
        }
        self.rules = *w;
        self.measure();
        if open {
            self.moving = true;
            self.stirred = false;
        }
        while self.ahead < to - EPS {
            self.step(open);
        }
        let now = self.hits.iter().take_while(|h| h.t < to - EPS).count();
        for h in self.hits.drain(..now) {
            if out.len() < out.capacity() {
                out.push(Hit { t: h.t.max(self.time), ..h });
            }
        }
        self.time = to;
        if !open && self.due.is_empty() && self.hand.is_none() {
            let moves = |i: usize| long(self.shapes[i].v) > STILL || self.shapes[i].spin.abs() > 0.02;
            if !numbers(self.count).any(moves) {
                self.calm();
            }
        }
    }
}
