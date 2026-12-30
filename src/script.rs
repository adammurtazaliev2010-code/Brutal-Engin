//! Game scripts in [Rhai](https://rhai.rs): a small, safe language that needs no compiler,
//! so games made in the editor can be changed and run instantly.
//!
//! A script file may define two functions:
//! ```text
//! fn start(e) { }            // once, when the entity appears
//! fn update(e, dt) { }       // every frame; `e` is the entity this script is attached to
//! ```
//! Numbers may be written as `5` or `5.0`. See `docs/SCRIPTING.md` for the full API.

use crate::components::{Name, Sprite, Transform};
use crate::input::{Input, KeyCode};
use crate::random::Rng;
use crate::renderer::TextureHandle;
use crate::scene::ScriptRef;
use crate::text::Text;
use glam::{Vec2, Vec3, Vec4};
use hecs::{Entity, EntityBuilder, World};
use rhai::{Dynamic, ImmutableString, Scope, AST, FLOAT, INT};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

/// Check that `source` parses as a script (used by tests and the editor).
pub fn check_syntax(source: &str) -> Result<(), String> {
    rhai::Engine::new().compile(source).map(|_| ()).map_err(|e| e.to_string())
}

/// Map a key name used in scripts (`"A"`, `"Space"`, `"Left"`...) to a key code.
pub fn key_from_name(name: &str) -> Option<KeyCode> {
    use KeyCode::*;
    let n = name.trim().to_ascii_lowercase();
    if n.len() == 1 {
        let c = n.chars().next()?;
        return Some(match c {
            'a' => KeyA, 'b' => KeyB, 'c' => KeyC, 'd' => KeyD, 'e' => KeyE, 'f' => KeyF, 'g' => KeyG,
            'h' => KeyH, 'i' => KeyI, 'j' => KeyJ, 'k' => KeyK, 'l' => KeyL, 'm' => KeyM, 'n' => KeyN,
            'o' => KeyO, 'p' => KeyP, 'q' => KeyQ, 'r' => KeyR, 's' => KeyS, 't' => KeyT, 'u' => KeyU,
            'v' => KeyV, 'w' => KeyW, 'x' => KeyX, 'y' => KeyY, 'z' => KeyZ,
            '0' => Digit0, '1' => Digit1, '2' => Digit2, '3' => Digit3, '4' => Digit4,
            '5' => Digit5, '6' => Digit6, '7' => Digit7, '8' => Digit8, '9' => Digit9,
            _ => return None,
        });
    }
    Some(match n.as_str() {
        "left" => ArrowLeft,
        "right" => ArrowRight,
        "up" => ArrowUp,
        "down" => ArrowDown,
        "space" => Space,
        "enter" | "return" => Enter,
        "escape" | "esc" => Escape,
        "shift" => ShiftLeft,
        "ctrl" | "control" => ControlLeft,
        "tab" => Tab,
        _ => return None,
    })
}

struct Shared {
    world: *mut World,
    input: *const Input,
    #[cfg(feature = "physics")]
    physics: *mut crate::physics::Physics2D,
    #[cfg(feature = "physics3d")]
    physics3d: *mut crate::physics3d::Physics3D,
    dt: f32,
    time: f32,
    pointer: Vec2,
    view: Vec2,
    white: TextureHandle,
    globals: HashMap<String, Dynamic>,
    vars: HashMap<(INT, String), Dynamic>,
    rng: Rng,
    log: Vec<String>,
    quit: bool,
    next_scene: Option<String>,
    sounds: Vec<SoundCmd>,
}

type Sh = Rc<RefCell<Shared>>;

fn num(d: &Dynamic) -> f32 {
    d.as_float().map(|v| v as f32).or_else(|_| d.as_int().map(|v| v as f32)).unwrap_or(0.0)
}
fn ent(id: INT) -> Option<Entity> {
    Entity::from_bits(id as u64)
}
fn id_of(e: Entity) -> INT {
    e.to_bits().get() as INT
}

/// Run `f` with the live world. Returns `None` outside of a script call.
fn with_world<R>(sh: &Sh, f: impl FnOnce(&mut World) -> R) -> Option<R> {
    let p = sh.borrow().world;
    // SAFETY: `world` is only non-null while `ScriptRuntime::run_frame` is executing, and during
    // that time nothing else touches the world: scripts run on one thread, one at a time.
    (!p.is_null()).then(|| f(unsafe { &mut *p }))
}

fn bounds(w: &World, e: Entity) -> Option<(Vec2, Vec2)> {
    let t = w.get::<&Transform>(e).ok()?;
    let half = w.get::<&Sprite>(e).ok()?.size * t.scale.truncate().abs() * 0.5;
    Some((t.xy() - half, t.xy() + half))
}

