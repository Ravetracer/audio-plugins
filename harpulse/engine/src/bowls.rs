//! Bowls: they float on round pools, swirls carry them about, and two that meet clink.
//!
//! Time is in quarter notes. A pool has a radius of 1 and its middle at 0, 0. The water is
//! worked out in steps of a fixed length that begin at fixed places in the song, so the
//! size of the blocks makes no difference.
//!
//! What floats about and collides soon depends on everything that ever happened, and a
//! jump in the song cannot go through all of that again. So the song is divided into
//! stretches ([`Rules::stretch`]). Each begins with an arrangement of the bowls that comes
//! from the seed and its number, and towards the end of each the current takes every
//! bowl to its place in the next one. A jump only works out the stretch it lands in.
//!
//! Notes meet the grid without a trick: bowls that touch stay together until its next
//! line, and there they ring and part. So they are seen to part when they are heard.
//!
//! Nothing here allocates once a [`Bowls`] exists.

use std::f64::consts::TAU;

use crate::rain::{mix, unit};

pub const POOLS: usize = 5;
/// The most bowls in a pool.
pub const MOST: usize = 24;
pub const MOST_SWIRLS: usize = 8;

/// What a swirl does at its fastest place in a beat, at 100 %.
const STREAM: f64 = 0.28;
/// How much of a swirl's speed the water at the rim flows back inwards with.
const BACK: f64 = 0.7;
/// How soon a bowl goes with the water, a small and a big one.
const KEEN: [f64; 2] = [3.4, 1.3];
/// Bowls that rest against each other stay silent below this.
const NUDGE: f64 = 0.02;
/// Bowls have to part by this before they can clink again.
const APART: f64 = 0.01;
/// How far off the attraction is felt.
const REACH: f64 = 0.24;
/// Beats in which the water calms down to a third, and so do the bowls on it.
const CALM: f64 = 1.3;
/// Slower than this is not moving.
const STILL: f64 = 0.004;
/// Beats a sweep of the hand goes on for, at the most, in radii a beat.
const FLING: f64 = 1.6;

const EPS: f64 = 1e-6;
/// Whoever a bowl met when it was the rim.
pub const RIM: u8 = u8::MAX;
const CLINKS: usize = 64;
const MOST_HITS: usize = 512;
const MOST_HELD: usize = 128;

pub type P = [f64; 2];

fn add(a: P, b: P, by: f64) -> P {
    [a[0] + b[0] * by, a[1] + b[1] * by]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn long(a: P) -> f64 {
    dot(a, a).sqrt()
}
/// Without the last digits. Those of a sine or a power are not the same on every system,
/// and in time they would send bowls that meet to other places.
fn sure(x: f64) -> f64 {
    const PART: f64 = (1 << 24) as f64;
    (x * PART).round() / PART
}
fn ease(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Who is heard when two bowls meet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rings {
    #[default]
    Both,
    Smaller,
    Bigger,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub seed: u32,
    pub pools: usize,
    /// Bowls in each pool.
    pub count: [usize; POOLS],
    /// 0 is mostly small ones, 1 mostly big ones.
    pub size: f64,
    /// The big bowls in the first pool, the small ones in the last.
    pub sorted: bool,
    /// In each pool.
    pub swirls: usize,
    /// How fast they turn, 1 as a rule.
    pub current: f64,
    /// How far they move about, 0..1.
    pub wander: f64,
    /// 0..1.
    pub attraction: f64,
    /// How much of a blow throws bowls apart again, 0..1.
    pub rebound: f64,
    pub rings: Rings,
    /// The rim of the pool is hard, and a bowl that gets there rings.
    pub rim: bool,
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
            pools: 1,
            count: [10, 9, 8, 7, 6],
            size: 0.45,
            sorted: false,
            swirls: 3,
            current: 1.0,
            wander: 0.4,
            attraction: 0.15,
            rebound: 0.6,
            rings: Rings::Both,
            rim: false,
            quantize: 1.0,
            grid: None,
            repeat: None,
            fresh: false,
        }
    }
}

