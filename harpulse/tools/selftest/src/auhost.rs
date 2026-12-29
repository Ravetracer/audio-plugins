//! The Audio Unit side, macOS only: a host as Logic Pro is one, just large enough to
//! play the installed component and to show its editor. The component wraps the CLAP
//! inside it, so it is held to what the CLAP does: the same notes at the same places.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr;

use block2::RcBlock;
use clap_sys::factory::plugin_factory::clap_plugin_factory;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{Message, msg_send};
use objc2_app_kit::NSView;
use objc2_foundation::{
    NSBundle, NSData, NSDate, NSDictionary, NSMutableDictionary, NSRunLoop, NSSize, NSString, NSURL, ns_string,
};

use crate::gui::{Embedded, Options};
use crate::{TAIL, In, Plugin, RATE, Session, check, fail, hanging, visible};

type Midi = (u64, [u8; 3]);
type Unit = *mut c_void;

// ---- the parts of AudioToolbox used here ------------------------------------------

#[repr(C)]
struct Description {
    kind: u32,
    sub: u32,
    maker: u32,
    flags: u32,
    mask: u32,
}

#[repr(C)]
struct TimeStamp {
    sample: f64,
    host: u64,
    rate: f64,
    word_clock: u64,
    smpte: [u64; 3],
    flags: u32,
    reserved: u32,
}

#[repr(C)]
struct Buffer {
    channels: u32,
    size: u32,
    data: *mut c_void,
}

#[repr(C)]
struct Buffers {
    count: u32,
    list: [Buffer; 2],
}

#[repr(C)]
struct HostCallbacks {
    host: *const Transport,
    beat: extern "C-unwind" fn(*const Transport, *mut f64, *mut f64) -> i32,
    bar: extern "C-unwind" fn(*const Transport, *mut u32, *mut f32, *mut u32, *mut f64) -> i32,
    state: extern "C-unwind" fn(*const Transport, *mut u8, *mut u8, *mut f64, *mut u8, *mut f64, *mut f64) -> i32,
    state2: extern "C-unwind" fn(*const Transport, *mut u8, *mut u8, *mut u8, *mut f64, *mut u8, *mut f64, *mut f64) -> i32,
}

#[repr(C)]
struct MidiCallback {
    call: extern "C-unwind" fn(*const Heard, *const TimeStamp, u32, *const u8) -> i32,
    heard: *const Heard,
}

#[repr(C)]
struct ViewInfo {
    bundle: *mut NSURL,
    class: *mut NSString,
}

const CLASS_INFO: u32 = 0;
const PARAMETERS: u32 = 3;
const MAX_FRAMES: u32 = 14;
const HOST_CALLBACKS: u32 = 27;
const COCOA_UI: u32 = 31;
const MIDI_OUT_NAMES: u32 = 47;
const MIDI_OUT: u32 = 48;
const MIDI_OUT_EVENTS: u32 = 63;
const HOST_PROTOCOL: u32 = 65;

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C-unwind" {
    fn AudioComponentFindNext(after: *mut c_void, what: *const Description) -> *mut c_void;
    fn AudioComponentInstanceNew(component: *mut c_void, unit: *mut Unit) -> i32;
    fn AudioComponentInstanceDispose(unit: Unit) -> i32;
    fn AudioUnitInitialize(unit: Unit) -> i32;
    fn AudioUnitUninitialize(unit: Unit) -> i32;
    fn AudioUnitSetProperty(unit: Unit, id: u32, scope: u32, element: u32, data: *const c_void, size: u32) -> i32;
    fn AudioUnitGetProperty(unit: Unit, id: u32, scope: u32, element: u32, data: *mut c_void, size: *mut u32) -> i32;
    fn AudioUnitGetPropertyInfo(unit: Unit, id: u32, scope: u32, element: u32, size: *mut u32, writable: *mut u8) -> i32;
    fn AudioUnitGetParameter(unit: Unit, id: u32, scope: u32, element: u32, value: *mut f32) -> i32;
    fn AudioUnitRender(unit: Unit, flags: *mut u32, at: *const TimeStamp, bus: u32, frames: u32, to: *mut Buffers) -> i32;
    fn MusicDeviceMIDIEvent(unit: Unit, status: u32, data1: u32, data2: u32, offset: u32) -> i32;
}

