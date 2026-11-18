use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use protocol::{
    BinaryCodec, BotDifficulty, ClientCodec, ClientMessage, CodecId, Color, ErrorCode, FoodId,
    FoodState, GameKind, GunRequest, GunStat, JoinRequest, JsonCodec, LobbyRequest, LobbyStateData,
    LobbySummary, PlayerId, RoomId, ServerMessage, SlotId, Vec2, Visibility,
};
use server::{ServerConfig, ServerHandle};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Client {
    ws: Ws,
    player_id: PlayerId,
    room_id: RoomId,
    slot_id: SlotId,
    reconnect_token: Option<String>,
    cells: BTreeMap<SlotId, protocol::CellState>,
    food: BTreeMap<FoodId, FoodState>,
    known_removed: BTreeSet<FoodId>,
}

async fn start_server(mut config: ServerConfig) -> ServerHandle {
    config.bind_addr = SocketAddr::from(([127, 0, 0, 1], 0));
    ServerHandle::start(config).await.expect("server starts")
}

async fn connect(server: &ServerHandle) -> Ws {
    let (ws, _) = connect_async(server.ws_url())
        .await
        .expect("WebSocket connects");
    ws
}

async fn send(ws: &mut Ws, message: &ClientMessage) {
    let bytes = JsonCodec.encode(message).expect("client message encodes");
    let text = String::from_utf8(bytes).expect("JSON is UTF-8");
    ws.send(Message::Text(text.into()))
        .await
        .expect("client message sends");
}

async fn receive(ws: &mut Ws) -> ServerMessage {
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("server message arrives")
            .expect("socket remains open")
            .expect("frame is valid");
        match frame {
            Message::Text(text) => {
                return JsonCodec
                    .decode(text.as_bytes())
                    .expect("server message decodes");
            }
            Message::Ping(_) | Message::Pong(_) => {}
            Message::Close(frame) => panic!("server closed connection: {frame:?}"),
            Message::Binary(_) => panic!("unexpected binary frame"),
            Message::Frame(_) => {}
        }
    }
}

async fn hello(ws: &mut Ws, name: &str, protocol_version: u16) {
    send(
        ws,
        &ClientMessage::Hello {
            protocol_version,
            content_version: protocol::CONTENT_VERSION,
            codec: CodecId::Json,
            name: name.to_owned(),
            color: Color::new(10, 20, 30),
        },
    )
    .await;
}

async fn send_with_codec(ws: &mut Ws, message: &ClientMessage, codec: CodecId) {
    match codec {
        CodecId::Json => send(ws, message).await,
        CodecId::Postcard => {
            let bytes = BinaryCodec.encode(message).expect("client message encodes");
            ws.send(Message::Binary(bytes.into()))
                .await
                .expect("client message sends");
        }
    }
}

async fn receive_with_codec(ws: &mut Ws, codec: CodecId) -> ServerMessage {
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("server message arrives")
            .expect("socket remains open")
            .expect("frame is valid");
        match (codec, frame) {
            (CodecId::Json, Message::Text(text)) => {
                return JsonCodec
                    .decode(text.as_bytes())
                    .expect("server message decodes");
            }
            (CodecId::Postcard, Message::Binary(bytes)) => {
                return BinaryCodec.decode(&bytes).expect("server message decodes");
            }
            (_, Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => {}
            (_, Message::Close(frame)) => panic!("server closed connection: {frame:?}"),
            (_, other) => panic!("unexpected frame for codec {codec:?}: {other:?}"),
        }
    }
}

async fn join(server: &ServerHandle, name: &str) -> Client {
    join_request(server, name, JoinRequest::QuickJoin).await
}

async fn join_reconnect(server: &ServerHandle, name: &str, token: &str) -> Client {
    join_request(
        server,
        name,
        JoinRequest::Reconnect {
            token: token.to_owned(),
        },
    )
    .await
}

