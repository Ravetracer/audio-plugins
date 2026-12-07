//! `Microtonal` (`Misc/Microtonal.*`): tuning settings, Scala `.scl`/`.kbm`
//! loading and the note-to-frequency mapping.
//!
//! The text conversions work on bytes the way the C code does: a `char` is
//! signed, so every byte from 0x80 up ends a line or a name just like a
//! control character. `sscanf` is emulated where the result depends on it
//! (see [`scan_int`], [`scan_float`]).

use std::path::Path;

use crate::xml::XmlWrapper;

pub const MAX_OCTAVE_SIZE: usize = 128;
pub const MICROTONAL_MAX_NAME_LEN: usize = 120;
const MAX_LINE_SIZE: usize = 80;

/// `OctaveTuning`: one degree of the scale.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OctaveTuning {
    /// 1 for cents or 2 for division
    pub r#type: u8,
    /// the tuning in log2 (1/12 for a halftone, 1 for an octave)
    pub tuning_log2: f32,
    /// the tuning is x1/x2 (cents: x1.x2)
    pub x1: u32,
    pub x2: u32,
}

/// `SclInfo`: a loaded `.scl` file.
#[derive(Clone, Debug)]
pub struct SclInfo {
    pub Pname: String,
    pub Pcomment: String,
    pub octavesize: u8,
    pub octave: [OctaveTuning; MAX_OCTAVE_SIZE],
}

impl Default for SclInfo {
    fn default() -> Self {
        SclInfo {
            Pname: String::new(),
            Pcomment: String::new(),
            octavesize: 0,
            octave: [OctaveTuning::default(); MAX_OCTAVE_SIZE],
        }
    }
}

/// `KbmInfo`: a loaded `.kbm` file.
///
/// The C++ allocates it with `new KbmInfo` and leaves the mapping entries a
/// file does not set uninitialised; here they start at 0.
#[derive(Clone, Debug)]
pub struct KbmInfo {
    pub Pmapsize: u8,
    pub Pfirstkey: u8,
    pub Plastkey: u8,
    pub Pmiddlenote: u8,
    pub PAnote: u8,
    pub PAfreq: f32,
    pub Pmappingenabled: u8,
    pub Pmapping: [i16; 128],
}

impl Default for KbmInfo {
    fn default() -> Self {
        KbmInfo {
            Pmapsize: 0,
            Pfirstkey: 0,
            Plastkey: 0,
            Pmiddlenote: 0,
            PAnote: 0,
            PAfreq: 0.0,
            Pmappingenabled: 0,
            Pmapping: [0; 128],
        }
    }
}

#[derive(Clone, Debug)]
pub struct Microtonal {
    /// if the keys are inverted (the pitch is lower to the right)
    pub Pinvertupdown: bool,
    /// the central key of the inversion
    pub Pinvertupdowncenter: u8,
    /// false for 12 key temperate scale, true for microtonal
    pub Penabled: bool,
    /// the note of the "A" key
    pub PAnote: u8,
    /// the frequency of the "A" note
    pub PAfreq: f32,
    /// if the scale is "tuned" to a note, you can tune to another note
    pub Pscaleshift: u8,
    /// first and last key (to retune)
    pub Pfirstkey: u8,
    pub Plastkey: u8,
    /// the middle note where scale degree 0 is mapped to
    pub Pmiddlenote: u8,
    /// map size
    pub Pmapsize: u8,
    /// mapping on/off
    pub Pmappingenabled: bool,
    /// mapping (keys)
    pub Pmapping: [i16; 128],
    /// fine detune applied to all notes
    pub Pglobalfinedetune: u8,
    /// name of the tuning (at most 119 bytes)
    pub Pname: String,
    /// comment about the tuning (at most 119 bytes)
    pub Pcomment: String,

    pub octavesize: u8,
    pub octave: [OctaveTuning; MAX_OCTAVE_SIZE],
}

