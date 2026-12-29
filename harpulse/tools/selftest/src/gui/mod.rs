//! `--gui`: the editor in a window of ours, embedded as a host does it, while an
//! audio thread runs the plugin with the transport rolling at 120. The window's
//! id goes to stdout, so that a script can photograph and drive it. For a private
//! display only.

#[cfg(target_os = "linux")]
#[path = "x11.rs"]
mod system;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;

use std::ffi::CStr;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use clap_sys::ext::gui::{CLAP_EXT_GUI, clap_plugin_gui, clap_window, clap_window_handle};
use clap_sys::factory::plugin_factory::clap_plugin_factory;

use crate::{In, InList, Plugin, RESIZE, Song, fail};

/// What the command line asks for.
pub struct Options {
    pub seconds: f64,
    pub state: Option<String>,
    pub out: Option<String>,
    pub playing: bool,
    /// Pressed once a second (CLAP only).
    pub key: Option<u8>,
}

impl Options {
    pub fn new(args: &[String]) -> Self {
        let seconds = args.first().and_then(|s| s.parse().ok()).unwrap_or(5.0);
        let mut o = Self { seconds, state: None, out: None, playing: true, key: None };
        let mut it = args.iter().skip(1);
        while let Some(a) = it.next() {
            match a.as_str() {
                "--state" => o.out = it.next().cloned(),
                "--stopped" => o.playing = false,
                "--key" => o.key = it.next().and_then(|k| k.parse().ok()),
                _ => o.state = Some(a.clone()),
            }
        }
        o
    }
    pub fn read_state(&self) -> Option<Vec<u8>> {
        self.state.as_ref().map(|p| std::fs::read(p).unwrap_or_else(|e| fail(&format!("{p}: {e}"))))
    }
    pub fn write_state(&self, data: &[u8]) {
        if let Some(p) = &self.out {
            std::fs::write(p, data).unwrap_or_else(|e| fail(&format!("{p}: {e}")));
        }
    }
}

/// A plugin with an editor, whatever its format.
pub trait Embedded {
    fn size(&self) -> (u32, u32);
    /// The host's window as the format passes it: an id or a pointer.
    fn attach(&self, parent: usize);
    fn set_size(&self, w: u32, h: u32);
    /// What the host does on its main thread all the time.
    fn main_thread(&self);
    fn close(&self);
    /// One block at 120 beats a minute, on the audio thread.
    fn play(&self, frames: usize, playing: bool, beat: f64);
}

struct Shared<'a>(&'a dyn Embedded);
unsafe impl Send for Shared<'_> {}

fn audio(p: &Shared, playing: bool, stop: &AtomicBool) {
    let start = Instant::now();
    let mut frame = 0u64;
    while !stop.load(Relaxed) {
        let t = frame as f64 / 48_000.0;
        p.0.play(256, playing, if playing { t * 2.0 } else { 0.0 });
        frame += 256;
        let due = Duration::from_secs_f64(frame as f64 / 48_000.0);
        std::thread::sleep(due.saturating_sub(start.elapsed()));
    }
}

pub fn run(plugin: &dyn Embedded, options: &Options) {
    let (w, h) = plugin.size();
    let mut frame = system::Frame::new(w, h);
    plugin.attach(frame.parent());
    println!("editor {w}x{h}\nwindow {}", frame.id());
    std::io::stdout().flush().ok();

    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let p = Shared(plugin);
        let (stop, playing) = (&stop, options.playing);
        scope.spawn(move || {
            let p = p;
            audio(&p, playing, stop);
        });
        let end = Instant::now() + Duration::from_secs_f64(options.seconds);
        while Instant::now() < end {
            plugin.main_thread();
            frame.pump();
            let r = RESIZE.swap(0, Relaxed);
            if r != 0 {
                let (w, h) = ((r >> 32) as u32, r as u32);
                frame.resize(w, h);
                plugin.set_size(w, h);
                println!("resized {w}x{h}");
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        plugin.close();
        stop.store(true, Relaxed);
    });
    println!("closed");
}

// ---- the CLAP -------------------------------------------------------------

struct Clap<'a> {
    plugin: &'a Plugin,
    gui: &'a clap_plugin_gui,
    key: Option<u8>,
}

impl Embedded for Clap<'_> {
    fn size(&self) -> (u32, u32) {
        let (mut w, mut h) = (0, 0);
        if !unsafe { (self.gui.get_size.unwrap())(self.plugin.p, &raw mut w, &raw mut h) } {
            fail("gui.get_size failed");
        }
        (w, h)
    }
    fn attach(&self, parent: usize) {
        let api: &CStr = system::API;
        #[cfg(target_os = "linux")]
        let specific = clap_window_handle { x11: parent as _ };
        #[cfg(target_os = "windows")]
        let specific = clap_window_handle { win32: parent as _ };
        #[cfg(target_os = "macos")]
        let specific = clap_window_handle { cocoa: parent as _ };
        let parent = clap_window { api: api.as_ptr(), specific };
        unsafe {
            if !(self.gui.set_parent.unwrap())(self.plugin.p, &raw const parent)
                || !(self.gui.show.unwrap())(self.plugin.p)
            {
                fail("the editor does not open");
            }
        }
    }
    fn set_size(&self, w: u32, h: u32) {
        unsafe { (self.gui.set_size.unwrap())(self.plugin.p, w, h) };
    }
    fn main_thread(&self) {
        self.plugin.main_thread();
    }
    fn close(&self) {
        unsafe {
            (self.gui.hide.unwrap())(self.plugin.p);
            (self.gui.destroy.unwrap())(self.plugin.p);
        }
    }
    fn play(&self, frames: usize, playing: bool, beat: f64) {
        // At 120, 24000 frames to the beat.
        let new = beat % 2.0 < frames as f64 / 24_000.0;
        let events: Vec<_> = match self.key {
            Some(k) if playing && new => vec![(0, In::Midi([0x90, k, 100])), (100, In::Midi([0x80, k, 0]))],
            _ => Vec::new(),
        };
        self.plugin.block(frames, Song { tempo: 120.0, playing, beat }, &InList::new(&events), None);
    }
}

pub fn clap(factory: &clap_plugin_factory, args: &[String]) {
    let options = Options::new(args);
    let plugin = Plugin::new(factory);
    if let Some(s) = options.read_state() {
        plugin.load(&String::from_utf8_lossy(&s));
    }
    plugin.activate(48_000.0, 256);
    let gui = plugin.ext::<clap_plugin_gui>(CLAP_EXT_GUI);
    let api = system::API.as_ptr();
    unsafe {
        if !(gui.is_api_supported.unwrap())(plugin.p, api, false) || !(gui.create.unwrap())(plugin.p, api, false) {
            fail("no embedded window");
        }
    }
    run(&Clap { plugin: &plugin, gui, key: options.key }, &options);
    options.write_state(&plugin.save());
}
