//! Life: Conway's Game of Life on a board of notes.
//!
//! Every row is a note, the lowest at the bottom. Swept, the columns are steps in time:
//! a playhead goes across, plays the cells it meets, and with every pass the board moves
//! on by a generation. Or a generation comes with every step, and what is born in it
//! plays. The edges are joined: what leaves on one side comes in on the other.
//!
//! What is stored is the painting, generation 0. The generation at a place in the song
//! follows from the painting alone, so a place always plays the same; after a jump the
//! generations up to there are gone through again. That stays cheap because rows are bits
//! and because the painting comes back after [`WORLD`] generations at the latest. A
//! painting changed while it plays goes on from where it is until the next jump.
//!
//! Time is in quarter notes. Nothing here allocates.

use crate::rain::{mix, unit};

pub const MAX_ROWS: usize = 32;
pub const MAX_COLUMNS: usize = 32;
/// The smallest board either way.
pub const LEAST: usize = 8;
/// After this many generations the painting comes back, or a jump far into a song would
/// take too long.
pub const WORLD: i64 = 4096;
/// A cell gets no older.
pub const OLDEST: u8 = 15;
/// Parts of a cell's touch that are left after a generation, of what it can lose.
const FADES: f64 = 0.72;
/// How far ahead it is looked how long a newborn cell lives.
const LIVES: usize = 32;
/// How often a board that stands still, or that goes back and forth, is let play.
const STILL: u8 = 2;
const BLINKS: u8 = 3;

/// Rounding allowance, at both ends of a block alike.
const EPS: f64 = 1e-6;
const PLAYED: usize = 64;

/// Cells as bits: a row each, the lowest first, column 0 the lowest bit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Board(pub [u32; MAX_ROWS]);

fn mask(columns: usize) -> u32 {
    if columns >= 32 { u32::MAX } else { (1 << columns) - 1 }
}

impl Board {
    /// From lines as they are seen, the highest row first; anything but a dot or a space
    /// is a cell.
    pub fn read<'a>(lines: impl DoubleEndedIterator<Item = &'a str>) -> Self {
        let mut b = Self::default();
        for (row, line) in b.0.iter_mut().zip(lines.rev()) {
            *row = line.chars().take(32).enumerate().filter(|c| !matches!(c.1, '.' | ' ')).fold(0, |m, c| m | 1 << c.0);
        }
        b
    }
    #[must_use]
    pub fn has(&self, row: usize, column: usize) -> bool {
        self.0[row % MAX_ROWS] >> (column % 32) & 1 == 1
    }
    pub fn set(&mut self, row: usize, column: usize, on: bool) {
        let (r, bit) = (&mut self.0[row % MAX_ROWS], 1 << (column % 32));
        if on { *r |= bit } else { *r &= !bit }
    }
    #[must_use]
    pub fn count(&self) -> usize {
        self.0.iter().map(|r| r.count_ones() as usize).sum()
    }
    #[must_use]
    pub fn empty(&self) -> bool {
        self.0.iter().all(|r| *r == 0)
    }
    /// What of it is on a board of this size.
    #[must_use]
    pub fn cut(&self, rows: usize, columns: usize) -> Self {
        let m = mask(columns);
        Self(std::array::from_fn(|r| if r < rows { self.0[r] & m } else { 0 }))
    }
    /// This, but on a board of that size what `seen` is.
    #[must_use]
    pub fn with(&self, seen: &Self, rows: usize, columns: usize) -> Self {
        let m = mask(columns);
        Self(std::array::from_fn(|r| if r < rows { self.0[r] & !m | seen.0[r] & m } else { self.0[r] }))
    }
    /// Moved up and to the right, round the edges.
    #[must_use]
    pub fn moved(&self, up: i32, right: i32, rows: usize, columns: usize) -> Self {
        let seen = self.cut(rows, columns);
        let mut to = Self::default();
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::cast_sign_loss)]
        for r in 0..rows {
            let (from, by) = ((r as i32 - up).rem_euclid(rows as i32), right.rem_euclid(columns as i32) as u32);
            let v = u64::from(seen.0[from as usize]) << by;
            to.0[r] = (v | v >> columns) as u32 & mask(columns);
        }
        self.with(&to, rows, columns)
    }
    /// With so many cells, more or fewer than there are: those that come and go are
    /// always the same ones for the same `seed`.
    #[must_use]
    pub fn filled(&self, count: usize, seed: u64, rows: usize, columns: usize) -> Self {
        let mut b = *self;
        let mut now = self.cut(rows, columns).count();
        while now != count.min(rows * columns) {
            let grow = now < count;
            let dice = |c: &(usize, usize)| mix(seed ^ (c.0 * 32 + c.1) as u64);
            let all = (0..rows).flat_map(|r| (0..columns).map(move |c| (r, c))).filter(|c| b.has(c.0, c.1) != grow);
            // The first to come is the last to go.
            let next = if grow { all.min_by_key(dice) } else { all.max_by_key(dice) };
            let Some((r, c)) = next else { break };
            b.set(r, c, grow);
            now = if grow { now + 1 } else { now - 1 };
        }
        b
    }
    /// With a pattern on it, its middle at a cell, round the edges.
    #[must_use]
    pub fn stamped(&self, cells: &[(i32, i32)], row: usize, column: usize, rows: usize, columns: usize) -> Self {
        let mut b = *self;
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::cast_sign_loss)]
        for (r, c) in cells {
            let at = |v: usize, by: i32, of: usize| (v as i32 + by).rem_euclid(of as i32) as usize;
            b.set(at(row, *r, rows), at(column, *c, columns), true);
        }
        b
    }
    fn hash(&self) -> u64 {
        self.0.iter().fold(0x4C1F_E5EE_D000_0001, |h, r| mix(h ^ u64::from(*r)))
    }
}

