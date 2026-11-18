//! WebSocket transport and protocol dispatch.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use ewebsock::{Options, WsEvent, WsMessage, WsReceiver, WsSender};
use gunlvlup::content::{CLASS_FIGHTER, CLASS_SNIPER, CLASS_TWIN};
use protocol::{
    BinaryCodec, BotDifficulty, CONTENT_VERSION, ClientCodec, ClientMessage, CodecId, FrameKind,
    GameKind, GunRequest, GunStat, JoinRequest, JsonCodec, LobbyRequest, LobbyStateData,
    LobbySummary, PROTOCOL_VERSION, PlayerId, RoomId, ServerMessage, SlotId, Tick, WorldConfig,
};

use crate::GameSelection;
use crate::gun::GunNetWorld;
use crate::netcode::{NetWorld, Predictor};
use crate::profile::PlayerProfile;
use crate::{AppState, ClientSet};

/// Estimated or confirmed server connection details.
#[derive(Debug, Clone, Resource)]
pub struct Session {
    /// Assigned player identity.
    pub player_id: Option<PlayerId>,
    /// Joined room.
    pub room_id: Option<RoomId>,
    /// Assigned slot.
    pub slot_id: Option<SlotId>,
    /// World configuration from `Welcome`.
    pub world: Option<WorldConfig>,
    /// Game type of the current room.
    pub game: Option<GameKind>,
    /// Negotiated codec.
    pub codec: CodecId,
    /// WebSocket frame kind produced by the negotiated codec.
    pub frame_kind: FrameKind,
    /// Authoritative tick rate.
    pub tick_rate: u16,
    /// Token for resuming this slot after a disconnect.
    pub reconnect_token: Option<String>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            player_id: None,
            room_id: None,
            slot_id: None,
            world: None,
            game: None,
            codec: CodecId::Postcard,
            frame_kind: FrameKind::Binary,
            tick_rate: 0,
            reconnect_token: None,
        }
    }
}

/// What the connection should do as soon as the WebSocket opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Resource)]
pub enum ConnectionIntent {
    /// Join the best available room immediately.
    #[default]
    QuickJoin,
    /// Open the lobby browser.
    Lobby,
}

/// Lobby browser and roster state.
#[derive(Debug, Clone, Resource)]
pub struct LobbyData {
    /// Public lobbies from the latest list.
    pub lobbies: Vec<LobbySummary>,
    /// Current lobby, if the player joined one.
    pub current: Option<LobbyStateData>,
    /// Selected lobby index in the browser.
    pub selected: usize,
    /// Invite-code entry buffer.
    pub code_input: String,
    /// Whether the browser is capturing an invite code.
    pub entering_code: bool,
    /// Whether a newly created lobby disables bots.
    pub human_only: bool,
    /// Capacity for newly created lobbies.
    pub max_players: u16,
    /// Bot preset for newly created lobbies.
    pub bot_difficulty: BotDifficulty,
}

impl Default for LobbyData {
    fn default() -> Self {
        Self {
            lobbies: Vec::new(),
            current: None,
            selected: 0,
            code_input: String::new(),
            entering_code: false,
            human_only: false,
            max_players: 8,
            bot_difficulty: BotDifficulty::Normal,
        }
    }
}

/// Human-readable connection state shown by the UI.
#[derive(Debug, Clone, Resource)]
pub struct ConnectionStatus {
    /// Text shown in menus and the HUD.
    pub text: String,
    /// Whether the latest message indicates a failure.
    pub is_error: bool,
}

impl Default for ConnectionStatus {
    fn default() -> Self {
        Self {
            text: "Choose a name and color, then press Enter to quick join.".to_owned(),
            is_error: false,
        }
    }
}

impl ConnectionStatus {
    fn info(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.is_error = false;
    }

    fn error(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.is_error = true;
    }
}

/// Death information from the server.
#[derive(Debug, Clone, Resource)]
pub struct DeathInfo {
    /// Name of the killer, if known.
    pub killer: Option<String>,
    /// Tick at which respawn becomes available.
    pub available_at: Tick,
}

impl Default for DeathInfo {
    fn default() -> Self {
        Self {
            killer: None,
            available_at: Tick(0),
        }
    }
}

