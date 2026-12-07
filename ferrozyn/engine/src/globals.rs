//! Program capabilities and the synthesis settings shared by every module
//! (`globals.h` / `globals.cpp`).

pub const MAX_AD_HARMONICS: usize = 128;
pub const MAX_SUB_HARMONICS: usize = 64;
pub const PAD_MAX_SAMPLES: usize = 64;
pub const NUM_MIDI_PARTS: usize = 16;
pub const NUM_MIDI_CHANNELS: usize = 16;
pub const NUM_VOICES: usize = 8;
pub const POLYPHONY: usize = 60;
pub const NUM_SYS_EFX: usize = 4;
pub const NUM_INS_EFX: usize = 8;
pub const NUM_PART_EFX: usize = 3;
pub const NUM_KIT_ITEMS: usize = 16;
pub const NUM_SYMPATHETIC_STRINGS: usize = 228;
pub const VELOCITY_MAX_SCALE: f32 = 8.0;
pub const PART_MAX_NAME_LEN: usize = 30;
pub const MAX_EQ_BANDS: usize = 8;
pub const MAX_FILTER_STAGES: usize = 5;
pub const FF_MAX_VOWELS: usize = 6;
pub const FF_MAX_FORMANTS: usize = 12;
pub const FF_MAX_SEQUENCE: usize = 8;
pub const MAX_REV_DELAY_SECONDS: f32 = 4.0;
pub const LOG_2: f32 = 0.693_147_2;
pub const PI: f32 = 3.141_592_7;
pub const PIDIV2: f32 = 1.570_796_3;
pub const LOG_10: f32 = 2.302_585_1; // 2.302585093f, 0x40135d8e
pub const FADEIN_ADJUSTMENT_SCALE: i32 = 20;
pub const MAX_ENVELOPE_POINTS: usize = 40;
pub const AMPLITUDE_INTERPOLATION_THRESHOLD: f32 = 0.0001;

/// `ABOVE_AMPLITUDE_THRESHOLD(a, b)`
#[inline]
pub fn above_amplitude_threshold(a: f32, b: f32) -> bool {
    (2.0 * (b - a).abs() / (b + a + 0.000_000_000_1).abs()) > AMPLITUDE_INTERPOLATION_THRESHOLD
}

/// `INTERPOLATE_AMPLITUDE(a, b, x, size)`
#[inline]
pub fn interpolate_amplitude(a: f32, b: f32, x: usize, size: usize) -> f32 {
    a + (b - a) * x as f32 / size as f32
}

/// `dB2rap`
#[inline]
pub fn db2rap(db: f32) -> f32 {
    // -ffast-math folds LOG_10 / 20 into one constant (0x3debc8e3).
    (db * (LOG_10 * (1.0 / 20.0))).exp()
}

/// `rap2dB`
#[inline]
pub fn rap2db(rap: f32) -> f32 {
    20.0 * rap.ln() / LOG_10
}

/// `F2I` as Zyn compiles it on x86 (`ASM_F2I_YES`, which its CMake turns on
/// wherever `fistpl` exists, so in every official x86 build and in the
/// reference): `fistpl` of `f - 0.49999999f`. `0.49999999f` is `0.5f`, so this
/// is round-half-even of `f - 0.5`: floor, except at odd integers, where it
/// gives one less (F2I(1.0) == 0, F2I(3.0) == 2). NaN and out-of-range values
/// give the x87 "integer indefinite", `i32::MIN`.
#[inline]
pub fn f2i(f: f32) -> i32 {
    let r = (f - 0.5).round_ties_even();
    if r.is_nan() || r >= 2_147_483_648.0 || r < -2_147_483_648.0 {
        i32::MIN
    } else {
        r as i32
    }
}

