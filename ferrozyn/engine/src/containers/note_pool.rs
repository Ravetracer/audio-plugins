//! `NotePool` (`Containers/NotePool.*`): the note and synth descriptors of a
//! part.
//!
//! A *note descriptor* is one MIDI key (with its age, status and legato
//! flag); it owns `size` consecutive *synth descriptors*, one per engine and
//! kit item that plays it. Both arrays are compacted by `cleanup` after notes
//! are killed, exactly as in Zyn, so the order notes are mixed in (and with it
//! the result of every float sum) is the original one.
//!
//! The pool is generic over the note type. Operations that reach into a note
//! (release, entomb, legato) take the caller's environment `E`, which is
//! how notes get at the parameters they read, since they do not hold pointers
//! to them.

// Index loops mirror the C++ so the two can be compared line by line.
#![allow(clippy::needless_range_loop)]

use crate::globals::POLYPHONY;

pub type NoteT = u8;

pub const EXPECTED_USAGE: usize = 3;
pub const SDESC_COUNT: usize = POLYPHONY * EXPECTED_USAGE;

const SUSTAIN_BIT: u8 = 0x08;
const NOTE_MASK: u8 = 0x07;

pub const KEY_OFF: u8 = 0x00;
pub const KEY_PLAYING: u8 = 0x01;
pub const KEY_RELEASED_AND_SUSTAINED: u8 = 0x02;
pub const KEY_RELEASED: u8 = 0x03;
pub const KEY_ENTOMBED: u8 = 0x04;
pub const KEY_LATCHED: u8 = 0x05;

/// What the pool needs from a note.
///
/// `Env` is whatever the owner hands down with each call (the parameters a
/// note reads, for a part), so it can carry lifetimes.
pub trait PoolNote<Env: ?Sized>: Sized {
    type Legato;
    fn releasekey(&mut self, env: &mut Env);
    fn entomb(&mut self, env: &mut Env);
    fn legatonote(&mut self, par: &Self::Legato, env: &mut Env);
    fn clone_legato(&self, env: &mut Env) -> Self;
}

