//! `LFOParams` (`Params/LFOParams.*`): the parameters of one LFO.

#![allow(non_upper_case_globals)]

use crate::params::presets::*;
use crate::time::AbsTime;
use crate::xml::{Version, XmlWrapper};

pub const LFO_SINE: u8 = 0;
pub const LFO_TRIANGLE: u8 = 1;
pub const LFO_SQUARE: u8 = 2;
pub const LFO_RAMPUP: u8 = 3;
pub const LFO_RAMPDOWN: u8 = 4;
pub const LFO_EXP_DOWN1: u8 = 5;
pub const LFO_EXP_DOWN2: u8 = 6;
pub const LFO_RANDOM: u8 = 7;

#[derive(Clone, Debug)]
pub struct LFOParams {
    /// frequency, Hz
    pub freq: f32,
    /// intensity
    pub Pintensity: u8,
    /// start phase (0 = random)
    pub Pstartphase: u8,
    /// RND/SQR lp-filter cutoff
    pub Pcutoff: u8,
    /// LFO type (sin, triangle, square, ramp, ...)
    pub PLFOtype: u8,
    /// amplitude randomness (0 = off)
    pub Prandomness: u8,
    /// frequency randomness (0 = off)
    pub Pfreqrand: u8,
    /// delay, seconds (0 = off)
    pub delay: f32,
    /// fade-in, seconds, relative to the delay
    pub fadein: f32,
    /// fade-out on key release, seconds (10.0 = off)
    pub fadeout: f32,
    /// true if the LFO is continuous
    pub Pcontinous: bool,
    /// numerator of the ratio to the tempo (0 = off)
    pub numerator: i32,
    /// denominator of the ratio to the tempo (0 = off)
    pub denominator: i32,
    /// how the LFO is stretched by the note frequency (64 = no stretch)
    pub Pstretch: u8,

    /// what kind the LFO is (frequency, amplitude, filter)
    pub fel: ConsumerLocationType,
    /// consumer location
    pub loc: ConsumerLocation,

    pub last_update_timestamp: i64,

    // Default parameters
    Dfreq: f32,
    Dintensity: u8,
    Dstartphase: u8,
    Dcutoff: u8,
    DLFOtype: u8,
    Drandomness: u8,
    Ddelay: f32,
    Dfadein: f32,
    Dfadeout: f32,
    Dcontinous: bool,
}

impl Default for LFOParams {
    fn default() -> Self {
        Self::new()
    }
}

impl LFOParams {
    /// `LFOParams(time_)`: an unspecified-location LFO.
    pub fn new() -> Self {
        Self::new_full(2.65, 0, 0, 127, 0, 0, 0.0, 0.0, 10.0, false, loc_unspecified)
    }

    /// `LFOParams(freq_, Pintensity_, ..., loc, time_)`
    pub fn new_full(
        freq_: f32,
        Pintensity_: u8,
        Pstartphase_: u8,
        Pcutoff_: u8,
        PLFOtype_: u8,
        Prandomness_: u8,
        delay_: f32,
        fadein_: f32,
        fadeout_: f32,
        Pcontinous_: bool,
        loc: ConsumerLocation,
    ) -> Self {
        let mut p = Self::blank(loc);
        p.Dfreq = freq_;
        p.Dintensity = Pintensity_;
        p.Dstartphase = Pstartphase_;
        p.Dcutoff = Pcutoff_;
        p.DLFOtype = PLFOtype_;
        p.Drandomness = Prandomness_;
        p.Ddelay = delay_;
        p.Dfadein = fadein_;
        p.Dfadeout = fadeout_;
        p.Dcontinous = Pcontinous_;
        p.setup();
        p
    }

