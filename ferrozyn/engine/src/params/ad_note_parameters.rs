//! `ADnoteParameters` (`Params/ADnoteParameters.*`): the global and per-voice
//! parameters of the additive synth.

use crate::globals::{FADEIN_ADJUSTMENT_SCALE, NUM_VOICES, SynthT};
use crate::params::envelope_params::EnvelopeParams;
use crate::params::filter_params::FilterParams;
use crate::params::lfo_params::LFOParams;
use crate::params::presets::*;
use crate::synth::oscil_gen::OscilGen;
use crate::synth::resonance::Resonance;
use crate::xml::{Version, XmlWrapper};

/// `enum class FMTYPE`. Kept as the raw byte: Zyn casts whatever the file
/// holds (0..127) into the enum, and a value past `PW_MOD` matches no case.
#[allow(non_snake_case)]
pub mod FMTYPE {
    pub const NONE: u8 = 0;
    pub const MIX: u8 = 1;
    pub const RING_MOD: u8 = 2;
    pub const PHASE_MOD: u8 = 3;
    pub const FREQ_MOD: u8 = 4;
    pub const PW_MOD: u8 = 5;
}

/// The `rMap(min, 1), rMap(max, 50)` of the `Unison_size` port.
const UNISON_SIZE_MIN: u8 = 1;
const UNISON_SIZE_MAX: u8 = 50;

pub struct ADnoteGlobalParam {
    /// Stereo=1, Mono=0
    pub PStereo: bool,

    // frequency
    pub PDetune: u16,
    pub PCoarseDetune: u16,
    pub PDetuneType: u8,
    pub PBandwidth: u8,
    pub FreqEnvelope: Box<EnvelopeParams>,
    pub FreqLfo: Box<LFOParams>,

    // amplitude
    /// 0 random, 1 left, 64 center, 127 right
    pub PPanning: u8,
    pub Volume: f32,
    pub PAmpVelocityScaleFunction: u8,
    pub AmpEnvelope: Box<EnvelopeParams>,
    pub AmpLfo: Box<LFOParams>,
    pub Fadein_adjustment: u8,
    pub PPunchStrength: u8,
    pub PPunchTime: u8,
    pub PPunchStretch: u8,
    pub PPunchVelocitySensing: u8,

    // filter
    pub GlobalFilter: Box<FilterParams>,
    pub PFilterVelocityScale: u8,
    pub PFilterVelocityScaleFunction: u8,
    pub FilterEnvelope: Box<EnvelopeParams>,
    pub FilterLfo: Box<LFOParams>,

    pub Reson: Box<Resonance>,
    pub Hrandgrouping: bool,

    pub last_update_timestamp: i64,
}

impl ADnoteGlobalParam {
    pub fn new() -> Self {
        let mut FreqEnvelope = Box::new(EnvelopeParams::new(0, false));
        FreqEnvelope.init(ad_global_freq);
        let mut AmpEnvelope = Box::new(EnvelopeParams::new(64, true));
        AmpEnvelope.init(ad_global_amp);
        let mut FilterEnvelope = Box::new(EnvelopeParams::new(0, true));
        FilterEnvelope.init(ad_global_filter);
        let mut p = ADnoteGlobalParam {
            PStereo: true,
            PDetune: 0,
            PCoarseDetune: 0,
            PDetuneType: 0,
            PBandwidth: 0,
            FreqEnvelope,
            FreqLfo: Box::new(LFOParams::new_loc(ad_global_freq)),
            PPanning: 0,
            Volume: 0.0,
            PAmpVelocityScaleFunction: 0,
            AmpEnvelope,
            AmpLfo: Box::new(LFOParams::new_loc(ad_global_amp)),
            Fadein_adjustment: 0,
            PPunchStrength: 0,
            PPunchTime: 0,
            PPunchStretch: 0,
            PPunchVelocitySensing: 0,
            GlobalFilter: Box::new(FilterParams::new(ad_global_filter)),
            PFilterVelocityScale: 0,
            PFilterVelocityScaleFunction: 0,
            FilterEnvelope,
            FilterLfo: Box::new(LFOParams::new_loc(ad_global_filter)),
            Reson: Box::new(Resonance::new()),
            Hrandgrouping: false,
            last_update_timestamp: 0,
        };
        // Zyn's constructor leaves the plain fields to ADnoteParameters'
        // defaults(); they are set here so the struct is never half-built.
        p.defaults();
        p
    }

