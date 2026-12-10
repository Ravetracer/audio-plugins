//! Ferrozyn as a plugin: ZynAddSubFX's engine behind AURA's CLAP wrapper.
//!
//! What it does follows Zyn's own plugin (`src/Plugin/ZynAddSubFX`): the
//! sixteen parts listen on their MIDI channels, bank select and program
//! change load instruments from Zyn's banks, the host sees sixteen
//! automation slots, and the state is the whole project as Zyn's XML.

mod editor;
mod engine;
mod link;
mod midi;
mod programs;
mod rtalloc;
mod state;

use std::sync::Arc;

use aura::prelude::*;

pub use engine::Shared;

/// The sixteen automation slots of Zyn-Fusion: the master's
/// `AutomationMgr` slots, which the editor binds to parameters (MIDI
/// learn). A host's change goes to `automate.setSlot`, as in Zyn's plugin
/// (`setParameterValue`).
#[derive(Params)]
pub struct FerrozynParams {
    #[param(id = 1, name = "Slot 1", range = "linear(0, 1)", default = 0.5)]
    pub slot1: FloatParam,
    #[param(id = 2, name = "Slot 2", range = "linear(0, 1)", default = 0.5)]
    pub slot2: FloatParam,
    #[param(id = 3, name = "Slot 3", range = "linear(0, 1)", default = 0.5)]
    pub slot3: FloatParam,
    #[param(id = 4, name = "Slot 4", range = "linear(0, 1)", default = 0.5)]
    pub slot4: FloatParam,
    #[param(id = 5, name = "Slot 5", range = "linear(0, 1)", default = 0.5)]
    pub slot5: FloatParam,
    #[param(id = 6, name = "Slot 6", range = "linear(0, 1)", default = 0.5)]
    pub slot6: FloatParam,
    #[param(id = 7, name = "Slot 7", range = "linear(0, 1)", default = 0.5)]
    pub slot7: FloatParam,
    #[param(id = 8, name = "Slot 8", range = "linear(0, 1)", default = 0.5)]
    pub slot8: FloatParam,
    #[param(id = 9, name = "Slot 9", range = "linear(0, 1)", default = 0.5)]
    pub slot9: FloatParam,
    #[param(id = 10, name = "Slot 10", range = "linear(0, 1)", default = 0.5)]
    pub slot10: FloatParam,
    #[param(id = 11, name = "Slot 11", range = "linear(0, 1)", default = 0.5)]
    pub slot11: FloatParam,
    #[param(id = 12, name = "Slot 12", range = "linear(0, 1)", default = 0.5)]
    pub slot12: FloatParam,
    #[param(id = 13, name = "Slot 13", range = "linear(0, 1)", default = 0.5)]
    pub slot13: FloatParam,
    #[param(id = 14, name = "Slot 14", range = "linear(0, 1)", default = 0.5)]
    pub slot14: FloatParam,
    #[param(id = 15, name = "Slot 15", range = "linear(0, 1)", default = 0.5)]
    pub slot15: FloatParam,
    #[param(id = 16, name = "Slot 16", range = "linear(0, 1)", default = 0.5)]
    pub slot16: FloatParam,

    #[skip]
    pub shared: Arc<Shared>,
}

pub struct Ferrozyn;

/// Scratch for one stretch of output; longer host blocks are done in pieces.
const SCRATCH: usize = 4096;

pub struct DspState {
    left: Vec<f32>,
    right: Vec<f32>,
    /// The slot values last handed to the engine. A slot is written only
    /// when the host changes it, so a loaded project keeps its sound until
    /// a slot actually moves.
    slots: [f32; 16],
    /// The engine's slot values as last seen, and the master they were read
    /// from: a slot the engine moved on its own (a bound or learned MIDI
    /// controller) is reported to the host.
    engine_slots: [f32; 16],
    generation: Option<u32>,
}

impl FerrozynParams {
    fn slots(&self) -> [&FloatParam; 16] {
        [
            &self.slot1,
            &self.slot2,
            &self.slot3,
            &self.slot4,
            &self.slot5,
            &self.slot6,
            &self.slot7,
            &self.slot8,
            &self.slot9,
            &self.slot10,
            &self.slot11,
            &self.slot12,
            &self.slot13,
            &self.slot14,
            &self.slot15,
            &self.slot16,
        ]
    }
}

