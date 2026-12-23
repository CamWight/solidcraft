"""#33834 REAL-USE (18 Dec): Ordinate and Baseline sets on a real part, placed with the tools as an engineer would.

The part: a bearing mounting plate, 160 x 100 x 12, its corner at the origin, with a 50 mm boss 30 high in its middle
(centre 80, 50), a 30 mm bore through, four 9 mm fixing holes 12 in from each corner and two 6 mm dowel holes at
(40, 50) and (120, 50). Symmetric about x = 80, so a section looked at from either side shows the same outline.
The drawing: the top view (base, 1:1) and a full section through the bore along y = 50. Then, with the tools:
  1. Ordinate along the plate, from its bottom-left corner to a fixing hole, both dowels, the bore and the far
     fixing hole: 12, 40, 80, 120, 148, set below the plate by a click (pictures while placing and after);
  2. Ordinate up the plate, from the same corner (picked on the left edge) to three holes: 12, 50, 88, set to the
     left, by Enter;
  3. Baseline on the section, from the bottom-left corner up to the plate's top and the boss's top: 12, 42;
  4. the work while placing: a 5-target set open, the pointer moved 120 times (small and large steps). The sheet
     must not be made again (its generation holds) and no command may run (undo count holds); frame_ms N p50 p95;
  5. Backspace and Esc while placing; undo of each placed set removes the whole set in one step;
  6. a small window.
Isolated profile; the window at 1280x720. Each check prints "CHECK <name>: PASS|FAIL <detail>".
usage: python -I realuse-33834.py <solidcraft.exe> <out dir> <port>
"""
import json, os, secrets, socket, subprocess, sys, time
from pathlib import Path

exe, out, port = sys.argv[1], Path(sys.argv[2]), int(sys.argv[3])
out.mkdir(parents=True, exist_ok=True)
profile = out / f"profile-{int(time.time())}"
env, token = dict(os.environ), secrets.token_hex(32)
for name, sub in [("SOLIDCRAFT_SETTINGS_DIR", "settings"), ("SOLIDCRAFT_RECOVERY_DIR", "recovery"),
                  ("SOLIDCRAFT_CRASH_DIR", "crash"), ("SOLIDCRAFT_CONTROL_DIR", "control")]:
    (profile / sub).mkdir(parents=True, exist_ok=True)
    env[name] = str((profile / sub).resolve())
env["SOLIDCRAFT_CONTROL_TOKEN"] = token
env["SOLIDCRAFT_NO_TELEMETRY"] = "1"  # no usage notice over the pictures
app = subprocess.Popen([exe, "--control", str(port)], env=env, stderr=open(out / "stderr.log", "w", encoding="utf-8"))
print("app pid", app.pid, flush=True)
failed = []


class Conn:
    def __init__(self):
        self.s = None
        for _ in range(120):
            try:
                self.s = socket.create_connection(("127.0.0.1", port), timeout=5)
                break
            except OSError:
                time.sleep(1)
        if self.s is None:
            sys.exit("no control channel")
        self.s.settimeout(300)
        self.r, self.n = self.s.makefile("r", encoding="utf-8"), 0

    def call(self, method, params=None):
        self.n += 1
        msg = {"id": self.n, "method": method, "params": params or {}}
        if self.n == 1:
            msg["token"] = token
        self.s.sendall((json.dumps(msg) + "\n").encode())
        while True:
            reply = json.loads(self.r.readline())
            if reply.get("id") == self.n:
                if "error" in reply:
                    print("ERROR", method, json.dumps(params)[:240], reply["error"], flush=True)
                return reply.get("result")


c = Conn()
call = c.call


def run(command, params):
    return call("engine.execute", {"command": command, "params": params})


def check(name, ok, detail=""):
    print(f"CHECK {name}: {'PASS' if ok else 'FAIL'} {detail}", flush=True)
    if not ok:
        failed.append(name)


def page():
    return (call("ui.inspect", {}) or {}).get("sheet_page") or {}


def settle(limit=90.0):
    start = time.time()
    while time.time() - start < limit:
        p = page()
        if not p.get("working") and not p.get("waiting_views"):
            return True
        time.sleep(0.1)
    return False


def screen_of(x_mm, y_mm):
    state = call("ui.inspect", {}) or {}
    vp, vis = state.get("viewport"), (state.get("sheet_page") or {}).get("visible_mm")
    l, t, w, h = vp  # ui.inspect gives the viewport as [left, top, width, height]
    return [l + (x_mm - vis[0]) / (vis[2] - vis[0]) * w, t + (vis[3] - y_mm) / (vis[3] - vis[1]) * h]


