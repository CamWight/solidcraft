"""#35960 (21 Dec): where the time goes when a section's cutting line moves on the rover drawing. The same harness
as #32741's release timing (timing-release-edit.py): the design opened, the standard views placed, a full section
through the base view, then one drawing.view.edit of the line 200 mm across, twice (the second after an undo). Around
each move the app's profiler (SOLIDCRAFT_PROFILE, diagnostics.profile) records the measuring patch's spans: the
command's outside/sectioned/measure/warm_mesh, the scene's begin/finish/extract/step, the sheet page and its marks
rebuild, the frame's logic. Each round prints the top rows and writes a Chrome trace (Perfetto).
usage: python -I timing.py <solidcraft.exe> <tag> <out dir> <port> <design>
"""
import json, threading, math, os, secrets, socket, statistics, subprocess, sys, time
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
        run("diagnostics.profile", {"enabled": True, "reset": True})
        t_place = time.perf_counter()
        sec = run("drawing.view.section", {"parent": base, "line": line}) or {}
        print(f"PLACE section command in {time.perf_counter() - t_place:.3f} s", flush=True)
        trace = (out / f"{tag}-trace-place.json").resolve()
        rep = run("diagnostics.profile", {"enabled": False, "top": 120, "trace": str(trace)}) or {}
        for row in rep.get("rows") or rep.get("spans") or []:
            print("  PLACE SPAN", json.dumps(row)[:260], flush=True)
        if sec.get("view"):
            print("section line", json.dumps(line["points"]), flush=True)
            break
    print("section", json.dumps(sec)[:300], flush=True)
    section = sec.get("view")
    time.sleep(20)
    print("settled", settle(180), flush=True)
    vertical_line = abs(line["points"][0][0] - line["points"][1][0]) < abs(line["points"][0][1] - line["points"][1][1])
    shot("1-sheet")
    # 21 Dec (dispatcher): the release of a moved cutting line, with no drag: one drawing.view.edit of the line, as
    # the grip's release sends, on a second connection while this one samples frame_ms. Run on main's build and on
    # #32741's, so the release frame is compared like for like.
    moved = dict(line)
    moved["points"] = [[p[0] + 200.0, p[1]] if vertical_line else [p[0], p[1] + 200.0] for p in line["points"]]
    result = {}

    def edit():
        s2 = socket.create_connection(("127.0.0.1", port), timeout=300)
        msg = {"id": 1, "token": token, "method": "engine.execute",
               "params": {"command": "drawing.view.edit", "params": {"view": section, "set": {"line": moved}}}}
        t = time.perf_counter()
        s2.sendall((json.dumps(msg) + "\n").encode())
        result["reply"] = s2.makefile("r", encoding="utf-8").readline()[:300]
        result["s"] = time.perf_counter() - t
        s2.close()

    for round_ in (1, 2):
        g0 = generation()
        floor = []
        for _ in range(60):
            time.sleep(0.008)
            f = (call("ui.inspect", {}) or {}).get("frame_ms")
            if isinstance(f, (int, float)):
                floor.append(f)
        run("diagnostics.profile", {"enabled": True, "reset": True})
        th = threading.Thread(target=edit)
        frames, t0 = [], time.perf_counter()
        th.start()
        last, since = None, time.perf_counter()
        while time.perf_counter() - t0 < 60:
            time.sleep(0.008)  # a tighter loop keeps the app answering and it draws no frame
            state = call("ui.inspect", {}) or {}
            f = state.get("frame_ms")
            if isinstance(f, (int, float)):
                frames.append(f)
            p = state.get("sheet_page") or {}
            if p.get("generation") != last or p.get("working"):
                last, since = p.get("generation"), time.perf_counter()
            changed = p.get("generation") != g0 or time.perf_counter() - t0 > 30
            if changed and not th.is_alive() and time.perf_counter() - t0 > 3 and time.perf_counter() - since > 1.0:
                break
        th.join()
        s = sorted(frames)
        print(f"FLOOR round {round_}: median {statistics.median(floor):.1f} max {max(floor):.1f} (n {len(floor)})", flush=True)
        print(f"RELEASE round {round_}: edit reply in {result.get('s', float('nan')):.3f} s; frame_ms median "
              f"{statistics.median(s):.1f} p95 {s[int(0.95 * (len(s) - 1))]:.1f} max {max(s):.1f} (n {len(s)}); "
              f"frames over 50 ms {[round(f) for f in frames if f > 50]}; generation {g0} -> {generation()}", flush=True)
        print("reply", result.get("reply"), flush=True)
        trace = (out / f"{tag}-trace-round{round_}.json").resolve()
        rep = run("diagnostics.profile", {"enabled": False, "top": 120, "trace": str(trace)}) or {}
        print(f"PROFILE round {round_}: trace {trace}", flush=True)
        for row in rep.get("rows") or rep.get("spans") or []:
            print("  SPAN", json.dumps(row)[:260], flush=True)
        if not (rep.get("rows") or rep.get("spans")):
            print("  PROFILE reply", json.dumps(rep)[:1500], flush=True)
        if "\"ok\":false" in (result.get("reply") or "").replace(" ", ""):
            print("RESULT FAIL the edit was refused", flush=True)
            sys.exit(1)
        shot(f"2-after-edit-{round_}")
        run("edit.undo", {})
        settle(120)
    # A plain move of the section view on its sheet (the view's own drag sends a place change): its line is
    # unchanged, so the scene's box for it is current, and any cut here is a re-measure the scene could answer.
    insp = run("drawing.view.inspect", {"view": section}) or {}
    box = insp.get("boundary_mm") or {}
    print("section keys", sorted(insp), "box", json.dumps(box), flush=True)
    centre = insp.get("position_mm") or ([(box["min"][k] + box["max"][k]) / 2 for k in (0, 1)] if box.get("min") else None) or insp.get("centre_mm") or insp.get("place") or insp.get("at")
    print("section inspect", json.dumps(insp)[:400], flush=True)
    if isinstance(centre, list) and len(centre) >= 2:
        run("diagnostics.profile", {"enabled": True, "reset": True})
        t_move = time.perf_counter()
        r = run("drawing.view.edit", {"view": section, "set": {"place": {"at": [centre[0] + 10.0, centre[1]]}}})
        print(f"MOVEVIEW place edit in {time.perf_counter() - t_move:.3f} s; reply {json.dumps(r)[:200]}", flush=True)
        trace = (out / f"{tag}-trace-moveview.json").resolve()
        rep = run("diagnostics.profile", {"enabled": False, "top": 120, "trace": str(trace)}) or {}
        for row in rep.get("rows") or rep.get("spans") or []:
            print("  MOVEVIEW SPAN", json.dumps(row)[:260], flush=True)
    else:
        print("MOVEVIEW skipped: no centre in the inspect reply", flush=True)
    print("RESULT DONE", flush=True)
finally:
    try:
        call("app.quit", {})
    except Exception:
        pass
    time.sleep(2)
    if app.poll() is None:
        app.kill()