//! Scene files: the data the editor saves and the player loads.
//!
//! A scene is a list of entities, each with optional 2D components. Everything is
//! plain `serde` data (stored as JSON), so scenes can also be edited by hand.

use crate::components::*;
use crate::font::FontHandle;
use crate::renderer::{Filter, Renderer, TextureHandle};
use crate::text::Text;
use glam::{Vec2, Vec4};
use hecs::{Entity, EntityBuilder, World};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn one() -> [f32; 2] {
    [1.0, 1.0]
}
fn white() -> [f32; 4] {
    [1.0; 4]
}
fn bg() -> [f32; 4] {
    [0.08, 0.09, 0.13, 1.0]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpriteData {
    /// Path relative to the project folder (e.g. `assets/hero.png`); `None` draws a solid colour.
    #[serde(default)]
    pub texture: Option<String>,
    pub size: [f32; 2],
    #[serde(default = "white")]
    pub color: [f32; 4],
}

/// Sprite-sheet animation: the picture is a uniform grid of `cols` x `rows` frames.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AnimData {
    pub cols: u32,
    pub rows: u32,
    /// First frame of the clip (row-major, from 0).
    pub first: u32,
    pub frames: u32,
    pub fps: f32,
    #[serde(default = "yes")]
    pub looping: bool,
}
fn yes() -> bool {
    true
}
impl Default for AnimData {
    fn default() -> Self {
        Self { cols: 4, rows: 1, first: 0, frames: 4, fps: 8.0, looping: true }
    }
}

/// A grid of tiles taken from a sprite sheet. The entity position is the centre of the map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TilemapData {
    #[serde(default)]
    pub texture: Option<String>,
    /// The sheet is `sheet_cols` x `sheet_rows` equal tiles; tile numbers count row by row from 0.
    pub sheet_cols: u32,
    pub sheet_rows: u32,
    /// Size of one tile in the world.
    pub tile: [f32; 2],
    pub width: u32,
    pub height: u32,
    /// `width * height` tile numbers, row by row from the top; -1 is empty.
    pub tiles: Vec<i32>,
    /// Non-empty tiles block physics bodies.
    #[serde(default)]
    pub solid: bool,
}

