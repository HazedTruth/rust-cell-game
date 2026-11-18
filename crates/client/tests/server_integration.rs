use std::time::{Duration, Instant};

use cellgame_client::netcode::{NetWorld, Predictor};
use ewebsock::{Options, WsEvent, WsMessage};
use protocol::{
    BinaryCodec, CONTENT_VERSION, ClientCodec, ClientMessage, CodecId, GameKind, JoinRequest,
    JsonCodec, PROTOCOL_VERSION, ServerMessage, Vec2,
};
use server::{ServerConfig, ServerHandle};

fn send(sender: &mut ewebsock::WsSender, message: &ClientMessage) {
    let bytes = JsonCodec.encode(message).expect("client message encodes");
    let text = String::from_utf8(bytes).expect("JSON is UTF-8");
    sender.send(WsMessage::Text(text));
}

#[tokio::test]
async fn client_connects_predicts_and_reconciles_against_server() {
    let mut config = ServerConfig::for_tests();
    config.bind_addr = "127.0.0.1:0".parse().expect("address parses");
    let server = ServerHandle::start(config).await.expect("server starts");
    let (mut sender, receiver) =
        ewebsock::connect(server.ws_url(), Options::default()).expect("socket starts");

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut opened = false;
    let mut session = None;
    let mut predictor = None;
    let mut net = None;
    let mut last_seq = 0;
    let mut reconciled = false;
    let mut move_dir = Vec2::new(1.0, 0.0);
    let mut next_input_at = Instant::now();

    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(5)).await;
        while let Some(event) = receiver.try_recv() {
            match event {
                WsEvent::Opened if !opened => {
                    opened = true;
                    send(
                        &mut sender,
                        &ClientMessage::Hello {
                            protocol_version: PROTOCOL_VERSION,
                            content_version: CONTENT_VERSION,
                            codec: CodecId::Json,
                            name: "integration".to_owned(),
                            color: protocol::Color::new(10, 20, 30),
                        },
                    );
                    send(&mut sender, &ClientMessage::Join(JoinRequest::QuickJoin));
                }
                WsEvent::Message(WsMessage::Text(text)) => {
                    let message = JsonCodec
                        .decode(text.as_bytes())
                        .expect("server message decodes");
                    match message {
                        ServerMessage::Welcome { slot_id, world, .. } => {
                            let mut world_state = NetWorld::default();
                            world_state.set_world_config(&world, slot_id);
                            predictor = Some(Predictor::new(world_state.sim_config().clone()));
                            net = Some(world_state);
                        }
                        ServerMessage::WorldInit { tick, cells, food } => {
                            let net = net.as_mut().expect("welcome arrives first");
                            let predictor = predictor.as_mut().expect("welcome arrives first");
                            let local = cells
                                .iter()
                                .find(|cell| Some(cell.slot_id) == net.local_slot())
                                .cloned()
                                .expect("local cell exists");
                            net.apply_world_init(tick, cells, food, 0.0);
                            predictor.adopt(&local);
                            session = Some(local.pos);
                            let bounds = &net.sim_config().world;
                            let center = (bounds.bounds_min + bounds.bounds_max) * 0.5;
                            let toward_center = center - local.pos;
                            if toward_center.x.abs() + toward_center.y.abs() > 0.001 {
                                move_dir = toward_center;
                            }
                        }
                        ServerMessage::Snapshot {
                            tick,
                            acked_input_seq,
                            cells,
                            food_added,
                            food_removed,
                            ..
                        } => {
                            let net = net.as_mut().expect("world initialized");
                            let predictor = predictor.as_mut().expect("world initialized");
                            net.apply_snapshot(tick, cells, food_added, food_removed, 0.0);
                            if let Some(local) = net.local_cell().cloned() {
                                predictor.reconcile(&local, acked_input_seq);
                            }
                            if last_seq > 0 && acked_input_seq >= last_seq {
                                reconciled = true;
                            }
                        }
                        ServerMessage::Error { code, message } => {
                            panic!("server error {code:?}: {message}");
                        }
                        _ => {}
                    }
                }
                WsEvent::Error(error) => panic!("connection error: {error}"),
                WsEvent::Closed => panic!("server closed the connection"),
                _ => {}
            }
        }

        if reconciled {
            break;
        }

        if Instant::now() >= next_input_at
            && session.is_some()
            && let Some(predictor) = predictor.as_mut()
        {
            let command = predictor
                .predict(move_dir)
                .expect("local cell is predicted");
            last_seq = command.seq;
            send(
                &mut sender,
                &ClientMessage::Input {
                    seq: command.seq,
                    move_dir: command.direction,
                },
            );
            next_input_at = Instant::now() + Duration::from_millis(33);
        }

        if reconciled {
            break;
        }
    }

    let start = session.expect("joined a room");
    let predictor = predictor.expect("predictor initialized");
    let net = net.expect("world initialized");
    assert!(reconciled, "server acknowledged client inputs");
    assert_eq!(predictor.pending_inputs(), 0);
    let position = predictor.cell().expect("local cell alive").position;
    let delta = position - start;
    assert!((delta.x * delta.x + delta.y * delta.y).sqrt() > 0.1);
    assert!(net.tick().0 > 0);

    drop(sender);
    server.shutdown().await;
}

