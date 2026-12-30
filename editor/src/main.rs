//! Brutal Editor: a visual editor for Brutal Engine games.
//!
//! Build scenes with the mouse, attach Rhai scripts, press Play to test and
//! Export to get a standalone game folder.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod android;
mod project;
mod rustproj;
mod ui;

use brutal_engine::glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use brutal_engine::prelude::*;
use brutal_engine::renderer::OverlayArgs;
use brutal_engine::wgpu;
use brutal_engine::runtime::{scene_path, GameRunner, ProjectData};
use brutal_engine::scene::*;
use brutal_engine::winit::event::WindowEvent;
use std::path::PathBuf;

pub const FONT: &[u8] = include_bytes!("../../examples/assets/FiraSans-Regular.ttf");

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Edit,
    Play,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Console,
    Assets,
    Script,
}

/// Things the UI asks for; executed after the egui frame so the UI code stays simple.
pub enum Cmd {
    Play,
    Stop,
    Save,
    Export,
    OpenProject(PathBuf),
    NewProject(String),
    SwitchScene(String),
    NewScene(String, bool),
    NewScript(String, String),
    Undo,
    Redo,
    OpenScript(String),
    Import(PathBuf),
    Refresh,
    RustNew,
    RustRun,
    RustBuild,
    RustStop,
    AndroidExport,
}

struct EguiFrame {
    jobs: Vec<egui::ClippedPrimitive>,
    textures: egui::TexturesDelta,
    ppp: f32,
}

/// Orbit camera of the 3D scene view.
#[derive(Clone, Copy)]
pub struct Orbit {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        Self { target: Vec3::new(0.0, 1.0, 0.0), yaw: 0.5, pitch: -0.4, dist: 12.0 }
    }
}

impl Orbit {
    pub fn rotation(&self) -> Quat {
        Quat::from_euler(brutal_engine::glam::EulerRot::YXZ, self.yaw, self.pitch, 0.0)
    }
    pub fn position(&self) -> Vec3 {
        self.target + self.rotation() * Vec3::Z * self.dist
    }
}

const EDITOR_FOV: f32 = 60.0;

/// Distance along the ray where it enters the unit box (-0.5..0.5) of `matrix`, if it does.
pub fn ray_box(origin: Vec3, dir: Vec3, matrix: Mat4) -> Option<f32> {
    let inv = matrix.inverse();
    let o = inv.transform_point3(origin);
    let d = inv.transform_vector3(dir);
    let (mut t0, mut t1) = (0.0f32, f32::INFINITY);
    for i in 0..3 {
        let (oi, di) = (o[i], d[i]);
        if di.abs() < 1e-8 {
            if oi.abs() > 0.5 {
                return None;
            }
        } else {
            let (a, b) = ((-0.5 - oi) / di, (0.5 - oi) / di);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
            if t0 > t1 {
                return None;
            }
        }
    }
    Some(t0)
}

pub struct Editor {
    pub ctx: egui::Context,
    state: Option<egui_winit::State>,
    renderer: Option<egui_wgpu::Renderer>,
    frame: Option<EguiFrame>,

    pub root: PathBuf,
    pub project: ProjectData,
    pub scene: SceneData,
    saved_scene: SceneData,
    pub scene_name: String,
    pub runner: Option<GameRunner>,
    pub font: Option<FontHandle>,

    pub mode: Mode,
    pub selected: Option<usize>,
    pub cam_pos: Vec2,
    pub cam_zoom: f32,
    /// Central panel in egui points.
    pub viewport: egui::Rect,
    pub ppp: f32,

    pub tab: Tab,
    pub console: Vec<String>,
    pub status: String,
    pub scenes: Vec<String>,
    pub scripts: Vec<String>,
    pub langs: Vec<brutal_engine::extscript::Language>,
    pub undo: Vec<SceneData>,
    pub redo: Vec<SceneData>,
    last_snap: SceneData,
    pub new_script_ext: String,
    pub show_langs: bool,
    pub orbit: Orbit,
    pub drag_hit: Option<Vec3>,
    /// 3D tool: 0 move, 1 rotate, 2 scale
    pub tool3: u8,
    /// Tilemap painting: on/off and the tile number of the brush.
    pub paint: bool,
    pub brush: i32,
    pub new_scene_3d: bool,
    pub job: Option<(String, rustproj::Job)>,
    /// Folder of the Android build in progress (to report the APK when it ends).
    pub apk_dir: Option<PathBuf>,
    pub lang_status: Vec<(String, bool)>,
    pub images: Vec<String>,
    pub open_script: Option<(String, String, bool)>,
    pub cmds: Vec<Cmd>,
    pub show_projects: bool,
    pub new_project_name: String,
    pub new_scene_name: String,
    pub new_script_name: String,
    pub import_path: String,
    pub recent: Vec<PathBuf>,
    frame_no: u64,
}