fn register_api(rhai: &mut rhai::Engine, sh: &Sh) {
    // ---- time, view and input ----
    let s = sh.clone();
    rhai.register_fn("dt", move || s.borrow().dt as FLOAT);
    let s = sh.clone();
    rhai.register_fn("time", move || s.borrow().time as FLOAT);
    let s = sh.clone();
    rhai.register_fn("screen_w", move || s.borrow().view.x as FLOAT);
    let s = sh.clone();
    rhai.register_fn("screen_h", move || s.borrow().view.y as FLOAT);
    let s = sh.clone();
    rhai.register_fn("key_down", move |k: ImmutableString| {
        let sh = s.borrow();
        key_from_name(&k).map(|k| unsafe { sh.input.as_ref() }.is_some_and(|i| i.key_down(k))).unwrap_or(false)
    });
    let s = sh.clone();
    rhai.register_fn("key_pressed", move |k: ImmutableString| {
        let sh = s.borrow();
        key_from_name(&k).map(|k| unsafe { sh.input.as_ref() }.is_some_and(|i| i.key_pressed(k))).unwrap_or(false)
    });
    let s = sh.clone();
    rhai.register_fn("pointer_x", move || s.borrow().pointer.x as FLOAT);
    let s = sh.clone();
    rhai.register_fn("pointer_y", move || s.borrow().pointer.y as FLOAT);
    let s = sh.clone();
    rhai.register_fn("pointer_down", move || unsafe { s.borrow().input.as_ref() }.is_some_and(|i| i.pointer_down()));
    let s = sh.clone();
    rhai.register_fn("pointer_pressed", move || unsafe { s.borrow().input.as_ref() }.is_some_and(|i| i.pointer_pressed()));

    // ---- reading entities ----
    let s = sh.clone();
    rhai.register_fn("exists", move |e: INT| with_world(&s, |w| ent(e).is_some_and(|e| w.contains(e))).unwrap_or(false));
    let s = sh.clone();
    rhai.register_fn("x", move |e: INT| with_world(&s, |w| ent(e).and_then(|e| w.get::<&Transform>(e).ok().map(|t| t.translation.x))).flatten().unwrap_or(0.0) as FLOAT);
    let s = sh.clone();
    rhai.register_fn("y", move |e: INT| with_world(&s, |w| ent(e).and_then(|e| w.get::<&Transform>(e).ok().map(|t| t.translation.y))).flatten().unwrap_or(0.0) as FLOAT);
    let s = sh.clone();
    rhai.register_fn("angle", move |e: INT| with_world(&s, |w| ent(e).and_then(|e| w.get::<&Transform>(e).ok().map(|t| t.angle().to_degrees()))).flatten().unwrap_or(0.0) as FLOAT);
    let s = sh.clone();
    rhai.register_fn("find", move |name: ImmutableString| {
        with_world(&s, |w| w.query::<&Name>().iter().find(|(_, n)| n.0 == name.as_str()).map(|(e, _)| id_of(e))).flatten().unwrap_or(-1)
    });
    let s = sh.clone();
    rhai.register_fn("overlaps", move |a: INT, b: INT| {
        with_world(&s, |w| {
            let (Some(a), Some(b)) = (ent(a), ent(b)) else { return false };
            let (Some((amin, amax)), Some((bmin, bmax))) = (bounds(w, a), bounds(w, b)) else { return false };
            amin.x <= bmax.x && amax.x >= bmin.x && amin.y <= bmax.y && amax.y >= bmin.y
        })
        .unwrap_or(false)
    });

    // ---- changing entities ----
    let s = sh.clone();
    rhai.register_fn("set_pos", move |e: INT, x: Dynamic, y: Dynamic| {
        let (x, y) = (num(&x), num(&y));
        with_world(&s, |w| {
            if let Some(mut t) = ent(e).and_then(|e| w.get::<&mut Transform>(e).ok()) {
                t.translation.x = x;
                t.translation.y = y;
            }
        });
    });
    let s = sh.clone();
    rhai.register_fn("move_by", move |e: INT, dx: Dynamic, dy: Dynamic| {
        let (dx, dy) = (num(&dx), num(&dy));
        with_world(&s, |w| {
            if let Some(mut t) = ent(e).and_then(|e| w.get::<&mut Transform>(e).ok()) {
                t.translation.x += dx;
                t.translation.y += dy;
            }
        });
    });
    let s = sh.clone();
    rhai.register_fn("set_angle", move |e: INT, deg: Dynamic| {
        let a = num(&deg).to_radians();
        with_world(&s, |w| {
            if let Some(mut t) = ent(e).and_then(|e| w.get::<&mut Transform>(e).ok()) {
                t.set_angle(a);
            }
        });
    });
    let s = sh.clone();
    rhai.register_fn("set_scale", move |e: INT, sx: Dynamic, sy: Dynamic| {
        let (sx, sy) = (num(&sx), num(&sy));
        with_world(&s, |w| {
            if let Some(mut t) = ent(e).and_then(|e| w.get::<&mut Transform>(e).ok()) {
                t.scale = Vec3::new(sx, sy, 1.0);
            }
        });
    });
    let s = sh.clone();
    rhai.register_fn("set_color", move |e: INT, r: Dynamic, g: Dynamic, b: Dynamic, a: Dynamic| {
        let c = Vec4::new(num(&r), num(&g), num(&b), num(&a));
        with_world(&s, |w| {
            if let Some(mut sp) = ent(e).and_then(|e| w.get::<&mut Sprite>(e).ok()) {
                sp.color = c;
            }
            if let Some(mut tx) = ent(e).and_then(|e| w.get::<&mut Text>(e).ok()) {
                tx.color = c;
            }
        });
    });
    let s = sh.clone();
    rhai.register_fn("play_anim", move |e: INT, first: INT, frames: INT, fps: Dynamic| {
        let fps = num(&fps);
        with_world(&s, |w| {
            if let Some(mut a) = ent(e).and_then(|e| w.get::<&mut crate::animation::SpriteAnimation>(e).ok()) {
                a.play(first.max(0) as u32, frames.max(1) as u32, fps);
            }
        });
    });
    let s = sh.clone();
    rhai.register_fn("stop_anim", move |e: INT| {
        with_world(&s, |w| {
            if let Some(mut a) = ent(e).and_then(|e| w.get::<&mut crate::animation::SpriteAnimation>(e).ok()) {
                a.playing = false;
            }
        });
    });
    let s = sh.clone();
    rhai.register_fn("set_text", move |e: INT, v: Dynamic| {
        let v = v.to_string();
        with_world(&s, |w| {
            if let Some(mut tx) = ent(e).and_then(|e| w.get::<&mut Text>(e).ok()) {
                tx.content = v;
            }
        });
    });
    let s = sh.clone();
    rhai.register_fn("despawn", move |e: INT| {
        with_world(&s, |w| {
            if let Some(e) = ent(e) {
                let _ = w.despawn(e);
            }
        });
    });
    let s = sh.clone();
    rhai.register_fn("spawn_sprite", move |x: Dynamic, y: Dynamic, wd: Dynamic, ht: Dynamic, r: Dynamic, g: Dynamic, b: Dynamic| {
        let white = s.borrow().white;
        let sprite = Sprite::new(white, Vec2::new(num(&wd), num(&ht))).with_color(Vec4::new(num(&r), num(&g), num(&b), 1.0));
        with_world(&s, |w| id_of(w.spawn((Transform::from_xyz(num(&x), num(&y), 0.0), sprite)))).unwrap_or(-1)
    });
    let s = sh.clone();
    rhai.register_fn("spawn_text", move |x: Dynamic, y: Dynamic, content: Dynamic, size: Dynamic| {
        let text = Text::new(content.to_string(), num(&size));
        with_world(&s, |w| id_of(w.spawn((Transform::from_xyz(num(&x), num(&y), 5.0), text)))).unwrap_or(-1)
    });
    // Duplicate an entity (position, look and text; not its script). Handy for bullets and coins.
    let s = sh.clone();
    rhai.register_fn("clone_entity", move |e: INT| {
        with_world(&s, |w| {
            let e = ent(e)?;
            let mut b = EntityBuilder::new();
            if let Ok(t) = w.get::<&Transform>(e) {
                b.add(*t);
            }
            if let Ok(sp) = w.get::<&Sprite>(e) {
                b.add(*sp);
            }
            if let Ok(tx) = w.get::<&Text>(e) {
                b.add((*tx).clone());
            }
            Some(id_of(w.spawn(b.build())))
        })
        .flatten()
        .unwrap_or(-1)
    });

    // ---- physics ----
    #[cfg(feature = "physics")]
    {
        let s = sh.clone();
        rhai.register_fn("set_velocity", move |e: INT, vx: Dynamic, vy: Dynamic| {
            let (vx, vy) = (num(&vx), num(&vy));
            let (pp, wp) = (s.borrow().physics, s.borrow().world);
            if let (Some(ph), Some(w), Some(e)) = (unsafe { pp.as_mut() }, unsafe { wp.as_ref() }, ent(e)) {
                ph.set_velocity(w, e, Vec2::new(vx, vy));
            }
        });
        let s = sh.clone();
        rhai.register_fn("impulse", move |e: INT, ix: Dynamic, iy: Dynamic| {
            let (ix, iy) = (num(&ix), num(&iy));
            let (pp, wp) = (s.borrow().physics, s.borrow().world);
            if let (Some(ph), Some(w), Some(e)) = (unsafe { pp.as_mut() }, unsafe { wp.as_ref() }, ent(e)) {
                ph.apply_impulse(w, e, Vec2::new(ix, iy));
            }
        });
        let s = sh.clone();
        rhai.register_fn("vx", move |e: INT| {
            let (pp, wp) = (s.borrow().physics, s.borrow().world);
            match (unsafe { pp.as_ref() }, unsafe { wp.as_ref() }, ent(e)) {
                (Some(ph), Some(w), Some(e)) => ph.velocity(w, e).map(|v| v.x).unwrap_or(0.0) as FLOAT,
                _ => 0.0,
            }
        });
        let s = sh.clone();
        rhai.register_fn("vy", move |e: INT| {
            let (pp, wp) = (s.borrow().physics, s.borrow().world);
            match (unsafe { pp.as_ref() }, unsafe { wp.as_ref() }, ent(e)) {
                (Some(ph), Some(w), Some(e)) => ph.velocity(w, e).map(|v| v.y).unwrap_or(0.0) as FLOAT,
                _ => 0.0,
            }
        });
    }

    // ---- 3D ----
    let s = sh.clone();
    rhai.register_fn("z", move |e: INT| with_world(&s, |w| ent(e).and_then(|e| w.get::<&Transform>(e).ok().map(|t| t.translation.z))).flatten().unwrap_or(0.0) as FLOAT);
    let s = sh.clone();
    rhai.register_fn("set_pos3", move |e: INT, x: Dynamic, y: Dynamic, z: Dynamic| {
        let p = Vec3::new(num(&x), num(&y), num(&z));
        with_world(&s, |w| {
            if let Some(mut t) = ent(e).and_then(|e| w.get::<&mut Transform>(e).ok()) {
                t.translation = p;
            }
        });
    });
    let s = sh.clone();
    rhai.register_fn("move_by3", move |e: INT, dx: Dynamic, dy: Dynamic, dz: Dynamic| {
        let d = Vec3::new(num(&dx), num(&dy), num(&dz));
        with_world(&s, |w| {
            if let Some(mut t) = ent(e).and_then(|e| w.get::<&mut Transform>(e).ok()) {
                t.translation += d;
            }
        });
    });
    // Rotation in degrees: x = pitch, y = yaw, z = roll.
    let s = sh.clone();
    rhai.register_fn("set_rotation", move |e: INT, rx: Dynamic, ry: Dynamic, rz: Dynamic| {
        let q = crate::scene::euler_to_quat([num(&rx), num(&ry), num(&rz)]);
        with_world(&s, |w| {
            if let Some(mut t) = ent(e).and_then(|e| w.get::<&mut Transform>(e).ok()) {
                t.rotation = q;
            }
        });
    });
    let s = sh.clone();
    rhai.register_fn("rotate_by", move |e: INT, rx: Dynamic, ry: Dynamic, rz: Dynamic| {
        let q = crate::scene::euler_to_quat([num(&rx), num(&ry), num(&rz)]);
        with_world(&s, |w| {
            if let Some(mut t) = ent(e).and_then(|e| w.get::<&mut Transform>(e).ok()) {
                t.rotation = q * t.rotation;
            }
        });
    });
    let s = sh.clone();
    rhai.register_fn("rot_x", move |e: INT| with_world(&s, |w| ent(e).and_then(|e| w.get::<&Transform>(e).ok().map(|t| crate::scene::quat_to_euler(t.rotation)[0]))).flatten().unwrap_or(0.0) as FLOAT);
    let s = sh.clone();
    rhai.register_fn("rot_y", move |e: INT| with_world(&s, |w| ent(e).and_then(|e| w.get::<&Transform>(e).ok().map(|t| crate::scene::quat_to_euler(t.rotation)[1]))).flatten().unwrap_or(0.0) as FLOAT);
    #[cfg(feature = "physics3d")]
    {
        let s = sh.clone();
        rhai.register_fn("set_velocity3", move |e: INT, vx: Dynamic, vy: Dynamic, vz: Dynamic| {
            let v = Vec3::new(num(&vx), num(&vy), num(&vz));
            let (pp, wp) = (s.borrow().physics3d, s.borrow().world);
            if let (Some(ph), Some(w), Some(e)) = (unsafe { pp.as_mut() }, unsafe { wp.as_ref() }, ent(e)) {
                ph.set_velocity(w, e, v);
            }
        });
        let s = sh.clone();
        rhai.register_fn("impulse3", move |e: INT, ix: Dynamic, iy: Dynamic, iz: Dynamic| {
            let v = Vec3::new(num(&ix), num(&iy), num(&iz));
            let (pp, wp) = (s.borrow().physics3d, s.borrow().world);
            if let (Some(ph), Some(w), Some(e)) = (unsafe { pp.as_mut() }, unsafe { wp.as_ref() }, ent(e)) {
                ph.apply_impulse(w, e, v);
            }
        });
        for (name, axis) in [("vx3", 0usize), ("vy3", 1), ("vz3", 2)] {
            let s = sh.clone();
            rhai.register_fn(name, move |e: INT| {
                let (pp, wp) = (s.borrow().physics3d, s.borrow().world);
                match (unsafe { pp.as_ref() }, unsafe { wp.as_ref() }, ent(e)) {
                    (Some(ph), Some(w), Some(e)) => ph.velocity(w, e).map(|v| v.to_array()[axis]).unwrap_or(0.0) as FLOAT,
                    _ => 0.0,
                }
            });
        }
    }

    // ---- variables, random, flow ----
    let s = sh.clone();
    rhai.register_fn("global", move |k: ImmutableString| s.borrow().globals.get(k.as_str()).cloned().unwrap_or_else(|| Dynamic::from_float(0.0)));
    let s = sh.clone();
    rhai.register_fn("set_global", move |k: ImmutableString, v: Dynamic| {
        s.borrow_mut().globals.insert(k.to_string(), v);
    });
    let s = sh.clone();
    rhai.register_fn("get_var", move |e: INT, k: ImmutableString| s.borrow().vars.get(&(e, k.to_string())).cloned().unwrap_or_else(|| Dynamic::from_float(0.0)));
    let s = sh.clone();
    rhai.register_fn("set_var", move |e: INT, k: ImmutableString, v: Dynamic| {
        s.borrow_mut().vars.insert((e, k.to_string()), v);
    });
    let s = sh.clone();
    rhai.register_fn("random", move || s.borrow_mut().rng.f32() as FLOAT);
    let s = sh.clone();
    rhai.register_fn("random_range", move |a: Dynamic, b: Dynamic| {
        let (a, b) = (num(&a), num(&b));
        s.borrow_mut().rng.range(a, b) as FLOAT
    });
    let s = sh.clone();
    rhai.register_fn("quit", move || s.borrow_mut().quit = true);
    let s = sh.clone();
    rhai.register_fn("change_scene", move |name: ImmutableString| s.borrow_mut().next_scene = Some(name.to_string()));
    let s = sh.clone();
    rhai.register_fn("play_sound", move |path: ImmutableString| s.borrow_mut().sounds.push(SoundCmd::Play { path: path.to_string(), volume: 1.0 }));
    let s = sh.clone();
    rhai.register_fn("play_sound", move |path: ImmutableString, v: Dynamic| {
        s.borrow_mut().sounds.push(SoundCmd::Play { path: path.to_string(), volume: num(&v) })
    });
    let s = sh.clone();
    rhai.register_fn("play_music", move |path: ImmutableString| s.borrow_mut().sounds.push(SoundCmd::Music { path: path.to_string(), volume: 1.0 }));
    let s = sh.clone();
    rhai.register_fn("play_music", move |path: ImmutableString, v: Dynamic| {
        s.borrow_mut().sounds.push(SoundCmd::Music { path: path.to_string(), volume: num(&v) })
    });
    let s = sh.clone();
    rhai.register_fn("stop_music", move || s.borrow_mut().sounds.push(SoundCmd::StopMusic));
    let s = sh.clone();
    rhai.on_print(move |text| s.borrow_mut().log.push(text.to_string()));
    let s = sh.clone();
    rhai.on_debug(move |text, _, _| s.borrow_mut().log.push(text.to_string()));
}