impl Rules {
    fn pools(&self) -> usize {
        self.pools.clamp(1, POOLS)
    }
    fn speed(&self) -> f64 {
        self.current.clamp(0.1, 4.0)
    }
    /// Beats from one arrangement to the next. Slow water needs longer to get the bowls
    /// there. Each length holds the shorter ones, so a change only moves the next end.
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
    /// When two bowls that touch at `t` are heard.
    fn due(&self, t: f64) -> f64 {
        let grid = self.grid.unwrap_or(0.25).max(1e-3);
        t + (((t / grid - EPS).ceil() * grid).max(t) - t) * self.quantize.clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bowl {
    pub p: P,
    /// Radii of the pool in a beat.
    pub v: P,
    /// 0 is the smallest and the highest note, 1 the biggest and the lowest.
    pub size: f64,
    /// Its radius in parts of the pool's.
    pub r: f64,
}

/// Something to play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub t: f64,
    pub size: f64,
    pub loud: f64,
    /// Random, 0..1, the same whenever this comes round; for both bowls that meet.
    pub dice: [f64; 2],
    pub pool: u8,
    pub by_hand: bool,
}

/// Two bowls that rang, for the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clink {
    pub t: f64,
    pub pool: u8,
    /// The second is [`RIM`] or the first again when there is no other.
    pub who: [u8; 2],
    pub p: P,
    pub loud: f64,
    /// The first of the hits' dice: the picture has to know what is left to chance.
    pub dice: f64,
}

/// Something done to the water by hand. Places are in a pool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch {
    /// A bowl struck.
    Tap { pool: usize, bowl: usize },
    /// A bowl taken along.
    Carry { pool: usize, bowl: usize, to: P },
    LetGo,
    /// A finger in the water, which moves that far.
    Stir { pool: usize, at: P, by: P },
    /// Something dropped there: what floats around it is pushed away.
    Splash { pool: usize, at: P },
}

/// The middle of a swirl, and which way it turns.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Swirl {
    pub p: P,
    pub way: f64,
}

/// How the water of a pool moves at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stream {
    pub swirls: [Swirl; MOST_SWIRLS],
    pub count: usize,
    /// How far from its middle a swirl is fastest, and how fast that is.
    pub wide: f64,
    pub fast: f64,
    /// It runs up to the rim instead of turning before it.
    pub hard: bool,
}

impl Stream {
    /// Radii a beat at `p`.
    #[must_use]
    pub fn at(&self, p: P) -> P {
        let mut u = [0.0; 2];
        for s in &self.swirls[..self.count] {
            let d = add(p, s.p, -1.0);
            let far = dot(d, d) / (self.wide * self.wide);
            // Fastest at `wide`, calm in the middle, and felt across the pool.
            let turn = s.way * self.fast / self.wide * 2.0 / (1.0 + far);
            u = add(u, [-d[1], d[0]], turn);
        }
        // It goes along the rim, not through it.
        let far = long(p);
        let (from, back) = if self.hard { (0.85, BACK * 0.4) } else { (0.6, BACK) };
        if far > from {
            let out = [p[0] / far, p[1] / far];
            let through = dot(u, out);
            let near = ease((far - from) / (0.94 - from));
            if through > 0.0 {
                u = add(u, out, -through * near);
            }
            // And back to the middle, or all that floats would end up there.
            u = add(u, out, -back * self.fast * near);
        }
        u
    }
}

/// What the picture needs of one moment.
#[derive(Clone, Debug)]
pub struct Scenery {
    pub pools: usize,
    pub count: [usize; POOLS],
    pub bowls: [[Bowl; MOST]; POOLS],
    /// Where the bowls are at this time; a little ahead of what has been played.
    pub time: f64,
    pub streams: [Stream; POOLS],
    /// The latest anywhere in here.
    pub clinks: [Clink; CLINKS],
    /// Goes up when bowls are somewhere else all of a sudden.
    pub leaps: u32,
    /// Nothing moves.
    pub still: bool,
    /// The bowl in somebody's hand.
    pub hand: Option<(usize, usize)>,
}

impl Default for Scenery {
    fn default() -> Self {
        Self {
            pools: 0,
            count: [0; POOLS],
            bowls: [[Bowl::default(); MOST]; POOLS],
            time: 0.0,
            streams: [Stream::default(); POOLS],
            clinks: [Clink::default(); CLINKS],
            leaps: 0,
            still: true,
            hand: None,
        }
    }
}

/// How a swirl moves about, as long as the rules are the same.
#[derive(Clone, Copy, Default)]
struct Course {
    p: P,
    way: f64,
    /// How often in a round and from where, across and down.
    sway: [P; 2],
}

/// Two bowls that touch and wait for the grid.
#[derive(Clone, Copy)]
struct Held {
    pool: usize,
    a: usize,
    /// Or the rim.
    b: Option<usize>,
    due: f64,
    /// How fast they met.
    blow: f64,
    seed: u64,
}

/// What bowls are made of.
#[derive(Clone, Copy, PartialEq)]
struct Kind {
    salt: u64,
    pools: usize,
    count: [usize; POOLS],
    size: f64,
    sorted: bool,
}

