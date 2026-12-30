//! Grid-based levels: draw tiles from a tileset and build collision from them.

use crate::components::{Sprite, Transform};
use crate::renderer::TextureHandle;
use glam::{Vec2, Vec4};
use hecs::{Entity, World};
use std::collections::HashSet;

/// A rectangular grid of tiles. Tile value `0` is empty; value `n` draws tileset frame `n - 1`.
#[derive(Debug, Clone)]
pub struct Tilemap {
    pub tileset: TextureHandle,
    /// Frames in the tileset image.
    pub tileset_cols: u32,
    pub tileset_rows: u32,
    /// Size of one tile in world units.
    pub tile_size: Vec2,
    pub width: u32,
    pub height: u32,
    /// Row-major, row 0 at the top.
    pub tiles: Vec<u32>,
    /// Tile values that block movement.
    pub solid: HashSet<u32>,
    /// World position of the map's top-left corner.
    pub origin: Vec2,
}

impl Tilemap {
    pub fn new(tileset: TextureHandle, tileset_cols: u32, tileset_rows: u32, tile_size: Vec2, width: u32, height: u32) -> Self {
        Self {
            tileset,
            tileset_cols,
            tileset_rows,
            tile_size,
            width,
            height,
            tiles: vec![0; (width * height) as usize],
            solid: HashSet::new(),
            origin: Vec2::ZERO,
        }
    }

    /// Build a map from text rows. `legend` maps characters to tile values; other characters are empty.
    /// ```ignore
    /// Tilemap::from_rows(tex, 4, 1, Vec2::splat(32.0), &["#....#", "######"], &[('#', 1)])
    /// ```
    pub fn from_rows(tileset: TextureHandle, cols: u32, rows: u32, tile_size: Vec2, lines: &[&str], legend: &[(char, u32)]) -> Self {
        let width = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as u32;
        let mut m = Self::new(tileset, cols, rows, tile_size, width, lines.len() as u32);
        for (y, line) in lines.iter().enumerate() {
            for (x, ch) in line.chars().enumerate() {
                if let Some((_, v)) = legend.iter().find(|(c, _)| *c == ch) {
                    m.set(x as u32, y as u32, *v);
                }
            }
        }
        m
    }

    pub fn with_origin(mut self, origin: Vec2) -> Self {
        self.origin = origin;
        self
    }
    pub fn with_solid(mut self, values: &[u32]) -> Self {
        self.solid.extend(values.iter().copied());
        self
    }

    pub fn get(&self, x: u32, y: u32) -> u32 {
        if x < self.width && y < self.height {
            self.tiles[(y * self.width + x) as usize]
        } else {
            0
        }
    }
    pub fn set(&mut self, x: u32, y: u32, value: u32) {
        if x < self.width && y < self.height {
            self.tiles[(y * self.width + x) as usize] = value;
        }
    }

    /// World position of the centre of tile `(x, y)`.
    pub fn tile_center(&self, x: u32, y: u32) -> Vec2 {
        Vec2::new(self.origin.x + (x as f32 + 0.5) * self.tile_size.x, self.origin.y - (y as f32 + 0.5) * self.tile_size.y)
    }

    /// Tile coordinates under a world position, or `None` outside the map.
    pub fn tile_at(&self, world: Vec2) -> Option<(u32, u32)> {
        let local = Vec2::new((world.x - self.origin.x) / self.tile_size.x, (self.origin.y - world.y) / self.tile_size.y);
        (local.x >= 0.0 && local.y >= 0.0 && local.x < self.width as f32 && local.y < self.height as f32)
            .then_some((local.x as u32, local.y as u32))
    }

    /// Is the world position inside a solid tile?
    pub fn is_solid_at(&self, world: Vec2) -> bool {
        self.tile_at(world).is_some_and(|(x, y)| self.solid.contains(&self.get(x, y)))
    }

    /// Spawn one `Sprite` entity per non-empty tile at depth `z`.
    pub fn spawn_sprites(&self, world: &mut World, z: f32) -> Vec<Entity> {
        let mut out = Vec::new();
        for y in 0..self.height {
            for x in 0..self.width {
                let v = self.get(x, y);
                if v == 0 {
                    continue;
                }
                let c = self.tile_center(x, y);
                let sprite = Sprite::new(self.tileset, self.tile_size)
                    .with_frame(v - 1, self.tileset_cols.max(1), self.tileset_rows.max(1))
                    .with_color(Vec4::ONE);
                out.push(world.spawn((Transform::from_xyz(c.x, c.y, z), sprite)));
            }
        }
        out
    }

