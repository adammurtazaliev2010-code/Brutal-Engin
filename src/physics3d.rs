//! Rigid-body 3D physics built on `rapier3d` (feature `physics3d`).
//!
//! Works like the 2D version: add a [`Body3D`] next to a `Transform`; dynamic
//! bodies are simulated and written back (position and rotation).
//!
//! ```ignore
//! engine.world.spawn((Transform::from_xyz(0.0, 5.0, 0.0), Body3D::dynamic(Shape3D::sphere(0.5)).bouncy(0.6)));
//! engine.world.spawn((Transform::from_xyz(0.0, -0.5, 0.0), Body3D::fixed(Shape3D::cuboid(20.0, 1.0, 20.0))));
//! ```

use crate::components::Transform;
use glam::{Quat, Vec3};
use hecs::{Entity, World};
use rapier3d::na::{Quaternion, UnitQuaternion};
use rapier3d::prelude::*;
use std::collections::HashMap;
use std::sync::Mutex;

/// Collision shape in world units. `Transform::scale` is **not** applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape3D {
    Cuboid { half_extents: Vec3 },
    Sphere { radius: f32 },
    /// Capsule standing along Y: total height of the straight part is `2 * half_height`.
    Capsule { half_height: f32, radius: f32 },
}

impl Shape3D {
    /// Box with the given full width, height and depth.
    pub fn cuboid(width: f32, height: f32, depth: f32) -> Self {
        Self::Cuboid { half_extents: Vec3::new(width, height, depth) * 0.5 }
    }
    pub fn sphere(radius: f32) -> Self {
        Self::Sphere { radius }
    }
    pub fn capsule(half_height: f32, radius: f32) -> Self {
        Self::Capsule { half_height, radius }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyKind3D {
    Dynamic,
    Fixed,
    /// Moved through its `Transform`; pushes dynamic bodies.
    Kinematic,
}

/// Physics description of an entity.
#[derive(Debug, Clone, Copy)]
pub struct Body3D {
    pub kind: BodyKind3D,
    pub shape: Shape3D,
    pub restitution: f32,
    pub friction: f32,
    pub density: f32,
    /// Keep the body upright (typical for characters).
    pub lock_rotation: bool,
    pub sensor: bool,
}

impl Body3D {
    fn new(kind: BodyKind3D, shape: Shape3D) -> Self {
        Self { kind, shape, restitution: 0.0, friction: 0.5, density: 1.0, lock_rotation: false, sensor: false }
    }
    pub fn dynamic(shape: Shape3D) -> Self {
        Self::new(BodyKind3D::Dynamic, shape)
    }
    pub fn fixed(shape: Shape3D) -> Self {
        Self::new(BodyKind3D::Fixed, shape)
    }
    pub fn kinematic(shape: Shape3D) -> Self {
        Self::new(BodyKind3D::Kinematic, shape)
    }
    pub fn bouncy(mut self, r: f32) -> Self {
        self.restitution = r;
        self
    }
    pub fn with_friction(mut self, f: f32) -> Self {
        self.friction = f;
        self
    }
    pub fn with_density(mut self, d: f32) -> Self {
        self.density = d;
        self
    }
    pub fn locked_rotation(mut self) -> Self {
        self.lock_rotation = true;
        self
    }
    pub fn as_sensor(mut self) -> Self {
        self.sensor = true;
        self
    }
}

struct BodyLink3D(RigidBodyHandle);

/// A collision that began during the last step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollisionPair3D {
    pub a: Entity,
    pub b: Entity,
}

/// The 3D physics world. Lives in `Engine::physics3d`.
pub struct Physics3D {
    /// Gravity in world units per second squared (default: 0, -9.81, 0).
    pub gravity: Vec3,
    pipeline: PhysicsPipeline,
    params: IntegrationParameters,
    islands: IslandManager,
    broad_phase: DefaultBroadPhase,
    narrow_phase: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    ccd: CCDSolver,
    owners: HashMap<RigidBodyHandle, Entity>,
    /// Collisions that started during the last step.
    pub collisions: Vec<CollisionPair3D>,
}

struct Collector(Mutex<Vec<(ColliderHandle, ColliderHandle)>>);
impl EventHandler for Collector {
    fn handle_collision_event(&self, _: &RigidBodySet, _: &ColliderSet, event: CollisionEvent, _: Option<&ContactPair>) {
        if let CollisionEvent::Started(a, b, _) = event {
            self.0.lock().unwrap().push((a, b));
        }
    }
    fn handle_contact_force_event(&self, _: Real, _: &RigidBodySet, _: &ColliderSet, _: &ContactPair, _: Real) {}
}

impl Default for Physics3D {
    fn default() -> Self {
        Self::new(Vec3::new(0.0, -9.81, 0.0))
    }
}

fn to_unit_quat(q: Quat) -> UnitQuaternion<f32> {
    UnitQuaternion::from_quaternion(Quaternion::new(q.w, q.x, q.y, q.z))
}

impl Physics3D {
    pub fn new(gravity: Vec3) -> Self {
        Self {
            gravity,
            pipeline: PhysicsPipeline::new(),
            params: IntegrationParameters::default(),
            islands: IslandManager::new(),
            broad_phase: DefaultBroadPhase::new(),
            narrow_phase: NarrowPhase::new(),
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            impulse_joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            ccd: CCDSolver::new(),
            owners: HashMap::new(),
            collisions: Vec::new(),
        }
    }

