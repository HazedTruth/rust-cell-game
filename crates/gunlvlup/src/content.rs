use protocol::GunClassId;

/// Barrel configuration for a tank class.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarrelDef {
    /// Lateral offset from tank center.
    pub offset: f32,
    /// Forward muzzle offset.
    pub forward: f32,
    /// Aim angle offset in radians.
    pub angle: f32,
    /// Shot spread in radians.
    pub spread: f32,
    /// Damage multiplier.
    pub damage_mod: f32,
    /// Bullet speed multiplier.
    pub speed_mod: f32,
    /// Bullet size multiplier.
    pub size_mod: f32,
}

/// Tank class definition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClassDef {
    /// Class identifier.
    pub id: GunClassId,
    /// Display name.
    pub name: &'static str,
    /// Progression tier.
    pub tier: u8,
    /// Required prerequisite class.
    pub requires: Option<GunClassId>,
    /// Description shown in UI.
    pub description: &'static str,
    /// Maximum health multiplier.
    pub max_hp_mod: f32,
    /// Movement speed multiplier.
    pub speed_mod: f32,
    /// Reload multiplier.
    pub reload_mod: f32,
    /// Bullet damage multiplier.
    pub bullet_damage_mod: f32,
    /// Bullet speed multiplier.
    pub bullet_speed_mod: f32,
    /// Class barrels.
    pub barrels: &'static [BarrelDef],
}

/// Basic starter tank.
pub const CLASS_BASIC: GunClassId = GunClassId(1);
/// Fighter class.
pub const CLASS_FIGHTER: GunClassId = GunClassId(2);
/// Sniper class.
pub const CLASS_SNIPER: GunClassId = GunClassId(3);
/// Twin class.
pub const CLASS_TWIN: GunClassId = GunClassId(4);
/// Machine gun class.
pub const CLASS_MACHINE_GUN: GunClassId = GunClassId(5);
/// Quad class.
pub const CLASS_QUAD: GunClassId = GunClassId(6);

/// Maximum points per stat.
pub const STAT_CAP: u32 = 10;
/// Maximum player level.
pub const MAX_LEVEL: u32 = 45;

const BASIC_BARRELS: &[BarrelDef] = &[BarrelDef {
    offset: 0.0,
    forward: 28.0,
    angle: 0.0,
    spread: 0.02,
    damage_mod: 1.0,
    speed_mod: 1.0,
    size_mod: 1.0,
}];

const FIGHTER_BARRELS: &[BarrelDef] = &[
    BarrelDef {
        offset: 0.0,
        forward: 30.0,
        angle: 0.0,
        spread: 0.02,
        damage_mod: 1.1,
        speed_mod: 1.1,
        size_mod: 1.0,
    },
    BarrelDef {
        offset: 0.0,
        forward: 22.0,
        angle: std::f32::consts::PI,
        spread: 0.04,
        damage_mod: 0.7,
        speed_mod: 0.9,
        size_mod: 0.9,
    },
];

const SNIPER_BARRELS: &[BarrelDef] = &[BarrelDef {
    offset: 0.0,
    forward: 34.0,
    angle: 0.0,
    spread: 0.005,
    damage_mod: 1.8,
    speed_mod: 1.6,
    size_mod: 1.1,
}];

const TWIN_BARRELS: &[BarrelDef] = &[
    BarrelDef {
        offset: -6.0,
        forward: 28.0,
        angle: 0.0,
        spread: 0.02,
        damage_mod: 0.9,
        speed_mod: 1.0,
        size_mod: 0.95,
    },
    BarrelDef {
        offset: 6.0,
        forward: 28.0,
        angle: 0.0,
        spread: 0.02,
        damage_mod: 0.9,
        speed_mod: 1.0,
        size_mod: 0.95,
    },
];

const MACHINE_GUN_BARRELS: &[BarrelDef] = &[BarrelDef {
    offset: 0.0,
    forward: 28.0,
    angle: 0.0,
    spread: 0.12,
    damage_mod: 0.7,
    speed_mod: 0.95,
    size_mod: 0.9,
}];

const QUAD_BARRELS: &[BarrelDef] = &[
    BarrelDef {
        offset: 0.0,
        forward: 28.0,
        angle: 0.0,
        spread: 0.02,
        damage_mod: 0.85,
        speed_mod: 1.0,
        size_mod: 0.95,
    },
    BarrelDef {
        offset: 0.0,
        forward: 28.0,
        angle: std::f32::consts::FRAC_PI_2,
        spread: 0.02,
        damage_mod: 0.85,
        speed_mod: 1.0,
        size_mod: 0.95,
    },
    BarrelDef {
        offset: 0.0,
        forward: 28.0,
        angle: std::f32::consts::PI,
        spread: 0.02,
        damage_mod: 0.85,
        speed_mod: 1.0,
        size_mod: 0.95,
    },
    BarrelDef {
        offset: 0.0,
        forward: 28.0,
        angle: -std::f32::consts::FRAC_PI_2,
        spread: 0.02,
        damage_mod: 0.85,
        speed_mod: 1.0,
        size_mod: 0.95,
    },
];