impl Default for Microtonal {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for Microtonal {
    /// `operator==`: floats within 0.0001, the degrees up to the octave
    /// size only.
    fn eq(&self, micro: &Self) -> bool {
        let feq = |a: f32, b: f32| (a < b + 0.0001) && (a > b - 0.0001);
        if self.Pinvertupdown != micro.Pinvertupdown
            || self.Pinvertupdowncenter != micro.Pinvertupdowncenter
            || self.octavesize != micro.octavesize
            || self.Penabled != micro.Penabled
            || self.PAnote != micro.PAnote
            || !feq(self.PAfreq, micro.PAfreq)
            || self.Pscaleshift != micro.Pscaleshift
            || self.Pfirstkey != micro.Pfirstkey
            || self.Plastkey != micro.Plastkey
            || self.Pmiddlenote != micro.Pmiddlenote
            || self.Pmapsize != micro.Pmapsize
            || self.Pmappingenabled != micro.Pmappingenabled
            || self.Pmapping != micro.Pmapping
        {
            return false;
        }
        for i in 0..(self.octavesize as usize).min(MAX_OCTAVE_SIZE) {
            let (a, b) = (&self.octave[i], &micro.octave[i]);
            if !feq(a.tuning_log2, b.tuning_log2) || a.r#type != b.r#type || a.x1 != b.x1 || a.x2 != b.x2
            {
                return false;
            }
        }
        self.Pname == micro.Pname
            && self.Pcomment == micro.Pcomment
            && self.Pglobalfinedetune == micro.Pglobalfinedetune
    }
}

/// `snprintf(buf, MICROTONAL_MAX_NAME_LEN, "%s", s)`: at most 119 bytes.
fn clip_name(s: &str) -> String {
    let bytes = s.as_bytes();
    let n = bytes.len().min(MICROTONAL_MAX_NAME_LEN - 1);
    String::from_utf8_lossy(&bytes[..n]).into_owned()
}

#[inline]
fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// The bytes of a C string: up to the first NUL.
fn c_str(s: &[u8]) -> &[u8] {
    match s.iter().position(|&c| c == 0) {
        Some(n) => &s[..n],
        None => s,
    }
}

/// `sscanf(s, "%d", &x)` from position `pos`: returns the scanf result
/// (-1 at the end of input, 0 for no match, 1 for a match), the value and
/// the position after it.
pub fn scan_int(s: &[u8], pos: usize) -> (i32, i32, usize) {
    let mut p = pos;
    while p < s.len() && is_space(s[p]) {
        p += 1;
    }
    if p >= s.len() {
        return (-1, 0, p);
    }
    let start = p;
    let mut neg = false;
    if s[p] == b'+' || s[p] == b'-' {
        neg = s[p] == b'-';
        p += 1;
    }
    let digits = p;
    let mut v: i64 = 0;
    while p < s.len() && s[p].is_ascii_digit() {
        v = (v * 10 + (s[p] - b'0') as i64).min(i64::MAX / 20);
        p += 1;
    }
    if p == digits {
        return (0, 0, start);
    }
    // strtol saturates at the long range; the store to int truncates
    let v = if neg { -v } else { v };
    (1, v as i32, p)
}

/// `sscanf(s, "%f", &x)`: as [`scan_int`], for a decimal float (with
/// optional exponent), `inf` or `nan`.
pub fn scan_float(s: &[u8]) -> (i32, f32) {
    let mut p = 0;
    while p < s.len() && is_space(s[p]) {
        p += 1;
    }
    if p >= s.len() {
        return (-1, 0.0);
    }
    let start = p;
    if s[p] == b'+' || s[p] == b'-' {
        p += 1;
    }
    let lower: Vec<u8> = s[p..].iter().take(8).map(|c| c.to_ascii_lowercase()).collect();
    if lower.starts_with(b"inf") || lower.starts_with(b"nan") {
        let text = std::str::from_utf8(&s[start..p + 3]).unwrap_or("nan");
        return (1, text.parse::<f32>().unwrap_or(f32::NAN));
    }
    let mantissa = p;
    while p < s.len() && s[p].is_ascii_digit() {
        p += 1;
    }
    let mut ndigits = p - mantissa;
    if p < s.len() && s[p] == b'.' {
        p += 1;
        let f = p;
        while p < s.len() && s[p].is_ascii_digit() {
            p += 1;
        }
        ndigits += p - f;
    }
    if ndigits == 0 {
        return (0, 0.0);
    }
    if p < s.len() && (s[p] == b'e' || s[p] == b'E') {
        let mut q = p + 1;
        if q < s.len() && (s[q] == b'+' || s[q] == b'-') {
            q += 1;
        }
        let e = q;
        while q < s.len() && s[q].is_ascii_digit() {
            q += 1;
        }
        if q > e {
            p = q;
        }
    }
    let mut text = String::from_utf8_lossy(&s[start..p]).into_owned();
    if text.ends_with('.') {
        text.push('0');
    }
    if text.starts_with('.') || text.starts_with("-.") || text.starts_with("+.") {
        text = text.replacen('.', "0.", 1);
    }
    (1, text.parse::<f32>().unwrap_or(0.0))
}

/// `sscanf(s, "%d/%d", &a, &b)`: the number of values assigned, -1 at the
/// end of input.
fn scan_ratio(s: &[u8], a: &mut i32, b: &mut i32) -> i32 {
    let (r, v, p) = scan_int(s, 0);
    if r != 1 {
        return r;
    }
    *a = v;
    if p >= s.len() || s[p] != b'/' {
        return 1;
    }
    let (r, v, _) = scan_int(s, p + 1);
    if r != 1 {
        return 1;
    }
    *b = v;
    2
}

fn contains(hay: &[u8], needle: u8) -> bool {
    hay.contains(&needle)
}

/// Splits `text` into the lines the C loops read: at most 80 bytes, ended
/// by any byte below 0x20 as a signed char (so also by every byte >= 0x80).
/// Calls `f` with each non-empty line; stops when `f` returns false.
fn for_each_line(text: &[u8], mut f: impl FnMut(&[u8]) -> bool) {
    let text = c_str(text);
    let len = text.len();
    let mut k = 0usize;
    let mut lin = [0u8; MAX_LINE_SIZE + 1];
    while k < len {
        let mut i = 0;
        while i < MAX_LINE_SIZE {
            lin[i] = if k < len { text[k] } else { 0 };
            k += 1;
            if (lin[i] as i8) < 0x20 {
                break;
            }
            i += 1;
        }
        lin[i] = 0;
        let line = c_str(&lin[..i]);
        if line.is_empty() {
            continue;
        }
        if !f(line) {
            break;
        }
    }
}

impl Microtonal {
    /// `Microtonal(gzip_compression)`: the compression only matters for
    /// [`save_xml`](Self::save_xml), which takes it as an argument.
    pub fn new() -> Self {
        let mut m = Microtonal {
            Pinvertupdown: false,
            Pinvertupdowncenter: 0,
            Penabled: false,
            PAnote: 0,
            PAfreq: 0.0,
            Pscaleshift: 0,
            Pfirstkey: 0,
            Plastkey: 0,
            Pmiddlenote: 0,
            Pmapsize: 0,
            Pmappingenabled: false,
            Pmapping: [0; 128],
            Pglobalfinedetune: 0,
            Pname: String::new(),
            Pcomment: String::new(),
            octavesize: 0,
            octave: [OctaveTuning::default(); MAX_OCTAVE_SIZE],
        };
        m.defaults();
        m
    }