async fn join_request(server: &ServerHandle, name: &str, request: JoinRequest) -> Client {
    let mut ws = connect(server).await;
    hello(&mut ws, name, protocol::PROTOCOL_VERSION).await;
    send(&mut ws, &ClientMessage::Join(request)).await;

    let mut player_id = None;
    let mut room_id = None;
    let mut slot_id = None;
    let mut reconnect_token = None;

    let (cells, food) = loop {
        match receive(&mut ws).await {
            ServerMessage::Welcome {
                player_id: id,
                room_id: room,
                slot_id: slot,
                reconnect_token: token,
                protocol_version,
                ..
            } => {
                assert_eq!(protocol_version, protocol::PROTOCOL_VERSION);
                player_id = Some(id);
                room_id = Some(room);
                slot_id = Some(slot);
                reconnect_token = token;
            }
            ServerMessage::WorldInit {
                cells: world_cells,
                food: world_food,
                ..
            } => {
                break (
                    world_cells
                        .into_iter()
                        .map(|cell| (cell.slot_id, cell))
                        .collect(),
                    world_food.into_iter().map(|food| (food.id, food)).collect(),
                );
            }
            ServerMessage::Error { code, message } => {
                panic!("join failed with {code:?}: {message}");
            }
            _ => {}
        }
    };

    Client {
        ws,
        player_id: player_id.expect("welcome player"),
        room_id: room_id.expect("welcome room"),
        slot_id: slot_id.expect("welcome slot"),
        reconnect_token,
        cells,
        food,
        known_removed: BTreeSet::new(),
    }
}

impl Client {
    async fn send(&mut self, message: &ClientMessage) {
        send(&mut self.ws, message).await;
    }

    async fn snapshot(&mut self, minimum_ack: u32) -> ServerMessage {
        loop {
            match receive(&mut self.ws).await {
                message @ ServerMessage::Snapshot {
                    acked_input_seq, ..
                } if acked_input_seq >= minimum_ack => return message,
                ServerMessage::Error { code, message } => {
                    panic!("server error {code:?}: {message}");
                }
                _ => {}
            }
        }
    }

    fn apply_snapshot(&mut self, snapshot: &ServerMessage) -> bool {
        let ServerMessage::Snapshot {
            cells,
            food_added,
            food_removed,
            ..
        } = snapshot
        else {
            return false;
        };
        self.cells = cells
            .iter()
            .cloned()
            .map(|cell| (cell.slot_id, cell))
            .collect();
        for id in food_removed {
            assert!(self.food.remove(id).is_some(), "removed food must exist");
            self.known_removed.insert(*id);
        }
        for food in food_added {
            assert!(
                self.food.insert(food.id, food.clone()).is_none(),
                "added food must be new"
            );
            assert!(!self.known_removed.contains(&food.id));
        }
        !food_removed.is_empty() || !food_added.is_empty()
    }
}

async fn open_lobby_client(server: &ServerHandle, name: &str) -> Ws {
    let mut ws = connect(server).await;
    hello(&mut ws, name, protocol::PROTOCOL_VERSION).await;
    ws
}

async fn create_lobby(
    server: &ServerHandle,
    name: &str,
    game: GameKind,
    visibility: Visibility,
    human_only: bool,
    max_players: u16,
) -> (Ws, LobbyStateData) {
    let mut ws = open_lobby_client(server, name).await;
    send(
        &mut ws,
        &ClientMessage::Lobby(LobbyRequest::Create {
            game,
            name: format!("{name} lobby"),
            visibility,
            human_only,
            max_players,
            bot_difficulty: BotDifficulty::Normal,
        }),
    )
    .await;
    let state = wait_for_lobby_state(&mut ws).await;
    (ws, state)
}

async fn join_lobby_by_id(
    server: &ServerHandle,
    name: &str,
    lobby_id: protocol::LobbyId,
) -> (Ws, LobbyStateData) {
    let mut ws = open_lobby_client(server, name).await;
    send(
        &mut ws,
        &ClientMessage::Lobby(LobbyRequest::Join { lobby_id }),
    )
    .await;
    let state = wait_for_lobby_state(&mut ws).await;
    (ws, state)
}

async fn join_lobby_by_code(server: &ServerHandle, name: &str, code: &str) -> (Ws, LobbyStateData) {
    let mut ws = open_lobby_client(server, name).await;
    send(
        &mut ws,
        &ClientMessage::Lobby(LobbyRequest::JoinByCode {
            code: code.to_owned(),
        }),
    )
    .await;
    let state = wait_for_lobby_state(&mut ws).await;
    (ws, state)
}

async fn wait_for_lobby_state(ws: &mut Ws) -> LobbyStateData {
    loop {
        match receive(ws).await {
            ServerMessage::LobbyState { lobby } => return lobby,
            ServerMessage::Error { code, message } => {
                panic!("lobby request failed with {code:?}: {message}");
            }
            _ => {}
        }
    }
}

async fn wait_for_lobby_list(ws: &mut Ws) -> Vec<LobbySummary> {
    loop {
        match receive(ws).await {
            ServerMessage::LobbyList { lobbies } => return lobbies,
            ServerMessage::Error { code, message } => {
                panic!("lobby list failed with {code:?}: {message}");
            }
            _ => {}
        }
    }
}

