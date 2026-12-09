//! The instrument search database (`Misc/BankDb.cpp`): every `.xiz` in every
//! bank folder with its name, type, author, comments and which synths it
//! uses, searched by the browser.
//!
//! Two deliberate differences. Zyn's `processXiz` tests the result of
//! `loadXMLfile` as if it were a success flag (`if(ret && ...)`, where 0 is
//! success), so it never reads an instrument's type, author, comments or
//! synths, and searching for them (or `#add`/`#sub`/`#pad`) finds nothing.
//! They are read here. And Zyn keeps a cache of the entries in
//! `~/.zynaddsubfx-bank-cache.xml` to skip re-reading unchanged files.
//! It is not read or written here, so Ferrozyn never touches a file that
//! belongs to Zyn; every scan reads the instruments.

use std::path::Path;

use crate::globals::NUM_KIT_ITEMS;
use crate::xml::XmlWrapper;

const INSTRUMENT_EXTENSION: &str = ".xiz";

/// The instrument types (`info.Ptype`), as the browser lists them.
pub const TYPES: [&str; 17] = [
    "None",
    "Piano",
    "Chromatic Percussion",
    "Organ",
    "Guitar",
    "Bass",
    "Solo Strings",
    "Ensemble",
    "Brass",
    "Reed",
    "Pipe",
    "Synth Lead",
    "Synth Pad",
    "Synth Effects",
    "Ethnic",
    "Percussive",
    "Sound Effects",
];

/// The search tags MiddleWare offers (`/bank/tags`).
pub const TAGS: [&str; 8] = ["fast", "slow", "saw", "bell", "lead", "ambient", "horn", "alarm"];

/// `BankEntry`
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DbEntry {
    pub file: String,
    /// The bank folder, with a trailing `/`.
    pub bank: String,
    pub name: String,
    pub comments: String,
    pub author: String,
    pub r#type: String,
    pub id: i32,
    pub add: bool,
    pub pad: bool,
    pub sub: bool,
}

/// `platform_strcasestr`: an ASCII case-blind substring test. An empty
/// haystack matches nothing, an empty needle anything else.
fn sfind(hay: &str, needle: &str) -> bool {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    if h.is_empty() {
        return false;
    }
    if n.is_empty() {
        return true;
    }
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

impl DbEntry {
    /// `BankEntry::match`
    pub fn matches(&self, s: &str) -> bool {
        match s {
            "#pad" => self.pad,
            "#sub" => self.sub,
            "#add" => self.add,
            _ => {
                sfind(&self.file, s)
                    || sfind(&self.name, s)
                    || sfind(&self.bank, s)
                    || sfind(&self.r#type, s)
                    || sfind(&self.comments, s)
                    || sfind(&self.author, s)
            }
        }
    }
}

/// `BankDb`
#[derive(Clone, Debug, Default)]
pub struct BankDb {
    pub banks: Vec<String>,
    pub fields: Vec<DbEntry>,
}

impl BankDb {
    /// `search`: the entries matching every whitespace-separated term,
    /// sorted by folder and file.
    pub fn search(&self, ss: &str) -> Vec<DbEntry> {
        let terms: Vec<&str> = ss.split(|c: char| c.is_ascii_whitespace()).filter(|t| !t.is_empty()).collect();
        let mut vec: Vec<DbEntry> =
            self.fields.iter().filter(|f| terms.iter().all(|t| f.matches(t))).cloned().collect();
        vec.sort_by_key(|e| e.bank.clone() + &e.file);
        vec
    }

    /// `addBankDir`
    pub fn add_bank_dir(&mut self, bnk: &str) {
        if !self.banks.iter().any(|b| b == bnk) {
            self.banks.push(bnk.to_string());
        }
    }

    /// `clear`
    pub fn clear(&mut self) {
        self.banks.clear();
        self.fields.clear();
    }

    /// `scanBanks`, without the cache.
    pub fn scan_banks(&mut self) {
        self.fields.clear();
        for bank in &self.banks {
            let Ok(entries) = std::fs::read_dir(bank) else {
                continue;
            };
            for entry in entries.flatten() {
                let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
                let Some(filename) = entry.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                if !is_dir && filename.contains(INSTRUMENT_EXTENSION) {
                    self.fields.push(process_xiz(&filename, bank));
                }
            }
        }
    }
}

/// `processXiz`: the entry for one file, its slot number and name from the
/// file name, the rest from the instrument's `INFO` and kit items.
fn process_xiz(filename: &str, bank: &str) -> DbEntry {
    let fb = filename.as_bytes();
    let mut no = 0i32;
    let mut startname = 0usize;
    for &c in fb.iter().take(4) {
        if c.is_ascii_digit() {
            no = no * 10 + i32::from(c - b'0');
            startname += 1;
        }
    }
    if startname + 1 < filename.len() {
        startname += 1; // to take out the "-"
    }

    // remove the file extension (the last '.' from index 2 on)
    let mut name = filename.to_string();
    if let Some(i) = name.rfind('.').filter(|&i| i >= 2) {
        name.truncate(i);
    }

    let mut entry = DbEntry {
        file: filename.to_string(),
        bank: bank.to_string(),
        id: no,
        ..DbEntry::default()
    };
    entry.name = if no != 0 { name.get(startname..).unwrap_or("").to_string() } else { name };

    let mut xml = XmlWrapper::new();
    let fname = format!("{bank}{filename}");
    if xml.load_xml_file(Path::new(&fname)).is_ok() && xml.enterbranch("INSTRUMENT") {
        if xml.enterbranch("INFO") {
            entry.author = xml.getparstr_max("author", 1024);
            entry.comments = xml.getparstr_max("comments", 1024);
            let t = xml.getpar("type", 0, 0, 16);
            entry.r#type = TYPES[usize::try_from(t).unwrap_or(0)].to_string();
            xml.exitbranch();
        }
        if xml.enterbranch("INSTRUMENT_KIT") {
            for i in 0..NUM_KIT_ITEMS {
                #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
                if xml.enterbranch_id("INSTRUMENT_KIT_ITEM", i as i32) {
                    entry.add |= xml.getparbool("add_enabled", false);
                    entry.sub |= xml.getparbool("sub_enabled", false);
                    entry.pad |= xml.getparbool("pad_enabled", false);
                    xml.exitbranch();
                }
            }
            xml.exitbranch();
        }
        xml.exitbranch();
    }
    entry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substring_and_terms() {
        assert!(sfind("Synth Pad", "PAD"));
        assert!(!sfind("", ""));
        assert!(sfind("x", ""));
        let e = DbEntry { name: "Bright Bell".into(), bank: "/b/Collection/".into(), pad: true, ..Default::default() };
        let db = BankDb { banks: vec![], fields: vec![e] };
        assert_eq!(db.search("bell #pad").len(), 1);
        assert_eq!(db.search("bell #sub").len(), 0);
        assert_eq!(db.search("  ").len(), 1);
    }
}
