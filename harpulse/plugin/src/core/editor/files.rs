//! The file dialog inside the window.

use std::path::{Path, PathBuf};

use crate::library::{EXT, LOOK_EXT};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    ExportMidi,
    ExportLook,
    ImportLook,
    ImportPresets,
    /// The preset with this file's or factory preset's contents.
    ExportPreset(Vec<u8>),
    PresetFolder,
}

impl Purpose {
    pub fn title(&self) -> &'static str {
        match self {
            Self::ExportMidi => "Save the recording as a MIDI file",
            Self::ExportLook => "Export the look",
            Self::ImportLook => "Import a look",
            Self::ImportPresets => "Import presets",
            Self::ExportPreset(_) => "Export the preset",
            Self::PresetFolder => "Where presets are kept",
        }
    }
    pub fn action(&self) -> &'static str {
        match self {
            Self::ExportMidi | Self::ExportLook | Self::ExportPreset(_) => "Save here",
            Self::ImportLook => "Import",
            Self::ImportPresets => "Import",
            Self::PresetFolder => "Use this folder",
        }
    }
    pub fn ext(&self) -> &'static str {
        match self {
            Self::ExportMidi => "mid",
            Self::ExportLook | Self::ImportLook => LOOK_EXT,
            _ => EXT,
        }
    }
    pub fn naming(&self) -> bool {
        matches!(self, Self::ExportMidi | Self::ExportLook | Self::ExportPreset(_))
    }
}

pub struct Dialog {
    pub purpose: Purpose,
    pub dir: PathBuf,
    /// Folders first, then files.
    pub rows: Vec<(PathBuf, bool)>,
    pub selected: Option<usize>,
}

impl Dialog {
    pub fn new(purpose: Purpose, dir: PathBuf) -> Self {
        let mut d = Self { purpose, dir, rows: Vec::new(), selected: None };
        // The nearest folder that exists.
        while !d.dir.is_dir() && d.dir.pop() {}
        d.read();
        d
    }

    pub fn read(&mut self) {
        self.selected = None;
        self.rows.clear();
        let Ok(items) = std::fs::read_dir(&self.dir) else { return };
        for p in items.flatten().map(|e| e.path()) {
            if name(&p).starts_with('.') {
                continue;
            }
            let folder = p.is_dir();
            if folder || p.extension().is_some_and(|e| e.eq_ignore_ascii_case(self.purpose.ext())) {
                self.rows.push((p, folder));
            }
        }
        self.rows.sort_by_key(|(p, folder)| (!folder, name(p).to_lowercase()));
    }

    pub fn go(&mut self, dir: &Path) {
        self.dir = dir.into();
        self.read();
    }

    pub fn up(&mut self) {
        if let Some(p) = self.dir.parent().map(Path::to_path_buf) {
            self.go(&p);
        }
    }
}

pub fn name(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}
