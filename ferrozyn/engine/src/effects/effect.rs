//! `Effect` (`Effects/Effect.h`, `Effects/Effect.cpp`): the base every effect
//! builds on.
//!
//! The C++ base class becomes two pieces: `EffectBase`, the shared fields each
//! effect embeds as `base`, and the `Effect` trait, the virtual interface.
//! The output buffers `efxoutl`/`efxoutr` are owned by the caller (`EffectMgr`
//! in Zyn too) and passed to `out`, as is the master clock. `filterpars`, a
//! pointer into the `EffectMgr` in Zyn, is owned by the one effect that uses
//! it (`DynamicFilter`) and reached through `Effect::filterpars`.

use crate::globals::PI;
use crate::params::FilterParams;
use crate::time::AbsTime;

/// `EffectParams`, minus the allocator, the buffers and the filter params.
#[derive(Clone, Copy, Debug)]
pub struct EffectParams {
    pub insertion: bool,
    pub Ppreset: u8,
    pub srate: u32,
    pub bufsize: i32,
    pub filterprotect: bool,
}

/// The data members of `class Effect`.
#[derive(Clone, Debug)]
pub struct EffectBase {
    pub Ppreset: u8,
    pub outvolume: f32,
    pub volume: f32,
    /// Relative factor for the global tempo (BPM); 0 when not synced.
    pub speedfactor: f32,
    pub insertion: bool,
    pub Ppanning: i8,
    pub pangainL: f32,
    pub pangainR: f32,
    pub Plrcross: i8,
    pub lrcross: f32,
    pub samplerate: u32,
    pub buffersize: i32,
    pub samplerate_f: f32,
    pub halfsamplerate_f: f32,
    pub buffersize_f: f32,
}

impl EffectBase {
    pub fn new(pars: &EffectParams) -> Self {
        let mut b = EffectBase {
            Ppreset: pars.Ppreset,
            // Zyn leaves these uninitialised; every effect sets them in its
            // constructor or setpreset.
            outvolume: 0.0,
            volume: 0.0,
            speedfactor: 0.0,
            insertion: pars.insertion,
            Ppanning: 0,
            pangainL: 0.0,
            pangainR: 0.0,
            Plrcross: 0,
            lrcross: 0.0,
            samplerate: pars.srate,
            buffersize: pars.bufsize,
            samplerate_f: 0.0,
            halfsamplerate_f: 0.0,
            buffersize_f: 0.0,
        };
        b.alias();
        b
    }

    /// `alias()`
    pub fn alias(&mut self) {
        self.samplerate_f = self.samplerate as f32;
        self.halfsamplerate_f = self.samplerate_f / 2.0;
        self.buffersize_f = self.buffersize as f32;
    }

    /// `Effect::setpanning`
    pub fn setpanning(&mut self, Ppanning_: i8) {
        self.Ppanning = Ppanning_;
        let t = if self.Ppanning > 0 {
            (self.Ppanning as i32 - 1) as f32 * (1.0 / 126.0)
        } else {
            0.0
        };
        self.pangainL = (t * PI / 2.0).cos();
        self.pangainR = ((1.0 - t) * PI / 2.0).cos();
    }

    /// `Effect::setlrcross`
    pub fn setlrcross(&mut self, Plrcross_: i8) {
        self.Plrcross = Plrcross_;
        self.lrcross = self.Plrcross as f32 * (1.0 / 127.0);
    }
}

/// `Effect::crossover`
#[inline]
pub fn crossover(a: &mut f32, b: &mut f32, crossover: f32) {
    let tmpa = *a;
    let tmpb = *b;
    *a = tmpa * (1.0 - crossover) + tmpb * crossover;
    *b = tmpb * (1.0 - crossover) + tmpa * crossover;
}

/// The virtual interface of `class Effect`. `Any` lets the port tables
/// reach the concrete effect (`dynamic_cast` in Zyn's `EffectMgr` ports).
pub trait Effect: Send + std::any::Any {
    fn base(&self) -> &EffectBase;
    fn base_mut(&mut self) -> &mut EffectBase;

    fn getpresetpar(&self, npreset: u8, npar: u32) -> u8;
    fn setpreset(&mut self, npreset: u8);
    fn changepar(&mut self, npar: i32, value: u8);
    fn getpar(&self, npar: i32) -> u8;

    /// `out(const Stereo<float *> &smp)`: reads `smpl`/`smpr` (one buffer
    /// each) and writes `efxoutl`/`efxoutr`. Must not allocate.
    fn out(
        &mut self,
        smpl: &[f32],
        smpr: &[f32],
        efxoutl: &mut [f32],
        efxoutr: &mut [f32],
        time: &AbsTime,
    );

    fn cleanup(&mut self) {}

    fn getfreqresponse(&self, freq: f32) -> f32 {
        freq
    }

    /// `Observer::update`: Zyn's master notifies its `Sync` observers (the
    /// Reverse effects) on every note on.
    fn update(&mut self) {}

    /// The `FilterParams` the `EffectMgr` hands the effect, for the one
    /// effect that has them (`DynamicFilter`).
    fn filterpars(&mut self) -> Option<&mut FilterParams> {
        None
    }

    /// `filterpars`, read-only.
    fn filterpars_ref(&self) -> Option<&FilterParams> {
        None
    }
}
