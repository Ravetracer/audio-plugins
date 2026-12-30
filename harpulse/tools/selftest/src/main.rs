//! A small CLAP host that proves a built plugin works.
//!
//!   selftest Plugin.clap                    all tests
//!   selftest Plugin.clap --gui seconds [state] [--state out] [--stopped]
//!
//!   selftest Plugin.clap --presets folder     every preset plays
//!   selftest Plugin.clap --params             the parameters, as Markdown
//!   selftest Plugin.vst3 --vst3 folder        plays as the CLAP in the same file
//!   selftest Plugin.vst3 --vst3-gui seconds [state] [--state out] [--stopped]
//!   selftest Plugin.clap --au type:subtype:maker folder   the installed Audio Unit plays as it
//!   selftest Plugin.clap --au-gui type:subtype:maker seconds [state] [--state out] [--stopped]
//!
//! A plugin is given as its library file, on macOS and for VST3 the one inside the
//! bundle. `--gui` opens the editor in a window while the transport runs, for a
//! private display (see `gui/`).

#[cfg(target_os = "macos")]
mod auhost;
mod gui;
mod vst3host;

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_void};
use std::process::exit;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::*;
use clap_sys::ext::gui::{CLAP_EXT_GUI, clap_host_gui};
use clap_sys::ext::note_ports::{CLAP_EXT_NOTE_PORTS, clap_plugin_note_ports};
use clap_sys::ext::params::{
    CLAP_EXT_PARAMS, CLAP_PARAM_IS_AUTOMATABLE, CLAP_PARAM_IS_HIDDEN, clap_host_params, clap_param_clear_flags, clap_param_info, clap_param_rescan_flags, clap_plugin_params,
};
use clap_sys::ext::state::{CLAP_EXT_STATE, clap_plugin_state};
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::fixedpoint::{CLAP_BEATTIME_FACTOR, CLAP_SECTIME_FACTOR};
use clap_sys::host::clap_host;
use clap_sys::id::CLAP_INVALID_ID;
use clap_sys::plugin::clap_plugin;
use clap_sys::process::{CLAP_PROCESS_ERROR, clap_process};
use clap_sys::stream::{clap_istream, clap_ostream};
use clap_sys::version::CLAP_VERSION;

pub fn fail(msg: &str) -> ! {
    eprintln!("FAIL: {msg}");
    exit(1);
}

macro_rules! check {
    ($ok:expr, $($why:tt)*) => { if !$ok { $crate::fail(&format!($($why)*)); } };
}
pub(crate) use check;

// ---- host ---------------------------------------------------------------

static CALLBACK: AtomicBool = AtomicBool::new(false);
static RESCANS: AtomicU32 = AtomicU32::new(0);
/// The size the plugin asked for: width in the upper half.
pub static RESIZE: AtomicU64 = AtomicU64::new(0);

unsafe extern "C" fn host_rescan(_: *const clap_host, _: clap_param_rescan_flags) {
    RESCANS.fetch_add(1, Relaxed);
}
unsafe extern "C" fn host_clear(_: *const clap_host, _: u32, _: clap_param_clear_flags) {}
unsafe extern "C" fn host_flush(_: *const clap_host) {}
static HOST_PARAMS: clap_host_params =
    clap_host_params { rescan: Some(host_rescan), clear: Some(host_clear), request_flush: Some(host_flush) };

unsafe extern "C" fn gui_nothing(_: *const clap_host) {}
unsafe extern "C" fn gui_resize(_: *const clap_host, w: u32, h: u32) -> bool {
    RESIZE.store(u64::from(w) << 32 | u64::from(h), Relaxed);
    true
}
unsafe extern "C" fn gui_show(_: *const clap_host) -> bool {
    true
}
unsafe extern "C" fn gui_closed(_: *const clap_host, _: bool) {}
static HOST_GUI: clap_host_gui = clap_host_gui {
    resize_hints_changed: Some(gui_nothing),
    request_resize: Some(gui_resize),
    request_show: Some(gui_show),
    request_hide: Some(gui_show),
    closed: Some(gui_closed),
};

unsafe extern "C" fn host_get_extension(_: *const clap_host, id: *const std::ffi::c_char) -> *const c_void {
    let id = unsafe { CStr::from_ptr(id) };
    if id == CLAP_EXT_PARAMS {
        return ptr::from_ref(&HOST_PARAMS).cast();
    }
    if id == CLAP_EXT_GUI {
        return ptr::from_ref(&HOST_GUI).cast();
    }
    ptr::null()
}
unsafe extern "C" fn host_request(_: *const clap_host) {}
unsafe extern "C" fn host_request_callback(_: *const clap_host) {
    CALLBACK.store(true, Relaxed);
}

fn make_host() -> Box<clap_host> {
    Box::new(clap_host {
        clap_version: CLAP_VERSION,
        host_data: ptr::null_mut(),
        name: c"selftest".as_ptr(),
        vendor: c"Ravetracer".as_ptr(),
        url: c"".as_ptr(),
        version: c"0".as_ptr(),
        get_extension: Some(host_get_extension),
        request_restart: Some(host_request),
        request_process: Some(host_request),
        request_callback: Some(host_request_callback),
    })
}

// ---- events -------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub enum In {
    Midi([u8; 3]),
    Param(u32, f64),
}

#[repr(C)]
#[derive(Clone, Copy)]
union Any {
    header: clap_event_header,
    midi: clap_event_midi,
    param: clap_event_param_value,
}

pub struct InList(Vec<Any>);

fn header<T>(time: u32, kind: u16) -> clap_event_header {
    clap_event_header {
        size: size_of::<T>() as u32,
        time,
        space_id: CLAP_CORE_EVENT_SPACE_ID,
        type_: kind,
        flags: 0,
    }
}

impl InList {
    pub fn new(events: &[(u32, In)]) -> Self {
        Self(
            events
                .iter()
                .map(|(t, e)| match *e {
                    In::Midi(data) => Any {
                        midi: clap_event_midi {
                            header: header::<clap_event_midi>(*t, CLAP_EVENT_MIDI),
                            port_index: 0,
                            data,
                        },
                    },
                    In::Param(id, value) => Any {
                        param: clap_event_param_value {
                            header: header::<clap_event_param_value>(*t, CLAP_EVENT_PARAM_VALUE),
                            param_id: id,
                            cookie: ptr::null_mut(),
                            note_id: -1,
                            port_index: -1,
                            channel: -1,
                            key: -1,
                            value,
                        },
                    },
                })
                .collect(),
        )
    }
}

unsafe extern "C" fn in_size(l: *const clap_input_events) -> u32 {
    unsafe { &*(*l).ctx.cast::<InList>() }.0.len() as u32
}
unsafe extern "C" fn in_get(l: *const clap_input_events, i: u32) -> *const clap_event_header {
    unsafe { &*(*l).ctx.cast::<InList>() }.0.get(i as usize).map_or(ptr::null(), |e| ptr::from_ref(e).cast())
}

/// What came out: time within the block and the MIDI bytes.
#[derive(Default)]
pub struct OutList {
    midi: Vec<(u32, [u8; 3])>,
    params: Vec<(u32, f64)>,
}

unsafe extern "C" fn out_push(l: *const clap_output_events, e: *const clap_event_header) -> bool {
    let out = unsafe { &mut *(*l).ctx.cast::<OutList>() };
    let h = unsafe { &*e };
    match h.type_ {
        CLAP_EVENT_MIDI => out.midi.push((h.time, unsafe { (*e.cast::<clap_event_midi>()).data })),
        CLAP_EVENT_NOTE_ON | CLAP_EVENT_NOTE_OFF => {
            let n = unsafe { &*e.cast::<clap_event_note>() };
            let on = h.type_ == CLAP_EVENT_NOTE_ON;
            let status = (if on { 0x90 } else { 0x80 }) | n.channel as u8;
            out.midi.push((h.time, [status, n.key as u8, (n.velocity * 127.0).round() as u8]));
        }
        CLAP_EVENT_PARAM_VALUE => {
            let p = unsafe { &*e.cast::<clap_event_param_value>() };
            out.params.push((p.param_id, p.value));
        }
        _ => {}
    }
    true
}

// ---- streams ------------------------------------------------------------

unsafe extern "C" fn write(s: *const clap_ostream, buf: *const c_void, size: u64) -> i64 {
    let v = unsafe { &mut *(*s).ctx.cast::<Vec<u8>>() };
    v.extend_from_slice(unsafe { std::slice::from_raw_parts(buf.cast::<u8>(), size as usize) });
    size as i64
}
struct Reader(Vec<u8>, usize);
unsafe extern "C" fn read(s: *const clap_istream, buf: *mut c_void, size: u64) -> i64 {
    let r = unsafe { &mut *(*s).ctx.cast::<Reader>() };
    let n = (size as usize).min(r.0.len() - r.1).min(7);
    unsafe { ptr::copy_nonoverlapping(r.0.as_ptr().add(r.1), buf.cast::<u8>(), n) };
    r.1 += n;
    n as i64
}

// ---- the plugin ---------------------------------------------------------