fn last_project_file() -> PathBuf {
    project::home_dir().join(".brutal_editor_last")
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

impl Editor {
    pub fn new() -> Self {
        Self {
            ctx: egui::Context::default(),
            state: None,
            renderer: None,
            frame: None,
            root: PathBuf::new(),
            project: ProjectData::new("Игра"),
            scene: SceneData::new("main"),
            saved_scene: SceneData::new("main"),
            scene_name: "main".into(),
            runner: None,
            font: None,
            mode: Mode::Edit,
            selected: None,
            cam_pos: Vec2::ZERO,
            cam_zoom: 1.0,
            viewport: egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0)),
            ppp: 1.0,
            tab: Tab::Console,
            console: vec!["Добро пожаловать в Brutal Editor".into()],
            status: String::new(),
            scenes: vec![],
            scripts: vec![],
            langs: vec![],
            undo: vec![],
            redo: vec![],
            last_snap: SceneData::new("main"),
            new_script_ext: "rhai".into(),
            show_langs: false,
            orbit: Orbit::default(),
            drag_hit: None,
            tool3: 0,
            paint: false,
            brush: 0,
            new_scene_3d: false,
            job: None,
            apk_dir: None,
            lang_status: vec![],
            images: vec![],
            open_script: None,
            cmds: vec![],
            show_projects: false,
            new_project_name: "Новая игра".into(),
            new_scene_name: String::new(),
            new_script_name: String::new(),
            import_path: String::new(),
            recent: vec![],
            frame_no: 0,
        }
    }

    pub fn log(&mut self, msg: impl Into<String>) {
        self.console.push(msg.into());
        if self.console.len() > 500 {
            self.console.drain(..100);
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.scene != self.saved_scene
    }

    /// File extensions of scripts: Rhai plus every configured language.
    pub fn script_exts(&self) -> Vec<String> {
        let mut v = vec!["rhai".to_owned()];
        v.extend(self.langs.iter().map(|l| l.ext.clone()));
        v
    }

    /// Check which language interpreters are installed (runs `<command> --version`).
    pub fn check_languages(&mut self) {
        self.lang_status = self.langs.iter().map(|l| (l.ext.clone(), brutal_engine::extscript::is_installed(l))).collect();
    }

    pub fn push_undo_snapshot(&mut self) {
        self.undo.push(std::mem::replace(&mut self.last_snap, self.scene.clone()));
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo_step(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.scene, prev));
            self.last_snap = self.scene.clone();
            self.selected = self.selected.filter(|i| *i < self.scene.entities.len());
        }
    }

    pub fn redo_step(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.scene, next));
            self.last_snap = self.scene.clone();
            self.selected = self.selected.filter(|i| *i < self.scene.entities.len());
        }
    }

    pub fn refresh_lists(&mut self) {
        self.scenes = project::list_scenes(&self.root);
        self.langs = brutal_engine::extscript::load_languages(&self.root);
        let exts = self.script_exts();
        let exts: Vec<&str> = exts.iter().map(String::as_str).collect();
        self.scripts = project::list_files(&self.root, "scripts", &exts).into_iter().filter(|p| !p.contains("/_sdk/") && !p.contains("/_build/")).collect();
        self.images = project::list_files(&self.root, "assets", &["png", "jpg", "jpeg", "bmp", "gif"]);
        self.recent = std::fs::read_dir(project::projects_dir())
            .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.join("project.json").exists()).collect())
            .unwrap_or_default();
        self.recent.sort();
    }

    fn save_all(&mut self) {
        if let Err(e) = self.project.save(&self.root) {
            self.log(format!("Не удалось сохранить project.json: {e}"));
        }
        match self.scene.save(&scene_path(&self.root, &self.scene_name)) {
            Ok(()) => self.saved_scene = self.scene.clone(),
            Err(e) => self.log(format!("Не удалось сохранить сцену: {e}")),
        }
        self.save_script();
        self.refresh_lists();
        self.status = "Сохранено".into();
    }

    fn save_script(&mut self) {
        if let Some((path, text, dirty)) = &mut self.open_script {
            if *dirty {
                if let Err(e) = std::fs::write(self.root.join(&*path), text.as_bytes()) {
                    self.console.push(format!("Не удалось сохранить {path}: {e}"));
                } else {
                    *dirty = false;
                }
            }
        }
    }

    fn open_project(&mut self, engine: &mut Engine, root: PathBuf) {
        match ProjectData::load(&root) {
            Ok(p) => {
                self.root = root.clone();
                self.project = p;
                let main = self.project.main_scene.clone();
                self.runner = Some(GameRunner::new(&root, self.font));
                self.open_script = None;
                self.selected = None;
                self.mode = Mode::Edit;
                self.cam_pos = Vec2::ZERO;
                self.cam_zoom = 0.7;
                self.load_scene(&main);
                self.refresh_lists();
                let _ = std::fs::write(last_project_file(), root.to_string_lossy().as_bytes());
                self.log(format!("Проект открыт: {}", root.display()));
                let _ = engine;
            }
            Err(e) => self.log(format!("Не удалось открыть проект: {e}")),
        }
    }

    fn load_scene(&mut self, name: &str) {
        match SceneData::load(&scene_path(&self.root, name)) {
            Ok(s) => {
                self.scene = s;
                self.saved_scene = self.scene.clone();
                self.last_snap = self.scene.clone();
                self.undo.clear();
                self.redo.clear();
                self.scene_name = name.to_owned();
                self.selected = None;
            }
            Err(e) => self.log(format!("Сцена {name}: {e}")),
        }
    }

    fn run_commands(&mut self, engine: &mut Engine) {
        for cmd in std::mem::take(&mut self.cmds) {
            match cmd {
                Cmd::Save => self.save_all(),
                Cmd::Refresh => self.refresh_lists(),
                Cmd::RustNew => match rustproj::create_rust_game(&self.root, &self.project.name) {
                    Ok(dir) => {
                        self.log(format!("Создан Rust-проект: {}. Правьте src/lib.rs в любом редакторе кода, запуск: Файл -> Rust-проект -> Запустить.", dir.display()));
                        self.tab = Tab::Console;
                    }
                    Err(e) => self.log(e),
                },
                Cmd::RustRun | Cmd::RustBuild => {
                    let dir = self.root.join("rust_game");
                    let (label, args): (&str, &[&str]) = if matches!(cmd, Cmd::RustRun) { ("cargo run", &["run", "--release"]) } else { ("cargo build", &["build", "--release"]) };
                    if !dir.exists() {
                        self.log("Сначала создайте Rust-проект: Файл -> Rust-проект -> Создать");
                    } else if self.job.is_some() {
                        self.log("Сборка уже идёт");
                    } else {
                        match rustproj::Job::spawn(&dir, args) {
                            Ok(j) => {
                                self.log(format!("— {label} (первая сборка может занять несколько минут) —"));
                                self.tab = Tab::Console;
                                self.job = Some((label.to_owned(), j));
                            }
                            Err(e) => self.log(e),
                        }
                    }
                }
                Cmd::AndroidExport => {
                    if self.job.is_some() {
                        self.log("Сборка уже идёт");
                        continue;
                    }
                    self.tab = Tab::Console;
                    let missing = android::missing_tools();
                    if !missing.is_empty() {
                        self.log("Для экспорта под Android не хватает:");
                        for m in missing {
                            self.log(format!("  • {m}"));
                        }
                        self.log("Подробности: docs/ANDROID.md. После установки повторите «Файл -> Экспорт под Android».");
                        continue;
                    }
                    self.save_all();
                    match android::generate(&self.root, &self.project) {
                        Ok((dir, skipped)) => {
                            for s in skipped {
                                self.log(format!("Пропущен скрипт {s}: на телефоне работают только скрипты Rhai"));
                            }
                            match rustproj::Job::spawn_in(&dir, &["apk", "build", "--release"], false) {
                                Ok(j) => {
                                    self.log("— сборка APK (первая сборка занимает 10-20 минут) —");
                                    self.apk_dir = Some(dir);
                                    self.job = Some(("сборка APK".to_owned(), j));
                                }
                                Err(e) => self.log(e),
                            }
                        }
                        Err(e) => self.log(format!("Экспорт под Android: {e}")),
                    }
                }
                Cmd::RustStop => {
                    if self.job.take().is_some() {
                        self.log("— остановлено —");
                    }
                }
                Cmd::Play => {
                    self.save_all();
                    for l in brutal_engine::extscript::prebuild_rust(&self.root) {
                        self.log(l);
                    }
                    if let Some(r) = &mut self.runner {
                        r.scripts.reload();
                        r.assets.clear();
                        r.load_scene(engine, self.scene.clone(), false);
                    }
                    self.mode = Mode::Play;
                    self.tab = Tab::Console;
                    self.log("— Запуск —");
                }
                Cmd::Stop => {
                    self.mode = Mode::Edit;
                    self.log("— Стоп —");
                }
                Cmd::Undo => self.undo_step(),
                Cmd::Redo => self.redo_step(),
                Cmd::Export => {
                    self.save_all();
                    let _ = brutal_engine::extscript::ensure_sdk(&self.root);
                    for l in brutal_engine::extscript::prebuild_rust(&self.root) {
                        self.log(l);
                    }
                    let uses_ext = self.scene.entities.iter().any(|e| e.script.as_ref().is_some_and(|s| !s.ends_with(".rhai") && !s.ends_with(".rs")));
                    if uses_ext {
                        self.log("Внимание: в игре есть скрипты не на Rhai. На ПК игрока должны быть установлены эти языки (Python, Node.js и т.д.).");
                    }
                    match project::export(&self.root, &self.project) {
                        Ok(exe) => {
                            self.status = format!("Игра собрана: {}", exe.display());
                            self.log(self.status.clone());
                        }
                        Err(e) => {
                            self.status = format!("Экспорт не удался: {e}");
                            self.log(self.status.clone());
                        }
                    }
                }
                Cmd::OpenProject(p) => {
                    self.save_all();
                    self.open_project(engine, p);
                }
                Cmd::NewProject(name) => {
                    let clean = project::clean_name(&name);
                    if clean.is_empty() {
                        self.log("Введите имя проекта");
                        continue;
                    }
                    let dir = project::projects_dir().join(&clean);
                    match project::create_project(&dir, &clean) {
                        Ok(()) => self.open_project(engine, dir),
                        Err(e) => self.log(format!("Не удалось создать проект: {e}")),
                    }
                }
                Cmd::SwitchScene(name) => {
                    self.save_all();
                    self.load_scene(&name);
                }
                Cmd::NewScene(name, is3d) => {
                    let clean = project::clean_name(&name);
                    if clean.is_empty() {
                        continue;
                    }
                    self.save_all();
                    let s = if is3d {
                        project::sample_scene_3d(&clean)
                    } else {
                        let mut s = SceneData::new(clean.clone());
                        let mut cam = EntityData::new("Камера");
                        cam.camera = Some(CameraData { zoom: 1.0 });
                        s.entities.push(cam);
                        s
                    };
                    if let Err(e) = s.save(&scene_path(&self.root, &clean)) {
                        self.log(format!("Не удалось создать сцену: {e}"));
                    } else {
                        self.load_scene(&clean);
                        self.refresh_lists();
                    }
                }
                Cmd::NewScript(name, ext) => {
                    let mut clean = project::clean_name(&name).replace(' ', "_");
                    if clean.is_empty() {
                        clean = "script".into();
                    }
                    let rel = format!("scripts/{clean}.{ext}");
                    let full = self.root.join(&rel);
                    if full.exists() {
                        self.log(format!("{rel} уже существует"));
                    } else {
                        let _ = std::fs::create_dir_all(self.root.join("scripts"));
                        match std::fs::write(&full, project::template_for(&ext)) {
                            Ok(()) => {
                                if let Some(i) = self.selected {
                                    self.scene.entities[i].script = Some(rel.clone());
                                }
                                self.refresh_lists();
                                self.cmds.push(Cmd::OpenScript(rel));
                            }
                            Err(e) => self.log(format!("Не удалось создать {rel}: {e}")),
                        }
                    }
                }
                Cmd::OpenScript(rel) => {
                    self.save_script();
                    match std::fs::read_to_string(self.root.join(&rel)) {
                        Ok(text) => {
                            self.open_script = Some((rel, text, false));
                            self.tab = Tab::Script;
                        }
                        Err(e) => self.log(format!("{rel}: {e}")),
                    }
                }
                Cmd::Import(src) => {
                    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                    let sub = if self.script_exts().contains(&ext) { "scripts" } else { "assets" };
                    match src.file_name() {
                        Some(name) => {
                            let _ = std::fs::create_dir_all(self.root.join(sub));
                            match std::fs::copy(&src, self.root.join(sub).join(name)) {
                                Ok(_) => {
                                    self.log(format!("Добавлено: {sub}/{}", name.to_string_lossy()));
                                    if let Some(r) = &mut self.runner {
                                        r.assets.clear();
                                    }
                                    self.refresh_lists();
                                }
                                Err(e) => self.log(format!("Не удалось скопировать {}: {e}", src.display())),
                            }
                        }
                        None => self.log("Это не файл"),
                    }
                }
            }
        }
    }

    /// World-space bounds (half extents) of an entity, used for picking and outlines.
    pub fn half_extent(&self, e: &EntityData) -> Vec2 {
        let s = Vec2::from_array(e.scale).abs();
        if let Some(sp) = &e.sprite {
            Vec2::from_array(sp.size) * s * 0.5
        } else if let Some(m) = &e.tilemap {
            Vec2::new(m.width as f32 * m.tile[0], m.height as f32 * m.tile[1]) * 0.5
        } else if let Some(t) = &e.text {
            Vec2::new(t.content.chars().count() as f32 * t.size * 0.3, t.size * 0.55)
        } else {
            Vec2::splat(14.0)
        }
    }

    pub fn pick(&self, p: Vec2) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, e) in self.scene.entities.iter().enumerate() {
            if e.text.as_ref().is_some_and(|t| t.screen_space) && e.sprite.is_none() {
                continue;
            }
            let c = Vec2::new(e.pos[0], e.pos[1]);
            let a = -e.rotation.to_radians();
            let d = p - c;
            let local = Vec2::new(d.x * a.cos() - d.y * a.sin(), d.x * a.sin() + d.y * a.cos());
            let h = self.half_extent(e);
            if local.x.abs() <= h.x && local.y.abs() <= h.y && best.is_none_or(|(_, z)| e.pos[2] >= z) {
                best = Some((i, e.pos[2]));
            }
        }
        best.map(|(i, _)| i)
    }

    pub fn screen_to_world(&self, p: egui::Pos2) -> Vec2 {
        let rel = (p - self.viewport.min) * self.ppp;
        let view = self.viewport.size() * self.ppp;
        brutal_engine::screen_to_world_2d(Vec2::new(rel.x, rel.y), Vec2::new(view.x, view.y), self.cam_pos, self.cam_zoom)
    }

    fn gizmo(&self, engine: &mut Engine, pos: Vec2, size: Vec2, angle_deg: f32, color: [f32; 4], z: f32) {
        let mut t = Transform::from_xyz(pos.x, pos.y, z);
        t.set_angle(angle_deg.to_radians());
        let sprite = Sprite::new(engine.renderer.white, size).with_color(Vec4::from_array(color));
        engine.world.spawn((t, sprite));
    }

    fn outline(&self, engine: &mut Engine, center: Vec2, half: Vec2, angle_deg: f32, color: [f32; 4], z: f32) {
        let th = 2.0 / self.cam_zoom;
        let a = angle_deg.to_radians();
        let rot = |v: Vec2| Vec2::new(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos());
        for (off, size) in [
            (Vec2::new(0.0, half.y), Vec2::new(half.x * 2.0 + th, th)),
            (Vec2::new(0.0, -half.y), Vec2::new(half.x * 2.0 + th, th)),
            (Vec2::new(half.x, 0.0), Vec2::new(th, half.y * 2.0 + th)),
            (Vec2::new(-half.x, 0.0), Vec2::new(th, half.y * 2.0 + th)),
        ] {
            self.gizmo(engine, center + rot(off), size, angle_deg, color, z);
        }
    }

    /// Ray through a point of the viewport (in egui points): origin and direction.
    pub fn ray_at(&self, p: egui::Pos2) -> (Vec3, Vec3) {
        let rel = p - self.viewport.min;
        let (w, h) = (self.viewport.width().max(1.0), self.viewport.height().max(1.0));
        let (nx, ny) = (rel.x / w * 2.0 - 1.0, 1.0 - rel.y / h * 2.0);
        let t = (EDITOR_FOV.to_radians() * 0.5).tan();
        let dir_cam = Vec3::new(nx * t * (w / h), ny * t, -1.0).normalize();
        (self.orbit.position(), self.orbit.rotation() * dir_cam)
    }

    /// Matrix used to hit-test an entity in 3D (models use their size, other objects a small box).
    pub fn pick_matrix(e: &EntityData) -> Mat4 {
        let rot = brutal_engine::scene::euler_to_quat(e.rot3);
        let pos = Vec3::from_array(e.pos);
        let scale = match &e.mesh {
            Some(m) if m.shape == MeshShape::Plane => {
                let s = Vec3::from_array(e.scale3);
                Vec3::new(s.x, 0.1, s.z)
            }
            Some(_) => Vec3::from_array(e.scale3),
            None => Vec3::splat(0.8),
        };
        Mat4::from_scale_rotation_translation(scale, rot, pos)
    }

    pub fn pick3(&self, origin: Vec3, dir: Vec3) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, e) in self.scene.entities.iter().enumerate() {
            if !e.is_3d() {
                continue;
            }
            if let Some(t) = ray_box(origin, dir, Self::pick_matrix(e)) {
                if best.is_none_or(|(_, bt)| t < bt) {
                    best = Some((i, t));
                }
            }
        }
        best.map(|(i, _)| i)
    }

    fn line3(&self, engine: &mut Engine, a: Vec3, b: Vec3, th: f32, color: [f32; 4]) {
        let d = b - a;
        let len = d.length();
        if len < 1e-5 {
            return;
        }
        let t = Transform { translation: (a + b) * 0.5, rotation: Quat::from_rotation_arc(Vec3::Z, d / len), scale: Vec3::new(th, th, len) };
        engine.world.spawn((t, MeshRenderer::new(engine.renderer.cube, engine.renderer.white).with_color(Vec4::from_array(color))));
    }

    fn rebuild_edit_world_3d(&mut self, engine: &mut Engine) {
        let Some(mut runner) = self.runner.take() else { return };
        runner.load_scene(engine, self.scene.clone(), true);
        self.runner = Some(runner);
        engine.world.spawn((
            Transform { translation: self.orbit.position(), rotation: self.orbit.rotation(), scale: Vec3::ONE },
            Camera3D { fov_y: EDITOR_FOV.to_radians(), active: true, ..Default::default() },
        ));
        // grid and axes on the ground
        let n = 20;
        let grid = [0.32, 0.33, 0.4, 1.0];
        for i in -n..=n {
            let f = i as f32;
            if i != 0 {
                self.line3(engine, Vec3::new(f, 0.0, -n as f32), Vec3::new(f, 0.0, n as f32), 0.02, grid);
                self.line3(engine, Vec3::new(-n as f32, 0.0, f), Vec3::new(n as f32, 0.0, f), 0.02, grid);
            }
        }
        self.line3(engine, Vec3::new(-n as f32, 0.0, 0.0), Vec3::new(n as f32, 0.0, 0.0), 0.05, [0.9, 0.25, 0.25, 1.0]);
        self.line3(engine, Vec3::new(0.0, 0.0, -n as f32), Vec3::new(0.0, 0.0, n as f32), 0.05, [0.3, 0.4, 1.0, 1.0]);
        self.line3(engine, Vec3::ZERO, Vec3::new(0.0, 3.0, 0.0), 0.05, [0.3, 0.9, 0.3, 1.0]);
        // markers for cameras and lights
        for e in &self.scene.entities {
            let pos = Vec3::from_array(e.pos);
            let fwd = brutal_engine::scene::euler_to_quat(e.rot3) * Vec3::NEG_Z;
            if e.camera3.is_some() {
                let t = Transform { translation: pos, rotation: brutal_engine::scene::euler_to_quat(e.rot3), scale: Vec3::new(0.5, 0.35, 0.7) };
                engine.world.spawn((t, MeshRenderer::new(engine.renderer.cube, engine.renderer.white).with_color(Vec4::new(0.3, 0.6, 1.0, 1.0))));
                self.line3(engine, pos, pos + fwd * 2.0, 0.04, [0.3, 0.6, 1.0, 1.0]);
            } else if e.light.is_some() {
                engine.world.spawn((Transform::from_translation(pos).with_uniform_scale(0.45), MeshRenderer::new(engine.renderer.sphere, engine.renderer.white).with_color(Vec4::new(1.0, 0.9, 0.3, 1.0))));
                self.line3(engine, pos, pos + fwd * 3.0, 0.04, [1.0, 0.9, 0.3, 1.0]);
            }
        }
        // selection: the 12 edges of its box
        if let Some(e) = self.selected.and_then(|i| self.scene.entities.get(i)).filter(|e| e.is_3d()) {
            let m = Self::pick_matrix(e);
            let c = |x: f32, y: f32, z: f32| m.transform_point3(Vec3::new(x, y, z) - Vec3::splat(0.5));
            let th = (self.orbit.dist * 0.004).max(0.012);
            for (a, b) in [
                ((0., 0., 0.), (1., 0., 0.)), ((0., 1., 0.), (1., 1., 0.)), ((0., 0., 1.), (1., 0., 1.)), ((0., 1., 1.), (1., 1., 1.)),
                ((0., 0., 0.), (0., 1., 0.)), ((1., 0., 0.), (1., 1., 0.)), ((0., 0., 1.), (0., 1., 1.)), ((1., 0., 1.), (1., 1., 1.)),
                ((0., 0., 0.), (0., 0., 1.)), ((1., 0., 0.), (1., 0., 1.)), ((0., 1., 0.), (0., 1., 1.)), ((1., 1., 0.), (1., 1., 1.)),
            ] {
                self.line3(engine, c(a.0, a.1, a.2), c(b.0, b.1, b.2), th, [1.0, 0.85, 0.2, 1.0]);
            }
        }
    }

    /// Rebuild the world from scene data plus editor-only helpers (grid, axes, selection).
    fn rebuild_edit_world(&mut self, engine: &mut Engine) {
        if self.scene.mode3d {
            return self.rebuild_edit_world_3d(engine);
        }
        let Some(mut runner) = self.runner.take() else { return };
        runner.load_scene(engine, self.scene.clone(), true);
        self.runner = Some(runner);
        engine.world.spawn((Transform::from_xyz(self.cam_pos.x, self.cam_pos.y, 0.0), Camera2D { zoom: self.cam_zoom, active: true }));

        let view = Vec2::new(self.viewport.width(), self.viewport.height()) * self.ppp / self.cam_zoom;
        // grid
        let mut step = 100.0f32;
        while step * self.cam_zoom < 30.0 {
            step *= 5.0;
        }
        while step * self.cam_zoom > 300.0 && step > 1.0 {
            step /= 5.0;
        }
        let th = 1.0 / self.cam_zoom;
        let x0 = ((self.cam_pos.x - view.x * 0.5) / step).floor() as i32;
        let x1 = ((self.cam_pos.x + view.x * 0.5) / step).ceil() as i32;
        let y0 = ((self.cam_pos.y - view.y * 0.5) / step).floor() as i32;
        let y1 = ((self.cam_pos.y + view.y * 0.5) / step).ceil() as i32;
        let grid = [1.0, 1.0, 1.0, 0.07];
        for i in x0..=x1 {
            if i != 0 {
                self.gizmo(engine, Vec2::new(i as f32 * step, self.cam_pos.y), Vec2::new(th, view.y + 2.0), 0.0, grid, -900.0);
            }
        }
        for j in y0..=y1 {
            if j != 0 {
                self.gizmo(engine, Vec2::new(self.cam_pos.x, j as f32 * step), Vec2::new(view.x + 2.0, th), 0.0, grid, -900.0);
            }
        }
        // axes
        self.gizmo(engine, Vec2::new(self.cam_pos.x, 0.0), Vec2::new(view.x + 2.0, th * 2.0), 0.0, [0.9, 0.3, 0.3, 0.6], -899.0);
        self.gizmo(engine, Vec2::new(0.0, self.cam_pos.y), Vec2::new(th * 2.0, view.y + 2.0), 0.0, [0.3, 0.9, 0.3, 0.6], -899.0);

        // cameras: show what the game will see
        let win = Vec2::new(self.project.window_width as f32, self.project.window_height as f32);
        for e in &self.scene.entities {
            if let Some(c) = &e.camera {
                let half = win / c.zoom.max(0.01) * 0.5;
                self.outline(engine, Vec2::new(e.pos[0], e.pos[1]), half, 0.0, [0.4, 0.7, 1.0, 0.8], 890.0);
                self.gizmo(engine, Vec2::new(e.pos[0], e.pos[1]), Vec2::splat(10.0 / self.cam_zoom), 0.0, [0.4, 0.7, 1.0, 0.9], 891.0);
            } else if e.sprite.is_none() && e.text.is_none() {
                self.gizmo(engine, Vec2::new(e.pos[0], e.pos[1]), Vec2::splat(10.0 / self.cam_zoom), 45.0, [0.9, 0.9, 0.9, 0.8], 891.0);
            }
        }
        // selection
        if let Some(e) = self.selected.and_then(|i| self.scene.entities.get(i)) {
            let h = self.half_extent(e);
            self.outline(engine, Vec2::new(e.pos[0], e.pos[1]), h, e.rotation, [1.0, 0.85, 0.2, 1.0], 899.0);
        }
    }
}

