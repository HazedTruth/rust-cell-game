//! A single authoritative room and its command processing.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use bot::{BotBrain, Latency, perceive};
use cell::{SlotState, World};
use crossbeam_channel::Sender;
use protocol::{
    BotDifficulty, CodecId, Color, ErrorCode, FrameKind, GameKind, GunRequest, PlayerId, RoomId,
    ServerMessage, SlotId, SlotInputs, Tick, Vec2,
};
use rand::{Rng, SeedableRng, rngs::StdRng};
use tokio::sync::{mpsc, oneshot};

use crate::config::ServerConfig;
use crate::metrics::Metrics;
use crate::pool::WorkerJob;

const MAX_PENDING_FOOD_DELTAS: usize = 4_096;

/// Room behavior needed by worker scheduling.
pub trait RoomLike: Send {
    /// Room identity.
    fn id(&self) -> RoomId;

    /// Processes every currently queued command.
    fn drain_commands(&mut self);

    /// Advances the simulation and sends snapshots when due.
    fn tick(&mut self);

    /// True after the room has closed.
    fn is_closed(&self) -> bool;
}

/// Encoded message or close instruction from a room to one connection.
#[derive(Debug, Clone)]
pub enum Outbound {
    /// A pre-encoded text frame.
    Text(Arc<str>),
    /// A pre-encoded binary frame.
    Binary(Arc<[u8]>),
    /// Close the WebSocket connection.
    Close {
        /// WebSocket close code.
        code: u16,
        /// Human-readable close reason.
        reason: String,
    },
}

impl Outbound {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Text(text) => text.len(),
            Self::Binary(bytes) => bytes.len(),
            Self::Close { reason, .. } => reason.len(),
        }
    }
}

/// Encodes one server message as an outbound frame for a codec.
pub(crate) fn encode_outbound(
    codec: CodecId,
    message: &ServerMessage,
) -> Result<Outbound, protocol::CodecError> {
    let (bytes, frame) = protocol::encode_server(codec, message)?;
    match frame {
        FrameKind::Text => {
            let text = String::from_utf8(bytes)
                .map_err(|error| protocol::CodecError::encode(error.to_string()))?;
            Ok(Outbound::Text(Arc::from(text)))
        }
        FrameKind::Binary => Ok(Outbound::Binary(Arc::from(bytes.into_boxed_slice()))),
    }
}

/// Successful join details.
#[derive(Debug, Clone)]
pub struct JoinInfo {
    /// Assigned slot.
    pub slot_id: SlotId,
    /// Reconnect token for the slot.
    pub reconnect_token: String,
}

/// Reasons a player could not be added to a room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinError {
    /// The room already has its maximum players and no bot slot is available.
    Full,
    /// The player is already in this room.
    AlreadyJoined,
    /// The room is shutting down.
    Closed,
    /// Reconnect token was invalid or unknown.
    ReconnectInvalid,
}

/// A command sent to a room.
pub enum RoomCommand {
    /// Join a room, optionally taking over a bot or reconnecting.
    AddPlayer {
        /// Global player identity.
        player_id: PlayerId,
        /// Display name.
        name: String,
        /// Display color.
        color: Color,
        /// Codec negotiated by the client.
        codec: CodecId,
        /// Optional reconnect token.
        reconnect_token: Option<String>,
        /// Encoded outbound queue.
        outbound: mpsc::Sender<Outbound>,
        /// Result of the add operation.
        reply: oneshot::Sender<Result<JoinInfo, JoinError>>,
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
    /// GunLvlUp request.
    Gun {
        /// Sender.
        player_id: PlayerId,
        /// GunLvlUp request payload.
        request: GunRequest,
    },
    /// Connection closed or left; may start grace.
    DisconnectPlayer {
        /// Player to remove from active control.
        player_id: PlayerId,
    },
}

#[derive(Debug, Clone)]
struct HumanControl {
    player_id: PlayerId,
    grace_until: Option<Instant>,
}

#[derive(Debug, Clone)]
struct BotControl {
    brain: BotBrain,
}

#[derive(Debug, Clone)]
enum Control {
    Human(HumanControl),
    Bot(BotControl),
}

#[derive(Debug, Clone)]
struct SlotController {
    control: Control,
    reconnect_token: String,
    token_expires_at: Option<Instant>,
}

struct Client {
    slot_id: SlotId,
    outbound: mpsc::Sender<Outbound>,
    codec: CodecId,
    last_input_seq: u32,
    dead: bool,
    needs_keyframe: bool,
    pending_food_added: Vec<protocol::FoodState>,
    pending_food_removed: Vec<protocol::FoodId>,
    pending_events: Vec<protocol::WorldEvent>,
}

/// Room creation options.
#[derive(Debug, Clone, Copy)]
pub struct RoomOptions {
    /// Disable bot fill and bot takeover.
    pub human_only: bool,
    /// Game hosted by the room.
    pub game: GameKind,
    /// Bot preset override; `None` uses the server default.
    pub bot_difficulty: Option<BotDifficulty>,
}

impl Default for RoomOptions {
    fn default() -> Self {
        Self {
            human_only: false,
            game: GameKind::Cell,
            bot_difficulty: None,
        }
    }
}

/// One authoritative room. All state is owned by a worker thread.
pub struct Room {
    id: RoomId,
    options: RoomOptions,
    bot_difficulty: BotDifficulty,
    bot_latency: Latency,
    config: Arc<ServerConfig>,
    metrics: Arc<Metrics>,
    rng: StdRng,
    world: World,
    slots: BTreeMap<SlotId, SlotController>,
    clients: BTreeMap<PlayerId, Client>,
    tokens: HashMap<String, SlotId>,
    inputs: SlotInputs,
    last_snapshot_tick: Tick,
    last_keyframe_tick: Tick,
    empty_since: Option<Instant>,
    created_at: Instant,
    bot_fill_due: Option<Instant>,
    inbound: mpsc::Receiver<RoomCommand>,
    closed: bool,
    pending_leaderboard_updated: bool,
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
        Self::new_with_options(id, config, metrics, seed, inbound, RoomOptions::default())
    }

