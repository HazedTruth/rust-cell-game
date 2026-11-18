use std::net::SocketAddr;

use protocol::BotDifficulty;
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
    if let Ok(max_connections) = std::env::var("CELLGAME_MAX_CONNECTIONS") {
        config.max_connections = max_connections.parse()?;
    }
    if let Ok(max_players) = std::env::var("CELLGAME_MAX_PLAYERS") {
        config.sim.world.max_players = max_players.parse()?;
    }
    if let Ok(bot_fill_target) = std::env::var("CELLGAME_BOT_FILL_TARGET") {
        config.bot_fill_target = bot_fill_target.parse()?;
    }
    if let Ok(bot_fill_delay_ms) = std::env::var("CELLGAME_BOT_FILL_DELAY_MS") {
        config.bot_fill_delay = std::time::Duration::from_millis(bot_fill_delay_ms.parse()?);
    }
    if let Ok(difficulty) = std::env::var("CELLGAME_BOT_DIFFICULTY") {
        config.bot_difficulty = difficulty
            .parse::<BotDifficulty>()
            .map_err(|message| std::io::Error::new(std::io::ErrorKind::InvalidInput, message))?;
    }
    if let Ok(perception_ms) = std::env::var("CELLGAME_BOT_PERCEPTION_LATENCY_MS") {
        config.bot_perception_latency_ms = perception_ms.parse()?;
    }
    if let Ok(input_ms) = std::env::var("CELLGAME_BOT_INPUT_LATENCY_MS") {
        config.bot_input_latency_ms = input_ms.parse()?;
    }
    if let Ok(jitter_ms) = std::env::var("CELLGAME_BOT_JITTER_MS") {
        config.bot_jitter_ms = jitter_ms.parse()?;
    }

    let handle = ServerHandle::start(config).await?;
    println!(
        "cellgame server listening on http://{}",
        handle.local_addr()
    );
    println!("WebSocket endpoint: {}", handle.ws_url());
    println!("Press Ctrl-C to stop.");

    tokio::signal::ctrl_c().await?;
    tracing::info!("shutdown signal received; closing connections");
    handle.shutdown().await;
    Ok(())
}
