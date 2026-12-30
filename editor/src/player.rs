//! Standalone player: runs the project stored in the `game` folder next to the executable.
//! Exported games are this program plus the `game` folder.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use brutal_engine::prelude::*;
use brutal_engine::runtime::{Player, ProjectData};
use std::path::PathBuf;

fn game_dir() -> PathBuf {
    if let Some(arg) = std::env::args().nth(1) {
        return PathBuf::from(arg);
    }
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("game")));
    match beside {
        Some(d) if d.join("project.json").exists() => d,
        _ => PathBuf::from("game"),
    }
}

fn main() {
    let root = game_dir();
    let project = ProjectData::load(&root).unwrap_or_else(|_| ProjectData::new("Игра"));
    let cfg = AppConfig { title: project.name.clone(), width: project.window_width, height: project.window_height, ..Default::default() };
    run(cfg, Player::new(root)).unwrap();
}
