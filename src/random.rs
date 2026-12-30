//! Small, fast, seedable random number generator (xorshift64*).
//! Not for cryptography. Same seed gives the same sequence on every platform.

/// Deterministic pseudo-random generator.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        // splitmix-style scramble so small seeds (0, 1, 2...) still give good streams
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        Self((z ^ (z >> 31)).max(1))
    }
    /// Seeded from the system clock.
    pub fn from_time() -> Self {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        Self::new(n)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }
    /// Uniform in `[0, 1)`.
    pub fn f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }
    /// Uniform in `[min, max)`.
    pub fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.f32()
    }
    /// Uniform integer in `[min, max)`; returns `min` if the range is empty.
    pub fn range_u32(&mut self, min: u32, max: u32) -> u32 {
        if max <= min {
            min
        } else {
            min + (self.next_u64() % (max - min) as u64) as u32
        }
    }
    /// True with probability `p`.
    pub fn chance(&mut self, p: f32) -> bool {
        self.f32() < p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_sequence_different_seed_differs() {
        let (mut a, mut b, mut c) = (Rng::new(7), Rng::new(7), Rng::new(8));
        let sa: Vec<_> = (0..5).map(|_| a.next_u32()).collect();
        assert_eq!(sa, (0..5).map(|_| b.next_u32()).collect::<Vec<_>>());
        assert_ne!(sa, (0..5).map(|_| c.next_u32()).collect::<Vec<_>>());
    }

    #[test]
    fn ranges_and_mean_are_sane() {
        let mut r = Rng::new(0);
        let mut sum = 0.0;
        for _ in 0..10_000 {
            let v = r.range(-2.0, 4.0);
            assert!((-2.0..4.0).contains(&v));
            sum += v;
            assert!((3..9).contains(&r.range_u32(3, 9)));
        }
        assert!((sum / 10_000.0 - 1.0).abs() < 0.1);
        assert_eq!(r.range_u32(5, 5), 5);
    }
}
