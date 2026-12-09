//! The editor's view of the engine: port values by path, kept fresh.
//!
//! Zyn-Fusion keeps a `RemoteParam` per widget, which asks MiddleWare for
//! the value once and is told about changes. Here a widget asks the model
//! for its path every time its binding is evaluated; the model answers from
//! its cache, asks the engine for paths it has not got, and re-reads every
//! path the screen used recently a few times a second, so values the
//! engine changes on its own (MIDI, automation, a program change, a loaded
//! project) show up. When anything changed it bumps a serial the bindings
//! depend on, and they are evaluated again.
//!
//! Writes go to the engine at once and into the cache, then the port is
//! read back, so the widget shows what the port actually stored.

use std::collections::HashMap;
use std::sync::Arc;

use ferrozyn_engine::misc::master::Master;
use ferrozyn_engine::ports::{Kind, Meta, Value, lookup_meta};

use crate::Shared;
use crate::link::{Arg, EditorEnds, FromEngine, Text, ToEngine};

/// Ticks a path stays watched after the screen last used it.
const WATCH_TICKS: u64 = 30;
/// Re-read watched paths every this many ticks.
const REFRESH_EVERY: u64 = 8;
/// With no audio block for this many ticks, the editor serves the rings.
const IDLE_TICKS: u64 = 6;

struct Port {
    path: String,
    value: Option<Value>,
    /// A read is on its way.
    asked: bool,
    seen: u64,
}

pub struct Model {
    shared: Arc<Shared>,
    ends: EditorEnds,
    connection: u64,
    ids: HashMap<String, u32>,
    ports: Vec<Port>,
    metas: HashMap<String, Option<Meta>>,
    /// The PADsynth parameter sets with stale samples (`needPrepare`).
    stale_pads: std::collections::HashSet<String>,
    /// Messages the ring had no room for.
    backlog: Vec<ToEngine>,
    tick: u64,
    last_blocks: u64,
    quiet: u64,
    /// Something the screen shows changed since the last tick.
    pub dirty: bool,
    /// The scopes' watch points: the tick a screen last drew one, and its
    /// last frame (`OSC::RemoteParam#set_watch`).
    scopes: HashMap<String, (u64, Vec<f32>)>,
}

impl Drop for Model {
    fn drop(&mut self) {
        self.shared.link.disconnect(self.connection);
    }
}

impl Model {
    pub fn new(shared: Arc<Shared>) -> Model {
        let (connection, ends) = shared.link.connect();
        Model {
            shared,
            ends,
            connection,
            ids: HashMap::new(),
            ports: Vec::new(),
            metas: HashMap::new(),
            stale_pads: std::collections::HashSet::new(),
            backlog: Vec::new(),
            tick: 0,
            last_blocks: u64::MAX,
            quiet: 0,
            dirty: false,
            scopes: HashMap::new(),
        }
    }

    fn send(&mut self, msg: ToEngine) {
        if !self.backlog.is_empty() || self.ends.tx.push(msg).is_err() {
            self.backlog.push(msg);
        }
    }

    fn id(&mut self, path: &str) -> u32 {
        if let Some(&id) = self.ids.get(path) {
            return id;
        }
        #[allow(clippy::cast_possible_truncation)]
        let id = self.ports.len() as u32;
        self.ports.push(Port { path: path.to_owned(), value: None, asked: false, seen: 0 });
        self.ids.insert(path.to_owned(), id);
        id
    }

    fn ask(&mut self, id: u32) {
        let port = &mut self.ports[id as usize];
        if port.asked {
            return;
        }
        let Some(path) = Text::new(&port.path) else {
            return;
        };
        port.asked = true;
        self.send(ToEngine::Get { id, path });
    }

    /// The port's value as last read; asks for it if it has not been.
    pub fn value(&mut self, path: &str) -> Option<Value> {
        let id = self.id(path);
        let tick = self.tick;
        let port = &mut self.ports[id as usize];
        port.seen = tick;
        let v = port.value.clone();
        if v.is_none() {
            self.ask(id);
        }
        v
    }

    pub fn meta(&mut self, path: &str) -> Option<Meta> {
        if let Some(m) = self.metas.get(path) {
            return *m;
        }
        let m = lookup_meta::<Master>(path);
        self.metas.insert(path.to_owned(), m);
        m
    }

    /// MiddleWare's `needPrepare`: whether the PADsynth parameters at
    /// `base` (".../padpars/") changed since their samples were made here.
    pub fn needs_prepare(&self, base: &str) -> bool {
        self.stale_pads.contains(base)
    }

    /// After a paste into the object at `url`: a PADsynth, its oscillator
    /// or its resonance needs its samples again, as after a write to them.
    pub fn pasted(&mut self, url: &str) {
        const PAD: &str = "/padpars/";
        if let Some(i) = url.find(PAD) {
            let (base, rel) = url.split_at(i + PAD.len());
            if rel.is_empty() || rel.starts_with("oscilgen/") || rel.starts_with("resonance/") {
                self.stale_pads.insert(base.to_owned());
            }
        }
        self.dirty = true;
    }

