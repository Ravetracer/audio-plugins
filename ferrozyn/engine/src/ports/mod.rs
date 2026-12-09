//! The parameter address space: Zyn's rtosc port tree without OSC.
//!
//! Every parameter object in Zyn has a static `rtosc::Ports` table: a name
//! per parameter, its metadata (range, scale, default, options, doc) and a
//! callback that reads or writes it, with whatever the write has to do on
//! the side (stamp the object for running notes, recompute a gain, call an
//! effect's `changepar`). Child objects are entries too (`part#16/`,
//! `GlobalPar/`), so a path such as `/part0/kit0/adpars/GlobalPar/PVolume`
//! names one parameter of one instance.
//!
//! Here each struct implements [`HasPorts`] with a static list of
//! [`Entry`]s mirroring its C++ table. The paths and the metadata are
//! Zyn's, so MIDI-learn bindings in `.xmz` files and an editor modelled on
//! Zyn-Fusion address the same things. Only the ports Zyn marks as
//! parameters are here (what `--dump-json-schema` lists); [`schema_json`]
//! writes that schema back out, and a test compares it with Zyn's.

use crate::globals::SynthT;
use crate::time::AbsTime;

/// A parameter value as a port takes and gives it.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `i` (and enumerated `i:c:S` options)
    I(i32),
    /// `f`
    F(f32),
    /// `T`/`F` toggles
    T(bool),
    /// `s` strings
    S(String),
}

impl Value {
    pub fn as_i(&self) -> i32 {
        match self {
            Value::I(i) => *i,
            Value::F(f) => *f as i32,
            Value::T(b) => *b as i32,
            Value::S(s) => s.parse().unwrap_or(0),
        }
    }
    pub fn as_f(&self) -> f32 {
        match self {
            Value::I(i) => *i as f32,
            Value::F(f) => *f,
            Value::T(b) => *b as i32 as f32,
            Value::S(s) => s.parse().unwrap_or(0.0),
        }
    }
    pub fn as_t(&self) -> bool {
        match self {
            Value::I(i) => *i != 0,
            Value::F(f) => *f != 0.0,
            Value::T(b) => *b,
            Value::S(s) => s == "T" || s == "true",
        }
    }
}

/// The schema's type letter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    I,
    F,
    T,
    S,
}

impl Kind {
    pub fn letter(self) -> char {
        match self {
            Kind::I => 'i',
            Kind::F => 'f',
            Kind::T => 't',
            Kind::S => 's',
        }
    }
}

/// A port's metadata, as Zyn's port macros write it.
#[derive(Clone, Copy, Debug)]
pub struct Meta {
    pub name: &'static str,
    pub kind: Kind,
    pub short: Option<&'static str>,
    pub doc: &'static str,
    pub unit: Option<&'static str>,
    /// `linear` or `logarithmic`
    pub scale: Option<&'static str>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub logmin: Option<f64>,
    pub default: Option<&'static str>,
    /// `rOptions(...)`: (value, name)
    pub options: &'static [(i32, &'static str)],
    /// `rProp(internal)` or not a parameter at all (`Envmode:`,
    /// `addPoint:i`): left out of the schema, as Zyn leaves it out.
    pub internal: bool,
}

impl Meta {
    pub const fn new(name: &'static str, kind: Kind) -> Self {
        Meta {
            name,
            kind,
            short: None,
            doc: "",
            unit: None,
            scale: None,
            min: None,
            max: None,
            logmin: None,
            default: None,
            options: &[],
            internal: false,
        }
    }

    /// An option's value by name (`enum_key`), for string writes.
    pub fn option_value(&self, name: &str) -> Option<i32> {
        self.options.iter().find(|o| o.1 == name).map(|o| o.0)
    }
}

/// What a write may need besides the object: the master's clock, for the
/// `last_update_timestamp` stamps running notes look at (`rChangeCb`), and
/// the engine settings, for writes that rebuild something sized by them.
/// Both are `None` when a table is used without a running master.
#[derive(Clone, Copy, Default)]
pub struct Ctx<'a> {
    pub time: Option<&'a AbsTime>,
    pub synth: Option<&'a SynthT>,
}

