//! Project folders on disk: creating, listing, exporting.

use brutal_engine::runtime::{scene_path, ProjectData};
use brutal_engine::scene::*;
use std::fs;
use std::path::{Path, PathBuf};

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

pub fn projects_dir() -> PathBuf {
    home_dir().join("BrutalProjects")
}

pub const PLAYER_SCRIPT: &str = r#"// Скрипт игрока. e - номер этого объекта.
// Стрелки или A/D - бег, Пробел - прыжок.
fn start(e) {
    set_var(e, "speed", 300.0);
}

fn update(e, dt) {
    let speed = get_var(e, "speed");
    let dir = 0.0;
    if key_down("Left") || key_down("A") { dir -= 1.0; }
    if key_down("Right") || key_down("D") { dir += 1.0; }
    let v = vy(e);
    set_velocity(e, dir * speed, v);

    // прыжок, только когда стоим на земле
    let ground = find("Земля");
    if key_pressed("Space") && overlaps_ground(e, ground) {
        impulse(e, 0.0, 9000.0);
    }

    // упал за край - вернуться
    if y(e) < -600.0 {
        set_pos(e, 0.0, 100.0);
        set_velocity(e, 0.0, 0.0);
    }
}

fn overlaps_ground(e, ground) {
    // игрок почти касается верхней границы земли
    abs(y(e) - y(ground)) < 80.0
}
"#;

pub const NEW_SCRIPT_PY: &str = "# e - номер этого объекта, dt - время кадра в секундах.\n# Python должен быть установлен на компьютере. Список функций: docs/LANGUAGES.md\n\ndef start(e):\n    pass  # один раз при старте\n\n\ndef update(e, dt):\n    pass  # каждый кадр\n";

pub const NEW_SCRIPT_JS: &str = "// e - номер этого объекта, dt - время кадра в секундах.\n// Node.js должен быть установлен на компьютере. Список функций: docs/LANGUAGES.md\n\nfunction start(e) {\n  // один раз при старте\n}\n\nfunction update(e, dt) {\n  // каждый кадр\n}\n";

pub const NEW_SCRIPT_RS: &str = "// e - номер этого объекта, dt - время кадра в секундах.\n// Нужен установленный Rust (rustc). Скрипт компилируется при запуске игры.\n// println! выводит в консоль редактора. Список функций: docs/LANGUAGES.md\n\nfn start(e: u64) {\n    // один раз при старте\n}\n\nfn update(e: u64, dt: f32) {\n    // каждый кадр\n}\n";

pub const NEW_SCRIPT_OTHER: &str = "# Этот язык общается с движком по JSON-протоколу, см. docs/LANGUAGES.md\n";

/// Starting text for a new script file of the given language.
pub fn template_for(ext: &str) -> &'static str {
    match ext {
        "rhai" => NEW_SCRIPT,
        "py" => NEW_SCRIPT_PY,
        "js" => NEW_SCRIPT_JS,
        "rs" => NEW_SCRIPT_RS,
        _ => NEW_SCRIPT_OTHER,
    }
}

pub const NEW_SCRIPT: &str = r#"// e - номер этого объекта, dt - время кадра в секундах.
fn start(e) {
    // вызывается один раз при старте
}

fn update(e, dt) {
    // вызывается каждый кадр
}
"#;

fn sample_scene() -> SceneData {
    let mut s = SceneData::new("main");
    let mut cam = EntityData::new("Камера");
    cam.camera = Some(CameraData { zoom: 1.0 });
    s.entities.push(cam);

    let mut ground = EntityData::sprite("Земля", [0.0, -220.0], [1000.0, 60.0], [0.25, 0.55, 0.3, 1.0]);
    ground.body = Some(BodyData { kind: BodyKindData::Fixed, shape: ShapeData::Rect, restitution: 0.0, friction: 0.6, lock_rotation: false });
    s.entities.push(ground);

    let mut player = EntityData::sprite("Игрок", [0.0, 0.0], [48.0, 64.0], [0.95, 0.55, 0.2, 1.0]);
    player.body = Some(BodyData { kind: BodyKindData::Dynamic, shape: ShapeData::Rect, restitution: 0.0, friction: 0.2, lock_rotation: true });
    player.script = Some("scripts/player.rhai".into());
    s.entities.push(player);

    let mut ball = EntityData::sprite("Мяч", [150.0, 150.0], [40.0, 40.0], [0.35, 0.6, 0.95, 1.0]);
    ball.body = Some(BodyData { kind: BodyKindData::Dynamic, shape: ShapeData::Circle, restitution: 0.7, friction: 0.3, lock_rotation: false });
    s.entities.push(ball);

    let mut hint = EntityData::new("Подсказка");
    hint.pos = [20.0, 20.0, 5.0];
    hint.text = Some(TextData { content: "Стрелки - бег, Пробел - прыжок".into(), size: 24.0, color: [1.0, 1.0, 1.0, 1.0], screen_space: true });
    s.entities.push(hint);
    s
}

