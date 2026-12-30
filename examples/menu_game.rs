//! A tiny complete game: main menu -> play -> game over, with buttons that work
//! by mouse or touch, a Cyrillic HUD and a high score that survives restarts.
//! Click the falling stars before they reach the bottom.
//! Run with: cargo run --release --example menu_game

use brutal_engine::prelude::*;

const FONT: &[u8] = include_bytes!("assets/FiraSans-Regular.ttf");

#[derive(PartialEq, Clone, Copy)]
enum State {
    Menu,
    Playing,
    GameOver,
}

struct Star {
    speed: f32,
}
struct Hud;

struct MenuGame {
    state: State,
    font: Option<FontHandle>,
    ui: Vec<Entity>,
    play_btn: Option<Entity>,
    quit_btn: Option<Entity>,
    score: u32,
    lives: i32,
    spawn_timer: f32,
    best: u32,
    storage: Option<Storage>,
    rng: Rng,
}

impl MenuGame {
    fn clear_ui(&mut self, e: &mut Engine) {
        for id in self.ui.drain(..) {
            let _ = e.world.despawn(id);
        }
        self.play_btn = None;
        self.quit_btn = None;
    }

    fn show_menu(&mut self, e: &mut Engine, title: &str) {
        self.clear_ui(e);
        let w = e.window_size();
        let font = self.font;
        let title_text = Text::hud(title, 56.0).with_font(font.unwrap()).with_color(Vec4::new(1.0, 0.9, 0.4, 1.0));
        let tw = e.renderer.measure_text(&title_text);
        self.ui.push(e.world.spawn((Transform::from_xyz(w.x * 0.5 - tw.x * 0.5, w.y * 0.22, 1.0), title_text)));
        let best = Text::hud(format!("Рекорд: {}", self.best), 28.0).with_font(font.unwrap());
        let bw = e.renderer.measure_text(&best);
        self.ui.push(e.world.spawn((Transform::from_xyz(w.x * 0.5 - bw.x * 0.5, w.y * 0.22 + 80.0, 1.0), best)));

        let size = Vec2::new(280.0, 64.0);
        let play = ui::spawn_button(e, "Играть", Vec2::new(w.x * 0.5, w.y * 0.55), size, font, 30.0);
        let quit = ui::spawn_button(e, "Выход", Vec2::new(w.x * 0.5, w.y * 0.55 + 90.0), size, font, 30.0);
        self.play_btn = Some(play);
        self.quit_btn = Some(quit);
        // Button labels are separate entities; remember every UI entity for cleanup.
        let ids: Vec<Entity> = e.world.query::<&Button>().iter().map(|(id, _)| id).collect();
        self.ui.extend(ids);
        let labels: Vec<Entity> = e.world.query::<&Text>().without::<&Hud>().iter().map(|(id, _)| id).collect();
        for l in labels {
            if !self.ui.contains(&l) {
                self.ui.push(l);
            }
        }
    }

    fn start(&mut self, e: &mut Engine) {
        self.clear_ui(e);
        self.score = 0;
        self.lives = 3;
        self.spawn_timer = 0.0;
        self.state = State::Playing;
    }

    fn game_over(&mut self, e: &mut Engine) {
        let stars: Vec<Entity> = e.world.query::<&Star>().iter().map(|(id, _)| id).collect();
        for s in stars {
            let _ = e.world.despawn(s);
        }
        if self.score > self.best {
            self.best = self.score;
            if let Some(st) = self.storage.as_mut() {
                st.set("best", &self.best);
                let _ = st.save();
            }
        }
        self.state = State::GameOver;
        let title = format!("Игра окончена: {}", self.score);
        self.show_menu(e, &title);
    }
}

