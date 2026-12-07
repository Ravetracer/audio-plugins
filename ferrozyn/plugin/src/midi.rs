//! MIDI into the engine, the way Zyn's plugin hands it over
//! (`ZynAddSubFX::run`), and the host's timeline for `GetAudioOutSamples`.

use aura::MidiStatus;
use aura::prelude::*;
use ferrozyn_engine::globals::midi_controllers::{C_BANKSELECTLSB, C_BANKSELECTMSB, C_PITCHWHEEL};
use ferrozyn_engine::misc::master::{HostTime, Master};

use crate::programs::{Programs, Request};

/// One MIDI message. Bank select and program change go to the loader
/// (Zyn sends them to MiddleWare); a program change loads into every part
/// listening on the channel.
pub fn dispatch(master: &mut Master, programs: &Programs, m: &MidiMessage) {
    let chan = m.channel & 0x0F;
    match m.status {
        MidiStatus::ControlChange if i32::from(m.data1) == C_BANKSELECTMSB => {
            programs.request(Request::BankMsb(m.data2));
        }
        MidiStatus::ControlChange if i32::from(m.data1) == C_BANKSELECTLSB => {
            programs.request(Request::BankLsb(m.data2));
        }
        MidiStatus::ProgramChange => {
            for (i, p) in master.part.iter().enumerate() {
                if p.Prcvchn == chan {
                    programs.request(Request::Program {
                        part: i,
                        program: m.data1,
                        rate: master.synth.samplerate,
                        prng: master.prng,
                    });
                }
            }
        }
        MidiStatus::NoteOff => master.note_off(chan, m.data1),
        MidiStatus::NoteOn => master.note_on(chan, m.data1, m.data2),
        MidiStatus::PolyAftertouch => master.polyphonic_aftertouch(chan, m.data1, m.data2),
        MidiStatus::ControlChange => {
            master.set_controller(chan, i32::from(m.data1), i32::from(m.data2))
        }
        MidiStatus::PitchBend => {
            let value = ((i32::from(m.data2) << 7) | i32::from(m.data1)) - 8192;
            master.set_controller(chan, C_PITCHWHEEL, value);
        }
        _ => {}
    }
}

/// DPF's bar/beat/tick from the host's transport (bars and beats counted
/// from 1, 1920 ticks per beat). `None` without a tempo.
pub fn host_time(t: Option<&Transport>, frames: usize) -> Option<HostTime> {
    let t = t?;
    let bpm = t.tempo?;
    let (num, den) = t.time_signature.unwrap_or((4, 4));
    let num = f64::from(num.max(1));
    let den = f64::from(den.max(1));
    let ppq = 1920.0;
    let (bar, beat, tick) = match t.position_beats {
        Some(q) => {
            let beats = q * den / 4.0;
            let bar0 = (beats / num).floor();
            let in_bar = beats - bar0 * num;
            let beat0 = in_bar.floor();
            #[allow(clippy::cast_possible_truncation)]
            (
                bar0 as i32 + 1,
                beat0 as i32 + 1,
                ((in_bar - beat0) * ppq) as f32,
            )
        }
        None => (1, 1, 0.0),
    };
    #[allow(clippy::cast_possible_truncation)]
    Some(HostTime {
        bar,
        beat,
        tick,
        beats_per_bar: num as f32,
        bpm: bpm as f32,
        ppq: ppq as f32,
        playing: t.playing,
        frames,
    })
}
