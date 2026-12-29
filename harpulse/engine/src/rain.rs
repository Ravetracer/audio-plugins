//! Rain: drops fall from taps, bounce off strings and play them.
//!
//! The field is 1 wide and [`HEIGHT`] high, y down. Time is in quarter notes,
//! so the picture is the same at every tempo. Between two contacts a drop is on
//! a parabola, and what it meets next is solved for rather than searched in
//! steps: hits have no error that depends on the block size. Drops never meet
//! each other, and what is random about one (its wind, whether it falls) comes
//! from its tap and number. So a drop's way depends on nothing but when it fell,
//! and after a jump in the song the ones that would be in the air can be worked
//! out: the same place always plays the same.
//!
//! Nothing here allocates once a [`Rain`] exists.

/// The field's height, in parts of its width.
pub const HEIGHT: f64 = 0.77;
/// How near a drop's middle gets to a string's.
pub const RADIUS: f64 = 0.0085;
pub const MAX_TAPS: usize = 16;
pub const MAX_LINES: usize = 64;
pub const MAX_DROPS: usize = 192;
/// The shortest and the longest string: the highest and the lowest note.
pub const SHORTEST: f64 = 0.04;
pub const LONGEST: f64 = 0.46;
/// How low a tap can hang.
pub const LOWEST_TAP: f64 = 0.6;
/// The most a tap lets fall in a quarter note.
pub const FASTEST: u8 = 16;

/// A drop is gone after this many beats, wherever it is.
const LIFE: f64 = 32.0;
/// Falls the whole field in two beats.
const GRAVITY: f64 = 2.0 * HEIGHT / 4.0;
/// Sideways, at full wind.
const WIND: f64 = 0.25;
/// Down the field in a beat, at full push.
const PUSH: f64 = HEIGHT;
/// A drop that would leave a string slower than this slides along it.
const REST: f64 = 0.025;
/// A slower hit makes no sound.
const QUIET: f64 = 0.02;
/// Hits at this speed are the loudest: a fall down the whole field.
const LOUD: f64 = 0.77;
/// Rounding allowance for a note right where a block ends, at both ends of a
/// block alike: what is on the grid at a block's start belongs to that block.
const EPS: f64 = 1e-6;
/// Contacts worked out for one jump in the song, at most.
const BUDGET: usize = 6000;
/// And of one drop: it has long been lying in some corner.
const CONTACTS: u32 = 400;
/// Contacts remembered for the picture.
const SPLASHES: usize = 64;
/// What is left of a hit that is too little to make another string sound.
const FAINT: f64 = 0.1;

type V = [f64; 2];

fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn add(a: V, b: V, by: f64) -> V {
    [a[0] + b[0] * by, a[1] + b[1] * by]
}

/// Where drops start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tap {
    pub on: bool,
    pub x: f64,
    pub y: f64,
    /// This many drops in this many beats.
    pub drops: u8,
    pub beats: u8,
    /// Later than the beat by this part of the time between two drops.
    pub late: f64,
    /// Speed at the start, 0..1, and its direction in degrees, right of down.
    pub push: f64,
    pub aim: f64,
    /// Only the first `plays` of every `of` drops fall.
    pub plays: u8,
    pub of: u8,
    /// 0..1.
    pub chance: f64,
    /// Channel of what its drops play, 1..=16, or 0 for the string's own.
    pub channel: u8,
    pub locked: bool,
}

impl Default for Tap {
    fn default() -> Self {
        Self {
            on: true,
            x: 0.5,
            y: 0.0,
            drops: 1,
            beats: 1,
            late: 0.0,
            push: 0.0,
            aim: 0.0,
            plays: 1,
            of: 1,
            chance: 1.0,
            channel: 0,
            locked: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sound {
    #[default]
    On,
    /// Drops bounce, nothing plays.
    Silent,
    /// Drops fall through.
    Open,
}

/// A string, or a bar: the same thing drawn differently.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// Its middle.
    pub x: f64,
    pub y: f64,
    pub length: f64,
    /// Degrees, clockwise from level, -90..90.
    pub angle: f64,
    pub sound: Sound,
    /// Always this key, instead of the one its length gives.
    pub key: Option<u8>,
    /// Plays for the first `plays` of every `of` drops of a tap.
    pub plays: u8,
    pub of: u8,
    /// 1..=16.
    pub channel: u8,
    pub locked: bool,
}

impl Default for Line {
    fn default() -> Self {
        Self {
            x: 0.5,
            y: 0.4,
            length: 0.15,
            angle: 0.0,
            sound: Sound::On,
            key: None,
            plays: 1,
            of: 1,
            channel: 1,
            locked: false,
        }
    }
}

impl Line {
    /// Along the string.
    #[must_use]
    pub fn along(&self) -> [f64; 2] {
        let (s, c) = self.angle.to_radians().sin_cos();
        [c, s]
    }
    #[must_use]
    pub fn ends(&self) -> [[f64; 2]; 2] {
        let (d, h) = (self.along(), self.length / 2.0);
        [add([self.x, self.y], d, -h), add([self.x, self.y], d, h)]
    }
    /// The string between two points.
    pub fn span(&mut self, a: [f64; 2], b: [f64; 2]) {
        let (a, b) = if (b[0], b[1]) < (a[0], a[1]) { (b, a) } else { (a, b) };
        let d = [b[0] - a[0], b[1] - a[1]];
        self.x = f64::midpoint(a[0], b[0]);
        self.y = f64::midpoint(a[1], b[1]);
        self.length = d[0].hypot(d[1]);
        self.angle = if self.length > 0.0 { d[1].atan2(d[0]).to_degrees() } else { 0.0 };
    }
}

/// What stands in the field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// What is random about the drops comes from this.
    pub seed: u32,
    pub taps: [Tap; MAX_TAPS],
    pub tap_count: usize,
    pub lines: [Line; MAX_LINES],
    pub line_count: usize,
}

impl Default for Layout {
    fn default() -> Self {
        Self::new(&[], &[])
    }
}

/// In range, and no finer than anyone could set it: files stay readable.
fn within(v: f64, lo: f64, hi: f64, or: f64) -> f64 {
    if v.is_finite() { ((v * 1e4).round() / 1e4).clamp(lo, hi) } else { or }
}

impl Layout {
    /// These taps and strings, as many as there is room for, each put right.
    #[must_use]
    pub fn new(taps: &[Tap], lines: &[Line]) -> Self {
        let mut l = Self {
            seed: 0,
            taps: [Tap::default(); MAX_TAPS],
            tap_count: 0,
            lines: [Line::default(); MAX_LINES],
            line_count: 0,
        };
        for t in taps {
            l.add_tap(*t);
        }
        for s in lines {
            l.add_line(*s);
        }
        l
    }
    #[must_use]
    pub fn taps(&self) -> &[Tap] {
        &self.taps[..self.tap_count]
    }
    #[must_use]
    pub fn lines(&self) -> &[Line] {
        &self.lines[..self.line_count]
    }

    pub fn add_tap(&mut self, t: Tap) -> Option<usize> {
        let n = self.tap_count;
        *self.taps.get_mut(n)? = t;
        self.tap_count += 1;
        self.tidy();
        Some(n)
    }
    pub fn add_line(&mut self, s: Line) -> Option<usize> {
        let n = self.line_count;
        *self.lines.get_mut(n)? = s;
        self.line_count += 1;
        self.tidy();
        Some(n)
    }
    pub fn remove_tap(&mut self, n: usize) {
        if n < self.tap_count {
            self.taps.copy_within(n + 1..self.tap_count, n);
            self.tap_count -= 1;
            // Two layouts that look the same are the same.
            self.taps[self.tap_count] = Tap::default();
        }
    }
    pub fn remove_line(&mut self, n: usize) {
        if n < self.line_count {
            self.lines.copy_within(n + 1..self.line_count, n);
            self.line_count -= 1;
            self.lines[self.line_count] = Line::default();
        }
    }