/// Patterns to paint with: a name and its lines, the highest first.
pub const STAMPS: &[(&str, &[&str])] = &[
    ("Glider", &[".#.", "..#", "###"]),
    ("Spaceship", &[".#..#", "#....", "#...#", "####."]),
    ("Blinker", &["###"]),
    ("Beacon", &["##..", "##..", "..##", "..##"]),
    (
        "Pulsar",
        &[
            "..###...###..", ".............", "#....#.#....#", "#....#.#....#", "#....#.#....#", "..###...###..",
            ".............", "..###...###..", "#....#.#....#", "#....#.#....#", "#....#.#....#", ".............",
            "..###...###..",
        ],
    ),
    ("R-pentomino", &[".##", "##.", ".#."]),
    ("Acorn", &[".#.....", "...#...", "##..###"]),
];

/// The cells of a stamp around its middle, up and to the right, after so many quarter
/// turns.
#[must_use]
pub fn stamp(which: usize, turns: u8) -> Vec<(i32, i32)> {
    let lines = STAMPS[which.min(STAMPS.len() - 1)].1;
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    let (up, right) = ((lines.len() / 2) as i32, (lines[0].len() / 2) as i32);
    let all = lines.iter().zip(0..).flat_map(|(l, r)| l.chars().zip(0..).filter(|c| c.0 == '#').map(move |c| (r, c.1)));
    all.map(|(r, c)| (0..turns % 4).fold((up - r, c - right), |(y, x), _| (-x, y))).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    /// Columns are steps in time, a generation a pass.
    #[default]
    Sweep,
    /// A generation a step, and newborn cells play.
    Births,
}