impl Game for Editor {
    fn init(&mut self, engine: &mut Engine) {
        let window = engine.window.clone();
        let state = egui_winit::State::new(self.ctx.clone(), egui::ViewportId::ROOT, &*window, Some(window.scale_factor() as f32), window.theme(), None);
        self.state = Some(state);
        ui::setup_fonts(&self.ctx);
        self.font = engine.renderer.load_font(FONT, 32.0).ok();

        let arg = std::env::args().nth(1).map(PathBuf::from);
        let last = std::fs::read_to_string(last_project_file()).ok().map(|s| PathBuf::from(s.trim()));
        let default = project::projects_dir().join("МояИгра");
        let root = arg.or(last).filter(|p| p.join("project.json").exists()).unwrap_or_else(|| {
            if !default.join("project.json").exists() {
                if let Err(e) = project::create_project(&default, "МояИгра") {
                    eprintln!("{e}");
                }
            }
            default
        });
        self.refresh_lists();
        self.open_project(engine, root);
    }

    fn window_event(&mut self, engine: &mut Engine, event: &WindowEvent) -> bool {
        let window = engine.window.clone();
        let Some(state) = &mut self.state else { return false };
        let resp = state.on_window_event(&window, event);
        if self.mode == Mode::Play {
            // while playing the game gets the input; only text fields keep the keyboard
            matches!(event, WindowEvent::KeyboardInput { .. }) && resp.consumed && self.ctx.wants_keyboard_input()
        } else {
            resp.consumed
        }
    }

