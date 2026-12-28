//! The preset library: the factory presets, compiled in, and the user's own
//! files.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use aura::prelude::*;

use harpulse_engine::seq::Mode;

use crate::settings::write_file;
use crate::shared::PresetInfo;
use crate::state::{Preset, read_preset, rename_preset};

pub use crate::product::{KEY as EXT, LOOK_EXT};

include!(concat!(env!("OUT_DIR"), "/presets.rs"));

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Factory(usize),
    File(PathBuf),
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub info: PresetInfo,
    pub source: Source,
    pub mode: Mode,
}

impl Entry {
    /// What a favourite is remembered by.
    pub fn key(&self) -> String {
        match &self.source {
            Source::Factory(i) => format!("factory:{}", FACTORY[*i].0),
            Source::File(p) => p.to_string_lossy().into_owned(),
        }
    }

    pub fn data(&self) -> Option<Vec<u8>> {
        match &self.source {
            Source::Factory(i) => Some(FACTORY[*i].1.as_bytes().to_vec()),
            Source::File(p) => std::fs::read(p).ok(),
        }
    }

    pub fn load(&self) -> Option<Preset> {
        read_preset(&self.data()?)
    }
}

/// The user's folder and the folders in it, then the factory presets.
pub fn scan(dir: &Path) -> Vec<Entry> {
    let mut list = Vec::new();
    collect(dir, 0, &mut list);
    list.sort_by_key(|e| e.info.name.to_lowercase());
    list.extend(FACTORY.iter().enumerate().filter_map(|(i, (_, text))| {
        let p = read_preset(text.as_bytes())?;
        Some(Entry { info: p.info, source: Source::Factory(i), mode: p.snapshot.mode })
    }));
    list
}

fn is_preset(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT))
}

fn collect(dir: &Path, depth: usize, out: &mut Vec<Entry>) {
    let Ok(items) = std::fs::read_dir(dir) else { return };
    for p in items.flatten().map(|e| e.path()) {
        // Dotted folders hold what was removed.
        if p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) || out.len() >= 5000 {
            continue;
        }
        if p.is_dir() {
            if depth < 2 {
                collect(&p, depth + 1, out);
            }
        } else if is_preset(&p)
            && let Some(preset) = std::fs::read(&p).ok().and_then(|d| read_preset(&d))
        {
            let (mut info, mode) = (preset.info, preset.snapshot.mode);
            if info.name.is_empty() {
                info.name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            }
            out.push(Entry { info, source: Source::File(p), mode });
        }
    }
}

/// A file name for a preset's name.
pub fn file_name(name: &str, ext: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    let s = s.trim_start_matches('.').trim();
    format!("{}.{ext}", if s.is_empty() { "Untitled" } else { s })
}

/// `name.ext` in `dir`, or `name 2.ext` and so on if that is taken.
pub fn free_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let first = dir.join(file_name(name, ext));
    if !first.exists() {
        return first;
    }
    (2..).map(|n| dir.join(file_name(&format!("{name} {n}"), ext))).find(|p| !p.exists()).unwrap_or(first)
}

/// Copies presets, single files or whole folders, into the library. Returns
/// how many.
pub fn import(from: &Path, dir: &Path) -> std::io::Result<usize> {
    let mut list = Vec::new();
    if from.is_dir() {
        collect(from, 0, &mut list);
    } else if let Some(p) = std::fs::read(from).ok().and_then(|d| read_preset(&d)) {
        list.push(Entry { info: p.info, source: Source::File(from.into()), mode: p.snapshot.mode });
    }
    let mut n = 0;
    for e in list {
        if let Some(d) = e.data() {
            write_file(&free_path(dir, &e.info.name, EXT), &d)?;
            n += 1;
        }
    }
    Ok(n)
}

/// Writes a copy of `e` named `name` and returns where.
pub fn copy_as(e: &Entry, name: &str, dir: &Path) -> std::io::Result<PathBuf> {
    let data = e.data().and_then(|d| rename_preset(&d, name)).ok_or(std::io::ErrorKind::InvalidData)?;
    let path = free_path(dir, name, EXT);
    write_file(&path, &data)?;
    Ok(path)
}

/// Takes a preset out of the library. Nothing is deleted: the file moves to
/// `.removed` in the preset folder.
pub fn remove(path: &Path, dir: &Path) -> std::io::Result<()> {
    let bin = dir.join(".removed");
    std::fs::create_dir_all(&bin)?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    std::fs::rename(path, free_path(&bin, &stem, EXT))
}

/// The factory presets for the host's own browser.
pub fn host_presets() -> &'static [FactoryPreset] {
    static LIST: OnceLock<Vec<FactoryPreset>> = OnceLock::new();
    LIST.get_or_init(|| {
        FACTORY
            .iter()
            .map(|(key, text)| FactoryPreset {
                key,
                name: read_preset(text.as_bytes()).map_or(key, |p| Box::leak(p.info.name.into_boxed_str())),
                state: FactoryPresetState::Blob(text.as_bytes()),
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("{EXT}-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn factory_presets_are_valid() {
        let l = scan(Path::new("/nonexistent"));
        assert_eq!(l.len(), FACTORY.len());
        let known: Vec<String> = crate::params::infos().iter().map(crate::params::key).collect();
        let mut names = std::collections::HashSet::new();
        for (file, text) in FACTORY {
            let v: serde_json::Value = serde_json::from_str(text).unwrap_or_else(|e| panic!("{file}: {e}"));
            for k in v["params"].as_object().unwrap().keys() {
                assert!(known.contains(k), "{file}: unknown parameter {k}");
            }
            assert!(names.insert(v["name"].as_str().unwrap().to_owned()), "{file}: name used twice");
            assert!(!v["description"].as_str().unwrap().is_empty(), "{file}");
        }
    }

    #[test]
    fn library_files() {
        let d = dir("library");
        let src = Entry { info: PresetInfo::default(), source: Source::Factory(0), mode: Mode::Rings };
        let a = copy_as(&src, "One / Two", &d).unwrap();
        assert_eq!(a.file_name().unwrap(), format!("One - Two.{EXT}").as_str());
        let b = copy_as(&src, "One / Two", &d).unwrap();
        assert_ne!(a, b);
        assert_eq!(scan(&d).len(), FACTORY.len() + 2);
        remove(&a, &d).unwrap();
        assert!(!a.exists());
        assert_eq!(scan(&d).len(), FACTORY.len() + 1);
        let other = dir("other");
        assert_eq!(import(&d, &other).unwrap(), 1);
        assert_eq!(import(&b, &other).unwrap(), 1);
        assert_eq!(file_name("../x", "e"), "-x.e");
    }
}
