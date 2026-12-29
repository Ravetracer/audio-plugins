//! Presets and the plugin's state, both JSON.
//!
//! A **preset** is an object with `"<key>": 1` (`product::KEY`), its name, author and
//! description, and a snapshot: `params` by name, the notes that are switched
//! off, the scale keyboard and the octaves the bars choose from.
//! The mode, if it is not the first, how it is drawn, and its `taps` and `lines`
//! are part of a snapshot. A preset may carry `patterns`, each a snapshot of its own. The **state** is the same object
//! with `"state": true` and what only a project needs: the session
//! parameters, MIDI controllers, dice settings and the look. Whatever is
//! missing keeps its default, whatever is unknown is ignored.

use std::sync::atomic::Ordering::Relaxed;

use aura::prelude::*;
use harpulse_engine::BARS;
use harpulse_engine::life::{Board, MAX_ROWS};
use harpulse_engine::rain::{Layout, Line, Sound, Tap};
use harpulse_engine::seq::Mode;
use serde_json::{Map, Value, json};

use crate::params::{PluginParams, id, infos, is_session, key};
use crate::product::{KEY, LOOK_MARK, MODES, STYLES, first_board, first_rain};
use crate::shared::{DEFAULT_POOL, Doc, Look, PATTERNS, PresetInfo, Snapshot};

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
        board: first_board(),
    }
}

pub fn apply(p: &PluginParams, s: &Snapshot) {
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
    if p.shared.board() != s.board {
        p.shared.set_board(&s.board);
    }
    let same = *p.shared.layout() == *s.layout;
    if !same {
        p.shared.set_layout(&s.layout);
        p.shared.select(0);
    }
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

fn patterns_json(doc: &Doc) -> Option<Value> {
    doc.patterns.iter().any(Option::is_some).then(|| {
        doc.patterns.iter().map(|p| p.as_ref().map_or(Value::Null, |s| Value::Object(snapshot_json(s)))).collect()
    })
}

fn patterns_from(v: &Value) -> [Option<Snapshot>; PATTERNS] {
    std::array::from_fn(|i| Some(&v["patterns"][i]).filter(|p| p.is_object()).map(snapshot_from))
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
    pub patterns: Option<[Option<Snapshot>; PATTERNS]>,
}

pub fn write_preset(p: &PluginParams, info: &PresetInfo) -> Vec<u8> {
    let mut m = Map::new();
    m.insert(KEY.into(), json!(VERSION));
    m.insert("name".into(), json!(info.name));
    m.insert("author".into(), json!(info.author));
    m.insert("description".into(), json!(info.description));
    m.extend(snapshot_json(&snapshot(p)));
    if let Some(v) = patterns_json(&p.shared.doc()) {
        m.insert("patterns".into(), v);
    }
    serde_json::to_vec_pretty(&Value::Object(m)).unwrap_or_default()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().into()
}

fn preset_from(v: &Value) -> Option<Preset> {
    v[KEY].as_u64().filter(|n| *n <= VERSION)?;
    v["params"].as_object()?;
    Some(Preset {
        info: PresetInfo { name: text(&v["name"]), author: text(&v["author"]), description: text(&v["description"]) },
        snapshot: snapshot_from(v),
        patterns: v["patterns"].is_array().then(|| patterns_from(v)),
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

pub fn apply_preset(p: &PluginParams, mut preset: Preset) {
    let mut doc = p.shared.doc();
    doc.checkpoint(snapshot(p));
    for (id, v) in &mut preset.snapshot.values {
        if doc.keep.contains(id)
            && let Some(now) = p.get_plain(*id)
        {
            *v = now;
        }
    }
    if doc.keep.contains(&id::SCALE) {
        preset.snapshot.scale = p.shared.custom_scale();
    }
    // A preset without patterns has none: the old ones belong to the old one.
    doc.patterns = preset.patterns.unwrap_or_default();
    doc.pattern = None;
    doc.preset = Some(preset.info);
    drop(doc);
    apply(p, &preset.snapshot);
}

// ---- the state -----------------------------------------------------------

pub fn save(p: &PluginParams) -> Vec<u8> {
    let s = &p.shared;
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
    if let Some(v) = patterns_json(&doc) {
        m.insert("patterns".into(), v);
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
    if let Some(n) = doc.pattern {
        m.insert("pattern".into(), json!(n));
    }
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
        patterns: preset.patterns.unwrap_or_default(),
        pattern: v["pattern"].as_u64().and_then(|n| usize::try_from(n).ok()).filter(|n| *n < PATTERNS),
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
    for i in infos().iter().filter(|i| is_session(i.id)) {
        let value = v["params"][key(i)].as_f64().and_then(|x| valid(i, x)).unwrap_or(i.default_plain);
        p.set_plain(i.id, value);
    }
    apply(p, &preset.snapshot);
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
            d.patterns[2] = Some(snapshot(&a));
            d.pattern = Some(2);
            d.keep.insert(id::LOOP);
            d.randomize.clear();
            d.excluded.insert(id::SCALE, [3, 5].into());
            d.look.inner = 0x12_3456;
            d.preset = Some(PresetInfo { name: "Ä \"x\"".into(), ..PresetInfo::default() });
        }
        let blob = save(&a);
        let b = PluginParams::default();
        assert!(load(&b, &blob));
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
        a.shared.doc().patterns[0] = Some(snapshot(&a));
        // Nothing at all is something too, and not what a new one starts with.
        a.shared.set_layout(&Layout::default());
        a.shared.doc().patterns[1] = Some(snapshot(&a));
        let b = PluginParams::default();
        assert!(load(&b, &save(&a)));
        assert_eq!(snapshot(&a), snapshot(&b));
        assert_eq!(save(&a), save(&b));
        let patterns = b.shared.doc().patterns.clone();
        let layout = |n: usize| *patterns[n].as_ref().unwrap().layout;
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
        let step = p.shared.doc().undo(snapshot(&p)).unwrap();
        apply(&p, &step);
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
        assert!(p.shared.doc().patterns[0].is_none() && p.shared.doc().patterns[1].is_some());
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
        let step = q.shared.doc().undo(snapshot(&q)).unwrap();
        apply(&q, &step);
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
}
