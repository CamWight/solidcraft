"""Push pictures for #30733 (14 Dec): tables-x11-1214.py adapted for plain builds (main and the PR head), on the
plain box, or a design passed as the 5th argument (SELENE: assets/render/selene/models/SELENE-functional.solidcraft, in the repo, so public), with a revision table by default.
- PERKIND_ZOOM=1.0 sets 100 % through `ui.view {"view": "actual_size"}` (no probe zoom file in a plain build).
- PUSH_KIND (revision | parts_list, default revision) is the table the ghost step places and drags.
- PUSH_HELD_WAIT (seconds, default 1.5): a plain build prints no `PROBE dragsend` lines, so the held drag frame is
  shot after this wait.
- The small-window step drags the revision table, then the parts list, whichever are placed.
Steps as before (PERKIND_STEPS), e.g. `setup,revision,small_window` (before/after shots and timings) and
`setup,ghost` (the held frame for the pixel diff).
Was: x11 (14 Dec, #30733): tables-perkind-1213.py with a phase file for probe 11's per-frame stage lines, the zoom waited
for and the framing printed, a still window, and the held drag frame at whole device pixels (88, -32 points = 110, -40 px
at 125 %). Was:
Sheet table lag (#30731 / #30733, 11 Dec): place and drag timings for every table kind main places (revision
table, parts list), against a plain box drawing's own view drag as the baseline. Per phase: the place time (command
answered, then until the sheet settles), idle frame_ms (median, max) and the sheet scene's generation while nothing
changes, and a 120-step drag (one step a frame, about 2 s): wall time per step and how many times the scene was
assembled again. Isolated profile. Shots at 1280x720.
usage: python -I tables-1211.py <solidcraft.exe> <tag> <out dir> <port>
"""
import json, os, secrets, socket, statistics, subprocess, sys, time
from pathlib import Path

exe, tag, out, port = sys.argv[1], sys.argv[2], Path(sys.argv[3]), int(sys.argv[4])
model = sys.argv[5] if len(sys.argv) > 5 else None  # a design to open instead of the plain box
out.mkdir(parents=True, exist_ok=True)
profile = out / f"profile-{tag}-{int(time.time())}"
env = dict(os.environ)
token = secrets.token_hex(32)
for name, sub in [("SOLIDCRAFT_SETTINGS_DIR", "settings"), ("SOLIDCRAFT_RECOVERY_DIR", "recovery"),
                  ("SOLIDCRAFT_CRASH_DIR", "crash"), ("SOLIDCRAFT_CONTROL_DIR", "control")]:
    (profile / sub).mkdir(parents=True, exist_ok=True)
    env[name] = str((profile / sub).resolve())
env["SOLIDCRAFT_CONTROL_TOKEN"] = token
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


def run(command, params):
    return call("engine.execute", {"command": command, "params": params})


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