    pub fn defaults(&mut self) {
        self.Pinvertupdown = false;
        self.Pinvertupdowncenter = 60;
        self.octavesize = 12;
        self.Penabled = false;
        self.PAnote = 69;
        self.PAfreq = 440.0;
        self.Pscaleshift = 64;

        self.Pfirstkey = 0;
        self.Plastkey = 127;
        self.Pmiddlenote = 60;
        self.Pmapsize = 12;
        self.Pmappingenabled = false;

        for (i, m) in self.Pmapping.iter_mut().enumerate() {
            *m = i as i16;
        }

        let os = self.octavesize as usize;
        for (i, o) in self.octave.iter_mut().enumerate() {
            o.tuning_log2 = (i % os + 1) as f32 * (1.0 / 12.0);
            o.r#type = 1;
            o.x1 = ((i % os + 1) * 100) as u32;
            o.x2 = 0;
        }
        self.octave[11].r#type = 2;
        self.octave[11].x1 = 2;
        self.octave[11].x2 = 1;
        self.Pname = "12tET".to_string();
        self.Pcomment = "Equal Temperament 12 notes per octave".to_string();
        self.Pglobalfinedetune = 64;
    }

    /// The current octave size.
    pub fn getoctavesize(&self) -> u8 {
        if self.Penabled { self.octavesize } else { 12 }
    }

    /// `octave[i].tuning_log2`. The C++ indexes without checks; indices
    /// outside the table only arise from inconsistent mappings (undefined
    /// behaviour there) and read 0 here.
    #[inline]
    fn oct(&self, i: i32) -> f32 {
        if (0..MAX_OCTAVE_SIZE as i32).contains(&i) { self.octave[i as usize].tuning_log2 } else { 0.0 }
    }

