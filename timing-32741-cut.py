"""#32741 (21 Dec): frame time of a section's cutting-line drag on a large assembly drawing, with x15's harness
(timing-x15-1218.py, #32724): the design opened, the standard views placed, a section through the base view, then
the section selected and its line dragged 120 steps (one a frame) by its middle and by one end's grip, after a
no-drag floor of 120 pointer moves. frame_ms is the app's own update time per frame (ui.inspect); median and p95;
the sheet's generation counts rebuilds.
usage: python -I timing-32741-cut.py <solidcraft.exe> <tag> <out dir> <port> <design>
"""
import json, math, os, secrets, socket, statistics, subprocess, sys, time
from pathlib import Path
exe, tag, out, port = sys.argv[1], sys.argv[2], Path(sys.argv[3]), int(sys.argv[4])
model = sys.argv[5]
out.mkdir(parents=True, exist_ok=True)
profile = out / f"profile-{tag}-{int(time.time())}"
env = dict(os.environ)
token = secrets.token_hex(32)
for name, sub in [("SOLIDCRAFT_SETTINGS_DIR", "settings"), ("SOLIDCRAFT_RECOVERY_DIR", "recovery"),
                  ("SOLIDCRAFT_CRASH_DIR", "crash"), ("SOLIDCRAFT_CONTROL_DIR", "control")]:
    (profile / sub).mkdir(parents=True, exist_ok=True)
    env[name] = str((profile / sub).resolve())
env["SOLIDCRAFT_CONTROL_TOKEN"] = token
env["SOLIDCRAFT_NO_TELEMETRY"] = "1"  # no usage notice over the pictures
# A probe build sets the zoom written to this file (capshot), then removes it.
zoom_file = (out / f"{tag}-zoom.txt").resolve()
env["SOLIDCRAFT_PROBE_ZOOM_FILE"] = str(zoom_file)
# Probe 11 tags each frame's stage line with the phase written to this file (the app reads it, then removes it).
phase_file = (out / f"{tag}-phase.txt").resolve()
env["SOLIDCRAFT_PROBE_PHASE_FILE"] = str(phase_file)


def phase(name):
    phase_file.write_text(name)
    time.sleep(0.3)
    print("PHASE", name, flush=True)
probe_log = open(out / f"{tag}-stderr.log", "w", encoding="utf-8")
app = subprocess.Popen([exe, "--control", str(port)], env=env, stderr=probe_log)
print("app pid", app.pid, flush=True)

sock = None
for _ in range(120):
    try:
        sock = socket.create_connection(("127.0.0.1", port), timeout=5)
        break
    except OSError:
        time.sleep(1)
if sock is None:
    sys.exit("no control channel")
sock.settimeout(300)
reader = sock.makefile("r", encoding="utf-8")
next_id = [0]


def call(method, params=None):
    next_id[0] += 1
    msg = {"id": next_id[0], "method": method, "params": params or {}}
    if next_id[0] == 1:
        msg["token"] = token
    sock.sendall((json.dumps(msg) + "\n").encode())
    while True:
        reply = json.loads(reader.readline())
        if reply.get("id") == next_id[0]:
            if "error" in reply:
                print("ERROR", method, json.dumps(params)[:200], reply["error"], flush=True)
            return reply.get("result")


def raw(method, params):
    next_id[0] += 1
    me = next_id[0]
    sock.sendall((json.dumps({"id": me, "method": method, "params": params}) + "\n").encode())
    while True:
        reply = json.loads(reader.readline())
        if reply.get("id") == me:
            return reply


def run(command, params):
    # A control call answers `timeout` while a long command still runs (opening the rover does): wait for its reply.
    if next_id[0] == 0:
        call("ui.inspect", {})
    reply = raw("engine.execute", {"command": command, "params": params})
    if "still running in the app" in str(reply.get("error", "")):
        t = time.perf_counter()
        while time.perf_counter() - t < 1800:
            p = raw("control.pending", {}).get("result") or {}
            if p.get("done") or p.get("lost") or p.get("pending") is None:
                print(f"LONG {command}: {time.perf_counter() - t:.0f} s more", flush=True)
                reply = p.get("reply") or p
                break
            time.sleep(1)
    if "error" in reply:
        print("ERROR", command, json.dumps(params)[:200], reply["error"], flush=True)
    return reply.get("result")


