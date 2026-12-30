// Brutal Engine SDK for Rust. Do not edit: it is rewritten by the engine.
// Your script defines `fn start(e: u64)` and/or `fn update(e: u64, dt: f32)`; the API below is in scope.
// println! prints to the editor console (stdout is the protocol channel).
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, Write};

// ---- tiny JSON (std only) ----
#[derive(Clone, Debug)]
enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    fn get(&self, k: &str) -> &J {
        if let J::Obj(v) = self {
            for (key, val) in v {
                if key == k {
                    return val;
                }
            }
        }
        &J::Null
    }
    fn num(&self) -> f64 {
        if let J::Num(n) = self { *n } else { 0.0 }
    }
    fn boolean(&self) -> bool {
        matches!(self, J::Bool(true))
    }
    fn string(&self) -> String {
        if let J::Str(s) = self { s.clone() } else { String::new() }
    }
    fn arr(&self) -> &[J] {
        if let J::Arr(a) = self { a } else { &[] }
    }
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && (self.s[self.i] as char).is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn val(&mut self) -> J {
        self.ws();
        if self.i >= self.s.len() {
            return J::Null;
        }
        match self.s[self.i] {
            b'{' => {
                self.i += 1;
                let mut v = Vec::new();
                loop {
                    self.ws();
                    if self.i >= self.s.len() { break; }
                    if self.s[self.i] == b'}' { self.i += 1; break; }
                    if self.s[self.i] == b',' { self.i += 1; continue; }
                    let k = self.string();
                    self.ws();
                    if self.i < self.s.len() && self.s[self.i] == b':' { self.i += 1; }
                    let x = self.val();
                    v.push((k, x));
                }
                J::Obj(v)
            }
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                loop {
                    self.ws();
                    if self.i >= self.s.len() { break; }
                    if self.s[self.i] == b']' { self.i += 1; break; }
                    if self.s[self.i] == b',' { self.i += 1; continue; }
                    v.push(self.val());
                }
                J::Arr(v)
            }
            b'"' => J::Str(self.string()),
            b't' => { self.i += 4; J::Bool(true) }
            b'f' => { self.i += 5; J::Bool(false) }
            b'n' => { self.i += 4; J::Null }
            _ => {
                let st = self.i;
                while self.i < self.s.len() && matches!(self.s[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    self.i += 1;
                }
                J::Num(std::str::from_utf8(&self.s[st..self.i]).ok().and_then(|t| t.parse().ok()).unwrap_or(0.0))
            }
        }
    }
    fn string(&mut self) -> String {
        self.i += 1; // opening quote
        let mut out: Vec<u8> = Vec::new();
        while self.i < self.s.len() && self.s[self.i] != b'"' {
            if self.s[self.i] == b'\\' {
                self.i += 1;
                match self.s.get(self.i).copied().unwrap_or(b'"') {
                    b'n' => out.push(b'\n'),
                    b't' => out.push(b'\t'),
                    b'r' => out.push(b'\r'),
                    b'u' => {
                        let h = std::str::from_utf8(&self.s[self.i + 1..(self.i + 5).min(self.s.len())]).unwrap_or("0");
                        let c = u32::from_str_radix(h, 16).ok().and_then(char::from_u32).unwrap_or('?');
                        let mut b = [0u8; 4];
                        out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
                        self.i += 4;
                    }
                    c => out.push(c),
                }
            } else {
                out.push(self.s[self.i]);
            }
            self.i += 1;
        }
        self.i += 1; // closing quote
        String::from_utf8_lossy(&out).into_owned()
    }
}