/// What happens when a board has died out or does nothing new.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum End {
    /// The painting comes back.
    #[default]
    Again,
    /// A few new cells.
    Sprinkle,
    /// Nothing.
    Rest,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub way: Way,
    /// Beats.
    pub step: f64,
    pub rows: usize,
    pub columns: usize,
    /// No generation after the painting, and so no births.
    pub hold: bool,
    pub end: End,
    /// The painting comes back after so many generations.
    pub repeat: Option<u16>,
    /// The most notes at once.
    pub most: usize,
    /// How much softer cells get as they grow old, 0..1.
    pub fade: f64,
    /// Neighbours in a row are one long note; of births, a note is as long as the cell
    /// lives.
    pub join: bool,
    /// Other dice at every start.
    pub fresh: bool,
    /// How often a cell that comes to play does, 0..1.
    pub chance: f64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            way: Way::Sweep,
            step: 0.25,
            rows: 16,
            columns: 16,
            hold: false,
            end: End::Again,
            repeat: None,
            most: 8,
            fade: 0.5,
            join: false,
            fresh: false,
            chance: 1.0,
        }
    }
}

impl Rules {
    fn put_right(mut self) -> Self {
        self.rows = self.rows.clamp(LEAST, MAX_ROWS);
        self.columns = self.columns.clamp(LEAST, MAX_COLUMNS);
        self.step = self.step.max(1e-3);
        self
    }
    /// Steps from one generation to the next.
    fn pass(&self) -> i64 {
        #[allow(clippy::cast_possible_wrap)]
        match self.way {
            Way::Sweep => self.columns as i64,
            Way::Births => 1,
        }
    }
    fn world(&self) -> i64 {
        self.repeat.map_or(WORLD, |n| i64::from(n.max(1)))
    }
    /// Whether the same time is another place on the board.
    fn differs(&self, o: &Self) -> bool {
        let what = |r: &Self| (r.way, r.step.to_bits(), r.rows, r.columns, r.end, r.repeat);
        what(self) != what(o)
    }
}

/// Something to play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub t: f64,
    pub row: usize,
    pub loud: f64,
    /// Beats it goes on for, beyond a note's length.
    pub longer: f64,
    /// Random, 0..1, the same whenever this comes round.
    pub dice: f64,
}

/// What played, for the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Played {
    pub t: f64,
    pub row: usize,
    /// The cells of that row that did.
    pub cells: u32,
    pub loud: f64,
    /// Beats it sounds beyond a note's length.
    pub longer: f64,
}

/// A generation.
#[derive(Clone, Copy, Debug, Default)]
struct World {
    /// Its number in the song.
    number: i64,
    cells: Board,
    /// The generation before it.
    before: Board,
    /// How old each cell is, in binary.
    age: [Board; 4],
    /// For how many generations nothing new has happened.
    still: u8,
}

impl World {
    fn new(painting: &Board, r: &Rules, number: i64) -> Self {
        Self { number, cells: painting.cut(r.rows, r.columns), ..Self::default() }
    }

    fn age(&self, row: usize, column: usize) -> u8 {
        self.age.iter().zip(0..).fold(0, |n, (a, bit)| n | u8::from(a.has(row, column)) << bit)
    }

    /// Cells of this row that were not there in the generation before.
    fn born(&self, row: usize) -> u32 {
        self.cells.0[row] & !self.age.iter().fold(0, |m, a| m | a.0[row])
    }

    /// The next generation of these cells, by the rules everyone knows: a cell with two or
    /// three neighbours lives on, and one is born where there are three.
    fn follow(cells: &Board, r: &Rules) -> Board {
        let (m, last) = (mask(r.columns), r.columns as u32 - 1);
        let mut to = Board::default();
        // Of three cells side by side: how many, in binary.
        let sums: [[u32; 2]; MAX_ROWS] = std::array::from_fn(|i| {
            let c = cells.0[i];
            let (a, b) = ((c << 1 | c >> last) & m, c >> 1 | (c & 1) << last);
            [a ^ b ^ c, a & b | c & (a | b)]
        });
        for i in 0..r.rows {
            let c = cells.0[i];
            let (a, b) = ((c << 1 | c >> last) & m, c >> 1 | (c & 1) << last);
            let ([u1, u2], [d1, d2]) = (sums[if i + 1 < r.rows { i + 1 } else { 0 }], sums[if i > 0 { i - 1 } else { r.rows - 1 }]);
            let (s1, s2) = (a ^ b, a & b);
            let (ones, carry) = (u1 ^ d1 ^ s1, u1 & d1 | s1 & (u1 | d1));
            // Exactly one pair, and one more or the cell itself.
            let pair = (u2 ^ d2 ^ s2 ^ carry) & !(u2 & d2 | s2 & carry);
            to.0[i] = pair & (ones | c) & m;
        }
        to
    }

