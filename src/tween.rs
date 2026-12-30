//! Easing functions and a tiny tween helper for smooth animation.

use glam::Vec2;

/// Easing curve mapping progress `0..1` to eased progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ease {
    Linear,
    QuadIn,
    QuadOut,
    QuadInOut,
    CubicOut,
    /// Overshoots slightly past the target, then settles.
    BackOut,
    BounceOut,
}

impl Ease {
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Linear => t,
            Ease::QuadIn => t * t,
            Ease::QuadOut => 1.0 - (1.0 - t) * (1.0 - t),
            Ease::QuadInOut => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
                }
            }
            Ease::CubicOut => 1.0 - (1.0 - t).powi(3),
            Ease::BackOut => {
                let (c1, c3) = (1.70158, 2.70158);
                1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
            }
            Ease::BounceOut => {
                let (n1, d1) = (7.5625, 2.75);
                if t < 1.0 / d1 {
                    n1 * t * t
                } else if t < 2.0 / d1 {
                    let t = t - 1.5 / d1;
                    n1 * t * t + 0.75
                } else if t < 2.5 / d1 {
                    let t = t - 2.25 / d1;
                    n1 * t * t + 0.9375
                } else {
                    let t = t - 2.625 / d1;
                    n1 * t * t + 0.984375
                }
            }
        }
    }
}

/// Interpolates a number over time. Call [`Tween::update`] every frame.
#[derive(Debug, Clone, Copy)]
pub struct Tween {
    pub from: f32,
    pub to: f32,
    pub duration: f32,
    pub ease: Ease,
    pub time: f32,
}

impl Tween {
    pub fn new(from: f32, to: f32, duration: f32, ease: Ease) -> Self {
        Self { from, to, duration: duration.max(1e-6), ease, time: 0.0 }
    }
    /// Advance by `dt` seconds and return the current value.
    pub fn update(&mut self, dt: f32) -> f32 {
        self.time = (self.time + dt).min(self.duration);
        self.value()
    }
    pub fn value(&self) -> f32 {
        self.from + (self.to - self.from) * self.ease.apply(self.time / self.duration)
    }
    pub fn finished(&self) -> bool {
        self.time >= self.duration
    }
}

/// Interpolate two points with an easing curve.
pub fn lerp_vec2(a: Vec2, b: Vec2, t: f32, ease: Ease) -> Vec2 {
    a.lerp(b, ease.apply(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_curve_starts_at_zero_and_ends_at_one() {
        for e in [Ease::Linear, Ease::QuadIn, Ease::QuadOut, Ease::QuadInOut, Ease::CubicOut, Ease::BackOut, Ease::BounceOut] {
            assert!(e.apply(0.0).abs() < 1e-5, "{e:?} start");
            assert!((e.apply(1.0) - 1.0).abs() < 1e-5, "{e:?} end");
        }
    }

    #[test]
    fn back_out_overshoots_and_quad_in_lags() {
        assert!(Ease::BackOut.apply(0.8) > 1.0);
        assert!(Ease::QuadIn.apply(0.5) < 0.5);
        assert!(Ease::QuadOut.apply(0.5) > 0.5);
    }

    #[test]
    fn tween_runs_to_completion() {
        let mut t = Tween::new(10.0, 20.0, 1.0, Ease::Linear);
        assert_eq!(t.update(0.5), 15.0);
        assert!(!t.finished());
        assert_eq!(t.update(5.0), 20.0);
        assert!(t.finished());
    }
}
