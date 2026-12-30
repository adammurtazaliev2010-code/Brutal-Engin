//! Scripts in any language that is installed on the computer (Python, JavaScript, Ruby, ...).
//!
//! Each script file runs in its own child process. Once per frame the engine sends one JSON
//! line with the game state and reads one JSON line back with commands. The protocol is
//! documented in `docs/LANGUAGES.md`, so a new language needs only a few lines of glue code.
//! Python and JavaScript come with ready-made SDK files.

use crate::components::{Name, Sprite, Transform};
use crate::input::Input;
use crate::script::{key_from_name, FrameResult};
use crate::text::Text;
use glam::{Vec2, Vec3, Vec4};
use hecs::{Entity, World};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::Duration;

/// How to start scripts with a given file extension.
/// `args` may contain `{sdk}` (folder with the SDK files) and `{script}` (absolute script path).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Language {
    pub name: String,
    pub ext: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

pub const SDK_PY: &str = include_str!("sdk/brutal.py");
pub const SDK_JS: &str = include_str!("sdk/brutal.js");
pub const SDK_RS: &str = include_str!("sdk/brutal.rs");

pub fn builtin_languages() -> Vec<Language> {
    let py = if cfg!(windows) { "python" } else { "python3" };
    vec![
        Language { name: "Python".into(), ext: "py".into(), command: py.into(), args: vec!["-u".into(), "{sdk}/brutal.py".into(), "{script}".into()] },
        Language { name: "JavaScript (Node.js)".into(), ext: "js".into(), command: "node".into(), args: vec!["{sdk}/brutal.js".into(), "{script}".into()] },
        // Rust scripts are compiled with `rustc` into a program that is then run like the others.
        Language { name: "Rust".into(), ext: "rs".into(), command: "rustc".into(), args: vec![] },
    ]
}

/// Built-in languages plus the ones listed in `<project>/languages.json` (same `ext` replaces).
pub fn load_languages(root: &Path) -> Vec<Language> {
    let mut langs = builtin_languages();
    if let Ok(text) = std::fs::read_to_string(root.join("languages.json")) {
        match serde_json::from_str::<Vec<Language>>(&text) {
            Ok(extra) => {
                for l in extra {
                    langs.retain(|x| x.ext != l.ext);
                    langs.push(l);
                }
            }
            Err(e) => log::warn!("languages.json: {e}"),
        }
    }
    langs
}

/// Is the language's program installed and runnable (`<command> --version`)?
pub fn is_installed(lang: &Language) -> bool {
    Command::new(&lang.command).arg("--version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok()
}

/// Write the SDK files into `<root>/scripts/_sdk` (they travel with the game when exported).
pub fn ensure_sdk(root: &Path) -> std::io::Result<PathBuf> {
    let dir = root.join("scripts").join("_sdk");
    std::fs::create_dir_all(&dir)?;
    for (name, text) in [("brutal.py", SDK_PY), ("brutal.js", SDK_JS), ("brutal.rs", SDK_RS)] {
        let p = dir.join(name);
        if std::fs::read_to_string(&p).ok().as_deref() != Some(text) {
            std::fs::write(&p, text)?;
        }
    }
    Ok(dir)
}

fn fnv1a(data: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Compile every Rust script of the project (used before Play and Export).
/// Returns the messages to show in the console.
pub fn prebuild_rust(root: &Path) -> Vec<String> {
    let mut rt = ExtRuntime::new(root);
    let Ok(sdk) = ensure_sdk(root) else { return vec!["Не удалось записать SDK".into()] };
    let mut stack = vec![root.join("scripts")];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if !name.starts_with('_') {
                    stack.push(p);
                }
            } else if p.extension().is_some_and(|x| x == "rs") {
                if let Ok(rel) = p.strip_prefix(root) {
                    rt.build_rust(&rel.to_string_lossy().replace('\\', "/"), &sdk);
                }
            }
        }
    }
    std::mem::take(&mut rt.log)
}

const KEY_NAMES: &[&str] = &[
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    "left", "right", "up", "down", "space", "enter", "escape", "shift", "ctrl", "tab",
];

enum Msg {
    Out(String),
    Err(String),
}

struct Proc {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<Msg>,
    first: bool,
}

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Runs scripts that are not Rhai.
pub struct ExtRuntime {
    root: PathBuf,
    langs: Vec<Language>,
    procs: HashMap<String, Option<Proc>>,
    started: HashSet<Entity>,
    failed: HashSet<Entity>,
    pub log: Vec<String>,
}

