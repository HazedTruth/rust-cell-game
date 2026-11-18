//! Cell-game bot controllers and difficulty presets.
//!
//! Bots consume a public simulation view and produce movement directions through
//! the same input path as human players.

use std::collections::VecDeque;

use cell::{CellState, FoodState, SlotState, Vec2, World, WorldConfig};
use protocol::{BotDifficulty, SlotId};

/// Default decision rate for bots in hertz.
pub const DEFAULT_THINK_RATE_HZ: u16 = 5;

const _: () = assert!(DEFAULT_THINK_RATE_HZ < cell::TICK_RATE_HZ);

/// Generic controller seam that maps a simulation view to an action.
pub trait BotController<V, A> {
    /// Advances one simulation tick and returns the action to apply.
    fn tick(&mut self, view: &V) -> A;
}

/// Tunable bot behavior parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Difficulty {
    /// Extra ticks before a new decision is applied.
    pub reaction_delay_ticks: u32,
    /// Maximum angular aim noise in radians.
    pub aim_noise_radians: f32,
    /// Chance each think to pick a random direction instead.
    pub wander_chance: f32,
    /// How much larger a threat must be to trigger fleeing.
    pub flee_mass_ratio: f32,
    /// How much smaller prey must be to be considered edible.
    pub chase_mass_ratio: f32,
    /// Radius used when scanning for nearby entities.
    pub perception_radius: f32,
    /// Distance from bounds treated as dangerous.
    pub edge_margin: f32,
}

impl Difficulty {
    /// Conservative and slow bot.
    #[must_use]
    pub const fn easy() -> Self {
        Self {
            reaction_delay_ticks: 10,
            aim_noise_radians: 0.45,
            wander_chance: 0.20,
            flee_mass_ratio: 1.05,
            chase_mass_ratio: 1.35,
            perception_radius: 700.0,
            edge_margin: 180.0,
        }
    }

    /// Default room-fill bot.
    #[must_use]
    pub const fn medium() -> Self {
        Self {
            reaction_delay_ticks: 6,
            aim_noise_radians: 0.20,
            wander_chance: 0.08,
            flee_mass_ratio: 1.10,
            chase_mass_ratio: 1.25,
            perception_radius: 900.0,
            edge_margin: 220.0,
        }
    }

    /// Aggressive and responsive bot.
    #[must_use]
    pub const fn hard() -> Self {
        Self {
            reaction_delay_ticks: 2,
            aim_noise_radians: 0.08,
            wander_chance: 0.03,
            flee_mass_ratio: 1.15,
            chase_mass_ratio: 1.20,
            perception_radius: 1_100.0,
            edge_margin: 260.0,
        }
    }

    /// Maximum reaction speed and perception.
    #[must_use]
    pub const fn expert() -> Self {
        Self {
            reaction_delay_ticks: 0,
            aim_noise_radians: 0.03,
            wander_chance: 0.01,
            flee_mass_ratio: 1.20,
            chase_mass_ratio: 1.12,
            perception_radius: 1_400.0,
            edge_margin: 300.0,
        }
    }

    /// Default room-fill preset.
    #[must_use]
    pub const fn normal() -> Self {
        Self::medium()
    }
}

impl Default for Difficulty {
    fn default() -> Self {
        Self::normal()
    }
}

impl From<BotDifficulty> for Difficulty {
    fn from(difficulty: BotDifficulty) -> Self {
        match difficulty {
            BotDifficulty::Easy => Self::easy(),
            BotDifficulty::Normal => Self::normal(),
            BotDifficulty::Hard => Self::hard(),
            BotDifficulty::Expert => Self::expert(),
        }
    }
}

/// Simulated perception and input latency for a bot.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Latency {
    /// Age of the perception snapshot used for a decision.
    pub perception_delay_ticks: u32,
    /// Extra delay applied between a decision and its movement input.
    pub input_delay_ticks: u32,
    /// Maximum random extra ticks added to each scheduled delay.
    pub jitter_ticks: u32,
}

