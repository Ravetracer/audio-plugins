//! A minimal CLAP host for Ferrozyn's self-test.
//!
//!   ferrozyn-selftest plugin.clap project.xmz out.wav [--rate 48000]
//!                     [--host 333] [--seconds 4]
//!                     [--note key,vel,on_s,off_s]... [--midi t_s,status,d1,d2]...
//!
//! Loads the plugin through `clap_entry`, hands it the project as its state
//! (a bare `.xmz` is a valid state), plays the events in host blocks of
//! `--host` frames as `CLAP_EVENT_MIDI` at their sample offsets, and writes
//! what it played. Then it saves the state, loads it into a second instance,
//! plays the same events again and requires the same output, sample for
//! sample. `ferrozyn-render --plugin-load` with the same arguments must
//! render the identical file: that is the check that the wrapper adds
//! nothing to the engine (`tools/plugin-selftest.sh`).
//!
//!   ferrozyn-selftest plugin.clap --programs bank program name
//!
//! Bank select and program change: selects bank `bank` (CC 0) and
//! `program` on channel 1, waits for the loader, and requires part 1 to
//! carry the instrument `name` and to play; then the same program in the
//! bank's upper half (CC 32), an empty slot, must leave the part as it is
//! (Zyn would reset it). The banks come from the environment
//! (`HOME`'s Zyn configuration).
//!
//!   ferrozyn-selftest plugin.clap --gui seconds [project.xmz] [--state out]
//!
//! Opens the editor for `seconds` in an X11 window while the plugin plays
//! (see `gui.rs`); for a private Xvfb display.
//!
//!   ferrozyn-selftest plugin.clap --slots project.xmz
//!
//! Automation slots: binds slot 1 to CC 74 in the project, and requires a
//! CC 74 to move the slot parameter and ask the host to rescan, while a
//! loaded project alone asks for nothing.

mod gui;

use std::ffi::{CStr, CString, c_void};
use std::io::Write;
use std::process::exit;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{
    CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_MIDI, clap_event_header, clap_event_midi, clap_input_events,
    clap_output_events,
};
use clap_sys::ext::params::{
    CLAP_EXT_PARAMS, clap_host_params, clap_param_clear_flags, clap_param_rescan_flags, clap_plugin_params,
};
use clap_sys::ext::state::{CLAP_EXT_STATE, clap_plugin_state};
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::host::clap_host;
use clap_sys::plugin::clap_plugin;
use clap_sys::process::{CLAP_PROCESS_ERROR, clap_process};
use clap_sys::stream::{clap_istream, clap_ostream};
use clap_sys::version::CLAP_VERSION;

fn fail(msg: &str) -> ! {
    eprintln!("FAIL: {msg}");
    exit(1);
}

fn usage() -> ! {
    eprintln!(
        "usage: ferrozyn-selftest plugin.clap project.xmz out.wav [--rate N] [--host N]\n\
         \x20                        [--seconds S] [--note key,vel,on_s,off_s]... [--midi t_s,status,d1,d2]..."
    );
    exit(2);
}

// ---- host ---------------------------------------------------------------

static CALLBACK: AtomicBool = AtomicBool::new(false);
static RESCANS: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn host_rescan(_: *const clap_host, _: clap_param_rescan_flags) {
    RESCANS.fetch_add(1, Ordering::Relaxed);
}
unsafe extern "C" fn host_clear(_: *const clap_host, _: u32, _: clap_param_clear_flags) {}
unsafe extern "C" fn host_flush(_: *const clap_host) {}
static HOST_PARAMS: clap_host_params =
    clap_host_params { rescan: Some(host_rescan), clear: Some(host_clear), request_flush: Some(host_flush) };

unsafe extern "C" fn host_get_extension(_: *const clap_host, id: *const std::ffi::c_char) -> *const c_void {
    if unsafe { CStr::from_ptr(id) } == CLAP_EXT_PARAMS {
        return &HOST_PARAMS as *const clap_host_params as *const c_void;
    }
    ptr::null()
}
unsafe extern "C" fn host_request(_: *const clap_host) {}
unsafe extern "C" fn host_request_callback(_: *const clap_host) {
    CALLBACK.store(true, Ordering::Relaxed);
}

fn make_host() -> Box<clap_host> {
    Box::new(clap_host {
        clap_version: CLAP_VERSION,
        host_data: ptr::null_mut(),
        name: c"ferrozyn-selftest".as_ptr(),
        vendor: c"Ravetracer".as_ptr(),
        url: c"".as_ptr(),
        version: c"0".as_ptr(),
        get_extension: Some(host_get_extension),
        request_restart: Some(host_request),
        request_process: Some(host_request),
        request_callback: Some(host_request_callback),
    })
}

