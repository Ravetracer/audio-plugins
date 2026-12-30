//! The turning notes and what they play.
//!
//! Positions are in turns, clockwise from the top. The sequence has one
//! phase, which grows by a turn per loop length (or shrinks, when the
//! direction is inverted). Note `i` is at `phase * speed(i) - offset(i)`:
//! an offset is a delay, so a note with a larger one reaches a bar later.
//! Bar `b` stands at `bar_place(b) / 16`.
//!
//! Nothing here allocates once a [`Sequencer`] and its [`Output`] exist.

use crate::bowls::{self, Bowls};
use crate::life::{self, Life, MAX_ROWS};
use crate::pitch::{PitchKey, Pitches, pitches};
use crate::rain::{Hit, Ladder, Layout, MAX_LINES, MAX_TAPS, Rain, Weather};
use crate::shapes::{self, Shapes, Sketch};
use crate::snow::{self, Snow, Touch};
use crate::tables::OCTAVES;
use crate::wheels::{self, Hoops, Wheels};
use crate::{BARS, MAX_NOTES, bar_at};

/// A trigger bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub active: bool,
    /// MIDI channel, 0..16.
    pub channel: u8,
    /// Semitones.
    pub octave: i16,
    /// Pick one of `pool` for every note instead of `octave`.
    pub random: bool,
    /// Entries of [`OCTAVES`] the random choice draws from.
    pub pool: u8,
}

impl Default for Bar {
    fn default() -> Self {
        Self { active: false, channel: 0, octave: 0, random: false, pool: 0b001_1100 }
    }
}

/// What moves, and so when notes play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Notes that turn past the bars.
    #[default]
    Rings,
    /// Drops that fall on strings, see [`crate::rain`].
    Rain,
    /// Flakes that land, see [`crate::snow`].
    Snow,
    /// Cells on a board, see [`crate::life`].
    Life,
    /// Bowls on water, see [`crate::bowls`].
    Bowls,
    /// Shapes in a frame, see [`crate::shapes`].
    Shapes,
    /// Wheels that draw, see [`crate::wheels`].
    Wheels,
}

impl Mode {
    pub const ALL: [Self; 7] =
        [Self::Rings, Self::Rain, Self::Snow, Self::Life, Self::Bowls, Self::Shapes, Self::Wheels];
}

/// One block's settings, read from the parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    pub weather: Weather,
    pub snow: snow::Weather,
    /// The channels of flakes and of the plough, 0..16.
    pub snow_channels: [u8; 2],
    pub life: life::Rules,
    pub life_channel: u8,
    pub bowls: bowls::Rules,
    /// One for each pool, 0..16.
    pub pool_channels: [u8; bowls::POOLS],
    pub shapes: shapes::Rules,
    /// How many notes there are from one corner of a shape to the next.
    pub corner_step: i32,
    /// One for each kind, 0..16.
    pub kind_channels: [u8; shapes::KINDS],
    pub wheels: wheels::Rules,
    /// One for each pen, 0..16, and how many octaves up it plays.
    pub pen_channels: [u8; wheels::PENS],
    pub pen_octaves: [i8; wheels::PENS],
    pub bypass: bool,
    pub play: bool,
    /// What is in the air at a stop still lands and plays.
    pub tails: bool,
    /// Play and stop with the host's transport.
    pub link: bool,
    /// Incoming notes start, stop and transpose the sequence.
    pub keyboard: bool,
    pub retrigger: bool,
    pub invert: bool,
    /// Incoming notes are the note collection.
    pub use_input: bool,
    pub collection: usize,
    pub root: u8,
    pub scale: u16,
    pub speed: f64,
    /// Notes per turn of the quantized offset.
    pub step: u16,
    pub free: f64,
    pub even: f64,
    pub global: f64,
    /// Snap the free, even and global offsets to this part of a turn.
    pub grid: Option<u16>,
    pub count: usize,
    /// Seconds, or a part of the loop.
    pub length: Length,
    pub loop_beats: f64,
    /// 0..1.
    pub probability: f64,
    /// The tempo to use when the host's is not followed.
    pub tempo: Option<f64>,
    pub transpose: i16,
    pub note_min: u8,
    pub note_max: u8,
    /// Keyboard mode moves the highest note along with the lowest.
    pub link_range: bool,
    pub random_velocity: bool,
    pub vel_min: u8,
    pub vel_max: u8,
    pub bars: [Bar; BARS],
    /// Notes that are switched on, bit 0 the innermost.
    pub enabled: u128,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Seconds(f64),
    Loop(f64),
}

impl Default for Settings {
    fn default() -> Self {
        let mut bars = [Bar::default(); BARS];
        bars[0].active = true;
        Self {
            mode: Mode::Rings,
            weather: Weather::default(),
            snow: snow::Weather::default(),
            snow_channels: [0, 0],
            life: life::Rules::default(),
            life_channel: 0,
            bowls: bowls::Rules::default(),
            pool_channels: [0; bowls::POOLS],
            shapes: shapes::Rules::default(),
            corner_step: 2,
            kind_channels: [0; shapes::KINDS],
            wheels: wheels::Rules::default(),
            pen_channels: [0; wheels::PENS],
            pen_octaves: [0; wheels::PENS],
            bypass: false,
            play: false,
            tails: true,
            link: true,
            keyboard: false,
            retrigger: false,
            invert: false,
            use_input: false,
            collection: 0,
            root: 0,
            scale: 0xFFF,
            speed: 0.0,
            step: 16,
            free: 0.0,
            even: 0.0,
            global: 0.0,
            grid: None,
            count: 16,
            length: Length::Seconds(0.25),
            loop_beats: 4.0,
            probability: 1.0,
            tempo: None,
            transpose: 0,
            note_min: 60,
            note_max: 84,
            link_range: true,
            random_velocity: false,
            vel_min: 50,
            vel_max: 100,
            bars,
            enabled: u128::MAX,
        }
    }
}

impl Settings {
    fn snapped(&self, v: f64) -> f64 {
        self.grid.map_or(v, |g| {
            let g = f64::from(g.max(1));
            (v * g).round() / g
        })
    }

