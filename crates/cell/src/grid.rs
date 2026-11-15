//! Uniform spatial hash grid for neighbor queries.

use std::collections::BTreeMap;

use protocol::Vec2;

/// A uniform grid mapping world positions to entity IDs.
///
/// Results are deterministic because both buckets and entries are visited in
/// stable tree/insertion order. Callers should still sort IDs when resolution
/// order matters.
#[derive(Debug, Clone)]
pub struct SpatialGrid {
    cell_size: f32,
    cells: BTreeMap<(i32, i32), Vec<u64>>,
    len: usize,
}

impl SpatialGrid {
    /// Creates an empty grid with the given bucket size.
    #[must_use]
    pub fn new(cell_size: f32) -> Self {
        assert!(
            cell_size.is_finite() && cell_size > 0.0,
            "spatial grid cell size must be finite and positive"
        );
        Self {
            cell_size,
            cells: BTreeMap::new(),
            len: 0,
        }
    }

    /// Removes all entries while retaining bucket allocation.
    pub fn clear(&mut self) {
        for entries in self.cells.values_mut() {
            entries.clear();
        }
        self.cells.clear();
        self.len = 0;
    }

    /// Number of inserted IDs.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Returns true when no IDs have been inserted.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Inserts an ID at a position.
    pub fn insert(&mut self, id: u64, position: Vec2) {
        if !position.is_finite() {
            return;
        }
        let key = self.bucket_key(position);
        self.cells.entry(key).or_default().push(id);
        self.len += 1;
    }

    /// Returns IDs whose bucket overlaps a circle.
    ///
    /// This is a broad phase: callers must still perform exact distance checks.
    #[must_use]
    pub fn query_circle(&self, center: Vec2, radius: f32) -> Vec<u64> {
        if !center.is_finite() || !radius.is_finite() || radius < 0.0 || self.cells.is_empty() {
            return Vec::new();
        }

        let min = self.bucket_key(center - Vec2::new(radius, radius));
        let max = self.bucket_key(center + Vec2::new(radius, radius));
        let mut result = Vec::new();

        for x in min.0..=max.0 {
            for y in min.1..=max.1 {
                if let Some(entries) = self.cells.get(&(x, y)) {
                    result.extend_from_slice(entries);
                }
            }
        }

        result
    }

    fn bucket_key(&self, position: Vec2) -> (i32, i32) {
        (
            (position.x / self.cell_size).floor() as i32,
            (position.y / self.cell_size).floor() as i32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::SpatialGrid;
    use protocol::Vec2;

    #[test]
    fn query_returns_nearby_ids_only() {
        let mut grid = SpatialGrid::new(10.0);
        grid.insert(1, Vec2::new(0.0, 0.0));
        grid.insert(2, Vec2::new(8.0, 0.0));
        grid.insert(3, Vec2::new(100.0, 0.0));

        let mut nearby = grid.query_circle(Vec2::new(0.0, 0.0), 9.0);
        nearby.sort_unstable();

        assert_eq!(nearby, vec![1, 2]);
        assert_eq!(grid.len(), 3);
    }

    #[test]
    fn negative_positions_use_floor_buckets() {
        let mut grid = SpatialGrid::new(10.0);
        grid.insert(1, Vec2::new(-1.0, -1.0));

        assert_eq!(grid.query_circle(Vec2::new(-1.0, -1.0), 0.5), vec![1]);
    }

    #[test]
    fn invalid_queries_are_empty() {
        let mut grid = SpatialGrid::new(10.0);
        grid.insert(1, Vec2::new(0.0, 0.0));

        assert!(grid.query_circle(Vec2::new(f32::NAN, 0.0), 10.0).is_empty());
        assert!(grid.query_circle(Vec2::new(0.0, 0.0), -1.0).is_empty());
    }

    #[test]
    fn clear_removes_entries() {
        let mut grid = SpatialGrid::new(10.0);
        grid.insert(1, Vec2::new(0.0, 0.0));
        grid.clear();

        assert!(grid.is_empty());
        assert!(grid.query_circle(Vec2::ZERO, 100.0).is_empty());
    }
}
