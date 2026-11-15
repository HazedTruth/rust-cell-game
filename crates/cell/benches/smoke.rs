fn main() {
    divan::main();
}

#[divan::bench]
fn placeholder_tick_work() -> u64 {
    (0..1_000_u64).sum()
}
