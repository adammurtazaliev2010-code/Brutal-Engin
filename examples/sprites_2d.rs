//! 2D demo: a player moved with WASD / arrows (or by touching the screen),
//! bouncing coins, a following camera and collision detection.
//! Run with: cargo run --release --example sprites_2d
//! With sound:  cargo run --release --features audio --example sprites_2d

use brutal_engine::prelude::*;

struct Player;
struct Coin;
struct Hud;

const FONT: &[u8] = include_bytes!("assets/FiraSans-Regular.ttf");

#[derive(Default)]
struct Demo {
    score: u32,
    #[cfg(feature = "audio")]
    pickup: Option<Sound>,
}

/// Synthesise a short 16-bit mono WAV beep so the demo needs no sound files.
#[cfg(feature = "audio")]
fn beep_wav(freq: f32, seconds: f32) -> Vec<u8> {
    let rate = 44_100u32;
    let n = (rate as f32 * seconds) as u32;
    let mut data = Vec::new();
    for i in 0..n {
        let t = i as f32 / rate as f32;
        let fade = 1.0 - i as f32 / n as f32;
        let v = (t * freq * std::f32::consts::TAU).sin() * fade * 0.4;
        data.extend_from_slice(&((v * i16::MAX as f32) as i16).to_le_bytes());
    }
    let mut w = Vec::new();
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    for v in [16u32, 0x0001_0001, rate, rate * 2, 0x0010_0002] {
        w.extend_from_slice(&v.to_le_bytes());
    }
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(data.len() as u32).to_le_bytes());
    w.extend_from_slice(&data);
    w
}

impl Game for Demo {
    fn init(&mut self, e: &mut Engine) {
        #[cfg(feature = "audio")]
        {
            self.pickup = Some(Sound::new(&beep_wav(880.0, 0.12)));
        }
        let white = e.renderer.white;
        // TTF font with Cyrillic support, rasterised at the size we draw it.
        let font = e.renderer.load_font(FONT, 24.0).expect("font");
        e.renderer.clear_color = [0.02, 0.03, 0.06, 1.0];
        e.world.spawn((Name("camera".into()), Transform::IDENTITY, Camera2D::default()));

        // Checkerboard floor, one sprite per tile.
        for x in -10..10 {
            for y in -6..6 {
                let shade = if (x + y) % 2 == 0 { 0.10 } else { 0.14 };
                e.world.spawn((
                    Transform::from_xyz(x as f32 * 64.0, y as f32 * 64.0, -10.0),
                    Sprite::solid(white, Vec2::splat(64.0), Vec4::new(shade, shade, shade + 0.04, 1.0)),
                ));
            }
        }

        e.world.spawn((
            Player,
            Transform::from_xyz(0.0, 0.0, 5.0),
            Sprite::solid(white, Vec2::splat(48.0), Vec4::new(0.2, 0.8, 1.0, 1.0)),
            Collider2D::new(48.0, 48.0),
            Velocity2D::default(),
        ));

        // HUD: pixels from the top-left corner of the window.
        e.world.spawn((
            Hud,
            Transform::from_xy(12.0, 12.0),
            Text::hud("", 24.0).with_font(font).with_color(Vec4::new(1.0, 1.0, 0.6, 1.0)),
        ));
        e.world.spawn((
            Transform::from_xyz(-120.0, 60.0, 8.0),
            Text::new("WASD или касание: движение", 20.0).with_font(font),
        ));

        for i in 0..12 {
            let a = i as f32 / 12.0 * std::f32::consts::TAU;
            e.world.spawn((
                Coin,
                Transform::from_xyz(a.cos() * 260.0, a.sin() * 180.0, 1.0),
                Sprite::solid(white, Vec2::splat(24.0), Vec4::new(1.0, 0.85, 0.1, 1.0)),
                Collider2D::new(24.0, 24.0),
            ));
        }
    }

    fn update(&mut self, e: &mut Engine) {
        if e.input.key_pressed(KeyCode::Escape) {
            e.quit();
        }
        let time = e.time.elapsed as f32;

        let hud = format!("Счёт: {}\nFPS: {:.0}", self.score, e.time.fps);
        for (_, (t, _)) in e.world.query_mut::<(&mut Text, &Hud)>() {
            t.content = hud.clone();
        }

        // Spin the coins.
        for (_, (t, _)) in e.world.query_mut::<(&mut Transform, &Coin)>() {
            t.set_angle(time * 2.0);
        }

        // Steering: keyboard axes, or move towards the pointer (mouse/touch).
        let mut dir = Vec2::new(
            e.input.axis(KeyCode::KeyA, KeyCode::KeyD) + e.input.axis(KeyCode::ArrowLeft, KeyCode::ArrowRight),
            e.input.axis(KeyCode::KeyS, KeyCode::KeyW) + e.input.axis(KeyCode::ArrowDown, KeyCode::ArrowUp),
        );
        let cam_pos = e.world.query::<(&Transform, &Camera2D)>().iter().next().map(|(_, (t, _))| t.xy()).unwrap_or_default();
        if e.input.pointer_down() {
            let target = e.screen_to_world_2d(e.input.pointer(), cam_pos, 1.0);
            for (_, (t, _)) in e.world.query::<(&Transform, &Player)>().iter() {
                dir = (target - t.xy()).normalize_or_zero();
            }
        }
        for (_, (v, _)) in e.world.query_mut::<(&mut Velocity2D, &Player)>() {
            v.0 = dir.normalize_or_zero() * 320.0;
        }

        // Camera follows the player smoothly.
        let player_pos = e.world.query::<(&Transform, &Player)>().iter().next().map(|(_, (t, _))| t.xy());
        if let Some(p) = player_pos {
            let k = 1.0 - (-6.0 * e.time.delta).exp();
            for (_, (t, _)) in e.world.query_mut::<(&mut Transform, &Camera2D)>() {
                let new = t.xy().lerp(p, k);
                t.translation.x = new.x;
                t.translation.y = new.y;
            }
        }
    }

    fn fixed_update(&mut self, e: &mut Engine) {
        physics2d::integrate(&mut e.world, e.time.fixed_delta);

        // Collect coins touched by the player.
        let mut taken = Vec::new();
        for (a, b) in physics2d::find_overlaps(&e.world) {
            for (p, c) in [(a, b), (b, a)] {
                if e.world.get::<&Player>(p).is_ok() && e.world.get::<&Coin>(c).is_ok() {
                    taken.push(c);
                }
            }
        }
        for c in taken {
            if e.world.despawn(c).is_ok() {
                self.score += 1;
                #[cfg(feature = "audio")]
                if let (Some(audio), Some(snd)) = (e.audio.as_ref(), self.pickup.as_ref()) {
                    audio.play(snd, 1.0);
                }
                log::info!("score: {}", self.score);
            }
        }
    }
}

fn main() {
    let config = AppConfig { title: "Brutal Engine - 2D".into(), ..Default::default() };
    run(config, Demo::default()).unwrap();
}