/// A small 3D scene: ground, sun, camera and a few falling bodies.
pub fn sample_scene_3d(name: &str) -> SceneData {
    let mut s = SceneData::new(name);
    s.mode3d = true;
    s.background = [0.45, 0.65, 0.9, 1.0];
    let mut sun = EntityData::new("Солнце");
    sun.pos = [0.0, 8.0, 0.0];
    sun.rot3 = [-50.0, -30.0, 0.0];
    sun.light = Some(LightData { color: [1.0; 3], ambient: [0.25; 3] });
    s.entities.push(sun);
    let mut cam = EntityData::new("Камера");
    cam.pos = [0.0, 5.0, 11.0];
    cam.rot3 = [-20.0, 0.0, 0.0];
    cam.camera3 = Some(Camera3Data { fov: 60.0 });
    s.entities.push(cam);
    let body = |kind, shape, restitution| Body3Data { kind, shape, restitution, friction: 0.6, lock_rotation: false };
    let mut ground = EntityData::model("Земля", MeshShape::Cube, [0.0, -0.25, 0.0], [24.0, 0.5, 24.0], [0.35, 0.65, 0.35, 1.0]);
    ground.body3 = Some(body(BodyKindData::Fixed, Shape3Data::Box, 0.0));
    s.entities.push(ground);
    for (i, (x, y, z)) in [(0.0, 3.0, 0.0), (0.4, 5.0, 0.2), (-0.3, 7.0, -0.2)].into_iter().enumerate() {
        let mut c = EntityData::model(&format!("Куб {}", i + 1), MeshShape::Cube, [x, y, z], [1.0; 3], [0.9, 0.5 - i as f32 * 0.1, 0.25, 1.0]);
        c.rot3 = [0.0, 20.0 * i as f32, 0.0];
        c.body3 = Some(body(BodyKindData::Dynamic, Shape3Data::Box, 0.1));
        s.entities.push(c);
    }
    let mut ball = EntityData::model("Шар", MeshShape::Sphere, [2.5, 4.0, 0.0], [1.2; 3], [0.3, 0.55, 0.95, 1.0]);
    ball.body3 = Some(body(BodyKindData::Dynamic, Shape3Data::Sphere, 0.7));
    s.entities.push(ball);
    s
}

/// Make a new project folder with a small playable sample.
pub fn create_project(root: &Path, name: &str) -> Result<(), String> {
    if root.join("project.json").exists() {
        return Err("В этой папке уже есть проект".into());
    }
    for d in ["scenes", "assets", "scripts"] {
        fs::create_dir_all(root.join(d)).map_err(|e| e.to_string())?;
    }
    ProjectData::new(name).save(root).map_err(|e| e.to_string())?;
    sample_scene().save(&scene_path(root, "main")).map_err(|e| e.to_string())?;
    fs::write(root.join("scripts/player.rhai"), PLAYER_SCRIPT).map_err(|e| e.to_string())?;
    Ok(())
}

/// File names (relative, with `/`) under `root/sub` with one of the extensions.
pub fn list_files(root: &Path, sub: &str, exts: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(base: &Path, dir: &Path, exts: &[&str], out: &mut Vec<String>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk(base, &p, exts, out);
            } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| exts.iter().any(|x| x.eq_ignore_ascii_case(e))) {
                if let Ok(rel) = p.strip_prefix(base) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    walk(root, &root.join(sub), exts, &mut out);
    out.sort();
    out
}

pub fn list_scenes(root: &Path) -> Vec<String> {
    let mut v: Vec<String> = list_files(root, "scenes", &["json"])
        .into_iter()
        .filter_map(|p| p.strip_prefix("scenes/").and_then(|n| n.strip_suffix(".json")).map(str::to_owned))
        .collect();
    v.sort();
    v
}

/// Names are used as file names: keep letters (any language), digits, space, `_` and `-`.
pub fn clean_name(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-')).collect::<String>().trim().to_owned()
}

pub fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let to = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

/// The player executable that sits next to the editor.
pub fn find_player_exe() -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = me.parent().ok_or("нет папки у редактора")?;
    let exe = dir.join(if cfg!(windows) { "player.exe" } else { "player" });
    if exe.exists() {
        Ok(exe)
    } else {
        Err(format!("Не найден {} рядом с редактором. Соберите: cargo build --release", exe.display()))
    }
}

