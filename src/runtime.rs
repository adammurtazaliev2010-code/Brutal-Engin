//! Runs a project (scenes + scripts) inside an [`Engine`].
//!
//! Used by the standalone player and by the editor's Play button.

use crate::components::{Camera2D, Transform};
use crate::engine::Engine;
use crate::scene::{spawn_scene, AssetCache, SceneData};
use crate::script::{FrameCtx, FrameResult, ScriptRuntime};
use glam::Vec2;
use hecs::Entity;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// `project.json` in the project folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectData {
    pub name: String,
    /// Scene file name without extension (`scenes/<main_scene>.json`).
    pub main_scene: String,
    #[serde(default = "default_w")]
    pub window_width: u32,
    #[serde(default = "default_h")]
    pub window_height: u32,
}
fn default_w() -> u32 {
    1280
}
fn default_h() -> u32 {
    720
}

impl ProjectData {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), main_scene: "main".into(), window_width: default_w(), window_height: default_h() }
    }
    pub fn load(root: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(root.join("project.json")).map_err(|e| format!("project.json: {e}"))?;
        serde_json::from_str(&text).map_err(|e| format!("project.json: {e}"))
    }
    pub fn save(&self, root: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(root)?;
        std::fs::write(root.join("project.json"), serde_json::to_string_pretty(self).unwrap())
    }
}

pub fn scene_path(root: &Path, name: &str) -> PathBuf {
    root.join("scenes").join(format!("{name}.json"))
}

/// Holds the loaded scene, its assets and the script runtime.
pub struct GameRunner {
    pub root: PathBuf,
    pub assets: AssetCache,
    pub scripts: ScriptRuntime,
    pub scene: SceneData,
    /// World entities in scene order (as spawned by the last load).
    pub entities: Vec<Entity>,
    elapsed: f32,
    #[cfg(feature = "audio")]
    sounds: std::collections::HashMap<String, Option<crate::audio::Sound>>,
    #[cfg(feature = "audio")]
    music: Option<crate::audio::Music>,
}

