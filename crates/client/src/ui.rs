//! Menus, HUD, and death/respawn screens.

use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::prelude::*;
use protocol::ClientMessage;

use crate::netcode::{NetWorld, Predictor};
use crate::profile::{COLORS, PlayerProfile};
use crate::transport::{ConnectionStatus, DeathInfo, Session, Transport};
use crate::{AppState, ClientSet};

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
            .add_systems(OnEnter(AppState::QuickJoin), setup_quick_join)
            .add_systems(
                Update,
                (update_quick_join, cancel_to_menu)
                    .run_if(in_state(AppState::QuickJoin))
                    .in_set(ClientSet::Ui),
            )
            .add_systems(OnExit(AppState::QuickJoin), despawn::<QuickJoinRoot>)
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

fn setup_menu(mut commands: Commands, profile: Res<PlayerProfile>) {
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
                    Text::new("Game type: Cell (only available type)"),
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
                panel.spawn((
                    MenuStatusText,
                    Text::new(""),
                    TextFont::from_font_size(14.0),
                    TextColor(MUTED),
                    TextLayout::new_with_justify(JustifyText::Center),
                ));
                heading(
                    panel,
                    "Move with WASD or arrows. Eat smaller cells and food. Press Esc to leave.",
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

fn setup_death(mut commands: Commands, death: Res<DeathInfo>) {
    let title = death.killer.as_ref().map_or_else(
        || "You were eaten".to_owned(),
        |killer| format!("You were eaten by {killer}"),
    );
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
        next_state.set(AppState::Connecting);
    }
}

#[allow(clippy::type_complexity)]
fn update_menu(
    profile: Res<PlayerProfile>,
    status: Res<ConnectionStatus>,
    mut name_text: Query<
        &mut Text,
        (
            With<MenuNameText>,
            Without<MenuColorText>,
            Without<MenuStatusText>,
        ),
    >,
    mut color_text: Query<
        &mut Text,
        (
            With<MenuColorText>,
            Without<MenuNameText>,
            Without<MenuStatusText>,
        ),
    >,
    mut swatch: Query<&mut BackgroundColor, With<MenuSwatch>>,
    mut status_text: Query<
        (&mut Text, &mut TextColor),
        (
            With<MenuStatusText>,
            Without<MenuNameText>,
            Without<MenuColorText>,
        ),
    >,
) {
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
fn update_hud(
    net: Res<NetWorld>,
    predictor: Res<Predictor>,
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
    if let Ok(mut text) = status_text.single_mut() {
        *text = Text::new(status.text.clone());
    }
    if let Ok(mut text) = board.single_mut() {
        let mut value = String::from("Leaderboard\n");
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
        *text = Text::new(value);
    }
}

fn update_death(
    net: Res<NetWorld>,
    death: Res<DeathInfo>,
    session: Res<Session>,
    mut text: Query<&mut Text, With<DeathRespawnText>>,
) {
    if let Ok(mut text) = text.single_mut() {
        let tick_rate = u64::from(session.tick_rate.max(1));
        let remaining_ticks = death.available_at.0.saturating_sub(net.tick().0);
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
    death: Res<DeathInfo>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        transport.send(&ClientMessage::Leave);
        next_state.set(AppState::MainMenu);
        return;
    }
    if keys.just_pressed(KeyCode::Enter) && net.tick().0 >= death.available_at.0 {
        transport.send(&ClientMessage::Respawn);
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