fn ok(result: i32, what: &str) {
    check!(result == 0, "{what} returned {result}");
}

// ---- what the host gives the plugin -------------------------------------------------

#[derive(Default)]
struct Transport {
    playing: Cell<bool>,
    beat: Cell<f64>,
}

fn put<T>(to: *mut T, value: T) {
    if !to.is_null() {
        unsafe { to.write(value) };
    }
}

extern "C-unwind" fn beat(t: *const Transport, beat: *mut f64, tempo: *mut f64) -> i32 {
    put(beat, unsafe { &*t }.beat.get());
    put(tempo, 120.0);
    0
}
extern "C-unwind" fn bar(t: *const Transport, next: *mut u32, num: *mut f32, denom: *mut u32, down: *mut f64) -> i32 {
    put(next, 0);
    put(num, 4.0);
    put(denom, 4);
    put(down, (unsafe { &*t }.beat.get() / 4.0).floor() * 4.0);
    0
}
extern "C-unwind" fn transport(
    t: *const Transport, playing: *mut u8, changed: *mut u8, sample: *mut f64, cycling: *mut u8, start: *mut f64, end: *mut f64,
) -> i32 {
    transport2(t, playing, ptr::null_mut(), changed, sample, cycling, start, end)
}
#[allow(clippy::too_many_arguments)]
extern "C-unwind" fn transport2(
    t: *const Transport, playing: *mut u8, recording: *mut u8, changed: *mut u8, sample: *mut f64, cycling: *mut u8,
    start: *mut f64, end: *mut f64,
) -> i32 {
    let t = unsafe { &*t };
    put(playing, u8::from(t.playing.get()));
    put(recording, 0);
    put(changed, 0);
    put(sample, t.beat.get() / 2.0 * RATE);
    put(cycling, 0);
    put(start, 0.0);
    put(end, 0.0);
    0
}

/// What the plugin sent during a block: the packets' offsets and the messages.
type Heard = RefCell<Vec<(u64, [u8; 3])>>;

/// A `MIDIPacketList`: packed to four bytes, on Apple Silicon each packet aligned to them.
extern "C-unwind" fn midi_out(heard: *const Heard, _: *const TimeStamp, _: u32, list: *const u8) -> i32 {
    unsafe {
        let mut p = list.add(4);
        for _ in 0..list.cast::<u32>().read_unaligned() {
            let time = p.cast::<u64>().read_unaligned();
            let n = usize::from(p.add(8).cast::<u16>().read_unaligned());
            let data = std::slice::from_raw_parts(p.add(10), n);
            for m in data.chunks(3) {
                check!(m.len() == 3, "a packet of {n} bytes");
                (*heard).borrow_mut().push((time, [m[0], m[1], m[2]]));
            }
            p = p.add(10 + n);
            if cfg!(target_arch = "aarch64") {
                p = p.add(p.align_offset(4));
            }
        }
    }
    0
}

/// A `MIDIEventList`, what newer hosts take instead: words of Universal MIDI Packets.
unsafe fn read_events(heard: &Heard, list: *const u8) {
    unsafe {
        let mut p = list.add(8);
        for _ in 0..list.add(4).cast::<u32>().read_unaligned() {
            let time = p.cast::<u64>().read_unaligned();
            let n = p.add(8).cast::<u32>().read_unaligned() as usize;
            for i in 0..n {
                let w = p.add(12 + i * 4).cast::<u32>().read_unaligned().to_be_bytes();
                check!(w[0] >> 4 == 2, "a word of kind {}", w[0] >> 4);
                heard.borrow_mut().push((time, [w[1], w[2], w[3]]));
            }
            p = p.add(12 + n * 4);
        }
    }
}

// ---- the plugin -----------------------------------------------------------------------

struct Au {
    unit: Unit,
    transport: Box<Transport>,
    heard: Box<Heard>,
    frame: Cell<f64>,
    _block: Option<RcBlock<dyn Fn(i64, u8, *const u8) -> i32>>,
}

/// The installed component, named as `auval` does it but in one word: `type:subtype:maker`.
#[derive(Clone, Copy)]
struct Component(*mut c_void);

