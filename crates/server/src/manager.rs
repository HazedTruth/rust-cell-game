//! Quick-join room allocation and room lifecycle metadata.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crossbeam_channel::Sender;
use protocol::{CodecId, Color, ErrorCode, GameKind, PlayerId, RoomId, SlotId};
use tokio::sync::{Mutex as AsyncMutex, mpsc, oneshot};

use crate::config::ServerConfig;
use crate::gun_room::GunRoom;
use crate::metrics::Metrics;
use crate::pool::{WorkerJob, WorkerPool};
use crate::room::{self, JoinError, Outbound, Room, RoomCommand, RoomLike, RoomOptions};

/// Error returned when quick join or reconnect cannot be completed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinFailure {
    /// Every room and the room limit are full.
    RoomFull,
    /// The server is shutting down or misconfigured.
    Internal,
    /// Reconnect token was invalid or expired.
    ReconnectInvalid,
}

impl JoinFailure {
    /// Protocol error code for this failure.
    #[must_use]
    pub const fn code(self) -> ErrorCode {
        match self {
            Self::RoomFull => ErrorCode::RoomFull,
            Self::Internal => ErrorCode::Internal,
            Self::ReconnectInvalid => ErrorCode::NotInRoom,
        }
    }
}

impl fmt::Display for JoinFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RoomFull => formatter.write_str("all rooms are full"),
            Self::Internal => formatter.write_str("server cannot allocate a room"),
            Self::ReconnectInvalid => formatter.write_str("reconnect token is invalid or expired"),
        }
    }
}

struct ManagedRoom {
    worker_index: usize,
    command_tx: mpsc::Sender<RoomCommand>,
    wake_tx: Sender<WorkerJob>,
    players: BTreeSet<PlayerId>,
    open_to_quick_join: bool,
    game: GameKind,
}

struct ManagerInner {
    rooms: BTreeMap<RoomId, ManagedRoom>,
    worker_rooms: Vec<usize>,
    next_room_id: u64,
    next_seed: u64,
}

/// A joined player's handle to a room.
pub struct RoomSession {
    room_id: RoomId,
    slot_id: SlotId,
    command_tx: mpsc::Sender<RoomCommand>,
    wake_tx: Sender<WorkerJob>,
}

impl RoomSession {
    /// Room identity.
    #[must_use]
    pub const fn room_id(&self) -> RoomId {
        self.room_id
    }

    /// Assigned slot.
    #[must_use]
    pub const fn slot_id(&self) -> SlotId {
        self.slot_id
    }

    /// Queues a command and wakes the owning worker.
    pub fn send(&self, command: RoomCommand) {
        if self.command_tx.try_send(command).is_ok() {
            room::wake(&self.wake_tx, self.room_id);
        }
    }
}

/// Owns room metadata and routes quick joins and reconnects.
pub struct RoomManager {
    config: Arc<ServerConfig>,
    metrics: Arc<Metrics>,
    workers: WorkerPool,
    inner: Mutex<ManagerInner>,
    join_lock: AsyncMutex<()>,
    next_player_id: AtomicU64,
}

impl RoomManager {
    /// Creates a manager and starts its fixed worker pool.
    pub fn new(config: Arc<ServerConfig>, metrics: Arc<Metrics>) -> Self {
        let workers = WorkerPool::new(config.workers, Arc::clone(&config), Arc::clone(&metrics));
        let worker_rooms = vec![0; workers.len()];
        Self {
            config,
            metrics,
            workers,
            inner: Mutex::new(ManagerInner {
                rooms: BTreeMap::new(),
                worker_rooms,
                next_room_id: 1,
                next_seed: 0x5eed_1234_abcd_0001,
            }),
            join_lock: AsyncMutex::new(()),
            next_player_id: AtomicU64::new(1),
        }
    }

    /// Allocates a globally unique player identity.
    #[must_use]
    pub fn next_player_id(&self) -> PlayerId {
        PlayerId(self.next_player_id.fetch_add(1, Ordering::Relaxed))
    }

    /// Configuration shared by all rooms.
    #[must_use]
    pub fn config(&self) -> &ServerConfig {
        &self.config
    }

    /// Metrics shared by the server.
    #[must_use]
    pub fn metrics(&self) -> &Arc<Metrics> {
        &self.metrics
    }