    /// Everything into its range.
    pub fn tidy(&mut self) {
        for t in &mut self.taps[..self.tap_count] {
            t.x = within(t.x, 0.0, 1.0, 0.5);
            t.y = within(t.y, 0.0, LOWEST_TAP, 0.0);
            t.beats = t.beats.clamp(1, 64);
            t.drops = t.drops.clamp(1, t.beats.saturating_mul(FASTEST).min(64));
            t.late = within(t.late, 0.0, 1.0, 0.0);
            t.push = within(t.push, 0.0, 1.0, 0.0);
            t.aim = within(t.aim, -90.0, 90.0, 0.0);
            t.of = t.of.clamp(1, 16);
            t.plays = t.plays.clamp(1, t.of);
            t.chance = within(t.chance, 0.0, 1.0, 1.0);
            t.channel = t.channel.min(16);
        }
        for s in &mut self.lines[..self.line_count] {
            s.x = within(s.x, 0.0, 1.0, 0.5);
            s.y = within(s.y, 0.0, HEIGHT, 0.4);
            s.length = within(s.length, SHORTEST, LONGEST, 0.15);
            s.angle = if s.angle.is_finite() { (s.angle % 180.0 * 1e2).round() / 1e2 } else { 0.0 };
            while s.angle >= 90.0 {
                s.angle -= 180.0;
            }
            while s.angle < -90.0 {
                s.angle += 180.0;
            }
            s.key = s.key.map(|k| k.min(127));
            s.of = s.of.clamp(1, 16);
            s.plays = s.plays.clamp(1, s.of);
            s.channel = s.channel.clamp(1, 16);
        }
    }
}

/// The notes strings can have, from the lowest up.
#[derive(Clone, Copy, Debug)]
pub struct Ladder {
    keys: [u8; crate::MAX_NOTES],
    count: usize,
}

impl Ladder {
    /// Of a harp's pitches, which start over at the top.
    #[must_use]
    pub fn new(pitches: &[u8; crate::MAX_NOTES]) -> Self {
        let set = pitches.iter().fold(0u128, |m, k| m | 1 << (k & 127));
        let mut l = Self { keys: [0; crate::MAX_NOTES], count: 0 };
        for k in 0..128u8 {
            if set & (1 << k) != 0 && l.count < l.keys.len() {
                l.keys[l.count] = k;
                l.count += 1;
            }
        }
        l
    }
    #[must_use]
    pub fn keys(&self) -> &[u8] {
        &self.keys[..self.count]
    }
    /// The key of a string of this length.
    #[must_use]
    pub fn key(&self, length: f64) -> u8 {
        self.at(1.0 - (length.clamp(SHORTEST, LONGEST) / SHORTEST).ln() / (LONGEST / SHORTEST).ln())
    }
    /// The key at a place from the lowest, 0, to the highest, 1.
    #[must_use]
    pub fn at(&self, u: f64) -> u8 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
        let i = (u.max(0.0) * self.count.saturating_sub(1) as f64).round() as usize;
        self.keys[i.min(self.count.saturating_sub(1))]
    }
    /// The length in the middle of those with the `i`th key.
    #[must_use]
    pub fn length(&self, i: usize) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let u = i as f64 / self.count.saturating_sub(1).max(1) as f64;
        SHORTEST * (LONGEST / SHORTEST).powf(1.0 - u.min(1.0))
    }
}

/// When a string answers one that was hit and that it crosses or touches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    #[default]
    Never,
    AtOnce,
    /// After [`Resonance::time`].
    Later,
    /// The longest possible string after [`Resonance::time`], a shorter one as
    /// much sooner as it is shorter.
    ByLength,
}

/// How a hit is passed on, from string to string.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Resonance {
    pub answer: Answer,
    /// In beats.
    pub time: f64,
    /// What is left of a hit after every step, 0..1.
    pub strength: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    /// 1 falls the whole field in two beats.
    pub gravity: f64,
    /// Degrees, right of down.
    pub tilt: f64,
    /// 0..1.
    pub wind: f64,
    pub bounce: f64,
    /// How far notes move to the grid, 0..1.
    pub quantize: f64,
    /// In beats. None is a sixteenth, or for a tap that is faster its own pace:
    /// on a coarser grid several of its drops would sound as one.
    pub grid: Option<f64>,
    /// Other winds and chances at every start.
    pub fresh: bool,
    pub resonance: Resonance,
}

impl Default for Weather {
    fn default() -> Self {
        Self { gravity: 1.0, tilt: 0.0, wind: 0.0, bounce: 0.6, quantize: 1.0, grid: None, fresh: false, resonance: Resonance::default() }
    }
}

/// A piece of a drop's way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Path {
    pub t: f64,
    pub p: [f64; 2],
    pub v: [f64; 2],
    pub a: [f64; 2],
}

impl Path {
    #[must_use]
    pub fn at(&self, t: f64) -> [f64; 2] {
        let d = t - self.t;
        add(add(self.p, self.v, d), self.a, d * d / 2.0)
    }
    #[must_use]
    pub fn speed(&self, t: f64) -> [f64; 2] {
        add(self.v, self.a, t - self.t)
    }
}

/// A drop as the editor sees it: its way, and when it leaves that.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    pub path: Path,
    pub until: f64,
    pub tap: u8,
}

/// Something to play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub t: f64,
    pub line: u8,
    pub tap: u8,
    /// 0..1.
    pub loud: f64,
    /// Random, 0..1, the same whenever this hit comes round.
    pub dice: [f64; 2],
    /// By a drop let go by hand.
    pub by_hand: bool,
}

/// A contact, for the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Splash {
    pub t: f64,
    pub p: [f64; 2],
    pub line: u8,
    pub loud: f64,
}

/// What the picture needs of one moment.
#[derive(Clone, Debug)]
pub struct Sky {
    pub time: f64,
    pub drops: Vec<Seen>,
    /// The latest anywhere in here; those yet to come are not.
    pub splashes: [Splash; SPLASHES],
}

impl Default for Sky {
    fn default() -> Self {
        Self { time: 0.0, drops: Vec::new(), splashes: [Splash::default(); SPLASHES] }
    }
}

#[derive(Clone, Copy, Debug)]
enum What {
    /// Meets a string, whose surface points this way there.
    Contact(u8, V),
    /// Slides off the end of the one it is on.
    Edge,
    Gone,
}

#[derive(Clone, Copy, Debug)]
struct Drop {
    tap: u8,
    /// Its number, for "3 of 4".
    number: i64,
    born: f64,
    seed: u64,
    /// Its own push sideways, -1..1.
    wind: f64,
    /// What its notes move to: that of the moment it fell, or a tap that is set to
    /// another rate would move all it has let go onto a grid that is not theirs.
    grid: f64,
    contacts: u32,
    by_hand: bool,
    path: Path,
    /// The string it slides along, and its surface.
    on: Option<(u8, V)>,
    until: f64,
    what: What,
    /// When what comes next is heard; infinite when it is not, or was already.
    sound: f64,
    /// Contacts in no time at all, one after the other: it is wedged in.
    stuck: u8,
}

