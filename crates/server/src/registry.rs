//! Backend process registry used by the multi-process gateway.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// One backend process reachable over WebSocket.
#[derive(Debug, Clone)]
pub struct BackendConfig {
    /// WebSocket URL of the backend server.
    pub ws_url: String,
    /// Optional connection cap for this process.
    pub max_connections: Option<u64>,
}

/// Live backend capacity counters.
#[derive(Debug, Clone, serde::Serialize)]
pub struct BackendSnapshot {
    /// WebSocket URL of the backend server.
    pub ws_url: String,
    /// Connections currently routed to this process.
    pub active_connections: u64,
    /// Optional connection cap.
    pub max_connections: Option<u64>,
}

#[derive(Debug)]
struct Backend {
    ws_url: String,
    max_connections: Option<u64>,
    active_connections: AtomicU64,
}

/// Round-robin registry of backend game-server processes.
#[derive(Debug)]
pub struct BackendPool {
    backends: Vec<Arc<Backend>>,
    next: AtomicUsize,
}

/// A selected backend with a connection lease that is released on drop.
#[derive(Debug)]
pub struct BackendLease {
    backend: Arc<Backend>,
}

impl BackendLease {
    /// WebSocket URL for the selected backend.
    #[must_use]
    pub fn ws_url(&self) -> &str {
        &self.backend.ws_url
    }
}

impl Drop for BackendLease {
    fn drop(&mut self) {
        self.backend
            .active_connections
            .fetch_sub(1, Ordering::Relaxed);
    }
}

impl BackendPool {
    /// Builds a registry from backend definitions.
    pub fn new(configs: Vec<BackendConfig>) -> Result<Self, String> {
        if configs.is_empty() {
            return Err("at least one backend is required".to_owned());
        }
        let mut backends = Vec::with_capacity(configs.len());
        for config in configs {
            if !config.ws_url.starts_with("ws://") && !config.ws_url.starts_with("wss://") {
                return Err(format!(
                    "backend must use ws:// or wss://: {}",
                    config.ws_url
                ));
            }
            if config.max_connections == Some(0) {
                return Err(format!(
                    "backend connection cap must be positive: {}",
                    config.ws_url
                ));
            }
            backends.push(Arc::new(Backend {
                ws_url: config.ws_url,
                max_connections: config.max_connections,
                active_connections: AtomicU64::new(0),
            }));
        }
        Ok(Self {
            backends,
            next: AtomicUsize::new(0),
        })
    }

    /// Parses comma-separated backend URLs.
    pub fn from_csv(urls: &str) -> Result<Self, String> {
        let configs = urls
            .split(',')
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(|ws_url| BackendConfig {
                ws_url: ws_url.to_owned(),
                max_connections: None,
            })
            .collect();
        Self::new(configs)
    }

    /// Selects the next backend with capacity, or `None` when all are full.
    #[must_use]
    pub fn select(&self) -> Option<BackendLease> {
        let start = self.next.fetch_add(1, Ordering::Relaxed);
        self.select_from(start)
    }

    /// Selects a backend using a stable key, falling back when it is full.
    ///
    /// The gateway uses the client address as the key so reconnects return to
    /// the process that owns their reconnect token.
    #[must_use]
    pub fn select_for_key(&self, key: u64) -> Option<BackendLease> {
        self.select_from(key as usize)
    }

    fn select_from(&self, start: usize) -> Option<BackendLease> {
        let count = self.backends.len();
        for offset in 0..count {
            let index = start.wrapping_add(offset) % count;
            let backend = Arc::clone(&self.backends[index]);
            let active = backend.active_connections.fetch_add(1, Ordering::Relaxed);
            if backend.max_connections.is_none_or(|max| active < max) {
                return Some(BackendLease { backend });
            }
            backend.active_connections.fetch_sub(1, Ordering::Relaxed);
        }
        None
    }

    /// Current capacity view of every registered process.
    #[must_use]
    pub fn snapshots(&self) -> Vec<BackendSnapshot> {
        self.backends
            .iter()
            .map(|backend| BackendSnapshot {
                ws_url: backend.ws_url.clone(),
                active_connections: backend.active_connections.load(Ordering::Relaxed),
                max_connections: backend.max_connections,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{BackendConfig, BackendPool};

    fn config(url: &str, max: Option<u64>) -> BackendConfig {
        BackendConfig {
            ws_url: url.to_owned(),
            max_connections: max,
        }
    }

    #[test]
    fn round_robins_across_backends() {
        let pool =
            BackendPool::new(vec![config("ws://a/ws", None), config("ws://b/ws", None)]).unwrap();
        assert_eq!(pool.select().unwrap().ws_url(), "ws://a/ws");
        assert_eq!(pool.select().unwrap().ws_url(), "ws://b/ws");
        assert_eq!(pool.select().unwrap().ws_url(), "ws://a/ws");
    }

    #[test]
    fn skips_full_backends_and_reports_capacity() {
        let pool = BackendPool::new(vec![
            config("ws://a/ws", Some(1)),
            config("ws://b/ws", Some(1)),
        ])
        .unwrap();
        let first = pool.select().unwrap();
        assert_eq!(first.ws_url(), "ws://a/ws");
        let second = pool.select().unwrap();
        assert_eq!(second.ws_url(), "ws://b/ws");
        assert!(pool.select().is_none());
        drop(first);
        let third = pool.select().unwrap();
        assert_eq!(third.ws_url(), "ws://a/ws");
        let snapshots = pool.snapshots();
        assert_eq!(snapshots[0].active_connections, 1);
        assert_eq!(snapshots[1].active_connections, 1);
    }

    #[test]
    fn stable_keys_route_to_the_same_backend() {
        let pool = BackendPool::new(vec![
            config("ws://a/ws", None),
            config("ws://b/ws", None),
            config("ws://c/ws", None),
        ])
        .unwrap();
        let first = pool.select_for_key(7).unwrap().ws_url().to_owned();
        for _ in 0..10 {
            let lease = pool.select_for_key(7).unwrap();
            assert_eq!(lease.ws_url(), first);
        }
    }

    #[test]
    fn rejects_invalid_backends() {
        assert!(BackendPool::new(vec![config("http://a", None)]).is_err());
        assert!(BackendPool::new(vec![config("ws://a/ws", Some(0))]).is_err());
        assert!(BackendPool::new(Vec::new()).is_err());
    }
}