    pub fn defaults(&mut self) {
        // frequency
        self.PStereo = true;
        self.PDetune = 8192;
        self.PCoarseDetune = 0;
        self.PDetuneType = 1;
        self.FreqEnvelope.defaults();
        self.FreqLfo.defaults();
        self.PBandwidth = 64;

        // amplitude
        self.Volume = 8.29;
        self.PPanning = 64;
        self.PAmpVelocityScaleFunction = 64;
        self.AmpEnvelope.defaults();
        self.AmpLfo.defaults();
        self.Fadein_adjustment = FADEIN_ADJUSTMENT_SCALE as u8;
        self.PPunchStrength = 0;
        self.PPunchTime = 60;
        self.PPunchStretch = 64;
        self.PPunchVelocitySensing = 72;
        self.Hrandgrouping = false;

        // filter
        self.PFilterVelocityScale = 0;
        self.PFilterVelocityScaleFunction = 64;
        self.GlobalFilter.defaults();
        self.FilterEnvelope.defaults();
        self.FilterLfo.defaults();
        self.Reson.defaults();
    }

    pub fn add2_xml(&mut self, xml: &mut XmlWrapper) {
        xml.addparbool("stereo", self.PStereo);

        xml.beginbranch("AMPLITUDE_PARAMETERS");
        xml.addparreal("volume", self.Volume);
        xml.addpar("panning", self.PPanning as i32);
        xml.addpar("velocity_sensing", self.PAmpVelocityScaleFunction as i32);
        xml.addpar("fadein_adjustment", self.Fadein_adjustment as i32);
        xml.addpar("punch_strength", self.PPunchStrength as i32);
        xml.addpar("punch_time", self.PPunchTime as i32);
        xml.addpar("punch_stretch", self.PPunchStretch as i32);
        xml.addpar("punch_velocity_sensing", self.PPunchVelocitySensing as i32);
        xml.addpar("harmonic_randomness_grouping", self.Hrandgrouping as i32);

        xml.beginbranch("AMPLITUDE_ENVELOPE");
        self.AmpEnvelope.add2_xml(xml);
        xml.endbranch();

        xml.beginbranch("AMPLITUDE_LFO");
        self.AmpLfo.add2_xml(xml);
        xml.endbranch();
        xml.endbranch();

        xml.beginbranch("FREQUENCY_PARAMETERS");
        xml.addpar("detune", self.PDetune as i32);
        xml.addpar("coarse_detune", self.PCoarseDetune as i32);
        xml.addpar("detune_type", self.PDetuneType as i32);
        xml.addpar("bandwidth", self.PBandwidth as i32);

        xml.beginbranch("FREQUENCY_ENVELOPE");
        self.FreqEnvelope.add2_xml(xml);
        xml.endbranch();

        xml.beginbranch("FREQUENCY_LFO");
        self.FreqLfo.add2_xml(xml);
        xml.endbranch();
        xml.endbranch();

        xml.beginbranch("FILTER_PARAMETERS");
        xml.addpar("velocity_sensing_amplitude", self.PFilterVelocityScale as i32);
        xml.addpar("velocity_sensing", self.PFilterVelocityScaleFunction as i32);

        xml.beginbranch("FILTER");
        self.GlobalFilter.add2_xml(xml);
        xml.endbranch();

        xml.beginbranch("FILTER_ENVELOPE");
        self.FilterEnvelope.add2_xml(xml);
        xml.endbranch();

        xml.beginbranch("FILTER_LFO");
        self.FilterLfo.add2_xml(xml);
        xml.endbranch();
        xml.endbranch();

        xml.beginbranch("RESONANCE");
        self.Reson.add2_xml(xml);
        xml.endbranch();
    }

    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper) {
        self.PStereo = xml.getparbool("stereo", self.PStereo);

        if xml.enterbranch("AMPLITUDE_PARAMETERS") {
            let upgrade_3_0_5 = *xml.fileversion() < Version::new(3, 0, 5);
            let upgrade_3_0_3 =
                *xml.fileversion() < Version::new(3, 0, 3) || !xml.hasparreal("volume");

            if upgrade_3_0_3 {
                let vol = xml.getpar127("volume", 0);
                self.Volume = 12.0412 + 60.0 * (vol as f32 * (1.0 / 96.0) - 1.0);
            } else if upgrade_3_0_5 {
                self.Volume = 12.0412 + xml.getparreal("volume", self.Volume);
            } else {
                self.Volume = xml.getparreal("volume", self.Volume);
            }
            self.PPanning = xml.getpar127("panning", self.PPanning as i32) as u8;
            self.PAmpVelocityScaleFunction =
                xml.getpar127("velocity_sensing", self.PAmpVelocityScaleFunction as i32) as u8;
            self.Fadein_adjustment =
                xml.getpar127("fadein_adjustment", self.Fadein_adjustment as i32) as u8;
            self.PPunchStrength = xml.getpar127("punch_strength", self.PPunchStrength as i32) as u8;
            self.PPunchTime = xml.getpar127("punch_time", self.PPunchTime as i32) as u8;
            self.PPunchStretch = xml.getpar127("punch_stretch", self.PPunchStretch as i32) as u8;
            self.PPunchVelocitySensing =
                xml.getpar127("punch_velocity_sensing", self.PPunchVelocitySensing as i32) as u8;
            self.Hrandgrouping =
                xml.getpar("harmonic_randomness_grouping", self.Hrandgrouping as i32, 0, 1) != 0;

            if xml.enterbranch("AMPLITUDE_ENVELOPE") {
                self.AmpEnvelope.getfrom_xml(xml);
                xml.exitbranch();
            }

            if xml.enterbranch("AMPLITUDE_LFO") {
                self.AmpLfo.getfrom_xml(xml);
                xml.exitbranch();
            }

            xml.exitbranch();
        }

        if xml.enterbranch("FREQUENCY_PARAMETERS") {
            self.PDetune = xml.getpar("detune", self.PDetune as i32, 0, 16383) as u16;
            self.PCoarseDetune =
                xml.getpar("coarse_detune", self.PCoarseDetune as i32, 0, 16383) as u16;
            self.PDetuneType = xml.getpar127("detune_type", self.PDetuneType as i32) as u8;
            self.PBandwidth = xml.getpar127("bandwidth", self.PBandwidth as i32) as u8;

            // Zyn quirk: these two enterbranch results are not checked; a
            // missing branch reads the parent and then leaves it.
            xml.enterbranch("FREQUENCY_ENVELOPE");
            self.FreqEnvelope.getfrom_xml(xml);
            xml.exitbranch();

            xml.enterbranch("FREQUENCY_LFO");
            self.FreqLfo.getfrom_xml(xml);
            xml.exitbranch();

            xml.exitbranch();
        }

        if xml.enterbranch("FILTER_PARAMETERS") {
            self.PFilterVelocityScale =
                xml.getpar127("velocity_sensing_amplitude", self.PFilterVelocityScale as i32) as u8;
            self.PFilterVelocityScaleFunction =
                xml.getpar127("velocity_sensing", self.PFilterVelocityScaleFunction as i32) as u8;

            // Zyn quirk: unchecked, as above.
            xml.enterbranch("FILTER");
            self.GlobalFilter.getfrom_xml(xml);
            xml.exitbranch();

            xml.enterbranch("FILTER_ENVELOPE");
            self.FilterEnvelope.getfrom_xml(xml);
            xml.exitbranch();

            xml.enterbranch("FILTER_LFO");
            self.FilterLfo.getfrom_xml(xml);
            xml.exitbranch();
            xml.exitbranch();
        }

        if xml.enterbranch("RESONANCE") {
            self.Reson.getfrom_xml(xml);
            xml.exitbranch();
        }
    }
}