async fn expect_error(ws: &mut Ws) -> (ErrorCode, String) {
    loop {
        match receive(ws).await {
            ServerMessage::Error { code, message } => return (code, message),
            ServerMessage::LobbyState { .. } => {}
            other => panic!("expected an error, received {other:?}"),
        }
    }
}

async fn wait_for_welcome(ws: &mut Ws) -> (PlayerId, RoomId, SlotId) {
    loop {
        match receive(ws).await {
            ServerMessage::Welcome {
                player_id,
                room_id,
                slot_id,
                ..
            } => return (player_id, room_id, slot_id),
            ServerMessage::Error { code, message } => {
                panic!("join failed with {code:?}: {message}");
            }
            _ => {}
        }
    }
}

async fn wait_for_snapshot(ws: &mut Ws) -> ServerMessage {
    loop {
        match receive(ws).await {
            message @ ServerMessage::Snapshot { .. } => return message,
            ServerMessage::Error { code, message } => {
                panic!("snapshot failed with {code:?}: {message}");
            }
            _ => {}
        }
    }
}

async fn http_get(addr: SocketAddr, path: &str) -> String {
    let mut stream = TcpStream::connect(addr).await.expect("HTTP connects");
    let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("request writes");
    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .await
        .expect("response reads");
    String::from_utf8(response).expect("HTTP response is UTF-8")
}

fn test_config() -> ServerConfig {
    let mut config = ServerConfig::for_tests();
    config.workers = 1;
    config.max_rooms = 8;
    config.sim.world.max_players = 4;
    config
}

#[tokio::test]
async fn rejects_version_and_codec_mismatches() {
    let server = start_server(test_config()).await;
    let mut ws = connect(&server).await;
    hello(&mut ws, "old-client", protocol::PROTOCOL_VERSION + 1).await;

    let error = receive(&mut ws).await;
    assert!(matches!(
        error,
        ServerMessage::Error {
            code: ErrorCode::VersionMismatch,
            ..
        }
    ));

    let mut ws = connect(&server).await;
    send(
        &mut ws,
        &ClientMessage::Hello {
            protocol_version: protocol::PROTOCOL_VERSION,
            content_version: protocol::CONTENT_VERSION,
            codec: CodecId::Postcard,
            name: "binary-client".to_owned(),
            color: Color::new(1, 2, 3),
        },
    )
    .await;
    let error = receive(&mut ws).await;
    assert!(matches!(
        error,
        ServerMessage::Error {
            code: ErrorCode::CodecUnsupported,
            ..
        }
    ));

    server.shutdown().await;
}

#[tokio::test]
async fn postcard_handshake_quick_joins_and_acks_input() {
    let server = start_server(test_config()).await;
    let mut ws = connect(&server).await;
    send_with_codec(
        &mut ws,
        &ClientMessage::Hello {
            protocol_version: protocol::PROTOCOL_VERSION,
            content_version: protocol::CONTENT_VERSION,
            codec: CodecId::Postcard,
            name: "binary-client".to_owned(),
            color: Color::new(1, 2, 3),
        },
        CodecId::Postcard,
    )
    .await;
    send_with_codec(
        &mut ws,
        &ClientMessage::Join(JoinRequest::QuickJoin),
        CodecId::Postcard,
    )
    .await;

    let mut own_slot = None;
    loop {
        match receive_with_codec(&mut ws, CodecId::Postcard).await {
            ServerMessage::Welcome {
                slot_id,
                game,
                codec,
                ..
            } => {
                assert_eq!(game, GameKind::Cell);
                assert_eq!(codec, CodecId::Postcard);
                own_slot = Some(slot_id);
            }
            ServerMessage::WorldInit { cells, .. } => {
                assert!(cells.iter().any(|cell| Some(cell.slot_id) == own_slot));
                break;
            }
            ServerMessage::Error { code, message } => {
                panic!("join failed with {code:?}: {message}");
            }
            _ => {}
        }
    }

    send_with_codec(
        &mut ws,
        &ClientMessage::Input {
            seq: 4,
            move_dir: Vec2::new(1.0, 0.0),
        },
        CodecId::Postcard,
    )
    .await;
    loop {
        match receive_with_codec(&mut ws, CodecId::Postcard).await {
            ServerMessage::Snapshot {
                acked_input_seq, ..
            } if acked_input_seq >= 4 => break,
            ServerMessage::Error { code, message } => {
                panic!("input failed with {code:?}: {message}");
            }
            _ => {}
        }
    }

    server.shutdown().await;
}