    /// Horizontal runs of solid tiles as `(x_start, y, length)`.
    pub fn solid_runs(&self) -> Vec<(u32, u32, u32)> {
        let mut runs = Vec::new();
        for y in 0..self.height {
            let mut x = 0;
            while x < self.width {
                if self.solid.contains(&self.get(x, y)) {
                    let start = x;
                    while x < self.width && self.solid.contains(&self.get(x, y)) {
                        x += 1;
                    }
                    runs.push((start, y, x - start));
                } else {
                    x += 1;
                }
            }
        }
        runs
    }

    /// Spawn static physics colliders for solid tiles, merging each row's neighbours into one box.
    #[cfg(feature = "physics")]
    pub fn spawn_colliders(&self, world: &mut World) -> Vec<Entity> {
        use crate::physics::{Body2D, Shape2D};
        self.solid_runs()
            .into_iter()
            .map(|(x, y, len)| {
                let w = len as f32 * self.tile_size.x;
                let center = Vec2::new(
                    self.origin.x + (x as f32 + len as f32 * 0.5) * self.tile_size.x,
                    self.origin.y - (y as f32 + 0.5) * self.tile_size.y,
                );
                world.spawn((Transform::from_xy(center.x, center.y), Body2D::fixed(Shape2D::rect(w, self.tile_size.y))))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> Tilemap {
        Tilemap::from_rows(TextureHandle(0), 4, 1, Vec2::splat(10.0), &["#..#", "####", "...."], &[('#', 1)])
            .with_origin(Vec2::new(100.0, 50.0))
            .with_solid(&[1])
    }

    #[test]
    fn parses_rows_and_reports_size() {
        let m = map();
        assert_eq!((m.width, m.height), (4, 3));
        assert_eq!((m.get(0, 0), m.get(1, 0), m.get(3, 0), m.get(2, 1), m.get(0, 2)), (1, 0, 1, 1, 0));
        assert_eq!(m.get(99, 99), 0);
    }

    #[test]
    fn world_and_tile_coordinates_roundtrip() {
        let m = map();
        let c = m.tile_center(2, 1);
        assert_eq!(c, Vec2::new(125.0, 35.0));
        assert_eq!(m.tile_at(c), Some((2, 1)));
        assert_eq!(m.tile_at(Vec2::new(99.0, 50.0)), None);
        assert_eq!(m.tile_at(Vec2::new(100.0, 51.0)), None);
        assert!(m.is_solid_at(m.tile_center(0, 0)));
        assert!(!m.is_solid_at(m.tile_center(1, 0)));
        assert!(!m.is_solid_at(Vec2::new(-500.0, 0.0)));
    }

    #[test]
    fn spawns_one_sprite_per_tile_with_correct_frames() {
        let mut w = World::new();
        let e = map().spawn_sprites(&mut w, -1.0);
        assert_eq!(e.len(), 6);
        let s = *w.get::<&Sprite>(e[0]).unwrap();
        assert_eq!(s.uv_rect, Vec4::new(0.0, 0.0, 0.25, 1.0));
        assert_eq!(w.get::<&Transform>(e[0]).unwrap().translation.z, -1.0);
    }

    #[test]
    fn merges_solid_runs_per_row() {
        assert_eq!(map().solid_runs(), vec![(0, 0, 1), (3, 0, 1), (0, 1, 4)]);
    }

    #[cfg(feature = "physics")]
    #[test]
    fn colliders_stop_a_falling_ball() {
        use crate::physics::{Body2D, Physics2D, Shape2D};
        let mut w = World::new();
        let m = Tilemap::from_rows(TextureHandle(0), 1, 1, Vec2::splat(20.0), &["######"], &[('#', 1)]).with_solid(&[1]);
        assert_eq!(m.spawn_colliders(&mut w).len(), 1);
        let ball = w.spawn((Transform::from_xy(60.0, 100.0), Body2D::dynamic(Shape2D::circle(5.0))));
        let mut p = Physics2D::default();
        for _ in 0..240 {
            p.step(&mut w, 1.0 / 60.0);
        }
        let y = w.get::<&Transform>(ball).unwrap().translation.y;
        // floor row centre y = -10, top at y = 0 -> ball rests at y = 5
        assert!((y - 5.0).abs() < 1.0, "{y}");
    }
}