    fn update(&mut self, engine: &mut Engine) {
        self.frame_no += 1;
        if let Some((label, job)) = &mut self.job {
            let (lines, done) = job.poll();
            let label = label.clone();
            self.console.extend(lines);
            if let Some(code) = done {
                self.console.push(if code == 0 { format!("— {label}: завершено —") } else { format!("— {label}: код выхода {code} —") });
                self.job = None;
                if let Some(dir) = self.apk_dir.take() {
                    match (code, android::find_apk(&dir)) {
                        (0, Some(apk)) => self.console.push(format!("APK готов: {} (скопируйте на телефон и установите; подписан отладочным ключом)", apk.display())),
                        (0, None) => self.console.push(format!("Сборка прошла, ищите .apk в {}", dir.join("target/release/apk").display())),
                        _ => {}
                    }
                }
            }
        }
        if self.frame_no.is_multiple_of(120) {
            self.refresh_lists();
        }
        // keep undo history: commit a change once the mouse is released
        if self.mode == Mode::Edit && self.scene != self.last_snap && !self.ctx.input(|i| i.pointer.any_down()) {
            self.push_undo_snapshot();
        }
        let window = engine.window.clone();
        let Some(mut state) = self.state.take() else { return };
        let raw = state.take_egui_input(&window);
        let ctx = self.ctx.clone();
        let out = ctx.run(raw, |ctx| self.ui(ctx));
        state.handle_platform_output(&window, out.platform_output);
        self.state = Some(state);
        self.ppp = out.pixels_per_point;
        self.frame = Some(EguiFrame { jobs: ctx.tessellate(out.shapes, out.pixels_per_point), textures: out.textures_delta, ppp: out.pixels_per_point });

        self.run_commands(engine);

        let v = self.viewport;
        engine.renderer.viewport = Some([v.min.x * self.ppp, v.min.y * self.ppp, v.width() * self.ppp, v.height() * self.ppp]);

        match self.mode {
            Mode::Edit => self.rebuild_edit_world(engine),
            Mode::Play => {
                let origin = Vec2::new(v.min.x, v.min.y) * self.ppp;
                let view = Vec2::new(v.width(), v.height()) * self.ppp;
                let pointer = engine.input.pointer() - origin;
                let mut stop = false;
                if let Some(r) = &mut self.runner {
                    let res = r.update(engine, pointer, view);
                    stop = res.quit;
                    let log: Vec<String> = r.scripts.log.drain(..).collect();
                    self.console.extend(log);
                }
                if stop {
                    self.cmds.push(Cmd::Stop);
                }
            }
        }
    }