pub struct Bowls {
    rules: Rules,
    salt: u64,
    /// The seed that `salt` is made of.
    seed: u32,
    kind: Option<Kind>,
    /// Where the last block ended.
    time: f64,
    /// Where the water has got to.
    ahead: f64,
    count: [usize; POOLS],
    bowls: [[Bowl; MOST]; POOLS],
    /// Bits of those a bowl has struck and not yet parted from; bit 31 is the rim.
    met: [[u32; MOST]; POOLS],
    /// The same of those that wait in `held`.
    waits: [[u32; MOST]; POOLS],
    held: Vec<Held>,
    /// What is to be played, in order.
    hits: Vec<Hit>,
    /// Where the bowls have to be, and when.
    home: [[P; MOST]; POOLS],
    home_at: Option<f64>,
    courses: [[Course; MOST_SWIRLS]; POOLS],
    /// What they were made for: salt, swirls and beats after which all begins again.
    course: Option<(u64, usize, Option<u16>)>,
    /// How much the pumps still move, 0..1.
    level: f64,
    moving: bool,
    /// By hand, while nothing runs.
    stirred: bool,
    hand: Option<(usize, usize, P)>,
    clinks: [Clink; CLINKS],
    clink: usize,
    leaps: u32,
}

impl Default for Bowls {
    fn default() -> Self {
        Self {
            rules: Rules::default(),
            salt: 0,
            seed: 0,
            kind: None,
            time: 0.0,
            ahead: 0.0,
            count: [0; POOLS],
            bowls: [[Bowl::default(); MOST]; POOLS],
            met: [[0; MOST]; POOLS],
            waits: [[0; MOST]; POOLS],
            held: Vec::with_capacity(MOST_HELD),
            hits: Vec::with_capacity(MOST_HITS),
            home: [[[0.0; 2]; MOST]; POOLS],
            home_at: None,
            courses: [[Course::default(); MOST_SWIRLS]; POOLS],
            course: None,
            level: 0.0,
            moving: false,
            stirred: false,
            hand: None,
            clinks: [Clink::default(); CLINKS],
            clink: 0,
            leaps: 0,
        }
    }
}

const AT_RIM: u32 = 1 << 31;

