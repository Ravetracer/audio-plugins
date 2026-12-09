//! `Part` (`Misc/Part.*`): one instrument with its kit, notes and effects.
//!
//! The kit with its ADsynth, SUBsynth and PADsynth items, note on/off with
//! mono, legato, latch and portamento, the key and voice limits, the part's
//! effects and its mix.

// Written to follow the C++ line by line.
#![allow(clippy::needless_range_loop, clippy::collapsible_if)]

use crate::containers::note_pool::{NotePool, PoolNote, SynthDescriptor};
use crate::effects::effect_mgr::EffectMgr;
use crate::globals::*;
use crate::misc::microtonal::Microtonal;
use crate::params::ad_note_parameters::ADnoteParameters;
use crate::params::controller::Controller;
use crate::params::pad_note_parameters::PADnoteParameters;
use crate::params::sub_note_parameters::SUBnoteParameters;
use crate::synth::ad_note::{ADnote, NoteCtx};
use crate::synth::pad_note::PADnote;
use crate::synth::sub_note::SUBnote;
use crate::synth::portamento::{Portamento, PortamentoRealtime};
use crate::synth::synth_note::{LegatoParams, SynthParams};
use crate::time::AbsTime;
use crate::util::{limit, prng, vel_f};
use crate::xml::{Version, XmlWrapper};

pub const NUM_PART_EFX: usize = crate::globals::NUM_PART_EFX;
pub const NUM_KIT_ITEMS: usize = crate::globals::NUM_KIT_ITEMS;
pub const MAX_INFO_TEXT_SIZE: usize = 1000;

/// `Part::Info`
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub Ptype: u8,
    pub Pauthor: String,
    pub Pcomments: String,
}

/// `Part::Kit`
pub struct Kit {
    pub firstkit: bool,
    pub Penabled: bool,
    pub Pmuted: bool,
    pub Pminkey: u8,
    pub Pmaxkey: u8,
    pub Pname: String,
    pub Padenabled: bool,
    pub Psubenabled: bool,
    pub Ppadenabled: bool,
    pub Psendtoparteffect: u8,
    pub adpars: Option<Box<ADnoteParameters>>,
    pub subpars: Option<Box<SUBnoteParameters>>,
    pub padpars: Option<Box<PADnoteParameters>>,
}

impl Kit {
    fn new() -> Self {
        Kit {
            firstkit: false,
            Penabled: false,
            Pmuted: false,
            Pminkey: 0,
            Pmaxkey: 127,
            Pname: String::new(),
            Padenabled: false,
            Psubenabled: false,
            Ppadenabled: false,
            Psendtoparteffect: 0,
            adpars: None,
            subpars: None,
            padpars: None,
        }
    }

    pub fn active(&self) -> bool {
        self.Padenabled || self.Psubenabled || self.Ppadenabled
    }

    pub fn sendto(&self) -> u8 {
        limit(self.Psendtoparteffect as i32, 0, NUM_PART_EFX as i32) as u8
    }

    pub fn valid_note(&self, note: u8) -> bool {
        !self.Pmuted && self.Penabled && (self.Pminkey..=self.Pmaxkey).contains(&note)
    }
}

/// The synth notes a part plays (boxed as a whole in the pool).
#[allow(clippy::large_enum_variant)]
pub enum PartNoteKind {
    Ad(ADnote),
    Sub(SUBnote),
    Pad(PADnote),
}

/// A note in the part's pool, with the kit item it was started from.
pub struct PartNote {
    pub kit: usize,
    pub kind: PartNoteKind,
}

/// What a part hands the note pool for the notes' calls.
pub struct PartEnv<'a> {
    pub synth: &'a SynthT,
    pub time: &'a AbsTime,
    pub ctl: &'a Controller,
    pub kits: &'a mut [Kit],
}

impl<'a> PoolNote<PartEnv<'a>> for PartNote {
    type Legato = LegatoParams;

    fn releasekey(&mut self, env: &mut PartEnv<'a>) {
        let ctx = NoteCtx { synth: env.synth, time: env.time, ctl: env.ctl, portamento: &[], watch: None };
        match &mut self.kind {
            PartNoteKind::Ad(n) => {
                if let Some(p) = env.kits[self.kit].adpars.as_deref() {
                    n.releasekey(p, &ctx);
                }
            }
            PartNoteKind::Sub(n) => n.releasekey(),
            PartNoteKind::Pad(n) => {
                if let Some(p) = env.kits[self.kit].padpars.as_deref() {
                    n.releasekey(p, &ctx);
                }
            }
        }
    }

    fn entomb(&mut self, _env: &mut PartEnv<'a>) {
        match &mut self.kind {
            PartNoteKind::Ad(n) => n.entomb(),
            PartNoteKind::Sub(n) => n.entomb(),
            PartNoteKind::Pad(n) => n.entomb(),
        }
    }

    fn legatonote(&mut self, par: &LegatoParams, env: &mut PartEnv<'a>) {
        let ctx = NoteCtx { synth: env.synth, time: env.time, ctl: env.ctl, portamento: &[], watch: None };
        match &mut self.kind {
            PartNoteKind::Ad(n) => {
                if let Some(p) = env.kits[self.kit].adpars.as_deref_mut() {
                    n.legatonote(p, &ctx, par);
                }
            }
            PartNoteKind::Sub(n) => {
                if let Some(p) = env.kits[self.kit].subpars.as_deref_mut() {
                    n.legatonote(p, &ctx, par);
                }
            }
            PartNoteKind::Pad(n) => {
                if let Some(p) = env.kits[self.kit].padpars.as_deref() {
                    n.legatonote(p, par);
                }
            }
        }
    }

    fn clone_legato(&self, env: &mut PartEnv<'a>) -> Self {
        let ctx = NoteCtx { synth: env.synth, time: env.time, ctl: env.ctl, portamento: &[], watch: None };
        let kind = match &self.kind {
            PartNoteKind::Ad(n) => {
                let p = env.kits[self.kit].adpars.as_deref_mut().expect("kit without ADsynth parameters");
                PartNoteKind::Ad(n.clone_legato(p, &ctx))
            }
            PartNoteKind::Sub(n) => {
                let p = env.kits[self.kit].subpars.as_deref_mut().expect("kit without SUBsynth parameters");
                PartNoteKind::Sub(n.clone_legato(p, &ctx))
            }
            PartNoteKind::Pad(n) => {
                let p = env.kits[self.kit].padpars.as_deref_mut().expect("kit without PADsynth parameters");
                PartNoteKind::Pad(n.clone_legato(p, &ctx))
            }
        };
        PartNote { kit: self.kit, kind }
    }
}

impl PartNote {
    fn base_mut(&mut self) -> &mut crate::synth::synth_note::SynthNoteBase {
        match &mut self.kind {
            PartNoteKind::Ad(n) => n.base_mut(),
            PartNoteKind::Sub(n) => n.base_mut(),
            PartNoteKind::Pad(n) => n.base_mut(),
        }
    }

    /// `SynthNote::setVelocity`
    fn set_velocity(&mut self, velocity: f32, env: &mut PartEnv<'_>) {
        let lp = self.base_mut().set_velocity_params(velocity);
        self.legatonote(&lp, env);
        self.base_mut().after_external_legato();
    }

