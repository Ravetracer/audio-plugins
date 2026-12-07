//! `Reverter` (`DSP/Reverter.*`): plays the input back reversed, in segments
//! of a set length, triggered by notes, automatically or by the host's beat.
//!
//! State machine for the modes NOTEON and NOTEONOFF: a sync event leads to a
//! cycle RECORDING -> PLAYING -> IDLE.
//! - RECORDING: not playing but counting the recording duration
//! - PLAYING: playing for delay duration (NOTEON) or for the recorded
//!   duration (NOTEONOFF)
//! - IDLE: not playing

use crate::globals::MAX_REV_DELAY_SECONDS;
use crate::time::AbsTime;

/// `Reverter::SyncMode`. Kept as a number: Zyn stores whatever value the
/// parameter carries, and unknown values behave in their own way.
pub type SyncMode = u8;
pub const NOTEON: SyncMode = 0;
pub const NOTEONOFF: SyncMode = 1;
pub const AUTO: SyncMode = 2;
pub const HOST: SyncMode = 3;

/// `Reverter::State`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    RECORDING,
    PLAYING,
    IDLE,
}

#[derive(Clone, Debug)]
pub struct Reverter {
    /// Current synchronization mode
    syncMode: SyncMode,
    /// Current state of the reverter (RECORDING, PLAYING, IDLE)
    state: State,
    /// Ring buffer for input samples: `mem_size` samples plus one that stays
    /// 0 (see `sample_lerp`).
    input: Vec<f32>,
    /// Output gain value
    gain: f32,
    /// Delay time in seconds
    delay: f32,
    /// Phase value
    phase: f32,
    /// Crossfade duration in seconds
    crossfade: f32,
    /// Time reference for syncing
    tRef: f32,
    /// Offset for global time synchronization (computed, never used)
    #[allow(dead_code)]
    global_offset: f32,
    /// Index for reverse playback
    reverse_index: i32,
    /// Phase offset for delay transitions (stored, never used)
    #[allow(dead_code)]
    phase_offset_old: f32,
    #[allow(dead_code)]
    phase_offset_fade: f32,
    /// Number of samples for crossfading
    fading_samples: i32,
    /// Counter for crossfade processing
    fade_counter: i32,
    /// Mean absolute value of the last input buffer (silence detection)
    mean_abs_value: f32,
    /// Total size of the memory buffer in samples
    mem_size: u32,
    /// Sample rate of the audio engine
    samplerate: i32,
    /// Size of the audio buffer in samples
    buffersize: i32,
    /// Maximum allowable delay in samples
    max_delay_samples: f32,
    /// Start position for the read head in the ring buffer
    pos_start: u32,
    /// Offset for phase correction
    phase_offset: f32,
    /// Number of samples recorded for playback
    recorded_samples: i32,
    /// Position to synchronize playback
    syncPos: f32,
    /// Current position of the read head in the ring buffer
    pos_reader: f32,
    /// Delta between crossfaded buffer positions
    delta_crossfade: f32,
    /// Flag indicating whether synchronization is active
    doSync: bool,
    /// Write head position in the ring buffer
    pos_writer: u32,
}

impl Reverter {
    /// `Reverter(alloc, delay, srate, bufsize, tRef, time)`. Allocates the
    /// ring buffer.
    pub fn new(delay_: f32, srate: u32, bufsize: i32, tRef_: f32) -> Self {
        let mut r = Reverter {
            syncMode: NOTEON,
            state: State::PLAYING,
            input: Vec::new(),
            gain: 1.0,
            delay: 0.0,
            phase: 0.0,
            crossfade: 0.16,
            tRef: tRef_,
            global_offset: 0.0,
            reverse_index: 0,
            phase_offset_old: 0.0,
            phase_offset_fade: 0.0,
            fading_samples: 0,
            fade_counter: 0,
            mean_abs_value: 999.9,
            // Zyn leaves mem_size, phase_offset, recorded_samples, syncPos,
            // delta_crossfade and doSync uninitialised. Zyn's allocator hands
            // out fresh (zeroed) pool memory, so they start as 0 here.
            mem_size: 0,
            samplerate: srate as i32,
            buffersize: bufsize,
            max_delay_samples: srate as f32 * MAX_REV_DELAY_SECONDS,
            pos_start: 0,
            phase_offset: 0.0,
            recorded_samples: 0,
            syncPos: 0.0,
            pos_reader: 0.0,
            delta_crossfade: 0.0,
            doSync: false,
            pos_writer: 0,
        };
        r.setdelay(delay_);
        r.pos_writer = 0;
        r.pos_reader = 0.0;
        r.pos_start = 0;
        r.reverse_index = 0;
        r.state = State::PLAYING;
        r
    }

