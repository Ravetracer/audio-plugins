//! What the audio thread, the editor and the host's main thread share beyond
//! the parameters. The audio thread touches atomics and, only while a
//! recording runs, a lock it never waits for.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};

use harpulse_engine::life::{Board, Show};
use harpulse_engine::rain::{Layout, MAX_DROPS, Sky};
use harpulse_engine::seq::Mode;
use harpulse_engine::smf::Timed;
use harpulse_engine::snow::{Scenery, Touch};
use harpulse_engine::{BARS, MAX_NOTES};


pub const PATTERNS: usize = 8;
/// Undo steps kept.
const HISTORY: usize = 200;

/// Everything musical at one moment: a pattern, an undo step, the core of a
/// preset.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// Plain values by parameter id, session parameters left out.
    pub values: Vec<(u32, f64)>,
    pub enabled: u128,
    pub scale: u16,
    pub pools: [u8; BARS],
    pub mode: Mode,
    /// One of `product::STYLES`.
    pub style: usize,
    pub layout: Box<Layout>,
    /// What is random about the snow comes from this.
    pub snow_seed: u32,
    /// What is painted on the board of the Game of Life.
    pub board: Board,
}

/// The four colours everything is drawn from, as 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub back: u32,
    pub main: u32,
    pub inner: u32,
    pub outer: u32,
}

impl Look {
    /// Whether it is light on dark.
    pub fn dark(&self) -> bool {
        let light = |c: u32| 3 * (c >> 16 & 0xFF) + 6 * (c >> 8 & 0xFF) + (c & 0xFF);
        light(self.back) < light(self.main)
    }

    /// The first of the plugin's own looks that is dark, or that is not.
    pub fn first(dark: bool) -> Self {
        LOOKS.iter().map(|l| l.1).find(|l| l.dark() == dark).unwrap_or(LOOKS[0].1)
    }
}

impl Default for Look {
    fn default() -> Self {
        LOOKS[0].1
    }
}

pub const fn look(back: u32, main: u32, inner: u32, outer: u32) -> Look {
    Look { back, main, inner, outer }
}

pub use crate::product::LOOKS;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresetInfo {
    pub name: String,
    pub author: String,
    pub description: String,
}

/// The part of the state that only the main and the editor thread use.
#[derive(Clone, Debug)]
pub struct Doc {
    pub patterns: [Option<Snapshot>; PATTERNS],
    /// The pattern last stored or loaded.
    pub pattern: Option<usize>,
    /// Parameters the big dice may change.
    pub randomize: BTreeSet<u32>,
    /// Parameters a preset leaves alone.
    pub keep: BTreeSet<u32>,
    /// List entries the dice skip, by parameter.
    pub excluded: BTreeMap<u32, BTreeSet<usize>>,
    pub look: Look,
    pub preset: Option<PresetInfo>,
    pub undo: Vec<Snapshot>,
    pub redo: Vec<Snapshot>,
}