struct Compiled {
    ast: AST,
    has_start: bool,
    has_update: bool,
}

/// Everything a script frame needs from the game.
pub struct FrameCtx<'a> {
    pub world: &'a mut World,
    pub input: &'a Input,
    #[cfg(feature = "physics")]
    pub physics: &'a mut crate::physics::Physics2D,
    #[cfg(feature = "physics3d")]
    pub physics3d: &'a mut crate::physics3d::Physics3D,
    pub dt: f32,
    pub time: f32,
    /// Pointer (mouse or finger) in world coordinates of the active camera.
    pub pointer_world: Vec2,
    /// Size of the game view in world units (at camera zoom 1).
    pub view_size: Vec2,
    pub white: TextureHandle,
}

/// What the scripts asked the game to do.
#[derive(Debug, Default, PartialEq)]
pub struct FrameResult {
    pub quit: bool,
    pub next_scene: Option<String>,
    /// Sound requests of this frame; the runner plays them when audio is available.
    pub sounds: Vec<SoundCmd>,
}

/// A sound request from a script. Paths are relative to the project folder.
#[derive(Debug, Clone, PartialEq)]
pub enum SoundCmd {
    Play { path: String, volume: f32 },
    Music { path: String, volume: f32 },
    StopMusic,
}

/// Compiles script files and runs them every frame.
pub struct ScriptRuntime {
    rhai: rhai::Engine,
    shared: Sh,
    root: PathBuf,
    scripts: HashMap<String, Option<Compiled>>,
    started: HashSet<Entity>,
    failed: HashSet<Entity>,
    ext: crate::extscript::ExtRuntime,
    /// Font for texts that scripts spawn (so Cyrillic works); set by the game runner.
    pub font: Option<crate::font::FontHandle>,
    /// Messages from `print(...)` and script errors, oldest first. Drain it to show a console.
    pub log: Vec<String>,
}

