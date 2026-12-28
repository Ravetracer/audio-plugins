//! Parented VST3 editor (`IPlugView`) over the same [`Editor`] trait CLAP uses.
//!
//! Host flow: `createView("editor")` → `attached(parent, HWND|NSView|…)` →
//! `Editor::open` (baseview/Slint) → `removed` → `Editor::close`.

use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use aura_core::editor::{Editor, EditorBridge, PluginContext, RawWindowHandle};
use aura_params::Params;
use vst3::Steinberg::Vst::RestartFlags_::kParamValuesChanged;
use vst3::Steinberg::Vst::{IComponentHandler, IComponentHandlerTrait, ParamID, ParamValue};
use vst3::Steinberg::kPlatformTypeHWND;
use vst3::Steinberg::kPlatformTypeNSView;
use vst3::Steinberg::kPlatformTypeX11EmbedWindowID;
use vst3::Steinberg::{
    FIDString, IPlugFrame, IPlugFrameTrait, IPlugView, IPlugViewContentScaleSupport,
    IPlugViewContentScaleSupportTrait, IPlugViewTrait, TBool, ViewRect, char16, int16, int32,
    kInvalidArgument, kResultFalse, kResultOk, tresult,
};
use vst3::{Class, ComRef, ComWrapper};

// ---------------------------------------------------------------------------
// Shared GUI state (Component + PlugView)
// ---------------------------------------------------------------------------

/// Shared between the VST3 component and its `IPlugView` instance(s).
pub(crate) struct GuiState {
    pub editor: Mutex<Option<Box<dyn Editor>>>,
    pub params: Arc<dyn Params>,
    pub sample_rate: Mutex<f64>,
    /// Host `IComponentHandler` for begin/perform/endEdit (raw; host-owned).
    pub handler: Mutex<Option<*mut IComponentHandler>>,
    /// Host frame for resize (optional; raw; host-owned).
    pub frame: Mutex<Option<*mut IPlugFrame>>,
    /// Host content scale — `setContentScaleFactor`, or the OS-DPI hint the
    /// editor adopts on Windows when the host never calls it (Bitwig). Bits of
    /// an `f64`, default 1.0. `getSize`/`onSize` use it: physical = logical ×
    /// scale (Win/Linux), matching the rendered child.
    pub host_scale: AtomicU64,
    /// The view the host holds, for `IPlugFrame::resizeView` (raw; not counted).
    view: Mutex<Option<*mut IPlugView>>,
    /// The editor lock is held by `attached`; calling the host now would end in
    /// `onSize` waiting for it.
    opening: AtomicBool,
    /// What the editor asks of the host, until the host's thread gets to it.
    calls: Mutex<Vec<HostCall>>,
    #[cfg(target_os = "linux")]
    pump: Mutex<Option<pump::Pump>>,
}

/// A call into the host. All of them belong on its main thread.
#[derive(Clone, Copy)]
enum HostCall {
    Begin(u32),
    Perform(u32, f64),
    End(u32),
    Resize(u32, u32),
    Rescan,
}

// SAFETY: host serializes GUI-thread access; raw pointers are only used there.
unsafe impl Send for GuiState {}
unsafe impl Sync for GuiState {}

impl GuiState {
    pub(crate) fn new(params: Arc<dyn Params>) -> Arc<Self> {
        Arc::new(Self {
            editor: Mutex::new(None),
            params,
            sample_rate: Mutex::new(44_100.0),
            handler: Mutex::new(None),
            frame: Mutex::new(None),
            host_scale: AtomicU64::new(1.0f64.to_bits()),
            view: Mutex::new(None),
            opening: AtomicBool::new(false),
            calls: Mutex::new(Vec::new()),
            #[cfg(target_os = "linux")]
            pump: Mutex::new(None),
        })
    }

    /// Whether calls have to wait: the editor is just opening, or, on Linux, it
    /// runs on a thread of its own and the host lends us a timer on its main
    /// thread.
    fn defers(&self) -> bool {
        #[cfg(target_os = "linux")]
        if self.pump.lock().unwrap_or_else(PoisonError::into_inner).is_some() {
            return true;
        }
        self.opening.load(Ordering::Acquire)
    }