#[tokio::test]
async fn gun_quick_join_initializes_world_and_handles_requests() {
    let server = start_server(test_config()).await;
    let mut ws = connect(&server).await;
    hello(&mut ws, "gunner", protocol::PROTOCOL_VERSION).await;
    send(
        &mut ws,
        &ClientMessage::Join(JoinRequest::QuickJoinGame {
            game: GameKind::GunLvlUp,
        }),
    )
    .await;

    let mut own_slot = None;
    loop {
        match receive(&mut ws).await {
            ServerMessage::Welcome { slot_id, game, .. } => {
                assert_eq!(game, GameKind::GunLvlUp);
                own_slot = Some(slot_id);
            }
            ServerMessage::WorldInit { .. } => panic!("gun room sent a cell world init"),
            ServerMessage::GunWorldInit {
                tanks, polygons, ..
            } => {
                assert!(!polygons.is_empty());
                assert!(tanks.iter().any(|tank| Some(tank.slot_id) == own_slot));
                break;
            }
            ServerMessage::Error { code, message } => {
                panic!("join failed with {code:?}: {message}");
            }
            _ => {}
        }
    }

    send(
        &mut ws,
        &ClientMessage::Gun(GunRequest::Input {
            seq: 9,
            move_dir: Vec2::new(0.0, 1.0),
            aim: 0.5,
            firing: true,
        }),
    )
    .await;
    send(
        &mut ws,
        &ClientMessage::Gun(GunRequest::UpgradeStat {
            stat: GunStat::HealthRegen,
        }),
    )
    .await;
    send(
        &mut ws,
        &ClientMessage::Ping {
            client_time_ms: 123,
        },
    )
    .await;

    let mut acked = false;
    let mut pong = false;
    for _ in 0..60 {
        match receive(&mut ws).await {
            ServerMessage::GunSnapshot {
                acked_input_seq, ..
            } if acked_input_seq >= 9 => acked = true,
            ServerMessage::Pong {
                client_time_ms: 123,
                ..
            } => pong = true,
            ServerMessage::Error { code, message } => {
                panic!("gun request failed with {code:?}: {message}");
            }
            _ => {}
        }
        if acked && pong {
            break;
        }
    }
    assert!(acked, "gun input should be acknowledged");
    assert!(pong, "ping should be answered");

    server.shutdown().await;
}

#[tokio::test]
async fn gun_lobby_starts_a_gun_room() {
    let server = start_server(test_config()).await;
    let (mut host, lobby) = create_lobby(
        &server,
        "host",
        GameKind::GunLvlUp,
        Visibility::Public,
        false,
        4,
    )
    .await;
    assert_eq!(lobby.game, GameKind::GunLvlUp);

    send(&mut host, &ClientMessage::Lobby(LobbyRequest::Start)).await;
    let mut welcome_game = None;
    loop {
        match receive(&mut host).await {
            ServerMessage::Welcome { game, .. } => welcome_game = Some(game),
            ServerMessage::GunWorldInit { tanks, .. } => {
                assert!(!tanks.is_empty());
                break;
            }
            ServerMessage::Error { code, message } => {
                panic!("lobby start failed with {code:?}: {message}");
            }
            _ => {}
        }
    }
    assert_eq!(welcome_game, Some(GameKind::GunLvlUp));

    server.shutdown().await;
}

#[tokio::test]
async fn quick_join_shares_a_room_and_inputs_are_acked() {
    let server = start_server(test_config()).await;
    let mut first = join(&server, "first").await;
    let second = join(&server, "second").await;

    assert_eq!(first.room_id, second.room_id);
    assert_ne!(first.player_id, second.player_id);
    for _ in 0..10 {
        let snapshot = first.snapshot(0).await;
        first.apply_snapshot(&snapshot);
        if first.cells.contains_key(&second.slot_id) {
            break;
        }
    }
    assert_eq!(first.cells.len(), 2);

    let initial = first.cells.get(&first.slot_id).expect("own cell").pos;
    first
        .send(&ClientMessage::Input {
            seq: 7,
            move_dir: Vec2::new(1.0, 0.0),
        })
        .await;

    let snapshot = first.snapshot(7).await;
    first.apply_snapshot(&snapshot);
    let moved = first.cells.get(&first.slot_id).expect("own cell").pos;
    assert!(moved.x > initial.x + 1.0, "cell should move right");

    server.shutdown().await;
}

