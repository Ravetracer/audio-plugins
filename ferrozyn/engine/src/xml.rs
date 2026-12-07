//! `XMLwrapper`: ZynAddSubFX's XML preset format (`.xiz`, `.xmz`, `.xsz`, ...).
//!
//! Files are gzip-compressed or plain XML. The root element is
//! `ZynAddSubFX-data`; parameters are `par` (int), `par_real` (float, with an
//! `exact_value` hex image of the bits), `par_bool` ("yes"/"no") and `string`
//! elements, grouped in branches. Lookups search the direct children of the
//! current branch only (mxml's `MXML_DESCEND_FIRST`), first match wins.

use std::io::{Read, Write};
use std::path::Path;

use quick_xml::events::Event;
use quick_xml::Reader;

use crate::globals::*;

/// The version this engine writes: the ZynAddSubFX release it follows.
pub const ZYN_VERSION: (i32, i32, i32) = (3, 0, 7);

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: i32,
    pub minor: i32,
    pub revision: i32,
}

impl Version {
    pub fn new(major: i32, minor: i32, revision: i32) -> Self {
        Version { major, minor, revision }
    }
}

#[derive(Clone, Debug, Default)]
pub struct XmlNode {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<XmlNode>,
    pub text: Option<String>,
}

impl XmlNode {
    pub fn new(name: &str) -> Self {
        XmlNode { name: name.to_string(), ..Default::default() }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn set_attr(&mut self, name: &str, value: &str) {
        if let Some(a) = self.attrs.iter_mut().find(|(k, _)| k == name) {
            a.1 = value.to_string();
        } else {
            self.attrs.push((name.to_string(), value.to_string()));
        }
    }

    pub fn has(&self, name: &str) -> bool {
        self.attr(name).is_some()
    }

    fn find_child(&self, name: &str, attr: Option<(&str, &str)>) -> Option<usize> {
        self.children.iter().position(|c| {
            c.name == name
                && match attr {
                    None => true,
                    Some((k, v)) => c.attr(k) == Some(v),
                }
        })
    }
}

#[derive(Debug)]
pub enum XmlError {
    Io(std::io::Error),
    NotXml(String),
    NotZyn,
}

impl std::fmt::Display for XmlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            XmlError::Io(e) => write!(f, "{e}"),
            XmlError::NotXml(e) => write!(f, "not XML: {e}"),
            XmlError::NotZyn => write!(f, "no ZynAddSubFX-data element"),
        }
    }
}

impl std::error::Error for XmlError {}

impl From<std::io::Error> for XmlError {
    fn from(e: std::io::Error) -> Self {
        XmlError::Io(e)
    }
}

/// `stringTo<int>`: leading integer, 0 when there is none.
fn string_to_int(s: &str) -> i32 {
    let s = s.trim_start();
    let mut end = 0;
    for (i, c) in s.char_indices() {
        if c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+')) {
            end = i + c.len_utf8();
        } else {
            break;
        }
    }
    s[..end].parse::<i64>().map(|v| v as i32).unwrap_or(0)
}

/// `stringTo<float>`: leading float, 0 when there is none.
fn string_to_float(s: &str) -> f32 {
    let s = s.trim_start();
    let mut best = 0.0f32;
    for end in (1..=s.len()).rev() {
        if !s.is_char_boundary(end) {
            continue;
        }
        if let Ok(v) = s[..end].parse::<f32>() {
            best = v;
            break;
        }
    }
    best
}

/// `stringFrom<float>`: iostream's default formatting (6 significant digits,
/// `%g`-like).
fn float_to_string(v: f32) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    if !v.is_finite() {
        return if v.is_nan() { "nan".into() } else if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let exp = (v.abs() as f64).log10().floor() as i32;
    if !(-5..6).contains(&exp) {
        let s = format!("{:.5e}", v);
        // Rust: 1.23450e7 -> C: 1.2345e+07
        let (mant, e) = s.split_once('e').unwrap();
        let mant = if mant.contains('.') {
            mant.trim_end_matches('0').trim_end_matches('.')
        } else {
            mant
        };
        let e: i32 = e.parse().unwrap();
        format!("{}e{}{:02}", mant, if e < 0 { '-' } else { '+' }, e.abs())
    } else {
        let decimals = (5 - exp).max(0) as usize;
        let s = format!("{:.*}", decimals, v);
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
    }
}