/// The roots of `a t^2 + b t + c`, the earlier first.
fn roots(a: f64, b: f64, c: f64) -> [f64; 2] {
    const NONE: [f64; 2] = [f64::INFINITY; 2];
    if a.abs() < 1e-12 {
        return if b.abs() < 1e-12 { NONE } else { [-c / b, f64::INFINITY] };
    }
    let d = b * b - 4.0 * a * c;
    if d < 0.0 {
        return NONE;
    }
    // Neither root loses its digits to a difference.
    let q = -0.5 * (b + d.sqrt().copysign(b));
    let (x, y) = (q / a, if q == 0.0 { q / a } else { c / q });
    if x < y { [x, y] } else { [y, x] }
}

/// When `path` first passes `limit` along axis `i` in direction `sign`.
fn passes(path: &Path, i: usize, limit: f64, sign: f64) -> f64 {
    roots(path.a[i] / 2.0, path.v[i], path.p[i] - limit)
        .into_iter()
        .find(|t| *t >= 0.0 && t.is_finite() && sign * (path.v[i] + path.a[i] * t) > 0.0)
        .unwrap_or(f64::INFINITY)
}

#[derive(Clone, Copy, Default)]
struct Turned {
    along: V,
    half: f64,
    /// How far it reaches from its middle, across and down, and a little more.
    reach: V,
}

/// `path` as seen from a string: along it and across it.
fn local(path: &Path, line: &Line, d: V) -> Path {
    let n = [-d[1], d[0]];
    let p = [path.p[0] - line.x, path.p[1] - line.y];
    let turn = |v: V| [dot(v, d), dot(v, n)];
    Path { t: 0.0, p: turn(p), v: turn(path.v), a: turn(path.a) }
}

/// Whether a string plays for a tap's `number`th drop.
fn turn(s: &Line, number: i64) -> bool {
    number.rem_euclid(i64::from(s.of)) < i64::from(s.plays)
}

/// Of two ways to reach a string: the earlier, and at one time the louder.
fn sooner(a: (f64, f64, u8), b: (f64, f64, u8)) -> bool {
    a.0 < b.0 - 1e-9 || (a.0 < b.0 + 1e-9 && a.1 > b.1)
}

/// The middle and half the size of the box around the first `t` of a path.
fn span(path: &Path, t: f64) -> [V; 2] {
    let end = path.at(path.t + t);
    let side = [0, 1].map(|i| {
        let (mut lo, mut hi) = (path.p[i].min(end[i]), path.p[i].max(end[i]));
        let turn = -path.v[i] / path.a[i];
        if turn > 0.0 && turn < t {
            let far = path.p[i] + path.v[i] * turn / 2.0;
            (lo, hi) = (lo.min(far), hi.max(far));
        }
        [f64::midpoint(lo, hi), (hi - lo) / 2.0]
    });
    [[side[0][0], side[1][0]], [side[0][1], side[1][1]]]
}

/// When a drop meets a string from outside, and which way the string's surface
/// points there.
fn meets(path: &Path, line: &Line, turned: &Turned) -> Option<(f64, V)> {
    let l = local(path, line, turned.along);
    let half = [turned.half, RADIUS];
    let mut best: Option<(f64, V)> = None;
    for i in 0..2 {
        for sign in [-1.0, 1.0] {
            for t in roots(l.a[i] / 2.0, l.v[i], l.p[i] - sign * half[i]) {
                // One that is just about to meet it is not past it yet.
                let t = if t > -1e-7 { t.max(0.0) } else { t };
                if !(t >= 0.0 && t.is_finite()) || best.is_some_and(|b| b.0 <= t) {
                    continue;
                }
                let o = 1 - i;
                let inward = sign * (l.v[i] + l.a[i] * t) < 0.0;
                if inward && (l.p[o] + l.v[o] * t + l.a[o] * t * t / 2.0).abs() <= half[o] {
                    let d = turned.along;
                    let n = if i == 0 { d } else { [-d[1], d[0]] };
                    best = Some((t, [n[0] * sign, n[1] * sign]));
                }
            }
        }
    }
    best
}

/// How far a point is from a string, and the string's point next to it.
fn beside(p: V, s: &Line) -> (f64, V) {
    let (d, h) = (s.along(), s.length / 2.0);
    let q = add([s.x, s.y], d, dot([p[0] - s.x, p[1] - s.y], d).clamp(-h, h));
    ((p[0] - q[0]).hypot(p[1] - q[1]), q)
}

/// Where two strings cross, or touch at an end.
#[must_use]
pub fn crossing(a: &Line, b: &Line) -> Option<[f64; 2]> {
    let (d, e, m) = (a.along(), b.along(), [b.x - a.x, b.y - a.y]);
    if m[0].hypot(m[1]) > (a.length + b.length) / 2.0 + RADIUS {
        return None;
    }
    let turn = d[0] * e[1] - d[1] * e[0];
    if turn.abs() > 1e-9 {
        let (t, u) = ((m[0] * e[1] - m[1] * e[0]) / turn, (m[0] * d[1] - m[1] * d[0]) / turn);
        if t.abs() <= a.length / 2.0 && u.abs() <= b.length / 2.0 {
            return Some(add([a.x, a.y], d, t));
        }
    }
    // They do not cross, so an end is what is nearest.
    let ends = a.ends().map(|p| (p, beside(p, b))).into_iter().chain(b.ends().map(|p| (p, beside(p, a))));
    ends.filter(|e| e.1.0 <= RADIUS)
        .min_by(|a, b| a.1.0.total_cmp(&b.1.0))
        .map(|(p, (_, q))| [f64::midpoint(p[0], q[0]), f64::midpoint(p[1], q[1])])
}

fn loudness(speed: f64) -> f64 {
    (speed / LOUD).clamp(0.0, 1.0).powf(0.6)
}

pub(crate) fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ x >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ x >> 31
}

#[allow(clippy::cast_precision_loss)]
pub(crate) fn unit(x: u64) -> f64 {
    (x >> 11) as f64 / (1u64 << 53) as f64
}

pub struct Rain {
    layout: Layout,
    turned: [Turned; MAX_LINES],
    /// The strings each one passes a hit on to.
    touching: [u64; MAX_LINES],
    weather: Weather,
    drops: Vec<Drop>,
    /// Known to sound, later than the last block.
    hits: Vec<Hit>,
    /// Where the last block ended.
    time: f64,
    salt: u64,
    by_hand: i64,
    splashes: [Splash; SPLASHES],
    splash: usize,
}

impl Default for Rain {
    fn default() -> Self {
        Self {
            layout: Layout::default(),
            turned: [Turned::default(); MAX_LINES],
            touching: [0; MAX_LINES],
            weather: Weather::default(),
            drops: Vec::with_capacity(MAX_DROPS),
            hits: Vec::with_capacity(MAX_HITS),
            time: 0.0,
            salt: 0,
            by_hand: 0,
            splashes: [Splash::default(); SPLASHES],
            splash: 0,
        }
    }
}

const MAX_HITS: usize = 1024;

impl Rain {
    #[must_use]
    pub fn time(&self) -> f64 {
        self.time
    }
    #[must_use]
    pub fn layout(&self) -> &Layout {
        &self.layout
    }
    /// Nothing in the air.
    #[must_use]
    pub fn dry(&self) -> bool {
        self.drops.is_empty() && self.hits.is_empty()
    }
    /// Allocates only if `sky` has no room for [`MAX_DROPS`].
    pub fn show(&self, sky: &mut Sky) {
        sky.time = self.time;
        sky.drops.clear();
        sky.drops.extend(self.drops.iter().map(|d| Seen { path: d.path, until: d.until, tap: d.tap }));
        sky.splashes = self.splashes;
    }