    /// Marks or clears `needPrepare` for a write to `path`.
    fn track_prepare(&mut self, path: &str) {
        const PAD: &str = "/padpars/";
        let Some(i) = path.find(PAD) else {
            return;
        };
        let (base, rel) = path.split_at(i + PAD.len());
        if rel == "prepare" {
            self.stale_pads.remove(base);
        } else if ferrozyn_engine::ports::padnote::marks_samples_stale(rel) {
            self.stale_pads.insert(base.to_owned());
        }
    }

    /// Writes a port, and reads it back.
    pub fn set(&mut self, path: &str, v: Value) {
        self.track_prepare(path);
        let Some(text) = Text::new(path) else {
            return;
        };
        let id = self.id(path);
        self.send(ToEngine::Set { path: text, arg: Arg::from_value(&v) });
        let port = &mut self.ports[id as usize];
        port.value = Some(v);
        port.asked = false;
        self.ask(id);
        self.dirty = true;
    }

    /// An action port (no argument).
    pub fn action(&mut self, path: &str) {
        if path == "/Panic" {
            self.send(ToEngine::Panic);
            return;
        }
        self.track_prepare(path);
        if let Some(text) = Text::new(path) {
            self.send(ToEngine::Set { path: text, arg: Arg::None });
        }
        self.dirty = true;
    }

    pub fn note(&mut self, chan: u8, note: u8, velocity: u8) {
        self.send(ToEngine::Note { chan, note, velocity });
    }

    pub fn controller(&mut self, chan: u8, control: u8, value: u8) {
        self.send(ToEngine::Controller { chan, control, value });
    }

    /// Called once per frame: takes the engine's answers, re-reads what the
    /// screen shows, and serves the rings if the host is not processing.
    pub fn tick(&mut self) {
        self.tick += 1;
        while !self.backlog.is_empty() {
            if self.ends.tx.push(self.backlog[0]).is_err() {
                break;
            }
            self.backlog.remove(0);
        }

        let blocks = self.shared.link.blocks.load(std::sync::atomic::Ordering::Relaxed);
        if blocks == self.last_blocks {
            self.quiet += 1;
        } else {
            self.quiet = 0;
            self.last_blocks = blocks;
        }
        if self.quiet >= IDLE_TICKS {
            self.shared.link.service_idle(&self.shared);
        }

        while let Ok(msg) = self.ends.rx.pop() {
            match msg {
                FromEngine::Value { id, arg } => {
                    let Some(port) = self.ports.get_mut(id as usize) else {
                        continue;
                    };
                    port.asked = false;
                    let v = arg.to_value();
                    if v.is_some() && port.value != v {
                        port.value = v;
                        self.dirty = true;
                    }
                }
            }
        }

        while let Ok(frame) = self.ends.watch_rx.pop() {
            if let Some(s) = self.scopes.get_mut(frame.path.as_str()) {
                s.1.clear();
                s.1.extend_from_slice(&frame.data[..frame.len]);
                self.dirty = true;
            }
        }
        // Zest asks for the next frame on every animation frame; the
        // engine drops a point once it sent a frame of it.
        let tick = self.tick;
        self.scopes.retain(|_, s| tick.saturating_sub(s.0) <= WATCH_TICKS);
        let paths: Vec<Text> = self.scopes.keys().filter_map(|p| Text::new(p)).collect();
        for path in paths {
            self.send(ToEngine::Watch { path });
        }

        if self.tick.is_multiple_of(REFRESH_EVERY) {
            let tick = self.tick;
            let watched: Vec<u32> = (0..self.ports.len())
                .filter(|&i| tick.saturating_sub(self.ports[i].seen) <= WATCH_TICKS)
                .map(|i| {
                    #[allow(clippy::cast_possible_truncation)]
                    let id = i as u32;
                    id
                })
                .collect();
            for id in watched {
                self.ask(id);
            }
        }
    }

    /// Keeps a watch point watched (the scope calls it while it is shown).
    pub fn watch(&mut self, path: &str) {
        let tick = self.tick;
        self.scopes.entry(path.to_owned()).or_insert_with(|| (tick, Vec::new())).0 = tick;
    }

    /// A watch point's last frame; empty until one came.
    pub fn scope(&self, path: &str) -> &[f32] {
        self.scopes.get(path).map_or(&[], |s| &s.1)
    }

    /// Asks for every port again (after the master was replaced).
    pub fn reask(&mut self) {
        #[allow(clippy::cast_possible_truncation)]
        for id in 0..self.ports.len() as u32 {
            self.ask(id);
        }
    }

    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    pub fn peaks(&self) -> [f32; 2] {
        self.shared.link.take_peaks()
    }

    pub fn vu(&self) -> [f32; crate::link::VU_LEN] {
        self.shared.link.take_vu()
    }
}

