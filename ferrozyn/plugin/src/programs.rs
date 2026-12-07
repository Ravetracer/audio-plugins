//! Bank select and program change, the way Zyn's plugin hands them to
//! MiddleWare: the audio thread queues the request, a loader thread that
//! owns the bank reads the instrument and builds the part (PADsynth tables
//! included), and the audio thread swaps the finished part in at the start
//! of a later block (`/load-part`). The old part goes back to the loader to
//! be freed.
//!
//! The bank's folders are Zyn's: the root folders and the current bank of
//! its configuration file (`~/.zynaddsubfxXML.cfg`) if there is one,
//! otherwise Zyn's defaults, plus Ferrozyn's own `banks` folders (in its
//! data folder and beside the plugin binary).
//!
//! One deliberate difference: a program change to an empty slot (or with
//! no bank) leaves the part as it is, where Zyn resets it to its defaults.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::sync::{Mutex, OnceLock};

use ferrozyn_engine::globals::SynthT;
use ferrozyn_engine::misc::bank::{self, Bank};
use ferrozyn_engine::misc::master::Master;
use ferrozyn_engine::misc::part::Part;
use ferrozyn_engine::util::PrngState;

use crate::engine::{BUFFER_SIZE, OSCIL_SIZE};

/// Requests in flight; more in one stretch are dropped.
const QUEUE: usize = 256;

pub enum Request {
    /// CC 0: `bank/msb` then `bank/bank_select`.
    BankMsb(u8),
    /// CC 32: `bank/lsb`.
    BankLsb(u8),
    /// `setprogram` for one part. The generator is the master's at the
    /// time of the request (Zyn's loader draws from the shared one).
    Program {
        part: usize,
        program: u8,
        rate: u32,
        prng: PrngState,
    },
    /// A finished load after the swap, holding the old part, to be freed
    /// off the audio thread.
    Dispose(Box<Loaded>),
}

/// A built part on its way to the audio thread, and the old one on its way
/// back.
pub struct Loaded {
    pub part: usize,
    pub rate: u32,
    pub new: Part,
    pub name: String,
}

#[derive(Default)]
pub struct Programs {
    tx: OnceLock<SyncSender<Request>>,
    loaded: Mutex<Option<Receiver<Box<Loaded>>>>,
}

impl Programs {
    /// Main thread: starts the loader, once.
    pub fn start(&self) {
        if self.tx.get().is_some() {
            return;
        }
        let (tx, rx) = sync_channel::<Request>(QUEUE);
        let (done_tx, done_rx) = sync_channel::<Box<Loaded>>(QUEUE);
        if self.tx.set(tx).is_ok() {
            *self
                .loaded
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(done_rx);
            let spawned = std::thread::Builder::new()
                .name("ferrozyn-loader".into())
                .spawn(move || loader(&rx, &done_tx));
            if spawned.is_err() {
                // Without the thread the requests are only dropped.
            }
        }
    }

    /// Audio thread: queues a request; dropped if the queue is full or
    /// the loader is not running.
    pub fn request(&self, r: Request) {
        if let Some(tx) = self.tx.get() {
            match tx.try_send(r) {
                Ok(()) | Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {}
            }
        }
    }

    /// Audio thread: swaps every finished part into `master`.
    pub fn apply(&self, master: &mut Master) {
        let Ok(guard) = self.loaded.try_lock() else {
            return;
        };
        let Some(rx) = guard.as_ref() else {
            return;
        };
        while let Ok(mut l) = rx.try_recv() {
            // A part built before a rate change does not fit.
            if l.rate == master.synth.samplerate && l.part < master.part.len() {
                master.swap_part(l.part, &mut l.new, &l.name);
            }
            self.request(Request::Dispose(l));
        }
    }
}

