//! The plugin state: the slot values and the whole project.
//!
//! Layout: `FRZN`, a little-endian u32 version (1), a u32 length and that
//! many bytes of AURA's parameter blob (the sixteen slots), then the project
//! as a gzip-compressed `.xmz`. Zyn's own plugin saves the project as plain
//! XML text and lets the host keep the slot values; such a state, or any
//! `.xmz` file, loads too and leaves the slots alone.

use std::io::{Read, Write};

use crate::FerrozynParams;

const MAGIC: &[u8; 4] = b"FRZN";
const VERSION: u32 = 1;
/// Zyn's default `GzipCompression`.
const GZIP_LEVEL: u32 = 3;

pub fn save(params: &FerrozynParams) -> Vec<u8> {
    let slots = aura::encode_state(params);
    let xml = params.shared.save();

    let mut out = Vec::with_capacity(12 + slots.len() + xml.len() / 4);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    #[allow(clippy::cast_possible_truncation)]
    out.extend_from_slice(&(slots.len() as u32).to_le_bytes());
    out.extend_from_slice(&slots);
    let mut gz = flate2::write::GzEncoder::new(out, flate2::Compression::new(GZIP_LEVEL));
    gz.write_all(&xml).expect("writing to memory");
    gz.finish().expect("writing to memory")
}

pub fn load(params: &FerrozynParams, blob: &[u8]) -> bool {
    let Some(rest) = blob.strip_prefix(MAGIC) else {
        // A bare project: Zyn's plugin state or an .xmz file.
        return params.shared.load(blob);
    };
    let word = |b: &[u8], at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
    };
    let (Some(version), Some(len)) = (word(rest, 0), word(rest, 4)) else {
        return false;
    };
    if version != VERSION {
        return false;
    }
    let len = len as usize;
    let Some(slots) = rest.get(8..8 + len) else {
        return false;
    };
    let project = &rest[8 + len..];
    let mut xml = Vec::new();
    if flate2::read::GzDecoder::new(project)
        .read_to_end(&mut xml)
        .is_err()
    {
        return false;
    }
    if !params.shared.load(&xml) {
        return false;
    }
    aura::decode_state(params, slots)
}
