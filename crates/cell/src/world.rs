//! Authoritative cell world, rules, and deterministic tick loop.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;

use protocol::{
    CellId, CellState, Color, FoodId, FoodState, LeaderboardEntry, SlotId, SlotInputs, Tick, Vec2,
    WorldConfig, WorldEvent,
};

use crate::grid::SpatialGrid;
use crate::rng::Rng;

/// Complete tuning and world configuration for a cell simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct SimConfig {
    /// Shared wire configuration and core world settings.
    pub world: WorldConfig,
    /// Mass gained from one food entity.
    pub food_mass: f32,
    /// Visual and collision radius of food.
    pub food_radius: f32,
    /// Cell radius multiplier: `sqrt(mass) * cell_radius_scale`.
    pub cell_radius_scale: f32,
    /// Speed of a cell at the configured starting mass.
    pub base_speed: f32,
    /// Mass-to-speed falloff exponent.
    pub speed_exponent: f32,
    /// Required eater/target mass ratio.
    pub eat_mass_ratio: f32,
    /// Required overlap as a fraction of the target radius.
    pub eat_overlap_fraction: f32,
    /// Maximum leaderboard entries.
    pub leaderboard_size: usize,
    /// Ticks between leaderboard refreshes.
    pub leaderboard_interval_ticks: u32,
    /// Maximum food entities replenished in one tick.
    pub max_food_replenish_per_tick: usize,
    /// Attempts to find a spawn position outside existing cells.
    pub spawn_attempts: u32,
    /// Uniform grid bucket size.
    pub grid_cell_size: f32,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            world: WorldConfig::default(),
            food_mass: 1.0,
            food_radius: 5.0,
            cell_radius_scale: 4.0,
            base_speed: 320.0,
            speed_exponent: 0.35,
            eat_mass_ratio: 1.25,
            eat_overlap_fraction: 0.4,
            leaderboard_size: 10,
            leaderboard_interval_ticks: 30,
            max_food_replenish_per_tick: 64,
            spawn_attempts: 16,
            grid_cell_size: 256.0,
        }
    }
}

impl SimConfig {
    /// Validates configuration values.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let world = &self.world;

        if !world.bounds_min.is_finite()
            || !world.bounds_max.is_finite()
            || world.bounds_max.x <= world.bounds_min.x
            || world.bounds_max.y <= world.bounds_min.y
        {
            return Err(ConfigError::new(
                "world bounds must be finite and non-empty",
            ));
        }
        if world.tick_rate == 0 {
            return Err(ConfigError::new("tick rate must be positive"));
        }
        if world.snapshot_rate == 0 {
            return Err(ConfigError::new("snapshot rate must be positive"));
        }
        if world.max_players == 0 {
            return Err(ConfigError::new("maximum players must be positive"));
        }
        if !world.starting_mass.is_finite() || world.starting_mass <= 0.0 {
            return Err(ConfigError::new(
                "starting mass must be finite and positive",
            ));
        }
        if !world.max_mass.is_finite() || world.max_mass < world.starting_mass {
            return Err(ConfigError::new(
                "maximum mass must be finite and at least the starting mass",
            ));
        }
        if !self.food_mass.is_finite() || self.food_mass <= 0.0 {
            return Err(ConfigError::new("food mass must be finite and positive"));
        }
        if !self.food_radius.is_finite() || self.food_radius <= 0.0 {
            return Err(ConfigError::new("food radius must be finite and positive"));
        }
        if !self.cell_radius_scale.is_finite() || self.cell_radius_scale <= 0.0 {
            return Err(ConfigError::new(
                "cell radius scale must be finite and positive",
            ));
        }
        if !self.base_speed.is_finite() || self.base_speed <= 0.0 {
            return Err(ConfigError::new("base speed must be finite and positive"));
        }
        if !self.speed_exponent.is_finite() || self.speed_exponent < 0.0 {
            return Err(ConfigError::new(
                "speed exponent must be finite and non-negative",
            ));
        }
        if !self.eat_mass_ratio.is_finite() || self.eat_mass_ratio < 1.0 {
            return Err(ConfigError::new("eat mass ratio must be at least 1.0"));
        }
        if !self.eat_overlap_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.eat_overlap_fraction)
        {
            return Err(ConfigError::new(
                "eat overlap fraction must be between 0.0 and 1.0",
            ));
        }
        if self.leaderboard_size == 0 {
            return Err(ConfigError::new("leaderboard size must be positive"));
        }
        if self.leaderboard_interval_ticks == 0 {
            return Err(ConfigError::new("leaderboard interval must be positive"));
        }
        if self.max_food_replenish_per_tick == 0 {
            return Err(ConfigError::new(
                "food replenishment per tick must be positive",
            ));
        }
        if self.spawn_attempts == 0 {
            return Err(ConfigError::new("spawn attempts must be positive"));
        }
        if !self.grid_cell_size.is_finite() || self.grid_cell_size <= 0.0 {
            return Err(ConfigError::new(
                "grid cell size must be finite and positive",
            ));
        }

        Ok(())
    }
}