/// What the pool needs from a realtime portamento.
pub trait PoolPortamento {}
impl<T> PoolPortamento for T {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoteDescriptor {
    pub age: u32,
    pub note: NoteT,
    pub sendto: u8,
    pub size: u8,
    pub status: u8,
    pub legato_mirror: bool,
    /// Index into the pool's portamento slots, when this key glides.
    pub portamento_realtime: Option<usize>,
}

impl NoteDescriptor {
    pub fn playing(&self) -> bool {
        (self.status & NOTE_MASK) == KEY_PLAYING
    }
    pub fn latched(&self) -> bool {
        (self.status & NOTE_MASK) == KEY_LATCHED
    }
    pub fn sustained(&self) -> bool {
        (self.status & NOTE_MASK) == KEY_RELEASED_AND_SUSTAINED
    }
    pub fn released(&self) -> bool {
        (self.status & NOTE_MASK) == KEY_RELEASED
    }
    pub fn entombed(&self) -> bool {
        (self.status & NOTE_MASK) == KEY_ENTOMBED
    }
    /// Notes that are no longer playing, for whatever reason.
    pub fn dying(&self) -> bool {
        let s = self.status & NOTE_MASK;
        s == KEY_ENTOMBED || s == KEY_RELEASED
    }
    pub fn off(&self) -> bool {
        (self.status & NOTE_MASK) == KEY_OFF
    }
    pub fn set_status(&mut self, s: u8) {
        self.status &= !NOTE_MASK;
        self.status |= NOTE_MASK & s;
    }
    pub fn do_sustain(&mut self) {
        self.set_status(KEY_RELEASED_AND_SUSTAINED);
    }
    pub fn can_sustain(&self) -> bool {
        (self.status & SUSTAIN_BIT) == 0
    }
    pub fn make_unsustainable(&mut self) {
        self.status |= SUSTAIN_BIT;
    }
    /// `operator==` (the portamento and legato flag do not take part).
    pub fn same(&self, nd: &NoteDescriptor) -> bool {
        self.age == nd.age
            && self.note == nd.note
            && self.sendto == nd.sendto
            && self.size == nd.size
            && self.status == nd.status
    }
}

#[derive(Debug)]
pub struct SynthDescriptor<N> {
    pub note: Option<Box<N>>,
    /// 0 = ADnote, 1 = SUBnote, 2 = PADnote
    pub type_: u8,
    pub kit: u8,
}

impl<N> Default for SynthDescriptor<N> {
    fn default() -> Self {
        SynthDescriptor {
            note: None,
            type_: 0,
            kit: 0,
        }
    }
}

/// The pool is full; the note was not inserted (Zyn throws `bad_alloc`).
#[derive(Debug)]
pub struct PoolFull;

pub struct NotePool<N, P = ()> {
    pub ndesc: [NoteDescriptor; POLYPHONY],
    pub sdesc: Vec<SynthDescriptor<N>>,
    /// Realtime portamento objects, referenced by `NoteDescriptor`.
    pub portamento: Vec<Option<P>>,
    /// Portamento objects freed since the owner last drained this list,
    /// oldest first. The C++ calls the part's cleanup callback from the
    /// destructor; here the part reads them back (`drain_freed_portamento`).
    pub freed_portamento: Vec<P>,
    pub needs_cleaning: bool,
}

impl<N, P> Default for NotePool<N, P> {
    fn default() -> Self {
        Self::new()
    }
}

/// Returns either the first unused descriptor or the last valid descriptor
/// that matches note/sendto.
fn get_mergeable_descriptor(
    note: NoteT,
    sendto: u8,
    legato: bool,
    ndesc: &[NoteDescriptor; POLYPHONY],
) -> Option<usize> {
    let mut desc_id = 0;
    while desc_id != POLYPHONY {
        if ndesc[desc_id].off() {
            break;
        }
        desc_id += 1;
    }

    if desc_id != 0 {
        let nd = &ndesc[desc_id - 1];
        if nd.age == 0
            && nd.note == note
            && nd.sendto == sendto
            && nd.playing()
            && nd.legato_mirror == legato
            && nd.can_sustain()
        {
            return Some(desc_id - 1);
        }
    }

    // Out of free descriptors
    if desc_id == POLYPHONY || !ndesc[desc_id].off() {
        return None;
    }
    Some(desc_id)
}

impl<N, P> NotePool<N, P> {
    pub fn new() -> Self {
        NotePool {
            ndesc: [NoteDescriptor::default(); POLYPHONY],
            sdesc: (0..SDESC_COUNT)
                .map(|_| SynthDescriptor::default())
                .collect(),
            portamento: (0..POLYPHONY).map(|_| None).collect(),
            freed_portamento: Vec::with_capacity(POLYPHONY),
            needs_cleaning: false,
        }
    }

    /// The range of synth descriptors belonging to note descriptor `n`
    /// (`activeNotes`).
    pub fn active_notes_range(&self, n: usize) -> std::ops::Range<usize> {
        let off_d2: usize = self.ndesc[..n].iter().map(|d| d.size as usize).sum();
        off_d2..off_d2 + self.ndesc[n].size as usize
    }

    /// The number of leading descriptors in use (`activeDesc`, after
    /// `cleanup`).
    pub fn active_desc(&mut self) -> usize {
        self.cleanup();
        self.active_desc_len()
    }

    fn active_desc_len(&self) -> usize {
        self.ndesc
            .iter()
            .position(|d| d.status == 0)
            .unwrap_or(POLYPHONY)
    }

    pub fn used_note_desc(&mut self) -> usize {
        if self.needs_cleaning {
            self.cleanup();
        }
        self.ndesc.iter().filter(|d| d.size != 0).count()
    }

