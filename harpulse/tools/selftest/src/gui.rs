//! `--gui`: the editor in an X11 window of ours, embedded as a host does it,
//! while an audio thread runs the plugin with the transport rolling at 120.
//! The window's id goes to stdout, so that a script can photograph and drive
//! it. For a private Xvfb only.

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use clap_sys::ext::gui::{CLAP_EXT_GUI, CLAP_WINDOW_API_X11, clap_plugin_gui, clap_window, clap_window_handle};
use clap_sys::factory::plugin_factory::clap_plugin_factory;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{Atom, AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt, CreateWindowAux, EventMask, PropMode, Window, WindowClass};
use x11rb::wrapper::ConnectionExt as _;

use crate::{InList, Plugin, RESIZE, Song, fail};

struct Shared(*const Plugin);
unsafe impl Send for Shared {}

fn audio(p: &Shared, playing: bool, stop: &AtomicBool) {
    let p = unsafe { &*p.0 };
    let start = Instant::now();
    let (mut frame, none) = (0u64, InList::new(&[]));
    while !stop.load(Relaxed) {
        let t = frame as f64 / 48_000.0;
        p.block(256, Song { tempo: 120.0, playing, beat: if playing { t * 2.0 } else { 0.0 } }, &none, None);
        frame += 256;
        let due = Duration::from_secs_f64(frame as f64 / 48_000.0);
        std::thread::sleep(due.saturating_sub(start.elapsed()));
    }
}

pub fn run(factory: &clap_plugin_factory, args: &[String]) {
    let seconds: f64 = args.first().and_then(|s| s.parse().ok()).unwrap_or(5.0);
    let (mut state, mut out, mut playing) = (None, None, true);
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--state" => out = it.next().cloned(),
            "--stopped" => playing = false,
            _ => state = Some(a.clone()),
        }
    }
    let plugin = Plugin::new(factory);
    if let Some(p) = &state {
        plugin.load(&std::fs::read_to_string(p).unwrap_or_else(|e| fail(&format!("{p}: {e}"))));
    }
    plugin.activate(48_000.0, 256);
    let gui = plugin.ext::<clap_plugin_gui>(CLAP_EXT_GUI);
    let api = CLAP_WINDOW_API_X11.as_ptr();
    let (mut w, mut h) = (0u32, 0u32);
    unsafe {
        if !(gui.is_api_supported.unwrap())(plugin.p, api, false) || !(gui.create.unwrap())(plugin.p, api, false) {
            fail("no embedded X11 window");
        }
        if !(gui.get_size.unwrap())(plugin.p, &raw mut w, &raw mut h) {
            fail("gui.get_size failed");
        }
    }

    let (c, screen) = x11rb::connect(None).unwrap_or_else(|e| fail(&format!("X11: {e}")));
    let screen = &c.setup().roots[screen];
    let win = c.generate_id().unwrap();
    let aux = CreateWindowAux::new().background_pixel(screen.black_pixel).event_mask(EventMask::STRUCTURE_NOTIFY);
    c.create_window(0, win, screen.root, 0, 0, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, 0, &aux).unwrap();
    c.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, b"selftest").unwrap();
    c.map_window(win).unwrap();
    c.flush().unwrap();
    unsafe {
        let parent = clap_window { api, specific: clap_window_handle { x11: u64::from(win) } };
        if !(gui.set_parent.unwrap())(plugin.p, &raw const parent) || !(gui.show.unwrap())(plugin.p) {
            fail("the editor does not open");
        }
    }
    println!("editor {w}x{h}\nwindow {win}");
    std::io::stdout().flush().ok();

    let target = std::env::var_os("TEST_DROP").map(|_| Target::new(&c, screen.root, w as i16 + 40));

    let stop = Arc::new(AtomicBool::new(false));
    let thread = {
        let (p, stop) = (Shared(&raw const plugin), Arc::clone(&stop));
        std::thread::spawn(move || {
            let p = p;
            audio(&p, playing, &stop);
        })
    };
    let end = Instant::now() + Duration::from_secs_f64(seconds);
    while Instant::now() < end {
        plugin.main_thread();
        while let Ok(Some(e)) = c.poll_for_event() {
            if let Some(t) = &target {
                t.event(&c, &e);
            }
        }
        let r = RESIZE.swap(0, Relaxed);
        if r != 0 {
            let (w, h) = ((r >> 32) as u32, r as u32);
            c.configure_window(win, &ConfigureWindowAux::new().width(w).height(h)).unwrap();
            c.flush().unwrap();
            unsafe { (gui.set_size.unwrap())(plugin.p, w, h) };
            println!("resized {w}x{h}");
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    if let Some(path) = out {
        std::fs::write(&path, plugin.save()).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
    }
    unsafe {
        (gui.hide.unwrap())(plugin.p);
        (gui.destroy.unwrap())(plugin.p);
    }
    stop.store(true, Relaxed);
    thread.join().ok();
    println!("closed");
}

/// A window beside the editor that takes dropped files (`TEST_DROP`)
/// and prints what it is given.
struct Target {
    win: Window,
    aware: [Atom; 7],
}

impl Target {
    fn new<C: Connection>(c: &C, root: Window, x: i16) -> Self {
        let atom = |n: &str| c.intern_atom(false, n.as_bytes()).unwrap().reply().unwrap().atom;
        let aware =
            ["XdndAware", "XdndPosition", "XdndStatus", "XdndDrop", "XdndFinished", "XdndSelection", "text/uri-list"]
                .map(atom);
        let win = c.generate_id().unwrap();
        c.create_window(0, win, root, x, 0, 200, 200, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new())
            .unwrap();
        c.change_property32(PropMode::REPLACE, win, aware[0], AtomEnum::ATOM, &[5]).unwrap();
        c.map_window(win).unwrap();
        c.flush().unwrap();
        Self { win, aware }
    }

    fn event<C: Connection>(&self, c: &C, e: &Event) {
        let [_, position, status, drop, finished, selection, uris] = self.aware;
        match e {
            Event::ClientMessage(m) if m.window == self.win => {
                let from = m.data.as_data32()[0];
                if m.type_ == position {
                    let d = [self.win, 1, 0, 0, m.data.as_data32()[4]];
                    c.send_event(false, from, EventMask::NO_EVENT, ClientMessageEvent::new(32, from, status, d)).unwrap();
                } else if m.type_ == drop {
                    c.convert_selection(self.win, selection, uris, uris, x11rb::CURRENT_TIME).unwrap();
                    let d = [self.win, 1, 0, 0, 0];
                    c.flush().unwrap();
                    std::thread::sleep(Duration::from_millis(200));
                    c.send_event(false, from, EventMask::NO_EVENT, ClientMessageEvent::new(32, from, finished, d)).unwrap();
                }
                c.flush().unwrap();
            }
            Event::SelectionNotify(n) if n.requestor == self.win => {
                let r = c.get_property(true, self.win, uris, AtomEnum::ANY, 0, 4096).unwrap().reply().unwrap();
                println!("dropped {}", String::from_utf8_lossy(&r.value).trim());
            }
            _ => {}
        }
    }
}