/// The transport for a block: tempo and song position, `None` while stopped.
#[derive(Clone, Copy)]
pub struct Song {
    pub tempo: f64,
    pub playing: bool,
    pub beat: f64,
}

pub struct Plugin {
    pub p: *const clap_plugin,
    _host: Box<clap_host>,
}

impl Plugin {
    pub fn new(factory: &clap_plugin_factory) -> Self {
        let host = make_host();
        let desc = unsafe { (factory.get_plugin_descriptor.unwrap())(factory, 0) };
        let p = unsafe { (factory.create_plugin.unwrap())(factory, &raw const *host, (*desc).id) };
        if p.is_null() || !unsafe { ((*p).init.unwrap())(p) } {
            fail("create_plugin/init failed");
        }
        Self { p, _host: host }
    }

    fn ext<T>(&self, id: &CStr) -> &T {
        let e = unsafe { ((*self.p).get_extension.unwrap())(self.p, id.as_ptr()) };
        if e.is_null() {
            fail(&format!("no extension {id:?}"));
        }
        unsafe { &*e.cast::<T>() }
    }

    pub fn save(&self) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        let s = clap_ostream { ctx: ptr::from_mut(&mut out).cast(), write: Some(write) };
        if !unsafe { (self.ext::<clap_plugin_state>(CLAP_EXT_STATE).save.unwrap())(self.p, &raw const s) } {
            fail("state save failed");
        }
        out
    }

    pub fn try_load(&self, data: &[u8]) -> bool {
        let mut r = Reader(data.to_vec(), 0);
        let s = clap_istream { ctx: ptr::from_mut(&mut r).cast(), read: Some(read) };
        let ok = unsafe { (self.ext::<clap_plugin_state>(CLAP_EXT_STATE).load.unwrap())(self.p, &raw const s) };
        self.main_thread();
        ok
    }

    pub fn load(&self, data: &str) {
        if !self.try_load(data.as_bytes()) {
            fail("state load failed");
        }
    }

    pub fn main_thread(&self) {
        if CALLBACK.swap(false, Relaxed) {
            unsafe { ((*self.p).on_main_thread.unwrap())(self.p) };
        }
    }

    pub fn param(&self, id: u32) -> f64 {
        let mut v = f64::NAN;
        let ext = self.ext::<clap_plugin_params>(CLAP_EXT_PARAMS);
        if !unsafe { (ext.get_value.unwrap())(self.p, id, &raw mut v) } {
            fail("params get_value failed");
        }
        v
    }

    pub fn activate(&self, rate: f64, max: u32) {
        unsafe {
            if !((*self.p).activate.unwrap())(self.p, rate, 1, max) || !((*self.p).start_processing.unwrap())(self.p) {
                fail("activate failed");
            }
        }
    }

    /// One block. `audio` goes in on the left and right.
    pub fn block(&self, frames: usize, song: Song, events: &InList, audio: Option<&mut [Vec<f32>; 4]>) -> OutList {
        let mut own = std::array::from_fn(|_| vec![0.0f32; frames]);
        let [il, ir, ol, or] = audio.unwrap_or(&mut own);
        let mut ins = [il.as_mut_ptr(), ir.as_mut_ptr()];
        let mut outs = [ol.as_mut_ptr(), or.as_mut_ptr()];
        let buffer = |c: &mut [*mut f32; 2]| clap_audio_buffer {
            data32: c.as_mut_ptr(),
            data64: ptr::null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let input = buffer(&mut ins);
        let mut output = buffer(&mut outs);
        let mut flags = CLAP_TRANSPORT_HAS_TEMPO
            | CLAP_TRANSPORT_HAS_BEATS_TIMELINE
            | CLAP_TRANSPORT_HAS_SECONDS_TIMELINE
            | CLAP_TRANSPORT_HAS_TIME_SIGNATURE;
        if song.playing {
            flags |= CLAP_TRANSPORT_IS_PLAYING;
        }
        let transport = clap_event_transport {
            header: header::<clap_event_transport>(0, CLAP_EVENT_TRANSPORT),
            flags,
            song_pos_beats: (song.beat * CLAP_BEATTIME_FACTOR as f64).round() as i64,
            song_pos_seconds: (song.beat * 60.0 / song.tempo * CLAP_SECTIME_FACTOR as f64).round() as i64,
            tempo: song.tempo,
            tempo_inc: 0.0,
            loop_start_beats: 0,
            loop_end_beats: 0,
            loop_start_seconds: 0,
            loop_end_seconds: 0,
            bar_start: ((song.beat / 4.0).floor() * 4.0 * CLAP_BEATTIME_FACTOR as f64) as i64,
            bar_number: (song.beat / 4.0).floor() as i32,
            tsig_num: 4,
            tsig_denom: 4,
        };
        let mut out = OutList::default();
        let in_events =
            clap_input_events { ctx: ptr::from_ref(events).cast_mut().cast(), size: Some(in_size), get: Some(in_get) };
        let out_events = clap_output_events { ctx: ptr::from_mut(&mut out).cast(), try_push: Some(out_push) };
        let process = clap_process {
            steady_time: -1,
            frames_count: frames as u32,
            transport: &raw const transport,
            audio_inputs: &raw const input,
            audio_outputs: &raw mut output,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: &raw const in_events,
            out_events: &raw const out_events,
        };
        if unsafe { ((*self.p).process.unwrap())(self.p, &raw const process) } == CLAP_PROCESS_ERROR {
            fail("process returned an error");
        }
        if out.midi.windows(2).any(|w| w[0].0 > w[1].0) || out.midi.iter().any(|e| e.0 as usize >= frames) {
            fail(&format!("events out of order or outside the block: {:?}", out.midi));
        }
        out
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        unsafe {
            ((*self.p).stop_processing.unwrap())(self.p);
            ((*self.p).deactivate.unwrap())(self.p);
            ((*self.p).destroy.unwrap())(self.p);
        }
    }
}

pub const RATE: f64 = 48_000.0;

/// Drives a plugin along and keeps everything it plays.
pub struct Session<'a> {
    p: &'a Plugin,
    frame: u64,
    beat: f64,
    tempo: f64,
    pub playing: bool,
    size: usize,
    got: Vec<(u64, [u8; 3])>,
}

impl<'a> Session<'a> {
    pub fn new(p: &'a Plugin, size: usize) -> Self {
        p.activate(RATE, 4096);
        Self { p, frame: 0, beat: 0.0, tempo: 120.0, playing: true, size, got: Vec::new() }
    }

    /// `frames` more, with events at frames counted from here.
    pub fn run(&mut self, frames: usize, events: &[(usize, In)]) -> &mut Self {
        let mut done = 0;
        while done < frames {
            let n = self.size.min(frames - done);
            let list: Vec<(u32, In)> = events
                .iter()
                .filter(|(t, _)| (done..done + n).contains(t))
                .map(|(t, e)| ((t - done) as u32, *e))
                .collect();
            let song = Song { tempo: self.tempo, playing: self.playing, beat: self.beat };
            let out = self.p.block(n, song, &InList::new(&list), None);
            self.got.extend(out.midi.iter().map(|(t, m)| (self.frame + u64::from(*t), *m)));
            self.frame += n as u64;
            if self.playing {
                self.beat += n as f64 / RATE * self.tempo / 60.0;
            }
            done += n;
            self.p.main_thread();
        }
        self
    }

    pub fn take(&mut self) -> Vec<(u64, [u8; 3])> {
        std::mem::take(&mut self.got)
    }
}

fn is_on(m: &[u8; 3]) -> bool {
    m[0] & 0xF0 == 0x90 && m[2] > 0
}

fn is_off(m: &[u8; 3]) -> bool {
    m[0] & 0xF0 == 0x80 || (m[0] & 0xF0 == 0x90 && m[2] == 0)
}

/// Notes that were started and not ended, and ends without a start.
fn hanging(events: &[(u64, [u8; 3])]) -> Vec<(u8, u8, i32)> {
    let mut on: HashMap<(u8, u8), i32> = HashMap::new();
    for (_, m) in events {
        let k = on.entry((m[0] & 15, m[1])).or_default();
        *k += i32::from(is_on(m)) - i32::from(is_off(m));
    }
    on.into_iter().filter(|(_, n)| *n != 0).map(|((c, k), n)| (c, k, n)).collect()
}


/// What the tests start from, as plugins differ in their defaults: sixteen
/// notes a sixteenth apart, one turn to the bar, minor pentatonic from C2.
const BASE: &[(u32, f64)] =
    &[(1, 0.0), (12, 16.0), (6, 15.0), (7, 0.0), (8, 0.0), (5, 0.0), (9, 0.0), (16, 7.0), (13, 0.25), (26, 48.0), (28, 84.0), (17, 100.0)];

/// The plugin's identifier for its files: `de.ravetracer.<this>`.
fn plugin_key(f: &clap_plugin_factory) -> String {
    let id = unsafe { CStr::from_ptr((*(f.get_plugin_descriptor.unwrap())(f, 0)).id) }.to_string_lossy();
    id.rsplit('.').next().unwrap_or_default().trim_end_matches("-gl").to_owned()
}