    pub fn set_layout(&mut self, l: &Layout) {
        if self.layout == *l {
            return;
        }
        if self.layout.line_count != l.line_count {
            // What is still to sound may mean another string now.
            self.hits.clear();
        }
        self.layout = *l;
        self.touching = [0; MAX_LINES];
        for (i, a) in l.lines().iter().enumerate() {
            for (j, b) in l.lines().iter().enumerate().take(i) {
                // A silent one is damped. One that drops fall through is not.
                if a.sound != Sound::Silent && b.sound != Sound::Silent && crossing(a, b).is_some() {
                    self.touching[i] |= 1 << j;
                    self.touching[j] |= 1 << i;
                }
            }
        }
        for (t, s) in self.turned.iter_mut().zip(l.lines()) {
            let (along, half) = (s.along(), s.length / 2.0 + RADIUS);
            let reach = [0, 1].map(|i| along[i].abs() * half + along[1 - i].abs() * RADIUS + 1e-6);
            *t = Turned { along, half, reach };
        }
        self.replan();
    }

    /// Everything in the air goes on from where it is, under what is set now.
    fn replan(&mut self) {
        let mut drops = std::mem::take(&mut self.drops);
        for d in &mut drops {
            let now = self.time.max(d.path.t);
            let heard = d.sound.is_infinite();
            let next = d.what;
            d.path = Path { t: now, p: d.path.at(now), v: d.path.speed(now), a: [0.0; 2] };
            // What it slid along may be elsewhere: it falls, and lands again.
            // Clear of it, or rounding decides whether it falls through.
            if let Some((_, n)) = d.on.take() {
                d.path.p = add(d.path.p, n, 1e-9);
            }
            self.plan(d);
            if let (true, What::Contact(a, _), What::Contact(b, _)) = (heard, next, d.what)
                && a == b
            {
                d.sound = f64::INFINITY;
            }
        }
        self.drops = drops;
    }

    fn pull(&self, wind: f64) -> V {
        let (s, c) = self.weather.tilt.to_radians().sin_cos();
        let g = GRAVITY * self.weather.gravity;
        [g * s + wind * self.weather.wind * WIND, g * c]
    }

    /// Nothing in the air, at the start.
    pub fn clear(&mut self) {
        self.drops.clear();
        self.hits.clear();
        self.time = 0.0;
    }

    /// Works out what happens to a drop next, from where its path begins.
    fn plan(&self, d: &mut Drop) {
        let a = self.pull(d.wind);
        d.path.a = match d.on {
            Some((_, n)) => add(a, n, -dot(a, n)),
            None => a,
        };
        let path = &d.path;
        let mut t = (d.born + LIFE - path.t).max(0.0);
        t = t.min(passes(path, 1, HEIGHT + 0.05, 1.0)).min(passes(path, 1, -0.4, -1.0));
        t = t.min(passes(path, 0, 1.06, 1.0)).min(passes(path, 0, -0.06, -1.0));
        let mut what = What::Gone;
        let mut way = span(path, t);
        for (i, (s, turned)) in (0u8..).zip(self.layout.lines().iter().zip(&self.turned)) {
            if s.sound == Sound::Open {
                continue;
            }
            if let Some((own, n)) = d.on
                && own == i
            {
                // Off its end, on whichever side that is.
                let l = local(path, s, turned.along);
                let (axis, half) = if dot(n, turned.along).abs() > 0.5 { (1, RADIUS) } else { (0, turned.half) };
                let end = passes(&l, axis, half, 1.0).min(passes(&l, axis, -half, -1.0));
                if end < t {
                    (t, what) = (end, What::Edge);
                }
            } else if (way[0][0] - s.x).abs() > way[1][0] + turned.reach[0]
                || (way[0][1] - s.y).abs() > way[1][1] + turned.reach[1]
            {
                // Nowhere near: most are, and working it out is what takes time.
            } else if let Some((m, n)) = meets(path, s, turned)
                && m < t
            {
                (t, what) = (m, What::Contact(i, n));
                way = span(path, t);
            }
        }
        d.until = path.t + t;
        d.what = what;
        d.sound = f64::INFINITY;
        if let What::Contact(i, n) = what {
            let s = &self.layout.lines[usize::from(i)];
            let speed = -dot(path.speed(d.until), n);
            if s.sound == Sound::On && speed >= QUIET && turn(s, d.number) {
                let to = (d.until / d.grid).round() * d.grid;
                // Not before it is known.
                d.sound = (d.until + (to - d.until) * self.weather.quantize.clamp(0.0, 1.0)).max(path.t);
            }
        }
    }

    /// What the notes of a tap's drops move to.
    fn grid(&self, tap: u8) -> f64 {
        let own = || if usize::from(tap) < self.layout.tap_count { self.beat(usize::from(tap)).0.min(0.25) } else { 0.25 };
        self.weather.grid.unwrap_or_else(own).max(1e-3)
    }

    fn hit(&mut self, d: &Drop) {
        if let What::Contact(line, n) = d.what {
            let speed = -dot(d.path.speed(d.until), n);
            let dice = [32, 33].map(|n| unit(mix(d.seed ^ (u64::from(d.contacts) << 8 | n))));
            let h = Hit { t: d.sound, line, tap: d.tap, loud: loudness(speed), dice, by_hand: d.by_hand };
            self.sound(h);
            self.pass_on(&h, d.number, d.grid);
        }
    }

    fn sound(&mut self, h: Hit) -> bool {
        // After a jump, what sounded before is over.
        let there = h.t >= self.time - EPS && self.hits.len() < MAX_HITS;
        if there {
            self.hits.push(h);
        }
        there
    }

    /// Plucks a string for those that it touches; its own note is the caller's.
    pub fn pluck(&mut self, w: &Weather, h: &Hit) {
        self.weather.resonance = w.resonance;
        self.pass_on(&Hit { t: self.time, ..*h }, 0, self.grid(h.tap));
    }

    /// Lets the strings that touch the one that was hit answer, then those that
    /// touch these, and so on: each once, the first time it is reached.
    fn pass_on(&mut self, h: &Hit, number: i64, grid: f64) {
        let r = self.weather.resonance;
        if r.answer == Answer::Never || self.touching[usize::from(h.line)] == 0 {
            return;
        }
        let quantize = self.weather.quantize.clamp(0.0, 1.0);
        // When each is reached, how much is left by then, and from where.
        let mut at = [(f64::INFINITY, 0.0, h.line); MAX_LINES];
        at[usize::from(h.line)] = (h.t, 1.0, h.line);
        let (mut waiting, mut done) = (1u64 << h.line, 0u64);
        while waiting != 0 {
            let mut next = MAX_LINES;
            let mut left = waiting;
            while left != 0 {
                let i = left.trailing_zeros() as usize;
                left &= left - 1;
                if next == MAX_LINES || sooner(at[i], at[next]) {
                    next = i;
                }
            }
            waiting &= !(1 << next);
            done |= 1 << next;
            let (t, gain, from) = at[next];
            #[allow(clippy::cast_possible_truncation)]
            let line = next as u8;
            if line != h.line {
                let loud = h.loud * gain;
                let heard = self.sound(Hit { t, line, loud, dice: [h.dice[0], h.dice[1] * gain], ..*h });
                let where_to = [from, line].map(|i| self.layout.lines[usize::from(i)]);
                if let (true, Some(p)) = (heard, crossing(&where_to[0], &where_to[1])) {
                    self.splashes[self.splash] = Splash { t, p, line, loud };
                    self.splash = (self.splash + 1) % SPLASHES;
                }
            }
            let gain = gain * r.strength.clamp(0.0, 1.0);
            let mut to = if gain < FAINT { 0 } else { self.touching[next] & !done };
            while to != 0 {
                let i = to.trailing_zeros() as usize;
                to &= to - 1;
                let s = &self.layout.lines[i];
                if !turn(s, number) {
                    continue;
                }
                let after = match r.answer {
                    Answer::Never | Answer::AtOnce => 0.0,
                    Answer::Later => r.time.max(0.0),
                    Answer::ByLength => {
                        let after = r.time.max(0.0) * s.length / LONGEST;
                        // Never at once, or it would not be a time.
                        after + ((after / grid).round().max(1.0) * grid - after) * quantize
                    }
                };
                let new = (t + after, gain, line);
                if sooner(new, at[i]) {
                    at[i] = new;
                    waiting |= 1 << i;
                }
            }
        }
    }