    /// Finds or creates a room for a game and adds the player, or reconnects by token.
    #[allow(clippy::too_many_arguments)]
    pub async fn quick_join(
        &self,
        player_id: PlayerId,
        name: String,
        color: Color,
        codec: CodecId,
        game: GameKind,
        reconnect_token: Option<String>,
        outbound: mpsc::Sender<Outbound>,
    ) -> Result<RoomSession, JoinFailure> {
        if let Some(token) = reconnect_token {
            let Some(room_id) = room::room_id_from_token(&token) else {
                return Err(JoinFailure::ReconnectInvalid);
            };
            {
                let mut inner = self
                    .inner
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                prune_closed(&mut inner);
                if !inner.rooms.contains_key(&room_id) {
                    return Err(JoinFailure::ReconnectInvalid);
                }
            }
            return self
                .add_to_room(
                    room_id,
                    player_id,
                    name,
                    color,
                    codec,
                    Some(token),
                    outbound,
                )
                .await;
        }

        // Serialize the find-or-create decision so a burst of simultaneous
        // quick joins does not create one room per client.
        let _join_guard = self.join_lock.lock().await;
        let candidates = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            prune_closed(&mut inner);
            let max_players = usize::from(self.config.max_players_for(game));
            inner
                .rooms
                .iter()
                .filter(|(_, room)| {
                    room.open_to_quick_join && room.game == game && room.players.len() < max_players
                })
                .map(|(&room_id, _)| room_id)
                .collect::<Vec<_>>()
        };

        for room_id in candidates {
            match self
                .add_to_room(
                    room_id,
                    player_id,
                    name.clone(),
                    color,
                    codec,
                    None,
                    outbound.clone(),
                )
                .await
            {
                Ok(session) => return Ok(session),
                Err(JoinFailure::RoomFull | JoinFailure::Internal) => continue,
                Err(failure) => return Err(failure),
            }
        }

