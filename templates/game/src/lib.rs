//! Shared game code: runs on desktop (`src/main.rs`) and on Android (`android_main` below).

use brutal_engine::prelude::*;

/// Tap or click anywhere: the square glides there. Score counts the taps.
pub struct MyGame {
    target: Vec2,
    taps: u32,
}

#[derive(Default)]
struct Hero;
struct Hud;

impl MyGame {
    pub fn new() -> Self {
        Self { target: Vec2::ZERO, taps: 0 }
    }
}

impl Default for MyGame {
    fn default() -> Self {
        Self::new()
    }
}

impl Game for MyGame {
    fn init(&mut self, e: &mut Engine) {
        let white = e.renderer.white;
        e.renderer.clear_color = [0.05, 0.07, 0.12, 1.0];
        e.world.spawn((Transform::IDENTITY, Camera2D::default()));
        e.world.spawn((
            Hero,
            Transform::from_xyz(0.0, 0.0, 1.0),
            Sprite::solid(white, Vec2::splat(80.0), Vec4::new(0.3, 0.85, 1.0, 1.0)),
        ));
        e.world.spawn((Hud, Transform::from_xy(16.0, 12.0), Text::hud("", 28.0)));
    }

    fn update(&mut self, e: &mut Engine) {
        if e.input.key_pressed(KeyCode::Escape) {
            e.quit();
        }
        if e.input.pointer_pressed() {
            self.target = e.screen_to_world_2d(e.input.pointer(), Vec2::ZERO, 1.0);
            self.taps += 1;
        }
        let k = 1.0 - (-8.0 * e.time.delta).exp();
        for (_, (t, _)) in e.world.query_mut::<(&mut Transform, &Hero)>() {
            let p = t.xy().lerp(self.target, k);
            t.translation.x = p.x;
            t.translation.y = p.y;
            t.set_angle(t.angle() + e.time.delta);
        }
        let label = format!("Taps: {}   FPS: {:.0}", self.taps, e.time.fps);
        for (_, (text, _)) in e.world.query_mut::<(&mut Text, &Hud)>() {
            text.content = label.clone();
        }
    }
}

/// Android entry point (the activity calls this).
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: brutal_engine::AndroidApp) {
    brutal_engine::run_android(app, AppConfig { title: "My Game".into(), ..Default::default() }, MyGame::new()).unwrap();
}