impl Ctx<'_> {
    pub fn now(&self) -> Option<i64> {
        self.time.map(|t| t.time())
    }
}

/// A field type a port writes, with C's conversions: an `int` argument
/// assigned to the field (`rTYPE(name) var = arg.i`), and `rLIMIT`'s
/// bounds read with `atoi`/`atof` and cast to the field's type.
pub trait PortNum: Copy + PartialOrd {
    fn from_arg_i(v: i32) -> Self;
    fn from_arg_f(v: f32) -> Self;
    fn from_bound(v: f64) -> Self;
    fn to_value(self) -> Value;
}

macro_rules! port_num_int {
    ($($t:ty),*) => {$(
        impl PortNum for $t {
            fn from_arg_i(v: i32) -> Self { v as $t }
            fn from_arg_f(v: f32) -> Self { v as $t }
            // atoi: the integer part
            fn from_bound(v: f64) -> Self { (v as i64) as $t }
            fn to_value(self) -> Value { Value::I(self as i32) }
        }
    )*};
}
port_num_int!(u8, i8, u16, i16, u32, i32);

impl PortNum for f32 {
    fn from_arg_i(v: i32) -> Self {
        v as f32
    }
    fn from_arg_f(v: f32) -> Self {
        v
    }
    fn from_bound(v: f64) -> Self {
        v as f32
    }
    fn to_value(self) -> Value {
        Value::F(self)
    }
}

/// `rLIMIT(var, ...)`
pub fn rlimit<N: PortNum>(m: &Meta, mut var: N) -> N {
    if let Some(lo) = m.min {
        let lo = N::from_bound(lo);
        if var < lo {
            var = lo;
        }
    }
    if let Some(hi) = m.max {
        let hi = N::from_bound(hi);
        if var > hi {
            var = hi;
        }
    }
    var
}

/// The argument as the port receives it, converted to the field's type.
pub fn arg_as<N: PortNum>(v: &Value) -> N {
    match v {
        Value::F(f) => N::from_arg_f(*f),
        v => N::from_arg_i(v.as_i()),
    }
}

pub type Getter<T> = fn(&T) -> Value;
pub type Setter<T> = fn(&mut T, Value, &Ctx);

/// A child table's `walk` ([`HasPorts::walk`]).
pub type WalkFn = fn(&str, &mut dyn FnMut(&str, &Meta));

/// One line of a port table.
pub enum Entry<T: 'static> {
    Param {
        meta: Meta,
        get: Getter<T>,
        set: Setter<T>,
    },
    /// An array parameter `name#count` (`rArrayF`, `rParams`): addressed as
    /// `name0` .. `name{count-1}`. `meta.name` is the bare name.
    ///
    /// A name of the form `child#count/member` is a member of an indexed
    /// child declared in the parent's table (`VoicePar#8/Enabled`,
    /// `rArrayTCbMember`): addressed as `child0/member` ..; the index is
    /// the child's, the callbacks get the parent.
    Array {
        meta: Meta,
        count: usize,
        get: fn(&T, usize) -> Value,
        set: fn(&mut T, usize, Value, &Ctx),
    },
    /// A two-level array `outer#n1/name#n2` whose outer level is not an
    /// object of its own (the master's `Psysefxvol#4/part#16`), addressed
    /// as `outer2/name5`. `meta.name` is the inner bare name.
    Array2 {
        outer: &'static str,
        outer_count: usize,
        meta: Meta,
        count: usize,
        get: fn(&T, usize, usize) -> Value,
        set: fn(&mut T, usize, usize, Value, &Ctx),
    },
    /// A child object: `name/` or, with `count`, `name#count/`.
    Child {
        name: &'static str,
        count: Option<usize>,
        /// The child's own table, for walking it without an instance.
        walk: WalkFn,
        get: fn(&T, usize) -> Option<&dyn Node>,
        get_mut: fn(&mut T, usize) -> Option<&mut dyn Node>,
    },
    /// A child object whose port runs code of the parent's after a write
    /// has gone through the child's table: a hand-written C++ port that
    /// dispatches into a sub-table and then calls the parent's `rChangeCb`
    /// (FilterParams' `Pvowels#6/`). As [`Entry::Child`], plus `after_set`,
    /// called with the child's index after every write that reached a
    /// parameter below it.
    ChildThen {
        name: &'static str,
        count: Option<usize>,
        walk: WalkFn,
        get: fn(&T, usize) -> Option<&dyn Node>,
        get_mut: fn(&mut T, usize) -> Option<&mut dyn Node>,
        after_set: fn(&mut T, usize, &Ctx),
    },
}

