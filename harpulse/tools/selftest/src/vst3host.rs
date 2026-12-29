//! The VST3 side: a host just large enough to play the plugin and to show its
//! editor. One library holds both formats, so the VST3 is held to what the CLAP
//! does: the same notes at the same places.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use clap_sys::factory::plugin_factory::clap_plugin_factory;
use vst3::Steinberg::Vst::BusDirections_::{kInput, kOutput};
use vst3::Steinberg::Vst::Event_::EventTypes_;
use vst3::Steinberg::Vst::MediaTypes_::{kAudio, kEvent};
use vst3::Steinberg::Vst::ParameterInfo_::ParameterFlags_::{kCanAutomate, kIsHidden};
use vst3::Steinberg::Vst::ProcessContext_::StatesAndFlags_::{
    kBarPositionValid, kPlaying, kProjectTimeMusicValid, kTempoValid, kTimeSigValid,
};
use vst3::Steinberg::Vst::{
    AudioBusBuffers, Event, IAudioProcessor, IAudioProcessorTrait, IComponent, IComponentHandler, IComponentHandlerTrait,
    IComponentTrait, IComponent_iid, IEditController, IEditControllerTrait, IEventList, IEventListTrait, NoteOffEvent,
    NoteOnEvent, ParamID, ParamValue, ParameterInfo, ProcessContext, ProcessData, ProcessSetup,
    SymbolicSampleSizes_::kSample32,
};
use vst3::Steinberg::{
    IBStream, IBStreamTrait, IPlugFrame, IPlugFrameTrait, IPlugView, IPlugViewTrait, IPluginBaseTrait, IPluginFactory,
    IPluginFactory2, IPluginFactory2Trait, IPluginFactoryTrait, PClassInfo2, ViewRect, int32, int64, kNotImplemented,
    kResultOk, tresult,
};
use vst3::{Class, ComPtr, ComRef, ComWrapper};

use crate::gui::{Embedded, Options};
use crate::{TAIL, In, Plugin, RATE, RESIZE, Session, check, fail, hanging};

type Midi = (u64, [u8; 3]);

// ---- what the host gives the plugin -----------------------------------------

#[derive(Default)]
struct Stream(RefCell<(Vec<u8>, usize)>);
impl Class for Stream {
    type Interfaces = (IBStream,);
}
impl IBStreamTrait for Stream {
    unsafe fn read(&self, to: *mut c_void, n: int32, got: *mut int32) -> tresult {
        let mut s = self.0.borrow_mut();
        // In small pieces, as some hosts do.
        let n = (n.max(0) as usize).min(s.0.len() - s.1).min(1000);
        unsafe {
            ptr::copy_nonoverlapping(s.0.as_ptr().add(s.1), to.cast(), n);
            if !got.is_null() {
                *got = n as int32;
            }
        }
        s.1 += n;
        kResultOk
    }
    unsafe fn write(&self, from: *mut c_void, n: int32, put: *mut int32) -> tresult {
        self.0.borrow_mut().0.extend_from_slice(unsafe { std::slice::from_raw_parts(from.cast(), n as usize) });
        if !put.is_null() {
            unsafe { *put = n };
        }
        kResultOk
    }
    unsafe fn seek(&self, _: int64, _: int32, _: *mut int64) -> tresult {
        kNotImplemented
    }
    unsafe fn tell(&self, _: *mut int64) -> tresult {
        kNotImplemented
    }
}

#[derive(Default)]
struct Events(RefCell<Vec<Event>>);
impl Class for Events {
    type Interfaces = (IEventList,);
}
impl IEventListTrait for Events {
    unsafe fn getEventCount(&self) -> int32 {
        self.0.borrow().len() as int32
    }
    unsafe fn getEvent(&self, i: int32, e: *mut Event) -> tresult {
        unsafe { *e = self.0.borrow()[i as usize] };
        kResultOk
    }
    unsafe fn addEvent(&self, e: *mut Event) -> tresult {
        self.0.borrow_mut().push(unsafe { *e });
        kResultOk
    }
}

