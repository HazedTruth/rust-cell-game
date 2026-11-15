use super::{
    CellId, RespawnError, SimConfig, SlotId, SlotInputs, SlotState, Vec2, World, WorldEvent,
    movement_step, normalize_input, radius_for_mass, speed_for_mass,
};
use protocol::{Color, FoodId};

fn test_config() -> SimConfig {
    let mut config = SimConfig::default();
    config.world.bounds_min = Vec2::new(-400.0, -400.0);
    config.world.bounds_max = Vec2::new(400.0, 400.0);
    config.world.food_target = 0;
    config.world.max_players = 16;
    config
}

fn new_world(seed: u64) -> World {
    World::new(test_config(), seed).expect("test config should be valid")
}

fn cell_id(world: &World, slot_id: SlotId) -> CellId {
    world
        .slot(slot_id)
        .expect("slot should exist")
        .state()
        .alive_cell()
        .expect("slot should be alive")
}

fn set_cell(world: &mut World, slot_id: SlotId, position: Vec2, mass: f32) {
    let radius = radius_for_mass(mass, world.config());
    let id = cell_id(world, slot_id);
    let cell = world.cells.get_mut(&id).expect("cell should exist");
    cell.pos = position;
    cell.mass = mass;
    cell.radius = radius;
    cell.vel = Vec2::ZERO;
}

fn add_player(world: &mut World, name: &str, position: Vec2, mass: f32) -> SlotId {
    let slot_id = world
        .add_player(name, Color::new(10, 20, 30))
        .expect("player should fit");
    set_cell(world, slot_id, position, mass);
    slot_id
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() <= 1.0e-4,
        "expected {expected}, got {actual}"
    );
}

fn assert_invariants(world: &World) {
    let config = world.config();
    let min = config.world.bounds_min;
    let max = config.world.bounds_max;

    for cell in world.cells() {
        assert!(cell.pos.is_finite(), "cell position must be finite");
        assert!(cell.vel.is_finite(), "cell velocity must be finite");
        assert!(
            cell.pos.x >= min.x && cell.pos.x <= max.x,
            "cell x outside bounds: {}",
            cell.pos.x
        );
        assert!(
            cell.pos.y >= min.y && cell.pos.y <= max.y,
            "cell y outside bounds: {}",
            cell.pos.y
        );
        assert!(cell.mass > 0.0, "cell mass must be positive");
        assert!(
            cell.mass <= config.world.max_mass,
            "cell mass exceeds maximum"
        );
        assert!(cell.radius.is_finite(), "cell radius must be finite");
        assert!(cell.alive, "stored cells must be alive");
    }

    for food in world.food() {
        assert!(food.pos.is_finite(), "food position must be finite");
        assert!(food.pos.x >= min.x && food.pos.x <= max.x);
        assert!(food.pos.y >= min.y && food.pos.y <= max.y);
        assert!(food.mass > 0.0);
    }

    let alive_slots = world.slots().filter(|slot| slot.state().is_alive()).count();
    assert_eq!(alive_slots, world.cell_count());
    assert!(
        world.food_count() <= config.world.food_target as usize,
        "food count exceeded target"
    );
}

#[test]
fn config_validation_rejects_invalid_values() {
    let mut config = test_config();
    assert!(config.validate().is_ok());

    config.world.bounds_max.x = config.world.bounds_min.x;
    assert!(config.validate().is_err());

    let mut config = test_config();
    config.eat_mass_ratio = 0.5;
    assert!(config.validate().is_err());

    let mut config = test_config();
    config.grid_cell_size = 0.0;
    assert!(config.validate().is_err());

    let mut config = test_config();
    config.leaderboard_interval_ticks = 0;
    assert!(config.validate().is_err());
}

#[test]
fn new_world_fills_and_bounds_initial_food() {
    let mut config = test_config();
    config.world.food_target = 50;

    let world = World::new(config, 7).expect("world should initialize");

    assert_eq!(world.food_count(), 50);
    assert_invariants(&world);
}

#[test]
fn formulas_match_design_tuning() {
    let config = test_config();

    assert_close(radius_for_mass(10.0, &config), 10.0_f32.sqrt() * 4.0);
    assert_close(speed_for_mass(10.0, &config), 320.0);
    assert!(speed_for_mass(100.0, &config) < speed_for_mass(10.0, &config));
    assert!(speed_for_mass(0.0, &config) <= 320.0);
}

#[test]
fn movement_step_normalizes_and_sets_velocity() {
    let config = test_config();
    let step = movement_step(Vec2::ZERO, Vec2::new(3.0, 4.0), 10.0, &config);

    assert_close(step.velocity.x, 192.0);
    assert_close(step.velocity.y, 256.0);
    assert_close(step.position.x, 192.0 / 30.0);
    assert_close(step.position.y, 256.0 / 30.0);
}

