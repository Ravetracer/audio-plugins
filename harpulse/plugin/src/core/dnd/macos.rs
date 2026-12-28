//! A dragging session of the view the pointer is in. AppKit runs it; this only
//! starts it and tells the view when it is over.

use std::cell::RefCell;
use std::ffi::CString;
use std::path::PathBuf;
use std::sync::OnceLock;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, ClassBuilder, NSObject, ProtocolObject, Sel};
use objc2::{AllocAnyThread, ClassType, MainThreadMarker, msg_send, sel};
use objc2_app_kit::{NSApplication, NSDragOperation, NSDraggingItem, NSEvent, NSView, NSWorkspace};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, NSURL};

thread_local! {
    /// The view being dragged from. It never sees the button go up, since the
    /// session takes the pointer.
    static FROM: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };
}

/// Starts dragging `file`; the button is down already.
#[allow(clippy::needless_pass_by_value)]
pub fn start(file: PathBuf) {
    if FROM.with_borrow(Option::is_some) || begin(&file).is_none() {
        log::warn!("{}: drag and drop did not start", crate::product::NAME);
    }
}

fn begin(file: &std::path::Path) -> Option<()> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    // The event the editor is being told about right now.
    let event = app.currentEvent()?;
    let content = event.window(MainThreadMarker::new()?)?.contentView()?;
    let at = event.locationInWindow();
    let view = content.hitTest(at)?;

    let path = NSString::from_str(file.to_str()?);
    let url = NSURL::fileURLWithPath(&path);
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&path);
    let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), ProtocolObject::from_ref(&*url));
    let here = view.convertPoint_fromView(at, None);
    let size = NSSize::new(32.0, 32.0);
    let frame = NSRect::new(NSPoint::new(here.x - 16.0, here.y - 16.0), size);
    // SAFETY: an image is what the frame's contents may be.
    unsafe { item.setDraggingFrame_contents(frame, Some(&icon)) };

    // SAFETY: a plain object of our own class, which has no state.
    let source: Retained<NSObject> = unsafe {
        let new: Allocated<NSObject> = msg_send![source_class()?, alloc];
        msg_send![new, init]
    };
    let items = NSArray::from_retained_slice(&[item]);
    FROM.set(Some(view.clone()));
    // SAFETY: the arguments are what the method asks for; it keeps the source.
    let session: Option<Retained<NSObject>> = unsafe {
        msg_send![&*view, beginDraggingSessionWithItems: &*items, event: &*event, source: &*source]
    };
    if session.is_none() {
        FROM.set(None);
    }
    session.map(|_| ())
}

/// `NSDraggingSource`, registered at run time. Classes share one namespace in the
/// process, so the name carries this module's address: two formats of the plugin,
/// or two plugins built from this code, may be loaded at once.
fn source_class() -> Option<&'static AnyClass> {
    static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
    *CLASS.get_or_init(|| {
        let name = CString::new(format!("{}DragSource{:p}", crate::product::NAME, &raw const CLASS)).ok()?;
        let mut class = ClassBuilder::new(&name, NSObject::class())?;
        if let Some(p) = AnyProtocol::get(c"NSDraggingSource") {
            class.add_protocol(p);
        }
        // SAFETY: the signatures are those of the protocol.
        unsafe {
            class.add_method(
                sel!(draggingSession:sourceOperationMaskForDraggingContext:),
                offered as extern "C-unwind" fn(_, _, _, _) -> _,
            );
            class.add_method(
                sel!(draggingSession:endedAtPoint:operation:),
                ended as extern "C-unwind" fn(_, _, _, _, _),
            );
        }
        Some(class.register())
    })
}

extern "C-unwind" fn offered(_: &NSObject, _: Sel, _session: *mut AnyObject, _context: isize) -> NSDragOperation {
    NSDragOperation::Copy
}

extern "C-unwind" fn ended(_: &NSObject, _: Sel, _session: *mut AnyObject, _at: NSPoint, _: NSDragOperation) {
    let Some(view) = FROM.take() else { return };
    let app = MainThreadMarker::new().map(NSApplication::sharedApplication);
    let event: Option<Retained<NSEvent>> = app.and_then(|a| a.currentEvent());
    if let Some(event) = event {
        view.mouseUp(&event);
    }
}
