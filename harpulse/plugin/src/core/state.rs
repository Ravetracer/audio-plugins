//! Presets and the plugin's state, both JSON.
//!
//! A **preset** is an object with `"<key>": 1` (`product::KEY`), its name, author and
//! description, and a snapshot: `params` by name, the notes that are switched
//! off, the scale keyboard and the octaves the bars choose from.
//! The mode, if it is not the first, how it is drawn, and its `taps` and `lines`
//! are part of a snapshot. A preset may carry `patterns`, each a snapshot of its own with its
//! `bars` and what comes `then`; `pattern` is the one that plays. The **state** is the same object
//! with `"state": true` and what only a project needs: the session
//! parameters, MIDI controllers, dice settings and the look. Whatever is
//! missing keeps its default, whatever is unknown is ignored.

use std::sync::atomic::Ordering::Relaxed;

use aura::prelude::*;
use harpulse_engine::BARS;
use harpulse_engine::life::{Board, MAX_ROWS};
use harpulse_engine::shapes::{EACH, Edge, MOST, MOST_LINKS, MOST_ZONES, Sketch, Zone};
use harpulse_engine::rain::{Layout, Line, Sound, Tap};
use harpulse_engine::seq::Mode;
use harpulse_engine::wheels::{Hoop, Hoops, MOST_HOOPS};
use serde_json::{Map, Value, json};

use crate::params::{PluginParams, id, infos, is_session, key};
use crate::product::{KEY, LOOK_MARK, MODES, STYLES, first_board, first_hoops, first_rain, first_sketch};
use harpulse_engine::patterns::{MOST_BARS, PATTERNS, Then, Turn};

use crate::bank::{self, Bank, Slot, Step};
use crate::shared::{DEFAULT_POOL, Doc, Look, PresetInfo, Snapshot};

const VERSION: u64 = 1;

// ---- snapshots -----------------------------------------------------------

pub fn snapshot(p: &PluginParams) -> Snapshot {
    Snapshot {
        values: infos().iter().filter(|i| !is_session(i.id)).filter_map(|i| Some((i.id, p.get_plain(i.id)?))).collect(),
        enabled: p.shared.enabled(),
        scale: p.shared.custom_scale(),
        pools: std::array::from_fn(|b| p.shared.octave_pool(b)),
        mode: p.shared.mode(),
        style: p.shared.style(),
        layout: Box::new(*p.shared.layout()),
        snow_seed: p.shared.snow_seed(),
        water_seed: p.shared.water_seed(),
        shape_seed: p.shared.shape_seed(),
        sketch: Box::new(p.shared.sketch()),
        hoops: p.shared.hoops(),
        board: p.shared.board(),
    }
}

pub fn default_snapshot() -> Snapshot {
    Snapshot {
        values: infos().iter().filter(|i| !is_session(i.id)).map(|i| (i.id, i.default_plain)).collect(),
        enabled: u128::MAX,
        scale: 0xFFF,
        pools: [DEFAULT_POOL; BARS],
        mode: Mode::default(),
        style: 0,
        layout: Box::new(first_rain()),
        snow_seed: 0,
        water_seed: 0,
        shape_seed: 0,
        sketch: Box::new(first_sketch()),
        hoops: first_hoops(),
        board: first_board(),
    }
}

pub fn apply(p: &PluginParams, s: &Snapshot) {
    apply_plain(p, s);
    if p.shared.board() != s.board {
        p.shared.set_board(&s.board);
    }
    if p.shared.sketch() != *s.sketch {
        p.shared.set_sketch(&s.sketch);
        p.shared.pick_zone(None);
    }
    if p.shared.hoops() != s.hoops {
        p.shared.set_hoops(&s.hoops);
        p.shared.pick_hoop(None);
    }
    let same = *p.shared.layout() == *s.layout;
    if !same {
        p.shared.set_layout(&s.layout);
        p.shared.select(0);
    }
}

/// All but the painting, the layout, the drawing and the hoops, which need a lock.
pub fn apply_plain(p: &PluginParams, s: &Snapshot) {
    for (id, v) in &s.values {
        p.set_plain(*id, *v);
    }
    p.shared.set_enabled(s.enabled);
    p.shared.set_custom_scale(s.scale);
    for (b, pool) in s.pools.iter().enumerate() {
        p.shared.set_octave_pool(b, *pool);
    }
    p.shared.set_mode(s.mode);
    p.shared.set_style(s.style);
    p.shared.set_snow_seed(s.snow_seed);
    p.shared.set_water_seed(s.water_seed);
    p.shared.set_shape_seed(s.shape_seed);
    p.snap_smoothers();
}

/// The notes that are off, as their numbers from the inside, from 1.
fn off_notes(enabled: u128) -> Vec<usize> {
    (0..harpulse_engine::MAX_NOTES).filter(|i| enabled & (1 << i) == 0).map(|i| i + 1).collect()
}

/// Only what differs from the defaults: short, and readable in an editor.
fn snapshot_json(s: &Snapshot) -> Map<String, Value> {
    let mut m = Map::new();
    let mut params = Map::new();
    for (id, v) in &s.values {
        if let Some(i) = infos().iter().find(|i| i.id == *id)
            && i.default_plain.to_bits() != v.to_bits()
        {
            params.insert(key(i), json!(v));
        }
    }
    m.insert("params".into(), Value::Object(params));
    let off = off_notes(s.enabled);
    if !off.is_empty() {
        m.insert("off".into(), json!(off));
    }
    if s.scale != 0xFFF {
        m.insert("scale-keys".into(), json!((0..12).filter(|b| s.scale & (1 << b) != 0).collect::<Vec<_>>()));
    }
    if s.pools != [DEFAULT_POOL; BARS] {
        m.insert("octave-pools".into(), json!(s.pools));
    }
    if s.mode != Mode::default() {
        m.insert("mode".into(), json!(MODES[s.mode as usize].to_lowercase()));
    }
    if s.snow_seed != 0 {
        m.insert("snow-seed".into(), json!(s.snow_seed));
    }
    if s.water_seed != 0 {
        m.insert("water-seed".into(), json!(s.water_seed));
    }
    if s.shape_seed != 0 {
        m.insert("shape-seed".into(), json!(s.shape_seed));
    }
    if s.mode == Mode::Shapes || *s.sketch != first_sketch() {
        m.insert("zones".into(), s.sketch.zones().iter().map(zone_json).collect());
        m.insert("links".into(), s.sketch.links().iter().map(|l| format!("{}-{}", shape_name(l[0]), shape_name(l[1]))).collect());
        let sizes: Map<_, _> = (0u8..).zip(&s.sketch.sizes).filter_map(|(i, v)| Some((shape_name(i), json!((*v)?)))).collect();
        if !sizes.is_empty() {
            m.insert("sizes".into(), Value::Object(sizes));
        }
    }
    if s.mode == Mode::Wheels || s.hoops != first_hoops() {
        m.insert("hoops".into(), s.hoops.all().iter().map(hoop_json).collect());
    }
    // As with the layout, what a new one starts with may change.
    if s.mode == Mode::Life || s.board != first_board() {
        m.insert("board".into(), json!(board_lines(&s.board)));
    }
    if s.style != 0 {
        m.insert("style".into(), json!(STYLES[s.style].to_lowercase()));
    }
    // Always written where it plays: what a new one starts with may change.
    if s.mode == Mode::Rain || *s.layout != first_rain() {
        if s.layout.seed != 0 {
            m.insert("seed".into(), json!(s.layout.seed));
        }
        m.insert("taps".into(), s.layout.taps().iter().map(tap_json).collect());
        m.insert("lines".into(), s.layout.lines().iter().map(line_json).collect());
    }
    m
}