    /// `sampleLerp`. Zyn quirk: reads `smp[poshi + 1]` without wrapping, one
    /// past the ring buffer when the read head is in its last sample (Zyn
    /// reads whatever follows the buffer); the extra element here is 0.
    #[inline]
    fn sample_lerp(smp: &[f32], pos: f32) -> f32 {
        let poshi = pos as i32;
        let poslo = pos - poshi as f32;
        let hi = poshi as usize;
        smp[hi] + poslo * (smp[hi + 1] - smp[hi])
    }

    fn switch_buffers(&mut self) {
        self.reverse_index = 0;
        self.phase_offset = self.phase * self.delay;
        // Reset the reverse index to start fresh for the new reverse
        // playback segment.
        self.pos_start = self.pos_writer;

        // The position of the next sample after switching buffers (the
        // formula of pos_reader in update_reader_position, with
        // reverse_index == 0).
        let mem_f = self.mem_size as f32;
        let pos_next = (self.pos_start.wrapping_add(self.mem_size) as f32 - self.phase_offset) % mem_f;

        // The distance between the current read position (from the previous
        // tick, hence the 1) and pos_next.
        self.delta_crossfade = self.pos_reader - 1.0 - pos_next;

        // Reset the fade counter to begin a new crossfade.
        self.fade_counter = 0;
    }

    /// Processes one buffer (`buffersize` samples) in place.
    pub fn filterout(&mut self, smp: &mut [f32], time: &AbsTime) {
        self.write_to_ring_buffer(smp);
        self.process_buffer(smp, time);
    }

    fn write_to_ring_buffer(&mut self, smp: &[f32]) {
        let bs = self.buffersize as usize;
        let pw = self.pos_writer as usize;
        let space_to_end = self.mem_size as i32 - self.pos_writer as i32;
        if self.buffersize <= space_to_end {
            // No wrap around, copy in one go
            self.input[pw..pw + bs].copy_from_slice(&smp[..bs]);
        } else {
            // Wrap around, split into two copies
            let s = space_to_end as usize;
            self.input[pw..pw + s].copy_from_slice(&smp[..s]);
            self.input[..bs - s].copy_from_slice(&smp[s..bs]);
        }
        // Update pos_writer after copying new buffer
        self.pos_writer = (self.pos_writer + self.buffersize as u32) % self.mem_size;
        // mean abs value of the new buffer (for silence detection). The
        // reference sums in four lanes (vectorized by -ffast-math).
        let mut lanes = [0.0f32; 4];
        let (chunks, rest) = smp[..bs].as_chunks::<4>();
        for c in chunks {
            for k in 0..4 {
                lanes[k] += c[k].abs();
            }
        }
        let mut abs_value = (lanes[1] + lanes[3]) + (lanes[0] + lanes[2]);
        for s in rest {
            abs_value += s.abs();
        }
        self.mean_abs_value = abs_value / self.buffersize as f32;
    }

    fn process_buffer(&mut self, smp: &mut [f32], time: &AbsTime) {
        for i in 0..self.buffersize as usize {
            self.reverse_index += 1;
            self.check_sync(time);
            self.update_reader_position();
            self.crossfade_samples(smp, i);
            self.apply_gain(&mut smp[i]);
        }

        self.phase_offset_old = self.phase_offset;
        self.phase_offset_fade = 0.0;
    }

    fn check_sync(&mut self, time: &AbsTime) {
        let delay_samples = self.delay * self.samplerate as f32;
        match self.syncMode {
            AUTO => {
                if self.reverse_index as f32 >= delay_samples {
                    self.switch_buffers();
                }
            }
            HOST => {
                if (self.doSync && self.reverse_index as f32 >= self.syncPos) // external sync time OR
                    || self.reverse_index as f32 >= self.max_delay_samples
                // note is too long buffer ends here
                {
                    self.switch_buffers();
                    self.doSync = false;
                }
                // silence the effect if host transport is stopped
                if !time.playing {
                    self.state = State::IDLE;
                } else if self.state != State::PLAYING {
                    self.state = State::PLAYING;
                    self.reset();
                }
            }
            NOTEON => {
                if self.reverse_index as f32 >= delay_samples && self.state != State::IDLE {
                    self.handle_state_change();
                }
            }
            // finished playing OR note is too long OR note has decayed
            NOTEONOFF
                if (self.reverse_index >= self.recorded_samples && self.state == State::PLAYING)
                    || (self.reverse_index as f32 >= self.max_delay_samples && self.state == State::PLAYING)
                    || (self.mean_abs_value < 0.001 && self.state == State::RECORDING) =>
            {
                self.handle_state_change();
            }
            _ => {}
        }
    }

    fn handle_state_change(&mut self) {
        if self.state == State::RECORDING {
            self.recorded_samples = self.reverse_index;
            self.state = State::PLAYING;
        } else if self.state == State::PLAYING {
            self.state = State::IDLE;
        }
        self.switch_buffers();
    }

