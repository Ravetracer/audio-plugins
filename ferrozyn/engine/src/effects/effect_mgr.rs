//! `EffectMgr` (`Effects/EffectMgr.cpp`): one effect slot (system, insertion
//! or part effect) with its output buffers and its stored settings.
//!
//! As in Zyn, loading from XML only stores the effect type, preset and the
//! 128 settings; `init` (Zyn calls it from `initialize_rt`) creates the
//! effect and applies them.
#![allow(clippy::needless_range_loop, clippy::manual_memcpy, clippy::collapsible_if)]

use crate::effects::alienwah::Alienwah;
use crate::effects::chorus::Chorus;
use crate::effects::distortion::Distortion;
use crate::effects::dynamic_filter::DynamicFilter;
use crate::effects::effect::{Effect, EffectParams};
use crate::effects::echo::Echo;
use crate::effects::eq::EQ;
use crate::effects::phaser::Phaser;
use crate::effects::reverb::Reverb;
use crate::effects::reverse::Reverse;
use crate::effects::sympathetic::Sympathetic;
use crate::globals::{SynthT, MAX_REV_DELAY_SECONDS};
use crate::params::presets::{dynfilter_0, in_effect};
use crate::params::FilterParams;
use crate::time::AbsTime;
use crate::xml::{Version, XmlWrapper};

/// Effect numbers (`nefx`).
pub const EFX_NONE: i32 = 0;
pub const EFX_REVERB: i32 = 1;
pub const EFX_ECHO: i32 = 2;
pub const EFX_CHORUS: i32 = 3;
pub const EFX_PHASER: i32 = 4;
pub const EFX_ALIENWAH: i32 = 5;
pub const EFX_DISTORTION: i32 = 6;
pub const EFX_EQ: i32 = 7;
pub const EFX_DYNAMICFILTER: i32 = 8;
pub const EFX_SYMPATHETIC: i32 = 9;
pub const EFX_REVERSE: i32 = 10;

/// The `switch (nefx)` of `changeeffectrt`.
fn create_effect(
    nefx: i32,
    pars: &EffectParams,
    filterpars: &FilterParams,
    time: &AbsTime,
) -> Option<Box<dyn Effect>> {
    match nefx {
        EFX_REVERB => Some(Box::new(Reverb::new(pars))),
        EFX_ECHO => Some(Box::new(Echo::new(pars))),
        EFX_CHORUS => Some(Box::new(Chorus::new(pars))),
        EFX_PHASER => Some(Box::new(Phaser::new(pars))),
        EFX_ALIENWAH => Some(Box::new(Alienwah::new(pars))),
        EFX_DISTORTION => Some(Box::new(Distortion::new(pars))),
        EFX_EQ => Some(Box::new(EQ::new(pars))),
        EFX_DYNAMICFILTER => Some(Box::new(DynamicFilter::new(pars, filterpars.clone()))),
        EFX_SYMPATHETIC => Some(Box::new(Sympathetic::new(pars))),
        EFX_REVERSE => Some(Box::new(Reverse::new(pars, time))),
        _ => None, // no effect (thru)
    }
}

pub struct EffectMgr {
    /// true iff insertion or part effect
    pub insertion: bool,
    pub efxoutl: Vec<f32>,
    pub efxoutr: Vec<f32>,
    /// The manager's `FilterParams`. While a DynamicFilter exists it holds
    /// the live copy (`Effect::filterpars`); this one is what the next
    /// DynamicFilter is created with.
    filterpars: FilterParams,
    pub nefx: i32,
    pub efx: Option<Box<dyn Effect>>,
    pub numerator: i32,
    pub denominator: i32,
    /// Parameters prior to initialization.
    preset: i8,
    /// The settings loaded from XML, applied by `init`; -1 means "the
    /// preset's default".
    settings: [i16; 128],
    dryonly: bool,
    constPowerMixing: bool,
    samplerate: u32,
    buffersize: usize,
    /// `synth.denormalkillbuf`
    denormalkillbuf: Vec<f32>,
}

impl EffectMgr {
    pub fn new(synth: &SynthT, insertion: bool) -> Self {
        let mut m = EffectMgr {
            insertion,
            efxoutl: vec![0.0; synth.buffersize],
            efxoutr: vec![0.0; synth.buffersize],
            filterpars: FilterParams::new(in_effect),
            nefx: 0,
            efx: None,
            numerator: 0,
            denominator: 4,
            preset: 0,
            settings: [-1; 128], // memset(settings, 255, ...)
            dryonly: false,
            constPowerMixing: true,
            samplerate: synth.samplerate,
            buffersize: synth.buffersize,
            denormalkillbuf: synth.denormalkillbuf.clone(),
        };
        m.defaults();
        m
    }

