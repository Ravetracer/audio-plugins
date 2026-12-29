//! The plugin itself: the sequencer in `harpulse-engine` behind
//! AURA's wrapper. A note effect: MIDI in, MIDI out, audio passed through.

use std::sync::atomic::Ordering::Relaxed;

use aura::prelude::*;
use harpulse_engine::seq::{Clock, Input, Output, Sequencer};
use harpulse_engine::smf::Timed;

use crate::params::PluginParams;
use crate::shared::{self, CAPTURE_EVENTS};
use crate::{library, product, state, window};

/// In the VST3 it is an instrument that plays no sound: VST3 has no kind for
/// plugins that make MIDI, and as an effect several hosts give it none and take
/// none from it.
pub struct Plugin<const VST3: bool = false>;

pub struct DspState {
    sample_rate: f64,
    seq: Sequencer,
    out: Output,
    input: Vec<Input>,
    /// The number of the layout last taken over.
    layout: u32,
    /// And of the painting.
    board: u32,
    /// The editor keyboard's keys as last seen.
    keys: u128,
    /// Keys passed through while bypassed, by channel.
    passed: [u128; 16],
    /// Recorded events waiting for the recording's lock.
    pending: Vec<Timed>,
    /// Beats recorded so far, while a recording runs.
    beat: Option<f64>,
}

const MAX_INPUT: usize = 1024;
const MAX_PENDING: usize = 16_384;

impl<const VST3: bool> PluginLogic for Plugin<VST3> {
    type Params = PluginParams;
    type DspState = DspState;

    fn info() -> PluginInfo {
        let mut info = PluginInfo::new(product::NAME, "Ravetracer", env!("CARGO_PKG_VERSION"), product::KEY);
        info.clap_id = product::ID;
        info.url = "https://github.com/Ravetracer/audio-plugins";
        info.category = if VST3 { PluginCategory::Instrument } else { PluginCategory::NoteEffect };
        info.accepts_midi_in = true;
        info.emits_midi = true;
        info.midi_input_dialect = MidiDialect::Midi1;
        info.midi_output_dialect = MidiDialect::Midi1;
        info
    }

    fn bus_layouts() -> Vec<BusLayout> {
        vec![if VST3 { BusLayout::output_only(ChannelConfig::Stereo) } else { BusLayout::stereo() }]
    }

    fn init(_params: &Self::Params, sample_rate: f64) -> DspState {
        // Another seed for every instance, or two of them roll the same dice.
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| u64::from(d.subsec_nanos()) ^ d.as_secs().rotate_left(32));
        DspState {
            sample_rate,
            seq: Sequencer::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
            out: Output::default(),
            input: Vec::with_capacity(MAX_INPUT),
            layout: 0,
            board: 0,
            keys: 0,
            passed: [0; 16],
            pending: Vec::with_capacity(MAX_PENDING),
            beat: None,
        }
    }

    fn reset(state: &mut DspState, _params: &Self::Params, config: &AudioConfig) {
        state.sample_rate = config.sample_rate;
        state.seq.reset();
        state.passed = [0; 16];
        state.keys = 0;
    }

    fn process(
        state: &mut DspState,
        params: &Self::Params,
        buffer: &mut AudioBuffer<'_, f32>,
        context: &mut ProcessContext,
    ) -> ProcessStatus {
        let n = buffer.num_samples();
        pass_audio(buffer, n);

        let shared = &params.shared;
        state.input.clear();
        state.out.clear();
        keyboard(state, shared.keys());
        incoming(state, params, context);

        let settings = params.settings();
        let t = context.transport;
        let clock = Clock {
            sample_rate: state.sample_rate,
            tempo: t.and_then(|t| t.tempo),
            playing: t.is_some_and(|t| t.playing),
            position: t.and_then(|t| t.position_beats),
        };
        if let Some(l) = shared.new_layout(&mut state.layout) {
            state.seq.set_layout(&l);
        }
        if let Some(b) = shared.new_board(&mut state.board) {
            state.seq.set_board(&b, state.board);
        }
        state.seq.pluck(shared.take_plucked());
        if let Ok(mut touches) = shared.touches.try_lock() {
            for t in touches.drain(..) {
                state.seq.touch_snow(&settings, t);
            }
        }
        state.seq.process(&settings, &clock, n, &state.input, &mut state.out);

        #[allow(clippy::cast_possible_truncation)]
        for e in &state.out.events {
            let m = if e.velocity > 0 {
                MidiMessage::note_on(e.channel, e.key, e.velocity)
            } else {
                MidiMessage::note_off(e.channel, e.key, 0)
            };
            context.midi_out.push(e.frame as u32, m);
        }
        for f in &state.out.fired {
            if let Some(n) = shared.fired.get(usize::from(f.note)) {
                n.fetch_add(1, Relaxed);
            }
            if let Some(b) = shared.bar_fired.get(usize::from(f.bar)) {
                b.fetch_add(1, Relaxed);
            }
        }
        shared.host_playing.store(clock.playing, Relaxed);
        shared.publish(&state.seq);

        #[allow(clippy::cast_precision_loss)]
        let beats = n as f64 * state.seq.tempo() / 60.0 / state.sample_rate;
        // Follows the transport where there is one to follow, as the notes do.
        let rolling = if settings.link { clock.playing } else { state.seq.running() };
        capture(state, shared, t.as_ref(), rolling, beats, n);
        ProcessStatus::Continue
    }

    fn editor(params: Arc<Self::Params>) -> Option<Box<dyn Editor>> {
        Some(Box::new(window::PluginEditor::new(params)))
    }

    fn factory_presets() -> &'static [FactoryPreset] {
        library::host_presets()
    }

    fn save_state_with_context(params: &Self::Params, _context: StateContext) -> Vec<u8> {
        state::save(params)
    }

    fn load_state_with_context(params: &Self::Params, _context: StateContext, blob: &[u8]) -> bool {
        state::load(params, blob)
    }
}