// ---- event lists --------------------------------------------------------

struct EventList {
    events: Vec<clap_event_midi>,
}

unsafe extern "C" fn in_size(list: *const clap_input_events) -> u32 {
    let l = unsafe { &*((*list).ctx as *const EventList) };
    l.events.len() as u32
}
unsafe extern "C" fn in_get(list: *const clap_input_events, index: u32) -> *const clap_event_header {
    let l = unsafe { &*((*list).ctx as *const EventList) };
    l.events.get(index as usize).map_or(ptr::null(), |e| &e.header as *const _)
}
unsafe extern "C" fn out_push(_: *const clap_output_events, _: *const clap_event_header) -> bool {
    true
}

// ---- streams ------------------------------------------------------------

unsafe extern "C" fn ostream_write(s: *const clap_ostream, buf: *const c_void, size: u64) -> i64 {
    let v = unsafe { &mut *((*s).ctx as *mut Vec<u8>) };
    v.extend_from_slice(unsafe { std::slice::from_raw_parts(buf as *const u8, size as usize) });
    size as i64
}

struct Reader {
    data: Vec<u8>,
    pos: usize,
}
/// Hands out at most 7 bytes per call, as clap-validator's buffered test does.
unsafe extern "C" fn istream_read(s: *const clap_istream, buf: *mut c_void, size: u64) -> i64 {
    let r = unsafe { &mut *((*s).ctx as *mut Reader) };
    let n = (size as usize).min(r.data.len() - r.pos).min(7);
    unsafe { ptr::copy_nonoverlapping(r.data.as_ptr().add(r.pos), buf as *mut u8, n) };
    r.pos += n;
    n as i64
}

// ---- the plugin ---------------------------------------------------------

struct Plugin {
    p: *const clap_plugin,
    _host: Box<clap_host>,
}

impl Plugin {
    fn new(factory: &clap_plugin_factory) -> Self {
        let host = make_host();
        let desc = unsafe { (factory.get_plugin_descriptor.unwrap())(factory, 0) };
        if desc.is_null() {
            fail("no plugin descriptor");
        }
        let p = unsafe { (factory.create_plugin.unwrap())(factory, &*host, (*desc).id) };
        if p.is_null() || !unsafe { ((*p).init.unwrap())(p) } {
            fail("create_plugin/init failed");
        }
        Plugin { p, _host: host }
    }

    fn state_ext(&self) -> &clap_plugin_state {
        let e = unsafe { ((*self.p).get_extension.unwrap())(self.p, CLAP_EXT_STATE.as_ptr()) };
        if e.is_null() {
            fail("no clap.state extension");
        }
        unsafe { &*(e as *const clap_plugin_state) }
    }