#[tokio::test]
async fn room_isolation_respects_player_capacity() {
    let mut config = test_config();
    config.workers = 2;
    config.sim.world.max_players = 1;
    let server = start_server(config).await;

    let first = join(&server, "first").await;
    let second = join(&server, "second").await;

    assert_ne!(first.room_id, second.room_id);
    assert_eq!(first.cells.len(), 1);
    assert_eq!(second.cells.len(), 1);

    server.shutdown().await;
}

#[tokio::test]
async fn food_deltas_keep_the_client_consistent() {
    let mut config = test_config();
    config.sim.world.bounds_min = Vec2::new(-600.0, -600.0);
    config.sim.world.bounds_max = Vec2::new(600.0, 600.0);
    config.sim.world.food_target = 500;
    let server = start_server(config).await;
    let mut client = join(&server, "eater").await;

    let own_cell = client.cells.get(&client.slot_id).expect("own cell");
    let nearest = client
        .food
        .values()
        .min_by(|left, right| {
            (left.pos - own_cell.pos)
                .length_squared()
                .total_cmp(&(right.pos - own_cell.pos).length_squared())
        })
        .expect("food exists")
        .pos;
    let direction = (nearest - own_cell.pos).normalized_or_zero();
    client
        .send(&ClientMessage::Input {
            seq: 1,
            move_dir: direction,
        })
        .await;

    let first_snapshot = client.snapshot(1).await;
    let mut saw_delta = client.apply_snapshot(&first_snapshot);
    for _ in 0..180 {
        if saw_delta {
            break;
        }
        let snapshot = receive(&mut client.ws).await;
        if matches!(snapshot, ServerMessage::Snapshot { .. }) && client.apply_snapshot(&snapshot) {
            saw_delta = true;
        }
    }
    assert!(
        saw_delta,
        "client should observe food additions or removals"
    );

    server.shutdown().await;
}

#[tokio::test]
async fn five_rooms_run_concurrently_on_one_worker() {
    let mut config = test_config();
    config.workers = 1;
    config.max_rooms = 8;
    config.sim.world.max_players = 1;
    let server = start_server(config).await;

    let mut clients = Vec::new();
    let mut room_ids = BTreeSet::new();
    for index in 0..5 {
        let client = join(&server, &format!("player-{index}")).await;
        room_ids.insert(client.room_id);
        clients.push(client);
    }
    assert_eq!(room_ids.len(), 5);

    for (index, client) in clients.iter_mut().enumerate() {
        client
            .send(&ClientMessage::Input {
                seq: index as u32 + 1,
                move_dir: Vec2::new(1.0, 0.0),
            })
            .await;
    }
    for (index, client) in clients.iter_mut().enumerate() {
        let snapshot = client.snapshot(index as u32 + 1).await;
        client.apply_snapshot(&snapshot);
    }

    server.shutdown().await;
}

#[tokio::test]
async fn health_and_metrics_endpoints_report_room_state() {
    let server = start_server(test_config()).await;
    let addr = server.local_addr();
    let client = join(&server, "metrics").await;

    let health = http_get(addr, "/health").await;
    assert!(health.starts_with("HTTP/1.1 200"));
    assert!(health.contains("\"status\":\"ok\""));

    let ready = http_get(addr, "/ready").await;
    assert!(ready.starts_with("HTTP/1.1 200"));
    assert!(ready.contains("\"status\":\"ready\""));
    assert!(ready.contains("\"active_rooms\":1"));

    let metrics = http_get(addr, "/metrics").await;
    assert!(metrics.starts_with("HTTP/1.1 200"));
    assert!(metrics.contains("cellgame_active_connections 1"));
    assert!(metrics.contains("cellgame_active_rooms 1"));
    assert!(metrics.contains("cellgame_joins_total 1"));
    assert!(metrics.contains("cellgame_ticks_total"));

    drop(client);
    wait_for_metrics(&server, "cellgame_outbound_queue_depth 0").await;
    server.shutdown().await;
}

