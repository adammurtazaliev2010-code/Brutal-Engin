//! 3D physics demo: press Space (or tap) to drop cubes and balls onto a floor.
//! Right mouse + drag looks around, WASD flies. Run with:
//! cargo run --release --features physics3d --example physics_3d

use brutal_engine::prelude::*;

struct FlyCam {
    yaw: f32,
    pitch: f32,
}

struct Demo {
    rng: Rng,
}

impl Demo {
    fn drop_shape(&mut self, e: &mut Engine, at: Vec3) {
        let (cube, sphere, white) = (e.renderer.cube, e.renderer.sphere, e.renderer.white);
        let color = Vec4::new(self.rng.range(0.3, 1.0), self.rng.range(0.3, 1.0), self.rng.range(0.3, 1.0), 1.0);
        if self.rng.chance(0.5) {
            let s = self.rng.range(0.6, 1.2);
            e.world.spawn((
                Transform::from_translation(at).with_uniform_scale(s).with_rotation(Quat::from_rotation_z(self.rng.range(0.0, 3.0))),
                MeshRenderer::new(cube, white).with_color(color),
                Body3D::dynamic(Shape3D::cuboid(s, s, s)),
            ));
        } else {
            let r = self.rng.range(0.3, 0.6);
            e.world.spawn((
                Transform::from_translation(at).with_uniform_scale(r * 2.0),
                MeshRenderer::new(sphere, white).with_color(color),
                Body3D::dynamic(Shape3D::sphere(r)).bouncy(0.5),
            ));
        }
    }
}

impl Game for Demo {
    fn init(&mut self, e: &mut Engine) {
        let (cube, white) = (e.renderer.cube, e.renderer.white);
        e.renderer.clear_color = [0.35, 0.55, 0.85, 1.0];
        e.world.spawn((Transform::from_xyz(0.0, 6.0, 16.0).looking_at(Vec3::new(0.0, 2.0, 0.0), Vec3::Y), Camera3D::default(), FlyCam { yaw: 0.0, pitch: -0.3 }));
        e.world.spawn((DirectionalLight::default(),));
        // Floor: a flattened cube, with a matching physics box.
        e.world.spawn((
            Transform::from_xyz(0.0, -0.5, 0.0).with_scale(Vec3::new(30.0, 1.0, 30.0)),
            MeshRenderer::new(cube, white).with_color(Vec4::new(0.4, 0.6, 0.4, 1.0)),
            Body3D::fixed(Shape3D::cuboid(30.0, 1.0, 30.0)),
        ));
        for i in 0..10 {
            self.drop_shape(e, Vec3::new((i % 3) as f32 * 1.5 - 1.5, 3.0 + i as f32 * 1.2, 0.0));
        }
        e.world.spawn((Transform::from_xy(12.0, 12.0), Text::hud("Space / tap: drop", 16.0)));
    }

    fn update(&mut self, e: &mut Engine) {
        if e.input.key_pressed(KeyCode::Escape) {
            e.quit();
        }
        if e.input.key_pressed(KeyCode::Space) || e.input.pointer_pressed() {
            let at = Vec3::new(self.rng.range(-3.0, 3.0), 12.0, self.rng.range(-3.0, 3.0));
            self.drop_shape(e, at);
        }
        let dt = e.time.delta;
        let look = e.input.mouse_down(MouseButton::Right);
        let d = e.input.mouse_delta();
        let mv = Vec3::new(e.input.axis(KeyCode::KeyA, KeyCode::KeyD), 0.0, e.input.axis(KeyCode::KeyS, KeyCode::KeyW));
        for (_, (t, c)) in e.world.query_mut::<(&mut Transform, &mut FlyCam)>() {
            if look {
                c.yaw -= d.x * 0.003;
                c.pitch = (c.pitch - d.y * 0.003).clamp(-1.5, 1.5);
                t.rotation = Quat::from_rotation_y(c.yaw) * Quat::from_rotation_x(c.pitch);
            }
            let step = t.right() * mv.x + t.forward() * mv.z;
            t.translation += step * 8.0 * dt;
        }
    }
}

fn main() {
    run(AppConfig { title: "Brutal Engine - 3D physics".into(), ..Default::default() }, Demo { rng: Rng::from_time() }).unwrap();
}
