//! Export a project as an Android app (.apk).
//!
//! The editor generates a small Rust crate (`<project>/export/android_build`) that embeds the
//! project files, unpacks them on first start and runs them with the engine's `Player`.
//! `cargo apk` (from cargo-apk) then builds the APK. This needs the Android SDK and NDK on the
//! computer; [`missing_tools`] tells the user what is absent.

use crate::project::clean_name;
use crate::rustproj::engine_root;
use brutal_engine::runtime::ProjectData;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const TARGET: &str = "aarch64-linux-android";

fn tool_ok(program: &str, args: &[&str]) -> bool {
    Command::new(program).args(args).stdin(std::process::Stdio::null()).output().is_ok_and(|o| o.status.success())
}

fn dir_env(names: &[&str]) -> Option<PathBuf> {
    names.iter().filter_map(std::env::var_os).map(PathBuf::from).find(|p| p.is_dir())
}

/// What is still missing for an Android build, with a hint how to get it. Empty = ready.
pub fn missing_tools() -> Vec<String> {
    let mut m = Vec::new();
    if !tool_ok("cargo", &["apk", "--help"]) {
        m.push("cargo-apk не установлен: выполните  cargo install cargo-apk".to_owned());
    }
    let installed = Command::new("rustup").args(["target", "list", "--installed"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    match installed {
        None => m.push(format!("не найден rustup (нужен для цели {TARGET}): https://rustup.rs")),
        Some(s) if !s.lines().any(|l| l.trim() == TARGET) => m.push(format!("нет цели Rust для Android: выполните  rustup target add {TARGET}")),
        _ => {}
    }
    let sdk = dir_env(&["ANDROID_HOME", "ANDROID_SDK_ROOT"]);
    if sdk.is_none() {
        m.push("не найден Android SDK: установите Android Studio (или command-line tools) и задайте переменную ANDROID_HOME".to_owned());
    }
    let ndk = dir_env(&["ANDROID_NDK_ROOT", "ANDROID_NDK_HOME", "NDK_HOME"]).or_else(|| {
        let d = sdk.as_ref()?.join("ndk");
        std::fs::read_dir(d).ok()?.flatten().map(|e| e.path()).find(|p| p.is_dir())
    });
    if ndk.is_none() {
        m.push("не найден Android NDK: в Android Studio откройте SDK Manager -> SDK Tools -> NDK (Side by side), либо задайте ANDROID_NDK_ROOT".to_owned());
    }
    m
}

fn rs_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Files of the project that go into the app, relative to the project folder. Scripts in
/// Python, JS and Rust cannot run on a phone, so they are left out and returned separately.
fn collect(root: &Path) -> (Vec<String>, Vec<String>) {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>, skipped: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if name.starts_with('_') {
                    continue; // scripts/_sdk, scripts/_build
                }
                walk(base, &p, out, skipped);
            } else {
                let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                if rel.starts_with("scripts/") && !rel.ends_with(".rhai") {
                    skipped.push(rel);
                } else {
                    out.push(rel);
                }
            }
        }
    }
    let (mut files, mut skipped) = (vec!["project.json".to_owned()], Vec::new());
    for d in ["scenes", "assets", "scripts"] {
        walk(root, &root.join(d), &mut files, &mut skipped);
    }
    (files, skipped)
}

fn crate_ident(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    let n = n.trim_matches('_').to_owned();
    if n.is_empty() || n.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("game_{n}")
    } else {
        n
    }
}

