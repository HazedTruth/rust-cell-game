//! GunLvlUp world state, rendering, and input support.

use std::collections::{BTreeMap, HashMap};

use bevy::math::{Vec2 as BevyVec2, Vec3 as BevyVec3};
use bevy::prelude::*;
use bevy::render::camera::Projection;
use bevy::window::PrimaryWindow;
use gunlvlup::content;
use protocol::{
    BulletId, GunBulletState, GunEvent, GunLeaderboardEntry, GunPolygonState, GunTankState,
    GunWorldConfig, PolygonId, SlotId, Tick, Vec2,
};

use crate::transport::Session;
use crate::{AppState, ClientSet};

/// Maximum time bullets are extrapolated from their last snapshot.
pub const GUN_DEAD_RECKONING_HORIZON_SECONDS: f32 = 0.1;

/// Smallest positional correction treated as a visible snap.
pub const GUN_MIN_CORRECTION_DISTANCE: f32 = 2.0;

/// Approximate collision radius of a GunLvlUp tank.
pub const GUN_TANK_RADIUS: f32 = 20.0;

const GUN_BASE_SPEED: f32 = 120.0;
const GUN_BARREL_LENGTH: f32 = 28.0;
const GUN_BARREL_WIDTH: f32 = 6.0;
const GUN_CAMERA_SCALE: f32 = 1.5;
const MAX_GUN_EVENTS: usize = 256;

const BACKGROUND: Color = Color::srgb(0.03, 0.045, 0.06);
const GRID: Color = Color::srgb(0.07, 0.1, 0.13);
const WALL: Color = Color::srgb(0.3, 0.45, 0.65);
const TEXT: Color = Color::srgb(0.9, 0.93, 0.96);
const HP_BACKGROUND: Color = Color::srgb(0.12, 0.15, 0.18);
const MINIMAP_BACKGROUND: Color = Color::srgba(0.03, 0.05, 0.07, 0.82);
const MINIMAP_BORDER: Color = Color::srgb(0.2, 0.3, 0.4);

/// Latest authoritative tank state and the client time it arrived.
#[derive(Debug, Clone)]
pub struct GunRemoteTank {
    /// Latest authoritative state.
    pub state: GunTankState,
    /// Client clock when the state arrived.
    pub received_at: f32,
}

/// Client-side GunLvlUp world state.
#[derive(Debug, Clone, Resource)]
pub struct GunNetWorld {
    config: Option<GunWorldConfig>,
    tick: Tick,
    local_slot: Option<SlotId>,
    tanks: BTreeMap<SlotId, GunRemoteTank>,
    bullets: BTreeMap<BulletId, GunBulletState>,
    polygons: BTreeMap<PolygonId, GunPolygonState>,
    leaderboard: Vec<GunLeaderboardEntry>,
    events: Vec<GunEvent>,
    snapshot_at: f32,
    local_tank: Option<GunTankState>,
    last_acked_seq: u32,
    local_corrections: u64,
}

impl Default for GunNetWorld {
    fn default() -> Self {
        Self {
            config: None,
            tick: Tick(0),
            local_slot: None,
            tanks: BTreeMap::new(),
            bullets: BTreeMap::new(),
            polygons: BTreeMap::new(),
            leaderboard: Vec::new(),
            events: Vec::new(),
            snapshot_at: 0.0,
            local_tank: None,
            last_acked_seq: 0,
            local_corrections: 0,
        }
    }
}

impl GunNetWorld {
    /// Clears all server-derived state.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Sets the local player slot from `Welcome`.
    pub fn set_local_slot(&mut self, slot: SlotId) {
        self.local_slot = Some(slot);
        if self.local_tank.is_none() {
            self.local_tank = self.tanks.get(&slot).map(|remote| remote.state.clone());
        }
    }

    /// Current GunLvlUp configuration.
    #[must_use]
    pub fn config(&self) -> Option<&GunWorldConfig> {
        self.config.as_ref()
    }

    /// Current server tick.
    #[must_use]
    pub fn tick(&self) -> Tick {
        self.tick
    }

    /// Local player slot.
    #[must_use]
    pub fn local_slot(&self) -> Option<SlotId> {
        self.local_slot
    }

    /// Latest predicted local tank.
    #[must_use]
    pub fn local_tank(&self) -> Option<&GunTankState> {
        self.local_tank.as_ref()
    }

    /// Number of local reconciliations that exceeded the snap threshold.
    #[must_use]
    pub fn local_corrections(&self) -> u64 {
        self.local_corrections
    }

