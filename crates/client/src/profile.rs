//! Player identity choices shown in the main menu.

use bevy::prelude::Resource;
use protocol::Color;

/// Names available in the MVP menu.
pub const NAMES: [&str; 8] = [
    "Blob", "Nova", "Pixel", "Orbit", "Mochi", "Comet", "Pebble", "Zest",
];

/// Colors available in the MVP menu.
pub const COLORS: [Color; 8] = [
    Color::new(88, 166, 255),
    Color::new(255, 123, 114),
    Color::new(126, 231, 135),
    Color::new(210, 168, 255),
    Color::new(255, 212, 121),
    Color::new(121, 192, 255),
    Color::new(255, 166, 87),
    Color::new(139, 148, 158),
];

/// Currently selected player identity.
#[derive(Debug, Clone, Default, Resource)]
pub struct PlayerProfile {
    /// Index into [`NAMES`].
    pub name_index: usize,
    /// Index into [`COLORS`].
    pub color_index: usize,
}

impl PlayerProfile {
    /// Selected display name.
    #[must_use]
    pub fn name(&self) -> &'static str {
        NAMES[self.name_index % NAMES.len()]
    }

    /// Selected color.
    #[must_use]
    pub fn color(&self) -> Color {
        COLORS[self.color_index % COLORS.len()]
    }

    /// Advances the selected name.
    pub fn cycle_name(&mut self, direction: isize) {
        self.name_index = step_index(self.name_index, direction, NAMES.len());
    }

    /// Advances the selected color.
    pub fn cycle_color(&mut self, direction: isize) {
        self.color_index = step_index(self.color_index, direction, COLORS.len());
    }
}

fn step_index(current: usize, direction: isize, len: usize) -> usize {
    let next = current as isize + direction;
    next.rem_euclid(len as isize) as usize
}

#[cfg(test)]
mod tests {
    use super::{COLORS, NAMES, PlayerProfile};

    #[test]
    fn profile_selections_wrap() {
        let mut profile = PlayerProfile::default();
        profile.cycle_name(-1);
        profile.cycle_color(-1);
        assert_eq!(profile.name(), NAMES[NAMES.len() - 1]);
        assert_eq!(profile.color(), COLORS[COLORS.len() - 1]);
    }
}
