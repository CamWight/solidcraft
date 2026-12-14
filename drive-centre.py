"""P0 (14 Dec): Cam says the drawing Center Mark / Center Line tools "don't even work" in v0.64.0 (40189b920e): from
the RIBBON he clicks hole edges in a view, nothing appears (a mark should show at once on each click), and Finish
places nothing. Cam's view had NO shading, so the cause of his "nothing appears" is still unknown.

Two halves (Cam 09:40Z): the HUMAN half of an app check is real OS input (the coordinator's computer-use clicks); this
driver is the AGENT half (ui.click through the control channel), and every try it runs is labelled
"agent (control channel)", never "human". For the human half it only sets a case up and reads the app back.

usage:
  python -I drive-centre.py <solidcraft.exe> <label> <shots dir> <port> [--groups fix,matrix,old]
      agent run: starts the app, builds the plate, runs the tries of the groups (default fix,matrix), writes
      <shots dir>/<label>-results.json, prints "TRY <name>: <verdict> [agent (control channel)]" per try, and
      always closes the app it started (app.quit, then its PID killed).
  python -I drive-centre.py <solidcraft.exe> <label> <shots dir> <port> --setup <case>
      human-half setup: starts the app, builds the case's design and drawing through the control channel, prints
      the window-relative points, window pixels and screen pixels of each hole's rim and centre, the ribbon's
      Annotate tab, the Center Mark / Center Line buttons, empty paper and the tool card (measured open, then
      closed), writes <shots dir>/<label>-setup.json and <label>-control.json (port, token, PID) and exits
      WITHOUT closing the app. Cases: plate, and each matrix cell by name (see MATRIX). The fresh-view case then
      waits (up to 180 s, read-only) for the Center Mark card to open and places its view at once: run it in
      the background.
  python -I drive-centre.py <solidcraft.exe> <label> <shots dir> <port> --inspect
      read-only: connects to the app a --setup left open (<label>-control.json) and prints the counts (marks,
      lines, circles), the status line, the open tool and card, and any menu. Changes nothing; never closes it.

Isolated profile (settings, recovery, crash, control folders under <shots dir>/profile-<label>-*), as
table-lag-30731/tables-x11-1214.py. Window at 1280x720 pixels.

The design (fix-notes.md "Hands-on check"): a plate 100 x 80 x 20 lying flat (box at the origin), five 6 mm through
holes along Z by round cuts (solid.cylinder) at (50,40) (the middle) and (30,40), (70,40), (50,20), (50,60); for the
matrix also an 8 mm hole by the Hole feature (solid.hole) at (15,70) and a 10 mm extrude-cut circle at (85,70) (each
told apart by its size). A drawing: base view Front at 1:2 at (140,180) and the view projected above it, where the
holes are circles ("projected-above", the view the fix's tries click in). On paper "right/left/top/bottom" are the
holes 10 mm (at 1:2) right of, left of, above and below the middle hole, as the commit's tests' rim() names them.

Each hole rim's point on paper is read from drawing.scene's own strokes (arcs of the view's group), checked with
drawing.scene.line (the engine's hit test the tools' click runs), and mapped to screen through ui.inspect's viewport
and sheet_page.visible_mm.

Groups of tries (agent, control channel; the checked step is always a real ui.click / ui.key, never engine.execute):
  fix (821e3506d0 on f664a3bd1f; fix-notes.md hands-on steps 1-6 and the commit's tests
  center_line_finish_keeps_each_line_and_the_tool_until_nothing_is_started and
  center_line_grows_a_line_turns_three_holes_into_a_pitch_circle_and_refuses_a_hole_on_neither):
    rclick-mark    ribbon Center Mark, middle then right rim: a mark at each click; right-click on empty paper: the
                   marks stay, the tool goes, no menu.
    rclick-line    ribbon Center Line, middle then right rim: the line is on the sheet at the 2nd click (before any
                   Finish); right-click: line kept, tool still open, no menu; right-click again: tool gone, no menu.
    grow-line      middle, right, left: one line through three, 3 marks; top: refused, the status line says the
                   hole is on neither, counts unchanged.
    finish-circle  left, top, right: a pitch circle placed by the clicks; bottom joins it (4 holes); the card's
                   Finish: kept, tool open; Ctrl+Z once: the circle is back to 3 holes; Finish again: tool gone. (The
                   Finish comes before the Ctrl+Z: an undo ends the set being made (centre_line.rs current()), so a
                   Finish after it would put the tool away at once.)
    escape-line    middle, right (a line placed), top (a pitch circle): Escape drops the PLACED set, taking its
                   records off the sheet (centre_line.rs clear_picks), the tool stays; Escape again: tool gone.
    why-shaded     (last) the projected view set Shaded (setup, engine.execute): a click on a rim names the shaded
                   view, on empty paper "No hole edge here", on the card's title "the tool's card"; nothing added.
  matrix (Center Mark by real clicks from the ribbon, unshaded views; one guarded try per cell, each printing
  "TRY matrix-<cell>: marks +N, status '...' [agent (control channel)]"): base and projected views; 1:1, 1:2 and
  2:1; a view right of the sheet's centre; a click near the card's edge and a hole under the card; the rim vs the
  hole's centre; the Hole feature's hole vs an extrude-cut circle; a click straight after the view is placed vs
  after it is drawn. Each cell records marks before/after, the status line, the hover and the engine's hit, and a
  shot; its views are taken off again by undo.
  old (the first diagnosis, 14 Dec morning): ribbon-mark, ribbon-line, ribbon-mark-zoom, start-*, menu-*, search-*,
    engine-* (engine.execute: UI faults apart from engine faults).
"""
import argparse, json, math, os, secrets, socket, struct, subprocess, sys, time, traceback
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
AGENT = "agent (control channel)"
parser = argparse.ArgumentParser(usage=__doc__)
parser.add_argument("exe")
parser.add_argument("label")
parser.add_argument("out")
parser.add_argument("port", type=int)
parser.add_argument("--groups", default="fix,matrix")
parser.add_argument("--setup", default=None)
parser.add_argument("--inspect", action="store_true")
args = parser.parse_args()
exe, label, out, port = args.exe, args.label, Path(args.out).resolve(), args.port
out.mkdir(parents=True, exist_ok=True)
control_file = out / f"{label}-control.json"
# Physical pixels from the Windows calls below (ClientToScreen), as the screenshots have them.
try:
    import ctypes
    ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
except Exception:
    pass

results = {"label": label, "exe": exe, "by": AGENT, "setup": {}, "tries": []}
app = None
if args.inspect:
    if not control_file.exists():
        sys.exit(f"no {control_file}: run --setup first")
    token = json.loads(control_file.read_text(encoding="utf-8"))["token"]
else:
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
    stderr_log = open(out / f"{label}-stderr.log", "w", encoding="utf-8")
    # The app's output goes to its log, never to ours: a setup leaves the app running, and a pipe it held would keep
    # the caller waiting. A setup's app is in a process group of its own, so it outlives this script.
    flags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0) if args.setup else 0
    app = subprocess.Popen([exe, "--control", str(port)], env=env, stdin=subprocess.DEVNULL, stdout=stderr_log,
                           stderr=stderr_log, creationflags=flags)
    results["pid"] = app.pid
    control_file.write_text(json.dumps({"port": port, "token": token, "pid": app.pid, "exe": exe}), encoding="utf-8")
    print("app pid", app.pid, "port", port, flush=True)

sock = None
for _ in range(120):
    if app is not None and app.poll() is not None:
        break
    try:
        sock = socket.create_connection(("127.0.0.1", port), timeout=5)
        break
    except OSError:
        if app is None:
            break
        time.sleep(1)
if sock is None:
    results["setup"]["error"] = f"no control channel (app exit {app.poll() if app else 'not started here'})"
    if app is not None:
        (out / f"{label}-results.json").write_text(json.dumps(results, indent=1), encoding="utf-8")
        if app.poll() is None:
            app.kill()
    sys.exit("no control channel")
sock.settimeout(300)
reader = sock.makefile("r", encoding="utf-8")
next_id = [0]
last_error = [None]


def call(method, params=None):
    """One request; the result, or None with the error kept in last_error[0]."""
    next_id[0] += 1
    msg = {"id": next_id[0], "method": method, "params": params or {}}
    if next_id[0] == 1:
        msg["token"] = token
    sock.sendall((json.dumps(msg) + "\n").encode())
    while True:
        line = reader.readline()
        if not line:
            raise ConnectionError("control channel closed")
        reply = json.loads(line)
        if reply.get("id") == next_id[0]:
            if "error" in reply or reply.get("ok") is False:
                last_error[0] = reply.get("error")
                print("ERROR", method, json.dumps(params)[:200], json.dumps(reply.get("error"))[:300], flush=True)
                return None
            last_error[0] = None
            return reply.get("result")


def run(command, params=None):
    return call("engine.execute", {"command": command, "params": params or {}})