    fn next(&mut self, painting: &Board, r: &Rules, salt: u64) {
        let number = self.number + 1;
        if r.hold {
            self.number = number;
            return;
        }
        if number.rem_euclid(r.world()) == 0 {
            *self = Self::new(painting, r, number);
            return;
        }
        let mut cells = Self::follow(&self.cells, r);
        self.still = if cells == self.cells || cells == self.before { self.still + 1 } else { 0 };
        let over = cells.empty() || self.still >= if cells == self.cells { STILL } else { BLINKS };
        if over && r.end == End::Again {
            *self = Self::new(painting, r, number);
            return;
        }
        if over && r.end == End::Sprinkle {
            self.still = 0;
            for k in 0..1 + (r.rows * r.columns / 100) as u64 {
                let h = mix(mix(salt ^ number.cast_unsigned()) ^ k);
                let what = h & 0x1FF;
                // Fewer than that come to nothing.
                let what = if what.count_ones() < 4 { what ^ 0x1FF } else { what };
                #[allow(clippy::cast_possible_truncation)]
                let (row, column) = ((h >> 16) as usize % r.rows, (h >> 32) as usize % r.columns);
                for i in 0..9 {
                    if what >> i & 1 == 1 {
                        cells.set((row + i / 3) % r.rows, (column + i % 3) % r.columns, true);
                    }
                }
            }
        }
        self.still = self.still.min(100);
        for i in 0..r.rows {
            // One more for all that were there, until it is the most.
            let stays = cells.0[i] & self.cells.0[i];
            let full = self.age.iter().fold(stays, |m, a| m & a.0[i]);
            let mut carry = stays & !full;
            for a in &mut self.age {
                let was = a.0[i] & stays;
                a.0[i] = was ^ carry;
                carry &= was;
            }
        }
        self.before = self.cells;
        self.cells = cells;
        self.number = number;
    }
}

/// What the picture needs of one moment.
#[derive(Clone, Copy, Debug)]
pub struct Show {
    pub time: f64,
    pub cells: Board,
    age: [Board; 4],
    /// How many generations it is since the song began, or since the painting came back.
    pub number: i64,
    pub running: bool,
    /// Which painting this has grown from, see [`Life::set_board`].
    pub serial: u32,
    /// The last generation before it was stopped.
    pub last: Board,
    /// The latest anywhere in here.
    pub played: [Played; PLAYED],
}

impl Default for Show {
    fn default() -> Self {
        Self {
            time: 0.0,
            cells: Board::default(),
            age: [Board::default(); 4],
            number: 0,
            running: false,
            serial: 0,
            last: Board::default(),
            played: [Played::default(); PLAYED],
        }
    }
}

impl Show {
    /// Generations a cell has lived, up to [`OLDEST`].
    #[must_use]
    pub fn age(&self, row: usize, column: usize) -> u8 {
        self.age.iter().zip(0..).fold(0, |n, (a, bit)| n | u8::from(a.has(row, column)) << bit)
    }
}

pub struct Life {
    rules: Rules,
    painting: Board,
    serial: u32,
    salt: u64,
    /// What is random about a start, if anything is.
    start: u64,
    /// Where the last block ended.
    time: f64,
    world: World,
    running: bool,
    last: Board,
    played: [Played; PLAYED],
    plays: usize,
}

impl Default for Life {
    fn default() -> Self {
        Self {
            rules: Rules::default(),
            painting: Board::default(),
            serial: 0,
            salt: 0,
            start: 0,
            time: 0.0,
            world: World::default(),
            running: false,
            last: Board::default(),
            played: [Played::default(); PLAYED],
            plays: 0,
        }
    }
}