    pub fn used_synth_desc(&mut self) -> usize {
        if self.needs_cleaning {
            self.cleanup();
        }
        self.sdesc.iter().filter(|s| s.note.is_some()).count()
    }

    /// Stores a portamento object and returns its slot.
    pub fn add_portamento(&mut self, p: P) -> Option<usize> {
        let slot = self.portamento.iter().position(|s| s.is_none())?;
        self.portamento[slot] = Some(p);
        Some(slot)
    }

    fn free_portamento(&mut self, slot: usize) {
        if let Some(p) = self.portamento[slot].take() {
            self.freed_portamento.push(p);
        }
    }

    /// Takes the portamento objects freed since the last call.
    pub fn drain_freed_portamento(&mut self) -> std::vec::Drain<'_, P> {
        self.freed_portamento.drain(..)
    }

    pub fn insert_note(
        &mut self,
        note: NoteT,
        sendto: u8,
        desc: SynthDescriptor<N>,
        portamento_realtime: Option<usize>,
        legato: bool,
    ) -> Result<(), PoolFull> {
        // Get first free note descriptor
        let Some(desc_id) = get_mergeable_descriptor(note, sendto, legato, &self.ndesc) else {
            return Err(PoolFull);
        };
        // Get first free synth descriptor
        let Some(sdesc_id) = self.sdesc.iter().position(|s| s.note.is_none()) else {
            return Err(PoolFull);
        };

        let nd = &mut self.ndesc[desc_id];
        nd.note = note;
        nd.sendto = sendto;
        nd.size += 1;
        nd.status = KEY_PLAYING;
        nd.legato_mirror = legato;
        nd.portamento_realtime = portamento_realtime;

        self.sdesc[sdesc_id] = desc;
        Ok(())
    }

    pub fn upgrade_to_legato<E: ?Sized>(&mut self, env: &mut E)
    where
        N: PoolNote<E>,
    {
        let n = self.active_desc();
        for d in 0..n {
            if self.ndesc[d].playing() {
                for s in self.active_notes_range(d) {
                    let desc = self.ndesc[d];
                    self.insert_legato_note(desc, s, env);
                }
            }
        }
    }

    fn insert_legato_note<E: ?Sized>(&mut self, desc: NoteDescriptor, sdesc: usize, env: &mut E)
    where
        N: PoolNote<E>,
    {
        let Some(src) = self.sdesc[sdesc].note.as_ref() else {
            return;
        };
        let clone = SynthDescriptor {
            note: Some(Box::new(src.clone_legato(env))),
            type_: self.sdesc[sdesc].type_,
            kit: self.sdesc[sdesc].kit,
        };
        // No portamentoRealtime for the legatoMirror descriptor
        let _ = self.insert_note(desc.note, desc.sendto, clone, None, true);
    }

    /// There should only be one pair of notes which are still playing. Note
    /// however that there can be releasing legato notes already in the list
    /// when we get called, so need to handle that.
    pub fn apply_legato<E: ?Sized>(
        &mut self,
        note: NoteT,
        par: &<N as PoolNote<E>>::Legato,
        portamento_realtime: Option<usize>,
        env: &mut E,
    ) where
        N: PoolNote<E>,
    {
        let n = self.active_desc();
        for d in 0..n {
            if self.ndesc[d].dying() {
                continue;
            }
            self.ndesc[d].note = note;
            if !self.ndesc[d].legato_mirror && portamento_realtime.is_some() {
                self.ndesc[d].portamento_realtime = portamento_realtime;
            }
            for s in self.active_notes_range(d) {
                if let Some(n) = self.sdesc[s].note.as_mut() {
                    n.legatonote(par, env);
                }
            }
        }
    }