def short(value, n=400):
    text = json.dumps(value, ensure_ascii=False, default=str)
    return text if len(text) <= n else text[:n] + "..."


# ---------------------------------------------------------------- window, shots, sheet geometry

PPP = [1.0]  # window pixels per point, from size_window


def png_size(path):
    with open(path, "rb") as f:
        head = f.read(24)
    return struct.unpack(">II", head[16:24])


def size_window(width, height):
    """The window at width x height pixels: ui.resize takes points, so each probe shot corrects by the scale."""
    probe = out / f"{label}-probe.png"
    asked, sent, last, got = (width, height), (width, height), None, None
    for _ in range(4):
        sent = asked
        call("ui.resize", {"width": asked[0], "height": asked[1]})
        time.sleep(1.5)
        if call("ui.screenshot", {"path": str(probe)}) is None or not probe.exists():
            return None
        got = png_size(probe)
        if abs(got[0] - width) <= 2 and abs(got[1] - height) <= 2:
            break
        if got == last:
            call("ui.window", {"action": "restore"})
        last = got
        ratio = got[0] / asked[0]
        asked = (round(width / ratio), round(height / ratio))
    probe.unlink(missing_ok=True)
    if got:
        PPP[0] = got[0] / sent[0]
    print("window px", got, "points asked", sent, "px per point", round(PPP[0], 4), flush=True)
    return got


def client_origin(pid):
    """The screen pixel of the top left of the app's window's client area (what ui.screenshot shows), by the PID's
    largest visible top-level window; None off Windows or when it is not found."""
    try:
        import ctypes
        from ctypes import wintypes
        user32 = ctypes.windll.user32
        found = []

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def each(hwnd, _):
            owner = wintypes.DWORD()
            user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
            if owner.value == pid and user32.IsWindowVisible(hwnd):
                r = wintypes.RECT()
                user32.GetClientRect(hwnd, ctypes.byref(r))
                found.append((r.right * r.bottom, hwnd))
            return True

        user32.EnumWindows(each, 0)
        if not found:
            return None
        hwnd = max(found)[1]
        pt = wintypes.POINT(0, 0)
        user32.ClientToScreen(hwnd, ctypes.byref(pt))
        return pt.x, pt.y
    except Exception:
        return None


def shot(name):
    path = out / f"{label}-{name}.png"
    call("ui.screenshot", {"path": str(path)})
    ok = path.exists()
    print("shot", path.name if ok else f"MISSING {path.name}", flush=True)
    return path.name if ok else None


def inspect():
    return call("ui.inspect") or {}


def page():
    return inspect().get("sheet_page") or {}


def settle(seconds=40):
    end = time.time() + seconds
    while time.time() < end:
        p = page()
        if p and not p.get("working") and not p.get("waiting_views"):
            break
        time.sleep(0.4)
    time.sleep(0.6)


def to_screen(state, x_mm, y_mm):
    vp, vis = state.get("viewport"), (state.get("sheet_page") or {}).get("visible_mm")
    if not vp or not vis:
        return None
    l, t, w, h = vp
    return l + (x_mm - vis[0]) / (vis[2] - vis[0]) * w, t + (vis[3] - y_mm) / (vis[3] - vis[1]) * h


def to_paper(state, sx, sy):
    vp, vis = state.get("viewport"), (state.get("sheet_page") or {}).get("visible_mm")
    if not vp or not vis:
        return None
    l, t, w, h = vp
    return [vis[0] + (sx - l) / w * (vis[2] - vis[0]), vis[3] - (sy - t) / h * (vis[3] - vis[1])]


def wait_handle(name, seconds=10):
    end = time.time() + seconds
    while time.time() < end:
        for h in call("ui.handles", {"prefix": name}) or []:
            if h.get("name") == name:
                return h
        time.sleep(0.4)
    return None


def handle_names(prefixes=("drawing:", "dialog:", "card:", "tool:")):
    names = []
    for h in call("ui.handles", {}) or []:
        n = str(h.get("name", ""))
        if n.startswith(prefixes) or "centre" in n or "center" in n or "finish" in n.lower() or "apply" in n.lower():
            names.append(n)
    return sorted(set(names))


def find_button(word):
    """A handle whose name has `word` (apply), the card's own first."""
    ribbon = ("button:", "toolbar:", "dropdown", "tab:", "menu:", "customize:", "panel:", "ribbon:")
    hits = [h for h in call("ui.handles", {}) or [] if word in str(h.get("name", "")).lower() and not str(h.get("name", "")).startswith(ribbon)]
    hits.sort(key=lambda h: (0 if h["name"].startswith(("dialog:", "drawing:")) else 1, h["name"]))
    return hits[0] if hits else None


def zoom_on(box, fill=0.6, most=6.0):
    """Paper box [x0, y0, x1, y1] (mm) about `fill` of the canvas, by wheel steps at the point that keeps its centre."""
    call("ui.view", {"view": "fit"})
    settle(10)
    state = inspect()
    sheet, vp = state.get("sheet_page") or {}, state.get("viewport")
    if not sheet or not vp:
        return None
    ppm, zoom0 = sheet["points_per_mm"], sheet["zoom"]
    k = min(fill * vp[2] / max((box[2] - box[0]) * ppm, 1.0), fill * vp[3] / max((box[3] - box[1]) * ppm, 1.0), most / max(zoom0, 1e-6))
    if k > 1.05:
        at = to_screen(state, (box[0] + box[2]) / 2, (box[1] + box[3]) / 2)
        delta, zoom, target = 40.0, zoom0, zoom0 * k
        for _ in range(80):
            call("ui.scroll", {"x": at[0], "y": at[1], "delta": delta})
            time.sleep(0.35)
            now = page().get("zoom", zoom)
            if now < zoom:
                delta = -delta
            zoom = now
            if zoom >= target * 0.95:
                break
        settle(10)
    return page().get("zoom")


# ---------------------------------------------------------------- what the drawing holds

def views():
    info = run("drawing.inspect", {}) or {}
    return [v for sheet in info.get("sheets") or [] for v in sheet.get("views") or []]


def scene():
    return run("drawing.scene", {"sheet": SHEET}) or {}


def centre_state():
    """Every centre record every view on the drawing lists, the scene's centre groups by kind, and the omitted
    annotations."""
    listed = {}
    for v in views():
        if not v.get("id"):
            continue
        got = run("drawing.view.inspect", {"view": v["id"]}) or {}
        for key in ("centre_marks", "centre_lines", "centre_circles"):
            listed.setdefault(key, []).extend(got.get(key) or [])
    sc = scene()
    groups = {}
    for g in (sc.get("scene") or {}).get("groups") or []:
        if "centre" in str(g.get("kind")) or "center" in str(g.get("kind")):
            groups[g["kind"]] = groups.get(g["kind"], 0) + 1
    return {"records": {k: sorted(v) for k, v in listed.items()}, "groups": groups,
            "failures": sc.get("annotation_failures") or []}


def count(state):
    return sum(len(v) for v in state["records"].values())


KINDS = (("marks", "centre_marks"), ("lines", "centre_lines"), ("circles", "centre_circles"))


def by_kind(state):
    return {short_name: len(state["records"].get(key) or []) for short_name, key in KINDS}


def text_of(status):
    """The status line's text from ui.inspect's `status` ({text, error} or null)."""
    return (status.get("text") if isinstance(status, dict) else status) or ""


def status_now():
    state = inspect()
    p = state.get("sheet_page") or {}
    return {"status": state.get("status"), "tool": state.get("tool"), "dialog": (state.get("dialog") or {}).get("title") if isinstance(state.get("dialog"), dict) else state.get("dialog"),
            "windows": state.get("windows"), "hover": p.get("hover"), "zoom": p.get("zoom")}


def messages_since(mark):
    got = (call("ui.messages") or {}).get("messages") or []
    return [m for m in got if (m.get("at") or 0) >= mark]


def scale_factor(value):
    """A view scale as a number, from "1:2", 0.5 or {factor | value | text: ...}."""
    if isinstance(value, bool):
        return None
    if isinstance(value, (int, float)):
        return float(value)
    if isinstance(value, dict):
        for key in ("factor", "value", "text"):
            got = scale_factor(value.get(key))
            if got:
                return got
        return None
    if isinstance(value, str) and ":" in value:
        a, b = value.split(":", 1)
        try:
            return float(a) / float(b)
        except ValueError:
            return None
    return None


# ---------------------------------------------------------------- the holes on paper

def walk_arcs(value, found):
    if isinstance(value, dict):
        if str(value.get("type")) == "arc" and "center" in value and "radius" in value:
            found.append(value)
        for v in value.values():
            walk_arcs(v, found)
    elif isinstance(value, list):
        for v in value:
            walk_arcs(v, found)


def xy(p):
    return (p["x"], p["y"]) if isinstance(p, dict) else (p[0], p[1])


