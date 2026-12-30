//! Parent/child transforms.
//!
//! Give a child a [`Parent`]; its `Transform` then becomes *local* to the
//! parent. Each frame the engine writes the resulting world matrix into
//! [`GlobalTransform`], which the renderer prefers over `Transform`.

use crate::components::{GlobalTransform, Parent, Transform};
use hecs::{Entity, World};

/// Maximum nesting depth; also protects against accidental parent cycles.
const MAX_DEPTH: usize = 64;

/// World matrix of `entity`, walking up its `Parent` chain.
pub fn world_matrix(world: &World, entity: Entity) -> Option<glam::Mat4> {
    let mut m = world.get::<&Transform>(entity).ok()?.matrix();
    let mut current = entity;
    for _ in 0..MAX_DEPTH {
        let Ok(parent) = world.get::<&Parent>(current).map(|p| p.0) else { break };
        let Ok(pt) = world.get::<&Transform>(parent) else { break };
        m = pt.matrix() * m;
        current = parent;
    }
    Some(m)
}

/// Recompute [`GlobalTransform`] for every entity that has a [`Parent`].
pub fn propagate_transforms(world: &mut World) {
    let children: Vec<Entity> = world.query::<&Parent>().iter().map(|(e, _)| e).collect();
    let mut updates = Vec::with_capacity(children.len());
    for e in children {
        if let Some(m) = world_matrix(world, e) {
            updates.push((e, m));
        }
    }
    for (e, m) in updates {
        // Try to update in place; add the component the first time.
        let done = match world.get::<&mut GlobalTransform>(e) {
            Ok(mut g) => {
                g.0 = m;
                true
            }
            Err(_) => false,
        };
        if !done {
            let _ = world.insert_one(e, GlobalTransform(m));
        }
    }
}

/// Entities whose `Parent` is `entity`.
pub fn children_of(world: &World, entity: Entity) -> Vec<Entity> {
    world.query::<&Parent>().iter().filter(|(_, p)| p.0 == entity).map(|(e, _)| e).collect()
}

/// Despawn an entity together with all of its descendants.
pub fn despawn_recursive(world: &mut World, entity: Entity) {
    let mut stack = vec![entity];
    let mut all = Vec::new();
    while let Some(e) = stack.pop() {
        if all.len() > 1_000_000 {
            break;
        }
        all.push(e);
        stack.extend(children_of(world, e));
    }
    for e in all {
        let _ = world.despawn(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Quat, Vec3};

    #[test]
    fn child_follows_parent_translation_and_rotation() {
        let mut w = World::new();
        let parent = w.spawn((Transform::from_xyz(10.0, 0.0, 0.0)
            .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),));
        let child = w.spawn((Transform::from_xyz(1.0, 0.0, 0.0), Parent(parent)));
        propagate_transforms(&mut w);
        let g = w.get::<&GlobalTransform>(child).unwrap().0;
        let p = g.transform_point3(Vec3::ZERO);
        // local (1,0) rotated 90 degrees -> (0,1), then moved to x = 10
        assert!((p - Vec3::new(10.0, 1.0, 0.0)).length() < 1e-5, "{p:?}");
    }

    #[test]
    fn three_levels_and_update_after_move() {
        let mut w = World::new();
        let a = w.spawn((Transform::from_xyz(1.0, 0.0, 0.0),));
        let b = w.spawn((Transform::from_xyz(2.0, 0.0, 0.0), Parent(a)));
        let c = w.spawn((Transform::from_xyz(3.0, 0.0, 0.0), Parent(b)));
        propagate_transforms(&mut w);
        assert_eq!(w.get::<&GlobalTransform>(c).unwrap().0.w_axis.x, 6.0);
        w.get::<&mut Transform>(a).unwrap().translation.x = 10.0;
        propagate_transforms(&mut w);
        assert_eq!(w.get::<&GlobalTransform>(c).unwrap().0.w_axis.x, 15.0);
    }

    #[test]
    fn parent_cycle_does_not_hang() {
        let mut w = World::new();
        let a = w.spawn((Transform::IDENTITY,));
        let b = w.spawn((Transform::IDENTITY, Parent(a)));
        w.insert_one(a, Parent(b)).unwrap();
        propagate_transforms(&mut w); // must terminate
    }

    #[test]
    fn despawn_recursive_removes_subtree_only() {
        let mut w = World::new();
        let root = w.spawn((Transform::IDENTITY,));
        let kid = w.spawn((Transform::IDENTITY, Parent(root)));
        let grandkid = w.spawn((Transform::IDENTITY, Parent(kid)));
        let other = w.spawn((Transform::IDENTITY,));
        despawn_recursive(&mut w, root);
        assert!(!w.contains(root) && !w.contains(kid) && !w.contains(grandkid));
        assert!(w.contains(other));
    }
}
