//! `EnvelopeParams` (`Params/EnvelopeParams.*`): the parameters of one
//! envelope, in ADSR form and in free mode (a list of points).

#![allow(non_upper_case_globals)]

use crate::globals::MAX_ENVELOPE_POINTS;
use crate::params::presets::*;
use crate::time::AbsTime;
use crate::xml::{Version, XmlWrapper};

/// `envmode_enum`
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum EnvmodeEnum {
    ADSR_lin = 1,
    ADSR_dB = 2,
    ASR_freqlfo = 3,
    ADSR_filter = 4,
    ASR_bw = 5,
}

/// `dT127(var)`: seconds to the old 0..127 time scale.
#[inline]
pub fn dt127(var: f32) -> i32 {
    let v = ((var * 100.0 + 1.0).log2() * 127.0 * (1.0 / 12.0)).round() as i32;
    v.clamp(0, 127)
}

/// `dTREAL(var)`: the old 0..127 time scale to seconds.
#[inline]
pub fn dtreal(var: i32) -> f32 {
    (crate::fastmath::pow2(var as f32 * ((1.0 / 127.0) * 12.0)) - 1.0) * (1.0 / 100.0)
}

#[derive(Clone, Debug)]
pub struct EnvelopeParams {
    /// consumer location
    pub loc: ConsumerLocation,

    pub Pfreemode: bool,
    pub Penvpoints: u8,
    /// 0 for disabled
    pub Penvsustain: u8,
    /// seconds
    pub envdt: [f32; MAX_ENVELOPE_POINTS],
    pub Penvval: [u8; MAX_ENVELOPE_POINTS],
    /// 64 = normal stretch (piano-like), 0 = no stretch
    pub Penvstretch: u8,
    pub Pforcedrelease: bool,
    pub Plinearenvelope: bool,
    pub Prepeating: bool,

    pub A_dt: f32,
    pub D_dt: f32,
    pub R_dt: f32,
    pub PA_val: u8,
    pub PD_val: u8,
    pub PS_val: u8,
    pub PR_val: u8,

    pub Envmode: EnvmodeEnum,

    pub last_update_timestamp: i64,

    // Default parameters
    Denvstretch: u8,
    Dforcedrelease: bool,
    Dlinearenvelope: bool,
    Drepeating: bool,
    DA_dt: f32,
    DD_dt: f32,
    DR_dt: f32,
    DA_val: u8,
    DD_val: u8,
    DS_val: u8,
    DR_val: u8,
}

impl Default for EnvelopeParams {
    fn default() -> Self {
        Self::new(64, false)
    }
}

impl EnvelopeParams {
    /// `EnvelopeParams(Penvstretch_, Pforcedrelease_, time_)`. The location
    /// is set by [`init`](Self::init).
    pub fn new(Penvstretch_: u8, Pforcedrelease_: bool) -> Self {
        let mut envdt = [dtreal(32); MAX_ENVELOPE_POINTS];
        envdt[0] = 0.0; // not used
        let mut e = EnvelopeParams {
            // C++ leaves `loc` uninitialised until init().
            loc: loc_unspecified,
            Pfreemode: true,
            Penvpoints: 1,
            Penvsustain: 1,
            envdt,
            Penvval: [64; MAX_ENVELOPE_POINTS],
            Penvstretch: Penvstretch_,
            Pforcedrelease: Pforcedrelease_,
            Plinearenvelope: false,
            Prepeating: false,
            A_dt: 0.009,
            D_dt: 0.009,
            R_dt: 0.009,
            PA_val: 64,
            PD_val: 64,
            PS_val: 64,
            PR_val: 64,
            Envmode: EnvmodeEnum::ADSR_lin,
            last_update_timestamp: 0,
            Denvstretch: 0,
            Dforcedrelease: false,
            Dlinearenvelope: false,
            Drepeating: false,
            DA_dt: 0.0,
            DD_dt: 0.0,
            DR_dt: 0.0,
            DA_val: 0,
            DD_val: 0,
            DS_val: 0,
            DR_val: 0,
        };
        e.store2defaults();
        e
    }

    /// `paste`: copies the parameters (not `Prepeating`, as in the C++) and
    /// stamps the edit.
    pub fn paste(&mut self, ep: &EnvelopeParams, time: &AbsTime) {
        self.Pfreemode = ep.Pfreemode;
        self.Penvpoints = ep.Penvpoints;
        self.Penvsustain = ep.Penvsustain;
        self.envdt = ep.envdt;
        self.Penvval = ep.Penvval;
        self.Penvstretch = ep.Penvstretch;
        self.Pforcedrelease = ep.Pforcedrelease;
        self.Plinearenvelope = ep.Plinearenvelope;
        // Zyn quirk: Prepeating is not copied.

        self.A_dt = ep.A_dt;
        self.D_dt = ep.D_dt;
        self.R_dt = ep.R_dt;
        self.PA_val = ep.PA_val;
        self.PD_val = ep.PD_val;
        self.PS_val = ep.PS_val;
        self.PR_val = ep.PR_val;

        self.last_update_timestamp = time.time();
    }

