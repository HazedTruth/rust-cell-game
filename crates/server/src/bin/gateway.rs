use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::State;
use axum::extract::ws::{CloseFrame, Message as AxumMessage, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use server::registry::{BackendLease, BackendPool};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as BackendMessage;
use tokio_tungstenite::tungstenite::protocol::CloseFrame as BackendCloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

#[derive(Clone)]
struct AppState {
    pool: Arc<BackendPool>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "server=info".into()),
        )
        .init();

    let bind = std::env::var("CELLGAME_GATEWAY_BIND")
        .unwrap_or_else(|_| "0.0.0.0:3000".to_owned())
        .parse::<SocketAddr>()?;
    let backends = std::env::var("CELLGAME_BACKENDS")
        .map_err(|_| "CELLGAME_BACKENDS must list comma-separated ws:// URLs")?;
    let max_connections = std::env::var("CELLGAME_BACKEND_MAX_CONNECTIONS")
        .ok()
        .map(|value| value.parse::<u64>())
        .transpose()?;
    let configs = backends
        .split(',')
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(|url| server::registry::BackendConfig {
            ws_url: url.to_owned(),
            max_connections,
        })
        .collect();
    let pool = Arc::new(BackendPool::new(configs)?);
    let listener = TcpListener::bind(bind).await?;
    let local_addr = listener.local_addr()?;
    let router = Router::new()
        .route("/", get(index))
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route("/ws", get(ws_handler))
        .with_state(AppState { pool });

    tracing::info!(%local_addr, "gateway listening");
    println!("cellgame gateway listening on http://{local_addr}");
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

async fn index() -> &'static str {
    "cellgame gateway\n"
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "protocol_version": protocol::PROTOCOL_VERSION,
    }))
}

async fn ready(State(state): State<AppState>) -> impl IntoResponse {
    let backends = state.pool.snapshots();
    let has_capacity = backends.iter().any(|backend| {
        backend
            .max_connections
            .is_none_or(|max| backend.active_connections < max)
    });
    let status = if has_capacity { "ready" } else { "full" };
    let code = if has_capacity {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        code,
        Json(json!({
            "status": status,
            "protocol_version": protocol::PROTOCOL_VERSION,
            "backends": backends,
        })),
    )
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let lease = match client_key(&headers) {
        Some(key) => state.pool.select_for_key(key),
        None => state.pool.select(),
    };
    let Some(lease) = lease else {
        return (StatusCode::SERVICE_UNAVAILABLE, "all backends are full").into_response();
    };
    let backend_url = lease.ws_url().to_owned();
    let backend = match tokio_tungstenite::connect_async(&backend_url).await {
        Ok((socket, _)) => socket,
        Err(error) => {
            tracing::warn!(%backend_url, %error, "backend connection failed");
            return (StatusCode::BAD_GATEWAY, "backend unavailable").into_response();
        }
    };
    ws.on_upgrade(move |client| async move {
        proxy(client, backend, lease).await;
    })
}

fn client_key(headers: &HeaderMap) -> Option<u64> {
    let address = headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .or_else(|| {
            headers
                .get("x-real-ip")
                .and_then(|value| value.to_str().ok())
        })?
        .trim();
    if address.is_empty() {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    address.hash(&mut hasher);
    Some(hasher.finish())
}

async fn proxy(
    client: WebSocket,
    backend: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    _lease: BackendLease,
) {
    let (mut client_sink, mut client_stream) = client.split();
    let (mut backend_sink, mut backend_stream) = backend.split();

    let client_to_backend = async {
        while let Some(Ok(message)) = client_stream.next().await {
            if let Some(message) = to_backend(message)
                && backend_sink.send(message).await.is_err()
            {
                break;
            }
        }
    };
    let backend_to_client = async {
        while let Some(Ok(message)) = backend_stream.next().await {
            if let Some(message) = to_client(message)
                && client_sink.send(message).await.is_err()
            {
                break;
            }
        }
    };
    tokio::select! {
        () = client_to_backend => {}
        () = backend_to_client => {}
    }
}

fn to_backend(message: AxumMessage) -> Option<BackendMessage> {
    Some(match message {
        AxumMessage::Text(text) => BackendMessage::Text(text.as_str().into()),
        AxumMessage::Binary(bytes) => BackendMessage::Binary(bytes),
        AxumMessage::Ping(bytes) => BackendMessage::Ping(bytes),
        AxumMessage::Pong(bytes) => BackendMessage::Pong(bytes),
        AxumMessage::Close(Some(frame)) => BackendMessage::Close(Some(BackendCloseFrame {
            code: CloseCode::from(frame.code),
            reason: frame.reason.as_str().into(),
        })),
        AxumMessage::Close(None) => BackendMessage::Close(None),
    })
}

fn to_client(message: BackendMessage) -> Option<AxumMessage> {
    Some(match message {
        BackendMessage::Text(text) => AxumMessage::Text(text.as_str().into()),
        BackendMessage::Binary(bytes) => AxumMessage::Binary(bytes),
        BackendMessage::Ping(bytes) => AxumMessage::Ping(bytes),
        BackendMessage::Pong(bytes) => AxumMessage::Pong(bytes),
        BackendMessage::Close(Some(frame)) => AxumMessage::Close(Some(CloseFrame {
            code: u16::from(frame.code),
            reason: frame.reason.as_str().into(),
        })),
        BackendMessage::Close(None) => AxumMessage::Close(None),
        BackendMessage::Frame(_) => return None,
    })
}
