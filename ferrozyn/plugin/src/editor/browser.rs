//! The instrument browser's side of MiddleWare (`bankPorts`, `load_xiz`,
//! `bank/save_to_slot`, `savexml`): the bank and its search database,
//! scanned on a worker thread the first time the browser is shown, and the
//! read and write modes of `ZynBank`.
//!
//! Loading goes through the loader thread as a program change does: the
//! file is queued in [`crate::programs::Programs`] and `/partN/load_xiz`
//! tells the audio thread to request it. Saving holds the master for as
//! long as the part takes to serialise (`doReadOnlyOp`).
//!
//! Differences from Zyn: "overwrite" saves to the file the part was last
//! loaded from in this browser (Zyn's `loaded_file`; a part never loaded
//! here is not saved, where Zyn writes a file named after the date into
//! the working folder), and the comments travel through the editor link,
//! which carries at most `TEXT_MAX` bytes of a string.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ferrozyn_engine::globals::NUM_MIDI_PARTS;
use ferrozyn_engine::misc::bank::Bank;
use ferrozyn_engine::misc::bank_db::{TAGS, TYPES};
use ferrozyn_engine::util::legalize_filename;
use ferrozyn_engine::xml::XmlWrapper;

use crate::engine::Shared;

/// `MAX_SEARCH`
const MAX_SEARCH: usize = 300;

#[derive(Default)]
pub struct Browser {
    bank: Arc<Mutex<Option<Bank>>>,
    ready: Arc<AtomicBool>,
    scanning: bool,
    /// Bank names and folders.
    pub banks: Vec<(String, String)>,
    pub sel_bank: Option<usize>,
    pub sel_type: Option<usize>,
    pub sel_tag: Option<usize>,
    pub search: String,
    pub write: bool,
    /// Label and value: name and file (read), name and slot (write).
    pub rows: Vec<(String, String)>,
    pub sel_row: Option<usize>,
    loaded: Vec<Option<String>>,
}

impl Browser {
    /// The browser is shown: the first time, the bank is scanned.
    pub fn shown(&mut self) {
        if !self.scanning && !self.ready.load(Ordering::Acquire) {
            self.rescan();
        }
    }

    /// `/bank/rescan`: the bank folders and the database, on a worker.
    pub fn rescan(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        self.ready.store(false, Ordering::Release);
        self.banks.clear();
        self.rows.clear();
        self.sel_bank = None;
        self.sel_row = None;
        let (bank, ready) = (Arc::clone(&self.bank), Arc::clone(&self.ready));
        let spawned = std::thread::Builder::new().name("ferrozyn-bankdb".into()).spawn(move || {
            let (roots, current) = crate::programs::bank_config();
            let mut b = Bank::new(roots, &current);
            b.scan_db();
            *bank.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(b);
            ready.store(true, Ordering::Release);
        });
        if spawned.is_err() {
            self.scanning = false;
        }
    }

    /// Every frame: true when a scan has just finished.
    pub fn poll(&mut self) -> bool {
        if !self.scanning || !self.ready.load(Ordering::Acquire) {
            return false;
        }
        self.scanning = false;
        let banks = self.lock().as_ref().map(|b| b.banks.iter().map(|e| (e.name.clone(), e.dir.clone())).collect());
        if let Some(banks) = banks {
            self.banks = banks;
        }
        self.update();
        true
    }