    /// `SynthNote::setPitch`
    fn set_pitch(&mut self, log2_freq: f32, env: &mut PartEnv<'_>) {
        let lp = self.base_mut().set_pitch_params(log2_freq);
        self.legatonote(&lp, env);
        self.base_mut().after_external_legato();
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct MonoMem {
    velocity: u8,
    note_log2_freq: f32,
}

/// A portamento the part remembers: its pool slot and its id.
type PortaRef = (usize, u64);

pub struct Part {
    pub Penabled: bool,
    pub Volume: f32,
    pub gain: f32,
    pub Ppanning: u8,
    pub panning: f32,
    pub Pminkey: u8,
    pub Pmaxkey: u8,
    pub Pkeyshift: u8,
    pub Prcvchn: u8,
    pub Pvelsns: u8,
    pub Pveloffs: u8,
    pub Pnoteon: bool,
    pub Ppolymode: bool,
    pub Plegatomode: bool,
    pub Platchmode: bool,
    pub Pkeylimit: u8,
    pub Pvoicelimit: u8,
    pub Pdrummode: bool,
    pub Pkitmode: u8,
    pub Pname: String,
    pub info: Info,
    pub partno: u8,
    pub constPowerMixing: bool,
    /// The config's `Interpolation` for PADsynth notes (0 = linear,
    /// otherwise cubic).
    pub interpolation: i32,

    pub kit: Vec<Kit>,
    pub ctl: Controller,
    pub notePool: NotePool<PartNote, PortamentoRealtime>,

    pub partefx: Vec<EffectMgr>,
    pub Pefxroute: [u8; NUM_PART_EFX],
    pub Pefxbypass: [bool; NUM_PART_EFX],

    pub partoutl: Vec<f32>,
    pub partoutr: Vec<f32>,
    partfxinputl: Vec<Vec<f32>>,
    partfxinputr: Vec<Vec<f32>>,
    tmpoutl: Vec<f32>,
    tmpoutr: Vec<f32>,

    killallnotes: bool,
    silent: bool,
    lastnote: i32,
    lastlegatomodevalid: bool,
    oldfreq_log2: f32,
    oldportamentofreq_log2: f32,
    oldportamento: Option<PortaRef>,
    legatoportamento: Option<PortaRef>,
    next_portamento_id: u64,
    monomemnotes: [i16; 256],
    monomem: [MonoMem; 256],
}

impl Part {
    /// The last note played (`lastnote`), -1 before the first.
    pub fn last_note(&self) -> i32 {
        self.lastnote
    }

    pub fn new(synth: &SynthT) -> Self {
        let bs = synth.buffersize;
        let mut kit: Vec<Kit> = (0..NUM_KIT_ITEMS).map(|_| Kit::new()).collect();
        kit[0].adpars = Some(Box::new(ADnoteParameters::new(synth)));
        let mut p = Part {
            Penabled: false,
            Volume: 0.0,
            gain: 0.0,
            Ppanning: 64,
            panning: 0.5,
            Pminkey: 0,
            Pmaxkey: 127,
            Pkeyshift: 64,
            Prcvchn: 0,
            Pvelsns: 64,
            Pveloffs: 64,
            Pnoteon: true,
            Ppolymode: true,
            Plegatomode: false,
            Platchmode: false,
            Pkeylimit: 15,
            Pvoicelimit: 0,
            Pdrummode: false,
            Pkitmode: 0,
            Pname: String::new(),
            info: Info::default(),
            partno: 0,
            constPowerMixing: true,
            interpolation: 0,
            kit,
            ctl: Controller::new(),
            notePool: NotePool::new(),
            partefx: (0..NUM_PART_EFX).map(|_| EffectMgr::new(synth, true)).collect(),
            Pefxroute: [0; NUM_PART_EFX],
            Pefxbypass: [false; NUM_PART_EFX],
            partoutl: vec![0.0; bs],
            partoutr: vec![0.0; bs],
            partfxinputl: (0..=NUM_PART_EFX).map(|_| vec![0.0; bs]).collect(),
            partfxinputr: (0..=NUM_PART_EFX).map(|_| vec![0.0; bs]).collect(),
            tmpoutl: vec![0.0; bs],
            tmpoutr: vec![0.0; bs],
            killallnotes: false,
            silent: false,
            lastnote: -1,
            lastlegatomodevalid: false,
            oldfreq_log2: -1.0,
            oldportamentofreq_log2: 0.0,
            oldportamento: None,
            legatoportamento: None,
            next_portamento_id: 1,
            monomemnotes: [-1; 256],
            monomem: [MonoMem::default(); 256],
        };
        p.monomem_clear();
        p.cleanup(synth, false);
        p.lastnote = -1;
        p.defaults();
        p
    }

    pub fn defaults(&mut self) {
        self.Penabled = false;
        self.Pminkey = 0;
        self.Pmaxkey = 127;
        self.Pnoteon = true;
        self.Ppolymode = true;
        self.Plegatomode = false;
        self.set_volume_db(0.0);
        self.Pkeyshift = 64;
        self.Prcvchn = 0;
        self.set_ppanning(64);
        self.Pvelsns = 64;
        self.Pveloffs = 64;
        self.Pkeylimit = 15;
        self.Pvoicelimit = 0;
        self.defaultsinstrument();
        self.ctl.defaults();
    }

    pub fn defaultsinstrument(&mut self) {
        self.Pname.clear();

        self.info.Ptype = 0;
        self.info.Pauthor.clear();
        self.info.Pcomments.clear();
        self.Pkitmode = 0;
        self.Pdrummode = false;

        for n in 0..NUM_KIT_ITEMS {
            let k = &mut self.kit[n];
            k.firstkit = false;
            k.Pmuted = false;
            k.Pminkey = 0;
            k.Pmaxkey = 127;
            k.Padenabled = false;
            k.Psubenabled = false;
            k.Ppadenabled = false;
            k.Pname.clear();
            k.Psendtoparteffect = 0;
            if n != 0 {
                self.setkititemstatus(n, false);
            }
        }
        self.kit[0].firstkit = true;
        self.kit[0].Penabled = true;
        self.kit[0].Padenabled = true;
        if let Some(p) = self.kit[0].adpars.as_mut() {
            p.defaults();
        }

        for nefx in 0..NUM_PART_EFX {
            self.partefx[nefx].defaults();
            self.Pefxroute[nefx] = 0; // route to next effect
        }
    }

    /// Cleanup the part.
    pub fn cleanup(&mut self, synth: &SynthT, final_: bool) {
        self.notePool.kill_all_notes();
        let bs = synth.buffersize;
        for i in 0..bs {
            self.partoutl[i] = if final_ { 0.0 } else { synth.denormalkillbuf[i] };
            self.partoutr[i] = if final_ { 0.0 } else { synth.denormalkillbuf[i] };
        }
        self.ctl.resetall();
        for e in &mut self.partefx {
            e.cleanup();
        }
        for n in 0..=NUM_PART_EFX {
            for i in 0..bs {
                self.partfxinputl[n][i] = if final_ { 0.0 } else { synth.denormalkillbuf[i] };
                self.partfxinputr[n][i] = if final_ { 0.0 } else { synth.denormalkillbuf[i] };
            }
        }
        self.drain_portamento();
    }

    fn is_mono_mode(&self) -> bool {
        !self.Ppolymode && !self.Plegatomode
    }
    fn is_legato_mode(&self) -> bool {
        self.Plegatomode && !self.Pdrummode
    }
    fn is_non_kit(&self) -> bool {
        self.Pkitmode == 0
    }
    fn is_single_kit(&self) -> bool {
        self.Pkitmode == 2
    }

    fn kit_usage(&self, note: u8) -> usize {
        let mode = self.Pkitmode;
        let non_kit = mode == 0;
        let singl_kit = mode == 2;
        let mut synth_usage = 0;
        for item in &self.kit {
            if !non_kit && !item.valid_note(note) {
                continue;
            }
            synth_usage += item.Padenabled as usize;
            synth_usage += item.Psubenabled as usize;
            synth_usage += item.Ppadenabled as usize;

            // Partial Kit Use
            if non_kit || (singl_kit && item.active()) {
                break;
            }
        }
        synth_usage
    }

    /// The pool's portamento cleanup callback, run late: see
    /// `NotePool::freed_portamento`.
    fn drain_portamento(&mut self) {
        for p in self.notePool.freed_portamento.drain(..) {
            if self.oldportamento.map(|o| o.1) == Some(p.id) {
                // Since the last note is going away, capture the
                // portamento:ed pitch offset to our saved previous note.
                // This will be our starting point for the next glide.
                if p.portamento.active {
                    self.oldportamentofreq_log2 += p.portamento.freqdelta_log2;
                }
                self.oldportamento = None;
            }
            if self.legatoportamento.map(|o| o.1) == Some(p.id) {
                self.legatoportamento = None;
            }
        }
    }

    fn porta(&self, r: Option<PortaRef>) -> Option<&PortamentoRealtime> {
        let (slot, id) = r?;
        self.notePool.portamento[slot].as_ref().filter(|p| p.id == id)
    }

    /// `getNoteLog2Freq`
    pub fn get_note_log2_freq(&self, microtonal: &Microtonal, masterkeyshift: i32, note_log2_freq: &mut f32) -> bool {
        if self.Pdrummode {
            *note_log2_freq += 440.0f32.log2() - 69.0 / 12.0;
            return true;
        }
        microtonal.updatenotefreq_log2(note_log2_freq, self.Pkeyshift as i32 - 64 + masterkeyshift)
    }

    /// `NoteOn(note, vel, shift, log2_freq)`
    pub fn note_on(
        &mut self,
        synth: &SynthT,
        time: &AbsTime,
        microtonal: &Microtonal,
        note: u8,
        vel: u8,
        shift: i32,
        mut log2_freq: f32,
    ) -> bool {
        self.get_note_log2_freq(microtonal, shift, &mut log2_freq)
            && self.note_on_internal(synth, time, note, vel, log2_freq)
    }

    pub fn note_on_internal(
        &mut self,
        synth: &SynthT,
        time: &AbsTime,
        note: u8,
        velocity: u8,
        note_log2_freq: f32,
    ) -> bool {
        self.drain_portamento();
        // Verify Basic Mode and sanity
        let isRunningNote = self.notePool.exists_running_note();
        let doingLegato = isRunningNote && self.is_legato_mode() && self.lastlegatomodevalid;

        if !self.Pnoteon || !(self.Pminkey..=self.Pmaxkey).contains(&note) || self.notePool.full() {
            return false;
        }
        let usage = self.kit_usage(note);
        if self.notePool.synth_full(usage) {
            return false;
        }

        self.verify_key_mode();

        // Preserve Note Stack
        if self.is_mono_mode() || self.is_legato_mode() {
            self.monomem_push(note);
            self.monomem[note as usize].velocity = velocity;
            self.monomem[note as usize].note_log2_freq = note_log2_freq;
        } else if !self.monomem_empty() {
            self.monomem_clear();
        }

        // Mono/Legato Release old notes
        if self.is_mono_mode() || (self.is_legato_mode() && !doingLegato) {
            let Part { notePool, kit, ctl, .. } = self;
            let mut env = PartEnv { synth, time, ctl, kits: kit };
            notePool.release_playing_notes(&mut env);
        }

        self.lastlegatomodevalid = self.is_legato_mode();

        // Compute Note Parameters
        let vel = self.get_velocity(velocity, self.Pvelsns, self.Pveloffs);

        // Portamento
        self.lastnote = note as i32;
        // check if first note is played
        if self.oldfreq_log2 < 0.0 {
            self.oldfreq_log2 = note_log2_freq;
        }

        self.drain_portamento();
        let mut portamento_realtime: Option<usize> = None;
        // If there is a currently ongoing glide, shift the starting point
        // for any new portamento to where the current glide is right now
        if let Some(p) = self.porta(self.oldportamento) {
            if p.portamento.active {
                self.oldportamentofreq_log2 += p.portamento.freqdelta_log2;
            }
        }
        let portamento = Portamento::new(
            &self.ctl,
            synth,
            isRunningNote,
            self.oldfreq_log2,
            self.oldportamentofreq_log2,
            note_log2_freq,
        );
        let mut new_ref: Option<PortaRef> = None;
        if portamento.active {
            // If we're doing legato and we already have a portamento
            // structure, reuse it.
            let reuse = if doingLegato { self.porta(self.legatoportamento).map(|_| self.legatoportamento.unwrap()) } else { None };
            if let Some((slot, id)) = reuse {
                portamento_realtime = Some(slot);
                if let Some(p) = self.notePool.portamento[slot].as_mut() {
                    p.portamento = portamento;
                }
                new_ref = Some((slot, id));
            } else {
                // Create new one if we don't already have one, or for each
                // note in poly/mono mode
                let id = self.next_portamento_id;
                self.next_portamento_id += 1;
                if let Some(slot) = self.notePool.add_portamento(PortamentoRealtime::new(id, portamento)) {
                    portamento_realtime = Some(slot);
                    new_ref = Some((slot, id));
                    if doingLegato {
                        self.legatoportamento = new_ref;
                    }
                }
            }
        }

        // Save note freq and pointer to portamento state for next note
        self.oldfreq_log2 = note_log2_freq;
        self.oldportamentofreq_log2 = self.oldfreq_log2;
        self.oldportamento = new_ref;

        let Part { notePool, kit, ctl, .. } = self;
        let mut env = PartEnv { synth, time, ctl, kits: kit };

        // Adjust Existing Notes
        if doingLegato {
            let pars = LegatoParams {
                velocity: vel,
                portamento: portamento_realtime,
                note_log2_freq,
                externcall: true,
                seed: prng(),
            };
            notePool.apply_legato(note, &pars, portamento_realtime, &mut env);
            return true;
        }

        // We know now that we are not doing legato, so we destroy the
        // reference to the previous legato portamento info so we don't try
        // to reuse it
        self.legatoportamento = None;

        if self.Ppolymode {
            let Part { notePool, kit, ctl, .. } = self;
            let mut env = PartEnv { synth, time, ctl, kits: kit };
            notePool.make_unsustainable(note, &mut env);
        }

        // in latch mode release latched notes before creating the new one
        if self.Platchmode {
            let Part { notePool, kit, ctl, .. } = self;
            let mut env = PartEnv { synth, time, ctl, kits: kit };
            notePool.release_latched(&mut env);
        }

        // Create New Notes
        for i in 0..NUM_KIT_ITEMS {
            if self.Pkitmode != 0 && !self.kit[i].valid_note(note) {
                continue;
            }

            let pars = SynthParams {
                velocity: vel,
                portamento: portamento_realtime,
                note_log2_freq,
                quiet: false,
                seed: prng(),
            };
            let sendto = if self.Pkitmode != 0 { self.kit[i].sendto() } else { 0 };

            // Enforce voice limit, before we trigger new note
            self.limit_voices(synth, time, note as i32);

            let cpm = self.constPowerMixing;
            let Part { notePool, kit, ctl, .. } = self;
            if kit[i].Padenabled {
                if let Some(adpars) = kit[i].adpars.as_deref_mut() {
                    let ctx = NoteCtx { synth, time, ctl, portamento: &[], watch: None };
                    let n = ADnote::new(adpars, &ctx, &pars, cpm);
                    let _ = notePool.insert_note(
                        note,
                        sendto,
                        SynthDescriptor {
                            note: Some(Box::new(PartNote { kit: i, kind: PartNoteKind::Ad(n) })),
                            type_: 0,
                            kit: i as u8,
                        },
                        portamento_realtime,
                        false,
                    );
                }
            }
            if kit[i].Psubenabled {
                if let Some(subpars) = kit[i].subpars.as_deref_mut() {
                    let ctx = NoteCtx { synth, time, ctl, portamento: &[], watch: None };
                    let n = SUBnote::new(subpars, &ctx, &pars, cpm);
                    let _ = notePool.insert_note(
                        note,
                        sendto,
                        SynthDescriptor {
                            note: Some(Box::new(PartNote { kit: i, kind: PartNoteKind::Sub(n) })),
                            type_: 1,
                            kit: i as u8,
                        },
                        portamento_realtime,
                        false,
                    );
                }
            }
            if kit[i].Ppadenabled {
                if let Some(padpars) = kit[i].padpars.as_deref_mut() {
                    let ctx = NoteCtx { synth, time, ctl, portamento: &[], watch: None };
                    let n = PADnote::new(padpars, &ctx, &pars, self.interpolation, cpm);
                    let _ = notePool.insert_note(
                        note,
                        sendto,
                        SynthDescriptor {
                            note: Some(Box::new(PartNote { kit: i, kind: PartNoteKind::Pad(n) })),
                            type_: 2,
                            kit: i as u8,
                        },
                        portamento_realtime,
                        false,
                    );
                }
            }

            // Partial Kit Use
            if self.is_non_kit() || (self.is_single_kit() && self.kit[i].active()) {
                break;
            }
        }

        if self.is_legato_mode() {
            let Part { notePool, kit, ctl, .. } = self;
            let mut env = PartEnv { synth, time, ctl, kits: kit };
            notePool.upgrade_to_legato(&mut env);
        }

        // Enforce the key limit
        self.setkeylimit(synth, time, self.Pkeylimit);
        true
    }

    /// Release the key.
    pub fn note_off(&mut self, synth: &SynthT, time: &AbsTime, note: u8) {
        // This note is released, so we remove it from the list.
        if !self.monomem_empty() {
            self.monomem_pop(note);
        }

        let n = self.notePool.active_desc();
        for d in 0..n {
            let desc = self.notePool.ndesc[d];
            if desc.note != note || !desc.playing() {
                continue;
            }
            if self.Platchmode {
                // if latch is on we ignore noteoff, but set the state to latched
                self.notePool.latch(d);
            } else if self.ctl.sustain.sustain == 0 {
                // the sustain pedal is not pushed
                if (self.is_mono_mode() || self.is_legato_mode()) && !self.monomem_empty() {
                    self.mono_mem_renote(synth, time); // Play most recent still active note
                } else {
                    let Part { notePool, kit, ctl, .. } = self;
                    let mut env = PartEnv { synth, time, ctl, kits: kit };
                    notePool.release(d, &mut env);
                }
            } else {
                // the sustain pedal is pushed
                if desc.can_sustain() {
                    self.notePool.ndesc[d].do_sustain();
                } else {
                    let Part { notePool, kit, ctl, .. } = self;
                    let mut env = PartEnv { synth, time, ctl, kits: kit };
                    notePool.release(d, &mut env);
                }
            }
        }
    }

    /// Call NoteOn(...) with the most recent still held key as new note.
    fn mono_mem_renote(&mut self, synth: &SynthT, time: &AbsTime) {
        let mmrtempnote = self.monomem_back() as u8; // Last list element.
        self.monomem_pop(mmrtempnote); // We remove it, will be added again in NoteOn(...).
        let m = self.monomem[mmrtempnote as usize];
        self.note_on_internal(synth, time, mmrtempnote, m.velocity, m.note_log2_freq);
    }

    pub fn get_velocity(&self, velocity: u8, velocity_sense: u8, velocity_offset: u8) -> f32 {
        // compute sense function
        let vel = vel_f(velocity as f32 * (1.0 / 127.0), velocity_sense);
        // compute the velocity offset
        limit(vel + (velocity_offset as f32 - 64.0) * (1.0 / 64.0), 0.0, 1.0)
    }

    fn verify_key_mode(&mut self) {
        if self.Plegatomode && !self.Pdrummode && self.Ppolymode {
            self.Plegatomode = false;
        }
    }

    /// Set Part's key limit.
    pub fn setkeylimit(&mut self, synth: &SynthT, time: &AbsTime, Pkeylimit_: u8) {
        self.Pkeylimit = Pkeylimit_;
        let mut keylimit = self.Pkeylimit as i32;
        if keylimit == 0 {
            keylimit = POLYPHONY as i32 - 5;
        }
        if self.notePool.get_running_notes() as i32 >= keylimit {
            let Part { notePool, kit, ctl, .. } = self;
            let mut env = PartEnv { synth, time, ctl, kits: kit };
            notePool.enforce_key_limit(keylimit, &mut env);
        }
    }

    /// Set Part's voice limit.
    pub fn setvoicelimit(&mut self, synth: &SynthT, time: &AbsTime, Pvoicelimit_: u8) {
        self.Pvoicelimit = Pvoicelimit_;
        self.limit_voices(synth, time, -1);
    }

    /// Enforce voice limit.
    fn limit_voices(&mut self, synth: &SynthT, time: &AbsTime, new_note: i32) {
        let mut voicelimit = self.Pvoicelimit as i32;
        if voicelimit == 0 {
            // voice limit disabled
            return;
        }
        // If we're called because a new note is imminent, we need to
        // enforce one less note than the limit, so we don't go above the
        // limit when the new note is triggered.
        if new_note >= 0 {
            voicelimit -= 1;
        }
        let running_voices = self.notePool.get_running_voices() as i32;
        if running_voices >= voicelimit {
            let Part { notePool, kit, ctl, .. } = self;
            let mut env = PartEnv { synth, time, ctl, kits: kit };
            notePool.enforce_voice_limit(voicelimit, new_note, &mut env);
        }
    }

    /// `ReleaseAllKeys`
    pub fn release_all_keys(&mut self, synth: &SynthT, time: &AbsTime) {
        // Clear all notes from list.
        self.monomem_clear();

        let n = self.notePool.active_desc();
        for d in 0..n {
            let desc = self.notePool.ndesc[d];
            if !desc.playing() {
                continue;
            }
            if self.Platchmode {
                // if latch is on we ignore noteoff, but set the state to latched
                self.notePool.latch(d);
            } else if self.ctl.sustain.sustain == 0 || !desc.can_sustain() {
                let Part { notePool, kit, ctl, .. } = self;
                let mut env = PartEnv { synth, time, ctl, kits: kit };
                notePool.release(d, &mut env);
            } else {
                self.notePool.ndesc[d].do_sustain();
            }
        }
    }

    /// `ReleaseSustainedKeys`
    pub fn release_sustained_keys(&mut self, synth: &SynthT, time: &AbsTime) {
        // Let's call MonoMemRenote() on some conditions:
        if (self.is_mono_mode() || self.is_legato_mode())
            && !self.monomem_empty()
            && self.monomem_back() as i32 != self.lastnote
        {
            // Sustain controller manipulation would cause repeated same note
            // respawn without this check.
            self.mono_mem_renote(synth, time); // To play most recent still held note.
        }
        let Part { notePool, kit, ctl, .. } = self;
        let mut env = PartEnv { synth, time, ctl, kits: kit };
        notePool.release_sustaining_notes(&mut env);
    }

    /// Calls `f` on every synth note of the playing descriptors of `note`.
    fn for_playing_notes(
        &mut self,
        synth: &SynthT,
        time: &AbsTime,
        note: u8,
        mut f: impl FnMut(&mut PartNote, &mut PartEnv<'_>),
    ) {
        let n = self.notePool.active_desc();
        let Part { notePool, kit, ctl, .. } = self;
        let mut env = PartEnv { synth, time, ctl, kits: kit };
        for d in 0..n {
            let desc = notePool.ndesc[d];
            if desc.note != note || !desc.playing() {
                continue;
            }
            for s in notePool.active_notes_range(d) {
                if let Some(sn) = notePool.sdesc[s].note.as_mut() {
                    f(sn, &mut env);
                }
            }
        }
    }

    /// `PolyphonicAftertouch`
    pub fn polyphonic_aftertouch(&mut self, synth: &SynthT, time: &AbsTime, note: u8, mut velocity: u8) {
        if !self.Pnoteon || note < self.Pminkey || note > self.Pmaxkey || self.Pdrummode {
            return;
        }
        // Don't allow the velocity to reach zero. Keep it alive until note off.
        if velocity == 0 {
            velocity = 1;
        }
        // MonoMem stuff:
        if !self.Ppolymode {
            self.monomem[note as usize].velocity = velocity;
        }
        let vel = self.get_velocity(velocity, self.Pvelsns, self.Pveloffs);
        self.for_playing_notes(synth, time, note, |sn, env| sn.set_velocity(vel, env));
    }

    /// `SetController(type, par)`
    pub fn set_controller(&mut self, synth: &SynthT, time: &AbsTime, type_: i32, par: i32) {
        use midi_controllers::*;
        match type_ {
            C_PITCHWHEEL => self.ctl.setpitchwheel(par),
            C_EXPRESSION => {
                self.ctl.setexpression(par);
                self.set_volume_db(self.Volume); // update the volume
            }
            C_PORTAMENTO => self.ctl.setportamento(par),
            C_PANNING => {
                self.ctl.setpanning(par);
                self.set_ppanning(self.Ppanning); // update the panning
            }
            C_FILTERCUTOFF => self.ctl.setfiltercutoff(par),
            C_FILTERQ => self.ctl.setfilterq(par),
            C_BANDWIDTH => self.ctl.setbandwidth(par),
            C_MODWHEEL => self.ctl.setmodwheel(par),
            C_FMAMP => self.ctl.setfmamp(par),
            C_VOLUME => {
                self.ctl.setvolume(par);
                if self.ctl.volume.receive {
                    self.set_volume_db(Self::volume127_to_db((self.ctl.volume.volume * 127.0) as u8));
                } else {
                    self.set_volume_db(self.Volume);
                }
            }
            C_SUSTAIN => {
                self.ctl.setsustain(par);
                if self.ctl.sustain.sustain == 0 {
                    self.release_sustained_keys(synth, time);
                }
            }
            C_ALLSOUNDSOFF => self.all_notes_off(), // Panic
            C_RESETALLCONTROLLERS => {
                self.ctl.resetall();
                self.release_sustained_keys(synth, time);
                if self.ctl.volume.receive {
                    self.set_volume_db(Self::volume127_to_db((self.ctl.volume.volume * 127.0) as u8));
                } else {
                    self.set_volume_db(self.Volume);
                }
                self.set_ppanning(self.Ppanning); // update the panning
                for k in self.kit.iter_mut() {
                    if let Some(ad) = k.adpars.as_deref_mut() {
                        ad.GlobalPar.Reson.sendcontroller(C_RESONANCE_CENTER, 1.0);
                        ad.GlobalPar.Reson.sendcontroller(C_RESONANCE_BANDWIDTH, 1.0);
                    }
                }
            }
            C_ALLNOTESOFF => self.release_all_keys(synth, time),
            C_RESONANCE_CENTER => {
                self.ctl.setresonancecenter(par);
                let v = self.ctl.resonancecenter.relcenter;
                for k in self.kit.iter_mut() {
                    if let Some(ad) = k.adpars.as_deref_mut() {
                        ad.GlobalPar.Reson.sendcontroller(C_RESONANCE_CENTER, v);
                    }
                }
            }
            C_RESONANCE_BANDWIDTH => {
                self.ctl.setresonancebw(par);
                let v = self.ctl.resonancebandwidth.relbw;
                for k in self.kit.iter_mut() {
                    if let Some(ad) = k.adpars.as_deref_mut() {
                        ad.GlobalPar.Reson.sendcontroller(C_RESONANCE_BANDWIDTH, v);
                    }
                }
            }
            _ => {}
        }
    }

    /// `SetController(type, note, value, masterkeyshift)`: per-note controllers.
    pub fn set_note_controller(
        &mut self,
        synth: &SynthT,
        time: &AbsTime,
        microtonal: &Microtonal,
        type_: i32,
        note: u8,
        mut value: f32,
        masterkeyshift: i32,
    ) {
        use midi_controllers::*;
        if !self.Pnoteon || note < self.Pminkey || note > self.Pmaxkey || self.Pdrummode {
            return;
        }
        match type_ {
            C_AFTERTOUCH => self.polyphonic_aftertouch(synth, time, note, value.floor() as u8),
            C_PITCH => {
                if !self.get_note_log2_freq(microtonal, masterkeyshift, &mut value) {
                    return;
                }
                // Make sure MonoMem's frequency information is kept up to date
                if !self.Ppolymode {
                    self.monomem[note as usize].note_log2_freq = value;
                }
                self.for_playing_notes(synth, time, note, |sn, env| sn.set_pitch(value, env));
            }
            C_FILTERCUTOFF => {
                self.for_playing_notes(synth, time, note, |sn, env| {
                    sn.base_mut().set_filter_cutoff(env.ctl, value)
                });
            }
            _ => {}
        }
    }

    /// Prepare all notes to be turned off.
    pub fn all_notes_off(&mut self) {
        self.killallnotes = true;
    }

    /// Compute the part's samples into `partoutl`/`partoutr`.
    /// `watch`: the master's watch points and this part's index.
    pub fn compute_part_smps(
        &mut self,
        synth: &SynthT,
        time: &AbsTime,
        watch: Option<(&crate::misc::watch::WatchManager, usize)>,
    ) {
        let bs = synth.buffersize;
        // When being disabled, AllNotesOff has set killallnotes, which lets
        // the notes end and fades this buffer out; after that the output
        // stays 0 until enabled again.
        if !self.Penabled && !self.killallnotes {
            // We only need to clear the output buffer once when disabled
            if !self.silent {
                self.partoutl.fill(0.0);
                self.partoutr.fill(0.0);
                self.silent = true;
            }
            return;
        }
        self.silent = false;

        for nefx in 0..=NUM_PART_EFX {
            self.partfxinputl[nefx].fill(0.0);
            self.partfxinputr[nefx].fill(0.0);
        }

        let n = self.notePool.active_desc();
        for d in 0..n {
            self.notePool.ndesc[d].age += 1;
            let sendto = self.notePool.ndesc[d].sendto as usize;
            for s in self.notePool.active_notes_range(d) {
                let Part { notePool, kit, ctl, tmpoutl, tmpoutr, partfxinputl, partfxinputr, .. } = self;
                let NotePool { sdesc, portamento, .. } = notePool;
                let Some(note) = sdesc[s].note.as_deref_mut() else { continue };
                let watch = watch.map(|(wm, part)| crate::misc::watch::WatchPrefix { wm, part, kit: note.kit });
                let ctx = NoteCtx { synth, time, ctl, portamento, watch };
                let finished = match &mut note.kind {
                    PartNoteKind::Ad(n) => {
                        let p = kit[note.kit].adpars.as_deref_mut().expect("kit without ADsynth parameters");
                        n.noteout(p, &ctx, tmpoutl, tmpoutr);
                        n.finished()
                    }
                    PartNoteKind::Sub(n) => {
                        let p = kit[note.kit].subpars.as_deref_mut().expect("kit without SUBsynth parameters");
                        n.noteout(p, &ctx, tmpoutl, tmpoutr);
                        n.finished()
                    }
                    PartNoteKind::Pad(n) => {
                        let p = kit[note.kit].padpars.as_deref().expect("kit without PADsynth parameters");
                        n.noteout(p, &ctx, tmpoutl, tmpoutr);
                        n.finished()
                    }
                };
                for i in 0..bs {
                    // add the note to part(mix)
                    partfxinputl[sendto][i] += tmpoutl[i];
                    partfxinputr[sendto][i] += tmpoutr[i];
                }
                if finished {
                    notePool.kill_synth(s);
                }
            }
            if let Some(slot) = self.notePool.ndesc[d].portamento_realtime {
                if let Some(p) = self.notePool.portamento[slot].as_mut() {
                    p.portamento.update();
                }
            }
        }

        // Apply part's effects and mix them
        for nefx in 0..NUM_PART_EFX {
            let (inl, restl) = self.partfxinputl.split_at_mut(nefx + 1);
            let (inr, restr) = self.partfxinputr.split_at_mut(nefx + 1);
            let (inl, inr) = (&mut inl[nefx], &mut inr[nefx]);
            if !self.Pefxbypass[nefx] {
                let efx = &mut self.partefx[nefx];
                efx.out(inl, inr, time);
                if self.Pefxroute[nefx] == 2 {
                    for i in 0..bs {
                        restl[0][i] += efx.efxoutl[i];
                        restr[0][i] += efx.efxoutr[i];
                    }
                }
            }
            let routeto = if self.Pefxroute[nefx] == 0 { 0 } else { NUM_PART_EFX - nefx - 1 };
            for i in 0..bs {
                restl[routeto][i] += inl[i];
                restr[routeto][i] += inr[i];
            }
        }
        self.partoutl.copy_from_slice(&self.partfxinputl[NUM_PART_EFX]);
        self.partoutr.copy_from_slice(&self.partfxinputr[NUM_PART_EFX]);

        if self.killallnotes {
            for i in 0..bs {
                let tmp = (synth.buffersize_f - i as f32) / synth.buffersize_f;
                self.partoutl[i] *= tmp;
                self.partoutr[i] *= tmp;
            }
            self.notePool.kill_all_notes();
            self.monomem_clear();
            self.killallnotes = false;
            for e in &mut self.partefx {
                e.cleanup();
            }
        }
        self.drain_portamento();
    }

    pub fn volume127_to_db(volume_: u8) -> f32 {
        (volume_ as f32 - 96.0) * ((1.0 / 96.0) * 40.0)
    }

    pub fn set_volume_db(&mut self, mut Volume_: f32) {
        // Fixes bug with invalid loading
        if (Volume_ - 50.0).abs() < 0.001 {
            Volume_ = 0.0;
        }
        Volume_ = limit(Volume_, -40.0, 13.333);
        self.Volume = Volume_;
        let volume = db2rap(Volume_);
        self.gain = volume * self.ctl.expression.relvolume;
    }

    pub fn set_ppanning(&mut self, Ppanning_: u8) {
        self.Ppanning = Ppanning_;
        self.panning = limit(self.Ppanning as f32 * (1.0 / 127.0) + self.ctl.panning.pan, 0.0, 1.0);
    }

    /// Enable or disable a kit item.
    pub fn setkititemstatus(&mut self, kititem: usize, Penabled_: bool) {
        // nonexistent kit item and the first kit item is always enabled
        if kititem == 0 || kititem >= NUM_KIT_ITEMS {
            return;
        }
        if self.kit[kititem].Penabled == Penabled_ {
            return;
        }
        self.kit[kititem].Penabled = Penabled_;
        if !Penabled_ {
            self.kit[kititem].adpars = None;
            self.kit[kititem].subpars = None;
            self.kit[kititem].padpars = None;
            self.kit[kititem].Pname.clear();
            self.notePool.kill_all_notes();
        } else {
            // Enabling needs the synth for the parameters: enable_kit_item.
        }
    }

    /// `setkititemstatus(kititem, true)` for a kit item, which needs the
    /// synth to build its parameters.
    pub fn enable_kit_item(&mut self, synth: &SynthT, kititem: usize) {
        if kititem == 0 || kititem >= NUM_KIT_ITEMS || self.kit[kititem].Penabled {
            return;
        }
        self.kit[kititem].Penabled = true;
        self.kit[kititem].adpars = Some(Box::new(ADnoteParameters::new(synth)));
        self.kit[kititem].subpars = Some(Box::new(SUBnoteParameters::new()));
        self.kit[kititem].padpars = Some(Box::new(PADnoteParameters::new(synth)));
    }

    // monomem: the list of held keys for mono and legato

    fn monomem_push(&mut self, note: u8) {
        if self.monomemnotes.contains(&(note as i16)) {
            return;
        }
        for i in (0..=254).rev() {
            self.monomemnotes[i + 1] = self.monomemnotes[i];
        }
        self.monomemnotes[0] = note as i16;
    }

    fn monomem_pop(&mut self, note: u8) {
        let mut note_pos = None;
        for i in 0..256 {
            if self.monomemnotes[i] == note as i16 {
                note_pos = Some(i);
            }
        }
        if let Some(pos) = note_pos {
            for i in pos..255 {
                self.monomemnotes[i] = self.monomemnotes[i + 1];
            }
            self.monomemnotes[255] = -1;
        }
    }

    fn monomem_back(&self) -> i16 {
        self.monomemnotes[0]
    }

    fn monomem_empty(&self) -> bool {
        self.monomemnotes[0] == -1
    }

    fn monomem_clear(&mut self) {
        self.monomemnotes = [-1; 256];
    }

    // XML

    /// `loadXMLinstrument`
    pub fn load_xml_instrument(&mut self, synth: &SynthT, path: &std::path::Path) -> Result<(), String> {
        let mut xml = XmlWrapper::new();
        xml.load_xml_file(path).map_err(|e| format!("{e:?}"))?;
        if !xml.enterbranch("INSTRUMENT") {
            return Err("no INSTRUMENT branch".into());
        }
        self.getfrom_xml_instrument(synth, &mut xml);
        xml.exitbranch();
        Ok(())
    }

    /// `getfromXMLinstrument`
    pub fn getfrom_xml_instrument(&mut self, synth: &SynthT, xml: &mut XmlWrapper) {
        self.constPowerMixing = *xml.fileversion() >= Version::new(3, 0, 7);

        if xml.enterbranch("INFO") {
            self.Pname = xml.getparstr("name", "");
            self.info.Pauthor = xml.getparstr_max("author", MAX_INFO_TEXT_SIZE);
            self.info.Pcomments = xml.getparstr_max("comments", MAX_INFO_TEXT_SIZE);
            self.info.Ptype = xml.getpar("type", self.info.Ptype as i32, 0, 16) as u8;
            xml.exitbranch();
        }

        if xml.enterbranch("INSTRUMENT_KIT") {
            self.Pkitmode = xml.getpar127("kit_mode", self.Pkitmode as i32) as u8;
            self.Pdrummode = xml.getparbool("drum_mode", self.Pdrummode);

            self.setkititemstatus(0, false);
            for i in 0..NUM_KIT_ITEMS {
                if !xml.enterbranch_id("INSTRUMENT_KIT_ITEM", i as i32) {
                    continue;
                }
                let enabled = xml.getparbool("enabled", false);
                if enabled {
                    self.enable_kit_item(synth, i);
                } else {
                    self.setkititemstatus(i, false);
                }

                // the first kit item is always enabled
                if i == 0 {
                    self.kit[i].Penabled = true;
                }

                if !self.kit[i].Penabled {
                    xml.exitbranch();
                    continue;
                }

                let k = &mut self.kit[i];
                k.Pname = xml.getparstr("name", "");

                k.Pmuted = xml.getparbool("muted", k.Pmuted);
                k.Pminkey = xml.getpar127("min_key", k.Pminkey as i32) as u8;
                k.Pmaxkey = xml.getpar127("max_key", k.Pmaxkey as i32) as u8;

                k.Psendtoparteffect =
                    xml.getpar127("send_to_instrument_effect", k.Psendtoparteffect as i32) as u8;

                k.Padenabled = xml.getparbool("add_enabled", k.Padenabled);
                if xml.enterbranch("ADD_SYNTH_PARAMETERS") {
                    if k.adpars.is_none() {
                        k.adpars = Some(Box::new(ADnoteParameters::new(synth)));
                    }
                    k.adpars.as_mut().unwrap().getfrom_xml(xml);
                    xml.exitbranch();
                }

                k.Psubenabled = xml.getparbool("sub_enabled", k.Psubenabled);
                if xml.enterbranch("SUB_SYNTH_PARAMETERS") {
                    if k.subpars.is_none() {
                        k.subpars = Some(Box::new(SUBnoteParameters::new()));
                    }
                    k.subpars.as_mut().unwrap().getfrom_xml(xml);
                    xml.exitbranch();
                }

                k.Ppadenabled = xml.getparbool("pad_enabled", k.Ppadenabled);
                if xml.enterbranch("PAD_SYNTH_PARAMETERS") {
                    if k.padpars.is_none() {
                        k.padpars = Some(Box::new(PADnoteParameters::new(synth)));
                    }
                    k.padpars.as_mut().unwrap().getfrom_xml(xml);
                    xml.exitbranch();
                }

                xml.exitbranch();
            }

            xml.exitbranch();
        }

        if xml.enterbranch("INSTRUMENT_EFFECTS") {
            for nefx in 0..NUM_PART_EFX {
                if !xml.enterbranch_id("INSTRUMENT_EFFECT", nefx as i32) {
                    continue;
                }
                if xml.enterbranch("EFFECT") {
                    self.partefx[nefx].getfrom_xml(xml);
                    xml.exitbranch();
                }

                self.Pefxroute[nefx] =
                    xml.getpar("route", self.Pefxroute[nefx] as i32, 0, NUM_PART_EFX as i32) as u8;
                if self.Pefxroute[nefx] > 2 {
                    // fix for broken savefiles
                    self.Pefxroute[nefx] = 2;
                }
                self.partefx[nefx].setdryonly(self.Pefxroute[nefx] == 2);
                self.Pefxbypass[nefx] = xml.getparbool("bypass", self.Pefxbypass[nefx]);
                xml.exitbranch();
            }
            xml.exitbranch();
        }
    }

    /// `getfromXML`: one part of a master file, with its part-level
    /// parameters, its instrument and its controller.
    pub fn getfrom_xml(&mut self, synth: &SynthT, xml: &mut XmlWrapper) {
        self.constPowerMixing = *xml.fileversion() >= Version::new(3, 0, 7);
        self.Penabled = xml.getparbool("enabled", self.Penabled);
        if xml.hasparreal("volume") {
            self.set_volume_db(xml.getparreal("volume", self.Volume));
        } else {
            self.set_volume_db(Self::volume127_to_db(xml.getpar127("volume", 96) as u8));
        }
        self.set_ppanning(xml.getpar127("panning", self.Ppanning as i32) as u8);

        self.Pminkey = xml.getpar127("min_key", self.Pminkey as i32) as u8;
        self.Pmaxkey = xml.getpar127("max_key", self.Pmaxkey as i32) as u8;
        self.Pkeyshift = xml.getpar127("key_shift", self.Pkeyshift as i32) as u8;
        self.Prcvchn = xml.getpar127("rcv_chn", self.Prcvchn as i32) as u8;

        self.Pvelsns = xml.getpar127("velocity_sensing", self.Pvelsns as i32) as u8;
        self.Pveloffs = xml.getpar127("velocity_offset", self.Pveloffs as i32) as u8;

        self.Pnoteon = xml.getparbool("note_on", self.Pnoteon);
        self.Ppolymode = xml.getparbool("poly_mode", self.Ppolymode);
        self.Plegatomode = xml.getparbool("legato_mode", self.Plegatomode); // older versions
        if !self.Plegatomode {
            self.Plegatomode = xml.getpar127("legato_mode", self.Plegatomode as i32) != 0;
        }
        // the `max` of the `Pkeylimit` port
        let keylimit_max = POLYPHONY as i32;
        self.Pkeylimit = keylimit_max.min(xml.getpar127("key_limit", self.Pkeylimit as i32)) as u8;
        self.Pvoicelimit = xml.getpar127("voice_limit", self.Pvoicelimit as i32) as u8;

        if xml.enterbranch("INSTRUMENT") {
            self.getfrom_xml_instrument(synth, xml);
            xml.exitbranch();
        }

        if xml.enterbranch("CONTROLLER") {
            let upgrade_3_0_7 = *xml.fileversion() < Version::new(3, 0, 7);

            self.ctl.getfrom_xml(xml);
            // Before version 3.0.7, mono and legato modes always had auto
            // portamento (and poly mode never did, but in that case
            // portamento.automode will default to off, so no need to do
            // anything here).
            if upgrade_3_0_7 && !self.Ppolymode {
                self.ctl.portamento.automode = true;
            }
            xml.exitbranch();
        }
    }

    /// `add2XMLinstrument`
    pub fn add2_xml_instrument(&mut self, xml: &mut XmlWrapper) {
        xml.beginbranch("INFO");
        xml.addparstr("name", &self.Pname);
        xml.addparstr("author", &self.info.Pauthor);
        xml.addparstr("comments", &self.info.Pcomments);
        xml.addpar("type", self.info.Ptype as i32);
        xml.endbranch();

        xml.beginbranch("INSTRUMENT_KIT");
        xml.addpar("kit_mode", self.Pkitmode as i32);
        xml.addparbool("drum_mode", self.Pdrummode);

        for i in 0..NUM_KIT_ITEMS {
            xml.beginbranch_id("INSTRUMENT_KIT_ITEM", i as i32);
            let k = &mut self.kit[i];
            xml.addparbool("enabled", k.Penabled);
            if k.Penabled || xml.save_full_xml {
                xml.addparstr("name", &k.Pname);

                xml.addparbool("muted", k.Pmuted);
                xml.addpar("min_key", k.Pminkey as i32);
                xml.addpar("max_key", k.Pmaxkey as i32);

                xml.addpar("send_to_instrument_effect", k.Psendtoparteffect as i32);

                xml.addparbool("add_enabled", k.Padenabled);
                if k.Padenabled || xml.save_full_xml {
                    if let Some(p) = k.adpars.as_mut() {
                        xml.beginbranch("ADD_SYNTH_PARAMETERS");
                        p.add2_xml(xml);
                        xml.endbranch();
                    }
                }

                xml.addparbool("sub_enabled", k.Psubenabled);
                if k.Psubenabled || xml.save_full_xml {
                    if let Some(p) = k.subpars.as_ref() {
                        xml.beginbranch("SUB_SYNTH_PARAMETERS");
                        p.add2_xml(xml);
                        xml.endbranch();
                    }
                }

                xml.addparbool("pad_enabled", k.Ppadenabled);
                if k.Ppadenabled || xml.save_full_xml {
                    if let Some(p) = k.padpars.as_mut() {
                        xml.beginbranch("PAD_SYNTH_PARAMETERS");
                        p.add2_xml(xml);
                        xml.endbranch();
                    }
                }
            }
            xml.endbranch();
        }
        xml.endbranch();

        xml.beginbranch("INSTRUMENT_EFFECTS");
        for nefx in 0..NUM_PART_EFX {
            xml.beginbranch_id("INSTRUMENT_EFFECT", nefx as i32);
            xml.beginbranch("EFFECT");
            self.partefx[nefx].add2_xml(xml);
            xml.endbranch();

            xml.addpar("route", self.Pefxroute[nefx] as i32);
            self.partefx[nefx].setdryonly(self.Pefxroute[nefx] == 2);
            xml.addparbool("bypass", self.Pefxbypass[nefx]);
            xml.endbranch();
        }
        xml.endbranch();
    }

    /// `add2XML`: the part as stored in a master file.
    pub fn add2_xml(&mut self, xml: &mut XmlWrapper) {
        // parameters
        xml.addparbool("enabled", self.Penabled);
        if !self.Penabled && xml.minimal {
            return;
        }

        xml.addparreal("volume", self.Volume);
        xml.addpar("panning", self.Ppanning as i32);

        xml.addpar("min_key", self.Pminkey as i32);
        xml.addpar("max_key", self.Pmaxkey as i32);
        xml.addpar("key_shift", self.Pkeyshift as i32);
        xml.addpar("rcv_chn", self.Prcvchn as i32);

        xml.addpar("velocity_sensing", self.Pvelsns as i32);
        xml.addpar("velocity_offset", self.Pveloffs as i32);

        xml.addparbool("note_on", self.Pnoteon);
        xml.addparbool("poly_mode", self.Ppolymode);
        xml.addpar("legato_mode", self.Plegatomode as i32);
        xml.addpar("key_limit", self.Pkeylimit as i32);
        xml.addpar("voice_limit", self.Pvoicelimit as i32);

        xml.beginbranch("INSTRUMENT");
        self.add2_xml_instrument(xml);
        xml.endbranch();

        xml.beginbranch("CONTROLLER");
        self.ctl.add2_xml(xml);
        xml.endbranch();
    }

    /// `saveXML`: the instrument as an `.xiz` file.
    pub fn save_xml(&mut self, path: &std::path::Path, gzip_compression: u32) -> std::io::Result<()> {
        let mut xml = XmlWrapper::new();
        xml.beginbranch("INSTRUMENT");
        self.add2_xml_instrument(&mut xml);
        xml.endbranch();
        xml.save_xml_file(path, gzip_compression)
    }

    /// `applyparameters`: computes the PADsynth wavetables of the enabled
    /// kit items (off the audio thread; Zyn's middleware does it after a
    /// load). Draws from the installed random generator.
    pub fn applyparameters(&mut self) {
        for k in &mut self.kit {
            if k.Ppadenabled {
                if let Some(p) = k.padpars.as_mut() {
                    p.applyparameters();
                }
            }
        }
    }

    /// `cloneTraits`: what a part loaded into this one's place keeps of it
    /// (the mixer and MIDI settings, not the instrument).
    pub fn clone_traits(&self, p: &mut Part) {
        p.Penabled = self.Penabled;
        p.set_volume_db(self.Volume);
        p.set_ppanning(self.Ppanning);
        p.Pminkey = self.Pminkey;
        p.Pmaxkey = self.Pmaxkey;
        p.Pkeyshift = self.Pkeyshift;
        p.Prcvchn = self.Prcvchn;
        p.Pvelsns = self.Pvelsns;
        p.Pveloffs = self.Pveloffs;
        p.Pnoteon = self.Pnoteon;
        p.Ppolymode = self.Ppolymode;
        p.Plegatomode = self.Plegatomode;
        p.Pkeylimit = self.Pkeylimit;
        p.Pvoicelimit = self.Pvoicelimit;
        p.ctl = self.ctl.clone();
    }

    /// `initialize_rt`: creates the part effects from their loaded settings.
    pub fn initialize_rt(&mut self, time: &AbsTime) {
        for e in &mut self.partefx {
            e.init(time);
        }
    }
}