/// What a parameter is called in presets.
fn param_key(p: &Plugin, id: u32) -> String {
    let ext = p.ext::<clap_plugin_params>(CLAP_EXT_PARAMS);
    for i in 0..unsafe { (ext.count.unwrap())(p.p) } {
        let mut info: clap_param_info = unsafe { std::mem::zeroed() };
        if unsafe { (ext.get_info.unwrap())(p.p, i, &raw mut info) } && info.id == id {
            let name = unsafe { CStr::from_ptr(info.name.as_ptr()) }.to_string_lossy();
            return name.to_ascii_lowercase().replace(' ', "-");
        }
    }
    fail(&format!("no parameter {id}"))
}

/// A preset that sets these parameters on top of [`BASE`].
fn preset(f: &clap_plugin_factory, params: &[(u32, f64)]) -> String {
    let p = Plugin::new(f);
    let base = BASE.iter().filter(|b| params.iter().all(|q| q.0 != b.0));
    let all: Vec<_> = base.chain(params).map(|(id, v)| format!("{:?}:{v}", param_key(&p, *id))).collect();
    format!("{{{:?}:1,\"params\":{{{}}}}}", plugin_key(f), all.join(","))
}

/// Whether the plugin has this parameter at all.
fn has_param(f: &clap_plugin_factory, id: u32) -> bool {
    let p = Plugin::new(f);
    let ext = p.ext::<clap_plugin_params>(CLAP_EXT_PARAMS);
    (0..unsafe { (ext.count.unwrap())(p.p) }).any(|i| {
        let mut info: clap_param_info = unsafe { std::mem::zeroed() };
        unsafe { (ext.get_info.unwrap())(p.p, i, &raw mut info) && info.id == id }
    })
}

/// A preset where it rains from `taps` on `lines`, given as JSON.
fn wet(f: &clap_plugin_factory, params: &[(u32, f64)], taps: &str, lines: &str) -> String {
    let p = preset(f, params);
    format!("{},\"mode\":\"rain\",\"seed\":5,\"taps\":[{taps}],\"lines\":[{lines}]}}", &p[..p.len() - 1])
}

/// Blocks of any size, jumps in the song and stops: the same notes, and all end.
fn rain_story(f: &clap_plugin_factory, what: &str, story: &str) {
    weather_story(f, what, story, 3, [(100, 150.0), (101, 20.0)]);
}

/// The same, with notes on the first `channels` channels and two moves of parameters.
fn weather_story(f: &clap_plugin_factory, what: &str, story: &str, channels: u8, moves: [(u32, f64); 2]) {
    let play = |size: usize| {
        let p = Plugin::new(f);
        p.load(story);
        let mut s = Session::new(&p, size);
        s.run(150_000, &[]);
        s.tempo = 93.0;
        let [a, b] = moves.map(|(id, v)| [(0, In::Param(id, v))]);
        s.run(40_000, &a).run(60_000, &b);
        s.playing = false;
        s.run(400_000, &[]);
        // Which of several at one moment comes first means nothing.
        let mut e = s.take();
        e.sort_unstable();
        e
    };
    let a = play(2000);
    check!(a.iter().filter(|e| is_on(&e.1)).count() > 40, "{what}: only {} events", a.len());
    check!(hanging(&a).is_empty(), "{what}: hanging notes {:?}", hanging(&a));
    for c in 0..channels {
        check!(a.iter().any(|e| is_on(&e.1) && e.1[0] & 15 == c), "{what}: nothing on channel {}", c + 1);
    }
    for size in [32, 333, 1000] {
        let b = play(size);
        if let Some((x, y)) = a.iter().zip(&b).find(|(x, y)| x.1 != y.1 || x.0.abs_diff(y.0) > 2) {
            fail(&format!("{what}, blocks of {size}: {x:?} became {y:?}"));
        }
        check!(a.len() == b.len(), "{what}, blocks of {size}: {} events, not {}", b.len(), a.len());
        for (x, y) in a.iter().zip(&b) {
            check!(x.0.abs_diff(y.0) <= 2, "{what}, blocks of {size}: {x:?} became {y:?}");
        }
    }
    println!("ok   {what}: {} events the same in blocks of any size; none hang", a.len());

    {
        let p = Plugin::new(f);
        p.load(story);
        let mut s = Session::new(&p, 512);
        let mut parts = Vec::new();
        for beat in [8.0, 0.0, 13.37, 8.0, 1000.0, 0.0] {
            s.beat = beat;
            let from = s.frame;
            s.run(70_000, &[]);
            let e = s.take();
            parts.push((from, e));
        }
        s.playing = false;
        s.run(400_000, &[]);
        let ons = |n: usize| {
            let (from, e) = &parts[n];
            e.iter().filter(|e| is_on(&e.1)).map(|e| (e.0 - from, e.1)).collect::<Vec<_>>()
        };
        check!(ons(0) == ons(3) && ons(1) == ons(5), "{what}: a place in the song does not play the same twice");
        let all: Vec<_> = parts.iter().flat_map(|p| p.1.iter().copied()).chain(s.take()).collect();
        check!(hanging(&all).is_empty(), "{what} after jumps: hanging {:?}", hanging(&all));
        println!("ok   {what}: every place in the song plays the same again");
    }
}

/// The heaviest there is for five seconds, against the clock: load, longest block and
/// notes a second. `moves` is automated in every block.
fn heaviest(f: &clap_plugin_factory, most: &str, jumps: bool, moves: Option<u32>) -> (f64, f64, usize) {
        let p = Plugin::new(f);
        p.load(most);
        let mut s = Session::new(&p, 128);
        let (mut worst, all) = (0.0f64, std::time::Instant::now());
        for n in 0..1875 {
            if jumps && n % 188 == 0 {
                s.beat = 64.0;
            }
            let e = moves.map(|id| (0, In::Param(id, f64::from(n % 40))));
            let t = std::time::Instant::now();
            s.run(128, e.as_slice());
            worst = worst.max(t.elapsed().as_secs_f64());
        }
        let load = all.elapsed().as_secs_f64() / 5.0;
        s.playing = false;
        s.run(48_000 * 20, &[]);
        let e = s.take();
        check!(hanging(&e).is_empty(), "heaviest: hanging {:?}", hanging(&e));
        (load, worst, e.len() / 10)
}

