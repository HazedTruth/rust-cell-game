//! Client-side prediction, reconciliation, and remote dead reckoning.
//!
//! Netcode logic is independent of Bevy scheduling so it can be tested with
//! synthetic snapshots; Bevy is only used for the `Resource` derive.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use cell::{SimConfig, movement_step, radius_for_mass};
use protocol::{
    CellId, CellState, FoodId, FoodState, LeaderboardEntry, SlotId, Tick, Vec2, WorldConfig,
};

/// Maximum time remote cells are extrapolated from their last snapshot.
pub const DEAD_RECKONING_HORIZON_SECONDS: f32 = 0.1;

/// Smallest positional correction treated as a visible snap.
pub const MIN_CORRECTION_DISTANCE: f32 = 2.0;

/// Fraction of a cell radius used as an additional correction threshold.
pub const CORRECTION_RADIUS_FRACTION: f32 = 0.1;

/// Client simulation tuning derived from the server's world configuration.
#[must_use]
pub fn client_sim_config(world: &WorldConfig) -> SimConfig {
    SimConfig {
        world: world.clone(),
        ..SimConfig::default()
    }
}

/// Positional correction produced while reconciling the local cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Correction {
    /// Distance between the predicted and reconciled positions.
    pub distance: f32,
    /// Whether the correction exceeded the visible-snap threshold.
    pub exceeded_threshold: bool,
}

/// Client-predicted state of the local cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PredictedCell {
    /// Server cell identity.
    pub cell_id: CellId,
    /// Predicted position.
    pub position: Vec2,
    /// Velocity from the latest movement step.
    pub velocity: Vec2,
    /// Latest authoritative mass.
    pub mass: f32,
    /// Radius derived from mass.
    pub radius: f32,
}

impl PredictedCell {
    fn from_authoritative(state: &CellState) -> Self {
        Self {
            cell_id: state.id,
            position: state.pos,
            velocity: state.vel,
            mass: state.mass,
            radius: state.radius,
        }
    }

    fn apply(&mut self, direction: Vec2, config: &SimConfig) {
        let step = movement_step(self.position, direction, self.mass, config);
        self.position = step.position;
        self.velocity = step.velocity;
        self.radius = radius_for_mass(self.mass, config);
    }
}

/// One unacknowledged movement input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputCommand {
    /// Monotonic input sequence.
    pub seq: u32,
    /// Requested movement direction.
    pub direction: Vec2,
}

/// Local prediction state and unacknowledged input history.
#[derive(Debug, Clone, bevy::prelude::Resource)]
pub struct Predictor {
    config: SimConfig,
    cell: Option<PredictedCell>,
    unacked: VecDeque<InputCommand>,
    next_seq: u32,
    corrections: u64,
    large_corrections: u64,
}

impl Default for Predictor {
    fn default() -> Self {
        Self::new(SimConfig::default())
    }
}

impl Predictor {
    /// Creates a predictor with the supplied shared tuning.
    #[must_use]
    pub fn new(config: SimConfig) -> Self {
        Self {
            config,
            cell: None,
            unacked: VecDeque::new(),
            next_seq: 1,
            corrections: 0,
            large_corrections: 0,
        }
    }

    /// Replaces the simulation tuning and clears prediction state.
    pub fn set_config(&mut self, config: SimConfig) {
        self.config = config;
        self.clear();
    }

    /// Clears prediction state without resetting the tuning.
    pub fn clear(&mut self) {
        self.cell = None;
        self.unacked.clear();
        self.corrections = 0;
        self.large_corrections = 0;
    }

    /// Adopts an authoritative cell state and discards all pending inputs.
    pub fn adopt(&mut self, authoritative: &CellState) {
        self.cell = Some(PredictedCell::from_authoritative(authoritative));
        self.unacked.clear();
    }

    /// Returns the currently predicted cell, if any.
    #[must_use]
    pub fn cell(&self) -> Option<&PredictedCell> {
        self.cell.as_ref()
    }

    /// Number of inputs awaiting acknowledgement.
    #[must_use]
    pub fn pending_inputs(&self) -> usize {
        self.unacked.len()
    }

    /// Total reconciliations performed.
    #[must_use]
    pub fn corrections(&self) -> u64 {
        self.corrections
    }

    /// Reconciliations that exceeded the visible-snap threshold.
    #[must_use]
    pub fn large_corrections(&self) -> u64 {
        self.large_corrections
    }

    /// Predicts one movement step and queues its input for acknowledgement.
    pub fn predict(&mut self, direction: Vec2) -> Option<InputCommand> {
        let cell = self.cell.as_mut()?;
        cell.apply(direction, &self.config);
        let command = InputCommand {
            seq: self.next_seq,
            direction,
        };
        self.next_seq = self.next_seq.wrapping_add(1);
        self.unacked.push_back(command);
        Some(command)
    }

