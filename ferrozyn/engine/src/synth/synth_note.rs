//! `SynthNote` (`Synth/SynthNote.*`): what every note type shares, legato
//! transitions above all.
//!
//! The C++ base class becomes [`SynthNoteBase`], a field of each note type.
//! A note's portamento is the index of its slot in the part's note pool
//! (`Option<usize>` where the C++ has a `Portamento*`).

use crate::globals::{LegatoMsg, SmoothFloat, SynthT};
use crate::params::controller::Controller;
use crate::util::{prng_r, INT32_MAX_FLOAT};

/// `SynthParams`, without the references every call passes on its own.
#[derive(Clone, Copy, Debug)]
pub struct SynthParams {
    /// Velocity of the note
    pub velocity: f32,
    /// Realtime portamento slot
    pub portamento: Option<usize>,
    pub note_log2_freq: f32,
    /// Initial output condition for legato notes
    pub quiet: bool,
    /// Random seed
    pub seed: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct LegatoParams {
    pub velocity: f32,
    pub portamento: Option<usize>,
    pub note_log2_freq: f32,
    pub externcall: bool,
    pub seed: u32,
}

#[derive(Clone, Copy, Debug)]
struct Fade {
    length: i32,
    m: f32,
    step: f32,
}

/// Note parameters kept for legato calls.
#[derive(Clone, Copy, Debug)]
pub struct LegatoParam {
    pub freq: f32,
    pub vel: f32,
    pub portamento: Option<usize>,
    pub note_log2_freq: f32,
    pub seed: u32,
}

/// `SynthNote::Legato`
#[derive(Clone, Debug)]
pub struct Legato {
    silent: bool,
    lastfreq_log2: f32,
    msg: LegatoMsg,
    decounter: i32,
    fade: Fade,
    pub param: LegatoParam,
}

impl Legato {
    pub fn new(
        synth: &SynthT,
        vel: f32,
        portamento: Option<usize>,
        note_log2_freq: f32,
        quiet: bool,
        seed: u32,
    ) -> Self {
        let mut length = (synth.samplerate_f * 0.005) as i32; // 0.005f seems ok.
        if length < 1 {
            length = 1; // (if something's fishy)
        }
        Legato {
            silent: quiet,
            lastfreq_log2: note_log2_freq,
            msg: LegatoMsg::Norm,
            decounter: -10,
            fade: Fade { length, m: 0.0, step: 1.0 / length as f32 },
            param: LegatoParam { freq: 0.0, vel, portamento, note_log2_freq, seed },
        }
    }

    /// Returns true when the note must not take the new parameters yet (it
    /// fades out first).
    pub fn update(&mut self, pars: &LegatoParams) -> bool {
        if pars.externcall {
            self.msg = LegatoMsg::Norm;
        }
        if self.msg != LegatoMsg::CatchUp {
            self.lastfreq_log2 = self.param.note_log2_freq;
            self.param.vel = pars.velocity;
            self.param.portamento = pars.portamento;
            self.param.note_log2_freq = pars.note_log2_freq;
            if self.msg == LegatoMsg::Norm {
                if self.silent {
                    self.fade.m = 0.0;
                    self.msg = LegatoMsg::FadeIn;
                } else {
                    self.fade.m = 1.0;
                    self.msg = LegatoMsg::FadeOut;
                    return true;
                }
            }
            if self.msg == LegatoMsg::ToNorm {
                self.msg = LegatoMsg::Norm;
            }
        }
        false
    }

    /// `apply(note, outl, outr)`. Where the C++ calls `note.legatonote()`
    /// in the middle, this returns the parameters to call it with; nothing
    /// after that call in the C++ touches the legato state or the buffers.
    #[must_use]
    pub fn apply(&mut self, buffersize: usize, outl: &mut [f32], outr: &mut [f32]) -> Option<LegatoParams> {
        if self.silent && self.msg != LegatoMsg::FadeIn {
            // Silencer
            outl[..buffersize].fill(0.0);
            outr[..buffersize].fill(0.0);
        }
        match self.msg {
            LegatoMsg::CatchUp => {
                // Continue the catch-up...
                if self.decounter == -10 {
                    self.decounter = self.fade.length;
                }
                for _ in 0..buffersize {
                    self.decounter -= 1;
                    if self.decounter < 1 {
                        self.decounter = -10;
                        self.msg = LegatoMsg::ToNorm;
                        return Some(LegatoParams {
                            velocity: self.param.vel,
                            portamento: self.param.portamento,
                            note_log2_freq: self.param.note_log2_freq,
                            externcall: false,
                            seed: self.param.seed,
                        });
                    }
                }
            }
            LegatoMsg::FadeIn => {
                if self.decounter == -10 {
                    self.decounter = self.fade.length;
                }
                self.silent = false;
                for i in 0..buffersize {
                    self.decounter -= 1;
                    if self.decounter < 1 {
                        self.decounter = -10;
                        self.msg = LegatoMsg::Norm;
                        break;
                    }
                    self.fade.m += self.fade.step;
                    outl[i] *= self.fade.m;
                    outr[i] *= self.fade.m;
                }
            }
            LegatoMsg::FadeOut => {
                // Fade-out, then set the catch-up
                if self.decounter == -10 {
                    self.decounter = self.fade.length;
                }
                for i in 0..buffersize {
                    self.decounter -= 1;
                    if self.decounter < 1 {
                        outl[i..buffersize].fill(0.0);
                        outr[i..buffersize].fill(0.0);
                        self.silent = true;
                        self.decounter = self.fade.length;
                        self.msg = LegatoMsg::CatchUp;
                        let catchupfreq_log2 = 2.0 * self.param.note_log2_freq - self.lastfreq_log2;
                        return Some(LegatoParams {
                            velocity: self.param.vel,
                            portamento: self.param.portamento,
                            note_log2_freq: catchupfreq_log2,
                            externcall: false,
                            seed: self.param.seed,
                        });
                    }
                    self.fade.m -= self.fade.step;
                    outl[i] *= self.fade.m;
                    outr[i] *= self.fade.m;
                }
            }
            _ => {}
        }
        None
    }