    /// How far note `i` trails, in turns.
    #[must_use]
    pub fn offset(&self, i: usize) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let n = i as f64;
        // "Even" counts from one: the second, fourth, ... note.
        let even = if i % 2 == 1 { self.snapped(self.even) } else { 0.0 };
        n / f64::from(self.step.max(1)) + n * self.snapped(self.free) + even + self.snapped(self.global)
    }

    /// Turns per loop of note `i`. In steps of `1 / count`, so that a speed
    /// offset of 1 or -1 is back where it started after `count` loops, and no
    /// note ever stands still.
    #[must_use]
    pub fn rate(&self, i: usize) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let t = i as f64 / self.count.max(1) as f64;
        1.0 + self.speed.clamp(-1.0, 1.0) * t
    }

    /// Where note `i` is at `phase`, in turns clockwise from the top.
    #[must_use]
    pub fn position(&self, i: usize, phase: f64) -> f64 {
        phase * self.rate(i) - self.offset(i)
    }
}

/// The host's side of a block.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub sample_rate: f64,
    pub tempo: Option<f64>,
    pub playing: bool,
    /// Song position in quarter notes at the block's first frame.
    pub position: Option<f64>,
}

/// An incoming note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    pub frame: usize,
    pub key: u8,
    /// 0 is a note off.
    pub velocity: u8,
}

/// A note to send. `velocity` 0 is a note off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub frame: usize,
    pub channel: u8,
    pub key: u8,
    pub velocity: u8,
}

/// The bar of a note that was plucked by hand.
pub const NO_BAR: u8 = u8::MAX;

/// The note of a tap that let a drop fall: nothing has played yet.
pub const NO_NOTE: u8 = u8::MAX;
/// Plucking this note or one of those after it opens a tap for one drop.
pub const FIRST_TAP: usize = MAX_NOTES;
/// What a part of the loop is a part of without a harp, in beats.
const SKY_LOOP: f64 = 4.0;

/// Which note played, for the display. In the rain notes are strings and bars
/// are taps, on the board of the Game of Life notes are rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fired {
    pub note: u8,
    pub bar: u8,
}

/// What a block produced, in the order it happens within a frame: an off
/// always comes before an on of the same key.
pub struct Output {
    pub events: Vec<Event>,
    pub fired: Vec<Fired>,
}

/// The most note events one block can produce. Half of what the plugin
/// wrapper accepts, which answers an overflow by cutting every note.
pub const MAX_EVENTS: usize = 2000;

impl Default for Output {
    fn default() -> Self {
        Self { events: Vec::with_capacity(MAX_EVENTS), fired: Vec::with_capacity(MAX_EVENTS) }
    }
}

impl Output {
    pub fn clear(&mut self) {
        self.events.clear();
        self.fired.clear();
    }

    fn push(&mut self, e: Event) {
        if self.events.len() < MAX_EVENTS {
            self.events.push(e);
        }
    }
}

/// A note on its way out.
struct Play {
    frame: usize,
    key: i16,
    channel: u8,
    velocity: u8,
    /// Beats, beyond the length notes have.
    longer: f64,
    fired: Fired,
    by_hand: bool,
}

#[derive(Clone, Copy)]
struct Sounding {
    start: u64,
    end: u64,
    channel: u8,
    key: u8,
    /// Plucked by hand, or by what was in the air at a stop: it rings on when the
    /// pattern does not run.
    by_hand: bool,
}

const MAX_SOUNDING: usize = 1024;

/// A position that jumped by no more than this (in turns) moved there: an
/// offset under automation carries its note across a bar without losing or
/// repeating it. A larger jump is a new pattern.
const GLIDE: f64 = 0.04;
/// Rounding allowance for "exactly at the bar", in eighths of a turn. Applied
/// to both ends of a block alike, so nothing falls between two blocks.
const EPS: f64 = 1e-6;

pub struct Sequencer {
    phase: f64,
    /// Turns per second at the end of the last block; 0 while stopped.
    rate: f64,
    running: bool,
    /// Frames since activation.
    now: u64,
    /// Where each note was at the end of the last block.
    last: [f64; MAX_NOTES],
    last_valid: bool,
    /// Song position the next block should start at.
    expected: Option<f64>,
    /// Where to begin from without a song, once something else plays from its start.
    begin: Option<f64>,
    tempo: f64,
    sounding: Vec<Sounding>,
    /// Held keys, the newest last.
    held: Vec<(u8, u8)>,
    /// The keys used as a collection; the last chord stays after release.
    chord: u128,
    pitch_key: Option<PitchKey>,
    pitches: Pitches,
    rng: u64,
    triggers: Vec<(f64, u8, u8)>,
    plucked: u128,
    mode: Mode,
    rain: Rain,
    ladder: Ladder,
    line_keys: [u8; MAX_LINES],
    hits: Vec<Hit>,
    snow: Snow,
    flakes: Vec<snow::Hit>,
    life: Life,
    row_keys: [u8; MAX_ROWS],
    cells: Vec<life::Hit>,
    bowls: Bowls,
    clinks: Vec<bowls::Hit>,
    shapes: Shapes,
    corners: Vec<shapes::Hit>,
    wheels: Wheels,
    crossed: Vec<wheels::Hit>,
}

impl Default for Sequencer {
    fn default() -> Self {
        Self::new(0x9E37_79B9_7F4A_7C15)
    }
}