def click_mm(x, y):
    p = screen_of(x, y)
    call("ui.click", {"x": p[0], "y": p[1]})
    time.sleep(0.15)


def move_mm(x, y):
    p = screen_of(x, y)
    call("ui.move", {"x": p[0], "y": p[1]})


def key(name):
    call("ui.key", {"key": name})
    time.sleep(0.2)


def shot(name):
    path = str((out / f"{name}.png").resolve())
    call("ui.screenshot", {"path": path})
    print("SHOT", path, flush=True)


def view_min(view, size):
    """The view's lower-left corner on the sheet: the min of its bounds in the scene, else its place less half the
    part's drawn size (a view sits centred on its part)."""
    scene = run("drawing.scene", {"sheet": "Sheet 1"}) or {}
    for o in scene.get("objects", []):
        if view in (o.get("object"), o.get("id"), str(o.get("object"))):
            b = o.get("bounds_mm") or {}
            if b.get("min"):
                return b["min"]
    place = (run("drawing.view.inspect", {"view": view}) or {}).get("place") or {}
    at = place.get("at")
    return [at[0] - size[0] / 2, at[1] - size[1] / 2] if isinstance(at, list) else None


def dimensions():
    return [d.get("id") for d in ((run("drawing.inspect", {}) or {}).get("dimensions") or [])]


def added(before):
    new = [d for d in dimensions() if d not in before]
    if len(new) != 1:
        return None, new
    read = run("drawing.dimension.inspect", {"dimension": new[0]}) or {}
    return read, new


def texts(read):
    return [m.get("text", "") for m in (read or {}).get("members") or []]


def kind(read):
    return next(iter(((read or {}).get("record") or {}).get("kind") or {}), None)


def revision():
    """The design's revision, which every command moves: from document.inspect, the keys printed once."""
    reply = call("document.inspect", {}) or {}
    if not shown[0]:
        print("document.inspect keys", sorted(reply.keys())[:40], flush=True)
        shown[0] = True
    return reply.get("revision")


shown = [False]


def placed_set(name, want_kind, want_texts, before):
    """The one set the tool just placed: its kind and values, and that one undo takes all of it away (then redo)."""
    read, new = added(before)
    check(f"{name}-one-set", read is not None, f"new dimensions {new}")
    check(f"{name}-kind", kind(read) == want_kind, f"{kind(read)}")
    check(f"{name}-values", texts(read) == want_texts, f"{texts(read)}")
    run("edit.undo", {})
    settle()
    check(f"{name}-one-undo-step", dimensions() == before, f"after one undo: {len(dimensions())} dimensions, before {len(before)}")
    run("edit.redo", {})
    settle()
    return new[0] if read is not None else None


def start(tool):
    call("ui.start", {"command": tool})
    time.sleep(0.5)