    pub fn get_velocity(&self) -> f32 {
        self.param.vel
    }
    pub fn get_portamento(&self) -> Option<usize> {
        self.param.portamento
    }
    pub fn get_note_log2_freq(&self) -> f32 {
        self.param.note_log2_freq
    }
    pub fn get_seed(&self) -> u32 {
        self.param.seed
    }
    pub fn set_silent(&mut self, silent_: bool) {
        self.silent = silent_;
    }
    pub fn set_decounter(&mut self, decounter_: i32) {
        self.decounter = decounter_;
    }
}

/// The state of the C++ `SynthNote` base class.
#[derive(Clone, Debug)]
pub struct SynthNoteBase {
    pub legato: Legato,
    pub initial_seed: u32,
    pub current_prng_state: u32,
    pub filtercutoff_relfreq: SmoothFloat,
    const_power_mixing: bool,
}

impl SynthNoteBase {
    pub fn new(synth: &SynthT, pars: &SynthParams, const_power_mixing: bool) -> Self {
        SynthNoteBase {
            legato: Legato::new(
                synth,
                pars.velocity,
                pars.portamento,
                pars.note_log2_freq,
                pars.quiet,
                pars.seed,
            ),
            initial_seed: pars.seed,
            current_prng_state: pars.seed,
            filtercutoff_relfreq: SmoothFloat::default(),
            const_power_mixing,
        }
    }

    pub fn const_power_mixing(&self) -> bool {
        self.const_power_mixing
    }

    /// The parameters `setVelocity` hands to `legatonote`; the caller
    /// calls it, then [`Self::after_external_legato`].
    pub fn set_velocity_params(&mut self, velocity_: f32) -> LegatoParams {
        self.legato.set_silent(true); // Let legato.update(...) return 0.
        LegatoParams {
            velocity: velocity_,
            portamento: self.legato.get_portamento(),
            note_log2_freq: self.legato.get_note_log2_freq(),
            externcall: true,
            seed: self.legato.get_seed(),
        }
    }

    /// The parameters `setPitch` hands to `legatonote`.
    pub fn set_pitch_params(&mut self, log2_freq_: f32) -> LegatoParams {
        self.legato.set_silent(true);
        LegatoParams {
            velocity: self.legato.get_velocity(),
            portamento: self.legato.get_portamento(),
            note_log2_freq: log2_freq_,
            externcall: true,
            seed: self.legato.get_seed(),
        }
    }

    pub fn after_external_legato(&mut self) {
        self.legato.set_decounter(0); // avoid chopping sound due fade-in
    }

    pub fn set_filter_cutoff(&mut self, ctl: &Controller, value: f32) {
        // set current value, if first time
        if !self.filtercutoff_relfreq.is_set() {
            self.filtercutoff_relfreq.set(ctl.filtercutoff.relfreq);
        }
        self.filtercutoff_relfreq
            .set((value - 64.0) * ctl.filtercutoff.depth as f32 * (1.0 / 4096.0) * 3.321928);
    }

    pub fn get_filter_cutoff_rel_freq(&mut self, ctl: &Controller) -> f32 {
        if !self.filtercutoff_relfreq.is_set() {
            ctl.filtercutoff.relfreq
        } else {
            self.filtercutoff_relfreq.get()
        }
    }

    /// Random numbers with the note's own seed. The division is a
    /// multiplication by the reciprocal, as `-ffast-math` compiles it.
    pub fn get_random_float(&mut self) -> f32 {
        self.get_random_uint() as f32 * (1.0 / INT32_MAX_FLOAT)
    }

    pub fn get_random_uint(&mut self) -> u32 {
        prng_r(&mut self.current_prng_state)
    }
}