    /// Highest input sequence acknowledged by the last snapshot.
    #[must_use]
    pub fn last_acked_seq(&self) -> u32 {
        self.last_acked_seq
    }

    /// All known tanks.
    pub fn tanks(&self) -> impl Iterator<Item = (&SlotId, &GunRemoteTank)> {
        self.tanks.iter()
    }

    /// All known bullets.
    pub fn bullets(&self) -> impl Iterator<Item = (&BulletId, &GunBulletState)> {
        self.bullets.iter()
    }

    /// All known polygons.
    pub fn polygons(&self) -> impl Iterator<Item = (&PolygonId, &GunPolygonState)> {
        self.polygons.iter()
    }

    /// Latest GunLvlUp leaderboard.
    #[must_use]
    pub fn leaderboard(&self) -> &[GunLeaderboardEntry] {
        &self.leaderboard
    }

    /// Recent GunLvlUp events.
    #[must_use]
    pub fn events(&self) -> &[GunEvent] {
        &self.events
    }

    /// Replaces the whole GunLvlUp world from a keyframe.
    pub fn apply_world_init(
        &mut self,
        tick: Tick,
        config: GunWorldConfig,
        tanks: Vec<GunTankState>,
        bullets: Vec<GunBulletState>,
        polygons: Vec<GunPolygonState>,
        now: f32,
    ) {
        self.config = Some(config);
        self.tick = tick;
        self.snapshot_at = now;
        self.events.clear();
        self.tanks.clear();
        self.bullets.clear();
        self.polygons.clear();
        for state in tanks {
            self.tanks.insert(
                state.slot_id,
                GunRemoteTank {
                    state,
                    received_at: now,
                },
            );
        }
        for state in bullets {
            self.bullets.insert(state.id, state);
        }
        for state in polygons {
            self.polygons.insert(state.id, state);
        }
        self.local_tank = self
            .local_slot
            .and_then(|slot| self.tanks.get(&slot))
            .map(|remote| remote.state.clone());
        self.last_acked_seq = 0;
    }

    /// Applies an incremental GunLvlUp snapshot.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_snapshot(
        &mut self,
        tick: Tick,
        acked_input_seq: u32,
        tanks_added: Vec<GunTankState>,
        tanks_updated: Vec<GunTankState>,
        tanks_removed: Vec<SlotId>,
        bullets_added: Vec<GunBulletState>,
        bullets_updated: Vec<GunBulletState>,
        bullets_removed: Vec<BulletId>,
        polygons_added: Vec<GunPolygonState>,
        polygons_updated: Vec<GunPolygonState>,
        polygons_removed: Vec<PolygonId>,
        events: Vec<GunEvent>,
        now: f32,
    ) {
        self.tick = tick;
        self.snapshot_at = now;
        for slot in tanks_removed {
            self.tanks.remove(&slot);
        }
        for state in tanks_added.into_iter().chain(tanks_updated) {
            self.tanks.insert(
                state.slot_id,
                GunRemoteTank {
                    state,
                    received_at: now,
                },
            );
        }
        for id in bullets_removed {
            self.bullets.remove(&id);
        }
        for state in bullets_added.into_iter().chain(bullets_updated) {
            self.bullets.insert(state.id, state);
        }
        for id in polygons_removed {
            self.polygons.remove(&id);
        }
        for state in polygons_added.into_iter().chain(polygons_updated) {
            self.polygons.insert(state.id, state);
        }
        if !events.is_empty() {
            self.events.extend(events);
            if self.events.len() > MAX_GUN_EVENTS {
                let excess = self.events.len() - MAX_GUN_EVENTS;
                self.events.drain(..excess);
            }
        }
        self.reconcile_local(acked_input_seq);
    }

    /// Replaces the leaderboard.
    pub fn apply_leaderboard(&mut self, entries: Vec<GunLeaderboardEntry>) {
        self.leaderboard = entries;
    }

    /// Adds the local tank after a respawn.
    pub fn apply_respawn(&mut self, tank: GunTankState, now: f32) {
        self.tanks.insert(
            tank.slot_id,
            GunRemoteTank {
                state: tank.clone(),
                received_at: now,
            },
        );
        self.local_tank = Some(tank);
    }

    /// Marks the local tank as dead while retaining its progression summary.
    pub fn mark_local_dead(&mut self) {
        if let Some(tank) = self.local_tank.as_mut() {
            tank.alive = false;
            tank.hp = 0.0;
            tank.vel = Vec2::ZERO;
        }
        if let Some(remote) = self.local_slot.and_then(|slot| self.tanks.get_mut(&slot)) {
            remote.state.alive = false;
            remote.state.hp = 0.0;
            remote.state.vel = Vec2::ZERO;
        }
    }

    /// Predicts the local tank from input until the next snapshot.
    pub fn predict_local(&mut self, move_dir: Vec2, aim: f32, dt: f32) {
        let Some(tank) = self.local_tank.as_mut() else {
            return;
        };
        if !tank.alive {
            return;
        }
        tank.aim = aim;
        let direction = move_dir.normalized_or_zero();
        let speed = if tank.vel.length() > 1.0 {
            tank.vel.length()
        } else {
            GUN_BASE_SPEED
        };
        tank.vel = direction * speed;
        tank.pos = tank.pos + tank.vel * dt;
        if let Some(config) = self.config.as_ref() {
            tank.pos = tank.pos.clamp(config.bounds_min, config.bounds_max);
        }
    }

    /// Dead-reckoned bullet position at the given client time.
    #[must_use]
    pub fn bullet_position(&self, id: BulletId, now: f32) -> Option<Vec2> {
        let bullet = self.bullets.get(&id)?;
        Some(dead_reckon_bullet(bullet, self.snapshot_at, now))
    }

    /// Dead-reckoned render position for a remote tank.
    #[must_use]
    pub fn tank_position(&self, slot: SlotId, now: f32) -> Option<Vec2> {
        let remote = self.tanks.get(&slot)?;
        let age = (now - remote.received_at).clamp(0.0, GUN_DEAD_RECKONING_HORIZON_SECONDS);
        Some(remote.state.pos + remote.state.vel * age)
    }

    fn reconcile_local(&mut self, acked_input_seq: u32) {
        let Some(slot) = self.local_slot else {
            return;
        };
        let Some(authoritative) = self.tanks.get(&slot).map(|remote| remote.state.clone()) else {
            return;
        };
        if let Some(predicted) = self.local_tank.as_ref() {
            let distance = horizontal_distance(predicted.pos, authoritative.pos);
            if distance > correction_threshold() {
                self.local_corrections = self.local_corrections.saturating_add(1);
            }
        }
        self.local_tank = Some(authoritative);
        self.last_acked_seq = acked_input_seq;
    }
}

