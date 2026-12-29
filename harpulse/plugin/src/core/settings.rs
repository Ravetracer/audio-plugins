//! What belongs to the person rather than to a project: the look new
//! instances start with, the preset folder, the window's size. One JSON file,
//! `settings.json`, in the plugin's folder: `$XDG_CONFIG_HOME/<name>` on Linux,
//! `%APPDATA%\<name>` on Windows, `~/Library/Application Support/<name>` on
//! macOS. Presets have a folder beside it, on Linux in `$XDG_DATA_HOME/<name>`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use serde_json::{Value, json};

use crate::shared::Look;
use crate::state::{look_from, look_json};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub look: Look,
    /// The light and the dark look the switch goes between: those last left.
    pub day: Look,
    pub night: Look,
    /// Looks of one's own, by name.
    pub looks: Vec<(String, Look)>,
    /// Where user presets are; the standard place if empty.
    pub presets: Option<PathBuf>,
    pub favourites: BTreeSet<String>,
    pub author: String,
    pub show_notes: bool,
    pub show_lines: bool,
    pub show_orbits: bool,
    pub show_tips: bool,
    pub show_keys: bool,
    /// What is under way when the transport stops still plays.
    pub tails: bool,
    /// Window size, 1 being the size it was designed at.
    pub zoom: f64,
}

/// [`Settings::tails`] as last read or changed, for the audio threads of all instances here.
static TAILS: AtomicBool = AtomicBool::new(true);

pub fn tails() -> bool {
    TAILS.load(Relaxed)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            look: Look::default(),
            day: Look::first(false),
            night: Look::first(true),
            looks: Vec::new(),
            presets: None,
            favourites: BTreeSet::new(),
            author: String::new(),
            show_notes: true,
            show_lines: true,
            show_orbits: true,
            show_tips: true,
            show_keys: true,
            tails: true,
            zoom: 1.0,
        }
    }
}

/// The person's own folder.
pub fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// The plugin's folder: the one `var` names on Linux, else `in_home` there.
fn base(var: &str, in_home: &str) -> PathBuf {
    let (var, in_home) = if cfg!(windows) {
        (Some("APPDATA"), "AppData/Roaming")
    } else if cfg!(target_os = "macos") {
        (None, "Library/Application Support")
    } else {
        (Some(var), in_home)
    };
    var.and_then(std::env::var_os)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home().map(|h| h.join(in_home)))
        .unwrap_or_else(std::env::temp_dir)
        .join(crate::product::NAME)
}

fn file() -> PathBuf {
    base("XDG_CONFIG_HOME", ".config").join("settings.json")
}

/// Where a copied pattern is, for all instances.
pub fn clipboard() -> PathBuf {
    base("XDG_CONFIG_HOME", ".config").join("copied-pattern.json")
}

pub fn default_presets() -> PathBuf {
    base("XDG_DATA_HOME", ".local/share").join("Presets")
}

impl Settings {
    pub fn presets_dir(&self) -> PathBuf {
        self.presets.clone().unwrap_or_else(default_presets)
    }

    pub fn save(&self) {
        let v = json!({
            "look": look_json(&self.look),
            "day": look_json(&self.day),
            "night": look_json(&self.night),
            "looks": self.looks.iter().map(|(n, l)| json!({ "name": n, "look": look_json(l) })).collect::<Vec<_>>(),
            "presets": self.presets.as_ref().map(|p| p.to_string_lossy()),
            "favourites": self.favourites,
            "author": self.author,
            "show-notes": self.show_notes,
            "show-lines": self.show_lines,
            "show-orbits": self.show_orbits,
            "show-tips": self.show_tips,
            "show-keys": self.show_keys,
            "tails": self.tails,
            "zoom": self.zoom,
        });
        let _ = write_file(&file(), serde_json::to_string_pretty(&v).unwrap_or_default().as_bytes());
    }
}

