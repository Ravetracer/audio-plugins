//! `AbsTime` / `RelTime` (`Misc/Time.h`): the engine's block clock.
//!
//! Zyn's parameter objects keep a pointer to the master's `AbsTime` and stamp
//! themselves with `last_update_timestamp` when edited, so running notes can
//! tell that something changed. Here the clock is passed to whatever needs it
//! and parameter objects only keep the timestamp.

#[derive(Clone, Debug)]
pub struct AbsTime {
    pub tempo: u32,
    pub host_samples: i32,
    pub bar: i32,
    pub beat: i32,
    pub tick: f32,
    pub beats_per_bar: f32,
    pub beat_type: f32,
    pub bpm: f32,
    pub ppq: f32,
    pub playing: bool,
    frames: i64,
    sampling_interval: f32,
    buffersize: i32,
}

impl AbsTime {
    pub fn new(dt: f32, buffersize: i32) -> Self {
        AbsTime {
            tempo: 120,
            host_samples: 0,
            bar: 0,
            beat: 0,
            tick: 0.0,
            beats_per_bar: 0.0,
            beat_type: 0.0,
            bpm: 120.0,
            ppq: 1920.0,
            playing: false,
            frames: 0,
            sampling_interval: dt,
            buffersize,
        }
    }

    pub fn from_synth(synth: &crate::globals::SynthT) -> Self {
        Self::new(synth.dt(), synth.buffersize as i32)
    }

    /// `operator++`
    pub fn tick_frame(&mut self) {
        self.frames += 1;
    }

    pub fn time(&self) -> i64 {
        self.frames
    }

    pub fn dt(&self) -> f32 {
        self.sampling_interval
    }

    pub fn frames_per_sec(&self) -> f32 {
        1.0 / self.sampling_interval
    }

    pub fn samples_per_frame(&self) -> i32 {
        self.buffersize
    }

    pub fn samplerate(&self) -> i32 {
        (self.buffersize as f32 / self.sampling_interval) as i32
    }
}

/// `RelTime`: a moment relative to an `AbsTime`.
#[derive(Clone, Copy, Debug)]
pub struct RelTime {
    pub frame: i64,
    pub sample: i32,
}

impl RelTime {
    pub fn new(t: &AbsTime, sec: f32) -> Self {
        let delta_frames = sec * t.frames_per_sec();
        let tmp = delta_frames as i64;
        RelTime {
            frame: t.time() + tmp,
            sample: (t.samples_per_frame() as f32 * (delta_frames - tmp as f32)) as i32,
        }
    }

    pub fn in_this_frame(&self, t: &AbsTime) -> bool {
        t.time() == self.frame
    }

    pub fn in_past(&self, t: &AbsTime) -> bool {
        t.time() > self.frame
    }

    pub fn in_future(&self, t: &AbsTime) -> bool {
        t.time() < self.frame
    }
}