static BEGUN: AtomicU32 = AtomicU32::new(0);
static EDITS: AtomicU32 = AtomicU32::new(0);
static ENDED: AtomicU32 = AtomicU32::new(0);
static RESTARTS: AtomicU32 = AtomicU32::new(0);

/// Fails when the plugin calls from a thread it must not call from.
struct Main(std::thread::ThreadId);
impl Main {
    fn check(&self, what: &str) {
        check!(std::thread::current().id() == self.0, "{what} was not called on the main thread");
    }
}

struct Handler(Main);
impl Class for Handler {
    type Interfaces = (IComponentHandler,);
}
impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, _: ParamID) -> tresult {
        self.0.check("beginEdit");
        BEGUN.fetch_add(1, Relaxed);
        kResultOk
    }
    unsafe fn performEdit(&self, _: ParamID, _: ParamValue) -> tresult {
        self.0.check("performEdit");
        EDITS.fetch_add(1, Relaxed);
        kResultOk
    }
    unsafe fn endEdit(&self, _: ParamID) -> tresult {
        self.0.check("endEdit");
        ENDED.fetch_add(1, Relaxed);
        kResultOk
    }
    unsafe fn restartComponent(&self, _: int32) -> tresult {
        self.0.check("restartComponent");
        RESTARTS.fetch_add(1, Relaxed);
        kResultOk
    }
}

#[cfg(target_os = "linux")]
mod run_loop {
    use super::*;
    pub use vst3::Steinberg::Linux::{
        FileDescriptor, IEventHandler, IRunLoop, IRunLoopTrait, ITimerHandler, ITimerHandlerTrait,
    };

    pub struct Frame {
        pub main: Main,
        pub timers: RefCell<Vec<ComPtr<ITimerHandler>>>,
    }
    impl Class for Frame {
        type Interfaces = (IPlugFrame, IRunLoop);
    }
    impl IRunLoopTrait for Frame {
        unsafe fn registerEventHandler(&self, _: *mut IEventHandler, _: FileDescriptor) -> tresult {
            kNotImplemented
        }
        unsafe fn unregisterEventHandler(&self, _: *mut IEventHandler) -> tresult {
            kNotImplemented
        }
        unsafe fn registerTimer(&self, t: *mut ITimerHandler, _: u64) -> tresult {
            let t = unsafe { ComRef::from_raw(t) }.unwrap().to_com_ptr();
            self.timers.borrow_mut().push(t);
            kResultOk
        }
        unsafe fn unregisterTimer(&self, t: *mut ITimerHandler) -> tresult {
            self.timers.borrow_mut().retain(|x| x.as_ptr() != t);
            kResultOk
        }
    }
    impl Frame {
        pub fn new() -> Self {
            Self { main: Main(std::thread::current().id()), timers: RefCell::default() }
        }
        pub fn tick(&self) {
            let list = self.timers.borrow().clone();
            for t in list {
                unsafe { t.onTimer() };
            }
        }
    }
}
#[cfg(target_os = "linux")]
use run_loop::Frame;

#[cfg(not(target_os = "linux"))]
struct Frame {
    main: Main,
}
#[cfg(not(target_os = "linux"))]
impl Class for Frame {
    type Interfaces = (IPlugFrame,);
}
#[cfg(not(target_os = "linux"))]
impl Frame {
    fn new() -> Self {
        Self { main: Main(std::thread::current().id()) }
    }
    fn tick(&self) {}
}

impl IPlugFrameTrait for Frame {
    unsafe fn resizeView(&self, view: *mut IPlugView, r: *mut ViewRect) -> tresult {
        self.main.check("resizeView");
        let r = unsafe { &mut *r };
        // As hosts do: the window first, the view at once. The view is told here,
        // before this returns, which must not lock anything up.
        RESIZE.store(u64::from((r.right - r.left) as u32) << 32 | u64::from((r.bottom - r.top) as u32), Relaxed);
        unsafe { ComRef::from_raw(view).unwrap().onSize(r) }
    }
}