/// Copy the player and the project data into `<project>/export/<name>/`.
/// Returns the path of the finished game executable.
pub fn export(root: &Path, project: &ProjectData) -> Result<PathBuf, String> {
    let player = find_player_exe()?;
    let name = {
        let n = clean_name(&project.name);
        if n.is_empty() { "game".to_owned() } else { n }
    };
    let out = root.join("export").join(&name);
    if out.exists() {
        fs::remove_dir_all(&out).map_err(|e| format!("не удалось очистить {}: {e}", out.display()))?;
    }
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let exe = out.join(if cfg!(windows) { format!("{name}.exe") } else { name.clone() });
    fs::copy(&player, &exe).map_err(|e| e.to_string())?;
    let data = out.join("game");
    fs::create_dir_all(&data).map_err(|e| e.to_string())?;
    fs::copy(root.join("project.json"), data.join("project.json")).map_err(|e| e.to_string())?;
    for d in ["scenes", "assets", "scripts"] {
        if root.join(d).is_dir() {
            copy_dir(&root.join(d), &data.join(d)).map_err(|e| e.to_string())?;
        }
    }
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("brutal_ed_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn new_project_has_scene_script_and_lists_them() {
        let d = tmp("new");
        create_project(&d, "Тест").unwrap();
        assert_eq!(ProjectData::load(&d).unwrap().name, "Тест");
        assert_eq!(list_scenes(&d), vec!["main"]);
        assert_eq!(list_files(&d, "scripts", &["rhai"]), vec!["scripts/player.rhai"]);
        let scene = SceneData::load(&scene_path(&d, "main")).unwrap();
        assert!(scene.entities.iter().any(|e| e.script.is_some()));
        assert!(create_project(&d, "again").is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn python_and_js_templates_are_valid_for_the_sdk() {
        assert!(template_for("py").contains("def update"));
        assert!(template_for("js").contains("function update"));
        assert!(template_for("rs").contains("fn update(e: u64"));
        assert!(template_for("rhai").contains("fn update"));
    }

    #[test]
    fn sample_3d_scene_roundtrips_and_has_the_basics() {
        let sc = sample_scene_3d("t");
        assert!(sc.mode3d);
        assert_eq!(SceneData::from_json(&sc.to_json()).unwrap(), sc);
        assert!(sc.entities.iter().any(|e| e.light.is_some()));
        assert!(sc.entities.iter().any(|e| e.camera3.is_some()));
        assert!(sc.entities.iter().filter(|e| e.body3.is_some()).count() >= 4);
    }

    #[test]
    fn clean_name_keeps_cyrillic_and_drops_symbols() {
        assert_eq!(clean_name("  Моя игра: №1/2! "), "Моя игра 12");
    }

    #[test]
    fn copy_dir_copies_nested_files() {
        let d = tmp("copy");
        fs::create_dir_all(d.join("a/b")).unwrap();
        fs::write(d.join("a/b/f.txt"), "x").unwrap();
        copy_dir(&d.join("a"), &d.join("z")).unwrap();
        assert_eq!(fs::read_to_string(d.join("z/b/f.txt")).unwrap(), "x");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn docs_example_script_compiles() {
        let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/SCRIPTING.md")).unwrap();
        let start = doc.find("```rust\nfn update(e, dt) {\n    let dir").expect("example in docs");
        let code = &doc[start + 8..];
        let code = &code[..code.find("```").unwrap()];
        brutal_engine::script::check_syntax(code).unwrap();
    }

    #[test]
    fn docs_rust_example_compiles() {
        if std::process::Command::new("rustc").arg("--version").output().is_err() {
            return;
        }
        let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/LANGUAGES.md")).unwrap();
        let start = doc.find("```rust\nfn start(e: u64)").expect("rust example in docs");
        let code = &doc[start + 8..];
        let code = &code[..code.find("```").unwrap()];
        let d = tmp("rsdoc");
        std::fs::create_dir_all(d.join("scripts")).unwrap();
        std::fs::write(d.join("scripts/doc.rs"), code).unwrap();
        let log = brutal_engine::extscript::prebuild_rust(&d);
        assert!(log.iter().any(|l| l.contains("готово")), "{log:?}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn sample_player_script_compiles_and_runs() {
        use brutal_engine::script::{FrameCtx, ScriptRuntime};
        let d = tmp("sample");
        create_project(&d, "S").unwrap();
        let scene = SceneData::load(&scene_path(&d, "main")).unwrap();
        struct R;
        impl AssetResolver for R {
            fn white(&self) -> brutal_engine::renderer::TextureHandle {
                brutal_engine::renderer::TextureHandle(0)
            }
            fn builtin_mesh(&self, _: MeshShape) -> brutal_engine::renderer::MeshHandle {
                brutal_engine::renderer::MeshHandle(0)
            }
            fn texture(&mut self, _: &str) -> brutal_engine::renderer::TextureHandle {
                self.white()
            }
            fn font(&self) -> Option<brutal_engine::font::FontHandle> {
                None
            }
        }
        let mut world = brutal_engine::hecs::World::new();
        spawn_scene(&mut world, &scene, &mut R, false);
        let mut physics = brutal_engine::physics::Physics2D::default();
        let mut rt = ScriptRuntime::new(&d);
        let mut physics3d = brutal_engine::physics3d::Physics3D::default();
        let input = brutal_engine::input::Input::default();
        for _ in 0..3 {
            rt.run_frame(FrameCtx {
                world: &mut world,
                input: &input,
                physics: &mut physics,
                physics3d: &mut physics3d,
                dt: 1.0 / 60.0,
                time: 0.0,
                pointer_world: Default::default(),
                view_size: brutal_engine::glam::Vec2::new(800.0, 600.0),
                white: brutal_engine::renderer::TextureHandle(0),
            });
        }
        assert!(rt.log.is_empty(), "{:?}", rt.log);
        let _ = fs::remove_dir_all(&d);
    }
}