impl Component {
    fn find(name: &str) -> Self {
        let codes: Vec<u32> =
            name.split(':').filter_map(|c| c.as_bytes().try_into().ok().map(u32::from_be_bytes)).collect();
        let [kind, sub, maker] = codes[..] else { fail(&format!("{name} is not type:subtype:maker")) };
        let what = Description { kind, sub, maker, flags: 0, mask: 0 };
        let c = unsafe { AudioComponentFindNext(ptr::null_mut(), &raw const what) };
        check!(!c.is_null(), "the system knows no Audio Unit {name}");
        Self(c)
    }
}

impl Au {
    /// `events`: takes the notes as newer hosts do, as a list of Universal MIDI Packets.
    fn new(component: Component, events: bool) -> Self {
        let mut unit = ptr::null_mut();
        unsafe {
            ok(AudioComponentInstanceNew(component.0, &raw mut unit), "AudioComponentInstanceNew");
        }
        let (transport, heard) = (Box::<Transport>::default(), Box::<Heard>::default());
        let mut me = Self { unit, transport, heard, frame: Cell::new(0.0), _block: None };
        let calls = HostCallbacks { host: &raw const *me.transport, beat, bar, state: self::transport, state2: transport2 };
        me.set(HOST_CALLBACKS, &calls, "the host's callbacks");
        me.set(MAX_FRAMES, &4096u32, "the largest block");
        if events {
            me.set(HOST_PROTOCOL, &1i32, "the host's MIDI protocol");
            let heard = &raw const *me.heard;
            let block = RcBlock::new(move |_: i64, _: u8, list: *const u8| {
                unsafe { read_events(&*heard, list) };
                0
            });
            me.set(MIDI_OUT_EVENTS, &RcBlock::as_ptr(&block), "the MIDI event list block");
            me._block = Some(block);
        } else {
            me.set(MIDI_OUT, &MidiCallback { call: midi_out, heard: &raw const *me.heard }, "the MIDI callback");
        }
        me
    }

    fn set<T>(&self, id: u32, value: &T, what: &str) {
        let r = unsafe { AudioUnitSetProperty(self.unit, id, 0, 0, ptr::from_ref(value).cast(), size_of::<T>() as u32) };
        ok(r, what);
    }

    fn get<T>(&self, id: u32, what: &str) -> T {
        let mut v = std::mem::MaybeUninit::<T>::zeroed();
        let mut size = size_of::<T>() as u32;
        unsafe {
            ok(AudioUnitGetProperty(self.unit, id, 0, 0, v.as_mut_ptr().cast(), &raw mut size), what);
            v.assume_init()
        }
    }

    fn class_info(&self) -> Retained<NSDictionary<NSString, AnyObject>> {
        let p = self.get::<*mut NSDictionary<NSString, AnyObject>>(CLASS_INFO, "getting the state");
        unsafe { Retained::from_raw(p) }.unwrap_or_else(|| fail("no state"))
    }

    fn save(&self) -> Vec<u8> {
        let d = self.class_info().objectForKey(ns_string!("data")).unwrap_or_else(|| fail("no data in the state"));
        d.downcast_ref::<NSData>().unwrap_or_else(|| fail("the state is not data")).to_vec()
    }

    fn load(&self, data: &[u8]) {
        let info: Retained<NSMutableDictionary<NSString, AnyObject>> = NSMutableDictionary::dictionaryWithDictionary(&self.class_info());
        let data = NSData::with_bytes(data);
        info.insert(ns_string!("data"), &*data);
        self.set(CLASS_INFO, &Retained::as_ptr(&info), "setting the state");
        pump(0.0);
    }

    fn activate(&self) {
        ok(unsafe { AudioUnitInitialize(self.unit) }, "AudioUnitInitialize");
    }

