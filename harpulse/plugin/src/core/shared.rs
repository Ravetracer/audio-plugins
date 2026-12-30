//! What the audio thread, the editor and the host's main thread share beyond
//! the parameters. The audio thread touches atomics and, only while a
//! recording runs, a lock it never waits for.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};

use harpulse_engine::bowls;
use harpulse_engine::life::{Board, Show};
use harpulse_engine::patterns::{Conductor, PATTERNS, Plan, Then, Turn};
use harpulse_engine::rain::{Layout, MAX_DROPS, Sky};
use harpulse_engine::seq::Mode;
use harpulse_engine::smf::Timed;
use harpulse_engine::shapes::{self, Sketch};
use harpulse_engine::snow::{Scenery, Touch};
use harpulse_engine::wheels::{self, Hoops};
use harpulse_engine::{BARS, MAX_NOTES};

use crate::bank::Step;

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
    /// And about the bowls and the water they float on.
    pub water_seed: u32,
    /// And about the shapes in their frame.
    pub shape_seed: u32,
    /// Zones for the shapes and lines between them.
    pub sketch: Box<Sketch>,
    /// What hangs in the ring for the pens of the wheels.
    pub hoops: Hoops,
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
    /// Parameters the big dice may change.
    pub randomize: BTreeSet<u32>,
    /// Parameters a preset leaves alone.
    pub keep: BTreeSet<u32>,
    /// List entries the dice skip, by parameter.
    pub excluded: BTreeMap<u32, BTreeSet<usize>>,
    pub look: Look,
    pub preset: Option<PresetInfo>,
    pub undo: Vec<Step>,
    pub redo: Vec<Step>,
}