#[allow(clippy::cast_possible_truncation)]
fn slot_value(p: &FloatParam) -> f32 {
    p.effective_target() as f32
}

impl PluginLogic for Ferrozyn {
    type Params = FerrozynParams;
    type DspState = DspState;

    fn info() -> PluginInfo {
        let mut info = PluginInfo::new(
            "Ferrozyn",
            "Ravetracer",
            env!("CARGO_PKG_VERSION"),
            "ferrozyn",
        );
        info.clap_id = "de.ravetracer.ferrozyn";
        info.vst3_id = "de.ravetracer.ferrozyn";
        info.url = "https://github.com/Ravetracer/audio-plugins";
        info.category = PluginCategory::Instrument;
        info.accepts_midi_in = true;
        info.midi_input_dialect = aura::MidiDialect::Midi1;
        info
    }

    fn bus_layouts() -> Vec<BusLayout> {
        vec![BusLayout::output_only(ChannelConfig::Stereo)]
    }

    fn init(params: &Self::Params, sample_rate: f64) -> Self::DspState {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        params.shared.activate(sample_rate.round() as u32);
        DspState {
            left: vec![0.0; SCRATCH],
            right: vec![0.0; SCRATCH],
            slots: params.slots().map(slot_value),
            engine_slots: [0.0; 16],
            generation: None,
        }
    }

    fn reset(_state: &mut Self::DspState, params: &Self::Params, _config: &AudioConfig) {
        // CLAP may call this on the audio thread: no rebuild here, only
        // what Zyn's panic does.
        let _audio = rtalloc::AudioScope::enter();
        if let Some(mut g) = params.shared.try_master()
            && let Some(m) = g.as_deref_mut()
        {
            m.shut_up();
        }
    }

    fn process(
        state: &mut Self::DspState,
        params: &Self::Params,
        buffer: &mut AudioBuffer<'_, f32>,
        context: &mut ProcessContext,
    ) -> ProcessStatus {
        let _audio = rtalloc::AudioScope::enter();
        let n = buffer.num_samples();
        let guard = params.shared.try_master();
        let Some(mut guard) = guard else {
            silence(buffer);
            return ProcessStatus::Continue;
        };
        let Some(master) = guard.as_deref_mut() else {
            silence(buffer);
            return ProcessStatus::Continue;
        };

        // Parts the loader has finished (program change) go in first, then
        // the editor's edits.
        params.shared.programs.apply(master);
        params.shared.link.service(master, &params.shared.programs);
        params.shared.link.blocks.fetch_add(1, std::sync::atomic::Ordering::Relaxed);

        // AURA splits the host block at parameter events, so a change lands
        // at its own frame.
        for (i, p) in params.slots().into_iter().enumerate() {
            let v = slot_value(p);
            if v.to_bits() != state.slots[i].to_bits() {
                state.slots[i] = v;
                #[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
                master.automate_set_slot(i as i32, v);
            }
        }

        let host = midi::host_time(context.transport.as_ref(), n);
        let mut done = 0usize;
        for ev in context.midi.iter() {
            let at = (ev.sample_offset as usize).min(n);
            if at > done {
                render(master, state, buffer, done, at, None);
                done = at;
            }
            midi::dispatch(master, &params.shared.programs, &ev.message);
        }
        render(master, state, buffer, done, n, host.as_ref());
        report_slots(state, params, master, context);
        meter(&params.shared.link, buffer);
        params.shared.link.meter_vu(master);
        params.shared.link.watch_out(master);
        ProcessStatus::Continue
    }

    fn editor(params: Arc<Self::Params>) -> Option<Box<dyn Editor>> {
        editor::create(&params)
    }

    fn save_state_with_context(params: &Self::Params, _context: StateContext) -> Vec<u8> {
        state::save(params)
    }

    fn load_state_with_context(params: &Self::Params, _context: StateContext, blob: &[u8]) -> bool {
        state::load(params, blob)
    }
}

