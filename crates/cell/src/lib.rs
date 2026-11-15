//! Authoritative cell-game simulation.
//!
//! This crate is intentionally free of networking, async runtimes, and
//! rendering. The server uses [`World`] for authoritative ticks; the client can
//! reuse [`movement_step`] for local prediction.

pub mod grid;
pub mod rng;
pub mod world;

pub use grid::SpatialGrid;
pub use protocol::{
    CellId, CellState, Color, FoodId, FoodState, LeaderboardEntry, SlotId, SlotInputs, Tick, Vec2,
    WorldConfig, WorldEvent,
};
pub use rng::Rng;
pub use world::{
    ConfigError, MovementStep, RespawnError, SimConfig, Slot, SlotState, TickOutcome, World,
    WorldSnapshot, movement_step, normalize_input, radius_for_mass, speed_for_mass,
};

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
