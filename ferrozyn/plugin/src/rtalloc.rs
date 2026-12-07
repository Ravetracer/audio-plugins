//! Realtime-safe allocation for the audio thread.
//!
//! Zyn allocates notes, voices and effects on the audio thread from a TLSF
//! pool (`AllocatorClass`), which `MiddleWare` tops up from another thread
//! when it runs low. The port allocates with Rust's ordinary `Box` and `Vec`,
//! so the same arrangement sits under the global allocator instead: while a
//! thread is inside `process` (an [`AudioScope`]), allocations come from a
//! TLSF pool; everywhere else from the system. Memory from the pool can be
//! freed on any thread (a disposed part goes back on the loader thread).
//!
//! The pool starts at Zyn's 25 MB when the plugin is first activated and
//! grows by 5 MB chunks from the loader thread ([`refill`]). If it is
//! exhausted anyway, the allocation falls back to the system and is
//! counted: unlike Zyn, which drops the note, nothing is lost but the
//! realtime guarantee. `FERROZYN_POOL_STATS=1` prints the counters when a
//! plugin instance is destroyed, and `FERROZYN_POOL_FIRST=<bytes>` sets the
//! first chunk (`tools/plugin-selftest.sh` uses both).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::UnsafeCell;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

type Pool = rlsf::Tlsf<'static, u32, u32, 28, 32>;

/// Zyn's initial pool, and the chunks `MiddleWare` adds.
const FIRST_CHUNK: usize = 25 << 20;
const CHUNK: usize = 5 << 20;
/// Refill below this much free memory.
const LOW: usize = 4 << 20;
const MAX_CHUNKS: usize = 64;
const CHUNK_ALIGN: usize = 64;

pub struct RtAlloc {
    pool: UnsafeCell<Pool>,
    lock: AtomicBool,
    /// `[start, end)` of every chunk handed to the pool; never returned.
    starts: [AtomicUsize; MAX_CHUNKS],
    ends: [AtomicUsize; MAX_CHUNKS],
    chunks: AtomicUsize,
    size: AtomicUsize,
    used: AtomicUsize,
    audio_allocs: AtomicU64,
    fallbacks: AtomicU64,
}

// SAFETY: the pool is only touched with `lock` held.
unsafe impl Sync for RtAlloc {}

#[global_allocator]
static ALLOC: RtAlloc = RtAlloc {
    pool: UnsafeCell::new(Pool::new()),
    lock: AtomicBool::new(false),
    starts: [const { AtomicUsize::new(0) }; MAX_CHUNKS],
    ends: [const { AtomicUsize::new(0) }; MAX_CHUNKS],
    chunks: AtomicUsize::new(0),
    size: AtomicUsize::new(0),
    used: AtomicUsize::new(0),
    audio_allocs: AtomicU64::new(0),
    fallbacks: AtomicU64::new(0),
};

impl RtAlloc {
    fn with_pool<R>(&self, f: impl FnOnce(&mut Pool) -> R) -> R {
        while self
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            std::hint::spin_loop();
        }
        // SAFETY: the lock is held, so this is the only reference.
        let r = f(unsafe { &mut *self.pool.get() });
        self.lock.store(false, Ordering::Release);
        r
    }

    fn owns(&self, ptr: *mut u8) -> bool {
        let a = ptr as usize;
        let n = self.chunks.load(Ordering::Acquire);
        (0..n).any(|i| {
            a >= self.starts[i].load(Ordering::Relaxed) && a < self.ends[i].load(Ordering::Relaxed)
        })
    }

    /// Main or loader thread: gives the pool another chunk from the system.
    /// Only one thread grows at a time; another one returns false.
    fn grow(&self, bytes: usize) -> bool {
        static GROWING: AtomicBool = AtomicBool::new(false);
        if GROWING.swap(true, Ordering::Acquire) {
            return false;
        }
        let ok = self.grow_locked(bytes);
        GROWING.store(false, Ordering::Release);
        ok
    }

    fn grow_locked(&self, bytes: usize) -> bool {
        let i = self.chunks.load(Ordering::Acquire);
        if i >= MAX_CHUNKS {
            return false;
        }
        let Ok(layout) = Layout::from_size_align(bytes, CHUNK_ALIGN) else {
            return false;
        };
        // SAFETY: a non-zero layout.
        let mem = unsafe { System.alloc(layout) };
        let Some(mem) = NonNull::new(mem) else {
            return false;
        };
        self.starts[i].store(mem.as_ptr() as usize, Ordering::Relaxed);
        self.ends[i].store(mem.as_ptr() as usize + bytes, Ordering::Relaxed);
        self.with_pool(|p| {
            // SAFETY: the chunk is never freed, so it outlives the pool.
            unsafe { p.insert_free_block_ptr(NonNull::slice_from_raw_parts(mem, bytes)) };
        });
        self.size.fetch_add(bytes, Ordering::Relaxed);
        self.chunks.store(i + 1, Ordering::Release);
        true
    }
}

