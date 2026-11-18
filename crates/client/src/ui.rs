//! Menus, HUD, and death/respawn screens.

use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::prelude::*;
use protocol::{ClientMessage, GameKind, GunRequest, LobbyRequest, Visibility};

use crate::gun::{GunNetWorld, class_name};
use crate::netcode::{NetWorld, Predictor};
use crate::profile::{COLORS, PlayerProfile};
use crate::transport::{
    ConnectionIntent, ConnectionStatus, DeathInfo, LobbyData, Session, Transport,
};
use crate::{AppState, ClientSet, GameSelection};

const TEXT: Color = Color::srgb(0.9, 0.93, 0.96);
const MUTED: Color = Color::srgb(0.55, 0.62, 0.7);
const ACCENT: Color = Color::srgb(0.35, 0.65, 1.0);
const ERROR: Color = Color::srgb(1.0, 0.45, 0.42);
const PANEL: Color = Color::srgba(0.04, 0.06, 0.09, 0.92);
const PANEL_BORDER: Color = Color::srgb(0.16, 0.22, 0.3);

#[derive(Component)]
struct MenuRoot;
#[derive(Component)]
struct MenuNameText;
#[derive(Component)]
struct MenuColorText;
#[derive(Component)]
struct MenuGameText;
#[derive(Component)]
struct MenuSwatch;
#[derive(Component)]
struct MenuStatusText;
#[derive(Component)]
struct ConnectingRoot;
#[derive(Component)]
struct ConnectingStatusText;
#[derive(Component)]
struct QuickJoinRoot;
#[derive(Component)]
struct QuickJoinStatusText;
#[derive(Component)]
struct LobbyBrowserRoot;
#[derive(Component)]
struct LobbyBrowserText;
#[derive(Component)]
struct LobbyBrowserStatus;
#[derive(Component)]
struct LobbyRoomRoot;
#[derive(Component)]
struct LobbyRoomText;
#[derive(Component)]
struct LobbyRoomStatus;
#[derive(Component)]
struct HudRoot;
#[derive(Component)]
struct HudStatsText;
#[derive(Component)]
struct HudStatusText;
#[derive(Component)]
struct HudLeaderboardText;
#[derive(Component)]
struct DeathRoot;
#[derive(Component)]
struct DeathTitleText;
#[derive(Component)]
struct DeathRespawnText;

/// Menus, HUD, and death UI plugin.
pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, update_browser_state.in_set(ClientSet::Ui))
            .add_systems(OnEnter(AppState::MainMenu), setup_menu)
            .add_systems(
                Update,
                menu_input
                    .run_if(in_state(AppState::MainMenu))
                    .in_set(ClientSet::Ui),
            )
            .add_systems(
                Update,
                update_menu
                    .run_if(in_state(AppState::MainMenu))
                    .in_set(ClientSet::Ui),
            )
            .add_systems(OnExit(AppState::MainMenu), despawn::<MenuRoot>)
            .add_systems(OnEnter(AppState::Connecting), setup_connecting)
            .add_systems(
                Update,
                (update_connecting, cancel_to_menu)
                    .run_if(in_state(AppState::Connecting))
                    .in_set(ClientSet::Ui),
            )
            .add_systems(OnExit(AppState::Connecting), despawn::<ConnectingRoot>)
            .add_systems(OnEnter(AppState::Reconnecting), setup_connecting)
            .add_systems(
                Update,
                (update_connecting, cancel_to_menu)
                    .run_if(in_state(AppState::Reconnecting))
                    .in_set(ClientSet::Ui),
            )
            .add_systems(OnExit(AppState::Reconnecting), despawn::<ConnectingRoot>)
            .add_systems(OnEnter(AppState::QuickJoin), setup_quick_join)
            .add_systems(
                Update,
                (update_quick_join, cancel_to_menu)
                    .run_if(in_state(AppState::QuickJoin))
                    .in_set(ClientSet::Ui),
            )
            .add_systems(OnExit(AppState::QuickJoin), despawn::<QuickJoinRoot>)
            .add_systems(OnEnter(AppState::LobbyBrowser), setup_lobby_browser)
            .add_systems(
                Update,
                (update_lobby_browser, lobby_browser_input)
                    .run_if(in_state(AppState::LobbyBrowser))
                    .in_set(ClientSet::Ui),
            )
            .add_systems(OnExit(AppState::LobbyBrowser), despawn::<LobbyBrowserRoot>)
            .add_systems(OnEnter(AppState::LobbyRoom), setup_lobby_room)
            .add_systems(
                Update,
                (update_lobby_room, lobby_room_input)
                    .run_if(in_state(AppState::LobbyRoom))
                    .in_set(ClientSet::Ui),
            )
            .add_systems(OnExit(AppState::LobbyRoom), despawn::<LobbyRoomRoot>)
            .add_systems(OnEnter(AppState::Playing), setup_hud)
            .add_systems(
                Update,
                (update_hud, leave_on_escape)
                    .run_if(in_state(AppState::Playing))
                    .in_set(ClientSet::Ui),
            )
            .add_systems(OnExit(AppState::Playing), despawn::<HudRoot>)
            .add_systems(OnEnter(AppState::Dead), setup_death)
            .add_systems(
                Update,
                (update_death, death_input)
                    .run_if(in_state(AppState::Dead))
                    .in_set(ClientSet::Ui),
            )
            .add_systems(OnExit(AppState::Dead), despawn::<DeathRoot>);
    }
}