    fn overlay(&mut self, a: &mut OverlayArgs) {
        let Some(frame) = self.frame.take() else { return };
        let r = self.renderer.get_or_insert_with(|| egui_wgpu::Renderer::new(a.device, a.format, None, 1, false));
        for (id, delta) in &frame.textures.set {
            r.update_texture(a.device, a.queue, *id, delta);
        }
        let sd = egui_wgpu::ScreenDescriptor { size_in_pixels: [a.size.x, a.size.y], pixels_per_point: frame.ppp };
        let extra = r.update_buffers(a.device, a.queue, a.encoder, &frame.jobs, &sd);
        {
            let mut pass = a
                .encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: a.view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                })
                .forget_lifetime();
            r.render(&mut pass, &frame.jobs, &sd);
        }
        if !extra.is_empty() {
            a.queue.submit(extra);
        }
        for id in &frame.textures.free {
            r.free_texture(id);
        }
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        if !self.root.as_os_str().is_empty() && self.is_dirty() {
            // last-chance save so closing the window never loses work
            let _ = self.scene.save(&scene_path(&self.root, &self.scene_name));
        }
    }
}

fn main() {
    env_logger_init();
    let cfg = AppConfig { title: "Brutal Editor".into(), width: 1440, height: 860, ..Default::default() };
    run(cfg, Editor::new()).unwrap();
}