// ---------------------------------------------------------------------------
// Zyn-Fusion's mapping between a widget's 0..1 and a port's value
// (mruby-widget-lib's `remote_param_set_value` and `remote_cb`).
// ---------------------------------------------------------------------------

fn bounds(m: &Meta) -> (f32, f32) {
    #[allow(clippy::cast_possible_truncation)]
    (m.min.unwrap_or(0.0) as f32, m.max.unwrap_or(0.0) as f32)
}

fn is_log(m: &Meta) -> bool {
    m.scale.is_some_and(|s| s.contains("log"))
}

fn logmin(m: &Meta) -> f32 {
    #[allow(clippy::cast_possible_truncation)]
    m.logmin.map_or(bounds(m).0, |l| l as f32)
}

/// A port value as a widget position in 0..1.
pub fn to_norm(m: Option<&Meta>, v: &Value) -> f32 {
    let Some(m) = m else {
        return match v {
            Value::I(i) => *i as f32 / 127.0,
            Value::F(f) => *f,
            Value::T(b) => f32::from(u8::from(*b)),
            Value::S(_) => 0.0,
        };
    };
    let (min, max) = bounds(m);
    let n = match v {
        Value::I(i) => {
            let (min, max) = if max == 0.0 && min == 0.0 { (0.0, 127.0) } else { (min, max) };
            (*i as f32 - min) / (max - min)
        }
        Value::F(f) => {
            let mut val = *f;
            if is_log(m) {
                let lm = logmin(m);
                if val > min && val < lm {
                    val = if val < 0.5 * (min + lm) { min } else { lm };
                }
                if val == min {
                    0.0
                } else {
                    let mut x = if lm > 0.0 {
                        let b = lm.ln();
                        let a = max.ln() - b;
                        (val.ln() - b) / a
                    } else {
                        let a = (1.0f32 + 4096.0).ln();
                        (1.0 + val * 4096.0 / max).ln() / a
                    };
                    if lm != min {
                        x = 0.93 * x + 0.07;
                    }
                    x
                }
            } else {
                (val - min) / (max - min)
            }
        }
        Value::T(b) => f32::from(u8::from(*b)),
        Value::S(_) => 0.0,
    };
    if n.is_finite() { n.clamp(0.0, 1.0) } else { 0.0 }
}

/// A widget position in 0..1 as the value to write.
pub fn from_norm(m: Option<&Meta>, x: f32) -> Value {
    let x = x.clamp(0.0, 1.0);
    let Some(m) = m else {
        #[allow(clippy::cast_possible_truncation)]
        return Value::I((127.0 * x) as i32);
    };
    let (min, max) = bounds(m);
    match m.kind {
        Kind::I => {
            let p127 = min == 0.0 && (max == 127.0 || max == 0.0);
            #[allow(clippy::cast_possible_truncation)]
            let next = if p127 { (127.0 * x) as i32 } else { ((max - min) * x + min) as i32 };
            Value::I(next)
        }
        Kind::F => {
            if !is_log(m) {
                return Value::F((max - min) * x + min);
            }
            let lm = logmin(m);
            let mut value = x;
            if lm != min && value > 0.0 && value < 0.07 {
                value = if value < 0.035 { 0.0 } else { 0.07 };
            }
            if lm != min && value == 0.0 {
                return Value::F(min);
            }
            let x = if lm == min {
                value
            } else {
                let a = 1.0 / 0.93;
                a * value + (1.0 - a)
            };
            if lm > 0.0 {
                let b = lm.ln();
                let a = max.ln() - b;
                Value::F((a * x + b).exp())
            } else {
                let a = (1.0f32 + 4096.0).ln();
                Value::F(((a * x).exp() - 1.0) * max / 4096.0)
            }
        }
        Kind::T => Value::T(x >= 0.5),
        Kind::S => Value::S(String::new()),
    }
}

/// What Zyn-Fusion prints for a value (`displayValueToText`), with an
/// option's name for enumerated ports.
pub fn display(m: Option<&Meta>, v: &Value) -> String {
    let unit = m.and_then(|m| m.unit).filter(|u| *u != "none");
    let mut s = match v {
        Value::I(i) => {
            if let Some(m) = m
                && let Some(o) = m.options.iter().find(|o| o.0 == *i)
            {
                return o.1.to_owned();
            }
            i.to_string()
        }
        Value::F(f) => {
            let r = (f * 100.0).round() / 100.0;
            // Ruby prints floats with at least one decimal.
            if r == r.trunc() { format!("{r:.1}") } else { format!("{r}") }
        }
        Value::T(b) => if *b { "on" } else { "off" }.to_owned(),
        Value::S(s) => return s.clone(),
    };
    if let Some(u) = unit {
        s.push(' ');
        s.push_str(u);
    }
    s
}

/// The option list of an enumerated port, as `(value, name)`.
pub fn options(m: Option<&Meta>) -> &'static [(i32, &'static str)] {
    m.map_or(&[], |m| m.options)
}