/// Create (or refresh) `<root>/export/android_build`. Returns the folder and the scripts that were left out.
pub fn generate(root: &Path, project: &ProjectData) -> Result<(PathBuf, Vec<String>), String> {
    let engine = engine_root().ok_or("Не найдены исходники движка. Запускайте редактор из папки движка.")?;
    let dir = root.join("export").join("android_build");
    let _ = std::fs::remove_dir_all(dir.join("game"));
    let _ = std::fs::remove_dir_all(dir.join("src"));
    std::fs::create_dir_all(dir.join("src")).map_err(|e| e.to_string())?;
    let (files, skipped) = collect(root);
    for rel in &files {
        let to = dir.join("game").join(rel);
        std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::copy(root.join(rel), &to).map_err(|e| format!("{rel}: {e}"))?;
    }
    let ident = crate_ident(&clean_name(&project.name));
    let fwd = engine.to_string_lossy().replace('\\', "/");
    let orientation = if project.window_width >= project.window_height { "landscape" } else { "portrait" };
    let cargo = format!(
        r#"[package]
name = "{ident}"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
brutal_engine = {{ path = "{fwd}", features = ["scripting", "physics", "physics3d"] }}

[package.metadata.android]
package = "com.brutal.{pkg}"
apk_name = {apk}
build_targets = ["{TARGET}"]

[package.metadata.android.sdk]
min_sdk_version = 26
target_sdk_version = 33

[package.metadata.android.application]
label = {label}

[package.metadata.android.application.activity]
orientation = "{orientation}"
config_changes = "orientation|keyboardHidden|screenSize"
"#,
        pkg = ident.replace('_', ""),
        apk = rs_string(&ident),
        label = rs_string(&project.name),
    );
    std::fs::write(dir.join("Cargo.toml"), cargo).map_err(|e| e.to_string())?;

    let mut data = String::from("/// Every project file, embedded into the app.\npub static FILES: &[(&str, &[u8])] = &[\n");
    for rel in &files {
        data += &format!("    ({}, include_bytes!({})),\n", rs_string(rel), rs_string(&format!("../game/{rel}")));
    }
    data += "];\n";
    std::fs::write(dir.join("src/data.rs"), data).map_err(|e| e.to_string())?;
    let lib = format!(
        r#"//! Generated by Brutal Editor. Runs the embedded project on Android.
#![allow(dead_code)]
include!("data.rs");

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: brutal_engine::AndroidApp) {{
    use brutal_engine::prelude::*;
    let base = app.internal_data_path().unwrap_or_else(|| std::path::PathBuf::from("."));
    let root = base.join("game");
    // unpack fresh on every start, so an updated app always uses its own data
    let _ = std::fs::remove_dir_all(&root);
    for (rel, bytes) in FILES {{
        let p = root.join(rel);
        if let Some(d) = p.parent() {{
            let _ = std::fs::create_dir_all(d);
        }}
        let _ = std::fs::write(p, bytes);
    }}
    let config = AppConfig {{ title: {title}.into(), ..Default::default() }};
    brutal_engine::run_android(app, config, brutal_engine::runtime::Player::new(root)).unwrap();
}}
"#,
        title = rs_string(&project.name)
    );
    std::fs::write(dir.join("src/lib.rs"), lib).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(".gitignore"), "target/\n").map_err(|e| e.to_string())?;
    Ok((dir, skipped))
}

/// The APK produced by `cargo apk build --release`, if it exists.
pub fn find_apk(dir: &Path) -> Option<PathBuf> {
    let d = dir.join("target/release/apk");
    std::fs::read_dir(d).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "apk"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_crate_embeds_project_files_and_skips_foreign_scripts() {
        let root = std::env::temp_dir().join(format!("brutal_apk_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        crate::project::create_project(&root, "Моя Игра").unwrap();
        std::fs::write(root.join("scripts/x.py"), "pass").unwrap();
        std::fs::create_dir_all(root.join("scripts/_sdk")).unwrap();
        std::fs::write(root.join("scripts/_sdk/brutal.py"), "").unwrap();
        let project = ProjectData::load(&root).unwrap();
        let (dir, skipped) = generate(&root, &project).unwrap();
        assert_eq!(skipped, vec!["scripts/x.py"]);
        let data = std::fs::read_to_string(dir.join("src/data.rs")).unwrap();
        assert!(data.contains("\"project.json\"") && data.contains("scenes/main.json") && data.contains("scripts/player.rhai"), "{data}");
        assert!(!data.contains("x.py") && !data.contains("_sdk"));
        assert!(dir.join("game/project.json").exists());
        let cargo = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        assert!(cargo.contains("cdylib") && cargo.contains("aarch64-linux-android") && cargo.contains("label = \"Моя Игра\""), "{cargo}");
        assert!(find_apk(&dir).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn crate_identifiers_are_valid() {
        assert_eq!(crate_ident("Space Shooter"), "space_shooter");
        assert_eq!(crate_ident("3d"), "game_3d");
    }
}