#[test]
fn movement_step_clamps_to_world_and_rejects_invalid_input() {
    let config = test_config();
    let step = movement_step(Vec2::new(399.0, 399.0), Vec2::new(1.0, 0.0), 10.0, &config);
    let radius = radius_for_mass(10.0, &config);

    assert!(step.position.x <= config.world.bounds_max.x - radius + 1.0e-4);
    assert!(step.position.y <= config.world.bounds_max.y - radius + 1.0e-4);

    let start = Vec2::new(10.0, 20.0);
    let invalid = movement_step(start, Vec2::new(f32::NAN, 1.0), 10.0, &config);
    assert_eq!(invalid.position, start);
    assert_eq!(invalid.velocity, Vec2::ZERO);
}

#[test]
fn input_normalization_handles_oversized_and_invalid_vectors() {
    let normalized = normalize_input(Vec2::new(5.0, 0.0));
    assert_close(normalized.length(), 1.0);

    let partial = normalize_input(Vec2::new(0.5, 0.0));
    assert_close(partial.length(), 0.5);

    assert_eq!(normalize_input(Vec2::new(f32::INFINITY, 0.0)), Vec2::ZERO);
}

#[test]
fn cells_eat_food_and_gain_mass() {
    let mut world = new_world(1);
    let slot_id = add_player(&mut world, "eater", Vec2::ZERO, 10.0);
    let food = world.spawn_food_at(Vec2::new(1.0, 0.0));
    let before = world.cell(cell_id(&world, slot_id)).unwrap().mass;

    let outcome = world.tick(&SlotInputs::new());

    assert_eq!(
        world.cell(cell_id(&world, slot_id)).unwrap().mass,
        before + 1.0
    );
    assert_eq!(outcome.food_removed, vec![food.id]);
    assert!(!world.food.contains_key(&food.id));
    assert!(outcome.food_added.is_empty());
}

#[test]
fn food_outside_cell_radius_is_not_eaten() {
    let mut world = new_world(2);
    add_player(&mut world, "eater", Vec2::ZERO, 10.0);
    let food = world.spawn_food_at(Vec2::new(100.0, 0.0));

    let outcome = world.tick(&SlotInputs::new());

    assert!(outcome.food_removed.is_empty());
    assert!(world.food.contains_key(&food.id));
}

#[test]
fn larger_cell_eats_smaller_cell_and_records_death() {
    let mut world = new_world(3);
    let eater = add_player(&mut world, "eater", Vec2::ZERO, 20.0);
    let eaten = add_player(&mut world, "eaten", Vec2::ZERO, 10.0);

    let outcome = world.tick(&SlotInputs::new());

    assert_eq!(outcome.events.len(), 1);
    assert!(matches!(
        &outcome.events[0],
        WorldEvent::CellEaten {
            eater_slot,
            eaten_slot,
            eater_name,
            eaten_name,
        } if *eater_slot == eater
            && *eaten_slot == eaten
            && eater_name == "eater"
            && eaten_name == "eaten"
    ));
    assert_eq!(world.cell_count(), 1);
    assert_close(world.cell(cell_id(&world, eater)).unwrap().mass, 30.0);
    assert!(matches!(
        world.slot(eaten).unwrap().state(),
        SlotState::Dead {
            killer: Some(killer),
            ..
        } if killer == "eater"
    ));
}

#[test]
fn mass_ratio_prevents_eating() {
    let mut world = new_world(4);
    let first = add_player(&mut world, "first", Vec2::ZERO, 12.0);
    let second = add_player(&mut world, "second", Vec2::ZERO, 10.0);

    let outcome = world.tick(&SlotInputs::new());

    assert!(outcome.events.is_empty());
    assert_eq!(world.cell_count(), 2);
    assert!(world.slot(first).unwrap().state().is_alive());
    assert!(world.slot(second).unwrap().state().is_alive());
}

#[test]
fn overlap_rule_prevents_eating() {
    let mut world = new_world(5);
    let first = add_player(&mut world, "first", Vec2::ZERO, 20.0);
    let second = add_player(&mut world, "second", Vec2::new(14.0, 0.0), 10.0);

    let outcome = world.tick(&SlotInputs::new());

    assert!(outcome.events.is_empty());
    assert_eq!(world.cell_count(), 2);
    assert!(world.slot(first).unwrap().state().is_alive());
    assert!(world.slot(second).unwrap().state().is_alive());
}