impl Latency {
    /// No simulated latency.
    pub const ZERO: Self = Self {
        perception_delay_ticks: 0,
        input_delay_ticks: 0,
        jitter_ticks: 0,
    };

    /// Converts millisecond configuration into simulation ticks.
    #[must_use]
    pub fn from_millis(perception_ms: u64, input_ms: u64, jitter_ms: u64, tick_rate: u16) -> Self {
        let tick_rate = tick_rate as u64;
        if tick_rate == 0 {
            return Self::ZERO;
        }
        let to_ticks = |ms: u64| {
            let ticks = ms.saturating_mul(tick_rate).saturating_add(999) / 1_000;
            u32::try_from(ticks).unwrap_or(u32::MAX)
        };
        Self {
            perception_delay_ticks: to_ticks(perception_ms),
            input_delay_ticks: to_ticks(input_ms),
            jitter_ticks: to_ticks(jitter_ms),
        }
    }
}

#[derive(Debug, Clone)]
struct PendingPerception {
    due_tick: u64,
    view: BotView,
}

#[derive(Debug, Clone)]
struct PendingInput {
    due_tick: u64,
    direction: Vec2,
}

/// Public information a bot may use for decisions.
#[derive(Debug, Clone, PartialEq)]
pub struct BotView {
    /// World bounds and tuning relevant to movement.
    pub world: WorldConfig,
    /// Controlled slot.
    pub slot_id: SlotId,
    /// Current live cell, if any.
    pub self_cell: Option<CellState>,
    /// Nearby visible cells.
    pub cells: Vec<CellState>,
    /// Nearby visible food.
    pub food: Vec<FoodState>,
}