// ---- the plugin ---------------------------------------------------------------

struct Vst3 {
    component: ComPtr<IComponent>,
    processor: ComPtr<IAudioProcessor>,
    controller: ComPtr<IEditController>,
    handler: ComWrapper<Handler>,
}

fn ok(result: tresult, what: &str) {
    check!(result == kResultOk, "{what} returned {result}");
}

fn factory(lib: &libloading::Library) -> ComPtr<IPluginFactory> {
    type Enter = unsafe extern "system" fn(*mut c_void) -> bool;
    let name: &[u8] = if cfg!(windows) {
        b"InitDll\0"
    } else if cfg!(target_os = "macos") {
        b"bundleEntry\0"
    } else {
        b"ModuleEntry\0"
    };
    unsafe {
        // InitDll takes nothing; an argument too many does no harm.
        let enter = lib.get::<Enter>(name).unwrap_or_else(|e| fail(&e.to_string()));
        check!(enter(ptr::null_mut()), "the module's entry failed");
        let get = lib
            .get::<unsafe extern "system" fn() -> *mut IPluginFactory>(b"GetPluginFactory\0")
            .unwrap_or_else(|e| fail(&e.to_string()));
        ComPtr::from_raw(get()).unwrap_or_else(|| fail("no VST3 factory"))
    }
}

impl Vst3 {
    fn new(f: &ComPtr<IPluginFactory>) -> Self {
        unsafe {
            let mut info: vst3::Steinberg::PClassInfo = std::mem::zeroed();
            ok(f.getClassInfo(0, &raw mut info), "getClassInfo");
            let mut p: *mut c_void = ptr::null_mut();
            ok(f.createInstance(info.cid.as_ptr().cast(), IComponent_iid.as_ptr().cast(), &raw mut p), "createInstance");
            let component = ComPtr::from_raw(p.cast::<IComponent>()).unwrap();
            ok(component.initialize(ptr::null_mut()), "initialize");
            let processor = component.cast().unwrap_or_else(|| fail("no IAudioProcessor"));
            let controller: ComPtr<IEditController> = component.cast().unwrap_or_else(|| fail("no IEditController"));
            let handler = ComWrapper::new(Handler(Main(std::thread::current().id())));
            controller.setComponentHandler(handler.to_com_ptr().unwrap().as_ptr());
            Self { component, processor, controller, handler }
        }
    }

    fn load(&self, data: &[u8]) {
        let s = ComWrapper::new(Stream(RefCell::new((data.to_vec(), 0))));
        ok(unsafe { self.component.setState(s.to_com_ptr().unwrap().as_ptr()) }, "setState");
    }

    fn save(&self) -> Vec<u8> {
        let s = ComWrapper::new(Stream::default());
        ok(unsafe { self.component.getState(s.to_com_ptr().unwrap().as_ptr()) }, "getState");
        s.0.borrow().0.clone()
    }

    fn activate(&self) {
        let mut setup = ProcessSetup {
            processMode: 0,
            symbolicSampleSize: kSample32 as int32,
            maxSamplesPerBlock: 4096,
            sampleRate: RATE,
        };
        unsafe {
            ok(self.processor.setupProcessing(&raw mut setup), "setupProcessing");
            for dir in [kInput, kOutput] {
                self.component.activateBus(kEvent as i32, dir as i32, 0, 1);
            }
            self.component.activateBus(kAudio as i32, kOutput as i32, 0, 1);
            ok(self.component.setActive(1), "setActive");
            self.processor.setProcessing(1);
        }
    }

