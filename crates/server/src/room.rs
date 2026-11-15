//! A single authoritative room and its command processing.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use cell::{SlotState, World};
use crossbeam_channel::Sender;
use protocol::{
    CodecId, Color, ErrorCode, GameKind, JsonCodec, PlayerId, RoomId, ServerCodec, ServerMessage,
    SlotId, SlotInputs, Tick, Vec2,
};
use tokio::sync::{mpsc, oneshot};

use crate::config::ServerConfig;
use crate::metrics::Metrics;
use crate::pool::WorkerJob;

const MAX_PENDING_FOOD_DELTAS: usize = 4_096;

/// Encoded message or close instruction from a room to one connection.
#[derive(Debug, Clone)]
pub enum Outbound {
    /// A pre-encoded JSON text frame.
    Text(Arc<str>),
    /// Close the WebSocket connection.
    Close {
        /// WebSocket close code.
        code: u16,
        /// Human-readable close reason.
        reason: String,
    },
}

/// A command sent to a room.
pub enum RoomCommand {
    /// Add a newly joined player.
    AddPlayer {
        /// Global player identity.
        player_id: PlayerId,
        /// Display name.
        name: String,
        /// Display color.
        color: Color,
        /// Encoded outbound queue.
        outbound: mpsc::Sender<Outbound>,
        /// Result of the add operation.
        reply: oneshot::Sender<Result<SlotId, JoinError>>,
    },
    /// Latest movement input.
    Input {
        /// Sender.
        player_id: PlayerId,
        /// Monotonic input sequence.
        seq: u32,
        /// Desired movement direction.
        move_dir: Vec2,
    },
    /// Respawn request.
    Respawn {
        /// Sender.
        player_id: PlayerId,
    },
    /// Application heartbeat.
    Ping {
        /// Sender.
        player_id: PlayerId,
        /// Client send time.
        client_time_ms: u64,
    },
    /// Remove a departed player.
    RemovePlayer {
        /// Player to remove.
        player_id: PlayerId,
    },
}

/// Reasons a player could not be added to a room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinError {
    /// The room already has its maximum players.
    Full,
    /// The player is already in this room.
    AlreadyJoined,
    /// The room is shutting down.
    Closed,
}

struct Client {
    slot_id: SlotId,
    outbound: mpsc::Sender<Outbound>,
    last_input_seq: u32,
    dead: bool,
    needs_keyframe: bool,
    pending_food_added: Vec<protocol::FoodState>,
    pending_food_removed: Vec<protocol::FoodId>,
    pending_events: Vec<protocol::WorldEvent>,
}

/// One authoritative room. All state is owned by a worker thread.
pub struct Room {
    id: RoomId,
    config: Arc<ServerConfig>,
    metrics: Arc<Metrics>,
    world: World,
    clients: BTreeMap<PlayerId, Client>,
    inputs: SlotInputs,
    last_snapshot_tick: Tick,
    last_keyframe_tick: Tick,
    empty_since: Option<Instant>,
    inbound: mpsc::Receiver<RoomCommand>,
    closed: bool,
}

impl Room {
    /// Creates a room with its inbound command queue.
    pub fn new(
        id: RoomId,
        config: Arc<ServerConfig>,
        metrics: Arc<Metrics>,
        seed: u64,
        inbound: mpsc::Receiver<RoomCommand>,
    ) -> Result<Self, cell::ConfigError> {
        let world = World::new(config.sim.clone(), seed)?;
        Ok(Self {
            id,
            config,
            metrics,
            world,
            clients: BTreeMap::new(),
            inputs: BTreeMap::new(),
            last_snapshot_tick: Tick(0),
            last_keyframe_tick: Tick(0),
            empty_since: None,
            inbound,
            closed: false,
        })
    }

    /// Room identity.
    #[must_use]
    pub const fn id(&self) -> RoomId {
        self.id
    }

    /// True after the room has closed or its command channel disconnected.
    #[must_use]
    pub const fn is_closed(&self) -> bool {
        self.closed
    }