/// Computes a bullet's extrapolated position.
#[must_use]
pub fn dead_reckon_bullet(bullet: &GunBulletState, snapshot_at: f32, now: f32) -> Vec2 {
    let age = (now - snapshot_at).clamp(0.0, GUN_DEAD_RECKONING_HORIZON_SECONDS);
    bullet.pos + bullet.vel * age
}

/// Computes the visible-snap threshold for the local tank.
#[must_use]
pub fn correction_threshold() -> f32 {
    GUN_MIN_CORRECTION_DISTANCE.max(GUN_TANK_RADIUS * 0.1)
}

/// Displays a GunLvlUp class name.
#[must_use]
pub fn class_name(class: protocol::GunClassId) -> &'static str {
    content::class(class).map_or("Unknown", |definition| definition.name)
}

fn horizontal_distance(a: Vec2, b: Vec2) -> f32 {
    let delta = a - b;
    (delta.x * delta.x + delta.y * delta.y).sqrt()
}

struct GunTankVisual {
    body: Entity,
    barrel: Entity,
    hp_background: Entity,
    hp_foreground: Entity,
    label: Entity,
}

#[derive(Resource, Default)]
struct GunRenderState {
    world_config: Option<GunWorldConfig>,
    decorations: Vec<Entity>,
    tanks: HashMap<SlotId, GunTankVisual>,
    bullets: HashMap<BulletId, Entity>,
    polygons: HashMap<PolygonId, Entity>,
    minimap_tanks: HashMap<SlotId, Entity>,
    minimap_polygons: HashMap<PolygonId, Entity>,
}

#[derive(Resource)]
struct GunCameraView {
    initialized: bool,
    center: BevyVec2,
    scale: f32,
}

impl Default for GunCameraView {
    fn default() -> Self {
        Self {
            initialized: false,
            center: BevyVec2::ZERO,
            scale: GUN_CAMERA_SCALE,
        }
    }
}

#[derive(Component)]
struct GunMinimapRoot;

/// GunLvlUp rendering and camera plugin.
pub struct GunPlugin;

