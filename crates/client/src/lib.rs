//! Bevy client for the cell game.
//!
//! The same application code builds natively for development and for
//! `wasm32-unknown-unknown` in the browser.

pub mod gun;
pub mod netcode;
pub mod profile;
pub mod render;
pub mod transport;
pub mod ui;

use bevy::prelude::*;
use bevy::window::WindowResolution;
use protocol::GameKind;

use crate::gun::GunPlugin;
use crate::netcode::{NetWorld, Predictor};
use crate::profile::PlayerProfile;
use crate::render::RenderPlugin;
use crate::transport::TransportPlugin;
use crate::ui::UiPlugin;

/// Top-level UI and gameplay states.
#[derive(States, Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum AppState {
    /// Name/color selection.
    #[default]
    MainMenu,
    /// Opening the WebSocket connection.
    Connecting,
    /// Retrying a dropped connection with the saved reconnect token.
    Reconnecting,
    /// Waiting for the server to place the player in a room.
    QuickJoin,
    /// Browsing public lobbies or entering an invite code.
    LobbyBrowser,
    /// Waiting in a lobby roster.
    LobbyRoom,
    /// Active gameplay.
    Playing,
    /// Waiting to respawn.
    Dead,
}

/// Ordered client system sets.
#[derive(SystemSet, Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum ClientSet {
    /// Network polling and protocol dispatch.
    Network,
    /// Local prediction and input sending.
    Simulate,
    /// Camera follow and zoom.
    Camera,
    /// World entity synchronization.
    Render,
    /// Menus, HUD, and death screens.
    Ui,
}

/// Game type selected in the main menu.
#[derive(Debug, Clone, Copy, Resource)]
pub struct GameSelection {
    /// Selected game type.
    pub game: GameKind,
}

impl Default for GameSelection {
    fn default() -> Self {
        Self {
            game: GameKind::Cell,
        }
    }
}

impl GameSelection {
    /// Switches to the next available game type.
    pub fn toggle(&mut self) {
        let index = GameKind::ALL
            .iter()
            .position(|game| *game == self.game)
            .unwrap_or(0);
        self.game = GameKind::ALL[(index + 1) % GameKind::ALL.len()];
    }
}

/// Returns the protocol version the client was built against.
#[must_use]
pub fn protocol_version() -> u16 {
    protocol::PROTOCOL_VERSION
}

/// Builds the Bevy application.
#[must_use]
pub fn build_app() -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Cell Game".to_owned(),
            resolution: WindowResolution::new(1280.0, 720.0),
            canvas: Some("#bevy".to_owned()),
            fit_canvas_to_parent: true,
            ..default()
        }),
        ..default()
    }))
    .insert_resource(ClearColor(Color::srgb(0.035, 0.055, 0.075)))
    .init_state::<AppState>()
    .init_resource::<PlayerProfile>()
    .init_resource::<GameSelection>()
    .init_resource::<NetWorld>()
    .init_resource::<Predictor>()
    .configure_sets(
        Update,
        (
            ClientSet::Network,
            ClientSet::Simulate,
            ClientSet::Camera,
            ClientSet::Render,
            ClientSet::Ui,
        )
            .chain(),
    )
    .add_plugins((TransportPlugin, GunPlugin, RenderPlugin, UiPlugin));
    app
}

/// Runs the native client.
pub fn run_native() {
    let _ = build_app().run();
}

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    let _ = build_app().run();
}

#[cfg(test)]
mod tests {
    use super::protocol_version;

    #[test]
    fn reports_protocol_version() {
        assert_eq!(protocol_version(), 4);
    }
}
