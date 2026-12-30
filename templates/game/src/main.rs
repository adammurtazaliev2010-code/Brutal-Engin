//! Desktop launcher: `cargo run --release`.
use brutal_engine::prelude::*;

fn main() {
    run(AppConfig { title: "My Game".into(), ..Default::default() }, my_game::MyGame::new()).unwrap();
}