/// A struct with a port table.
pub trait HasPorts: Sized + 'static {
    fn ports() -> &'static [Entry<Self>];

    /// The object as a clipboard object, for a class with a `self` port
    /// that `PresetExtractor` knows (`rSelf` + `rPaste`).
    fn presets(&mut self) -> Option<&mut dyn crate::misc::preset_extractor::Presets> {
        None
    }

    /// Calls `f` with the full path and metadata of every parameter below
    /// `prefix`, in table order. Indexed children are written as
    /// `name[0,N-1]`, as Zyn's schema writes them.
    fn walk(prefix: &str, f: &mut dyn FnMut(&str, &Meta)) {
        for e in Self::ports() {
            match e {
                Entry::Param { meta, .. } if !meta.internal => f(&format!("{prefix}/{}", meta.name), meta),
                Entry::Param { .. } => {}
                Entry::Array { meta, .. } if meta.internal => {}
                Entry::Array { meta, count, .. } => match member_array(meta.name) {
                    Some((child, member)) => f(&format!("{prefix}/{child}[0,{}]/{member}", count - 1), meta),
                    None => f(&format!("{prefix}/{}[0,{}]", meta.name, count - 1), meta),
                },
                Entry::Array2 { outer, outer_count, meta, count, .. } => f(
                    &format!("{prefix}/{outer}[0,{}]/{}[0,{}]", outer_count - 1, meta.name, count - 1),
                    meta,
                ),
                Entry::Child { name, count, walk, .. } | Entry::ChildThen { name, count, walk, .. } => {
                    let p = match count {
                        Some(n) => format!("{prefix}/{name}[0,{}]", n - 1),
                        None => format!("{prefix}/{name}"),
                    };
                    walk(&p, f);
                }
            }
        }
    }
}

/// The object-safe face of a port table, for walking from parent to child.
pub trait Node {
    /// Reads the parameter at `path` (relative, no leading `/`).
    fn get_path(&self, path: &str) -> Option<Value>;
    /// Writes the parameter at `path`. Returns false if there is none.
    fn set_path(&mut self, path: &str, v: Value, ctx: &Ctx) -> bool;
    /// The metadata of the parameter at `path`.
    fn meta_path(&self, path: &str) -> Option<Meta>;
    /// The object at `path` (no slashes around it, empty for this one), if
    /// it has a clipboard type.
    fn presets_at(&mut self, path: &str) -> Option<&mut dyn crate::misc::preset_extractor::Presets>;
}

/// Splits `name12/rest` against an entry; returns the index and the rest.
pub(crate) fn match_child<'p>(seg: &'p str, rest: &'p str, name: &str, count: Option<usize>) -> Option<(usize, &'p str)> {
    let tail = seg.strip_prefix(name)?;
    match count {
        None if tail.is_empty() => Some((0, rest)),
        Some(n) if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) => {
            let i: usize = tail.parse().ok()?;
            (i < n).then_some((i, rest))
        }
        _ => None,
    }
}

/// `outer2/name5` against a two-level array entry.
fn match_array2(seg: &str, rest: &str, outer: &str, n1: usize, name: &str, n2: usize) -> Option<(usize, usize)> {
    let i = match_index(seg, outer, n1)?;
    let (inner, tail) = split(rest);
    if !tail.is_empty() {
        return None;
    }
    Some((i, match_index(inner, name, n2)?))
}

/// `name12` against an array entry.
fn match_index(seg: &str, name: &str, count: usize) -> Option<usize> {
    let tail = seg.strip_prefix(name)?;
    if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let i: usize = tail.parse().ok()?;
    (i < count).then_some(i)
}