/// Builds a perception snapshot for one slot from the authoritative world.
#[must_use]
pub fn perceive(world: &World, slot_id: SlotId, radius: f32) -> BotView {
    let self_cell = world.slot(slot_id).and_then(|slot| match slot.state() {
        SlotState::Alive { cell_id } => world.cell(*cell_id).cloned(),
        SlotState::Dead { .. } => None,
    });
    let center = self_cell.as_ref().map_or(Vec2::ZERO, |cell| cell.pos);
    let mut cells: Vec<CellState> = if self_cell.is_some() {
        world
            .cells()
            .filter(|cell| cell.slot_id != slot_id)
            .filter(|cell| (cell.pos - center).length_squared() <= radius * radius)
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    cells.sort_by_key(|cell| cell.id);
    let mut food = world
        .food_near(center, radius)
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    food.sort_by_key(|item| item.id);

    BotView {
        world: world.config().world.clone(),
        slot_id,
        self_cell,
        cells,
        food,
    }
}

/// Stateful bot controller.
#[derive(Debug, Clone)]
pub struct BotBrain {
    difficulty: Difficulty,
    latency: Latency,
    think_interval_ticks: u32,
    ticks_until_think: u32,
    current_direction: Vec2,
    wander_seed: u64,
    latency_seed: u64,
    tick_count: u64,
    pending_perceptions: VecDeque<PendingPerception>,
    pending_inputs: VecDeque<PendingInput>,
}

impl BotBrain {
    /// Creates a brain with the given difficulty and think rate.
    #[must_use]
    pub fn new(difficulty: Difficulty, think_rate_hz: u16, seed: u64) -> Self {
        Self::with_latency(difficulty, think_rate_hz, seed, Latency::ZERO)
    }

    /// Creates a brain with simulated perception and input latency.
    #[must_use]
    pub fn with_latency(
        difficulty: Difficulty,
        think_rate_hz: u16,
        seed: u64,
        latency: Latency,
    ) -> Self {
        let think_rate_hz = think_rate_hz.max(1);
        Self {
            difficulty,
            latency,
            think_interval_ticks: (u32::from(cell::TICK_RATE_HZ) / u32::from(think_rate_hz)).max(1),
            ticks_until_think: 0,
            current_direction: Vec2::ZERO,
            wander_seed: seed,
            latency_seed: seed ^ 0x1a7e_11ce_5eed,
            tick_count: 0,
            pending_perceptions: VecDeque::new(),
            pending_inputs: VecDeque::new(),
        }
    }

    /// Difficulty preset used by this brain.
    #[must_use]
    pub const fn difficulty(&self) -> Difficulty {
        self.difficulty
    }

    /// Simulated latency used by this brain.
    #[must_use]
    pub const fn latency(&self) -> Latency {
        self.latency
    }

    /// Advances one simulation tick and returns the movement direction to apply.
    pub fn tick(&mut self, view: &BotView) -> Vec2 {
        if view.self_cell.is_none() {
            self.current_direction = Vec2::ZERO;
            self.ticks_until_think = 0;
            self.pending_perceptions.clear();
            self.pending_inputs.clear();
            return Vec2::ZERO;
        }

        self.tick_count = self.tick_count.saturating_add(1);

        while self
            .pending_perceptions
            .front()
            .is_some_and(|pending| pending.due_tick <= self.tick_count)
        {
            let Some(pending) = self.pending_perceptions.pop_front() else {
                break;
            };
            let desired = decide(&pending.view, self.difficulty, &mut self.wander_seed);
            self.schedule_input(desired);
        }

        while self
            .pending_inputs
            .front()
            .is_some_and(|pending| pending.due_tick <= self.tick_count)
        {
            let Some(pending) = self.pending_inputs.pop_front() else {
                break;
            };
            self.current_direction = pending.direction;
        }

        if self.ticks_until_think == 0 {
            self.ticks_until_think = self.think_interval_ticks;
            let perception_delay = self.perception_delay_ticks();
            if perception_delay == 0 {
                let desired = decide(view, self.difficulty, &mut self.wander_seed);
                self.schedule_input(desired);
            } else {
                self.pending_perceptions.push_back(PendingPerception {
                    due_tick: self.tick_count.saturating_add(perception_delay),
                    view: view.clone(),
                });
            }
        }

        if self.ticks_until_think > 0 {
            self.ticks_until_think -= 1;
        }

        self.current_direction
    }

    fn schedule_input(&mut self, direction: Vec2) {
        let delay = self.input_delay_ticks();
        if delay == 0 {
            self.current_direction = direction;
        } else {
            self.pending_inputs.push_back(PendingInput {
                due_tick: self.tick_count.saturating_add(delay),
                direction,
            });
        }
    }

    fn perception_delay_ticks(&mut self) -> u64 {
        let base = u64::from(self.latency.perception_delay_ticks);
        let jitter = u64::from(self.jitter_ticks());
        base.saturating_add(jitter)
    }

    fn input_delay_ticks(&mut self) -> u64 {
        let base = u64::from(self.difficulty.reaction_delay_ticks)
            .saturating_add(u64::from(self.latency.input_delay_ticks));
        let jitter = u64::from(self.jitter_ticks());
        base.saturating_add(jitter)
    }

    fn jitter_ticks(&mut self) -> u32 {
        if self.latency.jitter_ticks == 0 {
            return 0;
        }
        let span = u64::from(self.latency.jitter_ticks).saturating_add(1);
        let value = (f64::from(unit_f32(&mut self.latency_seed)) * span as f64) as u64;
        u32::try_from(value.min(u64::from(self.latency.jitter_ticks))).unwrap_or(0)
    }
}

impl BotController<BotView, Vec2> for BotBrain {
    fn tick(&mut self, view: &BotView) -> Vec2 {
        BotBrain::tick(self, view)
    }
}

#[derive(Debug, Clone)]
struct PendingGunPerception {
    due_tick: u64,
    view: gunlvlup::BotView,
}

#[derive(Debug, Clone)]
struct PendingGunIntent {
    due_tick: u64,
    intent: gunlvlup::GunBotIntent,
}

/// Stateful GunLvlUp bot controller.
#[derive(Debug, Clone)]
pub struct GunBotController {
    difficulty: BotDifficulty,
    latency: Latency,
    think_interval_ticks: u32,
    ticks_until_think: u32,
    seed: u64,
    latency_seed: u64,
    tick_count: u64,
    current: gunlvlup::GunBotIntent,
    pending_perceptions: VecDeque<PendingGunPerception>,
    pending_intents: VecDeque<PendingGunIntent>,
}

impl GunBotController {
    /// Creates a controller with the default GunLvlUp think rate.
    #[must_use]
    pub fn new(difficulty: BotDifficulty, seed: u64) -> Self {
        Self::with_latency(difficulty, seed, Latency::ZERO, 30)
    }

    /// Creates a controller with simulated perception and input latency.
    #[must_use]
    pub fn with_latency(
        difficulty: BotDifficulty,
        seed: u64,
        latency: Latency,
        tick_rate: u16,
    ) -> Self {
        let think_rate_hz = u32::from(DEFAULT_THINK_RATE_HZ);
        let tick_rate = u32::from(tick_rate.max(1));
        Self {
            difficulty,
            latency,
            think_interval_ticks: (tick_rate / think_rate_hz).max(1),
            ticks_until_think: 0,
            seed,
            latency_seed: seed ^ 0x6c75_6e6c_766c_7570,
            tick_count: 0,
            current: gunlvlup::GunBotIntent::default(),
            pending_perceptions: VecDeque::new(),
            pending_intents: VecDeque::new(),
        }
    }

    /// Difficulty preset used by this controller.
    #[must_use]
    pub const fn difficulty(&self) -> BotDifficulty {
        self.difficulty
    }

    fn schedule_intent(&mut self, intent: gunlvlup::GunBotIntent) {
        let delay = u64::from(self.latency.input_delay_ticks)
            .saturating_add(u64::from(self.jitter_ticks()));
        if delay == 0 {
            self.current = intent;
        } else {
            self.pending_intents.push_back(PendingGunIntent {
                due_tick: self.tick_count.saturating_add(delay),
                intent,
            });
        }
    }

    fn jitter_ticks(&mut self) -> u32 {
        if self.latency.jitter_ticks == 0 {
            return 0;
        }
        let span = u64::from(self.latency.jitter_ticks).saturating_add(1);
        let value = (f64::from(unit_f32(&mut self.latency_seed)) * span as f64) as u64;
        u32::try_from(value.min(u64::from(self.latency.jitter_ticks))).unwrap_or(0)
    }
}

impl BotController<gunlvlup::BotView, gunlvlup::GunBotIntent> for GunBotController {
    fn tick(&mut self, view: &gunlvlup::BotView) -> gunlvlup::GunBotIntent {
        if view.self_tank.as_ref().is_none_or(|tank| !tank.alive) {
            self.current = gunlvlup::GunBotIntent::default();
            self.ticks_until_think = 0;
            self.pending_perceptions.clear();
            self.pending_intents.clear();
            return self.current.clone();
        }
        self.tick_count = self.tick_count.saturating_add(1);

        while self
            .pending_perceptions
            .front()
            .is_some_and(|pending| pending.due_tick <= self.tick_count)
        {
            let Some(pending) = self.pending_perceptions.pop_front() else {
                break;
            };
            let intent = gunlvlup::decide_bot(&pending.view, self.difficulty, &mut self.seed);
            self.schedule_intent(intent);
        }

        while self
            .pending_intents
            .front()
            .is_some_and(|pending| pending.due_tick <= self.tick_count)
        {
            let Some(pending) = self.pending_intents.pop_front() else {
                break;
            };
            self.current = pending.intent;
        }

        if self.ticks_until_think == 0 {
            self.ticks_until_think = self.think_interval_ticks;
            let perception_delay = u64::from(self.latency.perception_delay_ticks)
                .saturating_add(u64::from(self.jitter_ticks()));
            if perception_delay == 0 {
                let intent = gunlvlup::decide_bot(view, self.difficulty, &mut self.seed);
                self.schedule_intent(intent);
            } else {
                self.pending_perceptions.push_back(PendingGunPerception {
                    due_tick: self.tick_count.saturating_add(perception_delay),
                    view: view.clone(),
                });
            }
        }

        if self.ticks_until_think > 0 {
            self.ticks_until_think -= 1;
        }

        self.current.clone()
    }
}

/// Chooses a movement direction from a bot view.
#[must_use]
pub fn decide(view: &BotView, difficulty: Difficulty, seed: &mut u64) -> Vec2 {
    let Some(me) = &view.self_cell else {
        return Vec2::ZERO;
    };

    if should_wander(difficulty.wander_chance, seed) {
        return wander(seed);
    }

    let edge = edge_avoidance(me.pos, &view.world, difficulty.edge_margin);
    if edge.length_squared() > 0.0 {
        return edge.normalized_or_zero();
    }

    if let Some(threat) = nearest_threat(me, &view.cells, difficulty.flee_mass_ratio) {
        let away = (me.pos - threat.pos).normalized_or_zero();
        return apply_noise(away, difficulty.aim_noise_radians, seed).normalized_or_zero();
    }

    if let Some(prey) = best_prey(me, &view.cells, difficulty.chase_mass_ratio) {
        let toward = (prey.pos - me.pos).normalized_or_zero();
        return apply_noise(toward, difficulty.aim_noise_radians, seed).normalized_or_zero();
    }

    if let Some(food) = nearest_food(me.pos, &view.food) {
        let toward = (food.pos - me.pos).normalized_or_zero();
        return apply_noise(toward, difficulty.aim_noise_radians, seed).normalized_or_zero();
    }

    wander(seed)
}

fn nearest_threat<'a>(
    me: &CellState,
    cells: &'a [CellState],
    flee_mass_ratio: f32,
) -> Option<&'a CellState> {
    cells
        .iter()
        .filter(|other| other.mass >= me.mass * flee_mass_ratio)
        .min_by(|left, right| distance_cmp(me.pos, left.pos, right.pos))
}

