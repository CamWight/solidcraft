"""#19943 (Drawings: the Center Line tool, beside Center Mark): real-app pictures.

usage: python -I centre-line-shots.py <solidcraft.exe> <label> [out dir] [port]

In the app it starts (safe mode, every app folder isolated under <out dir>/profile-*, usage statistics off), through
its control channel only: English, a plate 120 x 20 x 60 mm with four 6 mm holes on a 30 mm circle about (35, 30)
and two 8 mm holes at (80, 30) and (105, 30), all through Y; a new drawing (the default template), its front view at
1:1. The window at 1280x720 with the Browser hidden. Shots: the Annotate tab's Symbols panel (Center Mark, Center
Line); the Center Line tool open over the view; the two right holes picked; after OK (a centre line between them);
the four bolt holes picked; after OK (a pitch circle); then a small window (960x600) with the tool open and two holes
picked. Each record count is printed as a SAW line.
"""
import json, math, os, secrets, socket, struct, subprocess, sys, time
from pathlib import Path

if len(sys.argv) < 3:
    sys.exit(__doc__)
# The SAW lines carry German, Japanese and Chinese words; a cp1252 console (and -I ignores PYTHONIOENCODING) would
# stop the run at the first one.
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
exe, label = sys.argv[1], sys.argv[2]
here = Path(__file__).resolve().parent
out = (Path(sys.argv[3]) if len(sys.argv) > 3 else here / f"shots-19943-{label}").resolve()


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


port = int(sys.argv[4]) if len(sys.argv) > 4 else free_port()
out.mkdir(parents=True, exist_ok=True)
profile = out / f"profile-{label}-{int(time.time())}"
env = dict(os.environ)
token = secrets.token_hex(32)
for name, sub in [("SOLIDCRAFT_SETTINGS_DIR", "settings"), ("SOLIDCRAFT_RECOVERY_DIR", "recovery"),
                  ("SOLIDCRAFT_CRASH_DIR", "crash"), ("SOLIDCRAFT_CONTROL_DIR", "control")]:
    (profile / sub).mkdir(parents=True, exist_ok=True)
    env[name] = str((profile / sub).resolve())
env["SOLIDCRAFT_CONTROL_TOKEN"] = token
# Usage statistics off: no notice covers the sheet, and nothing is sent.
env["SOLIDCRAFT_NO_TELEMETRY"] = "1"
app = subprocess.Popen([exe, "--control", str(port), "--safe-mode"], env=env)
print("app pid", app.pid, "port", port, "out", out, flush=True)

sock = None
for _ in range(120):
    try:
        sock = socket.create_connection(("127.0.0.1", port), timeout=5)
        break
    except OSError:
        time.sleep(1)
if sock is None:
    app.kill()
    sys.exit("no control channel")
sock.settimeout(300)
reader = sock.makefile("r", encoding="utf-8")
next_id = [0]
summary = {"label": label, "shots": [], "saw": [], "errors": []}


def call(method, params=None):
    next_id[0] += 1
    msg = {"id": next_id[0], "method": method, "params": params or {}}
    if next_id[0] == 1:
        msg["token"] = token
    sock.sendall((json.dumps(msg) + "\n").encode())
    while True:
        reply = json.loads(reader.readline())
        if reply.get("id") == next_id[0]:
            if not reply.get("ok", True) or "error" in reply:
                line = f"ERROR {method} {json.dumps(params, ensure_ascii=False)[:200]} {reply.get('error')}"
                print(line, flush=True)
                summary["errors"].append(line)
                return None
            return reply.get("result")


def run(command, params=None):
    result = call("engine.execute", {"command": command, "params": params or {}})
    return result if isinstance(result, dict) else ({} if result is None else {"result": result})


def saw(line):
    """What the app answered, as text: the record the claims are checked against."""
    print("SAW", line, flush=True)
    summary["saw"].append(line)


def page():
    return (call("ui.inspect") or {}).get("sheet_page") or {}


def settle(seconds=30):
    """Until the sheet is laid out and no view still projects (at once off the drawing page)."""
    end = time.time() + seconds
    while time.time() < end:
        state = page()
        if not state or (not state.get("working") and not state.get("waiting_views")):
            break
        time.sleep(0.5)
    time.sleep(1.5)


def png_size(path):
    with open(path, "rb") as f:
        head = f.read(24)
    return struct.unpack(">II", head[16:24])


def shot(name):
    """A window screenshot, and ui.inspect's sheet page and viewport beside it."""
    path = out / f"{label}-{name}.png"
    if call("ui.screenshot", {"path": str(path)}) is None or not path.exists():
        print("NO SHOT", name, "(a minimised or fully covered window answers `hidden`)", flush=True)
        return None
    state = call("ui.inspect") or {}
    keep = {k: state.get(k) for k in ("viewport", "sheet_page", "status", "dialog")}
    (out / f"{label}-{name}-inspect.json").write_text(json.dumps(keep, indent=1, ensure_ascii=False), encoding="utf-8")
    size = png_size(path)
    print("shot", path.name, "px", size, flush=True)
    summary["shots"].append({"name": path.name, "px": size})
    return path