async fn wait_for_metrics(server: &ServerHandle, needle: &str) {
    let addr = server.local_addr();
    for _ in 0..150 {
        let metrics = http_get(addr, "/metrics").await;
        if metrics.contains(needle) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("metrics never contained {needle}");
}

#[tokio::test]
async fn human_join_takes_over_an_existing_bot_cell() {
    let mut config = test_config();
    config.bot_fill_target = 2;
    config.bot_fill_delay = Duration::from_millis(20);
    let server = start_server(config).await;

    let mut first = join(&server, "first").await;
    let bot_slot = loop {
        let snapshot = receive(&mut first.ws).await;
        if matches!(snapshot, ServerMessage::Snapshot { .. }) {
            first.apply_snapshot(&snapshot);
        }
        if let Some(slot) = first
            .cells
            .keys()
            .copied()
            .find(|slot| *slot != first.slot_id)
        {
            break slot;
        }
    };

    let second = join(&server, "second").await;
    assert_eq!(second.room_id, first.room_id);
    assert_eq!(second.slot_id, bot_slot);
    assert_ne!(second.player_id, first.player_id);

    wait_for_metrics(&server, "cellgame_takeover_total 1").await;
    wait_for_metrics(&server, "cellgame_active_bots 0").await;
    server.shutdown().await;
}

#[tokio::test]
async fn reconnect_during_grace_resumes_the_same_slot() {
    let mut config = test_config();
    config.bot_fill_target = 0;
    config.disconnect_grace = Duration::from_secs(1);
    config.reconnect_token_ttl = Duration::from_secs(3);
    let server = start_server(config).await;

    let first = join(&server, "first").await;
    let slot_id = first.slot_id;
    let room_id = first.room_id;
    let token = first.reconnect_token.clone().expect("token issued");
    drop(first);
    tokio::time::sleep(Duration::from_millis(200)).await;

    let resumed = join_reconnect(&server, "first", &token).await;
    assert_eq!(resumed.slot_id, slot_id);
    assert_eq!(resumed.room_id, room_id);
    wait_for_metrics(&server, "cellgame_reconnect_total 1").await;
    wait_for_metrics(&server, "cellgame_active_bots 0").await;
    server.shutdown().await;
}

#[tokio::test]
async fn late_reconnect_takes_back_a_bot_controlled_slot() {
    let mut config = test_config();
    config.bot_fill_target = 0;
    config.disconnect_grace = Duration::from_millis(100);
    config.reconnect_token_ttl = Duration::from_secs(3);
    let server = start_server(config).await;

    let first = join(&server, "first").await;
    let slot_id = first.slot_id;
    let token = first.reconnect_token.clone().expect("token issued");
    drop(first);

    wait_for_metrics(&server, "cellgame_active_bots 1").await;
    let resumed = join_reconnect(&server, "first", &token).await;

    assert_eq!(resumed.slot_id, slot_id);
    wait_for_metrics(&server, "cellgame_active_bots 0").await;
    wait_for_metrics(&server, "cellgame_reconnect_total 1").await;
    server.shutdown().await;
}

#[tokio::test]
async fn invalid_reconnect_token_is_rejected() {
    let server = start_server(test_config()).await;
    let mut ws = connect(&server).await;
    hello(&mut ws, "intruder", protocol::PROTOCOL_VERSION).await;
    send(
        &mut ws,
        &ClientMessage::Join(JoinRequest::Reconnect {
            token: "not-a-real-token".to_owned(),
        }),
    )
    .await;

    let error = receive(&mut ws).await;
    assert!(matches!(
        error,
        ServerMessage::Error {
            code: ErrorCode::NotInRoom,
            ..
        }
    ));

    server.shutdown().await;
}

#[tokio::test]
async fn public_lobbies_are_listed_and_private_lobbies_use_codes() {
    let server = start_server(test_config()).await;
    let (_public_host, public) = create_lobby(
        &server,
        "public",
        GameKind::Cell,
        Visibility::Public,
        false,
        4,
    )
    .await;
    let (_private_host, private) = create_lobby(
        &server,
        "private",
        GameKind::Cell,
        Visibility::Private,
        false,
        4,
    )
    .await;

    assert_eq!(public.visibility, Visibility::Public);
    assert_eq!(public.members.len(), 1);
    assert!(public.members[0].host);
    assert_eq!(private.visibility, Visibility::Private);
    assert_ne!(public.code, private.code);

    let mut browser = open_lobby_client(&server, "browser").await;
    send(&mut browser, &ClientMessage::Lobby(LobbyRequest::List)).await;
    let listed = wait_for_lobby_list(&mut browser).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, public.id);
    assert_eq!(listed[0].name, public.name);
    assert_eq!(listed[0].players, 1);

    send(
        &mut browser,
        &ClientMessage::Lobby(LobbyRequest::Join {
            lobby_id: private.id,
        }),
    )
    .await;
    let (code, _) = expect_error(&mut browser).await;
    assert_eq!(code, ErrorCode::LobbyPrivate);

    send(
        &mut browser,
        &ClientMessage::Lobby(LobbyRequest::JoinByCode {
            code: private.code.to_ascii_lowercase(),
        }),
    )
    .await;
    let joined = wait_for_lobby_state(&mut browser).await;
    assert_eq!(joined.id, private.id);
    assert_eq!(joined.code, private.code);
    assert_eq!(joined.members.len(), 2);

    server.shutdown().await;
}