impl Default for ADnoteGlobalParam {
    fn default() -> Self {
        Self::new()
    }
}

pub struct ADnoteVoiceParam {
    pub Enabled: u8,
    pub Unison_size: u8,
    pub Unison_frequency_spread: u8,
    pub Unison_phase_randomness: u8,
    pub Unison_stereo_spread: u8,
    pub Unison_vibratto: u8,
    pub Unison_vibratto_speed: u8,
    /// 0=none, 1=random, 2=50%, 3=33%, 4=25%
    pub Unison_invert_phase: u8,
    /// 0=Sound, 1=Noise (2=Pink, 3=DC)
    pub Type: u8,
    pub PDelay: u8,
    pub Presonance: bool,
    pub Pextoscil: i16,
    pub PextFMoscil: i16,
    pub Poscilphase: u8,
    pub PFMoscilphase: u8,
    pub Pfilterbypass: bool,
    pub PfilterFcCtlBypass: bool,

    pub OscilGn: Box<OscilGen>,

    // frequency
    pub Pfixedfreq: bool,
    pub PfixedfreqET: u8,
    pub PDetune: u16,
    pub PCoarseDetune: u16,
    pub PDetuneType: u8,
    pub PBendAdjust: u8,
    pub POffsetHz: u8,
    pub PFreqEnvelopeEnabled: bool,
    pub FreqEnvelope: Box<EnvelopeParams>,
    pub PFreqLfoEnabled: bool,
    pub FreqLfo: Box<LFOParams>,

    // amplitude
    pub PPanning: u8,
    pub volume: f32,
    pub PVolumeminus: bool,
    pub PAAEnabled: bool,
    pub PAmpVelocityScaleFunction: u8,
    pub PAmpEnvelopeEnabled: bool,
    pub AmpEnvelope: Box<EnvelopeParams>,
    pub PAmpLfoEnabled: bool,
    pub AmpLfo: Box<LFOParams>,

    // filter
    pub PFilterEnabled: bool,
    pub VoiceFilter: Box<FilterParams>,
    pub PFilterEnvelopeEnabled: bool,
    pub FilterEnvelope: Box<EnvelopeParams>,
    pub PFilterLfoEnabled: bool,
    pub FilterLfo: Box<LFOParams>,
    pub PFilterVelocityScale: u8,
    pub PFilterVelocityScaleFunction: u8,