    pub fn make_unsustainable<E: ?Sized>(&mut self, note: NoteT, env: &mut E)
    where
        N: PoolNote<E>,
    {
        let n = self.active_desc();
        for d in 0..n {
            if self.ndesc[d].note == note {
                self.ndesc[d].make_unsustainable();
                if self.ndesc[d].sustained() {
                    self.release(d, env);
                }
            }
        }
    }

    pub fn full(&self) -> bool {
        !self.ndesc.iter().any(|d| d.off())
    }

    pub fn synth_full(&mut self, sdesc_count: usize) -> bool {
        let n = self.active_desc();
        let used: usize = self.ndesc[..n].iter().map(|d| d.size as usize).sum();
        (SDESC_COUNT as i64 - used as i64) < sdesc_count as i64
    }

    pub fn exists_running_note(&mut self) -> bool {
        self.get_running_notes() != 0
    }

    pub fn get_running_notes(&mut self) -> usize {
        let mut running = [false; 256];
        let mut running_count = 0;
        let n = self.active_desc();
        for d in &self.ndesc[..n] {
            if !d.playing() && !d.sustained() && !d.latched() {
                continue;
            }
            if running[d.note as usize] {
                continue;
            }
            running[d.note as usize] = true;
            running_count += 1;
        }
        running_count
    }

    #[allow(clippy::if_same_then_else)] // two cases of the C++ chain, kept apart
    pub fn enforce_key_limit<E: ?Sized>(&mut self, limit: i32, env: &mut E)
    where
        N: PoolNote<E>,
    {
        let notes_to_kill = self.get_running_notes() as i32 - limit;
        if notes_to_kill <= 0 {
            return;
        }

        let n = self.active_desc();
        let mut to_kill: Option<usize> = None;
        let mut oldest: u32 = 0;
        for i in 0..n {
            let nd = self.ndesc[i];
            match to_kill {
                None => {
                    oldest = nd.age;
                    to_kill = Some(i);
                }
                Some(t) => {
                    let tk = self.ndesc[t];
                    if tk.dying() && nd.playing() {
                        oldest = nd.age;
                        to_kill = Some(i);
                    } else if nd.age > oldest && !(tk.playing() && nd.dying()) {
                        oldest = nd.age;
                        to_kill = Some(i);
                    }
                }
            }
        }

        if let Some(t) = to_kill {
            let tk = self.ndesc[t];
            if tk.dying() || tk.sustained() {
                self.kill(t);
            } else {
                self.entomb(t, env);
            }
        }
    }

    pub fn get_running_voices(&mut self) -> usize {
        let n = self.active_desc();
        self.ndesc[..n].iter().filter(|d| !d.entombed()).count()
    }

    /// Silence one voice, trying to select the one that will be the least
    /// intrusive, preferably `preferred_note`.
    pub fn limit_voice<E: ?Sized>(&mut self, preferred_note: i32, env: &mut E)
    where
        N: PoolNote<E>,
    {
        let n = self.active_desc();
        let mut oldest_released: Option<usize> = None;
        let mut oldest_released_samenote: Option<usize> = None;
        let mut oldest_sustained: Option<usize> = None;
        let mut oldest_sustained_samenote: Option<usize> = None;
        let mut oldest_latched: Option<usize> = None;
        let mut oldest_latched_samenote: Option<usize> = None;
        let mut oldest_playing: Option<usize> = None;
        let mut oldest_playing_samenote: Option<usize> = None;

        let nd = self.ndesc;
        let older = |cur: Option<usize>, i: usize| match cur {
            None => true,
            Some(c) => nd[i].age > nd[c].age,
        };
        // Zyn quirk: the same-note candidates are replaced while the current
        // one has a non-zero age, not when the new one is older.
        let samenote = |cur: Option<usize>| match cur {
            None => true,
            Some(c) => nd[c].age != 0,
        };
        for i in 0..n {
            let d = nd[i];
            let same = d.note as i32 == preferred_note;
            if d.released() {
                if older(oldest_released, i) {
                    oldest_released = Some(i);
                }
                if same && samenote(oldest_released_samenote) {
                    oldest_released_samenote = Some(i);
                }
            } else if d.sustained() {
                if older(oldest_sustained, i) {
                    oldest_sustained = Some(i);
                }
                if same && samenote(oldest_sustained_samenote) {
                    oldest_sustained_samenote = Some(i);
                }
            } else if d.latched() {
                if older(oldest_latched, i) {
                    oldest_latched = Some(i);
                }
                if same && samenote(oldest_latched_samenote) {
                    oldest_latched_samenote = Some(i);
                }
            } else if d.playing() {
                if older(oldest_playing, i) {
                    oldest_playing = Some(i);
                }
                if same && samenote(oldest_playing_samenote) {
                    oldest_playing_samenote = Some(i);
                }
            }
        }

        let to_kill = oldest_released_samenote
            .or(oldest_released)
            .or(oldest_sustained_samenote)
            .or(oldest_sustained)
            .or(oldest_latched_samenote)
            .or(oldest_latched)
            .or(oldest_playing_samenote)
            .or(oldest_playing);
        if let Some(t) = to_kill {
            self.entomb(t, env);
        }
    }