    /// How long after a drop is gone the strings may still answer each other.
    fn ringing(&self) -> f64 {
        let r = self.weather.resonance;
        if !matches!(r.answer, Answer::Later | Answer::ByLength) {
            return 0.0;
        }
        let steps = if r.strength < 0.99 { FAINT.ln() / r.strength.max(0.01).ln() } else { 64.0 };
        // Notes move to the grid, at least by one step of it.
        (steps * r.time.max(0.25)).min(LIFE)
    }

    /// Takes a drop to `until`; false when it is gone by then. Counts contacts
    /// down in `budget`.
    fn follow(&mut self, d: &mut Drop, until: f64, budget: &mut usize) -> bool {
        loop {
            if d.sound < until {
                self.hit(d);
                d.sound = f64::INFINITY;
            }
            if d.until >= until {
                return true;
            }
            if d.sound.is_finite() {
                // Heard later than it happens.
                self.hit(d);
            }
            if *budget == 0 || d.contacts > CONTACTS {
                return false;
            }
            *budget -= 1;
            d.contacts += 1;
            let now = d.until;
            let (p, v) = (d.path.at(now), d.path.speed(now));
            d.stuck = if now - d.path.t < 1e-4 { d.stuck + 1 } else { 0 };
            d.path = Path { t: now, p, v, a: [0.0; 2] };
            match d.what {
                What::Gone => return false,
                What::Edge => {
                    // Clear of the end, or it lands on it again.
                    let out = v[0].hypot(v[1]).max(1e-12);
                    d.path.p = add(p, v, 1e-9 / out);
                    d.on = None;
                }
                What::Contact(i, n) => {
                    let into = dot(v, n);
                    let a = self.pull(d.wind);
                    self.splashes[self.splash] = Splash { t: now, p, line: i, loud: loudness(-into) };
                    self.splash = (self.splash + 1) % SPLASHES;
                    let away = -into * self.weather.bounce.clamp(0.0, 1.0);
                    let slides = away < REST * self.weather.gravity.max(0.0).sqrt() && dot(a, n) < 0.0;
                    d.on = slides.then_some((i, n));
                    d.path.v = add(v, n, -into + if slides { 0.0 } else { away });
                    let still = add(a, n, -dot(a, n));
                    let rests = slides && dot(d.path.v, d.path.v) < 1e-8 && dot(still, still) < 1e-8;
                    if rests || d.stuck > 4 {
                        // It lies there, and dries.
                        d.path.v = [0.0; 2];
                        d.until = (now + 1.0).min(d.born + LIFE).max(now);
                        d.what = What::Gone;
                        d.sound = f64::INFINITY;
                        continue;
                    }
                }
            }
            self.plan(d);
        }
    }

    /// The `number`th drop of a tap, unless it does not fall.
    fn drop(&self, tap: usize, number: i64, born: f64, by_hand: bool) -> Option<Drop> {
        let t = &self.layout.taps[tap];
        let seed = mix(mix(mix(self.salt ^ u64::from(self.layout.seed)) ^ tap as u64) ^ number.cast_unsigned());
        let falls = t.on && number.rem_euclid(i64::from(t.of)) < i64::from(t.plays) && unit(mix(seed ^ 1)) < t.chance;
        if !falls && !by_hand {
            return None;
        }
        let (s, c) = t.aim.to_radians().sin_cos();
        let speed = t.push * PUSH;
        #[allow(clippy::cast_possible_truncation)]
        let mut d = Drop {
            tap: tap as u8,
            number,
            born,
            seed,
            contacts: 0,
            by_hand,
            wind: 2.0 * unit(mix(seed ^ 3)) - 1.0,
            #[allow(clippy::cast_possible_truncation)]
            grid: self.grid(tap as u8),
            path: Path { t: born, p: [t.x, t.y], v: [s * speed, c * speed], a: [0.0; 2] },
            on: None,
            until: born,
            what: What::Gone,
            sound: f64::INFINITY,
            stuck: 0,
        };
        self.plan(&mut d);
        Some(d)
    }

    /// Lets one drop fall now, if there is such a tap.
    pub fn release(&mut self, tap: usize) -> bool {
        let there = tap < self.layout.tap_count && self.drops.len() < MAX_DROPS;
        if there {
            self.by_hand += 1;
            // Its number makes it one that every string plays.
            if let Some(d) = self.drop(tap, self.by_hand * 720_720, self.time, true) {
                self.drops.push(d);
            }
        }
        there
    }

    /// Takes away what the taps let go, and leaves what was let go by hand.
    pub fn hush(&mut self) {
        self.drops.retain(|d| d.by_hand);
        self.hits.retain(|h| h.by_hand);
    }

    /// When a tap's drops fall: the time between two, and of number 0.
    fn beat(&self, tap: usize) -> (f64, f64) {
        let t = &self.layout.taps[tap];
        let every = f64::from(t.beats) / f64::from(t.drops);
        (every, every * t.late)
    }

    /// The first drop of a tap at `t` or later.
    #[allow(clippy::cast_possible_truncation)]
    fn first(&self, tap: usize, t: f64) -> i64 {
        let (every, late) = self.beat(tap);
        // Both ends of a block are treated alike, so none falls between two.
        (((t - late) / every - 1e-6).ceil() as i64).max(0)
    }

    /// To `t` in the song: what fell before then is in the air as it would be.
    pub fn seek(&mut self, w: &Weather, t: f64, salt: u64) {
        self.weather = *w;
        self.splashes = [Splash::default(); SPLASHES];
        self.drops.clear();
        self.hits.clear();
        self.time = t;
        self.salt = if self.weather.fresh { salt } else { 0 };
        let mut budget = BUDGET;
        let past = t - LIFE - self.ringing();
        let mut next: [i64; MAX_TAPS] =
            std::array::from_fn(|i| if i < self.layout.tap_count { self.first(i, t) - 1 } else { -1 });
        // The latest first, across all taps: those most likely still there.
        while budget > 0 && self.drops.len() < MAX_DROPS {
            let mut latest: Option<(f64, usize)> = None;
            for i in 0..self.layout.tap_count {
                let (every, late) = self.beat(i);
                #[allow(clippy::cast_precision_loss)]
                let born = next[i] as f64 * every + late;
                if next[i] >= 0 && born > past && latest.is_none_or(|l| born > l.0) {
                    latest = Some((born, i));
                }
            }
            let Some((born, i)) = latest else { break };
            let number = next[i];
            next[i] -= 1;
            budget -= 1;
            if let Some(mut d) = self.drop(i, number, born, false)
                && self.follow(&mut d, t, &mut budget)
            {
                self.drops.push(d);
            }
        }
        self.hits.retain(|h| h.t >= t - EPS);
    }