    fn block(&self, frames: usize, playing: bool, beat: f64, midi: &[(u32, [u8; 3])]) -> Vec<(u32, [u8; 3])> {
        let mut audio = [vec![1.0f32; frames], vec![1.0f32; frames]];
        let mut ptrs = audio.each_mut().map(|c| c.as_mut_ptr());
        let list = midi.iter().map(|(t, m)| {
            let mut e: Event = unsafe { std::mem::zeroed() };
            e.sampleOffset = *t as int32;
            let (channel, pitch, velocity) = (i16::from(m[0] & 15), i16::from(m[1]), f32::from(m[2]) / 127.0);
            if m[0] & 0xF0 == 0x90 {
                e.r#type = EventTypes_::kNoteOnEvent as u16;
                e.__field0.noteOn = NoteOnEvent { channel, pitch, tuning: 0.0, velocity, length: 0, noteId: -1 };
            } else {
                e.r#type = EventTypes_::kNoteOffEvent as u16;
                e.__field0.noteOff = NoteOffEvent { channel, pitch, velocity, noteId: -1, tuning: 0.0 };
            }
            e
        });
        let input = ComWrapper::new(Events(RefCell::new(list.collect())));
        let output = ComWrapper::new(Events::default());
        unsafe {
            let mut bus: AudioBusBuffers = std::mem::zeroed();
            bus.numChannels = 2;
            bus.__field0.channelBuffers32 = ptrs.as_mut_ptr();
            let mut context: ProcessContext = std::mem::zeroed();
            context.state = (kTempoValid | kProjectTimeMusicValid | kTimeSigValid | kBarPositionValid) as u32
                | if playing { kPlaying as u32 } else { 0 };
            context.sampleRate = RATE;
            context.tempo = 120.0;
            context.projectTimeMusic = beat;
            context.barPositionMusic = (beat / 4.0).floor() * 4.0;
            context.timeSigNumerator = 4;
            context.timeSigDenominator = 4;
            let (i, o) = (input.to_com_ptr::<IEventList>().unwrap(), output.to_com_ptr::<IEventList>().unwrap());
            let mut data: ProcessData = std::mem::zeroed();
            data.symbolicSampleSize = kSample32 as int32;
            data.numSamples = frames as int32;
            data.numOutputs = 1;
            data.outputs = &raw mut bus;
            data.inputEvents = i.as_ptr();
            data.outputEvents = o.as_ptr();
            data.processContext = &raw mut context;
            ok(self.processor.process(&raw mut data), "process");
        }
        check!(audio.iter().flatten().all(|v| *v == 0.0), "the VST3 is not silent");
        output
            .0
            .borrow()
            .iter()
            .map(|e| {
                let (status, channel, pitch, velocity) = unsafe {
                    if u32::from(e.r#type) == EventTypes_::kNoteOnEvent as u32 {
                        let n = e.__field0.noteOn;
                        (0x90, n.channel, n.pitch, n.velocity)
                    } else {
                        let n = e.__field0.noteOff;
                        (0x80, n.channel, n.pitch, n.velocity)
                    }
                };
                (e.sampleOffset as u32, [status | channel as u8, pitch as u8, (velocity * 127.0).round() as u8])
            })
            .collect()
    }

    /// `frames` from the start of the song, then [`TAIL`] with it stopped.
    fn run(&self, frames: usize, size: usize, chord: &[u8]) -> Vec<Midi> {
        let (mut at, mut got) = (0usize, Vec::new());
        while at < frames + TAIL {
            let (playing, half) = (at < frames, if at < frames { frames } else { frames + TAIL });
            let n = size.min(half - at);
            let keys = |status, v| chord.iter().map(|k| (0, [status, *k, v])).collect::<Vec<_>>();
            let midi = match at {
                0 => keys(0x90, 90),
                a if a == frames => keys(0x80, 0),
                _ => Vec::new(),
            };
            let beat = at.min(frames) as f64 / RATE * 2.0;
            got.extend(self.block(n, playing, beat, &midi).into_iter().map(|(t, m)| (at as u64 + u64::from(t), m)));
            at += n;
        }
        got
    }
}