impl GameRunner {
    pub fn new(root: impl Into<PathBuf>, font: Option<crate::font::FontHandle>) -> Self {
        let root = root.into();
        let mut assets = AssetCache::new(&root);
        assets.default_font = font;
        let mut scripts = ScriptRuntime::new(&root);
        scripts.font = font;
        Self { scripts, root, assets, scene: SceneData::new("empty"), entities: Vec::new(), elapsed: 0.0, #[cfg(feature = "audio")] sounds: Default::default(), #[cfg(feature = "audio")] music: None }
    }

    /// Replace the world with `scene`. Physics and the background colour are reset too.
    pub fn load_scene(&mut self, engine: &mut Engine, scene: SceneData, edit_mode: bool) {
        engine.world.clear();
        #[cfg(feature = "physics")]
        if !edit_mode {
            engine.physics = crate::physics::Physics2D::new(engine.physics.gravity);
        }
        #[cfg(feature = "physics3d")]
        if !edit_mode {
            engine.physics3d = crate::physics3d::Physics3D::new(engine.physics3d.gravity);
        }
        self.scripts.reset_entities();
        let mut res = self.assets.resolver(&mut engine.renderer);
        self.entities = spawn_scene(&mut engine.world, &scene, &mut res, edit_mode);
        engine.renderer.clear_color = scene.background.map(f64::from);
        self.scene = scene;
        self.elapsed = 0.0;
    }

    /// Load `scenes/<name>.json` from the project folder.
    pub fn load_scene_file(&mut self, engine: &mut Engine, name: &str) -> Result<(), String> {
        let scene = SceneData::load(&scene_path(&self.root, name))?;
        self.load_scene(engine, scene, false);
        Ok(())
    }

    #[cfg(feature = "audio")]
    fn sound(&mut self, path: &str) -> Option<crate::audio::Sound> {
        let root = self.root.clone();
        let log = &mut self.scripts.log;
        self.sounds
            .entry(path.to_string())
            .or_insert_with(|| match std::fs::read(root.join(path)) {
                Ok(b) => Some(crate::audio::Sound::new(&b)),
                Err(e) => {
                    log.push(format!("звук \"{path}\": {e}"));
                    None
                }
            })
            .clone()
    }

    #[cfg(feature = "audio")]
    fn play_sounds(&mut self, engine: &Engine, cmds: &[crate::script::SoundCmd]) {
        use crate::script::SoundCmd;
        for c in cmds {
            match c {
                SoundCmd::Play { path, volume } => {
                    if let (Some(a), Some(s)) = (&engine.audio, self.sound(path)) {
                        a.play(&s, *volume);
                    }
                }
                SoundCmd::Music { path, volume } => {
                    // the same track keeps playing; a script may ask for it every frame
                    if let (Some(a), Some(s)) = (&engine.audio, self.sound(path)) {
                        if self.music.is_none() {
                            self.music = a.play_music(&s, *volume);
                        }
                    }
                }
                SoundCmd::StopMusic => {
                    if let Some(m) = self.music.take() {
                        m.stop();
                    }
                }
            }
        }
    }

    /// Position and zoom of the active camera (origin, zoom 1 if there is none).
    pub fn active_camera(engine: &Engine) -> (Vec2, f32) {
        engine
            .world
            .query::<(&Transform, &Camera2D)>()
            .iter()
            .find(|(_, (_, c))| c.active)
            .map(|(_, (t, c))| (t.xy(), c.zoom))
            .unwrap_or((Vec2::ZERO, 1.0))
    }

    /// Run the scripts for one frame (call from `Game::update`). `pointer` and `view`
    /// are in screen pixels relative to the game view; `dt` is the frame time.
    /// Handles `change_scene`; returns `quit` so the caller can close the window.
    pub fn update(&mut self, engine: &mut Engine, pointer: Vec2, view: Vec2) -> FrameResult {
        let dt = engine.time.delta;
        self.elapsed += dt;
        let (cam, zoom) = Self::active_camera(engine);
        let pointer_world = crate::engine::screen_to_world_2d(pointer, view, cam, zoom);
        let result = self.scripts.run_frame(FrameCtx {
            world: &mut engine.world,
            input: &engine.input,
            #[cfg(feature = "physics")]
            physics: &mut engine.physics,
            #[cfg(feature = "physics3d")]
            physics3d: &mut engine.physics3d,
            dt,
            time: self.elapsed,
            pointer_world,
            view_size: view,
            white: engine.renderer.white,
        });
        #[cfg(feature = "audio")]
        self.play_sounds(engine, &result.sounds);
        if let Some(next) = &result.next_scene {
            if let Err(e) = self.load_scene_file(engine, next) {
                self.scripts.log.push(format!("change_scene(\"{next}\"): {e}"));
            }
        }
        result
    }
}

/// Ready-made [`Game`] that runs a project folder (`project.json`, `scenes/`, `assets/`, `scripts/`).
/// The desktop player and the Android export are both just this.
pub struct Player {
    root: PathBuf,
    runner: Option<GameRunner>,
}

impl Player {
    const FONT: &'static [u8] = include_bytes!("../examples/assets/FiraSans-Regular.ttf");

    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), runner: None }
    }

    fn fail(engine: &mut Engine, msg: &str) {
        log::error!("{msg}");
        engine.world.clear();
        engine.world.spawn((
            crate::components::Transform::from_xyz(20.0, 20.0, 0.0),
            crate::text::Text::hud(msg.to_owned(), 22.0).with_color(glam::Vec4::new(1.0, 0.5, 0.5, 1.0)),
        ));
    }
}

impl crate::engine::Game for Player {
    fn init(&mut self, engine: &mut Engine) {
        let font = engine.renderer.load_font(Self::FONT, 32.0).ok();
        let mut runner = GameRunner::new(&self.root, font);
        match ProjectData::load(&self.root) {
            Ok(p) => {
                if let Err(e) = runner.load_scene_file(engine, &p.main_scene) {
                    Self::fail(engine, &e);
                }
            }
            Err(e) => Self::fail(engine, &e),
        }
        self.runner = Some(runner);
    }

    fn update(&mut self, engine: &mut Engine) {
        let view = engine.window_size();
        let pointer = engine.input.pointer();
        let Some(r) = &mut self.runner else { return };
        let res = r.update(engine, pointer, view);
        for line in r.scripts.log.drain(..) {
            log::info!("{line}");
            eprintln!("{line}");
        }
        if res.quit {
            engine.quit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_json_roundtrip_and_defaults() {
        let dir = std::env::temp_dir().join(format!("brutal_proj_{}", std::process::id()));
        let p = ProjectData::new("Моя игра");
        p.save(&dir).unwrap();
        assert_eq!(ProjectData::load(&dir).unwrap(), p);
        std::fs::write(dir.join("project.json"), r#"{"name":"x","main_scene":"level1"}"#).unwrap();
        let q = ProjectData::load(&dir).unwrap();
        assert_eq!((q.window_width, q.window_height), (1280, 720));
        assert!(ProjectData::load(&dir.join("nope")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scene_path_is_inside_scenes_folder() {
        assert!(scene_path(Path::new("/p"), "a").ends_with("scenes/a.json"));
    }
}
