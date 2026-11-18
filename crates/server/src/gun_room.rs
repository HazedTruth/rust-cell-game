//! Authoritative GunLvlUp room and its command processing.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use bot::{BotController, GunBotController};
use gunlvlup::{TankInput, World};
use protocol::{
    BotDifficulty, BulletId, CodecId, Color, ErrorCode, GameKind, GunBulletState, GunEvent,
    GunPolygonState, GunRequest, GunTankState, PlayerId, PolygonId, RoomId, ServerMessage, SlotId,
    Tick, Vec2,
};
use rand::{Rng, SeedableRng, rngs::StdRng};
use tokio::sync::mpsc;

use crate::config::ServerConfig;
use crate::metrics::Metrics;
use crate::room::{
    JoinError, JoinInfo, Outbound, RoomCommand, RoomLike, RoomOptions, encode_outbound,
};

const MAX_PENDING_EVENTS: usize = 4_096;

#[derive(Debug, Clone)]
struct HumanControl {
    player_id: PlayerId,
    grace_until: Option<Instant>,
}

#[derive(Debug, Clone)]
struct BotControl {
    controller: GunBotController,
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
    known_tanks: BTreeMap<SlotId, GunTankState>,
    known_bullets: BTreeMap<BulletId, GunBulletState>,
    known_polygons: BTreeMap<PolygonId, GunPolygonState>,
    pending_events: Vec<GunEvent>,
}

/// One authoritative GunLvlUp room. All state is owned by a worker thread.
pub struct GunRoom {
    id: RoomId,
    options: RoomOptions,
    bot_difficulty: BotDifficulty,
    bot_latency: bot::Latency,
    config: Arc<ServerConfig>,
    metrics: Arc<Metrics>,
    rng: StdRng,
    world: World,
    slots: BTreeMap<SlotId, SlotController>,
    clients: BTreeMap<PlayerId, Client>,
    tokens: HashMap<String, SlotId>,
    last_snapshot_tick: Tick,
    last_keyframe_tick: Tick,
    last_leaderboard_tick: Tick,
    empty_since: Option<Instant>,
    created_at: Instant,
    bot_fill_due: Option<Instant>,
    inbound: mpsc::Receiver<RoomCommand>,
    closed: bool,
}

impl GunRoom {
    /// Creates a GunLvlUp room with its inbound command queue.
    pub fn new(
        id: RoomId,
        config: Arc<ServerConfig>,
        metrics: Arc<Metrics>,
        seed: u64,
        inbound: mpsc::Receiver<RoomCommand>,
    ) -> Result<Self, gunlvlup::ConfigError> {
        Self::new_with_options(id, config, metrics, seed, inbound, RoomOptions::default())
    }