    // modulator
    /// One of [`FMTYPE`].
    pub PFMEnabled: u8,
    pub PFMVoice: i16,
    pub FmGn: Box<OscilGen>,
    pub FMvolume: f32,
    pub PFMVolumeDamp: u8,
    pub PFMVelocityScaleFunction: u8,
    pub PFMDetune: u16,
    pub PFMCoarseDetune: u16,
    pub PFMDetuneType: u8,
    pub PFMFixedFreq: bool,
    pub PFMFreqEnvelopeEnabled: bool,
    pub FMFreqEnvelope: Box<EnvelopeParams>,
    pub PFMAmpEnvelopeEnabled: bool,
    pub FMAmpEnvelope: Box<EnvelopeParams>,
    pub PsyncEnabled: bool,

    // GlobalPDetuneType: read from ADnoteGlobalParam where it is needed.
    pub last_update_timestamp: i64,
}

impl ADnoteVoiceParam {
    /// The constructor plus `enable()`.
    pub fn new(synth: &SynthT) -> Self {
        let env = |stretch: u8, forced: bool, loc| {
            let mut e = Box::new(EnvelopeParams::new(stretch, forced));
            e.init(loc);
            e
        };
        let mut p = ADnoteVoiceParam {
            Enabled: 0,
            Unison_size: 1,
            Unison_frequency_spread: 0,
            Unison_phase_randomness: 0,
            Unison_stereo_spread: 0,
            Unison_vibratto: 0,
            Unison_vibratto_speed: 0,
            Unison_invert_phase: 0,
            Type: 0,
            PDelay: 0,
            Presonance: false,
            Pextoscil: -1,
            PextFMoscil: -1,
            Poscilphase: 0,
            PFMoscilphase: 0,
            Pfilterbypass: false,
            PfilterFcCtlBypass: false,
            OscilGn: Box::new(OscilGen::new(synth)),
            Pfixedfreq: false,
            PfixedfreqET: 0,
            PDetune: 0,
            PCoarseDetune: 0,
            PDetuneType: 0,
            PBendAdjust: 0,
            POffsetHz: 0,
            PFreqEnvelopeEnabled: false,
            FreqEnvelope: env(0, false, ad_voice_freq),
            PFreqLfoEnabled: false,
            FreqLfo: Box::new(LFOParams::new_loc(ad_voice_freq)),
            PPanning: 0,
            volume: 0.0,
            PVolumeminus: false,
            PAAEnabled: false,
            PAmpVelocityScaleFunction: 0,
            PAmpEnvelopeEnabled: false,
            AmpEnvelope: env(64, true, ad_voice_amp),
            PAmpLfoEnabled: false,
            AmpLfo: Box::new(LFOParams::new_loc(ad_voice_amp)),
            PFilterEnabled: false,
            VoiceFilter: Box::new(FilterParams::new(ad_voice_filter)),
            PFilterEnvelopeEnabled: false,
            FilterEnvelope: env(0, false, ad_voice_filter),
            PFilterLfoEnabled: false,
            FilterLfo: Box::new(LFOParams::new_loc(ad_voice_filter)),
            PFilterVelocityScale: 0,
            PFilterVelocityScaleFunction: 0,
            PFMEnabled: FMTYPE::NONE,
            PFMVoice: -1,
            FmGn: Box::new(OscilGen::new(synth)),
            FMvolume: 0.0,
            PFMVolumeDamp: 0,
            PFMVelocityScaleFunction: 0,
            PFMDetune: 0,
            PFMCoarseDetune: 0,
            PFMDetuneType: 0,
            PFMFixedFreq: false,
            PFMFreqEnvelopeEnabled: false,
            FMFreqEnvelope: env(0, false, ad_voice_fm_freq),
            PFMAmpEnvelopeEnabled: false,
            FMAmpEnvelope: env(64, true, ad_voice_fm_amp),
            PsyncEnabled: false,
            last_update_timestamp: 0,
        };
        p.defaults();
        p
    }