#[test]
fn a_cell_eats_at_most_one_cell_per_tick() {
    let mut world = new_world(6);
    let eater = add_player(&mut world, "eater", Vec2::ZERO, 500.0);
    let first = add_player(&mut world, "first", Vec2::ZERO, 10.0);
    let second = add_player(&mut world, "second", Vec2::ZERO, 10.0);

    let outcome = world.tick(&SlotInputs::new());

    assert_eq!(outcome.events.len(), 1);
    assert_eq!(world.cell_count(), 2);
    assert!(world.slot(eater).unwrap().state().is_alive());
    assert!(
        world.slot(first).unwrap().state().is_alive()
            || world.slot(second).unwrap().state().is_alive()
    );
    assert!(
        !world.slot(first).unwrap().state().is_alive()
            || !world.slot(second).unwrap().state().is_alive()
    );
}

#[test]
fn a_dead_cell_cannot_eat_in_the_same_tick() {
    let mut world = new_world(7);
    let eater = add_player(&mut world, "eater", Vec2::ZERO, 100.0);
    let middle = add_player(&mut world, "middle", Vec2::ZERO, 20.0);
    let small = add_player(&mut world, "small", Vec2::ZERO, 5.0);

    let outcome = world.tick(&SlotInputs::new());

    assert_eq!(outcome.events.len(), 1);
    assert_eq!(world.cell_count(), 2);
    assert!(world.slot(eater).unwrap().state().is_alive());
    assert!(!world.slot(middle).unwrap().state().is_alive());
    assert!(world.slot(small).unwrap().state().is_alive());
}

#[test]
fn respawn_requires_delay_and_creates_new_cell() {
    let mut world = new_world(8);
    let eater = add_player(&mut world, "eater", Vec2::ZERO, 20.0);
    let victim = add_player(&mut world, "victim", Vec2::ZERO, 10.0);
    world.tick(&SlotInputs::new());

    let respawn_at = match world.slot(victim).unwrap().state() {
        SlotState::Dead { respawn_at, .. } => *respawn_at,
        SlotState::Alive { .. } => panic!("victim should be dead"),
    };
    assert_eq!(
        world.request_respawn(victim),
        Err(RespawnError::NotReady {
            available_at: respawn_at
        })
    );

    while world.current_tick() < respawn_at {
        world.tick(&SlotInputs::new());
    }

    let cell = world.request_respawn(victim).expect("respawn should work");
    assert_eq!(cell.mass, world.config().world.starting_mass);
    assert!(world.slot(victim).unwrap().state().is_alive());
    assert!(world.cell(cell_id(&world, eater)).is_some());
    assert_eq!(
        world.request_respawn(victim),
        Err(RespawnError::AlreadyAlive)
    );
    assert_eq!(
        world.request_respawn(SlotId(999)),
        Err(RespawnError::UnknownSlot)
    );
}

#[test]
fn food_replenishment_maintains_target_without_exceeding_it() {
    let mut config = test_config();
    config.world.food_target = 1;
    let mut world = World::new(config, 9).expect("world should initialize");
    world.food.clear();
    add_player(&mut world, "eater", Vec2::ZERO, 10.0);
    world.spawn_food_at(Vec2::ZERO);

    let outcome = world.tick(&SlotInputs::new());

    assert_eq!(outcome.food_removed.len(), 1);
    assert_eq!(outcome.food_added.len(), 1);
    assert_eq!(world.food_count(), 1);

    for _ in 0..20 {
        world.tick(&SlotInputs::new());
        assert!(world.food_count() <= 1);
    }
}

#[test]
fn food_replenishment_is_capped_per_tick() {
    let mut config = test_config();
    config.world.food_target = 10;
    config.max_food_replenish_per_tick = 2;
    let mut world = World::new(config, 10).expect("world should initialize");
    world.food.clear();

    world.tick(&SlotInputs::new());
    assert_eq!(world.food_count(), 2);
    world.tick(&SlotInputs::new());
    assert_eq!(world.food_count(), 4);
}

#[test]
fn leaderboard_refreshes_at_interval_and_sorts_by_mass() {
    let mut config = test_config();
    config.leaderboard_size = 2;
    let mut world = World::new(config, 11).expect("world should initialize");
    let small = add_player(&mut world, "small", Vec2::new(-300.0, 0.0), 10.0);
    let large = add_player(&mut world, "large", Vec2::new(0.0, 0.0), 40.0);
    let medium = add_player(&mut world, "medium", Vec2::new(300.0, 0.0), 25.0);

    set_cell(&mut world, small, Vec2::new(-300.0, 0.0), 10.0);
    set_cell(&mut world, large, Vec2::new(0.0, 0.0), 40.0);
    set_cell(&mut world, medium, Vec2::new(300.0, 0.0), 25.0);

    let mut updated = false;
    for _ in 0..30 {
        updated |= world.tick(&SlotInputs::new()).leaderboard_updated;
    }

    assert!(updated);
    assert_eq!(world.leaderboard().len(), 2);
    assert_eq!(world.leaderboard()[0].name, "large");
    assert_eq!(world.leaderboard()[1].name, "medium");
}