    /// Creates a room with explicit creation options.
    pub fn new_with_options(
        id: RoomId,
        config: Arc<ServerConfig>,
        metrics: Arc<Metrics>,
        seed: u64,
        inbound: mpsc::Receiver<RoomCommand>,
        options: RoomOptions,
    ) -> Result<Self, cell::ConfigError> {
        let world = World::new(config.sim.clone(), seed)?;
        let bot_difficulty = options.bot_difficulty.unwrap_or(config.bot_difficulty);
        let bot_latency = config.bot_latency();
        let now = Instant::now();
        let bot_fill_due = if config.bot_fill_target > 0 && !options.human_only {
            Some(now + config.bot_fill_delay)
        } else {
            None
        };
        Ok(Self {
            id,
            options,
            bot_difficulty,
            bot_latency,
            config,
            metrics,
            rng: StdRng::seed_from_u64(seed ^ 0xB07_5EED_1234_5678),
            world,
            slots: BTreeMap::new(),
            clients: BTreeMap::new(),
            tokens: HashMap::new(),
            inputs: BTreeMap::new(),
            last_snapshot_tick: Tick(0),
            last_keyframe_tick: Tick(0),
            empty_since: Some(now),
            created_at: now,
            bot_fill_due,
            inbound,
            closed: false,
            pending_leaderboard_updated: false,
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

        self.apply_grace_and_token_expirations();
        self.maybe_fill_bots();
        self.run_bots();

        if self.should_close_idle() {
            self.release_all_slots();
            self.closed = true;
            return;
        }
        self.update_empty_since();

        let outcome = self.world.tick(&self.inputs);
        self.queue_outcome(outcome);

        self.auto_respawn_bots();
        self.send_death_notifications();

        if self.take_outcome_flag_leaderboard() {
            let message = ServerMessage::Leaderboard {
                entries: self.world.leaderboard().to_vec(),
            };
            self.broadcast(&message, false);
        }

        self.maybe_send_snapshots();
    }

    fn handle_command(&mut self, command: RoomCommand) {
        match command {
            RoomCommand::AddPlayer {
                player_id,
                name,
                color,
                codec,
                reconnect_token,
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
                let result = if let Some(token) = reconnect_token {
                    self.reconnect_player(player_id, token, name, color, codec, outbound)
                } else {
                    self.join_player(player_id, name, color, codec, outbound)
                };
                let _ = reply.send(result);
            }
            RoomCommand::Input {
                player_id,
                seq,
                move_dir,
            } => {
                let Some(client) = self.clients.get_mut(&player_id) else {
                    return;
                };
                let Some(slot) = self.slots.get(&client.slot_id) else {
                    return;
                };
                let Control::Human(human) = &slot.control else {
                    return;
                };
                if human.player_id != player_id || human.grace_until.is_some() {
                    return;
                }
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
                let Some(slot) = self.slots.get(&client.slot_id) else {
                    return;
                };
                let Control::Human(human) = &slot.control else {
                    return;
                };
                if human.player_id != player_id || human.grace_until.is_some() {
                    return;
                }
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
                if !self.clients.contains_key(&player_id) {
                    return;
                }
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
            RoomCommand::Gun { .. } => {}
            RoomCommand::DisconnectPlayer { player_id } => {
                self.disconnect_player(player_id);
            }
        }
    }

    fn join_player(
        &mut self,
        player_id: PlayerId,
        name: String,
        color: Color,
        codec: CodecId,
        outbound: mpsc::Sender<Outbound>,
    ) -> Result<JoinInfo, JoinError> {
        let now = Instant::now();
        let takeover = if self.options.human_only {
            None
        } else {
            self.first_bot_slot()
        };
        let slot_id = if let Some(slot_id) = takeover {
            self.world.set_slot_identity(slot_id, name, color);
            self.takeover_bot_slot(slot_id, player_id, now);
            self.metrics.record_takeover();
            tracing::debug!(room_id = %self.id, %player_id, %slot_id, "human took over bot slot");
            slot_id
        } else {
            let Some(slot_id) = self.world.add_player(name, color) else {
                return Err(JoinError::Full);
            };
            let token = self.generate_token(slot_id);
            self.tokens.insert(token.clone(), slot_id);
            self.slots.insert(
                slot_id,
                SlotController {
                    control: Control::Human(HumanControl {
                        player_id,
                        grace_until: None,
                    }),
                    reconnect_token: token,
                    token_expires_at: None,
                },
            );
            slot_id
        };

        self.attach_client(player_id, slot_id, codec, outbound);
        self.after_player_attached(player_id, slot_id);
        Ok(self.join_info(slot_id))
    }

    fn reconnect_player(
        &mut self,
        player_id: PlayerId,
        token: String,
        name: String,
        color: Color,
        codec: CodecId,
        outbound: mpsc::Sender<Outbound>,
    ) -> Result<JoinInfo, JoinError> {
        let Some(&slot_id) = self.tokens.get(&token) else {
            return Err(JoinError::ReconnectInvalid);
        };
        let Some(slot) = self.slots.get(&slot_id) else {
            self.tokens.remove(&token);
            return Err(JoinError::ReconnectInvalid);
        };
        if slot.reconnect_token != token {
            return Err(JoinError::ReconnectInvalid);
        }
        if slot
            .token_expires_at
            .is_some_and(|expires_at| Instant::now() >= expires_at)
        {
            return Err(JoinError::ReconnectInvalid);
        }
        let was_bot = matches!(slot.control, Control::Bot(_));
        if was_bot {
            self.metrics.sub_bots(1);
            self.metrics.record_takeover();
        }

        let new_token = self.generate_token(slot_id);
        self.tokens.remove(&token);
        self.tokens.insert(new_token.clone(), slot_id);
        let Some(slot) = self.slots.get_mut(&slot_id) else {
            return Err(JoinError::ReconnectInvalid);
        };
        slot.control = Control::Human(HumanControl {
            player_id,
            grace_until: None,
        });
        slot.reconnect_token = new_token;
        slot.token_expires_at = None;
        self.world.set_slot_identity(slot_id, name, color);

        self.attach_client(player_id, slot_id, codec, outbound);
        self.after_player_attached(player_id, slot_id);
        self.metrics.record_reconnect();
        tracing::debug!(room_id = %self.id, %player_id, %slot_id, "human reconnected");
        Ok(self.join_info(slot_id))
    }

    fn first_bot_slot(&self) -> Option<SlotId> {
        self.slots
            .iter()
            .find(|(_, slot)| matches!(slot.control, Control::Bot(_)))
            .map(|(&slot_id, _)| slot_id)
    }

    fn takeover_bot_slot(&mut self, slot_id: SlotId, player_id: PlayerId, _now: Instant) {
        let old_token = self
            .slots
            .get(&slot_id)
            .map(|slot| slot.reconnect_token.clone())
            .unwrap_or_default();
        if !old_token.is_empty() {
            self.tokens.remove(&old_token);
        }
        let new_token = self.generate_token(slot_id);
        self.tokens.insert(new_token.clone(), slot_id);
        if let Some(slot) = self.slots.get_mut(&slot_id) {
            slot.control = Control::Human(HumanControl {
                player_id,
                grace_until: None,
            });
            slot.reconnect_token = new_token;
            slot.token_expires_at = None;
        }
        self.metrics.sub_bots(1);
    }

    fn disconnect_player(&mut self, player_id: PlayerId) {
        let Some(client) = self.clients.remove(&player_id) else {
            return;
        };
        self.inputs.remove(&client.slot_id);
        let Some(slot) = self.slots.get_mut(&client.slot_id) else {
            return;
        };
        let Control::Human(human) = &mut slot.control else {
            return;
        };
        if human.player_id != player_id {
            return;
        }
        let grace_until = Instant::now() + self.config.disconnect_grace;
        human.grace_until = Some(grace_until);
        slot.token_expires_at = Some(grace_until + self.config.reconnect_token_ttl);
        tracing::debug!(room_id = %self.id, %player_id, slot_id = %client.slot_id, "human disconnected; grace started");
    }

    fn apply_grace_and_token_expirations(&mut self) {
        let now = Instant::now();
        let slot_ids: Vec<SlotId> = self.slots.keys().copied().collect();
        for slot_id in slot_ids {
            let mut grace_expired = false;
            let mut remove_token = false;
            if let Some(slot) = self.slots.get_mut(&slot_id) {
                if let Control::Human(human) = &mut slot.control {
                    if human.grace_until.is_some_and(|until| now >= until) {
                        grace_expired = true;
                    }
                }
                if matches!(slot.control, Control::Bot(_))
                    && slot
                        .token_expires_at
                        .is_some_and(|expires_at| now >= expires_at)
                    && !self
                        .clients
                        .values()
                        .any(|client| client.slot_id == slot_id)
                {
                    remove_token = true;
                }
            }
            if grace_expired {
                self.handle_grace_expiry(slot_id, now);
            } else if remove_token {
                self.expire_slot_token(slot_id);
            }
        }
    }

    fn handle_grace_expiry(&mut self, slot_id: SlotId, now: Instant) {
        if self.options.human_only {
            if self
                .clients
                .values()
                .any(|client| client.slot_id == slot_id)
            {
                return;
            }
            if let Some(slot) = self.slots.remove(&slot_id) {
                self.tokens.remove(&slot.reconnect_token);
            }
            self.world.remove_player(slot_id);
            self.inputs.remove(&slot_id);
            tracing::debug!(room_id = %self.id, %slot_id, "grace expired; human-only slot released");
            return;
        }
        self.convert_grace_slot_to_bot(slot_id, now);
    }

    fn convert_grace_slot_to_bot(&mut self, slot_id: SlotId, now: Instant) {
        let brain = self.new_bot_brain();
        let Some(slot) = self.slots.get_mut(&slot_id) else {
            return;
        };
        slot.control = Control::Bot(BotControl { brain });
        if slot.token_expires_at.is_none() {
            slot.token_expires_at = Some(now + self.config.reconnect_token_ttl);
        }
        self.metrics.add_bots(1);
        self.metrics.record_takeover();
        tracing::debug!(room_id = %self.id, %slot_id, "grace expired; slot is bot-controlled");
    }

    fn expire_slot_token(&mut self, slot_id: SlotId) {
        if let Some(slot) = self.slots.get_mut(&slot_id) {
            self.tokens.remove(&slot.reconnect_token);
            slot.token_expires_at = None;
        }
    }

    fn maybe_fill_bots(&mut self) {
        if self.options.human_only || self.config.bot_fill_target == 0 {
            return;
        }
        if self.slots.len()
            >= self
                .config
                .bot_fill_target
                .min(usize::from(self.config.sim.world.max_players))
        {
            self.bot_fill_due = None;
            return;
        }
        let Some(due) = self.bot_fill_due else {
            if self.created_at.elapsed() >= self.config.bot_fill_delay {
                self.bot_fill_due = Some(Instant::now());
            }
            return;
        };
        if Instant::now() < due {
            return;
        }
        self.fill_bots_to_target();
        self.bot_fill_due = None;
    }

    fn fill_bots_to_target(&mut self) {
        let target = self
            .config
            .bot_fill_target
            .min(usize::from(self.config.sim.world.max_players));
        let mut added = 0_u64;
        while self.slots.len() < target {
            let index = self.slots.len() + 1;
            let name = format!("Bot {}", index);
            let color = Color::new(120, 180, 220);
            let Some(slot_id) = self.world.add_player(name, color) else {
                break;
            };
            let brain = self.new_bot_brain();
            let token = self.generate_token(slot_id);
            self.tokens.insert(token.clone(), slot_id);
            self.slots.insert(
                slot_id,
                SlotController {
                    control: Control::Bot(BotControl { brain }),
                    reconnect_token: token,
                    token_expires_at: None,
                },
            );
            added += 1;
        }
        if added > 0 {
            self.metrics.add_bots(added);
        }
    }

    fn new_bot_brain(&mut self) -> BotBrain {
        BotBrain::with_latency(
            self.bot_difficulty.into(),
            bot::DEFAULT_THINK_RATE_HZ,
            self.rng.r#gen(),
            self.bot_latency,
        )
    }

    fn run_bots(&mut self) {
        let slot_ids: Vec<SlotId> = self.slots.keys().copied().collect();
        for slot_id in slot_ids {
            let radius = self.slots.get(&slot_id).and_then(|slot| {
                if let Control::Bot(bot) = &slot.control {
                    Some(bot.brain.difficulty().perception_radius)
                } else {
                    None
                }
            });
            let Some(radius) = radius else {
                continue;
            };
            let view = perceive(&self.world, slot_id, radius);
            let direction = if let Some(slot) = self.slots.get_mut(&slot_id) {
                if let Control::Bot(bot) = &mut slot.control {
                    bot.brain.tick(&view)
                } else {
                    Vec2::ZERO
                }
            } else {
                Vec2::ZERO
            };
            self.inputs.insert(slot_id, direction);
        }
    }

    fn auto_respawn_bots(&mut self) {
        let slot_ids: Vec<SlotId> = self
            .slots
            .iter()
            .filter(|(_, slot)| matches!(slot.control, Control::Bot(_)))
            .map(|(&slot_id, _)| slot_id)
            .collect();
        for slot_id in slot_ids {
            match self.world.request_respawn(slot_id) {
                Ok(_) | Err(cell::RespawnError::AlreadyAlive) => {}
                Err(cell::RespawnError::NotReady { .. } | cell::RespawnError::UnknownSlot) => {}
            }
        }
    }

    fn should_close_idle(&self) -> bool {
        if self.has_active_humans() || self.has_grace_humans() {
            return false;
        }
        self.empty_since
            .is_some_and(|since| since.elapsed() >= self.config.idle_timeout)
    }

    fn has_active_humans(&self) -> bool {
        self.clients.values().any(|client| {
            self.slots.get(&client.slot_id).is_some_and(|slot| {
                matches!(
                    slot.control,
                    Control::Human(HumanControl {
                        grace_until: None,
                        ..
                    })
                )
            })
        })
    }

    fn has_grace_humans(&self) -> bool {
        self.slots.values().any(|slot| {
            matches!(
                slot.control,
                Control::Human(HumanControl {
                    grace_until: Some(_),
                    ..
                })
            )
        })
    }

    fn update_empty_since(&mut self) {
        let occupied = self.has_active_humans() || self.has_grace_humans();
        if occupied {
            self.empty_since = None;
        } else if self.empty_since.is_none() {
            self.empty_since = Some(Instant::now());
        }
    }

    fn queue_outcome(&mut self, outcome: cell::TickOutcome) {
        self.pending_leaderboard_updated = outcome.leaderboard_updated;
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
    }

    fn take_outcome_flag_leaderboard(&mut self) -> bool {
        let value = self.pending_leaderboard_updated;
        self.pending_leaderboard_updated = false;
        value
    }

    fn maybe_send_snapshots(&mut self) {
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

    fn attach_client(
        &mut self,
        player_id: PlayerId,
        slot_id: SlotId,
        codec: CodecId,
        outbound: mpsc::Sender<Outbound>,
    ) {
        self.clients.insert(
            player_id,
            Client {
                slot_id,
                outbound,
                codec,
                last_input_seq: 0,
                dead: false,
                needs_keyframe: false,
                pending_food_added: Vec::new(),
                pending_food_removed: Vec::new(),
                pending_events: Vec::new(),
            },
        );
    }

    fn after_player_attached(&mut self, player_id: PlayerId, slot_id: SlotId) {
        self.empty_since = None;
        self.bot_fill_due = if !self.options.human_only
            && self.config.bot_fill_target > 0
            && self.slots.len() < self.config.bot_fill_target
        {
            Some(Instant::now() + self.config.bot_fill_delay)
        } else {
            None
        };
        self.metrics.record_join();

        let world_config = self.world.config();
        let welcome = ServerMessage::Welcome {
            player_id,
            room_id: self.id,
            slot_id,
            reconnect_token: Some(self.join_info(slot_id).reconnect_token),
            game: self.options.game,
            protocol_version: protocol::PROTOCOL_VERSION,
            content_version: protocol::CONTENT_VERSION,
            codec: self
                .clients
                .get(&player_id)
                .map_or(CodecId::Json, |client| client.codec),
            tick_rate: world_config.world.tick_rate,
            world: world_config.world.clone(),
        };
        self.send_to(player_id, &welcome, false);
        self.send_world_init(player_id);
        let leaderboard = ServerMessage::Leaderboard {
            entries: self.world.leaderboard().to_vec(),
        };
        self.send_to(player_id, &leaderboard, false);
    }

    fn join_info(&self, slot_id: SlotId) -> JoinInfo {
        JoinInfo {
            slot_id,
            reconnect_token: self
                .slots
                .get(&slot_id)
                .map(|slot| slot.reconnect_token.clone())
                .unwrap_or_default(),
        }
    }

    fn generate_token(&mut self, slot_id: SlotId) -> String {
        let a: u64 = self.rng.r#gen();
        let b: u64 = self.rng.r#gen();
        format!("{a:016x}{b:016x}-{}-{}", self.id.0, slot_id.0)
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
                encoded.push((player_id, self.encode_world_init(client.codec, &snapshot)));
            } else {
                let message = ServerMessage::Snapshot {
                    tick: snapshot.tick,
                    acked_input_seq: client.last_input_seq,
                    cells: snapshot.cells.clone(),
                    food_added: client.pending_food_added.clone(),
                    food_removed: client.pending_food_removed.clone(),
                    events: client.pending_events.clone(),
                };
                encoded.push((player_id, encode_outbound(client.codec, &message)));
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
            let codec = self
                .clients
                .get(&player_id)
                .map_or(CodecId::Json, |client| client.codec);
            let result = self.encode_world_init(codec, &snapshot);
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
        let codec = self
            .clients
            .get(&player_id)
            .map_or(CodecId::Json, |client| client.codec);
        let result = encode_outbound(
            codec,
            &ServerMessage::WorldInit {
                tick: snapshot.tick,
                cells: snapshot.cells,
                food: snapshot.food,
            },
        );
        self.queue_encoded(player_id, result, false);
    }

    fn encode_world_init(
        &self,
        codec: CodecId,
        snapshot: &cell::WorldSnapshot,
    ) -> Result<Outbound, protocol::CodecError> {
        encode_outbound(
            codec,
            &ServerMessage::WorldInit {
                tick: snapshot.tick,
                cells: snapshot.cells.clone(),
                food: snapshot.food.clone(),
            },
        )
    }

    fn send_to(&mut self, player_id: PlayerId, message: &ServerMessage, snapshot: bool) {
        let codec = self
            .clients
            .get(&player_id)
            .map_or(CodecId::Json, |client| client.codec);
        let result = encode_outbound(codec, message);
        self.queue_encoded(player_id, result, snapshot);
    }

    fn broadcast(&mut self, message: &ServerMessage, snapshot: bool) {
        let ids: Vec<PlayerId> = self.clients.keys().copied().collect();
        for player_id in ids {
            let codec = self
                .clients
                .get(&player_id)
                .map_or(CodecId::Json, |client| client.codec);
            let result = encode_outbound(codec, message);
            self.queue_encoded(player_id, result, snapshot);
        }
    }

    fn queue_encoded(
        &mut self,
        player_id: PlayerId,
        result: Result<Outbound, protocol::CodecError>,
        snapshot: bool,
    ) {
        let Some(client) = self.clients.get_mut(&player_id) else {
            return;
        };
        let outbound = match result {
            Ok(outbound) => outbound,
            Err(error) => {
                tracing::error!(room_id = %self.id, player_id = %player_id, %error, "encode failed");
                return;
            }
        };
        let bytes = outbound.len();
        match client.outbound.try_send(outbound) {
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

    fn release_all_slots(&mut self) {
        let bot_count = self
            .slots
            .values()
            .filter(|slot| matches!(slot.control, Control::Bot(_)))
            .count() as u64;
        if bot_count > 0 {
            self.metrics.sub_bots(bot_count);
        }
        self.slots.clear();
        self.tokens.clear();
        self.inputs.clear();
    }

    /// Test helper: number of bot-controlled slots.
    #[cfg(test)]
    fn bot_count(&self) -> usize {
        self.slots
            .values()
            .filter(|slot| matches!(slot.control, Control::Bot(_)))
            .count()
    }

    /// Test helper: whether slot is in human grace.
    #[cfg(test)]
    fn slot_in_grace(&self, slot_id: SlotId) -> bool {
        self.slots.get(&slot_id).is_some_and(|slot| {
            matches!(
                slot.control,
                Control::Human(HumanControl {
                    grace_until: Some(_),
                    ..
                })
            )
        })
    }
}

impl RoomLike for Room {
    fn id(&self) -> RoomId {
        self.id
    }

    fn drain_commands(&mut self) {
        Room::drain_commands(self);
    }

    fn tick(&mut self) {
        Room::tick(self);
    }

    fn is_closed(&self) -> bool {
        self.closed
    }
}

/// Extracts the owning room from a reconnect token.
///
/// Tokens have the form `{random}-{room_id}-{slot_id}`. The random prefix
/// carries the unguessable secret; the room id only routes the request.
#[must_use]
pub fn room_id_from_token(token: &str) -> Option<RoomId> {
    let mut parts = token.split('-');
    let _secret = parts.next()?;
    let room_id = parts.next()?.parse().ok()?;
    Some(RoomId(room_id))
}

/// Sends a wake-up to a worker when a command is queued.
pub fn wake(wake_tx: &Sender<WorkerJob>, room_id: RoomId) {
    let _ = wake_tx.try_send(WorkerJob::Wake(room_id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ServerConfig;
    use crate::metrics::Metrics;
    use std::time::Duration;

    fn test_room(queue_capacity: usize) -> (Room, mpsc::Sender<RoomCommand>, Arc<Metrics>) {
        test_room_with(
            {
                let mut config = ServerConfig::for_tests();
                config.outbound_queue_capacity = queue_capacity;
                config
            },
            RoomOptions::default(),
        )
    }

    fn test_room_with(
        config: ServerConfig,
        options: RoomOptions,
    ) -> (Room, mpsc::Sender<RoomCommand>, Arc<Metrics>) {
        let config = Arc::new(config);
        let metrics = Arc::new(Metrics::default());
        let (tx, rx) = mpsc::channel(config.inbound_queue_capacity);
        let room = Room::new_with_options(RoomId(1), config, Arc::clone(&metrics), 7, rx, options)
            .unwrap();
        (room, tx, metrics)
    }

    fn add_player(
        room: &mut Room,
        tx: &mpsc::Sender<RoomCommand>,
        player_id: u64,
        name: &str,
    ) -> (mpsc::Receiver<Outbound>, JoinInfo) {
        add_player_with_token(room, tx, player_id, name, None).expect("join succeeds")
    }

    fn add_player_with_token(
        room: &mut Room,
        tx: &mpsc::Sender<RoomCommand>,
        player_id: u64,
        name: &str,
        reconnect_token: Option<String>,
    ) -> Result<(mpsc::Receiver<Outbound>, JoinInfo), JoinError> {
        let (outbound_tx, outbound_rx) = mpsc::channel(64);
        let (reply_tx, mut reply_rx) = oneshot::channel();
        tx.try_send(RoomCommand::AddPlayer {
            player_id: PlayerId(player_id),
            name: name.to_owned(),
            color: Color::new(1, 2, 3),
            codec: CodecId::Json,
            reconnect_token,
            outbound: outbound_tx,
            reply: reply_tx,
        })
        .unwrap();
        room.drain_commands();
        let result = reply_rx.try_recv().expect("join reply");
        result.map(|info| (outbound_rx, info))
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

    fn disconnect(room: &mut Room, tx: &mpsc::Sender<RoomCommand>, player_id: u64) {
        tx.try_send(RoomCommand::DisconnectPlayer {
            player_id: PlayerId(player_id),
        })
        .unwrap();
        room.drain_commands();
    }

    fn expire_grace(room: &mut Room, slot_id: SlotId) {
        if let Some(slot) = room.slots.get_mut(&slot_id) {
            if let Control::Human(human) = &mut slot.control {
                human.grace_until = Some(Instant::now() - Duration::from_millis(1));
            }
        }
        room.apply_grace_and_token_expirations();
    }

    fn cell_for_slot(world: &World, slot_id: SlotId) -> Option<&protocol::CellState> {
        world
            .slot(slot_id)
            .and_then(|slot| slot.state().alive_cell())
            .and_then(|cell_id| world.cell(cell_id))
    }

    fn fill_bots(room: &mut Room) {
        room.bot_fill_due = Some(Instant::now());
        room.maybe_fill_bots();
    }

    #[test]
    fn reconnect_tokens_route_back_to_their_room() {
        let (mut room, tx, _metrics) = test_room(64);
        let (_outbound, info) = add_player(&mut room, &tx, 1, "human");
        assert_eq!(room_id_from_token(&info.reconnect_token), Some(RoomId(1)));
        assert_eq!(room_id_from_token("garbage"), None);
        assert_eq!(room_id_from_token("secret-not-a-room-slot"), None);
    }

    #[test]
    fn adds_player_and_emits_welcome_world_init_and_leaderboard() {
        let (mut room, tx, _metrics) = test_room(64);
        let (mut outbound, info) = add_player(&mut room, &tx, 1, "player-1");
        let messages = drain_outbound(&mut outbound);

        assert_eq!(messages.len(), 3);
        assert!(messages[0].contains("\"Welcome\""));
        assert!(messages[1].contains("\"WorldInit\""));
        assert!(messages[2].contains("\"Leaderboard\""));
        assert_eq!(room.clients.len(), 1);
        let cell = cell_for_slot(&room.world, info.slot_id).expect("cell exists");
        assert!(cell.alive);
        assert_eq!(room.world.leaderboard().len(), 1);
    }

    #[test]
    fn ignores_stale_input_sequences_and_acks_latest() {
        let (mut room, tx, _metrics) = test_room(64);
        let (mut outbound, _info) = add_player(&mut room, &tx, 1, "player-1");
        drain_outbound(&mut outbound);

        tx.try_send(RoomCommand::Input {
            player_id: PlayerId(1),
            seq: 5,
            move_dir: Vec2::new(1.0, 0.0),
        })
        .unwrap();
        tx.try_send(RoomCommand::Input {
            player_id: PlayerId(1),
            seq: 4,
            move_dir: Vec2::new(-1.0, 0.0),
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
    fn input_from_disconnected_controller_is_ignored() {
        let (mut room, tx, _metrics) = test_room(64);
        let (_outbound, info) = add_player(&mut room, &tx, 1, "player-1");
        disconnect(&mut room, &tx, 1);
        expire_grace(&mut room, info.slot_id);

        tx.try_send(RoomCommand::Input {
            player_id: PlayerId(1),
            seq: 1,
            move_dir: Vec2::new(1.0, 0.0),
        })
        .unwrap();
        room.drain_commands();
        assert!(room.inputs.is_empty());
        assert!(!room.clients.contains_key(&PlayerId(1)));
    }

    #[test]
    fn slow_client_is_recovered_with_keyframe() {
        let (mut room, tx, metrics) = test_room(1);
        let (mut outbound, _info) = add_player(&mut room, &tx, 1, "player-1");
        drain_outbound(&mut outbound);

        let (filler_tx, filler_rx) = mpsc::channel(1);
        filler_tx
            .try_send(Outbound::Text(Arc::from("filler")))
            .unwrap();
        room.clients.get_mut(&PlayerId(1)).unwrap().outbound = filler_tx;

        room.tick();
        assert!(room.clients.get(&PlayerId(1)).unwrap().needs_keyframe);
        assert!(
            metrics
                .render()
                .contains("cellgame_snapshots_dropped_total 1")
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
        room.empty_since = Some(Instant::now() - Duration::from_secs(1));
        room.tick();
        assert!(room.is_closed());
    }

    #[test]
    fn bot_only_room_closes_after_idle_timeout() {
        let (mut room, _tx, metrics) = test_room_with(
            {
                let mut config = ServerConfig::for_tests();
                config.bot_fill_target = 2;
                config.idle_timeout = Duration::from_millis(1);
                config
            },
            RoomOptions::default(),
        );
        fill_bots(&mut room);
        room.empty_since = Some(Instant::now() - Duration::from_secs(1));
        room.tick();

        assert!(room.is_closed());
        assert!(metrics.render().contains("cellgame_active_bots 0"));
    }

    #[test]
    fn bot_fill_populates_slots_and_metrics() {
        let (mut room, _tx, metrics) = test_room_with(
            {
                let mut config = ServerConfig::for_tests();
                config.bot_fill_target = 3;
                config
            },
            RoomOptions::default(),
        );
        fill_bots(&mut room);

        assert_eq!(room.bot_count(), 3);
        assert_eq!(room.world.slot_count(), 3);
        assert!(metrics.render().contains("cellgame_active_bots 3"));
    }

    #[test]
    fn room_applies_bot_difficulty_override_and_latency() {
        let mut config = ServerConfig::for_tests();
        config.bot_fill_target = 1;
        config.bot_input_latency_ms = 100;
        let (mut room, _tx, _metrics) = test_room_with(
            config,
            RoomOptions {
                bot_difficulty: Some(BotDifficulty::Expert),
                ..RoomOptions::default()
            },
        );
        fill_bots(&mut room);
        let bot = room.slots.values().find_map(|slot| {
            if let Control::Bot(bot) = &slot.control {
                Some(bot)
            } else {
                None
            }
        });
        let bot = bot.expect("bot slot");
        assert_eq!(bot.brain.difficulty(), bot::Difficulty::expert());
        assert_eq!(bot.brain.latency().input_delay_ticks, 3);
    }

    #[test]
    fn human_join_takes_over_bot_slot_and_preserves_cell() {
        let (mut room, tx, metrics) = test_room_with(
            {
                let mut config = ServerConfig::for_tests();
                config.bot_fill_target = 2;
                config
            },
            RoomOptions::default(),
        );
        fill_bots(&mut room);
        let bot_slot = room.first_bot_slot().expect("bot slot");
        let cell_id = cell_for_slot(&room.world, bot_slot).expect("bot cell").id;

        let (_outbound, info) = add_player(&mut room, &tx, 1, "human");

        assert_eq!(info.slot_id, bot_slot);
        assert_eq!(room.bot_count(), 1);
        assert_eq!(cell_for_slot(&room.world, bot_slot).unwrap().id, cell_id);
        assert_eq!(room.world.slot(bot_slot).unwrap().name(), "human");
        assert!(metrics.render().contains("cellgame_takeover_total 1"));
    }

    #[test]
    fn disconnect_enters_grace_then_becomes_bot_controlled() {
        let (mut room, tx, metrics) = test_room(64);
        let (_outbound, info) = add_player(&mut room, &tx, 1, "human");
        let cell_id = cell_for_slot(&room.world, info.slot_id).unwrap().id;

        disconnect(&mut room, &tx, 1);
        assert!(room.slot_in_grace(info.slot_id));
        assert_eq!(room.bot_count(), 0);

        expire_grace(&mut room, info.slot_id);
        assert_eq!(room.bot_count(), 1);
        assert!(!room.slot_in_grace(info.slot_id));
        assert_eq!(
            cell_for_slot(&room.world, info.slot_id).unwrap().id,
            cell_id
        );
        assert!(metrics.render().contains("cellgame_active_bots 1"));
        assert!(metrics.render().contains("cellgame_takeover_total 1"));
    }

    #[test]
    fn reconnect_during_grace_resumes_same_slot() {
        let (mut room, tx, metrics) = test_room(64);
        let (_outbound, info) = add_player(&mut room, &tx, 1, "human");
        let token = info.reconnect_token.clone();

        disconnect(&mut room, &tx, 1);
        assert!(room.slot_in_grace(info.slot_id));

        let (_outbound, resumed) =
            add_player_with_token(&mut room, &tx, 2, "human", Some(token.clone()))
                .expect("reconnect succeeds");

        assert_eq!(resumed.slot_id, info.slot_id);
        assert_ne!(resumed.reconnect_token, token);
        assert!(!room.slot_in_grace(info.slot_id));
        assert_eq!(room.bot_count(), 0);
        assert!(metrics.render().contains("cellgame_reconnect_total 1"));
        assert!(!room.tokens.contains_key(&token));
    }

    #[test]
    fn reconnect_after_grace_takes_over_bot_controlled_cell() {
        let (mut room, tx, metrics) = test_room(64);
        let (_outbound, info) = add_player(&mut room, &tx, 1, "human");
        let token = info.reconnect_token.clone();
        let cell_id = cell_for_slot(&room.world, info.slot_id).unwrap().id;

        disconnect(&mut room, &tx, 1);
        expire_grace(&mut room, info.slot_id);
        assert_eq!(room.bot_count(), 1);

        let (_outbound, resumed) = add_player_with_token(&mut room, &tx, 2, "human", Some(token))
            .expect("late reconnect succeeds");

        assert_eq!(resumed.slot_id, info.slot_id);
        assert_eq!(room.bot_count(), 0);
        assert_eq!(
            cell_for_slot(&room.world, info.slot_id).unwrap().id,
            cell_id
        );
        assert!(metrics.render().contains("cellgame_reconnect_total 1"));
        assert!(metrics.render().contains("cellgame_takeover_total 2"));
    }

    #[test]
    fn invalid_reconnect_token_is_rejected() {
        let (mut room, tx, _metrics) = test_room(64);
        let error = add_player_with_token(&mut room, &tx, 1, "human", Some("bad-token".to_owned()))
            .expect_err("reconnect should fail");
        assert_eq!(error, JoinError::ReconnectInvalid);
        assert!(room.clients.is_empty());
    }

    #[test]
    fn human_only_room_never_creates_or_retains_bots() {
        let (mut room, tx, _metrics) = test_room_with(
            {
                let mut config = ServerConfig::for_tests();
                config.bot_fill_target = 3;
                config
            },
            RoomOptions {
                human_only: true,
                ..RoomOptions::default()
            },
        );
        fill_bots(&mut room);
        assert_eq!(room.bot_count(), 0);
        assert_eq!(room.world.slot_count(), 0);

        let (_outbound, info) = add_player(&mut room, &tx, 1, "human");
        disconnect(&mut room, &tx, 1);
        assert!(room.slot_in_grace(info.slot_id));
        expire_grace(&mut room, info.slot_id);

        assert_eq!(room.bot_count(), 0);
        assert_eq!(room.world.slot_count(), 0);
        assert!(room.slots.is_empty());
        assert!(room.tokens.is_empty());
    }

    #[test]
    fn repeated_join_leave_cycles_do_not_leak_slots_or_tokens() {
        let (mut room, tx, _metrics) = test_room(64);
        let mut next_player = 1_u64;
        for _ in 0..100 {
            let (_outbound, info) = add_player(&mut room, &tx, next_player, "cycler");
            next_player += 1;
            disconnect(&mut room, &tx, next_player - 1);
            expire_grace(&mut room, info.slot_id);
            assert_eq!(room.bot_count(), 1);
            assert_eq!(room.world.slot_count(), 1);
            assert_eq!(room.slots.len(), 1);
            assert_eq!(room.tokens.len(), 1);
            assert!(room.clients.is_empty());
            assert!(room.inputs.is_empty());
        }

        let (_outbound, info) = add_player(&mut room, &tx, next_player, "last");
        assert_eq!(info.slot_id, SlotId(1));
        assert_eq!(room.bot_count(), 0);
        assert_eq!(room.slots.len(), 1);
        assert_eq!(room.tokens.len(), 1);
        assert_eq!(room.clients.len(), 1);
    }
}
