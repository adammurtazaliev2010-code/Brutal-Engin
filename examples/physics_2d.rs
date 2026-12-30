//! Physics demo: click or tap to drop boxes and balls into a bin.
//! Arrow keys / A-D tilt the gravity. Run with: cargo run --release --example physics_2d

use brutal_engine::prelude::*;

struct Demo {
    spawned: u32,
}

fn spawn_shape(e: &mut Engine, pos: Vec2, n: u32) {
    let white = e.renderer.white;
    let hue = (n % 7) as f32 / 7.0;
    let color = Vec4::new(0.4 + 0.6 * hue, 0.9 - 0.5 * hue, 0.5 + 0.4 * (1.0 - hue), 1.0);
    if n.is_multiple_of(2) {
        let size = 24.0 + (n % 3) as f32 * 8.0;
        e.world.spawn((
            Transform::from_xyz(pos.x, pos.y, 1.0),
            Sprite::solid(white, Vec2::splat(size), color),
            Body2D::dynamic(Shape2D::rect(size, size)).with_friction(0.6),
        ));
    } else {
        // A circle drawn as a rotated square is fine for a demo; use a circle texture for real games.
        let r = 10.0 + (n % 3) as f32 * 4.0;
        e.world.spawn((
            Transform::from_xyz(pos.x, pos.y, 1.0),
            Sprite::solid(white, Vec2::splat(r * 2.0), color),
            Body2D::dynamic(Shape2D::circle(r)).bouncy(0.5),
        ));
    }
}

impl Game for Demo {
    fn init(&mut self, e: &mut Engine) {
        let white = e.renderer.white;
        e.world.spawn((Transform::IDENTITY, Camera2D::default()));
        let wall = Vec4::new(0.25, 0.28, 0.35, 1.0);
        for (x, y, w, h) in [(0.0, -300.0, 700.0, 30.0), (-350.0, -80.0, 30.0, 480.0), (350.0, -80.0, 30.0, 480.0)] {
            e.world.spawn((
                Transform::from_xy(x, y),
                Sprite::solid(white, Vec2::new(w, h), wall),
                Body2D::fixed(Shape2D::rect(w, h)),
            ));
        }
        e.world.spawn((Transform::from_xy(12.0, 12.0), Text::hud("Click / tap: spawn", 16.0)));
        for i in 0..20 {
            spawn_shape(e, Vec2::new((i % 5) as f32 * 40.0 - 80.0, 100.0 + (i / 5) as f32 * 40.0), i);
        }
        self.spawned = 20;
    }

    fn update(&mut self, e: &mut Engine) {
        if e.input.key_pressed(KeyCode::Escape) {
            e.quit();
        }
        let tilt = e.input.axis(KeyCode::ArrowLeft, KeyCode::ArrowRight) + e.input.axis(KeyCode::KeyA, KeyCode::KeyD);
        e.physics.gravity = Vec2::new(tilt * 600.0, -980.0);
        if e.input.pointer_pressed() {
            let p = e.screen_to_world_2d(e.input.pointer(), Vec2::ZERO, 1.0);
            spawn_shape(e, p, self.spawned);
            self.spawned += 1;
        }
    }
}

fn main() {
    run(AppConfig { title: "Brutal Engine - physics".into(), ..Default::default() }, Demo { spawned: 0 }).unwrap();
}
