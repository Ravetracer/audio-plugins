//! Shared by the `ports_*` tests: the port tables against Zyn's own
//! `--dump-json-schema` (the fixture is that dump, made valid JSON: Zyn
//! writes C literals such as `10.0f`).
//!
//! For each table, every parameter Zyn lists below a path where that object
//! lives must be in the table with the same metadata, and nothing more.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::Read;

use ferrozyn_engine::ports::{HasPorts, schema_json};
use serde_json::Value;

pub fn zyn_schema() -> Vec<Value> {
    let f = std::fs::File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/ports/zyn-schema.json.gz"))
        .unwrap();
    let mut s = String::new();
    flate2::read::GzDecoder::new(f).read_to_string(&mut s).unwrap();
    let v: Value = serde_json::from_str(&s).unwrap();
    v["parameter"].as_array().unwrap().clone()
}

/// One entry, normalised: numbers as numbers, the path left out.
pub fn norm(e: &Value) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for (k, v) in e.as_object().unwrap() {
        if k == "path" {
            continue;
        }
        let s = match (k.as_str(), v) {
            ("range", Value::Array(a)) => {
                a.iter().map(|x| format!("{:.6e}", x.as_f64().unwrap())).collect::<Vec<_>>().join(",")
            }
            (_, Value::String(s)) => s.clone(),
            (_, v) => v.to_string(),
        };
        m.insert(k.clone(), s);
    }
    m
}

/// Zyn's entries directly at `prefix` (no deeper object), keyed by the rest.
pub fn zyn_at(all: &[Value], prefix: &str, deep: bool) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for e in all {
        let p = e["path"].as_str().unwrap();
        if let Some(rest) = p.strip_prefix(prefix).and_then(|r| r.strip_prefix('/'))
            && (deep || !rest.contains('/'))
        {
            out.insert(rest.to_string(), norm(e));
        }
    }
    out
}

pub fn ours<T: HasPorts>() -> BTreeMap<String, BTreeMap<String, String>> {
    let v: Value = serde_json::from_str(&schema_json::<T>()).expect("our schema is valid JSON");
    v["parameter"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["path"].as_str().unwrap().trim_start_matches('/').to_string(), norm(e)))
        .collect()
}

/// Compares Zyn's entries below `prefix` whose relative path passes `keep`
/// with `T`'s.
pub fn check_where<T: HasPorts>(what: &str, prefix: &str, keep: fn(&str) -> bool) -> usize {
    let all = zyn_schema();
    let mut want = zyn_at(&all, prefix, true);
    want.retain(|k, _| keep(k));
    let mut got = ours::<T>();
    got.retain(|k, _| keep(k));
    assert!(!want.is_empty(), "{what}: nothing in Zyn's schema at {prefix}");
    let mut problems = Vec::new();
    for (k, w) in &want {
        match got.get(k) {
            None => problems.push(format!("missing {k}")),
            Some(g) if g != w => problems.push(format!("{k}:\n   zyn  {w:?}\n   ours {g:?}")),
            _ => {}
        }
    }
    for k in got.keys() {
        if !want.contains_key(k) {
            problems.push(format!("not in Zyn: {k}"));
        }
    }
    assert!(problems.is_empty(), "{what}: {} problem(s)\n{}", problems.len(), problems.join("\n"));
    want.len()
}

/// Compares Zyn's entries at `prefix` with `T`'s table. With `deep`, the
/// whole subtree; without, only the parameters directly at `prefix`.
pub fn check<T: HasPorts>(what: &str, prefix: &str, deep: bool) -> usize {
    let all = zyn_schema();
    let want = zyn_at(&all, prefix, deep);
    let mut got = ours::<T>();
    if !deep {
        got.retain(|k, _| !k.contains('/'));
    }
    assert!(!want.is_empty(), "{what}: nothing in Zyn's schema at {prefix}");
    let mut problems = Vec::new();
    for (k, w) in &want {
        match got.get(k) {
            None => problems.push(format!("missing {k}")),
            Some(g) if g != w => problems.push(format!("{k}:\n   zyn  {w:?}\n   ours {g:?}")),
            _ => {}
        }
    }
    for k in got.keys() {
        if !want.contains_key(k) {
            problems.push(format!("not in Zyn: {k}"));
        }
    }
    assert!(problems.is_empty(), "{what}: {} problem(s)\n{}", problems.len(), problems.join("\n"));
    want.len()
}