    pub fn defaults(&mut self) {
        self.changeeffect(0);
        self.setdryonly(false);
    }

    /// The live filter parameters (Zyn's single `filterpars`): the
    /// DynamicFilter's while one exists, the manager's otherwise.
    pub fn filterpars_mut(&mut self) -> &mut FilterParams {
        match self.efx.as_mut().and_then(|e| e.filterpars()) {
            Some(f) => f,
            None => &mut self.filterpars,
        }
    }

    /// `filterpars_mut`, read-only.
    pub fn filterpars_ref(&self) -> &FilterParams {
        match self.efx.as_deref().and_then(|e| e.filterpars_ref()) {
            Some(f) => f,
            None => &self.filterpars,
        }
    }

    /// Change the effect.
    pub fn changeeffectrt(&mut self, nefx_: i32, avoid_smash: bool, time: &AbsTime) {
        self.cleanup();
        if self.nefx == nefx_ && self.efx.is_some() {
            return;
        }
        self.nefx = nefx_;
        self.preset = 0;
        self.efxoutl.fill(0.0);
        self.efxoutr.fill(0.0);
        // Keep the live filter parameters of a DynamicFilter being replaced.
        if let Some(f) = self.efx.as_mut().and_then(|e| e.filterpars()) {
            self.filterpars = f.clone();
        }
        self.efx = None;

        let new_loc = if nefx_ == EFX_DYNAMICFILTER { dynfilter_0 } else { in_effect };
        if new_loc != self.filterpars.loc {
            self.filterpars.update_loc(new_loc);
        }
        let pars = EffectParams {
            insertion: self.insertion,
            Ppreset: 0,
            srate: self.samplerate,
            bufsize: self.buffersize as i32,
            filterprotect: avoid_smash,
        };
        self.efx = create_effect(self.nefx, &pars, &self.filterpars, time);

        // set freq / delay params according to bpm ratio
        if self.numerator > 0 {
            match self.nefx {
                EFX_ECHO | EFX_REVERSE => {
                    let pdelay = ((20320.0 / time.tempo as f32)
                        * (self.numerator as f32 / self.denominator as f32))
                        .round() as i32;
                    if self.numerator != 0 && self.denominator != 0 {
                        self.seteffectparrt(2, pdelay as u8);
                    }
                }
                EFX_CHORUS | EFX_PHASER | EFX_ALIENWAH | EFX_DYNAMICFILTER => {
                    let freq = (time.tempo as f32 * self.denominator as f32) * (1.0 / 240.0)
                        / self.numerator as f32;
                    let pfreq = self.pfreq_for(freq);
                    if self.numerator != 0 && self.denominator != 0 {
                        self.seteffectparrt(2, pfreq as u8);
                    }
                }
                _ => {}
            }
        }

        if !avoid_smash {
            for i in 0..128 {
                self.settings[i] = self.geteffectparrt(i as i32) as i16;
            }
        }
    }

    /// Inverts `(powf(2.0f, Pfreq / 127.0f * 10.0f) - 1.0f) * 0.03f`, with
    /// the divisions folded into reciprocals as the reference build does.
    fn pfreq_for(&self, freq: f32) -> i32 {
        ((freq * (1.0 / 0.03) + 1.0).ln() * ((1.0 / crate::globals::LOG_2) * 12.7)).round() as i32
    }

    pub fn changeeffect(&mut self, nefx_: i32) {
        self.nefx = nefx_;
    }

    pub fn geteffect(&self) -> i32 {
        self.nefx
    }

    pub fn changesettingsrt(&mut self, p_value: &[i16; 128]) {
        for (i, &v) in p_value.iter().enumerate() {
            let mut value = v;
            // check if setting is missing
            if value == -1 {
                value = match &self.efx {
                    Some(e) => e.getpresetpar(self.preset as u8, i as u32) as i16,
                    None => 0,
                };
            }
            // update settings
            self.seteffectparrt(i as i32, value as u8);
        }
    }

    /// Initialize an effect in RT context.
    pub fn init(&mut self, time: &AbsTime) {
        self.kill();
        self.changeeffectrt(self.nefx, true, time);
        self.changepresetrt(self.preset as u8, true);
        let s = self.settings;
        self.changesettingsrt(&s);
    }

    /// Strip the manager of its effect.
    pub fn kill(&mut self) {
        if let Some(f) = self.efx.as_mut().and_then(|e| e.filterpars()) {
            self.filterpars = f.clone();
        }
        self.efx = None;
    }

