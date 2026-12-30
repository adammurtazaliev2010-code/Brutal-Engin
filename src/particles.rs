//! Simple CPU particle system. Particles are ordinary entities with a `Sprite`,
//! so they batch with everything else and need no special renderer support.

use crate::components::{ScreenSpace, Sprite, Transform};
use crate::random::Rng;
use crate::renderer::TextureHandle;
use glam::{Vec2, Vec4};
use hecs::{Entity, World};

/// Spawns particles at its entity's `Transform`.
#[derive(Debug, Clone)]
pub struct ParticleEmitter {
    pub texture: TextureHandle,
    /// Continuous particles per second.
    pub rate: f32,
    /// Particles to emit immediately, once (then reset to 0).
    pub burst: u32,
    /// Despawn the emitter after its burst (and when `rate == 0`).
    pub one_shot: bool,
    /// Lifetime range in seconds.
    pub lifetime: (f32, f32),
    /// Initial speed range.
    pub speed: (f32, f32),
    /// Emission direction range in radians (0 = +X). Use `0..TAU` for all directions.
    pub angle: (f32, f32),
    /// Size at birth and at death (world units / pixels).
    pub size: (f32, f32),
    pub start_color: Vec4,
    pub end_color: Vec4,
    /// Acceleration applied to every particle.
    pub gravity: Vec2,
    /// Draw in window pixels (see [`ScreenSpace`]); then Y points down.
    pub screen_space: bool,
    pub active: bool,
    pub rng: Rng,
    accumulator: f32,
}

impl ParticleEmitter {
    pub fn new(texture: TextureHandle) -> Self {
        Self {
            texture,
            rate: 0.0,
            burst: 0,
            one_shot: false,
            lifetime: (0.4, 0.8),
            speed: (40.0, 120.0),
            angle: (0.0, std::f32::consts::TAU),
            size: (8.0, 0.0),
            start_color: Vec4::new(1.0, 0.8, 0.2, 1.0),
            end_color: Vec4::new(1.0, 0.1, 0.0, 0.0),
            gravity: Vec2::ZERO,
            screen_space: false,
            active: true,
            rng: Rng::from_time(),
            accumulator: 0.0,
        }
    }
    /// An explosion: `count` particles at once, then the emitter removes itself.
    pub fn burst(texture: TextureHandle, count: u32) -> Self {
        Self { burst: count, one_shot: true, ..Self::new(texture) }
    }
    pub fn with_colors(mut self, start: Vec4, end: Vec4) -> Self {
        self.start_color = start;
        self.end_color = end;
        self
    }
    pub fn with_gravity(mut self, g: Vec2) -> Self {
        self.gravity = g;
        self
    }
    pub fn with_speed(mut self, min: f32, max: f32) -> Self {
        self.speed = (min, max);
        self
    }
    pub fn with_size(mut self, start: f32, end: f32) -> Self {
        self.size = (start, end);
        self
    }
    pub fn in_screen_space(mut self) -> Self {
        self.screen_space = true;
        self
    }
}

/// State of one live particle.
#[derive(Debug, Clone, Copy)]
pub struct Particle {
    pub velocity: Vec2,
    pub gravity: Vec2,
    pub age: f32,
    pub life: f32,
    pub size: (f32, f32),
    pub colors: (Vec4, Vec4),
}

