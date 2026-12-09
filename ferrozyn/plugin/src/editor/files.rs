//! The FILE menu (`MainMenu#file_sel`) and its file selector
//! (`FileSelector`, `FileBrowser`), with what MiddleWare does for each
//! entry (`load_xiz`, `save_xmz`, `load_xsz`, `save_xlz`, `reset_master`).
//!
//! The selector keeps one path string as Zest does: the folder up to the
//! last separator, then the file name being typed or picked. Folders and
//! files are listed from the folder part (`file_list_dirs`, with "..",
//! and `file_list_files`, filtered by the entry's pattern).

use std::path::Path;
use std::sync::Arc;

use ferrozyn_engine::misc::master::Master;
use ferrozyn_engine::misc::microtonal::{KbmInfo, Microtonal, SclInfo};
use ferrozyn_engine::ports::lookup_meta;
use ferrozyn_engine::xml::XmlWrapper;

use crate::engine::Shared;

/// The FILE menu's entries, in the menu's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    LoadInstrument,
    SaveInstrument,
    LoadMaster,
    SaveMaster,
    LoadMicrotonal,
    SaveMicrotonal,
    LoadBindings,
    SaveBindings,
    ClearMaster,
    ClearInstrument,
    SetupRecord,
    /// The part screen's "import .scl" / "import .kbm" (`ZynTuning`).
    ImportScl,
    ImportKbm,
}

impl Entry {
    pub fn from_index(i: i32) -> Option<Self> {
        use Entry::*;
        [
            LoadInstrument,
            SaveInstrument,
            LoadMaster,
            SaveMaster,
            LoadMicrotonal,
            SaveMicrotonal,
            LoadBindings,
            SaveBindings,
            ClearMaster,
            ClearInstrument,
            SetupRecord,
            ImportScl,
            ImportKbm,
        ]
        .get(usize::try_from(i).ok()?)
        .copied()
    }

    pub fn title(self) -> &'static str {
        use Entry::*;
        match self {
            LoadInstrument => "load instrument",
            SaveInstrument => "save instrument",
            LoadMaster => "load master",
            SaveMaster => "save master",
            LoadMicrotonal => "load microtonal",
            SaveMicrotonal => "save microtonal",
            LoadBindings => "load midi bindings",
            SaveBindings => "save midi bindings",
            ClearMaster => "clear master",
            ClearInstrument => "clear instrument",
            SetupRecord => "setup record",
            ImportScl => "Loading .scl",
            ImportKbm => "Loading .kbm",
        }
    }

    /// `wid.ext`: appended to the path on Enter unless it ends with it.
    fn ext(self) -> Option<&'static str> {
        match self {
            Entry::SaveInstrument => Some(".xiz"),
            Entry::SaveMaster => Some(".xmz"),
            Entry::SetupRecord => Some(".wav"),
            _ => None,
        }
    }

    /// `wid.pat`: the files listed (a regular expression in Zest, always
    /// "any character, then the extension").
    fn pattern(self) -> Option<&'static str> {
        match self {
            Entry::LoadInstrument => Some("xiz"),
            Entry::LoadMaster => Some("xmz"),
            Entry::LoadMicrotonal | Entry::SaveMicrotonal => Some("xsz"),
            Entry::LoadBindings | Entry::SaveBindings => Some("xlz"),
            Entry::ImportScl => Some("scl"),
            Entry::ImportKbm => Some("kbm"),
            _ => None,
        }
    }

    /// Whether the entry opens the selector (the clears act at once).
    pub fn selects(self) -> bool {
        !matches!(self, Entry::ClearMaster | Entry::ClearInstrument)
    }
}

fn is_sep(c: char) -> bool {
    c == '/' || (cfg!(windows) && c == '\\')
}

const SEP: char = if cfg!(windows) { '\\' } else { '/' };

/// The selector's state (`FileBrowser`); `None` while closed.
pub struct Selector {
    pub entry: Entry,
    pub path: String,
    pub dirs: Vec<String>,
    pub files: Vec<String>,
}

/// `$current_dir`: the folder the next selector starts in.
#[derive(Default)]
pub struct Files {
    pub open: Option<Selector>,
    current_dir: Option<String>,
    /// `/config/favorites` (kept for the session; the plugin has no
    /// config file).
    pub favorites: Vec<String>,
}

/// `file_home_dir`: `$PWD`, `$HOME`, ... or "/", with a separator.
fn home_dir() -> String {
    let mut home = ["PWD", "HOME", "USERPROFILE", "HOMEPATH"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "/".into());
    if !home.ends_with(is_sep) {
        home.push(SEP);
    }
    home
}

/// `getFiles`: the names in `folder` that are (or are not) folders,
/// sorted; folders get "..". Nothing if the folder cannot be read.
fn list(folder: &str, dirs: bool) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(if folder.is_empty() { "." } else { folder }) else {
        return Vec::new();
    };
    let mut out: Vec<String> = rd
        .filter_map(Result::ok)
        .filter(|e| std::fs::metadata(e.path()).is_ok_and(|m| m.is_dir()) == dirs)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    if dirs {
        out.push("..".into());
    }
    out.sort();
    out
}