    /// Updates the log2 frequency of a note (`note_log2_freq` is the MIDI
    /// note / 12 on entry). Returns false for an unmapped key.
    pub fn updatenotefreq_log2(&self, note_log2_freq: &mut f32, keyshift: i32) -> bool {
        // note_t is uint8_t
        let mut note: u8 = ((12.0 * *note_log2_freq).round() as i32) as u8;
        let mut freq_log2 = *note_log2_freq;

        // var=(a+b*100)%b is used throughout instead of a%b, which gives
        // unwanted results for a<0; the same goes for the divisions.

        if self.Pinvertupdown && (!self.Pmappingenabled || !self.Penabled) {
            note = (self.Pinvertupdowncenter as i32 * 2 - note as i32) as u8;
            freq_log2 = self.Pinvertupdowncenter as f32 * (2.0f32 * (1.0 / 12.0)) - freq_log2;
        }

        // global fine detune, -64.0 .. 63.0 cents
        let globalfinedetunerap_log2 = (self.Pglobalfinedetune as f32 - 64.0) * (1.0 / 1200.0);

        if !self.Penabled {
            // 12tET
            freq_log2 += (keyshift - self.PAnote as i32) as f32 * (1.0 / 12.0);
        } else {
            // Microtonal
            let os = self.octavesize as i32;
            if os == 0 {
                // the C++ divides by zero here
                return false;
            }
            let scaleshift = (self.Pscaleshift as i32 - 64 + os * 100) % os;

            // the keyshift
            let rap_keyshift_log2 = if keyshift != 0 {
                let kskey = (keyshift + os * 100) % os;
                let ksoct = (keyshift + os * 100) / os - 100;
                (if kskey == 0 { 0.0 } else { self.oct(kskey - 1) }) + self.oct(os - 1) * ksoct as f32
            } else {
                0.0
            };

            if self.Pmappingenabled {
                if note < self.Pfirstkey || note > self.Plastkey {
                    return false;
                }
                let mapsize = self.Pmapsize as i32;
                if mapsize == 0 {
                    // the C++ divides by zero here
                    return false;
                }
                let map = |i: i32| -> i32 {
                    if (0..128).contains(&i) { self.Pmapping[i as usize] as i32 } else { 0 }
                };

                // how many mapped keys are from the middle note to the
                // reference note, and the ratio between their frequencies
                let mut tmp = self.PAnote as i32 - self.Pmiddlenote as i32;
                let minus = tmp < 0;
                if minus {
                    tmp = -tmp;
                }

                let mut deltanote = 0;
                for i in 0..tmp {
                    if map(i % mapsize) >= 0 {
                        deltanote += 1;
                    }
                }

                let mut rap_anote_middlenote_log2 = if deltanote == 0 {
                    0.0
                } else {
                    self.oct((deltanote - 1) % os) + self.oct(os - 1) * ((deltanote - 1) / os) as f32
                };
                if minus {
                    rap_anote_middlenote_log2 = -rap_anote_middlenote_log2;
                }

                // convert from note (midi) to degree (note from the tuning)
                let mut degoct =
                    (note as i32 - self.Pmiddlenote as i32 + mapsize * 200) / mapsize - 200;
                let mut degkey = (note as i32 - self.Pmiddlenote as i32 + mapsize * 100) % mapsize;
                degkey = map(degkey);

                // check if the key is not mapped
                if degkey < 0 {
                    return false;
                }

                // invert the keyboard upside-down if asked for
                // TODO (Zyn): do it the right way by using Pinvertupdowncenter
                if self.Pinvertupdown {
                    degkey = os - degkey - 1;
                    degoct = -degoct;
                }

                degkey += scaleshift;
                degoct += degkey / os;
                degkey %= os;

                // the log2 frequency of the note
                freq_log2 = (if degkey == 0 { 0.0 } else { self.oct(degkey - 1) })
                    + self.oct(os - 1) * degoct as f32
                    - rap_anote_middlenote_log2;
            } else {
                // the mapping is disabled
                let nt = note as i32 - self.PAnote as i32 + scaleshift;
                let ntkey = (nt + os * 100) % os;
                let ntoct = (nt - ntkey) / os;

                freq_log2 = self.oct((ntkey + os - 1) % os)
                    + self.oct(os - 1) * (if ntkey != 0 { ntoct } else { ntoct - 1 }) as f32;
            }
            if scaleshift != 0 {
                freq_log2 -= self.oct(scaleshift - 1);
            }
            freq_log2 += rap_keyshift_log2;
        }

        // common part
        freq_log2 += self.PAfreq.log2();
        freq_log2 += globalfinedetunerap_log2;

        *note_log2_freq = freq_log2;
        true
    }

    /// The note frequency in Hz, -1.0 if the key is unmapped.
    pub fn getnotefreq(&self, mut note_log2_freq: f32, keyshift: i32) -> f32 {
        if self.updatenotefreq_log2(&mut note_log2_freq, keyshift) {
            crate::fastmath::pow2(note_log2_freq)
        } else {
            -1.0
        }
    }

    /// `linetotunings`: one line of a scale; -1 if ok, 1 on a parse error
    /// (the tuning is left untouched then).
    fn linetotunings(octave: &mut OctaveTuning, line: &[u8]) -> i32 {
        let mut x1: i32 = -1;
        let mut x2: i32 = -1;
        let mut type_: i32;
        let mut x: f32 = -1.0;
        let tuning_log2: f32;
        if !contains(line, b'/') {
            if !contains(line, b'.') {
                // M case (M=M/1)
                let (r, v, _) = scan_int(line, 0);
                if r == 1 {
                    x1 = v;
                }
                x2 = 1;
                type_ = 2; // division
            } else {
                // float number case
                let (r, v) = scan_float(line);
                if r == 1 {
                    x = v;
                }
                if x < 0.000001 {
                    return 1;
                }
                type_ = 1; // float type (cents)
            }
        } else {
            // M/N case
            scan_ratio(line, &mut x1, &mut x2);
            if x1 < 0 || x2 < 0 {
                return 1;
            }
            if x2 == 0 {
                x2 = 1;
            }
            type_ = 2; // division
        }

        if x1 <= 0 {
            x1 = 1; // do not allow zero frequency sounds (consider 0 as 1)
        }

        // convert to float if the numbers are too big
        if type_ == 2 && (x1 > (128 * 128 * 128 - 1) || x2 > (128 * 128 * 128 - 1)) {
            type_ = 1;
            x = x1 as f32 / x2 as f32;
            // Zyn quirk: the ratio is then taken as cents below.
        }
        match type_ {
            1 => {
                x1 = (x as f64).floor() as i32;
                let tmp = x % 1.0;
                x2 = (tmp as f64 * 1e6).floor() as i32;
                tuning_log2 = x * (1.0 / 1200.0);
            }
            2 => {
                x = x1 as f32 / x2 as f32;
                tuning_log2 = x.log2();
            }
            _ => return 1,
        }

        octave.tuning_log2 = tuning_log2;
        octave.r#type = type_ as u8;
        octave.x1 = x1 as u32;
        octave.x2 = x2 as u32;

        -1 // ok
    }