    /// From where the last call ended to `to`. Calls `drip` for every tap that
    /// lets one fall and adds what is to be played to `out`, unsorted. With the
    /// taps shut, only what is in the air goes on.
    pub fn run(&mut self, w: &Weather, open: bool, to: f64, mut drip: impl FnMut(usize), out: &mut Vec<Hit>) {
        // How strings answer each other changes no drop's way.
        let same = Weather { resonance: w.resonance, ..self.weather } == *w;
        self.weather = *w;
        if !same {
            self.replan();
        }
        for i in 0..if open { self.layout.tap_count } else { 0 } {
            let (every, late) = self.beat(i);
            for number in self.first(i, self.time)..self.first(i, to) {
                #[allow(clippy::cast_precision_loss)]
                let born = (number as f64 * every + late).max(self.time);
                if self.drops.len() < MAX_DROPS
                    && let Some(d) = self.drop(i, number, born, false)
                {
                    self.drops.push(d);
                    drip(i);
                }
            }
        }
        let mut drops = std::mem::take(&mut self.drops);
        let mut budget = usize::MAX;
        drops.retain_mut(|d| self.follow(d, to, &mut budget));
        self.drops = drops;
        self.time = to;
        self.hits.retain(|h| {
            if h.t >= to - EPS || out.len() >= out.capacity() {
                return true;
            }
            out.push(*h);
            false
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_stays_on_its_string_while_things_change() {
        let mut fell = 0;
        for n in 0..200 {
            let n = f64::from(n);
            let line = Line { x: 0.5, y: 0.4, length: 0.44, angle: 4.0 + n * 0.1, ..Line::default() };
            let tap = Tap { x: 0.35, drops: 1, beats: 64, ..Tap::default() };
            let mut r = Rain::default();
            r.set_layout(&Layout::new(&[tap], &[line]));
            let mut w = Weather { gravity: 1.0, bounce: 0.3, ..Weather::default() };
            r.seek(&w, 0.0, 1);
            let (mut out, mut sky) = (Vec::with_capacity(100), Sky::default());
            for i in 1..400 {
                w.tilt = f64::from(i % 7) * 0.01;
                r.run(&w, true, f64::from(i) * 0.0101, |_| {}, &mut out);
                r.show(&mut sky);
                for d in &sky.drops {
                    let p = d.path.at(sky.time);
                    let off = [p[0] - line.x, p[1] - line.y];
                    let [x, y] = line.along();
                    // Where it is over the string, it is above it.
                    if (off[0] * x + off[1] * y).abs() < 0.2 && off[1] * x - off[0] * y > 0.0 {
                        fell += 1;
                        break;
                    }
                }
            }
        }
        assert_eq!(fell, 0);
    }

    fn play(l: &Layout, w: &Weather, from: f64, to: f64, step: f64) -> Vec<Hit> {
        let mut r = Rain::default();
        r.set_layout(l);
        r.seek(w, from, 1);
        let mut out = Vec::with_capacity(100_000);
        let mut t = from;
        while t < to {
            t = (t + step).min(to);
            r.run(w, true, t, |_| {}, &mut out);
        }
        // Two drops can play the same string at the same moment.
        out.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.line.cmp(&b.line)).then(a.loud.total_cmp(&b.loud)));
        out
    }

    /// Something of everything.
    fn busy() -> Layout {
        let tap = |x, drops, beats| Tap { x, drops, beats, ..Tap::default() };
        let mut lines = Vec::new();
        for i in 0..14u8 {
            let i = f64::from(i);
            lines.push(Line {
                x: 0.08 + 0.065 * i,
                y: 0.15 + 0.55 * (i * 0.618).fract(),
                length: 0.06 + 0.02 * (i * 0.37).fract() * 10.0,
                angle: 70.0 * (i * 0.71).fract() - 35.0,
                ..Line::default()
            });
        }
        Layout::new(
            &[tap(0.2, 2, 1), Tap { late: 0.3, push: 0.5, aim: 30.0, ..tap(0.45, 5, 4) }, tap(0.8, 3, 2)],
            &lines,
        )
    }

    fn free() -> Weather {
        Weather { quantize: 0.0, ..Weather::default() }
    }

    #[test]
    fn a_drop_falls_as_it_should() {
        let l = Layout::new(
            &[Tap { beats: 64, ..Tap::default() }],
            &[Line { y: HEIGHT / 4.0 + RADIUS, ..Line::default() }],
        );
        // A quarter of the way in half the time of the whole, then up to
        // bounce^2 of the height, and so on.
        let w = Weather { bounce: 0.5, ..free() };
        let h = play(&l, &w, 0.0, 8.0, 0.013);
        assert!((h[0].t - 1.0).abs() < 1e-9, "{h:?}");
        for (n, h) in h.iter().enumerate().skip(1).take(3) {
            let want = 1.0 + 2.0 * (1..=n).map(|k| 0.5f64.powi(k as i32)).sum::<f64>();
            assert!((h.t - want).abs() < 1e-6, "{n}: {} {want}", h.t);
        }
        assert!(h.windows(2).all(|w| w[1].loud < w[0].loud));
        // It comes to rest and does not go on for ever.
        assert!(h.len() < 8, "{}", h.len());
    }

    #[test]
    fn the_block_size_changes_nothing() {
        for w in [Weather { wind: 0.6, bounce: 0.8, ..Weather::default() }, Weather { wind: 1.0, tilt: 20.0, ..free() }]
        {
            let a = play(&busy(), &w, 0.0, 32.0, 0.005);
            assert!(a.len() > 100, "{}", a.len());
            for step in [0.05, 0.37, 3.0] {
                let b = play(&busy(), &w, 0.0, 32.0, step);
                assert_eq!(a.len(), b.len());
                for (a, b) in a.iter().zip(&b) {
                    assert!((a.t - b.t).abs() < 1e-6 && (a.loud - b.loud).abs() < 1e-6, "{a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn a_jump_lands_where_playing_through_does() {
        let w = Weather { wind: 0.7, bounce: 0.7, ..Weather::default() };
        let whole = play(&busy(), &w, 0.0, 60.0, 0.02);
        for from in [5.0, 33.3, 48.0] {
            let part = play(&busy(), &w, from, 60.0, 0.02);
            let rest: Vec<_> = whole.iter().filter(|h| h.t >= from).collect();
            assert_eq!(part.len(), rest.len(), "from {from}");
            assert!(
                part.iter().zip(rest).all(|(a, b)| (a.t - b.t).abs() < 1e-6 && a.line == b.line && a.dice == b.dice)
            );
        }
    }

    #[test]
    fn another_rate_leaves_what_is_in_the_air_alone() {
        // Thirty-seconds that bounce on one string, until the tap is set to quarters or
        // the notes to a coarser grid.
        let mut l = Layout::new(
            &[Tap { x: 0.5, y: 0.02, drops: 8, beats: 1, ..Tap::default() }],
            &[Line { x: 0.5, y: 0.6, length: 0.2, angle: 12.0, ..Line::default() }],
        );
        let shut = |change: &dyn Fn(&mut Rain, &mut Layout, &mut Weather)| {
            let (mut r, mut w, mut l) = (Rain::default(), Weather::default(), l);
            let mut out = Vec::with_capacity(4096);
            r.set_layout(&l);
            r.seek(&w, 0.0, 0);
            r.run(&w, true, 8.05, |_| {}, &mut out);
            out.clear();
            change(&mut r, &mut l, &mut w);
            for n in 1..3400 {
                r.run(&w, false, 8.05 + 0.01 * f64::from(n), |_| {}, &mut out);
            }
            assert!(r.dry());
            out.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.dice[0].total_cmp(&b.dice[0])));
            out
        };
        let as_it_was = shut(&|_, _, _| {});
        let moments = |hits: &[Hit]| hits.iter().map(|h| (h.t * 8.0).round() as i64).collect::<std::collections::HashSet<_>>();
        assert!(moments(&as_it_was).len() > 12);
        let quarters = shut(&|r, l, _| {
            (l.taps[0].drops, l.taps[0].beats) = (1, 1);
            r.set_layout(l);
        });
        let coarse = shut(&|_, _, w| w.grid = Some(1.0));
        for other in [quarters, coarse] {
            assert_eq!(as_it_was.len(), other.len());
            assert!(as_it_was.iter().zip(&other).all(|(a, b)| (a.t - b.t).abs() < 1e-6));
        }
        l.taps[0].drops = 1;
        // What falls from then on has the new one.
        let new = play(&l, &Weather { grid: Some(1.0), ..Weather::default() }, 0.0, 8.0, 0.1);
        assert!(!new.is_empty() && new.iter().all(|h| (h.t - h.t.round()).abs() < 1e-6));
    }

    #[test]
    fn notes_land_on_the_grid() {
        let w = Weather { grid: Some(0.25), ..Weather::default() };
        let on = |h: &Hit| ((h.t / 0.25).round() * 0.25 - h.t).abs() < 1e-9;
        let hits = play(&busy(), &w, 0.0, 32.0, 0.01);
        // Those too soon after a bounce to be moved back are played at once.
        assert!(hits.iter().filter(|h| on(h)).count() * 10 > hits.len() * 9, "{}", hits.len());
        assert!(play(&busy(), &free(), 0.0, 32.0, 0.01).iter().filter(|h| on(h)).count() < 5);
    }

    /// A tap over the first of three strings, each of which crosses the next.
    fn chain(third: Line) -> Layout {
        Layout::new(
            &[Tap { x: 0.3, beats: 4, ..Tap::default() }],
            &[
                Line { x: 0.3, y: 0.3, length: 0.2, angle: -40.0, ..Line::default() },
                Line { x: 0.38, y: 0.32, length: 0.23, angle: 40.0, sound: Sound::Open, ..Line::default() },
                third,
            ],
        )
    }

    fn answers(l: &Layout, answer: Answer, time: f64, strength: f64, quantize: f64) -> Vec<(u8, f64, f64)> {
        let w = Weather { quantize, resonance: Resonance { answer, time, strength }, ..Weather::default() };
        let h = play(l, &w, 0.0, 4.0, 0.01);
        let first = h.iter().find(|h| h.line == 0).copied().unwrap();
        h.iter().map(|h| (h.line, h.t - first.t, h.loud / first.loud)).collect()
    }

    #[test]
    fn strings_that_touch_answer() {
        let third = Line { x: 0.5, y: 0.36, length: 0.115, angle: 80.0, ..Line::default() };
        let l = chain(third);
        assert!(crossing(&l.lines[0], &l.lines[1]).is_some() && crossing(&l.lines[0], &l.lines[2]).is_none());
        let third = Line { x: 0.45, ..third };
        let l = chain(third);
        assert!(crossing(&l.lines[1], &l.lines[2]).is_some() && crossing(&l.lines[0], &l.lines[2]).is_none());
        let near = |a: &[(u8, f64, f64)], b: &[(u8, f64, f64)]| {
            assert_eq!(a.len(), b.len(), "{a:?}");
            for (a, b) in a.iter().zip(b) {
                assert!(a.0 == b.0 && (a.1 - b.1).abs() < 1e-6 && (a.2 - b.2).abs() < 1e-9, "{a:?} {b:?}");
            }
        };
        near(&answers(&l, Answer::Never, 0.5, 0.5, 1.0), &[(0, 0.0, 1.0)]);
        near(&answers(&l, Answer::AtOnce, 0.5, 0.5, 1.0), &[(0, 0.0, 1.0), (1, 0.0, 0.5), (2, 0.0, 0.25)]);
        // A time that was picked is kept, whatever the grid.
        near(&answers(&l, Answer::Later, 0.1, 0.8, 1.0), &[(0, 0.0, 1.0), (1, 0.1, 0.8), (2, 0.2, 0.64)]);
        near(&answers(&l, Answer::ByLength, 1.0, 0.8, 0.0), &[(0, 0.0, 1.0), (1, 0.5, 0.8), (2, 0.75, 0.64)]);
        near(&answers(&l, Answer::ByLength, 0.1, 0.8, 1.0), &[(0, 0.0, 1.0), (1, 0.25, 0.8), (2, 0.5, 0.64)]);
        // Too little is left for the third.
        near(&answers(&l, Answer::AtOnce, 0.5, 0.3, 1.0), &[(0, 0.0, 1.0), (1, 0.0, 0.3)]);
        // A silent one passes nothing on.
        let mut damped = l;
        damped.lines[1].sound = Sound::Silent;
        let mut heard = answers(&damped, Answer::AtOnce, 0.5, 0.9, 1.0);
        // The drop bounces off it, and plays the third later on.
        heard.retain(|h| h.1 < 1.0);
        near(&heard, &[(0, 0.0, 1.0)]);
    }

    #[test]
    fn every_string_answers_once() {
        // All through one point.
        let star: Vec<Line> =
            (0..20).map(|n| Line { x: 0.5, y: 0.4, length: 0.3, angle: f64::from(n) * 9.0, ..Line::default() }).collect();
        let l = Layout::new(&[Tap { beats: 8, ..Tap::default() }], &star);
        let w = |answer| Weather { resonance: Resonance { answer, time: 0.5, strength: 1.0 }, ..Weather::default() };
        for answer in [Answer::AtOnce, Answer::Later, Answer::ByLength] {
            let struck = play(&l, &w(Answer::Never), 0.0, 8.0, 0.02).len();
            assert_eq!(play(&l, &w(answer), 0.0, 8.0, 0.02).len(), struck * 20, "{answer:?}");
        }
    }

    #[test]
    fn answers_are_there_after_a_jump() {
        let w = Weather {
            resonance: Resonance { answer: Answer::Later, time: 1.5, strength: 0.9 },
            ..Weather::default()
        };
        let l = chain(Line { x: 0.45, y: 0.36, length: 0.115, angle: 80.0, ..Line::default() });
        let whole = play(&l, &w, 0.0, 60.0, 0.02);
        for from in [5.0, 21.7, 33.3, 48.0] {
            let part = play(&l, &w, from, 60.0, 0.33);
            let rest: Vec<_> = whole.iter().filter(|h| h.t >= from - EPS).collect();
            assert_eq!(part.len(), rest.len(), "from {from}");
            assert!(part.iter().zip(rest).all(|(a, b)| (a.t - b.t).abs() < 1e-6 && a.line == b.line), "from {from}");
        }
    }

    #[test]
    fn no_string_is_overlooked() {
        let (mut r, mut out, mut met) = (Rain::default(), Vec::with_capacity(4096), 0);
        for round in 0..40u64 {
            let u = |n: u64| unit(mix(round << 32 | n));
            let lines: Vec<Line> = (0..40)
                .map(|n| Line {
                    x: u(n * 4),
                    y: u(n * 4 + 1) * HEIGHT,
                    length: SHORTEST + u(n * 4 + 2) * 0.2,
                    angle: u(n * 4 + 3) * 180.0 - 90.0,
                    ..Line::default()
                })
                .collect();
            let taps: Vec<Tap> =
                (0..8).map(|n| Tap { x: u(900 + n), drops: 4, push: u(920 + n), aim: 60.0, ..Tap::default() }).collect();
            r.clear();
            r.set_layout(&Layout::new(&taps, &lines));
            for step in 1..=60u32 {
                let w = Weather {
                    gravity: if step % 7 == 0 { 0.0 } else { 2.0 * u(1000 + u64::from(step)) },
                    tilt: 360.0 * u(2000 + u64::from(step)) - 180.0,
                    wind: 1.0,
                    ..Weather::default()
                };
                out.clear();
                r.run(&w, true, f64::from(step) * 0.1, |_| {}, &mut out);
                for d in r.drops.iter().filter(|d| d.on.is_none() && d.path.v != [0.0; 2]) {
                    let first = (0..r.layout.line_count)
                        .filter_map(|i| meets(&d.path, &r.layout.lines[i], &r.turned[i]))
                        .fold(f64::INFINITY, |t, m| t.min(m.0));
                    let until = d.until - d.path.t;
                    if let What::Contact(..) = d.what {
                        met += 1;
                        assert!((first - until).abs() < 1e-9, "{first} {until}");
                    } else {
                        assert!(first > until - 1e-9, "{first} {until}");
                    }
                }
            }
        }
        assert!(met > 10_000, "{met}");
    }

    #[test]
    fn a_fast_tap_is_heard_as_fast_as_it_drips() {
        for (drops, beats) in [(1, 1), (4, 1), (6, 1), (8, 1), (12, 1), (16, 1), (5, 1), (9, 2)] {
            for y in [0.13, 0.31, 0.47, 0.7] {
                // Steep: a drop hits it once and is off.
                let l = Layout::new(
                    &[Tap { drops, beats, ..Tap::default() }],
                    &[Line { y, angle: 60.0, ..Line::default() }],
                );
                let every = f64::from(beats) / f64::from(drops);
                let heard = |grid| {
                    let mut h = play(&l, &Weather { grid, ..Weather::default() }, 0.0, 16.0, 0.01);
                    h.retain(|h| h.t >= 8.0 - 1e-6 && h.t < 16.0 - 1e-6);
                    h.iter().map(|h| h.t).collect::<Vec<_>>()
                };
                let t = heard(None);
                assert_eq!(t.len(), (8.0 / every).round() as usize, "{drops} in {beats}, {y}");
                let least = t.windows(2).map(|t| t[1] - t[0]).fold(f64::MAX, f64::min);
                assert!(
                    least > every.min(0.25) - 1e-6 || every > 0.25 && least > 0.2,
                    "{drops} in {beats}, {y}: {least}"
                );
                // A grid that was chosen holds for all.
                let mut t = heard(Some(0.25));
                t.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
                assert!(t.len() <= 33, "{}", t.len());
            }
        }
    }

    #[test]
    fn drops_slide_off_a_slope() {
        let l = Layout::new(
            &[Tap { x: 0.4, beats: 64, ..Tap::default() }],
            &[
                Line { x: 0.45, y: 0.3, length: 0.3, angle: 20.0, ..Line::default() },
                Line { x: 0.7, y: 0.6, length: 0.3, ..Line::default() },
            ],
        );
        let h = play(&l, &Weather { bounce: 0.0, ..free() }, 0.0, 16.0, 0.05);
        assert_eq!(h.iter().map(|h| h.line).collect::<Vec<_>>(), [0, 1]);
    }

    #[test]
    fn silent_and_open_strings() {
        let with = |sound| {
            let line = |y, sound| Line { y, sound, ..Line::default() };
            let l = Layout::new(&[Tap { beats: 64, ..Tap::default() }], &[line(0.2, sound), line(0.5, Sound::On)]);
            play(&l, &free(), 0.0, 6.0, 0.05).iter().map(|h| h.line).collect::<Vec<_>>()
        };
        assert_eq!(with(Sound::On)[0], 0);
        assert!(with(Sound::Silent).is_empty());
        assert!(with(Sound::Open).iter().all(|l| *l == 1) && !with(Sound::Open).is_empty());
    }

    #[test]
    fn three_of_four() {
        let line = Line { y: 0.7, plays: 1, of: 2, ..Line::default() };
        let fell = |tap: Tap| {
            let mut r = Rain::default();
            r.set_layout(&Layout::new(&[tap], &[line]));
            let (mut n, mut out) = (0, Vec::with_capacity(1000));
            for t in 1..=40u8 {
                r.run(&Weather { bounce: 1.0, tilt: 5.0, ..free() }, true, f64::from(t), |_| n += 1, &mut out);
            }
            n
        };
        assert_eq!(fell(Tap { plays: 3, of: 4, ..Tap::default() }), 30);
        assert_eq!(fell(Tap { on: false, ..Tap::default() }), 0);
        let half = fell(Tap { chance: 0.5, drops: 16, ..Tap::default() });
        assert!((260..380).contains(&half), "{half}");
    }

    /// Wedges, boxes, no loss at all: whatever is built, time goes on.
    #[test]
    fn nothing_gets_stuck() {
        let line = |x, y, length, angle| Line { x, y, length, angle, ..Line::default() };
        let mut wedges = vec![line(0.45, 0.4, 0.3, 45.0), line(0.55, 0.4, 0.3, -45.0), line(0.5, 0.5, 0.4, 0.0)];
        for i in 0..40u8 {
            let i = f64::from(i);
            wedges.push(line((i * 0.618).fract(), 0.1 + 0.6 * (i * 0.414).fract(), 0.3, 180.0 * (i * 0.317).fract()));
        }
        let taps: Vec<_> = (0..16u8).map(|i| Tap { x: f64::from(i) / 15.0, drops: 16, ..Tap::default() }).collect();
        for bounce in [0.0, 0.3, 0.9, 1.0] {
            for tilt in [0.0, 45.0, -90.0] {
                let w = Weather { bounce, tilt, wind: 1.0, ..free() };
                let hits = play(&Layout::new(&taps, &wedges), &w, 40.0, 48.0, 0.02);
                assert!(hits.iter().all(|h| h.t.is_finite() && h.t >= 40.0 && h.t < 48.0));
            }
        }
    }

    #[test]
    fn a_string_that_moves_takes_nothing_with_it() {
        let mut l = busy();
        let mut r = Rain::default();
        r.set_layout(&l);
        let mut out = Vec::with_capacity(10_000);
        for n in 0..2000u32 {
            l.lines[3].x = 0.5 + 0.3 * f64::from(n % 100) / 100.0;
            l.lines[3].angle = f64::from(n % 170) - 85.0;
            r.set_layout(&l);
            r.run(&free(), true, f64::from(n) * 0.01, |_| {}, &mut out);
        }
        assert!(out.len() > 50 && out.iter().all(|h| h.t.is_finite()));
    }

    #[test]
    fn longer_is_lower() {
        let mut pitches = [0u8; crate::MAX_NOTES];
        for (i, p) in (0u8..).zip(&mut pitches) {
            *p = 36 + (i % 20) * 3;
        }
        let l = Ladder::new(&pitches);
        assert_eq!((l.keys().len(), l.key(LONGEST), l.key(SHORTEST)), (20, 36, 93));
        for i in 0..20 {
            assert_eq!(l.key(l.length(i)), l.keys()[i]);
        }
    }

    #[test]
    fn odd_layouts_are_put_right() {
        let bad = f64::NAN;
        let l = Layout::new(
            &[Tap { x: bad, drops: 200, beats: 0, of: 0, plays: 9, channel: 99, ..Tap::default() }],
            &[Line { y: 9.0, length: bad, angle: 135.0, channel: 0, ..Line::default() }; 80],
        );
        let (t, s) = (l.taps[0], l.lines[0]);
        assert_eq!((t.x, t.drops, t.beats, t.of, t.plays, t.channel), (0.5, 16, 1, 1, 1, 16));
        assert_eq!((s.y, s.length, s.angle, s.channel, l.line_count), (HEIGHT, 0.15, -45.0, 1, MAX_LINES));
        let mut one = Line::default();
        one.span([0.6, 0.5], [0.2, 0.2]);
        assert!((one.length - 0.5).abs() < 1e-12 && (one.x - 0.4).abs() < 1e-12 && one.angle > 0.0);
    }
}
