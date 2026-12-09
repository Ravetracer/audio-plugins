//! `Master` (`Misc/Master.*`): the sixteen parts, the effects and the mix.
//!
//! Ported so far: note events, the parts' mix with their pan law and
//! smoothing, the insertion and system effects, the master volume,
//! shut-up, and loading and saving whole projects (`.xmz`).

// Written to follow the C++ line by line.
#![allow(clippy::needless_range_loop, clippy::collapsible_if)]

use crate::dsp::value_smoothing_filter::Value_Smoothing_Filter;
use crate::effects::effect_mgr::EffectMgr;
use crate::globals::*;
use crate::misc::microtonal::Microtonal;
use crate::misc::part::Part;
use crate::params::controller::Controller;
use crate::time::AbsTime;
use crate::util::{PrngState, with_prng};
use crate::xml::{Version, XmlWrapper};
use crate::misc::automation::AutomationMgr;
use crate::ports::lookup_meta;

pub struct Master {
    pub synth: SynthT,
    pub time: AbsTime,
    /// `watcher`: the editor's scopes (`/watch/add`); the plugin sends
    /// what [`WatchManager::tick`](crate::misc::watch::WatchManager::tick)
    /// collected after every block.
    pub watcher: crate::misc::watch::WatchManager,
    pub part: Vec<Part>,
    pub microtonal: Microtonal,

    pub Volume: f32,
    pub Pkeyshift: u8,
    pub keyshift: i32,
    pub constPowerMixing: bool,
    pub Pinsparts: [i16; NUM_INS_EFX],
    pub Psysefxvol: [[u8; NUM_MIDI_PARTS]; NUM_SYS_EFX],
    pub sysefxvol: [[f32; NUM_MIDI_PARTS]; NUM_SYS_EFX],
    pub Psysefxsend: [[u8; NUM_SYS_EFX]; NUM_SYS_EFX],
    pub sysefxsend: [[f32; NUM_SYS_EFX]; NUM_SYS_EFX],
    pub shutup: bool,
    pub sysefx: Vec<EffectMgr>,
    pub insefx: Vec<EffectMgr>,
    /// Only its NRPN settings are used at the master level.
    pub ctl: Controller,
    /// The config's `SaveFullXml`: store disabled parts and kit items too.
    pub SaveFullXml: bool,
    /// `last_xmz`: the file the project was last loaded from, if any.
    pub last_xmz: String,
    /// `automate`: MIDI learn and the host's automation slots.
    pub automate: AutomationMgr,

    /// The engine's random generator: Zyn's process-wide `prng`, kept per
    /// instance and swapped in around every call that may draw from it.
    pub prng: PrngState,

    /// The meters (`vu`, `vuoutpeakpartl/r`), updated every block.
    pub vu: VuData,
    pub vuoutpeakpartl: [f32; NUM_MIDI_PARTS],
    pub vuoutpeakpartr: [f32; NUM_MIDI_PARTS],

    smoothing: Value_Smoothing_Filter,
    smoothing_part_l: Vec<Value_Smoothing_Filter>,
    smoothing_part_r: Vec<Value_Smoothing_Filter>,
    gainbuf: Vec<f32>,
    tmpmixl: Vec<f32>,
    tmpmixr: Vec<f32>,

    /// `GetAudioOutSamples`' buffer: the last computed block and how much
    /// of it is still to be handed out.
    bufl: Vec<f32>,
    bufr: Vec<f32>,
    off: usize,
    smps: usize,
}

/// `vuData`: the output's peak, held peak and RMS of the last block.
#[derive(Clone, Copy, Debug, Default)]
pub struct VuData {
    pub outpeakl: f32,
    pub outpeakr: f32,
    pub maxoutpeakl: f32,
    pub maxoutpeakr: f32,
    pub rmspeakl: f32,
    pub rmspeakr: f32,
    pub clipped: bool,
}

/// The host's timeline, as `GetAudioOutSamples` takes it.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostTime {
    pub bar: i32,
    pub beat: i32,
    pub tick: f32,
    pub beats_per_bar: f32,
    pub bpm: f32,
    pub ppq: f32,
    pub playing: bool,
    /// The host block's length in frames.
    pub frames: usize,
}

