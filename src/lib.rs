//! # Brutal Engine
//!
//! A compact 2D + 3D game engine built on `wgpu`, `winit` and the `hecs` ECS.
//! Runs on Windows, Linux, macOS and Android (iOS and web need extra setup).
//!
//! ```no_run
//! use brutal_engine::prelude::*;
//!
//! struct MyGame;
//! impl Game for MyGame {
//!     fn init(&mut self, e: &mut Engine) {
//!         let white = e.renderer.white;
//!         e.world.spawn((Transform::IDENTITY, Camera2D::default()));
//!         e.world.spawn((Transform::from_xy(0.0, 0.0), Sprite::solid(white, Vec2::splat(64.0), Vec4::new(1.0, 0.4, 0.2, 1.0))));
//!     }
//! }
//!
//! fn main() { run(AppConfig::default(), MyGame).unwrap(); }
//! ```

mod app;
#[cfg(feature = "audio")]
pub mod audio;
pub mod animation;
pub mod components;
mod engine;
pub mod font;
pub mod hierarchy;
pub mod input;
pub mod model;
pub mod mesh;
pub mod physics2d;
#[cfg(feature = "physics3d")]
pub mod physics3d;
#[cfg(feature = "physics")]
pub mod physics;
pub mod renderer;
pub mod text;
pub mod particles;
pub mod random;
pub mod scene;
#[cfg(feature = "scripting")]
pub mod extscript;
#[cfg(feature = "scripting")]
pub mod script;
#[cfg(feature = "scripting")]
pub mod runtime;
pub mod tilemap;
pub mod time;
pub mod tween;
pub mod ui;
pub mod storage;

#[cfg(not(target_os = "android"))]
pub use app::run;
#[cfg(target_os = "android")]
pub use app::run_android;
pub use engine::{screen_to_world_2d, AppConfig, Engine, Game};
/// The Android activity handle passed to `android_main`.
#[cfg(target_os = "android")]
pub use winit::platform::android::activity::AndroidApp;
pub use glam;
pub use wgpu;
pub use winit;
pub use hecs;

/// Everything you normally need, in one import.
pub mod prelude {
    #[cfg(not(target_os = "android"))]
    pub use crate::app::run;
    #[cfg(target_os = "android")]
    pub use crate::app::run_android;
    pub use crate::animation::SpriteAnimation;
    #[cfg(feature = "audio")]
    pub use crate::audio::{Audio, Music, Sound};
    pub use crate::components::*;
    pub use crate::hierarchy::{despawn_recursive, children_of};
    pub use crate::engine::{AppConfig, Engine, Game};
    pub use crate::input::{Input, KeyCode, MouseButton};
    pub use crate::mesh::{MeshData, Vertex};
    #[cfg(feature = "physics")]
    pub use crate::physics::{Body2D, BodyKind, CollisionPair, Physics2D, Shape2D};
    #[cfg(feature = "physics3d")]
    pub use crate::physics3d::{Body3D, BodyKind3D, CollisionPair3D, Physics3D, Shape3D};
    pub use crate::physics2d::{self, Collider2D, Velocity2D};
    pub use crate::renderer::{Filter, MeshHandle, Renderer, TextureHandle};
    pub use crate::font::FontHandle;
    pub use crate::text::Text;
    pub use crate::particles::ParticleEmitter;
    pub use crate::random::Rng;
    pub use crate::storage::Storage;
    pub use crate::tilemap::Tilemap;
    pub use crate::tween::{lerp_vec2, Ease, Tween};
    pub use crate::time::Time;
    pub use crate::ui::{self, Button}; 
    pub use glam::{Mat4, Quat, UVec2, Vec2, Vec3, Vec4};
    pub use hecs::{Entity, World};
}