    pub fn enforce_voice_limit<E: ?Sized>(&mut self, limit: i32, preferred_note: i32, env: &mut E)
    where
        N: PoolNote<E>,
    {
        let mut notes_to_kill = self.get_running_voices() as i32 - limit;
        while notes_to_kill > 0 {
            notes_to_kill -= 1;
            self.limit_voice(preferred_note, env);
        }
    }

    pub fn release_playing_notes<E: ?Sized>(&mut self, env: &mut E)
    where
        N: PoolNote<E>,
    {
        let n = self.active_desc();
        for d in 0..n {
            let nd = self.ndesc[d];
            if nd.playing() || nd.sustained() || nd.latched() {
                self.ndesc[d].set_status(KEY_RELEASED);
                self.releasekey_all(d, env);
            }
        }
    }

    pub fn release_sustaining_notes<E: ?Sized>(&mut self, env: &mut E)
    where
        N: PoolNote<E>,
    {
        let n = self.active_desc();
        for d in 0..n {
            if self.ndesc[d].sustained() {
                self.ndesc[d].set_status(KEY_RELEASED);
                self.releasekey_all(d, env);
            }
        }
    }

    fn releasekey_all<E: ?Sized>(&mut self, d: usize, env: &mut E)
    where
        N: PoolNote<E>,
    {
        for s in self.active_notes_range(d) {
            if let Some(n) = self.sdesc[s].note.as_mut() {
                n.releasekey(env);
            }
        }
    }

    pub fn release<E: ?Sized>(&mut self, d: usize, env: &mut E)
    where
        N: PoolNote<E>,
    {
        self.ndesc[d].set_status(KEY_RELEASED);
        self.releasekey_all(d, env);
    }

    pub fn latch(&mut self, d: usize) {
        self.ndesc[d].set_status(KEY_LATCHED);
    }

    pub fn release_latched<E: ?Sized>(&mut self, env: &mut E)
    where
        N: PoolNote<E>,
    {
        let n = self.active_desc();
        for d in 0..n {
            if self.ndesc[d].latched() {
                self.releasekey_all(d, env);
            }
        }
    }

    pub fn kill_all_notes(&mut self) {
        let n = self.active_desc();
        for d in 0..n {
            self.kill(d);
        }
    }

    pub fn kill_note(&mut self, note: NoteT) {
        let n = self.active_desc();
        for d in 0..n {
            if self.ndesc[d].note == note {
                self.kill(d);
            }
        }
    }

    pub fn kill(&mut self, d: usize) {
        self.ndesc[d].set_status(KEY_OFF);
        for s in self.active_notes_range(d) {
            self.kill_synth(s);
        }
        if let Some(p) = self.ndesc[d].portamento_realtime.take() {
            self.free_portamento(p);
        }
    }

