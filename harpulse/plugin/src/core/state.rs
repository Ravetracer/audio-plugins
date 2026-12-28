//! Presets and the plugin's state, both JSON.
//!
//! A **preset** is an object with `"<key>": 1` (`product::KEY`), its name, author and
//! description, and a snapshot: `params` by name, the notes that are switched
//! off, the scale keyboard and the octaves the bars choose from. It may carry
//! `patterns`, each a snapshot of its own. The **state** is the same object
//! with `"state": true` and what only a project needs: the session
//! parameters, MIDI controllers, dice settings and the look. Whatever is
//! missing keeps its default, whatever is unknown is ignored.

use std::sync::atomic::Ordering::Relaxed;

use aura::prelude::*;
use harpulse_engine::BARS;
use serde_json::{Map, Value, json};

use crate::product::{KEY, LOOK_MARK};
use crate::params::{PluginParams, id, infos, is_session, key};
use crate::shared::{DEFAULT_POOL, Doc, Look, PATTERNS, PresetInfo, Snapshot};

const VERSION: u64 = 1;

// ---- snapshots -----------------------------------------------------------

pub fn snapshot(p: &PluginParams) -> Snapshot {
    Snapshot {
        values: infos().iter().filter(|i| !is_session(i.id)).filter_map(|i| Some((i.id, p.get_plain(i.id)?))).collect(),
        enabled: p.shared.enabled(),
        scale: p.shared.custom_scale(),
        pools: std::array::from_fn(|b| p.shared.octave_pool(b)),
    }
}

pub fn default_snapshot() -> Snapshot {
    Snapshot {
        values: infos().iter().filter(|i| !is_session(i.id)).map(|i| (i.id, i.default_plain)).collect(),
        enabled: u128::MAX,
        scale: 0xFFF,
        pools: [DEFAULT_POOL; BARS],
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
    m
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