    fn call(&self, call: HostCall) -> bool {
        if self.defers() {
            self.calls.lock().unwrap_or_else(PoisonError::into_inner).push(call);
            return true;
        }
        self.call_now(call)
    }

    /// Makes the calls that waited. No lock is held while the host runs: it may
    /// call straight back.
    fn flush_calls(&self) {
        let calls = std::mem::take(&mut *self.calls.lock().unwrap_or_else(PoisonError::into_inner));
        for c in calls {
            self.call_now(c);
        }
    }

    fn call_now(&self, call: HostCall) -> bool {
        if let HostCall::Resize(w, h) = call {
            return self.resize_view(w, h);
        }
        let handler = *self.handler.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: host set this via setComponentHandler; valid until cleared.
        let Some(handler) = handler.and_then(|p| unsafe { ComRef::from_raw(p) }) else {
            return false;
        };
        let result = unsafe {
            match call {
                HostCall::Begin(id) => handler.beginEdit(id as ParamID),
                HostCall::Perform(id, v) => handler.performEdit(id as ParamID, v as ParamValue),
                HostCall::End(id) => handler.endEdit(id as ParamID),
                HostCall::Rescan => handler.restartComponent(kParamValuesChanged as int32),
                HostCall::Resize(..) => return false,
            }
        };
        result == kResultOk
    }

    fn resize_view(&self, w: u32, h: u32) -> bool {
        let frame = *self.frame.lock().unwrap_or_else(PoisonError::into_inner);
        let view = *self.view.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: the host keeps its frame until it calls setFrame(null).
        let (Some(frame), Some(view)) = (frame.and_then(|p| unsafe { ComRef::from_raw(p) }), view) else {
            return false;
        };
        let (pw, ph) = vst3_logical_to_host_px(w, h, self.host_scale());
        let mut rect = ViewRect { left: 0, top: 0, right: pw as int32, bottom: ph as int32 };
        unsafe { frame.resizeView(view, &raw mut rect) == kResultOk }
    }

    fn host_scale(&self) -> f64 {
        f64::from_bits(self.host_scale.load(Ordering::Relaxed))
    }

    fn set_host_scale(&self, scale: f64) {
        if scale.is_finite() && scale > 0.0 {
            self.host_scale.store(scale.to_bits(), Ordering::Relaxed);
        }
    }

    fn lock_editor(&self) -> std::sync::MutexGuard<'_, Option<Box<dyn Editor>>> {
        self.editor.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sample_rate(&self) -> f64 {
        *self
            .sample_rate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn set_sample_rate(&self, sr: f64) {
        *self
            .sample_rate
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = sr;
    }
}

// ---------------------------------------------------------------------------
// Editor ↔ host bridge
// ---------------------------------------------------------------------------

struct Vst3Bridge {
    gui: Arc<GuiState>,
}

// SAFETY: GUI-thread only; handler pointer is host-owned.
unsafe impl Send for Vst3Bridge {}
unsafe impl Sync for Vst3Bridge {}

impl EditorBridge for Vst3Bridge {
    fn begin_edit(&self, id: u32) {
        self.gui.call(HostCall::Begin(id));
    }

    fn set_param(&self, id: u32, normalized: f64) {
        self.gui.params.set_normalized(id, normalized);
        self.gui.call(HostCall::Perform(id, normalized));
    }

    fn end_edit(&self, id: u32) {
        self.gui.call(HostCall::End(id));
    }

    fn get_param(&self, id: u32) -> f64 {
        self.gui.params.get_normalized(id).unwrap_or(0.0)
    }

    fn get_param_plain(&self, id: u32) -> f64 {
        self.gui.params.get_plain(id).unwrap_or(0.0)
    }

    fn request_resize(&self, w: u32, h: u32) -> bool {
        self.gui.call(HostCall::Resize(w, h))
    }