    /// Processes every currently queued command.
    pub fn drain_commands(&mut self) {
        while !self.closed {
            match self.inbound.try_recv() {
                Ok(command) => self.handle_command(command),
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    self.closed = true;
                }
            }
        }
    }

    /// Advances the simulation and sends snapshots when due.
    pub fn tick(&mut self) {
        if self.closed {
            return;
        }

        if self.clients.is_empty() {
            let empty_since = self.empty_since.get_or_insert_with(Instant::now);
            if empty_since.elapsed() >= self.config.idle_timeout {
                self.closed = true;
            }
            return;
        }
        self.empty_since = None;

        let outcome = self.world.tick(&self.inputs);
        for client in self.clients.values_mut() {
            client
                .pending_food_added
                .extend(outcome.food_added.iter().cloned());
            client
                .pending_food_removed
                .extend(outcome.food_removed.iter().copied());
            client.pending_events.extend(outcome.events.iter().cloned());
            if client.pending_food_added.len() > MAX_PENDING_FOOD_DELTAS
                || client.pending_food_removed.len() > MAX_PENDING_FOOD_DELTAS
            {
                client.needs_keyframe = true;
                client.pending_food_added.clear();
                client.pending_food_removed.clear();
                client.pending_events.clear();
            }
        }

        self.send_death_notifications();

        if outcome.leaderboard_updated {
            let message = ServerMessage::Leaderboard {
                entries: self.world.leaderboard().to_vec(),
            };
            self.broadcast(&message, false);
        }

        let tick = self.world.current_tick();
        let snapshot_interval = (u64::from(self.config.sim.world.tick_rate)
            / u64::from(self.config.sim.world.snapshot_rate))
        .max(1);
        let snapshot_due = tick.0.saturating_sub(self.last_snapshot_tick.0) >= snapshot_interval;
        let keyframe_interval =
            u64::from(self.config.sim.world.tick_rate) * self.config.keyframe_interval.as_secs();
        let global_keyframe_due =
            snapshot_due && tick.0.saturating_sub(self.last_keyframe_tick.0) >= keyframe_interval;

        if snapshot_due {
            self.send_snapshots(global_keyframe_due);
            self.last_snapshot_tick = tick;
            if global_keyframe_due {
                self.last_keyframe_tick = tick;
            }
        } else if self.clients.values().any(|client| client.needs_keyframe) {
            self.send_keyframe_recovery();
        }
    }

    fn handle_command(&mut self, command: RoomCommand) {
        match command {
            RoomCommand::AddPlayer {
                player_id,
                name,
                color,
                outbound,
                reply,
            } => {
                if self.closed {
                    let _ = reply.send(Err(JoinError::Closed));
                    return;
                }
                if self.clients.contains_key(&player_id) {
                    let _ = reply.send(Err(JoinError::AlreadyJoined));
                    return;
                }
                let Some(slot_id) = self.world.add_player(name, color) else {
                    let _ = reply.send(Err(JoinError::Full));
                    return;
                };
                self.clients.insert(
                    player_id,
                    Client {
                        slot_id,
                        outbound,
                        last_input_seq: 0,
                        dead: false,
                        needs_keyframe: false,
                        pending_food_added: Vec::new(),
                        pending_food_removed: Vec::new(),
                        pending_events: Vec::new(),
                    },
                );
                self.empty_since = None;
                self.metrics.record_join();

                let world_config = self.world.config();
                let welcome = ServerMessage::Welcome {
                    player_id,
                    room_id: self.id,
                    slot_id,
                    reconnect_token: None,
                    game: GameKind::Cell,
                    protocol_version: protocol::PROTOCOL_VERSION,
                    content_version: protocol::CONTENT_VERSION,
                    codec: CodecId::Json,
                    tick_rate: world_config.world.tick_rate,
                    world: world_config.world.clone(),
                };
                self.send_to(player_id, &welcome, false);
                self.send_world_init(player_id);
                let leaderboard = ServerMessage::Leaderboard {
                    entries: self.world.leaderboard().to_vec(),
                };
                self.send_to(player_id, &leaderboard, false);

                if let Some(slot) = self.world.slot(slot_id) {
                    let joined = ServerMessage::PlayerJoined {
                        slot_id,
                        name: slot.name().to_owned(),
                    };
                    self.broadcast_except(player_id, &joined);
                }
                let _ = reply.send(Ok(slot_id));
            }
            RoomCommand::Input {
                player_id,
                seq,
                move_dir,
            } => {
                let Some(client) = self.clients.get_mut(&player_id) else {
                    return;
                };
                if seq <= client.last_input_seq {
                    return;
                }
                client.last_input_seq = seq;
                self.inputs.insert(client.slot_id, move_dir);
            }
            RoomCommand::Respawn { player_id } => {
                let Some(client) = self.clients.get(&player_id) else {
                    return;
                };
                let slot_id = client.slot_id;
                match self.world.request_respawn(slot_id) {
                    Ok(cell) => {
                        if let Some(client) = self.clients.get_mut(&player_id) {
                            client.dead = false;
                        }
                        self.send_to(player_id, &ServerMessage::Respawned { cell }, false);
                    }
                    Err(cell::RespawnError::NotReady { available_at }) => {
                        let message = ServerMessage::Error {
                            code: ErrorCode::InvalidMessage,
                            message: format!("respawn is available at tick {}", available_at.0),
                        };
                        self.send_to(player_id, &message, false);
                    }
                    Err(cell::RespawnError::AlreadyAlive) => {
                        if let Some(client) = self.clients.get_mut(&player_id) {
                            client.dead = false;
                        }
                    }
                    Err(cell::RespawnError::UnknownSlot) => {
                        let message = ServerMessage::Error {
                            code: ErrorCode::NotInRoom,
                            message: "respawn requester is not in this room".to_owned(),
                        };
                        self.send_to(player_id, &message, false);
                    }
                }
            }
            RoomCommand::Ping {
                player_id,
                client_time_ms,
            } => {
                let server_time_ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |duration| duration.as_millis() as u64);
                self.send_to(
                    player_id,
                    &ServerMessage::Pong {
                        client_time_ms,
                        server_time_ms,
                    },
                    false,
                );
            }
            RoomCommand::RemovePlayer { player_id } => {
                let Some(client) = self.clients.remove(&player_id) else {
                    return;
                };
                self.inputs.remove(&client.slot_id);
                if let Some(slot) = self.world.slot(client.slot_id) {
                    let name = slot.name().to_owned();
                    if self.world.remove_player(client.slot_id) {
                        self.broadcast(
                            &ServerMessage::PlayerLeft {
                                slot_id: client.slot_id,
                                name,
                            },
                            false,
                        );
                    }
                }
                if self.clients.is_empty() {
                    self.empty_since = Some(Instant::now());
                }
            }
        }
    }

    fn send_death_notifications(&mut self) {
        let mut deaths = Vec::new();
        let mut revived = Vec::new();
        for (&player_id, client) in &self.clients {
            let Some(slot) = self.world.slot(client.slot_id) else {
                continue;
            };
            match slot.state() {
                SlotState::Alive { .. } => {
                    if client.dead {
                        revived.push(player_id);
                    }
                }
                SlotState::Dead {
                    respawn_at, killer, ..
                } => {
                    if !client.dead {
                        deaths.push((player_id, killer.clone(), *respawn_at));
                    }
                }
            }
        }

        for player_id in revived {
            if let Some(client) = self.clients.get_mut(&player_id) {
                client.dead = false;
            }
        }
        for (player_id, killer_name, respawn_available_at) in deaths {
            if let Some(client) = self.clients.get_mut(&player_id) {
                client.dead = true;
            }
            self.send_to(
                player_id,
                &ServerMessage::Died {
                    killer_name,
                    respawn_available_at,
                },
                false,
            );
        }
    }

    fn send_snapshots(&mut self, force_keyframe: bool) {
        let snapshot = self.world.snapshot();
        let mut encoded = Vec::with_capacity(self.clients.len());
        for (&player_id, client) in &self.clients {
            if force_keyframe || client.needs_keyframe {
                encoded.push((player_id, self.encode_world_init(&snapshot)));
            } else {
                let message = ServerMessage::Snapshot {
                    tick: snapshot.tick,
                    acked_input_seq: client.last_input_seq,
                    cells: snapshot.cells.clone(),
                    food_added: client.pending_food_added.clone(),
                    food_removed: client.pending_food_removed.clone(),
                    events: client.pending_events.clone(),
                };
                encoded.push((player_id, encode(&message)));
            }
        }

        for (player_id, result) in encoded {
            self.queue_encoded(player_id, result, true);
        }
        for client in self.clients.values_mut() {
            client.pending_food_added.clear();
            client.pending_food_removed.clear();
            client.pending_events.clear();
        }
    }

    fn send_keyframe_recovery(&mut self) {
        let snapshot = self.world.snapshot();
        let ids: Vec<PlayerId> = self
            .clients
            .iter()
            .filter(|(_, client)| client.needs_keyframe)
            .map(|(&player_id, _)| player_id)
            .collect();
        for player_id in ids {
            let result = self.encode_world_init(&snapshot);
            self.queue_encoded(player_id, result, true);
            if let Some(client) = self.clients.get_mut(&player_id) {
                client.pending_food_added.clear();
                client.pending_food_removed.clear();
                client.pending_events.clear();
            }
        }
    }

    fn send_world_init(&mut self, player_id: PlayerId) {
        let snapshot = self.world.snapshot();
        let result = encode(&ServerMessage::WorldInit {
            tick: snapshot.tick,
            cells: snapshot.cells,
            food: snapshot.food,
        });
        self.queue_encoded(player_id, result, false);
    }

    fn encode_world_init(
        &self,
        snapshot: &cell::WorldSnapshot,
    ) -> Result<String, protocol::CodecError> {
        encode(&ServerMessage::WorldInit {
            tick: snapshot.tick,
            cells: snapshot.cells.clone(),
            food: snapshot.food.clone(),
        })
    }

    fn send_to(&mut self, player_id: PlayerId, message: &ServerMessage, snapshot: bool) {
        let result = encode(message);
        self.queue_encoded(player_id, result, snapshot);
    }

    fn broadcast(&mut self, message: &ServerMessage, snapshot: bool) {
        let encoded = encode(message);
        let ids: Vec<PlayerId> = self.clients.keys().copied().collect();
        for player_id in ids {
            self.queue_encoded(player_id, encoded.clone(), snapshot);
        }
    }

    fn broadcast_except(&mut self, excluded: PlayerId, message: &ServerMessage) {
        let encoded = encode(message);
        let ids: Vec<PlayerId> = self
            .clients
            .keys()
            .copied()
            .filter(|player_id| *player_id != excluded)
            .collect();
        for player_id in ids {
            self.queue_encoded(player_id, encoded.clone(), false);
        }
    }

    fn queue_encoded(
        &mut self,
        player_id: PlayerId,
        result: Result<String, protocol::CodecError>,
        snapshot: bool,
    ) {
        let Some(client) = self.clients.get_mut(&player_id) else {
            return;
        };
        let text: Arc<str> = match result {
            Ok(text) => Arc::from(text),
            Err(error) => {
                tracing::error!(room_id = %self.id, player_id = %player_id, %error, "encode failed");
                return;
            }
        };
        let bytes = text.len();
        match client.outbound.try_send(Outbound::Text(text)) {
            Ok(()) => {
                self.metrics.record_outbound(bytes);
                self.metrics.record_queue_enqueued();
                if snapshot {
                    self.metrics.record_snapshot();
                }
            }
            Err(mpsc::error::TrySendError::Full(_)) => {
                if snapshot {
                    self.metrics.record_snapshot_dropped();
                }
                client.needs_keyframe = true;
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                client.needs_keyframe = true;
            }
        }
    }
}

