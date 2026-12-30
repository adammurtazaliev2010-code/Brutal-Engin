//! The [`Engine`] context handed to your game each frame, and the [`Game`] trait.

use crate::input::Input;
use crate::renderer::Renderer;
use crate::time::Time;
use glam::{Vec2, Vec3};
use hecs::{Entity, World};

/// Everything a game can touch. Passed to every [`Game`] callback.
pub struct Engine {
    /// All entities and components.
    pub world: World,
    pub input: Input,
    pub time: Time,
    /// Create textures/meshes and tweak rendering settings here.
    pub renderer: Renderer,
    /// The OS window.
    pub window: std::sync::Arc<winit::window::Window>,
    /// Rigid-body 2D physics, stepped automatically before each `fixed_update`.
    #[cfg(feature = "physics")]
    pub physics: crate::physics::Physics2D,
    /// Rigid-body 3D physics, stepped automatically before each `fixed_update`.
    #[cfg(feature = "physics3d")]
    pub physics3d: crate::physics3d::Physics3D,
    /// Sound output; `None` if no device is available. Requires the `audio` feature.
    #[cfg(feature = "audio")]
    pub audio: Option<crate::audio::Audio>,
    /// Buttons clicked this frame (see [`crate::ui`]).
    pub ui_clicks: Vec<Entity>,
    exit: bool,
}

impl Engine {
    pub(crate) fn new(renderer: Renderer, window: std::sync::Arc<winit::window::Window>, fixed_hz: f32) -> Self {
        Self { world: World::new(), input: Input::default(), time: Time::new(fixed_hz), renderer, window,
            #[cfg(feature = "physics")]
            physics: crate::physics::Physics2D::default(),
            #[cfg(feature = "physics3d")]
            physics3d: crate::physics3d::Physics3D::default(),
            #[cfg(feature = "audio")]
            audio: crate::audio::Audio::new(),
            ui_clicks: Vec::new(),
            exit: false,
        }
    }

    /// Ask the engine to close the window and stop after this frame.
    pub fn quit(&mut self) {
        self.exit = true;
    }
    pub(crate) fn should_quit(&self) -> bool {
        self.exit
    }

    /// Window size in physical pixels.
    pub fn window_size(&self) -> Vec2 {
        self.renderer.size().as_vec2()
    }

    /// Load a `.glb`/`.gltf` model and spawn it as a root entity with one child per
    /// mesh part. Returns the root; move or despawn it (with
    /// [`crate::hierarchy::despawn_recursive`]) to affect the whole model.
    pub fn spawn_model(&mut self, bytes: &[u8], transform: crate::components::Transform) -> Result<hecs::Entity, String> {
        use crate::components::{MeshRenderer, Parent};
        let parts = crate::model::parse_gltf(bytes)?;
        let root = self.world.spawn((transform,));
        let mut textures: std::collections::HashMap<usize, crate::renderer::TextureHandle> = Default::default();
        for part in parts {
            let tex = match (part.image_id, &part.image) {
                (Some(id), Some(data)) => match textures.get(&id) {
                    Some(t) => *t,
                    None => {
                        let t = self.renderer.load_texture_bytes(data, crate::renderer::Filter::Linear).unwrap_or(self.renderer.white);
                        textures.insert(id, t);
                        t
                    }
                },
                _ => self.renderer.white,
            };
            let mesh = self.renderer.create_mesh(&part.mesh);
            let (scale, rotation, translation) = part.transform.to_scale_rotation_translation();
            self.world.spawn((
                Parent(root),
                crate::components::Transform { translation, rotation, scale },
                MeshRenderer::new(mesh, tex).with_color(part.color),
            ));
        }
        Ok(root)
    }

    /// Convert a screen position (pixels, origin top-left) to 2D world
    /// coordinates for a camera at `cam_pos` with the given `zoom`.
    pub fn screen_to_world_2d(&self, screen: Vec2, cam_pos: Vec2, zoom: f32) -> Vec2 {
        screen_to_world_2d(screen, self.window_size(), cam_pos, zoom)
    }
}

/// Pure version of [`Engine::screen_to_world_2d`], easy to unit test.
pub fn screen_to_world_2d(screen: Vec2, window: Vec2, cam_pos: Vec2, zoom: f32) -> Vec2 {
    let centered = Vec2::new(screen.x - window.x * 0.5, window.y * 0.5 - screen.y);
    cam_pos + centered / zoom.max(1e-4)
}

/// Implement this for your game and pass it to [`crate::run`].
pub trait Game {
    /// Called once, after the window and GPU are ready. Load assets and spawn entities here.
    fn init(&mut self, engine: &mut Engine);
    /// Called every frame, before rendering.
    fn update(&mut self, _engine: &mut Engine) {}
    /// Called at a fixed rate (default 60 Hz), zero or more times per frame. Put physics here.
    fn fixed_update(&mut self, _engine: &mut Engine) {}
    /// Called for every window event before the engine handles it. Return `true` to
    /// consume it (the engine then skips its own input handling), e.g. when a GUI wants the click.
    fn window_event(&mut self, _engine: &mut Engine, _event: &winit::event::WindowEvent) -> bool {
        false
    }
    /// Called after the scene is drawn, with the frame still open: draw a GUI overlay here.
    fn overlay(&mut self, _args: &mut crate::renderer::OverlayArgs) {}
    /// Called when the window is resized (physical pixels).
    fn resized(&mut self, _engine: &mut Engine, _width: u32, _height: u32) {}
}

/// Window and loop settings.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub vsync: bool,
    /// Fixed updates per second.
    pub fixed_hz: f32,
    pub resizable: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self { title: "Brutal Engine".into(), width: 1280, height: 720, vsync: true, fixed_hz: 60.0, resizable: true }
    }
}

// Silence an unused import warning on targets where Vec3 isn't otherwise referenced.
#[allow(unused)]
fn _assert_types(_: Vec3) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_center_maps_to_camera() {
        let w = Vec2::new(800.0, 600.0);
        assert_eq!(screen_to_world_2d(Vec2::new(400.0, 300.0), w, Vec2::new(5.0, 7.0), 1.0), Vec2::new(5.0, 7.0));
    }

    #[test]
    fn screen_y_is_flipped_and_zoom_applied() {
        let w = Vec2::new(800.0, 600.0);
        // top-left corner, zoom 2: half the distance in world units, y up
        let p = screen_to_world_2d(Vec2::ZERO, w, Vec2::ZERO, 2.0);
        assert_eq!(p, Vec2::new(-200.0, 150.0));
    }
}