pub struct XmlWrapper {
    tree: XmlNode,
    /// Child indices from the root element to the current node.
    path: Vec<usize>,
    /// Index of the INFORMATION branch inside the root, when writing.
    info: Option<usize>,
    pub minimal: bool,
    pub save_full_xml: bool,
    file_version: Version,
}

impl Default for XmlWrapper {
    fn default() -> Self {
        Self::new()
    }
}

impl XmlWrapper {
    /// A new document for writing, with the INFORMATION and BASE_PARAMETERS
    /// branches every Zyn file starts with.
    pub fn new() -> Self {
        let mut root = XmlNode::new("ZynAddSubFX-data");
        root.set_attr("version-major", &ZYN_VERSION.0.to_string());
        root.set_attr("version-minor", &ZYN_VERSION.1.to_string());
        root.set_attr("version-revision", &ZYN_VERSION.2.to_string());
        root.set_attr("ZynAddSubFX-author", "Nasca Octavian Paul");
        let mut x = XmlWrapper {
            tree: root,
            path: Vec::new(),
            info: None,
            minimal: true,
            save_full_xml: false,
            file_version: Version::new(ZYN_VERSION.0, ZYN_VERSION.1, ZYN_VERSION.2),
        };
        x.tree.children.push(XmlNode::new("INFORMATION"));
        x.info = Some(0);
        x.beginbranch("BASE_PARAMETERS");
        x.addpar("max_midi_parts", NUM_MIDI_PARTS as i32);
        x.addpar("max_kit_items_per_instrument", NUM_KIT_ITEMS as i32);
        x.addpar("max_system_effects", NUM_SYS_EFX as i32);
        x.addpar("max_insertion_effects", NUM_INS_EFX as i32);
        x.addpar("max_instrument_effects", NUM_PART_EFX as i32);
        x.addpar("max_addsynth_voices", NUM_VOICES as i32);
        x.endbranch();
        x
    }

    pub fn fileversion(&self) -> &Version {
        &self.file_version
    }

    fn node(&self) -> &XmlNode {
        let mut n = &self.tree;
        for &i in &self.path {
            n = &n.children[i];
        }
        n
    }

    fn node_mut(&mut self) -> &mut XmlNode {
        let mut n = &mut self.tree;
        for &i in &self.path {
            n = &mut n.children[i];
        }
        n
    }

    // ---- writing ----------------------------------------------------------

    fn add_element(&mut self, name: &str, attrs: &[(&str, &str)]) {
        let mut e = XmlNode::new(name);
        for (k, v) in attrs {
            e.set_attr(k, v);
        }
        self.node_mut().children.push(e);
    }

    pub fn addpar(&mut self, name: &str, val: i32) {
        self.add_element("par", &[("name", name), ("value", &val.to_string())]);
    }

    pub fn addparreal(&mut self, name: &str, val: f32) {
        let exact = format!("0x{:08X}", val.to_bits());
        self.add_element(
            "par_real",
            &[("name", name), ("value", &float_to_string(val)), ("exact_value", &exact)],
        );
    }

    pub fn addparbool(&mut self, name: &str, val: bool) {
        self.add_element("par_bool", &[("name", name), ("value", if val { "yes" } else { "no" })]);
    }

    pub fn addparstr(&mut self, name: &str, val: &str) {
        let mut e = XmlNode::new("string");
        e.set_attr("name", name);
        e.text = Some(val.to_string());
        self.node_mut().children.push(e);
    }

    pub fn beginbranch(&mut self, name: &str) {
        self.add_element(name, &[]);
        let i = self.node().children.len() - 1;
        self.path.push(i);
    }

