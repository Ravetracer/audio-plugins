//! The plugin's window: AURA's Slint window at any size, the content scaled
//! to fit. AURA's own typed editor offers three fixed zoom steps; this one
//! follows the host's resizing and the corner grip.

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError};

use aura::prelude::*;
use aura_editor::slint_window::SlintWindow;
use aura_editor::{EditorScale, RequestResizeFn, SizePolicy, SlintParentedWindow, to_physical_px};
use baseview::WindowSettings;
use baseview::dpi::{PhysicalSize, Size};
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle as Handle, WindowHandle};

use crate::editor::{self, AppWindow};
use crate::params::PluginParams;

pub use crate::product::DESIGN;
pub const ZOOM_MIN: f64 = 0.6;
pub const ZOOM_MAX: f64 = 3.0;

/// The window's size as a factor, shared by the host's calls and the UI.
#[derive(Clone)]
pub struct Zoom {
    /// The host's scale (HiDPI) and ours.
    factors: Arc<Mutex<(f64, f64)>>,
    scale: EditorScale,
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn zoomed(z: f64) -> (u32, u32) {
    ((f64::from(DESIGN.0) * z).round() as u32, (f64::from(DESIGN.1) * z).round() as u32)
}

impl Zoom {
    fn new(z: f64) -> Self {
        Self { factors: Arc::new(Mutex::new((1.0, z))), scale: EditorScale::new(z) }
    }
    fn factors(&self) -> (f64, f64) {
        *self.factors.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn get(&self) -> f64 {
        self.factors().1
    }
    pub fn size(&self) -> (u32, u32) {
        zoomed(self.get())
    }
    fn put(&self, f: (f64, f64)) {
        *self.factors.lock().unwrap_or_else(PoisonError::into_inner) = f;
        self.scale.set(f.0 * f.1);
    }
    pub fn set(&self, z: f64) {
        self.put((self.factors().0, z.clamp(ZOOM_MIN, ZOOM_MAX)));
    }
    fn set_host(&self, h: f64) {
        self.put((h, self.factors().1));
    }
}

/// The host's window, as the window library wants it.
struct Parent(Handle);

impl Parent {
    fn new(from: RawWindowHandle) -> Option<Self> {
        let handle = match from {
            #[cfg(target_os = "linux")]
            RawWindowHandle::X11(id) if id != 0 => Handle::Xlib(raw_window_handle::XlibWindowHandle::new(id)),
            #[cfg(target_os = "windows")]
            RawWindowHandle::Win32(p) => {
                Handle::Win32(raw_window_handle::Win32WindowHandle::new(std::num::NonZero::new(p as isize)?))
            }
            #[cfg(target_os = "macos")]
            RawWindowHandle::AppKit(p) => {
                Handle::AppKit(raw_window_handle::AppKitWindowHandle::new(std::ptr::NonNull::new(p)?))
            }
            _ => return None,
        };
        Some(Self(handle))
    }
}

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: the host keeps its window for as long as the editor is open.
        Ok(unsafe { WindowHandle::borrow_raw(self.0) })
    }
}

/// The scale of the screen the host's view is on. macOS sizes windows in points
/// and hosts there never pass a scale, but the editor draws and is sized in
/// pixels: without this it is half as large on a Retina screen.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy)]
struct Backing(usize);

#[cfg(target_os = "macos")]
impl Backing {
    fn new(from: RawWindowHandle) -> Self {
        Self(if let RawWindowHandle::AppKit(p) = from { p as usize } else { 0 })
    }
    fn get(self) -> f64 {
        // SAFETY: called on the main thread while the editor is open, for which
        // time the host keeps its view.
        let view = unsafe { (self.0 as *const objc2_app_kit::NSView).as_ref() };
        view.and_then(|v| v.window()).map_or(1.0, |w| w.backingScaleFactor())
    }
}

pub struct PluginEditor {
    params: Arc<PluginParams>,
    zoom: Zoom,
    window: Option<SlintParentedWindow>,
    /// The host has told its scale.
    scaled: bool,
}

// SAFETY: the window is only touched from the host's main thread, as CLAP asks.
unsafe impl Send for PluginEditor {}

impl PluginEditor {
    pub fn new(params: Arc<PluginParams>) -> Self {
        Self { params, zoom: Zoom::new(crate::settings::load().zoom), window: None, scaled: false }
    }
}

impl Editor for PluginEditor {
    fn size(&self) -> (u32, u32) {
        self.zoom.size()
    }