_ID_DIGITS = b"0123456789abcdefghjkmnpqrstvwxyz"


def id_num(v):
    """An object id as the scene's integer: commands write ids as 13 Crockford base32 characters
    (crates/geom/src/ids.rs), the scene's "object" fields as the u64 itself (GMHW26, 14 Dec)."""
    if isinstance(v, int):
        return v
    if isinstance(v, str) and len(v) == 13:
        n = 0
        for b in v.encode("ascii", "replace"):
            k = _ID_DIGITS.find(bytes([b]))
            if k < 0:
                return v
            n = n * 32 + k
        return n
    return v


def rims_of(view_id, sc):
    """The round strokes of view `view_id` in the scene: [{centre, radius, rim}] one per circle, the rim point at the
    middle of its longest drawn arc, each checked with drawing.scene.line (the click's own engine hit test)."""
    box = next((o for o in sc.get("objects") or [] if id_num(o.get("object")) == id_num(view_id)), None)
    group = next((g for g in (sc.get("scene") or {}).get("groups") or [] if id_num(g.get("object")) == id_num(view_id) and g.get("kind") == "view"), None)
    if not group:
        return []
    arcs = []
    walk_arcs(group.get("items"), arcs)
    shift = (0.0, 0.0)
    if box and arcs:
        b = box.get("boundary_mm") or box["bounds_mm"]
        inside = lambda c: b["min"][0] - 1 <= c[0] <= b["max"][0] + 1 and b["min"][1] - 1 <= c[1] <= b["max"][1] + 1
        if not any(inside(xy(a["center"])) for a in arcs):
            # Centred on the view, as the cache keeps them: move them to the view's centre.
            shift = ((b["min"][0] + b["max"][0]) / 2, (b["min"][1] + b["max"][1]) / 2)
    circles = {}
    for a in arcs:
        cx, cy = xy(a["center"])
        cx, cy, r = cx + shift[0], cy + shift[1], a["radius"]
        key = (round(cx, 2), round(cy, 2), round(r, 2))
        if key not in circles or abs(a.get("sweep", 0)) > abs(circles[key]["sweep"]):
            mid = a.get("start", 0) + a.get("sweep", 0) / 2
            circles[key] = {"centre": [cx, cy], "radius": r, "sweep": a.get("sweep", 0),
                            "rim": [cx + r * math.cos(mid), cy + r * math.sin(mid)]}
    out_list = []
    for c in circles.values():
        hit = run("drawing.scene.line", {"sheet": SHEET, "point_mm": c["rim"], "band_mm": 0.5}) or {}
        c["engine_line"] = hit.get("line")
        c["engine_error"] = last_error[0]
        out_list.append(c)
    out_list.sort(key=lambda c: (c["centre"][0], c["centre"][1]))
    return out_list


def edge_of(circle):
    line = circle.get("engine_line") or {}
    src = line.get("source") or {}
    if src.get("kind") != "edge":
        return None
    return {"body": line.get("body"), "index": src.get("edge"), "path": line.get("occurrence") or []}


PATTERN = ("middle", "right", "left", "top", "bottom")


def named_holes(circles, s):
    """The design's holes among a view's circles at scale `s`: the five 6 mm ones by where they lie on paper round
    the middle one (middle, right, left, top, bottom), the Hole feature's 8 mm one (feature) and the extrude-cut
    10 mm one (cut)."""
    near = lambda c, r: abs(c["radius"] - r * s) <= 0.15 * s + 0.05
    seen, pattern = set(), []
    for c in circles:
        k = (round(c["centre"][0], 1), round(c["centre"][1], 1))
        if near(c, 3.0) and k not in seen:
            seen.add(k)
            pattern.append(c)
    found = {}
    if len(pattern) >= 5:
        mx = sum(c["centre"][0] for c in pattern) / len(pattern)
        my = sum(c["centre"][1] for c in pattern) / len(pattern)
        middle = min(pattern, key=lambda c: math.hypot(c["centre"][0] - mx, c["centre"][1] - my))
        others = [c for c in pattern if c is not middle]
        dx = lambda c: c["centre"][0] - middle["centre"][0]
        dy = lambda c: c["centre"][1] - middle["centre"][1]
        found.update(middle=middle, right=max(others, key=dx), left=min(others, key=dx), top=max(others, key=dy),
                     bottom=min(others, key=dy))
    for name, r in (("feature", 4.0), ("cut", 5.0)):
        hit = [c for c in circles if near(c, r)]
        if hit:
            found[name] = hit[0]
    return found


def view_holes(view_id, s):
    return named_holes(rims_of(view_id, scene()), s)


def holes_in(view_name, n=2):
    """`n` of a view's 6 mm holes (middle, right, left, top, bottom), else any `n` round strokes."""
    named = HOLES.get(view_name) or {}
    picked = [named[k] for k in PATTERN if k in named]
    return (picked or RIMS.get(view_name) or [])[:n]


# ---------------------------------------------------------------- the tool card

# The placing card's Finish (drawing_tool_panel.rs placing(): the footer's cancelling button, labelled
# "ui.drawing_panel.finish"); ui_kit actions.rs action_button publishes it as `dialog:<label>`. Its other handle,
# `dialog:cancel`, is any footer's Cancel, so it is never taken as Finish.
FINISH_HANDLE = "dialog:ui.drawing_panel.finish"
# English status texts (assets/locales/pending/drawing-centre-line-auto.json, drawing-hole-pick-misses.json).
ON_NEITHER = "on neither the center line nor the pitch circle"


def card_open():
    """Whether a placing tool's card is drawn: its Finish handle is (`dialog:card` is a rect, not a handle)."""
    return any(h.get("name") == FINISH_HANDLE for h in call("ui.handles", {"prefix": FINISH_HANDLE}) or [])


def card_box():
    """The open card's box on screen (points), estimated from its handles: the title band's centre, the close
    button near its right edge and Finish at its foot. None with no card."""
    hs = {}
    for h in call("ui.handles", {"prefix": "dialog:"}) or []:
        hs[h["name"]] = h
    title, finish, close = hs.get("dialog:title"), hs.get(FINISH_HANDLE), hs.get("dialog:close")
    if not (title and finish):
        return None
    xs = [h["x"] for h in hs.values()]
    right = close["x"] + 14 if close else max(xs) + 16
    left = min(2 * title["x"] - right, min(xs) - 8)
    return {"left": left, "right": right, "title_y": title["y"], "finish_y": finish["y"],
            "mid_y": (title["y"] + finish["y"]) / 2, "handles": sorted(hs)}


def menu_state():
    """The context menu's rows drawn last frame (`menu:<id>` handles) and what ui.menu says of it."""
    rows = sorted(str(h.get("name")) for h in call("ui.handles", {"prefix": "menu:"}) or [])
    described = call("ui.menu") or {}
    is_open = bool(rows) or described.get("open") is True
    return {"menu_handles": rows, "menu": short(described, 400), "menu_open": is_open}


def empty_paper():
    """A paper point (mm) with its screen point, clear of every scene object, inside the canvas and away from the
    tool's card; left of the sheet first (the card docks right, the title block sits bottom right)."""
    state = inspect()
    vp, vis = state.get("viewport"), (state.get("sheet_page") or {}).get("visible_mm")
    if not vp or not vis:
        return None
    boxes = [o.get("boundary_mm") or o.get("bounds_mm") for o in scene().get("objects") or []]
    boxes = [b for b in boxes if b and "min" in b and "max" in b]
    card = card_box()
    for fx in (0.12, 0.2, 0.3, 0.45, 0.6):
        for fy in (0.15, 0.85, 0.5, 0.3, 0.7):
            x, y = vis[0] + fx * (vis[2] - vis[0]), vis[1] + fy * (vis[3] - vis[1])
            if any(b["min"][0] - 4 <= x <= b["max"][0] + 4 and b["min"][1] - 4 <= y <= b["max"][1] + 4 for b in boxes):
                continue
            at = to_screen(state, x, y)
            if not (vp[0] + 10 <= at[0] <= vp[0] + vp[2] - 10 and vp[1] + 10 <= at[1] <= vp[1] + vp[3] - 10):
                continue
            if card and card["left"] - 20 <= at[0] <= card["right"] + 20 and card["title_y"] - 40 <= at[1] <= card["finish_y"] + 40:
                continue
            return [round(x, 1), round(y, 1)], at
    return None


# ---------------------------------------------------------------- one try