impl TilemapData {
    pub fn new(width: u32, height: u32) -> Self {
        Self { texture: None, sheet_cols: 4, sheet_rows: 4, tile: [32.0, 32.0], width, height, tiles: vec![-1; (width * height) as usize], solid: false }
    }
    pub fn get(&self, x: i32, y: i32) -> i32 {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return -1;
        }
        self.tiles.get((y as u32 * self.width + x as u32) as usize).copied().unwrap_or(-1)
    }
    pub fn set(&mut self, x: i32, y: i32, v: i32) {
        if x >= 0 && y >= 0 && x < self.width as i32 && y < self.height as i32 {
            self.fix_len();
            self.tiles[(y as u32 * self.width + x as u32) as usize] = v.max(-1);
        }
    }
    fn fix_len(&mut self) {
        self.tiles.resize((self.width * self.height) as usize, -1);
    }
    /// Change the map size, keeping the tiles that still fit (anchored at the top-left).
    pub fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (width.max(1), height.max(1));
        let mut t = vec![-1; (width * height) as usize];
        for y in 0..height.min(self.height) {
            for x in 0..width.min(self.width) {
                t[(y * width + x) as usize] = self.get(x as i32, y as i32);
            }
        }
        self.width = width;
        self.height = height;
        self.tiles = t;
    }
    /// World-space centre of tile (x, y) for a map centred at `origin`.
    pub fn tile_center(&self, origin: Vec2, x: i32, y: i32) -> Vec2 {
        origin + Vec2::new(
            (x as f32 + 0.5 - self.width as f32 * 0.5) * self.tile[0],
            (self.height as f32 * 0.5 - y as f32 - 0.5) * self.tile[1],
        )
    }
    /// Which tile contains world point `p` (may be outside the map).
    pub fn tile_at(&self, origin: Vec2, p: Vec2) -> (i32, i32) {
        let d = p - origin;
        (
            (d.x / self.tile[0] + self.width as f32 * 0.5).floor() as i32,
            (self.height as f32 * 0.5 - d.y / self.tile[1]).floor() as i32,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextData {
    pub content: String,
    pub size: f32,
    #[serde(default = "white")]
    pub color: [f32; 4],
    /// HUD text positioned in window pixels from the top-left corner.
    #[serde(default)]
    pub screen_space: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CameraData {
    pub zoom: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyKindData {
    Dynamic,
    Fixed,
    Kinematic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeData {
    Rect,
    Circle,
}

/// Physics body. The collider uses the sprite's size (circle: half the smaller side as radius).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BodyData {
    pub kind: BodyKindData,
    pub shape: ShapeData,
    #[serde(default)]
    pub restitution: f32,
    #[serde(default = "half")]
    pub friction: f32,
    #[serde(default)]
    pub lock_rotation: bool,
}
fn half() -> f32 {
    0.5
}

/// Built-in 3D shapes (unit size: cube 1x1x1, sphere diameter 1, plane 1x1; `scale` sets the real size).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeshShape {
    Cube,
    Sphere,
    Plane,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mesh3Data {
    pub shape: MeshShape,
    #[serde(default = "white")]
    pub color: [f32; 4],
    #[serde(default)]
    pub texture: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Camera3Data {
    /// Vertical field of view in degrees.
    pub fov: f32,
}

/// Sun-like light. It shines along the entity's forward direction (set by its rotation).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LightData {
    #[serde(default = "white3")]
    pub color: [f32; 3],
    #[serde(default = "ambient3")]
    pub ambient: [f32; 3],
}
fn white3() -> [f32; 3] {
    [1.0; 3]
}
fn ambient3() -> [f32; 3] {
    [0.2; 3]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape3Data {
    Box,
    Sphere,
    Capsule,
}

/// 3D physics body; the collider size comes from the entity's scale.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Body3Data {
    pub kind: BodyKindData,
    pub shape: Shape3Data,
    #[serde(default)]
    pub restitution: f32,
    #[serde(default = "half")]
    pub friction: f32,
    #[serde(default)]
    pub lock_rotation: bool,
}

fn one3() -> [f32; 3] {
    [1.0; 3]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityData {
    pub name: String,
    /// x, y and draw order z.
    #[serde(default)]
    pub pos: [f32; 3],
    /// Rotation in degrees.
    #[serde(default)]
    pub rotation: f32,
    #[serde(default = "one")]
    pub scale: [f32; 2],
    #[serde(default)]
    pub sprite: Option<SpriteData>,
    #[serde(default)]
    pub anim: Option<AnimData>,
    #[serde(default)]
    pub tilemap: Option<TilemapData>,
    #[serde(default)]
    pub text: Option<TextData>,
    #[serde(default)]
    pub camera: Option<CameraData>,
    #[serde(default)]
    pub body: Option<BodyData>,
    /// Script file relative to the project folder (e.g. `scripts/player.rhai`).
    #[serde(default)]
    pub script: Option<String>,
    /// 3D rotation in degrees (x = pitch, y = yaw, z = roll). Used by 3D entities.
    #[serde(default)]
    pub rot3: [f32; 3],
    /// 3D scale (the real size of cubes, spheres and planes).
    #[serde(default = "one3")]
    pub scale3: [f32; 3],
    #[serde(default)]
    pub mesh: Option<Mesh3Data>,
    #[serde(default)]
    pub camera3: Option<Camera3Data>,
    #[serde(default)]
    pub light: Option<LightData>,
    #[serde(default)]
    pub body3: Option<Body3Data>,
}

impl EntityData {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            pos: [0.0; 3],
            rotation: 0.0,
            scale: [1.0, 1.0],
            sprite: None,
            anim: None,
            tilemap: None,
            text: None,
            camera: None,
            body: None,
            script: None,
            rot3: [0.0; 3],
            scale3: [1.0; 3],
            mesh: None,
            camera3: None,
            light: None,
            body3: None,
        }
    }

    /// Does this entity use the 3D transform and components?
    pub fn is_3d(&self) -> bool {
        self.mesh.is_some() || self.camera3.is_some() || self.light.is_some() || self.body3.is_some()
    }

    /// A 3D model entity at `pos` with the given size.
    pub fn model(name: &str, shape: MeshShape, pos: [f32; 3], scale: [f32; 3], color: [f32; 4]) -> Self {
        Self { pos, scale3: scale, mesh: Some(Mesh3Data { shape, color, texture: None }), ..Self::new(name) }
    }
    pub fn sprite(name: &str, pos: [f32; 2], size: [f32; 2], color: [f32; 4]) -> Self {
        Self { pos: [pos[0], pos[1], 0.0], sprite: Some(SpriteData { texture: None, size, color }), ..Self::new(name) }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneData {
    pub name: String,
    #[serde(default = "bg")]
    pub background: [f32; 4],
    #[serde(default)]
    pub entities: Vec<EntityData>,
    /// A 3D scene (cubes, lights, 3D camera) instead of a 2D one.
    #[serde(default)]
    pub mode3d: bool,
}

impl SceneData {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), background: bg(), entities: Vec::new(), mode3d: false }
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
    pub fn from_json(s: &str) -> Result<Self, String> {
        serde_json::from_str(s).map_err(|e| e.to_string())
    }
    pub fn load(path: &Path) -> Result<Self, String> {
        Self::from_json(&std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(path, self.to_json())
    }
}

/// Which scene entity a live world entity came from (index into `SceneData::entities`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneIndex(pub usize);

/// Script attached to an entity.
#[derive(Debug, Clone)]
pub struct ScriptRef(pub String);

/// Provides textures and fonts to the scene loader.
pub trait AssetResolver {
    fn white(&self) -> TextureHandle;
    fn builtin_mesh(&self, shape: MeshShape) -> crate::renderer::MeshHandle;
    fn texture(&mut self, path: &str) -> TextureHandle;
    fn font(&self) -> Option<FontHandle>;
}

/// Loads project assets from disk, caching textures by path.
#[derive(Default)]
pub struct AssetCache {
    pub root: PathBuf,
    textures: HashMap<String, TextureHandle>,
    pub default_font: Option<FontHandle>,
}

impl AssetCache {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), ..Default::default() }
    }
    /// Forget cached textures (call after the files changed).
    pub fn clear(&mut self) {
        self.textures.clear();
    }
    pub fn resolver<'a>(&'a mut self, renderer: &'a mut Renderer) -> Loader<'a> {
        Loader { cache: self, renderer }
    }
}

pub struct Loader<'a> {
    cache: &'a mut AssetCache,
    renderer: &'a mut Renderer,
}

