//! `Reverse` (`Effects/Reverse.*`): plays the input backwards in segments,
//! started by notes, automatically, or on the host's beat.
//!
//! Zyn attaches the effect to the master's `Sync`, which calls `update()` on
//! every note on; the `EffectMgr` must do the same (see `Reverse::update`).
//! The master clock is read at construction and in `out`.

use crate::dsp::reverter::{self, Reverter, SyncMode};
use crate::effects::effect::{Effect, EffectBase, EffectParams};
use crate::globals::MAX_REV_DELAY_SECONDS;
use crate::time::AbsTime;
use crate::util::limit;

/// frequency (Hz) * HZ2BPM = frequency (BPM)
const HZ2BPM: f32 = 60.0;
/// `ln(0.01)`
const LN_0_01: f32 = -4.605_170_2;

const PRESET_SIZE: usize = 7;
const NUM_PRESETS: u8 = 3;
#[rustfmt::skip]
static PRESETS: [[u8; PRESET_SIZE]; NUM_PRESETS as usize] = [
    // NOTEON
    [64, 64, 25, 0, 64, 32, reverter::NOTEON],
    // NOTEONOFF
    [64, 64, 25, 0, 64, 16, reverter::NOTEONOFF],
    // AUTO
    [64, 64, 25, 0, 64, 50, reverter::AUTO],
];

#[derive(Clone, Debug)]
pub struct Reverse {
    pub base: EffectBase,
    /// #0 Volume or Dry/Wetness
    Pvolume: u8,
    /// #2 Length of reversed segment, 127 = 4s
    Pdelay: u8,
    /// #4 Phase offset for delay effect
    Pphase: u8,
    /// #5 Crossfade duration between segments
    Pcrossfade: u8,
    /// #6 Synchronization mode setting
    PsyncMode: u8,
    /// #3 Stereo mode flag
    Pstereo: u8,

    reverterL: Reverter,
    reverterR: Reverter,

    /// number of ticks passed in the current measure, used to predict the
    /// position of the next beat
    tick: f32,
    currentSubbufferIndex: u32,
    tick_hist: f32,
    tick_at_host_buffer_start: f32,
    playing_hist: bool,
}

impl Reverse {
    /// `Reverse(pars, time)`. Unlike the other effects it does not apply a
    /// preset; the parameters start at their defaults.
    pub fn new(pars: &EffectParams, time: &AbsTime) -> Self {
        let base = EffectBase::new(pars);
        let Pvolume = if base.insertion { 64 } else { 32 };
        let Pdelay: u8 = 25;
        let tRef = time.time() as f32;
        let delay = (Pdelay as f32 + 1.0) * (MAX_REV_DELAY_SECONDS / 128.0);
        let (sr, bs) = (base.samplerate, base.buffersize);
        let mut r = Reverse {
            base,
            Pvolume,
            Pdelay,
            Pphase: 64,
            Pcrossfade: 32,
            PsyncMode: reverter::NOTEON,
            Pstereo: 0,
            reverterL: Reverter::new(delay, sr, bs, tRef),
            reverterR: Reverter::new(delay, sr, bs, tRef),
            // Zyn leaves tick unset; it is written before it is read.
            tick: 0.0,
            currentSubbufferIndex: 0,
            tick_hist: 0.0,
            tick_at_host_buffer_start: 0.0,
            playing_hist: false,
        };
        r.base.setpanning(64);
        r.setvolume(r.Pvolume);
        r.tick_at_host_buffer_start = (time.beat - 1) as f32 * time.ppq + time.tick;
        r.playing_hist = false;
        r
    }

    /// `update()`, the `Observer` callback: Zyn's master calls it on every
    /// note on. Starts a segment in the note modes.
    pub fn update(&mut self) {
        if self.PsyncMode == reverter::NOTEON || self.PsyncMode == reverter::NOTEONOFF {
            self.reverterL.sync(0.0);
            if self.Pstereo != 0 {
                self.reverterR.sync(0.0);
            }
        }
    }

    fn setvolume(&mut self, Pvolume_: u8) {
        self.Pvolume = Pvolume_;
        if !self.base.insertion {
            if self.Pvolume == 0 {
                self.base.outvolume = 0.0;
            } else {
                self.base.outvolume = ((1.0 - self.Pvolume as f32 * (1.0 / 127.0)) * LN_0_01).exp() * 4.0;
            }
            self.base.volume = 1.0;
        } else {
            self.base.outvolume = self.Pvolume as f32 * (1.0 / 127.0);
            self.base.volume = self.base.outvolume;
        }
        if self.Pvolume == 0 {
            self.cleanup();
        }
    }

    fn setdelay(&mut self, value: u8) {
        self.Pdelay = limit(value, 0, 127);
        let d = (self.Pdelay as f32 + 1.0) * (MAX_REV_DELAY_SECONDS / 128.0);
        self.reverterL.setdelay(d);
        self.reverterR.setdelay(d);
    }

    fn setphase(&mut self, value: u8) {
        self.Pphase = value;
        let p = self.Pphase as f32 * (1.0 / 127.0);
        self.reverterL.setphase(p);
        self.reverterR.setphase(p);
    }

    fn setcrossfade(&mut self, value: u8) {
        self.Pcrossfade = value;
        let c = (value as f32 + 1.0) * (1.0 / 100.0);
        self.reverterL.setcrossfade(c);
        self.reverterR.setcrossfade(c);
    }