impl ScriptRuntime {
    /// `root` is the project folder; script paths in scenes are relative to it.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let shared = Rc::new(RefCell::new(Shared {
            world: std::ptr::null_mut(),
            input: std::ptr::null(),
            #[cfg(feature = "physics")]
            physics: std::ptr::null_mut(),
            #[cfg(feature = "physics3d")]
            physics3d: std::ptr::null_mut(),
            dt: 0.0,
            time: 0.0,
            pointer: Vec2::ZERO,
            view: Vec2::ZERO,
            white: TextureHandle(0),
            globals: HashMap::new(),
            vars: HashMap::new(),
            rng: Rng::from_time(),
            log: Vec::new(),
            quit: false,
            next_scene: None,
            sounds: Vec::new(),
        }));
        let mut rhai = rhai::Engine::new();
        rhai.set_max_operations(1_000_000); // an endless loop in a script cannot freeze the game
        rhai.set_max_call_levels(64);
        register_api(&mut rhai, &shared);
        let root: PathBuf = root.into();
        let root_for_ext = root.clone();
        Self { rhai, shared, root, scripts: HashMap::new(), started: HashSet::new(), failed: HashSet::new(), ext: crate::extscript::ExtRuntime::new(root_for_ext), font: None, log: Vec::new() }
    }

    /// Forget compiled scripts so edited files are read again, and restart entity state.
    pub fn reload(&mut self) {
        self.scripts.clear();
        self.started.clear();
        self.failed.clear();
        self.ext.shutdown();
        let mut s = self.shared.borrow_mut();
        s.vars.clear();
        s.globals.clear();
    }

    /// Forget which entities were started or failed (their ids are gone after a scene load),
    /// but keep compiled scripts and globals so state survives a scene change.
    pub fn reset_entities(&mut self) {
        self.started.clear();
        self.failed.clear();
        self.ext.reset_entities();
    }

    fn compile(&mut self, path: &str) -> bool {
        if !self.scripts.contains_key(path) {
            let full = self.root.join(path);
            let result = std::fs::read_to_string(&full)
                .map_err(|e| format!("{}: {e}", full.display()))
                .and_then(|src| self.rhai.compile(&src).map_err(|e| format!("{path}: {e}")));
            let entry = match result {
                Ok(ast) => {
                    let names: Vec<String> = ast.iter_functions().map(|f| f.name.to_string()).collect();
                    Some(Compiled { has_start: names.iter().any(|n| n == "start"), has_update: names.iter().any(|n| n == "update"), ast })
                }
                Err(e) => {
                    self.log.push(format!("Ошибка в скрипте {e}"));
                    None
                }
            };
            self.scripts.insert(path.to_owned(), entry);
        }
        self.scripts[path].is_some()
    }

    /// Run `start` (once per entity) and `update` of every scripted entity.
    pub fn run_frame(&mut self, ctx: FrameCtx) -> FrameResult {
        let all_jobs: Vec<(Entity, String)> = ctx.world.query::<&ScriptRef>().iter().map(|(e, s)| (e, s.0.clone())).collect();
        let (ext_jobs, jobs): (Vec<_>, Vec<_>) = all_jobs.into_iter().partition(|(_, p)| self.ext.handles(p));
        {
            let mut s = self.shared.borrow_mut();
            s.world = ctx.world as *mut World;
            s.input = ctx.input as *const Input;
            #[cfg(feature = "physics")]
            {
                s.physics = ctx.physics as *mut _;
            }
            #[cfg(feature = "physics3d")]
            {
                s.physics3d = ctx.physics3d as *mut _;
            }
            s.dt = ctx.dt;
            s.time = ctx.time;
            s.pointer = ctx.pointer_world;
            s.view = ctx.view_size;
            s.white = ctx.white;
            s.quit = false;
            s.next_scene = None;
        }
        let world_ptr = ctx.world as *mut World;

        for (e, path) in jobs {
            // SAFETY: see `with_world`; the pointer was just stored from a live `&mut World`.
            if self.failed.contains(&e) || !unsafe { &*world_ptr }.contains(e) || !self.compile(&path) {
                continue;
            }
            let c = self.scripts[&path].as_ref().unwrap();
            let id = id_of(e);
            let mut scope = Scope::new();
            if c.has_start && self.started.insert(e) {
                if let Err(err) = self.rhai.call_fn::<Dynamic>(&mut scope, &c.ast, "start", (id,)) {
                    self.log.push(format!("Ошибка в {path} (start): {err}"));
                    self.failed.insert(e);
                    continue;
                }
            }
            if c.has_update && unsafe { &*world_ptr }.contains(e) {
                if let Err(err) = self.rhai.call_fn::<Dynamic>(&mut scope, &c.ast, "update", (id, ctx.dt as FLOAT)) {
                    self.log.push(format!("Ошибка в {path} (update): {err}"));
                    self.failed.insert(e);
                }
            }
        }

        let mut ext_result = FrameResult::default();
        self.ext.run(
            ctx.world,
            ctx.input,
            #[cfg(feature = "physics")]
            ctx.physics,
            ctx.dt,
            ctx.time,
            ctx.pointer_world,
            ctx.view_size,
            ctx.white,
            ext_jobs,
            &mut ext_result,
        );
        self.log.append(&mut self.ext.log);
        if let Some(f) = self.font {
            for (_, t) in ctx.world.query_mut::<&mut Text>() {
                if t.font.is_none() {
                    t.font = Some(f);
                }
            }
        }

        let mut s = self.shared.borrow_mut();
        s.world = std::ptr::null_mut();
        s.input = std::ptr::null();
        #[cfg(feature = "physics")]
        {
            s.physics = std::ptr::null_mut();
        }
        #[cfg(feature = "physics3d")]
        {
            s.physics3d = std::ptr::null_mut();
        }
        self.log.append(&mut s.log);
        FrameResult { quit: s.quit || ext_result.quit, next_scene: s.next_scene.take().or(ext_result.next_scene), sounds: std::mem::take(&mut s.sounds) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        dir: PathBuf,
        rt: ScriptRuntime,
        world: World,
        input: Input,
        #[cfg(feature = "physics")]
        physics: crate::physics::Physics2D,
        #[cfg(feature = "physics3d")]
        physics3d: crate::physics3d::Physics3D,
    }

    impl Fixture {
        fn new(name: &str, scripts: &[(&str, &str)]) -> Self {
            let dir = std::env::temp_dir().join(format!("brutal_script_{}_{name}", std::process::id()));
            std::fs::create_dir_all(dir.join("scripts")).unwrap();
            for (f, src) in scripts {
                std::fs::write(dir.join("scripts").join(f), src).unwrap();
            }
            Self {
                rt: ScriptRuntime::new(&dir),
                dir,
                world: World::new(),
                input: Input::default(),
                #[cfg(feature = "physics")]
                physics: crate::physics::Physics2D::default(),
                #[cfg(feature = "physics3d")]
                physics3d: crate::physics3d::Physics3D::default(),
            }
        }
        fn spawn(&mut self, script: &str) -> Entity {
            self.world.spawn((Transform::IDENTITY, Name("Hero".into()), Sprite::new(TextureHandle(0), Vec2::splat(10.0)), ScriptRef(format!("scripts/{script}"))))
        }
        fn frame(&mut self, dt: f32) -> FrameResult {
            self.rt.run_frame(FrameCtx {
                world: &mut self.world,
                input: &self.input,
                #[cfg(feature = "physics")]
                physics: &mut self.physics,
                #[cfg(feature = "physics3d")]
                physics3d: &mut self.physics3d,
                dt,
                time: 0.0,
                pointer_world: Vec2::new(5.0, 6.0),
                view_size: Vec2::new(800.0, 600.0),
                white: TextureHandle(0),
            })
        }
        fn x(&self, e: Entity) -> f32 {
            self.world.get::<&Transform>(e).unwrap().translation.x
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn update_moves_entity_with_dt_and_integer_literals() {
        let mut f = Fixture::new("move", &[("m.rhai", "fn update(e, dt) { move_by(e, 100 * dt, 2); }")]);
        let e = f.spawn("m.rhai");
        f.frame(0.5);
        assert!((f.x(e) - 50.0).abs() < 1e-3);
        assert_eq!(f.world.get::<&Transform>(e).unwrap().translation.y, 2.0);
    }

    #[test]
    fn keyboard_and_pointer_are_visible_to_scripts() {
        let mut f = Fixture::new("input", &[("k.rhai", r#"fn update(e, dt) { if key_down("D") { move_by(e, 10, 0); } if key_pressed("Space") { set_pos(e, pointer_x(), pointer_y()); } }"#)]);
        let e = f.spawn("k.rhai");
        f.frame(0.016);
        assert_eq!(f.x(e), 0.0);
        f.input.set_key(KeyCode::KeyD, true);
        f.frame(0.016);
        assert_eq!(f.x(e), 10.0);
        f.input.set_key(KeyCode::Space, true);
        f.frame(0.016);
        assert_eq!(f.world.get::<&Transform>(e).unwrap().xy(), Vec2::new(5.0, 6.0));
    }

    #[test]
    fn start_runs_once_and_globals_persist() {
        let mut f = Fixture::new("start", &[("s.rhai", r#"fn start(e) { set_global("n", global("n") + 1); } fn update(e, dt) { set_global("frames", global("frames") + 1); }"#)]);
        f.spawn("s.rhai");
        f.spawn("s.rhai");
        f.frame(0.016);
        f.frame(0.016);
        f.frame(0.016);
        let g = f.rt.shared.borrow();
        assert_eq!(g.globals["n"].as_float().unwrap(), 2.0); // two entities, start once each
        assert_eq!(g.globals["frames"].as_float().unwrap(), 6.0);
    }

    #[test]
    fn spawn_find_overlap_despawn() {
        let src = r#"
            fn update(e, dt) {
                let coin = spawn_sprite(0, 0, 10, 10, 1, 1, 0);
                if overlaps(e, coin) { set_global("hit", 1); }
                despawn(coin);
                let me = find("Hero");
                if me == e { set_global("found", 1); }
                set_text(e, 42);
            }"#;
        let mut f = Fixture::new("spawn", &[("p.rhai", src)]);
        let e = f.spawn("p.rhai");
        f.world.insert_one(e, Text::new("", 10.0)).unwrap();
        f.frame(0.016);
        assert_eq!(f.world.len(), 1); // the coin is gone again
        let g = f.rt.shared.borrow();
        assert!(g.globals.contains_key("hit") && g.globals.contains_key("found"));
        drop(g);
        assert_eq!(f.world.get::<&Text>(e).unwrap().content, "42");
    }

    #[test]
    fn errors_are_reported_and_do_not_crash() {
        let mut f = Fixture::new("err", &[("bad.rhai", "fn update(e, dt) { oops_not_a_function(); }"), ("syntax.rhai", "fn update( {")]);
        let a = f.spawn("bad.rhai");
        f.spawn("syntax.rhai");
        f.frame(0.016);
        f.frame(0.016);
        assert!(f.rt.log.iter().any(|l| l.contains("bad.rhai")));
        assert!(f.rt.log.iter().any(|l| l.contains("syntax.rhai")));
        assert_eq!(f.rt.log.iter().filter(|l| l.contains("bad.rhai")).count(), 1, "a failing script is switched off, not spammed");
        assert!(f.world.contains(a));
    }

    #[test]
    fn endless_loop_is_stopped() {
        let mut f = Fixture::new("loop", &[("l.rhai", "fn update(e, dt) { loop { } }")]);
        f.spawn("l.rhai");
        f.frame(0.016); // returns instead of hanging
        assert!(f.rt.log.iter().any(|l| l.contains("l.rhai")));
    }

    #[test]
    fn quit_scene_change_and_print() {
        let mut f = Fixture::new("flow", &[("q.rhai", r#"fn update(e, dt) { print("hi"); change_scene("level2"); quit(); }"#)]);
        f.spawn("q.rhai");
        let r = f.frame(0.016);
        assert_eq!(r, FrameResult { quit: true, next_scene: Some("level2".into()), sounds: vec![] });
        assert!(f.rt.log.contains(&"hi".to_string()));
    }

    #[test]
    fn per_entity_variables_work_from_scripts() {
        let src = "fn update(e, dt) { set_var(e, \"n\", get_var(e, \"n\") + 1.0); set_pos(e, get_var(e, \"n\"), 0.0); }";
        let mut f = Fixture::new("vars", &[("v.rhai", src)]);
        let e = f.spawn("v.rhai");
        for _ in 0..3 {
            f.frame(1.0 / 60.0);
        }
        assert_eq!(f.x(e), 3.0);
    }

    #[test]
    fn scripts_can_move_and_rotate_in_3d() {
        let src = "fn update(e, dt) { set_pos3(e, 1, 2, 3); move_by3(e, 0, 0, 1); set_rotation(e, 0, 90, 0); rotate_by(e, 0, 0, 0); set_var(e, \"z\", z(e)); set_var(e, \"ry\", rot_y(e)); }";
        let mut f = Fixture::new("three", &[("t.rhai", src)]);
        let e = f.spawn("t.rhai");
        f.frame(0.016);
        let t = *f.world.get::<&Transform>(e).unwrap();
        assert_eq!(t.translation, Vec3::new(1.0, 2.0, 4.0));
        assert!((t.rotation * Vec3::NEG_Z - Vec3::NEG_X).length() < 1e-4);
        let g = f.rt.shared.borrow().vars.get(&(id_of(e), "z".to_string())).cloned().unwrap();
        assert_eq!(g.as_float().unwrap(), 4.0);
        let ry = f.rt.shared.borrow().vars.get(&(id_of(e), "ry".to_string())).cloned().unwrap();
        assert!((ry.as_float().unwrap() - 90.0).abs() < 1e-3);
    }

    #[cfg(feature = "physics3d")]
    #[test]
    fn scripts_can_drive_3d_physics() {
        use crate::physics3d::{Body3D, Shape3D};
        let src = "fn update(e, dt) { set_velocity3(e, 0, 0, -5); }";
        let mut f = Fixture::new("phys3", &[("p3.rhai", src)]);
        f.physics3d.gravity = Vec3::ZERO;
        let e = f.spawn("p3.rhai");
        f.world.insert_one(e, Body3D::dynamic(Shape3D::sphere(0.5))).unwrap();
        f.physics3d.step(&mut f.world, 1.0 / 60.0);
        for _ in 0..60 {
            f.frame(1.0 / 60.0);
            f.physics3d.step(&mut f.world, 1.0 / 60.0);
        }
        let z = f.world.get::<&Transform>(e).unwrap().translation.z;
        assert!((z + 5.0).abs() < 0.3, "{z}");
    }

    #[test]
    fn key_names() {
        assert_eq!(key_from_name("a"), Some(KeyCode::KeyA));
        assert_eq!(key_from_name("Space"), Some(KeyCode::Space));
        assert_eq!(key_from_name("LEFT"), Some(KeyCode::ArrowLeft));
        assert_eq!(key_from_name("7"), Some(KeyCode::Digit7));
        assert_eq!(key_from_name("banana"), None);
    }

    #[cfg(feature = "physics")]
    #[test]
    fn play_anim_switches_clip() {
        let mut f = Fixture::new("anim", &[("a.rhai", "fn update(e, dt) { play_anim(e, 4, 3, 9.0); }")]);
        let e = f.spawn("a.rhai");
        f.world.insert_one(e, crate::animation::SpriteAnimation::new(4, 2, 0, 4, 8.0)).unwrap();
        f.frame(0.016);
        let a = f.world.get::<&crate::animation::SpriteAnimation>(e).unwrap();
        assert_eq!((a.first, a.frames, a.fps), (4, 3, 9.0));
    }

    #[test]
    fn sound_requests_are_collected() {
        let mut f = Fixture::new("snd", &[("s.rhai", r#"fn update(e, dt) { play_sound("assets/a.wav"); play_sound("assets/b.wav", 0.5); play_music("assets/m.ogg"); stop_music(); }"#)]);
        f.spawn("s.rhai");
        let r = f.frame(0.016);
        assert_eq!(
            r.sounds,
            vec![
                SoundCmd::Play { path: "assets/a.wav".into(), volume: 1.0 },
                SoundCmd::Play { path: "assets/b.wav".into(), volume: 0.5 },
                SoundCmd::Music { path: "assets/m.ogg".into(), volume: 1.0 },
                SoundCmd::StopMusic,
            ]
        );
        assert!(f.frame(0.016).sounds.len() == 4, "requests repeat every frame the script runs");
    }

    #[test]
    fn spawned_text_gets_the_project_font() {
        let mut f = Fixture::new("font", &[("t.rhai", r#"fn start(e) { spawn_text(0.0, 0.0, "Привет", 20.0); }"#)]);
        f.rt.font = Some(crate::font::FontHandle(3));
        f.spawn("t.rhai");
        f.frame(0.016);
        let fonts: Vec<_> = f.world.query::<&Text>().iter().map(|(_, t)| t.font).collect();
        assert_eq!(fonts, vec![Some(crate::font::FontHandle(3))]);
    }

    #[test]
    fn scripts_can_drive_physics() {
        use crate::physics::{Body2D, Shape2D};
        let mut f = Fixture::new("phys", &[("v.rhai", "fn update(e, dt) { set_velocity(e, 50, 0); }")]);
        let e = f.spawn("v.rhai");
        f.world.insert_one(e, Body2D::dynamic(Shape2D::circle(5.0))).unwrap();
        f.physics.gravity = Vec2::ZERO;
        f.physics.step(&mut f.world, 1.0 / 60.0); // creates the body
        for _ in 0..60 {
            f.frame(1.0 / 60.0);
            f.physics.step(&mut f.world, 1.0 / 60.0);
        }
        assert!((f.x(e) - 50.0).abs() < 3.0, "{}", f.x(e));
    }
}