impl Plugin for GunPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GunNetWorld>()
            .init_resource::<GunRenderState>()
            .init_resource::<GunCameraView>()
            .add_systems(OnEnter(AppState::Playing), setup_minimap)
            .add_systems(OnExit(AppState::Playing), despawn_minimap)
            .add_systems(Update, clear_gun_visuals)
            .add_systems(
                Update,
                (sync_gun_world, sync_gun_entities, sync_minimap)
                    .chain()
                    .run_if(in_gun_gameplay)
                    .in_set(ClientSet::Render),
            )
            .add_systems(
                Update,
                follow_gun_camera
                    .run_if(in_gun_gameplay)
                    .in_set(ClientSet::Camera),
            );
    }
}

fn in_gun_gameplay(state: Res<State<AppState>>, session: Res<Session>) -> bool {
    matches!(state.get(), AppState::Playing | AppState::Dead)
        && session.game == Some(protocol::GameKind::GunLvlUp)
}

fn clear_gun_visuals(
    mut commands: Commands,
    state: Res<State<AppState>>,
    mut render: ResMut<GunRenderState>,
    mut gun: ResMut<GunNetWorld>,
    mut camera: ResMut<GunCameraView>,
) {
    if !matches!(state.get(), AppState::Connecting | AppState::MainMenu) {
        return;
    }
    let decorations = std::mem::take(&mut render.decorations);
    let tanks: Vec<_> = render
        .tanks
        .drain()
        .flat_map(|(_, visual)| {
            [
                visual.body,
                visual.barrel,
                visual.hp_background,
                visual.hp_foreground,
                visual.label,
            ]
        })
        .collect();
    let bullets: Vec<_> = render.bullets.drain().map(|(_, entity)| entity).collect();
    let polygons: Vec<_> = render.polygons.drain().map(|(_, entity)| entity).collect();
    let minimap_tanks: Vec<_> = render
        .minimap_tanks
        .drain()
        .map(|(_, entity)| entity)
        .collect();
    let minimap_polygons: Vec<_> = render
        .minimap_polygons
        .drain()
        .map(|(_, entity)| entity)
        .collect();
    for entity in decorations
        .into_iter()
        .chain(tanks)
        .chain(bullets)
        .chain(polygons)
        .chain(minimap_tanks)
        .chain(minimap_polygons)
    {
        commands.entity(entity).despawn();
    }
    render.world_config = None;
    gun.clear();
    *camera = GunCameraView::default();
}

fn setup_minimap(mut commands: Commands, session: Res<Session>) {
    if session.game != Some(protocol::GameKind::GunLvlUp) {
        return;
    }
    commands
        .spawn((
            GunMinimapRoot,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(18.0),
                bottom: Val::Px(18.0),
                width: Val::Px(170.0),
                height: Val::Px(170.0),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(MINIMAP_BACKGROUND),
            BorderColor(MINIMAP_BORDER),
            BorderRadius::all(Val::Px(8.0)),
        ))
        .with_children(|root| {
            root.spawn((
                Text::new("MINIMAP"),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(6.0),
                    top: Val::Px(4.0),
                    ..default()
                },
                TextFont::from_font_size(10.0),
                TextColor(TEXT),
            ));
        });
}

fn despawn_minimap(
    mut commands: Commands,
    roots: Query<Entity, With<GunMinimapRoot>>,
    mut render: ResMut<GunRenderState>,
) {
    for entity in &roots {
        commands.entity(entity).despawn();
    }
    render.minimap_tanks.clear();
    render.minimap_polygons.clear();
}

