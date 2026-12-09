//! The editor's line to the engine: what Zyn-Fusion sends MiddleWare over
//! OSC, as fixed-size messages in two lock-free rings.
//!
//! The editor writes and reads parameters by port path (`/part0/Pvolume`);
//! the audio thread applies the writes and answers the reads at the start
//! of each block, before any MIDI, so an edit lands as a host event would.
//! Messages carry their text inline: nothing is allocated or freed on the
//! audio thread for a message (a string a port stores is allocated there
//! from the pool, as any other engine allocation).
//!
//! While the host is not processing (plugin inactive, transport stopped in
//! hosts that stop calling `process`), the editor services the rings itself
//! under the master's lock, so edits still land.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use ferrozyn_engine::misc::master::Master;
use ferrozyn_engine::misc::watch::MAX_SAMPLE;
use ferrozyn_engine::ports::Value;

/// Longest port path or string value a message holds. Zyn's longest
/// parameter paths are about 60 bytes, its names 128.
pub const TEXT_MAX: usize = 128;

/// A short string carried by value.
#[derive(Clone, Copy)]
pub struct Text {
    len: u8,
    buf: [u8; TEXT_MAX],
}

impl Text {
    /// `None` if `s` does not fit.
    pub fn new(s: &str) -> Option<Text> {
        if s.len() > TEXT_MAX {
            return None;
        }
        let mut buf = [0u8; TEXT_MAX];
        buf[..s.len()].copy_from_slice(s.as_bytes());
        #[allow(clippy::cast_possible_truncation)]
        Some(Text { len: s.len() as u8, buf })
    }

    /// Cuts `s` at a character boundary to fit.
    pub fn truncated(s: &str) -> Text {
        let mut end = s.len().min(TEXT_MAX);
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        Text::new(&s[..end]).expect("fits")
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len as usize]).unwrap_or("")
    }
}

/// A port value, inline.
#[derive(Clone, Copy)]
pub enum Arg {
    /// No such port (reply), or no argument (an action write).
    None,
    I(i32),
    F(f32),
    T(bool),
    S(Text),
}

impl Arg {
    pub fn from_value(v: &Value) -> Arg {
        match v {
            Value::I(i) => Arg::I(*i),
            Value::F(f) => Arg::F(*f),
            Value::T(b) => Arg::T(*b),
            Value::S(s) => Arg::S(Text::truncated(s)),
        }
    }

    /// The engine's value; a string allocates (on the audio thread, from
    /// the pool).
    pub fn to_value(self) -> Option<Value> {
        match self {
            Arg::None => None,
            Arg::I(i) => Some(Value::I(i)),
            Arg::F(f) => Some(Value::F(f)),
            Arg::T(b) => Some(Value::T(b)),
            Arg::S(s) => Some(Value::S(s.as_str().to_owned())),
        }
    }
}

/// Editor to engine.
#[derive(Clone, Copy)]
pub enum ToEngine {
    /// Write a port (`Master::set_port`); `Arg::None` for an action.
    Set { path: Text, arg: Arg },
    /// Read a port; answered with `FromEngine::Value` and the same id.
    Get { id: u32, path: Text },
    /// A note from the editor's keyboard on a MIDI channel; velocity 0 is
    /// a note off.
    Note { chan: u8, note: u8, velocity: u8 },
    /// A MIDI controller from the editor (mod wheel, the footer's CC knob).
    Controller { chan: u8, control: u8, value: u8 },
    /// All notes off at once (Zyn-Fusion's panic button, `Master::ShutUp`).
    Panic,
    /// `/watch/add`: a watch point the scopes want a frame of.
    Watch { path: Text },
}

/// Engine to editor.
#[derive(Clone, Copy)]
pub enum FromEngine {
    Value { id: u32, arg: Arg },
}

/// A frame of a watch point (`WatchManager::tick`'s write back).
#[derive(Clone, Copy)]
pub struct WatchFrame {
    pub path: Text,
    pub len: usize,
    pub data: [f32; MAX_SAMPLE],
}