/// Configuration validation failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    message: String,
}

impl ConfigError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for ConfigError {}

/// A slot's live or dead state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotState {
    /// The slot owns a live cell.
    Alive {
        /// Current cell entity.
        cell_id: CellId,
    },
    /// The slot is waiting to respawn.
    Dead {
        /// Tick at which the cell died.
        died_at: Tick,
        /// Tick at which respawn becomes available.
        respawn_at: Tick,
        /// Killer name, when known.
        killer: Option<String>,
    },
}

impl SlotState {
    /// Returns the live cell ID, if any.
    #[must_use]
    pub const fn alive_cell(&self) -> Option<CellId> {
        match self {
            Self::Alive { cell_id } => Some(*cell_id),
            Self::Dead { .. } => None,
        }
    }

    /// Returns true for a live slot.
    #[must_use]
    pub const fn is_alive(&self) -> bool {
        matches!(self, Self::Alive { .. })
    }
}

/// A participant slot and its controller-independent state.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    id: SlotId,
    name: String,
    color: Color,
    state: SlotState,
}

impl Slot {
    /// Stable slot ID.
    #[must_use]
    pub const fn id(&self) -> SlotId {
        self.id
    }

    /// Display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Display color.
    #[must_use]
    pub const fn color(&self) -> Color {
        self.color
    }

    /// Current live/dead state.
    #[must_use]
    pub const fn state(&self) -> &SlotState {
        &self.state
    }
}

/// Result of one movement step, shared with client prediction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MovementStep {
    /// New clamped position.
    pub position: Vec2,
    /// Velocity used for this step, in units per second.
    pub velocity: Vec2,
}

/// Respawn request failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RespawnError {
    /// No slot has the requested ID.
    UnknownSlot,
    /// The slot still owns a live cell.
    AlreadyAlive,
    /// The respawn delay has not elapsed.
    NotReady {
        /// Tick at which respawn becomes available.
        available_at: Tick,
    },
}

impl fmt::Display for RespawnError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSlot => formatter.write_str("unknown slot"),
            Self::AlreadyAlive => formatter.write_str("slot already has a live cell"),
            Self::NotReady { available_at } => {
                write!(formatter, "respawn is available at tick {available_at}")
            }
        }
    }
}

impl Error for RespawnError {}

/// Data produced by one tick for networking and bot views.
#[derive(Debug, Clone, PartialEq)]
pub struct TickOutcome {
    /// Tick that was simulated.
    pub tick: Tick,
    /// Cell-eat-cell events.
    pub events: Vec<WorldEvent>,
    /// Food added by replenishment.
    pub food_added: Vec<FoodState>,
    /// Food removed by consumption.
    pub food_removed: Vec<FoodId>,
    /// Whether the cached leaderboard was refreshed.
    pub leaderboard_updated: bool,
}