    pub fn kill_synth(&mut self, s: usize) {
        self.sdesc[s].note = None;
        self.needs_cleaning = true;
    }

    pub fn entomb<E: ?Sized>(&mut self, d: usize, env: &mut E)
    where
        N: PoolNote<E>,
    {
        self.ndesc[d].set_status(KEY_ENTOMBED);
        for s in self.active_notes_range(d) {
            if let Some(n) = self.sdesc[s].note.as_mut() {
                n.entomb(env);
            }
        }
    }

    pub fn cleanup(&mut self) {
        if !self.needs_cleaning {
            return;
        }
        self.needs_cleaning = false;
        let mut new_length = [0usize; POLYPHONY];
        let mut cur_length = [0usize; POLYPHONY];

        let mut last_valid_desc = 0;
        for i in 0..POLYPHONY {
            if !self.ndesc[i].off() {
                last_valid_desc = i;
            }
        }

        // Find the real numbers of allocated notes
        let mut cum_old = 0;
        for i in 0..=last_valid_desc {
            cur_length[i] = self.ndesc[i].size as usize;
            for _ in 0..self.ndesc[i].size {
                new_length[i] += self.sdesc[cum_old].note.is_some() as usize;
                cum_old += 1;
            }
        }

        // Move the note descriptors
        let mut cum_new = 0;
        for i in 0..=last_valid_desc {
            self.ndesc[i].size = new_length[i] as u8;
            if new_length[i] != 0 {
                self.ndesc[cum_new] = self.ndesc[i];
                cum_new += 1;
            } else {
                self.ndesc[i].set_status(KEY_OFF);
                if let Some(p) = self.ndesc[i].portamento_realtime.take() {
                    self.free_portamento(p);
                }
            }
        }
        for d in &mut self.ndesc[cum_new..] {
            *d = NoteDescriptor::default();
        }

        // Move the synth descriptors
        let total_notes: usize = cur_length[..=last_valid_desc].iter().sum();
        let mut cum_new = 0;
        for i in 0..total_notes {
            if self.sdesc[i].note.is_some() {
                self.sdesc.swap(cum_new, i);
                cum_new += 1;
            }
        }
        for s in &mut self.sdesc[cum_new..] {
            *s = SynthDescriptor::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct T(u32, bool);
    impl PoolNote<()> for T {
        type Legato = ();
        fn releasekey(&mut self, _: &mut ()) {
            self.1 = true;
        }
        fn entomb(&mut self, _: &mut ()) {}
        fn legatonote(&mut self, _: &(), _: &mut ()) {}
        fn clone_legato(&self, _: &mut ()) -> Self {
            T(self.0 + 100, self.1)
        }
    }

    fn sd(n: u32) -> SynthDescriptor<T> {
        SynthDescriptor {
            note: Some(Box::new(T(n, false))),
            type_: 0,
            kit: 0,
        }
    }

    #[test]
    fn insert_merge_kill_cleanup() {
        let mut p: NotePool<T> = NotePool::new();
        p.insert_note(60, 0, sd(1), None, false).unwrap();
        p.insert_note(60, 0, sd(2), None, false).unwrap(); // merges (age 0)
        p.ndesc[0].age = 1;
        p.insert_note(62, 0, sd(3), None, false).unwrap();
        assert_eq!(p.active_desc(), 2);
        assert_eq!(p.ndesc[0].size, 2);
        assert_eq!(p.active_notes_range(1), 2..3);
        p.release(0, &mut ());
        assert!(p.sdesc[0].note.as_ref().unwrap().1);
        p.kill(0);
        assert_eq!(p.active_desc(), 1);
        assert_eq!(p.ndesc[0].note, 62);
        assert_eq!(p.sdesc[0].note.as_ref().unwrap().0, 3);
        assert_eq!(p.used_synth_desc(), 1);
    }
}
