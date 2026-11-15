fn main() {
    println!(
        "cellgame client skeleton (protocol v{})",
        cellgame_client::protocol_version()
    );
    println!("Run `cargo xtask wasm-build` to produce the browser build.");
}
