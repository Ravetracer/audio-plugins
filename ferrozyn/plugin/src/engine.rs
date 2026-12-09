//! The engine as the plugin holds it: one `Master`, shared between the host's
//! main thread (state, activation) and the audio thread.
//!
//! This is the arrangement of Zyn's own plugin (`ZynAddSubFX.cpp`): the audio
//! thread takes the lock with `try_lock` and outputs silence for a block when
//! the main thread holds it. A new project is built on the main thread
//! without the lock (PADsynth tables included) and swapped in under it, so the
//! lock is only held for the swap and for saving.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};

use ferrozyn_engine::globals::SynthT;
use ferrozyn_engine::misc::master::Master;

use crate::programs::Programs;

/// Zyn's plugin runs the engine in blocks of at most 32 samples.
pub const BUFFER_SIZE: usize = 32;
/// Zyn's default `OscilSize`.
pub const OSCIL_SIZE: usize = 1024;
/// The rate a master is built at before the host has activated the plugin.
const DEFAULT_RATE: u32 = 48_000;

#[derive(Default)]
pub struct Shared {
    master: Mutex<Option<Box<Master>>>,
    /// A project loaded while no master exists, applied on activation.
    pending: Mutex<Option<Vec<u8>>>,
    /// Bank select and program change (MiddleWare's part of them).
    pub programs: Programs,
    /// The editor's messages (`crate::link`).
    pub link: crate::link::Link,
    /// Counts the masters put in place, so the audio thread can tell a new
    /// one (whose slot values are its project's, not a MIDI move) from the
    /// one it played last. Written under the master's lock.
    generation: AtomicU32,
}

impl Drop for Shared {
    fn drop(&mut self) {
        // The master first, so the counters show what it gave back.
        drop(lock(&self.master).take());
        crate::rtalloc::print_stats();
    }
}

/// Builds a master the way Zyn's plugin sets its state: defaults, the
/// project (if any), then `applyparameters` and `initialize_rt`.
fn build_master(rate: u32, project: Option<&[u8]>) -> Result<Box<Master>, String> {
    let mut m = Box::new(Master::new(SynthT::new(rate, BUFFER_SIZE, OSCIL_SIZE)));
    if let Some(data) = project {
        m.defaults();
        m.put_all_data(data)?;
    }
    m.applyparameters();
    m.initialize_rt();
    Ok(m)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Shared {
    /// Main thread, on activation: makes sure a master exists at `rate`,
    /// carrying the current project over (Zyn's `sampleRateChanged`).
    pub fn activate(&self, rate: u32) {
        crate::rtalloc::ensure_pool();
        self.programs.start();
        let pending = lock(&self.pending).take();
        let current = lock(&self.master).take();
        let project = match (pending, current) {
            (Some(p), _) => Some(p),
            (None, Some(mut m)) => {
                if m.synth.samplerate == rate {
                    *lock(&self.master) = Some(m);
                    return;
                }
                Some(m.get_all_data().into_bytes())
            }
            (None, None) => None,
        };
        let m = build_master(rate, project.as_deref())
            .or_else(|_| build_master(rate, None))
            .expect("a default master always builds");
        let mut g = lock(&self.master);
        *g = Some(m);
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    /// Main thread: loads a project (`.xmz` text or gzip). Returns false if
    /// it is not one; the running project is then left alone.
    pub fn load(&self, project: &[u8]) -> bool {
        let rate = lock(&self.master).as_ref().map(|m| m.synth.samplerate);
        match rate {
            Some(rate) => match build_master(rate, Some(project)) {
                Ok(new) => {
                    let old = {
                        let mut g = lock(&self.master);
                        self.generation.fetch_add(1, Ordering::Relaxed);
                        g.replace(new)
                    };
                    drop(old); // outside the lock
                    true
                }
                Err(_) => false,
            },
            None => {
                // Check that it reads before keeping it for activation.
                let ok = Master::new(SynthT::new(DEFAULT_RATE, BUFFER_SIZE, OSCIL_SIZE))
                    .put_all_data(project)
                    .is_ok();
                if ok {
                    *lock(&self.pending) = Some(project.to_vec());
                }
                ok
            }
        }
    }

    /// Editor thread: a new default master in place of the running one
    /// (`reset_master`, MiddleWare's `loadMaster(NULL)`).
    pub fn reset(&self) {
        let Some(rate) = lock(&self.master).as_ref().map(|m| m.synth.samplerate) else { return };
        let new = build_master(rate, None).expect("a default master always builds");
        let old = {
            let mut g = lock(&self.master);
            self.generation.fetch_add(1, Ordering::Relaxed);
            g.replace(new)
        };
        drop(old);
    }

    /// Main thread: the current project as XML text (`getalldata`).
    pub fn save(&self) -> Vec<u8> {
        if let Some(m) = lock(&self.master).as_deref_mut() {
            return m.get_all_data().into_bytes();
        }
        if let Some(p) = lock(&self.pending).as_ref() {
            return p.clone();
        }
        build_master(DEFAULT_RATE, None)
            .expect("a default master always builds")
            .get_all_data()
            .into_bytes()
    }

    /// Editor thread: `f` on the master, which pauses the audio thread for
    /// as long (Zyn's `doReadOnlyOp`); `None` without a master.
    pub fn with_master<R>(&self, f: impl FnOnce(&mut Master) -> R) -> Option<R> {
        lock(&self.master).as_deref_mut().map(f)
    }

    /// Which master is in place; read it while holding the master.
    pub fn generation(&self) -> u32 {
        self.generation.load(Ordering::Relaxed)
    }

    /// Audio thread: the master, unless the main thread holds it.
    pub fn try_master(&self) -> Option<MutexGuard<'_, Option<Box<Master>>>> {
        match self.master.try_lock() {
            Ok(g) => Some(g),
            Err(TryLockError::Poisoned(p)) => Some(p.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
}
