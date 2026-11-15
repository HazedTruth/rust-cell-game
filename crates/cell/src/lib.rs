//! Authoritative cell-game simulation.
//!
//! This crate is intentionally free of networking, async runtimes, and
//! rendering. Phase 1 adds the world, entities, and tick loop.

/// Simulation and snapshot rate in hertz.
pub const TICK_RATE_HZ: u16 = 30;

/// Tick interval in milliseconds at [`TICK_RATE_HZ`].
pub const TICK_INTERVAL_MS: u64 = 1_000 / TICK_RATE_HZ as u64;

#[cfg(test)]
mod tests {
    use super::{TICK_INTERVAL_MS, TICK_RATE_HZ};

    #[test]
    fn tick_rate_is_30_hz() {
        assert_eq!(TICK_RATE_HZ, 30);
        assert_eq!(TICK_INTERVAL_MS, 33);
    }
}
