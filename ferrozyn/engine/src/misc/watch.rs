//! `WatchPoint.cpp`: live synthesis state for the editor's scopes.
//!
//! The editor names a point by path (`/watch/add`, e.g.
//! `/part0/kit0/adpars/noteout/be4_mix`); every note whose prefix and
//! point match hands its buffer to [`WatchManager::satisfy`] while the
//! path is listed. The manager keeps a half-frame prebuffer, triggers on a
//! rising zero crossing, and after [`MAX_SAMPLE`] - 1 samples of a
//! `noteout` point (2 of anything else) [`WatchManager::tick`] sends the
//! frame and drops the path, so the editor asks again for the next one.
//!
//! As in Zyn the tables are fixed-size and nothing is allocated. The
//! manager lives in the master and is reached by the notes through a
//! shared reference, so its state sits in a `RefCell`; the audio thread is
//! the only one that touches it. Only the notes' `noteout` points are
//! wired here; the envelope and LFO points (`out`) are not.

use core::cell::RefCell;
use core::fmt::Write;

pub const MAX_WATCH: usize = 16;
pub const MAX_WATCH_PATH: usize = 128;
pub const MAX_SAMPLE: usize = 128;
const HALF: usize = MAX_SAMPLE / 2;

/// A path in a fixed buffer, NUL-padded as the C strings are.
#[derive(Clone, Copy)]
struct Path {
    len: usize,
    buf: [u8; MAX_WATCH_PATH],
}

impl Path {
    const EMPTY: Path = Path { len: 0, buf: [0; MAX_WATCH_PATH] };

    fn set(&mut self, s: &str) {
        // `fast_strcpy`: truncated to the buffer, keeping the terminator.
        let n = s.len().min(MAX_WATCH_PATH - 1);
        self.buf = [0; MAX_WATCH_PATH];
        self.buf[..n].copy_from_slice(&s.as_bytes()[..n]);
        self.len = n;
    }

    fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Write for Path {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let n = s.len().min(MAX_WATCH_PATH - 1 - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

struct State {
    active_list: [Path; MAX_WATCH],
    data_list: [[f32; MAX_SAMPLE]; MAX_WATCH],
    prebuffer: [[f32; HALF]; MAX_WATCH],
    sample_list: [usize; MAX_WATCH],
    prebuffer_sample: [usize; MAX_WATCH],
    deactivate: [bool; MAX_WATCH],
    trigger: [bool; MAX_WATCH],
    prebuffer_done: [bool; MAX_WATCH],
    call_count: [u32; MAX_WATCH],
    /// Frames `tick` sent (Zyn's `write_back`), until `drain`.
    outbox: [(Path, usize, [f32; MAX_SAMPLE]); MAX_WATCH],
    outbox_len: usize,
}

/// `WatchManager`
pub struct WatchManager {
    st: RefCell<State>,
}

impl Default for WatchManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Which engine's note: the prefix's last part (`adpars/`, ...).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    Ad,
    Sub,
    Pad,
}

/// Where a note sits, for its watch points' prefix
/// (`/part{part}/kit{kit}/{adpars,subpars,padpars}/`).
#[derive(Clone, Copy)]
pub struct WatchPrefix<'a> {
    pub wm: &'a WatchManager,
    pub part: usize,
    pub kit: usize,
}

impl WatchPrefix<'_> {
    /// A `VecWatchPoint` of a note: `noteout/{point}`.
    pub fn noteout(&self, kind: NoteKind, point: &str, f: &[f32]) {
        if !self.wm.any() {
            return;
        }
        let mut id = Path::EMPTY;
        let engine = match kind {
            NoteKind::Ad => "adpars",
            NoteKind::Sub => "subpars",
            NoteKind::Pad => "padpars",
        };
        let _ = write!(id, "/part{}/kit{}/{engine}/noteout/{point}", self.part, self.kit);
        if self.wm.active_bytes(id.as_bytes()) {
            self.wm.satisfy_bytes(id.as_bytes(), f);
        }
    }
}