#[tokio::test]
async fn gun_client_joins_binary_room_and_receives_world() {
    let mut config = ServerConfig::for_tests();
    config.bind_addr = "127.0.0.1:0".parse().expect("address parses");
    let server = ServerHandle::start(config).await.expect("server starts");
    let (mut sender, receiver) =
        ewebsock::connect(server.ws_url(), Options::default()).expect("socket starts");

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut opened = false;
    let mut joined = false;
    let mut local_slot = None;

    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(5)).await;
        while let Some(event) = receiver.try_recv() {
            match event {
                WsEvent::Opened if !opened => {
                    opened = true;
                    let bytes = BinaryCodec
                        .encode(&ClientMessage::Hello {
                            protocol_version: PROTOCOL_VERSION,
                            content_version: CONTENT_VERSION,
                            codec: CodecId::Postcard,
                            name: "gun-integration".to_owned(),
                            color: protocol::Color::new(30, 20, 10),
                        })
                        .expect("hello encodes");
                    sender.send(WsMessage::Binary(bytes));
                    let bytes = BinaryCodec
                        .encode(&ClientMessage::Join(JoinRequest::QuickJoinGame {
                            game: GameKind::GunLvlUp,
                        }))
                        .expect("join encodes");
                    sender.send(WsMessage::Binary(bytes));
                }
                WsEvent::Message(WsMessage::Binary(bytes)) => {
                    let message = BinaryCodec.decode(&bytes).expect("server message decodes");
                    match message {
                        ServerMessage::Welcome {
                            slot_id,
                            game,
                            codec,
                            tick_rate,
                            ..
                        } => {
                            assert_eq!(game, GameKind::GunLvlUp);
                            assert_eq!(codec, CodecId::Postcard);
                            assert!(tick_rate > 0);
                            local_slot = Some(slot_id);
                        }
                        ServerMessage::GunWorldInit { config, tanks, .. } => {
                            assert!(config.bounds_max.x > config.bounds_min.x);
                            let slot = local_slot.expect("welcome arrives first");
                            assert!(tanks.iter().any(|tank| tank.slot_id == slot));
                            joined = true;
                        }
                        ServerMessage::Error { code, message } => {
                            panic!("server error {code:?}: {message}");
                        }
                        _ => {}
                    }
                }
                WsEvent::Error(error) => panic!("connection error: {error}"),
                WsEvent::Closed => panic!("server closed the connection"),
                _ => {}
            }
        }
        if joined {
            break;
        }
    }

    assert!(joined, "received GunLvlUp world state");
    drop(sender);
    server.shutdown().await;
}