fn ent(id: &Value) -> Option<Entity> {
    Entity::from_bits(id.as_u64()?)
}
fn num(v: &Value, k: &str) -> f32 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32
}

impl ExtRuntime {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self { langs: load_languages(&root), root, procs: HashMap::new(), started: HashSet::new(), failed: HashSet::new(), log: Vec::new() }
    }

    fn language_of(&self, path: &str) -> Option<&Language> {
        let ext = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
        self.langs.iter().find(|l| l.ext.eq_ignore_ascii_case(&ext))
    }

    /// Is this script file run by an external language (not Rhai)?
    pub fn handles(&self, path: &str) -> bool {
        self.language_of(path).is_some()
    }

    pub fn reset_entities(&mut self) {
        self.started.clear();
        self.failed.clear();
    }

    /// Stop every script process (the scripts start again on the next frame).
    pub fn shutdown(&mut self) {
        self.procs.clear();
        self.langs = load_languages(&self.root);
        self.reset_entities();
    }

    /// Compile a Rust script into `scripts/_build/<key>` unless an up-to-date build exists.
    /// A finished build runs without Rust installed, so exported games need no compiler.
    fn build_rust(&mut self, path: &str, sdk: &Path) -> Option<PathBuf> {
        let script = self.root.join(path);
        let user = match std::fs::read_to_string(&script) {
            Ok(t) => t,
            Err(e) => {
                self.log.push(format!("{path}: {e}"));
                return None;
            }
        };
        let sdk_rs = sdk.join("brutal.rs");
        let key: String = path.trim_end_matches(".rs").chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        let build_dir = self.root.join("scripts").join("_build");
        let exe = build_dir.join(if cfg!(windows) { format!("{key}.exe") } else { key.clone() });
        let hash_file = build_dir.join(format!("{key}.hash"));
        let has_start = user.contains("fn start(");
        let has_update = user.contains("fn update(");
        let hash = format!("{:016x}", fnv1a(format!("{SDK_RS}\u{0}{user}").as_bytes()));
        if exe.exists() && std::fs::read_to_string(&hash_file).ok().as_deref() == Some(hash.as_str()) {
            return Some(exe);
        }
        let src_dir = build_dir.join(format!("{key}_src"));
        if let Err(e) = std::fs::create_dir_all(&src_dir) {
            self.log.push(format!("{path}: {e}"));
            return None;
        }
        let fwd = |p: &Path| p.to_string_lossy().replace('\\', "/");
        // the user's script is copied (line numbers stay the same) with start/update made public
        let mut user_src = user.clone();
        for f in ["start", "update"] {
            if !user_src.contains(&format!("pub fn {f}(")) {
                user_src = user_src.replacen(&format!("fn {f}("), &format!("pub fn {f}("), 1);
            }
        }
        let user_path = src_dir.join("user.rs");
        if let Err(e) = std::fs::write(&user_path, user_src) {
            self.log.push(format!("{path}: {e}"));
            return None;
        }
        let main_rs = format!(
            "#![allow(dead_code, unused, unused_macros)]\nmacro_rules! println {{ ($($t:tt)*) => {{ eprintln!($($t)*) }}; }}\ninclude!(r#\"{}\"#);\nmod user {{\n    use super::*;\n    include!(r#\"{}\"#);\n}}\nfn call_start(e: u64) {{ {} }}\nfn call_update(e: u64, dt: f32) {{ {} }}\n",
            fwd(&sdk_rs),
            fwd(&user_path),
            if has_start { "user::start(e)" } else { "let _ = e;" },
            if has_update { "user::update(e, dt)" } else { "let _ = (e, dt);" },
        );
        let main_path = src_dir.join("main.rs");
        if let Err(e) = std::fs::write(&main_path, main_rs) {
            self.log.push(format!("{path}: {e}"));
            return None;
        }
        self.log.push(format!("Компиляция {path} (Rust)..."));
        let out = Command::new("rustc").args(["--edition", "2021", "-C", "opt-level=2", "-C", "debuginfo=0", "-o"]).arg(&exe).arg(&main_path).stdin(Stdio::null()).output();
        match out {
            Err(e) => {
                self.log.push(format!("Скрипт {path}: не удалось запустить rustc ({e}). Установите Rust с rustup.rs."));
                None
            }
            Ok(o) if !o.status.success() => {
                self.log.push(format!("Ошибка компиляции {path}:"));
                for l in String::from_utf8_lossy(&o.stderr).lines() {
                    self.log.push(l.to_owned());
                }
                None
            }
            Ok(_) => {
                let _ = std::fs::write(&hash_file, hash);
                self.log.push(format!("{path}: готово"));
                Some(exe)
            }
        }
    }

    fn spawn(&mut self, path: &str) -> Option<Proc> {
        let mut lang = self.language_of(path)?.clone();
        let sdk = match ensure_sdk(&self.root) {
            Ok(d) => d,
            Err(e) => {
                self.log.push(format!("Не удалось записать SDK в {}: {e}", self.root.display()));
                return None;
            }
        };
        if lang.ext == "rs" {
            lang.command = self.build_rust(path, &sdk)?.to_string_lossy().into_owned();
            lang.args.clear();
        }
        let script = self.root.join(path);
        let args: Vec<String> = lang
            .args
            .iter()
            .map(|a| a.replace("{sdk}", &sdk.to_string_lossy()).replace("{script}", &script.to_string_lossy()))
            .collect();
        let mut child = match Command::new(&lang.command).args(&args).current_dir(&self.root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
            Ok(c) => c,
            Err(e) => {
                self.log.push(format!("Скрипт {path}: не удалось запустить «{}» ({e}). Установите {} и добавьте его в PATH.", lang.command, lang.name));
                return None;
            }
        };
        let stdin = child.stdin.take()?;
        let (tx, rx) = channel();
        let out = child.stdout.take()?;
        let err = child.stderr.take()?;
        let tx2 = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(Msg::Out(line)).is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                if tx2.send(Msg::Err(line)).is_err() {
                    break;
                }
            }
        });
        Some(Proc { child, stdin, rx, first: true })
    }

    /// Run one frame for the given scripted entities.
    #[allow(clippy::too_many_arguments)]
    pub fn run(
        &mut self,
        world: &mut World,
        input: &Input,
        #[cfg(feature = "physics")] physics: &mut crate::physics::Physics2D,
        dt: f32,
        time: f32,
        pointer: Vec2,
        view: Vec2,
        white: crate::renderer::TextureHandle,
        jobs: Vec<(Entity, String)>,
        result: &mut FrameResult,
    ) {
        if jobs.is_empty() {
            return;
        }
        // snapshot of the world
        let mut snapshot = Vec::new();
        for (e, (t, name, sprite)) in world.query::<(&Transform, Option<&Name>, Option<&Sprite>)>().iter() {
            let mut d = json!({"id": e.to_bits().get(), "name": name.map(|n| n.0.as_str()).unwrap_or(""), "x": t.translation.x, "y": t.translation.y, "angle": t.angle().to_degrees()});
            if let Some(s) = sprite {
                d["w"] = json!(s.size.x * t.scale.x.abs());
                d["h"] = json!(s.size.y * t.scale.y.abs());
            }
            #[cfg(feature = "physics")]
            if let Some(v) = physics.velocity(world, e) {
                d["vx"] = json!(v.x);
                d["vy"] = json!(v.y);
            }
            snapshot.push(d);
        }
        let down: Vec<&str> = KEY_NAMES.iter().copied().filter(|n| key_from_name(n).is_some_and(|k| input.key_down(k))).collect();
        let pressed: Vec<&str> = KEY_NAMES.iter().copied().filter(|n| key_from_name(n).is_some_and(|k| input.key_pressed(k))).collect();
        let base = json!({
            "dt": dt, "time": time, "screen": [view.x, view.y],
            "pointer": {"x": pointer.x, "y": pointer.y, "down": input.pointer_down(), "pressed": input.pointer_pressed()},
            "keys_down": down, "keys_pressed": pressed, "entities": snapshot,
        });

        let mut by_path: Vec<(String, Vec<Entity>)> = Vec::new();
        for (e, p) in jobs {
            if self.failed.contains(&e) {
                continue;
            }
            match by_path.iter_mut().find(|(q, _)| *q == p) {
                Some((_, v)) => v.push(e),
                None => by_path.push((p, vec![e])),
            }
        }

        for (path, ents) in by_path {
            if !self.procs.contains_key(&path) {
                let p = self.spawn(&path);
                self.procs.insert(path.clone(), p);
            }
            let Some(Some(proc)) = self.procs.get_mut(&path) else { continue };
            let new: Vec<u64> = ents.iter().filter(|e| self.started.insert(**e)).map(|e| e.to_bits().get()).collect();
            let mut req = base.clone();
            req["run"] = json!(ents.iter().map(|e| e.to_bits().get()).collect::<Vec<_>>());
            req["new"] = json!(new);
            let line = format!("{req}\n");
            let timeout = if proc.first { Duration::from_secs(10) } else { Duration::from_secs(2) };
            proc.first = false;
            let mut failure = None;
            let mut reply = None;
            if proc.stdin.write_all(line.as_bytes()).and_then(|_| proc.stdin.flush()).is_err() {
                failure = Some("процесс скрипта завершился".to_owned());
            } else {
                loop {
                    match proc.rx.recv_timeout(timeout) {
                        Ok(Msg::Err(l)) => self.log.push(l),
                        Ok(Msg::Out(l)) => {
                            reply = Some(l);
                            break;
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            failure = Some("скрипт не ответил за отведённое время".to_owned());
                            break;
                        }
                        Err(RecvTimeoutError::Disconnected) => {
                            failure = Some("процесс скрипта завершился".to_owned());
                            break;
                        }
                    }
                }
            }
            if let Some(f) = failure {
                // drain what the process printed before dying (usually the error message)
                if let Some(Some(p)) = self.procs.get(&path) {
                    while let Ok(m) = p.rx.try_recv() {
                        if let Msg::Err(l) = m {
                            self.log.push(l);
                        }
                    }
                }
                self.log.push(format!("Скрипт {path}: {f}. Он отключён до следующего запуска."));
                self.procs.insert(path.clone(), None);
                continue;
            }
            let Some(reply) = reply else { continue };
            let v: Value = match serde_json::from_str(&reply) {
                Ok(v) => v,
                Err(e) => {
                    self.log.push(format!("Скрипт {path}: ответ не JSON ({e}): {reply}"));
                    self.procs.insert(path.clone(), None);
                    continue;
                }
            };
            for er in v["errors"].as_array().into_iter().flatten() {
                self.log.push(format!("Ошибка в {path}: {}", er["msg"].as_str().unwrap_or("?")));
                if let Some(e) = ent(&er["e"]) {
                    self.failed.insert(e);
                }
            }
            for c in v["cmds"].as_array().into_iter().flatten() {
                self.apply(c, world, #[cfg(feature = "physics")] physics, white, result);
            }
        }
    }

    fn apply(&mut self, c: &Value, world: &mut World, #[cfg(feature = "physics")] physics: &mut crate::physics::Physics2D, white: crate::renderer::TextureHandle, result: &mut FrameResult) {
        let target = ent(&c["e"]).filter(|e| world.contains(*e));
        let color = |v: &Value| {
            let a = v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect::<Vec<_>>()).unwrap_or_default();
            Vec4::new(*a.first().unwrap_or(&1.0), *a.get(1).unwrap_or(&1.0), *a.get(2).unwrap_or(&1.0), *a.get(3).unwrap_or(&1.0))
        };
        match c["op"].as_str().unwrap_or("") {
            "set_pos" => {
                if let Some(mut t) = target.and_then(|e| world.get::<&mut Transform>(e).ok()) {
                    t.translation.x = num(c, "x");
                    t.translation.y = num(c, "y");
                }
            }
            "move_by" => {
                if let Some(mut t) = target.and_then(|e| world.get::<&mut Transform>(e).ok()) {
                    t.translation.x += num(c, "x");
                    t.translation.y += num(c, "y");
                }
            }
            "set_angle" => {
                if let Some(mut t) = target.and_then(|e| world.get::<&mut Transform>(e).ok()) {
                    t.set_angle(num(c, "a").to_radians());
                }
            }
            "set_scale" => {
                if let Some(mut t) = target.and_then(|e| world.get::<&mut Transform>(e).ok()) {
                    t.scale = Vec3::new(num(c, "x"), num(c, "y"), 1.0);
                }
            }
            "set_color" => {
                let col = color(&c["c"]);
                if let Some(mut s) = target.and_then(|e| world.get::<&mut Sprite>(e).ok()) {
                    s.color = col;
                }
                if let Some(mut t) = target.and_then(|e| world.get::<&mut Text>(e).ok()) {
                    t.color = col;
                }
            }
            "set_text" => {
                if let Some(mut t) = target.and_then(|e| world.get::<&mut Text>(e).ok()) {
                    t.content = c["text"].as_str().unwrap_or("").to_owned();
                }
            }
            "despawn" => {
                if let Some(e) = target {
                    let _ = world.despawn(e);
                }
            }
            "spawn_sprite" => {
                let s = Sprite::new(white, Vec2::new(num(c, "w"), num(c, "h"))).with_color(color(&c["c"]));
                world.spawn((Transform::from_xyz(num(c, "x"), num(c, "y"), 0.0), s));
            }
            "spawn_text" => {
                let t = Text::new(c["text"].as_str().unwrap_or("").to_owned(), num(c, "size"));
                world.spawn((Transform::from_xyz(num(c, "x"), num(c, "y"), 5.0), t));
            }
            #[cfg(feature = "physics")]
            "set_velocity" => {
                if let Some(e) = target {
                    physics.set_velocity(world, e, Vec2::new(num(c, "x"), num(c, "y")));
                }
            }
            #[cfg(feature = "physics")]
            "impulse" => {
                if let Some(e) = target {
                    physics.apply_impulse(world, e, Vec2::new(num(c, "x"), num(c, "y")));
                }
            }
            "change_scene" => result.next_scene = c["name"].as_str().map(str::to_owned),
            "quit" => result.quit = true,
            other => self.log.push(format!("неизвестная команда скрипта: {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::TextureHandle;
    use crate::scene::ScriptRef;

    fn have(cmd: &str) -> bool {
        Command::new(cmd).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok()
    }

    struct Rig {
        dir: PathBuf,
        rt: ExtRuntime,
        world: World,
        input: Input,
        #[cfg(feature = "physics")]
        physics: crate::physics::Physics2D,
    }

    impl Rig {
        fn new(tag: &str, file: &str, src: &str) -> (Self, Entity) {
            let dir = std::env::temp_dir().join(format!("brutal_ext_{}_{tag}", std::process::id()));
            std::fs::create_dir_all(dir.join("scripts")).unwrap();
            std::fs::write(dir.join("scripts").join(file), src).unwrap();
            let mut world = World::new();
            let e = world.spawn((Transform::IDENTITY, Name("Hero".into()), Sprite::new(TextureHandle(0), Vec2::splat(10.0)), ScriptRef(format!("scripts/{file}"))));
            (Self { rt: ExtRuntime::new(&dir), dir, world, input: Input::default(), #[cfg(feature = "physics")] physics: Default::default() }, e)
        }
        fn frame(&mut self, path: &str, e: Entity) -> FrameResult {
            let mut r = FrameResult::default();
            self.rt.run(
                &mut self.world,
                &self.input,
                #[cfg(feature = "physics")]
                &mut self.physics,
                0.5,
                1.0,
                Vec2::ZERO,
                Vec2::new(800.0, 600.0),
                TextureHandle(0),
                vec![(e, path.to_owned())],
                &mut r,
            );
            r
        }
        fn x(&self, e: Entity) -> f32 {
            self.world.get::<&Transform>(e).unwrap().translation.x
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            self.rt.shutdown();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn python_script_moves_entity_and_calls_start_once() {
        if !have("python3") {
            return;
        }
        let src = "def start(e):\n    set_pos(e, 100, 0)\n\ndef update(e, dt):\n    move_by(e, 10 * dt, 0)\n    print('привет из python')\n";
        let (mut r, e) = Rig::new("py", "m.py", src);
        r.frame("scripts/m.py", e);
        r.frame("scripts/m.py", e);
        assert!((r.x(e) - 110.0).abs() < 1e-3, "{}", r.x(e));
        assert!(r.rt.log.iter().any(|l| l.contains("привет из python")), "{:?}", r.rt.log);
    }

    #[test]
    fn node_script_reads_state_and_quits() {
        if !have("node") {
            return;
        }
        let src = "function update(e, dt) { set_pos(e, screen_w() + time(), 0); if (find('Hero') === e) quit_game(); }";
        let (mut r, e) = Rig::new("js", "m.js", src);
        let res = r.frame("scripts/m.js", e);
        assert_eq!(r.x(e), 801.0);
        assert!(res.quit);
    }

    #[test]
    fn script_errors_are_logged_and_disable_only_that_entity() {
        if !have("python3") {
            return;
        }
        let (mut r, e) = Rig::new("err", "bad.py", "def update(e, dt):\n    raise ValueError('бум')\n");
        r.frame("scripts/bad.py", e);
        r.frame("scripts/bad.py", e);
        assert_eq!(r.rt.log.iter().filter(|l| l.contains("бум")).count(), 1, "{:?}", r.rt.log);
    }

    #[test]
    fn missing_interpreter_gives_friendly_message() {
        let (mut r, e) = Rig::new("miss", "m.zz", "");
        r.rt.langs.push(Language { name: "Zed".into(), ext: "zz".into(), command: "definitely-not-installed-xyz".into(), args: vec![] });
        r.frame("scripts/m.zz", e);
        assert!(r.rt.log.iter().any(|l| l.contains("Установите Zed")), "{:?}", r.rt.log);
    }

    #[test]
    fn raw_protocol_works_for_any_language() {
        if !have("ruby") {
            return;
        }
        // no SDK: plain JSON lines, as documented in docs/LANGUAGES.md
        let src = "require 'json'\n$stdout.sync = true\nSTDIN.each_line do |l|\n  r = JSON.parse(l)\n  cmds = r['run'].map { |e| {op: 'set_pos', e: e, x: 42, y: 7} }\n  puts JSON.generate({cmds: cmds})\nend\n";
        let (mut r, e) = Rig::new("rb", "m.rb", src);
        r.rt.langs.push(Language { name: "Ruby".into(), ext: "rb".into(), command: "ruby".into(), args: vec!["{script}".into()] });
        r.frame("scripts/m.rb", e);
        assert_eq!(r.x(e), 42.0);
    }

    #[test]
    fn rust_script_compiles_runs_and_reuses_the_build() {
        if !have("rustc") {
            return;
        }
        let src = "fn start(e: u64) { set_pos(e, 5.0, 0.0); }\nfn update(e: u64, dt: f32) {\n    move_by(e, 100.0 * dt, 0.0);\n    println!(\"привет из rust {}\", find(\"Hero\") == Some(e));\n    if key_down(\"Space\") { quit_game(); }\n}\n";
        let (mut r, e) = Rig::new("rs", "m.rs", src);
        r.frame("scripts/m.rs", e);
        assert!((r.x(e) - 55.0).abs() < 1e-3, "{} {:?}", r.x(e), r.rt.log);
        // stderr is read by another thread, so a printed line can show up one frame later
        r.frame("scripts/m.rs", e);
        assert!(r.rt.log.iter().any(|l| l.contains("привет из rust true")), "{:?}", r.rt.log);
        // second runtime: build is cached, no compiler message
        r.rt.shutdown();
        r.rt.log.clear();
        r.frame("scripts/m.rs", e);
        assert!(!r.rt.log.iter().any(|l| l.contains("Компиляция")), "{:?}", r.rt.log);
    }

    #[test]
    fn rust_compile_errors_reach_the_console() {
        if !have("rustc") {
            return;
        }
        let (mut r, e) = Rig::new("rserr", "bad.rs", "fn update(e: u64, dt: f32) { this_does_not_exist(); }\n");
        r.frame("scripts/bad.rs", e);
        assert!(r.rt.log.iter().any(|l| l.contains("Ошибка компиляции")), "{:?}", r.rt.log);
        assert!(r.rt.log.iter().any(|l| l.contains("this_does_not_exist")), "{:?}", r.rt.log);
    }

    #[test]
    fn rust_panic_disables_only_that_entity() {
        if !have("rustc") {
            return;
        }
        let (mut r, e) = Rig::new("rspanic", "p.rs", "fn update(e: u64, dt: f32) { let v: Vec<u8> = vec![]; let _ = v[3]; }\n");
        r.frame("scripts/p.rs", e);
        r.frame("scripts/p.rs", e);
        assert_eq!(r.rt.log.iter().filter(|l| l.contains("паника")).count(), 1, "{:?}", r.rt.log);
    }

    #[test]
    fn languages_json_adds_and_overrides() {
        let dir = std::env::temp_dir().join(format!("brutal_langs_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("languages.json"), r#"[{"name":"Lua","ext":"lua","command":"lua","args":["{script}"]},{"name":"Py","ext":"py","command":"py"}]"#).unwrap();
        let l = load_languages(&dir);
        assert!(l.iter().any(|x| x.ext == "lua"));
        assert_eq!(l.iter().find(|x| x.ext == "py").unwrap().command, "py");
        assert_eq!(l.iter().filter(|x| x.ext == "py").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