    pub fn beginbranch_id(&mut self, name: &str, id: i32) {
        self.add_element(name, &[("id", &id.to_string())]);
        let i = self.node().children.len() - 1;
        self.path.push(i);
    }

    pub fn endbranch(&mut self) {
        self.path.pop();
    }

    pub fn set_pad_synth(&mut self, enabled: bool) {
        if let Some(i) = self.info {
            let saved = std::mem::replace(&mut self.path, vec![i]);
            self.addparbool("PADsynth_used", enabled);
            self.path = saved;
        }
    }

    pub fn has_pad_synth(&self) -> bool {
        // mxmlFindElement(tree, tree, "INFORMATION", ..., DESCEND_ALL)
        fn find<'a>(n: &'a XmlNode, name: &str) -> Option<&'a XmlNode> {
            for c in &n.children {
                if c.name == name {
                    return Some(c);
                }
                if let Some(f) = find(c, name) {
                    return Some(f);
                }
            }
            None
        }
        let Some(info) = find(&self.tree, "INFORMATION") else { return false };
        let Some(i) = info.find_child("par_bool", Some(("name", "PADsynth_used"))) else {
            return false;
        };
        matches!(info.children[i].attr("value").and_then(|v| v.chars().next()), Some('Y' | 'y'))
    }

    /// Adds an arbitrary element to the current branch (`add`).
    pub fn add(&mut self, node: XmlNode) {
        self.node_mut().children.push(node);
    }

    /// The elements of the current branch (`getBranch`).
    pub fn get_branch(&self) -> Vec<XmlNode> {
        self.node()
            .children
            .iter()
            .map(|c| XmlNode { name: c.name.clone(), attrs: c.attrs.clone(), ..Default::default() })
            .collect()
    }

    /// The document as text, formatted the way Zyn writes it.
    pub fn get_xml_data(&self) -> String {
        let mut out = String::new();
        out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        out.push_str("<!DOCTYPE ZynAddSubFX-data>\n");
        write_node(&self.tree, &mut out);
        out.push('\n');
        out
    }

    /// `saveXMLfile`: compression 0 writes plain XML, 1..9 gzip.
    pub fn save_xml_file(&self, path: &Path, compression: u32) -> std::io::Result<()> {
        let data = self.get_xml_data();
        if compression == 0 {
            std::fs::write(path, data)
        } else {
            let f = std::fs::File::create(path)?;
            let mut gz = flate2::write::GzEncoder::new(f, flate2::Compression::new(compression.clamp(1, 9)));
            gz.write_all(data.as_bytes())?;
            gz.finish()?;
            Ok(())
        }
    }

    // ---- reading ----------------------------------------------------------

    /// `loadXMLfile`: gzip or plain.
    pub fn load_xml_file(&mut self, path: &Path) -> Result<(), XmlError> {
        let raw = std::fs::read(path)?;
        let text = decompress(&raw)?;
        self.put_xml_data(&text)
    }

    /// Loads XML from bytes that may be gzip-compressed.
    pub fn load_xml_bytes(&mut self, raw: &[u8]) -> Result<(), XmlError> {
        let text = decompress(raw)?;
        self.put_xml_data(&text)
    }

    /// `putXMLdata`
    pub fn put_xml_data(&mut self, text: &str) -> Result<(), XmlError> {
        let doc = parse(text.trim_start())?;
        let root = find_desc(&doc, "ZynAddSubFX-data").ok_or(XmlError::NotZyn)?.clone();
        self.file_version = Version::new(
            root.attr("version-major").map(string_to_int).unwrap_or(0),
            root.attr("version-minor").map(string_to_int).unwrap_or(0),
            root.attr("version-revision").map(string_to_int).unwrap_or(0),
        );
        self.tree = root;
        self.path.clear();
        self.info = None;
        Ok(())
    }

    pub fn enterbranch(&mut self, name: &str) -> bool {
        match self.node().find_child(name, None) {
            Some(i) => {
                self.path.push(i);
                true
            }
            None => false,
        }
    }

    pub fn enterbranch_id(&mut self, name: &str, id: i32) -> bool {
        let id = id.to_string();
        match self.node().find_child(name, Some(("id", &id))) {
            Some(i) => {
                self.path.push(i);
                true
            }
            None => false,
        }
    }

    pub fn exitbranch(&mut self) {
        self.path.pop();
    }

    pub fn getbranchid(&self, min: i32, max: i32) -> i32 {
        let id = self.node().attr("id").map(string_to_int).unwrap_or(0);
        if min == 0 && max == 0 {
            return id;
        }
        id.clamp(min, max)
    }

    fn find_par(&self, kind: &str, name: &str) -> Option<&XmlNode> {
        let n = self.node();
        n.find_child(kind, Some(("name", name))).map(|i| &n.children[i])
    }

    pub fn getpar(&self, name: &str, defaultpar: i32, min: i32, max: i32) -> i32 {
        let Some(v) = self.find_par("par", name).and_then(|n| n.attr("value")) else {
            return defaultpar;
        };
        let val = string_to_int(v);
        if val < min {
            min
        } else if val > max {
            max
        } else {
            val
        }
    }

    pub fn getpar127(&self, name: &str, defaultpar: i32) -> i32 {
        self.getpar(name, defaultpar, 0, 127)
    }

    pub fn getparbool(&self, name: &str, defaultpar: bool) -> bool {
        match self.find_par("par_bool", name).and_then(|n| n.attr("value")) {
            Some(v) => matches!(v.chars().next(), Some('Y' | 'y')),
            None => defaultpar,
        }
    }

    /// `getparstr(name, par, maxstrlen)`: empty when missing, cut to
    /// `maxstrlen - 1` bytes.
    pub fn getparstr_max(&self, name: &str, maxstrlen: usize) -> String {
        let s = self.getparstr(name, "");
        let mut end = s.len().min(maxstrlen.saturating_sub(1));
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s[..end].to_string()
    }

    pub fn getparstr(&self, name: &str, defaultpar: &str) -> String {
        match self.find_par("string", name).and_then(|n| n.text.clone()) {
            Some(t) => t,
            None => defaultpar.to_string(),
        }
    }

    pub fn hasparreal(&self, name: &str) -> bool {
        self.find_par("par_real", name).is_some()
    }

    pub fn getparreal(&self, name: &str, defaultpar: f32) -> f32 {
        let Some(n) = self.find_par("par_real", name) else { return defaultpar };
        if let Some(exact) = n.attr("exact_value") {
            let hex = exact.get(2..).unwrap_or("");
            let hex: String = hex.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
            return f32::from_bits(u32::from_str_radix(&hex, 16).unwrap_or(0));
        }
        match n.attr("value") {
            Some(v) => string_to_float(v),
            None => defaultpar,
        }
    }

    pub fn getparreal_lim(&self, name: &str, defaultpar: f32, min: f32, max: f32) -> f32 {
        let r = self.getparreal(name, defaultpar);
        if r < min {
            min
        } else if r > max {
            max
        } else {
            r
        }
    }
}