fn sync_gun_world(
    mut commands: Commands,
    gun: Res<GunNetWorld>,
    mut render: ResMut<GunRenderState>,
) {
    let Some(config) = gun.config() else {
        return;
    };
    if render.world_config.as_ref() == Some(config) {
        return;
    }
    for entity in render.decorations.drain(..) {
        commands.entity(entity).despawn();
    }
    render.world_config = Some(config.clone());

    let center = BevyVec2::new(
        (config.bounds_min.x + config.bounds_max.x) * 0.5,
        (config.bounds_min.y + config.bounds_max.y) * 0.5,
    );
    let size = BevyVec2::new(
        config.bounds_max.x - config.bounds_min.x,
        config.bounds_max.y - config.bounds_min.y,
    );
    render.decorations.push(
        commands
            .spawn((
                Sprite::from_color(BACKGROUND, size + BevyVec2::splat(200.0)),
                Transform::from_xyz(center.x, center.y, -20.0),
            ))
            .id(),
    );

    let step = 500.0;
    let mut x = (config.bounds_min.x / step).ceil() * step;
    while x <= config.bounds_max.x {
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
    let mut y = (config.bounds_min.y / step).ceil() * step;
    while y <= config.bounds_max.y {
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
            BevyVec2::new(center.x, config.bounds_min.y),
            BevyVec2::new(size.x + thickness, thickness),
        ),
        (
            BevyVec2::new(center.x, config.bounds_max.y),
            BevyVec2::new(size.x + thickness, thickness),
        ),
        (
            BevyVec2::new(config.bounds_min.x, center.y),
            BevyVec2::new(thickness, size.y + thickness),
        ),
        (
            BevyVec2::new(config.bounds_max.x, center.y),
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
}

fn sync_gun_entities(
    mut commands: Commands,
    gun: Res<GunNetWorld>,
    time: Res<Time>,
    mut render: ResMut<GunRenderState>,
) {
    let now = time.elapsed_secs();
    let local = gun.local_tank();

    for (slot, remote) in gun.tanks() {
        if !remote.state.alive {
            continue;
        }
        let position = if Some(*slot) == gun.local_slot() {
            local.map_or(remote.state.pos, |tank| tank.pos)
        } else {
            gun.tank_position(*slot, now).unwrap_or(remote.state.pos)
        };
        let color = tank_color(remote.state.color);
        let body_scale = (GUN_TANK_RADIUS * 2.0).max(1.0);
        let body_transform = Transform::from_xyz(position.x, position.y, 1.0)
            .with_scale(BevyVec3::splat(body_scale));
        let direction = BevyVec2::new(remote.state.aim.cos(), remote.state.aim.sin());
        let barrel_position =
            BevyVec2::new(position.x, position.y) + direction * (GUN_BARREL_LENGTH * 0.5);
        let barrel_transform = Transform::from_xyz(barrel_position.x, barrel_position.y, 1.5)
            .with_rotation(Quat::from_rotation_z(
                remote.state.aim - std::f32::consts::FRAC_PI_2,
            ));

        if let Some(visual) = render.tanks.get(slot) {
            commands
                .entity(visual.body)
                .insert((Sprite::from_color(color, BevyVec2::ONE), body_transform));
            commands.entity(visual.barrel).insert((
                Sprite::from_color(color, BevyVec2::new(GUN_BARREL_WIDTH, GUN_BARREL_LENGTH)),
                barrel_transform,
            ));
        } else {
            let body = commands
                .spawn((Sprite::from_color(color, BevyVec2::ONE), body_transform))
                .id();
            let barrel = commands
                .spawn((
                    Sprite::from_color(color, BevyVec2::new(GUN_BARREL_WIDTH, GUN_BARREL_LENGTH)),
                    barrel_transform,
                ))
                .id();
            let hp_background = commands
                .spawn((
                    Sprite::from_color(HP_BACKGROUND, BevyVec2::new(44.0, 6.0)),
                    Transform::from_xyz(position.x, position.y + GUN_TANK_RADIUS + 16.0, 3.0),
                ))
                .id();
            let hp_foreground = commands
                .spawn((
                    Sprite::from_color(HP_BACKGROUND, BevyVec2::new(44.0, 6.0)),
                    Transform::from_xyz(position.x, position.y + GUN_TANK_RADIUS + 16.0, 3.5),
                ))
                .id();
            let label = commands
                .spawn((
                    Text2d::new(remote.state.name.clone()),
                    TextFont::from_font_size(14.0),
                    TextColor(Color::WHITE),
                    TextLayout::new_with_justify(JustifyText::Center),
                    Transform::from_xyz(position.x, position.y + GUN_TANK_RADIUS + 28.0, 4.0),
                ))
                .id();
            render.tanks.insert(
                *slot,
                GunTankVisual {
                    body,
                    barrel,
                    hp_background,
                    hp_foreground,
                    label,
                },
            );
        }

        if let Some(visual) = render.tanks.get(slot) {
            let ratio = if remote.state.max_hp > 0.0 {
                (remote.state.hp / remote.state.max_hp).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let width = 44.0 * ratio;
            commands
                .entity(visual.hp_background)
                .insert(Transform::from_xyz(
                    position.x,
                    position.y + GUN_TANK_RADIUS + 16.0,
                    3.0,
                ));
            commands.entity(visual.hp_foreground).insert((
                Sprite::from_color(hp_color(ratio), BevyVec2::new(width.max(1.0), 5.0)),
                Transform::from_xyz(
                    position.x - 22.0 + width * 0.5,
                    position.y + GUN_TANK_RADIUS + 16.0,
                    3.5,
                ),
            ));
            commands.entity(visual.label).insert(Transform::from_xyz(
                position.x,
                position.y + GUN_TANK_RADIUS + 28.0,
                4.0,
            ));
        }
    }

    let live_tanks: std::collections::BTreeSet<SlotId> = gun
        .tanks()
        .filter(|(_, remote)| remote.state.alive)
        .map(|(slot, _)| *slot)
        .collect();
    let stale_tanks: Vec<SlotId> = render
        .tanks
        .keys()
        .copied()
        .filter(|slot| !live_tanks.contains(slot))
        .collect();
    for slot in stale_tanks {
        if let Some(visual) = render.tanks.remove(&slot) {
            for entity in [
                visual.body,
                visual.barrel,
                visual.hp_background,
                visual.hp_foreground,
                visual.label,
            ] {
                commands.entity(entity).despawn();
            }
        }
    }

    for (id, bullet) in gun.bullets() {
        let position = gun.bullet_position(*id, now).unwrap_or(bullet.pos);
        let size = (bullet.radius * 2.0).max(2.0);
        let transform = Transform::from_xyz(position.x, position.y, 2.0);
        if let Some(entity) = render.bullets.get(id) {
            commands.entity(*entity).insert((
                Sprite::from_color(tank_color(bullet.color), BevyVec2::splat(size)),
                transform,
            ));
        } else {
            let entity = commands
                .spawn((
                    Sprite::from_color(tank_color(bullet.color), BevyVec2::splat(size)),
                    transform,
                ))
                .id();
            render.bullets.insert(*id, entity);
        }
    }
    let live_bullets: std::collections::BTreeSet<BulletId> =
        gun.bullets().map(|(id, _)| *id).collect();
    let stale_bullets: Vec<BulletId> = render
        .bullets
        .keys()
        .copied()
        .filter(|id| !live_bullets.contains(id))
        .collect();
    for id in stale_bullets {
        if let Some(entity) = render.bullets.remove(&id) {
            commands.entity(entity).despawn();
        }
    }

    for (id, polygon) in gun.polygons() {
        let size = (polygon.radius * 2.0).max(4.0);
        let transform = Transform::from_xyz(polygon.pos.x, polygon.pos.y, 0.5)
            .with_rotation(Quat::from_rotation_z(id.0 as f32 * 0.7));
        if let Some(entity) = render.polygons.get(id) {
            commands.entity(*entity).insert((
                Sprite::from_color(tank_color(polygon.color), BevyVec2::splat(size)),
                transform,
            ));
        } else {
            let entity = commands
                .spawn((
                    Sprite::from_color(tank_color(polygon.color), BevyVec2::splat(size)),
                    transform,
                ))
                .id();
            render.polygons.insert(*id, entity);
        }
    }
    let live_polygons: std::collections::BTreeSet<PolygonId> =
        gun.polygons().map(|(id, _)| *id).collect();
    let stale_polygons: Vec<PolygonId> = render
        .polygons
        .keys()
        .copied()
        .filter(|id| !live_polygons.contains(id))
        .collect();
    for id in stale_polygons {
        if let Some(entity) = render.polygons.remove(&id) {
            commands.entity(entity).despawn();
        }
    }
}

fn sync_minimap(
    mut commands: Commands,
    gun: Res<GunNetWorld>,
    roots: Query<Entity, With<GunMinimapRoot>>,
    mut render: ResMut<GunRenderState>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    let Some(config) = gun.config() else {
        return;
    };
    let local_slot = gun.local_slot();

    for (slot, remote) in gun.tanks() {
        if !remote.state.alive {
            continue;
        }
        let (left, top) = minimap_position(config, remote.state.pos);
        let color = if Some(*slot) == local_slot {
            Color::WHITE
        } else {
            tank_color(remote.state.color)
        };
        if let Some(entity) = render.minimap_tanks.get(slot) {
            commands.entity(*entity).insert((
                Node {
                    left,
                    top,
                    ..default()
                },
                BackgroundColor(color),
            ));
        } else {
            let entity = commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        width: Val::Px(6.0),
                        height: Val::Px(6.0),
                        left,
                        top,
                        ..default()
                    },
                    BackgroundColor(color),
                    BorderRadius::all(Val::Px(3.0)),
                ))
                .id();
            commands.entity(root).add_child(entity);
            render.minimap_tanks.insert(*slot, entity);
        }
    }

    let live_tanks: std::collections::BTreeSet<SlotId> = gun
        .tanks()
        .filter(|(_, remote)| remote.state.alive)
        .map(|(slot, _)| *slot)
        .collect();
    let stale_tanks: Vec<SlotId> = render
        .minimap_tanks
        .keys()
        .copied()
        .filter(|slot| !live_tanks.contains(slot))
        .collect();
    for slot in stale_tanks {
        if let Some(entity) = render.minimap_tanks.remove(&slot) {
            commands.entity(entity).despawn();
        }
    }

    for (id, polygon) in gun.polygons() {
        let (left, top) = minimap_position(config, polygon.pos);
        if let Some(entity) = render.minimap_polygons.get(id) {
            commands.entity(*entity).insert(Node {
                left,
                top,
                ..default()
            });
        } else {
            let entity = commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        width: Val::Px(3.0),
                        height: Val::Px(3.0),
                        left,
                        top,
                        ..default()
                    },
                    BackgroundColor(tank_color(polygon.color)),
                    BorderRadius::all(Val::Px(1.5)),
                ))
                .id();
            commands.entity(root).add_child(entity);
            render.minimap_polygons.insert(*id, entity);
        }
    }

    let live_polygons: std::collections::BTreeSet<PolygonId> =
        gun.polygons().map(|(id, _)| *id).collect();
    let stale_polygons: Vec<PolygonId> = render
        .minimap_polygons
        .keys()
        .copied()
        .filter(|id| !live_polygons.contains(id))
        .collect();
    for id in stale_polygons {
        if let Some(entity) = render.minimap_polygons.remove(&id) {
            commands.entity(entity).despawn();
        }
    }
}