impl Default for Doc {
    fn default() -> Self {
        Self {
            patterns: Default::default(),
            pattern: None,
            randomize: crate::product::RANDOMIZE.iter().copied().collect(),
            keep: BTreeSet::new(),
            excluded: BTreeMap::new(),
            look: Look::default(),
            preset: None,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

/// A recording of what was played, in quarter notes from its first bar line.
#[derive(Default)]
pub struct Capture {
    pub events: Vec<Timed>,
    /// Where the next block goes, once a block has been recorded.
    pub beat: Option<f64>,
    pub tempo: f64,
}

/// The most events a recording holds; allocated when one starts.
pub const CAPTURE_EVENTS: usize = 200_000;

pub struct Shared {
    mode: AtomicU8,
    snow_seed: AtomicU32,
    /// The audio thread's picture of the snow, while `watched`.
    pub scenery: Mutex<Scenery>,
    /// What was done to the snow by hand since the last block.
    pub touches: Mutex<Vec<Touch>>,
    /// The painting, the first generation of the Game of Life.
    board: Mutex<Board>,
    /// Goes up with every change of it.
    pub board_serial: AtomicU32,
    /// The audio thread's picture of the board, while `watched`.
    pub life: Mutex<Show>,
    style: AtomicU8,
    layout: Mutex<Layout>,
    /// Goes up with every change of the layout.
    pub layout_serial: AtomicU32,
    /// What the editor has selected in the rain: strings, and taps from
    /// `seq::FIRST_TAP` up.
    selected: [AtomicU64; 2],
    /// The audio thread's picture of the rain, while `watched`.
    pub sky: Mutex<Sky>,
    pub watched: AtomicBool,

    enabled: [AtomicU64; 2],
    custom_scale: AtomicU32,
    pools: [AtomicU8; BARS],
    /// Parameter moved by each MIDI controller, 0 for none.
    pub cc: [AtomicU32; 128],
    /// Parameter waiting for a controller, 0 for none.
    pub learn: AtomicU32,

    /// Keys held on the editor's keyboard.
    keys: [AtomicU64; 2],
    /// Notes plucked by hand in the editor since the last block.
    plucked: [AtomicU64; 2],
    pub capturing: AtomicBool,
    pub capture: Mutex<Capture>,

    // The audio thread's news for the editor.
    phase: AtomicU64,
    rate: AtomicU64,
    tempo: AtomicU64,
    pub running: AtomicBool,
    pub host_playing: AtomicBool,
    pub fired: [AtomicU32; MAX_NOTES],
    pub bar_fired: [AtomicU32; BARS],
    pub pitch: [AtomicU8; MAX_NOTES],
    /// The lowest note there is, whether something plays it or not.
    pub lowest: AtomicU8,
    /// How many different notes there are; when it snows, `pitch` holds them. In the
    /// Game of Life it holds the notes of the rows.
    pub rungs: AtomicU8,
    held: [AtomicU64; 2],
    sounding: [AtomicU64; 2],

    doc: Mutex<Doc>,
    /// Goes up when the host replaced the state under an open editor.
    pub loaded: AtomicU32,
}

/// The most that can be done by hand in a block; the rest is lost.
const TOUCHES: usize = 64;

const ALL: u64 = u64::MAX;

impl Default for Shared {
    fn default() -> Self {
        let doc = Doc { look: crate::settings::load().look, ..Doc::default() };
        Self {
            mode: AtomicU8::new(0),
            snow_seed: AtomicU32::new(0),
            scenery: Mutex::default(),
            touches: Mutex::new(Vec::with_capacity(TOUCHES)),
            board: Mutex::new(crate::product::first_board()),
            board_serial: AtomicU32::new(1),
            life: Mutex::default(),
            style: AtomicU8::new(0),
            layout: Mutex::new(crate::product::first_rain()),
            layout_serial: AtomicU32::new(1),
            selected: Default::default(),
            sky: Mutex::new(Sky { drops: Vec::with_capacity(MAX_DROPS), ..Sky::default() }),
            watched: AtomicBool::new(false),
            enabled: [AtomicU64::new(ALL), AtomicU64::new(ALL)],
            custom_scale: AtomicU32::new(0xFFF),
            pools: std::array::from_fn(|_| AtomicU8::new(DEFAULT_POOL)),
            cc: std::array::from_fn(|_| AtomicU32::new(0)),
            learn: AtomicU32::new(0),
            keys: Default::default(),
            plucked: Default::default(),
            capturing: AtomicBool::new(false),
            capture: Mutex::default(),
            phase: AtomicU64::new(0),
            rate: AtomicU64::new(0),
            tempo: AtomicU64::new(120f64.to_bits()),
            running: AtomicBool::new(false),
            host_playing: AtomicBool::new(false),
            fired: std::array::from_fn(|_| AtomicU32::new(0)),
            bar_fired: Default::default(),
            pitch: std::array::from_fn(|_| AtomicU8::new(60)),
            lowest: AtomicU8::new(60),
            rungs: AtomicU8::new(1),
            held: Default::default(),
            sounding: Default::default(),
            doc: Mutex::new(doc),
            loaded: AtomicU32::new(0),
        }
    }
}

/// One octave down to one up.
pub const DEFAULT_POOL: u8 = 0b001_1100;

fn load128(a: &[AtomicU64; 2]) -> u128 {
    u128::from(a[0].load(Relaxed)) | u128::from(a[1].load(Relaxed)) << 64
}
#[allow(clippy::cast_possible_truncation)]
fn store128(a: &[AtomicU64; 2], v: u128) {
    a[0].store(v as u64, Relaxed);
    a[1].store((v >> 64) as u64, Relaxed);
}

impl Shared {
    pub fn doc(&self) -> MutexGuard<'_, Doc> {
        self.doc.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn mode(&self) -> Mode {
        Mode::ALL[usize::from(self.mode.load(Relaxed)).min(Mode::ALL.len() - 1)]
    }
    pub fn set_mode(&self, m: Mode) {
        self.mode.store(m as u8, Relaxed);
    }
    pub fn snow_seed(&self) -> u32 {
        self.snow_seed.load(Relaxed)
    }
    pub fn set_snow_seed(&self, v: u32) {
        self.snow_seed.store(v, Relaxed);
    }
    /// For the next block. Not for the audio thread.
    pub fn touch_snow(&self, t: Touch) {
        let mut all = self.touches.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if all.len() < TOUCHES {
            all.push(t);
        }
    }
    /// Not for the audio thread.
    pub fn board(&self) -> Board {
        *self.board.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn set_board(&self, b: &Board) {
        *self.board.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = *b;
        self.board_serial.fetch_add(1, Relaxed);
    }
    /// The painting if it is another one than number `seen` and nobody is at it.
    pub fn new_board(&self, seen: &mut u32) -> Option<Board> {
        let now = self.board_serial.load(Relaxed);
        if now == *seen {
            return None;
        }
        let b = *self.board.try_lock().ok()?;
        *seen = now;
        Some(b)
    }
    pub fn style(&self) -> usize {
        usize::from(self.style.load(Relaxed))
    }
    #[allow(clippy::cast_possible_truncation)]
    pub fn set_style(&self, n: usize) {
        self.style.store(n.min(crate::product::STYLES.len() - 1) as u8, Relaxed);
    }
    /// Taps and strings. Not for the audio thread, which never waits.
    pub fn layout(&self) -> MutexGuard<'_, Layout> {
        self.layout.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn set_layout(&self, l: &Layout) {
        *self.layout() = *l;
        self.layout_serial.fetch_add(1, Relaxed);
    }
    /// The layout if it is another one than number `seen` and nobody is at it.
    pub fn new_layout(&self, seen: &mut u32) -> Option<MutexGuard<'_, Layout>> {
        let now = self.layout_serial.load(Relaxed);
        if now == *seen {
            return None;
        }
        let l = self.layout.try_lock().ok()?;
        *seen = now;
        Some(l)
    }
    pub fn selected(&self) -> u128 {
        load128(&self.selected)
    }
    pub fn select(&self, v: u128) {
        store128(&self.selected, v);
    }

    pub fn enabled(&self) -> u128 {
        load128(&self.enabled)
    }
    pub fn set_enabled(&self, v: u128) {
        store128(&self.enabled, v);
    }
    pub fn custom_scale(&self) -> u16 {
        #[allow(clippy::cast_possible_truncation)]
        let v = self.custom_scale.load(Relaxed) as u16;
        v & 0xFFF
    }
    pub fn set_custom_scale(&self, v: u16) {
        self.custom_scale.store(u32::from(v & 0xFFF), Relaxed);
    }
    pub fn octave_pool(&self, bar: usize) -> u8 {
        self.pools[bar].load(Relaxed)
    }
    pub fn set_octave_pool(&self, bar: usize, v: u8) {
        self.pools[bar].store(v & 0x7F, Relaxed);
    }

    pub fn keys(&self) -> u128 {
        load128(&self.keys)
    }
    pub fn set_keys(&self, v: u128) {
        store128(&self.keys, v);
    }

    #[allow(clippy::cast_possible_truncation)]
    pub fn pluck(&self, notes: u128) {
        self.plucked[0].fetch_or(notes as u64, Relaxed);
        self.plucked[1].fetch_or((notes >> 64) as u64, Relaxed);
    }
    pub fn take_plucked(&self) -> u128 {
        u128::from(self.plucked[0].swap(0, Relaxed)) | u128::from(self.plucked[1].swap(0, Relaxed)) << 64
    }

    pub fn publish(&self, seq: &harpulse_engine::seq::Sequencer) {
        self.phase.store(seq.phase().to_bits(), Relaxed);
        self.rate.store(seq.rate().to_bits(), Relaxed);
        self.tempo.store(seq.tempo().to_bits(), Relaxed);
        self.running.store(seq.running(), Relaxed);
        let mode = self.mode();
        let keys: &[u8] = match mode {
            Mode::Rings => &seq.pitches().key,
            Mode::Rain => seq.line_keys(),
            Mode::Snow => seq.ladder().keys(),
            Mode::Life => seq.row_keys(),
        };
        #[allow(clippy::cast_possible_truncation)]
        self.rungs.store(seq.ladder().keys().len() as u8, Relaxed);
        for (p, k) in self.pitch.iter().zip(keys) {
            p.store(*k, Relaxed);
        }
        self.lowest.store(seq.lowest_key(), Relaxed);
        if self.watched.load(Relaxed) {
            if mode == Mode::Snow {
                if let Ok(mut s) = self.scenery.try_lock() {
                    seq.snow().show(&mut s);
                }
            } else if mode == Mode::Life {
                if let Ok(mut s) = self.life.try_lock() {
                    seq.life().show(&mut s);
                }
            } else if let Ok(mut s) = self.sky.try_lock() {
                seq.rain().show(&mut s);
            }
        }
        store128(&self.held, seq.held());
        store128(&self.sounding, seq.sounding());
    }
    /// Turns.
    pub fn phase(&self) -> f64 {
        f64::from_bits(self.phase.load(Relaxed))
    }
    /// Turns per second.
    pub fn rate(&self) -> f64 {
        f64::from_bits(self.rate.load(Relaxed))
    }
    pub fn tempo(&self) -> f64 {
        f64::from_bits(self.tempo.load(Relaxed))
    }
    pub fn held(&self) -> u128 {
        load128(&self.held)
    }
    pub fn sounding(&self) -> u128 {
        load128(&self.sounding)
    }

    /// Starts a new recording, or ends the running one and keeps it.
    pub fn set_capturing(&self, on: bool) {
        if on {
            let mut c = self.capture.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            c.events = Vec::with_capacity(CAPTURE_EVENTS);
            c.beat = None;
            c.tempo = self.tempo();
        }
        self.capturing.store(on, Relaxed);
    }

    /// The recording as a MIDI file, or nothing if it holds no note.
    pub fn midi_file(&self) -> Option<Vec<u8>> {
        let c = self.capture.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if c.events.is_empty() {
            return None;
        }
        Some(harpulse_engine::smf::write(&c.events, c.beat.unwrap_or(0.0), c.tempo))
    }
}

impl Doc {
    /// Remembers `now` as something to come back to.
    pub fn checkpoint(&mut self, now: Snapshot) {
        if self.undo.last() != Some(&now) {
            self.undo.push(now);
            if self.undo.len() > HISTORY {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    /// The step before `now`, which moves to the redo side.
    pub fn undo(&mut self, now: Snapshot) -> Option<Snapshot> {
        // An edit that ended where it began left a step equal to `now`.
        while let Some(s) = self.undo.pop() {
            if s != now {
                self.redo.push(now);
                return Some(s);
            }
        }
        None
    }

    pub fn redo(&mut self, now: Snapshot) -> Option<Snapshot> {
        let s = self.redo.pop()?;
        self.undo.push(now);
        Some(s)
    }
}
