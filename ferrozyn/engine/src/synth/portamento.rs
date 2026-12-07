//! `Portamento` and `PortamentoRealtime` (`Synth/Portamento.*`): the glide
//! from the previous note's pitch to a new one, read by the note engines and
//! managed by the part.

use crate::globals::SynthT;
use crate::params::controller::Controller;

#[derive(Clone, Copy, Debug, Default)]
pub struct Portamento {
    /// if the portamento is in use
    pub active: bool,
    /// the log2 frequency offset of the new note, following the glide;
    /// linear in `x`
    pub freqdelta_log2: f32,
    /// 0.0 (start of the glide) .. 1.0 (finished)
    x: f32,
    /// the increment of `x` per `update`
    dx: f32,
    /// used to compute `freqdelta_log2` from `x`
    origfreqdelta_log2: f32,
}

impl Portamento {
    /// `Portamento(ctl, synth, is_running_note, oldfreq_log2,
    /// oldportamentofreq_log2, newfreq_log2)`: sets `active` if the glide
    /// applies.
    pub fn new(
        ctl: &Controller,
        synth: &SynthT,
        is_running_note: bool,
        oldfreq_log2: f32,
        oldportamentofreq_log2: f32,
        newfreq_log2: f32,
    ) -> Self {
        // The C++ leaves the other fields uninitialised when inactive.
        let mut p = Portamento::default();
        p.init(ctl, synth, is_running_note, oldfreq_log2, oldportamentofreq_log2, newfreq_log2);
        p
    }

    /// Initialise an existing portamento: sets `active` if the glide applies.
    pub fn init(
        &mut self,
        ctl: &Controller,
        synth: &SynthT,
        is_running_note: bool,
        oldfreq_log2: f32,
        oldportamentofreq_log2: f32,
        newfreq_log2: f32,
    ) {
        self.active = false;

        if !ctl.portamento.portamento {
            return;
        }

        if ctl.portamento.automode && !is_running_note {
            return;
        }

        if oldfreq_log2 == newfreq_log2 {
            return;
        }

        // portamento time in seconds
        let mut portamentotime = crate::fastmath::powc(4.6051702_f32, ctl.portamento.time as f32 * (1.0 / 127.0)) * (1.0 / 50.0);

        let deltafreq_log2 = oldportamentofreq_log2 - newfreq_log2;
        let absdeltaf_log2 = deltafreq_log2.abs();
        let absdeltanotefreq_log2 = (oldfreq_log2 - newfreq_log2).abs();

        if ctl.portamento.proportional {
            let absdeltaf = crate::fastmath::pow2(absdeltaf_log2);
            // both operands of powf are computed in double
            let base = absdeltaf as f64 / ((ctl.portamento.propRate as f32 * ((1.0 / 127.0) * 3.0)) as f64 + 0.05);
            let exp = (ctl.portamento.propDepth as f32 * ((1.0 / 127.0) * 1.6)) as f64 + 0.2;
            portamentotime *= (base as f32).powf(exp as f32);
        }

        if ctl.portamento.updowntimestretch >= 64 && newfreq_log2 < oldfreq_log2 {
            if ctl.portamento.updowntimestretch == 127 {
                return;
            }
            portamentotime *=
                crate::fastmath::powc(-2.3025851_f32, (ctl.portamento.updowntimestretch as f32 - 64.0) * (1.0 / 63.0));
        }
        if ctl.portamento.updowntimestretch < 64 && newfreq_log2 > oldfreq_log2 {
            if ctl.portamento.updowntimestretch == 0 {
                return;
            }
            portamentotime *=
                crate::fastmath::powc(-2.3025851_f32, (64.0 - ctl.portamento.updowntimestretch as f32) * (1.0 / 64.0));
        }

        let threshold_log2 = ctl.portamento.pitchthresh as f32 * (1.0 / 12.0);
        if !ctl.portamento.pitchthreshtype && absdeltanotefreq_log2 - 0.00001 > threshold_log2 {
            return;
        }
        if ctl.portamento.pitchthreshtype && absdeltanotefreq_log2 + 0.00001 < threshold_log2 {
            return;
        }

        self.x = 0.0;
        self.dx = synth.buffersize_f / (portamentotime * synth.samplerate_f);
        self.origfreqdelta_log2 = deltafreq_log2;
        self.freqdelta_log2 = deltafreq_log2;
        self.active = true;
    }

    /// Advance the glide by one block.
    pub fn update(&mut self) {
        if !self.active {
            return;
        }

        self.x += self.dx;
        if self.x > 1.0 {
            self.x = 1.0;
            self.active = false;
        }
        self.freqdelta_log2 = (1.0 - self.x) * self.origfreqdelta_log2;
    }
}

/// `PortamentoRealtime`: a part's portamento shared by the notes it plays.
///
/// The C++ carries an allocator, a handle and a cleanup callback the part
/// uses to drop its pointer when the last note lets go; ownership does that
/// here. `id` is unique per part and stands in for the pointer the part
/// compares in its cleanup callback, since a pool slot is reused.
#[derive(Clone, Copy, Debug)]
pub struct PortamentoRealtime {
    pub id: u64,
    pub portamento: Portamento,
}

impl PortamentoRealtime {
    pub fn new(id: u64, portamento: Portamento) -> Self {
        PortamentoRealtime { id, portamento }
    }
}