/// Ring sizes. A screen reads a few hundred ports at a time; the scopes
/// take a frame of each of their points per editor frame at most.
const TO_ENGINE: usize = 4096;
const FROM_ENGINE: usize = 4096;
const WATCH_FRAMES: usize = 32;

/// The engine's ends of the rings, while an editor is open.
struct EngineEnds {
    connection: u64,
    rx: rtrb::Consumer<ToEngine>,
    tx: rtrb::Producer<FromEngine>,
    watch_tx: rtrb::Producer<WatchFrame>,
}

/// The editor's ends.
pub struct EditorEnds {
    pub tx: rtrb::Producer<ToEngine>,
    pub rx: rtrb::Consumer<FromEngine>,
    pub watch_rx: rtrb::Consumer<WatchFrame>,
}

/// Lives in [`crate::Shared`].
#[derive(Default)]
pub struct Link {
    ends: Mutex<Option<EngineEnds>>,
    connections: AtomicU64,
    /// Bumped by every audio block that ran, so the editor can tell whether
    /// the host is processing.
    pub blocks: AtomicU64,
    /// The output's RMS level, the highest block's since the editor last
    /// looked (f32 bits), as Zyn's `vuData.rmspeak`.
    peak: [AtomicU32; 2],
    /// The mixer's meters (`/vu-meter`): the master's output peak, left and
    /// right, then every part's, the highest since the editor last looked.
    vu: Meters,
}

/// `[AtomicU32; VU_LEN]`, which has no `Default` of its own.
struct Meters([AtomicU32; VU_LEN]);

impl Default for Meters {
    fn default() -> Self {
        Self(std::array::from_fn(|_| AtomicU32::new(0)))
    }
}

/// Master left/right, then part 0 left/right, part 1, ...
pub const VU_LEN: usize = 2 + 2 * ferrozyn_engine::globals::NUM_MIDI_PARTS;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Link {
    /// When an editor opens: fresh rings, replacing any old ones. Returns
    /// the connection's number for [`Link::disconnect`].
    pub fn connect(&self) -> (u64, EditorEnds) {
        let (etx, erx) = rtrb::RingBuffer::new(TO_ENGINE);
        let (ftx, frx) = rtrb::RingBuffer::new(FROM_ENGINE);
        let (wtx, wrx) = rtrb::RingBuffer::new(WATCH_FRAMES);
        let connection = self.connections.fetch_add(1, Ordering::Relaxed) + 1;
        // Dropped outside the lock.
        let old = lock(&self.ends).replace(EngineEnds { connection, rx: erx, tx: ftx, watch_tx: wtx });
        drop(old);
        (connection, EditorEnds { tx: etx, rx: frx, watch_rx: wrx })
    }

    /// When an editor closes; a later connection is left alone.
    pub fn disconnect(&self, connection: u64) {
        let old = {
            let mut g = lock(&self.ends);
            if g.as_ref().is_some_and(|e| e.connection == connection) { g.take() } else { None }
        };
        drop(old);
    }

    /// Audio thread, at the start of a block: applies what the editor sent.
    /// Never blocks: if the editor is connecting this very moment, the
    /// messages wait for the next block.
    pub fn service(&self, master: &mut Master, programs: &crate::programs::Programs) {
        if let Ok(mut g) = self.ends.try_lock()
            && let Some(ends) = g.as_mut()
        {
            serve(master, ends, programs);
        }
    }

    /// Editor thread, when no block has run for a while: the same under the
    /// master's lock, taken without waiting.
    pub fn service_idle(&self, shared: &crate::Shared) {
        let Some(mut guard) = shared.try_master() else {
            return;
        };
        let Some(master) = guard.as_deref_mut() else {
            return;
        };
        let _audio = crate::rtalloc::AudioScope::enter();
        shared.programs.apply(master);
        self.service(master, &shared.programs);
    }

    /// Audio thread, after a block: the watch frames the block made, to the
    /// editor (dropped without one).
    pub fn watch_out(&self, master: &Master) {
        let mut g = self.ends.try_lock().ok();
        let tx = g.as_mut().and_then(|g| g.as_mut()).map(|e| &mut e.watch_tx);
        let mut tx = tx;
        master.watcher.drain(|path, d| {
            if let Some(tx) = tx.as_deref_mut() {
                let mut data = [0.0; MAX_SAMPLE];
                let len = d.len().min(MAX_SAMPLE);
                data[..len].copy_from_slice(&d[..len]);
                let _ = tx.push(WatchFrame { path: Text::truncated(path), len, data });
            }
        });
    }

    /// Audio thread: the block's RMS levels.
    pub fn meter(&self, left: f32, right: f32) {
        for (slot, v) in self.peak.iter().zip([left, right]) {
            let old = f32::from_bits(slot.load(Ordering::Relaxed));
            if v > old {
                slot.store(v.to_bits(), Ordering::Relaxed);
            }
        }
    }

    /// Editor thread: the levels since the last call.
    pub fn take_peaks(&self) -> [f32; 2] {
        [0, 1].map(|i| f32::from_bits(self.peak[i].swap(0, Ordering::Relaxed)))
    }

    /// Audio thread, after a block: the master's peak meters.
    pub fn meter_vu(&self, master: &Master) {
        let vu = std::iter::once([master.vu.outpeakl, master.vu.outpeakr])
            .chain(master.vuoutpeakpartl.iter().zip(&master.vuoutpeakpartr).map(|(l, r)| [*l, *r]))
            .flatten();
        for (slot, v) in self.vu.0.iter().zip(vu) {
            if v > f32::from_bits(slot.load(Ordering::Relaxed)) {
                slot.store(v.to_bits(), Ordering::Relaxed);
            }
        }
    }

    /// Editor thread: the mixer's meters since the last call.
    pub fn take_vu(&self) -> [f32; VU_LEN] {
        std::array::from_fn(|i| f32::from_bits(self.vu.0[i].swap(0, Ordering::Relaxed)))
    }
}