/// The settings as they are on disk now: another instance may have changed
/// them.
pub fn load() -> Settings {
    let s = read();
    TAILS.store(s.tails, Relaxed);
    s
}

fn read() -> Settings {
    let d = Settings::default();
    let Some(v) = std::fs::read(file()).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
        return d;
    };
    let flag = |k: &str, or: bool| v[k].as_bool().unwrap_or(or);
    Settings {
        look: look_from(&v["look"]).unwrap_or(d.look),
        day: look_from(&v["day"]).filter(|l| !l.dark()).unwrap_or(d.day),
        night: look_from(&v["night"]).filter(Look::dark).unwrap_or(d.night),
        looks: v["looks"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| Some((x["name"].as_str()?.to_owned(), look_from(&x["look"])?))).collect())
            .unwrap_or_default(),
        presets: v["presets"].as_str().filter(|s| !s.is_empty()).map(PathBuf::from),
        favourites: v["favourites"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str().map(Into::into)).collect())
            .unwrap_or_default(),
        author: v["author"].as_str().unwrap_or_default().into(),
        show_notes: flag("show-notes", d.show_notes),
        show_lines: flag("show-lines", d.show_lines),
        show_orbits: flag("show-orbits", d.show_orbits),
        show_tips: flag("show-tips", d.show_tips),
        show_keys: flag("show-keys", d.show_keys),
        tails: flag("tails", d.tails),
        zoom: v["zoom"].as_f64().filter(|z| z.is_finite()).unwrap_or(d.zoom).clamp(0.6, 3.0),
    }
}

impl Settings {
    /// The other side of the light switch, from `now`. New instances start
    /// there too, and the way back leads to `now`.
    pub fn switch(&mut self, now: Look) -> Look {
        let to = if now.dark() {
            self.night = now;
            self.day
        } else {
            self.day = now;
            self.night
        };
        self.look = to;
        to
    }

    /// Keeps a look under a name of its own; `None` if there is no room.
    pub fn keep(&mut self, l: Look) -> Option<String> {
        if self.looks.len() >= MAX_LOOKS {
            return None;
        }
        let name = (1..).map(|n| format!("Mine {n}")).find(|n| self.looks.iter().all(|k| k.0 != *n))?;
        self.looks.push((name.clone(), l));
        Some(name)
    }
}

/// How many looks of one's own there is room for.
pub const MAX_LOOKS: usize = 7;

/// Changes the settings on disk and returns them.
pub fn edit(f: impl FnOnce(&mut Settings)) -> Settings {
    let mut s = load();
    f(&mut s);
    TAILS.store(s.tails, Relaxed);
    s.save();
    s
}

/// Writes a file through a temporary one beside it, so that a crash leaves
/// the old one rather than half of the new one.
pub fn write_file(path: &Path, data: &[u8]) -> std::io::Result<()> {
    static N: AtomicU32 = AtomicU32::new(0);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}-{}.tmp", std::process::id(), N.fetch_add(1, Relaxed)));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_switch_goes_there_and_back() {
        let mut s = Settings::default();
        assert!(!s.day.dark() && s.night.dark());
        // A look of one's own is still there after a look at the other side.
        let mine = Look { back: 0xFF_FFF0, main: 0x10_1010, inner: 1, outer: 2 };
        let night = s.switch(mine);
        assert!(night.dark() && s.look == night);
        assert_eq!(s.switch(night), mine);
    }

    #[test]
    fn kept_looks_have_names_of_their_own() {
        let mut s = Settings::default();
        let names: Vec<_> = (0..MAX_LOOKS).filter_map(|_| s.keep(Look::default())).collect();
        assert_eq!((names.len(), names[0].as_str(), s.keep(Look::default())), (MAX_LOOKS, "Mine 1", None));
        s.looks.remove(2);
        assert_eq!(s.keep(Look::default()).as_deref(), Some("Mine 3"));
    }
}
