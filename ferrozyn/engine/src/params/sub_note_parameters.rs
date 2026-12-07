//! `SUBnoteParameters` (`Params/SUBnoteParameters.*`): the parameters of the
//! subtractive synth (SUBsynth).
//!
//! The arithmetic follows what the reference build (-O3 -ffast-math)
//! computes, checked against its disassembly: divisions by constants are
//! multiplications by reciprocals, `powf(C, x)` is `expf(ln C * x)`, and
//! some sums are regrouped the way GCC regrouped them.

// The overtone tables are indexed loops in the C++; the logarithms of the
// magnitude scales are the float constants the reference uses.
#![allow(clippy::needless_range_loop, clippy::excessive_precision)]

use crate::globals::MAX_SUB_HARMONICS;
use crate::params::envelope_params::EnvelopeParams;
use crate::params::filter_params::FilterParams;
use crate::params::presets::*;
use crate::time::AbsTime;
use crate::xml::{Version, XmlWrapper};

/// `LOG_10`
const LN_10: f32 = crate::globals::LOG_10;
/// `ln 100`
const LN_100: f32 = 4.605_170_2;

/// The `POvertoneSpread` struct.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OvertoneSpread {
    pub r#type: u8,
    pub par1: u8,
    pub par2: u8,
    pub par3: u8,
}

#[derive(Clone, Debug)]
pub struct SUBnoteParameters {
    // amplitude parameters
    /// false for mono, true for stereo
    pub Pstereo: bool,
    pub Volume: f32,
    pub PPanning: u8,
    pub AmpVelocityScaleFunction: f32,
    pub AmpEnvelope: Box<EnvelopeParams>,

    // frequency parameters
    pub PDetune: u16,
    pub PCoarseDetune: u16,
    pub PDetuneType: u8,
    pub PFreqEnvelopeEnabled: bool,
    pub FreqEnvelope: Box<EnvelopeParams>,
    pub PBandWidthEnvelopeEnabled: bool,
    pub BandWidthEnvelope: Box<EnvelopeParams>,
    pub PBendAdjust: u8,
    pub POffsetHz: u8,

    // filter parameters (global)
    pub PGlobalFilterEnabled: bool,
    pub GlobalFilter: Box<FilterParams>,
    pub PGlobalFilterVelocityScale: u8,
    pub PGlobalFilterVelocityScaleFunction: u8,
    pub GlobalFilterEnvelope: Box<EnvelopeParams>,

    // other parameters
    /// If the base frequency is fixed to 440 Hz
    pub Pfixedfreq: bool,
    /// Equal temperament (used only if `Pfixedfreq` is enabled). 0: the
    /// frequency is fixed (to 440 Hz); 64: 1 MIDI halftone -> 1 frequency
    /// halftone.
    pub PfixedfreqET: u8,

    pub POvertoneSpread: OvertoneSpread,
    pub POvertoneFreqMult: [f32; MAX_SUB_HARMONICS],

    /// how many times the filters are applied
    pub Pnumstages: u8,
    /// bandwidth
    pub Pbandwidth: u8,
    /// How the magnitudes are computed (0=linear, 1=-60dB, 2=-60dB)
    pub Phmagtype: u8,
    /// Magnitudes
    pub Phmag: [u8; MAX_SUB_HARMONICS],
    /// Relative bandwidth ("64" = 1.0)
    pub Phrelbw: [u8; MAX_SUB_HARMONICS],
    /// how much the bandwidth is increased according to lower/higher
    /// frequency; 64 is the default
    pub Pbwscale: u8,
    /// how the harmonics start (0 = zero, 1 = random, 2 = one)
    pub Pstart: u8,

    pub last_update_timestamp: i64,
}

impl Default for SUBnoteParameters {
    fn default() -> Self {
        Self::new()
    }
}