/// Moves bowls apart until none overlap and all are in the pool.
fn spread(p: &mut [P], r: &[f64], gap: f64) {
    for _ in 0..60 {
        let mut moved = false;
        for i in 0..p.len() {
            for j in i + 1..p.len() {
                let d = add(p[j], p[i], -1.0);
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
            let (far, most) = (long(p[i]), 1.0 - r[i] - gap);
            if far > most {
                p[i] = [p[i][0] * most / far, p[i][1] * most / far];
            }
        }
        if !moved {
            break;
        }
    }
}

impl Bowls {
    #[must_use]
    pub fn time(&self) -> f64 {
        self.time
    }
    /// Nothing moves any more, and nothing is still to be heard.
    #[must_use]
    pub fn still(&self) -> bool {
        !self.moving && self.hits.is_empty() && self.hand.is_none()
    }

    pub fn show(&self, s: &mut Scenery) {
        s.pools = self.rules.pools();
        s.count = self.count;
        s.bowls = self.bowls;
        s.time = self.ahead;
        for (n, to) in s.streams.iter_mut().enumerate() {
            *to = self.stream(n, self.ahead);
        }
        s.clinks = self.clinks;
        s.leaps = self.leaps;
        s.still = self.still();
        s.hand = self.hand.map(|h| (h.0, h.1));
    }

    fn hash(&self, what: u64, n: i64) -> u64 {
        mix(mix(self.salt ^ what << 40) ^ n.cast_unsigned())
    }

    /// Goes on under other rules: the bowls stay where they are.
    pub fn carry(&mut self, w: &Rules, salt: u64) {
        self.reseed(w, salt);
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
        self.let_part();
        self.hits.clear();
    }

    /// Nobody waits for anybody.
    fn let_part(&mut self) {
        self.held.clear();
        self.waits = [[0; MOST]; POOLS];
    }

    fn calm(&mut self) {
        self.bowls.iter_mut().flatten().for_each(|b| b.v = [0.0; 2]);
        self.level = 0.0;
        self.moving = false;
        self.stirred = false;
    }

    /// As it was before anything happened.
    pub fn clear(&mut self) {
        self.calm();
        self.let_part();
        self.hits.clear();
        self.hand = None;
        self.kind = None;
        self.time = 0.0;
        self.ahead = 0.0;
        self.clinks.fill(Clink::default());
        self.leaps = self.leaps.wrapping_add(1);
    }

    // ---- bowls -------------------------------------------------------------

    /// Bowls as the rules want them. Returns whether they are others than before.
    fn measure(&mut self) -> bool {
        let w = self.rules;
        self.plot();
        let pools = w.pools();
        let count = std::array::from_fn(|n| if n < pools { w.count[n].clamp(1, MOST) } else { 0 });
        let kind = Kind { salt: self.salt, pools, count, size: w.size, sorted: w.sorted };
        if self.kind == Some(kind) {
            return false;
        }
        self.kind = Some(kind);
        self.home_at = None;
        let skew = sure(2f64.powf(4.0 * (0.5 - w.size.clamp(0.0, 1.0))));
        let mut full = 0.0f64;
        #[allow(clippy::cast_precision_loss)]
        for (n, pool) in self.bowls.iter_mut().enumerate() {
            let from = unit(mix(mix(kind.salt ^ 1 << 40) ^ n as u64));
            for (i, b) in pool.iter_mut().enumerate() {
                // Far from each other whatever their number is, and one more changes none.
                let u = (from + i as f64 * 0.618_033_988_75).fract();
                let u = sure(u.powf(skew));
                b.size = if w.sorted { ((pools - 1).saturating_sub(n) as f64 + u) / pools as f64 } else { u };
                b.r = 0.05 + 0.088 * b.size;
            }
            full = full.max(pool[..count[n]].iter().map(|b| b.r * b.r).sum());
        }
        // Few are bigger, and many must still have water between them. The same for all
        // pools: a size is a note.
        #[allow(clippy::cast_precision_loss)]
        let few = sure((14.0 / count.iter().copied().max().unwrap_or(1) as f64).powf(0.22).clamp(0.85, 1.3));
        let by = few.min((0.34 / full.max(1e-9)).sqrt());
        self.bowls.iter_mut().flatten().for_each(|b| b.r *= by);

        // New ones appear where there is room for them.
        for n in 0..POOLS {
            let (was, now) = (self.count[n], count[n]);
            self.count[n] = now;
            if now > was {
                let at = self.arrangement(n, self.start_of(self.ahead));
                for i in was..now {
                    (self.bowls[n][i].p, self.bowls[n][i].v) = (at[i], [0.0; 2]);
                    (self.met[n][i], self.waits[n][i]) = (0, 0);
                }
            }
            // Bowls that are gone have met nobody.
            #[allow(clippy::cast_possible_truncation)]
            let there = AT_RIM | (((1u64 << now) - 1) as u32);
            self.met[n].iter_mut().chain(&mut self.waits[n]).for_each(|m| *m &= there);
        }
        let count = self.count;
        self.held.retain(|h| h.a < count[h.pool] && h.b.is_none_or(|b| b < count[h.pool]));
        self.hand = self.hand.filter(|h| h.1 < count[h.0]);
        true
    }

    /// The beginning of the stretch `t` is in.
    fn start_of(&self, t: f64) -> f64 {
        let long = self.rules.stretch();
        (t / long + EPS).floor() * long
    }

    /// Where the bowls of a pool are when a stretch begins at `t`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    fn arrangement(&self, pool: usize, t: f64) -> [P; MOST] {
        let n = if self.rules.repeat.is_some() { 0 } else { t.round() as i64 };
        let seed = self.hash(2, n * 8 + pool as i64);
        let mut p = [[0.0; 2]; MOST];
        let mut r = [0.0; MOST];
        let count = self.count[pool];
        for i in 0..count {
            let dice = |k: u64| unit(mix(seed ^ (i as u64 * 2 + k)));
            r[i] = self.bowls[pool][i].r;
            let (far, turn) = ((1.0 - r[i]) * dice(0).sqrt(), TAU * dice(1));
            p[i] = [far * sure(turn.cos()), far * sure(turn.sin())];
        }
        spread(&mut p[..count], &r[..count], 0.02);
        p
    }

    /// Every bowl to its place at the beginning of a stretch.
    fn lay(&mut self, t: f64) {
        for n in 0..self.rules.pools() {
            let at = if self.home_at == Some(t) { self.home[n] } else { self.arrangement(n, t) };
            let stream = self.stream(n, t);
            for i in 0..self.count[n] {
                if self.hand.is_some_and(|h| (h.0, h.1) == (n, i)) {
                    continue;
                }
                self.bowls[n][i].p = at[i];
                self.bowls[n][i].v = stream.at(at[i]);
                self.met[n][i] = 0;
            }
        }
        self.let_part();
        self.leaps = self.leaps.wrapping_add(1);
    }

    // ---- the water ---------------------------------------------------------

    /// Where the swirls are and how they move about.
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_wrap)]
    fn plot(&mut self) {
        let count = self.rules.swirls.clamp(1, MOST_SWIRLS);
        let what = Some((self.salt, count, self.rules.repeat));
        if self.course == what {
            return;
        }
        self.course = what;
        let many = count as f64;
        for pool in 0..POOLS {
            let dice = |i: usize, k: usize| unit(self.hash(3, ((pool * 16 + i) * 8 + k) as i64));
            // Around the middle, neighbours turning like wheels.
            let turn = TAU * dice(15, 0);
            let first = if dice(15, 1) < 0.5 { 1.0 } else { -1.0 };
            let out = if count == 1 { 0.12 } else { 0.34 + 0.03 * many };
            let mut all = [Course::default(); MOST_SWIRLS];
            for i in 0..count {
                let a = turn + TAU * (i as f64 + 0.5 * (dice(i, 0) - 0.5)) / many;
                // Whole numbers: they are back where they were when everything begins again.
                let often = |k: usize| if self.rules.repeat.is_some() { 1.0 + (dice(i, k) * 2.0).floor() } else { 2.0 + (dice(i, k) * 4.0).floor() };
                all[i] = Course {
                    p: [out * sure(a.cos()), out * sure(a.sin())],
                    way: if i % 2 == 0 { first } else { -first },
                    sway: [[often(1), dice(i, 2)], [often(3), dice(i, 4)]],
                };
            }
            self.courses[pool] = all;
        }
    }

    #[allow(clippy::cast_precision_loss)]
    fn stream(&self, pool: usize, t: f64) -> Stream {
        let w = &self.rules;
        let count = self.course.map_or(0, |c| c.1);
        let many = count.max(1) as f64;
        let (round, far) = w.repeat.map_or((64.0, 1.0), |n| (f64::from(n.max(2)), (f64::from(n) / 16.0).min(1.0)));
        let far = far * 0.3 * w.wander.clamp(0.0, 1.0);
        let mut s = Stream {
            count,
            wide: 0.5 / many.sqrt() + 0.06,
            fast: STREAM * w.speed() * self.level / sure(many.powf(0.25)),
            hard: w.rim,
            ..Stream::default()
        };
        for (s, c) in s.swirls[..count].iter_mut().zip(&self.courses[pool]) {
            let sway = c.sway.map(|[often, from]| far * sure((TAU * (often * t / round + from)).sin()));
            *s = Swirl { p: add(c.p, sway, 1.0), way: c.way };
        }
        s
    }

    /// One step of the water, from [`Self::ahead`] on.
    fn step(&mut self, open: bool) {
        let w = self.rules;
        let h = w.step();
        let from = self.ahead;
        // Steps end at multiples of their length, whatever was before.
        let to = ((from / h + EPS).floor() + 1.0) * h;
        let h = to - from;
        self.level = if open { 1.0 } else { self.level * sure((-h / CALM).exp()) };
        let end = self.start_of(from) + w.stretch();
        let last = (w.stretch() / 4.0).max((w.stretch() / 2.0).min(8.0));
        // How much bowls heed where they have to be.
        let homing = if open { ease((from - (end - last)) / (last * 0.6)) } else { 0.0 };
        if homing > 0.0 && self.home_at != Some(end) {
            for n in 0..w.pools() {
                self.home[n] = self.arrangement(n, end);
            }
            self.home_at = Some(end);
        }
        let first = self.hits.len();
        for n in 0..w.pools() {
            self.flow(n, from, h, homing, end);
            self.meet(n, from, to, if open { end } else { f64::INFINITY });
        }
        self.part(to);
        let new = &mut self.hits[first..];
        new.sort_unstable_by(|a, b| a.t.total_cmp(&b.t).then(a.pool.cmp(&b.pool)).then(b.size.total_cmp(&a.size)));
        self.ahead = to;
        if open && to >= end - EPS {
            self.lay(end);
        }
    }

    /// Bowls go with the water, and each other's way.
    fn flow(&mut self, n: usize, t: f64, h: f64, homing: f64, end: f64) {
        let w = self.rules;
        let speed = w.speed();
        let count = self.count[n];
        let stream = self.stream(n, t);
        let hand = self.hand.filter(|h| h.0 == n);
        let mut pull = [[0.0; 2]; MOST];
        let attraction = w.attraction.clamp(0.0, 1.0) * self.level * speed * speed * (1.0 - homing);
        if attraction > 0.0 {
            for i in 0..count {
                for j in i + 1..count {
                    let (a, b) = (&self.bowls[n][i], &self.bowls[n][j]);
                    let d = add(b.p, a.p, -1.0);
                    if d[0].abs().max(d[1].abs()) > REACH + a.r + b.r {
                        continue;
                    }
                    let far = long(d).max(1e-6);
                    let gap = far - a.r - b.r;
                    if gap < REACH && self.met[n][i] & 1 << j == 0 {
                        let by = attraction * 0.5 * (1.0 - gap.max(0.0) / REACH) / far;
                        let all = a.r + b.r;
                        pull[i] = add(pull[i], d, by * b.r / all);
                        pull[j] = add(pull[j], d, -by * a.r / all);
                    }
                }
            }
        }
        for i in 0..count {
            let b = &mut self.bowls[n][i];
            if let Some((_, _, to)) = hand.filter(|h| h.1 == i) {
                let v = [(to[0] - b.p[0]) / h, (to[1] - b.p[1]) / h];
                let fast = long(v);
                let by = if fast > 3.0 { 3.0 / fast } else { 1.0 };
                b.v = [v[0] * by, v[1] * by];
                b.p = add(b.p, b.v, h);
                continue;
            }
            let mut to = stream.at(b.p);
            let mut keen = if self.level > 0.05 { (KEEN[0] + (KEEN[1] - KEEN[0]) * b.size) * speed } else { 0.0 }.max(1.0 / CALM);
            if homing > 0.0 {
                let d = add(self.home[n][i], b.p, -1.0);
                let by = 1.0 / (end - t).max(h);
                let by = by.min(1.5 * speed.max(0.6) / long(d).max(1e-9));
                to = add([to[0] * (1.0 - homing), to[1] * (1.0 - homing)], d, by * homing);
                keen += (10.0 - keen).max(0.0) * homing;
            }
            let by = 1.0 - sure((-keen * h).exp());
            b.v = add(b.v, add(to, b.v, -1.0), by);
            b.v = add(b.v, pull[i], h);
            // The water piles up a little before the rim, where that is not to be heard.
            let far = long(b.p);
            let gap = 1.0 - b.r - far;
            if !w.rim && gap < 0.07 {
                let out = [b.p[0] / far, b.p[1] / far];
                let through = dot(b.v, out);
                let most = gap.max(0.0) * 1.5 * speed;
                if through > most {
                    b.v = add(b.v, out, most - through);
                }
            }
            b.p = add(b.p, b.v, h);
        }
    }

    /// Bowls that have come to touch.
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    fn meet(&mut self, n: usize, from: f64, to: f64, end: f64) {
        let w = self.rules;
        let h = to - from;
        let nudge = NUDGE * w.speed().min(1.0);
        let hand = self.hand.filter(|h| h.0 == n).map(|h| h.1);
        // Steps have numbers, and dice are thrown by them.
        let seed = self.hash(4, (from * 32.0).round() as i64 * 8 + n as i64);
        for i in 0..self.count[n] {
            for j in i + 1..self.count[n] {
                let (a, b) = (self.bowls[n][i], self.bowls[n][j]);
                let d = add(b.p, a.p, -1.0);
                let need = a.r + b.r;
                if d[0].abs().max(d[1].abs()) > need + APART {
                    self.met[n][i] &= !(1 << j);
                    continue;
                }
                let far = long(d);
                if far > need + APART {
                    self.met[n][i] &= !(1 << j);
                }
                let waits = self.waits[n][i] & 1 << j != 0;
                if far >= need && !waits {
                    continue;
                }
                let dir = if far > 1e-9 { [d[0] / far, d[1] / far] } else { [1.0, 0.0] };
                // The heavier one gives way less, and a hand not at all.
                let heavy = |k: usize, b: &Bowl| if hand == Some(k) { 0.0 } else { 1.0 / (b.r * b.r) };
                let (ma, mb) = (heavy(i, &a), heavy(j, &b));
                let all = ma + mb;
                let (sa, sb) = (ma / all, mb / all);
                let blow = dot(add(a.v, b.v, -1.0), dir);
                if blow > nudge && !waits && self.met[n][i] & 1 << j == 0 && self.held.len() < MOST_HELD {
                    let at = from + h * (1.0 - (need - far) / (blow * h)).clamp(0.0, 1.0);
                    let due = w.due(at);
                    if due < end - EPS {
                        self.held.push(Held { pool: n, a: i, b: Some(j), due, blow, seed: mix(seed ^ (i * MOST + j) as u64) });
                        self.met[n][i] |= 1 << j;
                        self.waits[n][i] |= 1 << j;
                    }
                }
                if blow > 0.0 || waits {
                    self.bowls[n][i].v = add(a.v, dir, -blow * sa);
                    self.bowls[n][j].v = add(b.v, dir, blow * sb);
                }
                self.bowls[n][i].p = add(a.p, dir, -(need - far) * sa);
                self.bowls[n][j].p = add(b.p, dir, (need - far) * sb);
            }
        }
        for i in 0..self.count[n] {
            let b = self.bowls[n][i];
            let (far, most) = (long(b.p), 1.0 - b.r);
            if far < most - APART {
                self.met[n][i] &= !AT_RIM;
            }
            let waits = self.waits[n][i] & AT_RIM != 0;
            if far <= most && !waits {
                continue;
            }
            let out = [b.p[0] / far.max(1e-9), b.p[1] / far.max(1e-9)];
            let blow = dot(b.v, out);
            if w.rim && blow > nudge && !waits && self.met[n][i] & AT_RIM == 0 && self.held.len() < MOST_HELD {
                let at = from + h * (1.0 - (far - most) / (blow * h)).clamp(0.0, 1.0);
                let due = w.due(at);
                if due < end - EPS {
                    self.held.push(Held { pool: n, a: i, b: None, due, blow, seed: mix(seed ^ (MOST * MOST + i) as u64) });
                    self.met[n][i] |= AT_RIM;
                    self.waits[n][i] |= AT_RIM;
                }
            }
            if blow > 0.0 || waits {
                self.bowls[n][i].v = add(b.v, out, -blow);
            }
            self.bowls[n][i].p = add(b.p, out, most - far);
        }
    }

    /// Those whose time has come before `to` ring and part.
    #[allow(clippy::cast_possible_truncation)]
    fn part(&mut self, to: f64) {
        let w = self.rules;
        let speed = w.speed();
        let mut k = 0;
        while k < self.held.len() {
            let c = self.held[k];
            if c.due >= to - EPS {
                k += 1;
                continue;
            }
            self.held.swap_remove(k);
            let n = c.pool;
            self.waits[n][c.a] &= !c.b.map_or(AT_RIM, |b| 1 << b);
            let a = self.bowls[n][c.a];
            let back = c.blow * (0.15 + 0.85 * w.rebound.clamp(0.0, 1.0)) + 0.05 * speed;
            let loud = (0.12 + 0.88 * (c.blow / (0.42 * speed.sqrt())).powf(0.75)).clamp(0.0, 1.0);
            let dice = [unit(c.seed), unit(mix(c.seed))];
            let mut ring = |b: &Bowl| {
                if self.hits.len() < MOST_HITS {
                    self.hits.push(Hit { t: c.due, size: b.size, loud, dice, pool: n as u8, by_hand: false });
                }
            };
            let (at, other) = if let Some(j) = c.b {
                let b = self.bowls[n][j];
                let (big, small) = if a.size >= b.size { (a, b) } else { (b, a) };
                if w.rings != Rings::Smaller {
                    ring(&big);
                }
                if w.rings != Rings::Bigger {
                    ring(&small);
                }
                let d = add(b.p, a.p, -1.0);
                let far = long(d).max(1e-9);
                let dir = [d[0] / far, d[1] / far];
                let heavy = |k: usize, b: &Bowl| {
                    if self.hand.is_some_and(|h| (h.0, h.1) == (n, k)) { 0.0 } else { 1.0 / (b.r * b.r) }
                };
                let (ma, mb) = (heavy(c.a, &a), heavy(j, &b));
                self.bowls[n][c.a].v = add(a.v, dir, -back * ma / (ma + mb));
                self.bowls[n][j].v = add(b.v, dir, back * mb / (ma + mb));
                (add(a.p, dir, a.r), j as u8)
            } else {
                ring(&a);
                let far = long(a.p).max(1e-9);
                let out = [a.p[0] / far, a.p[1] / far];
                self.bowls[n][c.a].v = add(a.v, out, -back);
                (out, RIM)
            };
            self.log(Clink { t: c.due, pool: n as u8, who: [c.a as u8, other], p: at, loud, dice: dice[0] });
        }
    }

    fn log(&mut self, c: Clink) {
        self.clinks[self.clink] = c;
        self.clink = (self.clink + 1) % CLINKS;
    }

    // ---- by hand -----------------------------------------------------------

    /// What was done by hand since the last block.
    pub fn touch(&mut self, w: &Rules, what: Touch) {
        self.idle(w);
        let there = |n: usize| n < self.rules.pools();
        match what {
            Touch::Tap { pool, bowl } if there(pool) && bowl < self.count[pool] => {
                let b = self.bowls[pool][bowl];
                #[allow(clippy::cast_possible_truncation)]
                let n = pool as u8;
                let hit = Hit { t: self.time, size: b.size, loud: 0.8, dice: [0.0, 0.8], pool: n, by_hand: true };
                if self.hits.len() < MOST_HITS {
                    self.hits.insert(0, hit);
                }
                #[allow(clippy::cast_possible_truncation)]
                let who = [bowl as u8; 2];
                self.log(Clink { t: self.time, pool: n, who, p: b.p, loud: 0.8, dice: 0.0 });
                return;
            }
            Touch::Carry { pool, bowl, to } if there(pool) && bowl < self.count[pool] => {
                let (far, most) = (long(to), 1.0 - self.bowls[pool][bowl].r);
                let to = if far > most { [to[0] * most / far, to[1] * most / far] } else { to };
                self.hand = Some((pool, bowl, to));
            }
            Touch::LetGo => {
                let Some((n, i, _)) = self.hand.take() else { return };
                let v = &mut self.bowls[n][i].v;
                let by = (FLING / long(*v).max(1e-9)).min(1.0);
                *v = [v[0] * by, v[1] * by];
            }
            Touch::Stir { pool, at, by } if there(pool) => self.push(pool, at, 0.3, |_| add([0.0; 2], by, 2.2)),
            Touch::Splash { pool, at } if there(pool) => {
                self.push(pool, at, 0.32, |d| {
                    let far = long(d).max(0.02);
                    [d[0] / far * 0.75, d[1] / far * 0.75]
                });
            }
            _ => return,
        }
        self.stirred = true;
        self.moving = true;
    }

    /// Something that moves the water around a place.
    fn push(&mut self, pool: usize, at: P, wide: f64, by: impl Fn(P) -> P) {
        for b in &mut self.bowls[pool][..self.count[pool]] {
            let d = add(b.p, at, -1.0);
            b.v = add(b.v, by(d), (-dot(d, d) / (wide * wide)).exp());
            let much = (2.0 * FLING / long(b.v).max(1e-9)).min(1.0);
            b.v = [b.v[0] * much, b.v[1] * much];
        }
    }

    // ---- time --------------------------------------------------------------

    /// While nothing runs: the bowls there are to be, at rest.
    pub fn idle(&mut self, w: &Rules) {
        let new = self.kind.is_none();
        let other = new || (w.seed != self.seed && !w.fresh);
        self.rules = *w;
        if other {
            self.reseed(w, 0);
        }
        if !self.measure() {
            return;
        }
        // What rang before is not to be seen again.
        if !self.moving {
            self.clinks.fill(Clink::default());
        }
        if other {
            self.level = 0.0;
            self.lay(self.start_of(self.ahead));
            self.calm();
        } else if !self.moving {
            for n in 0..w.pools() {
                let count = self.count[n];
                let mut p = self.bowls[n].map(|b| b.p);
                let r = self.bowls[n].map(|b| b.r);
                spread(&mut p[..count], &r[..count], 0.004);
                self.bowls[n].iter_mut().zip(p).for_each(|(b, p)| b.p = p);
            }
            self.leaps = self.leaps.wrapping_add(1);
        }
    }

    /// To `t` in the song: the bowls are where they would be.
    pub fn seek(&mut self, w: &Rules, t: f64, salt: u64) {
        self.rules = *w;
        self.reseed(w, salt);
        self.measure();
        self.home_at = None;
        self.hits.clear();
        self.level = 1.0;
        self.ahead = self.start_of(t);
        self.hand = None;
        self.lay(self.ahead);
        // What rang on the way there is over.
        self.clinks.fill(Clink::default());
        while self.ahead < t - EPS {
            self.step(true);
            self.hits.retain(|h| h.t >= t - EPS);
        }
        self.clinks.iter_mut().filter(|c| c.t < t - EPS).for_each(|c| *c = Clink::default());
        self.time = t;
        self.moving = true;
        self.stirred = false;
        self.leaps = self.leaps.wrapping_add(1);
    }

    /// From where the last call ended to `to`; what is to be played goes to `out`, in
    /// order. With the pumps off, what still moves goes on until it lies still.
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
        if !open && self.held.is_empty() && self.hand.is_none() {
            let count = self.count;
            let moves = self.bowls.iter().zip(count).any(|(b, n)| b[..n].iter().any(|b| long(b.v) > STILL));
            if !moves {
                self.calm();
            }
        }
    }
}