/// All available tank classes.
pub static CLASSES: &[ClassDef] = &[
    ClassDef {
        id: CLASS_BASIC,
        name: "Basic",
        tier: 0,
        requires: None,
        description: "Balanced starter tank.",
        max_hp_mod: 1.0,
        speed_mod: 1.0,
        reload_mod: 1.0,
        bullet_damage_mod: 1.0,
        bullet_speed_mod: 1.0,
        barrels: BASIC_BARRELS,
    },
    ClassDef {
        id: CLASS_FIGHTER,
        name: "Fighter",
        tier: 1,
        requires: Some(CLASS_BASIC),
        description: "Faster front cannon with rear fire.",
        max_hp_mod: 1.05,
        speed_mod: 1.15,
        reload_mod: 1.0,
        bullet_damage_mod: 1.05,
        bullet_speed_mod: 1.05,
        barrels: FIGHTER_BARRELS,
    },
    ClassDef {
        id: CLASS_SNIPER,
        name: "Sniper",
        tier: 1,
        requires: Some(CLASS_BASIC),
        description: "Long-range precision shots.",
        max_hp_mod: 1.0,
        speed_mod: 0.95,
        reload_mod: 0.85,
        bullet_damage_mod: 1.4,
        bullet_speed_mod: 1.5,
        barrels: SNIPER_BARRELS,
    },
    ClassDef {
        id: CLASS_TWIN,
        name: "Twin",
        tier: 1,
        requires: Some(CLASS_BASIC),
        description: "Paired cannons for sustained fire.",
        max_hp_mod: 1.0,
        speed_mod: 1.0,
        reload_mod: 1.15,
        bullet_damage_mod: 0.95,
        bullet_speed_mod: 1.0,
        barrels: TWIN_BARRELS,
    },
    ClassDef {
        id: CLASS_MACHINE_GUN,
        name: "Machine Gun",
        tier: 1,
        requires: Some(CLASS_BASIC),
        description: "Rapid inaccurate spray.",
        max_hp_mod: 1.0,
        speed_mod: 1.0,
        reload_mod: 1.6,
        bullet_damage_mod: 0.8,
        bullet_speed_mod: 0.95,
        barrels: MACHINE_GUN_BARRELS,
    },
    ClassDef {
        id: CLASS_QUAD,
        name: "Quad",
        tier: 1,
        requires: Some(CLASS_BASIC),
        description: "Cannons in four directions.",
        max_hp_mod: 1.05,
        speed_mod: 1.0,
        reload_mod: 1.0,
        bullet_damage_mod: 0.9,
        bullet_speed_mod: 1.0,
        barrels: QUAD_BARRELS,
    },
];

/// Returns all class definitions.
#[must_use]
pub fn classes() -> &'static [ClassDef] {
    CLASSES
}

/// Returns a class definition by id.
#[must_use]
pub fn class(id: GunClassId) -> Option<&'static ClassDef> {
    CLASSES.iter().find(|c| c.id == id)
}

/// Validates class content.
pub fn validate() -> Result<(), String> {
    if CLASSES.is_empty() {
        return Err("at least one class is required".to_owned());
    }
    let mut ids = std::collections::BTreeSet::new();
    for def in CLASSES {
        if !ids.insert(def.id) {
            return Err(format!("duplicate class id {}", def.id.0));
        }
        if def.name.is_empty() {
            return Err("class name must not be empty".to_owned());
        }
        if def.barrels.is_empty() {
            return Err(format!("class {} must define barrels", def.name));
        }
        if !def.max_hp_mod.is_finite()
            || !def.speed_mod.is_finite()
            || !def.reload_mod.is_finite()
            || !def.bullet_damage_mod.is_finite()
            || !def.bullet_speed_mod.is_finite()
            || def.max_hp_mod <= 0.0
            || def.speed_mod <= 0.0
            || def.reload_mod <= 0.0
            || def.bullet_damage_mod <= 0.0
            || def.bullet_speed_mod <= 0.0
        {
            return Err(format!("class {} has invalid modifiers", def.name));
        }
    }
    for def in CLASSES {
        if let Some(req) = def.requires {
            if class(req).is_none() {
                return Err(format!(
                    "class {} requires unknown class {}",
                    def.name, req.0
                ));
            }
        }
    }
    if class(CLASS_BASIC).is_none() {
        return Err("basic class is required".to_owned());
    }
    Ok(())
}