fn despawn<T: Component>(mut commands: Commands, roots: Query<Entity, With<T>>) {
    for entity in &roots {
        commands.entity(entity).despawn();
    }
}

fn setup_menu(mut commands: Commands, profile: Res<PlayerProfile>, selection: Res<GameSelection>) {
    commands
        .spawn((
            MenuRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.015, 0.025, 0.04, 0.9)),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Px(540.0),
                    padding: UiRect::all(Val::Px(32.0)),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: Val::Px(14.0),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(PANEL),
                BorderColor(PANEL_BORDER),
                BorderRadius::all(Val::Px(16.0)),
            ))
            .with_children(|panel| {
                heading(panel, "CELL GAME", 44.0, TEXT);
                heading(panel, "Local multiplayer prototype", 16.0, MUTED);
                panel.spawn((
                    MenuGameText,
                    Text::new(format!(
                        "Game type: {}   [G to switch]",
                        selection.game.label()
                    )),
                    TextFont::from_font_size(15.0),
                    TextColor(ACCENT),
                ));
                panel
                    .spawn((
                        Node {
                            margin: UiRect::top(Val::Px(10.0)),
                            width: Val::Percent(100.0),
                            padding: UiRect::all(Val::Px(16.0)),
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(10.0),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.08, 0.11, 0.15, 0.65)),
                        BorderRadius::all(Val::Px(10.0)),
                    ))
                    .with_children(|identity| {
                        identity.spawn((
                            MenuNameText,
                            Text::new(format!("Name: {}   [A / D to change]", profile.name())),
                            TextFont::from_font_size(18.0),
                            TextColor(TEXT),
                        ));
                        identity
                            .spawn(Node {
                                column_gap: Val::Px(12.0),
                                align_items: AlignItems::Center,
                                ..default()
                            })
                            .with_children(|row| {
                                row.spawn((
                                    MenuColorText,
                                    Text::new(format!(
                                        "Color: {} of {}   [Left / Right]",
                                        profile.color_index + 1,
                                        COLORS.len()
                                    )),
                                    TextFont::from_font_size(18.0),
                                    TextColor(TEXT),
                                ));
                                row.spawn((
                                    MenuSwatch,
                                    Node {
                                        width: Val::Px(30.0),
                                        height: Val::Px(18.0),
                                        ..default()
                                    },
                                    BackgroundColor(profile_color(profile.color_index)),
                                    BorderRadius::all(Val::Px(4.0)),
                                ));
                            });
                    });
                heading(panel, "Press Enter to quick join", 22.0, TEXT);
                heading(panel, "Press L to browse lobbies", 18.0, ACCENT);
                heading(panel, "Press G to switch game type", 18.0, ACCENT);
                panel.spawn((
                    MenuStatusText,
                    Text::new(""),
                    TextFont::from_font_size(14.0),
                    TextColor(MUTED),
                    TextLayout::new_with_justify(JustifyText::Center),
                ));
                heading(
                    panel,
                    "Cell: WASD/arrows to move. GunLvlUp: WASD/arrows move, mouse aim, click/Space fire.",
                    13.0,
                    MUTED,
                );
            });
        });
}

fn setup_connecting(mut commands: Commands) {
    simple_screen(
        &mut commands,
        "Connecting",
        "Opening a WebSocket connection ...",
        "Esc to cancel",
        ConnectingRoot,
        ConnectingStatusText,
    );
}

fn setup_quick_join(mut commands: Commands) {
    simple_screen(
        &mut commands,
        "Joining",
        "Waiting for a room and world state ...",
        "Esc to cancel",
        QuickJoinRoot,
        QuickJoinStatusText,
    );
}