fn env_logger_init() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_walk_through_scene_history() {
        let mut ed = Editor::new();
        ed.scene.entities.push(EntityData::new("A"));
        ed.push_undo_snapshot();
        ed.scene.entities.push(EntityData::new("B"));
        ed.push_undo_snapshot();
        ed.selected = Some(1);
        assert_eq!(ed.scene.entities.len(), 2);
        ed.undo_step();
        assert_eq!(ed.scene.entities.len(), 1);
        ed.undo_step();
        assert_eq!(ed.scene.entities.len(), 0);
        ed.undo_step(); // nothing left: no panic
        ed.redo_step();
        ed.redo_step();
        assert_eq!(ed.scene.entities.len(), 2);
        // a new edit drops the redo branch
        ed.undo_step();
        ed.scene.entities.push(EntityData::new("C"));
        ed.push_undo_snapshot();
        assert!(ed.redo.is_empty());
    }

    #[test]
    fn ray_box_hits_and_misses() {
        let m = Mat4::from_scale_rotation_translation(Vec3::splat(2.0), Quat::IDENTITY, Vec3::new(0.0, 0.0, -5.0));
        let t = ray_box(Vec3::ZERO, Vec3::NEG_Z, m).unwrap();
        assert!((t - 4.0).abs() < 1e-4, "{t}");
        assert!(ray_box(Vec3::new(5.0, 0.0, 0.0), Vec3::NEG_Z, m).is_none());
        assert!(ray_box(Vec3::ZERO, Vec3::Z, m).is_none());
    }

    #[test]
    fn picking_in_3d_chooses_the_nearest_object_under_the_cursor() {
        let mut ed = Editor::new();
        ed.scene = project::sample_scene_3d("t");
        ed.viewport = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        ed.orbit = Orbit { target: Vec3::new(0.0, 3.0, 0.0), yaw: 0.0, pitch: 0.0, dist: 10.0 };
        // the centre of the view looks at the first falling cube (y = 3)
        let (o, d) = ed.ray_at(egui::pos2(400.0, 300.0));
        let hit = ed.pick3(o, d).map(|i| ed.scene.entities[i].name.clone());
        assert_eq!(hit.as_deref(), Some("Куб 1"));
        // looking at empty sky
        let (o, d) = ed.ray_at(egui::pos2(400.0, 5.0));
        assert!(ed.pick3(o, d).is_none());
    }

    #[test]
    fn picking_prefers_the_top_layer() {
        let mut ed = Editor::new();
        let mut low = EntityData::sprite("low", [0.0, 0.0], [100.0, 100.0], [1.0; 4]);
        low.pos[2] = 0.0;
        let mut high = EntityData::sprite("high", [10.0, 0.0], [100.0, 100.0], [1.0; 4]);
        high.pos[2] = 3.0;
        ed.scene.entities = vec![low, high];
        assert_eq!(ed.pick(Vec2::new(5.0, 0.0)), Some(1));
        assert_eq!(ed.pick(Vec2::new(500.0, 0.0)), None);
    }
}
