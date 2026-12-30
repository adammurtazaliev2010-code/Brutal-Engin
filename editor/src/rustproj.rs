//! A native Rust game next to the editor project: scaffold it from the engine template,
//! run or build it with cargo and stream the output into the console.

use crate::project::clean_name;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

/// Folder of the engine sources (it holds `templates/game`).
pub fn engine_root() -> Option<PathBuf> {
    let ok = |p: &Path| p.join("templates/game/Cargo.toml").exists() && p.join("src/lib.rs").exists();
    let built_from = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    if ok(&built_from) {
        return built_from.canonicalize().ok();
    }
    let mut dir = std::env::current_exe().ok()?;
    while dir.pop() {
        if ok(&dir) {
            return Some(dir);
        }
    }
    None
}

fn crate_name(project_name: &str) -> String {
    let mut n: String = clean_name(project_name).chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    n = n.trim_matches('_').to_owned();
    if n.is_empty() || n.chars().all(|c| c == '_') || n.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        n = format!("game_{n}");
    }
    n
}

/// Create `<project>/rust_game` from the engine's game template. Returns the folder.
pub fn create_rust_game(root: &Path, project_name: &str) -> Result<PathBuf, String> {
    let engine = engine_root().ok_or("Не найдены исходники движка (папка templates/game). Запускайте редактор из папки движка.")?;
    let dir = root.join("rust_game");
    if dir.exists() {
        return Err(format!("{} уже существует", dir.display()));
    }
    let name = crate_name(project_name);
    let fwd = |p: &Path| p.to_string_lossy().replace('\\', "/");
    let tpl = engine.join("templates/game");
    std::fs::create_dir_all(dir.join("src")).map_err(|e| e.to_string())?;
    let fix = |s: String| {
        s.replace("my_game", &name)
            .replace("My Game", project_name)
            .replace("com.example.mygame", &format!("com.example.{}", name.replace('_', "")))
            .replace("MyGame\"", &format!("{}\"", project_name))
    };
    let cargo = std::fs::read_to_string(tpl.join("Cargo.toml")).map_err(|e| e.to_string())?.replace("path = \"../..\"", &format!("path = \"{}\"", fwd(&engine)));
    std::fs::write(dir.join("Cargo.toml"), fix(cargo)).map_err(|e| e.to_string())?;
    for f in ["src/lib.rs", "src/main.rs"] {
        let text = std::fs::read_to_string(tpl.join(f)).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(f), fix(text)).map_err(|e| e.to_string())?;
    }
    std::fs::write(dir.join(".gitignore"), "target/\n").map_err(|e| e.to_string())?;
    Ok(dir)
}

/// A running `cargo` process whose output arrives line by line.
pub struct Job {
    child: Child,
    rx: Receiver<String>,
}

impl Job {
    pub fn spawn(dir: &Path, args: &[&str]) -> Result<Job, String> {
        Self::spawn_in(dir, args, true)
    }

    /// Like `spawn`; `share_engine_target` reuses the engine's build folder (not wanted for Android).
    pub fn spawn_in(dir: &Path, args: &[&str], share_engine_target: bool) -> Result<Job, String> {
        let mut cmd = Command::new("cargo");
        cmd.args(args).current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        // reuse the engine's already compiled dependencies when possible
        if let Some(engine) = engine_root().filter(|_| share_engine_target) {
            let target = engine.join("target");
            if target.is_dir() {
                cmd.env("CARGO_TARGET_DIR", target);
            }
        }
        let mut child = cmd.spawn().map_err(|e| format!("Не удалось запустить cargo ({e}). Установите Rust с rustup.rs"))?;
        let (tx, rx) = channel();
        for stream in [child.stdout.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>)].into_iter().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                for l in BufReader::new(stream).lines().map_while(Result::ok) {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
            });
        }
        Ok(Job { child, rx })
    }

    /// New output lines, and the exit code once the process has finished.
    pub fn poll(&mut self) -> (Vec<String>, Option<i32>) {
        let lines: Vec<String> = self.rx.try_iter().collect();
        let done = self.child.try_wait().ok().flatten().map(|s| s.code().unwrap_or(-1));
        (lines, done)
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_names_are_valid_identifiers() {
        assert_eq!(crate_name("Моя Игра 2"), "game_2");
        assert_eq!(crate_name("Space Shooter"), "space_shooter");
        assert_eq!(crate_name("3d"), "game_3d");
    }

    #[test]
    fn scaffold_points_at_the_engine_and_renames_the_crate() {
        let root = std::env::temp_dir().join(format!("brutal_rs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let dir = create_rust_game(&root, "Space Shooter").unwrap();
        let cargo = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        assert!(cargo.contains("name = \"space_shooter\""), "{cargo}");
        assert!(cargo.contains("brutal_engine = { path = \"/"), "{cargo}");
        assert!(std::fs::read_to_string(dir.join("src/main.rs")).unwrap().contains("space_shooter::"));
        assert!(create_rust_game(&root, "Space Shooter").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn job_streams_output_and_reports_exit_code() {
        let mut job = Job::spawn(Path::new("."), &["--version"]).unwrap();
        let mut text = String::new();
        let mut code = None;
        for _ in 0..200 {
            let (l, c) = job.poll();
            text += &l.join("\n");
            if c.is_some() {
                code = c;
                std::thread::sleep(std::time::Duration::from_millis(50));
                text += &job.poll().0.join("\n");
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(code, Some(0));
        assert!(text.contains("cargo"), "{text}");
    }
}