/// Full world state snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldSnapshot {
    /// Current tick.
    pub tick: Tick,
    /// All live cells.
    pub cells: Vec<CellState>,
    /// All food.
    pub food: Vec<FoodState>,
    /// Cached leaderboard.
    pub leaderboard: Vec<LeaderboardEntry>,
}

/// Authoritative cell simulation.
#[derive(Debug, Clone)]
pub struct World {
    config: SimConfig,
    seed: u64,
    rng: Rng,
    tick: Tick,
    next_slot_id: u32,
    next_cell_id: u64,
    next_food_id: u64,
    slots: BTreeMap<SlotId, Slot>,
    cells: BTreeMap<CellId, CellState>,
    food: BTreeMap<FoodId, FoodState>,
    leaderboard: Vec<LeaderboardEntry>,
}

impl World {
    /// Creates a world with a deterministic seed and fills initial food.
    pub fn new(config: SimConfig, seed: u64) -> Result<Self, ConfigError> {
        config.validate()?;

        let mut world = Self {
            config,
            seed,
            rng: Rng::new(seed),
            tick: Tick(0),
            next_slot_id: 1,
            next_cell_id: 1,
            next_food_id: 1,
            slots: BTreeMap::new(),
            cells: BTreeMap::new(),
            food: BTreeMap::new(),
            leaderboard: Vec::new(),
        };
        world.fill_initial_food();
        Ok(world)
    }

    /// Current simulation configuration.
    #[must_use]
    pub const fn config(&self) -> &SimConfig {
        &self.config
    }

    /// Seed used for deterministic randomness.
    #[must_use]
    pub const fn seed(&self) -> u64 {
        self.seed
    }

    /// Current simulation tick.
    #[must_use]
    pub const fn current_tick(&self) -> Tick {
        self.tick
    }