// SAFETY: every pointer is freed by whoever handed it out (`owns` tells them
// apart), and the pool serves only layouts it accepts.
unsafe impl GlobalAlloc for RtAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if in_audio_scope() {
            self.audio_allocs.fetch_add(1, Ordering::Relaxed);
            if self.chunks.load(Ordering::Acquire) > 0
                && let Some(p) = self.with_pool(|p| p.allocate(layout))
            {
                self.used.fetch_add(layout.size(), Ordering::Relaxed);
                return p.as_ptr();
            }
            self.fallbacks.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: forwarded as is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if self.owns(ptr) {
            // SAFETY: `ptr` came from `allocate` with this layout.
            self.with_pool(|p| unsafe {
                p.deallocate(NonNull::new_unchecked(ptr), layout.align())
            });
            self.used.fetch_sub(layout.size(), Ordering::Relaxed);
        } else {
            // SAFETY: not ours, so the system's.
            unsafe { System.dealloc(ptr, layout) }
        }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if !in_audio_scope() && !self.owns(ptr) {
            // SAFETY: a system block, resized by the system.
            return unsafe { System.realloc(ptr, layout, new_size) };
        }
        // SAFETY: the caller guarantees a valid layout for `new_size`.
        let new_layout = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
        // SAFETY: as `GlobalAlloc::realloc`'s default.
        unsafe {
            let new = self.alloc(new_layout);
            if !new.is_null() {
                std::ptr::copy_nonoverlapping(ptr, new, layout.size().min(new_size));
                self.dealloc(ptr, layout);
            }
            new
        }
    }
}

/// Main thread, on activation: the first chunk, once per binary.
pub fn ensure_pool() {
    // A refill cannot race this one: it waits for the first chunk.
    if ALLOC.chunks.load(Ordering::Acquire) == 0 {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            // A smaller first chunk lets the self-test watch the pool grow.
            let first = std::env::var("FERROZYN_POOL_FIRST")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(FIRST_CHUNK)
                .max(1 << 16);
            ALLOC.grow(first);
        });
    }
}

/// Loader thread: tops the pool up when it runs low (Zyn's
/// `lowMemory`/`addMemory`).
pub fn refill() {
    let size = ALLOC.size.load(Ordering::Relaxed);
    if size > 0 && size.saturating_sub(ALLOC.used.load(Ordering::Relaxed)) < LOW {
        ALLOC.grow(CHUNK);
    }
}

/// Prints the counters if `FERROZYN_POOL_STATS` is set.
pub fn print_stats() {
    if std::env::var_os("FERROZYN_POOL_STATS").is_some() {
        eprintln!(
            "ferrozyn pool: {} bytes in {} chunks, {} in use, {} audio-thread allocations, {} from the system",
            ALLOC.size.load(Ordering::Relaxed),
            ALLOC.chunks.load(Ordering::Relaxed),
            ALLOC.used.load(Ordering::Relaxed),
            ALLOC.audio_allocs.load(Ordering::Relaxed),
            ALLOC.fallbacks.load(Ordering::Relaxed),
        );
    }
}

/// Marks the current thread as the audio thread until dropped.
pub struct AudioScope(bool);

impl AudioScope {
    pub fn enter() -> Self {
        AudioScope(set_audio_scope(true))
    }
}

impl Drop for AudioScope {
    fn drop(&mut self) {
        set_audio_scope(self.0);
    }
}

// The flag is read on every allocation, so it must not allocate itself.
// Native thread-locals do not; where std would emulate them with a boxed
// value (windows-gnu has no native TLS in Rust), a raw TLS slot is used.

#[cfg(not(windows))]
thread_local! {
    static IN_AUDIO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(not(windows))]
fn in_audio_scope() -> bool {
    IN_AUDIO.try_with(std::cell::Cell::get).unwrap_or(false)
}

#[cfg(not(windows))]
fn set_audio_scope(on: bool) -> bool {
    IN_AUDIO.try_with(|c| c.replace(on)).unwrap_or(false)
}

#[cfg(windows)]
mod tls {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn TlsAlloc() -> u32;
        fn TlsFree(index: u32) -> i32;
        fn TlsGetValue(index: u32) -> *mut c_void;
        fn TlsSetValue(index: u32, value: *mut c_void) -> i32;
    }
    const OUT_OF_INDEXES: u32 = u32::MAX;
    const UNSET: u32 = u32::MAX - 1;
    static KEY: AtomicU32 = AtomicU32::new(UNSET);

    fn key() -> Option<u32> {
        let k = KEY.load(Ordering::Acquire);
        if k != UNSET {
            return (k != OUT_OF_INDEXES).then_some(k);
        }
        // SAFETY: plain Win32 calls; a losing racer frees its own slot.
        let new = unsafe { TlsAlloc() };
        match KEY.compare_exchange(UNSET, new, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => (new != OUT_OF_INDEXES).then_some(new),
            Err(won) => {
                if new != OUT_OF_INDEXES {
                    unsafe { TlsFree(new) };
                }
                (won != OUT_OF_INDEXES).then_some(won)
            }
        }
    }

    pub fn get() -> bool {
        // SAFETY: an allocated slot; unset slots read as null.
        key().is_some_and(|k| !unsafe { TlsGetValue(k) }.is_null())
    }

    pub fn replace(on: bool) -> bool {
        let Some(k) = key() else { return false };
        // SAFETY: as above; the value is a flag, never dereferenced.
        unsafe {
            let old = !TlsGetValue(k).is_null();
            TlsSetValue(k, usize::from(on) as *mut c_void);
            old
        }
    }
}

#[cfg(windows)]
fn in_audio_scope() -> bool {
    tls::get()
}

#[cfg(windows)]
fn set_audio_scope(on: bool) -> bool {
    tls::replace(on)
}