    /// Load text into the tunings: -1 if ok, -2 if the input is empty, else
    /// the line number of the parse error.
    pub fn texttotunings(&mut self, text: &str) -> i32 {
        self.texttotunings_bytes(text.as_bytes())
    }

    /// [`texttotunings`](Self::texttotunings) on raw bytes (any byte from
    /// 0x80 up ends a line, as in the C code).
    pub fn texttotunings_bytes(&mut self, text: &[u8]) -> i32 {
        let mut nl: usize = 0;
        // The C++ parses into a 128-entry array and overruns it past 128
        // lines; the excess is dropped below anyway.
        let mut tmpoctave: Vec<OctaveTuning> = Vec::new();
        let mut err_at: Option<usize> = None;
        for_each_line(text, |lin| {
            let mut t = OctaveTuning::default();
            let err = Self::linetotunings(&mut t, lin);
            if err != -1 {
                err_at = Some(nl);
                return false;
            }
            tmpoctave.push(t);
            nl += 1;
            true
        });
        if let Some(n) = err_at {
            return n as i32; // parse error
        }
        if nl > MAX_OCTAVE_SIZE {
            nl = MAX_OCTAVE_SIZE;
        }
        if nl == 0 {
            return -2; // the input is empty
        }
        self.octavesize = nl as u8;
        self.octave[..nl].copy_from_slice(&tmpoctave[..nl]);
        -1 // ok
    }

    /// Load text into the mapping: one degree per line, `x` (anything that
    /// is not a number) for an unmapped key.
    pub fn texttomapping(&mut self, text: &str) {
        self.texttomapping_bytes(text.as_bytes())
    }

    /// [`texttomapping`](Self::texttomapping) on raw bytes.
    pub fn texttomapping_bytes(&mut self, text: &[u8]) {
        for m in self.Pmapping.iter_mut() {
            *m = -1;
        }
        let mut tx: i32 = 0;
        let mapping = &mut self.Pmapping;
        for_each_line(text, |lin| {
            let (r, v, _) = scan_int(lin, 0);
            let mut tmp = if r == 1 { v } else { 0 };
            if r == 0 {
                tmp = -1;
            }
            if tmp < -1 {
                tmp = -1;
            }
            // The C++ writes Pmapping[128] (out of bounds) for a 129th line.
            if (tx as usize) < 128 {
                mapping[tx as usize] = tmp as i16;
            }
            let old = tx;
            tx += 1;
            old <= 127
        });

        if tx == 0 {
            tx = 1;
        }
        self.Pmapsize = tx as u8;
    }

    /// `tuningtoline`: a degree as text, `None` where the C++ leaves the
    /// buffer untouched (a degree of neither type).
    pub fn tuningtoline(&self, n: i32) -> Option<String> {
        if n > self.octavesize as i32 || n > MAX_OCTAVE_SIZE as i32 || n < 0 {
            return Some(String::new());
        }
        let o = self.octave.get(n as usize)?;
        let mut s = match o.r#type {
            1 => format!("{}.{:06}", o.x1 as i32, o.x2 as i32),
            2 => format!("{}/{}", o.x1 as i32, o.x2 as i32),
            _ => return None,
        };
        s.truncate(99);
        Some(s)
    }

    /// The `tunings` port, read: the scale as user-editable text.
    pub fn tunings_text(&self) -> String {
        let mut buf = String::new();
        let mut tmpbuf = String::new();
        for i in 0..self.getoctavesize() as i32 {
            if i != 0 {
                buf.push('\n');
            }
            if let Some(s) = self.tuningtoline(i) {
                tmpbuf = s;
            }
            buf.push_str(&tmpbuf);
        }
        buf
    }

    /// The `mapping` port, read: the key map as user-editable text.
    pub fn mapping_text(&self) -> String {
        let mut buf = String::new();
        for (i, &m) in self.Pmapping.iter().take(self.Pmapsize as usize).enumerate() {
            if i != 0 {
                buf.push('\n');
            }
            if m == -1 {
                buf.push('x');
            } else {
                buf.push_str(&m.to_string());
            }
        }
        buf
    }