    /// Live cell count.
    #[must_use]
    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }

    /// Food count.
    #[must_use]
    pub fn food_count(&self) -> usize {
        self.food.len()
    }

    /// Slot count, including dead slots.
    #[must_use]
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// Iterates live cells in stable ID order.
    pub fn cells(&self) -> impl Iterator<Item = &CellState> {
        self.cells.values()
    }

    /// Iterates food in stable ID order.
    pub fn food(&self) -> impl Iterator<Item = &FoodState> {
        self.food.values()
    }

    /// Iterates slots in stable ID order.
    pub fn slots(&self) -> impl Iterator<Item = &Slot> {
        self.slots.values()
    }

    /// Returns a live cell by ID.
    #[must_use]
    pub fn cell(&self, id: CellId) -> Option<&CellState> {
        self.cells.get(&id)
    }

    /// Returns a slot by ID.
    #[must_use]
    pub fn slot(&self, id: SlotId) -> Option<&Slot> {
        self.slots.get(&id)
    }

    /// Cached leaderboard, sorted by mass descending.
    #[must_use]
    pub fn leaderboard(&self) -> &[LeaderboardEntry] {
        &self.leaderboard
    }

    /// Adds a participant slot and spawns its first cell.
    ///
    /// Returns `None` when the room is full or the slot ID space is exhausted.
    pub fn add_player(&mut self, name: impl Into<String>, color: Color) -> Option<SlotId> {
        if self.slots.len() >= usize::from(self.config.world.max_players) {
            return None;
        }

        let next_slot_id = self.next_slot_id.checked_add(1)?;
        let slot_id = SlotId(self.next_slot_id);
        self.next_slot_id = next_slot_id;

        let name = name.into();
        let cell = self.spawn_cell(slot_id, name.clone(), color);
        self.slots.insert(
            slot_id,
            Slot {
                id: slot_id,
                name,
                color,
                state: SlotState::Alive { cell_id: cell.id },
            },
        );
        self.rebuild_leaderboard();
        Some(slot_id)
    }

    /// Updates a slot's display identity and all of its live cells.
    ///
    /// Used when a human takes over a bot-controlled slot so the cell keeps its
    /// state but the leaderboard and renders show the human's identity.
    pub fn set_slot_identity(
        &mut self,
        slot_id: SlotId,
        name: impl Into<String>,
        color: Color,
    ) -> bool {
        let name = name.into();
        let Some(slot) = self.slots.get_mut(&slot_id) else {
            return false;
        };
        slot.name = name.clone();
        slot.color = color;
        if let SlotState::Alive { cell_id } = slot.state {
            if let Some(cell) = self.cells.get_mut(&cell_id) {
                cell.name = name;
                cell.color = color;
            }
        }
        self.rebuild_leaderboard();
        true
    }

    /// Removes a slot and its live cell.
    pub fn remove_player(&mut self, slot_id: SlotId) -> bool {
        let Some(slot) = self.slots.remove(&slot_id) else {
            return false;
        };
        if let SlotState::Alive { cell_id } = slot.state {
            self.cells.remove(&cell_id);
        }
        self.rebuild_leaderboard();
        true
    }

    /// Respawns a dead slot once its delay has elapsed.
    pub fn request_respawn(&mut self, slot_id: SlotId) -> Result<CellState, RespawnError> {
        let slot = self.slots.get(&slot_id).ok_or(RespawnError::UnknownSlot)?;
        let available_at = match &slot.state {
            SlotState::Alive { .. } => return Err(RespawnError::AlreadyAlive),
            SlotState::Dead { respawn_at, .. } => *respawn_at,
        };
        if self.tick < available_at {
            return Err(RespawnError::NotReady { available_at });
        }

        let name = slot.name.clone();
        let color = slot.color;
        let cell = self.spawn_cell(slot_id, name, color);
        if let Some(slot) = self.slots.get_mut(&slot_id) {
            slot.state = SlotState::Alive { cell_id: cell.id };
        }
        self.rebuild_leaderboard();
        Ok(cell)
    }

    /// Advances the world by one tick.
    ///
    /// Tick order: increment tick, move cells, eat food, eat cells, apply
    /// deaths, replenish food, refresh leaderboard.
    pub fn tick(&mut self, inputs: &SlotInputs) -> TickOutcome {
        self.tick = Tick(self.tick.0 + 1);

        self.move_cells(inputs);
        let food_removed = self.consume_food();
        let events = self.consume_cells();
        let deaths = !events.is_empty();

        let mut food_added = Vec::new();
        self.replenish_food(&mut food_added);

        let interval = u64::from(self.config.leaderboard_interval_ticks);
        let leaderboard_updated = deaths || self.tick.0 % interval == 0;
        if leaderboard_updated {
            self.rebuild_leaderboard();
        }

        TickOutcome {
            tick: self.tick,
            events,
            food_added,
            food_removed,
            leaderboard_updated,
        }
    }

    /// Builds a full snapshot for networking or bot perception.
    #[must_use]
    pub fn snapshot(&self) -> WorldSnapshot {
        WorldSnapshot {
            tick: self.tick,
            cells: self.cells.values().cloned().collect(),
            food: self.food.values().cloned().collect(),
            leaderboard: self.leaderboard.clone(),
        }
    }

    /// Food within a circle, used by simple bot perception.
    #[must_use]
    pub fn food_near(&self, center: Vec2, radius: f32) -> Vec<&FoodState> {
        if !center.is_finite() || !radius.is_finite() || radius < 0.0 {
            return Vec::new();
        }
        let radius_squared = radius * radius;
        self.food
            .values()
            .filter(|food| (food.pos - center).length_squared() <= radius_squared)
            .collect()
    }

    /// Stable hash of the full simulation state.
    #[must_use]
    pub fn state_hash(&self) -> u64 {
        let mut hasher = StateHasher::new();

        hasher.write_u64(self.seed);
        hasher.write_u64(self.rng.state());
        hasher.write_u64(self.tick.0);
        hasher.write_u32(self.next_slot_id);
        hasher.write_u64(self.next_cell_id);
        hasher.write_u64(self.next_food_id);
        hasher.write_config(&self.config);

        hasher.write_u64(self.slots.len() as u64);
        for slot in self.slots.values() {
            hasher.write_u32(slot.id.0);
            hasher.write_string(&slot.name);
            hasher.write_u8(slot.color.r);
            hasher.write_u8(slot.color.g);
            hasher.write_u8(slot.color.b);
            match &slot.state {
                SlotState::Alive { cell_id } => {
                    hasher.write_u8(1);
                    hasher.write_u64(cell_id.0);
                }
                SlotState::Dead {
                    died_at,
                    respawn_at,
                    killer,
                } => {
                    hasher.write_u8(2);
                    hasher.write_u64(died_at.0);
                    hasher.write_u64(respawn_at.0);
                    match killer {
                        Some(killer) => {
                            hasher.write_u8(1);
                            hasher.write_string(killer);
                        }
                        None => hasher.write_u8(0),
                    }
                }
            }
        }

        hasher.write_u64(self.cells.len() as u64);
        for cell in self.cells.values() {
            hasher.write_u64(cell.id.0);
            hasher.write_u32(cell.slot_id.0);
            hasher.write_string(&cell.name);
            hasher.write_u8(cell.color.r);
            hasher.write_u8(cell.color.g);
            hasher.write_u8(cell.color.b);
            hasher.write_vec2(cell.pos);
            hasher.write_vec2(cell.vel);
            hasher.write_f32(cell.mass);
            hasher.write_f32(cell.radius);
            hasher.write_u8(u8::from(cell.alive));
        }

        hasher.write_u64(self.food.len() as u64);
        for food in self.food.values() {
            hasher.write_u64(food.id.0);
            hasher.write_vec2(food.pos);
            hasher.write_f32(food.mass);
            hasher.write_f32(food.radius);
        }

        hasher.write_u64(self.leaderboard.len() as u64);
        for entry in &self.leaderboard {
            hasher.write_u32(entry.slot_id.0);
            hasher.write_string(&entry.name);
            hasher.write_f32(entry.mass);
        }

        hasher.finish()
    }

    fn move_cells(&mut self, inputs: &SlotInputs) {
        for cell in self.cells.values_mut() {
            let direction = inputs.get(&cell.slot_id).copied().unwrap_or(Vec2::ZERO);
            let step = movement_step(cell.pos, direction, cell.mass, &self.config);
            cell.pos = step.position;
            cell.vel = step.velocity;
            cell.radius = radius_for_mass(cell.mass, &self.config);
        }
    }

    fn consume_food(&mut self) -> Vec<FoodId> {
        let mut food_grid = SpatialGrid::new(self.config.grid_cell_size);
        for food in self.food.values() {
            food_grid.insert(food.id.0, food.pos);
        }

        let cell_ids: Vec<CellId> = self.cells.keys().copied().collect();
        let mut consumed = BTreeSet::new();
        let mut gains: BTreeMap<CellId, f32> = BTreeMap::new();

        for cell_id in cell_ids {
            let Some(cell) = self.cells.get(&cell_id) else {
                continue;
            };
            let radius_squared = cell.radius * cell.radius;
            let mut nearby = food_grid.query_circle(cell.pos, cell.radius);
            nearby.sort_unstable();

            for raw_id in nearby {
                let food_id = FoodId(raw_id);
                if consumed.contains(&food_id) {
                    continue;
                }
                let Some(food) = self.food.get(&food_id) else {
                    continue;
                };
                if (food.pos - cell.pos).length_squared() <= radius_squared {
                    consumed.insert(food_id);
                    *gains.entry(cell_id).or_insert(0.0) += food.mass;
                }
            }
        }

        for (cell_id, gain) in gains {
            if let Some(cell) = self.cells.get_mut(&cell_id) {
                cell.mass = (cell.mass + gain).min(self.config.world.max_mass);
                cell.radius = radius_for_mass(cell.mass, &self.config);
            }
        }

        let removed: Vec<FoodId> = consumed.into_iter().collect();
        for food_id in &removed {
            self.food.remove(food_id);
        }
        removed
    }

    fn consume_cells(&mut self) -> Vec<WorldEvent> {
        let mut cell_grid = SpatialGrid::new(self.config.grid_cell_size);
        for cell in self.cells.values() {
            cell_grid.insert(cell.id.0, cell.pos);
        }

        let mut order: Vec<CellId> = self.cells.keys().copied().collect();
        order.sort_by(|left, right| {
            let left_cell = &self.cells[left];
            let right_cell = &self.cells[right];
            right_cell
                .mass
                .total_cmp(&left_cell.mass)
                .then_with(|| left.cmp(right))
        });

        let mut eaten = BTreeSet::new();
        let mut has_eaten = BTreeSet::new();
        let mut deaths: BTreeMap<CellId, String> = BTreeMap::new();
        let mut events = Vec::new();

        for eater_id in order {
            if eaten.contains(&eater_id) || has_eaten.contains(&eater_id) {
                continue;
            }
            let Some(eater) = self.cells.get(&eater_id) else {
                continue;
            };
            let eater_position = eater.pos;
            let eater_radius = eater.radius;
            let eater_slot = eater.slot_id;
            let eater_name = eater.name.clone();

            let mut targets: Vec<CellId> = cell_grid
                .query_circle(eater_position, eater_radius)
                .into_iter()
                .map(CellId)
                .filter(|id| *id != eater_id && !eaten.contains(id))
                .collect();
            targets.sort_unstable();

            for target_id in targets {
                if eaten.contains(&eater_id) {
                    break;
                }
                let Some(target) = self.cells.get(&target_id) else {
                    continue;
                };
                let eater = &self.cells[&eater_id];
                if eater.mass < self.config.eat_mass_ratio * target.mass {
                    continue;
                }
                let threshold = eater.radius - self.config.eat_overlap_fraction * target.radius;
                if threshold <= 0.0
                    || (target.pos - eater.pos).length_squared() >= threshold * threshold
                {
                    continue;
                }

                let target_slot = target.slot_id;
                let target_name = target.name.clone();
                let target_mass = target.mass;

                if let Some(eater) = self.cells.get_mut(&eater_id) {
                    eater.mass = (eater.mass + target_mass).min(self.config.world.max_mass);
                    eater.radius = radius_for_mass(eater.mass, &self.config);
                }

                eaten.insert(target_id);
                has_eaten.insert(eater_id);
                deaths.insert(target_id, eater_name.clone());
                events.push(WorldEvent::CellEaten {
                    eater_slot,
                    eaten_slot: target_slot,
                    eater_name: eater_name.clone(),
                    eaten_name: target_name,
                });
                break;
            }
        }

        for (cell_id, killer) in deaths {
            let Some(cell) = self.cells.remove(&cell_id) else {
                continue;
            };
            if let Some(slot) = self.slots.get_mut(&cell.slot_id) {
                slot.state = SlotState::Dead {
                    died_at: self.tick,
                    respawn_at: Tick(
                        self.tick.0 + u64::from(self.config.world.respawn_delay_ticks),
                    ),
                    killer: Some(killer),
                };
            }
        }

        events
    }

    fn replenish_food(&mut self, added: &mut Vec<FoodState>) {
        let target = self.config.world.food_target as usize;
        let mut current = self.food.len();
        let mut spawned = 0;

        while current < target && spawned < self.config.max_food_replenish_per_tick {
            added.push(self.spawn_food());
            current += 1;
            spawned += 1;
        }
    }

    fn fill_initial_food(&mut self) {
        let target = self.config.world.food_target as usize;
        while self.food.len() < target {
            self.spawn_food();
        }
    }

    fn spawn_cell(&mut self, slot_id: SlotId, name: String, color: Color) -> CellState {
        let cell_id = CellId(self.next_cell_id);
        self.next_cell_id = self
            .next_cell_id
            .checked_add(1)
            .expect("cell ID space exhausted");
        let mass = self.config.world.starting_mass;
        let radius = radius_for_mass(mass, &self.config);
        let pos = self.random_spawn_position(radius, true);
        let cell = CellState {
            id: cell_id,
            slot_id,
            name,
            color,
            pos,
            vel: Vec2::ZERO,
            mass,
            radius,
            alive: true,
        };
        self.cells.insert(cell_id, cell.clone());
        cell
    }

    fn spawn_food(&mut self) -> FoodState {
        self.spawn_food_internal(None)
    }

    #[cfg(test)]
    fn spawn_food_at(&mut self, position: Vec2) -> FoodState {
        self.spawn_food_internal(Some(position))
    }

    fn spawn_food_internal(&mut self, position: Option<Vec2>) -> FoodState {
        let food_id = FoodId(self.next_food_id);
        self.next_food_id = self
            .next_food_id
            .checked_add(1)
            .expect("food ID space exhausted");
        let pos = position
            .filter(|pos| pos.is_finite())
            .unwrap_or_else(|| self.random_spawn_position(self.config.food_radius, true));
        let food = FoodState {
            id: food_id,
            pos,
            mass: self.config.food_mass,
            radius: self.config.food_radius,
        };
        self.food.insert(food_id, food.clone());
        food
    }

    fn random_spawn_position(&mut self, radius: f32, avoid_cells: bool) -> Vec2 {
        let min = self.config.world.bounds_min;
        let max = self.config.world.bounds_max;
        let low = min + Vec2::new(radius, radius);
        let high = max - Vec2::new(radius, radius);
        let mut candidate = Vec2::new((min.x + max.x) * 0.5, (min.y + max.y) * 0.5);

        for _ in 0..self.config.spawn_attempts {
            candidate = Vec2::new(
                self.rng.range_f32(low.x, high.x),
                self.rng.range_f32(low.y, high.y),
            );
            if !avoid_cells || !self.overlaps_cell(candidate, radius) {
                return candidate;
            }
        }

        candidate
    }

    fn overlaps_cell(&self, position: Vec2, radius: f32) -> bool {
        self.cells
            .values()
            .any(|cell| (cell.pos - position).length_squared() < (cell.radius + radius).powi(2))
    }

    fn rebuild_leaderboard(&mut self) {
        let mut entries: Vec<LeaderboardEntry> = self
            .cells
            .values()
            .map(|cell| LeaderboardEntry {
                slot_id: cell.slot_id,
                name: cell.name.clone(),
                mass: cell.mass,
            })
            .collect();
        entries.sort_by(|left, right| {
            right
                .mass
                .total_cmp(&left.mass)
                .then_with(|| left.slot_id.cmp(&right.slot_id))
        });
        entries.truncate(self.config.leaderboard_size);
        self.leaderboard = entries;
    }
}