#[tokio::test]
async fn lobby_start_moves_all_members_into_the_same_room() {
    let server = start_server(test_config()).await;
    let (mut host, lobby) = create_lobby(
        &server,
        "host",
        GameKind::Cell,
        Visibility::Public,
        false,
        4,
    )
    .await;
    let (mut guest, _) = join_lobby_by_id(&server, "guest", lobby.id).await;

    send(
        &mut guest,
        &ClientMessage::Lobby(LobbyRequest::Ready { ready: true }),
    )
    .await;
    let ready = wait_for_lobby_state(&mut guest).await;
    assert!(
        ready
            .members
            .iter()
            .any(|member| member.name == "guest" && member.ready)
    );

    send(&mut host, &ClientMessage::Lobby(LobbyRequest::Start)).await;

    let (host_id, host_room, host_slot) = wait_for_welcome(&mut host).await;
    let (guest_id, guest_room, guest_slot) = wait_for_welcome(&mut guest).await;
    assert_ne!(host_id, guest_id);
    assert_eq!(host_room, guest_room);
    assert_ne!(host_slot, guest_slot);

    wait_for_metrics(&server, "cellgame_lobby_starts_total 1").await;
    wait_for_metrics(&server, "cellgame_active_lobbies 0").await;
    server.shutdown().await;
}

#[tokio::test]
async fn lobby_capacity_and_readiness_are_enforced() {
    let server = start_server(test_config()).await;
    let (mut host, lobby) = create_lobby(
        &server,
        "host",
        GameKind::Cell,
        Visibility::Public,
        false,
        2,
    )
    .await;
    let (mut guest, _) = join_lobby_by_id(&server, "guest", lobby.id).await;

    let mut overflow = open_lobby_client(&server, "overflow").await;
    send(
        &mut overflow,
        &ClientMessage::Lobby(LobbyRequest::Join { lobby_id: lobby.id }),
    )
    .await;
    let (code, _) = expect_error(&mut overflow).await;
    assert_eq!(code, ErrorCode::LobbyFull);

    send(&mut host, &ClientMessage::Lobby(LobbyRequest::Start)).await;
    let (code, _) = expect_error(&mut host).await;
    assert_eq!(code, ErrorCode::InvalidMessage);

    send(
        &mut guest,
        &ClientMessage::Lobby(LobbyRequest::Ready { ready: true }),
    )
    .await;
    let ready = wait_for_lobby_state(&mut guest).await;
    assert!(
        ready
            .members
            .iter()
            .any(|member| member.name == "guest" && member.ready)
    );

    send(&mut host, &ClientMessage::Lobby(LobbyRequest::Start)).await;
    let (_, host_room, _) = wait_for_welcome(&mut host).await;
    let (_, guest_room, _) = wait_for_welcome(&mut guest).await;
    assert_eq!(host_room, guest_room);

    server.shutdown().await;
}

#[tokio::test]
async fn human_only_lobby_never_spawns_or_keeps_bots() {
    let mut config = test_config();
    config.bot_fill_target = 4;
    config.bot_fill_delay = Duration::from_millis(20);
    config.disconnect_grace = Duration::from_millis(50);
    let server = start_server(config).await;

    let (mut host, lobby) =
        create_lobby(&server, "host", GameKind::Cell, Visibility::Public, true, 4).await;
    let (mut guest, joined) = join_lobby_by_code(&server, "guest", &lobby.code).await;
    assert!(joined.human_only);

    send(
        &mut guest,
        &ClientMessage::Lobby(LobbyRequest::Ready { ready: true }),
    )
    .await;
    let _ = wait_for_lobby_state(&mut guest).await;
    send(&mut host, &ClientMessage::Lobby(LobbyRequest::Start)).await;
    let (_, host_room, host_slot) = wait_for_welcome(&mut host).await;
    let (_, guest_room, guest_slot) = wait_for_welcome(&mut guest).await;
    assert_eq!(host_room, guest_room);

    tokio::time::sleep(Duration::from_millis(200)).await;
    let metrics = http_get(server.local_addr(), "/metrics").await;
    assert!(
        metrics.contains("cellgame_active_bots 0"),
        "human-only room spawned bots: {metrics}"
    );

    drop(guest);
    tokio::time::sleep(Duration::from_millis(250)).await;
    let metrics = http_get(server.local_addr(), "/metrics").await;
    assert!(
        metrics.contains("cellgame_active_bots 0"),
        "disconnected human slot became a bot: {metrics}"
    );

    let mut saw_guest_gone = false;
    for _ in 0..120 {
        if let ServerMessage::Snapshot { cells, .. } = wait_for_snapshot(&mut host).await {
            if !cells.iter().any(|cell| cell.slot_id == guest_slot) {
                saw_guest_gone = true;
                break;
            }
        }
    }
    assert!(
        saw_guest_gone,
        "guest cell was retained in the human-only room"
    );
    assert!(host_slot.0 != guest_slot.0);
    server.shutdown().await;
}