/// `search_path`: the path without the partial file name.
fn search_path(path: &str) -> &str {
    path.rfind(is_sep).map_or("", |i| &path[..=i])
}

impl Files {
    /// `file_select`: opens the selector for `entry`.
    pub fn open(&mut self, entry: Entry) {
        let path = self.current_dir.clone().unwrap_or_else(home_dir);
        let mut sel = Selector { entry, path, dirs: Vec::new(), files: Vec::new() };
        sel.refresh();
        self.open = Some(sel);
    }

    /// `change_dir_rel`: into a listed folder, or up with "..".
    pub fn pick_dir(&mut self, i: usize) {
        let Some(sel) = self.open.as_mut() else { return };
        let Some(name) = sel.dirs.get(i).cloned() else { return };
        let mut dir = search_path(&sel.path).to_owned();
        if name == ".." {
            // `updir`: drop the last folder, never the root.
            let trimmed = dir.trim_end_matches(is_sep);
            if let Some(j) = trimmed.rfind(is_sep) {
                dir.truncate(j + 1);
            }
        } else {
            dir.push_str(&name);
            dir.push(SEP);
        }
        sel.path = dir.clone();
        self.current_dir = Some(dir);
        sel.refresh();
    }

    /// `change_dir_abs` (a favourite).
    pub fn pick_favorite(&mut self, i: usize) {
        let Some(dir) = self.favorites.get(i).cloned() else { return };
        if let Some(sel) = self.open.as_mut() {
            sel.path = dir.clone();
            sel.refresh();
        }
        self.current_dir = Some(dir);
    }

    /// `add-favorite` with the path line.
    pub fn add_favorite(&mut self) {
        if let Some(sel) = &self.open
            && !self.favorites.contains(&sel.path)
        {
            self.favorites.push(sel.path.clone());
        }
    }

    /// `change_file`: the picked file becomes the partial name.
    pub fn pick_file(&mut self, i: usize) {
        let Some(sel) = self.open.as_mut() else { return };
        let Some(name) = sel.files.get(i).cloned() else { return };
        sel.path = format!("{}{name}", search_path(&sel.path));
    }

    /// Typing into the path line (`add_char`, `del_char`).
    pub fn edit(&mut self, text: &str) {
        let Some(sel) = self.open.as_mut() else { return };
        let old = search_path(&sel.path).to_owned();
        sel.path = text.to_owned();
        if search_path(&sel.path) != old {
            sel.refresh();
        }
    }

    /// `whenEnter`: the path with the entry's extension, closing the
    /// selector.
    pub fn enter(&mut self) -> Option<(Entry, String)> {
        let sel = self.open.take()?;
        let mut path = sel.path;
        if let Some(ext) = sel.entry.ext()
            && !path.ends_with(ext)
        {
            path.push_str(ext);
        }
        Some((sel.entry, path))
    }
}

impl Selector {
    fn refresh(&mut self) {
        let folder = search_path(&self.path).to_owned();
        self.dirs = list(&folder, true);
        let pat = self.entry.pattern();
        self.files = list(&folder, false)
            .into_iter()
            .filter(|f| pat.is_none_or(|p| f.char_indices().skip(1).any(|(i, _)| f[i..].starts_with(p))))
            .collect();
    }

    /// The entry's title (`windowTitle`).
    pub fn title(&self) -> &'static str {
        self.entry.title()
    }
}

/// What the editor does after an entry ran.
pub struct Outcome {
    /// For the status line.
    pub message: String,
    /// An action for the engine (`/partN/load_xiz`).
    pub action: Option<String>,
    /// The view goes back to part 0's ADD global ("clear master") or this
    /// part's ("clear instrument").
    pub reset_view: bool,
}

impl Outcome {
    fn msg(message: impl Into<String>) -> Self {
        Outcome { message: message.into(), action: None, reset_view: false }
    }
}

