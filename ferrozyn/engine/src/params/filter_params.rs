//! `FilterParams` (`Params/FilterParams.*`): the parameters of one filter,
//! including the formant filter's vowels and vowel sequence.
// Index loops as Zyn writes them.
#![allow(clippy::needless_range_loop)]

use crate::dsp::analog_filter::AnalogFilter;
use crate::dsp::filter::{Filter, LOG2_1000};
use crate::dsp::sv_filter::SVFilter;
use crate::globals::{db2rap, FF_MAX_FORMANTS, FF_MAX_SEQUENCE, FF_MAX_VOWELS};
use crate::params::presets::*;
use crate::time::AbsTime;
use crate::util::rnd;
use crate::xml::{Version, XmlWrapper};

/// The lower end of the `basefreq` port's range (`rLog(31.25, 32000)`),
/// which `getfromXML` reads from the port metadata.
pub const BASEFREQ_MIN: f32 = 31.25;

/// `FilterParams::Pvowels_t::formants_t`
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct formants_t {
    /// only relevant for DynFilter's default values
    pub loc: u8,
    pub freq: u8,
    pub amp: u8,
    pub q: u8,
}

/// `FilterParams::Pvowels_t`
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pvowels_t {
    pub formants: [formants_t; FF_MAX_FORMANTS],
}

