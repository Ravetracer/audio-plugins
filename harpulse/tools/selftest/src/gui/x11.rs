//! The window on Linux, over X11.

use std::ffi::CStr;
use std::time::Duration;

use clap_sys::ext::gui::CLAP_WINDOW_API_X11;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{Atom, AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt, CreateWindowAux, EventMask, PropMode, Window, WindowClass};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::fail;

pub const API: &CStr = CLAP_WINDOW_API_X11;

pub struct Frame {
    c: RustConnection,
    win: Window,
    target: Option<Target>,
}

impl Frame {
    pub fn new(w: u32, h: u32) -> Self {
        let (c, screen) = x11rb::connect(None).unwrap_or_else(|e| fail(&format!("X11: {e}")));
        let screen = &c.setup().roots[screen];
        let (root, black) = (screen.root, screen.black_pixel);
        let win = c.generate_id().unwrap();
        let aux = CreateWindowAux::new().background_pixel(black).event_mask(EventMask::STRUCTURE_NOTIFY);
        c.create_window(0, win, root, 0, 0, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, 0, &aux).unwrap();
        c.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, b"selftest").unwrap();
        c.map_window(win).unwrap();
        c.flush().unwrap();
        let target = std::env::var_os("TEST_DROP").map(|_| Target::new(&c, root, w as i16 + 40));
        Self { c, win, target }
    }
    pub fn parent(&self) -> usize {
        self.win as usize
    }
    pub fn id(&self) -> String {
        self.win.to_string()
    }
    pub fn pump(&mut self) {
        while let Ok(Some(e)) = self.c.poll_for_event() {
            if let Some(t) = &self.target {
                t.event(&self.c, &e);
            }
        }
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        self.c.configure_window(self.win, &ConfigureWindowAux::new().width(w).height(h)).unwrap();
        self.c.flush().unwrap();
    }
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