def shot(name):
    path = (out / f"{tag}-{name}.png").resolve()
    call("ui.screenshot", {"path": str(path)})
    print("shot", path, flush=True)


def page():
    state = call("ui.inspect", {}) or {}
    return state, state.get("sheet_page") or {}


def generation():
    return page()[1].get("generation")


def settle(limit=60):
    # Until the sheet says it is not working and its generation holds still for half a second.
    t0, last, still = time.perf_counter(), None, 0
    while time.perf_counter() - t0 < limit:
        _, p = page()
        g = p.get("generation")
        still = still + 1 if (g == last and not p.get("working") and not p.get("waiting_views")) else 0
        if still >= 5:
            return time.perf_counter() - t0
        last = g
        time.sleep(0.1)
    return None


def idle(label, n=25):
    times, g0 = [], generation()
    for _ in range(n):
        f = (call("ui.inspect", {}) or {}).get("frame_ms")
        if isinstance(f, (int, float)):
            times.append(f)
        time.sleep(0.12)
    g1 = generation()
    med = statistics.median(times) if times else float("nan")
    print(f"IDLE {label}: frame_ms median {med:.1f} max {max(times, default=float('nan')):.1f} (n {len(times)}); generation {g0} -> {g1} in ~{n * 0.12:.0f} s", flush=True)


def objects():
    scene = run("drawing.scene", {"sheet": "Sheet 1"}) or {}
    return scene.get("objects", [])


def screen_of(obj):
    # Paper mm to screen points through the sheet page's visible window; checked by hovering, y up then y down.
    state, p = page()
    vp, vis = state.get("viewport"), p.get("visible_mm")
    if not vp or not vis:
        print("no viewport or visible_mm", json.dumps(vp), json.dumps(vis), flush=True)
        return None
    # Where the object is now: a move since it was placed leaves the caller's copy stale.
    obj = next((o for o in objects() if o["object"] == obj["object"]), obj)
    b = obj["bounds_mm"]
    mx, my = (b["min"][0] + b["max"][0]) / 2, (b["min"][1] + b["max"][1]) / 2
    if obj.get("kind") in ("parts_list", "revision_table"):
        # Near the top of a table: a long list runs off the sheet, and its middle can be off screen.
        my = b["max"][1] - min(3.0, (b["max"][1] - b["min"][1]) / 2)
    l, t, w, h = vp
    x = l + (mx - vis[0]) / (vis[2] - vis[0]) * w
    for y in (t + (vis[3] - my) / (vis[3] - vis[1]) * h, t + (my - vis[1]) / (vis[3] - vis[1]) * h):
        call("ui.move", {"x": x, "y": y})
        time.sleep(0.3)
        hover = page()[1].get("hover") or {}
        if hover.get("object") == obj["object"]:
            return x, y
    print(f"hover never found {obj['kind']} {obj['object']} (last hover {json.dumps(page()[1].get('hover'))})", flush=True)
    return None

def floor_row(x, y):
    """The frame with nothing dragged: 120 frames of the pointer moving one point to and fro where the drag will start,
    so the drag's own cost is its frame less this one (the window, the sheet's still paint, hover)."""
    frames, g0 = [], generation()
    for k in range(120):
        call("ui.move", {"x": x + (k % 2), "y": y})
        f = (call("ui.inspect", {}) or {}).get("frame_ms")
        if isinstance(f, (int, float)):
            frames.append(f)
        time.sleep(0.008)
    med = statistics.median(frames) if frames else float("nan")
    p95 = sorted(frames)[int(0.95 * (len(frames) - 1))] if frames else float("nan")
    print(f"FLOOR no drag, the pointer moving: frame_ms median {med:.1f} p95 {p95:.1f} max {max(frames, default=float('nan')):.1f} "
          f"(n {len(frames)}); generation {g0} -> {generation()}", flush=True)