/// `child#N/member` as (`child`, `member`); `None` for a plain array.
fn member_array(name: &str) -> Option<(&str, &str)> {
    let (head, member) = name.split_once('/')?;
    Some((head.split('#').next().unwrap_or(head), member))
}

/// `seg/rest` against an array entry, plain (`name12`, nothing after it)
/// or a member array (`child12/member`).
fn match_array(seg: &str, rest: &str, name: &str, count: usize) -> Option<usize> {
    match member_array(name) {
        Some((child, member)) if rest == member => match_index(seg, child, count),
        None if rest.is_empty() => match_index(seg, name, count),
        _ => None,
    }
}

/// The metadata of the parameter at `path` from the tables alone, with no
/// instance to walk (rtosc's `Ports::apropos`): a port below an object
/// that does not exist yet (a disabled kit item's `adpars/`) is still
/// found. Paths are matched whole; `apropos` also takes a prefix of a
/// port's name, which no path a binding is made from relies on.
pub fn lookup_meta<T: HasPorts>(path: &str) -> Option<Meta> {
    let want: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let mut found = None;
    T::walk("", &mut |p, m| {
        if found.is_none() && pattern_matches(p, &want) {
            found = Some(*m);
        }
    });
    found
}

/// A walked path (`part[0,15]/Pvolume`) against a concrete one.
fn pattern_matches(pattern: &str, want: &[&str]) -> bool {
    let mut n = 0;
    for (i, p) in pattern.trim_start_matches('/').split('/').enumerate() {
        let Some(w) = want.get(i) else {
            return false;
        };
        let ok = match p.split_once("[0,") {
            Some((name, last)) => match last.trim_end_matches(']').parse::<usize>() {
                Ok(last) => match_index(w, name, last + 1).is_some(),
                Err(_) => false,
            },
            None => p == *w,
        };
        if !ok {
            return false;
        }
        n = i + 1;
    }
    n == want.len()
}

pub(crate) fn split(path: &str) -> (&str, &str) {
    let path = path.trim_start_matches('/');
    match path.find('/') {
        Some(i) => (&path[..i], &path[i + 1..]),
        None => (path, ""),
    }
}