fn rain_tests(f: &clap_plugin_factory) {
    const TAPS: &str = r#"{"x":0.3},{"x":0.7,"drops":[5,4],"plays":[3,4],"channel":3},{"x":0.5,"y":0.2,"push":0.4,"aim":70,"chance":0.7}"#;
    const LINES: &str = r#"{"x":0.3,"y":0.3,"length":0.2,"angle":15},{"x":0.7,"y":0.35,"length":0.12,"angle":-20},
        {"x":0.5,"y":0.55,"length":0.3,"angle":5,"channel":2},{"x":0.8,"y":0.6,"length":0.1,"angle":-30,"key":36},{"x":0.2,"y":0.7,"length":0.4,"angle":-8}"#;
    // Off the grid, with wind.
    rain_story(f, "rain", &wet(f, &[(102, 40.0), (104, 0.0), (13, 0.4)], TAPS, LINES));
    // Strings across each other, that answer after a time by their length.
    let across = format!(
        r#"{LINES},{{"x":0.33,"y":0.3,"length":0.15,"angle":-60,"sound":"open"}},{{"x":0.62,"y":0.5,"length":0.3,"angle":-70}},{{"x":0.5,"y":0.62,"length":0.25,"angle":60}}"#
    );
    for (what, how, time) in [("answers at once", 1.0, 4.0), ("answers later", 2.0, 8.0), ("answers by length", 3.0, 10.0)] {
        let p = [(102, 40.0), (104, 0.0), (13, 0.4), (107, how), (108, time), (109, 80.0)];
        rain_story(f, what, &wet(f, &p, TAPS, &across));
    }
    {
        let p = Plugin::new(f);
        p.load(&wet(f, &[(24, 1.0), (25, 1.0)], TAPS, LINES));
        let mut s = Session::new(&p, 256);
        s.playing = false;
        s.run(48_000, &[]);
        check!(s.take().is_empty(), "rains with no key held");
        s.run(96_000, &[(100, In::Midi([0x90, 65, 90]))]);
        s.run(400_000, &[(10, In::Midi([0x80, 65, 0]))]);
        let e = s.take();
        check!(
            e.iter().any(|e| is_on(&e.1)) && hanging(&e).is_empty(),
            "rain by key: {} events, hanging {:?}",
            e.len(),
            hanging(&e)
        );
        println!("ok   rain: keyboard mode");
    }
    {
        let p = Plugin::new(f);
        p.load(&wet(f, &[(102, 40.0), (104, 0.0), (13, 0.4), (107, 3.0), (109, 80.0)], TAPS, LINES));
        let a = p.save();
        let q = Plugin::new(f);
        check!(q.try_load(&a) && q.save() == a, "rain: the state changes on a round trip");
        println!("ok   rain: state, {} bytes", a.len());
    }
    // As much of everything as there can be, in a loop of a single beat, with
    // automation that sends every drop another way.
    let taps: Vec<_> = (0..16).map(|i| format!(r#"{{"x":{},"drops":[16,1]}}"#, 0.05 + 0.06 * f64::from(i))).collect();
    let lines: Vec<_> = (0..64)
        .map(|i| {
            let (x, y) = (0.06 + 0.125 * f64::from(i % 8), 0.12 + 0.08 * f64::from(i / 8));
            format!(
                r#"{{"x":{x},"y":{y},"length":{},"angle":{}}}"#,
                0.05 + 0.001 * f64::from(i),
                if i % 2 == 0 { 12 } else { -12 }
            )
        })
        .collect();
    let most = wet(f, &[(102, 50.0), (103, 100.0), (100, 60.0), (104, 0.0)], &taps.join(","), &lines.join(","));
    // Each across many others, and nothing lost on the way.
    let across = lines.join(",").replace("\"length\":0.", "\"length\":0.2");
    let ringing = |how, time| {
        let p = [(102, 50.0), (103, 100.0), (100, 60.0), (104, 0.0), (107, how), (108, time), (109, 100.0)];
        wet(f, &p, &taps.join(","), &across)
    };
    let (at_once, by_length) = (ringing(1.0, 4.0), ringing(3.0, 10.0));
    for (what, most, jumps, moves) in [
        ("steady", &most, false, false),
        ("in a short loop", &most, true, false),
        ("with automation", &most, false, true),
        ("answering at once", &at_once, true, false),
        ("answering by length", &by_length, true, true),
    ] {
        let (load, worst, notes) = heaviest(f, most, jumps, moves.then_some(101));
        println!(
            "     heaviest rain {what}: {notes} notes a second, {:.1} % of a core, longest block {:.2} ms",
            load * 100.0,
            worst * 1000.0
        );
        check!(load < 0.25, "heavy rain uses {:.1} % of a core", load * 100.0);
    }
    println!("ok   rain: heaviest");
}

/// A preset where it snows.
fn snowy(f: &clap_plugin_factory, params: &[(u32, f64)]) -> String {
    let p = preset(f, params);
    format!("{},\"mode\":\"snow\",\"snow-seed\":5}}", &p[..p.len() - 1])
}

/// The person's setting for what is in the air at a stop, by way of the file it is kept in.
#[cfg(target_os = "linux")]
fn tail_tests(f: &clap_plugin_factory) {
    let name = unsafe { CStr::from_ptr((*(f.get_plugin_descriptor.unwrap())(f, 0)).name) }.to_string_lossy().into_owned();
    let dir = std::env::temp_dir().join(format!("selftest-{}", std::process::id()));
    let old = std::env::var_os("XDG_CONFIG_HOME");
    std::fs::create_dir_all(dir.join(&name)).unwrap();
    // One thread, and nothing else reads it meanwhile.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", &dir) };
    let late = |on: bool| {
        std::fs::write(dir.join(&name).join("settings.json"), format!("{{\"tails\":{on}}}")).unwrap();
        let p = Plugin::new(f);
        p.load(&snowy(f, &[(110, 6.0)]));
        let mut s = Session::new(&p, 256);
        s.run(200_000, &[]);
        s.playing = false;
        s.run(TAIL, &[]);
        let e = s.take();
        check!(hanging(&e).is_empty(), "after a stop: hanging {:?}", hanging(&e));
        e.iter().filter(|e| is_on(&e.1) && e.0 >= 200_000).count()
    };
    let (without, with) = (late(false), late(true));
    unsafe {
        match old {
            Some(v) => std::env::set_var("XDG_CONFIG_HOME", v),
            None => std::env::remove_var("XDG_CONFIG_HOME"),
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    drop(Plugin::new(f));
    check!(without == 0 && with > 3, "after a stop: {with} notes, and {without} when there should be none");
    println!("ok   after a stop {with} flakes still play, and none when that is off");
}
#[cfg(not(target_os = "linux"))]
fn tail_tests(_: &clap_plugin_factory) {}

fn afloat(f: &clap_plugin_factory, params: &[(u32, f64)]) -> String {
    let p = preset(f, params);
    format!("{},\"mode\":\"bowls\",\"water-seed\":5}}", &p[..p.len() - 1])
}
fn bowl_tests(f: &clap_plugin_factory) {
    // Off the grid; two pools on two channels, with hard rims.
    let free = [(180, 2.0), (181, 12.0), (182, 12.0), (186, 5.0), (193, 1.0), (104, 0.0), (196, 2.0), (13, 0.4)];
    weather_story(f, "bowls", &afloat(f, &free), 2, [(187, 160.0), (190, 80.0)]);
    let again = [(180, 2.0), (181, 12.0), (182, 12.0), (204, 2.0), (196, 2.0), (188, 70.0)];
    weather_story(f, "bowls that repeat", &afloat(f, &again), 2, [(189, 90.0), (191, 0.0)]);
    {
        let p = Plugin::new(f);
        p.load(&afloat(f, &[(24, 1.0), (25, 1.0), (181, 14.0)]));
        let mut s = Session::new(&p, 256);
        s.playing = false;
        s.run(48_000, &[]);
        check!(s.take().is_empty(), "the water flows with no key held");
        s.run(300_000, &[(100, In::Midi([0x90, 65, 90]))]);
        s.run(600_000, &[(10, In::Midi([0x80, 65, 0]))]);
        let e = s.take();
        check!(
            e.iter().any(|e| is_on(&e.1)) && hanging(&e).is_empty(),
            "bowls by key: {} events, hanging {:?}",
            e.len(),
            hanging(&e)
        );
        println!("ok   bowls: keyboard mode");
    }
    {
        let p = Plugin::new(f);
        p.load(&afloat(f, &free));
        let a = p.save();
        let q = Plugin::new(f);
        check!(q.try_load(&a) && q.save() == a, "bowls: the state changes on a round trip");
        println!("ok   bowls: state, {} bytes", a.len());
    }
    let most: Vec<_> = (181..=185).map(|id| (id, 24.0)).chain([(180, 5.0), (186, 8.0), (187, 400.0), (188, 100.0), (193, 1.0), (104, 0.0)]).collect();
    for (what, jumps, moves) in [("steady", false, None), ("in a short loop", true, None), ("with automation", true, Some(189))] {
        let (load, worst, notes) = heaviest(f, &afloat(f, &most), jumps, moves);
        println!(
            "     most bowls {what}: {notes} notes a second, {:.1} % of a core, longest block {:.2} ms",
            load * 100.0,
            worst * 1000.0
        );
        check!(load < 0.25, "the most bowls use {:.1} % of a core", load * 100.0);
    }
    println!("ok   bowls: heaviest");
}

fn adrift(f: &clap_plugin_factory, params: &[(u32, f64)]) -> String {
    let p = preset(f, params);
    let sketch = r#""zones":[{"x":0.3,"y":0,"width":0.3,"height":1,"plays":"both"},{"x":0.7,"y":0.2,"width":0.4,"height":0.5,"octave":1}],"links":["t1-s1","s1-p1","p1-t2","t1-x1"],"sizes":{"t1":0.2}"#;
    format!("{},\"mode\":\"shapes\",\"shape-seed\":5,{sketch}}}", &p[..p.len() - 1])
}
fn shape_tests(f: &clap_plugin_factory) {
    // Off the grid; the squares on a channel of their own, notes that go on and on, all hits.
    let free = [(212, 2.0), (215, 1.0), (218, 2.0), (228, 2.0), (227, 2.0), (104, 0.0), (13, 0.4)];
    weather_story(f, "shapes", &adrift(f, &free), 2, [(223, 160.0), (224, 80.0)]);
    let again = [(212, 2.0), (218, 2.0), (231, 2.0), (222, 70.0)];
    weather_story(f, "shapes that repeat", &adrift(f, &again), 2, [(225, 90.0), (229, 50.0)]);
    {
        let p = Plugin::new(f);
        p.load(&adrift(f, &[(24, 1.0), (25, 1.0), (212, 4.0)]));
        let mut s = Session::new(&p, 256);
        s.playing = false;
        s.run(48_000, &[]);
        check!(s.take().is_empty(), "shapes drift with no key held");
        s.run(300_000, &[(100, In::Midi([0x90, 65, 90]))]);
        s.run(600_000, &[(10, In::Midi([0x80, 65, 0]))]);
        let e = s.take();
        check!(
            e.iter().any(|e| is_on(&e.1)) && hanging(&e).is_empty(),
            "shapes by key: {} events, hanging {:?}",
            e.len(),
            hanging(&e)
        );
        println!("ok   shapes: keyboard mode");
    }
    {
        let p = Plugin::new(f);
        p.load(&adrift(f, &free));
        let a = p.save();
        let q = Plugin::new(f);
        check!(q.try_load(&a) && q.save() == a, "shapes: the state changes on a round trip");
        println!("ok   shapes: state, {} bytes", a.len());
    }
    let most: Vec<_> = (210..=215).map(|id| (id, 8.0)).chain([(222, 100.0), (223, 400.0), (224, 100.0), (227, 2.0), (228, 2.0), (230, 100.0), (104, 0.0)]).collect();
    for (what, jumps, moves) in [("steady", false, None), ("in a short loop", true, None), ("with automation", true, Some(225))] {
        let (load, worst, notes) = heaviest(f, &adrift(f, &most), jumps, moves);
        println!(
            "     most shapes {what}: {notes} notes a second, {:.1} % of a core, longest block {:.2} ms",
            load * 100.0,
            worst * 1000.0
        );
        check!(load < 0.25, "the most shapes use {:.1} % of a core", load * 100.0);
    }
    println!("ok   shapes: heaviest");
}

/// Wheels with hoops on two channels.
fn turning(f: &clap_plugin_factory, params: &[(u32, f64)]) -> String {
    let p = preset(f, params);
    let hoops = r#""hoops":[{"x":-0.3,"y":0.34,"size":0.42},{"x":0.45,"y":-0.2,"size":[0.3,0.2],"tilt":30,"plays":"in"},{"x":0,"y":0,"size":0.6,"span":7,"channel":3}]"#;
    format!("{},\"mode\":\"wheels\",{hoops}}}", &p[..p.len() - 1])
}
fn wheel_tests(f: &clap_plugin_factory) {
    // Off the grid; two pens on channels of their own, one of them plays every line.
    let free = [(255, 1.0), (260, 1.0), (265, 2.0), (267, 2.0), (263, 40.0), (104, 0.0), (13, 0.4)];
    weather_story(f, "wheels", &turning(f, &free), 3, [(252, 60.0), (263, -90.0)]);
    let grid = [(255, 1.0), (260, 1.0), (265, 2.0), (267, 2.0), (241, 2.0), (242, 1.0), (17, 80.0)];
    weather_story(f, "wheels whose ink dries", &turning(f, &grid), 3, [(251, 9.0), (240, 1.0)]);
    {
        let p = Plugin::new(f);
        p.load(&turning(f, &[(24, 1.0), (25, 1.0), (255, 1.0)]));
        let mut s = Session::new(&p, 256);
        s.playing = false;
        s.run(48_000, &[]);
        check!(s.take().is_empty(), "wheels turn with no key held");
        s.run(300_000, &[(100, In::Midi([0x90, 65, 90]))]);
        s.run(600_000, &[(10, In::Midi([0x80, 65, 0]))]);
        let e = s.take();
        check!(
            e.iter().any(|e| is_on(&e.1)) && hanging(&e).is_empty(),
            "wheels by key: {} events, hanging {:?}",
            e.len(),
            hanging(&e)
        );
        println!("ok   wheels: keyboard mode");
    }
    {
        let p = Plugin::new(f);
        p.load(&turning(f, &free));
        let a = p.save();
        let q = Plugin::new(f);
        check!(q.try_load(&a) && q.save() == a, "wheels: the state changes on a round trip");
        println!("ok   wheels: state, {} bytes", a.len());
    }
    // Four pens that need the most laps, a lap a beat, and every line plays.
    let pens = [(4.0, 95.0), (8.0, 100.0), (14.0, 80.0), (17.0, 100.0)];
    let most: Vec<_> = (0u32..)
        .zip(pens)
        .flat_map(|(n, (wheel, far))| [(250, 1.0), (251, wheel), (252, far), (255, 2.0)].map(|(id, v)| (id + 10 * n, v)))
        .chain([(240, 0.0), (104, 0.0)])
        .collect();
    for (what, jumps, moves) in [("steady", false, None), ("in a short loop", true, None), ("with automation", true, Some(252)), ("in other laps", true, Some(240))] {
        let (load, worst, notes) = heaviest(f, &turning(f, &most), jumps, moves);
        println!(
            "     most wheels {what}: {notes} notes a second, {:.1} % of a core, longest block {:.2} ms",
            load * 100.0,
            worst * 1000.0
        );
        // Another lap in every block is nothing anyone plays.
        check!(load < if moves == Some(240) { 0.6 } else { 0.25 }, "the most wheels use {:.1} % of a core", load * 100.0);
    }
    println!("ok   wheels: heaviest");
}

fn snow_tests(f: &clap_plugin_factory) {
    tail_tests(f);
    // Off the grid; the plough every 8 beats, on a channel of its own.
    let free = [(110, 4.0), (104, 0.0), (115, 80.0), (116, 90.0), (118, 2.0), (119, 1.0), (123, 2.0), (13, 0.4)];
    weather_story(f, "snow", &snowy(f, &free), 2, [(110, 7.0), (115, -60.0)]);
    let again = [(110, 4.0), (121, 2.0), (118, 2.0), (123, 2.0), (111, 60.0)];
    weather_story(f, "snow that repeats", &snowy(f, &again), 2, [(112, 250.0), (117, 0.0)]);
    {
        let p = Plugin::new(f);
        p.load(&snowy(f, &[(24, 1.0), (25, 1.0), (110, 4.0)]));
        let mut s = Session::new(&p, 256);
        s.playing = false;
        s.run(48_000, &[]);
        check!(s.take().is_empty(), "snows with no key held");
        s.run(300_000, &[(100, In::Midi([0x90, 65, 90]))]);
        s.run(600_000, &[(10, In::Midi([0x80, 65, 0]))]);
        let e = s.take();
        check!(
            e.iter().any(|e| is_on(&e.1)) && hanging(&e).is_empty(),
            "snow by key: {} events, hanging {:?}",
            e.len(),
            hanging(&e)
        );
        println!("ok   snow: keyboard mode");
    }
    {
        let p = Plugin::new(f);
        p.load(&snowy(f, &free));
        let a = p.save();
        let q = Plugin::new(f);
        check!(q.try_load(&a) && q.save() == a, "snow: the state changes on a round trip");
        println!("ok   snow: state, {} bytes", a.len());
    }
    for (what, plough, jumps, moves) in
        [("steady", 0.0, false, None), ("in a short loop", 0.0, true, None), ("ploughed, with automation", 2.0, true, Some(115))]
    {
        let most = [(110, 8.0), (112, 50.0), (113, 100.0), (114, 100.0), (116, 100.0), (104, 0.0), (118, plough)];
        let (load, worst, notes) = heaviest(f, &snowy(f, &most), jumps, moves);
        println!(
            "     heaviest snow {what}: {notes} notes a second, {:.1} % of a core, longest block {:.2} ms",
            load * 100.0,
            worst * 1000.0
        );
        check!(load < 0.25, "heavy snow uses {:.1} % of a core", load * 100.0);
    }
    println!("ok   snow: heaviest");
}

/// A preset with these lines on the board, the highest row first.
fn alive(f: &clap_plugin_factory, params: &[(u32, f64)], board: &[&str]) -> String {
    let p = preset(f, params);
    format!("{},\"mode\":\"life\",\"board\":{board:?}}}", &p[..p.len() - 1])
}

fn life_tests(f: &clap_plugin_factory) {
    const BOARD: &[&str] = &[
        "..........##", ".........##.", "..........#.", "", "....#", "..#.#", "...##", "", "", ".............###", "", "..###", "",
    ];
    // Eleven fast steps a pass, joined, new cells when it goes quiet.
    let sweep = [(125, 6.0), (126, 11.0), (129, 1.0), (133, 1.0), (132, 80.0)];
    weather_story(f, "life", &alive(f, &sweep, BOARD), 1, [(127, 20.0), (131, 3.0)]);
    let births = [(124, 1.0), (129, 1.0), (131, 4.0), (133, 1.0), (13, 0.1)];
    weather_story(f, "life by births", &alive(f, &births, BOARD), 1, [(125, 5.0), (130, 3.0)]);
    weather_story(f, "life by chance", &alive(f, &[(17, 60.0), (130, 2.0), (125, 6.0)], BOARD), 1, [(128, 1.0), (128, 0.0)]);
    {
        // Held, it is a step sequencer: the same bar again and again.
        let p = Plugin::new(f);
        p.load(&alive(f, &[(128, 1.0), (4, 0.0)], &["#...#", "", ".#..#"]));
        let mut s = Session::new(&p, 256);
        s.run(96_000 * 4, &[]);
        let ons: Vec<_> = s.take().into_iter().filter(|e| is_on(&e.1)).collect();
        check!(ons.len() == 16, "held: {} notes in four bars", ons.len());
        for (n, e) in ons.iter().enumerate() {
            let at = [0, 1, 4, 4][n % 4] * 6000 + n as u64 / 4 * 96_000;
            check!(e.0.abs_diff(at) <= 1 && e.1[1] == ons[n % 4].1[1], "held: note {n} at frame {}, key {}", e.0, e.1[1]);
        }
        println!("ok   life: held, a step sequencer");
    }
    {
        let p = Plugin::new(f);
        p.load(&alive(f, &[(24, 1.0), (25, 1.0)], &["#..#", ".#", "#"]));
        let mut s = Session::new(&p, 256);
        s.playing = false;
        s.run(48_000, &[]);
        check!(s.take().is_empty(), "lives with no key held");
        s.run(300_000, &[(100, In::Midi([0x90, 65, 90]))]);
        s.run(100_000, &[(10, In::Midi([0x80, 65, 0]))]);
        let e = s.take();
        let first = e.iter().find(|e| is_on(&e.1)).unwrap_or_else(|| fail("a key gives no life"));
        check!(first.0 == 48_100 && first.1[1] == 65, "life by key: first note {first:?}");
        check!(hanging(&e).is_empty(), "life by key: hanging {:?}", hanging(&e));
        println!("ok   life: keyboard mode");
    }
    {
        let p = Plugin::new(f);
        p.load(&alive(f, &sweep, BOARD));
        let a = p.save();
        let q = Plugin::new(f);
        check!(q.try_load(&a) && q.save() == a, "life: the state changes on a round trip");
        println!("ok   life: state, {} bytes", a.len());
    }
    // The largest board, a generation every thirty-second.
    let line: String = (0..32).map(|c| if c % 3 == 0 || c % 7 == 2 { '#' } else { '.' }).collect();
    let full: Vec<_> = (0..32).map(|r| if r % 4 == 1 { "" } else { line.as_str() }).collect();
    for (what, way, jumps, moves) in
        [("swept", 0.0, false, None), ("by births", 1.0, false, None), ("in a short loop, with automation", 1.0, true, Some(132))]
    {
        let most = [(124, way), (125, 6.0), (126, 32.0), (127, 32.0), (129, 1.0), (131, 16.0), (133, 1.0)];
        let (load, worst, notes) = heaviest(f, &alive(f, &most, &full), jumps, moves);
        println!(
            "     heaviest life {what}: {notes} notes a second, {:.1} % of a core, longest block {:.2} ms",
            load * 100.0,
            worst * 1000.0
        );
        check!(load < 0.25, "much life uses {:.1} % of a core", load * 100.0);
    }
    println!("ok   life: heaviest");
}

/// The parameters a host shows.
/// A project with patterns, called by C1 and the keys after it. `more` goes to its
/// parameters.
fn banked(f: &clap_plugin_factory, patterns: &[String], more: &[(u32, f64)]) -> String {
    let p = Plugin::new(f);
    let first = &patterns[0];
    let more: Vec<_> = more.iter().map(|(id, v)| format!("{:?}:{v},", param_key(&p, *id))).collect();
    let notes: Vec<_> = (36..36 + patterns.len()).map(|k| k.to_string()).collect();
    format!(
        "{},\"state\":true,\"bank\":1,\"pattern\":0,\"patterns\":[{}],\"pattern-notes\":[{}]}}",
        first[..first.len() - 1].replacen("\"params\":{", &format!("\"params\":{{{}", more.concat()), 1),
        patterns.join(","),
        notes.join(",")
    )
}

fn pattern_tests(f: &clap_plugin_factory) {
    const ADVANCE: u32 = 201;
    const WHEN: u32 = 202;
    const OVER: u32 = 203;
    if !has_param(f, ADVANCE) {
        return;
    }
    let timed = |params: &[(u32, f64)], bars: u32| {
        let p = preset(f, params);
        format!("{},\"bars\":{bars}}}", &p[..p.len() - 1])
    };
    // Sixteen to the bar both, and no note in common.
    let two = [timed(&[], 1), timed(&[(26, 91.0), (28, 127.0)], 2)];
    let starts = |e: &[(u64, [u8; 3])], key: u8| -> Vec<u64> { e.iter().filter(|e| is_on(&e.1) && e.1[1] == key).map(|e| e.0).collect() };
    let near = |a: &[u64], b: &[u64]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 1);

    for size in [32, 333, 1000] {
        // A note before the bar, and one right on it, a frame early or late.
        for at in [60_000, 95_999, 96_000, 96_001] {
            let p = Plugin::new(f);
            p.load(&banked(f, &two, &[]));
            let mut s = Session::new(&p, size);
            s.run(192_000, &[(at, In::Midi([0x90, 37, 90])), (at + 50, In::Midi([0x80, 37, 0]))]);
            let e = s.take();
            let (a, b) = (starts(&e, 48), starts(&e, 91));
            // On the very frame before a block both have played.
            check!(near(&b, &[96_000]) && a[0] == 0 && a.len() <= 1 + usize::from(at > 95_999), "called at {at}, blocks of {size}: {a:?} {b:?}");
        }
    }
    // One after another, in blocks of any size and from any place.
    let chain = banked(f, &two, &[(ADVANCE, 1.0)]);
    let play = |size: usize, bar: usize, bars: usize| {
        let p = Plugin::new(f);
        p.load(&chain);
        let mut s = Session::new(&p, size);
        s.beat = bar as f64 * 4.0;
        s.run(bars * 96_000, &[]);
        s.playing = false;
        s.run(48_000, &[]);
        s.take()
    };
    let all = play(256, 0, 6);
    check!(near(&starts(&all, 48), &[0, 288_000]) && near(&starts(&all, 91), &[96_000, 192_000, 384_000, 480_000]), "patterns come at {:?} {:?}", starts(&all, 48), starts(&all, 91));
    check!(hanging(&all).is_empty(), "patterns: hanging {:?}", hanging(&all));
    for size in [32, 333, 1000] {
        let b = play(size, 0, 6);
        check!(b.len() == all.len() && b.iter().zip(&all).all(|(a, b)| a.0.abs_diff(b.0) <= 2 && a.1 == b.1), "patterns: blocks of {size} differ");
    }
    for bar in 1..6 {
        let from = bar as u64 * 96_000;
        let want: Vec<_> = all.iter().filter(|e| is_on(&e.1) && (from..from + 96_000 - 10).contains(&e.0)).map(|e| e.1[1]).collect();
        let got: Vec<_> = play(256, bar, 1).iter().filter(|e| is_on(&e.1) && e.0 < 96_000 - 10).map(|e| e.1[1]).collect();
        check!(want == got, "bar {bar}: {got:?}, not {want:?}");
    }

    // Keys that mean notes call nothing.
    for id in [2, 24] {
        let p = Plugin::new(f);
        p.load(&banked(f, &[preset(f, &[(id, 1.0)]), two[1].clone()], &[]));
        let mut s = Session::new(&p, 256);
        s.run(200_000, &[(0, In::Midi([0x90, 37, 90]))]);
        check!((p.param(200) - 1.0).abs() < 1e-9 && !s.take().is_empty(), "parameter {id}: a key changed the pattern");
    }
    // The host can change it, and hears of it when a note does.
    {
        let p = Plugin::new(f);
        p.load(&banked(f, &two, &[(WHEN, 0.0)]));
        let mut s = Session::new(&p, 256);
        s.run(96_000, &[(48_000, In::Param(200, 2.0))]);
        let first = s.take().iter().find(|e| is_on(&e.1) && e.1[1] >= 85).map(|e| e.0);
        check!(first.is_some_and(|t| t.abs_diff(48_000) < 6100), "automated: {first:?}");
        s.run(4096, &[(0, In::Midi([0x90, 36, 90]))]);
        check!((p.param(200) - 1.0).abs() < 1e-9 && (p.param(26) - 48.0).abs() < 1e-9, "the host sees another pattern: {}", p.param(200));
        // A change goes with the pattern, and is there again later.
        s.run(4096, &[(0, In::Param(26, 50.0)), (512, In::Midi([0x90, 37, 90])), (1024, In::Midi([0x90, 36, 90]))]);
        check!((p.param(26) - 50.0).abs() < 1e-9, "a change is lost: {}", p.param(26));
        // An empty one is no choice, but the host keeps its value, also in a project.
        s.take();
        s.run(96_000, &[(0, In::Param(200, 9.0))]);
        check!((p.param(200) - 9.0).abs() < 1e-9, "the host's value was changed to {}", p.param(200));
        check!((p.param(26) - 50.0).abs() < 1e-9 && s.take().iter().any(|e| is_on(&e.1)), "went to an empty pattern");
        let saved = p.save();
        let q = Plugin::new(f);
        q.load(&String::from_utf8_lossy(&saved));
        check!((q.param(200) - 9.0).abs() < 1e-9 && q.save() == saved, "a project with an empty pattern asked for comes back changed");
        // A note still gets through.
        s.run(4096, &[(0, In::Midi([0x90, 37, 90]))]);
        check!((p.param(200) - 2.0).abs() < 1e-9, "stuck at an empty pattern: {}", p.param(200));
    }

    // Drops in the air fall on and play as the new pattern has it, or are gone.
    if has_param(f, 100) {
        let far = |key: u8| wet(f, &[], r#"{"x":0.5,"drops":4,"beats":1}"#, &format!(r#"{{"x":0.5,"y":0.8,"length":0.2,"key":{key}}}"#));
        let late = |over: f64| {
            let p = Plugin::new(f);
            p.load(&banked(f, &[far(60), far(70)], &[(OVER, over)]));
            let mut s = Session::new(&p, 256);
            s.run(192_000, &[(1000, In::Midi([0x90, 37, 90]))]);
            let e = s.take();
            check!(starts(&e, 60).iter().all(|t| *t < 96_010), "the old pattern plays on");
            starts(&e, 70)[0]
        };
        let (on, over) = (late(0.0), late(1.0));
        check!(on < 102_100 && over > on + 6000, "drops after a change: first at {on}, starting over at {over}");
    }
    println!("ok   patterns: by note, one after another, automated, running on and starting over");
}

fn visible(p: &Plugin) -> Vec<clap_param_info> {
    let ext = p.ext::<clap_plugin_params>(CLAP_EXT_PARAMS);
    let mut all = Vec::new();
    for i in 0..unsafe { (ext.count.unwrap())(p.p) } {
        let mut info: clap_param_info = unsafe { std::mem::zeroed() };
        check!(unsafe { (ext.get_info.unwrap())(p.p, i, &raw mut info) }, "parameter {i}: no info");
        if info.flags & CLAP_PARAM_IS_HIDDEN == 0 {
            all.push(info);
        }
    }
    all
}

fn tests(f: &clap_plugin_factory) {
    let desc = unsafe { &*(f.get_plugin_descriptor.unwrap())(f, 0) };
    let text = |p| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    check!(text(desc.id).starts_with("de.ravetracer."), "id {}", text(desc.id));
    if let Ok(v) = std::env::var("SELFTEST_VERSION") {
        check!(text(desc.version) == v, "version {}, not {v}", text(desc.version));
    }
    let mut features = Vec::new();
    let mut at = desc.features;
    while !unsafe { *at }.is_null() {
        features.push(text(unsafe { *at }));
        at = unsafe { at.add(1) };
    }
    check!(features.contains(&"note-effect".into()), "features {features:?}");
    println!("ok   descriptor: {} {} {features:?}", text(desc.id), text(desc.version));

    {
        let p = Plugin::new(f);
        let ports = p.ext::<clap_plugin_note_ports>(CLAP_EXT_NOTE_PORTS);
        let n = |input| unsafe { (ports.count.unwrap())(p.p, input) };
        check!(n(true) == 1 && n(false) == 1, "note ports {} in, {} out", n(true), n(false));
        println!("ok   note ports");
    }

    {
        // A host lists nothing for automation that does not say so.
        let p = Plugin::new(f);
        let all = visible(&p);
        let silent: Vec<_> = all.iter().filter(|i| i.flags & CLAP_PARAM_IS_AUTOMATABLE == 0).map(|i| text(i.name.as_ptr())).collect();
        check!(silent.is_empty(), "cannot be automated: {}", silent.join(", "));
        let n = all.len();
        println!("ok   {n} parameters, all to be automated");
    }

    // Sixteen notes, a sixteenth apart, one turn to the bar.
    {
        let p = Plugin::new(f);
        p.load(&preset(f, &[]));
        let mut s = Session::new(&p, 256);
        s.run(96_000, &[]);
        let ons: Vec<_> = s.take().into_iter().filter(|e| is_on(&e.1)).collect();
        check!(ons.len() == 16, "{} notes in the first bar", ons.len());
        for (n, e) in ons.iter().enumerate() {
            check!(e.0.abs_diff(n as u64 * 6000) <= 1, "note {n} at frame {}", e.0);
        }
        check!(ons[0].1[1] == 48 && ons[1].1[1] == 51, "keys {} {}", ons[0].1[1], ons[1].1[1]);
        println!("ok   timing: 16 notes, every sixteenth");
    }

    // The same, whatever the block size, through a tempo change and a stop.
    let story = preset(f, &[(12, 37.0), (6, 11.0), (7, 0.013), (8, 0.21), (5, 0.3), (43, 1.0), (45, 1.0), (13, 0.4)]);
    let play = |size: usize| {
        let p = Plugin::new(f);
        p.load(&story);
        let mut s = Session::new(&p, size);
        s.run(150_000, &[]);
        s.tempo = 93.0;
        // Automation takes hold at the start of a block, so here at one that
        // every size has.
        s.run(40_000, &[(0, In::Param(12, 50.0))]).run(60_000, &[(0, In::Param(8, 0.4))]);
        s.playing = false;
        s.run(30_000, &[]);
        s.take()
    };
    let a = play(100_000 / 50);
    check!(a.iter().filter(|e| is_on(&e.1)).count() > 300, "only {} events", a.len());
    check!(hanging(&a).is_empty(), "hanging notes {:?}", hanging(&a));
    let end = a.iter().rev().find(|e| is_on(&e.1)).unwrap().0;
    check!(end < 250_000, "still playing after the stop, at {end}");
    for size in [32, 333, 1000] {
        let b = play(size);
        check!(a.len() == b.len(), "blocks of {size}: {} events, not {}", b.len(), a.len());
        // Positions in the song are rounded, so a frame either way is fair.
        for (x, y) in a.iter().zip(&b) {
            check!(x.0.abs_diff(y.0) <= 2, "blocks of {size}: {x:?} became {y:?}");
        }
    }
    println!("ok   block sizes: {} events the same; none hang after a stop", a.len());

    // A looping transport, and jumping about.
    {
        let p = Plugin::new(f);
        p.load(&story);
        let mut s = Session::new(&p, 512);
        for beat in [0.0, 0.0, 13.37, 4.0, 1000.0, 0.0] {
            s.beat = beat;
            s.run(70_000, &[]);
        }
        s.playing = false;
        s.run(48_000, &[]);
        let e = s.take();
        check!(hanging(&e).is_empty(), "after jumps: hanging {:?}", hanging(&e));
        println!("ok   transport jumps: {} events, none hang", e.len());
    }

    // Keyboard mode: a key starts it, sets its lowest note and ends it.
    {
        let p = Plugin::new(f);
        p.load(&preset(f, &[(24, 1.0), (25, 1.0)]));
        let mut s = Session::new(&p, 256);
        s.playing = false;
        s.run(48_000, &[]);
        check!(s.take().is_empty(), "plays with no key held");
        s.run(48_000, &[(100, In::Midi([0x90, 65, 90]))]);
        let e = s.take();
        let first = e.iter().find(|e| is_on(&e.1)).unwrap_or_else(|| fail("a key starts nothing"));
        check!(first.1[1] == 65 && first.0 == 48_100, "first note {first:?}");
        check!(!e.iter().any(|e| is_on(&e.1) && e.1[1] < 65), "below the key");
        s.run(48_000, &[(10, In::Midi([0x80, 65, 0]))]);
        let mut all = e.clone();
        let rest = s.take();
        check!(!rest.iter().any(|e| is_on(&e.1) && e.0 > 96_010), "plays on after the key");
        all.extend(rest);
        check!(hanging(&all).is_empty(), "keyboard: hanging {:?}", hanging(&all));
        println!("ok   keyboard mode");
    }

    // Input notes as the collection.
    {
        let p = Plugin::new(f);
        p.load(&preset(f, &[(2, 1.0)]));
        let mut s = Session::new(&p, 256);
        s.run(96_000, &[(0, In::Midi([0x90, 62, 90])), (0, In::Midi([0x90, 67, 90])), (0, In::Midi([0x90, 71, 90]))]);
        let keys: Vec<u8> = s.take().iter().filter(|e| is_on(&e.1)).map(|e| e.1[1] % 12).collect();
        check!(keys.len() >= 15 && keys.iter().all(|k| [2, 7, 11].contains(k)), "keys {keys:?}");
        println!("ok   input notes as the collection");
    }

    // Bypass.
    {
        let p = Plugin::new(f);
        let mut s = Session::new(&p, 256);
        s.run(30_000, &[(9000, In::Param(32, 1.0)), (12_000, In::Midi([0x93, 40, 77])), (15_000, In::Midi([0xE3, 1, 2]))]);
        let e = s.take();
        check!(!e.iter().any(|e| e.0 > 9000 && is_on(&e.1) && e.1 != [0x93, 40, 77]), "plays while bypassed");
        check!(e.contains(&(12_000, [0x93, 40, 77])) && e.contains(&(15_000, [0xE3, 1, 2])), "input does not pass");
        s.run(1000, &[(500, In::Param(32, 0.0))]);
        s.playing = false;
        s.run(48_000, &[]);
        let mut all = e;
        all.extend(s.take());
        check!(hanging(&all).is_empty(), "bypass: hanging {:?}", hanging(&all));
        println!("ok   bypass");
    }

    // Controllers: a bound one moves its parameter, others pass.
    {
        let p = Plugin::new(f);
        p.load(&format!(
            "{{{:?}:1,\"state\":true,\"params\":{{}},\"controllers\":{{\"74\":{:?}}}}}",
            plugin_key(f),
            param_key(&p, 12)
        ));
        let mut s = Session::new(&p, 256);
        s.playing = false;
        let before = RESCANS.load(Relaxed);
        s.run(1024, &[(0, In::Midi([0xB0, 74, 127])), (10, In::Midi([0xB0, 20, 5]))]);
        check!(p.param(12) == 96.0, "controller 74 left Notes at {}", p.param(12));
        check!(RESCANS.load(Relaxed) > before, "the host was not told");
        let e = s.take();
        check!(e == [(10, [0xB0, 20, 5])], "passed on: {e:?}");
        println!("ok   MIDI controllers");
    }

    // State.
    {
        let p = Plugin::new(f);
        p.load(&story);
        let a = p.save();
        let q = Plugin::new(f);
        check!(q.try_load(&a), "a saved state does not load");
        check!(q.save() == a, "the state changes on a round trip");
        check!(!q.try_load(b"nonsense") && !q.try_load(b""), "nonsense loads");
        check!(q.save() == a, "nonsense changed the state");
        println!("ok   state: {} bytes", a.len());
    }

    // Audio passes through.
    {
        let p = Plugin::new(f);
        p.activate(RATE, 512);
        let wave = |k: f32| (0..512).map(|i| (i as f32 * k).sin()).collect::<Vec<f32>>();
        let mut audio = [wave(0.1), wave(0.07), vec![9.0; 512], vec![9.0; 512]];
        p.block(512, Song { tempo: 120.0, playing: true, beat: 0.0 }, &InList::new(&[]), Some(&mut audio));
        check!(audio[0] == audio[2] && audio[1] == audio[3], "audio does not pass through");
        println!("ok   audio passes through");
    }

    // The densest thing it can play, against the clock.
    {
        let p = Plugin::new(f);
        p.load(&preset(f, &[(12, 96.0), (6, 15.0), (16, 0.0), (41, 1.0), (42, 1.0), (43, 1.0), (44, 1.0), (45, 1.0), (46, 1.0), (47, 1.0)]));
        let mut s = Session::new(&p, 128);
        let t = std::time::Instant::now();
        s.run(48_000 * 20, &[]);
        let load = t.elapsed().as_secs_f64() / 20.0;
        s.playing = false;
        s.run(48_000, &[]);
        let e = s.take();
        check!(hanging(&e).is_empty(), "dense: hanging {:?}", hanging(&e));
        check!(load < 0.1, "uses {:.1} % of a core", load * 100.0);
        println!("ok   densest pattern: {} notes a second, {:.2} % of a core", e.len() / 40, load * 100.0);
    }
    if has_param(f, 100) {
        rain_tests(f);
    }
    if has_param(f, 110) {
        pattern_tests(f);
    snow_tests(f);
    }
    if has_param(f, 124) {
        life_tests(f);
    }
    if has_param(f, 180) {
        bowl_tests(f);
    }
    if has_param(f, 210) {
        shape_tests(f);
    }
    if has_param(f, 240) {
        wheel_tests(f);
    }
    let _ = CLAP_INVALID_ID;
}

/// The parameter table for the manual.
fn params(f: &clap_plugin_factory) {
    let p = Plugin::new(f);
    let ext = p.ext::<clap_plugin_params>(CLAP_EXT_PARAMS);
    println!("| Id | Parameter | Range | Default |\n|--:|---|---|---|");
    for info in visible(&p) {
        let text = |v: f64| {
            let mut b = [0 as std::ffi::c_char; 128];
            unsafe { (ext.value_to_text.unwrap())(p.p, info.id, v, b.as_mut_ptr(), 128) };
            unsafe { CStr::from_ptr(b.as_ptr()) }.to_string_lossy().into_owned()
        };
        let name = unsafe { CStr::from_ptr(info.name.as_ptr()) }.to_string_lossy().into_owned();
        println!("| {} | {name} | {} to {} | {} |", info.id, text(info.min_value), text(info.max_value), text(info.default_value));
    }
}

/// One number for all that every preset plays, note by note and to the
/// sample: two builds that print the same play the same.
fn record(f: &clap_plugin_factory, dir: &str) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap_or_else(|e| fail(&format!("{dir}: {e}"))).flatten().collect();
    files.sort_by_key(std::fs::DirEntry::path);
    for file in files {
        let p = Plugin::new(f);
        p.load(&std::fs::read_to_string(file.path()).unwrap());
        let mut s = Session::new(&p, 480);
        let keys = [57, 60, 64].map(|k| (0, In::Midi([0x90, k, 90])));
        s.run(48_000 * 24, &keys);
        s.tempo = 87.0;
        s.run(48_000 * 24, &[(0, In::Param(5, 0.2)), (0, In::Param(8, 0.1))]);
        s.playing = false;
        s.run(48_000 * 4, &[]);
        // Which of several at one moment comes first means nothing.
        let mut e = s.take();
        e.sort_unstable();
        if std::env::var_os("SELFTEST_EVENTS").is_some() {
            e.iter().for_each(|e| println!("{} {:?}", e.0, e.1));
        }
        let mut h = DefaultHasher::new();
        e.hash(&mut h);
        println!("{:36} {:6} {:016x}", file.file_name().to_string_lossy(), e.len(), h.finish());
    }
}

/// Plays every preset for sixteen bars and says what came of it.
/// Frames until all that is in the air at a stop has come down: 32 beats, and some to ring.
const TAIL: usize = 48_000 * 24;

fn presets(f: &clap_plugin_factory, dir: &str) {
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap_or_else(|e| fail(&format!("{dir}: {e}"))).flatten().collect();
    files.sort_by_key(std::fs::DirEntry::path);
    for file in files {
        let p = Plugin::new(f);
        p.load(&std::fs::read_to_string(file.path()).unwrap());
        let mut s = Session::new(&p, 512);
        let hold = p.param(24) > 0.5;
        let chord = [57, 60, 64].map(|k| (0, In::Midi([0x90, k, 90])));
        s.run(48_000 * 32, if hold { &chord } else { &[] });
        s.playing = false;
        s.run(TAIL, &[57, 60, 64].map(|k| (0, In::Midi([0x80, k, 0]))));
        let e = s.take();
        let (mut now, mut most, mut notes) = (0i32, 0, 0);
        let (mut lo, mut hi) = (127, 0);
        let mut keys = std::collections::HashSet::new();
        for (_, m) in &e {
            now += i32::from(is_on(m)) - i32::from(is_off(m));
            most = most.max(now);
            if is_on(m) {
                notes += 1;
                (lo, hi) = (lo.min(m[1]), hi.max(m[1]));
                keys.insert(m[1]);
            }
        }
        let name = file.file_name().to_string_lossy().into_owned();
        println!(
            "{name:34} {:6.1} notes a second, {:2} keys from {lo:3} to {hi:3}, up to {most} at once",
            f64::from(notes) / 32.0,
            keys.len()
        );
        check!(notes > 0 && hanging(&e).is_empty(), "{name}: {notes} notes, hanging {:?}", hanging(&e));
    }
}

#[cfg(target_os = "macos")]
fn audio_unit(f: &clap_plugin_factory, args: &[String]) {
    let name = args.get(1).unwrap_or_else(|| fail("which Audio Unit? type:subtype:maker"));
    if args[0] == "--au-gui" {
        return auhost::gui(name, &args[2..]);
    }
    auhost::tests(f, name, args.get(2).map_or("plugin/presets", String::as_str));
    println!("all good");
}
#[cfg(not(target_os = "macos"))]
fn audio_unit(_: &clap_plugin_factory, _: &[String]) {
    fail("Audio Units are for macOS");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: selftest Plugin.clap [--gui seconds [state] [--state out] [--stopped]]");
        exit(2);
    };
    let lib = unsafe { libloading::Library::new(path) }.unwrap_or_else(|e| fail(&format!("{path}: {e}")));
    let entry = unsafe { lib.get::<*const clap_plugin_entry>(b"clap_entry\0") }.unwrap_or_else(|e| fail(&e.to_string()));
    let entry = unsafe { &**entry };
    let c = CString::new(path.as_str()).unwrap();
    if !unsafe { (entry.init.unwrap())(c.as_ptr()) } {
        fail("clap_entry.init failed");
    }
    let f = unsafe { (entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr()) }.cast::<clap_plugin_factory>();
    if f.is_null() {
        fail("no plugin factory");
    }
    let f = unsafe { &*f };
    if args.get(1).is_some_and(|a| a == "--gui") {
        gui::clap(f, &args[2..]);
    } else if args.get(1).is_some_and(|a| a == "--vst3") {
        vst3host::tests(&lib, f, args.get(2).map_or("plugin/presets", String::as_str));
        println!("all good");
    } else if args.get(1).is_some_and(|a| a == "--vst3-gui") {
        vst3host::gui(&lib, &args[2..]);
    } else if args.get(1).is_some_and(|a| a.starts_with("--au")) {
        audio_unit(f, &args[1..]);
    } else if args.get(1).is_some_and(|a| a == "--params") {
        params(f);
    } else if args.get(1).is_some_and(|a| a == "--record") {
        record(f, args.get(2).map_or("plugin/presets", String::as_str));
    } else if args.get(1).is_some_and(|a| a == "--presets") {
        presets(f, args.get(2).map_or("plugin/presets", String::as_str));
    } else {
        tests(f);
        println!("all good");
    }
    unsafe { (entry.deinit.unwrap())() };
    // The library stays loaded: its threads may still be ending.
    std::mem::forget(lib);
}