impl Life {
    #[must_use]
    pub fn time(&self) -> f64 {
        self.time
    }
    /// The generation there is.
    #[must_use]
    pub fn cells(&self) -> &Board {
        &self.world.cells
    }

    /// Another painting. While it plays it takes the place of what is there, and cells
    /// that stay keep their age.
    pub fn set_board(&mut self, b: &Board, serial: u32) {
        self.serial = serial;
        self.painting = *b;
        self.salt = b.hash() ^ self.start;
        let (was, r) = (self.world, self.rules);
        self.world = World::new(b, &r, was.number);
        if self.running {
            for (to, from) in self.world.age.iter_mut().zip(was.age) {
                for (i, row) in to.0.iter_mut().enumerate() {
                    *row = from.0[i] & was.cells.0[i] & self.world.cells.0[i];
                }
            }
        }
    }

    /// Another painting and other rules, for what lives now: the cells stay, and the
    /// painting is where they begin again.
    pub fn carry(&mut self, b: &Board, serial: u32, r: &Rules) {
        if !self.running {
            return self.set_board(b, serial);
        }
        self.serial = serial;
        self.painting = *b;
        self.salt = b.hash() ^ self.start;
        self.rules = r.put_right();
        let r = self.rules;
        #[allow(clippy::cast_possible_truncation)]
        let number = (((self.time + EPS) / r.step).floor() as i64).div_euclid(r.pass()).max(0);
        self.world.number = number;
        for b in [&mut self.world.cells, &mut self.world.before].into_iter().chain(&mut self.world.age) {
            *b = b.cut(r.rows, r.columns);
        }
    }

    pub fn show(&self, s: &mut Show) {
        *s = Show {
            time: self.time,
            cells: self.world.cells,
            age: self.world.age,
            number: self.world.number.rem_euclid(self.rules.world()),
            running: self.running,
            serial: self.serial,
            last: self.last,
            played: self.played,
        };
    }

    pub fn clear(&mut self) {
        self.time = 0.0;
        self.rest();
        self.last = Board::default();
        self.played.fill(Played::default());
    }

    /// Stopped: what is there is the painting again.
    pub fn rest(&mut self) {
        if self.running {
            self.last = self.world.cells;
        }
        self.running = false;
        self.world = World::new(&self.painting, &self.rules, 0);
    }

    /// The step that comes at `t` or next.
    #[allow(clippy::cast_possible_truncation)]
    fn step_at(&self, t: f64) -> i64 {
        ((t - EPS) / self.rules.step).ceil() as i64
    }

    /// To `t` in the song: the board is what it would be there.
    pub fn seek(&mut self, r: &Rules, t: f64, salt: u64) {
        self.rules = r.put_right();
        self.start = if r.fresh { salt } else { 0 };
        self.salt = self.painting.hash() ^ self.start;
        self.time = t;
        self.played.fill(Played::default());
        self.go_to(t);
        self.running = true;
    }

    fn go_to(&mut self, t: f64) {
        let r = self.rules;
        #[allow(clippy::cast_possible_truncation)]
        let to = (((t + EPS) / r.step).floor() as i64).div_euclid(r.pass()).max(0);
        self.world = World::new(&self.painting, &r, to - to.rem_euclid(r.world()));
        if r.hold {
            self.world.number = to;
        }
        while self.world.number < to {
            self.world.next(&self.painting, &r, self.salt);
        }
    }

    /// From where the last call ended to `to`; what is to be played goes to `out`, in
    /// order, the lowest of a moment first.
    pub fn run(&mut self, r: &Rules, to: f64, out: &mut Vec<Hit>) {
        let (r, was) = (r.put_right(), self.rules);
        self.rules = r;
        self.running = true;
        if r.differs(&was) {
            self.go_to(self.time);
        } else if r.hold && !was.hold {
            self.world = World::new(&self.painting, &r, self.world.number);
        }
        let mut n = self.step_at(self.time).max(0);
        #[allow(clippy::cast_precision_loss)]
        while n as f64 * r.step < to - EPS {
            let number = n.div_euclid(r.pass());
            while self.world.number < number {
                self.world.next(&self.painting, &r, self.salt);
            }
            let t = n as f64 * r.step;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            match r.way {
                Way::Sweep => self.sweep(t, n, n.rem_euclid(r.pass()) as usize, out),
                Way::Births => self.births(t, n, out),
            }
            n += 1;
        }
        self.time = to;
    }

