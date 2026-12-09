//! The instrument bank (`Misc/Bank.cpp`): folders of `.xiz` files found
//! under a list of root folders, one of them loaded into 160 slots. MIDI
//! bank select picks the folder, program change loads a slot into a part
//! (`MiddleWare`'s `setprogram`; the part swap itself is
//! [`Master::load_part`](crate::misc::master::Master::load_part)).
//!
//! Only what the plugin needs is here: scanning, loading a bank, the MIDI
//! bank numbers, the slot lookup and the search database
//! ([`BankDb`](crate::misc::bank_db::BankDb)). Renaming, swapping, saving
//! and clearing slots (the bank editor's file operations) are not ported.
//! Zyn scans the database on every `rescanforbanks`; here it is scanned
//! only when asked ([`Bank::scan_db`]), so the program-change loader does
//! not read every instrument.
//!
//! Folders are listed in the order the file system gives them, as
//! `std::filesystem::directory_iterator` does; it decides where two files
//! claiming one slot, and unnumbered files, end up.

use std::path::Path;

use crate::misc::bank_db::BankDb;
use crate::xml::XmlWrapper;

pub const BANK_SIZE: usize = 160;

/// `INSTRUMENT_EXTENSION`
const INSTRUMENT_EXTENSION: &str = ".xiz";
/// A folder with this file is a bank even with no instrument in it.
const FORCE_BANK_DIR_FILE: &str = ".bankdir";
/// `MAX_BANK_ROOT_DIRS`
pub const MAX_BANK_ROOT_DIRS: i32 = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct BankEntry {
    /// With a trailing `/`.
    pub dir: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ins {
    pub name: String,
    /// The full path, empty for an empty slot.
    pub filename: String,
}

#[derive(Clone, Debug)]
pub struct Bank {
    /// `config->cfg.bankRootDirList`
    pub roots: Vec<String>,
    /// `config->cfg.currentBankDir`, which `loadbank` updates.
    pub current_bank_dir: String,
    pub banks: Vec<BankEntry>,
    /// The bank selected by `bank_select` (MiddleWare's `bankpos`).
    pub bankpos: i32,
    pub ins: Vec<Ins>,
    pub dirname: String,
    pub bankfiletitle: String,
    pub bank_msb: u8,
    pub bank_lsb: u8,
    /// The search database, its folders set by `rescanforbanks`.
    pub db: BankDb,
}

impl Bank {
    /// `Bank(Config*)`: scans the roots and loads the current bank.
    pub fn new(roots: Vec<String>, current_bank_dir: &str) -> Self {
        let mut b = Bank {
            roots,
            current_bank_dir: current_bank_dir.to_string(),
            banks: Vec::new(),
            bankpos: 0,
            ins: vec![Ins::default(); BANK_SIZE],
            dirname: String::new(),
            bankfiletitle: String::new(),
            bank_msb: 0,
            bank_lsb: 0,
            db: BankDb::default(),
        };
        b.clearbank();
        b.bankfiletitle = b.dirname.clone();
        b.rescanforbanks();
        let current = b.current_bank_dir.clone();
        b.loadbank(&current);
        if let Some(i) = b.banks.iter().position(|e| e.dir == b.current_bank_dir) {
            b.bankpos = i as i32;
        }
        b
    }

    /// `getname`
    pub fn getname(&self, ninstrument: usize) -> &str {
        if self.emptyslot(ninstrument) {
            return " "; // defaultinsname
        }
        &self.ins[ninstrument].name
    }

    /// `emptyslot`
    pub fn emptyslot(&self, ninstrument: usize) -> bool {
        ninstrument >= BANK_SIZE || self.ins[ninstrument].filename.is_empty()
    }

    /// `loadbank`: fills the slots from the folder's `NNNN-name.xiz` files.
    /// Returns -1 if it is not a folder.
    pub fn loadbank(&mut self, bankdirname: &str) -> i32 {
        let mut bankdirname = bankdirname.to_string();
        normalizedirsuffix(&mut bankdirname);
        self.clearbank();

        let Ok(entries) = std::fs::read_dir(&bankdirname) else {
            return -1;
        };
        if !Path::new(&bankdirname).is_dir() {
            return -1;
        }

        // set msb when possible
        self.bank_msb = 0;
        for (i, b) in self.banks.iter().enumerate() {
            if b.dir == bankdirname {
                self.bank_msb = i as u8;
            }
        }

        self.dirname = bankdirname.clone();
        self.bankfiletitle = self.dirname.clone();

        for entry in entries.flatten() {
            let path = entry.path();
            let Some(filename) = path.file_name().and_then(|f| f.to_str()) else {
                continue;
            };
            let filename = filename.to_string();
            if !filename.contains(INSTRUMENT_EXTENSION) {
                continue;
            }

            // verify if the name is like this NNNN-name (where N is a digit)
            let fb = filename.as_bytes();
            let mut no = 0usize;
            let mut startname = 0usize;
            for &c in fb.iter().take(4) {
                if c.is_ascii_digit() {
                    no = no * 10 + (c - b'0') as usize;
                    startname += 1;
                }
            }
            if startname + 1 < filename.len() {
                startname += 1; // to take out the "-"
            }

            // file extension removed (`path::stem`)
            let stem = path.file_stem().and_then(|f| f.to_str()).unwrap_or("").to_string();
            if no != 0 {
                // `substr` past the end throws in C++; nothing is left here.
                let name = stem.get(startname..).unwrap_or("").to_string();
                self.addtobank(no as i32 - 1, &filename, &name);
            } else {
                self.addtobank(-1, &filename, &stem);
            }
        }

        if !self.dirname.is_empty() {
            self.current_bank_dir = self.dirname.clone();
        }
        0
    }

    /// `rescanforbanks`: every root's subfolders holding an instrument
    /// (or `.bankdir`), sorted by name, duplicate names numbered.
    pub fn rescanforbanks(&mut self) {
        self.db.clear();
        self.banks.clear();
        let roots = self.roots.clone();
        for r in roots.iter().take(MAX_BANK_ROOT_DIRS as usize) {
            if !r.is_empty() {
                self.scanrootdir(r);
            }
        }
        // std::sort by name, as libstdc++ does it: banks of one name keep
        // its (unstable) order, which decides their numbers below.
        crate::util::cxx_sort(&mut self.banks, |a, b| a.name.as_bytes() < b.name.as_bytes());
        for b in &self.banks {
            self.db.add_bank_dir(&b.dir);
        }

        // remove duplicate bank names
        let mut j = 0i64;
        while j < self.banks.len() as i64 - 1 {
            let ju = j as usize;
            let mut dupl = 0;
            for i in ju + 1..self.banks.len() {
                if self.banks[i].name == self.banks[ju].name {
                    // add a [1] to the first bankname and [n] to others
                    self.banks[i].name = format!("{}[{}]", self.banks[i].name, dupl + 2);
                    dupl += 1;
                }
            }
            if dupl != 0 {
                self.banks[ju].name.push_str("[1]");
                j += dupl;
            }
            j += 1;
        }
    }

    /// `db->scanBanks()`, which Zyn runs at the end of `rescanforbanks`.
    pub fn scan_db(&mut self) {
        self.db.scan_banks();
    }

    /// `search`: name and full path of every match.
    pub fn search(&self, s: &str) -> Vec<(String, String)> {
        self.db.search(s).into_iter().map(|e| (e.name, e.bank + &e.file)).collect()
    }

    /// `blist`: loads the bank and lists its first 128 slots, an empty one
    /// as "Empty Preset", with the slot number.
    pub fn blist(&mut self, dir: &str) -> Vec<(String, String)> {
        self.loadbank(dir);
        (0..128)
            .map(|i| {
                let name =
                    if self.ins[i].filename.is_empty() { "Empty Preset".to_string() } else { self.ins[i].name.clone() };
                (name, i.to_string())
            })
            .collect()
    }

    /// `setMsb`: CC 0 loads the bank of that number.
    pub fn set_msb(&mut self, msb: u8) {
        if (msb as usize) < self.banks.len() && self.banks[msb as usize].dir != self.bankfiletitle {
            let dir = self.banks[msb as usize].dir.clone();
            self.loadbank(&dir);
        }
    }

    /// `setLsb`: CC 32 picks the upper slots (0 or 1).
    pub fn set_lsb(&mut self, lsb: u8) {
        self.bank_lsb = lsb.min(1);
    }

    /// MiddleWare's `bank/bank_select`: loads bank `pos` if it is not the
    /// selected one. (Zyn indexes past the list for a number with no bank;
    /// here nothing happens.)
    pub fn bank_select(&mut self, pos: i32) {
        if self.bankpos != pos && pos >= 0 && (pos as usize) < self.banks.len() {
            self.bankpos = pos;
            let dir = self.banks[pos as usize].dir.clone();
            self.loadbank(&dir);
        }
    }

    /// MiddleWare's `setprogram`: the file and name of program `program`
    /// in the bank's lower or upper half (CC 32). `None` past the last
    /// slot; an empty slot gives an empty file name, which loads a part
    /// with Zyn's defaults.
    pub fn program(&self, program: i32) -> Option<(&str, &str)> {
        let slot = program + 128 * self.bank_lsb as i32;
        if slot < 0 || slot as usize >= BANK_SIZE {
            return None;
        }
        let ins = &self.ins[slot as usize];
        Some((&ins.filename, &ins.name))
    }

    fn scanrootdir(&mut self, rootdir: &str) {
        let mut rootdir = rootdir.to_string();
        expanddirname(&mut rootdir);
        if !Path::new(&rootdir).is_dir() {
            return;
        }
        let Ok(entries) = std::fs::read_dir(&rootdir) else {
            return;
        };
        for entry in entries.flatten() {
            let Some(dirname) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if dirname.is_empty() || dirname.starts_with('.') {
                continue;
            }
            // As Zyn writes it: a root without a trailing '/' runs into the
            // folder's name and finds nothing.
            let dir = format!("{rootdir}{dirname}/");
            if !Path::new(&dir).is_dir() {
                continue;
            }
            let Ok(sub) = std::fs::read_dir(&dir) else {
                continue;
            };
            let isbank = sub.flatten().any(|s| {
                !s.path().is_dir()
                    && s.file_name()
                        .to_str()
                        .is_some_and(|f| f.contains(INSTRUMENT_EXTENSION) || f.contains(FORCE_BANK_DIR_FILE))
            });
            if isbank {
                self.banks.push(BankEntry { dir, name: dirname });
            }
        }
    }

    fn clearbank(&mut self) {
        for i in &mut self.ins {
            *i = Ins::default();
        }
        self.bankfiletitle.clear();
        self.dirname.clear();
    }

    fn addtobank(&mut self, mut pos: i32, filename: &str, name: &str) -> i32 {
        if pos >= 0 && (pos as usize) < BANK_SIZE {
            if !self.ins[pos as usize].filename.is_empty() {
                pos = -1; // force it to find a new free position
            }
        } else if pos >= BANK_SIZE as i32 {
            pos = -1;
        }

        if pos < 0 {
            // find a free position
            if let Some(i) = (0..BANK_SIZE).rev().find(|&i| self.ins[i].filename.is_empty()) {
                pos = i as i32;
            }
        }
        if pos < 0 {
            return -1; // the bank is full
        }

        let ins = &mut self.ins[pos as usize];
        ins.name = name.to_string();
        ins.filename = format!("{}{}", self.dirname, filename);
        0
    }
}

/// `expanddirname`: a leading `~` is `$HOME`.
pub fn expanddirname(dirname: &mut String) {
    if dirname.starts_with('~')
        && let Ok(home) = std::env::var("HOME")
    {
        *dirname = format!("{home}{}", &dirname[1..]);
    }
}

/// `normalizedirsuffix`
pub fn normalizedirsuffix(dirname: &mut String) {
    if !dirname.ends_with('/') && !dirname.ends_with('\\') {
        dirname.push('/');
    }
}

/// The bank settings of a Zyn configuration file
/// (`~/.zynaddsubfxXML.cfg`): the root folders and the current bank, or
/// `None` if there is no such file.
pub fn read_zyn_config(path: &Path) -> Option<(Vec<String>, String)> {
    let mut xml = XmlWrapper::new();
    xml.load_xml_file(path).ok()?;
    if !xml.enterbranch("CONFIGURATION") {
        return None;
    }
    let current = xml.getparstr("bank_current", "");
    let mut roots = vec![String::new(); MAX_BANK_ROOT_DIRS as usize];
    for (i, r) in roots.iter_mut().enumerate() {
        if xml.enterbranch_id("BANKROOT", i as i32) {
            *r = xml.getparstr("bank_root", "");
            xml.exitbranch();
        }
    }
    xml.exitbranch();
    Some((roots, current))
}

/// Zyn's default roots (`Config::init`) when its configuration names none.
pub fn default_zyn_roots() -> Vec<String> {
    ["~/banks", "./", "../banks", "banks", "/usr/share/zynaddsubfx/banks", "/usr/local/share/zynaddsubfx/banks"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}