impl Master {
    pub fn new(synth: SynthT) -> Self {
        let mut prng = PrngState::default();
        let mut m = with_prng(&mut prng, || {
            let smoothing_part = |_| {
                let mut f = Value_Smoothing_Filter::new();
                f.sample_rate(synth.samplerate as u64);
                // necessary to make CI tests happy, otherwise of no practical use
                f.reset_on_next_apply(true);
                f
            };
            let mut smoothing = Value_Smoothing_Filter::new();
            smoothing.sample_rate(synth.samplerate as u64);
            smoothing.reset_on_next_apply(true);
            Master {
                time: AbsTime::from_synth(&synth),
                part: (0..NUM_MIDI_PARTS).map(|_| Part::new(&synth)).collect(),
                insefx: (0..NUM_INS_EFX).map(|_| EffectMgr::new(&synth, true)).collect(),
                sysefx: (0..NUM_SYS_EFX).map(|_| EffectMgr::new(&synth, false)).collect(),
                ctl: Controller::new(),
                SaveFullXml: false,
                last_xmz: String::new(),
                automate: AutomationMgr::new(),
                microtonal: Microtonal::new(),
                Volume: 0.0,
                Pkeyshift: 64,
                keyshift: 0,
                constPowerMixing: true,
                Pinsparts: [-1; NUM_INS_EFX],
                Psysefxvol: [[0; NUM_MIDI_PARTS]; NUM_SYS_EFX],
                sysefxvol: [[0.0; NUM_MIDI_PARTS]; NUM_SYS_EFX],
                Psysefxsend: [[0; NUM_SYS_EFX]; NUM_SYS_EFX],
                sysefxsend: [[0.0; NUM_SYS_EFX]; NUM_SYS_EFX],
                shutup: false,
                prng: PrngState::default(),
                vu: VuData::default(),
                watcher: crate::misc::watch::WatchManager::new(),
                vuoutpeakpartl: [1e-9; NUM_MIDI_PARTS],
                vuoutpeakpartr: [1e-9; NUM_MIDI_PARTS],
                smoothing,
                smoothing_part_l: (0..NUM_MIDI_PARTS).map(smoothing_part).collect(),
                smoothing_part_r: (0..NUM_MIDI_PARTS).map(smoothing_part).collect(),
                gainbuf: vec![0.0; synth.buffersize],
                tmpmixl: vec![0.0; synth.buffersize],
                tmpmixr: vec![0.0; synth.buffersize],
                bufl: vec![0.0; synth.buffersize],
                bufr: vec![0.0; synth.buffersize],
                off: 0,
                smps: 0,
                synth,
            }
        });
        with_prng(&mut prng, || m.defaults());
        m.prng = prng;
        m
    }

    /// `vuUpdate`: the meters from the block just mixed (after the master
    /// volume, before the shut-up fade).
    fn vu_update(&mut self, outl: &[f32], outr: &[f32]) {
        let vu = &mut self.vu;
        vu.outpeakl = 1e-12;
        vu.outpeakr = 1e-12;
        for (l, r) in outl.iter().zip(outr) {
            vu.outpeakl = vu.outpeakl.max(l.abs());
            vu.outpeakr = vu.outpeakr.max(r.abs());
        }
        if vu.outpeakl > 1.0 || vu.outpeakr > 1.0 {
            vu.clipped = true;
        }
        vu.maxoutpeakl = vu.maxoutpeakl.max(vu.outpeakl);
        vu.maxoutpeakr = vu.maxoutpeakr.max(vu.outpeakr);

        vu.rmspeakl = 1e-12;
        vu.rmspeakr = 1e-12;
        for (l, r) in outl.iter().zip(outr) {
            vu.rmspeakl += l * l;
            vu.rmspeakr += r * r;
        }
        vu.rmspeakl = (vu.rmspeakl / self.synth.buffersize_f).sqrt();
        vu.rmspeakr = (vu.rmspeakr / self.synth.buffersize_f).sqrt();

        for (npart, p) in self.part.iter().enumerate() {
            let (mut l, mut r) = (1.0e-12_f32, 1.0e-12_f32);
            if p.Penabled {
                for i in 0..self.synth.buffersize {
                    l = l.max(p.partoutl[i].abs());
                    r = r.max(p.partoutr[i].abs());
                }
            }
            self.vuoutpeakpartl[npart] = l;
            self.vuoutpeakpartr[npart] = r;
        }
    }

    /// `vuresetpeaks`.
    pub fn vuresetpeaks(&mut self) {
        self.vu.outpeakl = 1e-9;
        self.vu.outpeakr = 1e-9;
        self.vu.maxoutpeakl = 1e-9;
        self.vu.maxoutpeakr = 1e-9;
        self.vu.clipped = false;
    }