fn loader(rx: &Receiver<Request>, done: &SyncSender<Box<Loaded>>) {
    let (roots, current) = bank_config();
    let mut bank = Bank::new(roots, &current);
    let mut synth: Option<SynthT> = None;
    loop {
        // The loader is also the thread that tops up the audio thread's
        // memory pool, as Zyn's MiddleWare does.
        crate::rtalloc::refill();
        let first = match rx.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(r) => r,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let mut batch = vec![first];
        batch.extend(rx.try_iter());
        for i in 0..batch.len() {
            let r = std::mem::replace(&mut batch[i], Request::BankLsb(0));
            match r {
                Request::BankMsb(v) => {
                    bank.set_msb(v);
                    bank.bank_select(i32::from(v));
                }
                Request::BankLsb(v) => bank.set_lsb(v),
                Request::Program {
                    part,
                    program,
                    rate,
                    mut prng,
                } => {
                    // MiddleWare loads only the latest request for a part.
                    let later = batch[i + 1..]
                        .iter()
                        .any(|q| matches!(q, Request::Program { part: p, .. } if *p == part));
                    if later {
                        continue;
                    }
                    let Some((file, name)) = bank.program(i32::from(program)) else {
                        continue;
                    };
                    // Zyn loads an empty slot too, which resets the part to
                    // its defaults; here it leaves the part alone (decided
                    // 2026-12-07).
                    if file.is_empty() {
                        continue;
                    }
                    let (file, name) = (file.to_string(), name.to_string());
                    if synth.as_ref().is_none_or(|s| s.samplerate != rate) {
                        synth = Some(SynthT::new(rate, BUFFER_SIZE, OSCIL_SIZE));
                    }
                    let s = synth.as_ref().expect("set above");
                    let new = Master::build_part(s, part, &file, &mut prng);
                    if done
                        .send(Box::new(Loaded {
                            part,
                            rate,
                            new,
                            name,
                        }))
                        .is_err()
                    {
                        return;
                    }
                }
                Request::Dispose(p) => drop(p),
            }
        }
    }
}

/// Zyn's bank folders: its configuration file's, or its defaults, plus
/// Ferrozyn's own. The current bank is the configuration's, or Zyn's
/// default `./testbnk`.
fn bank_config() -> (Vec<String>, String) {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let cfg = home
        .as_ref()
        .and_then(|h| bank::read_zyn_config(&h.join(".zynaddsubfxXML.cfg")));
    let (mut roots, current) = match cfg {
        Some((roots, current)) => {
            let roots = if roots.first().is_some_and(|r| !r.is_empty()) {
                roots
            } else {
                bank::default_zyn_roots()
            };
            (roots, current)
        }
        None => (bank::default_zyn_roots(), "./testbnk".to_string()),
    };
    roots.retain(|r| !r.is_empty());
    for dir in own_bank_dirs() {
        let mut d = dir.to_string_lossy().into_owned();
        bank::normalizedirsuffix(&mut d);
        if !roots.contains(&d) {
            roots.push(d);
        }
    }
    (roots, current)
}

/// `<data folder>/Ferrozyn/banks` and `banks` beside the plugin binary; in a
/// VST3 bundle (`Contents/<arch>/`) that is `Contents/Resources/banks`.
fn own_bank_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let data = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    if let Some(d) = data {
        out.push(d.join("Ferrozyn").join("banks"));
    }
    if let Some(dir) = module_dir() {
        match dir.parent() {
            Some(contents) if contents.file_name().is_some_and(|n| n == "Contents") => {
                out.push(contents.join("Resources").join("banks"));
            }
            _ => out.push(dir.join("banks")),
        }
    }
    out
}

/// The folder of the binary this code is in (the `.clap`), not the host's.
fn module_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
        let addr = module_dir as *const libc::c_void;
        // SAFETY: dladdr only reads the address and fills `info`.
        if unsafe { libc::dladdr(addr, &mut info) } != 0 && !info.dli_fname.is_null() {
            // SAFETY: dli_fname is a NUL-terminated path owned by the loader.
            let name = unsafe { std::ffi::CStr::from_ptr(info.dli_fname) };
            let path = PathBuf::from(name.to_string_lossy().into_owned());
            return path.parent().map(PathBuf::from);
        }
        None
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        type Hmodule = *mut std::ffi::c_void;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut Hmodule) -> i32;
            fn GetModuleFileNameW(module: Hmodule, name: *mut u16, size: u32) -> u32;
        }
        const FROM_ADDRESS: u32 = 0x4;
        const UNCHANGED_REFCOUNT: u32 = 0x2;
        let mut module: Hmodule = std::ptr::null_mut();
        let addr = module_dir as *const u16;
        // SAFETY: with FROM_ADDRESS the name is an address inside the module;
        // the handle is not counted, so nothing has to be released.
        if unsafe { GetModuleHandleExW(FROM_ADDRESS | UNCHANGED_REFCOUNT, addr, &mut module) } == 0
        {
            return None;
        }
        let mut buf = vec![0u16; 32_768];
        #[allow(clippy::cast_possible_truncation)]
        // SAFETY: writes at most `buf.len()` units into `buf`.
        let n = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        let path = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
        path.parent().map(PathBuf::from)
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}