fn encode(message: &ServerMessage) -> Result<String, protocol::CodecError> {
    let bytes = JsonCodec.encode(message)?;
    String::from_utf8(bytes).map_err(|error| protocol::CodecError::encode(error.to_string()))
}

/// Sends a wake-up to a worker when a command is queued.
pub fn wake(wake_tx: &Sender<WorkerJob>, room_id: RoomId) {
    let _ = wake_tx.try_send(WorkerJob::Wake(room_id));
}

/// Returns players in stable ID order, useful for deterministic tests.
#[cfg(test)]
fn client_ids(room: &Room) -> std::collections::BTreeSet<PlayerId> {
    room.clients.keys().copied().collect()
}

/// Convenience used by tests to inspect live player IDs.
#[cfg(test)]
fn cell_for_slot(world: &World, slot_id: SlotId) -> Option<&protocol::CellState> {
    world
        .slots()
        .find(|slot| slot.id() == slot_id)
        .and_then(|slot| slot.state().alive_cell())
        .and_then(|cell_id| world.cell(cell_id))
}

/// Convenience used by tests to inspect leaderboard entries.
#[cfg(test)]
fn entries(world: &World) -> &[protocol::LeaderboardEntry] {
    world.leaderboard()
}

#[cfg(test)]
mod tests {
    use super::{Outbound, Room, RoomCommand, cell_for_slot, client_ids, entries};
    use crate::config::ServerConfig;
    use crate::metrics::Metrics;
    use protocol::{Color, PlayerId, RoomId};
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::sync::{mpsc, oneshot};