/// Radius derived from mass.
#[must_use]
pub fn radius_for_mass(mass: f32, config: &SimConfig) -> f32 {
    mass.max(0.0).sqrt() * config.cell_radius_scale
}

/// Speed derived from mass.
#[must_use]
pub fn speed_for_mass(mass: f32, config: &SimConfig) -> f32 {
    let starting_mass = config.world.starting_mass;
    let mass = if mass.is_finite() {
        mass.clamp(starting_mass, config.world.max_mass)
    } else {
        starting_mass
    };
    config.base_speed * (mass / starting_mass).powf(-config.speed_exponent)
}

/// Normalizes movement input, rejecting non-finite values and clamping to unit length.
#[must_use]
pub fn normalize_input(direction: Vec2) -> Vec2 {
    if !direction.is_finite() {
        return Vec2::ZERO;
    }
    let length_squared = direction.length_squared();
    if length_squared > 1.0 {
        direction / length_squared.sqrt()
    } else {
        direction
    }
}

/// Pure movement step used by both the server and client prediction.
#[must_use]
pub fn movement_step(
    position: Vec2,
    direction: Vec2,
    mass: f32,
    config: &SimConfig,
) -> MovementStep {
    let direction = normalize_input(direction);
    let velocity = direction * speed_for_mass(mass, config);
    let seconds = 1.0 / f32::from(config.world.tick_rate);
    let radius = radius_for_mass(mass, config);
    let position = clamp_position(position + velocity * seconds, radius, config);

    MovementStep { position, velocity }
}