fn setup_lobby_browser(mut commands: Commands, selection: Res<GameSelection>) {
    commands
        .spawn((
            LobbyBrowserRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.015, 0.025, 0.04, 0.94)),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Px(880.0),
                    max_height: Val::Percent(92.0),
                    padding: UiRect::all(Val::Px(28.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(12.0),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(PANEL),
                BorderColor(PANEL_BORDER),
                BorderRadius::all(Val::Px(14.0)),
            ))
            .with_children(|panel| {
                heading(panel, "LOBBIES", 38.0, TEXT);
                let game_line = format!("New lobbies: {}", selection.game.label());
                heading(panel, &game_line, 15.0, ACCENT);
                panel.spawn((
                    LobbyBrowserText,
                    Text::new("Loading public lobbies ..."),
                    TextFont::from_font_size(15.0),
                    TextColor(TEXT),
                ));
                panel.spawn((
                    LobbyBrowserStatus,
                    Text::new(""),
                    TextFont::from_font_size(14.0),
                    TextColor(MUTED),
                ));
                heading(
                    panel,
                    "Up/Down select   Enter join   J invite code   C public   P private",
                    13.0,
                    MUTED,
                );
                heading(
                    panel,
                    "H human-only   -/+ capacity   R refresh   Esc menu",
                    13.0,
                    MUTED,
                );
            });
        });
}

fn setup_lobby_room(mut commands: Commands) {
    commands
        .spawn((
            LobbyRoomRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.015, 0.025, 0.04, 0.94)),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Px(760.0),
                    padding: UiRect::all(Val::Px(30.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(12.0),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(PANEL),
                BorderColor(PANEL_BORDER),
                BorderRadius::all(Val::Px(14.0)),
            ))
            .with_children(|panel| {
                heading(panel, "LOBBY", 38.0, TEXT);
                panel.spawn((
                    LobbyRoomText,
                    Text::new("Joining lobby ..."),
                    TextFont::from_font_size(16.0),
                    TextColor(TEXT),
                ));
                panel.spawn((
                    LobbyRoomStatus,
                    Text::new(""),
                    TextFont::from_font_size(14.0),
                    TextColor(MUTED),
                ));
                heading(
                    panel,
                    "R toggle ready   Enter start (host)   Esc leave lobby",
                    13.0,
                    MUTED,
                );
            });
        });
}

fn setup_hud(mut commands: Commands) {
    commands
        .spawn((
            HudRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(18.0)),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::FlexStart,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    padding: UiRect::all(Val::Px(14.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    ..default()
                },
                BackgroundColor(PANEL),
                BorderRadius::all(Val::Px(10.0)),
            ))
            .with_children(|panel| {
                panel.spawn((
                    HudStatsText,
                    Text::new(""),
                    TextFont::from_font_size(17.0),
                    TextColor(TEXT),
                ));
                panel.spawn((
                    HudStatusText,
                    Text::new(""),
                    TextFont::from_font_size(12.0),
                    TextColor(MUTED),
                ));
            });
            root.spawn((
                Node {
                    padding: UiRect::all(Val::Px(14.0)),
                    min_width: Val::Px(230.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    ..default()
                },
                BackgroundColor(PANEL),
                BorderRadius::all(Val::Px(10.0)),
            ))
            .with_children(|panel| {
                panel.spawn((
                    HudLeaderboardText,
                    Text::new("Leaderboard"),
                    TextFont::from_font_size(15.0),
                    TextColor(TEXT),
                ));
            });
        });
}

fn setup_death(mut commands: Commands, death: Res<DeathInfo>, session: Res<Session>) {
    let is_gun = session.game == Some(GameKind::GunLvlUp);
    let title = if is_gun {
        death.killer.as_ref().map_or_else(
            || "Your tank was destroyed".to_owned(),
            |killer| format!("Your tank was destroyed by {killer}"),
        )
    } else {
        death.killer.as_ref().map_or_else(
            || "You were eaten".to_owned(),
            |killer| format!("You were eaten by {killer}"),
        )
    };
    commands
        .spawn((
            DeathRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(16.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.01, 0.015, 0.025, 0.78)),
        ))
        .with_children(|root| {
            root.spawn((
                DeathTitleText,
                Text::new(title),
                TextFont::from_font_size(42.0),
                TextColor(ERROR),
            ));
            root.spawn((
                DeathRespawnText,
                Text::new("Press Enter to respawn"),
                TextFont::from_font_size(20.0),
                TextColor(TEXT),
            ));
            heading(root, "Esc leaves the room", 14.0, MUTED);
        });
}