    /// `Sync::notify` for this slot's effect.
    pub fn notify(&mut self) {
        if let Some(e) = self.efx.as_mut() {
            e.update();
        }
    }

    /// Cleanup the current effect.
    pub fn cleanup(&mut self) {
        if let Some(e) = self.efx.as_mut() {
            e.cleanup();
        }
    }

    pub fn getpreset(&self) -> u8 {
        self.efx.as_ref().map_or(0, |e| e.base().Ppreset)
    }

    pub fn changepreset(&mut self, npreset: u8) {
        self.preset = npreset as i8;
    }

    pub fn changepresetrt(&mut self, npreset: u8, avoid_smash: bool) {
        self.preset = npreset as i8;
        if avoid_smash && self.nefx == EFX_DYNAMICFILTER {
            if let Some(e) = self.efx.as_mut() {
                e.base_mut().Ppreset = npreset;
                return;
            }
        }
        if let Some(e) = self.efx.as_mut() {
            e.setpreset(npreset);
        }
        if !avoid_smash {
            for i in 0..128 {
                self.settings[i] = self.geteffectparrt(i as i32) as i16;
            }
        }
    }

    /// Change a parameter of the current effect.
    pub fn seteffectparrt(&mut self, npar: i32, value: u8) {
        if !(0..128).contains(&npar) {
            return;
        }
        self.settings[npar as usize] = value as i16;
        if let Some(e) = self.efx.as_mut() {
            e.changepar(npar, value);
        }
    }

    pub fn geteffectparrt(&self, npar: i32) -> u8 {
        self.efx.as_ref().map_or(0, |e| e.getpar(npar))
    }

    /// The `numerator` port.
    pub fn set_numerator(&mut self, val: i32, time: &AbsTime) {
        if val >= 0 {
            self.numerator = val;
            self.update_speedfactor(time);
        }
    }

    /// The `denominator` port.
    pub fn set_denominator(&mut self, val: i32, time: &AbsTime) {
        if val > 0 {
            self.denominator = val;
            self.update_speedfactor(time);
        }
    }

    /// The common body of the `numerator` and `denominator` ports.
    fn update_speedfactor(&mut self, time: &AbsTime) {
        // Zyn dereferences efx unchecked here; with no effect there is nothing to do.
        if self.efx.is_none() {
            return;
        }
        if self.numerator != 0 && self.denominator != 0 {
            let sf = self.denominator as f32 / (4.0 * self.numerator as f32);
            self.efx.as_mut().unwrap().base_mut().speedfactor = sf;
            match self.nefx {
                EFX_ECHO | EFX_REVERSE => {
                    // delay = 60 / tempo * 4 * numerator / denominator
                    let delay = 60.0 / (time.tempo as f32 * sf);
                    // `(unsigned char)(float) - 1`: x86 truncates through an
                    // int, so a value past 255 wraps rather than saturates.
                    let pdelay = ((delay * 128.0 / MAX_REV_DELAY_SECONDS) as i32 as u8 as i32) - 1;
                    self.seteffectparrt(2, pdelay as u8);
                }
                EFX_CHORUS | EFX_PHASER | EFX_ALIENWAH | EFX_DYNAMICFILTER => {
                    // Zyn quirk: tempo * 60, computed in double.
                    let freq = (time.tempo as f32 as f64 * 60.0 * sf as f64) as f32;
                    let pfreq = self.pfreq_for(freq);
                    self.seteffectparrt(2, pfreq as u8);
                }
                _ => {}
            }
        } else {
            self.efx.as_mut().unwrap().base_mut().speedfactor = 0.0;
        }
    }