    /// Creates a GunLvlUp room with explicit creation options.
    pub fn new_with_options(
        id: RoomId,
        config: Arc<ServerConfig>,
        metrics: Arc<Metrics>,
        seed: u64,
        inbound: mpsc::Receiver<RoomCommand>,
        options: RoomOptions,
    ) -> Result<Self, gunlvlup::ConfigError> {
        let world = World::new(config.gun.clone(), seed)?;
        let bot_difficulty = options.bot_difficulty.unwrap_or(config.bot_difficulty);
        let bot_latency = config.gun_bot_latency();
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
            rng: StdRng::seed_from_u64(seed ^ 0x6775_6e6c_766c_7570),
            world,
            slots: BTreeMap::new(),
            clients: BTreeMap::new(),
            tokens: HashMap::new(),
            last_snapshot_tick: Tick(0),
            last_keyframe_tick: Tick(0),
            last_leaderboard_tick: Tick(0),
            empty_since: Some(now),
            created_at: now,
            bot_fill_due,
            inbound,
            closed: false,
        })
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
                self.handle_input(player_id, seq, move_dir, 0.0, false);
            }
            RoomCommand::Gun { player_id, request } => match request {
                GunRequest::Input {
                    seq,
                    move_dir,
                    aim,
                    firing,
                } => self.handle_input(player_id, seq, move_dir, aim, firing),
                GunRequest::UpgradeStat { stat } => {
                    if let Some(slot_id) = self.active_human_slot(player_id) {
                        self.world.upgrade_stat(slot_id, stat);
                    }
                }
                GunRequest::ChooseClass { class } => {
                    if let Some(slot_id) = self.active_human_slot(player_id) {
                        self.world.choose_class(slot_id, class);
                    }
                }
                GunRequest::Respawn => self.handle_respawn(player_id),
            },
            RoomCommand::Respawn { player_id } => self.handle_respawn(player_id),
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
            RoomCommand::DisconnectPlayer { player_id } => {
                self.disconnect_player(player_id);
            }
        }
    }

    fn handle_input(
        &mut self,
        player_id: PlayerId,
        seq: u32,
        move_dir: Vec2,
        aim: f32,
        firing: bool,
    ) {
        let Some(slot_id) = self.active_human_slot(player_id) else {
            return;
        };
        let Some(client) = self.clients.get_mut(&player_id) else {
            return;
        };
        if seq <= client.last_input_seq {
            return;
        }
        client.last_input_seq = seq;
        self.world.set_input(
            slot_id,
            TankInput {
                move_dir: sanitize_direction(move_dir),
                aim: sanitize_aim(aim),
                firing,
            },
        );
    }

    fn handle_respawn(&mut self, player_id: PlayerId) {
        let Some(slot_id) = self.active_human_slot(player_id) else {
            return;
        };
        let was_alive = self.world.tank(slot_id).is_some_and(|tank| tank.alive);
        self.world.respawn(slot_id);
        let tank = self.world.tank(slot_id);
        if let Some(tank) = tank.filter(|tank| tank.alive) {
            if let Some(client) = self.clients.get_mut(&player_id) {
                client.dead = false;
            }
            if !was_alive {
                self.send_to(player_id, &ServerMessage::GunRespawned { tank }, false);
            }
        } else if !was_alive {
            let message = ServerMessage::Error {
                code: ErrorCode::InvalidMessage,
                message: "respawn is not available yet".to_owned(),
            };
            self.send_to(player_id, &message, false);
        }
    }

    fn active_human_slot(&self, player_id: PlayerId) -> Option<SlotId> {
        let client = self.clients.get(&player_id)?;
        let slot = self.slots.get(&client.slot_id)?;
        match &slot.control {
            Control::Human(human)
                if human.player_id == player_id && human.grace_until.is_none() =>
            {
                Some(client.slot_id)
            }
            _ => None,
        }
    }

    fn next_free_slot(&self) -> Option<SlotId> {
        (1..=u32::from(self.config.gun.world.max_players))
            .map(SlotId)
            .find(|slot_id| !self.slots.contains_key(slot_id))
    }

    fn first_bot_slot(&self) -> Option<SlotId> {
        self.slots
            .iter()
            .find(|(_, slot)| matches!(slot.control, Control::Bot(_)))
            .map(|(&slot_id, _)| slot_id)
    }

    fn join_player(
        &mut self,
        player_id: PlayerId,
        name: String,
        color: Color,
        codec: CodecId,
        outbound: mpsc::Sender<Outbound>,
    ) -> Result<JoinInfo, JoinError> {
        let takeover = if self.options.human_only {
            None
        } else {
            self.first_bot_slot()
        };
        let slot_id = if let Some(slot_id) = takeover {
            self.world.remove_player(slot_id);
            self.world.add_player(slot_id, name, color);
            self.takeover_bot_slot(slot_id, player_id);
            self.metrics.record_takeover();
            tracing::debug!(room_id = %self.id, %player_id, %slot_id, "human took over gun bot slot");
            slot_id
        } else {
            let Some(slot_id) = self.next_free_slot() else {
                return Err(JoinError::Full);
            };
            self.world.add_player(slot_id, name, color);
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
        _name: String,
        _color: Color,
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

        self.attach_client(player_id, slot_id, codec, outbound);
        self.after_player_attached(player_id, slot_id);
        self.metrics.record_reconnect();
        tracing::debug!(room_id = %self.id, %player_id, %slot_id, "human reconnected");
        Ok(self.join_info(slot_id))
    }

    fn takeover_bot_slot(&mut self, slot_id: SlotId, player_id: PlayerId) {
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
                known_tanks: BTreeMap::new(),
                known_bullets: BTreeMap::new(),
                known_polygons: BTreeMap::new(),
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

        let codec = self
            .clients
            .get(&player_id)
            .map_or(CodecId::Json, |client| client.codec);
        let gun = &self.config.gun.world;
        let world = protocol::WorldConfig {
            bounds_min: gun.bounds_min,
            bounds_max: gun.bounds_max,
            tick_rate: gun.tick_rate,
            snapshot_rate: gun.snapshot_rate,
            food_target: gun.polygon_target,
            max_players: gun.max_players,
            starting_mass: 10.0,
            max_mass: 10_000.0,
            respawn_delay_ticks: gun.respawn_delay_ticks,
        };
        let welcome = ServerMessage::Welcome {
            player_id,
            room_id: self.id,
            slot_id,
            reconnect_token: Some(self.join_info(slot_id).reconnect_token),
            game: GameKind::GunLvlUp,
            protocol_version: protocol::PROTOCOL_VERSION,
            content_version: protocol::CONTENT_VERSION,
            codec,
            tick_rate: gun.tick_rate,
            world,
        };
        self.send_to(player_id, &welcome, false);
        self.send_world_init(player_id);
        self.send_leaderboard_to(player_id);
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

    fn disconnect_player(&mut self, player_id: PlayerId) {
        let Some(client) = self.clients.remove(&player_id) else {
            return;
        };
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
            tracing::debug!(room_id = %self.id, %slot_id, "grace expired; human-only slot released");
            return;
        }
        self.convert_grace_slot_to_bot(slot_id, now);
    }

    fn convert_grace_slot_to_bot(&mut self, slot_id: SlotId, now: Instant) {
        let controller = self.new_bot_controller();
        let Some(slot) = self.slots.get_mut(&slot_id) else {
            return;
        };
        slot.control = Control::Bot(BotControl { controller });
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
                .min(usize::from(self.config.gun.world.max_players))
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
            .min(usize::from(self.config.gun.world.max_players));
        let mut added = 0_u64;
        while self.slots.len() < target {
            let Some(slot_id) = self.next_free_slot() else {
                break;
            };
            let name = format!("Bot {}", slot_id.0);
            let color = Color::new(120, 180, 220);
            self.world.add_player(slot_id, name, color);
            let controller = self.new_bot_controller();
            let token = self.generate_token(slot_id);
            self.tokens.insert(token.clone(), slot_id);
            self.slots.insert(
                slot_id,
                SlotController {
                    control: Control::Bot(BotControl { controller }),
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

    fn new_bot_controller(&mut self) -> GunBotController {
        GunBotController::with_latency(
            self.bot_difficulty,
            self.rng.r#gen(),
            self.bot_latency,
            self.config.gun.world.tick_rate,
        )
    }

    fn run_bots(&mut self) {
        let slot_ids: Vec<SlotId> = self.slots.keys().copied().collect();
        let radius = self.config.gun.world.aoi_radius;
        for slot_id in slot_ids {
            let is_bot = self
                .slots
                .get(&slot_id)
                .is_some_and(|slot| matches!(slot.control, Control::Bot(_)));
            if !is_bot {
                continue;
            }
            let view = self.world.bot_view(slot_id, radius);
            let intent = match self.slots.get_mut(&slot_id) {
                Some(slot) => match &mut slot.control {
                    Control::Bot(bot) => bot.controller.tick(&view),
                    Control::Human(_) => continue,
                },
                None => continue,
            };
            self.world.set_input(
                slot_id,
                TankInput {
                    move_dir: sanitize_direction(intent.move_dir),
                    aim: sanitize_aim(intent.aim),
                    firing: intent.firing,
                },
            );
            if let Some(stat) = intent.upgrade {
                self.world.upgrade_stat(slot_id, stat);
            }
            if let Some(class) = intent.class {
                self.world.choose_class(slot_id, class);
            }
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
            self.world.respawn(slot_id);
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

    fn send_death_notifications(&mut self, events: &[GunEvent]) {
        let mut deaths = Vec::new();
        let mut revived = Vec::new();
        for (&player_id, client) in &self.clients {
            let Some(tank) = self.world.tank(client.slot_id) else {
                continue;
            };
            if tank.alive {
                if client.dead {
                    revived.push((player_id, tank));
                }
            } else if !client.dead {
                let killer_name = events.iter().find_map(|event| match event {
                    GunEvent::TankKilled {
                        killer_slot,
                        victim_slot,
                        ..
                    } if *victim_slot == client.slot_id => {
                        self.world.tank(*killer_slot).map(|tank| tank.name)
                    }
                    _ => None,
                });
                deaths.push((player_id, killer_name));
            }
        }

        for (player_id, tank) in revived {
            if let Some(client) = self.clients.get_mut(&player_id) {
                client.dead = false;
            }
            self.send_to(player_id, &ServerMessage::GunRespawned { tank }, false);
        }
        let respawn_available_at = Tick(
            self.world
                .tick()
                .0
                .saturating_add(u64::from(self.config.gun.world.respawn_delay_ticks)),
        );
        for (player_id, killer_name) in deaths {
            if let Some(client) = self.clients.get_mut(&player_id) {
                client.dead = true;
            }
            self.send_to(
                player_id,
                &ServerMessage::GunDied {
                    killer_name,
                    respawn_available_at,
                },
                false,
            );
        }
    }

    fn queue_events(&mut self, events: Vec<GunEvent>) {
        if events.is_empty() {
            return;
        }
        for client in self.clients.values_mut() {
            client.pending_events.extend(events.iter().cloned());
            if client.pending_events.len() > MAX_PENDING_EVENTS {
                client.pending_events.clear();
                client.needs_keyframe = true;
            }
        }
    }

    fn maybe_send_leaderboard(&mut self) {
        let tick = self.world.tick();
        let interval = u64::from(self.config.gun.world.tick_rate).max(1);
        if tick.0.saturating_sub(self.last_leaderboard_tick.0) < interval {
            return;
        }
        self.last_leaderboard_tick = tick;
        self.broadcast(
            &ServerMessage::GunLeaderboard {
                entries: self.world.leaderboard(),
            },
            false,
        );
    }

    fn send_leaderboard_to(&mut self, player_id: PlayerId) {
        self.send_to(
            player_id,
            &ServerMessage::GunLeaderboard {
                entries: self.world.leaderboard(),
            },
            false,
        );
    }

    fn maybe_send_snapshots(&mut self) {
        let tick = self.world.tick();
        let snapshot_interval = (u64::from(self.config.gun.world.tick_rate)
            / u64::from(self.config.gun.world.snapshot_rate.max(1)))
        .max(1);
        let snapshot_due = tick.0.saturating_sub(self.last_snapshot_tick.0) >= snapshot_interval;
        let keyframe_interval =
            u64::from(self.config.gun.world.tick_rate) * self.config.keyframe_interval.as_secs();
        let global_keyframe_due =
            snapshot_due && tick.0.saturating_sub(self.last_keyframe_tick.0) >= keyframe_interval;

        if snapshot_due {
            let ids: Vec<PlayerId> = self.clients.keys().copied().collect();
            for player_id in ids {
                let needs_keyframe = self
                    .clients
                    .get(&player_id)
                    .is_some_and(|client| client.needs_keyframe);
                if global_keyframe_due || needs_keyframe {
                    self.send_world_init(player_id);
                } else {
                    self.send_snapshot(player_id);
                }
            }
            self.last_snapshot_tick = tick;
            if global_keyframe_due {
                self.last_keyframe_tick = tick;
            }
        } else {
            let ids: Vec<PlayerId> = self
                .clients
                .iter()
                .filter(|(_, client)| client.needs_keyframe)
                .map(|(&player_id, _)| player_id)
                .collect();
            for player_id in ids {
                self.send_world_init(player_id);
            }
        }
    }

    fn visible_world(
        &self,
        slot_id: SlotId,
    ) -> (Vec<GunTankState>, Vec<GunBulletState>, Vec<GunPolygonState>) {
        let center = self.world.tank(slot_id).map_or(Vec2::ZERO, |tank| tank.pos);
        let radius = self.config.gun.world.aoi_radius.max(0.0);
        let radius_squared = radius * radius;
        let tanks = self
            .world
            .tanks()
            .into_iter()
            .filter(|tank| {
                tank.slot_id == slot_id || distance_squared(center, tank.pos) <= radius_squared
            })
            .collect();
        let bullets = self
            .world
            .bullets()
            .into_iter()
            .filter(|bullet| distance_squared(center, bullet.pos) <= radius_squared)
            .collect();
        let polygons = self
            .world
            .polygons()
            .into_iter()
            .filter(|polygon| distance_squared(center, polygon.pos) <= radius_squared)
            .collect();
        (tanks, bullets, polygons)
    }

    fn send_snapshot(&mut self, player_id: PlayerId) {
        let Some(slot_id) = self.clients.get(&player_id).map(|client| client.slot_id) else {
            return;
        };
        let tick = self.world.tick();
        let (tanks, bullets, polygons) = self.visible_world(slot_id);
        let current_tanks = tanks
            .into_iter()
            .map(|tank| (tank.slot_id, tank))
            .collect::<BTreeMap<_, _>>();
        let current_bullets = bullets
            .into_iter()
            .map(|bullet| (bullet.id, bullet))
            .collect::<BTreeMap<_, _>>();
        let current_polygons = polygons
            .into_iter()
            .map(|polygon| (polygon.id, polygon))
            .collect::<BTreeMap<_, _>>();

        let Some(client) = self.clients.get_mut(&player_id) else {
            return;
        };
        let mut tanks_added = Vec::new();
        let mut tanks_updated = Vec::new();
        let mut tanks_removed = Vec::new();
        diff_map(
            &mut client.known_tanks,
            current_tanks,
            &mut tanks_added,
            &mut tanks_updated,
            &mut tanks_removed,
        );
        let mut bullets_added = Vec::new();
        let mut bullets_updated = Vec::new();
        let mut bullets_removed = Vec::new();
        diff_map(
            &mut client.known_bullets,
            current_bullets,
            &mut bullets_added,
            &mut bullets_updated,
            &mut bullets_removed,
        );
        let mut polygons_added = Vec::new();
        let mut polygons_updated = Vec::new();
        let mut polygons_removed = Vec::new();
        diff_map(
            &mut client.known_polygons,
            current_polygons,
            &mut polygons_added,
            &mut polygons_updated,
            &mut polygons_removed,
        );
        let acked_input_seq = client.last_input_seq;
        let events = std::mem::take(&mut client.pending_events);
        let codec = client.codec;

        let message = ServerMessage::GunSnapshot {
            tick,
            acked_input_seq,
            tanks_added,
            tanks_updated,
            tanks_removed,
            bullets_added,
            bullets_updated,
            bullets_removed,
            polygons_added,
            polygons_updated,
            polygons_removed,
            events,
        };
        let result = encode_outbound(codec, &message);
        self.queue_encoded(player_id, result, true);
    }

    fn send_world_init(&mut self, player_id: PlayerId) {
        let tick = self.world.tick();
        let config = self.config.gun.world.clone();
        let tanks = self.world.tanks();
        let bullets = self.world.bullets();
        let polygons = self.world.polygons();
        let known_tanks = tanks
            .iter()
            .cloned()
            .map(|tank| (tank.slot_id, tank))
            .collect();
        let known_bullets = bullets
            .iter()
            .cloned()
            .map(|bullet| (bullet.id, bullet))
            .collect();
        let known_polygons = polygons
            .iter()
            .cloned()
            .map(|polygon| (polygon.id, polygon))
            .collect();
        let message = ServerMessage::GunWorldInit {
            tick,
            config,
            tanks,
            bullets,
            polygons,
        };
        let Some(client) = self.clients.get_mut(&player_id) else {
            return;
        };
        client.known_tanks = known_tanks;
        client.known_bullets = known_bullets;
        client.known_polygons = known_polygons;
        client.pending_events.clear();
        client.needs_keyframe = false;
        let codec = client.codec;
        let result = encode_outbound(codec, &message);
        self.queue_encoded(player_id, result, false);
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
    }
}

impl RoomLike for GunRoom {
    fn id(&self) -> RoomId {
        self.id
    }

    fn drain_commands(&mut self) {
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

    fn tick(&mut self) {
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

        self.world.tick_world();
        self.auto_respawn_bots();
        let events = self.world.take_events();
        self.send_death_notifications(&events);
        self.queue_events(events);
        self.maybe_send_leaderboard();
        self.maybe_send_snapshots();
    }

    fn is_closed(&self) -> bool {
        self.closed
    }
}

fn diff_map<K, V>(
    known: &mut BTreeMap<K, V>,
    current: BTreeMap<K, V>,
    added: &mut Vec<V>,
    updated: &mut Vec<V>,
    removed: &mut Vec<K>,
) where
    K: Ord + Copy,
    V: PartialEq + Clone,
{
    let removed_keys = known
        .keys()
        .filter(|key| !current.contains_key(key))
        .copied()
        .collect::<Vec<_>>();
    for key in removed_keys {
        known.remove(&key);
        removed.push(key);
    }
    for (key, value) in current {
        match known.get(&key) {
            None => {
                added.push(value.clone());
                known.insert(key, value);
            }
            Some(previous) if *previous != value => {
                updated.push(value.clone());
                known.insert(key, value);
            }
            Some(_) => {}
        }
    }
}

fn distance_squared(left: Vec2, right: Vec2) -> f32 {
    let delta = right - left;
    delta.length_squared()
}

fn sanitize_direction(direction: Vec2) -> Vec2 {
    if !direction.is_finite() {
        return Vec2::ZERO;
    }
    let clamped = direction.clamp(Vec2::new(-1.0, -1.0), Vec2::new(1.0, 1.0));
    if clamped.length_squared() > 1.0 {
        clamped.normalized_or_zero()
    } else {
        clamped
    }
}

fn sanitize_aim(aim: f32) -> f32 {
    if aim.is_finite() { aim } else { 0.0 }
}