def drag(label, obj, steps=120, moves=True, hold_end=0, at=None):
    at = at or screen_of(obj)
    if not at:
        print(f"DRAG {label}: no point on screen", flush=True)
        return
    x, y = at
    g0, t0 = generation(), time.perf_counter()
    # ui.drag is queued: the drag plays out over the next frames. Sample frame_ms and the generation as it goes.
    # hold_end: frames the pointer rests before the release, so the pause commit runs (PAUSE is 2 frames).
    call("ui.drag", {"x0": x, "y0": y, "x1": x + 90, "y1": y - 30, "steps": steps, "hold_end": hold_end})
    shot_at = t0 + 1.0
    shot_taken = False
    # At least 3 s, then until the generation has held still for 1 s.
    frames, gpu, last, since, first_change = [], [], None, time.perf_counter(), None
    while time.perf_counter() - t0 < 60:
        state = call("ui.inspect", {}) or {}
        p = state.get("sheet_page") or {}
        g = p.get("generation")
        if isinstance(state.get("frame_ms"), (int, float)):
            frames.append(state["frame_ms"])
        if not shot_taken and time.perf_counter() > shot_at and label in SHOTS:
            shot(SHOTS[label] + "-mid-drag")
            shot_taken = True
        span = (((state.get("draw") or {}).get("gpu")) or {}).get("span_us")
        if isinstance(span, (int, float)):
            gpu.append(span / 1000)
        if g != last or p.get("working"):
            if last is not None and first_change is None:
                first_change = time.perf_counter()
            last, since = g, time.perf_counter()
        # A preview drag changes nothing until it is let go: wait for that move (a new generation),
        # else a slow drag is cut off and undone before its release (run v, 12 Dec).
        if time.perf_counter() - t0 > 3 and time.perf_counter() - since > 1 and (not moves or g != g0):
            break
    dt = time.perf_counter() - t0
    g1 = generation()
    med = statistics.median(frames) if frames else float("nan")
    p90 = sorted(frames)[int(0.9 * (len(frames) - 1))] if frames else float("nan")
    print(f"KIND {label}: drag frame_ms median {med:.1f} p90 {p90:.1f} (n {len(frames)})", flush=True)
    if label in SHOTS:
        shot(SHOTS[label] + "-after")
    print(f"DRAG {label}: {steps} steps done in {dt:.2f} s; frame_ms median {med:.1f} max {max(frames, default=float('nan')):.1f} "
          f"(n {len(frames)}); generation {g0} -> {g1} (+{(g1 or 0) - (g0 or 0)} rebuilds); rebuilds ran "
          f"{(since - first_change) if first_change else 0:.2f} s (120 steps at 60 fps: 2 s); gpu ms median "
          f"{statistics.median(gpu) if gpu else float('nan'):.2f} max {max(gpu, default=float('nan')):.2f}", flush=True)
    # Esc in a drag runs this same command (dim_view::drag_cancel): its time over the channel, round trip included.
    u0 = time.perf_counter()
    run("edit.undo", {})
    print(f"UNDO {label}: {(time.perf_counter() - u0) * 1000:.1f} ms round trip", flush=True)
    settle()
    if label in SHOTS:
        # Hands-on: redo puts the drop back, undo takes it away again.
        r0 = time.perf_counter()
        redone = run("edit.redo", {})
        print(f"REDO {label}: {(time.perf_counter() - r0) * 1000:.1f} ms, reply {json.dumps(redone)[:100]}", flush=True)
        settle()
        run("edit.undo", {})
        settle()

def place(kind):
    before = {o["object"] for o in objects()}
    g0, t0 = generation(), time.perf_counter()
    r = run("drawing.table.add", {"sheet": "Sheet 1", "kind": kind})
    answered = time.perf_counter() - t0
    settled = settle()
    new = [o for o in objects() if o["object"] not in before]
    print(f"PLACE {kind}: command {answered:.2f} s, sheet settled {settled} s later; generation {g0} -> {generation()}; "
          f"objects {json.dumps([(o['kind'], o['object']) for o in new])}; reply {json.dumps(r)[:160]}", flush=True)
    return new[0] if new else None


def step(name, fn):
    try:
        fn()
    except Exception as e:  # one failed step never stops the rest
        print(f"STEP {name} FAILED: {e!r}", flush=True)


tables = {}
SHOTS = {"a sheet note (baseline)": "3-note", "the revision table": "4-revision", "the parts list, alone": "5-parts",
         "the parts list": "6-both-parts", "the revision table, with a parts list on the sheet": "7-both-revision",
         "the revision, ghost": "g-revision", "the parts_list, ghost": "g-parts", "the revision table, small window": "9-revision-small",
         "the parts list, small window": "9-parts-small"}


def title_block():
    # Cam (11 Dec): opening a cell's editor took about 3 s and an edit about 5 s to land. A cell typed over is
    # drawing.sheet.set with an override; drawing.inspect is what the drawing's panels read. Each timed, then settled.
    sheet = ((run("drawing.inspect", {}) or {}).get("sheets") or [{}])[0].get("id") or "Sheet 1"
    for i in range(3):
        t0 = time.perf_counter()
        run("drawing.inspect", {})
        print(f"INSPECT {i}: {time.perf_counter() - t0:.2f} s", flush=True)
    for i in range(5):
        g0, t0 = generation(), time.perf_counter()
        run("drawing.sheet.set", {"sheet": sheet, "title_block_overrides": {"title": f"Edit {i}"}})
        answered = time.perf_counter() - t0
        settled = settle()
        print(f"EDIT title block cell {i}: command {answered:.2f} s, sheet settled {settled} s later; generation {g0} -> {generation()}", flush=True)


def reopen():
    # Hands-on: a table's place survives save, close and reopen.
    boxes = lambda: sorted((o["kind"], [round(v, 3) for v in (o.get("bounds_mm") or {}).get("min", []) + (o.get("bounds_mm") or {}).get("max", [])]) for o in objects() if o["kind"] in ("revision_table", "parts_list"))
    before = boxes()
    saved = (out / f"{tag}-saved.solidcraft").resolve()
    print("save", json.dumps(run("file.save_as", {"path": str(saved)}))[:120], flush=True)
    print("open", json.dumps(run("doc.open", {"path": str(saved)}))[:120], flush=True)
    time.sleep(20)
    settle()
    after = boxes()
    print(f"REOPEN tables kept: {before == after and bool(before)} before {json.dumps(before)} after {json.dumps(after)}", flush=True)
    shot("8-reopened")