def frames_while(label, fn, settle_s=1.0):
    """Sample frame_ms and the generation while `fn` (a queued ui.drag) plays out, until 3 s and 1 s still."""
    g0, t0 = generation(), time.perf_counter()
    fn()
    frames, last, since = [], None, time.perf_counter()
    while time.perf_counter() - t0 < 60:
        state = call("ui.inspect", {}) or {}
        f = state.get("frame_ms")
        if isinstance(f, (int, float)):
            frames.append(f)
        g = (state.get("sheet_page") or {}).get("generation")
        if g != last or (state.get("sheet_page") or {}).get("working"):
            last, since = g, time.perf_counter()
        if time.perf_counter() - t0 > 3 and time.perf_counter() - since > settle_s:
            break
        time.sleep(0.008)
    s = sorted(frames)
    med = statistics.median(s) if s else float("nan")
    p95 = s[int(0.95 * (len(s) - 1))] if s else float("nan")
    print(f"TIME {label}: frame_ms median {med:.1f} p95 {p95:.1f} max {max(s, default=float('nan')):.1f} (n {len(s)}); "
          f"generation {g0} -> {generation()}; {time.perf_counter() - t0:.2f} s", flush=True)


def handle(name):
    at = call("ui.at", {"handle": name})
    if isinstance(at, dict):
        at = at.get("point") or at.get("at") or [at.get("x"), at.get("y")]
    return at if isinstance(at, list) and None not in at else None


def view_centre_on_screen(number):
    obj = next((o for o in objects() if o.get("object") == number), None)
    return screen_of(obj) if obj else None