/// One entry of `FilterParams::Psequence`.
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Psequence_t {
    /// the vowel at this position
    pub nvowel: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FilterParams {
    /// Filter category (Analog/Formant/StVar/Moog/Comb); a 4 bit field in Zyn
    pub Pcategory: u8,
    /// Filter type (for analog lpf, hpf, bpf..)
    pub Ptype: u8,
    /// filter stages+1
    pub Pstages: u8,
    /// Base cutoff frequency (Hz)
    pub basefreq: f32,
    /// Q parameters (resonance or bandwidth)
    pub baseq: f32,
    /// Tracking of center frequency with note frequency (percentage)
    pub freqtracking: f32,
    /// filter's output gain (dB)
    pub gain: f32,

    // Formant filter parameters
    /// how many formants are used
    pub Pnumformants: u8,
    /// how slow varies the formants
    pub Pformantslowness: u8,
    /// how vowels are kept clean (how much try to avoid "mixed" vowels)
    pub Pvowelclearness: u8,
    /// the center frequency of the res. func.
    pub Pcenterfreq: u8,
    /// the number of octaves
    pub Poctavesfreq: u8,

    // Comb filter parameters
    pub Phpf: u8,
    pub Plpf: u8,

    pub Pvowels: [Pvowels_t; FF_MAX_VOWELS],

    /// how many vowels are in the sequence
    pub Psequencesize: u8,
    /// how the sequence is stretched (how the input from filter
    /// envelopes/LFOs/etc. is "stretched")
    pub Psequencestretch: u8,
    /// if the input from filter envelopes/LFOs/etc. is reversed (negated)
    pub Psequencereversed: bool,
    pub Psequence: [Psequence_t; FF_MAX_SEQUENCE],

    /// consumer location
    pub loc: consumer_location_t,
    pub changed: bool,
    /// timestamp of last update to this structure, including any change to
    /// the vowels/formants
    pub last_update_timestamp: i64,

    // stored default parameters
    Dtype: u8,
    Dfreq: u8,
    Dq: u8,
}

impl Default for FilterParams {
    /// `FilterParams(time)`: an effect's filter.
    fn default() -> Self {
        Self::new(in_effect)
    }
}

impl FilterParams {
    fn blank(loc: consumer_location_t, Dtype: u8, Dfreq: u8, Dq: u8) -> Self {
        FilterParams {
            Pcategory: 0,
            Ptype: 0,
            Pstages: 0,
            basefreq: 0.0,
            baseq: 0.0,
            freqtracking: 0.0,
            gain: 0.0,
            Pnumformants: 0,
            Pformantslowness: 0,
            Pvowelclearness: 0,
            Pcenterfreq: 0,
            Poctavesfreq: 0,
            Phpf: 0,
            Plpf: 0,
            Pvowels: [Pvowels_t::default(); FF_MAX_VOWELS],
            Psequencesize: 0,
            Psequencestretch: 0,
            Psequencereversed: false,
            Psequence: [Psequence_t::default(); FF_MAX_SEQUENCE],
            loc,
            changed: false,
            last_update_timestamp: 0,
            Dtype,
            Dfreq,
            Dq,
        }
    }

    /// `FilterParams(loc, time)`: the defaults of a consumer location.
    /// Draws 72 values from `RND` (the random formant frequencies).
    ///
    /// Panics for a location other than `ad_global_filter`,
    /// `ad_voice_filter`, `sub_filter` and `in_effect` (Zyn throws).
    pub fn new(loc: consumer_location_t) -> Self {
        let (t, f, q) = match loc {
            ad_global_filter => (2, 127, 40),
            ad_voice_filter => (2, 127, 60),
            sub_filter => (2, 127, 40),
            in_effect => (0, 64, 64),
            _ => panic!("Invalid filter consumer location"),
        };
        let mut p = Self::blank(loc, t, f, q);
        p.setup();
        p
    }

    /// `FilterParams(Ptype_, Pfreq_, Pq_, loc, time)`: explicit defaults.
    pub fn with_defaults(Ptype_: u8, Pfreq_: u8, Pq_: u8, loc: consumer_location_t) -> Self {
        let mut p = Self::blank(loc, Ptype_, Pfreq_, Pq_);
        p.setup();
        p
    }

    fn setup(&mut self) {
        self.changed = false;
        self.defaults();
    }

    pub fn defaults(&mut self) {
        self.Ptype = self.Dtype;

        self.Pstages = 0;
        self.basefreq = (self.Dfreq as f32 * (1.0 / 64.0) - 1.0) * 5.0;
        self.basefreq = crate::fastmath::pow2(self.basefreq + LOG2_1000);
        let x = self.Dq as f32 * (1.0 / 127.0);
        // powf(x, 2): -ffast-math in the reference build makes this x*x
        self.baseq = (x * x * 1000.0f32.ln()).exp() - 0.9;

        self.gain = 0.0;
        self.freqtracking = 0.0;

        self.Pcategory = 0;

        self.Pnumformants = 3;
        self.Pformantslowness = 64;
        for j in 0..FF_MAX_VOWELS {
            self.defaults_vowel(j);
        }

        self.Psequencesize = 3;
        for (i, s) in self.Psequence.iter_mut().enumerate() {
            s.nvowel = (i % FF_MAX_VOWELS) as u8;
        }

        self.Psequencestretch = 40;
        self.Psequencereversed = false;
        self.Pcenterfreq = 64; // 1 kHz
        self.Poctavesfreq = 64;
        self.Pvowelclearness = 64;
        self.Phpf = 0;
        self.Plpf = 127;
    }

    /// `defaults(int n)`: the defaults of vowel `n`, with random formant
    /// frequencies (one `RND` per formant).
    pub fn defaults_vowel(&mut self, n: usize) {
        let j = n;
        self.update_loc_vowel(self.loc, n);
        for i in 0..FF_MAX_FORMANTS {
            self.Pvowels[j].formants[i].freq = (rnd() * 127.0) as i32 as u8; // some random freqs
            self.Pvowels[j].formants[i].q = 64;
            self.Pvowels[j].formants[i].amp = 127;
        }
    }

    /// `updateLoc(int newloc)`
    pub fn update_loc(&mut self, newloc: consumer_location_t) {
        self.loc = newloc;
        for j in 0..FF_MAX_VOWELS {
            self.update_loc_vowel(newloc, j);
        }
    }

    /// `updateLoc(int newloc, int n)`
    fn update_loc_vowel(&mut self, newloc: consumer_location_t, n: usize) {
        let j = n;
        for i in 0..FF_MAX_FORMANTS {
            // Zyn's comments say "0 .. 5" for dynfilter_3 and "6 .. 9" for
            // dynfilter_4; the value is j * 3 + i either way.
            self.Pvowels[j].formants[i].loc =
                if (newloc == dynfilter_3 && i < 2 && j < 3) || (newloc == dynfilter_4 && i < 2 && j < 2) {
                    (j * 3 + i) as u8
                } else {
                    u8::MAX
                };
        }
    }

    // ---- parameter control ------------------------------------------------

    /// The cutoff in octaves relative to 1 kHz.
    pub fn getfreq(&self) -> f32 {
        // `log2(basefreq)` resolves to the double overload in the reference
        // build; log2f(1000.0f) is float.
        ((self.basefreq as f64).log2() - 1000.0f32.log2() as f64) as f32
    }

    pub fn getq(&self) -> f32 {
        self.baseq
    }

    pub fn getfreqtracking(&self, notefreq: f32) -> f32 {
        (notefreq * (1.0 / 440.0)).log2() * (self.freqtracking * (1.0 / 100.0))
    }

    pub fn getgain(&self) -> f32 {
        self.gain
    }

    // ---- wrappers old <-> new parameters ----------------------------------

    pub fn baseqFromOldPq(Pq: i32) -> f32 {
        let x = Pq as f32 * (1.0 / 127.0);
        (x * x * 1000.0f32.ln()).exp() - 0.9
    }

    pub fn gainFromOldPgain(Pgain: i32) -> f32 {
        (Pgain as f32 * (1.0 / 64.0) - 1.0) * 30.0 // -30..30dB
    }

    pub fn basefreqFromOldPreq(Pfreq: i32) -> f32 {
        let tmp = (Pfreq as f32 * (1.0 / 64.0) - 1.0) * 5.0;
        crate::fastmath::pow2(tmp + LOG2_1000)
    }

    /// The center frequency of the formant's graph.
    pub fn getcenterfreq(&self) -> f32 {
        10000.0 * crate::fastmath::powc(2.3025851_f32, -(1.0 - self.Pcenterfreq as f32 * (1.0 / 127.0)) * 2.0)
    }

    /// The number of octaves the formant functions apply to.
    pub fn getoctavesfreq(&self) -> f32 {
        0.25 + self.Poctavesfreq as f32 * (10.0 * (1.0 / 127.0))
    }

    /// The frequency from x, where x is [0..1].
    pub fn getfreqx(&self, x: f32) -> f32 {
        let x = if x > 1.0 { 1.0 } else { x };
        let octf = crate::fastmath::pow2(self.getoctavesfreq());
        self.getcenterfreq() / octf.sqrt() * octf.powf(x)
    }

    /// The x coordinate from a frequency (used by the UI).
    pub fn getfreqpos(&self, freq: f32) -> f32 {
        (freq.ln() - self.getfreqx(0.0).ln()) / 2.0f32.ln() / self.getoctavesfreq()
    }

    pub fn getformantfreq(&self, freq: u8) -> f32 {
        self.getfreqx(freq as f32 * (1.0 / 127.0))
    }

    pub fn getformantamp(&self, amp: u8) -> f32 {
        crate::fastmath::powc(-2.3025851_f32, (1.0 - amp as f32 * (1.0 / 127.0)) * 4.0)
    }

    pub fn getformantq(&self, q: u8) -> f32 {
        crate::fastmath::powc(3.218876_f32, (q as f32 - 32.0) * (1.0 / 64.0))
    }

    // ---- port side effects --------------------------------------------------

    /// `rChangeCb` of the FilterParams ports: every parameter write through a
    /// port (and every formant write through `Pvowels#/`) marks the object
    /// changed and stamps it with the current frame.
    pub fn param_changed(&mut self, time: Option<&AbsTime>) {
        self.changed = true;
        if let Some(t) = time {
            self.last_update_timestamp = t.time();
        }
    }

    /// Port `Pfreq::i` (deprecated 0..127 cutoff), write.
    pub fn set_pfreq(&mut self, Pfreq: i32, time: Option<&AbsTime>) {
        self.basefreq = Self::basefreqFromOldPreq(Pfreq);
        self.param_changed(time);
    }

    /// Port `Pfreq::i`, read.
    pub fn get_pfreq(&self) -> i32 {
        let mut tmp = self.basefreq;
        tmp = tmp.log2() - LOG2_1000;
        tmp = ((tmp as f64 * (1.0 / 5.0) + 1.0) * 64.0) as f32;
        tmp.round() as i32
    }

    /// Port `Pfreqtrack::i` (deprecated 0..127 tracking), write.
    pub fn set_pfreqtrack(&mut self, Pfreqtracking: i32, time: Option<&AbsTime>) {
        self.freqtracking = 100.0 * (Pfreqtracking as f32 - 64.0) * (1.0 / 64.0);
        self.param_changed(time);
    }

    /// Port `Pfreqtrack::i`, read.
    pub fn get_pfreqtrack(&self) -> i32 {
        ((self.freqtracking * (1.0 / 100.0)) * 64.0 + 64.0).round() as i32
    }

    /// Port `Pgain::i` (deprecated 0..127 gain), write.
    pub fn set_pgain(&mut self, Pgain: i32, time: Option<&AbsTime>) {
        self.gain = Self::gainFromOldPgain(Pgain); // -30..30dB
        self.param_changed(time);
    }

    /// Port `Pgain::i`, read.
    pub fn get_pgain(&self) -> i32 {
        ((self.gain * (1.0 / 30.0) + 1.0) * 64.0).round() as i32
    }

    /// Port `Pq::i` (deprecated 0..127 Q), write.
    pub fn set_pq(&mut self, Pq: i32, time: Option<&AbsTime>) {
        self.baseq = Self::baseqFromOldPq(Pq);
        self.param_changed(time);
    }

    /// Port `Pq::i`, read.
    pub fn get_pq(&self) -> i32 {
        (127.0 * ((0.9 + self.baseq).ln() / 1000.0f32.ln()).sqrt()).round() as i32
    }

    /// Port `response:`: the coefficients of the response graph, as the UI
    /// receives them (stages, then b0..b2, a0..a2), or `None` when Zyn sends
    /// no reply. Analog and SV filters are computed at 48 kHz; the Moog
    /// graph is drawn with the analog filter of type `4 - Ptype`.
    pub fn response(&self) -> Option<Vec<f32>> {
        let stages = self.Pstages as f32;
        match self.Pcategory {
            0 => {
                let mut order = 0;
                let mut gain = db2rap(self.getgain());
                if self.Ptype != 6 && self.Ptype != 7 && self.Ptype != 8 {
                    gain = 1.0;
                }
                let cf = AnalogFilter::computeCoeff(
                    self.Ptype as i32,
                    Filter::getrealfreq(self.getfreq()),
                    self.getq(),
                    self.Pstages as i32,
                    gain,
                    48000.0,
                    &mut order,
                );
                match order {
                    2 => Some(vec![stages, cf.c[0], cf.c[1], cf.c[2], 0.0, cf.d[1], cf.d[2]]),
                    1 => Some(vec![stages, cf.c[0], cf.c[1], 0.0, cf.d[1]]),
                    _ => None,
                }
            }
            2 => {
                let gain = db2rap(self.getgain());
                let cf = SVFilter::computeResponse(
                    self.Ptype as i32,
                    Filter::getrealfreq(self.getfreq()),
                    self.getq(),
                    self.Pstages as i32,
                    gain,
                    48000.0,
                );
                Some(vec![stages, cf.b[0], cf.b[1], cf.b[2], 0.0, -cf.a[1], -cf.a[2]])
            }
            3 => {
                let mut order = 0;
                let mut gain = db2rap(self.getgain());
                if self.Ptype != 6 && self.Ptype != 7 && self.Ptype != 8 {
                    gain = 1.0;
                }
                let tmp = 4 - self.Ptype as i32;
                if !(0..=8).contains(&tmp) {
                    return None;
                }
                let cf = AnalogFilter::computeCoeff(
                    tmp,
                    Filter::getrealfreq(self.getfreq()),
                    self.getq(),
                    self.Pstages as i32,
                    gain,
                    48000.0,
                    &mut order,
                );
                Some(vec![stages, cf.c[0], cf.c[1], cf.c[2], 0.0, cf.d[1], cf.d[2]])
            }
            _ => None,
        }
    }

    // ---- XML ----------------------------------------------------------------

    /// `add2XMLsection`: the formants of vowel `n`.
    pub fn add2_xmlsection(&self, xml: &mut XmlWrapper, n: usize) {
        let nvowel = n;
        for nformant in 0..FF_MAX_FORMANTS {
            let f = &self.Pvowels[nvowel].formants[nformant];
            xml.beginbranch_id("FORMANT", nformant as i32);
            xml.addpar("freq", f.freq as i32);
            xml.addpar("amp", f.amp as i32);
            xml.addpar("q", f.q as i32);
            xml.endbranch();
        }
    }

    pub fn add2_xml(&self, xml: &mut XmlWrapper) {
        // filter parameters
        xml.addpar("category", self.Pcategory as i32);
        xml.addpar("type", self.Ptype as i32);
        xml.addparreal("basefreq", self.basefreq);
        xml.addparreal("baseq", self.baseq);
        xml.addpar("stages", self.Pstages as i32);
        xml.addparreal("freq_tracking", self.freqtracking);
        xml.addparreal("gain", self.gain);

        // formant filter parameters
        if self.Pcategory == 1 || !xml.minimal {
            xml.beginbranch("FORMANT_FILTER");
            xml.addpar("num_formants", self.Pnumformants as i32);
            xml.addpar("formant_slowness", self.Pformantslowness as i32);
            xml.addpar("vowel_clearness", self.Pvowelclearness as i32);
            xml.addpar("center_freq", self.Pcenterfreq as i32);
            xml.addpar("octaves_freq", self.Poctavesfreq as i32);
            for nvowel in 0..FF_MAX_VOWELS {
                xml.beginbranch_id("VOWEL", nvowel as i32);
                self.add2_xmlsection(xml, nvowel);
                xml.endbranch();
            }
            xml.addpar("sequence_size", self.Psequencesize as i32);
            xml.addpar("sequence_stretch", self.Psequencestretch as i32);
            xml.addparbool("sequence_reversed", self.Psequencereversed);
            for nseq in 0..FF_MAX_SEQUENCE {
                xml.beginbranch_id("SEQUENCE_POS", nseq as i32);
                xml.addpar("vowel_id", self.Psequence[nseq].nvowel as i32);
                xml.endbranch();
            }
            xml.endbranch();
        }
    }

    /// `getfromXMLsection`: the formants of vowel `n`.
    pub fn getfrom_xmlsection(&mut self, xml: &mut XmlWrapper, n: usize) {
        let nvowel = n;
        for nformant in 0..FF_MAX_FORMANTS {
            if !xml.enterbranch_id("FORMANT", nformant as i32) {
                continue;
            }
            let f = &mut self.Pvowels[nvowel].formants[nformant];
            f.freq = xml.getpar127("freq", f.freq as i32) as u8;
            f.amp = xml.getpar127("amp", f.amp as i32) as u8;
            f.q = xml.getpar127("q", f.q as i32) as u8;
            xml.exitbranch();
        }
    }

    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper) {
        let upgrade_3_0_2 = *xml.fileversion() < Version::new(3, 0, 2) && xml.getparreal("basefreq", -1.0) < 0.0;

        // filter parameters
        // Zyn quirk: Pcategory is a 4 bit field, so a value above 15 wraps.
        self.Pcategory = (xml.getpar127("category", self.Pcategory as i32) & 0x0f) as u8;
        self.Ptype = xml.getpar127("type", self.Ptype as i32) as u8;
        self.Pstages = xml.getpar127("stages", self.Pstages as i32) as u8;
        if upgrade_3_0_2 {
            let Pfreq = xml.getpar127("freq", 0);
            self.basefreq = (Pfreq as f32 * (1.0 / 64.0) - 1.0) * 5.0;
            self.basefreq = crate::fastmath::pow2(self.basefreq + LOG2_1000);
            let Pq = xml.getpar127("q", 0);
            let x = Pq as f32 * (1.0 / 127.0);
            self.baseq = (x * x * 1000.0f32.ln()).exp() - 0.9;
            let Pgain = xml.getpar127("gain", 0);
            self.gain = (Pgain as f32 * (1.0 / 64.0) - 1.0) * 30.0; // -30..30dB
            let Pfreqtracking = xml.getpar127("freq_track", 0);
            self.freqtracking = 100.0 * (Pfreqtracking as f32 - 64.0) * (1.0 / 64.0);
        } else {
            self.basefreq = xml.getparreal("basefreq", 1000.0);
            self.baseq = xml.getparreal("baseq", 10.0);
            self.gain = xml.getparreal("gain", 0.0);
            self.freqtracking = xml.getparreal("freq_tracking", 0.0);
        }
        // std::max(basefreq, basefreq_min)
        if self.basefreq < BASEFREQ_MIN {
            self.basefreq = BASEFREQ_MIN;
        }

        // formant filter parameters
        if xml.enterbranch("FORMANT_FILTER") {
            self.Pnumformants = xml.getpar127("num_formants", self.Pnumformants as i32) as u8;
            self.Pformantslowness = xml.getpar127("formant_slowness", self.Pformantslowness as i32) as u8;
            self.Pvowelclearness = xml.getpar127("vowel_clearness", self.Pvowelclearness as i32) as u8;
            self.Pcenterfreq = xml.getpar127("center_freq", self.Pcenterfreq as i32) as u8;
            self.Poctavesfreq = xml.getpar127("octaves_freq", self.Poctavesfreq as i32) as u8;

            for nvowel in 0..FF_MAX_VOWELS {
                if !xml.enterbranch_id("VOWEL", nvowel as i32) {
                    continue;
                }
                self.getfrom_xmlsection(xml, nvowel);
                xml.exitbranch();
            }
            self.Psequencesize = xml.getpar127("sequence_size", self.Psequencesize as i32) as u8;
            self.Psequencestretch = xml.getpar127("sequence_stretch", self.Psequencestretch as i32) as u8;
            self.Psequencereversed = xml.getparbool("sequence_reversed", self.Psequencereversed);
            for nseq in 0..FF_MAX_SEQUENCE {
                if !xml.enterbranch_id("SEQUENCE_POS", nseq as i32) {
                    continue;
                }
                self.Psequence[nseq].nvowel =
                    xml.getpar("vowel_id", self.Psequence[nseq].nvowel as i32, 0, FF_MAX_VOWELS as i32 - 1) as u8;
                xml.exitbranch();
            }
            xml.exitbranch();
        }
    }
}