fn simple_screen(
    commands: &mut Commands,
    title: &str,
    body: &str,
    hint: &str,
    root_marker: impl Component,
    status_marker: impl Component,
) {
    commands
        .spawn((
            root_marker,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(14.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.015, 0.025, 0.04, 0.92)),
        ))
        .with_children(|root| {
            heading(root, title, 40.0, TEXT);
            heading(root, body, 17.0, MUTED);
            root.spawn((
                status_marker,
                Text::new(""),
                TextFont::from_font_size(15.0),
                TextColor(ACCENT),
                TextLayout::new_with_justify(JustifyText::Center),
            ));
            heading(root, hint, 13.0, MUTED);
        });
}

fn heading(parent: &mut ChildSpawnerCommands, value: &str, size: f32, color: Color) {
    parent.spawn((
        Text::new(value),
        TextFont::from_font_size(size),
        TextColor(color),
        TextLayout::new_with_justify(JustifyText::Center),
    ));
}

fn menu_input(
    keys: Res<ButtonInput<KeyCode>>,
    mut profile: ResMut<PlayerProfile>,
    mut selection: ResMut<GameSelection>,
    mut intent: ResMut<ConnectionIntent>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::KeyA) {
        profile.cycle_name(-1);
    }
    if keys.just_pressed(KeyCode::KeyD) {
        profile.cycle_name(1);
    }
    if keys.just_pressed(KeyCode::ArrowLeft) {
        profile.cycle_color(-1);
    }
    if keys.just_pressed(KeyCode::ArrowRight) {
        profile.cycle_color(1);
    }
    if keys.just_pressed(KeyCode::Enter) {
        *intent = ConnectionIntent::QuickJoin;
        next_state.set(AppState::Connecting);
    }
    if keys.just_pressed(KeyCode::KeyL) {
        *intent = ConnectionIntent::Lobby;
        next_state.set(AppState::Connecting);
    }
    if keys.just_pressed(KeyCode::KeyG) {
        selection.toggle();
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn update_menu(
    profile: Res<PlayerProfile>,
    status: Res<ConnectionStatus>,
    selection: Res<GameSelection>,
    mut game_text: Query<
        &mut Text,
        (
            With<MenuGameText>,
            Without<MenuNameText>,
            Without<MenuColorText>,
            Without<MenuStatusText>,
        ),
    >,
    mut name_text: Query<
        &mut Text,
        (
            With<MenuNameText>,
            Without<MenuGameText>,
            Without<MenuColorText>,
            Without<MenuStatusText>,
        ),
    >,
    mut color_text: Query<
        &mut Text,
        (
            With<MenuColorText>,
            Without<MenuGameText>,
            Without<MenuNameText>,
            Without<MenuStatusText>,
        ),
    >,
    mut swatch: Query<&mut BackgroundColor, With<MenuSwatch>>,
    mut status_text: Query<
        (&mut Text, &mut TextColor),
        (
            With<MenuStatusText>,
            Without<MenuGameText>,
            Without<MenuNameText>,
            Without<MenuColorText>,
        ),
    >,
) {
    if let Ok(mut text) = game_text.single_mut() {
        *text = Text::new(format!(
            "Game type: {}   [G to switch]",
            selection.game.label()
        ));
    }
    if let Ok(mut text) = name_text.single_mut() {
        *text = Text::new(format!("Name: {}   [A / D to change]", profile.name()));
    }
    if let Ok(mut text) = color_text.single_mut() {
        *text = Text::new(format!(
            "Color: {} of {}   [Left / Right]",
            profile.color_index + 1,
            COLORS.len()
        ));
    }
    if let Ok(mut color) = swatch.single_mut() {
        *color = BackgroundColor(profile_color(profile.color_index));
    }
    if let Ok((mut text, mut color)) = status_text.single_mut() {
        *text = Text::new(status.text.clone());
        *color = TextColor(if status.is_error { ERROR } else { MUTED });
    }
}

fn update_connecting(
    status: Res<ConnectionStatus>,
    mut text: Query<&mut Text, With<ConnectingStatusText>>,
) {
    if let Ok(mut text) = text.single_mut() {
        *text = Text::new(status.text.clone());
    }
}

fn update_quick_join(
    status: Res<ConnectionStatus>,
    mut text: Query<&mut Text, With<QuickJoinStatusText>>,
) {
    if let Ok(mut text) = text.single_mut() {
        *text = Text::new(status.text.clone());
    }
}

#[allow(clippy::type_complexity)]
fn update_lobby_browser(
    data: Res<LobbyData>,
    status: Res<ConnectionStatus>,
    mut body: Query<&mut Text, (With<LobbyBrowserText>, Without<LobbyBrowserStatus>)>,
    mut status_text: Query<
        (&mut Text, &mut TextColor),
        (With<LobbyBrowserStatus>, Without<LobbyBrowserText>),
    >,
) {
    if let Ok(mut text) = body.single_mut() {
        let mut value = String::from("Public lobbies\n\n");
        if data.lobbies.is_empty() {
            value.push_str("No public lobbies. Press C to create one.\n");
        } else {
            for (index, lobby) in data.lobbies.iter().enumerate() {
                let marker = if index == data.selected { ">" } else { " " };
                let mode = if lobby.human_only {
                    "humans only"
                } else {
                    "bots allowed"
                };
                value.push_str(&format!(
                    "{marker} {}. {}   {}   {}/{}   {}   bots {}\n",
                    index + 1,
                    lobby.name,
                    lobby.game.label(),
                    lobby.players,
                    lobby.max_players,
                    mode,
                    lobby.bot_difficulty
                ));
            }
        }
        value.push_str(&format!(
            "\nNew lobby: {} player capacity, human-only {}, bots {}",
            data.max_players,
            if data.human_only { "on" } else { "off" },
            data.bot_difficulty
        ));
        if data.entering_code {
            value.push_str(&format!(
                "\n\nInvite code: {}_   [Enter join, Esc cancel]",
                data.code_input
            ));
        }
        *text = Text::new(value);
    }
    if let Ok((mut text, mut color)) = status_text.single_mut() {
        *text = Text::new(status.text.clone());
        *color = TextColor(if status.is_error { ERROR } else { MUTED });
    }
}

fn lobby_browser_input(
    keys: Res<ButtonInput<KeyCode>>,
    profile: Res<PlayerProfile>,
    selection: Res<GameSelection>,
    mut data: ResMut<LobbyData>,
    mut transport: NonSendMut<Transport>,
    mut status: ResMut<ConnectionStatus>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if data.entering_code {
        if keys.just_pressed(KeyCode::Escape) {
            data.entering_code = false;
            data.code_input.clear();
        } else if keys.just_pressed(KeyCode::Backspace) {
            data.code_input.pop();
        } else if keys.just_pressed(KeyCode::Enter) {
            if data.code_input.is_empty() {
                status.text = "Enter an invite code first.".to_owned();
                status.is_error = true;
            } else {
                transport.send(&ClientMessage::Lobby(LobbyRequest::JoinByCode {
                    code: data.code_input.clone(),
                }));
                status.text = "Joining by invite code ...".to_owned();
                status.is_error = false;
                data.entering_code = false;
            }
        } else {
            for key in keys.get_just_pressed() {
                if let Some(character) = key_char(*key) {
                    if data.code_input.len() < 12 {
                        data.code_input.push(character);
                    }
                }
            }
        }
        return;
    }

    if keys.just_pressed(KeyCode::Escape) {
        next_state.set(AppState::MainMenu);
        return;
    }
    if keys.just_pressed(KeyCode::KeyR) {
        transport.send(&ClientMessage::Lobby(LobbyRequest::List));
    }
    if keys.just_pressed(KeyCode::KeyJ) {
        data.entering_code = true;
        data.code_input.clear();
    }
    if keys.just_pressed(KeyCode::KeyH) {
        data.human_only = !data.human_only;
    }
    if keys.just_pressed(KeyCode::KeyD) {
        data.bot_difficulty = data.bot_difficulty.next();
    }
    if keys.just_pressed(KeyCode::Minus) {
        data.max_players = data.max_players.saturating_sub(1).max(1);
    }
    if keys.just_pressed(KeyCode::Equal) {
        data.max_players = data.max_players.saturating_add(1).min(50);
    }
    if keys.just_pressed(KeyCode::ArrowUp) && !data.lobbies.is_empty() {
        data.selected = data.selected.saturating_sub(1);
    }
    if keys.just_pressed(KeyCode::ArrowDown) && !data.lobbies.is_empty() {
        data.selected = (data.selected + 1).min(data.lobbies.len() - 1);
    }
    if keys.just_pressed(KeyCode::KeyC) {
        send_create(
            &mut transport,
            &mut status,
            &profile,
            &data,
            selection.game,
            Visibility::Public,
        );
    }
    if keys.just_pressed(KeyCode::KeyP) {
        send_create(
            &mut transport,
            &mut status,
            &profile,
            &data,
            selection.game,
            Visibility::Private,
        );
    }
    if keys.just_pressed(KeyCode::Enter) {
        if let Some(lobby) = data.lobbies.get(data.selected) {
            transport.send(&ClientMessage::Lobby(LobbyRequest::Join {
                lobby_id: lobby.id,
            }));
            status.text = format!("Joining {} ...", lobby.name);
            status.is_error = false;
        } else if data.lobbies.is_empty() {
            status.text = "No public lobby to join. Press C to create one.".to_owned();
            status.is_error = true;
        }
    }
}

fn send_create(
    transport: &mut Transport,
    status: &mut ConnectionStatus,
    profile: &PlayerProfile,
    data: &LobbyData,
    game: GameKind,
    visibility: Visibility,
) {
    transport.send(&ClientMessage::Lobby(LobbyRequest::Create {
        game,
        name: format!("{}'s lobby", profile.name()),
        visibility,
        human_only: data.human_only,
        max_players: data.max_players,
        bot_difficulty: data.bot_difficulty,
    }));
    status.text = "Creating lobby ...".to_owned();
    status.is_error = false;
}

#[allow(clippy::type_complexity)]
fn update_lobby_room(
    data: Res<LobbyData>,
    status: Res<ConnectionStatus>,
    mut body: Query<&mut Text, (With<LobbyRoomText>, Without<LobbyRoomStatus>)>,
    mut status_text: Query<
        (&mut Text, &mut TextColor),
        (With<LobbyRoomStatus>, Without<LobbyRoomText>),
    >,
) {
    if let Ok(mut text) = body.single_mut() {
        let value = data.current.as_ref().map_or_else(
            || "Waiting for lobby state ...".to_owned(),
            |lobby| {
                let visibility = match lobby.visibility {
                    Visibility::Public => "public",
                    Visibility::Private => "private",
                };
                let mut value = format!(
                    "{}   [{visibility}]\nCode: {}   Game: {}   Players: {}/{}\nHuman-only: {}   Bots: {}\n\nMembers:\n",
                    lobby.name,
                    lobby.code,
                    lobby.game.label(),
                    lobby.members.len(),
                    lobby.max_players,
                    if lobby.human_only { "yes" } else { "no" },
                    lobby.bot_difficulty
                );
                for member in &lobby.members {
                    let marker = if member.player_id == lobby.self_id { ">" } else { " " };
                    let host = if member.host { " (host)" } else { "" };
                    let ready = if member.ready { "READY" } else { "not ready" };
                    value.push_str(&format!(
                        "{marker} {}{host}   [{ready}]\n",
                        member.name
                    ));
                }
                if lobby.in_progress {
                    value.push_str("\nStarting room ...\n");
                }
                value
            },
        );
        *text = Text::new(value);
    }
    if let Ok((mut text, mut color)) = status_text.single_mut() {
        *text = Text::new(status.text.clone());
        *color = TextColor(if status.is_error { ERROR } else { MUTED });
    }
}

fn lobby_room_input(
    keys: Res<ButtonInput<KeyCode>>,
    mut data: ResMut<LobbyData>,
    mut transport: NonSendMut<Transport>,
    mut status: ResMut<ConnectionStatus>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        transport.send(&ClientMessage::Lobby(LobbyRequest::Leave));
        data.current = None;
        status.text = "Left the lobby.".to_owned();
        status.is_error = false;
        next_state.set(AppState::LobbyBrowser);
        return;
    }
    let Some(lobby) = data.current.as_ref() else {
        return;
    };
    let me = lobby
        .members
        .iter()
        .find(|member| member.player_id == lobby.self_id);
    if keys.just_pressed(KeyCode::KeyR) {
        if let Some(member) = me {
            transport.send(&ClientMessage::Lobby(LobbyRequest::Ready {
                ready: !member.ready,
            }));
        }
    }
    if keys.just_pressed(KeyCode::Enter) {
        if me.is_some_and(|member| member.host) {
            transport.send(&ClientMessage::Lobby(LobbyRequest::Start));
            status.text = "Starting lobby ...".to_owned();
            status.is_error = false;
        } else if me.is_some_and(|member| !member.ready) {
            transport.send(&ClientMessage::Lobby(LobbyRequest::Ready { ready: true }));
        }
    }
}