impl AssetResolver for Loader<'_> {
    fn white(&self) -> TextureHandle {
        self.renderer.white
    }
    fn builtin_mesh(&self, shape: MeshShape) -> crate::renderer::MeshHandle {
        match shape {
            MeshShape::Cube => self.renderer.cube,
            MeshShape::Sphere => self.renderer.sphere,
            MeshShape::Plane => self.renderer.plane,
        }
    }
    fn texture(&mut self, path: &str) -> TextureHandle {
        if let Some(t) = self.cache.textures.get(path) {
            return *t;
        }
        let full = self.cache.root.join(path);
        let handle = match self.renderer.load_texture_file(&full, Filter::Linear) {
            Ok(h) => h,
            Err(e) => {
                log::warn!("texture {}: {e}", full.display());
                self.renderer.white
            }
        };
        self.cache.textures.insert(path.to_owned(), handle);
        handle
    }
    fn font(&self) -> Option<FontHandle> {
        self.cache.default_font
    }
}

/// Euler angles in degrees (x pitch, y yaw, z roll) to a rotation, yaw applied first.
pub fn euler_to_quat(r: [f32; 3]) -> glam::Quat {
    glam::Quat::from_euler(glam::EulerRot::YXZ, r[1].to_radians(), r[0].to_radians(), r[2].to_radians())
}

/// The inverse of [`euler_to_quat`], in degrees.
pub fn quat_to_euler(q: glam::Quat) -> [f32; 3] {
    let (y, x, z) = q.to_euler(glam::EulerRot::YXZ);
    [x.to_degrees(), y.to_degrees(), z.to_degrees()]
}

fn v4(c: [f32; 4]) -> Vec4 {
    Vec4::from_array(c)
}