#[tokio::test]
async fn quick_join_does_not_enter_lobby_rooms() {
    let server = start_server(test_config()).await;
    let (mut host, _) = create_lobby(
        &server,
        "host",
        GameKind::Cell,
        Visibility::Private,
        false,
        2,
    )
    .await;
    send(&mut host, &ClientMessage::Lobby(LobbyRequest::Start)).await;
    let (_, lobby_room, _) = wait_for_welcome(&mut host).await;

    let quick = join(&server, "quick").await;
    assert_ne!(quick.room_id, lobby_room);
    server.shutdown().await;
}

#[tokio::test]
async fn host_leaving_promotes_a_guest() {
    let server = start_server(test_config()).await;
    let (mut host, lobby) = create_lobby(
        &server,
        "host",
        GameKind::Cell,
        Visibility::Public,
        false,
        3,
    )
    .await;
    let (mut guest, _) = join_lobby_by_id(&server, "guest", lobby.id).await;

    send(&mut host, &ClientMessage::Lobby(LobbyRequest::Leave)).await;
    let state = wait_for_lobby_state(&mut guest).await;
    let guest_member = state
        .members
        .iter()
        .find(|member| member.name == "guest")
        .expect("guest remains in the lobby");
    assert!(guest_member.host);
    assert_eq!(state.members.len(), 1);

    send(&mut guest, &ClientMessage::Lobby(LobbyRequest::Start)).await;
    let (_, room, _) = wait_for_welcome(&mut guest).await;
    assert_ne!(room.0, 0);
    wait_for_metrics(&server, "cellgame_active_lobbies 0").await;
    server.shutdown().await;
}

#[tokio::test]
async fn lobby_join_attempts_are_rate_limited() {
    let mut config = test_config();
    config.max_lobby_joins_per_second = 2;
    let server = start_server(config).await;
    let mut ws = open_lobby_client(&server, "enumerator").await;
    send(&mut ws, &ClientMessage::Lobby(LobbyRequest::List)).await;
    let _ = wait_for_lobby_list(&mut ws).await;

    for _ in 0..4 {
        send(
            &mut ws,
            &ClientMessage::Lobby(LobbyRequest::JoinByCode {
                code: "ZZZZZ".to_owned(),
            }),
        )
        .await;
    }

    assert_eq!(expect_error(&mut ws).await.0, ErrorCode::LobbyNotFound);
    assert_eq!(expect_error(&mut ws).await.0, ErrorCode::LobbyNotFound);
    assert_eq!(expect_error(&mut ws).await.0, ErrorCode::RateLimited);
    server.shutdown().await;
}

#[tokio::test]
async fn graceful_shutdown_closes_connections_with_going_away() {
    let server = start_server(test_config()).await;
    let mut client = join(&server, "closer").await;

    server.shutdown().await;

    let frame = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let Some(frame) = client.ws.next().await else {
                panic!("socket closed without a close frame");
            };
            let frame = frame.expect("frame is valid");
            if let Message::Close(close) = frame {
                return close;
            }
        }
    })
    .await
    .expect("server sends a close frame after shutdown")
    .expect("close frame has a reason");
    assert_eq!(u16::from(frame.code), 1001);
}

#[tokio::test]
async fn connection_cap_is_enforced() {
    let mut config = test_config();
    config.max_connections = 1;
    let server = start_server(config).await;
    let client = join(&server, "first").await;

    let error = connect_async(server.ws_url())
        .await
        .expect_err("second connection is rejected");
    assert!(error.to_string().contains("503"));

    drop(client);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        if connect_async(server.ws_url()).await.is_ok() {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "connection slot was never released"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    server.shutdown().await;
}