    fn open(&mut self, parent: RawWindowHandle, context: PluginContext) {
        self.close();
        #[cfg(target_os = "macos")]
        let backing = Backing::new(parent);
        #[cfg(target_os = "macos")]
        self.zoom.set_host(backing.get());
        let Some(parent) = Parent::new(parent) else { return };
        let scale = self.zoom.scale.get();
        let size = PhysicalSize::new(to_physical_px(DESIGN.0, scale), to_physical_px(DESIGN.1, scale));
        let options = WindowSettings::new().with_title(crate::product::NAME).with_size(size);
        #[cfg(feature = "backend-gl")]
        let options = options
            .with_gl_config(baseview::gl::GlConfig { alpha_bits: 8, ..baseview::gl::GlConfig::default() });

        let policy = SizePolicy {
            design_size: DESIGN,
            min_size: zoomed(ZOOM_MIN),
            max_size: zoomed(ZOOM_MAX),
            can_resize: true,
            scale: self.zoom.scale.clone(),
            host_driven_scale: true,
            pending_size: Arc::new(AtomicU64::new(0)),
        };
        let bridge = context.bridge.clone();
        let resize: Option<RequestResizeFn> = bridge.clone().map(|b| {
            let zoom = self.zoom.clone();
            Arc::new(move |_, _| {
                let (w, h) = zoom.size();
                b.request_resize(w, h)
            }) as RequestResizeFn
        });
        let (params, zoom) = (Arc::clone(&self.params), self.zoom.clone());
        #[cfg(target_os = "windows")]
        let host = bridge.clone();
        #[cfg(target_os = "macos")]
        let screen = self.zoom.clone();
        let tick = move |ui: &AppWindow, (): &mut ()| {
            // The window may have gone to another screen.
            #[cfg(target_os = "macos")]
            screen.set_host(backing.get());
            ui.invoke_tick();
        };
        let open = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            SlintWindow::open_parented_with_policy(
                &parent,
                options,
                (),
                move |(): &mut ()| editor::build(&params, bridge.clone(), zoom.clone()),
                tick,
                policy,
                resize,
            )
        }));
        match open {
            Ok(Ok(w)) => {
                let _ = w.resize(Size::Physical(size));
                // Some hosts on Windows never tell the scale; the window knows it.
                #[cfg(target_os = "windows")]
                if !self.scaled && w.size().scale_factor > 1.0 {
                    let by = w.size().scale_factor;
                    self.zoom.set_host(by);
                    if let Some(b) = &host {
                        b.set_scale_hint(by);
                        let (w, h) = self.zoom.size();
                        let _ = b.request_resize(w, h);
                    }
                }
                self.window = Some(w);
            }
            Ok(Err(e)) => log::error!("{}: the editor could not be opened: {e}", crate::product::NAME),
            Err(_) => log::error!("{}: the editor could not be opened", crate::product::NAME),
        }
    }

    fn close(&mut self) {
        if let Some(w) = self.window.take() {
            w.close();
            // Nothing is held down in a window that is gone.
            self.params.shared.set_keys(0);
        }
    }

    fn show(&mut self) {
        if let Some(w) = &self.window {
            let _ = w.show();
        }
    }

    fn hide(&mut self) {
        if let Some(w) = &self.window {
            let _ = w.hide();
        }
    }

    fn idle(&mut self) {
        if let Some(w) = &mut self.window {
            w.host_main_thread_callback();
        }
    }

    fn can_resize(&self) -> bool {
        true
    }

    fn min_size(&self) -> (u32, u32) {
        zoomed(ZOOM_MIN)
    }

    fn max_size(&self) -> (u32, u32) {
        zoomed(ZOOM_MAX)
    }

    fn set_scale(&mut self, factor: f64) {
        if cfg!(not(target_os = "macos")) && factor.is_finite() && factor > 0.0 {
            self.scaled = true;
            self.zoom.set_host(factor);
        }
    }

    fn set_size(&mut self, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 {
            return false;
        }
        if (width, height) != self.zoom.size() {
            self.zoom.set((f64::from(width) / f64::from(DESIGN.0)).min(f64::from(height) / f64::from(DESIGN.1)));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_from_the_host_sets_the_zoom() {
        let mut e = PluginEditor { params: Arc::default(), zoom: Zoom::new(1.0), window: None, scaled: false };
        let (w, h) = (DESIGN.0 * 3 / 2, DESIGN.1 * 3 / 2);
        assert!(e.set_size(w, h + 200));
        assert_eq!(e.size(), (w, h));
        // macOS counts in points and scales by itself.
        e.set_scale(2.0);
        let scale = if cfg!(target_os = "macos") { 1.5 } else { 3.0 };
        assert!((e.zoom.scale.get() - scale).abs() < 1e-9);
        assert!(!e.set_size(0, 5));
        e.set_size(10, 10);
        assert_eq!(e.size(), e.min_size());
    }
}
