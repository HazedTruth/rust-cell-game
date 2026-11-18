//! World rendering, camera follow, and mass-based zoom.

use std::collections::HashMap;

use bevy::math::{Vec2 as BevyVec2, Vec3 as BevyVec3};
use bevy::prelude::*;
use bevy::render::camera::Projection;
use bevy::window::PrimaryWindow;
use cell::radius_for_mass;
use protocol::{CellId, FoodId};

use crate::netcode::{NetWorld, Predictor};
use crate::transport::Session;
use crate::{AppState, ClientSet};

const BACKGROUND: Color = Color::srgb(0.035, 0.055, 0.075);
const GRID: Color = Color::srgb(0.09, 0.13, 0.17);
const WALL: Color = Color::srgb(0.35, 0.55, 0.75);
const FOOD: Color = Color::srgb(0.45, 0.85, 0.5);
const CELL_START_SCALE: f32 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq)]
struct WorldBounds {
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

impl WorldBounds {
    fn from_world(world: &protocol::WorldConfig) -> Self {
        Self {
            min_x: world.bounds_min.x,
            min_y: world.bounds_min.y,
            max_x: world.bounds_max.x,
            max_y: world.bounds_max.y,
        }
    }

    fn center(self) -> BevyVec2 {
        BevyVec2::new(
            (self.min_x + self.max_x) * 0.5,
            (self.min_y + self.max_y) * 0.5,
        )
    }

    fn size(self) -> BevyVec2 {
        BevyVec2::new(self.max_x - self.min_x, self.max_y - self.min_y)
    }
}

/// Entities and decorations currently rendered.
#[derive(Resource, Default)]
pub struct RenderState {
    cells: HashMap<CellId, Entity>,
    labels: HashMap<CellId, Entity>,
    food: HashMap<FoodId, Entity>,
    decorations: Vec<Entity>,
    bounds: Option<WorldBounds>,
}

#[derive(Resource)]
struct CameraView {
    initialized: bool,
    center: BevyVec2,
    scale: f32,
}

impl Default for CameraView {
    fn default() -> Self {
        Self {
            initialized: false,
            center: BevyVec2::ZERO,
            scale: CELL_START_SCALE,
        }
    }
}

/// Gameplay rendering plugin.
pub struct RenderPlugin;

impl Plugin for RenderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RenderState>()
            .init_resource::<CameraView>()
            .add_systems(Startup, spawn_camera)
            .add_systems(Update, clear_visual_components)
            .add_systems(
                Update,
                (sync_world_visuals, sync_entities)
                    .chain()
                    .run_if(in_cell_gameplay)
                    .in_set(ClientSet::Render),
            )
            .add_systems(
                Update,
                follow_camera
                    .run_if(in_cell_gameplay)
                    .in_set(ClientSet::Camera),
            );
    }
}

fn in_cell_gameplay(state: Res<State<AppState>>, session: Res<Session>) -> bool {
    matches!(state.get(), AppState::Playing | AppState::Dead)
        && session.game != Some(protocol::GameKind::GunLvlUp)
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Projection::Orthographic(OrthographicProjection {
            scale: CELL_START_SCALE,
            ..OrthographicProjection::default_2d()
        }),
        Transform::from_xyz(0.0, 0.0, 1_000.0),
    ));
}

fn clear_visual_components(
    mut commands: Commands,
    mut render: ResMut<RenderState>,
    mut net: ResMut<NetWorld>,
    mut predictor: ResMut<Predictor>,
    mut session: ResMut<Session>,
    state: Res<State<AppState>>,
    mut camera: ResMut<CameraView>,
) {
    let leaving_session = matches!(state.get(), AppState::Connecting | AppState::MainMenu);
    if !leaving_session {
        return;
    }
    let stale_cells: Vec<_> = render.cells.drain().map(|(_, entity)| entity).collect();
    let stale_labels: Vec<_> = render.labels.drain().map(|(_, entity)| entity).collect();
    let stale_food: Vec<_> = render.food.drain().map(|(_, entity)| entity).collect();
    let stale_decorations = std::mem::take(&mut render.decorations);
    for entity in stale_cells
        .into_iter()
        .chain(stale_labels)
        .chain(stale_food)
        .chain(stale_decorations)
    {
        commands.entity(entity).despawn();
    }
    render.bounds = None;
    net.clear();
    predictor.clear();
    *session = Session::default();
    *camera = CameraView::default();
}