def size_window(width, height):
    """The window at `width` x `height` pixels. ui.resize takes points, so each probe shot gives the pixels a point
    is (1.25 at 125 % scaling) and the next size asked is corrected by it."""
    probe = out / f"{label}-probe.png"
    asked, last = (width, height), None
    for attempt in range(4):
        call("ui.resize", {"width": asked[0], "height": asked[1]})
        time.sleep(1.5)
        if call("ui.screenshot", {"path": str(probe)}) is None:
            return
        got = png_size(probe)
        if abs(got[0] - width) <= 2 and abs(got[1] - height) <= 2:
            break
        if got == last:
            # The size didn't move: a maximised window keeps its size until it is restored.
            call("ui.window", {"action": "restore"})
        last = got
        ratio = got[0] / asked[0]
        asked = (round(width / ratio), round(height / ratio))
    got = png_size(probe)
    ok = abs(got[0] - width) <= 2 and abs(got[1] - height) <= 2
    print("window px", got, "asked px", (width, height), "points", asked, "OK" if ok else "WRONG SIZE", flush=True)
    probe.unlink(missing_ok=True)


def to_screen(state, x, y):
    view, sheet = state.get("viewport"), state.get("sheet_page") or {}
    x0, _, _, y1 = sheet["visible_mm"]
    ppm = sheet["points_per_mm"]
    return view[0] + (x - x0) * ppm, view[1] + (y1 - y) * ppm


def wait_handle(name, seconds=20):
    end = time.time() + seconds
    while time.time() < end:
        for h in call("ui.handles", {"prefix": name}) or []:
            if h.get("name") == name:
                return h
        time.sleep(0.5)
    return None




def zoom_on(name, box, fill=0.7, most=4.0, usable=0.68):
    """A shot with paper box [x0, y0, x1, y1] (mm) filling about `fill` of the canvas's left `usable` part (the
    tool's panel covers the rest; wheel steps at the point that brings the box's centre to that part's middle), from
    the whole sheet."""
    call("ui.view", {"view": "fit"})
    settle(10)
    state = call("ui.inspect") or {}
    sheet, view = state.get("sheet_page") or {}, state.get("viewport")
    if not sheet or not view:
        print("NO SHEET for", name, flush=True)
        return None
    ppm, zoom0 = sheet["points_per_mm"], sheet["zoom"]
    k = min(fill * usable * view[2] / max((box[2] - box[0]) * ppm, 1.0), fill * view[3] / max((box[3] - box[1]) * ppm, 1.0), most / max(zoom0, 1e-6))
    if k > 1.05:
        cx, cy = to_screen(state, (box[0] + box[2]) / 2, (box[1] + box[3]) / 2)
        tx, ty = view[0] + view[2] * usable * 0.5, view[1] + view[3] * 0.5
        sx = min(max((tx - k * cx) / (1 - k), view[0] + 4), view[0] + view[2] - 4)
        sy = min(max((ty - k * cy) / (1 - k), view[1] + 4), view[1] + view[3] - 4)
        delta, zoom, target = 40.0, zoom0, zoom0 * k
        for _ in range(80):
            call("ui.scroll", {"x": sx, "y": sy, "delta": delta})
            time.sleep(0.4)
            now = page().get("zoom", zoom)
            if now < zoom:
                delta = -delta
            zoom = now
            if zoom >= target * 0.95:
                break
        if zoom > target * 1.05:
            call("ui.scroll", {"x": sx, "y": sy, "delta": -abs(delta)})
            time.sleep(0.4)
        settle(10)
    # Wheel steps land near, not on, the wanted zoom and point: a middle drag brings the box's centre to the middle.
    state = call("ui.inspect") or {}
    view = state.get("viewport")
    if state.get("sheet_page") and view:
        cx, cy = to_screen(state, (box[0] + box[2]) / 2, (box[1] + box[3]) / 2)
        tx, ty = view[0] + view[2] * usable * 0.5, view[1] + view[3] * 0.5
        if abs(cx - tx) + abs(cy - ty) > 4:
            call("ui.drag", {"x0": tx, "y0": ty, "x1": tx + (tx - cx), "y1": ty + (ty - cy), "button": "middle", "steps": 8})
            settle(10)
            after = call("ui.inspect") or {}
            ax, ay = to_screen(after, (box[0] + box[2]) / 2, (box[1] + box[3]) / 2)
            print(f"{name}: centre {cx:.0f},{cy:.0f} -> {ax:.0f},{ay:.0f} (target {tx:.0f},{ty:.0f}) zoom {page().get('zoom')}", flush=True)
    return shot(name)





def close_notice():
    close = None
    for h in call("ui.handles", {"prefix": "toast:"}) or []:
        if str(h.get("name", "")).endswith(":close"):
            close = h
            call("ui.click", {"x": h["x"], "y": h["y"]})
            time.sleep(0.5)
    print("notice", "closed" if close else "not shown", flush=True)