    fn body_of(&self, world: &World, e: Entity) -> Option<RigidBodyHandle> {
        world.get::<&BodyLink3D>(e).ok().map(|l| l.0)
    }

    pub fn velocity(&self, world: &World, e: Entity) -> Option<Vec3> {
        let v = self.bodies.get(self.body_of(world, e)?)?.linvel();
        Some(Vec3::new(v.x, v.y, v.z))
    }
    pub fn set_velocity(&mut self, world: &World, e: Entity, v: Vec3) {
        if let Some(b) = self.body_of(world, e).and_then(|h| self.bodies.get_mut(h)) {
            b.set_linvel(vector![v.x, v.y, v.z], true);
        }
    }
    pub fn apply_impulse(&mut self, world: &World, e: Entity, impulse: Vec3) {
        if let Some(b) = self.body_of(world, e).and_then(|h| self.bodies.get_mut(h)) {
            b.apply_impulse(vector![impulse.x, impulse.y, impulse.z], true);
        }
    }

    /// Advance the simulation by `dt` seconds and sync with the ECS world.
    pub fn step(&mut self, world: &mut World, dt: f32) {
        self.create_new_bodies(world);
        self.remove_dead_bodies(world);

        for (_, (t, link, body)) in world.query::<(&Transform, &BodyLink3D, &Body3D)>().iter() {
            if body.kind == BodyKind3D::Kinematic {
                if let Some(rb) = self.bodies.get_mut(link.0) {
                    rb.set_next_kinematic_position(Isometry::from_parts(
                        vector![t.translation.x, t.translation.y, t.translation.z].into(),
                        to_unit_quat(t.rotation),
                    ));
                }
            }
        }

        self.params.dt = dt;
        let collector = Collector(Mutex::new(Vec::new()));
        self.pipeline.step(
            &vector![self.gravity.x, self.gravity.y, self.gravity.z],
            &self.params,
            &mut self.islands,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            &mut self.ccd,
            None,
            &(),
            &collector,
        );

        for (_, (t, link, body)) in world.query_mut::<(&mut Transform, &BodyLink3D, &Body3D)>() {
            if body.kind != BodyKind3D::Dynamic {
                continue;
            }
            if let Some(rb) = self.bodies.get(link.0) {
                let p = rb.translation();
                t.translation = Vec3::new(p.x, p.y, p.z);
                let q = rb.rotation();
                t.rotation = Quat::from_xyzw(q.i, q.j, q.k, q.w);
            }
        }

        self.collisions.clear();
        for (a, b) in collector.0.into_inner().unwrap() {
            let owner = |c: ColliderHandle| self.colliders.get(c).and_then(|c| c.parent()).and_then(|p| self.owners.get(&p)).copied();
            if let (Some(a), Some(b)) = (owner(a), owner(b)) {
                self.collisions.push(CollisionPair3D { a, b });
            }
        }
    }

    fn create_new_bodies(&mut self, world: &mut World) {
        let new: Vec<(Entity, Transform, Body3D)> = world
            .query::<(&Transform, &Body3D)>()
            .without::<&BodyLink3D>()
            .iter()
            .map(|(e, (t, b))| (e, *t, *b))
            .collect();
        for (e, t, b) in new {
            let builder = match b.kind {
                BodyKind3D::Dynamic => RigidBodyBuilder::dynamic(),
                BodyKind3D::Fixed => RigidBodyBuilder::fixed(),
                BodyKind3D::Kinematic => RigidBodyBuilder::kinematic_position_based(),
            };
            let mut builder = builder.position(Isometry::from_parts(
                vector![t.translation.x, t.translation.y, t.translation.z].into(),
                to_unit_quat(t.rotation),
            ));
            if b.lock_rotation {
                builder = builder.lock_rotations();
            }
            let handle = self.bodies.insert(builder);
            let shape = match b.shape {
                Shape3D::Cuboid { half_extents: h } => ColliderBuilder::cuboid(h.x, h.y, h.z),
                Shape3D::Sphere { radius } => ColliderBuilder::ball(radius),
                Shape3D::Capsule { half_height, radius } => ColliderBuilder::capsule_y(half_height, radius),
            };
            let collider = shape
                .restitution(b.restitution)
                .friction(b.friction)
                .density(b.density)
                .sensor(b.sensor)
                .active_events(ActiveEvents::COLLISION_EVENTS)
                .build();
            self.colliders.insert_with_parent(collider, handle, &mut self.bodies);
            self.owners.insert(handle, e);
            let _ = world.insert_one(e, BodyLink3D(handle));
        }
    }

