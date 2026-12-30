// Brutal Engine SDK for JavaScript (Node.js). Do not edit: it is rewritten by the engine.
// Your script defines start(e) and update(e, dt); every API function is available as a global.
const fs = require("fs");
const vm = require("vm");
const readline = require("readline");

const out = (s) => process.stdout.write(s);
console.log = (...a) => console.error(...a); // console goes to the editor console, stdout is the protocol channel

let state = {};
let ents = new Map();
let cmds = [];
const cmd = (op, o) => cmds.push(Object.assign({ op }, o));
const ent = (e) => ents.get(e);
const f = Number;

const api = {
  dt: () => state.dt || 0,
  time: () => state.time || 0,
  screen_w: () => state.screen[0],
  screen_h: () => state.screen[1],
  key_down: (n) => (state.keys_down || []).includes(String(n).toLowerCase()),
  key_pressed: (n) => (state.keys_pressed || []).includes(String(n).toLowerCase()),
  pointer_x: () => state.pointer.x,
  pointer_y: () => state.pointer.y,
  pointer_down: () => state.pointer.down,
  pointer_pressed: () => state.pointer.pressed,
  find: (name) => { for (const [i, d] of ents) if (d.name === name) return i; return -1; },
  exists: (e) => ents.has(e),
  x: (e) => (ent(e) ? ent(e).x : 0),
  y: (e) => (ent(e) ? ent(e).y : 0),
  angle: (e) => (ent(e) ? ent(e).angle : 0),
  vx: (e) => (ent(e) ? ent(e).vx || 0 : 0),
  vy: (e) => (ent(e) ? ent(e).vy || 0 : 0),
  overlaps: (a, b) => {
    const A = ent(a), B = ent(b);
    if (!A || !B || A.w === undefined || B.w === undefined) return false;
    return Math.abs(A.x - B.x) * 2 <= A.w + B.w && Math.abs(A.y - B.y) * 2 <= A.h + B.h;
  },
  set_pos: (e, x, y) => { const d = ent(e); if (d) { d.x = f(x); d.y = f(y); } cmd("set_pos", { e, x: f(x), y: f(y) }); },
  move_by: (e, dx, dy) => { const d = ent(e); if (d) { d.x += f(dx); d.y += f(dy); } cmd("move_by", { e, x: f(dx), y: f(dy) }); },
  set_angle: (e, a) => { const d = ent(e); if (d) d.angle = f(a); cmd("set_angle", { e, a: f(a) }); },
  set_scale: (e, x, y) => cmd("set_scale", { e, x: f(x), y: f(y) }),
  set_color: (e, r, g, b, a = 1) => cmd("set_color", { e, c: [f(r), f(g), f(b), f(a)] }),
  set_text: (e, t) => cmd("set_text", { e, text: String(t) }),
  despawn: (e) => { ents.delete(e); cmd("despawn", { e }); },
  // Spawning is asynchronous: the new object exists from the next frame and has no id here.
  spawn_sprite: (x, y, w, h, r, g, b) => cmd("spawn_sprite", { x: f(x), y: f(y), w: f(w), h: f(h), c: [f(r), f(g), f(b), 1] }),
  spawn_text: (x, y, t, size) => cmd("spawn_text", { x: f(x), y: f(y), text: String(t), size: f(size) }),
  set_velocity: (e, x, y) => { const d = ent(e); if (d) { d.vx = f(x); d.vy = f(y); } cmd("set_velocity", { e, x: f(x), y: f(y) }); },
  impulse: (e, x, y) => cmd("impulse", { e, x: f(x), y: f(y) }),
  change_scene: (name) => cmd("change_scene", { name: String(name) }),
  quit_game: () => cmd("quit", {}),
};
Object.assign(globalThis, api);

const path = process.argv[2];
vm.runInThisContext(fs.readFileSync(path, "utf8"), { filename: path });
const start = typeof globalThis.start === "function" ? globalThis.start : null;
const update = typeof globalThis.update === "function" ? globalThis.update : null;

readline.createInterface({ input: process.stdin }).on("line", (line) => {
  state = JSON.parse(line);
  ents = new Map(state.entities.map((d) => [d.id, d]));
  cmds = [];
  const errors = [];
  const bad = new Set();
  for (const e of state.new) {
    if (!start) break;
    try { start(e); } catch (ex) { errors.push({ e, msg: "start: " + ex }); bad.add(e); }
  }
  for (const e of state.run) {
    if (!update || bad.has(e)) continue;
    try { update(e, state.dt); } catch (ex) { errors.push({ e, msg: "update: " + ex }); }
  }
  out(JSON.stringify({ cmds, errors }) + "\n");
});