fn best_prey<'a>(
    me: &CellState,
    cells: &'a [CellState],
    chase_mass_ratio: f32,
) -> Option<&'a CellState> {
    cells
        .iter()
        .filter(|other| me.mass >= other.mass * chase_mass_ratio)
        .min_by(|left, right| distance_cmp(me.pos, left.pos, right.pos))
}

fn nearest_food(pos: Vec2, food: &[FoodState]) -> Option<&FoodState> {
    food.iter()
        .min_by(|left, right| distance_cmp(pos, left.pos, right.pos))
}

fn distance_cmp(origin: Vec2, left: Vec2, right: Vec2) -> std::cmp::Ordering {
    (left - origin)
        .length_squared()
        .total_cmp(&(right - origin).length_squared())
}

fn edge_avoidance(pos: Vec2, world: &WorldConfig, margin: f32) -> Vec2 {
    let mut direction = Vec2::ZERO;
    if pos.x - world.bounds_min.x < margin {
        direction.x += 1.0;
    }
    if world.bounds_max.x - pos.x < margin {
        direction.x -= 1.0;
    }
    if pos.y - world.bounds_min.y < margin {
        direction.y += 1.0;
    }
    if world.bounds_max.y - pos.y < margin {
        direction.y -= 1.0;
    }
    direction
}

