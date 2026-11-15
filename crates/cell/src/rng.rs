//! Small deterministic random number generator for the simulation.

/// SplitMix64 random number generator.
///
/// The algorithm is small, fast, dependency-free, and stable for a given seed
/// and call sequence. It is not cryptographic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// Creates a generator from a seed.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Returns the current internal state for state hashing.
    #[must_use]
    pub const fn state(&self) -> u64 {
        self.state
    }

    /// Returns the next 64-bit value.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    /// Returns a value in `[0, 1)`.
    pub fn next_f32(&mut self) -> f32 {
        let bits = self.next_u64() >> 40;
        bits as f32 / (1_u32 << 24) as f32
    }

    /// Returns a value in `[min, max)`, or `min` when the range is empty.
    pub fn range_f32(&mut self, min: f32, max: f32) -> f32 {
        if !min.is_finite() || !max.is_finite() || max <= min {
            return min;
        }
        min + (max - min) * self.next_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::Rng;

    #[test]
    fn same_seed_produces_same_sequence() {
        let mut first = Rng::new(42);
        let mut second = Rng::new(42);

        for _ in 0..16 {
            assert_eq!(first.next_u64(), second.next_u64());
        }
    }

    #[test]
    fn different_seeds_produce_different_sequences() {
        let mut first = Rng::new(1);
        let mut second = Rng::new(2);

        assert_ne!(first.next_u64(), second.next_u64());
    }

    #[test]
    fn floats_stay_in_range() {
        let mut rng = Rng::new(7);

        for _ in 0..1_000 {
            let unit = rng.next_f32();
            assert!((0.0..1.0).contains(&unit));

            let ranged = rng.range_f32(-5.0, 5.0);
            assert!((-5.0..5.0).contains(&ranged));
        }
    }

    #[test]
    fn empty_ranges_return_minimum() {
        let mut rng = Rng::new(7);
        assert_eq!(rng.range_f32(3.0, 3.0), 3.0);
        assert_eq!(rng.range_f32(3.0, 2.0), 3.0);
    }
}