    pub fn defaults(&mut self) {
        self.Volume = f32::from_bits(0xC0D5_5556);
        self.set_pkeyshift(64);

        for npart in 0..NUM_MIDI_PARTS {
            let p = &mut self.part[npart];
            p.defaults();
            p.partno = (npart % NUM_MIDI_CHANNELS) as u8;
            p.Prcvchn = (npart % NUM_MIDI_CHANNELS) as u8;
        }

        self.partonoff(0, true); // enable the first part

        for nefx in 0..NUM_INS_EFX {
            self.insefx[nefx].defaults();
            self.Pinsparts[nefx] = -1;
        }

        // System Effects init
        for nefx in 0..NUM_SYS_EFX {
            self.sysefx[nefx].defaults();
            for npart in 0..NUM_MIDI_PARTS {
                self.set_psysefxvol(npart, nefx, 0);
            }
            for nefxto in 0..NUM_SYS_EFX {
                self.set_psysefxsend(nefx, nefxto, 0);
            }
        }

        self.microtonal.defaults();
        self.shut_up();
    }

    pub fn volume127_to_float(volume_: u8) -> f32 {
        // `(volume_ - 96.0f) / 96.0f * 40.0`, which the reference computes
        // as one float multiplication by the folded constant
        (volume_ as f32 - 96.0) * ((1.0 / 96.0) * 40.0)
    }

    pub fn set_pkeyshift(&mut self, Pkeyshift_: u8) {
        self.Pkeyshift = Pkeyshift_;
        self.keyshift = Pkeyshift_ as i32 - 64;
    }

    pub fn set_psysefxvol(&mut self, Ppart: usize, Pefx: usize, Pvol: u8) {
        self.Psysefxvol[Pefx][Ppart] = Pvol;
        self.sysefxvol[Pefx][Ppart] = crate::fastmath::powc(-2.3025851_f32, (1.0 - Pvol as f32 * (1.0 / 96.0)) * 2.0);
    }

    pub fn set_psysefxsend(&mut self, Pefxfrom: usize, Pefxto: usize, Pvol: u8) {
        self.Psysefxsend[Pefxfrom][Pefxto] = Pvol;
        self.sysefxsend[Pefxfrom][Pefxto] = crate::fastmath::powc(-2.3025851_f32, (1.0 - Pvol as f32 * (1.0 / 96.0)) * 2.0);
    }

    pub fn partonoff(&mut self, npart: usize, what: bool) {
        if npart >= NUM_MIDI_PARTS {
            return;
        }
        if !what {
            // disable part
            self.part[npart].Penabled = false;
            self.part[npart].cleanup(&self.synth, false);
            for nefx in 0..NUM_INS_EFX {
                if self.Pinsparts[nefx] == npart as i16 {
                    self.insefx[nefx].cleanup();
                }
            }
        } else {
            // enable part
            self.part[npart].Penabled = true;
        }
    }

    /// Load an instrument (`.xiz`) into a part, then prepare it as Zyn's
    /// middleware does before handing a part to the audio thread
    /// (`applyparameters`, `initialize_rt`).
    pub fn load_instrument(&mut self, npart: usize, path: &std::path::Path) -> Result<(), String> {
        let Master { part, synth, time, prng, .. } = self;
        with_prng(prng, || {
            part[npart].load_xml_instrument(synth, path)?;
            part[npart].applyparameters();
            part[npart].initialize_rt(time);
            Ok(())
        })
    }

    /// Load an instrument into a part without `initialize_rt`, for callers
    /// that set up the random generator in between (the reference renders).
    pub fn load_instrument_only(&mut self, npart: usize, path: &std::path::Path) -> Result<(), String> {
        let Master { part, synth, prng, .. } = self;
        with_prng(prng, || part[npart].load_xml_instrument(synth, path))
    }

    /// What MiddleWare's `loadPart` builds off the audio thread for part
    /// `npart`: a new part with the instrument at `path` and its PADsynth
    /// wavetables. A file that does not load (an empty bank slot) leaves
    /// the new part at its defaults, as in Zyn. The generator is the
    /// caller's: Zyn's loader thread draws from the process-wide one at
    /// whatever moment it runs.
    pub fn build_part(synth: &SynthT, npart: usize, path: &str, prng: &mut PrngState) -> Part {
        with_prng(prng, || {
            let mut p = Part::new(synth);
            p.partno = (npart % NUM_MIDI_CHANNELS) as u8;
            p.Prcvchn = (npart % NUM_MIDI_CHANNELS) as u8;
            // Zyn only prints a warning.
            let _ = p.load_xml_instrument(synth, std::path::Path::new(path));
            p.applyparameters();
            p
        })
    }

    /// The master's `load-part` and the `Pname` write MiddleWare sends
    /// after it: the part in `new` takes over part `npart`'s mixer and MIDI
    /// settings (`cloneTraits`) and its place, its effects are created, and
    /// it is named `name`. `new` is left holding the old part, whose notes
    /// stop with it; the two are swapped, so nothing is allocated or freed
    /// here (the audio thread's side of a program change).
    pub fn swap_part(&mut self, npart: usize, new: &mut Part, name: &str) {
        let Master { part, time, prng, .. } = self;
        part[npart].clone_traits(new);
        std::mem::swap(&mut part[npart], new);
        with_prng(prng, || part[npart].initialize_rt(time));
        crate::ports::set_cstr(&mut part[npart].Pname, name, PART_MAX_NAME_LEN);
    }