    /// `init(loc)`: the location's ADSR defaults.
    pub fn init(&mut self, loc: ConsumerLocation) {
        self.loc = loc;
        match loc {
            ad_global_amp => self.ADSRinit_dB(0.0, 0.127, 127, 0.041),
            ad_global_freq => self.ASRinit(64, 0.254, 64, 0.499),
            ad_global_filter | sub_filter => {
                self.ADSRinit_filter(64, 0.127, 64, 0.970, 0.499, 64)
            }
            ad_voice_amp => self.ADSRinit_dB(0.0, 6.978, 127, 6.978),
            ad_voice_freq => self.ASRinit(30, 0.127, 64, 0.499),
            ad_voice_filter => self.ADSRinit_filter(90, 0.970, 40, 0.970, 0.009, 40),
            ad_voice_fm_freq => self.ASRinit(20, 3.620, 40, 1.876),
            ad_voice_fm_amp => self.ADSRinit(1.876, 3.620, 127, 6.978),
            sub_freq => self.ASRinit(30, 0.254, 64, 0.499),
            sub_bandwidth => self.ASRinit_bw(100, 0.970, 64, 0.499),
            _ => panic!("Invalid envelope consumer location"),
        }
    }

    /// `getdt`: seconds.
    #[inline]
    pub fn getdt(&self, i: usize) -> f32 {
        self.envdt[i]
    }

    fn ADSRinit(&mut self, a_dt: f32, d_dt: f32, s_val: u8, r_dt: f32) {
        self.Envmode = EnvmodeEnum::ADSR_lin;
        self.A_dt = a_dt;
        self.D_dt = d_dt;
        self.PS_val = s_val;
        self.R_dt = r_dt;
        self.Pfreemode = false;
        self.converttofree();
        self.store2defaults();
    }

    fn ADSRinit_dB(&mut self, a_dt: f32, d_dt: f32, s_val: u8, r_dt: f32) {
        self.Envmode = EnvmodeEnum::ADSR_dB;
        self.A_dt = a_dt;
        self.D_dt = d_dt;
        self.PS_val = s_val;
        self.R_dt = r_dt;
        self.Pfreemode = false;
        self.converttofree();
        self.store2defaults();
    }

    fn ASRinit(&mut self, a_val: u8, a_dt: f32, r_val: u8, r_dt: f32) {
        self.Envmode = EnvmodeEnum::ASR_freqlfo;
        self.PA_val = a_val;
        self.A_dt = a_dt;
        self.PR_val = r_val;
        self.R_dt = r_dt;
        self.Pfreemode = false;
        self.converttofree();
        self.store2defaults();
    }

    fn ADSRinit_filter(&mut self, a_val: u8, a_dt: f32, d_val: u8, d_dt: f32, r_dt: f32, r_val: u8) {
        self.Envmode = EnvmodeEnum::ADSR_filter;
        self.PA_val = a_val;
        self.A_dt = a_dt;
        self.PD_val = d_val;
        self.D_dt = d_dt;
        self.R_dt = r_dt;
        self.PR_val = r_val;
        self.Pfreemode = false;
        self.converttofree();
        self.store2defaults();
    }

    fn ASRinit_bw(&mut self, a_val: u8, a_dt: f32, r_val: u8, r_dt: f32) {
        self.Envmode = EnvmodeEnum::ASR_bw;
        self.PA_val = a_val;
        self.A_dt = a_dt;
        self.PR_val = r_val;
        self.R_dt = r_dt;
        self.Pfreemode = false;
        self.converttofree();
        self.store2defaults();
    }