    pub fn defaults(&mut self) {
        self.Enabled = 0;
        self.Unison_size = 1;
        self.Unison_frequency_spread = 60;
        self.Unison_stereo_spread = 64;
        self.Unison_vibratto = 64;
        self.Unison_vibratto_speed = 64;
        self.Unison_invert_phase = 0;
        self.Unison_phase_randomness = 127;

        self.Type = 0;
        self.Pfixedfreq = false;
        self.PfixedfreqET = 0;
        self.PBendAdjust = 88; // 64 + 24
        self.POffsetHz = 64;
        self.Presonance = true;
        self.Pfilterbypass = false;
        self.PfilterFcCtlBypass = false;
        self.Pextoscil = -1;
        self.PextFMoscil = -1;
        self.Poscilphase = 64;
        self.PFMoscilphase = 64;
        self.PDelay = 0;
        self.volume = -60.0 * (1.0 - 100.0 / 127.0);
        self.PVolumeminus = false;
        self.PAAEnabled = false;
        self.PPanning = 64;
        self.PDetune = 8192;
        self.PCoarseDetune = 0;
        self.PDetuneType = 0;
        self.PFreqLfoEnabled = false;
        self.PFreqEnvelopeEnabled = false;
        self.PAmpEnvelopeEnabled = false;
        self.PAmpLfoEnabled = false;
        self.PAmpVelocityScaleFunction = 127;
        self.PFilterEnabled = false;
        self.PFilterEnvelopeEnabled = false;
        self.PFilterLfoEnabled = false;
        self.PFilterVelocityScale = 0;
        self.PFilterVelocityScaleFunction = 64;
        self.PFMEnabled = FMTYPE::NONE;
        self.PFMFixedFreq = false;

        // the internal oscillator (-1)
        self.PFMVoice = -1;

        self.FMvolume = 70.0;
        self.PFMVolumeDamp = 64;
        self.PFMDetune = 8192;
        self.PFMCoarseDetune = 0;
        self.PFMDetuneType = 0;
        self.PFMFreqEnvelopeEnabled = false;
        self.PFMAmpEnvelopeEnabled = false;
        self.PFMVelocityScaleFunction = 64;
        self.PsyncEnabled = false;

        self.OscilGn.defaults();
        self.FmGn.defaults();

        self.AmpEnvelope.defaults();
        self.AmpLfo.defaults();

        self.FreqEnvelope.defaults();
        self.FreqLfo.defaults();

        self.VoiceFilter.defaults();
        self.FilterEnvelope.defaults();
        self.FilterLfo.defaults();

        self.FMFreqEnvelope.defaults();
        self.FMAmpEnvelope.defaults();
    }

    pub fn get_unison_frequency_spread_cents(&self) -> f32 {
        crate::fastmath::powi(self.Unison_frequency_spread as f32 * ((1.0 / 127.0) * 2.0), 2) * 50.0 // cents
    }