impl Default for Doc {
    fn default() -> Self {
        Self {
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
    /// See [`crate::bank`]. The place of the pattern that plays is out of date.
    pub bank: Mutex<Vec<Snapshot>>,
    /// Which one plays.
    current: AtomicUsize,
    /// Which one the editor shows the settings of.
    marked: AtomicUsize,
    /// How each goes on, see [`Self::turn`].
    turns: [AtomicU32; PATTERNS],
    /// The key that calls each of them and one more, 0 for none.
    pub notes: [AtomicU8; PATTERNS],
    /// The pattern waiting to be given a note, from 1, 0 for none.
    pub learn_note: AtomicUsize,
    /// Goes up when one was given a note.
    pub learned: AtomicU32,
    /// The pattern that comes next, from 1, 0 if none was picked.
    pub wanted: AtomicUsize,
    /// How much of its bars the pattern has played, 0..1.
    progress: AtomicU32,
    /// Whether the patterns go by time now, rather than changing at once.
    pub moving: AtomicBool,
    /// Goes up with every block.
    pub blocks: AtomicU32,

    mode: AtomicU8,
    snow_seed: AtomicU32,
    water_seed: AtomicU32,
    shape_seed: AtomicU32,
    pub sketch: Mutex<Sketch>,
    /// Goes up with every change of it.
    pub sketch_serial: AtomicU32,
    /// The zone the editor shows the settings of, from 1, or 0.
    picked_zone: AtomicUsize,
    pub hoops: Mutex<Hoops>,
    /// Goes up with every change of them.
    pub hoops_serial: AtomicU32,
    /// The hoop the editor shows the settings of, from 1, or 0.
    picked_hoop: AtomicUsize,
    /// The audio thread's picture of the wheels, while `watched`.
    pub paper: Mutex<wheels::Scenery>,
    /// What was done to the hoops by hand since the last block.
    pub plucks: Mutex<Vec<wheels::Touch>>,
    /// The audio thread's picture of the shapes, while `watched`.
    pub drift: Mutex<shapes::Scenery>,
    /// What was done to the shapes by hand since the last block.
    pub pushes: Mutex<Vec<shapes::Touch>>,
    /// The audio thread's picture of the pools, while `watched`.
    pub basin: Mutex<bowls::Scenery>,
    /// What was done to the water by hand since the last block.
    pub dips: Mutex<Vec<bowls::Touch>>,
    /// The audio thread's picture of the snow, while `watched`.
    pub scenery: Mutex<Scenery>,
    /// What was done to the snow by hand since the last block.
    pub touches: Mutex<Vec<Touch>>,
    /// The painting, the first generation of the Game of Life.
    pub board: Mutex<Board>,
    /// Goes up with every change of it.
    pub board_serial: AtomicU32,
    /// The audio thread's picture of the board, while `watched`.
    pub life: Mutex<Show>,
    style: AtomicU8,
    pub layout: Mutex<Layout>,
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
    /// How many different notes there are; for snow, bowls, shapes and wheels, `pitch` holds them. In the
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
            bank: Mutex::new(vec![crate::state::default_snapshot(); PATTERNS]),
            current: AtomicUsize::new(0),
            marked: AtomicUsize::new(0),
            turns: std::array::from_fn(|n| AtomicU32::new(packed(Turn { used: n == 0, ..Turn::default() }))),
            notes: Default::default(),
            learn_note: AtomicUsize::new(0),
            learned: AtomicU32::new(0),
            wanted: AtomicUsize::new(0),
            progress: AtomicU32::new(0),
            moving: AtomicBool::new(false),
            blocks: AtomicU32::new(0),
            mode: AtomicU8::new(0),
            snow_seed: AtomicU32::new(0),
            water_seed: AtomicU32::new(0),
            shape_seed: AtomicU32::new(0),
            sketch: Mutex::new(crate::product::first_sketch()),
            sketch_serial: AtomicU32::new(1),
            hoops: Mutex::new(crate::product::first_hoops()),
            hoops_serial: AtomicU32::new(1),
            picked_hoop: AtomicUsize::new(0),
            paper: Mutex::default(),
            plucks: Mutex::new(Vec::with_capacity(TOUCHES)),
            picked_zone: AtomicUsize::new(0),
            drift: Mutex::default(),
            pushes: Mutex::new(Vec::with_capacity(TOUCHES)),
            basin: Mutex::default(),
            dips: Mutex::new(Vec::with_capacity(TOUCHES)),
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

fn packed(t: Turn) -> u32 {
    u32::from(t.used) << 31 | (t.then as u32) << 16 | u32::from(t.bars.clamp(1, harpulse_engine::patterns::MOST_BARS))
}

impl Shared {
    pub fn current(&self) -> usize {
        self.current.load(Relaxed)
    }
    /// The editor shows the settings of the one that plays unless it was told to stay
    /// with another.
    pub fn set_current(&self, n: usize) {
        let was = self.current.swap(n.min(PATTERNS - 1), Relaxed);
        let _ = self.marked.compare_exchange(was, n, Relaxed, Relaxed);
    }
    pub fn marked(&self) -> usize {
        self.marked.load(Relaxed)
    }
    pub fn mark(&self, n: usize) {
        self.marked.store(n.min(PATTERNS - 1), Relaxed);
    }
    pub fn turn(&self, n: usize) -> Turn {
        let v = self.turns[n].load(Relaxed);
        Turn { used: v >> 31 == 1, bars: v as u16, then: Then::ALL[(v >> 16 & 3) as usize] }
    }
    pub fn set_turn(&self, n: usize, t: Turn) {
        self.turns[n].store(packed(t), Relaxed);
    }
    /// The pattern a key calls.
    pub fn called_by(&self, key: u8) -> Option<usize> {
        let n = self.notes.iter().position(|n| n.load(Relaxed) == key + 1)?;
        self.turn(n).used.then_some(n)
    }
    /// One key calls one pattern.
    pub fn assign(&self, n: usize, key: Option<u8>) {
        let to = key.map_or(0, |k| k.min(127) + 1);
        for slot in self.notes.iter().filter(|_| to != 0) {
            let _ = slot.compare_exchange(to, 0, Relaxed, Relaxed);
        }
        self.notes[n].store(to, Relaxed);
    }
    pub fn publish_patterns(&self, c: &Conductor, plan: &Plan) {
        self.wanted.store(c.wanted().map_or(0, |n| n + 1), Relaxed);
        #[allow(clippy::cast_possible_truncation)]
        self.progress.store((c.progress(plan) as f32).to_bits(), Relaxed);
        self.moving.store(c.moving(), Relaxed);
        self.blocks.fetch_add(1, Relaxed);
    }
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.progress.load(Relaxed))
    }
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
    pub fn water_seed(&self) -> u32 {
        self.water_seed.load(Relaxed)
    }
    pub fn set_water_seed(&self, v: u32) {
        self.water_seed.store(v, Relaxed);
    }
    pub fn shape_seed(&self) -> u32 {
        self.shape_seed.load(Relaxed)
    }
    pub fn set_shape_seed(&self, v: u32) {
        self.shape_seed.store(v, Relaxed);
    }
    /// Not for the audio thread.
    pub fn sketch(&self) -> Sketch {
        *self.sketch.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn set_sketch(&self, s: &Sketch) {
        *self.sketch.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = *s;
        self.sketch_serial.fetch_add(1, Relaxed);
    }
    /// The drawing if it is another one than number `seen` and nobody is at it.
    pub fn new_sketch(&self, seen: &mut u32) -> Option<MutexGuard<'_, Sketch>> {
        let now = self.sketch_serial.load(Relaxed);
        if now == *seen {
            return None;
        }
        let s = self.sketch.try_lock().ok()?;
        *seen = now;
        Some(s)
    }
    pub fn picked_zone(&self) -> Option<usize> {
        self.picked_zone.load(Relaxed).checked_sub(1)
    }
    pub fn pick_zone(&self, n: Option<usize>) {
        self.picked_zone.store(n.map_or(0, |n| n + 1), Relaxed);
    }
    /// Not for the audio thread.
    pub fn hoops(&self) -> Hoops {
        *self.hoops.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn set_hoops(&self, h: &Hoops) {
        *self.hoops.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = *h;
        self.hoops_serial.fetch_add(1, Relaxed);
    }
    /// The hoops if they are others than number `seen` and nobody is at them.
    pub fn new_hoops(&self, seen: &mut u32) -> Option<Hoops> {
        let now = self.hoops_serial.load(Relaxed);
        if now == *seen {
            return None;
        }
        let h = *self.hoops.try_lock().ok()?;
        *seen = now;
        Some(h)
    }
    pub fn picked_hoop(&self) -> Option<usize> {
        self.picked_hoop.load(Relaxed).checked_sub(1)
    }
    pub fn pick_hoop(&self, n: Option<usize>) {
        self.picked_hoop.store(n.map_or(0, |n| n + 1), Relaxed);
    }
    /// For the next block. Not for the audio thread.
    pub fn touch_wheels(&self, t: wheels::Touch) {
        let mut all = self.plucks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if all.len() < TOUCHES {
            all.push(t);
        }
    }
    /// For the next block. Not for the audio thread.
    pub fn touch_shapes(&self, t: shapes::Touch) {
        let mut all = self.pushes.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let (Some(was @ shapes::Touch::Carry { .. }), shapes::Touch::Carry { .. }) = (all.last_mut(), t) {
            *was = t;
        } else if all.len() < TOUCHES || t == shapes::Touch::LetGo {
            all.push(t);
        }
    }
    /// For the next block. Not for the audio thread.
    pub fn touch_bowls(&self, t: bowls::Touch) {
        let mut all = self.dips.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // A bowl taken along is where it was last, and letting go must not get lost.
        if let (Some(was @ bowls::Touch::Carry { .. }), bowls::Touch::Carry { .. }) = (all.last_mut(), t) {
            *was = t;
        } else if all.len() < TOUCHES || t == bowls::Touch::LetGo {
            all.push(t);
        }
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
            Mode::Snow | Mode::Bowls | Mode::Shapes | Mode::Wheels => seq.ladder().keys(),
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
            } else if mode == Mode::Bowls {
                if let Ok(mut s) = self.basin.try_lock() {
                    seq.bowls().show(&mut s);
                }
            } else if mode == Mode::Shapes {
                if let Ok(mut s) = self.drift.try_lock() {
                    seq.shapes().show(&mut s);
                }
            } else if mode == Mode::Wheels {
                if let Ok(mut s) = self.paper.try_lock() {
                    seq.wheels().show(&mut s);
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
    /// Remembers how something was.
    pub fn checkpoint(&mut self, was: Step) {
        if self.undo.last() != Some(&was) {
            self.undo.push(was);
            if self.undo.len() > HISTORY {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }
}

/// Takes the last step back, or with `again` the last that was taken back.
pub fn step_back(p: &crate::params::PluginParams, again: bool) -> bool {
    loop {
        let mut doc = p.shared.doc();
        let Some(s) = (if again { doc.redo.pop() } else { doc.undo.pop() }) else { return false };
        drop(doc);
        let now = s.now(p);
        // An edit that ended where it began left a step that changes nothing.
        if now != s {
            s.go_back(p);
            let mut doc = p.shared.doc();
            if again { doc.undo.push(now) } else { doc.redo.push(now) }
            return true;
        }
    }
}