    /// Reads one line like `fgets(line, 500, file)`, skipping lines that
    /// start with `!`. Returns `None` at the end of the file.
    fn loadline(data: &[u8], pos: &mut usize) -> Option<[u8; 500]> {
        loop {
            if *pos >= data.len() {
                return None;
            }
            let mut line = [0u8; 500];
            let mut n = 0;
            while n < 499 && *pos < data.len() {
                let c = data[*pos];
                *pos += 1;
                line[n] = c;
                n += 1;
                if c == b'\n' {
                    break;
                }
            }
            if line[0] != b'!' {
                return Some(line);
            }
        }
    }

    /// Loads the tunings from a `.scl` file: 0 if ok, 2 on an error.
    pub fn loadscl(scl: &mut SclInfo, filename: &Path) -> i32 {
        let Ok(data) = std::fs::read(filename) else { return 2 };
        let mut pos = 0;
        let mut tmpoctave = [OctaveTuning::default(); MAX_OCTAVE_SIZE];

        // the short description
        let Some(mut tmp) = Self::loadline(&data, &mut pos) else { return 2 };
        for c in tmp.iter_mut() {
            if (*c as i8) < 32 {
                *c = 0;
            }
        }
        let name = c_str(&tmp);
        let name = &name[..name.len().min(MICROTONAL_MAX_NAME_LEN - 1)];
        scl.Pname = String::from_utf8_lossy(name).into_owned();
        scl.Pcomment = scl.Pname.clone();

        // the number of notes
        let Some(tmp) = Self::loadline(&data, &mut pos) else { return 2 };
        let mut nnotes = MAX_OCTAVE_SIZE as i32;
        let (r, v, _) = scan_int(c_str(&tmp), 0);
        if r == 1 {
            nnotes = v;
        }
        if nnotes > MAX_OCTAVE_SIZE as i32 {
            return 2;
        }

        // the tunings
        for t in tmpoctave.iter_mut().take(nnotes.max(0) as usize) {
            let Some(tmp) = Self::loadline(&data, &mut pos) else { return 2 };
            // A line that does not parse leaves the entry uninitialised in
            // the C++; here it stays zeroed.
            Self::linetotunings(t, c_str(&tmp));
        }

        scl.octavesize = nnotes as u8;
        let n = (scl.octavesize as usize).min(MAX_OCTAVE_SIZE);
        scl.octave[..n].copy_from_slice(&tmpoctave[..n]);

        0
    }

    /// Loads the mapping from a `.kbm` file: 0 if ok, 2 on an error.
    pub fn loadkbm(kbm: &mut KbmInfo, filename: &Path) -> i32 {
        let Ok(data) = std::fs::read(filename) else { return 2 };
        let mut pos = 0;
        // uninitialised in the C++; only read if the first line is blank
        let mut x: i32 = 0;
        let mut tmp_pafreq: f32 = 440.0;

        // `loadline(...) != 0 || sscanf(tmp, "%d", &x) == 0`: a blank line
        // (sscanf returns EOF) keeps the previous value.
        let read_int = |pos: &mut usize, x: &mut i32| -> bool {
            let Some(tmp) = Self::loadline(&data, pos) else { return false };
            let (r, v, _) = scan_int(c_str(&tmp), 0);
            if r == 0 {
                return false;
            }
            if r == 1 {
                *x = v;
            }
            true
        };

        // the map size
        if !read_int(&mut pos, &mut x) {
            return 2;
        }
        kbm.Pmapsize = x.clamp(0, 127) as u8;

        // the first MIDI note to retune
        if !read_int(&mut pos, &mut x) {
            return 2;
        }
        kbm.Pfirstkey = x.clamp(0, 127) as u8;

        // the last MIDI note to retune
        if !read_int(&mut pos, &mut x) {
            return 2;
        }
        kbm.Plastkey = x.clamp(0, 127) as u8;

        // the middle note where the scale degree 0 is
        if !read_int(&mut pos, &mut x) {
            return 2;
        }
        kbm.Pmiddlenote = x.clamp(0, 127) as u8;

        // the reference note
        if !read_int(&mut pos, &mut x) {
            return 2;
        }
        kbm.PAnote = x.clamp(0, 127) as u8;

        // the reference frequency
        let Some(tmp) = Self::loadline(&data, &mut pos) else { return 2 };
        let (r, v) = scan_float(c_str(&tmp));
        if r == 0 {
            return 2;
        }
        if r == 1 {
            tmp_pafreq = v;
        }
        kbm.PAfreq = tmp_pafreq;

        // the scale degree (which is the octave) is not loaded, it is
        // obtained from the tunings with getoctavesize()
        if Self::loadline(&data, &mut pos).is_none() {
            return 2;
        }

        // the mappings
        if kbm.Pmapsize != 0 {
            for nline in 0..kbm.Pmapsize as usize {
                let Some(tmp) = Self::loadline(&data, &mut pos) else { return 2 };
                let (r, v, _) = scan_int(c_str(&tmp), 0);
                if r == 0 {
                    x = -1;
                } else if r == 1 {
                    x = v;
                }
                kbm.Pmapping[nline] = x as i16;
            }
            kbm.Pmappingenabled = 1;
        } else {
            kbm.Pmappingenabled = 0;
            kbm.Pmapping[0] = 0;
            kbm.Pmapsize = 1;
        }

        0
    }