fn serve(master: &mut Master, ends: &mut EngineEnds, programs: &crate::programs::Programs) {
    // Bounded per block, so a flood of reads cannot stretch one block.
    for _ in 0..1024 {
        let Ok(msg) = ends.rx.pop() else {
            break;
        };
        match msg {
            ToEngine::Set { path, arg } => match arg.to_value() {
                Some(v) => {
                    master.set_port(path.as_str(), v);
                }
                // An action: the port takes no argument. The ports that
                // act (`automate/clear`) ignore the value they get.
                // `padpars/prepare` is MiddleWare's: the loader builds the
                // tables.
                None => {
                    if let Some((part, kit)) = pad_prepare_target(path.as_str()) {
                        programs.prepare_pad(master, part, kit);
                    } else if let Some(part) = load_xiz_target(path.as_str()) {
                        programs.load_file(master, part);
                    } else {
                        master.set_port(path.as_str(), Value::I(0));
                    }
                }
            },
            ToEngine::Get { id, path } => {
                if ends.tx.slots() == 0 {
                    // The editor is behind; it asks again.
                    continue;
                }
                let arg = master
                    .get_port(path.as_str())
                    .map_or(Arg::None, |v| Arg::from_value(&v));
                let _ = ends.tx.push(FromEngine::Value { id, arg });
            }
            ToEngine::Panic => master.shut_up(),
            ToEngine::Watch { path } => master.watcher.add_watch(path.as_str()),
            ToEngine::Controller { chan, control, value } => {
                master.set_controller(chan, i32::from(control), i32::from(value));
            }
            ToEngine::Note { chan, note, velocity } => {
                if velocity == 0 {
                    master.note_off(chan, note);
                } else {
                    master.note_on(chan, note, velocity);
                }
            }
        }
    }
}

/// `/partN/load_xiz`: the browser's load of the file it queued.
fn load_xiz_target(path: &str) -> Option<usize> {
    path.strip_prefix("/part")?.strip_suffix("/load_xiz")?.parse().ok()
}

/// `/partN/kitM/padpars/prepare`: the part and the kit item.
fn pad_prepare_target(path: &str) -> Option<(usize, usize)> {
    let rest = path.strip_prefix("/part")?.strip_suffix("/padpars/prepare")?;
    let (part, kit) = rest.split_once("/kit")?;
    Some((part.parse().ok()?, kit.parse().ok()?))
}