def small_window():
    call("ui.resize", {"width": 900, "height": 600})
    settle()
    shot("9-small-window")
    if tables.get("revision"):
        drag("the revision table, small window", tables["revision"])
    if tables.get("parts_list"):
        drag("the parts list, small window", tables["parts_list"])
    call("ui.resize", {"width": 1280, "height": 720})
    settle()


def setup():
    call("ui.resize", {"width": 1280, "height": 720})
    call("ui.prefs", {"show_frame_rate": True})
    if model:
        copy = (out / f"{tag}-model.solidcraft").resolve()
        copy.write_bytes(Path(model).read_bytes())
        print("open", json.dumps(run("doc.open", {"path": str(copy)}))[:120], flush=True)
    else:
        print("box", json.dumps(run("solid.box", {"length": 100, "width": 60, "height": 20, "body_name": "Box"}))[:120], flush=True)
    print("drawing", json.dumps(run("drawing.create", {}))[:160], flush=True)
    print("views", json.dumps(run("drawing.view.standard", {"sheet": "Sheet 1"}))[:200], flush=True)
    call("ui.workspace", {"workspace": "drawing"})
    call("ui.set", {"showTimeline": False})
    time.sleep(45 if model else 15)
    print("settled", settle(), flush=True)
    shot("0-box")


def baseline():
    idle("plain box, no table")
    views = [o for o in objects() if o["kind"] == "view"]
    print("views", len(views), flush=True)
    if views:
        drag("a view (baseline)", views[0], moves=False)
    sheet = ((run("drawing.inspect", {}) or {}).get("sheets") or [{}])[0].get("id") or "Sheet 1"
    before = {o["object"] for o in objects()}
    print("note", json.dumps(run("drawing.note.add", {"anchor": {"sheet": sheet}, "at": [200, 150], "content": "Baseline note"}))[:120], flush=True)
    settle()
    notes = [o for o in objects() if o["object"] not in before]
    if notes:
        drag("a sheet note (baseline)", notes[0])


def revision():
    tables["revision"] = place("revision")
    idle("with a revision table")
    shot("1-revision")
    if tables["revision"]:
        drag("the revision table", tables["revision"])
        drag("the revision table, resting before the release", tables["revision"], hold_end=30)


def parts_alone():
    print("remove revision table", json.dumps(run("edit.undo", {}))[:100], flush=True)
    settle()
    alone = place("parts_list")
    idle("with a parts list alone")
    if alone:
        drag("the parts list, alone", alone)
    print("remove parts list", json.dumps(run("edit.undo", {}))[:100], flush=True)
    settle()
    tables["revision"] = place("revision")


def parts():
    tables["parts_list"] = place("parts_list")
    idle("with a revision table and a parts list")
    shot("2-parts-list")
    if tables["parts_list"]:
        drag("the parts list", tables["parts_list"])
        drag("the parts list, resting before the release", tables["parts_list"], hold_end=30)
    if tables.get("revision"):
        # Both tables place at the top right: move the parts list down, below the revision table, so it can be grabbed.
        if tables.get("parts_list"):
            print("aside", json.dumps(run("drawing.object.move", {"objects": [tables["parts_list"]["object"]], "by_mm": [0, -360]}))[:100], flush=True)
            settle()
        drag("the revision table, with a parts list on the sheet", tables["revision"])
    views = [o for o in objects() if o["kind"] == "view"]
    if views:
        drag("a view, with both tables on the sheet", views[0], moves=False)
    print("SCENE TABLES", json.dumps((run("drawing.scene", {"sheet": "Sheet 1"}) or {}).get("tables"))[:600], flush=True)