    fn test_room(queue_capacity: usize) -> (Room, mpsc::Sender<RoomCommand>, Arc<Metrics>) {
        let mut config = ServerConfig::for_tests();
        config.outbound_queue_capacity = queue_capacity;
        let config = Arc::new(config);
        let metrics = Arc::new(Metrics::default());
        let (tx, rx) = mpsc::channel(config.inbound_queue_capacity);
        let room = Room::new(RoomId(1), config, Arc::clone(&metrics), 7, rx).unwrap();
        (room, tx, metrics)
    }

    fn add_player(
        room: &mut Room,
        tx: &mpsc::Sender<RoomCommand>,
        player_id: u64,
    ) -> (mpsc::Receiver<Outbound>, protocol::SlotId) {
        let (outbound_tx, outbound_rx) =
            mpsc::channel(ServerConfig::for_tests().outbound_queue_capacity);
        let (reply_tx, mut reply_rx) = oneshot::channel();
        tx.try_send(RoomCommand::AddPlayer {
            player_id: PlayerId(player_id),
            name: format!("player-{player_id}"),
            color: Color::new(1, 2, 3),
            outbound: outbound_tx,
            reply: reply_tx,
        })
        .unwrap();
        room.drain_commands();
        let slot_id = reply_rx
            .try_recv()
            .expect("join reply")
            .expect("join success");
        (outbound_rx, slot_id)
    }