impl Game for MenuGame {
    fn init(&mut self, e: &mut Engine) {
        e.renderer.clear_color = [0.03, 0.04, 0.10, 1.0];
        e.world.spawn((Transform::IDENTITY, Camera2D::default()));
        self.font = Some(e.renderer.load_font(FONT, 32.0).expect("font"));
        self.storage = Some(Storage::open("brutal_menu_game"));
        self.best = self.storage.as_ref().and_then(|s| s.get("best")).unwrap_or(0);
        e.world.spawn((
            Hud,
            Transform::from_xy(14.0, 10.0),
            Text::hud("", 26.0).with_font(self.font.unwrap()),
        ));
        self.show_menu(e, "Звёздопад");
    }

    fn update(&mut self, e: &mut Engine) {
        if e.input.key_pressed(KeyCode::Escape) {
            e.quit();
        }
        let hud = if self.state == State::Playing { format!("Счёт: {}   Жизни: {}", self.score, self.lives) } else { String::new() };
        for (_, (t, _)) in e.world.query_mut::<(&mut Text, &Hud)>() {
            t.content = hud.clone();
        }

        match self.state {
            State::Menu | State::GameOver => {
                if self.play_btn.is_some_and(|b| e.ui_clicks.contains(&b)) || e.input.key_pressed(KeyCode::Enter) {
                    self.start(e);
                } else if self.quit_btn.is_some_and(|b| e.ui_clicks.contains(&b)) {
                    e.quit();
                }
            }
            State::Playing => {
                let size = e.window_size();
                let dt = e.time.delta;
                self.spawn_timer -= dt;
                if self.spawn_timer <= 0.0 {
                    self.spawn_timer = 0.7 - (self.score as f32 * 0.01).min(0.4);
                    let x = self.rng.range(40.0, size.x - 40.0);
                    let white = e.renderer.white;
                    e.world.spawn((
                        Star { speed: 120.0 + self.score as f32 * 4.0 },
                        Transform::from_xyz(x, 0.0, 0.5),
                        Sprite::solid(white, Vec2::splat(44.0), Vec4::new(1.0, 0.85, 0.2, 1.0)),
                        ScreenSpace,
                    ));
                }
                let click = e.input.pointer_pressed().then(|| e.input.pointer());
                let mut hit = Vec::new();
                let mut missed = Vec::new();
                for (id, (t, s)) in e.world.query_mut::<(&mut Transform, &Star)>() {
                    t.translation.y += s.speed * dt; // UI space: Y grows downwards
                    t.set_angle(t.angle() + dt * 2.0);
                    if let Some(p) = click {
                        if (t.xy() - p).abs().max_element() < 30.0 {
                            hit.push(id);
                            continue;
                        }
                    }
                    if t.translation.y > size.y + 30.0 {
                        missed.push(id);
                    }
                }
                // Sparkle burst where a star was caught.
                let white = e.renderer.white;
                for id in &hit {
                    if let Ok(t) = e.world.get::<&Transform>(*id).map(|t| *t) {
                        e.world.spawn((
                            Transform::from_xyz(t.translation.x, t.translation.y, 2.0),
                            ParticleEmitter::burst(white, 18)
                                .in_screen_space()
                                .with_speed(80.0, 260.0)
                                .with_gravity(Vec2::new(0.0, 300.0))
                                .with_size(10.0, 2.0),
                        ));
                    }
                }
                self.score += hit.len() as u32;
                self.lives -= missed.len() as i32;
                for id in hit.into_iter().chain(missed) {
                    let _ = e.world.despawn(id);
                }
                if self.lives <= 0 {
                    self.game_over(e);
                }
            }
        }
    }
}

fn main() {
    let game = MenuGame {
        state: State::Menu,
        font: None,
        ui: Vec::new(),
        play_btn: None,
        quit_btn: None,
        score: 0,
        lives: 3,
        spawn_timer: 0.0,
        best: 0,
        storage: None,
        rng: Rng::from_time(),
    };
    run(AppConfig { title: "Звёздопад".into(), width: 900, height: 640, ..Default::default() }, game).unwrap();
}