fn should_wander(chance: f32, seed: &mut u64) -> bool {
    unit_f32(seed) < chance.clamp(0.0, 1.0)
}

fn wander(seed: &mut u64) -> Vec2 {
    let angle = unit_f32(seed) * std::f32::consts::TAU;
    Vec2::new(angle.cos(), angle.sin())
}

fn apply_noise(direction: Vec2, radians: f32, seed: &mut u64) -> Vec2 {
    if direction.length_squared() <= f32::EPSILON || radians <= 0.0 {
        return direction;
    }
    let offset = (unit_f32(seed) * 2.0 - 1.0) * radians;
    let (sin, cos) = offset.sin_cos();
    Vec2::new(
        direction.x * cos - direction.y * sin,
        direction.x * sin + direction.y * cos,
    )
}

fn unit_f32(seed: &mut u64) -> f32 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let bits = (*seed >> 40) as u32;
    (bits as f32) / ((1u32 << 24) as f32)
}

#[cfg(test)]
mod tests {
    use super::{BotBrain, BotView, Difficulty, Latency, decide, perceive};
    use cell::{CellState, Color, FoodState, SimConfig, SlotId, Vec2, World, WorldConfig};
    use protocol::BotDifficulty;
    use protocol::{CellId, FoodId};

    fn test_world_config() -> WorldConfig {
        WorldConfig {
            bounds_min: Vec2::new(-1000.0, -1000.0),
            bounds_max: Vec2::new(1000.0, 1000.0),
            ..WorldConfig::default()
        }
    }