/// `file_value` / `file_sel`: runs `entry` on `path` for `part`, with the
/// settings' gzip level and full-save flag.
pub fn run(shared: &Arc<Shared>, entry: Entry, path: &str, part: usize, gzip: u32, full_xml: bool) -> Outcome {
    let file = Path::new(path);
    let failed = |what: &str, e: &dyn std::fmt::Display| Outcome::msg(format!("Error: Could not {what} ({e})"));
    match entry {
        Entry::LoadInstrument => {
            shared.programs.queue_file(part, path.to_owned());
            Outcome { message: format!("Loading {path}"), action: Some(format!("/part{part}/load_xiz")), reset_view: false }
        }
        Entry::SaveInstrument => match super::browser::save_part(shared, part, path, gzip) {
            Ok(()) => Outcome::msg(format!("Saved {path}")),
            Err(e) => failed("save the instrument", &e),
        },
        Entry::LoadMaster => match std::fs::read(file) {
            Ok(bytes) if shared.load(&bytes) => {
                shared.with_master(|m| m.SaveFullXml = full_xml);
                Outcome::msg(format!("Loaded {path}"))
            }
            Ok(_) => Outcome::msg("Error: Could not load the master"),
            Err(e) => failed("load the master", &e),
        },
        Entry::SaveMaster => {
            let r = shared.with_master(|m| {
                m.SaveFullXml = full_xml;
                m.save_xml(file, gzip)
            });
            match r {
                Some(Ok(())) => Outcome::msg(format!("Saved {path}")),
                Some(Err(e)) => failed("save the master", &e),
                None => Outcome::msg("Error: no master"),
            }
        }
        Entry::LoadMicrotonal => {
            let mut micro = Microtonal::new();
            if micro.load_xml(file) != 0 {
                return Outcome::msg("Error: Could not load the xsz file.");
            }
            shared.with_master(|m| m.microtonal.paste(&micro));
            Outcome::msg(format!("Loaded {path}"))
        }
        Entry::SaveMicrotonal => match shared.with_master(|m| m.microtonal.save_xml(file, gzip)) {
            Some(Ok(())) => Outcome::msg(format!("Saved {path}")),
            _ => Outcome::msg("Error: Could not save the xsz file."),
        },
        Entry::LoadBindings => {
            let mut xml = XmlWrapper::new();
            if let Err(e) = xml.load_xml_file(file) {
                return failed("load the bindings", &format!("{e:?}"));
            }
            shared.with_master(|m| m.automate.getfrom_xml(&mut xml, &lookup_meta::<Master>));
            Outcome::msg(format!("Loaded {path}"))
        }
        Entry::SaveBindings => {
            let xml = shared.with_master(|m| {
                let mut xml = XmlWrapper::new();
                m.automate.add2_xml(&mut xml);
                xml
            });
            match xml.map(|x| x.save_xml_file(file, gzip)) {
                Some(Ok(())) => Outcome::msg(format!("Saved {path}")),
                Some(Err(e)) => failed("save the bindings", &e),
                None => Outcome::msg("Error: no master"),
            }
        }
        Entry::ClearMaster => {
            shared.reset();
            Outcome { message: "Master cleared".into(), action: None, reset_view: true }
        }
        Entry::ClearInstrument => {
            // Zyn's `/partN/clear` is a stub; this does what the FLTK
            // interface's "clear" did.
            shared.with_master(|m| {
                if let Some(p) = m.part.get_mut(part) {
                    p.all_notes_off();
                    p.defaultsinstrument();
                    p.applyparameters();
                }
            });
            Outcome { message: "Instrument cleared".into(), action: None, reset_view: true }
        }
        Entry::SetupRecord => Outcome::msg("The recorder is not available in the plugin"),
        Entry::ImportScl => {
            let mut scl = SclInfo::default();
            if Microtonal::loadscl(&mut scl, file) != 0 {
                return Outcome::msg("Error: Could not load the scl file.");
            }
            shared.with_master(|m| m.microtonal.paste_scl(&scl));
            Outcome::msg(format!("Loaded {path}"))
        }
        Entry::ImportKbm => {
            let mut kbm = KbmInfo::default();
            if Microtonal::loadkbm(&mut kbm, file) != 0 {
                return Outcome::msg("Error: Could not load the kbm file.");
            }
            shared.with_master(|m| m.microtonal.paste_kbm(&kbm));
            Outcome::msg(format!("Loaded {path}"))
        }
    }
}

/// `/microtonal/tunings` and `/microtonal/mapping` written (`ZynTuning`'s
/// text boxes send every keystroke): the error message Zyn alerts with,
/// if any. Text this long does not fit the link, so the master is held.
pub fn set_microtonal(shared: &Shared, tunings: bool, text: &str) -> Option<&'static str> {
    let err = shared.with_master(|m| {
        if tunings {
            m.microtonal.texttotunings(text)
        } else {
            m.microtonal.texttomapping(text);
            -1
        }
    })?;
    match err {
        -2 => Some("Parse Error: The input is empty."),
        e if e >= 0 => Some(
            "Parse Error: The input may contain only numbers (like 232.59) or divisions (like 121/64).",
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(search_path("/foo/bar/blam/testa"), "/foo/bar/blam/");
        assert_eq!(search_path("/foo/bar/"), "/foo/bar/");
        assert_eq!(search_path("abc"), "");
        let mut f = Files {
            open: Some(Selector { entry: Entry::SaveMaster, path: "/foo/bar/x".into(), dirs: vec!["..".into()], files: vec![] }),
            ..Default::default()
        };
        // A folder that cannot be read lists nothing, not even "..".
        let up = |f: &mut Files| {
            f.open.as_mut().unwrap().dirs = vec!["..".into()];
            f.pick_dir(0);
            f.open.as_ref().unwrap().path.clone()
        };
        assert_eq!(up(&mut f), "/foo/");
        assert_eq!(up(&mut f), "/");
        assert_eq!(up(&mut f), "/");
        f.edit("/tmp/song");
        assert_eq!(f.enter().unwrap().1, "/tmp/song.xmz");
    }
}