impl WatchManager {
    pub fn new() -> Self {
        Self {
            st: RefCell::new(State {
                active_list: [Path::EMPTY; MAX_WATCH],
                data_list: [[0.0; MAX_SAMPLE]; MAX_WATCH],
                prebuffer: [[0.0; HALF]; MAX_WATCH],
                sample_list: [0; MAX_WATCH],
                prebuffer_sample: [0; MAX_WATCH],
                deactivate: [false; MAX_WATCH],
                trigger: [false; MAX_WATCH],
                prebuffer_done: [false; MAX_WATCH],
                call_count: [0; MAX_WATCH],
                outbox: [(Path::EMPTY, 0, [0.0; MAX_SAMPLE]); MAX_WATCH],
                outbox_len: 0,
            }),
        }
    }

    /// Whether any path is listed: the notes' fast way out.
    pub fn any(&self) -> bool {
        self.st.borrow().active_list.iter().any(|p| !p.is_empty())
    }

    /// `add_watch` (`/watch/add`): a free slot for `id`, unless listed.
    pub fn add_watch(&self, id: &str) {
        let mut st = self.st.borrow_mut();
        let mut key = Path::EMPTY;
        key.set(id);
        if st.active_list.iter().any(|p| p.as_bytes() == key.as_bytes()) {
            return;
        }
        if let Some(i) = st.active_list.iter().position(Path::is_empty) {
            st.active_list[i] = key;
            st.sample_list[i] = 0;
            st.call_count[i] = 0;
        }
    }

    /// `del_watch` (`/watch/del`): dropped at the next tick.
    pub fn del_watch(&self, id: &str) {
        let mut st = self.st.borrow_mut();
        if let Some(i) = st.active_list.iter().position(|p| p.as_bytes() == id.as_bytes()) {
            st.deactivate[i] = true;
        }
    }

    /// `active`
    pub fn active(&self, id: &str) -> bool {
        self.active_bytes(id.as_bytes())
    }

    fn active_bytes(&self, id: &[u8]) -> bool {
        self.st.borrow().active_list.iter().any(|p| !p.is_empty() && p.as_bytes() == id)
    }

    /// `satisfy(id, f, n)`
    pub fn satisfy(&self, id: &str, f: &[f32]) {
        self.satisfy_bytes(id.as_bytes(), f);
    }

    fn satisfy_bytes(&self, id: &[u8], f: &[f32]) {
        let mut st = self.st.borrow_mut();
        let st = &mut *st;
        // The last match, as the C loop leaves it.
        let Some(sel) = st.active_list.iter().rposition(|p| p.as_bytes() == id) else {
            return;
        };
        let n = f.len();
        let mut space = MAX_SAMPLE - st.sample_list[sel];
        if space >= n || !st.trigger[sel] {
            space = n;
        }
        // The time and level pairs of envelopes and LFOs.
        if n == 2 {
            st.trigger[sel] = true;
        }
        if space > 0 && (st.call_count[sel] == 0 || n == 2) {
            let mut i = 0;
            while i < space {
                let prev = st.prebuffer[sel][(st.prebuffer_sample[sel] + HALF - 1) % HALF];
                if !st.trigger[sel] {
                    st.prebuffer[sel][st.prebuffer_sample[sel] % HALF] = f[i];
                    st.prebuffer_sample[sel] += 1;
                }
                if !st.trigger[sel] && st.prebuffer_sample[sel] >= HALF && prev <= 0.0 && f[i] > 0.0 {
                    st.trigger[sel] = true;
                    for _ in 0..HALF {
                        let k = st.sample_list[sel];
                        st.data_list[sel][k] = st.prebuffer[sel][st.prebuffer_sample[sel] % HALF];
                        st.sample_list[sel] += 1;
                        st.prebuffer_sample[sel] += 1;
                    }
                    st.prebuffer_done[sel] = true;
                    space = MAX_SAMPLE - st.sample_list[sel];
                    space = if n >= i + space { i + space } else { n };
                    trigger_other(st, sel);
                }
                if st.trigger[sel] && !st.prebuffer_done[sel] && st.sample_list[sel] < MAX_SAMPLE {
                    let k = st.sample_list[sel];
                    st.data_list[sel][k] = f[i];
                    st.sample_list[sel] += 1;
                }
                if st.prebuffer_done[sel] {
                    st.prebuffer_done[sel] = false;
                }
                i += 1;
            }
        }
        st.call_count[sel] += 1;
    }