try:
    call("ui.resize", {"width": 1280, "height": 720})
    copy = (out / f"{tag}-model.solidcraft").resolve()
    copy.write_bytes(Path(model).read_bytes())
    print("open", json.dumps(run("doc.open", {"path": str(copy)}))[:120], flush=True)
    print("drawing", json.dumps(run("drawing.create", {}))[:160], flush=True)
    views = run("drawing.view.standard", {"sheet": "Sheet 1"}) or {}
    print("views", json.dumps(views)[:400], flush=True)
    call("ui.workspace", {"workspace": "drawing"})
    call("ui.set", {"showTimeline": False})
    time.sleep(45)
    print("settled", settle(120), flush=True)
    # drawing.view.standard answers {view: the base (front) view, top, right, iso, sheet, scale}.
    vlist = [views.get("view")] if isinstance(views, dict) and views.get("view") else (views.get("views") if isinstance(views, dict) else views)
    base = None
    for v in vlist or []:
        base = v.get("view") or v.get("id") if isinstance(v, dict) else v
        if base:
            break
    insp = run("drawing.view.inspect", {"view": base}) or {}
    print("base inspect", json.dumps(insp)[:700], flush=True)
    # A horizontal full section through the model's middle in the view's plane: from the inspect's box when it has
    # one, else through the origin, past the model both ways.
    box = insp.get("model_box") or insp.get("box_mm") or insp.get("bounds_mm") or {}
    if box.get("min") and box.get("max"):
        (x0, y0), (x1, y1) = box["min"][:2], box["max"][:2]
        line = {"kind": "full", "points": [[x0 - 10, (y0 + y1) / 2], [x1 + 10, (y0 + y1) / 2]], "arrows": "left"}
    else:
        line = None
    # Without a box, lines past the model both ways until one crosses the view: vertical through x = 0 (the
    # rover is symmetric about it), then horizontal at a few heights.
    tries = [line] if line else []
    tries += [{"kind": "full", "points": [[0.0, -3000.0], [0.0, 3000.0]], "arrows": "left"}]
    tries += [{"kind": "full", "points": [[-3000.0, y], [3000.0, y]], "arrows": "left"} for y in (200.0, 400.0, 100.0, 600.0, 0.0)]
    sec = {}
    for line in tries:
        sec = run("drawing.view.section", {"parent": base, "line": line}) or {}
        if sec.get("view"):
            print("section line", json.dumps(line["points"]), flush=True)
            break
    print("section", json.dumps(sec)[:300], flush=True)
    section = sec.get("view")
    time.sleep(20)
    print("settled", settle(180), flush=True)
    shot("1-sheet")
    # Selected by a click on its cutting line, as a person selects it (a click on the section view shows no grips,
    # 21 Dec timing-1221d). The line's paper place isn't read anywhere (drawing.scene has no cutting lines, #34900),
    # so clicks go across the base view's middle, across the line's way, until its grips show; the first that shows
    # them stops the scan (a second click on a selected line would toggle it off).
    vertical = abs(line["points"][0][0] - line["points"][1][0]) < abs(line["points"][0][1] - line["points"][1][1])
    # The base view's paper bounds, as its inspect gives them (the scene's object ids didn't match, 1221f).
    bb = insp.get("boundary_mm") or {}
    bobj = {"bounds_mm": bb} if bb.get("min") and bb.get("max") else None
    print("base view bounds", json.dumps(bb), flush=True)
    state, p = page()
    vp, vis = state.get("viewport"), p.get("visible_mm")
    picked = None
    if bobj and vp and vis:
        b = bobj["bounds_mm"]
        l, t, w, h = vp
        sx = lambda mx: l + (mx - vis[0]) / (vis[2] - vis[0]) * w
        sy = lambda my: t + (vis[3] - my) / (vis[3] - vis[1]) * h
        x0, x1, y0, y1 = sx(b["min"][0]), sx(b["max"][0]), sy(b["max"][1]), sy(b["min"][1])
        cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
        span = [(x, cy) for x in range(int(x0), int(x1), 3)] if vertical else [(cx, y) for y in range(int(y0), int(y1), 3)]
        # Middle first, then outwards: a symmetric part's line runs through its middle.
        middle = (cx, cy)
        span.sort(key=lambda pt: abs(pt[0] - middle[0]) + abs(pt[1] - middle[1]))
        for k, pt in enumerate(span[:120]):
            call("ui.click", {"x": pt[0], "y": pt[1]})
            time.sleep(0.35)
            if handle("cut_end_0"):
                picked = pt
                break
        print(f"line picked at {picked} after {k + 1 if span else 0} clicks across the base view ({'vertical' if vertical else 'horizontal'} line)", flush=True)
    settle()
    e0, e1 = handle("cut_end_0"), handle("cut_end_1")
    print("grips", e0, e1, flush=True)
    if not (e0 and e1):
        print("RESULT FAIL no cutting-line grips", flush=True)
        sys.exit(1)
    # Across the line, as a person moves a cut (along itself a line drag changes nothing, 1221g): 40 points.
    across = (40, 0) if vertical else (0, -40)
    # Pressed where the scan picked the line: a long line's ends can be off the window.
    mid = picked or ((e0[0] + e1[0]) / 2, (e0[1] + e1[1]) / 2)
    floor_row(mid[0], mid[1] - 60)
    frames_while("whole line, by its middle, 120 steps", lambda: call("ui.drag", {"x0": mid[0], "y0": mid[1], "x1": mid[0] + across[0], "y1": mid[1] + across[1], "steps": 120}))
    shot("2-after-line-drag")
    run("edit.undo", {})
    settle(120)
    if handle("cut_end_1") is None and picked:
        call("ui.click", {"x": picked[0], "y": picked[1]})
        time.sleep(0.4)
    e1 = handle("cut_end_1") or e1
    e1 = e1 if 0 <= e1[1] <= 720 else (handle("cut_end_0") or e0)
    frames_while("one end's grip, 120 steps", lambda: call("ui.drag", {"x0": e1[0], "y0": e1[1], "x1": e1[0] + across[0], "y1": e1[1] + across[1], "steps": 120}))
    shot("3-after-end-drag")
    run("edit.undo", {})
    print("RESULT DONE", flush=True)
finally:
    try:
        call("app.quit", {})
    except Exception:
        pass
    time.sleep(2)
    if app.poll() is None:
        app.kill()