    /// The `paste:b` port: copies another tuning. Zyn quirk: the degrees are
    /// copied up to the old octave size, then again up to the new one.
    pub fn paste(&mut self, other: &Microtonal) {
        self.Pinvertupdown = other.Pinvertupdown;
        self.Pinvertupdowncenter = other.Pinvertupdowncenter;
        self.Penabled = other.Penabled;
        self.PAnote = other.PAnote;
        self.PAfreq = other.PAfreq;
        self.Pscaleshift = other.Pscaleshift;
        self.Pfirstkey = other.Pfirstkey;
        self.Plastkey = other.Plastkey;
        self.Pmiddlenote = other.Pmiddlenote;
        self.Pmapsize = other.Pmapsize;
        self.Pmappingenabled = other.Pmappingenabled;
        for i in 0..(self.octavesize as usize).min(MAX_OCTAVE_SIZE) {
            self.octave[i] = other.octave[i];
        }
        self.Pglobalfinedetune = other.Pglobalfinedetune;
        self.Pname = other.Pname.clone();
        self.Pcomment = other.Pcomment.clone();
        self.octavesize = other.octavesize;
        for i in 0..(self.octavesize as usize).min(MAX_OCTAVE_SIZE) {
            self.octave[i] = other.octave[i];
        }
        // Zyn quirk: Pmapping is not copied.
    }

    /// The `paste_scl:b` port: applies a loaded `.scl`.
    pub fn paste_scl(&mut self, other: &SclInfo) {
        self.Pname = other.Pname.clone();
        self.Pcomment = other.Pcomment.clone();
        self.octavesize = other.octavesize;
        for i in 0..(self.octavesize as usize).min(MAX_OCTAVE_SIZE) {
            self.octave[i] = other.octave[i];
        }
    }

    /// The `paste_kbm:b` port: applies a loaded `.kbm`.
    pub fn paste_kbm(&mut self, other: &KbmInfo) {
        self.Pmapsize = other.Pmapsize;
        self.Pfirstkey = other.Pfirstkey;
        self.Plastkey = other.Plastkey;
        self.Pmiddlenote = other.Pmiddlenote;
        self.PAnote = other.PAnote;
        self.PAfreq = other.PAfreq;
        self.Pmappingenabled = other.Pmappingenabled != 0;
        self.Pmapping = other.Pmapping;
    }