    /// `converttofree`: writes the ADSR values into the point list.
    pub fn converttofree(&mut self) {
        match self.Envmode {
            EnvmodeEnum::ADSR_lin | EnvmodeEnum::ADSR_dB => {
                self.Penvpoints = 4;
                self.Penvsustain = 2;
                self.Penvval[0] = 0;
                self.envdt[1] = self.A_dt;
                self.Penvval[1] = 127;
                self.envdt[2] = self.D_dt;
                self.Penvval[2] = self.PS_val;
                self.envdt[3] = self.R_dt;
                self.Penvval[3] = 0;
            }
            EnvmodeEnum::ASR_freqlfo | EnvmodeEnum::ASR_bw => {
                self.Penvpoints = 3;
                self.Penvsustain = 1;
                self.Penvval[0] = self.PA_val;
                self.envdt[1] = self.A_dt;
                self.Penvval[1] = 64;
                self.envdt[2] = self.R_dt;
                self.Penvval[2] = self.PR_val;
            }
            EnvmodeEnum::ADSR_filter => {
                self.Penvpoints = 4;
                self.Penvsustain = 2;
                self.Penvval[0] = self.PA_val;
                self.envdt[1] = self.A_dt;
                self.Penvval[1] = self.PD_val;
                self.envdt[2] = self.D_dt;
                self.Penvval[2] = 64;
                self.envdt[3] = self.R_dt;
                self.Penvval[3] = self.PR_val;
            }
        }
    }

    /// The side effect of every parameter port (`rChangeCb`): back to the
    /// point list unless in free mode, and stamp the edit.
    pub fn changed(&mut self, time: &AbsTime) {
        if !self.Pfreemode {
            self.converttofree();
        }
        self.last_update_timestamp = time.time();
    }

    /// The `envdt#N` port's side effect: an edited point beyond the end
    /// extends the envelope (call after storing `envdt[idx]`/`Penvval[idx]`).
    pub fn changed_point(&mut self, idx: usize, time: &AbsTime) {
        self.changed(time);
        if idx >= self.Penvpoints as usize {
            self.Penvpoints = (idx + 1) as u8;
        }
    }

    /// The `addPoint:i` port.
    pub fn add_point(&mut self, curpoint: i32) {
        if curpoint < 0
            || curpoint > self.Penvpoints as i32
            || self.Penvpoints as usize >= MAX_ENVELOPE_POINTS
        {
            return;
        }
        let mut i = self.Penvpoints as i32;
        while i > curpoint {
            self.envdt[i as usize] = self.envdt[i as usize - 1];
            self.Penvval[i as usize] = self.Penvval[i as usize - 1];
            i -= 1;
        }
        if curpoint == 0 {
            self.envdt[1] = dtreal(64);
        }
        self.Penvpoints += 1;
        if curpoint <= self.Penvsustain as i32 {
            self.Penvsustain = self.Penvsustain.wrapping_add(1);
        }
    }

    /// The `delPoint:i` port.
    pub fn del_point(&mut self, curpoint: i32) {
        if curpoint < 1 || curpoint >= self.Penvpoints as i32 - 1 || self.Penvpoints <= 3 {
            return;
        }
        for i in (curpoint + 1) as usize..self.Penvpoints as usize {
            self.envdt[i - 1] = self.envdt[i];
            self.Penvval[i - 1] = self.Penvval[i];
        }
        self.Penvpoints -= 1;
        if curpoint <= self.Penvsustain as i32 {
            self.Penvsustain = self.Penvsustain.wrapping_sub(1);
        }
    }

    pub fn add2_xml(&self, xml: &mut XmlWrapper) {
        xml.addparbool("free_mode", self.Pfreemode);
        xml.addpar("env_points", self.Penvpoints as i32);
        xml.addpar("env_sustain", self.Penvsustain as i32);
        xml.addpar("env_stretch", self.Penvstretch as i32);
        xml.addparbool("forced_release", self.Pforcedrelease);
        xml.addparbool("linear_envelope", self.Plinearenvelope);
        xml.addparbool("repeating_envelope", self.Prepeating);
        xml.addparreal("A_dt", self.A_dt);
        xml.addparreal("D_dt", self.D_dt);
        xml.addparreal("R_dt", self.R_dt);
        xml.addpar("A_val", self.PA_val as i32);
        xml.addpar("D_val", self.PD_val as i32);
        xml.addpar("S_val", self.PS_val as i32);
        xml.addpar("R_val", self.PR_val as i32);

        if self.Pfreemode || !xml.minimal {
            for i in 0..self.Penvpoints as usize {
                xml.beginbranch_id("POINT", i as i32);
                if i != 0 {
                    xml.addparreal("dt", self.envdt[i]);
                }
                xml.addpar("val", self.Penvval[i] as i32);
                xml.endbranch();
            }
        }
    }

    /// `env_dB2rap`
    #[inline]
    pub fn env_dB2rap(db: f32) -> f32 {
        // max(powf(10.0f, db / 20.0f) - 0.01, 0.0) / .99f, in double
        ((crate::fastmath::powc(2.3025851_f32, db * (1.0 / 20.0)) as f64 - 0.01).max(0.0) / 0.99f32 as f64) as f32
    }