class Try:
    def __init__(self, name, how):
        self.name, self.how = name, how
        self.rec = {"name": name, "how": how, "by": AGENT, "steps": [], "shots": [], "checks": []}
        self.t0 = time.time() * 1000
        self.before = centre_state()
        self.before_kinds = by_kind(self.before)
        self.rec["before"] = self.before
        self.n = 0
        self.fails = []
        print(f"--- {name} [{AGENT}]: {how}", flush=True)

    def step(self, action, reply=None, error=None, **more):
        st = centre_state()
        entry = {"action": action, "reply": short(reply, 600) if reply is not None else None, "error": error,
                 "made_so_far": count(st) - count(self.before), "kinds": by_kind(st), "groups": st["groups"],
                 "failures": st["failures"][:6]}
        entry.update(status_now())
        entry.update(more)
        self.n += 1
        entry["shot"] = shot(f"{self.name}-{self.n}")
        self.rec["steps"].append(entry)
        print(f"  {action}: made {entry['made_so_far']} {entry['kinds']}, status {short(text_of(entry['status']), 200)}, hover {short(entry['hover'], 160)}"
              + (f", error {short(error, 200)}" if error else ""), flush=True)
        return entry

    def delta(self, entry):
        """(marks, lines, circles) made since the try began, at step `entry`."""
        return tuple(entry["kinds"][k] - self.before_kinds[k] for k, _ in KINDS)

    def check(self, ok, what):
        self.rec["checks"].append({"what": what, "ok": bool(ok)})
        print(f"  check {'ok  ' if ok else 'FAIL'} {what}", flush=True)
        if not ok:
            self.fails.append(what)

    def verdict(self):
        n = len(self.rec["checks"])
        return f"ok ({n} checks)" if not self.fails else f"FAIL ({len(self.fails)} of {n}): " + "; ".join(self.fails)

    def click_rim(self, circle):
        return click_point(self, circle["rim"], f"click rim r={circle['radius']:.2f}",
                           extra={"engine_line_here": circle.get("engine_line"), "card_handles": handle_names()})

    def press(self, word):
        if word == "finish":
            b = wait_handle(FINISH_HANDLE, 3)
            if not b:
                self.rec["no_finish"] = True
                return self.step("finish: no Finish handle", error=f"no {FINISH_HANDLE} handle (card handles {handle_names()})")
            reply, how = call("ui.click", {"x": b["x"], "y": b["y"]}), f"clicked {b['name']}"
        else:
            b = find_button(word)
            if b:
                reply, how = call("ui.click", {"x": b["x"], "y": b["y"]}), f"clicked {b['name']}"
            else:
                reply, how = call("ui.key", {"key": "Enter"}), f"no {word} handle: Enter"
        err = last_error[0]
        time.sleep(1.2)
        settle(10)
        return self.step(f"{word}: {how}", reply, err, card_handles=handle_names())

    def done(self, verdict=None):
        after = centre_state()
        made = count(after) - count(self.before)
        self.rec["after"] = after
        self.rec["made"] = made
        self.rec["messages"] = messages_since(self.t0)
        errors = [s["error"] for s in self.rec["steps"] if s.get("error")] + [m["text"] for m in self.rec["messages"] if m.get("error")]
        if verdict is None:
            if self.rec.get("no_finish"):
                verdict = f"FAIL: no Finish handle ({FINISH_HANDLE}) on the card; made {made}"
            elif made > 0:
                expect = self.rec.get("expect")
                verdict = f"made {made} object(s)" + (f" (expected {expect}: wrong place?)" if expect is not None and made != expect else "")
            elif errors:
                verdict = "error: " + short(errors[-1], 240)
            else:
                verdict = "nothing"
        self.rec["verdict"] = verdict
        results["tries"].append(self.rec)
        print(f"TRY {self.name}: {verdict} [{AGENT}]", flush=True)
        # Back to where it started, so the next try starts from the same drawing.
        for _ in range(8):
            if count(centre_state()) <= count(self.before):
                break
            run("edit.undo", {})
            settle(10)
        put_tool_away()


def fix_step(t, action, reply=None, error=None, **more):
    """A step that also records whether the card is open and the menu."""
    return t.step(action, reply, error, card_open=card_open(), **menu_state(), **more)


def click_point(t, paper, what, button="left", hover_wait=0.6, extra=None):
    """A real pointer click (or right-click) at paper point `paper` (mm): moved there, the hover left to settle
    (`hover_wait` s), clicked; then a step with the hover before the click and the messages it brought."""
    state = inspect()
    at = to_screen(state, *paper)
    if not at:
        return fix_step(t, f"{what}: no viewport", error="no viewport or visible_mm")
    page_then = state.get("sheet_page") or {}
    call("ui.move", {"x": at[0], "y": at[1]})
    if hover_wait:
        time.sleep(hover_wait)
    hover = page().get("hover") if hover_wait else page_then.get("hover")
    mark = time.time() * 1000
    params = {"x": at[0], "y": at[1]}
    if button != "left":
        params["button"] = button
    reply = call("ui.click", params)
    err = last_error[0]
    # Past the double-click time, so the next click is a click of its own.
    time.sleep(0.9)
    settle(10)
    more = dict(extra or {})
    more.update(hover_before_click=hover, page_before_click={k: page_then.get(k) for k in ("working", "waiting_views")},
                messages=[m.get("text") for m in messages_since(mark)])
    return fix_step(t, f"{what} ({button}) at paper {[round(v, 2) for v in paper]} screen {[round(v, 1) for v in at]}", reply, err, **more)


def click_hole(t, holes, name, where="rim"):
    return click_point(t, holes[name][where], f"click {name} hole's {where}",
                       extra={"engine_line_here": holes[name].get("engine_line")})


def click_paper(t, button="left"):
    """A click (or right-click) of the real pointer on empty paper."""
    spot = empty_paper()
    if not spot:
        return fix_step(t, f"{button} click on empty paper: none found", error="no empty paper point on screen")
    return click_point(t, spot[0], "empty paper", button=button, hover_wait=0.5)


def press_key(t, key, **mods):
    reply = call("ui.key", dict({"key": key}, **mods))
    err = last_error[0]
    time.sleep(0.8)
    settle(10)
    return fix_step(t, f"key {key} {mods or ''}".strip(), reply, err)


def press_finish(t):
    """The card's Finish by its own handle; with none the try fails (never Escape, never `dialog:cancel`)."""
    b = wait_handle(FINISH_HANDLE, 3)
    if not b:
        entry = fix_step(t, "finish: no Finish handle", error=f"no {FINISH_HANDLE} handle (card handles {handle_names()})")
        t.check(False, f"the card has its Finish ({FINISH_HANDLE})")
        return entry
    reply = call("ui.click", {"x": b["x"], "y": b["y"]})
    err = last_error[0]
    time.sleep(1.2)
    settle(10)
    return fix_step(t, f"finish: clicked {b['name']}", reply, err)


def put_tool_away():
    for _ in range(2):
        call("ui.key", {"key": "Escape"})
        time.sleep(0.4)
    call("ui.menu", {"close": True})
    call("ui.palette", {"open": False})
    time.sleep(0.3)


def ribbon_button(command):
    tab = wait_handle("tab:DRAWING ANNOTATE", 8)
    if tab:
        call("ui.click", {"x": tab["x"], "y": tab["y"]})
    else:
        call("ui.set", {"tab": "DRAWING ANNOTATE"})
    time.sleep(1.0)
    b = wait_handle(f"button:{command}", 8)
    if not b:
        names = [h.get("name") for h in call("ui.handles", {"prefix": "button:drawing."}) or []]
        return None, f"no ribbon button:{command} (buttons {names})"
    reply = call("ui.click", {"x": b["x"], "y": b["y"]})
    time.sleep(1.2)
    return reply, last_error[0]


# ---------------------------------------------------------------- the fix's checks (821e3506d0 on f664a3bd1f)

def start_fix(name, how, command, need):
    """A fix check's try on the plate's projected view, its tool started from the ribbon; (None, None) when the
    holes it needs are not found."""
    view = FIRST[0]
    holes = HOLES.get(view) or {}
    t = Try(name, f"{how} on the {view} view")
    t.rec["holes"] = {k: holes.get(k) for k in need}
    missing = [k for k in need if k not in holes]
    if missing:
        fix_step(t, "holes not found", error=f"no {missing} in {short(RIMS.get(view), 600)}")
        t.done(f"error: holes {missing} not found in the {view} view")
        return None, None
    call("ui.view", {"view": "fit"})
    settle(10)
    reply, err = ribbon_button(command)
    e = fix_step(t, f"start {command} from the ribbon", reply, err, card_handles=handle_names())
    t.check(e["card_open"], "the ribbon button opens the tool's card")
    return t, holes


def try_rclick_mark():
    t, h = start_fix("rclick-mark", "ribbon Center Mark, middle and right rims, right-click on empty paper", "drawing.centre_mark", ("middle", "right"))
    if not t:
        return
    e = click_hole(t, h, "middle")
    t.check(t.delta(e) == (1, 0, 0), f"1st click: a mark at once (made {t.delta(e)})")
    e = click_hole(t, h, "right")
    t.check(t.delta(e) == (2, 0, 0), f"2nd click: a 2nd mark at once (made {t.delta(e)})")
    e = click_paper(t, "right")
    t.check(t.delta(e) == (2, 0, 0), f"right-click: the marks stay (made {t.delta(e)})")
    t.check(not e["card_open"], "right-click: the tool is put away")
    t.check(not e["menu_open"], f"right-click: no menu ({e['menu_handles']})")
    t.done(t.verdict())