fn esc(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push(' '),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn fl(v: f32) -> String {
    if v.is_finite() { format!("{v}") } else { "0".into() }
}

// ---- game state ----
#[derive(Clone, Default)]
struct Ent {
    name: String,
    x: f32,
    y: f32,
    angle: f32,
    w: Option<f32>,
    h: Option<f32>,
    vx: f32,
    vy: f32,
}

#[derive(Default)]
struct State {
    dt: f32,
    time: f32,
    screen: (f32, f32),
    pointer: (f32, f32, bool, bool),
    down: Vec<String>,
    pressed: Vec<String>,
    ents: HashMap<u64, Ent>,
    cmds: Vec<String>,
}

thread_local! {
    static S: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    S.with(|s| f(&mut s.borrow_mut()))
}
fn ent<R: Default>(e: u64, f: impl FnOnce(&Ent) -> R) -> R {
    with(|s| s.ents.get(&e).map(f).unwrap_or_default())
}
fn cmd(s: String) {
    with(|st| st.cmds.push(s));
}

pub fn dt() -> f32 { with(|s| s.dt) }
pub fn time() -> f32 { with(|s| s.time) }
pub fn screen_w() -> f32 { with(|s| s.screen.0) }
pub fn screen_h() -> f32 { with(|s| s.screen.1) }
pub fn key_down(name: &str) -> bool { let n = name.to_lowercase(); with(|s| s.down.contains(&n)) }
pub fn key_pressed(name: &str) -> bool { let n = name.to_lowercase(); with(|s| s.pressed.contains(&n)) }
pub fn pointer_x() -> f32 { with(|s| s.pointer.0) }
pub fn pointer_y() -> f32 { with(|s| s.pointer.1) }
pub fn pointer_down() -> bool { with(|s| s.pointer.2) }
pub fn pointer_pressed() -> bool { with(|s| s.pointer.3) }

pub fn find(name: &str) -> Option<u64> {
    with(|s| s.ents.iter().find(|(_, d)| d.name == name).map(|(i, _)| *i))
}
pub fn exists(e: u64) -> bool { with(|s| s.ents.contains_key(&e)) }
pub fn x(e: u64) -> f32 { ent(e, |d| d.x) }
pub fn y(e: u64) -> f32 { ent(e, |d| d.y) }
pub fn angle(e: u64) -> f32 { ent(e, |d| d.angle) }
pub fn vx(e: u64) -> f32 { ent(e, |d| d.vx) }
pub fn vy(e: u64) -> f32 { ent(e, |d| d.vy) }

pub fn overlaps(a: u64, b: u64) -> bool {
    with(|s| match (s.ents.get(&a), s.ents.get(&b)) {
        (Some(p), Some(q)) => match (p.w, p.h, q.w, q.h) {
            (Some(pw), Some(ph), Some(qw), Some(qh)) => (p.x - q.x).abs() * 2.0 <= pw + qw && (p.y - q.y).abs() * 2.0 <= ph + qh,
            _ => false,
        },
        _ => false,
    })
}

pub fn set_pos(e: u64, px: f32, py: f32) {
    with(|s| if let Some(d) = s.ents.get_mut(&e) { d.x = px; d.y = py; });
    cmd(format!(r#"{{"op":"set_pos","e":{e},"x":{},"y":{}}}"#, fl(px), fl(py)));
}
pub fn move_by(e: u64, dx: f32, dy: f32) {
    with(|s| if let Some(d) = s.ents.get_mut(&e) { d.x += dx; d.y += dy; });
    cmd(format!(r#"{{"op":"move_by","e":{e},"x":{},"y":{}}}"#, fl(dx), fl(dy)));
}
pub fn set_angle(e: u64, deg: f32) {
    with(|s| if let Some(d) = s.ents.get_mut(&e) { d.angle = deg; });
    cmd(format!(r#"{{"op":"set_angle","e":{e},"a":{}}}"#, fl(deg)));
}
pub fn set_scale(e: u64, sx: f32, sy: f32) {
    cmd(format!(r#"{{"op":"set_scale","e":{e},"x":{},"y":{}}}"#, fl(sx), fl(sy)));
}
pub fn set_color(e: u64, r: f32, g: f32, b: f32, a: f32) {
    cmd(format!(r#"{{"op":"set_color","e":{e},"c":[{},{},{},{}]}}"#, fl(r), fl(g), fl(b), fl(a)));
}
pub fn set_text(e: u64, text: &str) {
    cmd(format!(r#"{{"op":"set_text","e":{e},"text":{}}}"#, esc(text)));
}
pub fn despawn(e: u64) {
    with(|s| { s.ents.remove(&e); });
    cmd(format!(r#"{{"op":"despawn","e":{e}}}"#));
}
/// Spawning is asynchronous: the new object exists from the next frame and has no id here.
pub fn spawn_sprite(px: f32, py: f32, w: f32, h: f32, r: f32, g: f32, b: f32) {
    cmd(format!(r#"{{"op":"spawn_sprite","x":{},"y":{},"w":{},"h":{},"c":[{},{},{},1]}}"#, fl(px), fl(py), fl(w), fl(h), fl(r), fl(g), fl(b)));
}
pub fn spawn_text(px: f32, py: f32, text: &str, size: f32) {
    cmd(format!(r#"{{"op":"spawn_text","x":{},"y":{},"text":{},"size":{}}}"#, fl(px), fl(py), esc(text), fl(size)));
}
pub fn set_velocity(e: u64, nvx: f32, nvy: f32) {
    with(|s| if let Some(d) = s.ents.get_mut(&e) { d.vx = nvx; d.vy = nvy; });
    cmd(format!(r#"{{"op":"set_velocity","e":{e},"x":{},"y":{}}}"#, fl(nvx), fl(nvy)));
}
pub fn impulse(e: u64, ix: f32, iy: f32) {
    cmd(format!(r#"{{"op":"impulse","e":{e},"x":{},"y":{}}}"#, fl(ix), fl(iy)));
}
pub fn change_scene(name: &str) {
    cmd(format!(r#"{{"op":"change_scene","name":{}}}"#, esc(name)));
}
pub fn quit_game() {
    cmd(r#"{"op":"quit"}"#.to_string());
}

fn load(req: &J) -> (Vec<u64>, Vec<u64>) {
    with(|s| {
        s.dt = req.get("dt").num() as f32;
        s.time = req.get("time").num() as f32;
        let sc = req.get("screen").arr();
        s.screen = (sc.first().map(J::num).unwrap_or(0.0) as f32, sc.get(1).map(J::num).unwrap_or(0.0) as f32);
        let p = req.get("pointer");
        s.pointer = (p.get("x").num() as f32, p.get("y").num() as f32, p.get("down").boolean(), p.get("pressed").boolean());
        s.down = req.get("keys_down").arr().iter().map(J::string).collect();
        s.pressed = req.get("keys_pressed").arr().iter().map(J::string).collect();
        s.ents.clear();
        for d in req.get("entities").arr() {
            let opt = |k: &str| if let J::Num(n) = d.get(k) { Some(*n as f32) } else { None };
            s.ents.insert(
                d.get("id").num() as u64,
                Ent {
                    name: d.get("name").string(),
                    x: d.get("x").num() as f32,
                    y: d.get("y").num() as f32,
                    angle: d.get("angle").num() as f32,
                    w: opt("w"),
                    h: opt("h"),
                    vx: d.get("vx").num() as f32,
                    vy: d.get("vy").num() as f32,
                },
            );
        }
        s.cmds.clear();
    });
    let ids = |k: &str| req.get(k).arr().iter().map(|j| j.num() as u64).collect::<Vec<_>>();
    (ids("new"), ids("run"))
}

fn guarded(e: u64, what: &str, f: impl FnOnce(), errors: &mut Vec<String>) -> bool {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(()) => true,
        Err(_) => {
            errors.push(format!(r#"{{"e":{e},"msg":{}}}"#, esc(&format!("{what}: паника (подробности выше)"))));
            false
        }
    }
}

fn main() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let req = P { s: line.as_bytes(), i: 0 }.val();
        let (new, run) = load(&req);
        let dt = with(|s| s.dt);
        let mut errors = Vec::new();
        let mut bad = Vec::new();
        for e in new {
            if !guarded(e, "start", || call_start(e), &mut errors) {
                bad.push(e);
            }
        }
        for e in run {
            if !bad.contains(&e) {
                guarded(e, "update", || call_update(e, dt), &mut errors);
            }
        }
        let cmds = with(|s| std::mem::take(&mut s.cmds));
        let _ = writeln!(out, r#"{{"cmds":[{}],"errors":[{}]}}"#, cmds.join(","), errors.join(","));
        let _ = out.flush();
    }
}