    /// `LFOParams(loc, time_)`: the location's defaults.
    pub fn new_loc(loc: ConsumerLocation) -> Self {
        let mut p = Self::blank(loc);
        let mut init = |freq_: f32, Pintensity_: u8, Pstartphase_: u8, delay_: f32| {
            p.Dfreq = freq_;
            p.Dintensity = Pintensity_;
            p.Dstartphase = Pstartphase_;
            p.Dcutoff = 127;
            p.DLFOtype = 0;
            p.Drandomness = 0;
            p.Ddelay = delay_;
            p.Dfadein = 0.0;
            p.Dfadeout = 10.0;
            p.Dcontinous = false;
        };
        match loc {
            ad_global_amp => init(6.49, 0, 64, 0.0),
            ad_global_freq => init(3.71, 0, 64, 0.0),
            ad_global_filter => init(6.49, 0, 64, 0.0),
            ad_voice_amp => init(11.25, 32, 64, 0.94),
            ad_voice_freq => init(1.19, 40, 0, 0.0),
            ad_voice_filter => init(1.19, 20, 64, 0.0),
            _ => panic!("Invalid LFO consumer location"),
        }
        p.setup();
        p
    }

    fn blank(loc: ConsumerLocation) -> Self {
        LFOParams {
            freq: 0.0,
            Pintensity: 0,
            Pstartphase: 0,
            Pcutoff: 0,
            PLFOtype: 0,
            Prandomness: 0,
            Pfreqrand: 0,
            delay: 0.0,
            fadein: 0.0,
            fadeout: 0.0,
            Pcontinous: false,
            numerator: 0,
            denominator: 0,
            Pstretch: 0,
            fel: ConsumerLocationType::Unspecified,
            loc,
            last_update_timestamp: 0,
            Dfreq: 0.0,
            Dintensity: 0,
            Dstartphase: 0,
            Dcutoff: 0,
            DLFOtype: 0,
            Drandomness: 0,
            Ddelay: 0.0,
            Dfadein: 0.0,
            Dfadeout: 0.0,
            Dcontinous: false,
        }
    }

    /// common functionality of the constructors
    fn setup(&mut self) {
        self.fel = match self.loc {
            loc_unspecified => ConsumerLocationType::Unspecified,
            ad_global_freq | ad_voice_freq => ConsumerLocationType::Freq,
            ad_global_amp | ad_voice_amp => ConsumerLocationType::Amp,
            ad_global_filter | ad_voice_filter => ConsumerLocationType::Filter,
            _ => panic!("Invalid lfo consumer location"),
        };
        self.defaults();
    }

    pub fn defaults(&mut self) {
        self.freq = self.Dfreq;
        self.Pintensity = self.Dintensity;
        self.Pstartphase = self.Dstartphase;
        self.Pcutoff = self.Dcutoff;
        self.PLFOtype = self.DLFOtype;
        self.Prandomness = self.Drandomness;
        self.delay = self.Ddelay;
        self.fadein = self.Dfadein;
        self.fadeout = self.Dfadeout;
        self.Pcontinous = self.Dcontinous;
        self.Pfreqrand = 0;
        self.Pstretch = 64;
        self.numerator = 0;
        self.denominator = 4;
    }

    pub fn add2_xml(&self, xml: &mut XmlWrapper) {
        xml.addparreal("freq", self.freq);
        xml.addpar("intensity", self.Pintensity as i32);
        xml.addpar("start_phase", self.Pstartphase as i32);
        xml.addpar("cutoff", self.Pcutoff as i32);
        xml.addpar("lfo_type", self.PLFOtype as i32);
        xml.addpar("randomness_amplitude", self.Prandomness as i32);
        xml.addpar("randomness_frequency", self.Pfreqrand as i32);
        xml.addparreal("delay", self.delay);
        xml.addparreal("fadein", self.fadein);
        xml.addparreal("fadeout", self.fadeout);
        xml.addpar("stretch", self.Pstretch as i32);
        xml.addparbool("continous", self.Pcontinous);
        xml.addpar("numerator", self.numerator);
        xml.addpar("denominator", self.denominator);
    }