fn key_char(key: KeyCode) -> Option<char> {
    let debug = format!("{key:?}");
    if let Some(letter) = debug.strip_prefix("Key") {
        return letter.chars().next().filter(char::is_ascii_alphabetic);
    }
    if let Some(digit) = debug.strip_prefix("Digit") {
        return digit.chars().next().filter(char::is_ascii_digit);
    }
    None
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn update_hud(
    net: Res<NetWorld>,
    predictor: Res<Predictor>,
    gun: Res<GunNetWorld>,
    status: Res<ConnectionStatus>,
    session: Res<Session>,
    mut stats: Query<
        &mut Text,
        (
            With<HudStatsText>,
            Without<HudStatusText>,
            Without<HudLeaderboardText>,
        ),
    >,
    mut status_text: Query<
        &mut Text,
        (
            With<HudStatusText>,
            Without<HudStatsText>,
            Without<HudLeaderboardText>,
        ),
    >,
    mut board: Query<
        &mut Text,
        (
            With<HudLeaderboardText>,
            Without<HudStatsText>,
            Without<HudStatusText>,
        ),
    >,
) {
    if let Ok(mut text) = stats.single_mut() {
        if session.game == Some(GameKind::GunLvlUp) {
            if let Some(tank) = gun.local_tank() {
                *text = Text::new(format!(
                    "{}   Level {}   HP {:.0}/{:.0}   XP {:.0}\nKills: {}   Stat points: {}   Tick: {}",
                    class_name(tank.class),
                    tank.level,
                    tank.hp,
                    tank.max_hp,
                    tank.xp,
                    tank.kills,
                    tank.stat_points,
                    gun.tick().0
                ));
            } else {
                *text = Text::new("Waiting for tank state ...");
            }
        } else {
            let mass = predictor.cell().map_or(0.0, |cell| cell.mass);
            *text = Text::new(format!(
                "You: {}   Mass: {:.0}   Tick: {}{}",
                session
                    .player_id
                    .map_or("connecting".to_owned(), |id| format!("player {id}")),
                mass,
                net.tick().0,
                predictor.cell().map_or(String::new(), |cell| format!(
                    "\nPos: {:.0}, {:.0}   Pending: {}   Corrections: {}",
                    cell.position.x,
                    cell.position.y,
                    predictor.pending_inputs(),
                    predictor.corrections()
                ))
            ));
        }
    }
    if let Ok(mut text) = status_text.single_mut() {
        *text = Text::new(status.text.clone());
    }
    if let Ok(mut text) = board.single_mut() {
        let mut value = String::from("Leaderboard\n");
        if session.game == Some(GameKind::GunLvlUp) {
            let local_slot = gun.local_slot();
            for (index, entry) in gun.leaderboard().iter().take(10).enumerate() {
                let marker = if Some(entry.slot_id) == local_slot {
                    ">"
                } else {
                    " "
                };
                value.push_str(&format!(
                    "{marker} {}. {}  Lv {}  {}\n",
                    index + 1,
                    entry.name,
                    entry.level,
                    entry.score
                ));
            }
            if gun.leaderboard().is_empty() {
                value.push_str("Waiting for scores...\n");
            }
            value.push_str(
                "\nWASD/arrows move   Mouse aim   Click/Space fire\n1-8 upgrade   Q/E/C class   Esc leave",
            );
        } else {
            let local_slot = net.local_slot();
            for (index, entry) in net.leaderboard().iter().take(10).enumerate() {
                let marker = if Some(entry.slot_id) == local_slot {
                    ">"
                } else {
                    " "
                };
                value.push_str(&format!(
                    "{marker} {}. {}  {:.0}\n",
                    index + 1,
                    entry.name,
                    entry.mass
                ));
            }
            if net.leaderboard().is_empty() {
                value.push_str("Waiting for scores...\n");
            }
            value.push_str("\nWASD/arrows move   Esc leave");
        }
        *text = Text::new(value);
    }
}

fn update_death(
    net: Res<NetWorld>,
    gun: Res<GunNetWorld>,
    death: Res<DeathInfo>,
    session: Res<Session>,
    mut text: Query<&mut Text, With<DeathRespawnText>>,
) {
    if let Ok(mut text) = text.single_mut() {
        let tick_rate = u64::from(session.tick_rate.max(1));
        let current_tick = if session.game == Some(GameKind::GunLvlUp) {
            gun.tick().0
        } else {
            net.tick().0
        };
        let remaining_ticks = death.available_at.0.saturating_sub(current_tick);
        let remaining_tenths = (remaining_ticks * 10).div_ceil(tick_rate);
        if remaining_ticks == 0 {
            *text = Text::new("Press Enter to respawn");
        } else {
            *text = Text::new(format!(
                "Respawn available in {}.{}s",
                remaining_tenths / 10,
                remaining_tenths % 10
            ));
        }
    }
}

fn death_input(
    keys: Res<ButtonInput<KeyCode>>,
    mut transport: NonSendMut<Transport>,
    net: Res<NetWorld>,
    gun: Res<GunNetWorld>,
    death: Res<DeathInfo>,
    session: Res<Session>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        transport.send(&ClientMessage::Leave);
        next_state.set(AppState::MainMenu);
        return;
    }
    let current_tick = if session.game == Some(GameKind::GunLvlUp) {
        gun.tick().0
    } else {
        net.tick().0
    };
    if keys.just_pressed(KeyCode::Enter) && current_tick >= death.available_at.0 {
        if session.game == Some(GameKind::GunLvlUp) {
            transport.send(&ClientMessage::Gun(GunRequest::Respawn));
        } else {
            transport.send(&ClientMessage::Respawn);
        }
    }
}