    pub fn scanning(&self) -> bool {
        self.scanning
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Bank>> {
        self.bank.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn bank_dir(&self) -> &str {
        self.sel_bank.and_then(|i| self.banks.get(i)).map_or("", |b| b.1.as_str())
    }

    /// `doBank`/`doSearch`/`setBank`: the rows for the selection.
    pub fn update(&mut self) {
        self.sel_row = None;
        let dir = self.bank_dir().to_string();
        let mut guard = self.bank.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(bank) = guard.as_mut() else {
            self.rows.clear();
            return;
        };
        self.rows = if self.write {
            if dir.is_empty() { Vec::new() } else { bank.blist(&dir) }
        } else {
            let query = format!(
                "{dir} {} {} {}",
                self.sel_type.map_or("", |i| TYPES[i]),
                self.sel_tag.map_or("", |i| TAGS[i]),
                self.search
            );
            let mut r = bank.search(&query);
            r.truncate(MAX_SEARCH);
            r
        };
    }

    /// Clicking a row of a column toggles it (`SelButton`).
    pub fn toggle(sel: &mut Option<usize>, i: usize) {
        *sel = if *sel == Some(i) { None } else { Some(i) };
    }

    /// `doInsSelect` in read mode: the file to load into `part`, which is
    /// remembered for "overwrite".
    pub fn load(&mut self, shared: &Shared, part: usize) -> Option<String> {
        if self.write {
            return None;
        }
        let file = self.sel_row.and_then(|i| self.rows.get(i)).map(|r| r.1.clone())?;
        if self.loaded.len() < NUM_MIDI_PARTS {
            self.loaded.resize(NUM_MIDI_PARTS, None);
        }
        if let Some(l) = self.loaded.get_mut(part) {
            *l = Some(file.clone());
        }
        shared.programs.queue_file(part, file.clone());
        Some(format!("/part{part}/load_xiz"))
    }

    /// "overwrite" (read) or "execute" (write): a message for the status
    /// line.
    pub fn write_button(&mut self, shared: &Shared, part: usize) -> String {
        if self.write { self.save_to_slot(shared, part) } else { self.overwrite(shared, part) }
    }

    /// `savexml`: the part to the file it was loaded from.
    fn overwrite(&mut self, shared: &Shared, part: usize) -> String {
        let Some(file) = self.loaded.get(part).cloned().flatten() else {
            return "Can't overwrite - no patch loaded into this part from the browser".into();
        };
        match save_part(shared, part, &file, 3) {
            Ok(()) => "overwrite current patch".into(),
            Err(_) => "Failed To Save File, please check file permissions".into(),
        }
    }

    /// `doSave` / `bank/save_to_slot`: the part into the selected slot of
    /// the selected bank, replacing what the slot held.
    fn save_to_slot(&mut self, shared: &Shared, part: usize) -> String {
        let dir = self.bank_dir().to_string();
        if dir.is_empty() {
            return "Can't save - no bank selected".into();
        }
        let Some(slot) = self.sel_row.and_then(|i| self.rows.get(i)).and_then(|r| r.1.parse::<usize>().ok()) else {
            return "Can't save - no patch slot selected".into();
        };
        let Some(name) = shared.with_master(|m| m.part.get(part).map(|p| p.Pname.clone())).flatten() else {
            return "Can't save - no engine".into();
        };
        let result = {
            let mut guard = self.lock();
            let Some(bank) = guard.as_mut() else {
                return "Can't save - the bank is still being scanned".into();
            };
            bank.loadbank(&dir);
            // `clearslot`
            if !bank.emptyslot(slot) {
                let old = bank.ins[slot].filename.clone();
                if std::path::Path::new(&old).exists() && std::fs::remove_file(&old).is_err() {
                    return "Failed To Save To Bank Slot, please check file permissions".into();
                }
            }
            let mut tmp = format!("{:04}-{}", slot + 1, name);
            tmp.truncate(200);
            let file = format!("{}/{}.xiz", bank.dirname.trim_end_matches('/'), legalize_filename(&tmp));
            save_part(shared, part, &file, 3)
        };
        let msg = match result {
            Ok(()) => format!("Save to slot {slot}"),
            Err(_) => "Failed To Save To Bank Slot, please check file permissions".into(),
        };
        // The slot list and the database change with the file.
        self.update();
        if let Some(b) = self.lock().as_mut() {
            b.scan_db();
        }
        msg
    }
}

/// `Part::saveXML`: serialised while the master is held, written after.
pub(super) fn save_part(shared: &Shared, part: usize, file: &str, gzip: u32) -> std::io::Result<()> {
    let xml = shared
        .with_master(|m| {
            m.part.get_mut(part).map(|p| {
                let mut xml = XmlWrapper::new();
                xml.beginbranch("INSTRUMENT");
                p.add2_xml_instrument(&mut xml);
                xml.endbranch();
                xml
            })
        })
        .flatten()
        .ok_or_else(|| std::io::Error::other("no part"))?;
    // `saveXML` compresses with the configured level, 3 by default.
    xml.save_xml_file(std::path::Path::new(file), gzip)
}