    /// Loads the LFO from the xml.
    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper) {
        if *xml.fileversion() < Version::new(3, 0, 4) {
            // the old 0..1 knob position; `/ 12.0` is a double division
            self.freq = ((crate::fastmath::pow2(10.0 * xml.getparreal_lim("freq", self.freq, 0.0, 1.0)) - 1.0)
                as f64
                * (1.0 / 12.0)) as f32;
        } else {
            self.freq = xml.getparreal("freq", self.freq);
        }
        self.Pintensity = xml.getpar127("intensity", self.Pintensity as i32) as u8;
        self.Pstartphase = xml.getpar127("start_phase", self.Pstartphase as i32) as u8;
        self.Pcutoff = xml.getpar127("cutoff", self.Pcutoff as i32) as u8;
        self.PLFOtype = xml.getpar127("lfo_type", self.PLFOtype as i32) as u8;
        self.Prandomness = xml.getpar127("randomness_amplitude", self.Prandomness as i32) as u8;
        self.Pfreqrand = xml.getpar127("randomness_frequency", self.Pfreqrand as i32) as u8;
        if xml.hasparreal("delay") {
            self.delay = xml.getparreal("delay", self.delay);
        } else {
            // Zyn quirk: the default casts the delay to int before scaling.
            let def = ((self.delay as i32) as f32 * 127.0 * (1.0 / 4.0)) as i32;
            self.delay = 4.0 * xml.getpar127("delay", def) as f32 * (1.0 / 127.0);
        }
        if xml.hasparreal("fadein") {
            self.fadein = xml.getparreal("fadein", self.fadein);
        }
        if xml.hasparreal("fadeout") {
            self.fadeout = xml.getparreal("fadeout", self.fadeout);
        }
        self.Pstretch = xml.getpar127("stretch", self.Pstretch as i32) as u8;
        self.Pcontinous = xml.getparbool("continous", self.Pcontinous);
        self.numerator = xml.getpar("numerator", self.numerator, 0, 99);
        self.denominator = xml.getpar("denominator", self.denominator, 0, 99);
    }

    /// `paste`: copies the parameters and stamps the edit.
    pub fn paste(&mut self, x: &LFOParams, time: &AbsTime) {
        self.freq = x.freq;
        self.Pintensity = x.Pintensity;
        self.Pstartphase = x.Pstartphase;
        self.Pcutoff = x.Pcutoff;
        self.PLFOtype = x.PLFOtype;
        self.Prandomness = x.Prandomness;
        self.Pfreqrand = x.Pfreqrand;
        self.delay = x.delay;
        self.fadein = x.fadein;
        self.fadeout = x.fadeout;
        self.Pcontinous = x.Pcontinous;
        self.numerator = x.numerator;
        self.denominator = x.denominator;
        self.Pstretch = x.Pstretch;
        self.last_update_timestamp = time.time();
    }

    /// The side effect of every parameter port (`rChangeCb`): stamp the edit
    /// so running LFOs re-read their parameters.
    pub fn changed(&mut self, time: &AbsTime) {
        self.last_update_timestamp = time.time();
    }

    /// The `Pfreq` port, read: the 0..1 knob position.
    pub fn get_pfreq(&self) -> f32 {
        (12.0 * self.freq + 1.0).log2() * (1.0 / 10.0)
    }

    /// The `Pfreq` port, write (no timestamp, as in the C++).
    pub fn set_pfreq(&mut self, v: f32) {
        self.freq = (crate::fastmath::pow2(10.0 * v) - 1.0) * (1.0 / 12.0);
    }

    /// The `Pdelay` port, read: 0..127.
    pub fn get_pdelay(&self) -> i32 {
        (127.0 * self.delay * (1.0 / 4.0)).round() as i32
    }

    /// The `Pdelay` port, write (no timestamp, as in the C++).
    pub fn set_pdelay(&mut self, v: i32) {
        self.delay = 4.0 * v as f32 * (1.0 / 127.0);
    }
}