impl Drop for Vst3 {
    fn drop(&mut self) {
        unsafe {
            self.processor.setProcessing(0);
            self.component.setActive(0);
            self.controller.setComponentHandler(ptr::null_mut());
            self.component.terminate();
        }
        let _ = &self.handler;
    }
}

fn text(chars: &[std::ffi::c_char]) -> String {
    chars.iter().take_while(|c| **c != 0).map(|c| char::from(*c as u8)).collect()
}

// ---- the tests ------------------------------------------------------------------

pub fn tests(lib: &libloading::Library, clap: &clap_plugin_factory, presets: &str) {
    let f = factory(lib);
    unsafe {
        check!(f.countClasses() == 1, "{} classes", f.countClasses());
        let f2 = f.cast::<IPluginFactory2>().unwrap_or_else(|| fail("no IPluginFactory2"));
        let mut info: PClassInfo2 = std::mem::zeroed();
        ok(f2.getClassInfo2(0, &raw mut info), "getClassInfo2");
        let id: String = info.cid.iter().map(|b| format!("{:02X}", *b as u8)).collect();
        let sub = text(&info.subCategories);
        check!(sub == "Instrument", "sub-categories {sub}");
        println!("ok   {} {}, class {id}, {sub}", text(&info.name), text(&info.version));
    }

    let v = Vst3::new(&f);
    unsafe {
        let n = |kind: u32, dir: u32| v.component.getBusCount(kind as i32, dir as i32);
        let buses = [(kEvent, kInput), (kEvent, kOutput), (kAudio, kInput), (kAudio, kOutput)].map(|(k, d)| n(k as u32, d as u32));
        check!(buses == [1, 1, 0, 1], "event in, out, audio in, out: {buses:?}");
        println!("ok   buses: events in and out, audio out");

        let p = Plugin::new(clap);
        let mut ids = HashSet::new();
        for i in 0..v.controller.getParameterCount() {
            let mut info: ParameterInfo = std::mem::zeroed();
            ok(v.controller.getParameterInfo(i, &raw mut info), "getParameterInfo");
            check!(ids.insert(info.id), "parameter {} twice", info.id);
            check!(
                info.flags & (kCanAutomate | kIsHidden) as i32 != 0,
                "parameter {} cannot be automated",
                info.id
            );
            let now = v.controller.normalizedParamToPlain(info.id, v.controller.getParamNormalized(info.id));
            check!((now - p.param(info.id)).abs() < 1e-4, "parameter {}: {now}, not {}", info.id, p.param(info.id));
        }
        println!("ok   {} parameters as in the CLAP", ids.len());
    }

    let mut files: Vec<_> = std::fs::read_dir(presets).unwrap_or_else(|e| fail(&format!("{presets}: {e}"))).flatten().collect();
    files.sort_by_key(std::fs::DirEntry::path);
    let (mut same, mut by_chance, mut events) = (0, 0, 0);
    for file in &files {
        let name = file.file_name().to_string_lossy().into_owned();
        let data = std::fs::read(file.path()).unwrap();
        // Four bars, with a chord held for those that wait for one.
        let (frames, size) = (RATE as usize * 8, 480);
        let reference = || {
            let p = Plugin::new(clap);
            p.load(&String::from_utf8_lossy(&data));
            let chord: &[u8] = if p.param(24) > 0.5 { &[57, 60, 64] } else { &[] };
            let mut s = Session::new(&p, size);
            s.run(frames, &chord.iter().map(|k| (0, In::Midi([0x90, *k, 90]))).collect::<Vec<_>>());
            s.playing = false;
            s.run(TAIL, &chord.iter().map(|k| (0, In::Midi([0x80, *k, 0]))).collect::<Vec<_>>());
            (s.take(), chord)
        };
        let ((a, chord), (again, _)) = (reference(), reference());
        let v = Vst3::new(&f);
        v.load(&data);
        v.activate();
        let b = v.run(frames, size, chord);
        check!(!b.is_empty() && hanging(&b).is_empty(), "{name}: {} events, hanging {:?}", b.len(), hanging(&b));
        if a == again {
            check!(a.len() == b.len(), "{name}: {} events, not {}", b.len(), a.len());
            // CLAP counts beats in fixed point, VST3 does not: a frame is fair, and
            // with it the order of notes that share one. How a key was let go is
            // said by neither.
            let mut left = b.clone();
            for x in &a {
                let at = left.iter().position(|y| {
                    x.0.abs_diff(y.0) <= 1 && x.1[..2] == y.1[..2] && (x.1[2] == y.1[2] || x.1[0] & 0xF0 == 0x80)
                });
                check!(at.is_some(), "{name}: {x:?} is missing");
                left.remove(at.unwrap());
            }
            same += 1;
            events += b.len();
        } else {
            by_chance += 1;
        }

        let saved = v.save();
        let w = Vst3::new(&f);
        w.load(&saved);
        check!(w.save() == saved, "{name}: the state does not survive");
    }
    check!(same > 0, "nothing to compare in {presets}");
    println!("ok   {same} presets play as in the CLAP ({events} events); {by_chance} use chance, none hang");
    println!("ok   state");
}