    /// `env_rap2dB`
    #[inline]
    pub fn env_rap2dB(rap: f32) -> f32 {
        20.0 * ((((rap * 0.99) as f64) + 0.01) as f32).log10()
    }

    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper) {
        self.Pfreemode = xml.getparbool("free_mode", self.Pfreemode);
        self.Penvpoints = xml.getpar127("env_points", self.Penvpoints as i32) as u8;
        self.Penvsustain = xml.getpar127("env_sustain", self.Penvsustain as i32) as u8;
        self.Penvstretch = xml.getpar127("env_stretch", self.Penvstretch as i32) as u8;
        self.Pforcedrelease = xml.getparbool("forced_release", self.Pforcedrelease);
        self.Plinearenvelope = xml.getparbool("linear_envelope", self.Plinearenvelope);
        self.Prepeating = xml.getparbool("repeating_envelope", self.Prepeating);

        let version_fix = VersionFixer::new(xml.fileversion(), self.Envmode as i32);

        if !xml.hasparreal("A_dt") {
            self.A_dt = dtreal(xml.getpar127("A_dt", 0));
            self.D_dt = dtreal(xml.getpar127("D_dt", 0));
            self.R_dt = dtreal(xml.getpar127("R_dt", 0));
        } else {
            self.A_dt = xml.getparreal("A_dt", self.A_dt);
            self.D_dt = xml.getparreal("D_dt", self.D_dt);
            self.R_dt = xml.getparreal("R_dt", self.R_dt);
        }

        self.PA_val = version_fix.apply(xml.getpar127("A_val", self.PA_val as i32)) as u8;
        self.PD_val = version_fix.apply(xml.getpar127("D_val", self.PD_val as i32)) as u8;
        self.PS_val = version_fix.apply(xml.getpar127("S_val", self.PS_val as i32)) as u8;
        self.PR_val = version_fix.apply(xml.getpar127("R_val", self.PR_val as i32)) as u8;

        // Penvpoints is at most 127 from getpar127; the arrays hold 40.
        for i in 0..(self.Penvpoints as usize).min(MAX_ENVELOPE_POINTS) {
            if !xml.enterbranch_id("POINT", i as i32) {
                continue;
            }
            if i != 0 {
                if !xml.hasparreal("dt") {
                    let dt = xml.getpar127("dt", dt127(self.envdt[i]));
                    self.envdt[i] = dtreal(dt);
                } else {
                    self.envdt[i] = xml.getparreal("dt", self.envdt[i]);
                }
            }
            self.Penvval[i] = version_fix.apply(xml.getpar127("val", self.Penvval[i] as i32)) as u8;
            xml.exitbranch();
        }

        if !self.Pfreemode {
            self.converttofree();
        }
    }

    pub fn defaults(&mut self) {
        self.Penvstretch = self.Denvstretch;
        self.Pforcedrelease = self.Dforcedrelease;
        self.Plinearenvelope = self.Dlinearenvelope;
        self.Prepeating = self.Drepeating;
        self.A_dt = self.DA_dt;
        self.D_dt = self.DD_dt;
        self.R_dt = self.DR_dt;
        self.PA_val = self.DA_val;
        self.PD_val = self.DD_val;
        self.PS_val = self.DS_val;
        self.PR_val = self.DR_val;
        self.Pfreemode = false;
        self.converttofree();
    }

    fn store2defaults(&mut self) {
        self.Denvstretch = self.Penvstretch;
        self.Dforcedrelease = self.Pforcedrelease;
        self.Dlinearenvelope = self.Plinearenvelope;
        self.Drepeating = self.Prepeating;
        self.DA_dt = self.A_dt;
        self.DD_dt = self.D_dt;
        self.DR_dt = self.R_dt;
        self.DA_val = self.PA_val;
        self.DD_val = self.PD_val;
        self.DS_val = self.PS_val;
        self.DR_val = self.PR_val;
    }
}

/// `version_fixer_t`: between 2.4.3 and 2.4.4 the dB amplitude envelope
/// changed its conversion; values from older files are converted once.
struct VersionFixer {
    mismatch: bool,
}

impl VersionFixer {
    fn new(fileversion: &Version, env_mode: i32) -> Self {
        VersionFixer { mismatch: *fileversion < Version::new(2, 4, 4) && env_mode == 2 }
    }

    fn apply(&self, input: i32) -> i32 {
        if self.mismatch {
            (127.0f32
                * (0.5 * (0.01f32 + 0.99 * crate::fastmath::powc(4.6051702_f32, input as f32 * (1.0 / 127.0) - 1.0)).log10() + 1.0))
                .round() as i32
        } else {
            input
        }
    }
}