try:
    call("ui.resize", {"width": 1280, "height": 720})
    # The part.
    run("solid.box", {"length": 160, "width": 100, "height": 12, "body_name": "Mounting plate"})
    run("solid.cylinder", {"diameter": 50, "height": 30, "base": [80, 50, 12], "axis": "Z", "operation": "join", "targets": ["Mounting plate"]})
    run("solid.cylinder", {"diameter": 30, "height": 60, "base": [80, 50, -5], "axis": "Z", "operation": "cut", "targets": ["Mounting plate"], "name": "Bore"})
    holes = [((12, 12), 4.5), ((148, 12), 4.5), ((12, 88), 4.5), ((148, 88), 4.5), ((40, 50), 3), ((120, 50), 3)]
    for i, ((x, y), r) in enumerate(holes):
        run("solid.cylinder", {"radius": r, "height": 20, "base": [x, y, -4], "axis": "Z", "operation": "cut", "targets": ["Mounting plate"],
                               "name": f"Hole {i + 1}"})
    # The drawing.
    run("drawing.create", {})
    top = (run("drawing.view.base", {"sheet": "Sheet 1", "view": "top", "scale": "1:1", "position_mm": [130, 205]}) or {}).get("view")
    line = {"kind": "full", "points": [[-10.0, 50.0], [170.0, 50.0]], "arrows": "left"}
    section = (run("drawing.view.section", {"parent": top, "line": line}) or {}).get("view")
    check("views", bool(top and section), f"top {top} section {section}")
    check("settled", settle())
    shot("1-drawing")
    tx, ty = view_min(top, (160, 100)) or [50, 155]
    sx, sy = view_min(section, (160, 42)) or [None, None]
    print(f"top view corner ({tx:.1f}, {ty:.1f}); section corner {sx}, {sy}", flush=True)

    # 1. Ordinate along the plate, set by a click below it.
    before = dimensions()
    start("drawing.dimension.ordinate")
    click_mm(tx + 3, ty)                                   # the bottom edge, near its left end: the corner
    for (x, y), r in [holes[0], holes[4], ((80, 50), 15), holes[5], holes[1]]:
        click_mm(tx + x + r, ty + y)                       # each rim: its centre
    move_mm(tx + 80, ty - 15)
    time.sleep(0.5)
    shot("2-ordinate-x-placing")
    click_mm(tx + 80, ty - 15)
    settle()
    shot("3-ordinate-x-placed")
    placed_set("ordinate-x", "ordinate", ["12.00", "40.00", "80.00", "120.00", "148.00"], before)

    # 2. Ordinate up the plate, from the corner picked on the left edge, set by Enter.
    before = dimensions()
    click_mm(tx, ty + 3)
    for (x, y), r in [holes[0], holes[4], holes[2]]:
        click_mm(tx + x + r, ty + y)
    move_mm(tx - 15, ty + 50)
    time.sleep(0.5)
    key("Enter")
    settle()
    shot("4-ordinate-y-placed")
    placed_set("ordinate-y", "ordinate", ["12.00", "50.00", "88.00"], before)
    key("Escape")
    key("Escape")

    # 3. Baseline on the section: the bottom-left corner, then the plate's top and the boss's top on the left.
    if sx is not None:
        before = dimensions()
        start("drawing.dimension.baseline")
        click_mm(sx + 3, sy)
        click_mm(sx, sy + 10.5)                            # the left edge, near its top: (0, 12)
        click_mm(sx + 55, sy + 40.5)                       # the boss's left edge, near its top: (55, 42)
        move_mm(sx - 15, sy + 20)
        time.sleep(0.5)
        shot("5-baseline-section-placing")
        click_mm(sx - 15, sy + 20)
        settle()
        shot("6-baseline-section-placed")
        placed_set("baseline-section", "baseline", ["12.00", "42.00"], before)
        key("Escape")
        key("Escape")
    else:
        check("section-corner", False, "no bounds read for the section view")

    # 4. The work while placing: a 5-target set open, 120 pointer moves, small and large.
    start("drawing.dimension.ordinate")
    click_mm(tx + 3, ty)
    for (x, y), r in [holes[0], holes[4], ((80, 50), 15), holes[5], holes[1]]:
        click_mm(tx + x + r, ty + y)
    settle()
    g0, r0, d0, frames = page().get("generation"), revision(), dimensions(), []
    for k in range(120):
        step = 0.05 if k % 4 else 6.0                       # three moves under the relayout distance, one past it
        move_mm(tx + 20 + (k * step) % 120, ty - 12 - (k % 8))
        state = call("ui.inspect", {}) or {}
        if isinstance(state.get("frame_ms"), (int, float)):
            frames.append(state["frame_ms"])

    def pct(xs, q):
        return sorted(xs)[int(q * (len(xs) - 1))] if xs else float("nan")
    print(f"FRAMES set-placing: frame_ms N {len(frames)} p50 {pct(frames, 0.5):.2f} p95 {pct(frames, 0.95):.2f} max "
          f"{max(frames, default=float('nan')):.2f}", flush=True)
    check("placing-no-sheet-rebuild", page().get("generation") == g0, f"generation {g0} -> {page().get('generation')}")
    check("placing-no-command", revision() == r0 and dimensions() == d0, f"revision {r0} -> {revision()}")

    # 5. Backspace drops the last pick; Esc adds nothing; undo takes a whole set away in one step.
    before = dimensions()
    key("Backspace")
    shot("7-after-backspace")
    key("Escape")
    check("esc-adds-nothing", dimensions() == before and revision() == r0, f"{len(before)} -> {len(dimensions())}")
    key("Escape")
    settle()
    shot("8-all-sets")

    # 6. A small window.
    call("ui.resize", {"width": 900, "height": 600})
    settle()
    shot("9-small-window")
finally:
    print("RESULT", "FAIL " + ",".join(failed) if failed else "PASS", flush=True)
    try:
        app.terminate()
    except Exception:
        pass
sys.exit(1 if failed else 0)
