//! Authoritative cell-game WebSocket server.

pub mod config;
pub mod connection;
pub mod gun_room;
pub mod lobby;
pub mod manager;
pub mod metrics;
pub mod pool;
pub mod registry;
pub mod room;

use std::io;
use std::sync::Arc;

use axum::extract::{State, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, oneshot};

pub use crate::config::ServerConfig;
use crate::lobby::LobbyManager;
use crate::manager::RoomManager;
use crate::metrics::Metrics;

#[derive(Clone)]
struct AppState {
    manager: Arc<RoomManager>,
    lobbies: Arc<LobbyManager>,
    metrics: Arc<Metrics>,
    shutdown: broadcast::Sender<()>,
}

/// A running HTTP/WebSocket server.
pub struct ServerHandle {
    local_addr: std::net::SocketAddr,
    shutdown: Option<oneshot::Sender<()>>,
    notify_shutdown: broadcast::Sender<()>,
    task: tokio::task::JoinHandle<()>,
    metrics: Arc<Metrics>,
}

impl ServerHandle {
    /// Binds the listener and starts serving.
    pub async fn start(config: ServerConfig) -> io::Result<Self> {
        config
            .validate()
            .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
        let listener = TcpListener::bind(config.bind_addr).await?;
        let local_addr = listener.local_addr()?;
        let config = Arc::new(config);
        let metrics = Arc::new(Metrics::default());
        let manager = Arc::new(RoomManager::new(Arc::clone(&config), Arc::clone(&metrics)));
        let lobbies = Arc::new(LobbyManager::new(
            Arc::clone(&config),
            Arc::clone(&metrics),
            Arc::clone(&manager),
        ));
        let (notify_shutdown, _) = broadcast::channel(8);
        let state = AppState {
            manager,
            lobbies,
            metrics: Arc::clone(&metrics),
            shutdown: notify_shutdown.clone(),
        };

        let router = Router::new()
            .route("/", get(index))
            .route("/health", get(health))
            .route("/ready", get(ready))
            .route("/metrics", get(render_metrics))
            .route("/ws", get(ws_handler))
            .with_state(state);

        let (shutdown_tx, shutdown_rx) = oneshot::channel();
        let task = tokio::spawn(async move {
            let result = axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = shutdown_rx.await;
                })
                .await;
            if let Err(error) = result {
                tracing::error!(%error, "server stopped with an error");
            }
        });

        tracing::info!(%local_addr, "server listening");
        Ok(Self {
            local_addr,
            shutdown: Some(shutdown_tx),
            notify_shutdown,
            task,
            metrics,
        })
    }

    /// Actual bound address.
    #[must_use]
    pub const fn local_addr(&self) -> std::net::SocketAddr {
        self.local_addr
    }

    /// WebSocket URL for local clients.
    #[must_use]
    pub fn ws_url(&self) -> String {
        format!("ws://{}/ws", self.local_addr)
    }

    /// Shared server metrics.
    #[must_use]
    pub fn metrics(&self) -> Arc<Metrics> {
        Arc::clone(&self.metrics)
    }

    /// Gracefully stops the HTTP server.
    pub async fn shutdown(mut self) {
        let _ = self.notify_shutdown.send(());
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        let _ = self.task.await;
    }
}

async fn index() -> &'static str {
    "cellgame server\n"
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "protocol_version": protocol::PROTOCOL_VERSION,
        "content_version": protocol::CONTENT_VERSION,
    }))
}

async fn ready(State(state): State<AppState>) -> impl IntoResponse {
    let config = state.manager.config();
    Json(json!({
        "status": "ready",
        "protocol_version": protocol::PROTOCOL_VERSION,
        "content_version": protocol::CONTENT_VERSION,
        "active_connections": state.metrics.active_connections(),
        "active_rooms": state.metrics.active_rooms(),
        "max_connections": config.max_connections,
        "max_rooms": config.max_rooms,
        "max_players": config.sim.world.max_players,
    }))
}

async fn render_metrics(State(state): State<AppState>) -> impl IntoResponse {
    (
        [("content-type", "text/plain; version=0.0.4; charset=utf-8")],
        state.metrics.render(),
    )
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    let config = state.manager.config();
    if state.metrics.active_connections() >= config.max_connections as u64 {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "server connection limit reached",
        )
            .into_response();
    }
    let max_bytes = config.max_client_message_bytes;
    let shutdown = state.shutdown.subscribe();
    ws.max_message_size(max_bytes)
        .max_frame_size(max_bytes)
        .on_upgrade(move |socket| {
            connection::handle_socket(
                socket,
                state.manager,
                state.lobbies,
                state.metrics,
                shutdown,
            )
        })
}
