//! Minimal 2D physics: velocity integration and AABB overlap detection.
//!
//! This is intentionally small. For rigid-body simulation plug in a dedicated
//! crate such as `rapier2d` / `rapier3d` and sync it with `Transform`.

use crate::components::Transform;
use glam::Vec2;
use hecs::{Entity, World};

/// Linear velocity in world units per second.
#[derive(Debug, Clone, Copy, Default)]
pub struct Velocity2D(pub Vec2);

/// Axis-aligned box collider centred on the entity's position.
/// The box is scaled by `Transform::scale`.
#[derive(Debug, Clone, Copy)]
pub struct Collider2D {
    pub half_extents: Vec2,
}

impl Collider2D {
    pub fn new(width: f32, height: f32) -> Self {
        Self { half_extents: Vec2::new(width, height) * 0.5 }
    }
}

/// Move every entity that has `Transform` + `Velocity2D`.
pub fn integrate(world: &mut World, dt: f32) {
    for (_, (t, v)) in world.query_mut::<(&mut Transform, &Velocity2D)>() {
        t.translation += v.0.extend(0.0) * dt;
    }
}

fn bounds(t: &Transform, c: &Collider2D) -> (Vec2, Vec2) {
    let half = c.half_extents * t.scale.truncate().abs();
    let p = t.xy();
    (p - half, p + half)
}

/// Do two boxes overlap?
pub fn overlaps(a: (&Transform, &Collider2D), b: (&Transform, &Collider2D)) -> bool {
    let (amin, amax) = bounds(a.0, a.1);
    let (bmin, bmax) = bounds(b.0, b.1);
    amin.x <= bmax.x && amax.x >= bmin.x && amin.y <= bmax.y && amax.y >= bmin.y
}

/// All overlapping pairs in the world, found with a sort-and-sweep on the X axis.
pub fn find_overlaps(world: &World) -> Vec<(Entity, Entity)> {
    let mut boxes: Vec<(Entity, Vec2, Vec2)> = world
        .query::<(&Transform, &Collider2D)>()
        .iter()
        .map(|(e, (t, c))| {
            let (min, max) = bounds(t, c);
            (e, min, max)
        })
        .collect();
    boxes.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));

    let mut pairs = Vec::new();
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            if boxes[j].1.x > boxes[i].2.x {
                break; // sorted by min.x: nothing further can overlap on X
            }
            if boxes[i].1.y <= boxes[j].2.y && boxes[i].2.y >= boxes[j].1.y {
                pairs.push((boxes[i].0, boxes[j].0));
            }
        }
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spawn(w: &mut World, x: f32, y: f32) -> Entity {
        w.spawn((Transform::from_xy(x, y), Collider2D::new(2.0, 2.0)))
    }

    #[test]
    fn finds_only_touching_pairs() {
        let mut w = World::new();
        let a = spawn(&mut w, 0.0, 0.0);
        let b = spawn(&mut w, 1.5, 0.5);
        let _far = spawn(&mut w, 10.0, 10.0);
        let pairs = find_overlaps(&w);
        assert_eq!(pairs.len(), 1);
        assert!(pairs[0] == (a, b) || pairs[0] == (b, a));
    }

    #[test]
    fn same_x_far_y_is_not_overlap() {
        let mut w = World::new();
        spawn(&mut w, 0.0, 0.0);
        spawn(&mut w, 0.0, 9.0);
        assert!(find_overlaps(&w).is_empty());
    }

    #[test]
    fn integrate_moves_entities() {
        let mut w = World::new();
        let e = w.spawn((Transform::IDENTITY, Velocity2D(Vec2::new(2.0, -1.0))));
        integrate(&mut w, 0.5);
        assert_eq!(w.get::<&Transform>(e).unwrap().xy(), Vec2::new(1.0, -0.5));
    }
}
