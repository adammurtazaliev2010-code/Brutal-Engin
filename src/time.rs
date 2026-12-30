//! Frame timing with a fixed-step accumulator.

use std::time::Instant;

/// Timing information, updated once per frame by the engine.
#[derive(Debug, Clone)]
pub struct Time {
    /// Seconds since the previous frame (clamped to avoid spiral of death).
    pub delta: f32,
    /// Seconds since the engine started.
    pub elapsed: f64,
    /// Number of frames rendered so far.
    pub frame: u64,
    /// Length of one fixed update step, in seconds.
    pub fixed_delta: f32,
    /// Smoothed frames per second.
    pub fps: f32,
    start: Instant,
    last: Instant,
    accumulator: f32,
}

impl Time {
    /// Largest delta we accept for one frame (e.g. after a breakpoint or a pause).
    const MAX_DELTA: f32 = 0.1;
    /// Maximum number of fixed steps run in a single frame.
    pub const MAX_FIXED_STEPS: u32 = 8;

    pub fn new(fixed_hz: f32) -> Self {
        let now = Instant::now();
        Self {
            delta: 0.0,
            elapsed: 0.0,
            frame: 0,
            fixed_delta: 1.0 / fixed_hz.max(1.0),
            fps: 0.0,
            start: now,
            last: now,
            accumulator: 0.0,
        }
    }

    /// Advance the clock using the real wall time.
    pub(crate) fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        self.elapsed = now.duration_since(self.start).as_secs_f64();
        self.advance(dt);
    }

    /// Advance the clock by an explicit amount (also used by tests).
    pub(crate) fn advance(&mut self, dt: f32) {
        self.delta = dt.min(Self::MAX_DELTA);
        self.accumulator += self.delta;
        self.frame += 1;
        if self.delta > 0.0 {
            let inst = 1.0 / self.delta;
            self.fps = if self.fps == 0.0 { inst } else { self.fps * 0.95 + inst * 0.05 };
        }
    }

    /// Returns true while another fixed step should run this frame.
    pub(crate) fn consume_fixed_step(&mut self) -> bool {
        if self.accumulator >= self.fixed_delta {
            self.accumulator -= self.fixed_delta;
            true
        } else {
            false
        }
    }

    /// Drop leftover accumulated time (used when too many steps were needed).
    pub(crate) fn clamp_accumulator(&mut self) {
        self.accumulator = self.accumulator.min(self.fixed_delta);
    }

    /// Interpolation factor between the last two fixed steps, in `0..1`.
    pub fn alpha(&self) -> f32 {
        self.accumulator / self.fixed_delta
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_steps_match_elapsed_time() {
        let mut t = Time::new(60.0);
        t.advance(0.055);
        let mut steps = 0;
        while t.consume_fixed_step() {
            steps += 1;
        }
        assert_eq!(steps, 3); // 0.055 / (1/60) = 3.3 (rounded down)
        assert!(t.alpha() < 1.0);
    }

    #[test]
    fn delta_is_clamped() {
        let mut t = Time::new(60.0);
        t.advance(5.0);
        assert!((t.delta - 0.1).abs() < 1e-6);
    }
}
