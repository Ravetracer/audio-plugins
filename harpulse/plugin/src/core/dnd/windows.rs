//! OLE drag and drop. `DoDragDrop` runs a message loop of its own until the
//! button goes up, which must not happen inside one of the editor's callbacks;
//! so it runs on a thread of its own that shares the editor's input queue.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, LPARAM, S_OK, WPARAM,
};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize,
    OleUninitialize,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetCapture, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, PostMessageW, SM_SWAPBUTTON, WM_LBUTTONUP};
use windows::core::{BOOL, HRESULT, PCWSTR, implement};

static BUSY: AtomicBool = AtomicBool::new(false);

/// Starts dragging `file`; the button is down already.
pub fn start(file: PathBuf) {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    // The editor took the pointer when the button went down.
    let (window, thread) = unsafe { (GetCapture().0 as usize, GetCurrentThreadId()) };
    let run = move || {
        if let Err(e) = drag(&file, thread) {
            log::warn!("{}: drag and drop: {e}", crate::product::NAME);
        }
        // The drag took the pointer, so the window never saw the button go up.
        if window != 0 {
            unsafe { PostMessageW(Some(HWND(window as *mut _)), WM_LBUTTONUP, WPARAM(0), LPARAM(0)) }.ok();
        }
        BUSY.store(false, Relaxed);
    };
    if std::thread::Builder::new().name(format!("{}-drag", crate::product::KEY)).spawn(run).is_err() {
        BUSY.store(false, Relaxed);
    }
}

fn drag(file: &Path, editor: u32) -> windows::core::Result<()> {
    unsafe {
        OleInitialize(None)?;
        let me = GetCurrentThreadId();
        // Without this the thread neither sees the button nor may take the pointer.
        let joined = AttachThreadInput(me, editor, true).as_bool();
        let result = offer(file);
        if joined {
            let _ = AttachThreadInput(me, editor, false);
        }
        OleUninitialize();
        result
    }
}

unsafe fn offer(file: &Path) -> windows::core::Result<()> {
    let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    // The shell's own idea of a dragged file, as from its windows.
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None)? };
    let data: IDataObject = unsafe { item.BindToHandler(None, &BHID_DataObject)? };
    let source: IDropSource = Source.into();
    let mut effect = DROPEFFECT_NONE;
    unsafe { DoDragDrop(&data, &source, DROPEFFECT_COPY, &raw mut effect) }.ok()
}

/// The left button as it is. What `DoDragDrop` passes on is the thread's idea of the
/// keys, and `AttachThreadInput` resets that: the drag would end at once.
fn button_held() -> bool {
    unsafe {
        // This one asks for the button of the mouse, not for what it means.
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(i32::from(button.0)) < 0
    }
}

#[implement(IDropSource)]
struct Source;

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, _keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if !button_held() {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}