    fn block(&self, frames: usize, playing: bool, beat: f64, midi: &[[u8; 3]]) -> Vec<(u64, [u8; 3])> {
        self.transport.playing.set(playing);
        self.transport.beat.set(beat);
        for m in midi {
            let r = unsafe { MusicDeviceMIDIEvent(self.unit, m[0].into(), m[1].into(), m[2].into(), 0) };
            ok(r, "MusicDeviceMIDIEvent");
        }
        let mut audio = [vec![1.0f32; frames], vec![1.0f32; frames]];
        let size = (frames * 4) as u32;
        let list = audio.each_mut().map(|c| Buffer { channels: 1, size, data: c.as_mut_ptr().cast() });
        let mut to = Buffers { count: 2, list };
        let at = TimeStamp { sample: self.frame.get(), host: 0, rate: 1.0, word_clock: 0, smpte: [0; 3], flags: 1, reserved: 0 };
        let mut flags = 0;
        ok(unsafe { AudioUnitRender(self.unit, &raw mut flags, &raw const at, 0, frames as u32, &raw mut to) }, "AudioUnitRender");
        self.frame.set(self.frame.get() + frames as f64);
        for b in &to.list {
            let out = unsafe { std::slice::from_raw_parts(b.data.cast::<f32>(), frames) };
            check!(out.iter().all(|v| *v == 0.0), "the Audio Unit is not silent");
        }
        let got = self.heard.take();
        let sorted = got.windows(2).all(|w| w[0].0 <= w[1].0);
        check!(sorted && got.iter().all(|e| e.0 < frames as u64), "events out of order or outside the block: {got:?}");
        got
    }

    /// `frames` from the start of the song, then [`TAIL`] with it stopped.
    fn run(&self, frames: usize, size: usize, chord: &[u8]) -> Vec<Midi> {
        let (mut at, mut got) = (0usize, Vec::new());
        while at < frames + TAIL {
            let (playing, half) = (at < frames, if at < frames { frames } else { frames + TAIL });
            let n = size.min(half - at);
            let keys = |status, v| chord.iter().map(|k| [status, *k, v]).collect::<Vec<_>>();
            let midi = match at {
                0 => keys(0x90, 90),
                a if a == frames => keys(0x80, 0),
                _ => Vec::new(),
            };
            let beat = at.min(frames) as f64 / RATE * 2.0;
            got.extend(self.block(n, playing, beat, &midi).into_iter().map(|(t, m)| (at as u64 + t, m)));
            at += n;
        }
        got
    }
}

impl Drop for Au {
    fn drop(&mut self) {
        unsafe {
            AudioUnitUninitialize(self.unit);
            AudioComponentInstanceDispose(self.unit);
        }
    }
}

/// Lets the main thread's timers run, the wrapper's among them.
fn pump(seconds: f64) {
    NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(seconds));
}

// ---- the tests ---------------------------------------------------------------------------

pub fn tests(clap: &clap_plugin_factory, name: &str, presets: &str) {
    let component = Component::find(name);
    {
        let (au, p) = (Au::new(component, false), Plugin::new(clap));
        let names = au.get::<*mut objc2_foundation::NSArray<NSString>>(MIDI_OUT_NAMES, "the MIDI outputs");
        let names = unsafe { Retained::from_raw(names) }.unwrap_or_else(|| fail("no MIDI outputs"));
        check!(names.len() == 1, "{} MIDI outputs", names.len());
        let (mut size, mut writable) = (0u32, 0u8);
        unsafe {
            let r = AudioUnitGetPropertyInfo(au.unit, PARAMETERS, 0, 0, &raw mut size, &raw mut writable);
            ok(r, "the size of the parameter list");
            let mut ids = vec![0u32; size as usize / 4];
            ok(AudioUnitGetProperty(au.unit, PARAMETERS, 0, 0, ids.as_mut_ptr().cast(), &raw mut size), "the parameter list");
            for id in &ids {
                let mut v = f32::NAN;
                ok(AudioUnitGetParameter(au.unit, *id, 0, 0, &raw mut v), "AudioUnitGetParameter");
                check!((f64::from(v) - p.param(*id)).abs() < 1e-3, "parameter {id}: {v}, not {}", p.param(*id));
            }
            for info in visible(&p) {
                check!(ids.contains(&info.id), "parameter {} is not there", info.id);
            }
            // Notes reach a sequencer; a controller nothing is bound to has to come out again.
            au.activate();
            let bend = [[0xB2, 21, 77], [0xE2, 1, 65]];
            let got: Vec<_> = au.block(512, false, 0.0, &bend).into_iter().map(|e| e.1).collect();
            check!(got == bend, "controllers come out as {got:?}");
            println!("ok   {name}, one MIDI output, {} parameters as in the CLAP, controllers pass", ids.len());
        }
    }

    let mut files: Vec<_> = std::fs::read_dir(presets).unwrap_or_else(|e| fail(&format!("{presets}: {e}"))).flatten().collect();
    files.sort_by_key(std::fs::DirEntry::path);
    let (mut same, mut by_chance, mut events) = (0, 0, 0);
    for (i, file) in files.iter().enumerate() {
        let name = file.file_name().to_string_lossy().into_owned();
        let data = std::fs::read(file.path()).unwrap();
        // Four bars, with a chord held for those that wait for one. Logic's largest
        // block, so that a note at the start of it instead of in it is far off.
        let (frames, size) = (RATE as usize * 8, 1024);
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
        let au = Au::new(component, i % 2 == 1);
        au.set(2, &RATE, "the sample rate");
        au.load(&data);
        au.activate();
        let b = au.run(frames, size, chord);
        check!(!b.is_empty() && hanging(&b).is_empty(), "{name}: {} events, hanging {:?}", b.len(), hanging(&b));
        if a == again {
            check!(a.len() == b.len(), "{name}: {} events, not {}", b.len(), a.len());
            // The beat goes through other numbers on its way: a frame is fair, and with it
            // the order of notes that share one.
            let mut left = b.clone();
            for x in &a {
                let at = left.iter().position(|y| x.0.abs_diff(y.0) <= 1 && x.1 == y.1);
                check!(at.is_some(), "{name}: {x:?} is missing");
                left.remove(at.unwrap());
            }
            same += 1;
            events += b.len();
        } else {
            by_chance += 1;
        }

        let saved = au.save();
        let other = Au::new(component, false);
        other.load(&saved);
        check!(other.save() == saved, "{name}: the state does not survive");
    }
    check!(same > 0, "nothing to compare in {presets}");
    println!("ok   {same} presets play as in the CLAP ({events} events); {by_chance} use chance, none hang");
    println!("ok   state");
}