const MAX_RECONNECT_ATTEMPTS: u8 = 5;
const RECONNECT_DELAY_SECS: f32 = 1.0;

/// Tracks automatic reconnect attempts after an unexpected disconnect.
#[derive(Debug, Default, Resource)]
pub struct ReconnectState {
    attempts: u8,
    retry_at: f32,
}

/// Non-send WebSocket state.
pub struct Transport {
    sender: Option<WsSender>,
    receiver: Option<WsReceiver>,
    url: String,
    reconnect_token: Option<String>,
    codec: CodecId,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            sender: None,
            receiver: None,
            url: String::new(),
            reconnect_token: None,
            codec: CodecId::Postcard,
        }
    }
}

impl Transport {
    fn clear(&mut self) {
        self.sender = None;
        self.receiver = None;
        self.codec = CodecId::Postcard;
    }
}

/// Transport and protocol plugin.
pub struct TransportPlugin;

impl Plugin for TransportPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Session>()
            .init_resource::<ConnectionStatus>()
            .init_resource::<DeathInfo>()
            .insert_non_send_resource(Transport::default())
            .init_resource::<PredictionClock>()
            .init_resource::<GunInputClock>()
            .init_resource::<GunNetWorld>()
            .init_resource::<ConnectionIntent>()
            .init_resource::<LobbyData>()
            .init_resource::<LobbyHeartbeat>()
            .init_resource::<ReconnectState>()
            .add_systems(OnEnter(AppState::Connecting), connect_transport)
            .add_systems(OnEnter(AppState::MainMenu), disconnect_transport)
            .add_systems(
                Update,
                (
                    poll_transport.in_set(ClientSet::Network),
                    update_reconnecting
                        .run_if(in_state(AppState::Reconnecting))
                        .in_set(ClientSet::Network),
                    lobby_heartbeat.in_set(ClientSet::Network),
                    predict_local.in_set(ClientSet::Simulate),
                    predict_gun_local.in_set(ClientSet::Simulate),
                    send_gun_actions.in_set(ClientSet::Simulate),
                ),
            );
    }
}

fn connect_transport(mut transport: NonSendMut<Transport>, mut status: ResMut<ConnectionStatus>) {
    transport.clear();
    let url = server_url();
    status.info(format!("Connecting to {url} ..."));
    let options = Options {
        max_incoming_frame_size: 256 * 1024,
        ..Options::default()
    };
    match ewebsock::connect(url.clone(), options) {
        Ok((sender, receiver)) => {
            transport.sender = Some(sender);
            transport.receiver = Some(receiver);
            transport.url = url;
        }
        Err(error) => status.error(format!("Could not connect: {error}")),
    }
}

fn disconnect_transport(
    mut transport: NonSendMut<Transport>,
    mut lobbies: ResMut<LobbyData>,
    mut session: ResMut<Session>,
    mut reconnect: ResMut<ReconnectState>,
) {
    transport.clear();
    transport.reconnect_token = None;
    lobbies.current = None;
    lobbies.entering_code = false;
    session.reconnect_token = None;
    reconnect.attempts = 0;
}