    pub fn add2_xml(&mut self, xml: &mut XmlWrapper, fmoscilused: bool) {
        xml.addpar("type", self.Type as i32);

        xml.addpar("unison_size", self.Unison_size as i32);
        xml.addpar("unison_frequency_spread", self.Unison_frequency_spread as i32);
        xml.addpar("unison_stereo_spread", self.Unison_stereo_spread as i32);
        xml.addpar("unison_vibratto", self.Unison_vibratto as i32);
        xml.addpar("unison_vibratto_speed", self.Unison_vibratto_speed as i32);
        xml.addpar("unison_invert_phase", self.Unison_invert_phase as i32);
        xml.addpar("unison_phase_randomness", self.Unison_phase_randomness as i32);

        xml.addpar("delay", self.PDelay as i32);
        xml.addparbool("resonance", self.Presonance);

        xml.addpar("ext_oscil", self.Pextoscil as i32);
        xml.addpar("ext_fm_oscil", self.PextFMoscil as i32);

        xml.addpar("oscil_phase", self.Poscilphase as i32);
        xml.addpar("oscil_fm_phase", self.PFMoscilphase as i32);

        xml.addparbool("filter_enabled", self.PFilterEnabled);
        xml.addparbool("filter_bypass", self.Pfilterbypass);
        xml.addparbool("filter_fcctl_bypass", self.PfilterFcCtlBypass);

        xml.addpar("fm_enabled", self.PFMEnabled as i32);
        xml.addparbool("sync_enabled", self.PsyncEnabled);

        xml.beginbranch("OSCIL");
        self.OscilGn.add2_xml(xml);
        xml.endbranch();

        xml.beginbranch("AMPLITUDE_PARAMETERS");
        xml.addpar("panning", self.PPanning as i32);
        xml.addparreal("volume", self.volume);
        xml.addparbool("volume_minus", self.PVolumeminus);
        xml.addpar("velocity_sensing", self.PAmpVelocityScaleFunction as i32);

        xml.addparbool("amp_envelope_enabled", self.PAmpEnvelopeEnabled);
        if self.PAmpEnvelopeEnabled || !xml.minimal {
            xml.beginbranch("AMPLITUDE_ENVELOPE");
            self.AmpEnvelope.add2_xml(xml);
            xml.endbranch();
        }
        xml.addparbool("amp_lfo_enabled", self.PAmpLfoEnabled);
        if self.PAmpLfoEnabled || !xml.minimal {
            xml.beginbranch("AMPLITUDE_LFO");
            self.AmpLfo.add2_xml(xml);
            xml.endbranch();
        }
        xml.endbranch();

        xml.beginbranch("FREQUENCY_PARAMETERS");
        xml.addparbool("fixed_freq", self.Pfixedfreq);
        xml.addpar("fixed_freq_et", self.PfixedfreqET as i32);
        xml.addpar("bend_adjust", self.PBendAdjust as i32);
        xml.addpar("offset_hz", self.POffsetHz as i32);
        xml.addpar("detune", self.PDetune as i32);
        xml.addpar("coarse_detune", self.PCoarseDetune as i32);
        xml.addpar("detune_type", self.PDetuneType as i32);

        xml.addparbool("freq_envelope_enabled", self.PFreqEnvelopeEnabled);
        if self.PFreqEnvelopeEnabled || !xml.minimal {
            xml.beginbranch("FREQUENCY_ENVELOPE");
            self.FreqEnvelope.add2_xml(xml);
            xml.endbranch();
        }
        xml.addparbool("freq_lfo_enabled", self.PFreqLfoEnabled);
        if self.PFreqLfoEnabled || !xml.minimal {
            xml.beginbranch("FREQUENCY_LFO");
            self.FreqLfo.add2_xml(xml);
            xml.endbranch();
        }
        xml.endbranch();

        if self.PFilterEnabled || !xml.minimal {
            xml.beginbranch("FILTER_PARAMETERS");
            xml.addpar("velocity_sensing_amplitude", self.PFilterVelocityScale as i32);
            xml.addpar("velocity_sensing", self.PFilterVelocityScaleFunction as i32);
            xml.beginbranch("FILTER");
            self.VoiceFilter.add2_xml(xml);
            xml.endbranch();

            xml.addparbool("filter_envelope_enabled", self.PFilterEnvelopeEnabled);
            if self.PFilterEnvelopeEnabled || !xml.minimal {
                xml.beginbranch("FILTER_ENVELOPE");
                self.FilterEnvelope.add2_xml(xml);
                xml.endbranch();
            }

            xml.addparbool("filter_lfo_enabled", self.PFilterLfoEnabled);
            if self.PFilterLfoEnabled || !xml.minimal {
                xml.beginbranch("FILTER_LFO");
                self.FilterLfo.add2_xml(xml);
                xml.endbranch();
            }
            xml.endbranch();
        }

        if self.PFMEnabled != FMTYPE::NONE || fmoscilused || !xml.minimal || self.PsyncEnabled {
            xml.beginbranch("FM_PARAMETERS");
            xml.addpar("input_voice", self.PFMVoice as i32);

            xml.addparreal("volume", self.FMvolume);
            xml.addpar("volume_damp", self.PFMVolumeDamp as i32);
            xml.addpar("velocity_sensing", self.PFMVelocityScaleFunction as i32);

            xml.addparbool("amp_envelope_enabled", self.PFMAmpEnvelopeEnabled);
            if self.PFMAmpEnvelopeEnabled || !xml.minimal {
                xml.beginbranch("AMPLITUDE_ENVELOPE");
                self.FMAmpEnvelope.add2_xml(xml);
                xml.endbranch();
            }
            xml.beginbranch("MODULATOR");
            xml.addpar("detune", self.PFMDetune as i32);
            xml.addpar("coarse_detune", self.PFMCoarseDetune as i32);
            xml.addpar("detune_type", self.PFMDetuneType as i32);

            xml.addparbool("freq_envelope_enabled", self.PFMFreqEnvelopeEnabled);
            xml.addparbool("fixed_freq", self.PFMFixedFreq);
            if self.PFMFreqEnvelopeEnabled || !xml.minimal {
                xml.beginbranch("FREQUENCY_ENVELOPE");
                self.FMFreqEnvelope.add2_xml(xml);
                xml.endbranch();
            }

            xml.beginbranch("OSCIL");
            self.FmGn.add2_xml(xml);
            xml.endbranch();

            xml.endbranch();
            xml.endbranch();
        }
    }

    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper, nvoice: usize) {
        self.Enabled = xml.getparbool("enabled", false) as u8;
        let unison_in_file = xml.getpar127("unison_size", self.Unison_size as i32) as u8;
        self.Unison_size = unison_in_file.clamp(UNISON_SIZE_MIN, UNISON_SIZE_MAX);
        self.Unison_frequency_spread =
            xml.getpar127("unison_frequency_spread", self.Unison_frequency_spread as i32) as u8;
        self.Unison_stereo_spread =
            xml.getpar127("unison_stereo_spread", self.Unison_stereo_spread as i32) as u8;
        self.Unison_vibratto = xml.getpar127("unison_vibratto", self.Unison_vibratto as i32) as u8;
        self.Unison_vibratto_speed =
            xml.getpar127("unison_vibratto_speed", self.Unison_vibratto_speed as i32) as u8;
        self.Unison_invert_phase =
            xml.getpar127("unison_invert_phase", self.Unison_invert_phase as i32) as u8;
        self.Unison_phase_randomness =
            xml.getpar127("unison_phase_randomness", self.Unison_phase_randomness as i32) as u8;

        self.Type = xml.getpar127("type", self.Type as i32) as u8;
        self.PDelay = xml.getpar127("delay", self.PDelay as i32) as u8;
        self.Presonance = xml.getparbool("resonance", self.Presonance);

        let last = nvoice as i32 - 1;
        self.Pextoscil = xml.getpar("ext_oscil", -1, -1, last) as i16;
        self.PextFMoscil = xml.getpar("ext_fm_oscil", -1, -1, last) as i16;

        self.Poscilphase = xml.getpar127("oscil_phase", self.Poscilphase as i32) as u8;
        self.PFMoscilphase = xml.getpar127("oscil_fm_phase", self.PFMoscilphase as i32) as u8;
        self.PFilterEnabled = xml.getparbool("filter_enabled", self.PFilterEnabled);
        self.Pfilterbypass = xml.getparbool("filter_bypass", self.Pfilterbypass);
        self.PfilterFcCtlBypass = xml.getparbool("filter_fcctl_bypass", self.PfilterFcCtlBypass);
        self.PFMEnabled = xml.getpar127("fm_enabled", self.PFMEnabled as i32) as u8;
        self.PsyncEnabled = xml.getparbool("sync_enabled", self.PsyncEnabled);

        if xml.enterbranch("OSCIL") {
            self.OscilGn.getfrom_xml(xml);
            xml.exitbranch();
        }

        if xml.enterbranch("AMPLITUDE_PARAMETERS") {
            self.PPanning = xml.getpar127("panning", self.PPanning as i32) as u8;
            let upgrade_3_0_3 =
                *xml.fileversion() < Version::new(3, 0, 3) || !xml.hasparreal("volume");
            if upgrade_3_0_3 {
                let vol = xml.getpar127("volume", 0);
                self.volume = 60.0 * (vol as f32 * (1.0 / 127.0) - 1.0);
            } else {
                self.volume = xml.getparreal("volume", self.volume);
            }
            self.PVolumeminus = xml.getparbool("volume_minus", self.PVolumeminus);
            self.PAmpVelocityScaleFunction =
                xml.getpar127("velocity_sensing", self.PAmpVelocityScaleFunction as i32) as u8;

            self.PAmpEnvelopeEnabled =
                xml.getparbool("amp_envelope_enabled", self.PAmpEnvelopeEnabled);
            if xml.enterbranch("AMPLITUDE_ENVELOPE") {
                self.AmpEnvelope.getfrom_xml(xml);
                xml.exitbranch();
            }

            self.PAmpLfoEnabled = xml.getparbool("amp_lfo_enabled", self.PAmpLfoEnabled);
            if xml.enterbranch("AMPLITUDE_LFO") {
                self.AmpLfo.getfrom_xml(xml);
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
            self.PCoarseDetune =
                xml.getpar("coarse_detune", self.PCoarseDetune as i32, 0, 16383) as u16;
            self.PDetuneType = xml.getpar127("detune_type", self.PDetuneType as i32) as u8;
            self.PFreqEnvelopeEnabled =
                xml.getparbool("freq_envelope_enabled", self.PFreqEnvelopeEnabled);

            if xml.enterbranch("FREQUENCY_ENVELOPE") {
                self.FreqEnvelope.getfrom_xml(xml);
                xml.exitbranch();
            }

            self.PFreqLfoEnabled = xml.getparbool("freq_lfo_enabled", self.PFreqLfoEnabled);

            if xml.enterbranch("FREQUENCY_LFO") {
                self.FreqLfo.getfrom_xml(xml);
                xml.exitbranch();
            }
            xml.exitbranch();
        }

        if xml.enterbranch("FILTER_PARAMETERS") {
            self.PFilterVelocityScale =
                xml.getpar127("velocity_sensing_amplitude", self.PFilterVelocityScale as i32) as u8;
            self.PFilterVelocityScaleFunction =
                xml.getpar127("velocity_sensing", self.PFilterVelocityScaleFunction as i32) as u8;
            if xml.enterbranch("FILTER") {
                self.VoiceFilter.getfrom_xml(xml);
                xml.exitbranch();
            }

            self.PFilterEnvelopeEnabled =
                xml.getparbool("filter_envelope_enabled", self.PFilterEnvelopeEnabled);
            if xml.enterbranch("FILTER_ENVELOPE") {
                self.FilterEnvelope.getfrom_xml(xml);
                xml.exitbranch();
            }

            self.PFilterLfoEnabled = xml.getparbool("filter_lfo_enabled", self.PFilterLfoEnabled);
            if xml.enterbranch("FILTER_LFO") {
                self.FilterLfo.getfrom_xml(xml);
                xml.exitbranch();
            }
            xml.exitbranch();
        }

        if xml.enterbranch("FM_PARAMETERS") {
            let upgrade_3_0_3 = *xml.fileversion() < Version::new(3, 0, 3)
                || xml.getparreal("volume", -1.0) < 0.0;

            self.PFMVoice = xml.getpar("input_voice", self.PFMVoice as i32, -1, last) as i16;
            if upgrade_3_0_3 {
                let Pvolume = xml.getpar127("volume", 0);
                self.FMvolume = Pvolume as f32 * (100.0 * (1.0 / 127.0));
            } else {
                self.FMvolume = xml.getparreal("volume", self.FMvolume);
            }
            self.PFMVolumeDamp = xml.getpar127("volume_damp", self.PFMVolumeDamp as i32) as u8;
            self.PFMVelocityScaleFunction =
                xml.getpar127("velocity_sensing", self.PFMVelocityScaleFunction as i32) as u8;

            self.PFMAmpEnvelopeEnabled =
                xml.getparbool("amp_envelope_enabled", self.PFMAmpEnvelopeEnabled);
            if xml.enterbranch("AMPLITUDE_ENVELOPE") {
                self.FMAmpEnvelope.getfrom_xml(xml);
                xml.exitbranch();
            }

            if xml.enterbranch("MODULATOR") {
                self.PFMDetune = xml.getpar("detune", self.PFMDetune as i32, 0, 16383) as u16;
                self.PFMCoarseDetune =
                    xml.getpar("coarse_detune", self.PFMCoarseDetune as i32, 0, 16383) as u16;
                self.PFMDetuneType = xml.getpar127("detune_type", self.PFMDetuneType as i32) as u8;

                self.PFMFreqEnvelopeEnabled =
                    xml.getparbool("freq_envelope_enabled", self.PFMFreqEnvelopeEnabled);
                self.PFMFixedFreq = xml.getparbool("fixed_freq", self.PFMFixedFreq);
                if xml.enterbranch("FREQUENCY_ENVELOPE") {
                    self.FMFreqEnvelope.getfrom_xml(xml);
                    xml.exitbranch();
                }

                if xml.enterbranch("OSCIL") {
                    self.FmGn.getfrom_xml(xml);
                    xml.exitbranch();
                }

                xml.exitbranch();
            }
            xml.exitbranch();
        }
    }
}