fn decompress(raw: &[u8]) -> Result<String, XmlError> {
    let bytes = if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        let mut d = flate2::read::MultiGzDecoder::new(raw);
        let mut v = Vec::new();
        d.read_to_end(&mut v)?;
        v
    } else {
        raw.to_vec()
    };
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn find_desc<'a>(n: &'a XmlNode, name: &str) -> Option<&'a XmlNode> {
    if n.name == name {
        return Some(n);
    }
    for c in &n.children {
        if let Some(f) = find_desc(c, name) {
            return Some(f);
        }
    }
    None
}

fn parse(text: &str) -> Result<XmlNode, XmlError> {
    let mut reader = Reader::from_str(text);
    let cfg = reader.config_mut();
    cfg.trim_text(false);
    cfg.check_end_names = false;
    let mut stack: Vec<XmlNode> = vec![XmlNode::new("#document")];
    let err = |e: quick_xml::Error| XmlError::NotXml(e.to_string());
    loop {
        match reader.read_event().map_err(err)? {
            Event::Start(e) => {
                stack.push(element(&e)?);
            }
            Event::Empty(e) => {
                let n = element(&e)?;
                stack.last_mut().unwrap().children.push(n);
            }
            Event::End(_) => {
                if stack.len() > 1 {
                    let n = stack.pop().unwrap();
                    stack.last_mut().unwrap().children.push(n);
                }
            }
            Event::Text(t) => {
                let s = t.unescape().map_err(err)?.into_owned();
                let top = stack.last_mut().unwrap();
                // Opaque text, as mxml's MXML_OPAQUE_CALLBACK keeps it; the
                // whitespace between elements is dropped.
                if top.name == "string" || !s.trim().is_empty() {
                    top.text.get_or_insert_with(String::new).push_str(&s);
                }
            }
            Event::CData(t) => {
                let s = String::from_utf8_lossy(&t).into_owned();
                stack.last_mut().unwrap().text.get_or_insert_with(String::new).push_str(&s);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    while stack.len() > 1 {
        let n = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(n);
    }
    Ok(stack.pop().unwrap())
}

fn element(e: &quick_xml::events::BytesStart) -> Result<XmlNode, XmlError> {
    let mut n = XmlNode::new(&String::from_utf8_lossy(e.name().as_ref()));
    for a in e.attributes().with_checks(false) {
        let a = a.map_err(|e| XmlError::NotXml(e.to_string()))?;
        let k = String::from_utf8_lossy(a.key.as_ref()).into_owned();
        let v = a
            .unescape_value()
            .map(|v| v.into_owned())
            .unwrap_or_else(|_| String::from_utf8_lossy(&a.value).into_owned());
        n.attrs.push((k, v));
    }
    Ok(n)
}

fn escape(s: &str, attr: bool) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' if attr => o.push_str("&quot;"),
            _ => o.push(c),
        }
    }
    o
}