    /// Starts a new segment at `pos` samples into the current buffer.
    pub fn sync(&mut self, pos: f32) {
        if self.state == State::IDLE {
            self.reset();
            self.state = State::RECORDING;
            self.reverse_index = 0;
        } else {
            self.syncPos = pos + self.reverse_index as f32;
            self.doSync = true;
        }
    }

    fn update_reader_position(&mut self) {
        // pos_start + mem_size - (reverse_index + phase_offset), reassociated
        // by -ffast-math.
        let mem_f = self.mem_size as f32;
        self.pos_reader = ((self.pos_start.wrapping_add(self.mem_size) as f32 - self.reverse_index as f32)
            - self.phase_offset)
            % mem_f;
    }

    /// `fmodf(pos_reader + mem_size + delta_crossfade, mem_size)`,
    /// reassociated by -ffast-math.
    #[inline]
    fn crossfade_pos(&self) -> f32 {
        let mem_f = self.mem_size as f32;
        ((self.pos_reader + self.delta_crossfade) + mem_f) % mem_f
    }

    fn crossfade_samples(&mut self, smp: &mut [f32], i: usize) {
        if self.fade_counter < self.fading_samples {
            let fadeinFactor = self.fade_counter as f32 / self.fading_samples as f32;
            let fadeoutFactor = 1.0 - fadeinFactor;
            self.fade_counter += 1;

            if self.state == State::IDLE {
                // in IDLE only the fade out part is needed
                smp[i] = Self::sample_lerp(&self.input, self.crossfade_pos()) * fadeoutFactor;
            } else {
                smp[i] = self.apply_fade(fadeinFactor, fadeoutFactor);
            }
        } else {
            smp[i] = if self.state == State::PLAYING {
                Self::sample_lerp(&self.input, self.pos_reader)
            } else {
                0.0
            };
        }
    }

    fn apply_fade(&self, fadein: f32, fadeout: f32) -> f32 {
        if self.syncMode == NOTEON || self.syncMode == NOTEONOFF {
            Self::sample_lerp(&self.input, self.pos_reader) * fadein
        } else {
            Self::sample_lerp(&self.input, self.pos_reader) * fadein
                + Self::sample_lerp(&self.input, self.crossfade_pos()) * fadeout
        }
    }

    pub fn setdelay(&mut self, value: f32) {
        if value == self.delay {
            return;
        }
        self.delay = value;

        // update crossfade since it depends on delay
        self.setcrossfade(self.crossfade);
        // recalculate global offset using new delay
        self.global_offset = self.tRef % self.delay;
        // update mem_size since it depends on delay and crossfade
        self.update_memsize();
    }

    /// Sizes the ring buffer: three times the delay (recording, reverse
    /// playing, phase changes while playing) plus the crossfade, two samples
    /// of margin for interpolation and wrapping, and a buffer so a write
    /// never reaches the reading area. Allocates when the size changes.
    fn update_memsize(&mut self) {
        let len = if self.syncMode == NOTEON || self.syncMode == AUTO {
            (3.0 * self.delay * self.samplerate as f32).ceil()
        } else {
            (3.0 * self.max_delay_samples).ceil()
        };
        let mem_size_new = (len as i32)
            .wrapping_add(self.fading_samples)
            .wrapping_add(2)
            .wrapping_add(self.buffersize) as u32;

        if mem_size_new == self.mem_size {
            return;
        }
        self.mem_size = mem_size_new;

        self.input = vec![0.0; self.mem_size as usize + 1];
        self.reset();
    }

    pub fn setcrossfade(&mut self, value: f32) {
        self.crossfade = value;
        let delay_samples = self.delay * self.samplerate as f32;
        self.fading_samples = (self.crossfade * self.samplerate as f32) as i32;
        if delay_samples < 1.25 * self.fading_samples as f32 {
            self.fading_samples = (delay_samples * 0.8) as i32;
        }
    }

    pub fn setsync_mode(&mut self, value: SyncMode) {
        if value != self.syncMode {
            self.syncMode = value;
            // initialize state machine appropriate to the new mode
            self.state = if self.syncMode == NOTEON || self.syncMode == NOTEONOFF {
                State::IDLE
            } else {
                State::PLAYING
            };
            // update mem_size since it depends on syncMode
            self.update_memsize();
        }
    }

    /// Resets the internal state and buffer.
    pub fn reset(&mut self) {
        let m = self.mem_size as usize;
        self.input[..m].fill(0.0);
        self.pos_writer = 0;
        self.reverse_index = 0;
        self.syncPos = self.mem_size as f32;
    }

    pub fn setphase(&mut self, value: f32) {
        self.phase = value;
    }

    pub fn setgain(&mut self, value: f32) {
        // dB2rap with LOG_10 / 20 folded, as in the reference
        self.gain = (value * 0.115_129_255).exp();
    }

    fn apply_gain(&self, sample: &mut f32) {
        *sample *= self.gain;
    }
}