fn pass_audio(buffer: &mut AudioBuffer<'_, f32>, n: usize) {
    let (ins, outs) = (buffer.num_inputs(), buffer.num_outputs());
    for c in 0..outs {
        for i in 0..n {
            let v = if c < ins { buffer.input(c)[i] } else { 0.0 };
            buffer.output(c)[i] = v;
        }
    }
}

fn add_input(state: &mut DspState, i: Input) {
    if state.input.len() < MAX_INPUT {
        state.input.push(i);
    }
}

/// Keys pressed and let go in the editor since the last block.
fn keyboard(state: &mut DspState, keys: u128) {
    let mut changed = keys ^ state.keys;
    state.keys = keys;
    while changed != 0 {
        #[allow(clippy::cast_possible_truncation)]
        let key = changed.trailing_zeros() as u8;
        changed &= changed - 1;
        let on = keys & (1 << key) != 0;
        add_input(state, Input { frame: 0, key, velocity: if on { 100 } else { 0 } });
    }
}

/// Sorts the incoming MIDI: notes to the sequencer, bound controllers to
/// their parameters, the rest straight on to the output. Bypassed, all of it
/// goes on.
fn incoming(state: &mut DspState, params: &PluginParams, context: &mut ProcessContext) {
    let shared = &params.shared;
    let bypass = params.bypass.value();
    if !bypass {
        // Keys that went through while bypassed end here, or they would hang.
        for (channel, keys) in state.passed.iter_mut().enumerate() {
            while *keys != 0 {
                #[allow(clippy::cast_possible_truncation)]
                context.midi_out.push(0, MidiMessage::note_off(channel as u8, keys.trailing_zeros() as u8, 0));
                *keys &= *keys - 1;
            }
        }
    }
    let mut moved = false;
    for e in context.midi.iter() {
        let m = e.message;
        let (on, off) = (m.is_note_on(), m.is_note_off());
        if on || off {
            add_input(
                state,
                Input { frame: e.sample_offset as usize, key: m.data1 & 127, velocity: if on { m.data2 } else { 0 } },
            );
            if bypass {
                let keys = &mut state.passed[usize::from(m.channel & 15)];
                let bit = 1u128 << (m.data1 & 127);
                *keys = if on { *keys | bit } else { *keys & !bit };
            }
        } else if m.status == aura::MidiStatus::ControlChange && !bypass {
            let slot = &shared.cc[usize::from(m.data1 & 127)];
            // 120 and up are channel mode messages, "all notes off" among them.
            let learn = if m.data1 < 120 { shared.learn.swap(0, Relaxed) } else { 0 };
            if learn != 0 {
                for s in &shared.cc {
                    let _ = s.compare_exchange(learn, 0, Relaxed, Relaxed);
                }
                slot.store(learn, Relaxed);
            }
            let id = slot.load(Relaxed);
            if id != 0 {
                params.set_normalized(id, f64::from(m.data2) / 127.0);
                moved = true;
                continue;
            }
        }
        if bypass || !(on || off) {
            context.midi_out.push(e.sample_offset, m);
        }
    }
    if moved {
        context.request_param_rescan();
    }
}

/// Adds the block to a running recording.
fn capture(
    state: &mut DspState,
    shared: &shared::Shared,
    transport: Option<&Transport>,
    rolling: bool,
    beats: f64,
    frames: usize,
) {
    if !shared.capturing.load(Relaxed) {
        state.beat = None;
        state.pending.clear();
        return;
    }
    if !rolling {
        return;
    }
    let from = *state.beat.get_or_insert_with(|| {
        // Begins on a bar line of the song, so the file drops in where it was
        // played.
        let Some(pos) = transport.filter(|t| t.playing).and_then(|t| t.position_beats) else { return 0.0 };
        let bar = transport.and_then(|t| t.time_signature).map_or(4.0, |(n, d)| f64::from(n) * 4.0 / f64::from(d.max(1)));
        pos.rem_euclid(if bar > 0.0 { bar } else { 4.0 })
    });
    #[allow(clippy::cast_precision_loss)]
    let per_frame = beats / frames.max(1) as f64;
    for e in &state.out.events {
        if state.pending.len() < MAX_PENDING {
            #[allow(clippy::cast_precision_loss)]
            state.pending.push(Timed { beat: from + e.frame as f64 * per_frame, event: *e });
        }
    }
    state.beat = Some(from + beats);
    // The editor holds this lock only to write a file; then the events wait.
    if let Ok(mut c) = shared.capture.try_lock() {
        let room = CAPTURE_EVENTS.min(c.events.capacity()).saturating_sub(c.events.len());
        let take = room.min(state.pending.len());
        c.events.extend(state.pending.drain(..).take(take));
        c.beat = state.beat;
        c.tempo = state.seq.tempo();
    }
}