pub mod midi_controllers {
    pub const C_BANKSELECTMSB: i32 = 0;
    pub const C_PITCHWHEEL: i32 = 1000;
    pub const C_NULL: i32 = 1001;
    pub const C_AFTERTOUCH: i32 = 1002;
    pub const C_PITCH: i32 = 1003;
    pub const C_EXPRESSION: i32 = 11;
    pub const C_PANNING: i32 = 10;
    pub const C_BANKSELECTLSB: i32 = 32;
    pub const C_FILTERCUTOFF: i32 = 74;
    pub const C_FILTERQ: i32 = 71;
    pub const C_BANDWIDTH: i32 = 75;
    pub const C_MODWHEEL: i32 = 1;
    pub const C_FMAMP: i32 = 76;
    pub const C_VOLUME: i32 = 7;
    pub const C_SUSTAIN: i32 = 64;
    pub const C_ALLNOTESOFF: i32 = 123;
    pub const C_ALLSOUNDSOFF: i32 = 120;
    pub const C_RESETALLCONTROLLERS: i32 = 121;
    pub const C_PORTAMENTO: i32 = 65;
    pub const C_RESONANCE_CENTER: i32 = 77;
    pub const C_RESONANCE_BANDWIDTH: i32 = 78;
    pub const C_DATAENTRYHI: i32 = 0x06;
    pub const C_DATAENTRYLO: i32 = 0x26;
    pub const C_NRPNHI: i32 = 99;
    pub const C_NRPNLO: i32 = 98;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegatoMsg {
    Norm,
    FadeIn,
    FadeOut,
    CatchUp,
    ToNorm,
}

/// `SYNTH_T`: sample rate, block size and oscillator size of one engine.
#[derive(Clone, Debug)]
pub struct SynthT {
    pub samplerate: u32,
    pub buffersize: usize,
    pub oscilsize: usize,
    pub samplerate_f: f32,
    pub halfsamplerate_f: f32,
    pub buffersize_f: f32,
    pub oscilsize_f: f32,
    pub denormalkillbuf: Vec<f32>,
}

impl Default for SynthT {
    fn default() -> Self {
        Self::new(44100, 256, 1024)
    }
}

impl SynthT {
    /// Builds the settings and aliases them without randomising the
    /// denormal buffer (`alias(false)`).
    pub fn new(samplerate: u32, buffersize: usize, oscilsize: usize) -> Self {
        let mut s = SynthT {
            samplerate,
            buffersize,
            oscilsize,
            samplerate_f: 0.0,
            halfsamplerate_f: 0.0,
            buffersize_f: 0.0,
            oscilsize_f: 0.0,
            denormalkillbuf: Vec::new(),
        };
        s.alias(false);
        s
    }

    pub fn alias(&mut self, randomize: bool) {
        self.samplerate_f = self.samplerate as f32;
        self.halfsamplerate_f = self.samplerate_f * (1.0 / 2.0);
        self.buffersize_f = self.buffersize as f32;
        self.oscilsize_f = self.oscilsize as f32;
        self.denormalkillbuf = (0..self.buffersize)
            .map(|_| {
                if randomize {
                    ((crate::util::rnd() - 0.5) as f64 * 1e-16) as f32
                } else {
                    0.0
                }
            })
            .collect();
    }

    #[inline]
    pub fn dt(&self) -> f32 {
        self.buffersize_f / self.samplerate_f
    }
}

/// `smooth_float`: moves a 32nd of the way towards its target on every read.
#[derive(Clone, Copy, Debug, Default)]
pub struct SmoothFloat {
    init: bool,
    curr_value: f32,
    next_value: f32,
}

impl SmoothFloat {
    pub fn new(value: f32) -> Self {
        SmoothFloat { init: true, curr_value: value, next_value: value }
    }

    /// `operator float()`
    #[inline]
    pub fn get(&mut self) -> f32 {
        let delta = (self.next_value - self.curr_value) * (1.0 / 32.0);
        self.curr_value += delta;
        self.curr_value
    }

    /// `operator=`
    #[inline]
    pub fn set(&mut self, value: f32) {
        if self.init {
            self.next_value = value;
        } else {
            self.next_value = value;
            self.curr_value = value;
            self.init = true;
        }
    }

    pub fn is_set(&self) -> bool {
        self.init
    }
}