/// The letters of the kinds of shapes, in the engine's order: `t2` is the second triangle.
const LETTERS: [char; 6] = ['c', 't', 's', 'p', 'h', 'x'];

fn shape_name(i: u8) -> String {
    let i = usize::from(i).min(MOST - 1);
    format!("{}{}", LETTERS[i / EACH], i % EACH + 1)
}
fn shape_number(t: &str) -> Option<u8> {
    let kind = LETTERS.iter().position(|l| t.starts_with(*l))?;
    let n = t[1..].parse::<usize>().ok().filter(|n| (1..=EACH).contains(n))?;
    u8::try_from(kind * EACH + n - 1).ok()
}

const EDGES: [(&str, Edge); 3] = [("in", Edge::In), ("out", Edge::Out), ("both", Edge::Both)];

fn zone_json(z: &Zone) -> Value {
    let d = Zone::default();
    let plays = |e: Edge| json!(EDGES.iter().find(|n| n.1 == e).map(|n| n.0));
    sparse(vec![
        ("x", json!(z.p[0]), Value::Null),
        ("y", json!(z.p[1]), Value::Null),
        ("width", json!(z.size[0]), Value::Null),
        ("height", json!(z.size[1]), Value::Null),
        ("plays", plays(z.plays), plays(d.plays)),
        ("octave", json!(z.octave), json!(d.octave)),
        ("channel", json!(z.channel), json!(d.channel)),
    ])
}

fn zone_from(v: &Value) -> Zone {
    let num = |k: &str, or: f64| v[k].as_f64().unwrap_or(or);
    Zone {
        p: [num("x", 0.0), num("y", 0.0)],
        size: [num("width", 0.2), num("height", 0.2)],
        plays: EDGES.iter().find(|n| v["plays"].as_str() == Some(n.0)).map_or(Edge::In, |n| n.1),
        octave: v["octave"].as_i64().and_then(|n| i8::try_from(n).ok()).unwrap_or(0),
        channel: byte(&v["channel"], 0),
    }
}

fn hoop_json(h: &Hoop) -> Value {
    let d = Hoop::default();
    let plays = |e: Edge| json!(EDGES.iter().find(|n| n.1 == e).map(|n| n.0));
    sparse(vec![
        ("x", json!(h.p[0]), Value::Null),
        ("y", json!(h.p[1]), Value::Null),
        ("size", json!(h.size), Value::Null),
        ("tilt", json!(h.tilt), json!(d.tilt)),
        ("span", json!(h.span), json!(d.span)),
        ("plays", plays(h.plays), plays(d.plays)),
        ("channel", json!(h.channel), json!(d.channel)),
    ])
}

fn hoop_from(v: &Value) -> Hoop {
    let d = Hoop::default();
    let num = |v: &Value, or: f64| v.as_f64().unwrap_or(or);
    // One number is a circle.
    let size = v["size"].as_f64().map_or_else(|| [0, 1].map(|n| num(&v["size"][n], d.size[n])), |r| [r; 2]);
    Hoop {
        p: [num(&v["x"], d.p[0]), num(&v["y"], d.p[1])],
        size,
        tilt: num(&v["tilt"], d.tilt),
        span: byte(&v["span"], d.span),
        plays: EDGES.iter().find(|n| v["plays"].as_str() == Some(n.0)).map_or(d.plays, |n| n.1),
        channel: byte(&v["channel"], d.channel),
    }
}

/// As it is seen, the highest row that has a cell first and the lowest of all last.
fn board_lines(b: &Board) -> Vec<String> {
    let rows = MAX_ROWS - b.0.iter().rev().take_while(|r| **r == 0).count();
    let line = |r: &u32| (0..32 - r.leading_zeros()).map(|c| if r >> c & 1 == 1 { '#' } else { '.' }).collect();
    b.0[..rows].iter().rev().map(line).collect()
}

/// An object of the entries whose value is not the default.
fn sparse(all: Vec<(&str, Value, Value)>) -> Value {
    Value::Object(all.into_iter().filter(|(_, v, or)| v != or).map(|(k, v, _)| (k.to_owned(), v)).collect())
}

fn tap_json(t: &Tap) -> Value {
    let d = Tap::default();
    let part = |a: u8, b: u8| json!([a, b]);
    sparse(vec![
        ("x", json!(t.x), Value::Null),
        ("y", json!(t.y), json!(d.y)),
        ("drops", part(t.drops, t.beats), part(d.drops, d.beats)),
        ("late", json!(t.late), json!(d.late)),
        ("push", json!(t.push), json!(d.push)),
        ("aim", json!(t.aim), json!(d.aim)),
        ("plays", part(t.plays, t.of), part(d.plays, d.of)),
        ("chance", json!(t.chance), json!(d.chance)),
        ("channel", json!(t.channel), json!(d.channel)),
        ("on", json!(t.on), json!(d.on)),
        ("locked", json!(t.locked), json!(d.locked)),
    ])
}

const SOUNDS: [(&str, Sound); 3] = [("on", Sound::On), ("silent", Sound::Silent), ("open", Sound::Open)];