def try_rclick_line():
    t, h = start_fix("rclick-line", "ribbon Center Line, middle and right rims, right-click twice", "drawing.centre_line", ("middle", "right"))
    if not t:
        return
    e = click_hole(t, h, "middle")
    t.check(t.delta(e) == (0, 0, 0), f"1 hole makes nothing yet (made {t.delta(e)})")
    e = click_hole(t, h, "right")
    t.check(t.delta(e) == (2, 1, 0), f"the 2nd hole puts 2 marks and the line on the sheet, before any Finish (made {t.delta(e)})")
    e = click_paper(t, "right")
    t.check(t.delta(e) == (2, 1, 0), f"right-click keeps the line (made {t.delta(e)})")
    t.check(e["card_open"], "right-click with a line started keeps the tool open")
    t.check(not e["menu_open"], f"right-click: no menu ({e['menu_handles']})")
    e = click_paper(t, "right")
    t.check(t.delta(e) == (2, 1, 0), f"2nd right-click keeps the line (made {t.delta(e)})")
    t.check(not e["card_open"], "2nd right-click, nothing started: the tool is put away")
    t.check(not e["menu_open"], f"2nd right-click: no menu ({e['menu_handles']})")
    t.done(t.verdict())


def try_grow_line():
    t, h = start_fix("grow-line", "ribbon Center Line, middle, right, left (a longer line), then top (refused)", "drawing.centre_line",
                     ("middle", "right", "left", "top"))
    if not t:
        return
    click_hole(t, h, "middle")
    e = click_hole(t, h, "right")
    t.check(t.delta(e) == (2, 1, 0), f"middle + right: a line (made {t.delta(e)})")
    e = click_hole(t, h, "left")
    t.check(t.delta(e) == (3, 1, 0), f"left, in line: one line through the three, 3 marks (made {t.delta(e)})")
    e = click_hole(t, h, "top")
    said = [text_of(e["status"])] + [str(m) for m in e.get("messages") or []]
    t.check(any(ON_NEITHER in s for s in said), f"top: refused, the status line says it is on neither (status {short(text_of(e['status']), 160)})")
    t.check(t.delta(e) == (3, 1, 0), f"top: counts unchanged (made {t.delta(e)})")
    t.check(e["card_open"], "the tool stays open after the refusal")
    t.done(t.verdict())


def circle_holes(t):
    """How many holes the pitch circle made in this try passes through (drawing.center_circle.inspect), or None."""
    st = centre_state()
    old = set(t.before["records"].get("centre_circles") or [])
    new = [c for c in st["records"].get("centre_circles") or [] if c not in old]
    if not new:
        return None
    r = run("drawing.center_circle.inspect", {"circle": new[0]}) or {}
    holes = r.get("holes")
    if holes is None:
        holes = next((v.get("holes") for v in r.values() if isinstance(v, dict) and isinstance(v.get("holes"), list)), None)
    return len(holes) if isinstance(holes, list) else None


def try_finish_circle():
    t, h = start_fix("finish-circle", "ribbon Center Line, left, top, right (a pitch circle), bottom joins; Finish; Ctrl+Z; Finish",
                     "drawing.centre_line", ("left", "top", "right", "bottom"))
    if not t:
        return
    click_hole(t, h, "left")
    e = click_hole(t, h, "top")
    t.check(t.delta(e) == (2, 1, 0), f"left + top: a line (made {t.delta(e)})")
    e = click_hole(t, h, "right")
    n = circle_holes(t)
    t.check(t.delta(e) == (0, 0, 1) and n == 3, f"right, off the line: a pitch circle through 3, placed by the click (made {t.delta(e)}, holes {n})")
    e = click_hole(t, h, "bottom")
    n = circle_holes(t)
    t.check(t.delta(e) == (0, 0, 1) and n == 4, f"bottom, on the circle: joins it (made {t.delta(e)}, holes {n})")
    e = press_finish(t)
    n = circle_holes(t)
    t.check(t.delta(e) == (0, 0, 1) and n == 4, f"Finish keeps the circle (made {t.delta(e)}, holes {n})")
    t.check(e["card_open"], "Finish with a set started keeps the tool open")
    e = press_key(t, "Z", ctrl=True)
    n = circle_holes(t)
    t.check(t.delta(e) == (0, 0, 1) and n == 3, f"Ctrl+Z once: the circle is back to 3 holes (made {t.delta(e)}, holes {n})")
    e = press_finish(t)
    t.check(not e["card_open"], "Finish with nothing started puts the tool away")
    t.check(t.delta(e) == (0, 0, 1), f"and the circle stays (made {t.delta(e)})")
    t.done(t.verdict())


def try_escape_line():
    t, h = start_fix("escape-line", "ribbon Center Line, middle, right (a line), top (a pitch circle), Escape twice", "drawing.centre_line",
                     ("middle", "right", "top"))
    if not t:
        return
    click_hole(t, h, "middle")
    e = click_hole(t, h, "right")
    t.check(t.delta(e) == (2, 1, 0), f"middle + right: a line on the sheet (made {t.delta(e)})")
    e = click_hole(t, h, "top")
    t.check(t.delta(e) == (0, 0, 1), f"top, off the line: a pitch circle in its place (made {t.delta(e)})")
    e = press_key(t, "Escape")
    # centre_line.rs: the first Escape drops the set being made and takes its records off the sheet (clear_picks),
    # as the commit's test asserts ("Escape drops the line being made and keeps the tool", "taking it off the sheet").
    t.check(t.delta(e) == (0, 0, 0), f"Escape drops the placed set, taking it off the sheet (made {t.delta(e)})")
    t.check(e["card_open"], "Escape with a set started keeps the tool open")
    e = press_key(t, "Escape")
    t.check(not e["card_open"], "Escape with nothing started puts the tool away")
    t.check(t.delta(e) == (0, 0, 0), f"nothing left (made {t.delta(e)})")
    t.done(t.verdict())


def try_why_shaded():
    view_name = FIRST[0]
    view = VIEW_IDS.get(view_name)
    holes = HOLES.get(view_name) or {}
    if not view or "right" not in holes:
        t = Try("why-shaded", f"no view or no rim on {view_name}")
        return t.done("error: no view or no hole rim to click")
    # Setup, not the checked step: the view shaded with no edges, through the engine.
    styled = run("drawing.view.edit", {"view": view, "set": {"visual_style": "shaded"}})
    style_err = last_error[0]
    settle(30)
    t = Try("why-shaded", f"ribbon Center Mark on the {view_name} view shaded with no edges")
    t.rec["style_set"] = {"reply": short(styled, 300), "error": style_err,
                          "inspect": short(run("drawing.view.inspect", {"view": view}), 800)}
    call("ui.view", {"view": "fit"})
    settle(10)
    reply, err = ribbon_button("drawing.centre_mark")
    fix_step(t, "start the tool from the ribbon", reply, err, card_handles=handle_names())
    said = {"rim": click_hole(t, holes, "right"), "paper": click_paper(t, "left")}
    # A click on the card's title bar, press and release at one point (no drag).
    title = wait_handle("dialog:title", 3)
    if title:
        mark = time.time() * 1000
        reply = call("ui.click", {"x": title["x"], "y": title["y"]})
        err = last_error[0]
        time.sleep(1.0)
        settle(5)
        said["card"] = fix_step(t, f"click {title['name']} at screen {[round(title['x'], 1), round(title['y'], 1)]}", reply, err,
                                messages=[m.get("text") for m in messages_since(mark)])
    else:
        said["card"] = fix_step(t, "click the card's title: no dialog:title handle", error="no card handle")
    for key, text in {"rim": "shaded with no edges", "paper": "No hole edge here", "card": "tool's card"}.items():
        step = said.get(key) or {}
        seen = [text_of(step.get("status"))] + [str(m) for m in step.get("messages") or []]
        t.check(any(text in s for s in seen), f"{key}: the status line says '{text}' (status {short(text_of(step.get('status')), 120)})")
    t.check(t.delta(said["card"]) == (0, 0, 0), f"nothing added (made {t.delta(said['card'])})")
    t.done(t.verdict())
    # Back to its parent's style, as the projected view was made.
    run("drawing.view.edit", {"view": view, "set": {"visual_style": None}})
    settle(30)


# ---------------------------------------------------------------- the matrix (Center Mark, real clicks, unshaded)