fn follow_gun_camera(
    time: Res<Time>,
    gun: Res<GunNetWorld>,
    mut view: ResMut<GunCameraView>,
    mut camera: Query<(&mut Transform, &mut Projection), With<Camera2d>>,
    window: Query<&Window, With<PrimaryWindow>>,
) {
    let Some(local) = gun.local_tank().filter(|tank| tank.alive) else {
        return;
    };
    let Ok((mut transform, mut projection)) = camera.single_mut() else {
        return;
    };

    let target = BevyVec2::new(local.pos.x, local.pos.y);
    let blend = 1.0 - (-10.0 * time.delta_secs()).exp();
    if view.initialized {
        let current = view.center;
        view.center += (target - current) * blend;
        view.scale += (GUN_CAMERA_SCALE - view.scale) * blend;
    } else {
        view.center = target;
        view.scale = GUN_CAMERA_SCALE;
        view.initialized = true;
    }

    let (x, y) = if let (Some(config), Ok(window)) = (gun.config(), window.single()) {
        let half_width = window.width() * view.scale * 0.5;
        let half_height = window.height() * view.scale * 0.5;
        (
            clamp_axis(
                view.center.x,
                config.bounds_min.x + half_width,
                config.bounds_max.x - half_width,
                (config.bounds_min.x + config.bounds_max.x) * 0.5,
            ),
            clamp_axis(
                view.center.y,
                config.bounds_min.y + half_height,
                config.bounds_max.y - half_height,
                (config.bounds_min.y + config.bounds_max.y) * 0.5,
            ),
        )
    } else {
        (view.center.x, view.center.y)
    };

    transform.translation.x = x;
    transform.translation.y = y;
    if let Projection::Orthographic(orthographic) = &mut *projection {
        orthographic.scale = view.scale;
    }
}