    /// `Part::applyparameters` for one part (the PADsynth wavetables).
    pub fn applyparameters_part(&mut self, npart: usize) {
        let Master { part, prng, .. } = self;
        with_prng(prng, || part[npart].applyparameters());
    }

    /// `Part::initialize_rt` for one part.
    pub fn initialize_part_rt(&mut self, npart: usize) {
        let Master { part, time, prng, .. } = self;
        with_prng(prng, || part[npart].initialize_rt(time));
    }

    /// `applyparameters`: the PADsynth wavetables of every part.
    pub fn applyparameters(&mut self) {
        let Master { part, prng, .. } = self;
        with_prng(prng, || {
            for p in part.iter_mut() {
                p.applyparameters();
            }
        });
    }

    /// `initialize_rt`: creates every effect from its loaded settings.
    pub fn initialize_rt(&mut self) {
        let Master { part, sysefx, insefx, time, prng, .. } = self;
        with_prng(prng, || {
            for e in sysefx.iter_mut() {
                e.init(time);
            }
            for e in insefx.iter_mut() {
                e.init(time);
            }
            for p in part.iter_mut() {
                p.initialize_rt(time);
            }
        });
    }

    // XML

    /// `add2XML`
    pub fn add2_xml(&mut self, xml: &mut XmlWrapper) {
        xml.addparreal("volume", self.Volume);
        xml.addpar("key_shift", self.Pkeyshift as i32);
        xml.addparbool("nrpn_receive", self.ctl.NRPN.receive);

        xml.beginbranch("MICROTONAL");
        self.microtonal.add2_xml(xml);
        xml.endbranch();

        if self.SaveFullXml {
            xml.save_full_xml = true; // save disabled parts
            xml.minimal = false;
        }

        self.automate.add2_xml(xml);
        for npart in 0..NUM_MIDI_PARTS {
            xml.beginbranch_id("PART", npart as i32);
            self.part[npart].add2_xml(xml);
            xml.endbranch();
        }

        xml.beginbranch("SYSTEM_EFFECTS");
        for nefx in 0..NUM_SYS_EFX {
            xml.beginbranch_id("SYSTEM_EFFECT", nefx as i32);
            xml.beginbranch("EFFECT");
            self.sysefx[nefx].add2_xml(xml);
            xml.endbranch();

            for pefx in 0..NUM_MIDI_PARTS {
                xml.beginbranch_id("VOLUME", pefx as i32);
                xml.addpar("vol", self.Psysefxvol[nefx][pefx] as i32);
                xml.endbranch();
            }

            for tonefx in nefx + 1..NUM_SYS_EFX {
                xml.beginbranch_id("SENDTO", tonefx as i32);
                xml.addpar("send_vol", self.Psysefxsend[nefx][tonefx] as i32);
                xml.endbranch();
            }

            xml.endbranch();
        }
        xml.endbranch();

        xml.beginbranch("INSERTION_EFFECTS");
        for nefx in 0..NUM_INS_EFX {
            xml.beginbranch_id("INSERTION_EFFECT", nefx as i32);
            xml.addpar("part", self.Pinsparts[nefx] as i32);

            xml.beginbranch("EFFECT");
            self.insefx[nefx].add2_xml(xml);
            xml.endbranch();
            xml.endbranch();
        }
        xml.endbranch();
    }

    /// `saveXML`
    pub fn save_xml(&mut self, path: &std::path::Path, gzip_compression: u32) -> std::io::Result<()> {
        let mut xml = XmlWrapper::new();
        xml.beginbranch("MASTER");
        self.add2_xml(&mut xml);
        xml.endbranch();
        xml.save_xml_file(path, gzip_compression)
    }

    /// `getalldata`: the whole project as XML text, as Zyn's plugin saves
    /// its state.
    pub fn get_all_data(&mut self) -> String {
        let mut xml = XmlWrapper::new();
        xml.beginbranch("MASTER");
        self.add2_xml(&mut xml);
        xml.endbranch();
        xml.get_xml_data()
    }

    /// `putalldata`: reads a project from XML text (or gzip). Like the C++,
    /// it leaves `applyparameters` and `initialize_rt` to the caller.
    pub fn put_all_data(&mut self, data: &[u8]) -> Result<(), String> {
        let mut xml = XmlWrapper::new();
        xml.load_xml_bytes(data).map_err(|e| format!("{e:?}"))?;
        if !xml.enterbranch("MASTER") {
            return Err("no MASTER branch".into());
        }
        self.getfrom_xml(&mut xml);
        xml.exitbranch();
        Ok(())
    }

