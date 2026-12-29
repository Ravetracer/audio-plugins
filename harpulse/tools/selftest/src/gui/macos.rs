//! The window on macOS. There is no tool there to drive it from outside without the
//! user's leave, so it takes its steps from `TEST_STEPS`, separated by blanks:
//! `drag:x,y,x2,y2`, `sdrag:` (with Shift), `click:x,y`, `shot:file.png`, `wait:n`.

use std::ffi::CStr;
use std::time::{Duration, Instant};

use clap_sys::ext::gui::CLAP_WINDOW_API_COCOA;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEvent, NSEventMask, NSEventModifierFlags,
    NSEventType, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSPoint, NSRect, NSSize, NSString};

use crate::fail;

pub const API: &CStr = CLAP_WINDOW_API_COCOA;

enum Step {
    Mouse(NSEventType, f64, f64, bool),
    Shot(String),
    Wait,
}

pub struct Frame {
    app: Retained<NSApplication>,
    window: Retained<NSWindow>,
    view: Retained<NSView>,
    steps: std::vec::IntoIter<Step>,
    next: Instant,
}

fn steps(text: &str) -> Vec<Step> {
    let mut list = Vec::new();
    for s in text.split_whitespace() {
        let (kind, arg) = s.split_once(':').unwrap_or((s, ""));
        let n: Vec<f64> = arg.split(',').filter_map(|v| v.parse().ok()).collect();
        let shift = kind == "sdrag";
        match (kind, &n[..]) {
            ("shot", _) => list.push(Step::Shot(arg.into())),
            ("wait", [n]) => list.extend((0..*n as usize).map(|_| Step::Wait)),
            ("click", [x, y]) => list.extend([
                Step::Mouse(NSEventType::LeftMouseDown, *x, *y, false),
                Step::Mouse(NSEventType::LeftMouseUp, *x, *y, false),
            ]),
            ("drag" | "sdrag", [x, y, x2, y2]) => {
                list.push(Step::Mouse(NSEventType::MouseMoved, *x, *y, shift));
                list.push(Step::Mouse(NSEventType::LeftMouseDown, *x, *y, shift));
                for i in 1..=8 {
                    let t = f64::from(i) / 8.0;
                    list.push(Step::Mouse(NSEventType::LeftMouseDragged, x + (x2 - x) * t, y + (y2 - y) * t, shift));
                }
                list.push(Step::Mouse(NSEventType::LeftMouseUp, *x2, *y2, shift));
            }
            _ => fail(&format!("what is the step {s}")),
        }
    }
    list
}

/// The plugin's own view, which an Audio Unit has inside one of the wrapper's.
fn editor(view: &NSView) -> Option<Retained<NSView>> {
    let own = |v: &NSView| v.class().name().to_bytes().starts_with(b"BaseviewNSView");
    view.subviews().iter().find_map(|v| if own(&v) { Some(v) } else { editor(&v) })
}

impl Frame {
    pub fn new(w: u32, h: u32) -> Self {
        let mtm = MainThreadMarker::new().unwrap();
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(f64::from(w), f64::from(h)));
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect,
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str("selftest"));
        let view = NSView::initWithFrame(NSView::alloc(mtm), rect);
        window.setContentView(Some(&view));
        window.makeKeyAndOrderFront(None);
        println!("scale {}", window.backingScaleFactor());
        let steps = steps(&std::env::var("TEST_STEPS").unwrap_or_default()).into_iter();
        Self { app, window, view, steps, next: Instant::now() + Duration::from_secs(2) }
    }
    pub fn parent(&self) -> usize {
        Retained::as_ptr(&self.view) as usize
    }
    pub fn id(&self) -> String {
        self.window.windowNumber().to_string()
    }
    pub fn pump(&mut self) {
        let mode = unsafe { NSDefaultRunLoopMode };
        while let Some(e) = self.app.nextEventMatchingMask_untilDate_inMode_dequeue(
            NSEventMask::Any,
            Some(&NSDate::dateWithTimeIntervalSinceNow(0.004)),
            mode,
            true,
        ) {
            self.app.sendEvent(&e);
        }
        if Instant::now() < self.next {
            return;
        }
        self.next = Instant::now() + Duration::from_millis(60);
        match self.steps.next() {
            Some(Step::Mouse(kind, x, y, shift)) => self.mouse(kind, x, y, shift),
            Some(Step::Shot(file)) => {
                let ok = std::process::Command::new("screencapture").args(["-x", "-o", "-l", &self.id(), &file]).status();
                println!("shot {file}: {}", ok.is_ok_and(|s| s.success()));
            }
            Some(Step::Wait) | None => {}
        }
    }
    /// `x` and `y` count from the top left of the editor.
    fn mouse(&self, kind: NSEventType, x: f64, y: f64, shift: bool) {
        let at = NSPoint::new(x, self.view.bounds().size.height - y);
        let mods = if shift { NSEventModifierFlags::Shift } else { NSEventModifierFlags::empty() };
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, at, mods, 0.0, self.window.windowNumber(), None, 0, 1, 1.0,
        )
        .unwrap_or_else(|| fail("no event"));
        let Some(editor) = editor(&self.view) else { fail("the editor has no view") };
        match kind {
            NSEventType::MouseMoved => editor.mouseMoved(&event),
            NSEventType::LeftMouseDown => editor.mouseDown(&event),
            NSEventType::LeftMouseDragged => editor.mouseDragged(&event),
            _ => editor.mouseUp(&event),
        }
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        self.window.setContentSize(NSSize::new(f64::from(w), f64::from(h)));
    }
}