pub struct ADnoteParameters {
    pub GlobalPar: ADnoteGlobalParam,
    pub VoicePar: Vec<ADnoteVoiceParam>,
    pub last_update_timestamp: i64,
}

impl ADnoteParameters {
    pub fn new(synth: &SynthT) -> Self {
        let mut p = ADnoteParameters {
            GlobalPar: ADnoteGlobalParam::new(),
            VoicePar: (0..NUM_VOICES).map(|_| ADnoteVoiceParam::new(synth)).collect(),
            last_update_timestamp: 0,
        };
        p.defaults();
        p
    }

    pub fn defaults(&mut self) {
        self.GlobalPar.defaults();
        for nvoice in 0..NUM_VOICES {
            self.defaults_voice(nvoice);
        }
        self.VoicePar[0].Enabled = 1;
    }

    /// `defaults(int n)`
    pub fn defaults_voice(&mut self, n: usize) {
        self.VoicePar[n].defaults();
    }

    /// Multiplier of the fine detunes of the voices.
    pub fn get_bandwidth_detune_multiplier(&self) -> f32 {
        let mut bw = (self.GlobalPar.PBandwidth as f32 - 64.0) * (1.0 / 64.0);
        bw = crate::fastmath::pow2(bw * bw.abs().powf(0.2) * 5.0);
        bw
    }