    fn cell(id: u64, slot: u32, pos: Vec2, mass: f32) -> CellState {
        let cfg = SimConfig {
            world: test_world_config(),
            ..SimConfig::default()
        };
        CellState {
            id: CellId(id),
            slot_id: SlotId(slot),
            name: format!("c{id}"),
            color: Color::new(1, 2, 3),
            pos,
            vel: Vec2::ZERO,
            mass,
            radius: cell::radius_for_mass(mass, &cfg),
            alive: true,
        }
    }

    fn food(id: u64, pos: Vec2) -> FoodState {
        FoodState {
            id: FoodId(id),
            pos,
            mass: 1.0,
            radius: 5.0,
        }
    }

    fn view(me: CellState, cells: Vec<CellState>, food: Vec<FoodState>) -> BotView {
        BotView {
            world: test_world_config(),
            slot_id: me.slot_id,
            self_cell: Some(me),
            cells,
            food,
        }
    }

    #[test]
    fn bots_think_slower_than_the_tick_rate() {
        assert_eq!(super::DEFAULT_THINK_RATE_HZ, 5);
    }

    #[test]
    fn flees_from_larger_threat() {
        let me = cell(1, 1, Vec2::new(0.0, 0.0), 10.0);
        let threat = cell(2, 2, Vec2::new(100.0, 0.0), 20.0);
        let food_nearby = food(1, Vec2::new(-50.0, 0.0));
        let dir = decide(
            &view(me, vec![threat], vec![food_nearby]),
            Difficulty {
                wander_chance: 0.0,
                aim_noise_radians: 0.0,
                ..Difficulty::medium()
            },
            &mut 1,
        );
        assert!(dir.x < -0.5, "expected to flee left, got {dir:?}");
    }

    #[test]
    fn chases_smaller_prey() {
        let me = cell(1, 1, Vec2::new(0.0, 0.0), 20.0);
        let prey = cell(2, 2, Vec2::new(120.0, 0.0), 10.0);
        let dir = decide(
            &view(me, vec![prey], Vec::new()),
            Difficulty {
                wander_chance: 0.0,
                aim_noise_radians: 0.0,
                ..Difficulty::medium()
            },
            &mut 1,
        );
        assert!(dir.x > 0.5, "expected to chase right, got {dir:?}");
    }

    #[test]
    fn seeks_nearest_food_when_alone() {
        let me = cell(1, 1, Vec2::new(0.0, 0.0), 10.0);
        let dir = decide(
            &view(
                me,
                Vec::new(),
                vec![
                    food(1, Vec2::new(0.0, 80.0)),
                    food(2, Vec2::new(500.0, 0.0)),
                ],
            ),
            Difficulty {
                wander_chance: 0.0,
                aim_noise_radians: 0.0,
                ..Difficulty::medium()
            },
            &mut 1,
        );
        assert!(dir.y > 0.5, "expected to seek upward food, got {dir:?}");
    }

    #[test]
    fn avoids_world_edges() {
        let me = cell(1, 1, Vec2::new(-980.0, 0.0), 10.0);
        let dir = decide(
            &view(me, Vec::new(), vec![food(1, Vec2::new(-990.0, 0.0))]),
            Difficulty {
                wander_chance: 0.0,
                aim_noise_radians: 0.0,
                edge_margin: 100.0,
                ..Difficulty::medium()
            },
            &mut 1,
        );
        assert!(
            dir.x > 0.5,
            "expected to steer away from left edge, got {dir:?}"
        );
    }