impl Sequencer {
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            phase: 0.0,
            rate: 0.0,
            running: false,
            now: 0,
            last: [0.0; MAX_NOTES],
            last_valid: false,
            expected: None,
            begin: None,
            tempo: 120.0,
            sounding: Vec::with_capacity(MAX_SOUNDING),
            held: Vec::with_capacity(128),
            chord: 0,
            pitch_key: None,
            pitches: Pitches { key: [60; MAX_NOTES], silent: false },
            rng: seed | 1,
            triggers: Vec::with_capacity(MAX_EVENTS),
            plucked: 0,
            mode: Mode::Rings,
            rain: Rain::default(),
            ladder: Ladder::new(&[60; MAX_NOTES]),
            line_keys: [60; MAX_LINES],
            hits: Vec::with_capacity(MAX_EVENTS / 2),
            snow: Snow::default(),
            flakes: Vec::with_capacity(MAX_EVENTS / 2),
            life: Life::default(),
            row_keys: [60; MAX_ROWS],
            cells: Vec::with_capacity(MAX_EVENTS / 2),
            bowls: Bowls::default(),
            clinks: Vec::with_capacity(MAX_EVENTS / 2),
            shapes: Shapes::default(),
            corners: Vec::with_capacity(MAX_EVENTS / 2),
            wheels: Wheels::default(),
            crossed: Vec::with_capacity(MAX_EVENTS / 2),
        }
    }

    /// Turns, or beats without a harp.
    #[must_use]
    pub fn phase(&self) -> f64 {
        match self.mode {
            Mode::Rings => self.phase,
            Mode::Rain => self.rain.time(),
            Mode::Snow => self.snow.time(),
            Mode::Life => self.life.time(),
            Mode::Bowls => self.bowls.time(),
            Mode::Shapes => self.shapes.time(),
            Mode::Wheels => self.wheels.time(),
        }
    }
    #[must_use]
    pub fn life(&self) -> &Life {
        &self.life
    }
    /// The key of every row, from the bottom up.
    #[must_use]
    pub fn row_keys(&self) -> &[u8; MAX_ROWS] {
        &self.row_keys
    }
    /// Another painting, by its number.
    pub fn set_board(&mut self, b: &life::Board, serial: u32) {
        self.life.set_board(b, serial);
    }

    /// Other settings with all that belongs to them. What moves goes on under them, or
    /// with a `start` begins anew, that many beats after its beginning.
    #[allow(clippy::too_many_arguments)]
    pub fn change(
        &mut self,
        s: &Settings,
        l: &Layout,
        d: &Sketch,
        h: &Hoops,
        b: &life::Board,
        serial: u32,
        start: Option<f64>,
    ) {
        self.set_layout(l);
        if start.is_none() && s.mode == self.mode {
            self.life.carry(b, serial, &s.life);
            let salt = self.rng;
            self.snow.carry(&s.snow, salt);
            self.bowls.carry(&s.bowls, salt);
            self.shapes.carry(&s.shapes, d, salt);
            self.wheels.carry(&s.wheels, h);
            return;
        }
        self.shapes.set_sketch(d);
        self.wheels.hang(h);
        self.life.set_board(b, serial);
        if start.is_some() {
            self.begin = start;
            self.running = false;
            self.last_valid = false;
            self.expected = None;
        }
    }

    /// Rows go on where the keys end, in the highest octave there is.
    fn name_rows(&mut self) {
        let keys = self.ladder.keys();
        let Some(top) = keys.last() else { return };
        let octave = &keys[keys.partition_point(|k| k + 12 <= *top)..];
        for (i, key) in self.row_keys.iter_mut().enumerate() {
            *key = keys.get(i).copied().unwrap_or_else(|| octave[(i - keys.len()) % octave.len()]);
        }
    }
    #[must_use]
    pub fn snow(&self) -> &Snow {
        &self.snow
    }
    /// The notes there are, from the lowest up.
    #[must_use]
    pub fn ladder(&self) -> &Ladder {
        &self.ladder
    }
    /// Something done to the snow by hand. Heard whether or not anything runs.
    pub fn touch_snow(&mut self, s: &Settings, what: Touch) {
        if s.mode == Mode::Snow && !s.bypass {
            self.snow.touch(&s.snow, what);
        }
    }
    #[must_use]
    pub fn bowls(&self) -> &Bowls {
        &self.bowls
    }
    /// Something done to the water by hand. Heard whether or not anything runs.
    pub fn touch_bowls(&mut self, s: &Settings, what: bowls::Touch) {
        if s.mode == Mode::Bowls && !s.bypass {
            self.bowls.touch(&s.bowls, what);
        }
    }
    #[must_use]
    pub fn shapes(&self) -> &Shapes {
        &self.shapes
    }
    /// Another drawing of zones and lines.
    pub fn set_sketch(&mut self, d: &Sketch) {
        self.shapes.set_sketch(d);
    }
    /// Something done to the shapes by hand. Heard whether or not anything runs.
    pub fn touch_shapes(&mut self, s: &Settings, what: shapes::Touch) {
        if s.mode == Mode::Shapes && !s.bypass {
            self.shapes.touch(&s.shapes, what);
        }
    }
    #[must_use]
    pub fn wheels(&self) -> &Wheels {
        &self.wheels
    }
    /// Other hoops for the pens to play.
    pub fn set_hoops(&mut self, h: &Hoops) {
        self.wheels.set_hoops(h);
    }
    /// A hoop plucked by hand. Heard whether or not anything runs.
    pub fn touch_wheels(&mut self, s: &Settings, what: wheels::Touch) {
        if s.mode == Mode::Wheels && !s.bypass {
            self.wheels.touch(what);
        }
    }
    #[must_use]
    pub fn rain(&self) -> &Rain {
        &self.rain
    }
    /// The key of every string in the rain.
    #[must_use]
    pub fn line_keys(&self) -> &[u8; MAX_LINES] {
        &self.line_keys
    }
    /// The lowest note strings can have by their length.
    #[must_use]
    pub fn lowest_key(&self) -> u8 {
        self.ladder.keys().first().copied().unwrap_or(60)
    }
    /// Where the taps and strings are from now on.
    pub fn set_layout(&mut self, l: &Layout) {
        self.rain.set_layout(l);
        self.name_lines();
    }

    fn name_lines(&mut self) {
        for (key, s) in self.line_keys.iter_mut().zip(self.rain.layout().lines()) {
            *key = s.key.unwrap_or_else(|| self.ladder.key(s.length));
        }
    }

    /// What `phase` grows by in a second, negative when inverted, 0 while
    /// nothing moves.
    #[must_use]
    pub fn rate(&self) -> f64 {
        self.rate
    }
    #[must_use]
    pub fn running(&self) -> bool {
        self.running
    }
    #[must_use]
    pub fn pitches(&self) -> &Pitches {
        &self.pitches
    }
    /// The tempo last used.
    #[must_use]
    pub fn tempo(&self) -> f64 {
        self.tempo
    }
    /// Held input keys as bits.
    #[must_use]
    pub fn held(&self) -> u128 {
        self.held.iter().fold(0, |m, (k, _)| m | 1 << k)
    }
    /// Sounding output keys as bits.
    #[must_use]
    pub fn sounding(&self) -> u128 {
        self.sounding.iter().fold(0, |m, s| m | 1 << s.key)
    }

    /// Back to the start, with nothing held. Notes still sounding are only
    /// forgotten: a host resets when it has silenced them itself.
    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.rate = 0.0;
        self.running = false;
        self.last_valid = false;
        self.expected = None;
        self.begin = None;
        self.sounding.clear();
        self.held.clear();
        self.chord = 0;
        self.plucked = 0;
        self.rain.clear();
        self.snow.clear();
        self.life.clear();
        self.bowls.clear();
        self.shapes.clear();
        self.wheels.clear();
    }

    /// Plays these notes at the start of the next block, whether or not the
    /// pattern runs: once each, as the first bar that is on would.
    pub fn pluck(&mut self, notes: u128) {
        self.plucked |= notes;
    }

    fn random(&mut self) -> f64 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        #[allow(clippy::cast_precision_loss)]
        let v = (self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64;
        v / (1u64 << 53) as f64
    }

    /// Plays `frames` frames. `input` is sorted by frame; `out` is appended to.
    pub fn process(&mut self, s: &Settings, clock: &Clock, frames: usize, input: &[Input], out: &mut Output) {
        let tempo = s.tempo.or(clock.tempo).filter(|t| t.is_finite() && *t > 0.0);
        if let Some(t) = tempo {
            self.tempo = t;
        }
        let beats_per_frame = self.tempo / 60.0 / clock.sample_rate.max(1.0);

        // The song position is followed only while the host's tempo is, as
        // a loop at another tempo has no place on the host's timeline.
        let locked = s.link && !s.keyboard && !s.retrigger && s.tempo.is_none();
        let song = clock.position.filter(|p| p.is_finite() && locked && clock.playing);

        let mut done = 0;
        for ev in input {
            let at = ev.frame.min(frames);
            self.advance(s, clock, song, beats_per_frame, done, at, out);
            done = done.max(at);
            self.input(s, *ev);
        }
        self.advance(s, clock, song, beats_per_frame, done, frames, out);
        self.expected = song.map(|p| {
            #[allow(clippy::cast_precision_loss)]
            let n = frames as f64;
            p + n * beats_per_frame
        });
        #[allow(clippy::cast_possible_truncation)]
        {
            self.now += frames as u64;
        }
    }

    fn input(&mut self, s: &Settings, ev: Input) {
        let key = ev.key & 127;
        self.held.retain(|(k, _)| *k != key);
        if ev.velocity == 0 {
            return;
        }
        if self.held.is_empty() {
            self.chord = 0;
        }
        self.held.push((key, ev.velocity.min(127)));
        self.chord |= 1 << key;
        if s.keyboard && s.retrigger {
            self.phase = 0.0;
            self.last_valid = false;
        }
    }

    fn update_pitches(&mut self, s: &Settings) {
        let held = if s.use_input { self.chord } else { 0 };
        let (mut lo, mut hi) = (s.note_min.min(127), s.note_max.min(127));
        if s.keyboard {
            // The newest key leads; as a collection, the lowest one does.
            let key = if held == 0 {
                self.held.last().map(|h| h.0)
            } else {
                #[allow(clippy::cast_possible_truncation)]
                Some(held.trailing_zeros() as u8)
            };
            if let Some(key) = key {
                if s.link_range {
                    hi = key.saturating_add(hi.saturating_sub(lo)).min(127);
                }
                lo = key;
            } else if let Some(k) = self.pitch_key {
                // Released: what still shows is what last played.
                (lo, hi) = (k.lo, k.hi);
            }
        }
        if s.mode == Mode::Life {
            // As many as there are rows.
            hi = 127;
        }
        let k = PitchKey {
            lo,
            hi: hi.max(lo),
            collection: s.collection,
            root: s.root % 12,
            mask: s.scale & 0xFFF,
            held,
        };
        if self.pitch_key != Some(k) {
            self.pitch_key = Some(k);
            self.pitches = pitches(&k);
            self.ladder = Ladder::new(&self.pitches.key);
            self.name_lines();
            self.name_rows();
        }
    }

    /// Frames `from..to` of the block.
    #[allow(clippy::too_many_arguments)]
    fn advance(
        &mut self,
        s: &Settings,
        clock: &Clock,
        song: Option<f64>,
        beats_per_frame: f64,
        from: usize,
        to: usize,
        out: &mut Output,
    ) {
        self.update_pitches(s);
        if self.mode != s.mode {
            self.mode = s.mode;
            self.running = false;
            self.last_valid = false;
        }
        let (rain, snow, life) = (s.mode == Mode::Rain, s.mode == Mode::Snow, s.mode == Mode::Life);
        let (bowls, shapes, wheels) = (s.mode == Mode::Bowls, s.mode == Mode::Shapes, s.mode == Mode::Wheels);
        let loop_beats = s.loop_beats.max(1e-3);
        let mut plucked = if s.bypass { 0 } else { std::mem::take(&mut self.plucked) };
        while plucked != 0 {
            #[allow(clippy::cast_possible_truncation)]
            let note = plucked.trailing_zeros() as u8;
            plucked &= plucked - 1;
            if rain {
                self.touch(s, clock, beats_per_frame, from, usize::from(note), out);
            } else if life {
                self.press(s, clock, beats_per_frame, from, usize::from(note), out);
            } else if !snow && !bowls && !shapes && !wheels && !self.pitches.silent && usize::from(note) < MAX_NOTES {
                self.sound(s, clock, beats_per_frame, loop_beats, from, note, NO_BAR, out);
            }
        }
        let run = !s.bypass
            && if s.keyboard {
                !self.held.is_empty()
            } else if s.link {
                clock.playing
            } else {
                s.play
            };
        if !run {
            if self.running || !self.sounding.is_empty() {
                self.silence(from, s.bypass, out);
            }
            if self.running && life {
                self.life.rest();
            }
            self.running = false;
            self.rate = 0.0;
            if self.begin.take().is_some() {
                self.rain.clear();
                self.snow.clear();
                self.bowls.clear();
                self.shapes.clear();
                self.wheels.clear();
            }
            // What was in the air falls on and is heard, or is gone at once (user,
            // 2026-12-29); never does it fall in silence. What was let go by hand is heard.
            if !s.tails {
                self.rain.hush();
                self.snow.hush();
                self.bowls.hush();
                self.shapes.hush();
                self.wheels.hush();
            }
            // Each of these ends notes itself, after it has played: a key that sounds again
            // in this block ends there, not where it would have by itself.
            if rain && !s.bypass && to > from && !self.rain.dry() {
                self.fall(s, clock, beats_per_frame, from, to, false, out);
            } else if snow && !s.bypass && to > from && !self.snow.still() {
                self.sink(s, clock, beats_per_frame, from, to, false, out);
            } else if bowls && !s.bypass && to > from && !self.bowls.still() {
                self.float(s, clock, beats_per_frame, from, to, false, out);
            } else if shapes && !s.bypass && to > from && !self.shapes.still() {
                self.drift(s, clock, beats_per_frame, from, to, false, out);
            } else if wheels && !s.bypass && to > from && !self.wheels.still() {
                self.roll(s, clock, beats_per_frame, from, to, false, out);
            } else {
                if bowls && !s.bypass {
                    self.bowls.idle(&s.bowls);
                } else if shapes && !s.bypass {
                    self.shapes.idle(&s.shapes);
                } else if wheels && !s.bypass {
                    self.wheels.idle(&s.wheels);
                }
                self.release(from, to, out);
            }
            return;
        }
        if rain || snow || life || bowls || shapes || wheels {
            if to <= from {
                return;
            }
            #[allow(clippy::cast_precision_loss)]
            let at = song.map(|p| p + from as f64 * beats_per_frame);
            let jumped = song.is_some_and(|p| from == 0 && self.expected.is_none_or(|e| (e - p).abs() > 1e-3));
            let again = s.retrigger && (!self.running || (s.keyboard && !self.last_valid));
            if again || jumped || !self.running {
                let begin = self.begin.take();
                let start = if again { 0.0 } else { at.or(begin).unwrap_or_else(|| self.phase()) };
                let salt = self.rng;
                self.random();
                if rain {
                    self.rain.seek(&s.weather, start, salt);
                } else if snow {
                    self.snow.seek(&s.snow, start, salt);
                } else if bowls {
                    self.bowls.seek(&s.bowls, start, salt);
                } else if shapes {
                    self.shapes.seek(&s.shapes, start, salt);
                } else if wheels {
                    self.wheels.seek(&s.wheels, start);
                } else {
                    self.life.seek(&s.life, start, salt);
                }
            }
            self.running = true;
            self.last_valid = true;
            if rain {
                self.fall(s, clock, beats_per_frame, from, to, true, out);
            } else if snow {
                self.sink(s, clock, beats_per_frame, from, to, true, out);
            } else if bowls {
                self.float(s, clock, beats_per_frame, from, to, true, out);
            } else if shapes {
                self.drift(s, clock, beats_per_frame, from, to, true, out);
            } else if wheels {
                self.roll(s, clock, beats_per_frame, from, to, true, out);
            } else {
                self.live(s, clock, beats_per_frame, from, to, out);
            }
            return;
        }
        if !self.running && s.retrigger && !s.keyboard {
            self.phase = 0.0;
            self.last_valid = false;
        }
        self.running = true;

        let dir = if s.invert { -1.0 } else { 1.0 };
        if let Some(b) = self.begin.take()
            && !s.retrigger
        {
            self.phase = dir * b / loop_beats;
        }
        self.rate = dir * beats_per_frame * clock.sample_rate / loop_beats;
        if to <= from {
            return;
        }
        #[allow(clippy::cast_precision_loss)]
        let (n, start) = ((to - from) as f64, from as f64);
        let step = dir * n * beats_per_frame / loop_beats;

        if let Some(pos) = song {
            let at = pos + start * beats_per_frame;
            // A block that does not follow the last one is a jump in the song.
            if from == 0 && self.expected.is_none_or(|e| (e - pos).abs() > 1e-3) {
                self.last_valid = false;
            }
            self.phase = dir * at / loop_beats;
        }
        let begin = self.phase;
        let end = begin + step;
        self.phase = end;

        let count = s.count.clamp(1, MAX_NOTES);
        self.triggers.clear();
        for i in 0..MAX_NOTES {
            let x1 = s.position(i, end);
            let mut x0 = s.position(i, begin);
            if self.last_valid {
                let moved = self.last[i] - x0;
                let moved = moved - moved.round();
                if moved.abs() <= GLIDE {
                    x0 += moved;
                }
            }
            self.last[i] = x1;
            if i < count {
                self.crossings(s, i, x0, x1);
            }
        }
        self.last_valid = true;

        // By time, and from the inside out within a frame.
        self.triggers.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        for t in 0..self.triggers.len() {
            let (frac, note, bar) = self.triggers[t];
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let frame = (from + (frac * n + 1e-3) as usize).min(to - 1);
            self.trigger(s, clock, beats_per_frame, loop_beats, frame, note, bar, out);
        }
        self.release(from, to, out);
    }

    /// A string plucked, or a tap opened for one drop.
    fn touch(
        &mut self,
        s: &Settings,
        clock: &Clock,
        beats_per_frame: f64,
        frame: usize,
        what: usize,
        out: &mut Output,
    ) {
        if (FIRST_TAP..FIRST_TAP + MAX_TAPS).contains(&what) {
            let tap = what - FIRST_TAP;
            if self.rain.release(tap) {
                #[allow(clippy::cast_possible_truncation)]
                out.fired.push(Fired { note: NO_NOTE, bar: tap as u8 });
            }
        } else if what < self.rain.layout().line_count {
            #[allow(clippy::cast_possible_truncation)]
            let hit = Hit { t: 0.0, line: what as u8, tap: NO_BAR, loud: 0.8, dice: [0.0, 0.8], by_hand: true };
            self.splash(s, clock, beats_per_frame, frame, &hit, false, out);
            self.rain.pluck(&s.weather, &hit);
        }
    }

    /// Frames `from..to` of the rain.
    #[allow(clippy::too_many_arguments)]
    fn fall(
        &mut self,
        s: &Settings,
        clock: &Clock,
        beats_per_frame: f64,
        from: usize,
        to: usize,
        open: bool,
        out: &mut Output,
    ) {
        self.rate = beats_per_frame * clock.sample_rate;
        #[allow(clippy::cast_precision_loss)]
        let (start, n) = (self.rain.time(), (to - from) as f64);
        self.hits.clear();
        let fired = &mut out.fired;
        #[allow(clippy::cast_possible_truncation)]
        self.rain.run(
            &s.weather,
            open,
            start + n * beats_per_frame,
            |tap| {
                if fired.len() < fired.capacity() {
                    fired.push(Fired { note: NO_NOTE, bar: tap as u8 });
                }
            },
            &mut self.hits,
        );
        self.hits
            .sort_unstable_by(|a, b| a.t.total_cmp(&b.t).then(b.loud.total_cmp(&a.loud)).then(a.line.cmp(&b.line)));
        for i in 0..self.hits.len() {
            let h = self.hits[i];
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let frame = (from + ((h.t - start) / beats_per_frame + 1e-3).max(0.0) as usize).min(to - 1);
            if h.dice[0] < s.probability || h.by_hand {
                self.splash(s, clock, beats_per_frame, frame, &h, open, out);
            }
        }
        self.release(from, to, out);
    }

    /// Plays what a drop hit. With the taps shut it rings its time out.
    #[allow(clippy::too_many_arguments)]
    fn splash(
        &mut self,
        s: &Settings,
        clock: &Clock,
        beats_per_frame: f64,
        frame: usize,
        h: &Hit,
        open: bool,
        out: &mut Output,
    ) {
        let layout = self.rain.layout();
        let line = layout.lines[usize::from(h.line)];
        if self.pitches.silent && line.key.is_none() {
            return;
        }
        let channel = match layout.taps().get(usize::from(h.tap)) {
            Some(t) if t.channel > 0 => t.channel,
            _ => line.channel,
        } - 1;
        let (lo, hi) = (s.vel_min.min(s.vel_max).max(1), s.vel_max.max(s.vel_min).clamp(1, 127));
        let hi = if s.keyboard { self.held.last().map_or(hi, |k| k.1).clamp(lo, hi) } else { hi };
        let loud = if s.random_velocity { h.dice[1] } else { h.loud };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let velocity = lo + (f64::from(hi - lo) * loud).round() as u8;
        let key = i16::from(self.line_keys[usize::from(h.line)]) + s.transpose;
        let bar = if h.by_hand { NO_BAR } else { h.tap };
        let fired = Fired { note: h.line, bar };
        let note = Play { frame, key, channel, velocity, longer: 0.0, fired, by_hand: h.by_hand || !open };
        self.play(s, clock, beats_per_frame, SKY_LOOP, note, out);
    }

    /// Frames `from..to` of the snow.
    #[allow(clippy::too_many_arguments)]
    fn sink(
        &mut self,
        s: &Settings,
        clock: &Clock,
        beats_per_frame: f64,
        from: usize,
        to: usize,
        open: bool,
        out: &mut Output,
    ) {
        self.rate = beats_per_frame * clock.sample_rate;
        #[allow(clippy::cast_precision_loss)]
        let (start, n) = (self.snow.time(), (to - from) as f64);
        self.flakes.clear();
        self.snow.run(&s.snow, open, start + n * beats_per_frame, &mut self.flakes);
        let (lo, hi) = (s.vel_min.min(s.vel_max).max(1), s.vel_max.max(s.vel_min).clamp(1, 127));
        let hi = if s.keyboard { self.held.last().map_or(hi, |k| k.1).clamp(lo, hi) } else { hi };
        for i in 0..self.flakes.len() {
            let h = self.flakes[i];
            if self.pitches.silent || !(h.dice[0] < s.probability || h.by_hand) {
                continue;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let frame = (from + ((h.t - start) / beats_per_frame + 1e-3).max(0.0) as usize).min(to - 1);
            let loud = if s.random_velocity { h.dice[1] } else { h.loud };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let velocity = lo + (f64::from(hi - lo) * loud).round() as u8;
            let note = Play {
                frame,
                key: i16::from(self.ladder.at(1.0 - h.size)) + s.transpose,
                channel: s.snow_channels[usize::from(h.plough)] & 15,
                velocity,
                longer: 0.0,
                fired: Fired { note: NO_NOTE, bar: NO_BAR },
                by_hand: h.by_hand || !open,
            };
            self.play(s, clock, beats_per_frame, SKY_LOOP, note, out);
        }
        self.release(from, to, out);
    }

    /// Frames `from..to` of the bowls.
    #[allow(clippy::too_many_arguments)]
    fn float(
        &mut self,
        s: &Settings,
        clock: &Clock,
        beats_per_frame: f64,
        from: usize,
        to: usize,
        open: bool,
        out: &mut Output,
    ) {
        self.rate = beats_per_frame * clock.sample_rate;
        #[allow(clippy::cast_precision_loss)]
        let (start, n) = (self.bowls.time(), (to - from) as f64);
        self.clinks.clear();
        self.bowls.run(&s.bowls, open, start + n * beats_per_frame, &mut self.clinks);
        let (lo, hi) = (s.vel_min.min(s.vel_max).max(1), s.vel_max.max(s.vel_min).clamp(1, 127));
        let hi = if s.keyboard { self.held.last().map_or(hi, |k| k.1).clamp(lo, hi) } else { hi };
        for i in 0..self.clinks.len() {
            let h = self.clinks[i];
            if self.pitches.silent || !(h.dice[0] < s.probability || h.by_hand) {
                continue;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let frame = (from + ((h.t - start) / beats_per_frame + 1e-3).max(0.0) as usize).min(to - 1);
            let loud = if s.random_velocity { h.dice[1] } else { h.loud };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let velocity = lo + (f64::from(hi - lo) * loud).round() as u8;
            let note = Play {
                frame,
                key: i16::from(self.ladder.at(1.0 - h.size)) + s.transpose,
                channel: s.pool_channels[usize::from(h.pool)] & 15,
                velocity,
                longer: 0.0,
                fired: Fired { note: NO_NOTE, bar: NO_BAR },
                by_hand: h.by_hand || !open,
            };
            self.play(s, clock, beats_per_frame, SKY_LOOP, note, out);
        }
        self.release(from, to, out);
    }

    /// Frames `from..to` of the shapes.
    #[allow(clippy::too_many_arguments)]
    fn drift(
        &mut self,
        s: &Settings,
        clock: &Clock,
        beats_per_frame: f64,
        from: usize,
        to: usize,
        open: bool,
        out: &mut Output,
    ) {
        self.rate = beats_per_frame * clock.sample_rate;
        #[allow(clippy::cast_precision_loss)]
        let (start, n) = (self.shapes.time(), (to - from) as f64);
        self.corners.clear();
        self.shapes.run(&s.shapes, open, start + n * beats_per_frame, &mut self.corners);
        let (lo, hi) = (s.vel_min.min(s.vel_max).max(1), s.vel_max.max(s.vel_min).clamp(1, 127));
        let hi = if s.keyboard { self.held.last().map_or(hi, |k| k.1).clamp(lo, hi) } else { hi };
        for i in 0..self.corners.len() {
            let h = self.corners[i];
            let keys = self.ladder.keys();
            if self.pitches.silent || keys.is_empty() {
                continue;
            }
            let key = keys[shapes::rung(h.size, i32::from(h.corner) * s.corner_step, keys.len())];
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let frame = (from + ((h.t - start) / beats_per_frame + 1e-3).max(0.0) as usize).min(to - 1);
            let loud = if s.random_velocity { h.dice } else { h.loud };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let velocity = lo + (f64::from(hi - lo) * loud).round() as u8;
            let own = s.kind_channels[usize::from(h.shape) / shapes::EACH];
            let note = Play {
                frame,
                key: i16::from(key) + s.transpose + 12 * i16::from(h.octave),
                channel: if h.channel > 0 { h.channel - 1 } else { own } & 15,
                velocity,
                longer: 0.0,
                fired: Fired { note: NO_NOTE, bar: NO_BAR },
                by_hand: h.by_hand || !open,
            };
            self.play(s, clock, beats_per_frame, SKY_LOOP, note, out);
        }
        self.release(from, to, out);
    }

    /// Frames `from..to` of the wheels.
    #[allow(clippy::too_many_arguments)]
    fn roll(
        &mut self,
        s: &Settings,
        clock: &Clock,
        beats_per_frame: f64,
        from: usize,
        to: usize,
        open: bool,
        out: &mut Output,
    ) {
        self.rate = beats_per_frame * clock.sample_rate;
        #[allow(clippy::cast_precision_loss)]
        let (start, n) = (self.wheels.time(), (to - from) as f64);
        self.crossed.clear();
        self.wheels.run(&s.wheels, open, start + n * beats_per_frame, &mut self.crossed);
        let (lo, hi) = (s.vel_min.min(s.vel_max).max(1), s.vel_max.max(s.vel_min).clamp(1, 127));
        let hi = if s.keyboard { self.held.last().map_or(hi, |k| k.1).clamp(lo, hi) } else { hi };
        for i in 0..self.crossed.len() {
            let h = self.crossed[i];
            let keys = self.ladder.keys();
            if self.pitches.silent || keys.is_empty() {
                continue;
            }
            let key = keys[h.rung(keys.len())];
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let frame = (from + ((h.t - start) / beats_per_frame + 1e-3).max(0.0) as usize).min(to - 1);
            let loud = if s.random_velocity { h.dice } else { h.loud };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let velocity = lo + (f64::from(hi - lo) * loud).round() as u8;
            let pen = usize::from(h.pen) % wheels::PENS;
            let note = Play {
                frame,
                key: i16::from(key) + s.transpose + 12 * i16::from(s.pen_octaves[pen]),
                channel: if h.channel > 0 { h.channel - 1 } else { s.pen_channels[pen] } & 15,
                velocity,
                longer: 0.0,
                fired: Fired { note: NO_NOTE, bar: NO_BAR },
                by_hand: h.by_hand || !open,
            };
            self.play(s, clock, beats_per_frame, SKY_LOOP, note, out);
        }
        self.release(from, to, out);
    }

    /// What a cell of this row plays.
    fn row(&self, s: &Settings, frame: usize, row: usize, loud: f64) -> Play {
        let (lo, hi) = (s.vel_min.min(s.vel_max).max(1), s.vel_max.max(s.vel_min).clamp(1, 127));
        let hi = if s.keyboard { self.held.last().map_or(hi, |k| k.1).clamp(lo, hi) } else { hi };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let velocity = lo + (f64::from(hi - lo) * loud).round() as u8;
        let key = i16::from(self.row_keys[row]) + s.transpose;
        #[allow(clippy::cast_possible_truncation)]
        let fired = Fired { note: row as u8, bar: NO_BAR };
        Play { frame, key, channel: s.life_channel & 15, velocity, longer: 0.0, fired, by_hand: false }
    }

    /// A row played by hand.
    fn press(&mut self, s: &Settings, clock: &Clock, beats_per_frame: f64, frame: usize, row: usize, out: &mut Output) {
        if row < MAX_ROWS && !self.pitches.silent {
            let note = Play { by_hand: true, ..self.row(s, frame, row, 0.8) };
            self.play(s, clock, beats_per_frame, SKY_LOOP, note, out);
        }
    }

    /// Frames `from..to` of the board.
    #[allow(clippy::too_many_arguments)]
    fn live(&mut self, s: &Settings, clock: &Clock, beats_per_frame: f64, from: usize, to: usize, out: &mut Output) {
        self.rate = beats_per_frame * clock.sample_rate;
        #[allow(clippy::cast_precision_loss)]
        let (start, n) = (self.life.time(), (to - from) as f64);
        self.cells.clear();
        self.life.run(&life::Rules { chance: s.probability, ..s.life }, start + n * beats_per_frame, &mut self.cells);
        for i in 0..self.cells.len() {
            let h = self.cells[i];
            if self.pitches.silent {
                continue;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let frame = (from + ((h.t - start) / beats_per_frame + 1e-3).max(0.0) as usize).min(to - 1);
            let loud = if s.random_velocity { h.dice } else { h.loud };
            let note = Play { longer: h.longer, ..self.row(s, frame, h.row, loud) };
            self.play(s, clock, beats_per_frame, SKY_LOOP, note, out);
        }
        self.release(from, to, out);
    }

    /// Every active bar note `i` passes on its way from `x0` to `x1`.
    fn crossings(&mut self, s: &Settings, i: usize, x0: f64, x1: f64) {
        let (a, b) = (x0 * BARS as f64, x1 * BARS as f64);
        let span = b - a;
        if span == 0.0 || (span > 0.0) == s.invert {
            return;
        }
        let forward = span > 0.0;
        let mut m = if forward { (a - EPS).ceil() } else { (a + EPS).floor() };
        while if forward { m < b - EPS } else { m > b + EPS } {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let bar = bar_at(m.rem_euclid(BARS as f64) as usize % BARS);
            if s.bars[bar].active && self.triggers.len() < MAX_EVENTS / 2 {
                #[allow(clippy::cast_possible_truncation)]
                self.triggers.push((((m - a) / span).clamp(0.0, 1.0), i as u8, bar as u8));
            }
            m += if forward { 1.0 } else { -1.0 };
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn trigger(
        &mut self,
        s: &Settings,
        clock: &Clock,
        beats_per_frame: f64,
        loop_beats: f64,
        frame: usize,
        note: u8,
        bar: u8,
        out: &mut Output,
    ) {
        if s.enabled & (1 << note) == 0 || self.pitches.silent {
            return;
        }
        if s.probability < 1.0 && self.random() >= s.probability {
            return;
        }
        self.sound(s, clock, beats_per_frame, loop_beats, frame, note, bar, out);
    }

    #[allow(clippy::too_many_arguments)]
    fn sound(
        &mut self,
        s: &Settings,
        clock: &Clock,
        beats_per_frame: f64,
        loop_beats: f64,
        frame: usize,
        note: u8,
        bar: u8,
        out: &mut Output,
    ) {
        let by_hand = bar == NO_BAR;
        let b = s.bars.get(usize::from(bar)).or_else(|| s.bars.iter().find(|b| b.active)).copied().unwrap_or(s.bars[0]);
        let octave = if b.random {
            let n = (b.pool & 0x7F).count_ones();
            if n == 0 {
                b.octave
            } else {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let pick = (self.random() * f64::from(n)) as usize;
                OCTAVES.iter().enumerate().filter(|(i, _)| b.pool & (1 << i) != 0).nth(pick).map_or(0, |o| *o.1)
            }
        } else {
            b.octave
        };
        let key = i16::from(self.pitches.key[usize::from(note)]) + s.transpose + octave;

        let (lo, hi) = (s.vel_min.min(s.vel_max).max(1), s.vel_max.max(s.vel_min).clamp(1, 127));
        let velocity = if s.random_velocity {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let v = (self.random() * f64::from(hi - lo + 1)) as u8;
            lo + v.min(hi - lo)
        } else if s.keyboard {
            self.held.last().map_or(hi, |h| h.1).clamp(lo, hi)
        } else {
            hi
        };
        let fired = Fired { note, bar };
        self.play(
            s,
            clock,
            beats_per_frame,
            loop_beats,
            Play { frame, key, channel: b.channel, velocity, longer: 0.0, fired, by_hand },
            out,
        );
    }

    /// Sends a note, and ends one that is on the same key.
    fn play(&mut self, s: &Settings, clock: &Clock, beats_per_frame: f64, loop_beats: f64, p: Play, out: &mut Output) {
        let Play { frame, mut key, channel, velocity, longer, fired, by_hand } = p;
        // Out of MIDI's range: the same note in the nearest octave there is.
        while key > 127 {
            key -= 12;
        }
        while key < 0 {
            key += 12;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let key = key as u8;

        let seconds = match s.length {
            Length::Seconds(v) => v,
            Length::Loop(part) => part * loop_beats / (beats_per_frame * clock.sample_rate),
        } + longer / (beats_per_frame * clock.sample_rate);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let length = (seconds * clock.sample_rate).round().max(1.0) as u64;

        let at = self.now + frame as u64;
        if let Some(i) = self.sounding.iter().position(|v| v.key == key && v.channel == channel) {
            let v = self.sounding[i];
            if v.start == at {
                // Two notes landing on the same key at once are one.
                self.sounding[i].end = v.end.max(at + length);
                out.fired.push(fired);
                return;
            }
            self.sounding.swap_remove(i);
            #[allow(clippy::cast_possible_truncation)]
            let off = (v.end.min(at).max(self.now) - self.now) as usize;
            out.push(Event { frame: off, channel: v.channel, key, velocity: 0 });
        }
        // Room for the note on and, sooner or later, its off.
        if self.sounding.len() >= MAX_SOUNDING || out.events.len() + self.sounding.len() + 2 > MAX_EVENTS {
            return;
        }
        out.push(Event { frame, channel: channel, key, velocity });
        out.fired.push(fired);
        self.sounding.push(Sounding { start: at, end: at + length, channel: channel, key, by_hand });
    }

    /// Ends the notes whose time is up before frame `to`.
    fn release(&mut self, from: usize, to: usize, out: &mut Output) {
        let (now, limit) = (self.now, self.now + to as u64);
        self.sounding.retain(|v| {
            if v.end >= limit {
                return true;
            }
            #[allow(clippy::cast_possible_truncation)]
            let frame = ((v.end.max(now) - now) as usize).max(from);
            out.push(Event { frame, channel: v.channel, key: v.key, velocity: 0 });
            false
        });
    }

    /// Ends every note at `frame`; those plucked by hand only if `all`.
    fn silence(&mut self, frame: usize, all: bool, out: &mut Output) {
        self.sounding.retain(|v| {
            if v.by_hand && !all {
                return true;
            }
            out.push(Event { frame, channel: v.channel, key: v.key, velocity: 0 });
            false
        });
    }
}