    fn remove_dead_bodies(&mut self, world: &World) {
        let dead: Vec<RigidBodyHandle> = self.owners.iter().filter(|(_, &e)| !world.contains(e)).map(|(&h, _)| h).collect();
        for h in dead {
            self.bodies.remove(h, &mut self.islands, &mut self.colliders, &mut self.impulse_joints, &mut self.multibody_joints, true);
            self.owners.remove(&h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(p: &mut Physics3D, w: &mut World, seconds: f32) {
        for _ in 0..(seconds * 60.0) as u32 {
            p.step(w, 1.0 / 60.0);
        }
    }
    fn pos(w: &World, e: Entity) -> Vec3 {
        w.get::<&Transform>(e).unwrap().translation
    }

    #[test]
    fn sphere_falls_and_rests_on_floor() {
        let mut p = Physics3D::default();
        let mut w = World::new();
        let ball = w.spawn((Transform::from_xyz(0.0, 5.0, 0.0), Body3D::dynamic(Shape3D::sphere(0.5))));
        w.spawn((Transform::from_xyz(0.0, -0.5, 0.0), Body3D::fixed(Shape3D::cuboid(20.0, 1.0, 20.0))));
        run(&mut p, &mut w, 0.3);
        assert!(pos(&w, ball).y < 5.0);
        run(&mut p, &mut w, 4.0);
        // floor top at y = 0, ball radius 0.5 -> rests at y = 0.5
        assert!((pos(&w, ball).y - 0.5).abs() < 0.05, "{}", pos(&w, ball).y);
    }

    #[test]
    fn cube_tumbles_when_it_hits_an_edge_and_rotation_is_written_back() {
        let mut p = Physics3D::default();
        let mut w = World::new();
        let cube = w.spawn((
            Transform::from_xyz(0.0, 3.0, 0.0).with_rotation(Quat::from_rotation_z(0.6)),
            Body3D::dynamic(Shape3D::cuboid(1.0, 1.0, 1.0)),
        ));
        w.spawn((Transform::from_xyz(0.0, -0.5, 0.0), Body3D::fixed(Shape3D::cuboid(20.0, 1.0, 20.0))));
        run(&mut p, &mut w, 4.0);
        // it ends up lying flat: rotation angle is a multiple of 90 degrees around Z, centre at 0.5
        assert!((pos(&w, cube).y - 0.5).abs() < 0.05, "{}", pos(&w, cube).y);
        let up = w.get::<&Transform>(cube).unwrap().up();
        assert!(up.y.abs() > 0.99 || up.x.abs() > 0.99 || up.z.abs() > 0.99);
    }

    #[test]
    fn collisions_velocity_and_zero_gravity() {
        let mut p = Physics3D::default();
        let mut w = World::new();
        let ball = w.spawn((Transform::from_xyz(0.0, 2.0, 0.0), Body3D::dynamic(Shape3D::sphere(0.5))));
        let floor = w.spawn((Transform::from_xyz(0.0, -0.5, 0.0), Body3D::fixed(Shape3D::cuboid(20.0, 1.0, 20.0))));
        let mut seen = false;
        for _ in 0..120 {
            p.step(&mut w, 1.0 / 60.0);
            seen |= p.collisions.iter().any(|c| [c.a, c.b] == [ball, floor] || [c.a, c.b] == [floor, ball]);
        }
        assert!(seen);

        let mut p = Physics3D::new(Vec3::ZERO);
        let mut w = World::new();
        let e = w.spawn((Transform::IDENTITY, Body3D::dynamic(Shape3D::capsule(0.5, 0.25))));
        p.step(&mut w, 1.0 / 60.0);
        p.set_velocity(&w, e, Vec3::new(3.0, 0.0, -2.0));
        run(&mut p, &mut w, 1.0);
        let q = pos(&w, e);
        assert!((q.x - 3.0).abs() < 0.1 && (q.z + 2.0).abs() < 0.1, "{q:?}");
        assert!(p.velocity(&w, e).unwrap().x > 2.9);
    }

    #[test]
    fn despawn_removes_body() {
        let mut p = Physics3D::default();
        let mut w = World::new();
        let e = w.spawn((Transform::IDENTITY, Body3D::dynamic(Shape3D::sphere(1.0))));
        p.step(&mut w, 1.0 / 60.0);
        assert_eq!(p.bodies.len(), 1);
        w.despawn(e).unwrap();
        p.step(&mut w, 1.0 / 60.0);
        assert_eq!(p.bodies.len(), 0);
    }
}
