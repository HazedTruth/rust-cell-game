//! Cell-game bot controllers and difficulty presets.
//!
//! Phase 4 adds perception, target selection, and takeover behavior.

/// Default decision rate for bots in hertz.
pub const DEFAULT_THINK_RATE_HZ: u16 = 5;

const _: () = assert!(DEFAULT_THINK_RATE_HZ < cell::TICK_RATE_HZ);

#[cfg(test)]
mod tests {
    use super::DEFAULT_THINK_RATE_HZ;

    #[test]
    fn bots_think_slower_than_the_tick_rate() {
        assert_eq!(DEFAULT_THINK_RATE_HZ, 5);
    }
}