SCALE = 1.0
VIEW_AT = (150.0, 150.0)
BOX_CENTRE = (60.0, 30.0)
BOLT = [(50, 30, 3), (35, 45, 3), (20, 30, 3), (35, 15, 3)]
PAIR = [(80, 30, 4), (105, 30, 4)]


def rim(hole):
    """A point on a hole's rim on paper: the front view puts model x to the right and z up."""
    x, z, r = hole
    return VIEW_AT[0] + (x - BOX_CENTRE[0] + r) * SCALE, VIEW_AT[1] + (z - BOX_CENTRE[1]) * SCALE


def click_paper(x, y):
    state = call("ui.inspect") or {}
    sx, sy = to_screen(state, x, y)
    call("ui.move", {"x": sx, "y": sy})
    time.sleep(0.4)
    call("ui.click", {"x": sx, "y": sy})
    # Past the double-click time, so the next click is a click of its own.
    time.sleep(0.8)


def records(when):
    """How many centre records drawing.inspect holds, by key, wherever they sit in its answer."""
    counts = {}

    def walk(value):
        if isinstance(value, dict):
            for k, v in value.items():
                if ("centre" in k or "center" in k) and isinstance(v, list):
                    counts[k] = counts.get(k, 0) + len(v)
                walk(v)
        elif isinstance(value, list):
            for v in value:
                walk(v)

    walk(run("drawing.inspect", {}) or {})
    saw(f"{when}: {counts or 'drawing.inspect lists no centre records'}")
    return counts


def press_ok():
    """The panel's OK (its handle `dialog:button::OK`), else Enter."""
    hits = [h for h in call("ui.handles", {}) or [] if str(h.get("name", "")).lower().endswith(("button::ok", "button:ok"))]
    if hits:
        call("ui.click", {"x": hits[0]["x"], "y": hits[0]["y"]})
        how = f"clicked {hits[0]['name']}"
    else:
        call("ui.key", {"key": "Enter"})
        how = "Enter"
    time.sleep(1.5)
    settle()
    return how


try:
    call("ui.prefs", {"language": "en"})
    call("ui.prefs", {"zoom_to_cursor": True})
    size_window(1280, 720)
    run("solid.box", {"length": 120, "width": 20, "height": 60, "corner": [0, 0, 0], "body_name": "Plate"})
    for i, (x, z, r) in enumerate(BOLT + PAIR):
        run("solid.cylinder", {"radius": r, "height": 100, "base": [x, -10, z], "axis": "Y", "operation": "cut", "targets": ["Plate"], "name": f"Hole {i}"})
    run("drawing.create", {})
    call("ui.workspace", {"workspace": "drawing"})
    view = run("drawing.view.base", {"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": list(VIEW_AT)})
    settle(60)
    close_notice()
    run("view.browser", {"visible": False})
    tab = wait_handle("tab:DRAWING ANNOTATE", 10)
    if tab:
        call("ui.click", {"x": tab["x"], "y": tab["y"]})
    else:
        call("ui.set", {"tab": "DRAWING ANNOTATE"})
    time.sleep(1.5)
    names = [h.get("name") for h in call("ui.handles", {"prefix": "button:drawing.centre"}) or []]
    saw(f"symbols buttons {names}")
    call("ui.view", {"view": "fit"})
    settle()
    shot("1-annotate-symbols")
    button = wait_handle("button:drawing.centre_line", 10)
    if button:
        call("ui.click", {"x": button["x"], "y": button["y"]})
        how = "clicked button:drawing.centre_line"
    else:
        call("ui.start", {"command": "drawing.centre_line"})
        how = "ui.start"
    saw(f"tool opened by {how}")
    time.sleep(1.5)
    area = [VIEW_AT[0] - 70, VIEW_AT[1] - 40, VIEW_AT[0] + 70, VIEW_AT[1] + 40]
    zoom_on("2-tool-open", area, fill=0.75)
    records("before")
    for hole in PAIR:
        click_paper(*rim(hole))
    shot("3-two-holes-picked")
    saw(f"OK by {press_ok()}")
    records("after two holes")
    shot("4-centre-line-added")
    for hole in BOLT:
        click_paper(*rim(hole))
    shot("5-four-holes-picked")
    saw(f"OK by {press_ok()}")
    records("after four holes")
    shot("6-pitch-circle-added")
    size_window(960, 600)
    zoom_on("7-small-window-view", area, fill=0.75)
    for hole in PAIR:
        click_paper(*rim(hole))
    shot("8-small-window-two-picked")
finally:
    (out / f"{label}-summary.json").write_text(json.dumps(summary, indent=1, ensure_ascii=False), encoding="utf-8")
    try:
        sock.close()
    except Exception:
        pass
    app.kill()
    print("errors", len(summary["errors"]), flush=True)
