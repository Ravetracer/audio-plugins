//! Dragging a file out of the window (XDND, the source side).
//!
//! The toolkit has no drag source, so one runs here on its own X connection
//! and thread: it follows the pointer, tells the window under it what is on
//! offer, and hands over the file's address when the button goes up. Nothing
//! is grabbed; if anything goes wrong the drag simply ends.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, KeyButMask, PropMode,
    SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, Window, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;

static BUSY: AtomicBool = AtomicBool::new(false);

/// How long a target may take to fetch the file's address.
const PATIENCE: Duration = Duration::from_secs(4);

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        XdndAware, XdndProxy, XdndSelection, XdndEnter, XdndPosition, XdndStatus, XdndLeave, XdndDrop, XdndFinished,
        XdndActionCopy,
        TARGETS,
        URI: b"text/uri-list",
        PLAIN: b"text/plain",
    }
}

/// Starts dragging `file`; the button is down already.
pub fn start(file: PathBuf) {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    let run = move || {
        if let Err(e) = drag(&file) {
            log::warn!("{}: drag and drop: {e}", crate::product::NAME);
        }
        BUSY.store(false, Relaxed);
    };
    if std::thread::Builder::new().name(format!("{}-drag", crate::product::KEY)).spawn(run).is_err() {
        BUSY.store(false, Relaxed);
    }
}

pub fn uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::from("file://");
    for b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(b) {
            s.push(char::from(*b));
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

type Fail = Box<dyn std::error::Error>;

struct Target {
    /// The window the pointer is over, and where its messages go.
    window: Window,
    to: Window,
    version: u32,
    accepts: bool,
    /// A position was sent and not answered yet.
    waiting: bool,
}

fn drag(file: &Path) -> Result<(), Fail> {
    let (c, screen) = x11rb::connect(None)?;
    let root = c.setup().roots[screen].root;
    let a = Atoms::new(&c)?.reply()?;
    let me = c.generate_id()?;
    c.create_window(
        0,
        me,
        root,
        -10,
        -10,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        x11rb::COPY_FROM_PARENT,
        &CreateWindowAux::new().override_redirect(1),
    )?;
    c.set_selection_owner(me, a.XdndSelection, x11rb::CURRENT_TIME)?;
    c.flush()?;

    let data = format!("{}\r\n", uri(file)).into_bytes();
    let mut target: Option<Target> = None;
    let mut last = (i16::MIN, i16::MIN);
    let mut dropped: Option<Instant> = None;
    loop {
        while let Some(e) = c.poll_for_event()? {
            match e {
                Event::ClientMessage(m) if m.type_ == a.XdndStatus => {
                    let d = m.data.as_data32();
                    if let Some(t) = target.as_mut().filter(|t| t.window == d[0]) {
                        t.accepts = d[1] & 1 != 0;
                        t.waiting = false;
                    }
                }
                Event::ClientMessage(m) if m.type_ == a.XdndFinished => return Ok(()),
                Event::SelectionRequest(r) => {
                    let property = if r.property == x11rb::NONE { r.target } else { r.property };
                    let ok = if r.target == a.TARGETS {
                        c.change_property32(PropMode::REPLACE, r.requestor, property, AtomEnum::ATOM, &[
                            a.TARGETS, a.URI, a.PLAIN,
                        ])?;
                        true
                    } else if r.target == a.URI || r.target == a.PLAIN {
                        c.change_property8(PropMode::REPLACE, r.requestor, property, r.target, &data)?;
                        true
                    } else {
                        false
                    };
                    let answer = SelectionNotifyEvent {
                        response_type: SELECTION_NOTIFY_EVENT,
                        sequence: 0,
                        time: r.time,
                        requestor: r.requestor,
                        selection: r.selection,
                        target: r.target,
                        property: if ok { property } else { x11rb::NONE },
                    };
                    c.send_event(false, r.requestor, EventMask::NO_EVENT, answer)?;
                    c.flush()?;
                }
                _ => {}
            }
        }
        if let Some(t) = dropped {
            if t.elapsed() > PATIENCE {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }

        let p = c.query_pointer(root)?.reply()?;
        let down = p.mask.contains(KeyButMask::BUTTON1);
        let here = (p.root_x, p.root_y);
        if here != last || !down {
            let under = find(&c, &a, root)?;
            if target.as_ref().map(|t| t.window) != under.as_ref().map(|t| t.window) {
                if let Some(t) = &target {
                    send(&c, t, a.XdndLeave, [me, 0, 0, 0])?;
                }
                target = under;
                if let Some(t) = &target {
                    send(&c, t, a.XdndEnter, [me, t.version.min(5) << 24, a.URI, a.PLAIN])?;
                }
            }
        }
        if let Some(t) = &mut target {
            if !t.waiting && here != last {
                #[allow(clippy::cast_sign_loss)]
                let at = u32::from(here.0 as u16) << 16 | u32::from(here.1 as u16);
                send5(&c, t, a.XdndPosition, [me, 0, at, x11rb::CURRENT_TIME, a.XdndActionCopy])?;
                t.waiting = true;
                last = here;
            }
        } else {
            last = here;
        }
        if !down {
            // The target may still be thinking about the last position.
            if let Some(t) = &target {
                let from = Instant::now();
                let mut ok = t.accepts;
                while t.waiting && from.elapsed() < Duration::from_millis(400) {
                    if let Some(Event::ClientMessage(m)) = c.poll_for_event()?
                        && m.type_ == a.XdndStatus
                    {
                        ok = m.data.as_data32()[1] & 1 != 0;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                if ok {
                    send(&c, t, a.XdndDrop, [me, 0, x11rb::CURRENT_TIME, 0])?;
                    dropped = Some(Instant::now());
                    continue;
                }
                send(&c, t, a.XdndLeave, [me, 0, 0, 0])?;
            }
            c.flush()?;
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn send<C: Connection>(c: &C, t: &Target, kind: Atom, d: [u32; 4]) -> Result<(), Fail> {
    send5(c, t, kind, [d[0], d[1], d[2], d[3], 0])
}

fn send5<C: Connection>(c: &C, t: &Target, kind: Atom, d: [u32; 5]) -> Result<(), Fail> {
    c.send_event(false, t.to, EventMask::NO_EVENT, ClientMessageEvent::new(32, t.window, kind, d))?;
    c.flush()?;
    Ok(())
}

/// The window under the pointer that takes drops, looking from the outside in.
fn find<C: Connection>(c: &C, a: &Atoms, root: Window) -> Result<Option<Target>, Fail> {
    let number = |w: Window, atom: Atom, kind: AtomEnum| -> Option<u32> {
        c.get_property(false, w, atom, kind, 0, 1).ok()?.reply().ok()?.value32()?.next()
    };
    let mut w = root;
    for _ in 0..32 {
        let to = number(w, a.XdndProxy, AtomEnum::WINDOW).filter(|p| *p != x11rb::NONE).unwrap_or(w);
        if let Some(version) = number(to, a.XdndAware, AtomEnum::ATOM).filter(|v| *v >= 3) {
            return Ok(Some(Target { window: w, to, version, accepts: false, waiting: false }));
        }
        // A window may close while the pointer crosses it.
        match c.query_pointer(w)?.reply() {
            Ok(p) if p.child != x11rb::NONE => w = p.child,
            _ => break,
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    #[test]
    fn addresses() {
        assert_eq!(super::uri(std::path::Path::new("/a b/ü%.mid")), "file:///a%20b/%C3%BC%25.mid");
    }
}