/// Build the ECS components for one scene entity.
/// In `edit_mode` cameras are created inactive so the editor's own camera is used.
pub fn build_entity(data: &EntityData, index: usize, res: &mut dyn AssetResolver, edit_mode: bool) -> EntityBuilder {
    let mut b = EntityBuilder::new();
    b.add(SceneIndex(index));
    b.add(Name(data.name.clone()));
    let mut t = Transform::from_xyz(data.pos[0], data.pos[1], data.pos[2]);
    if data.is_3d() {
        t.scale = glam::Vec3::from_array(data.scale3);
        t.rotation = euler_to_quat(data.rot3);
    } else {
        t.scale = glam::Vec3::new(data.scale[0], data.scale[1], 1.0);
        t.set_angle(data.rotation.to_radians());
    }
    b.add(t);
    if let Some(m) = &data.mesh {
        let tex = match &m.texture {
            Some(p) => res.texture(p),
            None => res.white(),
        };
        b.add(MeshRenderer::new(res.builtin_mesh(m.shape), tex).with_color(v4(m.color)));
    }
    if let Some(c) = &data.camera3 {
        b.add(Camera3D { fov_y: c.fov.to_radians(), active: !edit_mode, ..Default::default() });
    }
    if let Some(l) = &data.light {
        let dir = euler_to_quat(data.rot3) * glam::Vec3::NEG_Z;
        b.add(DirectionalLight { direction: dir, color: glam::Vec3::from_array(l.color), ambient: glam::Vec3::from_array(l.ambient) });
    }
    #[cfg(feature = "physics3d")]
    if let (false, Some(body)) = (edit_mode, &data.body3) {
        use crate::physics3d::{Body3D, BodyKind3D, Shape3D};
        let s = glam::Vec3::from_array(data.scale3).abs();
        let shape = match body.shape {
            Shape3Data::Box => Shape3D::cuboid(s.x, s.y, s.z),
            Shape3Data::Sphere => Shape3D::sphere(s.x.max(s.y).max(s.z) * 0.5),
            Shape3Data::Capsule => {
                let r = s.x.min(s.z) * 0.5;
                Shape3D::capsule((s.y * 0.5 - r).max(0.01), r)
            }
        };
        let kind = match body.kind {
            BodyKindData::Dynamic => BodyKind3D::Dynamic,
            BodyKindData::Fixed => BodyKind3D::Fixed,
            BodyKindData::Kinematic => BodyKind3D::Kinematic,
        };
        let mut b3 = Body3D::dynamic(shape).bouncy(body.restitution).with_friction(body.friction);
        b3.kind = kind;
        b3.lock_rotation = body.lock_rotation;
        b.add(b3);
    }
    if let Some(s) = &data.sprite {
        let tex = match &s.texture {
            Some(p) => res.texture(p),
            None => res.white(),
        };
        b.add(Sprite::new(tex, Vec2::from_array(s.size)).with_color(v4(s.color)));
        if let Some(a) = &data.anim {
            let mut an = crate::animation::SpriteAnimation::new(a.cols, a.rows, a.first, a.frames, a.fps);
            an.looping = a.looping;
            // in the editor the first frame is shown still
            an.playing = !edit_mode;
            b.add(an);
        }
    }
    if let Some(tx) = &data.text {
        let mut text = Text::new(tx.content.clone(), tx.size).with_color(v4(tx.color));
        text.screen_space = tx.screen_space;
        text.font = res.font();
        b.add(text);
    }
    if let Some(c) = &data.camera {
        b.add(Camera2D { zoom: c.zoom, active: !edit_mode });
    }
    // Bodies only exist while playing; the editor must not let them fall.
    #[cfg(feature = "physics")]
    if let (false, Some(body)) = (edit_mode, &data.body) {
        use crate::physics::{Body2D, BodyKind, Shape2D};
        let size = data.sprite.as_ref().map(|s| Vec2::from_array(s.size)).unwrap_or(Vec2::splat(32.0))
            * Vec2::from_array(data.scale).abs();
        let shape = match body.shape {
            ShapeData::Rect => Shape2D::rect(size.x, size.y),
            ShapeData::Circle => Shape2D::circle(size.x.min(size.y) * 0.5),
        };
        let kind = match body.kind {
            BodyKindData::Dynamic => BodyKind::Dynamic,
            BodyKindData::Fixed => BodyKind::Fixed,
            BodyKindData::Kinematic => BodyKind::Kinematic,
        };
        let mut b2 = Body2D::dynamic(shape).bouncy(body.restitution).with_friction(body.friction);
        b2.kind = kind;
        b2.lock_rotation = body.lock_rotation;
        b.add(b2);
    }
    if let Some(s) = &data.script {
        b.add(ScriptRef(s.clone()));
    }
    b
}