fn clamp_position(position: Vec2, radius: f32, config: &SimConfig) -> Vec2 {
    let min = config.world.bounds_min;
    let max = config.world.bounds_max;
    let center = Vec2::new((min.x + max.x) * 0.5, (min.y + max.y) * 0.5);

    if !position.is_finite() || !radius.is_finite() {
        return center;
    }

    let low = min + Vec2::new(radius, radius);
    let high = max - Vec2::new(radius, radius);

    Vec2::new(
        if low.x <= high.x {
            position.x.clamp(low.x, high.x)
        } else {
            center.x
        },
        if low.y <= high.y {
            position.y.clamp(low.y, high.y)
        } else {
            center.y
        },
    )
}

struct StateHasher {
    value: u64,
}

impl StateHasher {
    fn new() -> Self {
        Self {
            value: 0xcbf2_9ce4_8422_2325,
        }
    }

    fn finish(self) -> u64 {
        self.value
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.value ^= u64::from(*byte);
            self.value = self.value.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    fn write_u8(&mut self, value: u8) {
        self.write(&[value]);
    }

    fn write_u32(&mut self, value: u32) {
        self.write(&value.to_le_bytes());
    }

    fn write_u64(&mut self, value: u64) {
        self.write(&value.to_le_bytes());
    }

    fn write_f32(&mut self, value: f32) {
        let bits = if value == 0.0 { 0 } else { value.to_bits() };
        self.write_u64(u64::from(bits));
    }

    fn write_vec2(&mut self, value: Vec2) {
        self.write_f32(value.x);
        self.write_f32(value.y);
    }

    fn write_string(&mut self, value: &str) {
        self.write_u64(value.len() as u64);
        self.write(value.as_bytes());
    }

    fn write_config(&mut self, config: &SimConfig) {
        self.write_vec2(config.world.bounds_min);
        self.write_vec2(config.world.bounds_max);
        self.write_u32(u32::from(config.world.tick_rate));
        self.write_u32(u32::from(config.world.snapshot_rate));
        self.write_u32(config.world.food_target);
        self.write_u32(u32::from(config.world.max_players));
        self.write_f32(config.world.starting_mass);
        self.write_f32(config.world.max_mass);
        self.write_u32(config.world.respawn_delay_ticks);
        self.write_f32(config.food_mass);
        self.write_f32(config.food_radius);
        self.write_f32(config.cell_radius_scale);
        self.write_f32(config.base_speed);
        self.write_f32(config.speed_exponent);
        self.write_f32(config.eat_mass_ratio);
        self.write_f32(config.eat_overlap_fraction);
        self.write_u64(config.leaderboard_size as u64);
        self.write_u32(config.leaderboard_interval_ticks);
        self.write_u64(config.max_food_replenish_per_tick as u64);
        self.write_u32(config.spawn_attempts);
        self.write_f32(config.grid_cell_size);
    }
}

#[cfg(test)]
mod tests;