    fn drain_outbound(rx: &mut mpsc::Receiver<Outbound>) -> Vec<String> {
        let mut messages = Vec::new();
        while let Ok(message) = rx.try_recv() {
            if let Outbound::Text(text) = message {
                messages.push(text.to_string());
            }
        }
        messages
    }

    #[test]
    fn adds_player_and_emits_welcome_world_init_and_leaderboard() {
        let (mut room, tx, _metrics) = test_room(64);
        let (mut outbound, slot_id) = add_player(&mut room, &tx, 1);
        let messages = drain_outbound(&mut outbound);

        assert_eq!(messages.len(), 3);
        assert!(messages[0].contains("\"Welcome\""));
        assert!(messages[1].contains("\"WorldInit\""));
        assert!(messages[2].contains("\"Leaderboard\""));
        assert_eq!(client_ids(&room).len(), 1);
        let cell = cell_for_slot(&room.world, slot_id).expect("cell exists");
        assert!(cell.alive);
        assert_eq!(entries(&room.world).len(), 1);
    }

    #[test]
    fn ignores_stale_input_sequences_and_acks_latest() {
        let (mut room, tx, _metrics) = test_room(64);
        let (mut outbound, _slot_id) = add_player(&mut room, &tx, 1);
        drain_outbound(&mut outbound);

        tx.try_send(RoomCommand::Input {
            player_id: PlayerId(1),
            seq: 5,
            move_dir: protocol::Vec2::new(1.0, 0.0),
        })
        .unwrap();
        tx.try_send(RoomCommand::Input {
            player_id: PlayerId(1),
            seq: 4,
            move_dir: protocol::Vec2::new(-1.0, 0.0),
        })
        .unwrap();
        room.drain_commands();
        room.tick();

        let messages = drain_outbound(&mut outbound);
        let snapshot = messages
            .iter()
            .find(|message| message.contains("\"Snapshot\""))
            .expect("snapshot emitted");
        assert!(snapshot.contains("\"acked_input_seq\":5"));
    }

    #[test]
    fn slow_client_is_recovered_with_keyframe() {
        let (mut room, tx, metrics) = test_room(1);
        let (mut outbound, _slot_id) = add_player(&mut room, &tx, 1);
        drain_outbound(&mut outbound);

        let (filler_tx, filler_rx) = mpsc::channel(1);
        filler_tx
            .try_send(Outbound::Text(Arc::from("filler")))
            .unwrap();
        room.clients.get_mut(&PlayerId(1)).unwrap().outbound = filler_tx;

        room.tick();
        assert!(room.clients.get(&PlayerId(1)).unwrap().needs_keyframe);
        assert_eq!(
            metrics
                .render()
                .matches("snapshots_dropped_total 1")
                .count(),
            1
        );

        drop(filler_rx);
        room.tick();
        let messages = drain_outbound(&mut outbound);
        assert!(messages.is_empty());

        let (restored_tx, mut restored_rx) = mpsc::channel(4);
        room.clients.get_mut(&PlayerId(1)).unwrap().outbound = restored_tx;
        room.tick();
        let messages = drain_outbound(&mut restored_rx);
        assert!(
            messages
                .iter()
                .any(|message| message.contains("\"WorldInit\""))
        );
    }

    #[test]
    fn idle_room_closes_after_timeout() {
        let (mut room, _tx, _metrics) = test_room(4);
        room.config = Arc::new({
            let mut config = ServerConfig::for_tests();
            config.idle_timeout = Duration::from_millis(1);
            config
        });
        room.empty_since = Some(std::time::Instant::now() - Duration::from_secs(1));
        room.tick();
        assert!(room.is_closed());
    }
}
