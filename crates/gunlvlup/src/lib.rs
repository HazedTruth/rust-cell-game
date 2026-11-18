pub mod content;

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

pub use protocol::{
    BotDifficulty, BulletId, Color, GunBulletState, GunClassId, GunEvent, GunLeaderboardEntry,
    GunPolygonState, GunStat, GunTankState, GunWorldConfig, PolygonId, SlotId, Tick, Vec2,
};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SimConfig {
    pub world: GunWorldConfig,
}

impl SimConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        let w = &self.world;
        if !w.bounds_min.is_finite()
            || !w.bounds_max.is_finite()
            || w.bounds_max.x <= w.bounds_min.x
            || w.bounds_max.y <= w.bounds_min.y
        {
            return Err(ConfigError::Invalid(
                "world bounds must be finite and non-empty".to_owned(),
            ));
        }
        if w.tick_rate == 0 {
            return Err(ConfigError::Invalid(
                "tick rate must be positive".to_owned(),
            ));
        }
        if w.snapshot_rate == 0 {
            return Err(ConfigError::Invalid(
                "snapshot rate must be positive".to_owned(),
            ));
        }
        if w.max_players == 0 {
            return Err(ConfigError::Invalid(
                "max players must be positive".to_owned(),
            ));
        }
        if w.max_bullets == 0 {
            return Err(ConfigError::Invalid(
                "max bullets must be positive".to_owned(),
            ));
        }
        if !w.aoi_radius.is_finite() || w.aoi_radius <= 0.0 {
            return Err(ConfigError::Invalid(
                "aoi radius must be positive".to_owned(),
            ));
        }
        if w.level_cap == 0 {
            return Err(ConfigError::Invalid(
                "level cap must be positive".to_owned(),
            ));
        }
        if w.points_per_level == 0 {
            return Err(ConfigError::Invalid(
                "points per level must be positive".to_owned(),
            ));
        }
        if w.polygon_target == 0 {
            return Err(ConfigError::Invalid(
                "polygon target must be positive".to_owned(),
            ));
        }
        if w.respawn_delay_ticks == 0 {
            return Err(ConfigError::Invalid(
                "respawn delay must be positive".to_owned(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    Invalid(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) => formatter.write_str(message),
        }
    }
}

impl Error for ConfigError {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TankInput {
    pub move_dir: Vec2,
    pub aim: f32,
    pub firing: bool,
}

impl Default for TankInput {
    fn default() -> Self {
        Self {
            move_dir: Vec2::ZERO,
            aim: 0.0,
            firing: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BotView {
    pub world: GunWorldConfig,
    pub self_tank: Option<GunTankState>,
    pub tanks: Vec<GunTankState>,
    pub bullets: Vec<GunBulletState>,
    pub polygons: Vec<GunPolygonState>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GunBotIntent {
    pub move_dir: Vec2,
    pub aim: f32,
    pub firing: bool,
    pub upgrade: Option<GunStat>,
    pub class: Option<GunClassId>,
}

impl Default for GunBotIntent {
    fn default() -> Self {
        Self {
            move_dir: Vec2::ZERO,
            aim: 0.0,
            firing: false,
            upgrade: None,
            class: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct StatPoints {
    health_regen: u32,
    max_health: u32,
    body_damage: u32,
    bullet_speed: u32,
    bullet_penetration: u32,
    bullet_damage: u32,
    reload: u32,
    movement_speed: u32,
}

impl StatPoints {
    fn inc(&mut self, stat: &GunStat) -> bool {
        let slot = match stat {
            GunStat::HealthRegen => &mut self.health_regen,
            GunStat::MaxHealth => &mut self.max_health,
            GunStat::BodyDamage => &mut self.body_damage,
            GunStat::BulletSpeed => &mut self.bullet_speed,
            GunStat::BulletPenetration => &mut self.bullet_penetration,
            GunStat::BulletDamage => &mut self.bullet_damage,
            GunStat::Reload => &mut self.reload,
            GunStat::MovementSpeed => &mut self.movement_speed,
        };
        if *slot >= content::STAT_CAP {
            return false;
        }
        *slot += 1;
        true
    }
}

#[derive(Debug, Clone)]
struct SlotState {
    name: String,
    color: Color,
    alive: bool,
    pos: Vec2,
    vel: Vec2,
    aim: f32,
    hp: f32,
    max_hp: f32,
    level: u32,
    xp: f32,
    stat_points: u32,
    class: GunClassId,
    kills: u32,
    stats: StatPoints,
    last_shot_tick: u64,
    respawn_at: u64,
    input: TankInput,
}

#[derive(Debug, Clone)]
struct Bullet {
    id: BulletId,
    owner: SlotId,
    pos: Vec2,
    vel: Vec2,
    radius: f32,
    damage: f32,
    penetration: f32,
    life_ticks: u32,
    color: Color,
}

#[derive(Debug, Clone)]
struct Polygon {
    id: PolygonId,
    sides: u8,
    pos: Vec2,
    vel: Vec2,
    hp: f32,
    max_hp: f32,
    radius: f32,
    xp: f32,
    color: Color,
}

#[derive(Debug, Clone)]
pub struct World {
    config: SimConfig,
    tick: Tick,
    rng: Rng,
    next_bullet_id: u64,
    next_polygon_id: u64,
    slots: BTreeMap<SlotId, SlotState>,
    bullets: BTreeMap<BulletId, Bullet>,
    polygons: BTreeMap<PolygonId, Polygon>,
    events: Vec<GunEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    fn next_f32(&mut self) -> f32 {
        let bits = self.next_u64() >> 40;
        bits as f32 / (1_u32 << 24) as f32
    }

    fn range_f32(&mut self, min: f32, max: f32) -> f32 {
        if max <= min {
            return min;
        }
        min + (max - min) * self.next_f32()
    }
}

impl World {
    pub fn new(config: SimConfig, seed: u64) -> Result<Self, ConfigError> {
        config.validate()?;
        content::validate().map_err(ConfigError::Invalid)?;
        let mut world = Self {
            config,
            tick: Tick(0),
            rng: Rng::new(seed),
            next_bullet_id: 1,
            next_polygon_id: 1,
            slots: BTreeMap::new(),
            bullets: BTreeMap::new(),
            polygons: BTreeMap::new(),
            events: Vec::new(),
        };
        world.ensure_polygons();
        Ok(world)
    }

    pub fn config(&self) -> &SimConfig {
        &self.config
    }

    pub fn tick(&self) -> Tick {
        self.tick
    }

    pub fn add_player(&mut self, slot: SlotId, name: String, color: Color) {
        let spawn = self.random_spawn();
        let class = content::CLASS_BASIC;
        let (hp, max_hp) = base_hp(class);
        let state = SlotState {
            name,
            color,
            alive: true,
            pos: spawn,
            vel: Vec2::ZERO,
            aim: 0.0,
            hp,
            max_hp,
            level: 1,
            xp: 0.0,
            stat_points: 0,
            class,
            kills: 0,
            stats: StatPoints::default(),
            last_shot_tick: 0,
            respawn_at: 0,
            input: TankInput::default(),
        };
        self.slots.insert(slot, state);
    }

    pub fn remove_player(&mut self, slot: SlotId) {
        self.slots.remove(&slot);
        self.bullets.retain(|_, b| b.owner != slot);
    }

    pub fn set_input(&mut self, slot: SlotId, input: TankInput) {
        if let Some(s) = self.slots.get_mut(&slot) {
            s.input = input;
        }
    }

    pub fn clear_inputs(&mut self) {
        for s in self.slots.values_mut() {
            s.input = TankInput::default();
        }
    }

    pub fn tick_world(&mut self) {
        self.tick.0 = self.tick.0.saturating_add(1);
        let dt = 1.0 / self.config.world.tick_rate.max(1) as f32;
        self.handle_respawns();
        self.update_tanks(dt);
        self.fire_bullets();
        self.update_bullets(dt);
        self.update_polygons(dt);
        self.resolve_collisions();
        self.ensure_polygons();
    }

    pub fn take_events(&mut self) -> Vec<GunEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn tank(&self, slot: SlotId) -> Option<GunTankState> {
        self.slots.get(&slot).map(|s| self.tank_state(slot, s))
    }

    pub fn tanks(&self) -> Vec<GunTankState> {
        self.slots
            .iter()
            .map(|(id, s)| self.tank_state(*id, s))
            .collect()
    }

    pub fn bullets(&self) -> Vec<GunBulletState> {
        self.bullets
            .values()
            .map(|b| GunBulletState {
                id: b.id,
                owner: b.owner,
                pos: b.pos,
                vel: b.vel,
                radius: b.radius,
                damage: b.damage,
                penetration: b.penetration,
                life_ticks: b.life_ticks,
                color: b.color,
            })
            .collect()
    }

    pub fn polygons(&self) -> Vec<GunPolygonState> {
        self.polygons
            .values()
            .map(|p| GunPolygonState {
                id: p.id,
                sides: p.sides,
                pos: p.pos,
                hp: p.hp,
                max_hp: p.max_hp,
                radius: p.radius,
                xp: p.xp,
                color: p.color,
            })
            .collect()
    }

    pub fn leaderboard(&self) -> Vec<GunLeaderboardEntry> {
        let mut entries: Vec<GunLeaderboardEntry> = self
            .slots
            .iter()
            .map(|(id, s)| GunLeaderboardEntry {
                slot_id: *id,
                name: s.name.clone(),
                score: s.xp.floor().max(0.0) as u32 + s.kills * 1000,
                level: s.level,
                kills: s.kills,
            })
            .collect();
        entries.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then(b.level.cmp(&a.level))
                .then(a.slot_id.cmp(&b.slot_id))
        });
        entries.truncate(10);
        entries
    }

    pub fn respawn(&mut self, slot: SlotId) {
        let Some(s) = self.slots.get_mut(&slot) else {
            return;
        };
        if s.alive || self.tick.0 < s.respawn_at {
            return;
        }
        let spawn = random_spawn_in(&mut self.rng, &self.config.world);
        s.alive = true;
        s.pos = spawn;
        s.vel = Vec2::ZERO;
        let (hp, max_hp) = effective_hp(s.class, s.stats);
        s.max_hp = max_hp;
        s.hp = hp;
        s.input = TankInput::default();
    }

    pub fn upgrade_stat(&mut self, slot: SlotId, stat: GunStat) -> bool {
        let Some(s) = self.slots.get_mut(&slot) else {
            return false;
        };
        if s.stat_points == 0 {
            return false;
        }
        if !s.stats.inc(&stat) {
            return false;
        }
        s.stat_points -= 1;
        if matches!(stat, GunStat::MaxHealth) {
            let (_, max_hp) = effective_hp(s.class, s.stats);
            let ratio = if s.max_hp > 0.0 { s.hp / s.max_hp } else { 1.0 };
            s.max_hp = max_hp;
            s.hp = (max_hp * ratio).clamp(0.0, max_hp);
        }
        true
    }

    pub fn choose_class(&mut self, slot: SlotId, class: GunClassId) -> bool {
        let Some(def) = content::class(class) else {
            return false;
        };
        let Some(s) = self.slots.get_mut(&slot) else {
            return false;
        };
        if !s.alive {
            return false;
        }
        let milestone_ok = class_milestone(s.level, class);
        let prereq_ok = match def.requires {
            Some(req) => s.class == req || (s.class == class),
            None => class == content::CLASS_BASIC,
        };
        if !milestone_ok || !prereq_ok {
            return false;
        }
        let old = s.class;
        s.class = class;
        let (_, max_hp) = effective_hp(class, s.stats);
        let ratio = if s.max_hp > 0.0 { s.hp / s.max_hp } else { 1.0 };
        s.max_hp = max_hp;
        s.hp = (max_hp * ratio).clamp(0.0, max_hp);
        if old != class {
            self.events.push(GunEvent::ClassUnlocked {
                slot_id: slot,
                class,
            });
        }
        true
    }

    pub fn bot_view(&self, slot: SlotId, radius: f32) -> BotView {
        let self_tank = self.tank(slot);
        let center = self_tank.as_ref().map(|t| t.pos).unwrap_or(Vec2::ZERO);
        let r2 = radius.max(0.0) * radius.max(0.0);
        let tanks = self
            .slots
            .iter()
            .filter(|(id, s)| **id != slot && s.alive && dist2(center, s.pos) <= r2)
            .map(|(id, s)| self.tank_state(*id, s))
            .collect();
        let bullets = self
            .bullets
            .values()
            .filter(|b| b.owner != slot && dist2(center, b.pos) <= r2)
            .map(|b| GunBulletState {
                id: b.id,
                owner: b.owner,
                pos: b.pos,
                vel: b.vel,
                radius: b.radius,
                damage: b.damage,
                penetration: b.penetration,
                life_ticks: b.life_ticks,
                color: b.color,
            })
            .collect();
        let polygons = self
            .polygons
            .values()
            .filter(|p| dist2(center, p.pos) <= r2)
            .map(|p| GunPolygonState {
                id: p.id,
                sides: p.sides,
                pos: p.pos,
                hp: p.hp,
                max_hp: p.max_hp,
                radius: p.radius,
                xp: p.xp,
                color: p.color,
            })
            .collect();
        BotView {
            world: self.config.world.clone(),
            self_tank,
            tanks,
            bullets,
            polygons,
        }
    }

    pub fn state_digest(&self) -> u64 {
        let mut h = 0xcbf29ce484222325u64;
        fn mix(h: &mut u64, bytes: &[u8]) {
            for &b in bytes {
                *h ^= b as u64;
                *h = h.wrapping_mul(0x100000001b3);
            }
        }
        mix(&mut h, &self.tick.0.to_le_bytes());
        mix(&mut h, &(self.slots.len() as u64).to_le_bytes());
        for (id, s) in &self.slots {
            mix(&mut h, &id.0.to_le_bytes());
            mix(&mut h, s.name.as_bytes());
            mix(&mut h, &[s.color.r, s.color.g, s.color.b, s.alive as u8]);
            mix(&mut h, &s.pos.x.to_bits().to_le_bytes());
            mix(&mut h, &s.pos.y.to_bits().to_le_bytes());
            mix(&mut h, &s.vel.x.to_bits().to_le_bytes());
            mix(&mut h, &s.vel.y.to_bits().to_le_bytes());
            mix(&mut h, &s.aim.to_bits().to_le_bytes());
            mix(&mut h, &s.hp.to_bits().to_le_bytes());
            mix(&mut h, &s.max_hp.to_bits().to_le_bytes());
            mix(&mut h, &s.level.to_le_bytes());
            mix(&mut h, &s.xp.to_bits().to_le_bytes());
            mix(&mut h, &s.stat_points.to_le_bytes());
            mix(&mut h, &s.class.0.to_le_bytes());
            mix(&mut h, &s.kills.to_le_bytes());
        }
        mix(&mut h, &(self.bullets.len() as u64).to_le_bytes());
        for (id, b) in &self.bullets {
            mix(&mut h, &id.0.to_le_bytes());
            mix(&mut h, &b.owner.0.to_le_bytes());
            mix(&mut h, &b.pos.x.to_bits().to_le_bytes());
            mix(&mut h, &b.pos.y.to_bits().to_le_bytes());
            mix(&mut h, &b.vel.x.to_bits().to_le_bytes());
            mix(&mut h, &b.vel.y.to_bits().to_le_bytes());
            mix(&mut h, &b.radius.to_bits().to_le_bytes());
            mix(&mut h, &b.damage.to_bits().to_le_bytes());
            mix(&mut h, &b.penetration.to_bits().to_le_bytes());
            mix(&mut h, &b.life_ticks.to_le_bytes());
        }
        mix(&mut h, &(self.polygons.len() as u64).to_le_bytes());
        for (id, p) in &self.polygons {
            mix(&mut h, &id.0.to_le_bytes());
            mix(&mut h, &[p.sides]);
            mix(&mut h, &p.pos.x.to_bits().to_le_bytes());
            mix(&mut h, &p.pos.y.to_bits().to_le_bytes());
            mix(&mut h, &p.hp.to_bits().to_le_bytes());
            mix(&mut h, &p.max_hp.to_bits().to_le_bytes());
            mix(&mut h, &p.radius.to_bits().to_le_bytes());
            mix(&mut h, &p.xp.to_bits().to_le_bytes());
        }
        h
    }

    fn tank_state(&self, id: SlotId, s: &SlotState) -> GunTankState {
        GunTankState {
            slot_id: id,
            name: s.name.clone(),
            color: s.color,
            pos: s.pos,
            vel: s.vel,
            aim: s.aim,
            hp: s.hp,
            max_hp: s.max_hp,
            level: s.level,
            xp: s.xp,
            stat_points: s.stat_points,
            class: s.class,
            alive: s.alive,
            kills: s.kills,
        }
    }

    fn handle_respawns(&mut self) {
        let ids: Vec<SlotId> = self.slots.keys().copied().collect();
        for id in ids {
            let Some(s) = self.slots.get_mut(&id) else {
                continue;
            };
            if !s.alive && self.tick.0 >= s.respawn_at {
                let spawn = random_spawn_in(&mut self.rng, &self.config.world);
                s.alive = true;
                s.pos = spawn;
                s.vel = Vec2::ZERO;
                let (hp, max_hp) = effective_hp(s.class, s.stats);
                s.max_hp = max_hp;
                s.hp = hp;
            }
        }
    }

    fn update_tanks(&mut self, dt: f32) {
        let bounds_min = self.config.world.bounds_min;
        let bounds_max = self.config.world.bounds_max;
        for s in self.slots.values_mut() {
            if !s.alive {
                s.vel = Vec2::ZERO;
                continue;
            }
            let def = content::class(s.class).unwrap_or(&content::CLASSES[0]);
            let move_dir = normalize(s.input.move_dir);
            s.aim = s.input.aim;
            let speed = tank_speed(def, s.stats);
            s.vel = move_dir * speed;
            s.pos = (s.pos + s.vel * dt).clamp(bounds_min, bounds_max);
            let regen = 2.0 + s.stats.health_regen as f32 * 0.8;
            s.hp = (s.hp + regen * dt).min(s.max_hp);
        }
    }

    fn fire_bullets(&mut self) {
        let tick = self.tick.0;
        let ids: Vec<SlotId> = self.slots.keys().copied().collect();
        for id in ids {
            let (can_fire, owner_color, class, stats, aim, pos) = {
                let Some(s) = self.slots.get(&id) else {
                    continue;
                };
                if !s.alive || !s.input.firing {
                    continue;
                }
                let def = content::class(s.class).unwrap_or(&content::CLASSES[0]);
                let reload_ticks = barrel_reload_ticks(def, s.stats);
                if tick.saturating_sub(s.last_shot_tick) < reload_ticks {
                    continue;
                }
                (true, s.color, s.class, s.stats, s.aim, s.pos)
            };
            if !can_fire {
                continue;
            }
            if self.bullets.len() as u32 >= self.config.world.max_bullets {
                break;
            }
            if let Some(s) = self.slots.get_mut(&id) {
                s.last_shot_tick = tick;
            }
            let def = content::class(class).unwrap_or(&content::CLASSES[0]);
            for b in def.barrels {
                if self.bullets.len() as u32 >= self.config.world.max_bullets {
                    break;
                }
                let angle = aim + b.angle;
                let dir = Vec2::new(angle.cos(), angle.sin());
                let perp = Vec2::new(-dir.y, dir.x);
                let spawn_pos = pos + dir * b.forward + perp * b.offset;
                let speed = bullet_speed(def, stats) * b.speed_mod;
                let vel = dir * speed;
                let damage = bullet_damage(def, stats) * b.damage_mod;
                let radius = 6.0 * b.size_mod;
                let penetration = 8.0 + stats.bullet_penetration as f32 * 2.0;
                let bullet = Bullet {
                    id: BulletId(self.next_bullet_id),
                    owner: id,
                    pos: spawn_pos,
                    vel,
                    radius,
                    damage,
                    penetration,
                    life_ticks: 60,
                    color: owner_color,
                };
                self.next_bullet_id += 1;
                self.bullets.insert(bullet.id, bullet);
            }
        }
    }

    fn update_bullets(&mut self, dt: f32) {
        let bounds_min = self.config.world.bounds_min;
        let bounds_max = self.config.world.bounds_max;
        let mut expired = Vec::new();
        for (id, b) in &mut self.bullets {
            b.pos = b.pos + b.vel * dt;
            b.life_ticks = b.life_ticks.saturating_sub(1);
            if b.life_ticks == 0
                || b.pos.x < bounds_min.x
                || b.pos.x > bounds_max.x
                || b.pos.y < bounds_min.y
                || b.pos.y > bounds_max.y
            {
                expired.push(*id);
            }
        }
        for id in expired {
            self.bullets.remove(&id);
            self.events.push(GunEvent::BulletExpired { bullet_id: id });
        }
    }

    fn update_polygons(&mut self, dt: f32) {
        let bounds_min = self.config.world.bounds_min;
        let bounds_max = self.config.world.bounds_max;
        for p in self.polygons.values_mut() {
            p.pos = p.pos + p.vel * dt;
            if p.pos.x - p.radius < bounds_min.x || p.pos.x + p.radius > bounds_max.x {
                p.vel.x = -p.vel.x;
                p.pos.x = p
                    .pos
                    .x
                    .clamp(bounds_min.x + p.radius, bounds_max.x - p.radius);
            }
            if p.pos.y - p.radius < bounds_min.y || p.pos.y + p.radius > bounds_max.y {
                p.vel.y = -p.vel.y;
                p.pos.y = p
                    .pos
                    .y
                    .clamp(bounds_min.y + p.radius, bounds_max.y - p.radius);
            }
        }
    }

    fn resolve_collisions(&mut self) {
        self.collide_bullets_polygons();
        self.collide_bullets_tanks();
    }

    fn collide_bullets_polygons(&mut self) {
        let mut dead_bullets = Vec::new();
        let mut dead_polygons = Vec::new();
        let bullet_ids: Vec<BulletId> = self.bullets.keys().copied().collect();
        let grid = build_polygon_grid(&self.polygons);
        for bid in bullet_ids {
            let Some(b) = self.bullets.get(&bid).cloned() else {
                continue;
            };
            if dead_bullets.contains(&bid) {
                continue;
            }
            let candidates = grid.query_circle(b.pos, b.radius + 80.0);
            let mut best: Option<(f32, PolygonId)> = None;
            for pid in candidates {
                if dead_polygons.contains(&pid) {
                    continue;
                }
                let Some(p) = self.polygons.get(&pid) else {
                    continue;
                };
                let r = b.radius + p.radius;
                let d2 = dist2(b.pos, p.pos);
                if d2 <= r * r {
                    let score = d2;
                    if best.map(|x| score < x.0).unwrap_or(true) {
                        best = Some((score, pid));
                    }
                }
            }
            if let Some((_, pid)) = best {
                let mut remove_bullet = false;
                let mut award: Option<(SlotId, f32)> = None;
                if let (Some(bm), Some(pm)) =
                    (self.bullets.get_mut(&bid), self.polygons.get_mut(&pid))
                {
                    let dealt = bm.damage.min(pm.hp);
                    pm.hp -= dealt;
                    bm.penetration -= dealt.max(1.0);
                    if bm.penetration <= 0.0 || bm.life_ticks == 0 {
                        remove_bullet = true;
                    }
                    if pm.hp <= 0.0 {
                        dead_polygons.push(pid);
                        award = Some((bm.owner, pm.xp));
                    }
                }
                if remove_bullet {
                    dead_bullets.push(bid);
                }
                if let Some((owner, xp)) = award {
                    self.award_xp(owner, xp);
                    self.events.push(GunEvent::PolygonDestroyed {
                        polygon_id: pid,
                        xp,
                        killer_slot: owner,
                    });
                }
            }
        }
        dead_bullets.sort_unstable();
        dead_bullets.dedup();
        for id in dead_bullets {
            self.bullets.remove(&id);
        }
        dead_polygons.sort_unstable();
        dead_polygons.dedup();
        for id in dead_polygons {
            self.polygons.remove(&id);
        }
    }

    fn collide_bullets_tanks(&mut self) {
        let mut dead_bullets = Vec::new();
        let bullet_ids: Vec<BulletId> = self.bullets.keys().copied().collect();
        let tank_grid = build_tank_grid(&self.slots);
        for bid in bullet_ids {
            if dead_bullets.contains(&bid) {
                continue;
            }
            let Some(b) = self.bullets.get(&bid).cloned() else {
                continue;
            };
            let candidates = tank_grid.query_circle(b.pos, b.radius + 40.0);
            let mut best: Option<(f32, SlotId)> = None;
            for tid in candidates {
                if tid == b.owner {
                    continue;
                }
                let Some(t) = self.slots.get(&tid) else {
                    continue;
                };
                if !t.alive {
                    continue;
                }
                let tr = tank_radius(t.class);
                let r = b.radius + tr;
                let d2 = dist2(b.pos, t.pos);
                if d2 <= r * r && best.map(|x| d2 < x.0).unwrap_or(true) {
                    best = Some((d2, tid));
                }
            }
            if let Some((_, tid)) = best {
                let mut remove_bullet = false;
                let mut killed = false;
                let mut victim_xp = 0.0;
                if let Some(bm) = self.bullets.get_mut(&bid) {
                    if let Some(ts) = self.slots.get_mut(&tid) {
                        let dealt = bm.damage.min(ts.hp);
                        ts.hp -= dealt;
                        bm.penetration -= dealt.max(1.0);
                        if bm.penetration <= 0.0 {
                            remove_bullet = true;
                        }
                        self.events.push(GunEvent::TankHit {
                            victim_slot: tid,
                            attacker_slot: b.owner,
                            damage: dealt,
                        });
                        if ts.hp <= 0.0 {
                            ts.alive = false;
                            ts.respawn_at =
                                self.tick.0 + self.config.world.respawn_delay_ticks as u64;
                            ts.hp = 0.0;
                            killed = true;
                            victim_xp = (ts.xp * 0.25).max(50.0);
                        }
                    }
                }
                if remove_bullet {
                    dead_bullets.push(bid);
                }
                if killed {
                    self.events.push(GunEvent::TankKilled {
                        killer_slot: b.owner,
                        victim_slot: tid,
                        xp: victim_xp,
                    });
                    self.award_xp(b.owner, victim_xp);
                    if let Some(k) = self.slots.get_mut(&b.owner) {
                        k.kills += 1;
                    }
                }
            }
        }
        dead_bullets.sort_unstable();
        dead_bullets.dedup();
        for id in dead_bullets {
            self.bullets.remove(&id);
        }
    }

    fn award_xp(&mut self, slot: SlotId, xp: f32) {
        let Some(s) = self.slots.get_mut(&slot) else {
            return;
        };
        s.xp += xp.max(0.0);
        while s.level < self.config.world.level_cap {
            let needed = xp_for_level(s.level);
            if s.xp < needed {
                break;
            }
            s.level += 1;
            s.stat_points += self.config.world.points_per_level;
            self.events.push(GunEvent::LevelUp {
                slot_id: slot,
                level: s.level,
            });
        }
    }

    fn ensure_polygons(&mut self) {
        while (self.polygons.len() as u32) < self.config.world.polygon_target {
            self.spawn_polygon();
        }
    }

    fn spawn_polygon(&mut self) {
        let id = PolygonId(self.next_polygon_id);
        self.next_polygon_id += 1;
        let pos = random_spawn_in(&mut self.rng, &self.config.world);
        let roll = self.rng.next_f32();
        let (sides, hp, radius, xp, color) = if roll < 0.6 {
            (3, 20.0, 14.0, 10.0, Color::new(255, 200, 80))
        } else if roll < 0.9 {
            (4, 40.0, 18.0, 25.0, Color::new(255, 120, 80))
        } else {
            (5, 80.0, 24.0, 60.0, Color::new(120, 120, 255))
        };
        let vel = Vec2::new(
            self.rng.range_f32(-20.0, 20.0),
            self.rng.range_f32(-20.0, 20.0),
        );
        self.polygons.insert(
            id,
            Polygon {
                id,
                sides,
                pos,
                vel,
                hp,
                max_hp: hp,
                radius,
                xp,
                color,
            },
        );
    }

    fn random_spawn(&mut self) -> Vec2 {
        random_spawn_in(&mut self.rng, &self.config.world)
    }
}

fn random_spawn_in(rng: &mut Rng, world: &GunWorldConfig) -> Vec2 {
    Vec2::new(
        rng.range_f32(world.bounds_min.x + 50.0, world.bounds_max.x - 50.0),
        rng.range_f32(world.bounds_min.y + 50.0, world.bounds_max.y - 50.0),
    )
}

fn xp_for_level(level: u32) -> f32 {
    50.0 + level as f32 * 25.0
}

fn base_hp(_class: GunClassId) -> (f32, f32) {
    (100.0, 100.0)
}

fn tank_radius(_class: GunClassId) -> f32 {
    20.0
}

fn effective_hp(class: GunClassId, stats: StatPoints) -> (f32, f32) {
    let def = content::class(class).unwrap_or(&content::CLASSES[0]);
    let max_hp = 100.0 * def.max_hp_mod + stats.max_health as f32 * 20.0;
    (max_hp, max_hp)
}

fn tank_speed(def: &content::ClassDef, stats: StatPoints) -> f32 {
    120.0 * def.speed_mod + stats.movement_speed as f32 * 8.0
}

fn bullet_speed(def: &content::ClassDef, stats: StatPoints) -> f32 {
    260.0 * def.bullet_speed_mod + stats.bullet_speed as f32 * 12.0
}

fn bullet_damage(def: &content::ClassDef, stats: StatPoints) -> f32 {
    12.0 * def.bullet_damage_mod + stats.bullet_damage as f32 * 3.0
}

fn barrel_reload_ticks(def: &content::ClassDef, stats: StatPoints) -> u64 {
    let base = 18.0 / def.reload_mod.max(0.1);
    let reduced = (base - stats.reload as f32 * 0.8).max(4.0);
    reduced.round() as u64
}

fn class_milestone(level: u32, class: GunClassId) -> bool {
    match class.0 {
        1 => true,
        2..=6 => level >= 15,
        _ => false,
    }
}

fn normalize(v: Vec2) -> Vec2 {
    if !v.is_finite() {
        return Vec2::ZERO;
    }
    let len = v.length();
    if len <= 1.0 { v } else { v / len }
}

fn dist2(a: Vec2, b: Vec2) -> f32 {
    (a - b).length_squared()
}

fn build_polygon_grid(polygons: &BTreeMap<PolygonId, Polygon>) -> SpatialGrid<PolygonId> {
    let mut grid = SpatialGrid::new(96.0);
    for (id, p) in polygons {
        grid.insert(*id, p.pos);
    }
    grid
}

fn build_tank_grid(slots: &BTreeMap<SlotId, SlotState>) -> SpatialGrid<SlotId> {
    let mut grid = SpatialGrid::new(96.0);
    for (id, s) in slots {
        if s.alive {
            grid.insert(*id, s.pos);
        }
    }
    grid
}

#[derive(Debug, Clone)]
struct SpatialGrid<I: Copy + Ord> {
    cell_size: f32,
    cells: BTreeMap<(i32, i32), Vec<I>>,
}

impl<I: Copy + Ord> SpatialGrid<I> {
    fn new(cell_size: f32) -> Self {
        Self {
            cell_size,
            cells: BTreeMap::new(),
        }
    }
    fn insert(&mut self, id: I, pos: Vec2) {
        if !pos.is_finite() {
            return;
        }
        let key = (
            (pos.x / self.cell_size).floor() as i32,
            (pos.y / self.cell_size).floor() as i32,
        );
        self.cells.entry(key).or_default().push(id);
    }
    fn query_circle(&self, center: Vec2, radius: f32) -> Vec<I> {
        if !center.is_finite() || !radius.is_finite() || radius < 0.0 {
            return Vec::new();
        }
        let min = ((center.x - radius) / self.cell_size).floor() as i32;
        let maxx = ((center.x + radius) / self.cell_size).floor() as i32;
        let miny = ((center.y - radius) / self.cell_size).floor() as i32;
        let maxy = ((center.y + radius) / self.cell_size).floor() as i32;
        let mut out = Vec::new();
        for x in min..=maxx {
            for y in miny..=maxy {
                if let Some(v) = self.cells.get(&(x, y)) {
                    out.extend_from_slice(v);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

pub fn decide_bot(view: &BotView, difficulty: BotDifficulty, seed: &mut u64) -> GunBotIntent {
    let Some(self_tank) = view.self_tank.as_ref().filter(|t| t.alive) else {
        return GunBotIntent::default();
    };

    let mut rng = Rng::new(
        *seed
            ^ (self_tank.slot_id.0 as u64).wrapping_mul(0x9e3779b97f4a7c15)
            ^ view.world.tick_rate as u64,
    );
    *seed = seed.wrapping_add(0xD1B54A32D192ED03);

    let mut intent = GunBotIntent {
        aim: self_tank.aim,
        ..GunBotIntent::default()
    };

    let threat = view
        .bullets
        .iter()
        .filter(|b| b.owner != self_tank.slot_id)
        .min_by(|a, b| {
            dist2(self_tank.pos, a.pos)
                .partial_cmp(&dist2(self_tank.pos, b.pos))
                .unwrap_or(std::cmp::Ordering::Equal)
        });

    let can_dodge = matches!(
        difficulty,
        BotDifficulty::Normal | BotDifficulty::Hard | BotDifficulty::Expert
    );
    if can_dodge {
        if let Some(b) = threat {
            let to_self = self_tank.pos - b.pos;
            let d2 = to_self.length_squared();
            let _speed = b.vel.length().max(1.0);
            let danger_r = match difficulty {
                BotDifficulty::Normal => 160.0,
                BotDifficulty::Hard => 220.0,
                BotDifficulty::Expert => 260.0,
                BotDifficulty::Easy => 0.0,
            };
            if d2 < danger_r * danger_r && b.vel.length_squared() > 1.0 {
                let away = if to_self.length_squared() > 0.001 {
                    to_self.normalized_or_zero()
                } else {
                    Vec2::new(-b.vel.y, b.vel.x).normalized_or_zero()
                };
                let perp = Vec2::new(-b.vel.y, b.vel.x).normalized_or_zero();
                let side = if rng.next_f32() < 0.5 { 1.0 } else { -1.0 };
                intent.move_dir = (away * 0.6 + perp * 0.8 * side).normalized_or_zero();
            }
        }
    }

    let target_poly = view.polygons.iter().min_by(|a, b| {
        dist2(self_tank.pos, a.pos)
            .partial_cmp(&dist2(self_tank.pos, b.pos))
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    if let Some(p) = target_poly {
        let to_target = p.pos - self_tank.pos;
        let dist = to_target.length().max(1.0);
        let bullet_speed_est = 300.0;
        let _lead_t = (dist / bullet_speed_est).clamp(0.0, 1.0);
        let lead_pos = p.pos;
        let aim_vec = lead_pos - self_tank.pos;
        intent.aim = aim_vec.y.atan2(aim_vec.x);
        intent.firing =
            dist < 700.0 || matches!(difficulty, BotDifficulty::Hard | BotDifficulty::Expert);
        if intent.move_dir == Vec2::ZERO {
            let desired = if dist > 250.0 {
                to_target.normalized_or_zero()
            } else if dist < 120.0 {
                -to_target.normalized_or_zero()
            } else {
                Vec2::ZERO
            };
            intent.move_dir = desired;
        }
    } else if intent.move_dir == Vec2::ZERO {
        let a = rng.range_f32(-std::f32::consts::PI, std::f32::consts::PI);
        intent.move_dir = Vec2::new(a.cos(), a.sin()) * 0.5;
    }

    if self_tank.stat_points > 0 {
        intent.upgrade = Some(pick_stat_round_robin(
            self_tank.slot_id,
            self_tank.level,
            seed,
        ));
    }
    if let Some(class) = pick_unlocked_class(self_tank) {
        if class != self_tank.class {
            intent.class = Some(class);
        }
    }

    intent
}

fn pick_stat_round_robin(_slot: SlotId, level: u32, seed: &mut u64) -> GunStat {
    let idx = (*seed as u32).wrapping_add(level) % 8;
    *seed = seed.wrapping_add(1);
    match idx {
        0 => GunStat::MaxHealth,
        1 => GunStat::BulletDamage,
        2 => GunStat::BulletSpeed,
        3 => GunStat::Reload,
        4 => GunStat::BulletPenetration,
        5 => GunStat::MovementSpeed,
        6 => GunStat::HealthRegen,
        _ => GunStat::BodyDamage,
    }
}

fn pick_unlocked_class(tank: &GunTankState) -> Option<GunClassId> {
    if tank.level >= 15 && tank.class == content::CLASS_BASIC {
        return Some(match tank.slot_id.0 % 5 {
            0 => content::CLASS_FIGHTER,
            1 => content::CLASS_SNIPER,
            2 => content::CLASS_TWIN,
            3 => content::CLASS_MACHINE_GUN,
            _ => content::CLASS_QUAD,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_validation() {
        assert!(content::validate().is_ok());
        assert_eq!(content::classes().len(), 6);
        assert_eq!(content::STAT_CAP, 10);
        assert_eq!(content::MAX_LEVEL, 45);
        assert!(content::class(content::CLASS_BASIC).is_some());
        for id in [
            content::CLASS_BASIC,
            content::CLASS_FIGHTER,
            content::CLASS_SNIPER,
            content::CLASS_TWIN,
            content::CLASS_MACHINE_GUN,
            content::CLASS_QUAD,
        ] {
            assert!(content::class(id).is_some());
        }
    }

    #[test]
    fn determinism_same_seed_inputs_same_digest() {
        let mut a = World::new(SimConfig::default(), 42).unwrap();
        let mut b = World::new(SimConfig::default(), 42).unwrap();
        let slot = SlotId(1);
        a.add_player(slot, "p".to_owned(), Color::new(10, 20, 30));
        b.add_player(slot, "p".to_owned(), Color::new(10, 20, 30));
        for i in 0..120 {
            let input = TankInput {
                move_dir: Vec2::new(if i % 2 == 0 { 1.0 } else { -1.0 }, 0.25),
                aim: i as f32 * 0.1,
                firing: i % 3 == 0,
            };
            a.set_input(slot, input);
            b.set_input(slot, input);
            a.tick_world();
            b.tick_world();
            let _ = a.take_events();
            let _ = b.take_events();
        }
        assert_eq!(a.state_digest(), b.state_digest());
        assert_eq!(a.tick(), b.tick());
        assert_eq!(a.tanks().len(), b.tanks().len());
    }

    #[test]
    fn bullet_collision_destroys_polygon_and_grants_xp() {
        let mut world = World::new(SimConfig::default(), 7).unwrap();
        let slot = SlotId(1);
        world.add_player(slot, "shooter".to_owned(), Color::new(255, 0, 0));
        let start_xp = world.tank(slot).unwrap().xp;
        let mut destroyed = false;
        for _ in 0..2000 {
            let Some(tank) = world.tank(slot) else {
                break;
            };
            let Some(target) = world.polygons().into_iter().min_by(|a, b| {
                let da = (a.pos - tank.pos).length_squared();
                let db = (b.pos - tank.pos).length_squared();
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            }) else {
                break;
            };
            let to_target = target.pos - tank.pos;
            let dist = to_target.length();
            let dir = to_target.normalized_or_zero();
            let move_dir = if dist > 180.0 {
                dir
            } else if dist < 80.0 {
                -dir
            } else {
                Vec2::ZERO
            };
            world.set_input(
                slot,
                TankInput {
                    move_dir,
                    aim: dir.y.atan2(dir.x),
                    firing: true,
                },
            );
            world.tick_world();
            let events = world.take_events();
            if events.iter().any(|e| {
                matches!(
                    e,
                    GunEvent::PolygonDestroyed { killer_slot, .. } if *killer_slot == slot
                )
            }) {
                destroyed = true;
                break;
            }
        }
        assert!(destroyed, "expected a polygon to be destroyed");
        assert!(world.tank(slot).unwrap().xp > start_xp);
    }

    #[test]
    fn class_prereq_validation() {
        let mut world = World::new(SimConfig::default(), 9).unwrap();
        let slot = SlotId(1);
        world.add_player(slot, "p".to_owned(), Color::new(1, 2, 3));
        assert!(!world.choose_class(slot, content::CLASS_FIGHTER));
        assert!(!world.choose_class(slot, GunClassId(999)));

        world.award_xp(slot, 50_000.0);
        assert!(world.tank(slot).unwrap().level >= 15);
        assert!(world.choose_class(slot, content::CLASS_FIGHTER));
        assert_eq!(world.tank(slot).unwrap().class, content::CLASS_FIGHTER);
        assert!(!world.choose_class(slot, content::CLASS_SNIPER));
    }

    #[test]
    fn stat_cap_enforced() {
        let mut world = World::new(SimConfig::default(), 11).unwrap();
        let slot = SlotId(1);
        world.add_player(slot, "p".to_owned(), Color::new(1, 2, 3));
        world.award_xp(slot, 100_000.0);
        let mut upgraded = 0;
        for _ in 0..20 {
            if world.upgrade_stat(slot, GunStat::BulletDamage) {
                upgraded += 1;
            }
        }
        assert_eq!(upgraded, content::STAT_CAP);
        assert!(!world.upgrade_stat(slot, GunStat::BulletDamage));
    }

    #[test]
    fn bot_intent_fires_at_nearby_polygon() {
        let tank = GunTankState {
            slot_id: SlotId(1),
            name: "bot".to_owned(),
            color: Color::new(1, 2, 3),
            pos: Vec2::new(0.0, 0.0),
            vel: Vec2::ZERO,
            aim: 0.0,
            hp: 100.0,
            max_hp: 100.0,
            level: 1,
            xp: 0.0,
            stat_points: 0,
            class: content::CLASS_BASIC,
            alive: true,
            kills: 0,
        };
        let polygon = GunPolygonState {
            id: PolygonId(1),
            sides: 4,
            pos: Vec2::new(100.0, 0.0),
            hp: 40.0,
            max_hp: 40.0,
            radius: 18.0,
            xp: 25.0,
            color: Color::new(255, 120, 80),
        };
        let view = BotView {
            world: GunWorldConfig::default(),
            self_tank: Some(tank),
            tanks: Vec::new(),
            bullets: Vec::new(),
            polygons: vec![polygon],
        };
        let mut seed = 123u64;
        let intent = decide_bot(&view, BotDifficulty::Normal, &mut seed);
        assert!(intent.firing);
        assert!(intent.aim.abs() < 0.2);
    }
}