# Each cell: the view ("plate": the plate's projected view; else (kind, looks, scale, centre on paper) of a view made
# for the cell, right of the sheet's centre), the hole clicked and where (its rim or its centre), an arrangement
# against the tool's card, and when the click comes after the view is placed.
RIGHT = (300, 175)
MATRIX = [
    {"name": "base-1to1", "view": ("base", "top", "1:1", RIGHT), "hole": "middle"},
    {"name": "base-1to2", "view": ("base", "top", "1:2", RIGHT), "hole": "middle"},
    {"name": "base-2to1", "view": ("base", "top", "2:1", (295, 170)), "hole": "middle"},
    {"name": "projected-1to2-left", "view": "plate", "hole": "middle"},
    {"name": "projected-1to1-right", "view": ("projected", "front", "1:1", (300, 95)), "hole": "middle"},
    {"name": "inside-centre", "view": "plate", "hole": "middle", "where": "centre"},
    {"name": "hole-feature", "view": "plate", "hole": "feature"},
    {"name": "extrude-cut", "view": "plate", "hole": "cut"},
    {"name": "card-edge", "view": ("base", "top", "1:1", RIGHT), "hole": "middle", "arrange": "card-edge"},
    {"name": "under-card", "view": ("base", "top", "1:1", RIGHT), "hole": "middle", "arrange": "under-card"},
    {"name": "fresh-view", "view": ("base", "top", "1:1", RIGHT), "hole": "middle", "timing": "fresh"},
    {"name": "redrawn-view", "view": ("base", "top", "1:1", RIGHT), "hole": "middle", "timing": "redrawn"},
]


def describe(cell):
    v = cell["view"]
    where = "the plate's projected view (1:2, left of centre)" if v == "plate" else f"a {v[0]} view looking {v[1]} at {v[2]}, centred at {v[3]} mm"
    extra = {"card-edge": ", moved so the rim is just left of the card's edge", "under-card": ", moved so the hole is under the card"}.get(cell.get("arrange"), "")
    timing = {"fresh": "; clicked straight after the view is placed (tool already in hand)",
              "redrawn": "; the view placed with the tool in hand, clicked after it is drawn"}.get(cell.get("timing"), "")
    return f"Center Mark from the ribbon, click the {cell['hole']} hole's {cell.get('where', 'rim')} in {where}{extra}{timing}"


def place_view(spec):
    """Makes the view of a cell (setup, engine.execute); its id and scale."""
    kind, looks, scale, at = spec
    s = scale_factor(scale) or 1.0
    made = run("drawing.view.base", {"sheet": SHEET, "view": looks, "scale": scale, "position_mm": list(at)}) or {}
    vid = made.get("view")
    if kind == "projected" and vid:
        vid = (run("drawing.view.projected", {"parent": vid, "side": "above"}) or {}).get("view")
    return vid, s


def take_views_back(n_views):
    for _ in range(8):
        if len(views()) <= n_views:
            break
        run("edit.undo", {})
        settle(10)


def arrange(vid, s, hole, how):
    """Moves view `vid` (engine.execute: setup) so hole `hole`'s rim lands just left of the open card's left edge
    (card-edge) or under the card (under-card). The card's box, and the hole after the move."""
    card = card_box()
    if not card:
        return None, None
    target = (card["left"] - 10, card["mid_y"]) if how == "card-edge" else ((card["left"] + card["right"]) / 2, card["mid_y"])
    paper = to_paper(inspect(), *target)
    c = view_holes(vid, s).get(hole)
    info = run("drawing.view.inspect", {"view": vid}) or {}
    at = ((info.get("place") or {}).get("at"))
    if not (paper and c and at):
        return card, None
    run("drawing.view.move", {"view": vid, "to_mm": [at[0] + paper[0] - c["rim"][0], at[1] + paper[1] - c["rim"][1]]})
    settle(40)
    card["target_screen"] = [round(v, 1) for v in target]
    return card, view_holes(vid, s).get(hole)


def matrix_cell(cell):
    n_views = len(views())
    try:
        matrix_try(cell)
    finally:
        put_tool_away()
        take_views_back(n_views)


def matrix_try(cell):
    name, hole, where, timing = "matrix-" + cell["name"], cell["hole"], cell.get("where", "rim"), cell.get("timing")
    call("ui.view", {"view": "fit"})
    settle(10)
    spec, vid, s, calibrated = cell["view"], None, 1.0, None
    if spec == "plate":
        vid, s = VIEW_IDS.get(FIRST[0]), VIEW_SCALE.get(FIRST[0], 0.5)
    elif timing == "fresh":
        # Where the hole lands: the view placed, read and taken off again; the same placement lands it there again.
        n_views = len(views())
        vid, s = place_view(spec)
        settle(40)
        calibrated = view_holes(vid, s).get(hole) if vid else None
        take_views_back(n_views)
    elif timing != "redrawn":
        vid, s = place_view(spec)
        settle(40)
    t = Try(name, describe(cell))
    t.rec["cell"] = cell
    reply, err = ribbon_button("drawing.centre_mark")
    e = fix_step(t, "start Center Mark from the ribbon", reply, err, card_handles=handle_names())
    status_before = text_of(e["status"])
    c = None
    if timing == "fresh":
        vid, s = place_view(spec)
        c = calibrated
    else:
        if timing == "redrawn":
            vid, s = place_view(spec)
            settle(40)
        if vid and cell.get("arrange"):
            t.rec["card"], c = arrange(vid, s, hole, cell["arrange"])
        elif vid:
            c = view_holes(vid, s).get(hole)
    t.rec["view"], t.rec["hole"] = vid, c
    if not c:
        fix_step(t, f"no {hole} hole found in view {vid}", error="hole not found")
        return t.done(f"error: no {hole} hole found (view {vid})")
    e = click_point(t, c[where], f"click {hole} hole's {where}", hover_wait=0.0 if timing == "fresh" else 0.6,
                    extra={"engine_line_at_rim": c.get("engine_line")})
    # The engine's hit at the clicked point, read after the click so that nothing comes between a fresh view and it.
    e["engine_hit_here"] = (run("drawing.scene.line", {"sheet": SHEET, "point_mm": c[where], "band_mm": 0.5}) or {}).get("line")
    made = t.delta(e)[0]
    t.rec.update(marks_before=t.before_kinds["marks"], marks_after=e["kinds"]["marks"], status_before=status_before)
    t.done(f"marks {made:+d}, status {text_of(e['status'])!r}")


# ---------------------------------------------------------------- the first diagnosis (group "old")

def try_tool(name, how, start, view_name, kind, finish_first=True, zoom=False):
    holes = holes_in(view_name)
    t = Try(name, f"{how} on the {view_name} view ({VIEW_KINDS.get(view_name)})")
    t.rec["holes"] = holes
    if len(holes) < 2:
        t.step("no two hole rims found in the scene", error=f"rims {short(RIMS.get(view_name), 600)}")
        return t.done("error: no two hole rims found to click (see holes)")
    if zoom:
        b = next((o for o in scene().get("objects") or [] if id_num(o.get("object")) == id_num(VIEW_IDS[view_name])), None)
        if b:
            bb = b.get("boundary_mm") or b["bounds_mm"]
            t.rec["zoom"] = zoom_on([bb["min"][0], bb["min"][1], bb["max"][0], bb["max"][1]])
    else:
        call("ui.view", {"view": "fit"})
        settle(10)
    reply, err = start()
    t.step("start the tool", reply, err, card_handles=handle_names())
    if kind == "mark":
        t.rec["expect"] = 2
        for c in holes:
            t.click_rim(c)
        t.press("finish")
    else:
        t.rec["expect"] = 1
        for c in holes:
            t.click_rim(c)
        if finish_first:
            t.press("finish")
            reply, err = start()
            t.step("start the tool again", reply, err, card_handles=handle_names())
            for c in holes:
                t.click_rim(c)
        t.press("apply")
        if count(centre_state()) == count(t.before):
            call("ui.key", {"key": "Enter"})
            time.sleep(1.0)
            settle(10)
            t.step("Enter", None, last_error[0])
    return t.done()


def start_ribbon(command):
    return lambda: ribbon_button(command)


def start_ui(command):
    def go():
        reply = call("ui.start", {"command": command})
        return reply, last_error[0]
    return go


def start_menu(command, view_name):
    def go():
        holes = holes_in(view_name)
        # Paper inside the view, away from its lines: halfway between the two holes, a little up.
        if holes:
            px = (holes[0]["centre"][0] + holes[-1]["centre"][0]) / 2
            py = holes[0]["centre"][1] + 0.6 * holes[0]["radius"] + 3
        else:
            px, py = 150, 150
        at = to_screen(inspect(), px, py)
        opened = call("ui.menu", {"x": at[0], "y": at[1]})
        err = last_error[0]
        menu = call("ui.menu") or {}
        items = [(i.get("id"), i.get("label"), i.get("enabled")) for i in menu.get("items") or []]
        print("  menu items", short(items, 600), flush=True)
        if err:
            return {"opened": opened, "items": items}, err
        picked = call("ui.menuPick", {"item": command})
        perr = last_error[0]
        if perr:
            picked = call("ui.menuPick", {"item": "Center Mark" if command.endswith("mark") else "Center Line"})
            perr = last_error[0] or perr if picked is None else None
        time.sleep(1.0)
        return {"items": items, "picked": picked}, perr
    return go


