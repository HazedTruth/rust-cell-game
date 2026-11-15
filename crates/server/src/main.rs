use std::net::SocketAddr;

use server::{ServerConfig, ServerHandle};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "server=info".into()),
        )
        .init();

    let mut config = ServerConfig::default();
    if let Ok(bind_addr) = std::env::var("CELLGAME_BIND") {
        config.bind_addr = bind_addr.parse::<SocketAddr>()?;
    }
    if let Ok(workers) = std::env::var("CELLGAME_WORKERS") {
        config.workers = workers.parse()?;
    }
    if let Ok(max_rooms) = std::env::var("CELLGAME_MAX_ROOMS") {
        config.max_rooms = max_rooms.parse()?;
    }

    let handle = ServerHandle::start(config).await?;
    println!(
        "cellgame server listening on http://{}",
        handle.local_addr()
    );
    println!("WebSocket endpoint: {}", handle.ws_url());
    println!("Press Ctrl-C to stop.");

    tokio::signal::ctrl_c().await?;
    handle.shutdown().await;
    Ok(())
}