    fn setsync_mode(&mut self, value: u8) {
        self.PsyncMode = value;
        self.reverterL.setsync_mode(value as SyncMode);
        self.reverterR.setsync_mode(value as SyncMode);
    }
}

impl Effect for Reverse {
    fn update(&mut self) {
        Reverse::update(self);
    }

    fn base(&self) -> &EffectBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut EffectBase {
        &mut self.base
    }

    fn getpresetpar(&self, npreset: u8, npar: u32) -> u8 {
        if npreset < NUM_PRESETS && (npar as usize) < PRESET_SIZE {
            let v = PRESETS[npreset as usize][npar as usize];
            if npar == 0 && !self.base.insertion {
                // lower the volume if this is system effect
                return v / 2;
            }
            return v;
        }
        0
    }

    fn setpreset(&mut self, npreset: u8) {
        let npreset = if npreset >= NUM_PRESETS { NUM_PRESETS - 1 } else { npreset };
        for n in 0..128 {
            self.changepar(n, self.getpresetpar(npreset, n as u32));
        }
        self.base.Ppreset = npreset;
    }

    fn changepar(&mut self, npar: i32, value: u8) {
        match npar {
            0 => self.setvolume(value),
            1 => self.base.setpanning(value as i8),
            2 => self.setdelay(value),
            3 => self.Pstereo = value.min(1),
            4 => self.setphase(value),
            5 => self.setcrossfade(value),
            6 => self.setsync_mode(value),
            _ => {}
        }
    }

    fn getpar(&self, npar: i32) -> u8 {
        match npar {
            0 => self.Pvolume,
            1 => self.base.Ppanning as u8,
            2 => self.Pdelay,
            3 => self.Pstereo,
            4 => self.Pphase,
            5 => self.Pcrossfade,
            6 => self.PsyncMode,
            _ => 0, // in case of bogus parameter number
        }
    }

    fn out(&mut self, smpl: &[f32], smpr: &[f32], efxoutl: &mut [f32], efxoutr: &mut [f32], time: &AbsTime) {
        let n = self.base.buffersize as usize;
        let (efxoutl, efxoutr) = (&mut efxoutl[..n], &mut efxoutr[..n]);
        let (pl, pr) = (self.base.pangainL, self.base.pangainR);
        // prepare the processing buffers
        if self.Pstereo != 0 {
            for i in 0..n {
                efxoutl[i] = smpl[i] * pl;
                efxoutr[i] = smpr[i] * pr;
            }
        } else {
            for i in 0..n {
                efxoutl[i] = smpl[i] * pl + smpr[i] * pr;
            }
        }

        // Process external timecode for syncing to the host beat, but only
        // with timing info, a speed factor and in host mode. The host may
        // call with a larger buffer than buffersize, split into several
        // internal buffers: the ticks are interpolated for each of them.
        if time.tempo != 0 && self.base.speedfactor != 0.0 && self.PsyncMode == reverter::HOST {
            let sr = self.base.samplerate as f32;
            let bs = self.base.buffersize as f32;
            // number of ticks during the length of one internal buffer,
            // reassociated by -ffast-math
            let internal_buffer_ticks = ((bs / sr) * time.tempo as f32) * (time.ppq * (1.0 / HZ2BPM));

            // New timing information means a new host buffer: reset the
            // subbuffer index and take the tick at its start.
            if time.tick != self.tick_hist {
                self.currentSubbufferIndex = 0;
                self.tick_hist = time.tick;
                self.tick_at_host_buffer_start = (((time.bar - 1) as f32 * time.beats_per_bar)
                    + (time.beat - 1) as f32)
                    * time.ppq
                    + time.tick;
                if time.playing != self.playing_hist {
                    self.reverterL.sync(0.0);
                    if self.Pstereo != 0 {
                        self.reverterR.sync(0.0);
                    }
                }
                self.playing_hist = time.playing;
            } else {
                self.currentSubbufferIndex += 1;
            }

            {
                // tick offset from the host buffer to the current internal buffer
                let tick_offset = self.currentSubbufferIndex as f32 * internal_buffer_ticks;
                // tick at the start of the internal buffer
                let tick_at_buffer_start = self.tick_at_host_buffer_start + tick_offset;
                // tick at its end, to find a beat change inside it
                self.tick = tick_at_buffer_start + internal_buffer_ticks;
            }

            let ticks_per_beat = time.ppq / self.base.speedfactor;
            let ticks_since_last_beat = self.tick % ticks_per_beat;
            if ticks_since_last_beat < internal_buffer_ticks {
                // the beat is inside the buffer
                let syncPos = ((internal_buffer_ticks - ticks_since_last_beat) / internal_buffer_ticks) * bs;
                self.reverterL.sync(syncPos);
                if self.Pstereo != 0 {
                    self.reverterR.sync(syncPos);
                }
            }
        }

        // do the actual processing
        self.reverterL.filterout(efxoutl, time);
        if self.Pstereo != 0 {
            self.reverterR.filterout(efxoutr, time);
        } else {
            efxoutr.copy_from_slice(efxoutl);
        }
    }

    fn cleanup(&mut self) {
        self.reverterR.reset();
        self.reverterL.reset();
    }
}