    /// Apply the effect.
    pub fn out(&mut self, smpsl: &mut [f32], smpsr: &mut [f32], time: &AbsTime) {
        let bs = self.buffersize;
        let Some(efx) = self.efx.as_mut() else {
            if !self.insertion {
                smpsl[..bs].fill(0.0);
                smpsr[..bs].fill(0.0);
                self.efxoutl.fill(0.0);
                self.efxoutr.fill(0.0);
            }
            return;
        };
        for i in 0..bs {
            smpsl[i] += self.denormalkillbuf[i];
            smpsr[i] += self.denormalkillbuf[i];
            self.efxoutl[i] = 0.0;
            self.efxoutr[i] = 0.0;
        }
        efx.out(&smpsl[..bs], &smpsr[..bs], &mut self.efxoutl, &mut self.efxoutr, time);

        let volume = efx.base().volume;

        if self.nefx == EFX_EQ {
            // this is needed only for the EQ effect
            smpsl[..bs].copy_from_slice(&self.efxoutl);
            smpsr[..bs].copy_from_slice(&self.efxoutr);
            return;
        }

        if self.insertion {
            // Insertion effect
            let (v1, mut v2);
            if self.constPowerMixing {
                v1 = (1.0 - volume).sqrt();
                v2 = volume.sqrt();
            } else if volume < 0.5 {
                // compatibility mode
                v1 = 1.0;
                v2 = volume * 2.0;
            } else {
                v1 = (1.0 - volume) * 2.0;
                v2 = 1.0;
            }
            if self.nefx == EFX_REVERB || self.nefx == EFX_ECHO {
                v2 *= v2; // for Reverb and Echo, the wet function is not linear
            }

            if self.dryonly {
                // this is used for instrument effect only
                for i in 0..bs {
                    smpsl[i] *= v1;
                    smpsr[i] *= v1;
                    self.efxoutl[i] *= v2;
                    self.efxoutr[i] *= v2;
                }
            } else {
                // normal instrument/insertion effect
                for i in 0..bs {
                    smpsl[i] = smpsl[i] * v1 + self.efxoutl[i] * v2;
                    smpsr[i] = smpsr[i] * v1 + self.efxoutr[i] * v2;
                }
            }
        } else {
            // System effect
            for i in 0..bs {
                self.efxoutl[i] *= 2.0 * volume;
                self.efxoutr[i] *= 2.0 * volume;
                smpsl[i] = self.efxoutl[i];
                smpsr[i] = self.efxoutr[i];
            }
        }
    }

    /// Get the effect volume for the system effect.
    pub fn sysefxgetvolume(&self) -> f32 {
        self.efx.as_ref().map_or(1.0, |e| e.base().outvolume)
    }

    /// Get the EQ response.
    pub fn get_eq_freqresponse(&self, freq: f32) -> f32 {
        match &self.efx {
            Some(e) if self.nefx == EFX_EQ => e.getfreqresponse(freq),
            _ => 0.0,
        }
    }

    pub fn setdryonly(&mut self, value: bool) {
        self.dryonly = value;
    }

    pub fn add2_xml(&mut self, xml: &mut XmlWrapper) {
        xml.addpar("type", self.geteffect());

        if self.geteffect() == 0 {
            return;
        }
        xml.addpar("preset", self.preset as i32);

        xml.beginbranch("EFFECT_PARAMETERS");
        for n in 0..128 {
            let (par, def) = match &self.efx {
                Some(e) => (e.getpar(n) as i32, e.getpresetpar(self.preset as u8, n as u32) as i32),
                None => (self.settings[n as usize] as i32, -1),
            };
            // don't store default values
            if par == def {
                continue;
            }
            xml.beginbranch_id("par_no", n);
            xml.addpar("par", par);
            xml.endbranch();
        }
        if self.nefx == EFX_DYNAMICFILTER {
            xml.beginbranch("FILTER");
            self.filterpars_mut().add2_xml(xml);
            xml.endbranch();
        }
        xml.endbranch();
        xml.addpar("numerator", self.numerator);
        xml.addpar("denominator", self.denominator);
    }

    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper) {
        self.constPowerMixing = *xml.fileversion() >= Version::new(3, 0, 7);

        let t = xml.getpar127("type", self.geteffect());
        self.changeeffect(t);

        if self.geteffect() == 0 {
            return;
        }

        self.preset = xml.getpar127("preset", self.preset as i32) as i8;

        if xml.enterbranch("EFFECT_PARAMETERS") {
            for n in 0..128 {
                if !xml.enterbranch_id("par_no", n) {
                    // Zyn's workaround for old presets: before 3.0.6 every
                    // missing parameter meant 0 (old presets have no DC
                    // offset for Distortion, parameter 11 and up).
                    if *xml.fileversion() < Version::new(3, 0, 6) && (self.geteffect() != 6 || n < 11) {
                        self.settings[n as usize] = 0;
                    } else {
                        self.settings[n as usize] = -1; // use parameter default
                    }
                } else {
                    self.settings[n as usize] = xml.getpar127("par", 0) as i16;
                    xml.exitbranch();
                }
            }
            if xml.enterbranch("FILTER") {
                self.filterpars_mut().getfrom_xml(xml);
                xml.exitbranch();
            }
            xml.exitbranch();
        }
        self.numerator = xml.getpar("numerator", self.numerator, 0, 99);
        self.denominator = xml.getpar("denominator", self.denominator, 1, 99);
        self.cleanup();
    }
}