    fn save(&self) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        let s = clap_ostream { ctx: &mut out as *mut Vec<u8> as *mut c_void, write: Some(ostream_write) };
        if !unsafe { (self.state_ext().save.unwrap())(self.p, &s) } {
            fail("state save failed");
        }
        out
    }

    fn load(&self, data: &[u8]) {
        let mut r = Reader { data: data.to_vec(), pos: 0 };
        let s = clap_istream { ctx: &mut r as *mut Reader as *mut c_void, read: Some(istream_read) };
        if !unsafe { (self.state_ext().load.unwrap())(self.p, &s) } {
            fail("state load failed");
        }
    }

    /// What the host does after `request_callback`.
    fn main_thread(&self) {
        if CALLBACK.swap(false, Ordering::Relaxed) {
            unsafe { ((*self.p).on_main_thread.unwrap())(self.p) };
        }
    }

    fn param(&self, id: u32) -> f64 {
        let e = unsafe { ((*self.p).get_extension.unwrap())(self.p, CLAP_EXT_PARAMS.as_ptr()) };
        if e.is_null() {
            fail("no clap.params extension");
        }
        let ext = unsafe { &*(e as *const clap_plugin_params) };
        let mut v = f64::NAN;
        if !unsafe { (ext.get_value.unwrap())(self.p, id, &mut v) } {
            fail("params get_value failed");
        }
        v
    }

    fn activate(&self, rate: f64, max_frames: u32) {
        unsafe {
            if !((*self.p).activate.unwrap())(self.p, rate, 1, max_frames) {
                fail("activate failed");
            }
            if !((*self.p).start_processing.unwrap())(self.p) {
                fail("start_processing failed");
            }
        }
    }

    /// Plays `events` (sample time, MIDI bytes) for `total` frames.
    fn render(&self, events: &[(i64, [u8; 3])], total: usize, block: usize) -> (Vec<f32>, Vec<f32>) {
        let mut left = vec![0.0f32; total + block];
        let mut right = vec![0.0f32; total + block];
        let mut ev = 0;
        let mut pos = 0usize;
        let mut steady = 0i64;
        while pos < total {
            let mut list = EventList { events: Vec::new() };
            while ev < events.len() && events[ev].0 < (pos + block) as i64 {
                let time = (events[ev].0 - pos as i64).max(0) as u32;
                list.events.push(clap_event_midi {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_midi>() as u32,
                        time,
                        space_id: CLAP_CORE_EVENT_SPACE_ID,
                        type_: CLAP_EVENT_MIDI,
                        flags: 0,
                    },
                    port_index: 0,
                    data: events[ev].1,
                });
                ev += 1;
            }
            let in_events = clap_input_events {
                ctx: &list as *const EventList as *mut c_void,
                size: Some(in_size),
                get: Some(in_get),
            };
            let out_events = clap_output_events { ctx: ptr::null_mut(), try_push: Some(out_push) };
            let mut chans = [left[pos..].as_mut_ptr(), right[pos..].as_mut_ptr()];
            let mut out = clap_audio_buffer {
                data32: chans.as_mut_ptr(),
                data64: ptr::null_mut(),
                channel_count: 2,
                latency: 0,
                constant_mask: 0,
            };
            let proc_ = clap_process {
                steady_time: steady,
                frames_count: block as u32,
                transport: ptr::null(),
                audio_inputs: ptr::null(),
                audio_outputs: &mut out,
                audio_inputs_count: 0,
                audio_outputs_count: 1,
                in_events: &in_events,
                out_events: &out_events,
            };
            let status = unsafe { ((*self.p).process.unwrap())(self.p, &proc_) };
            if status == CLAP_PROCESS_ERROR {
                fail("process returned an error");
            }
            pos += block;
            steady += block as i64;
        }
        left.truncate(total);
        right.truncate(total);
        (left, right)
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

fn write_wav(path: &str, l: &[f32], r: &[f32], rate: u32) -> std::io::Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let bytes = l.len() as u32 * 8;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + bytes).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&3u16.to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&rate.to_le_bytes())?;
    f.write_all(&(rate * 8).to_le_bytes())?;
    f.write_all(&8u16.to_le_bytes())?;
    f.write_all(&32u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&bytes.to_le_bytes())?;
    for i in 0..l.len() {
        f.write_all(&l[i].to_le_bytes())?;
        f.write_all(&r[i].to_le_bytes())?;
    }
    f.flush()
}

fn parse_u32(s: &str) -> u32 {
    let r = match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16),
        None => s.parse(),
    };
    r.unwrap_or_else(|_| usage())
}

/// Loads the plugin binary (kept loaded) and calls `clap_entry.init`.
fn load_entry(clap_path: &str) -> &'static clap_plugin_entry {
    let lib = unsafe { libloading::Library::new(clap_path) }.unwrap_or_else(|e| fail(&format!("{clap_path}: {e}")));
    let lib: &'static libloading::Library = Box::leak(Box::new(lib));
    let entry: libloading::Symbol<*const clap_plugin_entry> =
        unsafe { lib.get(b"clap_entry\0") }.unwrap_or_else(|_| fail("no clap_entry"));
    let entry: &'static clap_plugin_entry = unsafe { &**entry };
    let path_c = CString::new(clap_path).unwrap();
    if !unsafe { (entry.init.unwrap())(path_c.as_ptr()) } {
        fail("entry init failed");
    }
    entry
}