fn minimap_position(config: &GunWorldConfig, position: Vec2) -> (Val, Val) {
    let width = (config.bounds_max.x - config.bounds_min.x).max(1.0);
    let height = (config.bounds_max.y - config.bounds_min.y).max(1.0);
    let x = ((position.x - config.bounds_min.x) / width).clamp(0.0, 1.0);
    let y = ((position.y - config.bounds_min.y) / height).clamp(0.0, 1.0);
    (Val::Percent(x * 100.0), Val::Percent((1.0 - y) * 100.0))
}

fn clamp_axis(value: f32, low: f32, high: f32, center: f32) -> f32 {
    if low <= high {
        value.clamp(low, high)
    } else {
        center
    }
}

fn tank_color(color: protocol::Color) -> Color {
    Color::srgb_u8(color.r, color.g, color.b)
}

fn hp_color(ratio: f32) -> Color {
    Color::srgb(1.0 - ratio, 0.35 + ratio * 0.55, 0.25)
}

#[cfg(test)]
mod tests {
    use super::{GUN_DEAD_RECKONING_HORIZON_SECONDS, GunNetWorld, dead_reckon_bullet};
    use protocol::{
        BulletId, Color, GunBulletState, GunPolygonState, GunTankState, GunWorldConfig, PolygonId,
        SlotId, Tick, Vec2,
    };

