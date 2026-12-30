//! 3D demo: lit, rotating cubes and a sphere above a ground plane, with a
//! free-fly camera (WASD + Q/E, hold right mouse button and drag to look).
//! Run with: cargo run --release --example cubes_3d

use brutal_engine::prelude::*;

struct Spinner(f32);
struct FlyCam {
    yaw: f32,
    pitch: f32,
}

struct Demo;

impl Game for Demo {
    fn init(&mut self, e: &mut Engine) {
        let (cube, sphere, plane, white) = (e.renderer.cube, e.renderer.sphere, e.renderer.plane, e.renderer.white);
        e.renderer.clear_color = [0.35, 0.55, 0.85, 1.0];

        // A procedural checker texture, no asset files needed.
        let mut px = Vec::new();
        for y in 0..8 {
            for x in 0..8 {
                let c = if (x + y) % 2 == 0 { 230 } else { 90 };
                px.extend_from_slice(&[c, c, c, 255]);
            }
        }
        let checker = e.renderer.create_texture_rgba(8, 8, &px, Filter::Nearest);

        e.world.spawn((
            Transform::from_xyz(0.0, 3.0, 9.0),
            Camera3D::default(),
            FlyCam { yaw: 0.0, pitch: -0.2 },
        ));
        e.world.spawn((DirectionalLight::default(),));

        e.world.spawn((
            Transform::IDENTITY.with_uniform_scale(40.0),
            MeshRenderer::new(plane, checker).with_color(Vec4::new(0.5, 0.8, 0.5, 1.0)),
        ));

        for i in 0..7 {
            let a = i as f32 / 7.0 * std::f32::consts::TAU;
            let hue = i as f32 / 7.0;
            e.world.spawn((
                Spinner(0.5 + hue),
                Transform::from_xyz(a.cos() * 5.0, 1.5, a.sin() * 5.0 - 2.0),
                MeshRenderer::new(cube, checker).with_color(Vec4::new(1.0 - hue * 0.6, 0.4 + hue * 0.5, 0.3 + hue * 0.7, 1.0)),
            ));
        }
        let planet = e.world.spawn((
            Spinner(0.4),
            Transform::from_xyz(0.0, 2.0, -2.0).with_uniform_scale(3.0),
            MeshRenderer::new(sphere, white).with_color(Vec4::new(0.9, 0.3, 0.3, 1.0)),
        ));
        // A moon parented to the planet: its transform is local, so it orbits as the planet spins.
        e.world.spawn((
            Parent(planet),
            Transform::from_xyz(0.9, 0.0, 0.0).with_uniform_scale(0.25),
            MeshRenderer::new(sphere, white).with_color(Vec4::new(0.8, 0.8, 0.9, 1.0)),
        ));
    }

    fn update(&mut self, e: &mut Engine) {
        if e.input.key_pressed(KeyCode::Escape) {
            e.quit();
        }
        let dt = e.time.delta;
        for (_, (t, s)) in e.world.query_mut::<(&mut Transform, &Spinner)>() {
            t.rotation *= Quat::from_rotation_y(s.0 * dt) * Quat::from_rotation_x(s.0 * 0.5 * dt);
        }

        let look = e.input.mouse_down(MouseButton::Right);
        let delta = e.input.mouse_delta();
        let mv = Vec3::new(
            e.input.axis(KeyCode::KeyA, KeyCode::KeyD),
            e.input.axis(KeyCode::KeyQ, KeyCode::KeyE),
            e.input.axis(KeyCode::KeyS, KeyCode::KeyW),
        );
        let speed = if e.input.key_down(KeyCode::ShiftLeft) { 12.0 } else { 5.0 };
        for (_, (t, cam)) in e.world.query_mut::<(&mut Transform, &mut FlyCam)>() {
            if look {
                cam.yaw -= delta.x * 0.003;
                cam.pitch = (cam.pitch - delta.y * 0.003).clamp(-1.5, 1.5);
            }
            t.rotation = Quat::from_rotation_y(cam.yaw) * Quat::from_rotation_x(cam.pitch);
            let step = t.right() * mv.x + Vec3::Y * mv.y + t.forward() * mv.z;
            t.translation += step * speed * dt;
        }
    }
}

fn main() {
    let config = AppConfig { title: "Brutal Engine - 3D".into(), ..Default::default() };
    run(config, Demo).unwrap();
}
