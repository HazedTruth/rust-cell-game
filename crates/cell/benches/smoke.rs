use cell::{Color, SimConfig, SlotInputs, Vec2, World};

const BENCH_CELLS: usize = 100;

fn main() {
    divan::main();
}

fn scenario() -> (World, Vec<cell::SlotId>, SlotInputs) {
    let mut config = SimConfig::default();
    config.world.max_players = BENCH_CELLS as u16;
    config.world.food_target = 2_000;
    config.world.respawn_delay_ticks = 0;

    let mut world = World::new(config, 0x5eed).expect("benchmark config should be valid");
    let mut slots = Vec::with_capacity(BENCH_CELLS);
    for index in 0..BENCH_CELLS {
        let color = Color::new((index % 255) as u8, ((index * 7) % 255) as u8, 200);
        let slot_id = world
            .add_player(format!("bench-{index}"), color)
            .expect("benchmark player should fit");
        slots.push(slot_id);
    }

    let inputs = inputs_for(&slots, 0);
    (world, slots, inputs)
}

fn inputs_for(slots: &[cell::SlotId], tick: u64) -> SlotInputs {
    let mut inputs = SlotInputs::new();
    for (index, slot_id) in slots.iter().enumerate() {
        let angle = tick as f32 * 0.013 + index as f32 * 1.618;
        inputs.insert(*slot_id, Vec2::new(angle.cos(), angle.sin()));
    }
    inputs
}

#[divan::bench]
fn tick_100_cells_2000_food(bencher: divan::Bencher) {
    bencher
        .with_inputs(|| {
            let (world, _slots, inputs) = scenario();
            (world, inputs)
        })
        .bench_local_values(|(mut world, inputs)| {
            std::hint::black_box(world.tick(&inputs));
        });
}
