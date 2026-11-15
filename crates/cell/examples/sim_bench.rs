//! Headless simulation benchmark report with tick-time percentiles.
//!
//! Run with `cargo run -p xtask -- bench-sim`.

use std::hint::black_box;
use std::time::Instant;

use cell::{Color, SimConfig, SlotInputs, Vec2, World};

const CELLS: usize = 100;
const FOOD: u32 = 2_000;
const WARMUP_TICKS: usize = 60;
const SAMPLE_TICKS: usize = 600;
const BUDGET_MS: f64 = 8.0;

fn main() {
    let mut config = SimConfig::default();
    config.world.max_players = CELLS as u16;
    config.world.food_target = FOOD;
    config.world.respawn_delay_ticks = 0;

    let mut world = World::new(config, 0x5eed).expect("benchmark config should be valid");
    let mut slots = Vec::with_capacity(CELLS);
    for index in 0..CELLS {
        let color = Color::new((index % 255) as u8, ((index * 7) % 255) as u8, 200);
        slots.push(
            world
                .add_player(format!("bench-{index}"), color)
                .expect("benchmark player should fit"),
        );
    }

    for tick in 0..WARMUP_TICKS {
        let inputs = inputs_for(&slots, tick as u64);
        black_box(world.tick(&inputs));
        restore_dead_players(&mut world, &slots);
    }

    let mut samples = Vec::with_capacity(SAMPLE_TICKS);
    for tick in 0..SAMPLE_TICKS {
        let inputs = inputs_for(&slots, (WARMUP_TICKS + tick) as u64);
        let started = Instant::now();
        let outcome = world.tick(&inputs);
        samples.push(started.elapsed().as_nanos());
        black_box(outcome);
        restore_dead_players(&mut world, &slots);
    }
    samples.sort_unstable();

    let mean = samples.iter().sum::<u128>() as f64 / samples.len() as f64 / 1_000_000.0;
    let p50 = percentile(&samples, 0.50);
    let p95 = percentile(&samples, 0.95);
    let p99 = percentile(&samples, 0.99);
    let max = *samples.last().expect("samples should not be empty") as f64 / 1_000_000.0;

    println!("Cell simulation benchmark");
    println!("  cells:        {}", world.cell_count());
    println!("  food:         {}", world.food_count());
    println!("  samples:      {SAMPLE_TICKS} ticks");
    println!("  mean:         {mean:.3} ms");
    println!("  p50:          {p50:.3} ms");
    println!("  p95:          {p95:.3} ms");
    println!("  p99:          {p99:.3} ms");
    println!("  max:          {max:.3} ms");
    println!("  budget p99:   <= {BUDGET_MS:.3} ms");

    if p99 <= BUDGET_MS {
        println!("  result:       PASS");
    } else {
        println!("  result:       FAIL");
        std::process::exit(2);
    }
}

fn restore_dead_players(world: &mut World, slots: &[cell::SlotId]) {
    for slot_id in slots {
        if !world
            .slot(*slot_id)
            .expect("slot should exist")
            .state()
            .is_alive()
        {
            world
                .request_respawn(*slot_id)
                .expect("zero-delay respawn should succeed");
        }
    }
}

fn inputs_for(slots: &[cell::SlotId], tick: u64) -> SlotInputs {
    let mut inputs = SlotInputs::new();
    for (index, slot_id) in slots.iter().enumerate() {
        let angle = tick as f32 * 0.013 + index as f32 * 1.618;
        inputs.insert(*slot_id, Vec2::new(angle.cos(), angle.sin()));
    }
    inputs
}

fn percentile(samples: &[u128], percentile: f64) -> f64 {
    let index = ((samples.len() - 1) as f64 * percentile).ceil() as usize;
    samples[index] as f64 / 1_000_000.0
}
