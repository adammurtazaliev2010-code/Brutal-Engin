//! Window + event loop glue (winit).

use crate::engine::{AppConfig, Engine, Game};
use crate::renderer::Renderer;
use glam::Vec2;
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{Window, WindowId};

struct App<G: Game> {
    config: AppConfig,
    game: G,
    window: Option<Arc<Window>>,
    engine: Option<Engine>,
}

impl<G: Game> App<G> {
    fn frame(&mut self, el: &ActiveEventLoop) {
        let (Some(engine), Some(window)) = (self.engine.as_mut(), self.window.as_ref()) else { return };

        engine.time.tick();
        engine.ui_clicks = crate::ui::update_buttons(&mut engine.world, &engine.input);
        self.game.update(engine);
        crate::animation::animate_sprites(&mut engine.world, engine.time.delta);
        crate::particles::update_particles(&mut engine.world, engine.time.delta);

        let mut steps = 0;
        while engine.time.consume_fixed_step() {
            #[cfg(feature = "physics3d")]
            {
                let dt = engine.time.fixed_delta;
                engine.physics3d.step(&mut engine.world, dt);
            }
            #[cfg(feature = "physics")]
            {
                let dt = engine.time.fixed_delta;
                engine.physics.step(&mut engine.world, dt);
            }
            self.game.fixed_update(engine);
            steps += 1;
            if steps >= crate::time::Time::MAX_FIXED_STEPS {
                engine.time.clamp_accumulator();
                break;
            }
        }

        crate::hierarchy::propagate_transforms(&mut engine.world);
        let size = window.inner_size();
        if size.width > 0 && size.height > 0 {
            let game = &mut self.game;
            engine.renderer.render_with(&engine.world, Some(&mut |args| game.overlay(args)));
        }
        engine.input.end_frame();

        if engine.should_quit() {
            el.exit();
        }
    }
}

impl<G: Game> ApplicationHandler for App<G> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let window = match &self.window {
            Some(w) => w.clone(),
            None => {
                let attrs = Window::default_attributes()
                    .with_title(self.config.title.clone())
                    .with_inner_size(PhysicalSize::new(self.config.width, self.config.height))
                    .with_resizable(self.config.resizable);
                match el.create_window(attrs) {
                    Ok(w) => Arc::new(w),
                    Err(e) => {
                        log::error!("could not create window: {e}");
                        el.exit();
                        return;
                    }
                }
            }
        };
        self.window = Some(window.clone());

        match self.engine.as_mut() {
            // Returning from the background (Android): only the surface needs rebuilding.
            Some(engine) => {
                if let Err(e) = engine.renderer.resume(window.clone()) {
                    log::error!("{e}");
                    el.exit();
                }
            }
            None => match Renderer::new(window.clone(), self.config.vsync) {
                Ok(renderer) => {
                    let mut engine = Engine::new(renderer, window.clone(), self.config.fixed_hz);
                    self.game.init(&mut engine);
                    self.engine = Some(engine);
                }
                Err(e) => {
                    log::error!("{e}");
                    el.exit();
                    return;
                }
            },
        }
        window.request_redraw();
    }

    fn suspended(&mut self, _el: &ActiveEventLoop) {
        if let Some(engine) = self.engine.as_mut() {
            engine.renderer.suspend();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let Some(engine) = self.engine.as_mut() {
            let essential = matches!(event, WindowEvent::Resized(_) | WindowEvent::CloseRequested | WindowEvent::RedrawRequested);
            if self.game.window_event(engine, &event) && !essential {
                return;
            }
        }
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => {
                if let Some(engine) = self.engine.as_mut() {
                    engine.renderer.resize(size.width, size.height);
                    self.game.resized(engine, size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let (Some(engine), PhysicalKey::Code(code)) = (self.engine.as_mut(), event.physical_key) {
                    if !event.repeat {
                        engine.input.set_key(code, event.state == ElementState::Pressed);
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(engine) = self.engine.as_mut() {
                    engine.input.set_mouse_pos(Vec2::new(position.x as f32, position.y as f32));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(engine) = self.engine.as_mut() {
                    engine.input.set_button(button, state == ElementState::Pressed);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some(engine) = self.engine.as_mut() {
                    let d = match delta {
                        MouseScrollDelta::LineDelta(x, y) => Vec2::new(x, y),
                        MouseScrollDelta::PixelDelta(p) => Vec2::new(p.x as f32, p.y as f32) / 40.0,
                    };
                    engine.input.add_scroll(d);
                }
            }
            WindowEvent::Touch(t) => {
                if let Some(engine) = self.engine.as_mut() {
                    let p = Vec2::new(t.location.x as f32, t.location.y as f32);
                    match t.phase {
                        TouchPhase::Started => engine.input.touch_down(t.id, p),
                        TouchPhase::Moved => engine.input.touch_move(t.id, p),
                        TouchPhase::Ended | TouchPhase::Cancelled => engine.input.touch_up(t.id),
                    }
                }
            }
            WindowEvent::RedrawRequested => self.frame(el),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}

fn run_loop<G: Game>(event_loop: EventLoop<()>, config: AppConfig, game: G) -> Result<(), winit::error::EventLoopError> {
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App { config, game, window: None, engine: None };
    event_loop.run_app(&mut app)
}

/// Open a window and run `game` until it quits. Desktop entry point.
#[cfg(not(target_os = "android"))]
pub fn run<G: Game>(config: AppConfig, game: G) -> Result<(), winit::error::EventLoopError> {
    let _ = env_logger::try_init();
    run_loop(EventLoop::new()?, config, game)
}

/// Android entry point. Call it from `#[no_mangle] fn android_main(app: AndroidApp)`.
#[cfg(target_os = "android")]
pub fn run_android<G: Game>(
    android_app: winit::platform::android::activity::AndroidApp,
    config: AppConfig,
    game: G,
) -> Result<(), winit::error::EventLoopError> {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    if let Some(dir) = android_app.internal_data_path() {
        crate::storage::set_platform_dir(dir);
    }
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info));
    let event_loop = EventLoop::builder().with_android_app(android_app).build()?;
    run_loop(event_loop, config, game)
}
