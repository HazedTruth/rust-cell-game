//! Fixed worker threads that schedule and tick rooms.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use protocol::RoomId;

use crate::config::ServerConfig;
use crate::metrics::Metrics;
use crate::room::RoomLike;

/// A unit of work for a room worker.
pub enum WorkerJob {
    /// A new room assigned to this worker.
    Room(Box<dyn RoomLike>),
    /// A room has queued commands ready to drain.
    Wake(RoomId),
}

/// Fixed set of worker threads, each owning zero or more rooms.
pub struct WorkerPool {
    senders: Vec<Sender<WorkerJob>>,
}

impl WorkerPool {
    /// Starts the worker threads.
    #[must_use]
    pub fn new(worker_count: usize, config: Arc<ServerConfig>, metrics: Arc<Metrics>) -> Self {
        let mut senders = Vec::with_capacity(worker_count);
        for worker_id in 0..worker_count {
            let (tx, rx) = crossbeam_channel::bounded(config.inbound_queue_capacity);
            senders.push(tx);
            let config = Arc::clone(&config);
            let metrics = Arc::clone(&metrics);
            thread::Builder::new()
                .name(format!("cellgame-worker-{worker_id}"))
                .spawn(move || run_worker(worker_id, rx, &config, &metrics))
                .expect("worker thread should spawn");
        }
        Self { senders }
    }

    /// Number of worker threads.
    #[must_use]
    pub fn len(&self) -> usize {
        self.senders.len()
    }

    /// Returns true when no workers were configured.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.senders.is_empty()
    }

    /// Gets a worker sender by index.
    #[must_use]
    pub fn sender(&self, index: usize) -> Option<&Sender<WorkerJob>> {
        self.senders.get(index)
    }
}

fn run_worker(
    worker_id: usize,
    receiver: Receiver<WorkerJob>,
    config: &ServerConfig,
    metrics: &Metrics,
) {
    let tick_interval = Duration::from_secs_f64(1.0 / f64::from(config.sim.world.tick_rate));
    let mut rooms: BTreeMap<RoomId, Box<dyn RoomLike>> = BTreeMap::new();
    let mut next_tick = Instant::now() + tick_interval;

    loop {
        let timeout = next_tick.saturating_duration_since(Instant::now());
        match receiver.recv_timeout(timeout) {
            Ok(WorkerJob::Room(room)) => {
                rooms.insert(room.id(), room);
            }
            Ok(WorkerJob::Wake(room_id)) => {
                if let Some(room) = rooms.get_mut(&room_id) {
                    room.drain_commands();
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        }

        for room in rooms.values_mut() {
            room.drain_commands();
        }

        let now = Instant::now();
        if now >= next_tick {
            let lateness_ns = now.duration_since(next_tick).as_nanos() as u64;
            for room in rooms.values_mut() {
                let started = Instant::now();
                room.tick();
                let duration_ns = started.elapsed().as_nanos() as u64;
                metrics.record_tick(duration_ns, lateness_ns);
            }
            let closed_rooms: Vec<RoomId> = rooms
                .iter()
                .filter(|(_, room)| room.is_closed())
                .map(|(&room_id, _)| room_id)
                .collect();
            for room_id in closed_rooms {
                rooms.remove(&room_id);
                metrics.room_closed();
            }
            tracing::trace!(
                worker_id,
                rooms = rooms.len(),
                lateness_us = lateness_ns / 1_000,
                "worker tick"
            );

            next_tick += tick_interval;
            if next_tick <= now {
                next_tick = now + tick_interval;
            }
        }
    }
}