def pan(label, dx, steps=120):
    # A middle-button drag on the canvas pans the sheet: nothing changes in the design, so wait until the
    # visible window holds still for 1 s (at least 3 s) and time the 120 steps.
    state, p = page()
    vp = state.get("viewport")
    if not vp:
        print(f"PAN {label}: no viewport", flush=True)
        return
    x, y = vp[0] + vp[2] * 0.45, vp[1] + vp[3] * 0.5
    t0 = time.perf_counter()
    call("ui.drag", {"x0": x, "y0": y, "x1": x + dx, "y1": y, "steps": steps, "button": "middle"})
    frames, last, since = [], None, time.perf_counter()
    while time.perf_counter() - t0 < 60:
        state = call("ui.inspect", {}) or {}
        if isinstance(state.get("frame_ms"), (int, float)):
            frames.append(state["frame_ms"])
        vis = (state.get("sheet_page") or {}).get("visible_mm")
        if vis != last:
            last, since = vis, time.perf_counter()
        if time.perf_counter() - t0 > 3 and time.perf_counter() - since > 1:
            break
    dt = since - t0
    med = statistics.median(frames) if frames else float("nan")
    p90 = sorted(frames)[int(0.9 * (len(frames) - 1))] if frames else float("nan")
    print(f"PAN {label}: {steps} steps done in {dt:.2f} s; frame_ms median {med:.1f} p90 {p90:.1f} (n {len(frames)})", flush=True)


def capshot():
    # Probe runs (13 Dec): the parts list placed alone, at PERKIND_ZOOM if set (else the fit), its top left at the
    # canvas's centre; a shot to compare pixel for pixel, then the same 120-step drag.
    table = place("parts_list")
    zoom = os.environ.get("PERKIND_ZOOM")
    if zoom:
        zoom_file.write_text(zoom)
        time.sleep(2)
        settle()
    state, p = page()
    vp, vis = state.get("viewport"), p.get("visible_mm")
    if table and vp and vis:
        b = next((o for o in objects() if o["object"] == table["object"]), table)["bounds_mm"]
        l, t, w, h = vp
        px, py = b["min"][0] + 40.0, b["max"][1] - 30.0
        x = l + (px - vis[0]) / (vis[2] - vis[0]) * w
        y = t + (vis[3] - py) / (vis[3] - vis[1]) * h
        call("ui.drag", {"x0": x, "y0": y, "x1": l + w / 2, "y1": t + h / 2, "steps": 20, "button": "middle"})
        time.sleep(3)
        settle()
    print("ZOOM", json.dumps(page()[1].get("zoom")), flush=True)
    shot("caps")
    if table:
        drag("the parts list, capshot", table)


def dragsends():
    log = out / f"{tag}-stderr.log"
    return sum(1 for line in log.read_text(encoding="utf-8", errors="replace").splitlines() if "PROBE dragsend" in line)


def ghost():
    # x9 (13 Dec): as capshot (the parts list alone, PERKIND_ZOOM or the fit, its top left 40 mm in at the canvas's
    # centre) and a still shot; then one drag frame held still 90 right and 30 up, shot once the held frames are being
    # drawn, released and undone; then the 120-step drag from the canvas's centre, for its timings.
    kind = os.environ.get("PUSH_KIND", "revision")
    table = place(kind)
    zoom = os.environ.get("PERKIND_ZOOM")
    if zoom:
        # A plain build reads no probe zoom file: 100 % is the sheet's Actual Size.
        call("ui.view", {"view": "actual_size"})
        time.sleep(2)
        settle()
    # The zoom eases in: wait until it is the one asked and the visible paper holds still for 1 s.
    last, since = None, time.perf_counter()
    for _ in range(100):
        state, p = page()
        now = (p.get("zoom"), p.get("visible_mm"))
        if now != last:
            last, since = now, time.perf_counter()
        elif time.perf_counter() - since >= 1.0 and (not zoom or abs((p.get("zoom") or 0) - float(zoom)) < 1e-3):
            break
        time.sleep(0.2)
    vp, vis = state.get("viewport"), p.get("visible_mm")
    if not (table and vp and vis):
        print("GHOST: no table or viewport", flush=True)
        return
    b = next((o for o in objects() if o["object"] == table["object"]), table)["bounds_mm"]
    l, t, w, h = vp
    px, py = b["min"][0] + 40.0, b["max"][1] - 30.0
    x0 = l + (px - vis[0]) / (vis[2] - vis[0]) * w
    y0 = t + (vis[3] - py) / (vis[3] - vis[1]) * h
    call("ui.drag", {"x0": x0, "y0": y0, "x1": l + w / 2, "y1": t + h / 2, "steps": 20, "button": "middle"})
    time.sleep(3)
    settle()
    print("ZOOM", json.dumps(page()[1].get("zoom")), flush=True)
    print("FRAME visible_mm", json.dumps(page()[1].get("visible_mm")), flush=True)
    shot("still")
    x, y = l + w / 2, t + h / 2
    # A still frame's stages: nothing moves, the frame-rate readout redraws every frame.
    call("ui.move", {"x": x, "y": y})
    phase("still")
    time.sleep(3)
    call("ui.move", {"x": x, "y": y})
    time.sleep(0.5)
    hover = (page()[1].get("hover") or {}).get("object")
    print(f"GHOST hover at the centre: {hover} (table {table['object']})", flush=True)
    if hover != table["object"]:
        return
    g0, n0 = generation(), dragsends()
    phase("held")
    call("ui.drag", {"x0": x, "y0": y, "x1": x + 88, "y1": y - 32, "steps": 1, "hold_end": 600})
    t0 = time.perf_counter()
    held_wait = float(os.environ.get("PUSH_HELD_WAIT", "1.5"))
    while dragsends() < n0 + 4 and time.perf_counter() - t0 < held_wait:
        time.sleep(0.05)
    print(f"GHOST held frames {dragsends() - n0} after {time.perf_counter() - t0:.2f} s", flush=True)
    shot("ghost")
    while generation() == g0 and time.perf_counter() - t0 < 120:
        time.sleep(0.2)
    settle()
    run("edit.undo", {})
    settle()
    phase("drag")
    drag(f"the {kind}, ghost", table, at=(x, y))
    phase("after")