impl SUBnoteParameters {
    pub fn new() -> Self {
        let mut AmpEnvelope = Box::new(EnvelopeParams::new(64, true));
        AmpEnvelope.init(ad_global_amp);
        let mut FreqEnvelope = Box::new(EnvelopeParams::new(64, false));
        FreqEnvelope.init(sub_freq);
        let mut BandWidthEnvelope = Box::new(EnvelopeParams::new(64, false));
        BandWidthEnvelope.init(sub_bandwidth);

        let GlobalFilter = Box::new(FilterParams::new(sub_filter));
        let mut GlobalFilterEnvelope = Box::new(EnvelopeParams::new(0, true));
        GlobalFilterEnvelope.init(sub_filter);

        let mut p = SUBnoteParameters {
            Pstereo: true,
            Volume: 0.0,
            PPanning: 64,
            AmpVelocityScaleFunction: 0.0,
            AmpEnvelope,
            PDetune: 8192,
            PCoarseDetune: 0,
            PDetuneType: 1,
            PFreqEnvelopeEnabled: false,
            FreqEnvelope,
            PBandWidthEnvelopeEnabled: false,
            BandWidthEnvelope,
            PBendAdjust: 88,
            POffsetHz: 64,
            PGlobalFilterEnabled: false,
            GlobalFilter,
            PGlobalFilterVelocityScale: 0,
            PGlobalFilterVelocityScaleFunction: 64,
            GlobalFilterEnvelope,
            Pfixedfreq: false,
            PfixedfreqET: 0,
            POvertoneSpread: OvertoneSpread::default(),
            POvertoneFreqMult: [0.0; MAX_SUB_HARMONICS],
            Pnumstages: 2,
            Pbandwidth: 40,
            Phmagtype: 0,
            Phmag: [0; MAX_SUB_HARMONICS],
            Phrelbw: [64; MAX_SUB_HARMONICS],
            Pbwscale: 64,
            Pstart: 1,
            last_update_timestamp: 0,
        };
        p.defaults();
        p
    }

    /// Identifies the active harmonic positions: fills `pos` with the
    /// indices of the harmonics whose magnitude is not zero and returns
    /// their count.
    pub fn active_harmonics(&self, pos: &mut [i32; MAX_SUB_HARMONICS]) -> i32 {
        let mut harmonics = 0;
        for n in 0..MAX_SUB_HARMONICS {
            if self.Phmag[n] == 0 {
                continue;
            }
            pos[harmonics] = n as i32;
            harmonics += 1;
        }
        harmonics as i32
    }

    /// The bandwidth of one harmonic's filters, relative to its frequency.
    pub fn convert_bandwidth(bw_: i32, stages: i32, freq: f32, scale: i32, relbw: i32) -> f32 {
        // the bandwidth is not absolute(Hz); it is relative to frequency
        let a = (((bw_ as f32 - 127.0) * (4.0 * (1.0 / 127.0))) * LN_10).exp();

        // Bandwidth Scale
        let b = (1000.0 / freq).powf((scale as f32 - 64.0) * (3.0 * (1.0 / 64.0)));

        // Relative BandWidth
        let c = (((relbw as f32 - 64.0) * (1.0 / 64.0)) * LN_100).exp();

        // The reference multiplies in this grouping.
        let bw = (stages as f32 * c) * (a * b);

        // minss: 25 unless the bandwidth is below it
        if bw < 25.0 { bw } else { 25.0 }
    }