    /// Reconciles against the latest authoritative local cell state.
    pub fn reconcile(&mut self, authoritative: &CellState, acked_seq: u32) -> Correction {
        while self
            .unacked
            .front()
            .is_some_and(|command| command.seq <= acked_seq)
        {
            self.unacked.pop_front();
        }

        let predicted = self.cell.map(|cell| cell.position);
        self.cell = Some(PredictedCell::from_authoritative(authoritative));
        for command in &self.unacked {
            if let Some(cell) = self.cell.as_mut() {
                cell.apply(command.direction, &self.config);
            }
        }

        let reconciled = self.cell.map_or(authoritative.pos, |cell| cell.position);
        let distance = predicted.map_or(0.0, |position| horizontal_distance(position, reconciled));
        let threshold = correction_threshold(authoritative.radius);
        let exceeded_threshold = distance > threshold;
        self.corrections = self.corrections.saturating_add(1);
        if exceeded_threshold {
            self.large_corrections = self.large_corrections.saturating_add(1);
        }
        Correction {
            distance,
            exceeded_threshold,
        }
    }
}

/// Snapshots the client is rendering for a remote cell.
#[derive(Debug, Clone)]
pub struct RemoteCell {
    /// Latest authoritative state.
    pub state: CellState,
    /// Client clock at which the state arrived.
    pub received_at: f32,
    /// Number of corrections that exceeded the threshold.
    pub corrections: u64,
}

/// Client-side view of all networked entities.
#[derive(Debug, Clone, bevy::prelude::Resource)]
pub struct NetWorld {
    config: SimConfig,
    tick: Tick,
    local_slot: Option<SlotId>,
    local_cell_id: Option<CellId>,
    cells: BTreeMap<CellId, RemoteCell>,
    food: BTreeMap<FoodId, FoodState>,
    leaderboard: Vec<LeaderboardEntry>,
    corrections: u64,
}

impl Default for NetWorld {
    fn default() -> Self {
        Self {
            config: SimConfig::default(),
            tick: Tick(0),
            local_slot: None,
            local_cell_id: None,
            cells: BTreeMap::new(),
            food: BTreeMap::new(),
            leaderboard: Vec::new(),
            corrections: 0,
        }
    }
}

impl NetWorld {
    /// Clears all server-derived state while preserving tuning.
    pub fn clear(&mut self) {
        self.tick = Tick(0);
        self.local_slot = None;
        self.local_cell_id = None;
        self.cells.clear();
        self.food.clear();
        self.leaderboard.clear();
        self.corrections = 0;
    }

    /// Applies the room and simulation configuration from `Welcome`.
    pub fn set_world_config(&mut self, world: &WorldConfig, local_slot: SlotId) {
        self.config = client_sim_config(world);
        self.local_slot = Some(local_slot);
    }

    /// Returns the shared simulation tuning.
    #[must_use]
    pub fn sim_config(&self) -> &SimConfig {
        &self.config
    }

    /// Current server tick.
    #[must_use]
    pub fn tick(&self) -> Tick {
        self.tick
    }

    /// Local player slot.
    #[must_use]
    pub fn local_slot(&self) -> Option<SlotId> {
        self.local_slot
    }

    /// Local cell identity, if the player is alive.
    #[must_use]
    pub fn local_cell_id(&self) -> Option<CellId> {
        self.local_cell_id
    }

    /// Authoritative local cell state.
    #[must_use]
    pub fn local_cell(&self) -> Option<&CellState> {
        self.local_cell_id
            .and_then(|id| self.cells.get(&id))
            .map(|cell| &cell.state)
    }

    /// All known cells.
    pub fn cells(&self) -> impl Iterator<Item = (&CellId, &RemoteCell)> {
        self.cells.iter()
    }

    /// All known food entities.
    pub fn food(&self) -> impl Iterator<Item = (&FoodId, &FoodState)> {
        self.food.iter()
    }

    /// Latest leaderboard.
    #[must_use]
    pub fn leaderboard(&self) -> &[LeaderboardEntry] {
        &self.leaderboard
    }

    /// Total remote corrections above the threshold.
    #[must_use]
    pub fn corrections(&self) -> u64 {
        self.corrections
    }

    /// Replaces the whole world from a keyframe.
    pub fn apply_world_init(
        &mut self,
        tick: Tick,
        cells: Vec<CellState>,
        food: Vec<FoodState>,
        now: f32,
    ) {
        self.tick = tick;
        self.cells.clear();
        self.food.clear();
        for state in cells {
            self.insert_cell(state, now, false);
        }
        for state in food {
            self.food.insert(state.id, state);
        }
        self.update_local_cell();
    }