    fn request_param_rescan(&self) {
        self.gui.call(HostCall::Rescan);
    }

    fn set_scale_hint(&self, scale: f64) {
        // Feeds `getSize` so a Windows host that never called
        // `setContentScaleFactor` still gets frame = logical × real OS DPI.
        self.gui.set_host_scale(scale);
    }
}

/// Logical editor size → host view pixels (Win/Linux × scale; macOS identity).
///
/// macOS `IPlugView` sizes are in points; the backing scale is applied by the
/// window server, so report logical there (mirrors the CLAP wrapper).
fn vst3_logical_to_host_px(lw: u32, lh: u32, scale: f64) -> (u32, u32) {
    #[cfg(target_os = "macos")]
    {
        let _ = scale;
        (lw.max(1), lh.max(1))
    }
    #[cfg(not(target_os = "macos"))]
    {
        if !scale.is_finite() || scale <= 0.0 || (scale - 1.0).abs() < f64::EPSILON {
            return (lw.max(1), lh.max(1));
        }
        let pw = (f64::from(lw.max(1)) * scale).round().max(1.0) as u32;
        let ph = (f64::from(lh.max(1)) * scale).round().max(1.0) as u32;
        (pw, ph)
    }
}

/// Host view pixels → logical editor size (inverse of the above).
fn vst3_host_px_to_logical(pw: u32, ph: u32, scale: f64) -> (u32, u32) {
    #[cfg(target_os = "macos")]
    {
        let _ = scale;
        (pw.max(1), ph.max(1))
    }
    #[cfg(not(target_os = "macos"))]
    {
        if !scale.is_finite() || scale <= 0.0 || (scale - 1.0).abs() < f64::EPSILON {
            return (pw.max(1), ph.max(1));
        }
        let lw = (f64::from(pw.max(1)) / scale).round().max(1.0) as u32;
        let lh = (f64::from(ph.max(1)) / scale).round().max(1.0) as u32;
        (lw, lh)
    }
}

// ---------------------------------------------------------------------------
// IPlugView
// ---------------------------------------------------------------------------

pub(crate) struct PlugView {
    gui: Arc<GuiState>,
}

impl PlugView {
    pub(crate) fn create(gui: Arc<GuiState>) -> *mut IPlugView {
        let wrapper = ComWrapper::new(Self { gui: Arc::clone(&gui) });
        match wrapper.to_com_ptr::<IPlugView>() {
            Some(ptr) => {
                let raw = vst3::ComPtr::into_raw(ptr);
                *gui.view.lock().unwrap_or_else(PoisonError::into_inner) = Some(raw);
                raw
            }
            None => std::ptr::null_mut(),
        }
    }
}

impl Drop for PlugView {
    fn drop(&mut self) {
        *self.gui.view.lock().unwrap_or_else(PoisonError::into_inner) = None;
        #[cfg(target_os = "linux")]
        pump::stop(&self.gui);
    }
}

impl Class for PlugView {
    type Interfaces = (IPlugView, IPlugViewContentScaleSupport);
}

fn platform_type_bytes(ptr: FIDString) -> Option<&'static [u8]> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: FIDString is a host C string for platform type tags.
    Some(unsafe { CStr::from_ptr(ptr) }.to_bytes())
}

fn supported_platform(type_: FIDString) -> bool {
    let Some(bytes) = platform_type_bytes(type_) else {
        return false;
    };
    // Compare to Steinberg constants (NUL-terminated statics).
    if cfg!(target_os = "windows") {
        bytes == unsafe { CStr::from_ptr(kPlatformTypeHWND) }.to_bytes()
    } else if cfg!(target_os = "macos") {
        bytes == unsafe { CStr::from_ptr(kPlatformTypeNSView) }.to_bytes()
    } else if cfg!(target_os = "linux") {
        bytes == unsafe { CStr::from_ptr(kPlatformTypeX11EmbedWindowID) }.to_bytes()
    } else {
        false
    }
}