    pub fn get_unison_frequency_spread_cents(&self, nvoice: usize) -> f32 {
        self.VoicePar[nvoice].get_unison_frequency_spread_cents()
    }

    pub fn add2_xmlsection(&mut self, xml: &mut XmlWrapper, n: usize) {
        let nvoice = n;
        if nvoice >= NUM_VOICES {
            return;
        }

        // if the oscil or fmoscil are used by another voice
        let mut oscilused = false;
        let mut fmoscilused = false;
        for v in &self.VoicePar {
            if v.Pextoscil == nvoice as i16 {
                oscilused = true;
            }
            if v.PextFMoscil == nvoice as i16 {
                fmoscilused = true;
            }
        }

        xml.addparbool("enabled", self.VoicePar[nvoice].Enabled != 0);
        if self.VoicePar[nvoice].Enabled == 0 && !oscilused && !fmoscilused && xml.minimal {
            return;
        }

        self.VoicePar[nvoice].add2_xml(xml, fmoscilused);
    }

    pub fn add2_xml(&mut self, xml: &mut XmlWrapper) {
        self.GlobalPar.add2_xml(xml);
        for nvoice in 0..NUM_VOICES {
            xml.beginbranch_id("VOICE", nvoice as i32);
            self.add2_xmlsection(xml, nvoice);
            xml.endbranch();
        }
    }

    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper) {
        self.GlobalPar.getfrom_xml(xml);

        for nvoice in 0..NUM_VOICES {
            self.VoicePar[nvoice].Enabled = 0;
            if !xml.enterbranch_id("VOICE", nvoice as i32) {
                continue;
            }
            self.getfrom_xmlsection(xml, nvoice);
            xml.exitbranch();
        }
    }

    pub fn getfrom_xmlsection(&mut self, xml: &mut XmlWrapper, n: usize) {
        let nvoice = n;
        if nvoice >= NUM_VOICES {
            return;
        }
        self.VoicePar[nvoice].getfrom_xml(xml, nvoice);
    }
}