// ---- the editor -------------------------------------------------------------------

struct Editor {
    v: Vst3,
    view: ComPtr<IPlugView>,
    frame: ComWrapper<Frame>,
}

impl Embedded for Editor {
    fn size(&self) -> (u32, u32) {
        let mut r = ViewRect { left: 0, top: 0, right: 0, bottom: 0 };
        ok(unsafe { self.view.getSize(&raw mut r) }, "getSize");
        ((r.right - r.left) as u32, (r.bottom - r.top) as u32)
    }
    fn attach(&self, parent: usize) {
        let kind = if cfg!(windows) {
            c"HWND"
        } else if cfg!(target_os = "macos") {
            c"NSView"
        } else {
            c"X11EmbedWindowID"
        };
        unsafe {
            ok(self.view.isPlatformTypeSupported(kind.as_ptr()), "isPlatformTypeSupported");
            ok(self.view.setFrame(self.frame.to_com_ptr().unwrap().as_ptr()), "setFrame");
            ok(self.view.attached(parent as *mut c_void, kind.as_ptr()), "attached");
        }
    }
    fn set_size(&self, w: u32, h: u32) {
        let mut r = ViewRect { left: 0, top: 0, right: w as i32, bottom: h as i32 };
        unsafe { self.view.onSize(&raw mut r) };
    }
    fn main_thread(&self) {
        self.frame.tick();
    }
    fn close(&self) {
        unsafe {
            ok(self.view.removed(), "removed");
            self.view.setFrame(ptr::null_mut());
        }
    }
    fn play(&self, frames: usize, playing: bool, beat: f64) {
        self.v.block(frames, playing, beat, &[]);
    }
}

pub fn gui(lib: &libloading::Library, args: &[String]) {
    let options = Options::new(args);
    let f = factory(lib);
    let v = Vst3::new(&f);
    if let Some(s) = options.read_state() {
        v.load(&s);
    }
    v.activate();
    let view = unsafe { ComPtr::from_raw(v.controller.createView(c"editor".as_ptr())) };
    let e = Editor { v, view: view.unwrap_or_else(|| fail("no view")), frame: ComWrapper::new(Frame::new()) };
    crate::gui::run(&e, &options);
    options.write_state(&e.v.save());
    let n = |a: &AtomicU32| a.load(Relaxed);
    check!(n(&BEGUN) == n(&ENDED), "{} gestures begun, {} ended", n(&BEGUN), n(&ENDED));
    println!("host heard {} gestures, {} edits, {} rescans", n(&BEGUN), n(&EDITS), n(&RESTARTS));
}