    /// Applies an incremental snapshot.
    pub fn apply_snapshot(
        &mut self,
        tick: Tick,
        cells: Vec<CellState>,
        food_added: Vec<FoodState>,
        food_removed: Vec<FoodId>,
        now: f32,
    ) {
        self.tick = tick;
        let live: BTreeSet<CellId> = cells.iter().map(|cell| cell.id).collect();
        self.cells.retain(|id, _| live.contains(id));
        for state in cells {
            self.insert_cell(state, now, true);
        }
        for id in food_removed {
            self.food.remove(&id);
        }
        for state in food_added {
            self.food.insert(state.id, state);
        }
        self.update_local_cell();
    }

    /// Replaces the leaderboard.
    pub fn apply_leaderboard(&mut self, entries: Vec<LeaderboardEntry>) {
        self.leaderboard = entries;
    }

    /// Adds the local cell after a respawn.
    pub fn apply_self_spawn(&mut self, state: CellState, now: f32) {
        self.insert_cell(state, now, false);
        self.update_local_cell();
    }

    /// Marks the local player as dead and drops the cell reference.
    pub fn mark_local_dead(&mut self) {
        if let Some(id) = self.local_cell_id.take() {
            self.cells.remove(&id);
        }
    }

    /// Dead-reckoned render position for a cell at the given client time.
    #[must_use]
    pub fn render_position(&self, id: CellId, now: f32) -> Option<Vec2> {
        let cell = self.cells.get(&id)?;
        let age = (now - cell.received_at).clamp(0.0, DEAD_RECKONING_HORIZON_SECONDS);
        Some(cell.state.pos + cell.state.vel * age)
    }

    fn insert_cell(&mut self, state: CellState, now: f32, check_correction: bool) {
        let threshold = correction_threshold(state.radius);
        let prior = self.cells.get(&state.id);
        let correction = check_correction
            && prior.is_some_and(|prior| {
                let rendered = dead_reckon(&prior.state, prior.received_at, now);
                horizontal_distance(rendered, state.pos) > threshold
            });
        let corrections = prior.map_or(0, |prior| prior.corrections);
        let corrections = if correction {
            self.corrections = self.corrections.saturating_add(1);
            corrections.saturating_add(1)
        } else {
            corrections
        };
        self.cells.insert(
            state.id,
            RemoteCell {
                state,
                received_at: now,
                corrections,
            },
        );
    }

    fn update_local_cell(&mut self) {
        self.local_cell_id = self.local_slot.and_then(|slot| {
            self.cells
                .values()
                .find(|cell| cell.state.slot_id == slot)
                .map(|cell| cell.state.id)
        });
    }
}

/// Computes a remote cell's extrapolated position.
#[must_use]
pub fn dead_reckon(state: &CellState, received_at: f32, now: f32) -> Vec2 {
    let age = (now - received_at).clamp(0.0, DEAD_RECKONING_HORIZON_SECONDS);
    state.pos + state.vel * age
}

/// Computes the visible-snap threshold for a cell radius.
#[must_use]
pub fn correction_threshold(radius: f32) -> f32 {
    MIN_CORRECTION_DISTANCE.max(radius * CORRECTION_RADIUS_FRACTION)
}

fn horizontal_distance(a: Vec2, b: Vec2) -> f32 {
    let delta = a - b;
    (delta.x * delta.x + delta.y * delta.y).sqrt()
}

#[cfg(test)]
mod tests {
    use super::{
        DEAD_RECKONING_HORIZON_SECONDS, NetWorld, Predictor, correction_threshold, dead_reckon,
    };
    use cell::{SimConfig, movement_step, radius_for_mass};
    use protocol::{CellId, CellState, Color, FoodId, FoodState, SlotId, Tick, Vec2};

    fn cell(id: u64, slot: u32, position: Vec2, mass: f32, config: &SimConfig) -> CellState {
        CellState {
            id: CellId(id),
            slot_id: SlotId(slot),
            name: format!("cell-{id}"),
            color: Color::new(10, 20, 30),
            pos: position,
            vel: Vec2::ZERO,
            mass,
            radius: radius_for_mass(mass, config),
            alive: true,
        }
    }

    fn food(id: u64) -> FoodState {
        FoodState {
            id: FoodId(id),
            pos: Vec2::new(1.0, 2.0),
            mass: 1.0,
            radius: 5.0,
        }
    }