/// Spawn every entity of `scene` into `world`. Returns the world entities in scene order.
pub fn spawn_scene(world: &mut World, scene: &SceneData, res: &mut dyn AssetResolver, edit_mode: bool) -> Vec<Entity> {
    let ents: Vec<Entity> = scene.entities.iter().enumerate().map(|(i, e)| world.spawn(build_entity(e, i, res, edit_mode).build())).collect();
    for e in &scene.entities {
        if let Some(m) = &e.tilemap {
            spawn_tiles(world, e, m, res, edit_mode);
        }
    }
    ents
}

/// Spawn one sprite per tile (and fixed colliders for solid maps while playing).
fn spawn_tiles(world: &mut World, e: &EntityData, m: &TilemapData, res: &mut dyn AssetResolver, edit_mode: bool) {
    let tex = match &m.texture {
        Some(p) => res.texture(p),
        None => res.white(),
    };
    let origin = Vec2::new(e.pos[0], e.pos[1]);
    let (cols, rows) = (m.sheet_cols.max(1), m.sheet_rows.max(1));
    let (uw, vh) = (1.0 / cols as f32, 1.0 / rows as f32);
    for y in 0..m.height as i32 {
        for x in 0..m.width as i32 {
            let t = m.get(x, y);
            if t < 0 {
                continue;
            }
            let c = m.tile_center(origin, x, y);
            let mut sp = Sprite::new(tex, Vec2::from_array(m.tile));
            if m.texture.is_some() {
                let t = t as u32 % (cols * rows);
                sp.uv_rect = glam::Vec4::new((t % cols) as f32 * uw, (t / cols) as f32 * vh, uw, vh);
            } else {
                // no picture: show every tile number as its own shade
                let h = (t as f32 * 0.37).fract();
                sp.color = glam::Vec4::new(0.35 + 0.5 * h, 0.5 + 0.4 * (1.0 - h), 0.45 + 0.3 * ((h * 3.0).fract()), 1.0);
            }
            world.spawn((Transform::from_xyz(c.x, c.y, e.pos[2]), sp));
        }
    }
    #[cfg(feature = "physics")]
    if m.solid && !edit_mode {
        use crate::physics::{Body2D, Shape2D};
        for y in 0..m.height as i32 {
            let mut x = 0;
            while x < m.width as i32 {
                if m.get(x, y) < 0 {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < m.width as i32 && m.get(x, y) >= 0 {
                    x += 1;
                }
                let n = (x - start) as f32;
                let a = m.tile_center(origin, start, y);
                let b = m.tile_center(origin, x - 1, y);
                let c = (a + b) * 0.5;
                world.spawn((Transform::from_xyz(c.x, c.y, 0.0), Body2D::fixed(Shape2D::rect(n * m.tile[0], m.tile[1]))));
            }
        }
    }
    #[cfg(not(feature = "physics"))]
    let _ = edit_mode;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dummy;
    impl AssetResolver for Dummy {
        fn white(&self) -> TextureHandle {
            TextureHandle(0)
        }
        fn builtin_mesh(&self, _: MeshShape) -> crate::renderer::MeshHandle {
            crate::renderer::MeshHandle(7)
        }
        fn texture(&mut self, path: &str) -> TextureHandle {
            TextureHandle(path.len() as u32)
        }
        fn font(&self) -> Option<FontHandle> {
            None
        }
    }

    fn sample() -> SceneData {
        let mut s = SceneData::new("main");
        let mut hero = EntityData::sprite("Hero", [10.0, -5.0], [64.0, 32.0], [0.2, 0.4, 0.6, 1.0]);
        hero.rotation = 90.0;
        hero.script = Some("scripts/hero.rhai".into());
        hero.sprite.as_mut().unwrap().texture = Some("assets/hero.png".into());
        s.entities.push(hero);
        let mut cam = EntityData::new("Camera");
        cam.camera = Some(CameraData { zoom: 2.0 });
        s.entities.push(cam);
        let mut label = EntityData::new("Label");
        label.text = Some(TextData { content: "Привет".into(), size: 24.0, color: [1.0; 4], screen_space: true });
        s.entities.push(label);
        s
    }

    #[test]
    fn three_d_entities_get_mesh_camera_light_and_rotation() {
        let mut w = World::new();
        let mut cube = EntityData::model("Cube", MeshShape::Cube, [1.0, 2.0, 3.0], [2.0, 1.0, 4.0], [1.0, 0.0, 0.0, 1.0]);
        cube.rot3 = [0.0, 90.0, 0.0];
        let mut cam = EntityData::new("Cam");
        cam.camera3 = Some(Camera3Data { fov: 90.0 });
        let mut sun = EntityData::new("Sun");
        sun.light = Some(LightData { color: [1.0; 3], ambient: [0.1; 3] });
        sun.rot3 = [-90.0, 0.0, 0.0];
        let scene = SceneData { entities: vec![cube, cam, sun], mode3d: true, ..SceneData::new("s") };
        let back = SceneData::from_json(&scene.to_json()).unwrap();
        assert_eq!(back, scene);
        let ents = spawn_scene(&mut w, &scene, &mut Dummy, false);
        let t = *w.get::<&Transform>(ents[0]).unwrap();
        assert_eq!(t.translation, glam::Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(t.scale, glam::Vec3::new(2.0, 1.0, 4.0));
        assert!((t.rotation * glam::Vec3::NEG_Z - glam::Vec3::NEG_X).length() < 1e-4);
        assert_eq!(w.get::<&MeshRenderer>(ents[0]).unwrap().mesh, crate::renderer::MeshHandle(7));
        assert!((w.get::<&Camera3D>(ents[1]).unwrap().fov_y - 90f32.to_radians()).abs() < 1e-5);
        let dir = w.get::<&DirectionalLight>(ents[2]).unwrap().direction;
        assert!((dir - glam::Vec3::NEG_Y).length() < 1e-4, "{dir:?}");
        // edit mode: the scene camera is inactive
        let mut w2 = World::new();
        let e2 = spawn_scene(&mut w2, &scene, &mut Dummy, true);
        assert!(!w2.get::<&Camera3D>(e2[1]).unwrap().active);
    }

    #[test]
    fn sprite_animation_data_becomes_component() {
        let mut w = World::new();
        let mut e = EntityData::sprite("Hero", [0.0, 0.0], [32.0, 32.0], [1.0; 4]);
        e.anim = Some(AnimData { cols: 4, rows: 2, first: 4, frames: 3, fps: 6.0, looping: false });
        let scene = SceneData { entities: vec![e], ..SceneData::new("s") };
        assert_eq!(SceneData::from_json(&scene.to_json()).unwrap(), scene);
        let play = spawn_scene(&mut w, &scene, &mut Dummy, false);
        let a = w.get::<&crate::animation::SpriteAnimation>(play[0]).unwrap();
        assert!(a.playing && !a.looping && a.first == 4 && a.frames == 3);
        drop(a);
        let mut w2 = World::new();
        let ed = spawn_scene(&mut w2, &scene, &mut Dummy, true);
        assert!(!w2.get::<&crate::animation::SpriteAnimation>(ed[0]).unwrap().playing);
    }

    #[test]
    fn tilemap_spawns_tiles_and_merged_colliders() {
        let mut w = World::new();
        let mut m = TilemapData::new(4, 2);
        m.solid = true;
        for x in 0..4 {
            m.set(x, 1, 1);
        }
        m.set(2, 0, 5);
        let mut e = EntityData::new("Map");
        e.pos = [100.0, 50.0, 0.0];
        e.tilemap = Some(m.clone());
        let scene = SceneData { entities: vec![e], ..SceneData::new("s") };
        assert_eq!(SceneData::from_json(&scene.to_json()).unwrap(), scene);
        spawn_scene(&mut w, &scene, &mut Dummy, false);
        assert_eq!(w.query::<&Sprite>().iter().count(), 5);
        #[cfg(feature = "physics")]
        assert_eq!(w.query::<&crate::physics::Body2D>().iter().count(), 2);
        // tile (2,0) is above the right half of the bottom row; map centre is at (100, 50)
        let c = m.tile_center(Vec2::new(100.0, 50.0), 2, 0);
        assert_eq!(c, Vec2::new(116.0, 66.0));
        assert_eq!(m.tile_at(Vec2::new(100.0, 50.0), c), (2, 0));
        let mut w2 = World::new();
        spawn_scene(&mut w2, &scene, &mut Dummy, true);
        #[cfg(feature = "physics")]
        assert_eq!(w2.query::<&crate::physics::Body2D>().iter().count(), 0);
    }

    #[test]
    fn tilemap_resize_keeps_tiles() {
        let mut m = TilemapData::new(2, 2);
        m.set(1, 1, 7);
        m.resize(3, 3);
        assert_eq!(m.get(1, 1), 7);
        assert_eq!(m.tiles.len(), 9);
        m.resize(1, 1);
        assert_eq!(m.tiles, vec![-1]);
    }

    #[test]
    fn euler_conversion_roundtrips() {
        let r = [20.0, -70.0, 15.0];
        let back = quat_to_euler(euler_to_quat(r));
        for i in 0..3 {
            assert!((back[i] - r[i]).abs() < 1e-3, "{back:?}");
        }
    }

    #[test]
    fn json_roundtrip_keeps_everything() {
        let s = sample();
        assert_eq!(SceneData::from_json(&s.to_json()).unwrap(), s);
    }

    #[test]
    fn sparse_hand_written_json_gets_defaults() {
        let s = SceneData::from_json(r#"{"name":"x","entities":[{"name":"A","sprite":{"size":[10,10]}}]}"#).unwrap();
        let e = &s.entities[0];
        assert_eq!(e.scale, [1.0, 1.0]);
        assert_eq!(e.sprite.as_ref().unwrap().color, [1.0; 4]);
        assert!(SceneData::from_json("not json").is_err());
    }

    #[test]
    fn spawn_builds_components_and_scene_indices() {
        let mut w = World::new();
        let ents = spawn_scene(&mut w, &sample(), &mut Dummy, false);
        assert_eq!(ents.len(), 3);
        let t = *w.get::<&Transform>(ents[0]).unwrap();
        assert_eq!(t.xy(), Vec2::new(10.0, -5.0));
        assert!((t.angle() - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        assert_eq!(w.get::<&Sprite>(ents[0]).unwrap().texture, TextureHandle("assets/hero.png".len() as u32));
        assert_eq!(w.get::<&ScriptRef>(ents[0]).unwrap().0, "scripts/hero.rhai");
        assert_eq!(w.get::<&SceneIndex>(ents[2]).unwrap().0, 2);
        assert!(w.get::<&Text>(ents[2]).unwrap().screen_space);
        assert!(w.get::<&Camera2D>(ents[1]).unwrap().active);
    }

    #[test]
    fn edit_mode_cameras_are_inactive() {
        let mut w = World::new();
        let ents = spawn_scene(&mut w, &sample(), &mut Dummy, true);
        assert!(!w.get::<&Camera2D>(ents[1]).unwrap().active);
    }

    #[cfg(feature = "physics")]
    #[test]
    fn body_uses_sprite_size() {
        use crate::physics::{Body2D, Shape2D};
        let mut e = EntityData::sprite("Box", [0.0, 0.0], [40.0, 20.0], [1.0; 4]);
        e.scale = [2.0, 1.0];
        e.body = Some(BodyData { kind: BodyKindData::Fixed, shape: ShapeData::Rect, restitution: 0.0, friction: 0.5, lock_rotation: false });
        let mut w = World::new();
        let mut s = SceneData::new("s");
        s.entities.push(e);
        let ents = spawn_scene(&mut w, &s, &mut Dummy, false);
        assert_eq!(w.get::<&Body2D>(ents[0]).unwrap().shape, Shape2D::rect(80.0, 20.0));
    }
}
