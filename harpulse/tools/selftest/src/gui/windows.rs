//! The window on Windows. It has no frame and sits at the corner of the screen, so
//! that a script finds its way about in it.

use std::ffi::CStr;
use std::ptr;

use clap_sys::ext::gui::CLAP_WINDOW_API_WIN32;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINTL, WPARAM};
use windows::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop,
    ReleaseStgMedium,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, RegisterClassW, SWP_NOMOVE,
    SWP_NOZORDER, SetWindowPos, TranslateMessage, WNDCLASSW, WS_CLIPCHILDREN, WS_POPUP, WS_VISIBLE,
};
use windows::core::{Ref, implement, w};

use crate::fail;

pub const API: &CStr = CLAP_WINDOW_API_WIN32;

pub struct Frame(HWND);

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn window(x: i32, w: u32, h: u32) -> HWND {
    unsafe {
        CreateWindowExW(
            Default::default(),
            w!("selftest"),
            w!("selftest"),
            WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN,
            x,
            0,
            w as i32,
            h as i32,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap_or_else(|e| fail(&format!("no window: {e}")))
}

impl Frame {
    pub fn new(w: u32, h: u32) -> Self {
        unsafe {
            // Main threads of hosts have this done.
            OleInitialize(None).ok();
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: GetModuleHandleW(None).unwrap().into(),
                lpszClassName: w!("selftest"),
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                ..Default::default()
            };
            RegisterClassW(&raw const class);
        }
        if std::env::var_os("TEST_DROP").is_some() {
            let target: IDropTarget = Target.into();
            unsafe { RegisterDragDrop(window(w as i32 + 40, 200, 200), &target) }
                .unwrap_or_else(|e| fail(&format!("no drop target: {e}")));
        }
        Self(window(0, w, h))
    }
    pub fn parent(&self) -> usize {
        self.0.0 as usize
    }
    pub fn id(&self) -> String {
        format!("{:#x}", self.parent())
    }
    pub fn pump(&mut self) {
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&raw mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&raw const m);
                DispatchMessageW(&raw const m);
            }
        }
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        unsafe { SetWindowPos(self.0, None, 0, 0, w as i32, h as i32, SWP_NOMOVE | SWP_NOZORDER) }.ok();
    }
}

/// A window beside the editor that takes dropped files (`TEST_DROP`)
/// and prints what it is given.
#[implement(IDropTarget)]
struct Target;

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, _: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        println!("a drag comes in");
        unsafe { *effect = DROPEFFECT_COPY };
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        unsafe { *effect = DROPEFFECT_COPY };
        Ok(())
    }
    fn DragLeave(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        unsafe { *effect = DROPEFFECT_COPY };
        match data.ok().and_then(|d| unsafe { d.GetData(&raw const format) }) {
            Ok(mut medium) => unsafe {
                let mut name = [0u16; 512];
                let n = DragQueryFileW(HDROP(medium.u.hGlobal.0), 0, Some(&mut name));
                println!("dropped {}", String::from_utf16_lossy(&name[..n as usize]));
                ReleaseStgMedium(&raw mut medium);
            },
            Err(e) => println!("a drop without a file: {e}"),
        }
        Ok(())
    }
}