def start_search(command, text):
    def go():
        opened = call("ui.palette", {"text": text, "open": True})
        err = last_error[0]
        time.sleep(1.0)
        rows = [h.get("name") for h in call("ui.handles", {"prefix": "menu:"}) or []]
        row = wait_handle(f"menu:{command}", 3)
        if row:
            call("ui.click", {"x": row["x"], "y": row["y"]})
            how = f"clicked menu:{command}"
        else:
            call("ui.key", {"key": "Enter"})
            how = "no row for the command: Enter"
        time.sleep(1.2)
        return {"opened": short(opened, 300), "rows": rows, "how": how}, err
    return go


def try_engine():
    view_name = FIRST[0] if len(holes_in(FIRST[0])) >= 2 and all(edge_of(c) for c in holes_in(FIRST[0])) else None
    for kind in ("mark", "line", "holes"):
        t = Try(f"engine-{kind}", f"engine.execute on the {view_name} view ({VIEW_KINDS.get(view_name)})")
        if not view_name:
            t.step("no view with two engine-hit hole edges", error=short(RIMS, 800))
            t.done("error: no view with two engine-hit hole edges")
            continue
        # Three holes not in line (a pitch circle needs them off one line).
        named = HOLES.get(view_name) or {}
        holes = [named[k] for k in ("middle", "right", "top") if k in named] or holes_in(view_name, 3)
        edges = [edge_of(c) for c in holes]
        view = VIEW_IDS[view_name]
        if kind == "mark":
            t.rec["expect"] = 1
            params = {"view": view, "edge": edges[0], "overshoot_mm": 2.0}
            r = run("drawing.center_mark.add", params)
        elif kind == "line":
            t.rec["expect"] = 1
            centre = lambda e: {"centre": {"body": e["body"], "index": e["index"]}, "path": e["path"]}
            params = {"view": view, "a": centre(edges[0]), "b": centre(edges[1]), "overshoot_mm": 2.0}
            r = run("drawing.center_line.add", params)
        else:
            t.rec["expect"] = 3
            params = {"view": view, "holes": edges, "overshoot_mm": 2.0}
            r = run("drawing.center_marks.from_holes", params)
        err = last_error[0]
        settle(10)
        t.step(f"engine.execute {short(params, 300)}", r, err)
        t.done()
    # Automatic centre marks on the projected view: no ribbon or menu entry reaches them (read at the tag).
    view_name = view_name or FIRST[0]
    t = Try("engine-auto", f"drawing.auto_center_mark.set on the {view_name} view")
    if view_name in VIEW_IDS:
        r = run("drawing.auto_center_mark.set", {"view": VIEW_IDS[view_name], "enabled": True})
        err = last_error[0]
        settle(15)
        t.step("auto_center_mark.set enabled", r, err, auto_inspect=short(run("drawing.auto_center_mark.inspect", {"view": VIEW_IDS[view_name]}), 800))
        made = sum(t.rec["steps"][-1]["groups"].values()) - sum(t.before["groups"].values())
        verdict = f"made {made} object(s) (scene centre groups)" if made > 0 else ("error: " + short(err, 240) if err else "nothing")
        t.done(verdict)
        run("drawing.auto_center_mark.set", {"view": VIEW_IDS[view_name], "enabled": False})
        settle(10)
    else:
        t.done("error: no view")


# ---------------------------------------------------------------- setup

SHEET = "Sheet 1"
VIEW_IDS, VIEW_KINDS, VIEW_SCALE, RIMS, HOLES = {}, {}, {}, {}, {}
# The view the fix's tries click in.
FIRST = ["projected-above"]


def build_design(s):
    s["box"] = short(run("solid.box", {"length": 100, "width": 80, "height": 20, "corner": [0, 0, 0], "body_name": "Plate"}))
    for i, (x, y) in enumerate(((30, 40), (70, 40), (50, 20), (50, 60), (50, 40))):
        s[f"hole{i}"] = short(run("solid.cylinder", {"radius": 3, "height": 40, "base": [x, y, -10], "axis": "Z", "operation": "cut",
                                                     "targets": ["Plate"], "name": f"Hole {i}"}), 200)
    # The matrix's other two kinds of hole, told apart by size: the Hole feature's (8 mm) and an extrude cut's (10 mm).
    s["hole_feature"] = short(run("solid.hole", {"position": [15, 70, 20], "direction": [0, 0, -1], "diameter": 8, "depth": 30,
                                                 "name": "Drilled"}), 200)
    s["cut_sketch"] = short(run("sketch.create", {"plane": "XY", "name": "Cut Circle"}), 200)
    s["cut_circle"] = short(run("sketch.circle.center", {"center": [85, 70], "radius": 5}), 200)
    s["cut_finish"] = short(run("sketch.finish", {}), 200)
    s["cut"] = short(run("solid.extrude", {"sketch": "Cut Circle", "through_all": True, "direction": "symmetric", "operation": "cut",
                                           "name": "Round Cut"}), 200)


def setup():
    s = results["setup"]
    call("ui.prefs", {"language": "en"})
    s["window_px"] = size_window(1280, 720)
    s["help"] = short(call("ui.help"), 300)
    build_design(s)
    s["drawing"] = short(run("drawing.create", {}), 300)
    call("ui.workspace", {"workspace": "drawing"})
    front = run("drawing.view.base", {"sheet": SHEET, "view": "front", "scale": "1:2", "position_mm": [140, 180]}) or {}
    s["front"] = short(front, 300)
    fid = front.get("view")
    above = (run("drawing.view.projected", {"parent": fid, "side": "above"}) or {}) if fid else {}
    s["above"] = short(above, 300)
    for name, r in (("base-front", front), ("projected-above", above)):
        if r.get("view"):
            VIEW_IDS[name] = r["view"]
            VIEW_SCALE[name] = 0.5
    for v in views():
        for name, vid in VIEW_IDS.items():
            if v.get("id") == vid:
                VIEW_KINDS[name] = f"{v.get('kind')}, parent {v.get('parent')}, looks {v.get('view') or v.get('orientation')}"
    s["views"] = VIEW_KINDS
    settle(90)
    s["view_inspect"] = {name: short(run("drawing.view.inspect", {"view": vid}), 1500) for name, vid in VIEW_IDS.items()}
    s["drawing_inspect"] = short(run("drawing.inspect", {}), 3000)
    close_notice()
    run("view.browser", {"visible": False})
    call("ui.view", {"view": "fit"})
    settle(30)
    sc = scene()
    s["scene_views"] = sc.get("views")
    s["scene_failures"] = sc.get("annotation_failures")
    for name, vid in VIEW_IDS.items():
        RIMS[name] = rims_of(vid, sc)
        HOLES[name] = named_holes(RIMS[name], VIEW_SCALE[name])
        print(f"rims {name}: {[(round(c['radius'], 2), [round(v, 1) for v in c['centre']], (c.get('engine_line') or {}).get('source')) for c in RIMS[name]]}", flush=True)
        print(f"holes {name}: {sorted(HOLES[name])}", flush=True)
    s["rims"] = RIMS
    s["holes"] = {name: sorted(h) for name, h in HOLES.items()}
    s["sheet_page"] = short(page(), 800)
    s["shot"] = shot("0-setup")


def close_notice():
    for h in call("ui.handles", {"prefix": "toast:"}) or []:
        if str(h.get("name", "")).endswith(":close"):
            call("ui.click", {"x": h["x"], "y": h["y"]})
            time.sleep(0.5)


def guarded(name, fn):
    try:
        fn()
    except ConnectionError:
        raise
    except Exception as e:
        print(f"TRY {name}: error: driver {e!r} [{AGENT}]", flush=True)
        results["tries"].append({"name": name, "by": AGENT, "verdict": f"error: driver {e!r}", "trace": traceback.format_exc()})
        try:
            put_tool_away()
        except Exception:
            pass


# ---------------------------------------------------------------- the human half: --setup and --inspect

def where_on_screen(origin, x, y):
    """Window points -> {points, window_px, screen_px}."""
    wx, wy = x * PPP[0], y * PPP[0]
    got = {"points": [round(x, 1), round(y, 1)], "window_px": [round(wx), round(wy)]}
    if origin:
        got["screen_px"] = [round(origin[0] + wx), round(origin[1] + wy)]
    return got