    fn tank(slot: u32, position: Vec2) -> GunTankState {
        GunTankState {
            slot_id: SlotId(slot),
            name: format!("tank-{slot}"),
            color: Color::new(10, 20, 30),
            pos: position,
            vel: Vec2::ZERO,
            aim: 0.0,
            hp: 100.0,
            max_hp: 100.0,
            level: 1,
            xp: 0.0,
            stat_points: 0,
            class: protocol::GunClassId(1),
            alive: true,
            kills: 0,
        }
    }

    fn bullet(id: u64, position: Vec2, velocity: Vec2) -> GunBulletState {
        GunBulletState {
            id: BulletId(id),
            owner: SlotId(1),
            pos: position,
            vel: velocity,
            radius: 4.0,
            damage: 10.0,
            penetration: 5.0,
            life_ticks: 60,
            color: Color::new(200, 100, 50),
        }
    }

    fn polygon(id: u64, position: Vec2) -> GunPolygonState {
        GunPolygonState {
            id: PolygonId(id),
            sides: 4,
            pos: position,
            hp: 20.0,
            max_hp: 20.0,
            radius: 14.0,
            xp: 10.0,
            color: Color::new(255, 200, 80),
        }
    }

    #[test]
    fn delta_snapshots_add_update_and_remove_entities() {
        let mut world = GunNetWorld::default();
        world.set_local_slot(SlotId(1));
        world.apply_world_init(
            Tick(1),
            GunWorldConfig::default(),
            vec![tank(1, Vec2::ZERO), tank(2, Vec2::new(10.0, 0.0))],
            vec![bullet(1, Vec2::ZERO, Vec2::new(100.0, 0.0))],
            vec![polygon(1, Vec2::new(30.0, 0.0))],
            1.0,
        );
        assert_eq!(world.tanks().count(), 2);
        assert_eq!(world.local_tank().unwrap().slot_id, SlotId(1));

        world.apply_snapshot(
            Tick(2),
            4,
            vec![tank(3, Vec2::new(5.0, 5.0))],
            vec![tank(1, Vec2::new(2.0, 0.0))],
            vec![SlotId(2)],
            vec![bullet(2, Vec2::new(1.0, 1.0), Vec2::new(0.0, 100.0))],
            vec![],
            vec![BulletId(1)],
            vec![],
            vec![polygon(1, Vec2::new(35.0, 0.0))],
            vec![PolygonId(9)],
            vec![],
            2.0,
        );

        assert_eq!(world.tanks().count(), 2);
        assert!(world.tanks().all(|(slot, _)| *slot != SlotId(2)));
        assert_eq!(world.bullets().count(), 1);
        assert!(world.bullets().all(|(id, _)| *id == BulletId(2)));
        assert_eq!(world.polygons().count(), 1);
        assert_eq!(world.local_tank().unwrap().pos, Vec2::new(2.0, 0.0));
        assert_eq!(world.last_acked_seq(), 4);
    }

    #[test]
    fn bullets_dead_reckon_until_the_horizon() {
        let state = bullet(1, Vec2::new(10.0, 0.0), Vec2::new(100.0, 0.0));
        let halfway =
            dead_reckon_bullet(&state, 5.0, 5.0 + GUN_DEAD_RECKONING_HORIZON_SECONDS / 2.0);
        let held = dead_reckon_bullet(&state, 5.0, 15.0);
        assert!((halfway.x - 15.0).abs() < 0.001);
        assert!((held.x - 20.0).abs() < 0.001);
    }

    #[test]
    fn local_prediction_reconciles_to_authoritative_tank() {
        let mut world = GunNetWorld::default();
        world.set_local_slot(SlotId(1));
        world.apply_world_init(
            Tick(1),
            GunWorldConfig::default(),
            vec![tank(1, Vec2::ZERO)],
            vec![],
            vec![],
            0.0,
        );

        world.predict_local(Vec2::new(1.0, 0.0), 0.5, 0.5);
        assert!(world.local_tank().unwrap().pos.x > 0.0);

        world.apply_snapshot(
            Tick(2),
            1,
            vec![],
            vec![tank(1, Vec2::new(50.0, 10.0))],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            1.0,
        );

        assert_eq!(world.local_tank().unwrap().pos, Vec2::new(50.0, 10.0));
        assert_eq!(world.local_tank().unwrap().aim, 0.0);
        assert_eq!(world.local_corrections(), 1);
    }
}
