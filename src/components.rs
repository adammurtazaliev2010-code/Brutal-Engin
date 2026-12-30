//! Built-in ECS components understood by the renderer.

use crate::renderer::{MeshHandle, TextureHandle};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};

/// Position, rotation and scale of an entity in world space.
///
/// 2D games use `translation.x/y` for position, `translation.z` for draw
/// order (higher = in front) and rotation around the Z axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    pub const IDENTITY: Self = Self { translation: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE };

    pub fn from_xyz(x: f32, y: f32, z: f32) -> Self {
        Self { translation: Vec3::new(x, y, z), ..Self::IDENTITY }
    }
    pub fn from_xy(x: f32, y: f32) -> Self {
        Self::from_xyz(x, y, 0.0)
    }
    pub fn from_translation(t: Vec3) -> Self {
        Self { translation: t, ..Self::IDENTITY }
    }
    pub fn with_scale(mut self, s: Vec3) -> Self {
        self.scale = s;
        self
    }
    pub fn with_uniform_scale(mut self, s: f32) -> Self {
        self.scale = Vec3::splat(s);
        self
    }
    pub fn with_rotation(mut self, r: Quat) -> Self {
        self.rotation = r;
        self
    }
    /// Orient the transform so that its forward (-Z) axis points at `target`.
    pub fn looking_at(mut self, target: Vec3, up: Vec3) -> Self {
        let m = Mat4::look_at_rh(self.translation, target, up).inverse();
        self.rotation = Quat::from_mat4(&m);
        self
    }
    /// 2D rotation angle in radians (rotation around Z).
    pub fn angle(&self) -> f32 {
        self.rotation.to_euler(glam::EulerRot::ZYX).0
    }
    pub fn set_angle(&mut self, radians: f32) {
        self.rotation = Quat::from_rotation_z(radians);
    }
    pub fn xy(&self) -> Vec2 {
        self.translation.truncate()
    }
    /// Local -Z axis in world space.
    pub fn forward(&self) -> Vec3 {
        self.rotation * Vec3::NEG_Z
    }
    pub fn right(&self) -> Vec3 {
        self.rotation * Vec3::X
    }
    pub fn up(&self) -> Vec3 {
        self.rotation * Vec3::Y
    }
    /// Local-to-world matrix.
    pub fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}

/// A textured, tinted rectangle drawn by the 2D renderer.
#[derive(Debug, Clone, Copy)]
pub struct Sprite {
    pub texture: TextureHandle,
    /// Size in world units (pixels at camera zoom 1), multiplied by `Transform::scale`.
    pub size: Vec2,
    /// RGBA tint, multiplied with the texture colour.
    pub color: Vec4,
    /// Sub-rectangle of the texture as `(u, v, width, height)` in `0..1`.
    /// Use it for sprite sheets. A negative width/height flips the sprite.
    pub uv_rect: Vec4,
}

impl Sprite {
    pub fn new(texture: TextureHandle, size: Vec2) -> Self {
        Self { texture, size, color: Vec4::ONE, uv_rect: Vec4::new(0.0, 0.0, 1.0, 1.0) }
    }
    /// A solid-colour rectangle (uses the built-in white texture).
    pub fn solid(renderer_white: TextureHandle, size: Vec2, color: Vec4) -> Self {
        Self { color, ..Self::new(renderer_white, size) }
    }
    pub fn with_color(mut self, c: Vec4) -> Self {
        self.color = c;
        self
    }
    pub fn flipped_x(mut self) -> Self {
        self.uv_rect.x += self.uv_rect.z;
        self.uv_rect.z = -self.uv_rect.z;
        self
    }
    /// Pick cell `index` from a uniform grid of `cols` x `rows` frames.
    pub fn with_frame(mut self, index: u32, cols: u32, rows: u32) -> Self {
        let (w, h) = (1.0 / cols as f32, 1.0 / rows as f32);
        self.uv_rect = Vec4::new((index % cols) as f32 * w, (index / cols) as f32 * h, w, h);
        self
    }
}

/// A 3D mesh drawn with simple directional lighting.
#[derive(Debug, Clone, Copy)]
pub struct MeshRenderer {
    pub mesh: MeshHandle,
    pub texture: TextureHandle,
    /// RGBA tint, multiplied with the texture colour.
    pub color: Vec4,
}

impl MeshRenderer {
    pub fn new(mesh: MeshHandle, texture: TextureHandle) -> Self {
        Self { mesh, texture, color: Vec4::ONE }
    }
    pub fn with_color(mut self, c: Vec4) -> Self {
        self.color = c;
        self
    }
}

/// 2D camera. Put it on an entity with a `Transform` to move/zoom the view.
#[derive(Debug, Clone, Copy)]
pub struct Camera2D {
    /// Zoom factor: 2.0 shows everything twice as large.
    pub zoom: f32,
    pub active: bool,
}
impl Default for Camera2D {
    fn default() -> Self {
        Self { zoom: 1.0, active: true }
    }
}

/// Perspective 3D camera. Looks along the entity's -Z axis.
#[derive(Debug, Clone, Copy)]
pub struct Camera3D {
    pub fov_y: f32,
    pub near: f32,
    pub far: f32,
    pub active: bool,
}
impl Default for Camera3D {
    fn default() -> Self {
        Self { fov_y: 60f32.to_radians(), near: 0.1, far: 1000.0, active: true }
    }
}

/// A sun-like light. The first one found is used; otherwise a default is applied.
#[derive(Debug, Clone, Copy)]
pub struct DirectionalLight {
    /// Direction the light travels in (does not need to be normalised).
    pub direction: Vec3,
    pub color: Vec3,
    pub ambient: Vec3,
}
impl Default for DirectionalLight {
    fn default() -> Self {
        Self { direction: Vec3::new(-0.4, -1.0, -0.3), color: Vec3::splat(1.0), ambient: Vec3::splat(0.2) }
    }
}

/// Makes this entity's `Transform` relative to another entity's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parent(pub hecs::Entity);

/// World-space matrix, maintained by the engine for entities with a [`Parent`].
#[derive(Debug, Clone, Copy)]
pub struct GlobalTransform(pub Mat4);

/// Draw this `Sprite` in window pixels (origin top-left, Y down, `Transform` = centre)
/// instead of world space. Use it for HUD elements and buttons.
#[derive(Debug, Clone, Copy, Default)]
pub struct ScreenSpace;

/// Optional human-readable name for debugging.
#[derive(Debug, Clone)]
pub struct Name(pub String);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angle_roundtrip() {
        let mut t = Transform::IDENTITY;
        t.set_angle(0.7);
        assert!((t.angle() - 0.7).abs() < 1e-5);
    }

    #[test]
    fn looking_at_points_forward() {
        let t = Transform::from_xyz(0.0, 0.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y);
        assert!((t.forward() - Vec3::NEG_Z).length() < 1e-5);
    }

    #[test]
    fn sprite_frame_picks_grid_cell() {
        let s = Sprite::new(TextureHandle(0), Vec2::ONE).with_frame(5, 4, 4);
        assert_eq!(s.uv_rect, Vec4::new(0.25, 0.25, 0.25, 0.25));
    }
}