fn sync_world_visuals(
    mut commands: Commands,
    net: Res<NetWorld>,
    session: Res<Session>,
    mut render: ResMut<RenderState>,
) {
    let Some(world) = session.world.as_ref() else {
        return;
    };
    let bounds = WorldBounds::from_world(world);
    if render.bounds == Some(bounds) {
        return;
    }
    for entity in render.decorations.drain(..) {
        commands.entity(entity).despawn();
    }
    render.bounds = Some(bounds);

    let center = bounds.center();
    let size = bounds.size();
    render.decorations.push(
        commands
            .spawn((
                Sprite::from_color(BACKGROUND, size + BevyVec2::splat(200.0)),
                Transform::from_xyz(center.x, center.y, -20.0),
            ))
            .id(),
    );

    let step = 500.0;
    let mut x = (bounds.min_x / step).ceil() * step;
    while x <= bounds.max_x {
        render.decorations.push(
            commands
                .spawn((
                    Sprite::from_color(GRID, BevyVec2::new(2.0, size.y)),
                    Transform::from_xyz(x, center.y, -10.0),
                ))
                .id(),
        );
        x += step;
    }
    let mut y = (bounds.min_y / step).ceil() * step;
    while y <= bounds.max_y {
        render.decorations.push(
            commands
                .spawn((
                    Sprite::from_color(GRID, BevyVec2::new(size.x, 2.0)),
                    Transform::from_xyz(center.x, y, -10.0),
                ))
                .id(),
        );
        y += step;
    }

    let thickness = 10.0;
    for (position, wall_size) in [
        (
            BevyVec2::new(center.x, bounds.min_y),
            BevyVec2::new(size.x + thickness, thickness),
        ),
        (
            BevyVec2::new(center.x, bounds.max_y),
            BevyVec2::new(size.x + thickness, thickness),
        ),
        (
            BevyVec2::new(bounds.min_x, center.y),
            BevyVec2::new(thickness, size.y + thickness),
        ),
        (
            BevyVec2::new(bounds.max_x, center.y),
            BevyVec2::new(thickness, size.y + thickness),
        ),
    ] {
        render.decorations.push(
            commands
                .spawn((
                    Sprite::from_color(WALL, wall_size),
                    Transform::from_xyz(position.x, position.y, -5.0),
                ))
                .id(),
        );
    }
    let _ = &net;
}