fn factory_of(entry: &'static clap_plugin_entry) -> &'static clap_plugin_factory {
    let factory = unsafe { (entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr()) } as *const clap_plugin_factory;
    if factory.is_null() {
        fail("no plugin factory");
    }
    unsafe { &*factory }
}

/// Part `n`'s name in a saved state.
fn part_name(state: &[u8], n: usize) -> String {
    let rest = state.strip_prefix(b"FRZN").unwrap_or_else(|| fail("state without FRZN header"));
    let len = u32::from_le_bytes(rest[4..8].try_into().unwrap()) as usize;
    let project = &rest[8 + len..];
    let mut m = ferrozyn_engine::misc::master::Master::new(ferrozyn_engine::globals::SynthT::default());
    m.put_all_data(project).unwrap_or_else(|e| fail(&format!("saved project does not load: {e}")));
    m.part[n].Pname.clone()
}

/// Plays silent blocks until part 1 is named `name` (the loader is done).
fn wait_for_part(p: &Plugin, name: &str, block: usize) {
    for _ in 0..500 {
        p.render(&[], block, block);
        if part_name(&p.save(), 0) == name {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    fail(&format!("part 1 never became \"{name}\" (is \"{}\")", part_name(&p.save(), 0)));
}

fn programs_test(factory: &clap_plugin_factory, bank: u8, program: u8, name: &str) {
    let (rate, block) = (48_000usize, 256usize);
    let a = Plugin::new(factory);
    a.activate(rate as f64, block as u32);
    a.render(&[(0, [0xB0, 0, bank]), (1, [0xC0, program, 0])], block, block);
    wait_for_part(&a, name, block);
    let note = [(0, [0x90, 60, 100]), ((rate / 2) as i64, [0x80, 60, 0])];
    let (l, r) = a.render(&note, rate, block);
    let peak = l.iter().chain(r.iter()).fold(0.0f32, |m, x| m.max(x.abs()));
    if peak == 0.0 || l.iter().chain(r.iter()).any(|x| !x.is_finite()) {
        fail("the loaded program does not play");
    }
    println!("bank {bank} program {program}: \"{name}\", peak {peak:.4}");

    // An empty slot: give the loader time, then the part must be unchanged.
    a.render(&[(0, [0xB0, 32, 1]), (1, [0xC0, program, 0])], block, block);
    for _ in 0..50 {
        a.render(&[], block, block);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if part_name(&a.save(), 0) != name {
        fail("a program change to an empty slot changed the part");
    }
    let (l2, _) = a.render(&note, rate, block);
    if l2.iter().all(|x| *x == 0.0) {
        fail("the part went silent after an empty slot");
    }
    println!("upper half, empty slot: part left alone");
    drop(a);
}

fn slots_test(factory: &clap_plugin_factory, project: &str) {
    let block = 256usize;
    let data = std::fs::read(project).unwrap_or_else(|e| fail(&format!("{project}: {e}")));
    let mut m = ferrozyn_engine::misc::master::Master::new(ferrozyn_engine::globals::SynthT::default());
    m.put_all_data(&data).unwrap_or_else(|e| fail(&format!("{project}: {e}")));
    let xml = m.get_all_data();
    // The engine saves an empty <automation> section; this one binds slot 1.
    let binding = "<automation>\n<mgr-info nslots=\"16\" nautomations=\"4\" ncontrol=\"8\" />\n\
        <slot id=\"0\">\n<params midi-cc=\"74\" name=\"Volume\" />\n<automation id=\"0\">\n\
        <params path=\"/part0/Pvolume\" />\n<mapping gain=\"127\" offset=\"0\" />\n</automation>\n\
        </slot>\n";
    let at = xml.find("<automation>\n<mgr-info").unwrap_or_else(|| fail("project without <automation>"));
    let end = at + xml[at..].find("</automation>").unwrap_or_else(|| fail("unclosed <automation>"));
    let bound = format!("{}{binding}{}", &xml[..at], &xml[end..]);

    let a = Plugin::new(factory);
    a.activate(48_000.0, block as u32);
    a.load(bound.as_bytes());
    for _ in 0..4 {
        a.render(&[], block, block);
        a.main_thread();
    }
    RESCANS.store(0, Ordering::Relaxed);
    let before = a.param(1);
    for _ in 0..4 {
        a.render(&[], block, block);
        a.main_thread();
    }
    if RESCANS.load(Ordering::Relaxed) != 0 {
        fail("a loaded project alone asked the host to rescan");
    }
    a.render(&[(10, [0xB0, 74, 100])], block, block);
    a.main_thread();
    let after = a.param(1);
    let want = 100.0 / 127.0;
    if RESCANS.load(Ordering::Relaxed) == 0 {
        fail("a CC on a bound slot did not ask the host to rescan");
    }
    if (after - want).abs() > 1e-6 {
        fail(&format!("slot 1 is {after} after CC 74 = 100, want {want}"));
    }
    println!("slot 1: {before} -> {after} on CC 74, host asked to rescan");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 4 && args[2] == "--gui" {
        let entry = load_entry(&args[1]);
        gui::gui_test(factory_of(entry), &args[3..]);
        unsafe { (entry.deinit.unwrap())() };
        return;
    }
    if args.len() >= 4 && args[2] == "--slots" {
        let entry = load_entry(&args[1]);
        slots_test(factory_of(entry), &args[3]);
        println!("PASS");
        return;
    }
    if args.len() >= 6 && args[2] == "--programs" {
        let entry = load_entry(&args[1]);
        programs_test(factory_of(entry), parse_u32(&args[3]) as u8, parse_u32(&args[4]) as u8, &args[5]);
        println!("PASS");
        return;
    }
    if args.len() < 4 {
        usage();
    }
    let (clap_path, project_path, out) = (&args[1], &args[2], &args[3]);
    let mut rate = 48_000u32;
    let mut block = 333usize;
    let mut seconds = 4.0f64;
    let mut notes: Vec<[f64; 4]> = Vec::new();
    let mut midi: Vec<(f64, [u8; 3])> = Vec::new();
    let mut i = 4;
    while i < args.len() {
        let a = args[i].clone();
        let mut next = || {
            i += 1;
            args.get(i).cloned().unwrap_or_else(|| usage())
        };
        match a.as_str() {
            "--rate" => rate = parse_u32(&next()),
            "--host" => block = parse_u32(&next()) as usize,
            "--seconds" => seconds = next().parse().unwrap_or_else(|_| usage()),
            "--note" => {
                let v: Vec<f64> = next().split(',').map(|x| x.parse().unwrap_or_else(|_| usage())).collect();
                if v.len() != 4 {
                    usage();
                }
                notes.push([v[0], v[1], v[2], v[3]]);
            }
            "--midi" => {
                let a = next();
                let v: Vec<&str> = a.split(',').collect();
                if v.len() != 4 {
                    usage();
                }
                let t: f64 = v[0].parse().unwrap_or_else(|_| usage());
                midi.push((t, [parse_u32(v[1]) as u8, parse_u32(v[2]) as u8, parse_u32(v[3]) as u8]));
            }
            _ => usage(),
        }
        i += 1;
    }
    if notes.is_empty() {
        notes.push([60.0, 100.0, 0.0, 1.0]);
    }

    // The same event order as ferrozyn-render: notes, then the raw messages,
    // stably sorted by time.
    let mut events: Vec<(i64, [u8; 3])> = Vec::new();
    for n in &notes {
        events.push(((n[2] * rate as f64) as i64, [0x90, n[0] as u8, n[1] as u8]));
        events.push(((n[3] * rate as f64) as i64, [0x80, n[0] as u8, 0]));
    }
    for (t, m) in &midi {
        events.push(((t * rate as f64) as i64, *m));
    }
    events.sort_by_key(|e| e.0);

    let project = std::fs::read(project_path).unwrap_or_else(|e| fail(&format!("{project_path}: {e}")));
    let total = (seconds * rate as f64) as usize;

    let entry = load_entry(clap_path);
    let factory = factory_of(entry);
    let desc = unsafe { &*(factory.get_plugin_descriptor.unwrap())(factory, 0) };
    println!("plugin: {} ({})", unsafe { CStr::from_ptr(desc.name) }.to_string_lossy(), unsafe {
        CStr::from_ptr(desc.id)
    }
    .to_string_lossy());

    // 1. The project as state before activation, then play.
    let a = Plugin::new(factory);
    a.load(&project);
    a.activate(rate as f64, block as u32);
    let (l1, r1) = a.render(&events, total, block);
    if l1.iter().chain(r1.iter()).any(|x| !x.is_finite()) {
        fail("output has NaN or inf");
    }
    let peak = l1.iter().chain(r1.iter()).fold(0.0f32, |m, x| m.max(x.abs()));
    if peak == 0.0 {
        fail("output is silent");
    }
    println!("rendered {total} frames in blocks of {block}, peak {peak:.4}");
    write_wav(out, &l1, &r1, rate).unwrap_or_else(|e| fail(&format!("{out}: {e}")));

    // 2. Save, load into a fresh instance while it is active, play again.
    let state = a.save();
    if let Ok(path) = std::env::var("FERROZYN_DUMP_STATE") {
        std::fs::write(path, &state).unwrap_or_else(|e| fail(&format!("dump: {e}")));
    }
    let again = a.save();
    if state != again {
        fail("two saves of the same state differ");
    }
    drop(a);
    let b = Plugin::new(factory);
    b.activate(rate as f64, block as u32);
    b.load(&state);
    let (l2, r2) = b.render(&events, total, block);
    if l1 != l2 || r1 != r2 {
        let diff = l1.iter().zip(&l2).chain(r1.iter().zip(&r2)).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        fail(&format!("state round trip changed the output (max diff {diff:e})"));
    }
    if b.save() != state {
        fail("state differs after a round trip");
    }
    println!("state round trip: {} bytes, output identical", state.len());
    drop(b);

    unsafe { (entry.deinit.unwrap())() };
    println!("PASS");
}