// ---- the editor ----------------------------------------------------------------------------

struct Editor {
    au: Au,
    view: RefCell<Option<Retained<NSView>>>,
}

impl Embedded for Editor {
    fn size(&self) -> (u32, u32) {
        let view = self.view.borrow();
        let s = view.as_ref().unwrap().frame().size;
        (s.width as u32, s.height as u32)
    }
    fn attach(&self, parent: usize) {
        let parent = unsafe { &*(parent as *const NSView) };
        parent.addSubview(self.view.borrow().as_ref().unwrap());
    }
    fn set_size(&self, w: u32, h: u32) {
        self.view.borrow().as_ref().unwrap().setFrameSize(NSSize::new(w.into(), h.into()));
    }
    fn main_thread(&self) {}
    fn close(&self) {
        if let Some(v) = self.view.take() {
            v.removeFromSuperview();
        }
    }
    fn play(&self, frames: usize, playing: bool, beat: f64) {
        self.au.block(frames, playing, beat, &[]);
    }
}

pub fn gui(name: &str, args: &[String]) {
    let options = Options::new(args);
    let au = Au::new(Component::find(name), true);
    au.set(2, &RATE, "the sample rate");
    if let Some(s) = options.read_state() {
        au.load(&s);
    }
    au.activate();
    let info = au.get::<ViewInfo>(COCOA_UI, "the Cocoa view");
    // The steps of AUCocoaUIBase: the class from the bundle, one object of it, and that
    // makes the view.
    let view = unsafe {
        let (url, class) = (Retained::from_raw(info.bundle).unwrap(), (*info.class).retain());
        let bundle = NSBundle::bundleWithURL(&url).unwrap_or_else(|| fail("no bundle for the view"));
        let class: Option<&AnyClass> = msg_send![&bundle, classNamed: &*class];
        let class = class.unwrap_or_else(|| fail("no class for the view"));
        let factory: Retained<AnyObject> = msg_send![class, new];
        let view: Option<Retained<NSView>> = msg_send![&factory, uiViewForAudioUnit: au.unit.cast::<Opaque>(), withSize: NSSize::new(0.0, 0.0)];
        view.unwrap_or_else(|| fail("no view"))
    };
    let e = Editor { au, view: RefCell::new(Some(view)) };
    crate::gui::run(&e, &options);
    options.write_state(&e.au.save());
}

/// `struct OpaqueAudioComponentInstance`, by the name Objective-C has for it.
#[repr(C)]
struct Opaque([u8; 0]);
unsafe impl objc2::RefEncode for Opaque {
    const ENCODING_REF: objc2::Encoding =
        objc2::Encoding::Pointer(&objc2::Encoding::Struct("OpaqueAudioComponentInstance", &[]));
}