    #[test]
    fn brain_applies_reaction_delay() {
        let mut brain = BotBrain::new(
            Difficulty {
                reaction_delay_ticks: 2,
                wander_chance: 0.0,
                aim_noise_radians: 0.0,
                ..Difficulty::medium()
            },
            30,
            1,
        );
        let v = view(
            cell(1, 1, Vec2::ZERO, 10.0),
            Vec::new(),
            vec![food(1, Vec2::new(100.0, 0.0))],
        );
        let first = brain.tick(&v);
        assert_eq!(first, Vec2::ZERO, "decision should be delayed");
        let second = brain.tick(&v);
        assert_eq!(second, Vec2::ZERO, "still within delay window");
        let third = brain.tick(&v);
        assert!(
            third.x > 0.5,
            "delayed decision should apply, got {third:?}"
        );
    }

    #[test]
    fn difficulty_presets_are_ordered_and_map_from_protocol() {
        let easy = Difficulty::from(BotDifficulty::Easy);
        let normal = Difficulty::from(BotDifficulty::Normal);
        let hard = Difficulty::from(BotDifficulty::Hard);
        let expert = Difficulty::from(BotDifficulty::Expert);
        assert!(easy.reaction_delay_ticks > normal.reaction_delay_ticks);
        assert!(normal.reaction_delay_ticks > hard.reaction_delay_ticks);
        assert!(hard.reaction_delay_ticks > expert.reaction_delay_ticks);
        assert!(easy.perception_radius < expert.perception_radius);
        assert!(easy.aim_noise_radians > expert.aim_noise_radians);
        assert_eq!(normal, Difficulty::medium());
    }

    #[test]
    fn brain_applies_simulated_input_latency() {
        let mut brain = BotBrain::with_latency(
            Difficulty {
                reaction_delay_ticks: 0,
                wander_chance: 0.0,
                aim_noise_radians: 0.0,
                ..Difficulty::normal()
            },
            30,
            1,
            Latency {
                input_delay_ticks: 2,
                ..Latency::ZERO
            },
        );
        let v = view(
            cell(1, 1, Vec2::ZERO, 10.0),
            Vec::new(),
            vec![food(1, Vec2::new(100.0, 0.0))],
        );
        assert_eq!(brain.tick(&v), Vec2::ZERO);
        assert_eq!(brain.tick(&v), Vec2::ZERO);
        assert!(brain.tick(&v).x > 0.5);
    }

    #[test]
    fn brain_uses_delayed_perception() {
        let mut brain = BotBrain::with_latency(
            Difficulty {
                reaction_delay_ticks: 0,
                wander_chance: 0.0,
                aim_noise_radians: 0.0,
                ..Difficulty::normal()
            },
            30,
            1,
            Latency {
                perception_delay_ticks: 2,
                ..Latency::ZERO
            },
        );
        let me = cell(1, 1, Vec2::ZERO, 10.0);
        let right = view(me.clone(), Vec::new(), vec![food(1, Vec2::new(100.0, 0.0))]);
        let left = view(me, Vec::new(), vec![food(1, Vec2::new(-100.0, 0.0))]);
        assert_eq!(brain.tick(&right), Vec2::ZERO);
        assert_eq!(brain.tick(&left), Vec2::ZERO);
        let delayed = brain.tick(&left);
        assert!(
            delayed.x > 0.5,
            "decision should use the older right-hand perception, got {delayed:?}"
        );
    }

    #[test]
    fn latency_converts_milliseconds_to_ticks() {
        let latency = Latency::from_millis(100, 50, 34, 30);
        assert_eq!(latency.perception_delay_ticks, 3);
        assert_eq!(latency.input_delay_ticks, 2);
        assert_eq!(latency.jitter_ticks, 2);
        assert_eq!(Latency::from_millis(10, 10, 10, 0), Latency::ZERO);
    }

    #[test]
    fn perceive_collects_local_view() {
        let mut world = World::new(
            SimConfig {
                world: test_world_config(),
                ..SimConfig::default()
            },
            7,
        )
        .expect("world");
        let slot = world
            .add_player("bot".to_owned(), Color::new(1, 2, 3))
            .expect("slot");
        let view = perceive(&world, slot, 500.0);
        assert_eq!(view.slot_id, slot);
        assert!(view.self_cell.is_some());
    }
}