    /// `loadXML`: reads a project (`.xmz`) and creates its effects
    /// (`initialize_rt`). The PADsynth wavetables are left to
    /// `applyparameters`, as in Zyn, where the middleware calls it.
    pub fn load_xml(&mut self, path: &std::path::Path) -> Result<(), String> {
        let mut xml = XmlWrapper::new();
        xml.load_xml_file(path).map_err(|e| format!("{e:?}"))?;
        if !xml.enterbranch("MASTER") {
            return Err("no MASTER branch".into());
        }
        self.getfrom_xml(&mut xml);
        xml.exitbranch();

        self.initialize_rt();
        Ok(())
    }

    /// `getfromXML`
    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper) {
        let mut prng = self.prng;
        with_prng(&mut prng, || self.getfrom_xml_inner(xml));
        self.prng = prng;
    }

    fn getfrom_xml_inner(&mut self, xml: &mut XmlWrapper) {
        self.constPowerMixing = *xml.fileversion() >= Version::new(3, 0, 7);

        if xml.hasparreal("volume") {
            self.Volume = xml.getparreal("volume", self.Volume);
        } else {
            self.Volume = Self::volume127_to_float(xml.getpar127("volume", 0) as u8);
        }
        self.set_pkeyshift(xml.getpar127("key_shift", self.Pkeyshift as i32) as u8);
        self.ctl.NRPN.receive = xml.getparbool("nrpn_receive", self.ctl.NRPN.receive);

        self.part[0].Penabled = false;
        for npart in 0..NUM_MIDI_PARTS {
            if !xml.enterbranch_id("PART", npart as i32) {
                continue;
            }
            self.part[npart].getfrom_xml(&self.synth, xml);
            xml.exitbranch();
        }

        if xml.enterbranch("MICROTONAL") {
            self.microtonal.getfrom_xml(xml);
            xml.exitbranch();
        }

        self.automate.getfrom_xml(xml, &lookup_meta::<Master>);

        self.sysefx[0].changeeffect(0);
        if xml.enterbranch("SYSTEM_EFFECTS") {
            for nefx in 0..NUM_SYS_EFX {
                if !xml.enterbranch_id("SYSTEM_EFFECT", nefx as i32) {
                    continue;
                }
                if xml.enterbranch("EFFECT") {
                    self.sysefx[nefx].getfrom_xml(xml);
                    xml.exitbranch();
                }

                for partefx in 0..NUM_MIDI_PARTS {
                    if !xml.enterbranch_id("VOLUME", partefx as i32) {
                        continue;
                    }
                    let def = self.psysefxvol_swapped(partefx, nefx);
                    let vol = xml.getpar127("vol", def as i32) as u8;
                    self.set_psysefxvol(partefx, nefx, vol);
                    xml.exitbranch();
                }

                for tonefx in nefx + 1..NUM_SYS_EFX {
                    if !xml.enterbranch_id("SENDTO", tonefx as i32) {
                        continue;
                    }
                    let vol = xml.getpar127("send_vol", self.Psysefxsend[nefx][tonefx] as i32) as u8;
                    self.set_psysefxsend(nefx, tonefx, vol);
                    xml.exitbranch();
                }
                xml.exitbranch();
            }
            xml.exitbranch();
        }

        if xml.enterbranch("INSERTION_EFFECTS") {
            for nefx in 0..NUM_INS_EFX {
                if !xml.enterbranch_id("INSERTION_EFFECT", nefx as i32) {
                    continue;
                }
                self.Pinsparts[nefx] =
                    xml.getpar("part", self.Pinsparts[nefx] as i32, -2, NUM_MIDI_PARTS as i32) as i16;
                if xml.enterbranch("EFFECT") {
                    self.insefx[nefx].getfrom_xml(xml);
                    xml.exitbranch();
                }
                xml.exitbranch();
            }
            xml.exitbranch();
        }
    }

    /// Zyn quirk: the default of a part's send volume to a system effect is
    /// read as `Psysefxvol[partefx][nefx]`, with the indices swapped. In the
    /// C++ that addresses `Psysefxvol` as one flat array and runs on into
    /// `Psysefxsend`, which follows it in memory; past both it reads
    /// unrelated memory, where the current value is used here instead. Only
    /// a VOLUME branch without its `vol` is affected.
    fn psysefxvol_swapped(&self, partefx: usize, nefx: usize) -> u8 {
        let flat = partefx * NUM_MIDI_PARTS + nefx;
        let nvol = NUM_SYS_EFX * NUM_MIDI_PARTS;
        if flat < nvol {
            self.Psysefxvol[flat / NUM_MIDI_PARTS][flat % NUM_MIDI_PARTS]
        } else if flat < nvol + NUM_SYS_EFX * NUM_SYS_EFX {
            let f = flat - nvol;
            self.Psysefxsend[f / NUM_SYS_EFX][f % NUM_SYS_EFX]
        } else {
            self.Psysefxvol[nefx][partefx]
        }
    }

    /// Note On Messages
    pub fn note_on(&mut self, chan: u8, note: u8, velocity: u8) {
        self.note_on_freq(chan, note, velocity, note as f32 * (1.0 / 12.0));
    }

    pub fn note_on_freq(&mut self, chan: u8, note: u8, velocity: u8, note_log2_freq: f32) {
        if velocity == 0 {
            self.note_off(chan, note);
            return;
        }
        // sync->notify(): the Reverse effects start a segment
        for e in self.sysefx.iter_mut().chain(self.insefx.iter_mut()) {
            e.notify();
        }
        for p in self.part.iter_mut() {
            for e in p.partefx.iter_mut() {
                e.notify();
            }
        }
        let Master { part, synth, time, microtonal, keyshift, prng, .. } = self;
        with_prng(prng, || {
            for p in part.iter_mut() {
                if chan == p.Prcvchn && p.Penabled {
                    p.note_on(synth, time, microtonal, note, velocity, *keyshift, note_log2_freq);
                }
            }
        });
    }

    /// Note Off Messages
    pub fn note_off(&mut self, chan: u8, note: u8) {
        let Master { part, synth, time, prng, .. } = self;
        with_prng(prng, || {
            for p in part.iter_mut() {
                if chan == p.Prcvchn && p.Penabled {
                    p.note_off(synth, time, note);
                }
            }
        });
    }

    /// Pressure Messages (velocity=0 for NoteOff)
    pub fn polyphonic_aftertouch(&mut self, chan: u8, note: u8, velocity: u8) {
        let Master { part, synth, time, prng, .. } = self;
        with_prng(prng, || {
            for p in part.iter_mut() {
                if chan == p.Prcvchn && p.Penabled {
                    p.polyphonic_aftertouch(synth, time, note, velocity);
                }
            }
        });
    }

    /// `setController(chan, type, par)`. The automation manager sees every
    /// controller first; what it does with it does not stop the master
    /// from handling it too. (The deprecated `midi` mapper Zyn also asks
    /// has no bindings unless an old interface made some, and is not
    /// ported.)
    pub fn set_controller(&mut self, chan: u8, type_: i32, par: i32) {
        let mut prng = self.prng;
        with_prng(&mut prng, || {
            self.automate_midi(chan, type_, par);
            self.set_controller_inner(chan, type_, par)
        });
        self.prng = prng;
    }

    /// `automate.handleMidi`, writing through the port tree.
    fn automate_midi(&mut self, chan: u8, type_: i32, par: i32) {
        let mut am = std::mem::take(&mut self.automate);
        am.handle_midi(chan as i32, type_, par, &mut |path, v| {
            self.set_port_inner(path, v);
        });
        self.automate = am;
    }

    /// `automate.setSlot(slot, value)`: what a host's automation of one of
    /// the plugin's slot parameters does (`setParameterValue`).
    pub fn automate_set_slot(&mut self, slot: i32, value: f32) {
        let mut prng = self.prng;
        with_prng(&mut prng, || {
            let mut am = std::mem::take(&mut self.automate);
            am.set_slot(slot, value, &mut |path, v| {
                self.set_port_inner(path, v);
            });
            self.automate = am;
        });
        self.prng = prng;
    }

    fn set_controller_inner(&mut self, chan: u8, type_: i32, par: i32) {
        use midi_controllers::*;
        if type_ == C_DATAENTRYHI || type_ == C_DATAENTRYLO || type_ == C_NRPNHI || type_ == C_NRPNLO {
            // Process RPN and NRPN by the Master (ignore the chan)
            self.ctl.setparameternumber(type_ as u32, par);

            if let Some((parhi, parlo, valhi, vallo)) = self.ctl.getnrpn() {
                // this is NRPN
                match parhi {
                    0x04 => {
                        // System Effects
                        if (parlo as usize) < NUM_SYS_EFX {
                            self.sysefx[parlo as usize].seteffectparrt(valhi, vallo as u8);
                        }
                    }
                    0x08 => {
                        // Insertion Effects
                        if chan == 0 && (parlo as usize) < NUM_INS_EFX {
                            self.insefx[parlo as usize].seteffectparrt(valhi, vallo as u8);
                        } else if (chan as usize) < NUM_MIDI_PARTS && (parlo as usize) < NUM_PART_EFX {
                            // Zyn addresses part chan-1 here.
                            self.part[chan as usize - 1].partefx[parlo as usize].seteffectparrt(valhi, vallo as u8);
                        }
                    }
                    _ => {}
                }
            }
        } else {
            // other controllers
            let Master { part, synth, time, .. } = self;
            for p in part.iter_mut() {
                // Send the controller to all part assigned to the channel
                if chan == p.Prcvchn && p.Penabled {
                    p.set_controller(synth, time, type_, par);
                }
            }

            if type_ == C_ALLSOUNDSOFF {
                // cleanup insertion/system FX
                for e in self.sysefx.iter_mut() {
                    e.cleanup();
                }
                for e in self.insefx.iter_mut() {
                    e.cleanup();
                }
            }
        }
    }

    /// `setController(chan, type, note, value)`: per-note controllers.
    pub fn set_note_controller(&mut self, chan: u8, type_: i32, note: u8, value: f32) {
        let Master { part, synth, time, microtonal, keyshift, prng, .. } = self;
        with_prng(prng, || {
            for p in part.iter_mut() {
                if chan == p.Prcvchn && p.Penabled {
                    p.set_note_controller(synth, time, microtonal, type_, note, value, *keyshift);
                }
            }
        });
    }

    /// `GetAudioOutSamples`: any number of samples, computed in blocks of
    /// `synth.buffersize`. Like the C++, the output runs one block behind:
    /// what is handed out is what the last `AudioOut` computed, so an event
    /// sent between two calls is heard from the next block on.
    pub fn get_audio_out_samples(
        &mut self,
        outl: &mut [f32],
        outr: &mut [f32],
        host: Option<&HostTime>,
    ) {
        match host {
            Some(h) if h.bpm != 0.0 => {
                self.time.host_samples = h.frames as i32;
                self.time.bar = h.bar;
                self.time.beat = h.beat;
                self.time.tick = h.tick;
                self.time.beats_per_bar = h.beats_per_bar;
                self.time.tempo = h.bpm as u32;
                self.time.bpm = h.bpm;
                self.time.ppq = h.ppq;
                self.time.playing = h.playing;
            }
            _ => self.time.bpm = 0.0,
        }

        let mut nsamples = outl.len().min(outr.len());
        let mut out_off = 0;
        while nsamples > 0 {
            if nsamples >= self.smps {
                // use all available samples
                let (o, n) = (self.off, self.smps);
                outl[out_off..out_off + n].copy_from_slice(&self.bufl[o..o + n]);
                outr[out_off..out_off + n].copy_from_slice(&self.bufr[o..o + n]);
                nsamples -= n;

                // generate samples
                let mut bufl = std::mem::take(&mut self.bufl);
                let mut bufr = std::mem::take(&mut self.bufr);
                self.audio_out(&mut bufl, &mut bufr);
                self.bufl = bufl;
                self.bufr = bufr;

                self.off = 0;
                out_off += n;
                self.smps = self.synth.buffersize;
            } else {
                // use some samples
                let o = self.off;
                outl[out_off..out_off + nsamples].copy_from_slice(&self.bufl[o..o + nsamples]);
                outr[out_off..out_off + nsamples].copy_from_slice(&self.bufr[o..o + nsamples]);
                self.smps -= nsamples;
                self.off += nsamples;
                nsamples = 0;
            }
        }
    }

    /// Reset peaks and stop every sound.
    pub fn shut_up(&mut self) {
        for p in self.part.iter_mut() {
            p.cleanup(&self.synth, false);
        }
        for e in self.insefx.iter_mut() {
            e.cleanup();
        }
        for e in self.sysefx.iter_mut() {
            e.cleanup();
        }
        self.vuresetpeaks();
        self.shutup = false;
    }

    /// Compute one buffer of `synth.buffersize` samples.
    pub fn audio_out(&mut self, outl: &mut [f32], outr: &mut [f32]) {
        let mut prng = self.prng;
        with_prng(&mut prng, || self.audio_out_inner(outl, outr));
        self.prng = prng;
        // Handle watch points
        self.watcher.tick();
    }

    fn audio_out_inner(&mut self, outl: &mut [f32], outr: &mut [f32]) {
        let bs = self.synth.buffersize;
        let outl = &mut outl[..bs];
        let outr = &mut outr[..bs];

        // clean up the output samples (should not be needed?)
        outl.fill(0.0);
        outr.fill(0.0);

        // Compute part samples and store them part[npart].partoutl,partoutr.
        // Done regardless of whether the part is enabled, to allow it to
        // shut down gracefully when disabled.
        for (i, p) in self.part.iter_mut().enumerate() {
            p.compute_part_smps(&self.synth, &self.time, Some((&self.watcher, i)));
        }

        // Insertion effects
        for nefx in 0..NUM_INS_EFX {
            if self.Pinsparts[nefx] >= 0 {
                // A loaded file may name part NUM_MIDI_PARTS, which the C++
                // reads out of bounds; it is skipped here.
                if let Some(p) = self.part.get_mut(self.Pinsparts[nefx] as usize) {
                    if p.Penabled {
                        self.insefx[nefx].out(&mut p.partoutl, &mut p.partoutr, &self.time);
                    }
                }
            }
        }

        // Apply the part volumes and pannings (after insertion effects)
        for npart in 0..NUM_MIDI_PARTS {
            let p = &mut self.part[npart];
            if !p.Penabled {
                continue;
            }

            let mut newvol_l = p.gain;
            let mut newvol_r = p.gain;
            let pan = p.panning;

            if self.constPowerMixing {
                newvol_r *= pan.sqrt();
                newvol_l *= (1.0 - pan).sqrt();
            } else {
                // compatibility mode
                if pan < 0.5 {
                    newvol_r *= pan * 2.0;
                } else {
                    newvol_l *= (1.0 - pan) * 2.0;
                }
            }

            // This is where the part volume (and pan) smoothing and
            // application happens
            if self.smoothing_part_l[npart].apply(&mut self.gainbuf, bs, newvol_l) {
                for i in 0..bs {
                    p.partoutl[i] *= self.gainbuf[i];
                }
            } else {
                for i in 0..bs {
                    p.partoutl[i] *= newvol_l;
                }
            }

            if self.smoothing_part_r[npart].apply(&mut self.gainbuf, bs, newvol_r) {
                for i in 0..bs {
                    p.partoutr[i] *= self.gainbuf[i];
                }
            } else {
                for i in 0..bs {
                    p.partoutr[i] *= newvol_r;
                }
            }
        }

        // System effects
        for nefx in 0..NUM_SYS_EFX {
            if self.sysefx[nefx].geteffect() == 0 {
                continue; // the effect is disabled
            }

            self.tmpmixl.fill(0.0);
            self.tmpmixr.fill(0.0);

            // Mix the channels according to the part settings about System Effect
            for npart in 0..NUM_MIDI_PARTS {
                // skip if the part has no output to effect
                if self.Psysefxvol[nefx][npart] == 0 {
                    continue;
                }
                // skip if the part is disabled
                let p = &self.part[npart];
                if !p.Penabled {
                    continue;
                }
                // the output volume of each part to system effect
                let vol = self.sysefxvol[nefx][npart];
                for i in 0..bs {
                    self.tmpmixl[i] += p.partoutl[i] * vol;
                    self.tmpmixr[i] += p.partoutr[i] * vol;
                }
            }

            // system effect send to next ones
            for nefxfrom in 0..nefx {
                if self.Psysefxsend[nefxfrom][nefx] != 0 {
                    let vol = self.sysefxsend[nefxfrom][nefx];
                    let from = &self.sysefx[nefxfrom];
                    for i in 0..bs {
                        self.tmpmixl[i] += from.efxoutl[i] * vol;
                        self.tmpmixr[i] += from.efxoutr[i] * vol;
                    }
                }
            }

            self.sysefx[nefx].out(&mut self.tmpmixl, &mut self.tmpmixr, &self.time);

            // Add the System Effect to sound output
            let outvol = self.sysefx[nefx].sysefxgetvolume();
            for i in 0..bs {
                outl[i] += self.tmpmixl[i] * outvol;
                outr[i] += self.tmpmixr[i] * outvol;
            }
        }

        // Mix all parts
        for p in &self.part {
            if p.Penabled {
                // only mix active parts
                for i in 0..bs {
                    outl[i] += p.partoutl[i];
                    outr[i] += p.partoutr[i];
                }
            }
        }

        // Insertion effects for Master Out
        for nefx in 0..NUM_INS_EFX {
            if self.Pinsparts[nefx] == -2 {
                self.insefx[nefx].out(outl, outr, &self.time);
            }
        }

        let vol = db2rap(self.Volume);

        // Master Volume: this is where the master volume smoothing and
        // application happens
        if self.smoothing.apply(&mut self.gainbuf, bs, vol) {
            for i in 0..bs {
                outl[i] *= self.gainbuf[i];
                outr[i] *= self.gainbuf[i];
            }
        } else {
            for i in 0..bs {
                outl[i] *= vol;
                outr[i] *= vol;
            }
        }

        self.vu_update(&outl[..bs], &outr[..bs]);

        // Shutup if it is asked (with fade-out)
        if self.shutup {
            for i in 0..bs {
                let tmp = (self.synth.buffersize_f - i as f32) / self.synth.buffersize_f;
                outl[i] *= tmp;
                outr[i] *= tmp;
            }
            self.shut_up();
        }

        // update the global frame timer
        self.time.tick_frame();
    }
}