    /// The magnitude of a harmonic from its `Phmag` value and the scale type.
    pub fn convert_harmonic_mag(mag: i32, r#type: i32) -> f32 {
        let m = mag as f32 * (1.0 / 127.0);
        let hmagnew = 1.0 - m;

        match r#type {
            1 => (hmagnew * -4.605_170_249_938_965).exp(),
            2 => (hmagnew * -6.907_755_374_908_447).exp(),
            3 => (hmagnew * -9.210_340_499_877_93).exp(),
            4 => (hmagnew * -11.512_925_148_010_254).exp(),
            // 1.0 - hmagnew, which the reference folds back to mag / 127
            _ => m,
        }
    }

    pub fn defaults(&mut self) {
        self.Volume = 0.0;
        self.PPanning = 64;
        self.AmpVelocityScaleFunction = 70.86;

        self.Pfixedfreq = false;
        self.PfixedfreqET = 0;
        self.PBendAdjust = 88; // 64 + 24
        self.POffsetHz = 64;
        self.Pnumstages = 2;
        self.Pbandwidth = 40;
        self.Phmagtype = 0;
        self.Pbwscale = 64;
        self.Pstereo = true;
        self.Pstart = 1;

        self.PDetune = 8192;
        self.PCoarseDetune = 0;
        self.PDetuneType = 1;
        self.PFreqEnvelopeEnabled = false;
        self.PBandWidthEnvelopeEnabled = false;

        self.POvertoneSpread = OvertoneSpread::default();
        self.update_frequency_multipliers();

        for n in 0..MAX_SUB_HARMONICS {
            self.Phmag[n] = 0;
            self.Phrelbw[n] = 64;
        }
        self.Phmag[0] = 127;

        self.PGlobalFilterEnabled = false;
        self.PGlobalFilterVelocityScale = 0;
        self.PGlobalFilterVelocityScaleFunction = 64;

        self.AmpEnvelope.defaults();
        self.FreqEnvelope.defaults();
        self.BandWidthEnvelope.defaults();
        self.GlobalFilter.defaults();
        self.GlobalFilterEnvelope.defaults();
    }

    /// Recomputes `POvertoneFreqMult` from `POvertoneSpread`.
    pub fn update_frequency_multipliers(&mut self) {
        let sp = self.POvertoneSpread;
        let par1 = sp.par1 as f32 * (1.0 / 255.0);
        // powf(10, -(1 - par1) * 3)
        let par1pow = (((par1 - 1.0) * 3.0) * LN_10).exp();
        let par2 = sp.par2 as f32 * (1.0 / 255.0);
        let par3 = 1.0 - sp.par3 as f32 * (1.0 / 255.0);

        // Loop invariants as the reference computes them.
        let thresh = ((100.0 * (par2 * par2)) as i32 + 1) as f32;
        let tmp3 = par1pow * 100.0 + 1.0;
        let inv3 = 1.0 / tmp3;
        let exp3 = 1.0 - par2 * 0.8;
        let exp4 = 3.0 * par2 + 1.0;
        let one_minus_par1pow = 1.0 - par1pow;
        let ten_par1pow = par1pow * 10.0;
        let sine_k = (par2 * par2) * 3.138_451_1; // PI * 0.999
        let sqrt_par1pow = (par1pow as f64).sqrt();
        let tmp6 = (par2 + par2) * (par2 + par2) + 0.1;
        let inv7 = 1.0 / (par1 + 1.0);

        for n in 0..MAX_SUB_HARMONICS {
            let nf = n as f32;
            let n1 = nf + 1.0;
            // `result` and the value whose floor is the nearest harmonic
            // (`result + 0.5`, regrouped by the reference where it adds
            // constants).
            let (result, iresult) = match sp.r#type {
                1 => {
                    if n1 < thresh {
                        (n1, (nf + 1.5).floor())
                    } else {
                        let r = n1 + (n1 - thresh) * (par1pow * 8.0);
                        (r, (r + 0.5).floor())
                    }
                }
                2 => {
                    if n1 < thresh {
                        (n1, (nf + 1.5).floor())
                    } else {
                        let r = n1 + (thresh - n1) * (par1pow * 0.9);
                        (r, (r + 0.5).floor())
                    }
                }
                3 => {
                    let v = (nf * inv3).powf(exp3) * tmp3;
                    (v + 1.0, (v + 1.5).floor())
                }
                4 => {
                    let r = (nf * one_minus_par1pow + 1.0) + (0.1 * nf).powf(exp4) * ten_par1pow;
                    (r, (r + 0.5).floor())
                }
                5 => {
                    let s = (nf * sine_k).sin();
                    let r = ((s + s) as f64 * sqrt_par1pow + n1 as f64) as f32;
                    (r, (r + 0.5).floor())
                }
                6 => {
                    let v = ((0.8 * nf).powf(tmp6) * par1 + 1.0).powf(tmp6) * nf;
                    (v + 1.0, (v + 1.5).floor())
                }
                7 => {
                    let r = (par1 + n1) * inv7;
                    (r, (r + 0.5).floor())
                }
                _ => (n1, (nf + 1.5).floor()),
            };
            self.POvertoneFreqMult[n] = (result - iresult) * par3 + iresult;
        }
    }

    // ---- port side effects --------------------------------------------------

    /// `rChangeCb` of most ports: stamp the edit.
    pub fn param_changed(&mut self, time: Option<&AbsTime>) {
        if let Some(t) = time {
            self.last_update_timestamp = t.time();
        }
    }

    /// `rChangeCb` of the `POvertoneSpread.*` ports: recompute the
    /// frequency multipliers, then stamp the edit.
    pub fn overtone_spread_changed(&mut self, time: Option<&AbsTime>) {
        self.update_frequency_multipliers();
        self.param_changed(time);
    }

    /// Port `clear:`: reset all harmonics to equal bandwidth and zero
    /// amplitude, the first one to full amplitude.
    pub fn clear(&mut self) {
        for i in 0..MAX_SUB_HARMONICS {
            self.Phmag[i] = 0;
            self.Phrelbw[i] = 64;
        }
        self.Phmag[0] = 127;
    }

    // ---- XML ------------------------------------------------------------------

    pub fn add2_xml(&self, xml: &mut XmlWrapper) {
        xml.addpar("num_stages", self.Pnumstages as i32);
        xml.addpar("harmonic_mag_type", self.Phmagtype as i32);
        xml.addpar("start", self.Pstart as i32);

        xml.beginbranch("HARMONICS");
        for i in 0..MAX_SUB_HARMONICS {
            if self.Phmag[i] == 0 && xml.minimal {
                continue;
            }
            xml.beginbranch_id("HARMONIC", i as i32);
            xml.addpar("mag", self.Phmag[i] as i32);
            xml.addpar("relbw", self.Phrelbw[i] as i32);
            xml.endbranch();
        }
        xml.endbranch();

        xml.beginbranch("AMPLITUDE_PARAMETERS");
        xml.addparbool("stereo", self.Pstereo);
        xml.addparreal("volume", self.Volume);
        xml.addpar("panning", self.PPanning as i32);
        xml.addparreal("velocity_sensing", self.AmpVelocityScaleFunction);
        xml.beginbranch("AMPLITUDE_ENVELOPE");
        self.AmpEnvelope.add2_xml(xml);
        xml.endbranch();
        xml.endbranch();

        xml.beginbranch("FREQUENCY_PARAMETERS");
        xml.addparbool("fixed_freq", self.Pfixedfreq);
        xml.addpar("fixed_freq_et", self.PfixedfreqET as i32);
        xml.addpar("bend_adjust", self.PBendAdjust as i32);
        xml.addpar("offset_hz", self.POffsetHz as i32);

        xml.addpar("detune", self.PDetune as i32);
        xml.addpar("coarse_detune", self.PCoarseDetune as i32);
        xml.addpar("overtone_spread_type", self.POvertoneSpread.r#type as i32);
        xml.addpar("overtone_spread_par1", self.POvertoneSpread.par1 as i32);
        xml.addpar("overtone_spread_par2", self.POvertoneSpread.par2 as i32);
        xml.addpar("overtone_spread_par3", self.POvertoneSpread.par3 as i32);
        xml.addpar("detune_type", self.PDetuneType as i32);

        xml.addpar("bandwidth", self.Pbandwidth as i32);
        xml.addpar("bandwidth_scale", self.Pbwscale as i32);

        xml.addparbool("freq_envelope_enabled", self.PFreqEnvelopeEnabled);
        if self.PFreqEnvelopeEnabled || !xml.minimal {
            xml.beginbranch("FREQUENCY_ENVELOPE");
            self.FreqEnvelope.add2_xml(xml);
            xml.endbranch();
        }

        xml.addparbool("band_width_envelope_enabled", self.PBandWidthEnvelopeEnabled);
        if self.PBandWidthEnvelopeEnabled || !xml.minimal {
            xml.beginbranch("BANDWIDTH_ENVELOPE");
            self.BandWidthEnvelope.add2_xml(xml);
            xml.endbranch();
        }
        xml.endbranch();

        xml.beginbranch("FILTER_PARAMETERS");
        xml.addparbool("enabled", self.PGlobalFilterEnabled);
        if self.PGlobalFilterEnabled || !xml.minimal {
            xml.beginbranch("FILTER");
            self.GlobalFilter.add2_xml(xml);
            xml.endbranch();

            xml.addpar("filter_velocity_sensing", self.PGlobalFilterVelocityScaleFunction as i32);
            xml.addpar("filter_velocity_sensing_amplitude", self.PGlobalFilterVelocityScale as i32);

            xml.beginbranch("FILTER_ENVELOPE");
            self.GlobalFilterEnvelope.add2_xml(xml);
            xml.endbranch();
        }
        xml.endbranch();
    }

    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper) {
        self.Pnumstages = xml.getpar127("num_stages", self.Pnumstages as i32) as u8;
        self.Phmagtype = xml.getpar127("harmonic_mag_type", self.Phmagtype as i32) as u8;
        self.Pstart = xml.getpar127("start", self.Pstart as i32) as u8;

        if xml.enterbranch("HARMONICS") {
            self.Phmag[0] = 0;
            for i in 0..MAX_SUB_HARMONICS {
                if !xml.enterbranch_id("HARMONIC", i as i32) {
                    continue;
                }
                self.Phmag[i] = xml.getpar127("mag", self.Phmag[i] as i32) as u8;
                self.Phrelbw[i] = xml.getpar127("relbw", self.Phrelbw[i] as i32) as u8;
                xml.exitbranch();
            }
            xml.exitbranch();
        }

        if xml.enterbranch("AMPLITUDE_PARAMETERS") {
            self.Pstereo = xml.getparbool("stereo", self.Pstereo);
            let upgrade_3_0_3 = *xml.fileversion() < Version::new(3, 0, 3) || !xml.hasparreal("volume");
            if upgrade_3_0_3 {
                let vol = xml.getpar127("volume", 0);
                self.Volume = (vol as f32 * (1.0 / 96.0) - 1.0) * 60.0;
            } else {
                self.Volume = xml.getparreal("volume", self.Volume);
            }
            self.PPanning = xml.getpar127("panning", self.PPanning as i32) as u8;
            let upgrade_3_0_3 =
                *xml.fileversion() < Version::new(3, 0, 3) || xml.getparreal("velocity_sensing", -1.0) < 0.0;

            if upgrade_3_0_3 {
                let tmp_val = xml.getpar127("velocity_sensing", 0);
                self.AmpVelocityScaleFunction = tmp_val as f32 * (100.0 * (1.0 / 127.0));
            } else {
                self.AmpVelocityScaleFunction =
                    xml.getparreal("velocity_sensing", self.AmpVelocityScaleFunction);
            }

            if xml.enterbranch("AMPLITUDE_ENVELOPE") {
                self.AmpEnvelope.getfrom_xml(xml);
                xml.exitbranch();
            }
            xml.exitbranch();
        }

        if xml.enterbranch("FREQUENCY_PARAMETERS") {
            self.Pfixedfreq = xml.getparbool("fixed_freq", self.Pfixedfreq);
            self.PfixedfreqET = xml.getpar127("fixed_freq_et", self.PfixedfreqET as i32) as u8;
            self.PBendAdjust = xml.getpar127("bend_adjust", self.PBendAdjust as i32) as u8;
            self.POffsetHz = xml.getpar127("offset_hz", self.POffsetHz as i32) as u8;

            self.PDetune = xml.getpar("detune", self.PDetune as i32, 0, 16383) as u16;
            self.PCoarseDetune = xml.getpar("coarse_detune", self.PCoarseDetune as i32, 0, 16383) as u16;
            self.POvertoneSpread.r#type =
                xml.getpar127("overtone_spread_type", self.POvertoneSpread.r#type as i32) as u8;
            self.POvertoneSpread.par1 =
                xml.getpar("overtone_spread_par1", self.POvertoneSpread.par1 as i32, 0, 255) as u8;
            self.POvertoneSpread.par2 =
                xml.getpar("overtone_spread_par2", self.POvertoneSpread.par2 as i32, 0, 255) as u8;
            self.POvertoneSpread.par3 =
                xml.getpar("overtone_spread_par3", self.POvertoneSpread.par3 as i32, 0, 255) as u8;
            self.update_frequency_multipliers();
            self.PDetuneType = xml.getpar127("detune_type", self.PDetuneType as i32) as u8;

            self.Pbandwidth = xml.getpar127("bandwidth", self.Pbandwidth as i32) as u8;
            self.Pbwscale = xml.getpar127("bandwidth_scale", self.Pbwscale as i32) as u8;

            self.PFreqEnvelopeEnabled = xml.getparbool("freq_envelope_enabled", self.PFreqEnvelopeEnabled);
            if xml.enterbranch("FREQUENCY_ENVELOPE") {
                self.FreqEnvelope.getfrom_xml(xml);
                xml.exitbranch();
            }

            self.PBandWidthEnvelopeEnabled =
                xml.getparbool("band_width_envelope_enabled", self.PBandWidthEnvelopeEnabled);
            if xml.enterbranch("BANDWIDTH_ENVELOPE") {
                self.BandWidthEnvelope.getfrom_xml(xml);
                xml.exitbranch();
            }

            xml.exitbranch();
        }

        if xml.enterbranch("FILTER_PARAMETERS") {
            self.PGlobalFilterEnabled = xml.getparbool("enabled", self.PGlobalFilterEnabled);
            if xml.enterbranch("FILTER") {
                self.GlobalFilter.getfrom_xml(xml);
                xml.exitbranch();
            }

            self.PGlobalFilterVelocityScaleFunction =
                xml.getpar127("filter_velocity_sensing", self.PGlobalFilterVelocityScaleFunction as i32) as u8;
            self.PGlobalFilterVelocityScale =
                xml.getpar127("filter_velocity_sensing_amplitude", self.PGlobalFilterVelocityScale as i32) as u8;

            if xml.enterbranch("FILTER_ENVELOPE") {
                self.GlobalFilterEnvelope.getfrom_xml(xml);
                xml.exitbranch();
            }

            xml.exitbranch();
        }
    }
}