#[test]
fn removing_a_player_removes_its_cell() {
    let mut world = new_world(12);
    let slot_id = add_player(&mut world, "leaver", Vec2::ZERO, 10.0);

    assert!(world.remove_player(slot_id));
    assert_eq!(world.cell_count(), 0);
    assert_eq!(world.slot_count(), 0);
    assert!(!world.remove_player(slot_id));
}

#[test]
fn snapshot_contains_consistent_state() {
    let mut config = test_config();
    config.world.food_target = 5;
    let mut world = World::new(config, 13).expect("world should initialize");
    add_player(&mut world, "player", Vec2::ZERO, 10.0);
    world.tick(&SlotInputs::new());

    let snapshot = world.snapshot();

    assert_eq!(snapshot.tick, world.current_tick());
    assert_eq!(snapshot.cells.len(), world.cell_count());
    assert_eq!(snapshot.food.len(), world.food_count());
    assert_eq!(snapshot.leaderboard, world.leaderboard());
}

#[test]
fn scripted_replay_is_deterministic() {
    fn run(seed: u64, invert: bool) -> u64 {
        let mut config = test_config();
        config.world.food_target = 200;
        let mut world = World::new(config, seed).expect("world should initialize");
        let mut slots = Vec::new();

        for index in 0..4 {
            slots.push(
                world
                    .add_player(format!("p{index}"), Color::new(index, 0, 0))
                    .expect("player should fit"),
            );
        }

        for tick in 0..120 {
            let mut inputs = SlotInputs::new();
            for (index, slot_id) in slots.iter().enumerate() {
                let angle = tick as f32 * 0.07 + index as f32 * 1.3;
                let direction = Vec2::new(angle.cos(), angle.sin());
                inputs.insert(*slot_id, if invert { -direction } else { direction });
            }
            world.tick(&inputs);
        }

        world.state_hash()
    }

    assert_eq!(run(42, false), run(42, false));
    assert_ne!(run(42, false), run(42, true));
    assert_ne!(run(42, false), run(43, false));
}

#[test]
fn state_hash_changes_when_state_changes() {
    let mut world = new_world(14);
    let slot_id = add_player(&mut world, "player", Vec2::ZERO, 10.0);
    let initial = world.state_hash();

    world.tick(&SlotInputs::new());
    let ticked = world.state_hash();
    assert_ne!(initial, ticked);

    set_cell(&mut world, slot_id, Vec2::new(50.0, 50.0), 10.0);
    assert_ne!(ticked, world.state_hash());
}

#[test]
fn long_run_preserves_invariants_and_entity_counts() {
    let mut config = test_config();
    config.world.food_target = 100;
    config.world.max_players = 5;
    let mut world = World::new(config, 99).expect("world should initialize");
    let mut slots = Vec::new();

    for index in 0..5 {
        slots.push(
            world
                .add_player(format!("p{index}"), Color::new(index, 1, 2))
                .expect("player should fit"),
        );
    }

    for tick in 0..600 {
        let mut inputs = SlotInputs::new();
        for (index, slot_id) in slots.iter().enumerate() {
            let angle = tick as f32 * 0.11 + index as f32 * 0.9;
            let direction = if (tick / 90 + index) % 4 == 0 {
                Vec2::new(f32::NAN, 0.0)
            } else {
                Vec2::new(angle.cos(), angle.sin())
            };
            inputs.insert(*slot_id, direction);
        }
        world.tick(&inputs);

        for slot_id in &slots {
            if let SlotState::Dead { respawn_at, .. } = world.slot(*slot_id).unwrap().state() {
                if world.current_tick() >= *respawn_at {
                    world
                        .request_respawn(*slot_id)
                        .expect("ready respawn should succeed");
                }
            }
        }

        assert_eq!(world.slot_count(), 5);
        assert!(world.cell_count() <= 5);
        assert!(world.food_count() <= 100);
        assert_invariants(&world);
    }

    assert_eq!(world.slot_count(), 5);
    assert!(world.cell_count() <= 5);
}

#[test]
fn food_queries_return_entities_within_radius() {
    let mut world = new_world(15);
    let close = world.spawn_food_at(Vec2::new(1.0, 0.0));
    let far = world.spawn_food_at(Vec2::new(100.0, 0.0));

    let results = world.food_near(Vec2::ZERO, 10.0);
    let ids: Vec<FoodId> = results.iter().map(|food| food.id).collect();

    assert_eq!(ids, vec![close.id]);
    assert!(!ids.contains(&far.id));
    assert!(world.food_near(Vec2::ZERO, -1.0).is_empty());
}