    /// Plays those that come first in `order`, no more than there may be at once.
    fn play(&mut self, t: f64, n: i64, order: &mut [(u64, Played)], out: &mut Vec<Hit>) {
        order.sort_unstable_by_key(|o| o.0);
        let some = order.len().min(self.rules.most.max(1));
        let some = &mut order[..some];
        some.sort_unstable_by_key(|o| o.1.row);
        for (_, p) in some {
            let seed = mix(mix(self.salt ^ n.cast_unsigned()) ^ p.row as u64);
            if unit(seed) < self.rules.chance && out.len() < out.capacity() {
                out.push(Hit { t, row: p.row, loud: p.loud, longer: p.longer, dice: unit(mix(seed)) });
                self.played[self.plays] = Played { t, ..*p };
                self.plays = (self.plays + 1) % PLAYED;
            }
        }
    }

    /// Which come first: the lower `rank`, and by the dice among equals.
    fn order(&self, n: i64, row: usize, rank: u64) -> u64 {
        rank << 48 | mix(mix(self.salt ^ n.cast_unsigned()) ^ 0x5EED ^ row as u64) >> 16
    }

    /// The playhead comes to a column.
    fn sweep(&mut self, t: f64, n: i64, column: usize, out: &mut Vec<Hit>) {
        let r = self.rules;
        let mut all = [(0, Played::default()); MAX_ROWS];
        let mut count = 0;
        for row in 0..r.rows {
            let cells = self.world.cells.0[row];
            if cells >> column & 1 == 0 || r.join && column > 0 && cells >> (column - 1) & 1 == 1 {
                continue;
            }
            let long = if r.join { (cells >> column).trailing_ones() } else { 1 };
            let these = mask(long as usize) << column;
            // The youngest of them counts.
            let age = (column..column + long as usize).map(|c| self.world.age(row, c)).min().unwrap_or(0);
            let loud = 1.0 - r.fade.clamp(0.0, 1.0) * (1.0 - FADES.powi(age.into()));
            let longer = f64::from(long - 1) * r.step;
            all[count] = (self.order(n, row, age.into()), Played { t, row, cells: these, loud, longer });
            count += 1;
        }
        self.play(t, n, &mut all[..count], out);
    }

    /// A generation has come.
    fn births(&mut self, t: f64, n: i64, out: &mut Vec<Hit>) {
        let r = self.rules;
        if r.hold {
            // Nothing is.
            return;
        }
        let mut all = [(0, Played::default()); MAX_ROWS];
        let mut count = 0;
        for row in 0..r.rows {
            let born = self.world.born(row);
            if born == 0 {
                continue;
            }
            let many = born.count_ones();
            let loud = (0.55 + 0.15 * f64::from(many)).min(1.0);
            all[count] = (self.order(n, row, u64::from(32 - many)), Played { t, row, cells: born, loud, longer: 0.0 });
            count += 1;
        }
        if r.join && count > 0 {
            let mut ahead = self.world;
            let mut left: [u32; MAX_ROWS] = [0; MAX_ROWS];
            for (_, p) in &all[..count] {
                left[p.row] = p.cells;
            }
            for _ in 1..LIVES {
                ahead.next(&self.painting, &r, self.salt);
                for (_, p) in &mut all[..count] {
                    left[p.row] &= ahead.cells.0[p.row];
                    if left[p.row] != 0 {
                        p.longer += r.step;
                    }
                }
                if left.iter().all(|l| *l == 0) {
                    break;
                }
            }
        }
        self.play(t, n, &mut all[..count], out);
    }
}