fn sync_entities(
    mut commands: Commands,
    net: Res<NetWorld>,
    predictor: Res<Predictor>,
    time: Res<Time>,
    mut render: ResMut<RenderState>,
) {
    let now = time.elapsed_secs();
    let local_id = net.local_cell_id();
    let predicted = predictor.cell();

    for (id, remote) in net.cells() {
        let (position, radius) = if Some(*id) == local_id {
            match predicted {
                Some(local) => (local.position, local.radius),
                None => (remote.state.pos, remote.state.radius),
            }
        } else {
            let position = net.render_position(*id, now).unwrap_or(remote.state.pos);
            (position, remote.state.radius)
        };
        let color = cell_color(remote.state.color);
        let scale = (radius * 2.0).max(1.0);
        if let Some(entity) = render.cells.get(id) {
            commands.entity(*entity).insert((
                Sprite::from_color(color, BevyVec2::ONE),
                Transform::from_xyz(position.x, position.y, 1.0).with_scale(BevyVec3::splat(scale)),
            ));
        } else {
            let entity = commands
                .spawn((
                    Sprite::from_color(color, BevyVec2::ONE),
                    Transform::from_xyz(position.x, position.y, 1.0)
                        .with_scale(BevyVec3::splat(scale)),
                ))
                .id();
            render.cells.insert(*id, entity);
        }

        let label_y = position.y + radius + 10.0;
        if let Some(entity) = render.labels.get(id) {
            commands
                .entity(*entity)
                .insert(Transform::from_xyz(position.x, label_y, 2.0));
        } else {
            let entity = commands
                .spawn((
                    Text2d::new(remote.state.name.clone()),
                    TextFont::from_font_size(18.0),
                    TextColor(Color::WHITE),
                    TextLayout::new_with_justify(JustifyText::Center),
                    Transform::from_xyz(position.x, label_y, 2.0),
                ))
                .id();
            render.labels.insert(*id, entity);
        }
    }

    let live_cells: std::collections::BTreeSet<CellId> = net.cells().map(|(id, _)| *id).collect();
    let stale_cells: Vec<CellId> = render
        .cells
        .keys()
        .copied()
        .filter(|id| !live_cells.contains(id))
        .collect();
    for id in stale_cells {
        if let Some(entity) = render.cells.remove(&id) {
            commands.entity(entity).despawn();
        }
        if let Some(entity) = render.labels.remove(&id) {
            commands.entity(entity).despawn();
        }
    }

    for (id, food) in net.food() {
        let scale = (food.radius * 2.0).max(1.0);
        let transform =
            Transform::from_xyz(food.pos.x, food.pos.y, 0.0).with_scale(BevyVec3::splat(scale));
        if let Some(entity) = render.food.get(id) {
            commands.entity(*entity).insert(transform);
        } else {
            let entity = commands
                .spawn((Sprite::from_color(FOOD, BevyVec2::ONE), transform))
                .id();
            render.food.insert(*id, entity);
        }
    }

    let live_food: std::collections::BTreeSet<FoodId> = net.food().map(|(id, _)| *id).collect();
    let stale_food: Vec<FoodId> = render
        .food
        .keys()
        .copied()
        .filter(|id| !live_food.contains(id))
        .collect();
    for id in stale_food {
        if let Some(entity) = render.food.remove(&id) {
            commands.entity(entity).despawn();
        }
    }
}

fn follow_camera(
    time: Res<Time>,
    session: Res<Session>,
    net: Res<NetWorld>,
    predictor: Res<Predictor>,
    mut view: ResMut<CameraView>,
    mut camera: Query<(&mut Transform, &mut Projection), With<Camera2d>>,
    window: Query<&Window, With<PrimaryWindow>>,
) {
    let Some(local) = predictor.cell() else {
        return;
    };
    let Ok((mut transform, mut projection)) = camera.single_mut() else {
        return;
    };
    let Ok(window) = window.single() else {
        return;
    };

    let start_radius = session.world.as_ref().map_or(12.0, |world| {
        radius_for_mass(world.starting_mass, net.sim_config())
    });
    let size_factor = (local.radius / start_radius.max(1.0))
        .sqrt()
        .clamp(1.0, 4.0);
    let target_scale = (CELL_START_SCALE * size_factor).clamp(1.2, 8.0);
    let target = BevyVec2::new(local.position.x, local.position.y);

    let blend = 1.0 - (-10.0 * time.delta_secs()).exp();
    if view.initialized {
        let current_center = view.center;
        view.center += (target - current_center) * blend;
        view.scale += (target_scale - view.scale) * blend;
    } else {
        view.center = target;
        view.scale = target_scale;
        view.initialized = true;
    }

    let Some(world) = session.world.as_ref() else {
        return;
    };
    let bounds = WorldBounds::from_world(world);
    let half_width = window.width() * view.scale * 0.5;
    let half_height = window.height() * view.scale * 0.5;
    let x = clamp_axis(
        view.center.x,
        bounds.min_x + half_width,
        bounds.max_x - half_width,
        (bounds.min_x + bounds.max_x) * 0.5,
    );
    let y = clamp_axis(
        view.center.y,
        bounds.min_y + half_height,
        bounds.max_y - half_height,
        (bounds.min_y + bounds.max_y) * 0.5,
    );
    transform.translation.x = x;
    transform.translation.y = y;
    if let Projection::Orthographic(orthographic) = &mut *projection {
        orthographic.scale = view.scale;
    }
}

fn clamp_axis(value: f32, low: f32, high: f32, center: f32) -> f32 {
    if low <= high {
        value.clamp(low, high)
    } else {
        center
    }
}

fn cell_color(color: protocol::Color) -> Color {
    Color::srgb_u8(color.r, color.g, color.b)
}
