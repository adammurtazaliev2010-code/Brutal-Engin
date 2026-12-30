# Brutal Engine SDK for Python. Do not edit: it is rewritten by the engine.
# Your script defines start(e) and update(e, dt); every API function is available as a global.
import sys, os, json

_out = os.fdopen(os.dup(1), "w", encoding="utf-8")
sys.stdout = sys.stderr  # print() goes to the editor console, stdout is the protocol channel

_state = {}
_ents = {}
_cmds = []


def _cmd(op, **kw):
    kw["op"] = op
    _cmds.append(kw)


def _ent(e):
    return _ents.get(e)


def dt(): return _state.get("dt", 0.0)
def time(): return _state.get("time", 0.0)
def screen_w(): return _state["screen"][0]
def screen_h(): return _state["screen"][1]
def key_down(name): return name.lower() in _state.get("keys_down", [])
def key_pressed(name): return name.lower() in _state.get("keys_pressed", [])
def pointer_x(): return _state["pointer"]["x"]
def pointer_y(): return _state["pointer"]["y"]
def pointer_down(): return _state["pointer"]["down"]
def pointer_pressed(): return _state["pointer"]["pressed"]


def find(name):
    for i, d in _ents.items():
        if d.get("name") == name:
            return i
    return -1


def exists(e): return e in _ents
def x(e): return _ent(e)["x"] if _ent(e) else 0.0
def y(e): return _ent(e)["y"] if _ent(e) else 0.0
def angle(e): return _ent(e)["angle"] if _ent(e) else 0.0
def vx(e): return _ent(e).get("vx", 0.0) if _ent(e) else 0.0
def vy(e): return _ent(e).get("vy", 0.0) if _ent(e) else 0.0


def overlaps(a, b):
    A, B = _ent(a), _ent(b)
    if not A or not B or "w" not in A or "w" not in B:
        return False
    return abs(A["x"] - B["x"]) * 2 <= A["w"] + B["w"] and abs(A["y"] - B["y"]) * 2 <= A["h"] + B["h"]


def set_pos(e, px, py):
    d = _ent(e)
    if d:
        d["x"], d["y"] = float(px), float(py)
    _cmd("set_pos", e=e, x=float(px), y=float(py))


def move_by(e, dx, dy):
    d = _ent(e)
    if d:
        d["x"] += float(dx)
        d["y"] += float(dy)
    _cmd("move_by", e=e, x=float(dx), y=float(dy))


def set_angle(e, deg):
    d = _ent(e)
    if d:
        d["angle"] = float(deg)
    _cmd("set_angle", e=e, a=float(deg))


def set_scale(e, sx, sy): _cmd("set_scale", e=e, x=float(sx), y=float(sy))
def set_color(e, r, g, b, a=1.0): _cmd("set_color", e=e, c=[float(r), float(g), float(b), float(a)])
def set_text(e, text): _cmd("set_text", e=e, text=str(text))
def despawn(e):
    _ents.pop(e, None)
    _cmd("despawn", e=e)


# Spawning is asynchronous: the new object exists from the next frame and has no id here.
def spawn_sprite(px, py, w, h, r, g, b): _cmd("spawn_sprite", x=float(px), y=float(py), w=float(w), h=float(h), c=[float(r), float(g), float(b), 1.0])
def spawn_text(px, py, text, size): _cmd("spawn_text", x=float(px), y=float(py), text=str(text), size=float(size))


def set_velocity(e, vx_, vy_):
    d = _ent(e)
    if d:
        d["vx"], d["vy"] = float(vx_), float(vy_)
    _cmd("set_velocity", e=e, x=float(vx_), y=float(vy_))


def impulse(e, ix, iy): _cmd("impulse", e=e, x=float(ix), y=float(iy))
def change_scene(name): _cmd("change_scene", name=str(name))
def quit_game(): _cmd("quit")


_API = {k: v for k, v in list(globals().items()) if callable(v) and not k.startswith("_")}
_API["quit"] = quit_game


def _main():
    ns = dict(_API)
    path = sys.argv[1]
    with open(path, encoding="utf-8") as f:
        src = f.read()
    exec(compile(src, path, "exec"), ns)
    start, update = ns.get("start"), ns.get("update")
    for line in sys.stdin:
        req = json.loads(line)
        _state.clear()
        _state.update(req)
        _ents.clear()
        for d in req["entities"]:
            _ents[d["id"]] = d
        del _cmds[:]
        errors = []
        for e in req["new"]:
            if start:
                try:
                    start(e)
                except Exception as ex:
                    errors.append({"e": e, "msg": "start: %r" % (ex,)})
        bad = {er["e"] for er in errors}
        for e in req["run"]:
            if update and e not in bad:
                try:
                    update(e, req["dt"])
                except Exception as ex:
                    errors.append({"e": e, "msg": "update: %r" % (ex,)})
        _out.write(json.dumps({"cmds": _cmds, "errors": errors}) + "\n")
        _out.flush()


_main()