/// Zyn-Fusion shows a slot that a MIDI controller moved; here the host does,
/// through the slot parameter. A new master (project load, activation) only
/// resyncs: its values are the project's, not a move.
fn report_slots(
    state: &mut DspState,
    params: &FerrozynParams,
    master: &ferrozyn_engine::misc::master::Master,
    context: &mut ProcessContext,
) {
    let generation = params.shared.generation();
    let fresh = state.generation != Some(generation);
    state.generation = Some(generation);
    let mut moved = false;
    for (i, p) in params.slots().into_iter().enumerate() {
        #[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
        let v = master.automate.get_slot(i as i32);
        if fresh || v.to_bits() == state.engine_slots[i].to_bits() {
            state.engine_slots[i] = v;
            continue;
        }
        state.engine_slots[i] = v;
        if v.to_bits() != state.slots[i].to_bits() {
            p.set_value(f64::from(v));
            state.slots[i] = slot_value(p);
            moved = true;
        }
    }
    if moved {
        context.request_param_rescan();
    }
}

/// The output's RMS for the editor's meter.
fn meter(link: &link::Link, buffer: &mut AudioBuffer<'_, f32>) {
    fn peak(x: &[f32]) -> f32 {
        if x.is_empty() {
            return 0.0;
        }
        #[allow(clippy::cast_precision_loss)]
        let n = x.len() as f32;
        (x.iter().map(|v| v * v).sum::<f32>() / n).sqrt()
    }
    match buffer.num_outputs() {
        0 => {}
        1 => {
            let p = peak(buffer.output(0));
            link.meter(p, p);
        }
        _ => {
            let l = peak(buffer.output(0));
            let r = peak(buffer.output(1));
            link.meter(l, r);
        }
    }
}

fn silence(buffer: &mut AudioBuffer<'_, f32>) {
    for c in 0..buffer.num_outputs() {
        buffer.output(c).fill(0.0);
    }
}

/// Frames `from..to` of the host block through `GetAudioOutSamples`. The host
/// time goes with the last stretch only, as in Zyn's plugin.
fn render(
    master: &mut ferrozyn_engine::misc::master::Master,
    state: &mut DspState,
    buffer: &mut AudioBuffer<'_, f32>,
    from: usize,
    to: usize,
    host: Option<&ferrozyn_engine::misc::master::HostTime>,
) {
    let mut pos = from;
    while pos < to {
        let len = (to - pos).min(SCRATCH);
        let last = pos + len == to;
        let (l, r) = (&mut state.left[..len], &mut state.right[..len]);
        master.get_audio_out_samples(l, r, if last { host } else { None });
        match buffer.num_outputs() {
            0 => {}
            1 => {
                for (o, (a, b)) in buffer.output(0)[pos..pos + len]
                    .iter_mut()
                    .zip(l.iter().zip(r.iter()))
                {
                    *o = 0.5 * (a + b);
                }
            }
            outs => {
                buffer.output(0)[pos..pos + len].copy_from_slice(l);
                buffer.output(1)[pos..pos + len].copy_from_slice(r);
                for c in 2..outs {
                    buffer.output(c)[pos..pos + len].fill(0.0);
                }
            }
        }
        pos += len;
    }
}

aura::export!(Ferrozyn);
#[cfg(feature = "vst3")]
aura::export_vst3!(Ferrozyn);

/// The VST3 module entry points on macOS. AURA (up to 0.17.1) exports them as
/// `BundleEntry`/`BundleExit`, but the VST3 SDK's module loader, which
/// most hosts use, looks up `bundleEntry`/`bundleExit` and refuses a bundle
/// without them. Nothing is set up per bundle, so both only report success,
/// as AURA's do.
#[cfg(all(feature = "vst3", target_os = "macos"))]
mod macos_vst3_entry {
    #[allow(non_snake_case)]
    #[unsafe(no_mangle)]
    pub extern "C" fn bundleEntry(_bundle_ref: *mut core::ffi::c_void) -> bool {
        true
    }

    #[allow(non_snake_case)]
    #[unsafe(no_mangle)]
    pub extern "C" fn bundleExit() -> bool {
        true
    }
}