/// Emit new particles and advance existing ones. Called by the engine every frame.
pub fn update_particles(world: &mut World, dt: f32) {
    // 1. Emit.
    let mut to_spawn: Vec<(Transform, Particle, TextureHandle, bool)> = Vec::new();
    let mut finished: Vec<Entity> = Vec::new();
    for (e, (t, em)) in world.query_mut::<(&Transform, &mut ParticleEmitter)>() {
        if !em.active {
            continue;
        }
        em.accumulator += em.rate * dt;
        let count = em.accumulator.floor() as u32 + em.burst;
        em.accumulator -= em.accumulator.floor();
        em.burst = 0;
        for _ in 0..count {
            let angle = em.rng.range(em.angle.0, em.angle.1);
            let speed = em.rng.range(em.speed.0, em.speed.1);
            let life = em.rng.range(em.lifetime.0, em.lifetime.1).max(1e-3);
            let p = Particle {
                velocity: Vec2::from_angle(angle) * speed,
                gravity: em.gravity,
                age: 0.0,
                life,
                size: em.size,
                colors: (em.start_color, em.end_color),
            };
            to_spawn.push((*t, p, em.texture, em.screen_space));
        }
        if em.one_shot && em.rate == 0.0 {
            finished.push(e);
        }
    }
    for e in finished {
        let _ = world.despawn(e);
    }
    for (t, p, tex, screen) in to_spawn {
        let sprite = Sprite::new(tex, Vec2::splat(p.size.0)).with_color(p.colors.0);
        let id = world.spawn((Transform::from_translation(t.translation), sprite, p));
        if screen {
            let _ = world.insert_one(id, ScreenSpace);
        }
    }

    // 2. Advance and expire.
    let mut dead = Vec::new();
    for (e, (t, s, p)) in world.query_mut::<(&mut Transform, &mut Sprite, &mut Particle)>() {
        p.age += dt;
        if p.age >= p.life {
            dead.push(e);
            continue;
        }
        t.translation += (p.velocity * dt).extend(0.0);
        p.velocity += p.gravity * dt;
        let k = p.age / p.life;
        s.size = Vec2::splat(p.size.0 + (p.size.1 - p.size.0) * k);
        s.color = p.colors.0.lerp(p.colors.1, k);
    }
    for e in dead {
        let _ = world.despawn(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(w: &World) -> usize {
        w.query::<&Particle>().iter().count()
    }

    #[test]
    fn burst_spawns_once_and_emitter_removes_itself() {
        let mut w = World::new();
        let em = w.spawn((Transform::from_xy(5.0, 5.0), ParticleEmitter::burst(TextureHandle(0), 25)));
        update_particles(&mut w, 0.016);
        assert_eq!(count(&w), 25);
        assert!(!w.contains(em));
        update_particles(&mut w, 0.016);
        assert_eq!(count(&w), 25); // no more spawned
    }

    #[test]
    fn particles_expire() {
        let mut w = World::new();
        let mut em = ParticleEmitter::burst(TextureHandle(0), 10);
        em.lifetime = (0.2, 0.2);
        w.spawn((Transform::IDENTITY, em));
        update_particles(&mut w, 0.0);
        assert_eq!(count(&w), 10);
        for _ in 0..30 {
            update_particles(&mut w, 0.02);
        }
        assert_eq!(count(&w), 0);
    }

    #[test]
    fn continuous_rate_emits_expected_amount() {
        let mut w = World::new();
        let mut em = ParticleEmitter::new(TextureHandle(0));
        em.rate = 100.0;
        em.lifetime = (10.0, 10.0);
        w.spawn((Transform::IDENTITY, em));
        for _ in 0..100 {
            update_particles(&mut w, 0.01); // one second in total
        }
        let n = count(&w);
        assert!((98..=101).contains(&n), "{n}");
    }

    #[test]
    fn particles_move_fade_and_screen_space_flag_applies() {
        let mut w = World::new();
        let mut em = ParticleEmitter::burst(TextureHandle(0), 1).in_screen_space().with_gravity(Vec2::new(0.0, 100.0));
        em.angle = (0.0, 0.0);
        em.speed = (50.0, 50.0);
        em.lifetime = (1.0, 1.0);
        em.size = (10.0, 0.0);
        w.spawn((Transform::from_xy(0.0, 0.0), em));
        update_particles(&mut w, 0.0);
        update_particles(&mut w, 0.5);
        let (e, _) = w.query::<&Particle>().iter().next().unwrap();
        assert!(w.get::<&ScreenSpace>(e).is_ok());
        assert!((w.get::<&Transform>(e).unwrap().translation.x - 25.0).abs() < 1e-3);
        let s = *w.get::<&Sprite>(e).unwrap();
        assert!((s.size.x - 5.0).abs() < 1e-3);
        assert!((s.color.w - 0.5).abs() < 1e-3);
    }
}