impl<T: HasPorts> Node for T {
    fn presets_at(&mut self, path: &str) -> Option<&mut dyn crate::misc::preset_extractor::Presets> {
        if path.is_empty() {
            return self.presets();
        }
        let (seg, rest) = split(path);
        for e in T::ports() {
            match e {
                Entry::Child { name, count, get_mut, .. } | Entry::ChildThen { name, count, get_mut, .. } => {
                    if let Some((i, rest)) = match_child(seg, rest, name, *count) {
                        return get_mut(self, i)?.presets_at(rest);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn get_path(&self, path: &str) -> Option<Value> {
        let (seg, rest) = split(path);
        for e in T::ports() {
            match e {
                Entry::Param { meta, get, .. } if rest.is_empty() && meta.name == seg => return Some(get(self)),
                Entry::Array { meta, count, get, .. } => {
                    if let Some(i) = match_array(seg, rest, meta.name, *count) {
                        return Some(get(self, i));
                    }
                }
                Entry::Array2 { outer, outer_count, meta, count, get, .. } => {
                    if let Some((i, j)) = match_array2(seg, rest, outer, *outer_count, meta.name, *count) {
                        return Some(get(self, i, j));
                    }
                }
                Entry::Child { name, count, get, .. } | Entry::ChildThen { name, count, get, .. } => {
                    if let Some((i, rest)) = match_child(seg, rest, name, *count) {
                        return get(self, i)?.get_path(rest);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn set_path(&mut self, path: &str, v: Value, ctx: &Ctx) -> bool {
        let (seg, rest) = split(path);
        for e in T::ports() {
            match e {
                Entry::Param { meta, set, .. } if rest.is_empty() && meta.name == seg => {
                    set(self, v, ctx);
                    return true;
                }
                Entry::Array { meta, count, set, .. } => {
                    if let Some(i) = match_array(seg, rest, meta.name, *count) {
                        set(self, i, v, ctx);
                        return true;
                    }
                }
                Entry::Array2 { outer, outer_count, meta, count, set, .. } => {
                    if let Some((i, j)) = match_array2(seg, rest, outer, *outer_count, meta.name, *count) {
                        set(self, i, j, v, ctx);
                        return true;
                    }
                }
                Entry::Child { name, count, get_mut, .. } => {
                    if let Some((i, rest)) = match_child(seg, rest, name, *count) {
                        return match get_mut(self, i) {
                            Some(c) => c.set_path(rest, v, ctx),
                            None => false,
                        };
                    }
                }
                Entry::ChildThen { name, count, get_mut, after_set, .. } => {
                    if let Some((i, rest)) = match_child(seg, rest, name, *count) {
                        let done = match get_mut(self, i) {
                            Some(c) => c.set_path(rest, v, ctx),
                            None => false,
                        };
                        if done {
                            after_set(self, i, ctx);
                        }
                        return done;
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn meta_path(&self, path: &str) -> Option<Meta> {
        let (seg, rest) = split(path);
        for e in T::ports() {
            match e {
                Entry::Param { meta, .. } if rest.is_empty() && meta.name == seg => return Some(*meta),
                Entry::Array { meta, count, .. } => {
                    if match_array(seg, rest, meta.name, *count).is_some() {
                        return Some(*meta);
                    }
                }
                Entry::Array2 { outer, outer_count, meta, count, .. } => {
                    if match_array2(seg, rest, outer, *outer_count, meta.name, *count).is_some() {
                        return Some(*meta);
                    }
                }
                Entry::Child { name, count, get, .. } | Entry::ChildThen { name, count, get, .. } => {
                    if let Some((i, rest)) = match_child(seg, rest, name, *count) {
                        return get(self, i)?.meta_path(rest);
                    }
                }
                _ => {}
            }
        }
        None
    }
}

/// Zyn's `--dump-json-schema` for the tree below `T`: the same fields in the
/// same order, as valid JSON.
pub fn schema_json<T: HasPorts>() -> String {
    fn esc(s: &str) -> String {
        s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
    }
    fn num(v: f64) -> String {
        format!("{v}")
    }
    let mut items = Vec::new();
    T::walk("", &mut |path, m| {
        let mut o = String::new();
        o.push_str("    {\n");
        o.push_str(&format!("        \"path\"     : \"{}\",\n", esc(path)));
        if let Some(s) = m.short {
            o.push_str(&format!("        \"shortname\": \"{}\",\n", esc(s)));
        }
        // An array is `name#N` at path `name[0,N-1]`.
        let last = path.rsplit('/').next().unwrap_or("");
        let name = match last.strip_prefix(m.name).and_then(|t| t.strip_prefix("[0,")) {
            Some(t) => format!("{}#{}", m.name, t.trim_end_matches(']').parse::<usize>().map_or(0, |n| n + 1)),
            None => m.name.to_string(),
        };
        o.push_str(&format!("        \"name\"     : \"{}\",\n", esc(&name)));
        o.push_str(&format!("        \"tooltip\"  : \"{}\",\n", esc(m.doc)));
        if let Some(u) = m.unit {
            o.push_str(&format!("        \"units\"    : \"{}\",\n", esc(u)));
        }
        if let Some(s) = m.scale {
            o.push_str(&format!("        \"scale\"    : \"{}\",\n", esc(s)));
        }
        o.push_str(&format!("        \"type\"     : \"{}\"", m.kind.letter()));
        if let (Some(lo), Some(hi)) = (m.min, m.max) {
            match m.logmin {
                Some(l) => o.push_str(&format!(",\n        \"range\"    : [{},{},{}]", num(lo), num(hi), num(l))),
                None => o.push_str(&format!(",\n        \"range\"    : [{},{}]", num(lo), num(hi))),
            }
        }
        if let Some(d) = m.default {
            o.push_str(&format!(",\n        \"default\"  : \"{}\"", esc(d)));
        }
        if !m.options.is_empty() {
            o.push_str(",\n        \"options\"  : [\n");
            let opts: Vec<String> = m
                .options
                .iter()
                .map(|(id, v)| format!("        {{\n            \"id\"     : {id},\n            \"value\"  : \"{}\"\n        }}", esc(v)))
                .collect();
            o.push_str(&opts.join(",\n"));
            o.push_str("\n        ]");
        }
        o.push_str("\n    }");
        items.push(o);
    });
    format!("{{\n    \"parameter\" : [\n{}\n    ]\n}}\n", items.join(",\n"))
}

/// The usual port shapes, as Zyn's port macros define them. Each expands to
/// an [`Entry::Param`] for the struct `$T` and its field of the same name.
#[macro_export]
macro_rules! port_meta {
    ($name:expr, $kind:expr $(, $k:ident = $v:expr)* $(,)?) => {{
        #[allow(unused_mut)]
        let mut m = $crate::ports::Meta::new($name, $kind);
        $( m.$k = $crate::port_meta!(@val $k $v); )*
        m
    }};
    (@val short $v:expr) => { Some($v) };
    (@val unit $v:expr) => { Some($v) };
    (@val scale $v:expr) => { Some($v) };
    (@val min $v:expr) => { Some($v as f64) };
    (@val max $v:expr) => { Some($v as f64) };
    (@val logmin $v:expr) => { Some($v as f64) };
    (@val default $v:expr) => { Some($v) };
    (@val doc $v:expr) => { $v };
    (@val options $v:expr) => { $v };
    (@val internal $v:expr) => { $v };
}

/// `rParamZyn(field, ...)`: an integer 0..127 field, clamped, stamped.
#[macro_export]
macro_rules! p_zyn {
    ($T:ty, $field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        $crate::ports::Entry::<$T>::Param {
            meta: $crate::port_meta!(stringify!($field), $crate::ports::Kind::I, min = 0, max = 127 $(, $k = $v)*),
            get: |o: &$T| $crate::ports::PortNum::to_value(o.$field),
            set: |o: &mut $T, v, ctx| {
                let m = $crate::port_meta!(stringify!($field), $crate::ports::Kind::I, min = 0, max = 127 $(, $k = $v)*);
                o.$field = $crate::ports::rlimit(&m, $crate::ports::arg_as(&v));
                if let Some(t) = ctx.now() { o.last_update_timestamp = t; }
            },
        }
    };
}

/// `rParamI(field, ...)`: an integer field with its own range.
#[macro_export]
macro_rules! p_int {
    ($T:ty, $field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        $crate::ports::Entry::<$T>::Param {
            meta: $crate::port_meta!(stringify!($field), $crate::ports::Kind::I $(, $k = $v)*),
            get: |o: &$T| $crate::ports::Value::I(o.$field as i32),
            set: |o: &mut $T, v, ctx| {
                let m = $crate::port_meta!(stringify!($field), $crate::ports::Kind::I $(, $k = $v)*);
                o.$field = $crate::ports::rlimit(&m, $crate::ports::arg_as(&v));
                if let Some(t) = ctx.now() { o.last_update_timestamp = t; }
            },
        }
    };
}

/// `rParamF(field, ...)`: a float field.
#[macro_export]
macro_rules! p_float {
    ($T:ty, $field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        $crate::ports::Entry::<$T>::Param {
            meta: $crate::port_meta!(stringify!($field), $crate::ports::Kind::F $(, $k = $v)*),
            get: |o: &$T| $crate::ports::Value::F(o.$field),
            set: |o: &mut $T, v, ctx| {
                let m = $crate::port_meta!(stringify!($field), $crate::ports::Kind::F $(, $k = $v)*);
                o.$field = $crate::ports::rlimit(&m, $crate::ports::arg_as::<f32>(&v));
                if let Some(t) = ctx.now() { o.last_update_timestamp = t; }
            },
        }
    };
}

/// `rToggle(field, ...)`: a bool field; stamped only when it changes.
#[macro_export]
macro_rules! p_toggle {
    ($T:ty, $field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        $crate::ports::Entry::<$T>::Param {
            meta: $crate::port_meta!(stringify!($field), $crate::ports::Kind::T $(, $k = $v)*),
            get: |o: &$T| $crate::ports::Value::T(o.$field),
            set: |o: &mut $T, v, ctx| {
                let b = v.as_t();
                if o.$field != b {
                    o.$field = b;
                    if let Some(t) = ctx.now() { o.last_update_timestamp = t; }
                }
            },
        }
    };
}

/// `rOption(field, ...)`: an enumerated integer, set by value or by name.
#[macro_export]
macro_rules! p_option {
    ($T:ty, $field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        $crate::ports::Entry::<$T>::Param {
            meta: $crate::port_meta!(stringify!($field), $crate::ports::Kind::I $(, $k = $v)*),
            get: |o: &$T| $crate::ports::Value::I(o.$field as i32),
            set: |o: &mut $T, v, ctx| {
                let m = $crate::port_meta!(stringify!($field), $crate::ports::Kind::I $(, $k = $v)*);
                // A name is not limited; a number is limited as an int, then cast.
                let i = match &v {
                    $crate::ports::Value::S(s) => match m.option_value(s) { Some(i) => i, None => return },
                    v => $crate::ports::rlimit(&m, v.as_i()),
                };
                o.$field = $crate::ports::PortNum::from_arg_i(i);
                if let Some(t) = ctx.now() { o.last_update_timestamp = t; }
            },
        }
    };
}

/// `rString(name, len)`: `strncpy(name, arg, len - 1)`. C cuts at a byte;
/// this cuts at the last character boundary that fits.
pub fn set_cstr(dst: &mut String, src: &str, len: usize) {
    let mut end = src.len().min(len.saturating_sub(1));
    while !src.is_char_boundary(end) {
        end -= 1;
    }
    dst.clear();
    dst.push_str(&src[..end]);
}

/// `&C` as a [`Node`]; the argument coerces through `Box` and `&`.
pub fn as_node<C: HasPorts>(c: &C) -> &dyn Node {
    c
}

/// `&mut C` as a [`Node`].
pub fn as_node_mut<C: HasPorts>(c: &mut C) -> &mut dyn Node {
    c
}

/// A child object reached through a field: `name/` (`rRecur`, `rRecurp`).
/// `$access` names the field (a `C` or a `Box<C>`).
#[macro_export]
macro_rules! p_child {
    ($T:ty, $name:expr, $C:ty, |$o:ident| $access:expr) => {
        $crate::ports::Entry::<$T>::Child {
            name: $name,
            count: None,
            walk: <$C as $crate::ports::HasPorts>::walk,
            get: |$o: &$T, _| Some($crate::ports::as_node::<$C>(&$access)),
            get_mut: |$o: &mut $T, _| Some($crate::ports::as_node_mut::<$C>(&mut $access)),
        }
    };
}

/// A child behind an `Option<Box<C>>` (`rRecurp` of a pointer that may be
/// null, such as a kit item's `adpars`): absent while it is `None`.
#[macro_export]
macro_rules! p_child_opt {
    ($T:ty, $name:expr, $C:ty, |$o:ident| $access:expr) => {
        $crate::ports::Entry::<$T>::Child {
            name: $name,
            count: None,
            walk: <$C as $crate::ports::HasPorts>::walk,
            get: |$o: &$T, _| $access.as_deref().map(|c| $crate::ports::as_node::<$C>(c)),
            get_mut: |$o: &mut $T, _| $access.as_deref_mut().map(|c| $crate::ports::as_node_mut::<$C>(c)),
        }
    };
}

/// An indexed child `name#N/` (`rRecurs`, `rRecursp`): `$access` names
/// element `$i` of a `Vec` or array (of `C` or `Box<C>`).
#[macro_export]
macro_rules! p_child_n {
    ($T:ty, $name:expr, $C:ty, $n:expr, |$o:ident, $i:ident| $access:expr) => {
        $crate::ports::Entry::<$T>::Child {
            name: $name,
            count: Some($n),
            walk: <$C as $crate::ports::HasPorts>::walk,
            get: |$o: &$T, $i| Some($crate::ports::as_node::<$C>(&$access)),
            get_mut: |$o: &mut $T, $i| Some($crate::ports::as_node_mut::<$C>(&mut $access)),
        }
    };
}

pub mod adnote;
pub mod controller;
pub mod effects;
pub mod envelope;
pub mod filter;
pub mod lfo;
pub mod master;
pub mod microtonal;
pub mod oscilgen;
pub mod padnote;
pub mod part;
pub mod resonance;
pub mod subnote;