        let room_id = self.create_room(
            RoomOptions {
                game,
                ..RoomOptions::default()
            },
            true,
        )?;
        self.add_to_room(room_id, player_id, name, color, codec, None, outbound)
            .await
    }

    /// Finds or creates a cell room for a player.
    pub async fn quick_join_cell(
        &self,
        player_id: PlayerId,
        name: String,
        color: Color,
        codec: CodecId,
        reconnect_token: Option<String>,
        outbound: mpsc::Sender<Outbound>,
    ) -> Result<RoomSession, JoinFailure> {
        self.quick_join(
            player_id,
            name,
            color,
            codec,
            GameKind::Cell,
            reconnect_token,
            outbound,
        )
        .await
    }

    /// Creates a room reserved for a lobby; quick join will not place strangers into it.
    pub fn create_lobby_room(&self, options: RoomOptions) -> Result<RoomId, JoinFailure> {
        self.create_room(options, false)
    }

    /// Adds a player to a specific room.
    pub async fn add_player(
        &self,
        room_id: RoomId,
        player_id: PlayerId,
        name: String,
        color: Color,
        codec: CodecId,
        outbound: mpsc::Sender<Outbound>,
    ) -> Result<RoomSession, JoinFailure> {
        self.add_to_room(room_id, player_id, name, color, codec, None, outbound)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn add_to_room(
        &self,
        room_id: RoomId,
        player_id: PlayerId,
        name: String,
        color: Color,
        codec: CodecId,
        reconnect_token: Option<String>,
        outbound: mpsc::Sender<Outbound>,
    ) -> Result<RoomSession, JoinFailure> {
        let (command_tx, wake_tx, reply_rx) = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let room = inner.rooms.get_mut(&room_id).ok_or(JoinFailure::Internal)?;
            room.players.insert(player_id);
            let (reply_tx, reply_rx) = oneshot::channel();
            room.command_tx
                .try_send(RoomCommand::AddPlayer {
                    player_id,
                    name,
                    color,
                    codec,
                    reconnect_token,
                    outbound,
                    reply: reply_tx,
                })
                .map_err(|_| {
                    room.players.remove(&player_id);
                    JoinFailure::Internal
                })?;
            room::wake(&room.wake_tx, room_id);
            (room.command_tx.clone(), room.wake_tx.clone(), reply_rx)
        };

        match reply_rx.await {
            Ok(Ok(info)) => {
                {
                    let mut inner = self
                        .inner
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if let Some(room) = inner.rooms.get_mut(&room_id) {
                        room.players.insert(player_id);
                    }
                }
                Ok(RoomSession {
                    room_id,
                    slot_id: info.slot_id,
                    command_tx,
                    wake_tx,
                })
            }
            Ok(Err(error)) => {
                self.release_placeholder(room_id, player_id);
                match error {
                    JoinError::Full => Err(JoinFailure::RoomFull),
                    JoinError::AlreadyJoined | JoinError::Closed => Err(JoinFailure::Internal),
                    JoinError::ReconnectInvalid => Err(JoinFailure::ReconnectInvalid),
                }
            }
            Err(_) => {
                self.release_placeholder(room_id, player_id);
                Err(JoinFailure::Internal)
            }
        }
    }

    fn create_room(
        &self,
        options: RoomOptions,
        open_to_quick_join: bool,
    ) -> Result<RoomId, JoinFailure> {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        prune_closed(&mut inner);
        if inner.rooms.len() >= self.config.max_rooms {
            return Err(JoinFailure::RoomFull);
        }
        let room_id = RoomId(inner.next_room_id);
        let next_room_id = inner
            .next_room_id
            .checked_add(1)
            .ok_or(JoinFailure::Internal)?;
        let worker_index = inner
            .worker_rooms
            .iter()
            .enumerate()
            .min_by_key(|(_, rooms)| *rooms)
            .map(|(index, _)| index)
            .ok_or(JoinFailure::Internal)?;

        let (command_tx, command_rx) = mpsc::channel(self.config.inbound_queue_capacity);
        let room: Box<dyn RoomLike> = match options.game {
            GameKind::Cell => Box::new(
                Room::new_with_options(
                    room_id,
                    Arc::clone(&self.config),
                    Arc::clone(&self.metrics),
                    inner.next_seed,
                    command_rx,
                    options,
                )
                .map_err(|_| JoinFailure::Internal)?,
            ),
            GameKind::GunLvlUp => Box::new(
                GunRoom::new_with_options(
                    room_id,
                    Arc::clone(&self.config),
                    Arc::clone(&self.metrics),
                    inner.next_seed,
                    command_rx,
                    options,
                )
                .map_err(|_| JoinFailure::Internal)?,
            ),
        };
        let wake_tx = self
            .workers
            .sender(worker_index)
            .ok_or(JoinFailure::Internal)?
            .clone();
        wake_tx
            .send(WorkerJob::Room(room))
            .map_err(|_| JoinFailure::Internal)?;

        inner.next_room_id = next_room_id;
        inner.next_seed = inner.next_seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        inner.worker_rooms[worker_index] += 1;
        inner.rooms.insert(
            room_id,
            ManagedRoom {
                worker_index,
                command_tx,
                wake_tx,
                players: BTreeSet::new(),
                open_to_quick_join,
                game: options.game,
            },
        );
        self.metrics.room_created();
        tracing::info!(%room_id, worker_index, "room created");
        Ok(room_id)
    }

    /// Removes a player from room capacity accounting.
    pub fn release_player(&self, room_id: RoomId, player_id: PlayerId) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(room) = inner.rooms.get_mut(&room_id) {
            room.players.remove(&player_id);
        }
        prune_closed(&mut inner);
    }

    fn release_placeholder(&self, room_id: RoomId, player_id: PlayerId) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(room) = inner.rooms.get_mut(&room_id) {
            room.players.remove(&player_id);
        }
        prune_closed(&mut inner);
    }
}

fn prune_closed(inner: &mut ManagerInner) {
    let closed: Vec<RoomId> = inner
        .rooms
        .iter()
        .filter(|(_, room)| room.command_tx.is_closed())
        .map(|(&room_id, _)| room_id)
        .collect();
    for room_id in closed {
        if let Some(room) = inner.rooms.remove(&room_id) {
            let count = &mut inner.worker_rooms[room.worker_index];
            *count = count.saturating_sub(1);
            tracing::info!(%room_id, worker_index = room.worker_index, "room pruned");
        }
    }
}