#[allow(clippy::too_many_arguments)]
fn poll_transport(
    mut transport: NonSendMut<Transport>,
    mut net: ResMut<NetWorld>,
    mut predictor: ResMut<Predictor>,
    mut gun: ResMut<GunNetWorld>,
    mut session: ResMut<Session>,
    mut status: ResMut<ConnectionStatus>,
    mut death: ResMut<DeathInfo>,
    mut next_state: ResMut<NextState<AppState>>,
    mut lobbies: ResMut<LobbyData>,
    state: Res<State<AppState>>,
    intent: Res<ConnectionIntent>,
    profile: Res<PlayerProfile>,
    selection: Res<GameSelection>,
    mut reconnect: ResMut<ReconnectState>,
    time: Res<Time>,
) {
    let Some(receiver) = transport.receiver.as_ref() else {
        return;
    };
    let mut events = Vec::new();
    while let Some(event) = receiver.try_recv() {
        events.push(event);
    }
    let now = time.elapsed_secs();

    for event in events {
        match event {
            WsEvent::Opened => match *intent {
                ConnectionIntent::QuickJoin => {
                    status.info("Connected. Joining a room ...");
                    send_join(&mut transport, &profile, selection.game);
                    next_state.set(AppState::QuickJoin);
                }
                ConnectionIntent::Lobby => {
                    status.info("Connected. Loading lobbies ...");
                    send_hello(&mut transport, &profile);
                    transport.send(&ClientMessage::Lobby(LobbyRequest::List));
                    next_state.set(AppState::LobbyBrowser);
                }
            },
            WsEvent::Message(WsMessage::Text(text)) => match JsonCodec.decode(text.as_bytes()) {
                Ok(message) => {
                    let was_welcome = matches!(message, ServerMessage::Welcome { .. });
                    let was_error = matches!(message, ServerMessage::Error { .. });
                    handle_server_message(
                        message,
                        &mut transport,
                        &mut net,
                        &mut predictor,
                        &mut gun,
                        &mut session,
                        &mut status,
                        &mut death,
                        &mut lobbies,
                        &mut next_state,
                        *state.get(),
                        now,
                    );
                    if was_welcome {
                        transport.reconnect_token = session.reconnect_token.clone();
                        reconnect.attempts = 0;
                    } else if was_error {
                        transport.reconnect_token = None;
                        session.reconnect_token = None;
                    }
                }
                Err(error) => status.error(format!("Protocol error: {error}")),
            },
            WsEvent::Message(WsMessage::Binary(bytes)) => match BinaryCodec.decode(&bytes) {
                Ok(message) => {
                    let was_welcome = matches!(message, ServerMessage::Welcome { .. });
                    let was_error = matches!(message, ServerMessage::Error { .. });
                    handle_server_message(
                        message,
                        &mut transport,
                        &mut net,
                        &mut predictor,
                        &mut gun,
                        &mut session,
                        &mut status,
                        &mut death,
                        &mut lobbies,
                        &mut next_state,
                        *state.get(),
                        now,
                    );
                    if was_welcome {
                        transport.reconnect_token = session.reconnect_token.clone();
                        reconnect.attempts = 0;
                    } else if was_error {
                        transport.reconnect_token = None;
                        session.reconnect_token = None;
                    }
                }
                Err(error) => status.error(format!("Protocol error: {error}")),
            },
            WsEvent::Message(WsMessage::Unknown(kind)) => {
                status.error(format!("Server sent an unknown frame: {kind}"));
            }
            WsEvent::Message(_) => {}
            WsEvent::Error(error) => {
                transport.clear();
                let current = *state.get();
                if should_reconnect(current, &transport, &reconnect) {
                    if matches!(current, AppState::Playing | AppState::Dead) {
                        reconnect.attempts = 0;
                    }
                    reconnect.retry_at = now + RECONNECT_DELAY_SECS;
                    status.info("Connection lost. Reconnecting ...");
                    next_state.set(AppState::Reconnecting);
                } else {
                    status.error(format!("Connection error: {error}"));
                    transport.reconnect_token = None;
                    session.reconnect_token = None;
                    next_state.set(AppState::MainMenu);
                }
            }
            WsEvent::Closed => {
                transport.clear();
                let current = *state.get();
                if current == AppState::MainMenu {
                    continue;
                }
                if should_reconnect(current, &transport, &reconnect) {
                    if matches!(current, AppState::Playing | AppState::Dead) {
                        reconnect.attempts = 0;
                    }
                    reconnect.retry_at = now + RECONNECT_DELAY_SECS;
                    if !status.is_error {
                        status.info("Connection lost. Reconnecting ...");
                    }
                    next_state.set(AppState::Reconnecting);
                } else {
                    if !status.is_error {
                        status.info("Connection closed.");
                    }
                    transport.reconnect_token = None;
                    session.reconnect_token = None;
                    next_state.set(AppState::MainMenu);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_server_message(
    message: ServerMessage,
    transport: &mut Transport,
    net: &mut NetWorld,
    predictor: &mut Predictor,
    gun: &mut GunNetWorld,
    session: &mut Session,
    status: &mut ConnectionStatus,
    death: &mut DeathInfo,
    lobbies: &mut LobbyData,
    next_state: &mut NextState<AppState>,
    current_state: AppState,
    now: f32,
) {
    match message {
        ServerMessage::Welcome {
            player_id,
            room_id,
            slot_id,
            reconnect_token,
            game,
            protocol_version: _,
            content_version: _,
            codec,
            tick_rate,
            world,
        } => {
            session.player_id = Some(player_id);
            session.room_id = Some(room_id);
            session.slot_id = Some(slot_id);
            session.world = Some(world.clone());
            session.game = Some(game);
            session.codec = codec;
            session.frame_kind = codec_frame_kind(codec);
            session.tick_rate = tick_rate;
            session.reconnect_token = reconnect_token;
            transport.codec = codec;
            if game == GameKind::GunLvlUp {
                gun.clear();
                gun.set_local_slot(slot_id);
                net.clear();
                predictor.clear();
            } else {
                gun.clear();
                net.set_world_config(&world, slot_id);
                predictor.set_config(net.sim_config().clone());
            }
            status.info(format!("Joined room {room_id}. Loading world ..."));
        }
        ServerMessage::WorldInit { tick, cells, food } => {
            let local = session
                .slot_id
                .and_then(|slot| cells.iter().find(|cell| cell.slot_id == slot).cloned());
            net.apply_world_init(tick, cells, food, now);
            if let Some(local) = local {
                predictor.adopt(&local);
            } else {
                predictor.clear();
            }
            death.killer = None;
            death.available_at = Tick(0);
            status.info("Playing. WASD or arrows to move, Esc to leave.");
            next_state.set(AppState::Playing);
        }
        ServerMessage::Snapshot {
            tick,
            acked_input_seq,
            cells,
            food_added,
            food_removed,
            events: _,
        } => {
            let local = session
                .slot_id
                .and_then(|slot| cells.iter().find(|cell| cell.slot_id == slot).cloned());
            net.apply_snapshot(tick, cells, food_added, food_removed, now);
            if let Some(local) = local {
                if predictor.cell().is_some() {
                    predictor.reconcile(&local, acked_input_seq);
                } else {
                    predictor.adopt(&local);
                }
            }
        }
        ServerMessage::Leaderboard { entries } => net.apply_leaderboard(entries),
        ServerMessage::Died {
            killer_name,
            respawn_available_at,
        } => {
            net.mark_local_dead();
            predictor.clear();
            death.killer = killer_name;
            death.available_at = respawn_available_at;
            status.info("You were eaten. Press Enter to respawn when ready.");
            next_state.set(AppState::Dead);
        }
        ServerMessage::Respawned { cell } => {
            net.apply_self_spawn(cell.clone(), now);
            predictor.adopt(&cell);
            death.killer = None;
            death.available_at = Tick(0);
            status.info("Respawned. WASD or arrows to move.");
            next_state.set(AppState::Playing);
        }
        ServerMessage::Error { code, message } => {
            status.error(format!("{code:?}: {message}"));
            if matches!(current_state, AppState::LobbyBrowser | AppState::LobbyRoom) {
                return;
            }
            transport.clear();
            next_state.set(AppState::MainMenu);
        }
        ServerMessage::RoomClosed { reason } => {
            status.error(format!("Room closed: {reason}"));
            transport.clear();
            next_state.set(AppState::MainMenu);
        }
        ServerMessage::LobbyList { lobbies: list } => {
            lobbies.lobbies = list;
            if lobbies.selected >= lobbies.lobbies.len() {
                lobbies.selected = lobbies.lobbies.len().saturating_sub(1);
            }
            status.info(format!(
                "Loaded {} public lobb{}.",
                lobbies.lobbies.len(),
                if lobbies.lobbies.len() == 1 {
                    "y"
                } else {
                    "ies"
                }
            ));
            if current_state != AppState::LobbyRoom {
                next_state.set(AppState::LobbyBrowser);
            }
        }
        ServerMessage::LobbyState { lobby } => {
            let in_progress = lobby.in_progress;
            let name = lobby.name.clone();
            lobbies.current = Some(lobby);
            if in_progress {
                status.info(format!("Starting {name} ..."));
            } else {
                status.info(format!("In lobby {name}."));
            }
            if current_state != AppState::LobbyRoom {
                next_state.set(AppState::LobbyRoom);
            }
        }
        ServerMessage::GunWorldInit {
            tick,
            config,
            tanks,
            bullets,
            polygons,
        } => {
            gun.apply_world_init(tick, config, tanks, bullets, polygons, now);
            net.clear();
            predictor.clear();
            death.killer = None;
            death.available_at = Tick(0);
            status.info("Playing. WASD or arrows to move, mouse to aim, click or Space to fire.");
            next_state.set(AppState::Playing);
        }
        ServerMessage::GunSnapshot {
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
        } => {
            gun.apply_snapshot(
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
                now,
            );
        }
        ServerMessage::GunLeaderboard { entries } => gun.apply_leaderboard(entries),
        ServerMessage::GunDied {
            killer_name,
            respawn_available_at,
        } => {
            gun.mark_local_dead();
            predictor.clear();
            death.killer = killer_name;
            death.available_at = respawn_available_at;
            status.info("Your tank was destroyed. Press Enter to respawn when ready.");
            next_state.set(AppState::Dead);
        }
        ServerMessage::GunRespawned { tank } => {
            gun.apply_respawn(tank, now);
            death.killer = None;
            death.available_at = Tick(0);
            status.info("Respawned. WASD or arrows to move, mouse to aim, click or Space to fire.");
            next_state.set(AppState::Playing);
        }
        ServerMessage::PlayerJoined { .. }
        | ServerMessage::PlayerLeft { .. }
        | ServerMessage::Pong { .. } => {}
    }
}

fn codec_frame_kind(codec: CodecId) -> FrameKind {
    match codec {
        CodecId::Json => FrameKind::Text,
        CodecId::Postcard => FrameKind::Binary,
    }
}

impl Transport {
    /// Sends a protocol message when connected.
    pub fn send(&mut self, message: &ClientMessage) {
        send_client_message(self, message);
    }

    /// Whether a socket sender is available.
    #[must_use]
    pub fn is_connected(&self) -> bool {
        self.sender.is_some()
    }
}

fn should_reconnect(state: AppState, transport: &Transport, reconnect: &ReconnectState) -> bool {
    transport.reconnect_token.is_some()
        && (matches!(state, AppState::Playing | AppState::Dead)
            || (state == AppState::Connecting && reconnect.attempts > 0))
}

fn update_reconnecting(
    time: Res<Time>,
    mut transport: NonSendMut<Transport>,
    mut status: ResMut<ConnectionStatus>,
    mut reconnect: ResMut<ReconnectState>,
    mut session: ResMut<Session>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if transport.reconnect_token.is_none() {
        next_state.set(AppState::MainMenu);
        return;
    }
    let now = time.elapsed_secs();
    if now < reconnect.retry_at {
        let remaining = (reconnect.retry_at - now).ceil().max(1.0) as u32;
        status.info(format!("Connection lost. Reconnecting in {remaining}s ..."));
        return;
    }
    if reconnect.attempts >= MAX_RECONNECT_ATTEMPTS {
        status.error("Could not reconnect. Returning to the menu.");
        transport.reconnect_token = None;
        session.reconnect_token = None;
        next_state.set(AppState::MainMenu);
        return;
    }
    reconnect.attempts = reconnect.attempts.saturating_add(1);
    status.info(format!(
        "Reconnecting (attempt {} of {MAX_RECONNECT_ATTEMPTS}) ...",
        reconnect.attempts
    ));
    next_state.set(AppState::Connecting);
}

fn send_client_message(transport: &mut Transport, message: &ClientMessage) {
    let frame = match transport.codec {
        CodecId::Json => {
            let Ok(bytes) = JsonCodec.encode(message) else {
                return;
            };
            let Ok(text) = String::from_utf8(bytes) else {
                return;
            };
            WsMessage::Text(text)
        }
        CodecId::Postcard => {
            let Ok(bytes) = BinaryCodec.encode(message) else {
                return;
            };
            WsMessage::Binary(bytes)
        }
    };
    if let Some(sender) = transport.sender.as_mut() {
        sender.send(frame);
    }
}

/// Accumulates fixed 30 Hz prediction steps.
#[derive(Debug, Default, Resource)]
pub struct PredictionClock {
    accumulator: f32,
}

/// Accumulates fixed GunLvlUp input steps and assigns sequence numbers.
#[derive(Debug, Resource)]
pub struct GunInputClock {
    accumulator: f32,
    next_seq: u32,
}

impl Default for GunInputClock {
    fn default() -> Self {
        Self {
            accumulator: 0.0,
            next_seq: 1,
        }
    }
}

/// Sends periodic lobby heartbeats so idle browsers stay connected.
#[derive(Debug, Default, Resource)]
pub struct LobbyHeartbeat {
    elapsed: f32,
}

fn lobby_heartbeat(
    time: Res<Time>,
    state: Res<State<AppState>>,
    mut transport: NonSendMut<Transport>,
    mut heartbeat: ResMut<LobbyHeartbeat>,
) {
    if !matches!(*state.get(), AppState::LobbyBrowser | AppState::LobbyRoom)
        || !transport.is_connected()
    {
        heartbeat.elapsed = 0.0;
        return;
    }
    heartbeat.elapsed += time.delta_secs();
    if heartbeat.elapsed >= 10.0 {
        heartbeat.elapsed = 0.0;
        let client_time_ms = (time.elapsed_secs_f64() * 1_000.0) as u64;
        transport.send(&ClientMessage::Ping { client_time_ms });
    }
}

fn predict_local(
    mut transport: NonSendMut<Transport>,
    mut predictor: ResMut<Predictor>,
    mut clock: ResMut<PredictionClock>,
    session: Res<Session>,
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    time: Res<Time>,
) {
    if *state.get() != AppState::Playing
        || !transport.is_connected()
        || session.game == Some(GameKind::GunLvlUp)
    {
        return;
    }
    let tick_rate = if session.tick_rate == 0 {
        30.0
    } else {
        f32::from(session.tick_rate)
    };
    let interval = 1.0 / tick_rate;
    clock.accumulator = (clock.accumulator + time.delta_secs()).min(0.25);
    let direction = input_direction(&keys);
    while clock.accumulator >= interval {
        clock.accumulator -= interval;
        if let Some(command) = predictor.predict(direction) {
            transport.send(&ClientMessage::Input {
                seq: command.seq,
                move_dir: command.direction,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn predict_gun_local(
    mut transport: NonSendMut<Transport>,
    mut gun: ResMut<GunNetWorld>,
    mut clock: ResMut<GunInputClock>,
    session: Res<Session>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    state: Res<State<AppState>>,
    time: Res<Time>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    if *state.get() != AppState::Playing
        || session.game != Some(GameKind::GunLvlUp)
        || !transport.is_connected()
    {
        return;
    }
    let Some(local) = gun.local_tank().filter(|tank| tank.alive) else {
        return;
    };
    let tick_rate = if session.tick_rate == 0 {
        30.0
    } else {
        f32::from(session.tick_rate)
    };
    let interval = 1.0 / tick_rate;
    clock.accumulator = (clock.accumulator + time.delta_secs()).min(0.25);
    let move_dir = input_direction(&keys);
    let aim = cursor_aim(&cameras, &windows, local.pos).unwrap_or(local.aim);
    let firing = mouse.pressed(MouseButton::Left) || keys.pressed(KeyCode::Space);
    while clock.accumulator >= interval {
        clock.accumulator -= interval;
        gun.predict_local(move_dir, aim, interval);
        let seq = clock.next_seq;
        clock.next_seq = clock.next_seq.wrapping_add(1);
        transport.send(&ClientMessage::Gun(GunRequest::Input {
            seq,
            move_dir,
            aim,
            firing,
        }));
    }
}

fn cursor_aim(
    cameras: &Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    windows: &Query<&Window, With<PrimaryWindow>>,
    target: protocol::Vec2,
) -> Option<f32> {
    let window = windows.single().ok()?;
    let cursor = window.cursor_position()?;
    let (camera, transform) = cameras.single().ok()?;
    let world = camera.viewport_to_world_2d(transform, cursor).ok()?;
    let delta = world - bevy::math::Vec2::new(target.x, target.y);
    if delta.length_squared() < 0.0001 {
        None
    } else {
        Some(delta.y.atan2(delta.x))
    }
}

fn send_gun_actions(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    session: Res<Session>,
    mut transport: NonSendMut<Transport>,
) {
    if session.game != Some(GameKind::GunLvlUp)
        || !matches!(*state.get(), AppState::Playing | AppState::Dead)
        || !transport.is_connected()
    {
        return;
    }
    for key in [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
    ] {
        if keys.just_pressed(key) {
            if let Some(stat) = gun_stat_for_digit(key) {
                transport.send(&ClientMessage::Gun(GunRequest::UpgradeStat { stat }));
            }
        }
    }
    if keys.just_pressed(KeyCode::KeyQ) {
        transport.send(&ClientMessage::Gun(GunRequest::ChooseClass {
            class: CLASS_FIGHTER,
        }));
    }
    if keys.just_pressed(KeyCode::KeyE) {
        transport.send(&ClientMessage::Gun(GunRequest::ChooseClass {
            class: CLASS_SNIPER,
        }));
    }
    if keys.just_pressed(KeyCode::KeyC) {
        transport.send(&ClientMessage::Gun(GunRequest::ChooseClass {
            class: CLASS_TWIN,
        }));
    }
}

fn gun_stat_for_digit(key: KeyCode) -> Option<GunStat> {
    match key {
        KeyCode::Digit1 => Some(GunStat::HealthRegen),
        KeyCode::Digit2 => Some(GunStat::MaxHealth),
        KeyCode::Digit3 => Some(GunStat::BodyDamage),
        KeyCode::Digit4 => Some(GunStat::BulletSpeed),
        KeyCode::Digit5 => Some(GunStat::BulletPenetration),
        KeyCode::Digit6 => Some(GunStat::BulletDamage),
        KeyCode::Digit7 => Some(GunStat::Reload),
        KeyCode::Digit8 => Some(GunStat::MovementSpeed),
        _ => None,
    }
}

fn input_direction(keys: &ButtonInput<KeyCode>) -> protocol::Vec2 {
    let mut x = 0.0;
    let mut y = 0.0;
    if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
        x -= 1.0;
    }
    if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
        x += 1.0;
    }
    if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
        y -= 1.0;
    }
    if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
        y += 1.0;
    }
    protocol::Vec2::new(x, y)
}

/// Sends the initial Hello frame.
pub fn send_hello(transport: &mut Transport, profile: &PlayerProfile) {
    send_client_message(
        transport,
        &ClientMessage::Hello {
            protocol_version: PROTOCOL_VERSION,
            content_version: CONTENT_VERSION,
            codec: CodecId::Postcard,
            name: profile.name().to_owned(),
            color: profile.color(),
        },
    );
}

/// Sends the join request immediately after the Hello frame.
pub fn send_join(transport: &mut Transport, profile: &PlayerProfile, game: GameKind) {
    send_hello(transport, profile);
    if let Some(token) = transport.reconnect_token.clone() {
        send_client_message(
            transport,
            &ClientMessage::Join(JoinRequest::Reconnect { token }),
        );
    } else {
        send_client_message(
            transport,
            &ClientMessage::Join(JoinRequest::QuickJoinGame { game }),
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn server_url() -> String {
    std::env::var("CELLGAME_SERVER").unwrap_or_else(|_| "ws://127.0.0.1:3000/ws".to_owned())
}

#[cfg(target_arch = "wasm32")]
fn server_url() -> String {
    let Some(window) = web_sys::window() else {
        return "ws://127.0.0.1:3000/ws".to_owned();
    };
    let location = window.location();
    if let Ok(search) = location.search() {
        for pair in search.trim_start_matches('?').split('&') {
            if let Some(value) = pair.strip_prefix("server=") {
                if !value.is_empty() {
                    return value.to_owned();
                }
            }
        }
    }
    let scheme = if location.protocol().is_ok_and(|value| value == "https:") {
        "wss"
    } else {
        "ws"
    };
    let host = location
        .hostname()
        .unwrap_or_else(|_| "127.0.0.1".to_owned());
    let port = location.port().unwrap_or_default();
    // The dev static server on :8000 pairs with the dev game server on :3000.
    // Everywhere else, assume a same-origin reverse proxy such as nginx.
    if port == "8000" {
        format!("{scheme}://{host}:3000/ws")
    } else if port.is_empty() {
        format!("{scheme}://{host}/ws")
    } else {
        format!("{scheme}://{host}:{port}/ws")
    }
}