def viewdrag():
    # x10 (13 Dec): the standard views' base view (two projected views lined up with it) with centre lines added,
    # dragged 120 steps from its centre; the probe's per-frame stage times are read from stderr after.
    info = run("drawing.inspect", {}) or {}
    views = [v for sheet in info.get("sheets") or [] for v in sheet.get("views") or []]
    base = next((v for v in views if not v.get("parent") and sum(1 for c in views if c.get("parent") == v.get("id")) >= 2), None)
    print("VIEWS", json.dumps([(v.get("id"), v.get("kind"), v.get("parent")) for v in views]), flush=True)
    if not base:
        print("VIEWDRAG: no base view with two projected views", flush=True)
        return
    for a, b in [([0, 0, 0], [60, 0, 0]), ([0, 0, 0], [0, 60, 0]), ([0, 0, 0], [0, 0, 60]), ([30, -30, 0], [30, 30, 0])]:
        reply = run("drawing.center_line.add", {"view": base["id"], "a": a, "b": b, "overshoot_mm": 2.0})
        print("CENTRE LINE", json.dumps(reply)[:140], flush=True)
    settle()
    target = next((o for o in objects() if o["object"] == base["id"]), None)
    if not target:
        print("VIEWDRAG: the base view isn't among the scene's objects", flush=True)
        return
    shot("views")
    n0 = sum(1 for line in (out / f"{tag}-stderr.log").read_text(encoding="utf-8", errors="replace").splitlines() if "PROBE viewdrag" in line)
    drag("the base view and its projected views", target, moves=False)
    lines = [line for line in (out / f"{tag}-stderr.log").read_text(encoding="utf-8", errors="replace").splitlines() if "PROBE viewdrag" in line][n0:]
    def col(name):
        vals = sorted(float(line.split(name + " ")[1].split()[0]) for line in lines if name + " " in line)
        return (statistics.median(vals), vals[int(0.9 * (len(vals) - 1))], max(vals)) if vals else None
    print(f"VIEWDRAG frames {len(lines)}; clone_move_us median/p90/max {col('clone_move_us')}; paint_us {col('paint_us')}; "
          f"views moving {lines[-1].split('views ')[1] if lines else '?'}", flush=True)


def panning():
    # Both tables on the sheet: pan right and back, the same 120 steps as a drag.
    pan("the sheet with both tables", 90)
    pan("the sheet with both tables, back", -90)

try:
    wanted = [s for s in os.environ.get("PERKIND_STEPS", "").split(",") if s]
    for name, fn in [("setup", setup), ("baseline", baseline), ("revision", revision), ("parts_alone", parts_alone), ("parts", parts), ("panning", panning),
                     ("title_block", title_block), ("small_window", small_window), ("reopen", reopen), ("capshot", capshot), ("ghost", ghost), ("viewdrag", viewdrag)]:
        if (not wanted and name not in ("capshot", "ghost", "viewdrag")) or name in wanted:
            step(name, fn)
finally:
    try:
        call("ui.window", {"action": "close"})
    except Exception:
        pass
    time.sleep(3)
    if app.poll() is None:
        app.kill()
    print("app exit", app.poll(), flush=True)