fn line_json(s: &Line) -> Value {
    let d = Line::default();
    let part = |a: u8, b: u8| json!([a, b]);
    let sound = |s: Sound| json!(SOUNDS.iter().find(|n| n.1 == s).map(|n| n.0));
    sparse(vec![
        ("x", json!(s.x), Value::Null),
        ("y", json!(s.y), Value::Null),
        ("length", json!(s.length), Value::Null),
        ("angle", json!(s.angle), json!(d.angle)),
        ("sound", sound(s.sound), sound(d.sound)),
        ("key", json!(s.key), json!(d.key)),
        ("plays", part(s.plays, s.of), part(d.plays, d.of)),
        ("channel", json!(s.channel), json!(d.channel)),
        ("locked", json!(s.locked), json!(d.locked)),
    ])
}

/// Any number a file may hold as one of these, out of range or not.
fn byte(v: &Value, or: u8) -> u8 {
    v.as_u64().map_or(or, |n| u8::try_from(n).unwrap_or(u8::MAX))
}

fn tap_from(v: &Value) -> Tap {
    let d = Tap::default();
    let num = |k: &str, or: f64| v[k].as_f64().unwrap_or(or);
    let flag = |k: &str, or: bool| v[k].as_bool().unwrap_or(or);
    Tap {
        on: flag("on", d.on),
        x: num("x", d.x),
        y: num("y", d.y),
        drops: byte(&v["drops"][0], d.drops),
        beats: byte(&v["drops"][1], d.beats),
        late: num("late", d.late),
        push: num("push", d.push),
        aim: num("aim", d.aim),
        plays: byte(&v["plays"][0], d.plays),
        of: byte(&v["plays"][1], d.of),
        chance: num("chance", d.chance),
        channel: byte(&v["channel"], d.channel),
        locked: flag("locked", d.locked),
    }
}

fn line_from(v: &Value) -> Line {
    let d = Line::default();
    let num = |k: &str, or: f64| v[k].as_f64().unwrap_or(or);
    Line {
        x: num("x", d.x),
        y: num("y", d.y),
        length: num("length", d.length),
        angle: num("angle", d.angle),
        sound: SOUNDS.iter().find(|n| v["sound"].as_str() == Some(n.0)).map_or(d.sound, |n| n.1),
        key: v["key"].is_u64().then(|| byte(&v["key"], 0)),
        plays: byte(&v["plays"][0], d.plays),
        of: byte(&v["plays"][1], d.of),
        channel: byte(&v["channel"], d.channel),
        locked: v["locked"].as_bool().unwrap_or(d.locked),
    }
}

/// A value a parameter can take: finite, in range, whole where it must be.
fn valid(i: &ParamInfo, v: f64) -> Option<f64> {
    if !v.is_finite() {
        return None;
    }
    let v = v.clamp(i.range.min(), i.range.max());
    Some(if i.kind == ParamValueKind::Float { v } else { v.round() })
}