def print_positions(origin, card, targets):
    """Prints and returns every position the human half needs."""
    found = {}
    state = inspect()

    def put(name, x, y):
        found[name] = where_on_screen(origin, x, y)
        f = found[name]
        print(f"POS {name}: points {f['points']} window_px {f['window_px']} screen_px {f.get('screen_px')}", flush=True)

    for name in ("tab:DRAWING ANNOTATE", "button:drawing.centre_mark", "button:drawing.centre_line"):
        h = wait_handle(name, 3)
        if h:
            put(name, h["x"], h["y"])
        else:
            print(f"POS {name}: not drawn", flush=True)
    spot = empty_paper()
    if spot:
        put("paper:empty", *spot[1])
    for key, h in (card or {}).items():
        put(f"card (when open) {key}", h["x"], h["y"])
    sc = scene()
    for v in views():
        vid = v.get("id")
        if not vid:
            continue
        s = scale_factor(((run("drawing.view.inspect", {"view": vid}) or {}).get("settings") or {}).get("scale")) or 1.0
        circles = rims_of(vid, sc)
        named = named_holes(circles, s)
        names = {id(c): n for n, c in named.items()}
        for i, c in enumerate(circles):
            hole = names.get(id(c), f"circle{i}")
            for where in ("rim", "centre"):
                at = to_screen(state, *c[where])
                if at:
                    scale = f"1:{1 / s:g}" if s < 1 else f"{s:g}:1"
                    put(f"view {vid} ({v.get('kind')}, {scale}) {hole} {where}", *at)
    for name, paper in targets.items():
        at = to_screen(state, *paper)
        if at:
            put(f"TARGET {name}", *at)
    return found


def open_card_positions():
    """The Center Mark card's handles while it is open (setup: the ribbon button by ui.click, then Escape)."""
    ribbon_button("drawing.centre_mark")
    time.sleep(0.8)
    got = {}
    for name in ("dialog:title", FINISH_HANDLE, "dialog:close"):
        h = wait_handle(name, 3)
        if h:
            got[name] = h
    box = card_box()
    put_tool_away()
    return got, box


def setup_case(case):
    names = ["plate"] + [c["name"] for c in MATRIX]
    if case not in names:
        print(f"SETUP {case}: unknown case; cases: {', '.join(names)}", flush=True)
        return
    setup()
    cell = next((c for c in MATRIX if c["name"] == case), None)
    targets, pending = {}, None
    if cell is None:
        print("SETUP plate: the 5-hole plate (fix-notes.md hands-on steps 1-6) on the projected view (1:2)", flush=True)
    else:
        print(f"SETUP {case}: {describe(cell)}", flush=True)
        hole, where = cell["hole"], cell.get("where", "rim")
        spec = cell["view"]
        if spec == "plate":
            c = (HOLES.get(FIRST[0]) or {}).get(hole)
        elif cell.get("timing") == "fresh":
            n_views = len(views())
            vid, s = place_view(spec)
            settle(40)
            c = view_holes(vid, s).get(hole) if vid else None
            take_views_back(n_views)
            pending = spec
        else:
            vid, s = place_view(spec)
            settle(40)
            c = view_holes(vid, s).get(hole) if vid else None
            if cell.get("arrange") and vid:
                ribbon_button("drawing.centre_mark")
                time.sleep(0.8)
                _, c = arrange(vid, s, hole, cell["arrange"])
                put_tool_away()
        if c:
            targets[f"{case}: {hole} {where}"] = c[where]
        else:
            print(f"SETUP {case}: the {hole} hole was not found", flush=True)
    # The sheet stays fitted as setup() left it: every position above and below is read on that camera.
    settle(10)
    card, box = open_card_positions()
    origin = client_origin(app.pid)
    print(f"WINDOW client area at screen px {origin}, {round(PPP[0], 4)} px per point", flush=True)
    found = print_positions(origin, card, targets)
    record = {"case": case, "origin": origin, "px_per_point": PPP[0], "card_box": box, "positions": found,
              "pid": app.pid, "port": port, "control_file": str(control_file), "setup": results["setup"]}
    shot(f"setup-{case}")
    if pending:
        print("SETUP fresh-view: waiting up to 180 s for the Center Mark card to open, then the view is placed at once", flush=True)
        end = time.time() + 180
        while time.time() < end and not card_open():
            time.sleep(0.3)
        if card_open():
            vid, _ = place_view(pending)
            print(f"PLACED view {vid} at {time.strftime('%H:%M:%S')}: click the TARGET now", flush=True)
            record["placed"] = vid
        else:
            print("SETUP fresh-view: the card did not open within 180 s; nothing placed", flush=True)
    (out / f"{label}-setup.json").write_text(json.dumps(record, indent=1, default=str), encoding="utf-8")
    print(f"SETUP done; the app stays open (pid {app.pid}, port {port}); read it back with --inspect", flush=True)


def inspect_mode():
    """Read-only: the counts, the status line, the tool and card, and any menu."""
    st = centre_state()
    k = by_kind(st)
    state = inspect()
    menu = menu_state()
    record = {"at": time.strftime("%Y-%m-%dT%H:%M:%S"), "kinds": k, "status": state.get("status"), "tool": state.get("tool"),
              "card_open": card_open(), "card": card_box(), "dialog": state.get("dialog"), "menu": menu,
              "hover": (state.get("sheet_page") or {}).get("hover")}
    print(f"INSPECT marks {k['marks']} lines {k['lines']} circles {k['circles']}", flush=True)
    print(f"INSPECT status {text_of(state.get('status'))!r}", flush=True)
    print(f"INSPECT tool {state.get('tool')!r}, card open {record['card_open']}", flush=True)
    print(f"INSPECT menu open {menu['menu_open']} {menu['menu_handles']}", flush=True)
    with open(out / f"{label}-inspect.jsonl", "a", encoding="utf-8") as f:
        f.write(json.dumps(record, default=str) + "\n")


# ---------------------------------------------------------------- run

if args.inspect:
    try:
        inspect_mode()
    finally:
        sock.close()
    sys.exit(0)

if args.setup:
    try:
        setup_case(args.setup)
    except Exception:
        print("setup error:", traceback.format_exc(), flush=True)
    finally:
        sock.close()
    # The app is left open on purpose, for the human half.
    sys.exit(0)

groups = set(args.groups.split(","))
results["groups"] = sorted(groups)
try:
    setup()
    if "fix" in groups:
        guarded("rclick-mark", try_rclick_mark)
        guarded("rclick-line", try_rclick_line)
        guarded("grow-line", try_grow_line)
        guarded("finish-circle", try_finish_circle)
        guarded("escape-line", try_escape_line)
    if "matrix" in groups:
        for cell in MATRIX:
            guarded(f"matrix-{cell['name']}", lambda cell=cell: matrix_cell(cell))
    if "old" in groups:
        first = FIRST[0]
        guarded("ribbon-mark", lambda: try_tool(f"ribbon-mark-{first}", "ribbon Center Mark", start_ribbon("drawing.centre_mark"), first, "mark"))
        guarded("ribbon-line", lambda: try_tool(f"ribbon-line-{first}", "ribbon Center Line, Finish then Apply", start_ribbon("drawing.centre_line"), first, "line"))
        guarded("ribbon-mark-zoom", lambda: try_tool(f"ribbon-mark-zoom-{first}", "ribbon Center Mark, zoomed on the view", start_ribbon("drawing.centre_mark"), first, "mark", zoom=True))
        guarded("start-mark", lambda: try_tool("start-mark", "ui.start drawing.centre_mark", start_ui("drawing.centre_mark"), first, "mark"))
        guarded("start-line", lambda: try_tool("start-line", "ui.start drawing.centre_line", start_ui("drawing.centre_line"), first, "line", finish_first=False))
        guarded("menu-mark", lambda: try_tool("menu-mark", "right-click menu Center Mark", start_menu("drawing.centre_mark", first), first, "mark"))
        guarded("menu-line", lambda: try_tool("menu-line", "right-click menu Center Line", start_menu("drawing.centre_line", first), first, "line", finish_first=False))
        guarded("search-mark", lambda: try_tool("search-mark", "command search Center Mark", start_search("drawing.centre_mark", "Center Mark"), first, "mark"))
        guarded("search-line", lambda: try_tool("search-line", "command search Center Line", start_search("drawing.centre_line", "Center Line"), first, "line", finish_first=False))
        guarded("engine", try_engine)
    if "fix" in groups:
        # Last: it shades the view (set back after it).
        guarded("why-shaded", try_why_shaded)
except ConnectionError as e:
    results["setup"]["connection"] = repr(e)
    print("control channel lost:", e, flush=True)
except Exception as e:
    results["setup"]["driver_error"] = traceback.format_exc()
    print("driver error:", repr(e), flush=True)
finally:
    (out / f"{label}-results.json").write_text(json.dumps(results, indent=1, ensure_ascii=False, default=str), encoding="utf-8")
    print("results", out / f"{label}-results.json", flush=True)
    try:
        call("app.quit", {"force": True, "ask": False})
    except Exception:
        pass
    for _ in range(10):
        if app.poll() is not None:
            break
        time.sleep(0.5)
    if app.poll() is None:
        app.kill()
    print("app exit", app.poll(), flush=True)
