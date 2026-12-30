//! Rigid-body 2D physics built on `rapier2d` (feature `physics`, on by default).
//!
//! Add a [`Body2D`] next to a `Transform`; the engine creates the physics body
//! on the next fixed step, simulates it, and writes position and rotation back
//! to the `Transform` of dynamic bodies. Kinematic bodies follow their `Transform`.
//!
//! ```ignore
//! engine.world.spawn((Transform::from_xy(0.0, 200.0), Body2D::dynamic(Shape2D::circle(16.0)).bouncy(0.6)));
//! engine.world.spawn((Transform::from_xy(0.0, -100.0), Body2D::fixed(Shape2D::rect(800.0, 40.0))));
//! ```

use crate::components::Transform;
use glam::Vec2;
use hecs::{Entity, World};
use rapier2d::prelude::*;
use std::collections::HashMap;
use std::sync::Mutex;

/// Collision shape, in world units. `Transform::scale` is **not** applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape2D {
    Rect { half_width: f32, half_height: f32 },
    Circle { radius: f32 },
}

impl Shape2D {
    /// Box with the given full width and height.
    pub fn rect(width: f32, height: f32) -> Self {
        Self::Rect { half_width: width * 0.5, half_height: height * 0.5 }
    }
    pub fn circle(radius: f32) -> Self {
        Self::Circle { radius }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyKind {
    /// Moved by forces and collisions.
    Dynamic,
    /// Never moves (floors, walls).
    Fixed,
    /// Moved by you through its `Transform`; pushes dynamic bodies.
    Kinematic,
}

/// Physics description of an entity. Create the body once; to move a
/// dynamic body afterwards use [`Physics2D::set_velocity`] / [`Physics2D::apply_impulse`].
#[derive(Debug, Clone, Copy)]
pub struct Body2D {
    pub kind: BodyKind,
    pub shape: Shape2D,
    pub restitution: f32,
    pub friction: f32,
    pub density: f32,
    /// Prevent the body from rotating (typical for platformer characters).
    pub lock_rotation: bool,
    /// Sensors detect overlaps (reported in [`Physics2D::collisions`]) but never push anything.
    pub sensor: bool,
}

impl Body2D {
    fn new(kind: BodyKind, shape: Shape2D) -> Self {
        Self { kind, shape, restitution: 0.0, friction: 0.5, density: 1.0, lock_rotation: false, sensor: false }
    }
    pub fn dynamic(shape: Shape2D) -> Self {
        Self::new(BodyKind::Dynamic, shape)
    }
    pub fn fixed(shape: Shape2D) -> Self {
        Self::new(BodyKind::Fixed, shape)
    }
    pub fn kinematic(shape: Shape2D) -> Self {
        Self::new(BodyKind::Kinematic, shape)
    }
    pub fn bouncy(mut self, restitution: f32) -> Self {
        self.restitution = restitution;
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

/// Marks an entity whose body already exists in the simulation.
struct BodyLink(RigidBodyHandle);

/// A collision that began during the last step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollisionPair {
    pub a: Entity,
    pub b: Entity,
}

/// The physics world. Lives in `Engine::physics`.
pub struct Physics2D {
    /// Gravity in world units per second squared (default: 0, -980, tuned for pixel units).
    pub gravity: Vec2,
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
    /// Collisions (including sensor overlaps) that started during the last step.
    pub collisions: Vec<CollisionPair>,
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

impl Default for Physics2D {
    fn default() -> Self {
        Self::new(Vec2::new(0.0, -980.0))
    }
}

impl Physics2D {
    pub fn new(gravity: Vec2) -> Self {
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
        world.get::<&BodyLink>(e).ok().map(|l| l.0)
    }

    /// Current velocity of a body, in world units per second.
    pub fn velocity(&self, world: &World, e: Entity) -> Option<Vec2> {
        let v = self.bodies.get(self.body_of(world, e)?)?.linvel();
        Some(Vec2::new(v.x, v.y))
    }
    /// Set the velocity of a dynamic body (e.g. for walking or jumping).
    pub fn set_velocity(&mut self, world: &World, e: Entity, v: Vec2) {
        if let Some(b) = self.body_of(world, e).and_then(|h| self.bodies.get_mut(h)) {
            b.set_linvel(vector![v.x, v.y], true);
        }
    }
    /// Apply an instantaneous change of momentum.
    pub fn apply_impulse(&mut self, world: &World, e: Entity, impulse: Vec2) {
        if let Some(b) = self.body_of(world, e).and_then(|h| self.bodies.get_mut(h)) {
            b.apply_impulse(vector![impulse.x, impulse.y], true);
        }
    }

    /// Advance the simulation by `dt` seconds and sync with the ECS world.
    pub fn step(&mut self, world: &mut World, dt: f32) {
        self.create_new_bodies(world);
        self.remove_dead_bodies(world);

        // Kinematic bodies follow their Transform.
        for (_, (t, link, body)) in world.query::<(&Transform, &BodyLink, &Body2D)>().iter() {
            if body.kind == BodyKind::Kinematic {
                if let Some(rb) = self.bodies.get_mut(link.0) {
                    rb.set_next_kinematic_position(Isometry::new(vector![t.translation.x, t.translation.y], t.angle()));
                }
            }
        }

        self.params.dt = dt;
        let collector = Collector(Mutex::new(Vec::new()));
        self.pipeline.step(
            &vector![self.gravity.x, self.gravity.y],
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

        // Write dynamic bodies back to the transforms.
        for (_, (t, link, body)) in world.query_mut::<(&mut Transform, &BodyLink, &Body2D)>() {
            if body.kind != BodyKind::Dynamic {
                continue;
            }
            if let Some(rb) = self.bodies.get(link.0) {
                let p = rb.translation();
                t.translation.x = p.x;
                t.translation.y = p.y;
                t.set_angle(rb.rotation().angle());
            }
        }

        // Translate collider pairs into entity pairs.
        self.collisions.clear();
        for (a, b) in collector.0.into_inner().unwrap() {
            let owner = |c: ColliderHandle| self.colliders.get(c).and_then(|c| c.parent()).and_then(|p| self.owners.get(&p)).copied();
            if let (Some(a), Some(b)) = (owner(a), owner(b)) {
                self.collisions.push(CollisionPair { a, b });
            }
        }
    }

    fn create_new_bodies(&mut self, world: &mut World) {
        let new: Vec<(Entity, Transform, Body2D)> = world
            .query::<(&Transform, &Body2D)>()
            .without::<&BodyLink>()
            .iter()
            .map(|(e, (t, b))| (e, *t, *b))
            .collect();
        for (e, t, b) in new {
            let pos = vector![t.translation.x, t.translation.y];
            let builder = match b.kind {
                BodyKind::Dynamic => RigidBodyBuilder::dynamic(),
                BodyKind::Fixed => RigidBodyBuilder::fixed(),
                BodyKind::Kinematic => RigidBodyBuilder::kinematic_position_based(),
            };
            let mut builder = builder.translation(pos).rotation(t.angle());
            if b.lock_rotation {
                builder = builder.lock_rotations();
            }
            let handle = self.bodies.insert(builder);
            let shape = match b.shape {
                Shape2D::Rect { half_width, half_height } => ColliderBuilder::cuboid(half_width, half_height),
                Shape2D::Circle { radius } => ColliderBuilder::ball(radius),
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
            let _ = world.insert_one(e, BodyLink(handle));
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

    fn run(p: &mut Physics2D, w: &mut World, seconds: f32) {
        for _ in 0..(seconds * 60.0) as u32 {
            p.step(w, 1.0 / 60.0);
        }
    }

    fn y(w: &World, e: Entity) -> f32 {
        w.get::<&Transform>(e).unwrap().translation.y
    }

    #[test]
    fn ball_falls_and_rests_on_floor() {
        let mut p = Physics2D::default();
        let mut w = World::new();
        let ball = w.spawn((Transform::from_xy(0.0, 300.0), Body2D::dynamic(Shape2D::circle(10.0))));
        w.spawn((Transform::from_xy(0.0, 0.0), Body2D::fixed(Shape2D::rect(1000.0, 20.0))));
        run(&mut p, &mut w, 0.2);
        assert!(y(&w, ball) < 300.0, "ball should be falling");
        run(&mut p, &mut w, 4.0);
        // floor top is y = 10, ball radius 10 -> centre rests at about y = 20
        assert!((y(&w, ball) - 20.0).abs() < 1.0, "rest height {}", y(&w, ball));
    }

    #[test]
    fn bouncy_ball_rebounds_higher_than_dead_ball() {
        let height = |restitution: f32| {
            let mut p = Physics2D::default();
            let mut w = World::new();
            let ball = w.spawn((Transform::from_xy(0.0, 200.0), Body2D::dynamic(Shape2D::circle(10.0)).bouncy(restitution)));
            w.spawn((Transform::from_xy(0.0, 0.0), Body2D::fixed(Shape2D::rect(1000.0, 20.0)).bouncy(restitution)));
            let mut max_after_bounce = 0.0f32;
            let mut hit = false;
            for _ in 0..240 {
                p.step(&mut w, 1.0 / 60.0);
                let v = p.velocity(&w, ball).unwrap();
                if v.y > 50.0 {
                    hit = true;
                }
                if hit {
                    max_after_bounce = max_after_bounce.max(y(&w, ball));
                }
            }
            max_after_bounce
        };
        assert!(height(0.8) > height(0.0) + 20.0);
    }

    #[test]
    fn collision_events_report_entity_pairs() {
        let mut p = Physics2D::default();
        let mut w = World::new();
        let ball = w.spawn((Transform::from_xy(0.0, 60.0), Body2D::dynamic(Shape2D::circle(10.0))));
        let floor = w.spawn((Transform::from_xy(0.0, 0.0), Body2D::fixed(Shape2D::rect(1000.0, 20.0))));
        let mut seen = false;
        for _ in 0..120 {
            p.step(&mut w, 1.0 / 60.0);
            seen |= p.collisions.iter().any(|c| (c.a, c.b) == (ball, floor) || (c.a, c.b) == (floor, ball));
        }
        assert!(seen);
    }

    #[test]
    fn velocity_and_impulse_move_bodies_and_zero_gravity_works() {
        let mut p = Physics2D::new(Vec2::ZERO);
        let mut w = World::new();
        let e = w.spawn((Transform::IDENTITY, Body2D::dynamic(Shape2D::rect(10.0, 10.0))));
        p.step(&mut w, 1.0 / 60.0); // creates the body
        p.set_velocity(&w, e, Vec2::new(60.0, 0.0));
        run(&mut p, &mut w, 1.0);
        assert!((w.get::<&Transform>(e).unwrap().translation.x - 60.0).abs() < 2.0);
        p.set_velocity(&w, e, Vec2::ZERO);
        p.apply_impulse(&w, e, Vec2::new(0.0, 100.0)); // mass = 100 (10x10, density 1) -> 1 unit/s
        run(&mut p, &mut w, 1.0);
        assert!((y(&w, e) - 1.0).abs() < 0.2, "y = {}", y(&w, e));
    }

    #[test]
    fn despawned_entities_leave_the_simulation() {
        let mut p = Physics2D::default();
        let mut w = World::new();
        let e = w.spawn((Transform::from_xy(0.0, 100.0), Body2D::dynamic(Shape2D::circle(5.0))));
        p.step(&mut w, 1.0 / 60.0);
        assert_eq!(p.bodies.len(), 1);
        w.despawn(e).unwrap();
        p.step(&mut w, 1.0 / 60.0);
        assert_eq!(p.bodies.len(), 0);
        assert!(p.owners.is_empty());
    }

    #[test]
    fn kinematic_follows_transform_and_pushes() {
        let mut p = Physics2D::new(Vec2::ZERO);
        let mut w = World::new();
        let platform = w.spawn((Transform::from_xy(0.0, 0.0), Body2D::kinematic(Shape2D::rect(20.0, 20.0))));
        p.step(&mut w, 1.0 / 60.0);
        w.get::<&mut Transform>(platform).unwrap().translation.x = 50.0;
        p.step(&mut w, 1.0 / 60.0);
        let h = p.body_of(&w, platform).unwrap();
        assert!((p.bodies.get(h).unwrap().next_position().translation.x - 50.0).abs() < 1e-3);
    }
}