fn map_parent(parent: *mut c_void, type_: FIDString) -> Option<RawWindowHandle> {
    if parent.is_null() || !supported_platform(type_) {
        return None;
    }
    if cfg!(target_os = "windows") {
        Some(RawWindowHandle::Win32(parent))
    } else if cfg!(target_os = "macos") {
        Some(RawWindowHandle::AppKit(parent))
    } else if cfg!(target_os = "linux") {
        // X11 window id passed as pointer-sized integer.
        Some(RawWindowHandle::X11(parent as u64))
    } else {
        None
    }
}

impl IPlugViewTrait for PlugView {
    unsafe fn isPlatformTypeSupported(&self, r#type: FIDString) -> tresult {
        if supported_platform(r#type) {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn attached(&self, parent: *mut c_void, r#type: FIDString) -> tresult {
        let Some(handle) = map_parent(parent, r#type) else {
            return kInvalidArgument;
        };

        let mut slot = self.gui.lock_editor();
        let Some(editor) = slot.as_mut() else {
            return kResultFalse;
        };

        let params = Arc::clone(&self.gui.params);
        let bridge = Arc::new(Vst3Bridge {
            gui: Arc::clone(&self.gui),
        });
        let ctx = PluginContext::new(params)
            .with_bridge(bridge)
            .with_sample_rate(self.gui.sample_rate());
        self.gui.opening.store(true, Ordering::Release);
        editor.open(handle, ctx);
        editor.show();
        self.gui.opening.store(false, Ordering::Release);
        drop(slot);
        if !self.gui.defers() {
            self.gui.flush_calls();
        }
        kResultOk
    }

    unsafe fn removed(&self) -> tresult {
        if let Some(editor) = self.gui.lock_editor().as_mut() {
            editor.close();
        }
        kResultOk
    }

    unsafe fn onWheel(&self, _distance: f32) -> tresult {
        kResultFalse
    }

    unsafe fn onKeyDown(&self, _key: char16, _keyCode: int16, _modifiers: int16) -> tresult {
        kResultFalse
    }

    unsafe fn onKeyUp(&self, _key: char16, _keyCode: int16, _modifiers: int16) -> tresult {
        kResultFalse
    }

    unsafe fn getSize(&self, size: *mut ViewRect) -> tresult {
        if size.is_null() {
            return kInvalidArgument;
        }
        let (w, h) = self
            .gui
            .lock_editor()
            .as_ref()
            .map_or((320, 200), |e| e.size());
        // Editor size is logical; VST3 hosts on Win/Linux size the view in
        // physical pixels = logical × content scale (macOS stays logical).
        let (pw, ph) = vst3_logical_to_host_px(w, h, self.gui.host_scale());
        // SAFETY: non-null host out-struct.
        unsafe {
            *size = ViewRect {
                left: 0,
                top: 0,
                right: pw as int32,
                bottom: ph as int32,
            };
        }
        kResultOk
    }

    unsafe fn onSize(&self, newSize: *mut ViewRect) -> tresult {
        if newSize.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: non-null host struct for this call.
        let rect = unsafe { &*newSize };
        let pw = (rect.right - rect.left).max(1) as u32;
        let ph = (rect.bottom - rect.top).max(1) as u32;
        // Host passes physical pixels; Editor::set_size is logical.
        let (w, h) = vst3_host_px_to_logical(pw, ph, self.gui.host_scale());
        let mut slot = self.gui.lock_editor();
        let Some(editor) = slot.as_mut() else {
            return kResultFalse;
        };
        if editor.set_size(w, h) {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn onFocus(&self, _state: TBool) -> tresult {
        kResultOk
    }

    unsafe fn setFrame(&self, frame: *mut IPlugFrame) -> tresult {
        *self
            .gui
            .frame
            .lock()
            .unwrap_or_else(PoisonError::into_inner) =
            if frame.is_null() { None } else { Some(frame) };
        #[cfg(target_os = "linux")]
        {
            pump::stop(&self.gui);
            // SAFETY: the host's frame, checked for null by from_raw.
            if let Some(frame) = unsafe { ComRef::from_raw(frame) } {
                pump::start(&self.gui, frame);
            }
        }
        kResultOk
    }

    unsafe fn canResize(&self) -> tresult {
        let can = self
            .gui
            .lock_editor()
            .as_ref()
            .is_some_and(|e| e.can_resize());
        if can { kResultOk } else { kResultFalse }
    }

    unsafe fn checkSizeConstraint(&self, rect: *mut ViewRect) -> tresult {
        if rect.is_null() {
            return kInvalidArgument;
        }
        let slot = self.gui.lock_editor();
        let Some(editor) = slot.as_ref() else {
            return kResultOk;
        };
        let (min_w, min_h) = editor.min_size();
        let (max_w, max_h) = editor.max_size();
        let scale = self.gui.host_scale();
        // SAFETY: non-null host in/out rect.
        let r = unsafe { &mut *rect };
        // Host rect is physical; clamp in logical space then convert back.
        let pw = (r.right - r.left).max(1) as u32;
        let ph = (r.bottom - r.top).max(1) as u32;
        let (mut w, mut h) = vst3_host_px_to_logical(pw, ph, scale);
        w = w.clamp(min_w.max(1), max_w);
        h = h.clamp(min_h.max(1), max_h);
        let (pw, ph) = vst3_logical_to_host_px(w, h, scale);
        r.right = r.left + pw as int32;
        r.bottom = r.top + ph as int32;
        kResultOk
    }
}

impl IPlugViewContentScaleSupportTrait for PlugView {
    unsafe fn setContentScaleFactor(&self, factor: f32) -> tresult {
        let scale = f64::from(factor);
        if !scale.is_finite() || scale <= 0.0 {
            return kResultFalse;
        }
        // Store for getSize/onSize and drive the editor's render scale. This
        // also flags host-driven scale so the editor's Windows OS-DPI fallback
        // stands down (no double scaling).
        self.gui.set_host_scale(scale);
        if let Some(editor) = self.gui.lock_editor().as_mut() {
            editor.set_scale(scale);
        }
        kResultOk
    }
}

/// On Linux the editor's window has a thread of its own, and VST3 wants every
/// call on the main thread. The host's run loop gives us a timer there.
#[cfg(target_os = "linux")]
mod pump {
    use super::{Arc, Class, ComRef, ComWrapper, GuiState, IPlugFrame, PoisonError};
    use std::sync::Weak;
    use vst3::ComPtr;
    use vst3::Steinberg::Linux::{IRunLoop, IRunLoopTrait, ITimerHandler, ITimerHandlerTrait};
    use vst3::Steinberg::kResultOk;

    const EVERY_MS: u64 = 16;

    pub(super) struct Pump {
        run_loop: ComPtr<IRunLoop>,
        timer: ComPtr<ITimerHandler>,
    }

    struct Timer(Weak<GuiState>);

    impl Class for Timer {
        type Interfaces = (ITimerHandler,);
    }

    impl ITimerHandlerTrait for Timer {
        unsafe fn onTimer(&self) {
            if let Some(gui) = self.0.upgrade() {
                gui.flush_calls();
            }
        }
    }

    pub(super) fn start(gui: &Arc<GuiState>, frame: ComRef<'_, IPlugFrame>) {
        let Some(run_loop) = frame.cast::<IRunLoop>() else { return };
        let timer = ComWrapper::new(Timer(Arc::downgrade(gui)));
        let Some(timer) = timer.to_com_ptr::<ITimerHandler>() else { return };
        if unsafe { run_loop.registerTimer(timer.as_ptr(), EVERY_MS) } == kResultOk {
            *gui.pump.lock().unwrap_or_else(PoisonError::into_inner) = Some(Pump { run_loop, timer });
        }
    }

    pub(super) fn stop(gui: &GuiState) {
        let pump = gui.pump.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(p) = pump {
            unsafe { p.run_loop.unregisterTimer(p.timer.as_ptr()) };
            // What the editor said last, a gesture's end above all.
            gui.flush_calls();
        }
    }
}