    pub fn add2_xml(&self, xml: &mut XmlWrapper) {
        xml.addparstr("name", &self.Pname);
        xml.addparstr("comment", &self.Pcomment);

        xml.addparbool("invert_up_down", self.Pinvertupdown);
        xml.addpar("invert_up_down_center", self.Pinvertupdowncenter as i32);

        xml.addparbool("enabled", self.Penabled);
        xml.addpar("global_fine_detune", self.Pglobalfinedetune as i32);

        xml.addpar("a_note", self.PAnote as i32);
        xml.addparreal("a_freq", self.PAfreq);

        if !self.Penabled && xml.minimal {
            return;
        }

        xml.beginbranch("SCALE");
        xml.addpar("scale_shift", self.Pscaleshift as i32);
        xml.addpar("first_key", self.Pfirstkey as i32);
        xml.addpar("last_key", self.Plastkey as i32);
        xml.addpar("middle_note", self.Pmiddlenote as i32);

        xml.beginbranch("OCTAVE");
        xml.addpar("octave_size", self.octavesize as i32);
        for (i, o) in self.octave.iter().take(self.octavesize as usize).enumerate() {
            xml.beginbranch_id("DEGREE", i as i32);
            if o.r#type == 1 {
                xml.addparreal("cents", crate::fastmath::pow2(o.tuning_log2));
            }

            if o.r#type == 2 {
                xml.addpar("numerator", o.x1 as i32);
                xml.addpar("denominator", o.x2 as i32);
            }
            xml.endbranch();
        }
        xml.endbranch();

        xml.beginbranch("KEYBOARD_MAPPING");
        xml.addpar("map_size", self.Pmapsize as i32);
        xml.addpar("mapping_enabled", self.Pmappingenabled as i32);
        for (i, &m) in self.Pmapping.iter().take(self.Pmapsize as usize).enumerate() {
            xml.beginbranch_id("KEYMAP", i as i32);
            xml.addpar("degree", m as i32);
            xml.endbranch();
        }

        xml.endbranch();
        xml.endbranch();
    }

    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper) {
        self.Pname = clip_name(&xml.getparstr_max("name", MICROTONAL_MAX_NAME_LEN));
        self.Pcomment = clip_name(&xml.getparstr_max("comment", MICROTONAL_MAX_NAME_LEN));

        self.Pinvertupdown = xml.getparbool("invert_up_down", self.Pinvertupdown);
        self.Pinvertupdowncenter =
            xml.getpar127("invert_up_down_center", self.Pinvertupdowncenter as i32) as u8;

        self.Penabled = xml.getparbool("enabled", self.Penabled);
        self.Pglobalfinedetune =
            xml.getpar127("global_fine_detune", self.Pglobalfinedetune as i32) as u8;

        self.PAnote = xml.getpar127("a_note", self.PAnote as i32) as u8;
        self.PAfreq = xml.getparreal_lim("a_freq", self.PAfreq, 1.0, 10000.0);

        if xml.enterbranch("SCALE") {
            self.Pscaleshift = xml.getpar127("scale_shift", self.Pscaleshift as i32) as u8;
            self.Pfirstkey = xml.getpar127("first_key", self.Pfirstkey as i32) as u8;
            self.Plastkey = xml.getpar127("last_key", self.Plastkey as i32) as u8;
            self.Pmiddlenote = xml.getpar127("middle_note", self.Pmiddlenote as i32) as u8;

            if xml.enterbranch("OCTAVE") {
                self.octavesize = xml.getpar127("octave_size", self.octavesize as i32) as u8;
                let n = self.octavesize as usize;
                for (i, o) in self.octave.iter_mut().enumerate().take(n) {
                    if !xml.enterbranch_id("DEGREE", i as i32) {
                        continue;
                    }
                    o.x2 = 0;
                    // `/ log2(2.0f)` divides by a double 1.0: no change
                    o.tuning_log2 = xml.getparreal("cents", crate::fastmath::pow2(o.tuning_log2)).log2();
                    o.x1 = xml.getpar("numerator", o.x1 as i32, 0, 65535) as u32;
                    o.x2 = xml.getpar("denominator", o.x2 as i32, 0, 65535) as u32;

                    if o.x2 != 0 {
                        o.r#type = 2;
                    } else {
                        o.r#type = 1;
                        // populate the fields for display
                        let x = o.tuning_log2 * 1200.0;
                        o.x1 = x.floor() as i32 as u32;
                        o.x2 = ((((x - o.x1 as f32) as f64) * 1.0e6) as f32).floor() as i32 as u32;
                    }

                    xml.exitbranch();
                }
                xml.exitbranch();
            }

            if xml.enterbranch("KEYBOARD_MAPPING") {
                self.Pmapsize = xml.getpar127("map_size", self.Pmapsize as i32) as u8;
                self.Pmappingenabled =
                    xml.getpar127("mapping_enabled", self.Pmappingenabled as i32) != 0;
                let n = self.Pmapsize as usize;
                for (i, m) in self.Pmapping.iter_mut().enumerate().take(n) {
                    if !xml.enterbranch_id("KEYMAP", i as i32) {
                        continue;
                    }
                    // Zyn quirk: getpar127 turns an unmapped key (-1) into 0.
                    *m = xml.getpar127("degree", *m as i32) as i16;
                    xml.exitbranch();
                }
                xml.exitbranch();
            }
            xml.exitbranch();
        }
        self.apply();
    }

    /// `saveXML`: 0 if ok.
    pub fn save_xml(&self, filename: &Path, gzip_compression: u32) -> std::io::Result<()> {
        let mut xml = XmlWrapper::new();
        xml.beginbranch("MICROTONAL");
        self.add2_xml(&mut xml);
        xml.endbranch();
        xml.save_xml_file(filename, gzip_compression)
    }

    /// `loadXML`: 0 if ok, -1 if the file cannot be read, -10 if it holds
    /// no tuning.
    pub fn load_xml(&mut self, filename: &Path) -> i32 {
        let mut xml = XmlWrapper::new();
        if xml.load_xml_file(filename).is_err() {
            return -1;
        }
        if !xml.enterbranch("MICROTONAL") {
            return -10;
        }
        self.getfrom_xml(&mut xml);
        xml.exitbranch();
        0
    }

    /// `apply`: round-trips the mapping and the tunings through their text
    /// forms ("roundabout function, but it works"). This is what makes the
    /// tunings from a file exactly what their text says.
    fn apply(&mut self) {
        let mapping = self.mapping_text();
        self.texttomapping(&mapping);

        let mut buf = String::new();
        let mut tmpbuf = String::new();
        for i in 0..self.octavesize as i32 {
            if i != 0 {
                buf.push('\n');
            }
            if let Some(s) = self.tuningtoline(i) {
                tmpbuf = s;
            }
            buf.push_str(&tmpbuf);
        }
        let _ = self.texttotunings(&buf);
    }
}