/// Writes a node the way mxml does with Zyn's whitespace callback: a newline
/// before every opening and closing tag, none before `</string>`.
fn write_node(n: &XmlNode, out: &mut String) {
    out.push('<');
    out.push_str(&n.name);
    for (k, v) in &n.attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        out.push_str(&escape(v, true));
        out.push('"');
    }
    if n.children.is_empty() && n.text.is_none() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    if let Some(t) = &n.text {
        out.push_str(&escape(t, false));
    }
    for c in &n.children {
        out.push('\n');
        write_node(c, out);
    }
    if n.name != "string" {
        out.push('\n');
    }
    out.push_str("</");
    out.push_str(&n.name);
    out.push('>');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut x = XmlWrapper::new();
        x.beginbranch("MASTER");
        x.addpar("volume", 80);
        x.addparreal("vol", 0.25);
        x.addparbool("on", true);
        x.addparstr("name", "a <b> & c");
        x.beginbranch_id("PART", 3);
        x.addpar("x", -5);
        x.endbranch();
        x.endbranch();
        let s = x.get_xml_data();

        let mut y = XmlWrapper::default();
        y.put_xml_data(&s).unwrap();
        assert!(y.enterbranch("MASTER"));
        assert_eq!(y.getpar127("volume", 0), 80);
        assert_eq!(y.getparreal("vol", 0.0), 0.25);
        assert!(y.getparbool("on", false));
        assert_eq!(y.getparstr("name", ""), "a <b> & c");
        assert!(y.enterbranch_id("PART", 3));
        assert_eq!(y.getpar("x", 0, -10, 10), -5);
        y.exitbranch();
        assert!(!y.enterbranch_id("PART", 2));
        assert_eq!(y.fileversion(), &Version::new(3, 0, 7));
    }

    #[test]
    fn float_text() {
        assert_eq!(float_to_string(0.25), "0.25");
        assert_eq!(float_to_string(1234567.0), "1.23457e+06");
        assert_eq!(float_to_string(80.0), "80");
    }
}