    #[test]
    fn prediction_matches_shared_movement_step() {
        let config = SimConfig::default();
        let authoritative = cell(1, 1, Vec2::new(15.0, -20.0), 10.0, &config);
        let mut predictor = Predictor::new(config.clone());
        predictor.adopt(&authoritative);

        let direction = Vec2::new(1.0, 0.5);
        let command = predictor.predict(direction).expect("cell is alive");
        let expected = movement_step(authoritative.pos, direction, authoritative.mass, &config);

        assert_eq!(command.seq, 1);
        assert_eq!(predictor.cell().unwrap().position, expected.position);
        assert_eq!(predictor.pending_inputs(), 1);
    }

    #[test]
    fn reconciliation_discards_acked_inputs_and_replays_the_rest() {
        let config = SimConfig::default();
        let authoritative = cell(1, 1, Vec2::ZERO, 10.0, &config);
        let mut predictor = Predictor::new(config.clone());
        predictor.adopt(&authoritative);

        predictor.predict(Vec2::new(1.0, 0.0));
        predictor.predict(Vec2::new(0.0, 1.0));

        let after_first = movement_step(Vec2::ZERO, Vec2::new(1.0, 0.0), 10.0, &config);
        let mut server_state = authoritative.clone();
        server_state.pos = after_first.position;
        server_state.vel = after_first.velocity;
        predictor.reconcile(&server_state, 1);

        let expected = movement_step(server_state.pos, Vec2::new(0.0, 1.0), 10.0, &config);
        assert_eq!(predictor.cell().unwrap().position, expected.position);
        assert_eq!(predictor.pending_inputs(), 1);
    }

    #[test]
    fn dead_reckoning_stops_at_the_horizon() {
        let config = SimConfig::default();
        let mut state = cell(1, 1, Vec2::ZERO, 10.0, &config);
        state.vel = Vec2::new(100.0, 0.0);

        let halfway = dead_reckon(&state, 10.0, 10.0 + DEAD_RECKONING_HORIZON_SECONDS / 2.0);
        let held = dead_reckon(&state, 10.0, 20.0);

        assert!((halfway.x - 5.0).abs() < 0.001);
        assert!((held.x - 10.0).abs() < 0.001);
    }

    #[test]
    fn large_remote_corrections_are_counted() {
        let config = SimConfig::default();
        let mut world = NetWorld::default();
        world.set_world_config(&config.world, SlotId(9));
        world.apply_world_init(
            Tick(1),
            vec![cell(1, 1, Vec2::ZERO, 10.0, &config)],
            vec![],
            0.0,
        );

        world.apply_snapshot(
            Tick(2),
            vec![cell(1, 1, Vec2::new(100.0, 0.0), 10.0, &config)],
            vec![],
            vec![],
            0.01,
        );
        assert_eq!(world.corrections(), 1);

        world.apply_snapshot(
            Tick(3),
            vec![cell(1, 1, Vec2::new(101.0, 0.0), 10.0, &config)],
            vec![],
            vec![],
            0.02,
        );
        assert_eq!(world.corrections(), 1);
        assert!(correction_threshold(12.0) >= 2.0);
    }

    #[test]
    fn death_and_respawn_replace_local_cell_state() {
        let config = SimConfig::default();
        let mut world = NetWorld::default();
        world.set_world_config(&config.world, SlotId(1));
        world.apply_world_init(
            Tick(1),
            vec![cell(1, 1, Vec2::ZERO, 10.0, &config)],
            vec![],
            0.0,
        );
        assert_eq!(world.local_cell().unwrap().id, CellId(1));

        world.mark_local_dead();
        assert!(world.local_cell().is_none());
        assert_eq!(world.cells().count(), 0);

        world.apply_self_spawn(cell(7, 1, Vec2::new(30.0, 40.0), 10.0, &config), 1.0);
        assert_eq!(world.local_cell().unwrap().id, CellId(7));
        assert_eq!(world.local_cell().unwrap().pos, Vec2::new(30.0, 40.0));
    }

    #[test]
    fn snapshots_remove_missing_cells_and_food() {
        let config = SimConfig::default();
        let mut world = NetWorld::default();
        world.set_world_config(&config.world, SlotId(1));
        world.apply_world_init(
            Tick(1),
            vec![
                cell(1, 1, Vec2::ZERO, 10.0, &config),
                cell(2, 2, Vec2::new(1.0, 1.0), 10.0, &config),
            ],
            vec![food(1), food(2)],
            0.0,
        );

        world.apply_snapshot(
            Tick(2),
            vec![cell(1, 1, Vec2::ZERO, 10.0, &config)],
            vec![],
            vec![FoodId(1), FoodId(2)],
            0.1,
        );

        assert_eq!(world.cells().count(), 1);
        assert_eq!(world.food().count(), 0);
        assert_eq!(world.local_cell().unwrap().id, CellId(1));
    }
}
