//! `--gui`: opens the plugin's editor in an X11 window of ours, as a host
//! embeds it (`clap.gui` with `set_parent`), while an audio thread plays
//! the plugin in real time. Meant for a private Xvfb display: the window's
//! id goes to stdout (`window <id>`), so a script can photograph it
//! (`import -window`) and drive it (`xdotool`) while it is open.

use std::ffi::{CStr, c_void};
use std::io::Write;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::ext::gui::{CLAP_EXT_GUI, CLAP_WINDOW_API_X11, clap_plugin_gui, clap_window, clap_window_handle};
use clap_sys::plugin::clap_plugin;
use clap_sys::process::clap_process;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, CreateWindowAux, EventMask, WindowClass};
use x11rb::wrapper::ConnectionExt as _;

use crate::{EventList, Plugin, fail, in_get, in_size, out_push};

struct SendPtr(*const clap_plugin);
unsafe impl Send for SendPtr {}

fn gui_ext(p: *const clap_plugin) -> &'static clap_plugin_gui {
    let e = unsafe { ((*p).get_extension.unwrap())(p, CLAP_EXT_GUI.as_ptr()) };
    if e.is_null() {
        fail("no clap.gui extension");
    }
    unsafe { &*(e as *const clap_plugin_gui) }
}

/// Plays silence through the plugin in blocks of 256 at 48 kHz, in real
/// time, until `stop`.
fn audio_thread(p: SendPtr, stop: Arc<AtomicBool>) {
    let p = p;
    let block = 256usize;
    let mut left = vec![0.0f32; block];
    let mut right = vec![0.0f32; block];
    let start = Instant::now();
    let mut steady = 0i64;
    while !stop.load(Ordering::Relaxed) {
        let list = EventList { events: Vec::new() };
        let in_events = clap_sys::events::clap_input_events {
            ctx: &list as *const EventList as *mut c_void,
            size: Some(in_size),
            get: Some(in_get),
        };
        let out_events = clap_sys::events::clap_output_events { ctx: ptr::null_mut(), try_push: Some(out_push) };
        let mut chans = [left.as_mut_ptr(), right.as_mut_ptr()];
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
        unsafe { ((*p.0).process.unwrap())(p.0, &proc_) };
        steady += block as i64;
        let due = Duration::from_secs_f64(steady as f64 / 48_000.0);
        let now = start.elapsed();
        if due > now {
            std::thread::sleep(due - now);
        }
    }
}

/// `ferrozyn-selftest plugin.clap --gui seconds [project.xmz] [--state out]
/// [--no-audio]`.
pub fn gui_test(factory: &clap_sys::factory::plugin_factory::clap_plugin_factory, args: &[String]) {
    let seconds: f64 = args.first().and_then(|s| s.parse().ok()).unwrap_or_else(|| crate::usage());
    let mut project = None;
    let mut state_out = None;
    let mut audio = true;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--state" => {
                i += 1;
                state_out = Some(args.get(i).cloned().unwrap_or_else(|| crate::usage()));
            }
            "--no-audio" => audio = false,
            p => project = Some(p.to_owned()),
        }
        i += 1;
    }

    let plugin = Plugin::new(factory);
    if let Some(path) = &project {
        let data = std::fs::read(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
        plugin.load(&data);
    }
    plugin.activate(48_000.0, 256);

    let gui = gui_ext(plugin.p);
    let api = CLAP_WINDOW_API_X11;
    if !unsafe { (gui.is_api_supported.unwrap())(plugin.p, api.as_ptr(), false) } {
        fail("the plugin does not support embedded X11 windows");
    }
    if !unsafe { (gui.create.unwrap())(plugin.p, api.as_ptr(), false) } {
        fail("gui.create failed");
    }
    let (mut w, mut h) = (0u32, 0u32);
    if !unsafe { (gui.get_size.unwrap())(plugin.p, &mut w, &mut h) } {
        fail("gui.get_size failed");
    }

    let (conn, screen_num) = x11rb::connect(None).unwrap_or_else(|e| fail(&format!("X11: {e}")));
    let screen = &conn.setup().roots[screen_num];
    let win = conn.generate_id().unwrap_or_else(|e| fail(&format!("X11: {e}")));
    conn.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        win,
        screen.root,
        0,
        0,
        w as u16,
        h as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().background_pixel(screen.black_pixel).event_mask(EventMask::STRUCTURE_NOTIFY),
    )
    .unwrap_or_else(|e| fail(&format!("X11: {e}")));
    conn.change_property8(
        x11rb::protocol::xproto::PropMode::REPLACE,
        win,
        x11rb::protocol::xproto::AtomEnum::WM_NAME,
        x11rb::protocol::xproto::AtomEnum::STRING,
        b"Ferrozyn selftest",
    )
    .ok();
    conn.map_window(win).ok();
    conn.flush().ok();

    let parent = clap_window { api: api.as_ptr(), specific: clap_window_handle { x11: win as _ } };
    if !unsafe { (gui.set_parent.unwrap())(plugin.p, &parent) } {
        fail("gui.set_parent failed");
    }
    if !unsafe { (gui.show.unwrap())(plugin.p) } {
        fail("gui.show failed");
    }
    println!("editor {w}x{h}");
    println!("window {win}");
    std::io::stdout().flush().ok();

    let stop = Arc::new(AtomicBool::new(false));
    let audio_handle = audio.then(|| {
        let p = SendPtr(plugin.p);
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || audio_thread(p, stop))
    });

    let end = Instant::now() + Duration::from_secs_f64(seconds);
    while Instant::now() < end {
        plugin.main_thread();
        while let Ok(Some(_)) = conn.poll_for_event() {}
        std::thread::sleep(Duration::from_millis(10));
    }

    unsafe {
        (gui.hide.unwrap())(plugin.p);
        (gui.destroy.unwrap())(plugin.p);
    }
    stop.store(true, Ordering::Relaxed);
    if let Some(h) = audio_handle {
        h.join().ok();
    }
    if let Some(path) = state_out {
        let state = plugin.save();
        std::fs::write(&path, state).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
    }
    let name = unsafe { CStr::from_ptr(api.as_ptr()) }.to_string_lossy().into_owned();
    println!("closed ({name})");
}