fn leave_on_escape(
    keys: Res<ButtonInput<KeyCode>>,
    mut transport: NonSendMut<Transport>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        transport.send(&ClientMessage::Leave);
        next_state.set(AppState::MainMenu);
    }
}

fn cancel_to_menu(keys: Res<ButtonInput<KeyCode>>, mut next_state: ResMut<NextState<AppState>>) {
    if keys.just_pressed(KeyCode::Escape) {
        next_state.set(AppState::MainMenu);
    }
}

fn profile_color(index: usize) -> Color {
    let color = COLORS[index % COLORS.len()];
    Color::srgb_u8(color.r, color.g, color.b)
}

#[cfg(target_arch = "wasm32")]
fn update_browser_state(
    state: Res<State<AppState>>,
    net: Res<NetWorld>,
    predictor: Res<Predictor>,
    gun: Res<GunNetWorld>,
    session: Res<Session>,
    selection: Res<GameSelection>,
) {
    use wasm_bindgen::JsValue;
    let Some(window) = web_sys::window() else {
        return;
    };
    let _ = window.document().map(|document| {
        document.set_title(&format!("Cell Game - {:?}", state.get()));
    });
    let values = js_sys::Object::new();
    let _ = js_sys::Reflect::set(
        &values,
        &JsValue::from_str("state"),
        &JsValue::from_str(&format!("{:?}", state.get())),
    );
    let _ = js_sys::Reflect::set(
        &values,
        &JsValue::from_str("cells"),
        &JsValue::from_f64(net.cells().count() as f64),
    );
    let _ = js_sys::Reflect::set(
        &values,
        &JsValue::from_str("food"),
        &JsValue::from_f64(net.food().count() as f64),
    );
    let _ = js_sys::Reflect::set(
        &values,
        &JsValue::from_str("tick"),
        &JsValue::from_f64(net.tick().0 as f64),
    );
    let _ = js_sys::Reflect::set(
        &values,
        &JsValue::from_str("mass"),
        &JsValue::from_f64(predictor.cell().map_or(0.0, |cell| cell.mass) as f64),
    );
    let _ = js_sys::Reflect::set(
        &values,
        &JsValue::from_str("game"),
        &JsValue::from_str(session.game.unwrap_or(selection.game).label()),
    );
    let _ = js_sys::Reflect::set(
        &values,
        &JsValue::from_str("players"),
        &JsValue::from_f64(gun.tanks().filter(|(_, tank)| tank.state.alive).count() as f64),
    );
    let _ = js_sys::Reflect::set(
        &values,
        &JsValue::from_str("bullets"),
        &JsValue::from_f64(gun.bullets().count() as f64),
    );
    let _ = js_sys::Reflect::set(
        &values,
        &JsValue::from_str("polygons"),
        &JsValue::from_f64(gun.polygons().count() as f64),
    );
    let _ = js_sys::Reflect::set(
        &values,
        &JsValue::from_str("localLevel"),
        &JsValue::from_f64(gun.local_tank().map_or(0.0, |tank| f64::from(tank.level))),
    );
    let _ = js_sys::Reflect::set(
        &values,
        &JsValue::from_str("x"),
        &JsValue::from_f64(predictor.cell().map_or(0.0, |cell| cell.position.x) as f64),
    );
    let _ = js_sys::Reflect::set(
        &values,
        &JsValue::from_str("y"),
        &JsValue::from_f64(predictor.cell().map_or(0.0, |cell| cell.position.y) as f64),
    );
    let global: JsValue = window.into();
    let _ = js_sys::Reflect::set(&global, &JsValue::from_str("__cellgame"), &values);
}

#[cfg(not(target_arch = "wasm32"))]
fn update_browser_state() {}