    /// `tick`, after each `audio_out`: every full frame goes to the outbox
    /// (Zyn writes it to the UI here), and the slots sent or deleted are
    /// cleared. A frame that finds the outbox full is dropped.
    pub fn tick(&self) {
        let mut st = self.st.borrow_mut();
        let st = &mut *st;
        for i in 0..MAX_WATCH {
            let framesize = if contains(st.active_list[i].as_bytes(), b"noteout") { MAX_SAMPLE - 1 } else { 2 };
            st.call_count[i] = 0;
            if st.sample_list[i] >= framesize {
                if st.outbox_len < MAX_WATCH {
                    let k = st.outbox_len;
                    st.outbox[k] = (st.active_list[i], st.sample_list[i], st.data_list[i]);
                    st.outbox_len += 1;
                }
                st.deactivate[i] = true;
            }
        }
        for i in 0..MAX_WATCH {
            if st.deactivate[i] {
                st.active_list[i] = Path::EMPTY;
                st.sample_list[i] = 0;
                st.data_list[i] = [0.0; MAX_SAMPLE];
                st.prebuffer[i] = [0.0; HALF];
                st.deactivate[i] = false;
                st.trigger[i] = false;
                st.prebuffer_done[i] = false;
                st.prebuffer_sample[i] = 0;
            }
        }
    }
}

impl WatchManager {
    /// The frames sent since the last call, to `out(path, samples)`.
    pub fn drain(&self, mut out: impl FnMut(&str, &[f32])) {
        let mut st = self.st.borrow_mut();
        for (path, len, data) in &st.outbox[..st.outbox_len] {
            if let Ok(p) = core::str::from_utf8(path.as_bytes()) {
                out(p, &data[..*len]);
            }
        }
        st.outbox_len = 0;
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// `trigger_other`: a point whose path differs from the triggered one only
/// in its last character starts at the same moment, from its prebuffer.
fn trigger_other(st: &mut State, selected: usize) {
    for k in 0..MAX_WATCH {
        if selected == k || st.trigger[k] || st.prebuffer_sample[k] <= HALF {
            continue;
        }
        let a = st.active_list[selected].as_bytes();
        let b = st.active_list[k].as_bytes();
        let (mut ta, mut tb) = (a, b);
        if b.len() < a.len() {
            ta = &a[..a.len() - 1];
        } else if b.len() > a.len() {
            tb = &b[..b.len() - 1];
        }
        if ta != tb {
            continue;
        }
        st.trigger[k] = true;
        for j in st.prebuffer_sample[k] % HALF..HALF {
            let n = st.sample_list[k];
            if n < MAX_SAMPLE {
                st.data_list[k][n] = st.prebuffer[k][j];
                st.sample_list[k] += 1;
            }
        }
        for j in 0..st.prebuffer_sample[selected] % HALF {
            let n = st.sample_list[k];
            if n < MAX_SAMPLE {
                st.data_list[k][n] = st.prebuffer[k][j];
                st.sample_list[k] += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_after_rising_zero_crossing() {
        let wm = WatchManager::new();
        let id = "/part0/kit0/adpars/noteout/after_mix";
        wm.add_watch(id);
        let prefix = WatchPrefix { wm: &wm, part: 0, kit: 0 };
        let sine: Vec<f32> = (0..256).map(|i| (i as f32 * 0.1).sin()).collect();
        let mut got = Vec::new();
        for block in sine.chunks(64) {
            prefix.noteout(NoteKind::Ad, "after_mix", block);
            // another note in the same block is not taken
            prefix.noteout(NoteKind::Ad, "after_mix", block);
            prefix.noteout(NoteKind::Sub, "after_mix", block);
            wm.tick();
            wm.drain(|p, d| {
                assert_eq!(p, id);
                got = d.to_vec();
            });
        }
        assert!(got.len() >= MAX_SAMPLE - 1);
        // The prebuffer ends with the first sample past the crossing.
        assert!(got[HALF - 2] <= 0.0 && got[HALF - 1] > 0.0);
        assert!(!wm.any());
    }
}