fn snapshot_from(v: &Value) -> Snapshot {
    let mut s = default_snapshot();
    if let Some(params) = v["params"].as_object() {
        for (id, slot) in &mut s.values {
            if let Some(i) = infos().iter().find(|i| i.id == *id)
                && let Some(v) = params.get(&key(i)).and_then(Value::as_f64).and_then(|v| valid(i, v))
            {
                *slot = v;
            }
        }
    }
    let small = |v: &Value, max: u64| v.as_u64().filter(|n| *n <= max);
    if let Some(off) = v["off"].as_array() {
        for n in off.iter().filter_map(|n| small(n, 128)).filter(|n| *n > 0) {
            s.enabled &= !(1 << (n - 1));
        }
    }
    if let Some(keys) = v["scale-keys"].as_array() {
        s.scale = keys.iter().filter_map(|n| small(n, 11)).fold(0, |m, n| m | 1 << n);
    }
    if let Some(pools) = v["octave-pools"].as_array() {
        for (slot, v) in s.pools.iter_mut().zip(pools) {
            #[allow(clippy::cast_possible_truncation)]
            if let Some(v) = small(v, 127) {
                *slot = v as u8;
            }
        }
    }
    let is = |v: &Value, name: &str| v.as_str().is_some_and(|t| t.eq_ignore_ascii_case(name));
    // A mode from a later version is the first one, too.
    s.mode = MODES.iter().position(|n| is(&v["mode"], n)).map_or(Mode::default(), |n| Mode::ALL[n]);
    s.snow_seed = v["snow-seed"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
    s.water_seed = v["water-seed"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
    s.shape_seed = v["shape-seed"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
    {
        // Each of them alone counts, too.
        let or = first_sketch();
        let zones = v["zones"].as_array().map_or_else(|| or.zones().to_vec(), |z| z.iter().take(MOST_ZONES).map(zone_from).collect());
        let link = |l: &Value| l.as_str()?.split_once('-').and_then(|(a, b)| Some([shape_number(a)?, shape_number(b)?]));
        let links = v["links"].as_array().map_or_else(|| or.links().to_vec(), |l| l.iter().take(MOST_LINKS).filter_map(link).collect());
        *s.sketch = Sketch::new(&zones, &links);
        for (name, v) in v["sizes"].as_object().into_iter().flatten() {
            if let Some(i) = shape_number(name) {
                s.sketch.sizes[usize::from(i)] = v.as_f64();
            }
        }
        s.sketch.tidy();
    }
    if let Some(hoops) = v["hoops"].as_array() {
        s.hoops = Hoops::new(&hoops.iter().take(MOST_HOOPS).map(hoop_from).collect::<Vec<_>>());
    }
    if let Some(lines) = v["board"].as_array() {
        let lines: Vec<_> = lines.iter().map(|l| l.as_str().unwrap_or_default()).collect();
        s.board = Board::read(lines.into_iter());
    }
    s.style = STYLES.iter().position(|n| is(&v["style"], n)).unwrap_or(0);
    if let (Some(taps), Some(lines)) = (v["taps"].as_array(), v["lines"].as_array()) {
        let taps: Vec<_> = taps.iter().take(harpulse_engine::rain::MAX_TAPS).map(tap_from).collect();
        let lines: Vec<_> = lines.iter().take(harpulse_engine::rain::MAX_LINES).map(line_from).collect();
        *s.layout = Layout::new(&taps, &lines);
        s.layout.seed = v["seed"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
    }
    s
}

const THENS: [&str; 4] = ["next", "first", "random", "stay"];

/// One pattern by itself, as it goes to the clipboard.
pub fn slot_json(s: &Slot) -> Value {
    let Some(what) = &s.what else { return Value::Null };
    let mut m = snapshot_json(what);
    if s.turn.bars != Turn::default().bars {
        m.insert("bars".into(), json!(s.turn.bars));
    }
    if s.turn.then != Turn::default().then {
        m.insert("then".into(), json!(THENS[s.turn.then as usize]));
    }
    Value::Object(m)
}

pub fn slot_from(v: &Value) -> Slot {
    if !v.is_object() {
        return Slot::default();
    }
    let bars = v["bars"].as_u64().and_then(|n| u16::try_from(n).ok()).map_or(Turn::default().bars, |n| n.clamp(1, MOST_BARS));
    let then = THENS.iter().position(|t| v["then"] == *t).map_or(Then::default(), |n| Then::ALL[n]);
    Slot { what: Some(snapshot_from(v)), turn: Turn { used: true, bars, then } }
}

/// Written as soon as there is more to it than one pattern.
fn bank_json(b: &Bank, m: &mut Map<String, Value>) {
    let first = &b.slots[0];
    let alone = b.slots[1..].iter().all(|s| s.what.is_none()) && first.turn == Turn { used: true, ..Turn::default() };
    if alone {
        return;
    }
    m.insert("patterns".into(), b.slots.iter().map(slot_json).collect());
    m.insert("pattern".into(), json!(b.current));
    // Up to 0.8 a pattern was a copy that what was played later did not change.
    m.insert("bank".into(), json!(1));
}

/// The patterns, `now` being the one that plays.
fn bank_from(v: &Value, now: &Snapshot) -> Option<Bank> {
    let list = v["patterns"].as_array()?;
    let mut slots: Vec<Slot> = (0..PATTERNS).map(|n| list.get(n).map_or_else(Slot::default, slot_from)).collect();
    if v["bank"].as_u64().is_none() && slots.iter().all(|s| s.what.is_none()) {
        return None;
    }
    let said = v["pattern"].as_u64().and_then(|n| usize::try_from(n).ok()).filter(|n| *n < PATTERNS);
    let current = if v["bank"].as_u64().is_some() {
        said.unwrap_or(0)
    } else {
        // Of old, what plays may be in none of them, and none of them may be lost.
        said.filter(|n| slots[*n].what.as_ref() == Some(now))
            .or_else(|| slots.iter().position(|s| s.what.is_none()))
            .unwrap_or(0)
    };
    slots[current].what = Some(now.clone());
    slots[current].turn.used = true;
    let on = |k: &str| v[k].as_bool().unwrap_or(false);
    Some(Bank { slots, current, advance: on("advance"), start_over: on("start-over") })
}

// ---- looks ---------------------------------------------------------------

pub fn look_json(l: &Look) -> Value {
    let hex = |c: u32| format!("#{c:06X}");
    json!({ "background": hex(l.back), "main": hex(l.main), "inner": hex(l.inner), "outer": hex(l.outer) })
}

pub fn parse_hex(t: &str) -> Option<u32> {
    let t = t.trim().trim_start_matches('#');
    (t.len() == 6 && t.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u32::from_str_radix(t, 16).ok()).flatten()
}

pub fn look_from(v: &Value) -> Option<Look> {
    let c = |k: &str| v[k].as_str().and_then(parse_hex);
    Some(Look { back: c("background")?, main: c("main")?, inner: c("inner")?, outer: c("outer")? })
}

/// A look file.
pub fn write_look(l: &Look) -> Vec<u8> {
    serde_json::to_vec_pretty(&json!({ LOOK_MARK: 1, "look": look_json(l) })).unwrap_or_default()
}

pub fn read_look(data: &[u8]) -> Option<Look> {
    let v: Value = serde_json::from_slice(data).ok()?;
    v[LOOK_MARK].as_u64()?;
    look_from(&v["look"])
}

// ---- presets -------------------------------------------------------------

pub struct Preset {
    pub info: PresetInfo,
    pub snapshot: Snapshot,
    pub bank: Option<Bank>,
}

pub fn write_preset(p: &PluginParams, info: &PresetInfo) -> Vec<u8> {
    let mut m = Map::new();
    m.insert(KEY.into(), json!(VERSION));
    m.insert("name".into(), json!(info.name));
    m.insert("author".into(), json!(info.author));
    m.insert("description".into(), json!(info.description));
    m.extend(snapshot_json(&snapshot(p)));
    let b = bank::all(p);
    bank_json(&b, &mut m);
    if m.contains_key("patterns") {
        for (key, on) in [("advance", b.advance), ("start-over", b.start_over)].into_iter().filter(|k| k.1) {
            m.insert(key.into(), json!(on));
        }
    }
    serde_json::to_vec_pretty(&Value::Object(m)).unwrap_or_default()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().into()
}

fn preset_from(v: &Value) -> Option<Preset> {
    v[KEY].as_u64().filter(|n| *n <= VERSION)?;
    v["params"].as_object()?;
    let snapshot = snapshot_from(v);
    Some(Preset {
        bank: bank_from(v, &snapshot),
        info: PresetInfo { name: text(&v["name"]), author: text(&v["author"]), description: text(&v["description"]) },
        snapshot,
    })
}

pub fn read_preset(data: &[u8]) -> Option<Preset> {
    preset_from(&serde_json::from_slice(data).ok()?)
}

/// The same preset under another name.
pub fn rename_preset(data: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut v: Value = serde_json::from_slice(data).ok()?;
    preset_from(&v)?;
    v["name"] = json!(name);
    serde_json::to_vec_pretty(&v).ok()
}

/// A preset with patterns replaces them all; any other goes into the one that plays.
pub fn apply_preset(p: &PluginParams, mut preset: Preset) {
    let was = if preset.bank.is_some() { Step::All(Box::new(bank::all(p))) } else { bank::here(p) };
    let mut doc = p.shared.doc();
    let kept = |s: &mut Snapshot| {
        for (id, v) in &mut s.values {
            if doc.keep.contains(id)
                && let Some(now) = p.get_plain(*id)
            {
                *v = now;
            }
        }
        if doc.keep.contains(&id::SCALE) {
            s.scale = p.shared.custom_scale();
        }
    };
    match &mut preset.bank {
        Some(b) => b.slots.iter_mut().filter_map(|s| s.what.as_mut()).for_each(kept),
        None => kept(&mut preset.snapshot),
    }
    doc.checkpoint(was);
    doc.preset = Some(preset.info);
    drop(doc);
    match &preset.bank {
        Some(b) => bank::put_all(p, b),
        None => apply(p, &preset.snapshot),
    }
}

// ---- the state -----------------------------------------------------------

pub fn save(p: &PluginParams) -> Vec<u8> {
    let s = &p.shared;
    let b = bank::all(p);
    let doc = s.doc();
    let mut m = Map::new();
    m.insert(KEY.into(), json!(VERSION));
    m.insert("state".into(), json!(true));
    m.extend(snapshot_json(&snapshot(p)));
    if let Some(params) = m.get_mut("params").and_then(Value::as_object_mut) {
        for i in infos().iter().filter(|i| is_session(i.id)) {
            params.insert(key(i), json!(p.get_plain(i.id)));
        }
    }
    bank_json(&b, &mut m);
    if s.notes.iter().any(|n| n.load(Relaxed) > 0) {
        let key = |n: &std::sync::atomic::AtomicU8| n.load(Relaxed).checked_sub(1);
        m.insert("pattern-notes".into(), json!(s.notes.iter().map(key).collect::<Vec<_>>()));
    }
    let name = |id: &u32| infos().iter().find(|i| i.id == *id).map(key);
    let cc: Map<String, Value> = (0..128)
        .filter_map(|n| Some((n.to_string(), json!(name(&s.cc[n].load(Relaxed))?))))
        .collect();
    m.insert("controllers".into(), Value::Object(cc));
    m.insert("randomize".into(), json!(doc.randomize.iter().filter_map(name).collect::<Vec<_>>()));
    m.insert("keep".into(), json!(doc.keep.iter().filter_map(name).collect::<Vec<_>>()));
    m.insert(
        "excluded".into(),
        Value::Object(doc.excluded.iter().filter_map(|(id, e)| Some((name(id)?, json!(e)))).collect()),
    );
    m.insert("look".into(), look_json(&doc.look));
    if let Some(i) = &doc.preset {
        m.insert("preset".into(), json!({ "name": i.name, "author": i.author, "description": i.description }));
    }
    serde_json::to_vec(&Value::Object(m)).unwrap_or_default()
}

/// A state, or a preset file handed over as one.
pub fn load(p: &PluginParams, data: &[u8]) -> bool {
    let Ok(v) = serde_json::from_slice::<Value>(data) else { return false };
    let Some(preset) = preset_from(&v) else { return false };
    if !v["state"].as_bool().unwrap_or(false) {
        apply_preset(p, preset);
        p.shared.loaded.fetch_add(1, Relaxed);
        return true;
    }
    let id_of = |k: &str| infos().iter().find(|i| key(i) == k).map(|i| i.id);
    let ids = |v: &Value| v.as_array().map(|a| a.iter().filter_map(|k| id_of(k.as_str()?)).collect());
    let old = Doc::default();
    let doc = Doc {
        randomize: ids(&v["randomize"]).unwrap_or(old.randomize),
        keep: ids(&v["keep"]).unwrap_or(old.keep),
        excluded: v["excluded"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(k, e)| {
                        let list = e.as_array()?.iter().filter_map(|n| usize::try_from(n.as_u64()?).ok()).collect();
                        Some((id_of(k)?, list))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        look: look_from(&v["look"]).unwrap_or(old.look),
        preset: v["preset"].is_object().then(|| PresetInfo {
            name: text(&v["preset"]["name"]),
            author: text(&v["preset"]["author"]),
            description: text(&v["preset"]["description"]),
        }),
        undo: Vec::new(),
        redo: Vec::new(),
    };
    *p.shared.doc() = doc;
    for (n, slot) in p.shared.cc.iter().enumerate() {
        slot.store(v["controllers"][n.to_string()].as_str().and_then(id_of).unwrap_or(0), Relaxed);
    }
    p.shared.learn.store(0, Relaxed);
    p.shared.learn_note.store(0, Relaxed);
    for (n, slot) in p.shared.notes.iter().enumerate() {
        let key = v["pattern-notes"][n].as_u64().and_then(|k| u8::try_from(k).ok()).filter(|k| *k < 128);
        slot.store(key.map_or(0, |k| k + 1), Relaxed);
    }
    let bank = preset.bank.unwrap_or_else(|| {
        let mut slots = vec![Slot::default(); PATTERNS];
        slots[0] = Slot { what: Some(preset.snapshot), turn: Turn { used: true, ..Turn::default() } };
        Bank { slots, current: 0, advance: false, start_over: false }
    });
    bank::put_all(p, &bank);
    p.shared.mark(bank.current);
    for i in infos().iter().filter(|i| is_session(i.id)) {
        let value = v["params"][key(i)].as_f64().and_then(|x| valid(i, x));
        // Which pattern was asked for can be another than the one that played.
        if let Some(x) = value.or((i.id != id::PATTERN).then_some(i.default_plain)) {
            p.set_plain(i.id, x);
        }
    }
    p.shared.loaded.fetch_add(1, Relaxed);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_round_trip() {
        let a = PluginParams::default();
        for (n, i) in infos().iter().enumerate() {
            a.set_normalized(i.id, (n as f64 * 0.37) % 1.0);
        }
        a.shared.set_enabled(!0b1010_0001);
        a.shared.set_custom_scale(0b1010_1101);
        a.shared.set_octave_pool(3, 0x41);
        a.shared.cc[74].store(id::FREE, Relaxed);
        {
            let mut d = a.shared.doc();
            d.keep.insert(id::LOOP);
            d.randomize.clear();
            d.excluded.insert(id::SCALE, [3, 5].into());
            d.look.inner = 0x12_3456;
            d.preset = Some(PresetInfo { name: "Ä \"x\"".into(), ..PresetInfo::default() });
        }
        bank::go(&a, 2);
        a.set_plain(id::COUNT, 11.0);
        a.shared.assign(2, Some(0));
        a.shared.assign(7, Some(127));
        a.shared.set_turn(2, Turn { used: true, bars: 7, then: Then::Random });
        let blob = save(&a);
        let b = PluginParams::default();
        assert!(load(&b, &blob));
        assert_eq!((b.shared.current(), bank::all(&a)), (2, bank::all(&b)));
        assert_eq!(snapshot(&a).values, snapshot(&b).values);
        for i in infos() {
            assert_eq!(a.get_plain(i.id).map(f64::to_bits), b.get_plain(i.id).map(f64::to_bits), "{}", i.name);
        }
        assert_eq!(b.shared.cc[74].load(Relaxed), id::FREE);
        // Everything else shows in the second state.
        assert_eq!(String::from_utf8(save(&b)).unwrap(), String::from_utf8(blob).unwrap());
    }

    fn rainy() -> Layout {
        let mut l = Layout::new(
            &[
                Tap { x: 0.123_4, drops: 5, beats: 4, plays: 3, of: 4, channel: 7, ..Tap::default() },
                Tap {
                    y: 0.2,
                    late: 0.5,
                    push: 0.3,
                    aim: -45.0,
                    chance: 0.75,
                    on: false,
                    locked: true,
                    ..Tap::default()
                },
            ],
            &[
                Line { x: 0.3, y: 0.7, length: 0.111_1, angle: -12.34, ..Line::default() },
                Line {
                    sound: Sound::Silent,
                    key: Some(0),
                    plays: 2,
                    of: 5,
                    channel: 16,
                    locked: true,
                    ..Line::default()
                },
                Line { sound: Sound::Open, ..Line::default() },
            ],
        );
        l.seed = 77;
        l
    }

    #[test]
    fn rain_round_trip() {
        let a = PluginParams::default();
        a.shared.set_mode(Mode::Rain);
        a.shared.set_style(1);
        a.shared.set_layout(&rainy());
        bank::go(&a, 1);
        // Nothing at all is something too, and not what a new one starts with.
        a.shared.set_layout(&Layout::default());
        let b = PluginParams::default();
        assert!(load(&b, &save(&a)));
        assert_eq!(snapshot(&a), snapshot(&b));
        assert_eq!(save(&a), save(&b));
        let layout = |n: usize| *bank::get(&b, n).what.unwrap().layout;
        assert_eq!((layout(0), layout(1)), (rainy(), Layout::default()));
        // What it starts with is written down where it plays.
        a.shared.set_layout(&first_rain());
        assert!(String::from_utf8(save(&a)).unwrap().contains("\"taps\":[{"));
    }

    #[test]
    fn snow_round_trip() {
        let a = PluginParams::default();
        a.shared.set_mode(Mode::Snow);
        a.shared.set_snow_seed(u32::MAX);
        let blob = save(&a);
        // Nothing of the rain in it.
        assert!(!String::from_utf8(blob.clone()).unwrap().contains("taps"));
        let b = PluginParams::default();
        assert!(load(&b, &blob));
        assert_eq!((b.shared.mode(), b.shared.snow_seed()), (Mode::Snow, u32::MAX));
        assert_eq!(save(&b), blob);
    }

    #[test]
    fn bowls_round_trip() {
        let a = PluginParams::default();
        a.shared.set_mode(Mode::Bowls);
        a.shared.set_water_seed(77);
        a.set_plain(id::POOLS, 3.0);
        let blob = save(&a);
        assert!(!String::from_utf8(blob.clone()).unwrap().contains("taps"));
        let b = PluginParams::default();
        assert!(load(&b, &blob));
        assert_eq!((b.shared.mode(), b.shared.water_seed(), b.settings().bowls.pools), (Mode::Bowls, 77, 3));
        assert_eq!(save(&b), blob);
        // Another pattern has water of its own.
        bank::go(&b, 1);
        b.shared.set_water_seed(5);
        bank::go(&b, 0);
        assert_eq!(b.shared.water_seed(), 77);
        bank::go(&b, 1);
        assert_eq!(b.shared.water_seed(), 5);
    }

    #[test]
    fn wheels_round_trip() {
        let a = PluginParams::default();
        assert!(!String::from_utf8(save(&a)).unwrap().contains("hoops"));
        a.shared.set_mode(Mode::Wheels);
        a.set_plain(id::PEN_ANGLE, 90.0);
        a.set_plain(id::PEN_INK + 10, 2.0);
        a.set_plain(id::PEN_ON + 10, 1.0);
        let hoop = Hoop { p: [0.1, -0.25], size: [0.5, 0.3], tilt: 40.0, span: 7, plays: Edge::Out, channel: 7 };
        let hoops = Hoops::new(&[hoop, Hoop::default()]);
        a.shared.set_hoops(&hoops);
        let blob = save(&a);
        let b = PluginParams::default();
        assert!(load(&b, &blob));
        assert_eq!((b.shared.mode(), b.shared.hoops()), (Mode::Wheels, hoops));
        let pens = b.settings().wheels.pens;
        assert_eq!((pens[0].turn, pens[1].on, pens[1].ink), (0.25, true, harpulse_engine::wheels::Ink::Every));
        assert_eq!(save(&b), blob);
        // None is not the same as what a new one starts with.
        b.shared.set_hoops(&Hoops::default());
        assert!(load(&a, &save(&b)) && a.shared.hoops() == Hoops::default());
        // Another pattern has hoops of its own.
        bank::go(&b, 1);
        b.shared.set_hoops(&hoops);
        bank::go(&b, 0);
        assert_eq!(b.shared.hoops(), Hoops::default());
        assert!(bank::change(&b, 1, |s| assert_eq!(s.hoops, hoops)));
        assert_eq!(b.shared.hoops(), hoops);
        let only = |t: &str| snapshot_from(&serde_json::from_str(t).unwrap()).hoops;
        assert_eq!(only("{}"), first_hoops());
        assert_eq!(only(r#"{"hoops":[]}"#), Hoops::default());
        let odd = only(r#"{"hoops":[{"size":0.3},{"x":9,"size":[-1,"a"],"tilt":-10,"span":300,"plays":"no"},7]}"#);
        assert_eq!((odd.count, odd.list[0].size, odd.list[1].p, odd.list[1].size), (3, [0.3; 2], [1.0, 0.0], [0.05, 0.2]));
        assert_eq!((odd.list[1].tilt, odd.list[1].span, odd.list[2]), (170.0, 14, Hoop::default()));
    }

    #[test]
    fn shapes_round_trip() {
        let a = PluginParams::default();
        assert!(!String::from_utf8(save(&a)).unwrap().contains("zones"));
        a.shared.set_mode(Mode::Shapes);
        a.shared.set_shape_seed(77);
        let zone = Zone { p: [0.1, 0.25], size: [0.5, 0.3], plays: Edge::Both, octave: -2, channel: 7 };
        let mut sketch = Sketch::new(&[zone, Zone::default()], &[[0, 47], [8, 16]]);
        sketch.sizes[9] = Some(0.3);
        a.shared.set_sketch(&sketch);
        let blob = save(&a);
        let b = PluginParams::default();
        assert!(load(&b, &blob));
        assert_eq!((b.shared.mode(), b.shared.shape_seed(), b.shared.sketch()), (Mode::Shapes, 77, sketch));
        assert_eq!(save(&b), blob);
        // None is not the same as what a new one starts with.
        b.shared.set_sketch(&Sketch::default());
        assert!(load(&a, &save(&b)) && a.shared.sketch() == Sketch::default());
        // Another pattern has a drawing of its own.
        bank::go(&b, 1);
        b.shared.set_sketch(&sketch);
        b.shared.set_shape_seed(5);
        bank::go(&b, 0);
        assert_eq!((b.shared.sketch(), b.shared.shape_seed()), (Sketch::default(), 77));
        bank::go(&b, 1);
        assert_eq!((b.shared.sketch(), b.shared.shape_seed()), (sketch, 5));
        let only = |t: &str| *snapshot_from(&serde_json::from_str(t).unwrap()).sketch;
        assert_eq!(only("{}"), first_sketch());
        assert_eq!((only(r#"{"links":[]}"#).link_count, only(r#"{"links":[]}"#).zones()), (0, first_sketch().zones()));
        assert_eq!((only(r#"{"zones":[]}"#).zone_count, only(r#"{"zones":[]}"#).links()), (0, first_sketch().links()));
        for i in 0..48 {
            assert_eq!(shape_number(&shape_name(i)), Some(i));
        }
        for t in ["", "t", "t0", "t9", "q1", "\u{e4}1", "tt"] {
            assert_eq!(shape_number(t), None, "{t}");
        }
    }

    #[test]
    fn life_round_trip() {
        let a = PluginParams::default();
        assert!(!String::from_utf8(save(&a)).unwrap().contains("board"));
        a.shared.set_mode(Mode::Life);
        let mut board = Board::default();
        for b in [
            Board::default(),
            Board::read(["..#", "", "#"].into_iter()),
            Board(std::array::from_fn(|i| 0x9E37_79B9u32.rotate_left(i as u32))),
        ] {
            board = b;
            a.shared.set_board(&b);
            let blob = save(&a);
            assert!(!String::from_utf8(blob.clone()).unwrap().contains("taps"));
            let c = PluginParams::default();
            assert!(load(&c, &blob));
            assert_eq!((c.shared.mode(), c.shared.board()), (Mode::Life, b));
            assert_eq!(save(&c), blob);
        }
        // In another mode it is kept, and an undo brings it back.
        a.shared.set_mode(Mode::Rings);
        assert!(String::from_utf8(save(&a)).unwrap().contains("board"));
        let before = snapshot(&a);
        a.shared.set_board(&first_board());
        apply(&a, &before);
        assert_eq!(a.shared.board(), board);
    }

    #[test]
    fn odd_boards_are_put_right() {
        let p = PluginParams::default();
        let long = "#".repeat(99);
        let lines = format!("[{}]", vec![format!("{long:?}"); 50].join(",") + ",3,null,\"#\u{e4} .#\"");
        let v = format!("{{{KEY:?}:1,\"params\":{{\"rows\":900}},\"mode\":\"life\",\"board\":{lines}}}");
        assert!(load(&p, v.as_bytes()));
        let b = p.shared.board();
        assert_eq!((b.0[0], b.0[1], b.0[2], b.0[3], b.0[31]), (0b10011, 0, 0, u32::MAX, u32::MAX));
        assert_eq!(p.settings().life.rows, 32);
    }

    #[test]
    fn a_preset_brings_its_mode() {
        let p = PluginParams::default();
        let harp = write_preset(&p, &PresetInfo::default());
        assert!(!String::from_utf8(harp.clone()).unwrap().contains("taps"));
        p.shared.set_mode(Mode::Rain);
        p.shared.set_layout(&rainy());
        let rain = write_preset(&p, &PresetInfo::default());
        assert!(load(&p, &harp) && p.shared.mode() == Mode::Rings);
        assert!(load(&p, &rain) && p.shared.mode() == Mode::Rain);
        assert_eq!(*p.shared.layout(), rainy());
        assert!(crate::shared::step_back(&p, false));
        assert_eq!(p.shared.mode(), Mode::Rings);
    }

    #[test]
    fn odd_rain_is_put_right() {
        let p = PluginParams::default();
        let v = r#"{"KEY":1,"params":{},"mode":"RAIN","style":"zinc","seed":-1,
            "taps":[{"x":7,"drops":[900,0],"plays":["a"],"channel":-2},3],
            "lines":[{"length":1e300,"angle":1e300,"key":500,"channel":99,"sound":"loud"}]}"#
            .replace("KEY", KEY);
        assert!(load(&p, v.as_bytes()));
        let l = *p.shared.layout();
        assert_eq!((l.tap_count, l.line_count, l.seed, p.shared.style()), (2, 1, 0, 0));
        assert_eq!((l.taps[0].x, l.taps[0].drops, l.taps[0].beats, l.taps[0].channel), (1.0, 16, 1, 0));
        let s = l.lines[0];
        assert!((-90.0..90.0).contains(&s.angle) && s.key == Some(127) && s.channel == 16 && s.sound == Sound::On);
    }

    #[test]
    fn rubbish_is_refused_and_changes_nothing() {
        let p = PluginParams::default();
        p.set_plain(id::COUNT, 33.0);
        for bad in ["", "{", "[]", "null", "{\"params\":{}}", "{\"KEY\":2,\"params\":{}}", "{\"KEY\":1}"] {
            assert!(!load(&p, bad.replace("KEY", KEY).as_bytes()), "{bad}");
        }
        assert_eq!(p.get_plain(id::COUNT), Some(33.0));
    }

    #[test]
    fn odd_values_are_put_right() {
        let p = PluginParams::default();
        let name = |id| key(crate::params::info(id).unwrap());
        let v = r#"{"KEY":1,"params":{"COUNT":1e9,"FREE":"x","ROOT":2.4,"nonsense":1},
                    "off":[0,1,999,-3],"scale-keys":[0,44],"octave-pools":[900,1],"patterns":[1,{"params":{}}]}"#
            .replace("KEY", KEY)
            .replace("COUNT", &name(id::COUNT))
            .replace("FREE", &name(id::FREE))
            .replace("ROOT", &name(id::ROOT));
        assert!(load(&p, v.as_bytes()));
        assert_eq!((p.get_plain(id::COUNT), p.get_plain(id::ROOT), p.get_plain(id::FREE)), (Some(96.0), Some(2.0), PluginParams::default().get_plain(id::FREE)));
        assert_eq!(p.shared.enabled(), !1);
        assert_eq!((p.shared.custom_scale(), p.shared.octave_pool(0), p.shared.octave_pool(1)), (1, DEFAULT_POOL, 1));
        // Nothing in the first, so what plays is there.
        assert!(p.shared.current() == 0 && p.shared.turn(1).used && !p.shared.turn(2).used);
    }

    #[test]
    fn patterns_of_old_are_all_still_there() {
        let old = |now: u32, said: &str| {
            let p = PluginParams::default();
            let count = key(crate::params::info(id::COUNT).unwrap());
            let one = |n: u32| format!("{{\"params\":{{{count:?}:{n}}}}}");
            let v = format!("{{{KEY:?}:1,\"state\":true,\"params\":{{{count:?}:{now}}},\"patterns\":[{},{},null]{said}}}", one(5), one(6));
            assert!(load(&p, v.as_bytes()));
            let counts: Vec<_> = (0..4)
                .map(|n| bank::get(&p, n).what.map_or(0.0, |s| s.values.iter().find(|v| v.0 == id::COUNT).unwrap().1))
                .collect();
            (p.shared.current(), counts)
        };
        assert_eq!(old(6, ",\"pattern\":1"), (1, vec![5.0, 6.0, 0.0, 0.0]));
        // Changed since it was stored: that is one more.
        assert_eq!(old(7, ",\"pattern\":1"), (2, vec![5.0, 6.0, 7.0, 0.0]));
        assert_eq!(old(7, ""), (2, vec![5.0, 6.0, 7.0, 0.0]));
    }

    #[test]
    fn a_change_belongs_to_the_pattern_that_plays() {
        let p = PluginParams::default();
        let count = |n: f64| p.set_plain(id::COUNT, n);
        let is = || p.get_plain(id::COUNT).unwrap();
        count(20.0);
        bank::go(&p, 3);
        assert_eq!(is(), 20.0);
        count(30.0);
        p.shared.set_mode(Mode::Life);
        // Whoever changes it, the one left is kept as it was.
        let mut told = 0.0;
        assert!(bank::change(&p, 0, |s| told = s.values.iter().find(|v| v.0 == id::COUNT).unwrap().1));
        assert_eq!((is(), told, p.shared.mode(), p.get_plain(id::PATTERN)), (20.0, 20.0, Mode::Rings, Some(1.0)));
        bank::go(&p, 3);
        assert_eq!((is(), p.shared.mode()), (30.0, Mode::Life));
        // Nobody waits.
        let held = p.shared.bank.lock().unwrap();
        assert!(!bank::change(&p, 0, |_| {}));
        drop(held);
        // An undo is for the pattern something was done to, wherever one is now.
        p.shared.doc().checkpoint(bank::here(&p));
        count(31.0);
        bank::go(&p, 0);
        assert!(crate::shared::step_back(&p, false));
        assert_eq!(is(), 20.0);
        bank::go(&p, 3);
        assert_eq!(is(), 30.0);
        // The last one there is cannot be emptied.
        bank::put(&p, 3, &Slot::default());
        assert_eq!((p.shared.current(), p.shared.turn(3).used), (0, false));
        bank::put(&p, 0, &Slot::default());
        assert!(p.shared.turn(0).used);
    }

    #[test]
    fn a_preset_goes_into_the_pattern_that_plays() {
        let a = PluginParams::default();
        a.set_plain(id::COUNT, 40.0);
        let one = write_preset(&a, &PresetInfo::default());
        assert!(!String::from_utf8(one.clone()).unwrap().contains("pattern"));
        bank::go(&a, 1);
        a.set_plain(id::COUNT, 41.0);
        a.set_plain(id::ADVANCE, 1.0);
        let two = write_preset(&a, &PresetInfo::default());

        let p = PluginParams::default();
        bank::go(&p, 5);
        assert!(load(&p, &one));
        assert_eq!((p.shared.current(), p.get_plain(id::COUNT)), (5, Some(40.0)));
        assert_ne!(bank::get(&p, 0), bank::get(&p, 5));
        let before = bank::all(&p);
        // One that has patterns brings them all, and an undo takes them all back.
        assert!(load(&p, &two));
        assert_eq!(bank::all(&p), bank::all(&a));
        assert!(crate::shared::step_back(&p, false));
        assert_eq!(bank::all(&p), before);
        assert!(crate::shared::step_back(&p, true));
        assert_eq!(bank::all(&p), bank::all(&a));
    }

    #[test]
    fn a_preset_keeps_what_it_is_told_to() {
        let p = PluginParams::default();
        p.set_plain(id::COUNT, 40.0);
        p.set_plain(id::LOOP, 3.0);
        p.set_plain(id::PLAY, 1.0);
        let blob = write_preset(&p, &PresetInfo { name: "A".into(), ..PresetInfo::default() });
        let q = PluginParams::default();
        q.set_plain(id::LOOP, 9.0);
        q.shared.doc().keep.insert(id::LOOP);
        assert!(load(&q, &blob));
        assert_eq!((q.get_plain(id::COUNT), q.get_plain(id::LOOP), q.get_plain(id::PLAY)), (Some(40.0), Some(9.0), Some(0.0)));
        assert_eq!(q.shared.doc().preset.as_ref().unwrap().name, "A");
        // And can be undone.
        assert!(crate::shared::step_back(&q, false));
        assert_eq!(q.get_plain(id::COUNT), PluginParams::default().get_plain(id::COUNT));
    }

    #[test]
    fn looks() {
        let l = Look { back: 1, main: 0xFF_FFFF, inner: 0xAB_CDEF, outer: 0 };
        assert_eq!(read_look(&write_look(&l)), Some(l));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("+12345"), None);
        assert_eq!(read_look(b"{\"look\":{}}"), None);
    }

    #[test]
    fn init_leaves_nothing_and_undo_brings_all_of_it_back() {
        let new = save(&PluginParams::default());
        let p = PluginParams::default();
        for i in infos().iter().filter(|i| !matches!(i.id, id::REVISION | id::BYPASS | id::PATTERN)) {
            p.set_plain(i.id, i.range.denormalize(0.7));
        }
        p.shared.set_mode(Mode::Snow);
        p.shared.set_enabled(5);
        p.shared.assign(2, Some(40));
        bank::go(&p, 3);
        p.shared.set_mode(Mode::Life);
        let was = save(&p);
        let step = bank::project(&p);
        bank::init(&p);
        assert_eq!(String::from_utf8(save(&p)), String::from_utf8(new));
        step.go_back(&p);
        assert_eq!(String::from_utf8(save(&p)), String::from_utf8(was));
    }
}
