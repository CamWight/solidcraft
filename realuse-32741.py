"""#32741 REAL-USE (18 Dec): a section view's cutting line edited with its grips and menu, tables placed and dragged
against the border and title block, a diameter shown as a linear dimension, a dimension's own text direction and a
placed symbol dragged, all on one real part's drawing.

The part (as realuse-33834.py): a bearing mounting plate, 160 x 100 x 12, its corner at the origin, a 50 mm boss 30
high at (80, 50), a 30 mm bore through, four 9 mm fixing holes 12 in from each corner, two 6 mm dowels at (40, 50) and
(120, 50). The drawing: the top view (base, 1:1), a view projected to its right, a full section through the bore along
y = 50, and a 3:1 detail of the section at the boss's corner. Then:
  1. the cutting line: dragged by the line itself (the whole cut moves, the section keeps its letter and place), its
     end grip dragged (the line tilts), Make Horizontal from the section's menu (level again), an arrow double-clicked
     (the section flips); each one undo step, each with pictures;
  2. tables: a parts list dragged to just above the title block (it lands flush on it), Revision Table placed with a
     click near the border's top-right corner (it lands in the corner), Revision Table started and Esc'd (nothing
     added);
  3. the bore's diameter shown as a horizontal linear dimension, and a length dimension's text set aligned;
  4. a placed symbol dragged on its own, one undo step;
  5. a small window.
Isolated profile; the window at 1280x720. Each check prints "CHECK <name>: PASS|FAIL <detail>".
usage: python -I realuse-32741.py <solidcraft.exe> <out dir> <port>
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
    # A command's change and the grips it moves are drawn some frames later: read before that, both are the old ones.
    time.sleep(0.5)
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


def handle(name):
    """The screen point of a handle drawn last frame (ui.at handle), or None."""
    at = call("ui.at", {"handle": name})
    if isinstance(at, dict):
        at = at.get("point") or at.get("at") or [at.get("x"), at.get("y")]
    return at if isinstance(at, list) and None not in at else None


def drag(a, b, steps=30):
    call("ui.drag", {"x0": a[0], "y0": a[1], "x1": b[0], "y1": b[1], "steps": steps})
    # The queue plays one step a frame: read or undone sooner, the drag is still held.
    time.sleep(steps / 30 + 0.6)
    settle()


def mm_of(pt):
    """Screen point `pt` on the sheet, in paper mm (screen_of's inverse)."""
    state = call("ui.inspect", {}) or {}
    vp, vis = state.get("viewport"), (state.get("sheet_page") or {}).get("visible_mm")
    l, t, w, h = vp
    return [round(vis[0] + (pt[0] - l) / w * (vis[2] - vis[0]), 2), round(vis[3] - (pt[1] - t) / h * (vis[3] - vis[1]), 2)]


ON_LINE = [None]


def cut_of(section):
    """The section's cutting line as its grips draw it: its two ends and its first arrow, in paper mm. The view's
    inspect and the drawing's carry no cutting line, so the grips are the line as the user sees it. The section
    is selected first (a click on its line) only when its grips aren't shown: a click on a selected line would
    toggle it off. Its label and place come from the view's inspect."""
    if handle("cut_end_0") is None and ON_LINE[0]:
        call("ui.click", {"x": ON_LINE[0][0], "y": ON_LINE[0][1]})
        time.sleep(0.4)
        settle()
    ends = [handle(n) for n in ("cut_end_0", "cut_end_1", "cut_arrow_0")]
    line = {"points": [mm_of(e) for e in ends[:2]] if None not in ends[:2] else None,
            "arrow": mm_of(ends[2]) if ends[2] else None}
    reply = run("drawing.view.inspect", {"view": section}) or {}
    if not shown_cut[0]:
        print("section cut", json.dumps(line)[:200], flush=True)
        shown_cut[0] = True
    return json.dumps(line, sort_keys=True), json.dumps(reply.get("label") or reply.get("letter"), sort_keys=True), json.dumps(reply.get("place"), sort_keys=True)


shown_cut = [False]


def points_of(cut_json):
    try:
        line = json.loads(cut_json)
        return line.get("points") if isinstance(line, dict) else None
    except ValueError:
        return None


def scene_boxes(want):
    """Bounds [min, max] of the sheet's objects whose kind has `want` in it (the kinds printed once)."""
    scene = run("drawing.scene", {"sheet": "Sheet 1"}) or {}
    objects = scene.get("objects", [])
    if not shown_kinds[0]:
        print("scene kinds", sorted({str(o.get("kind")) for o in objects}), flush=True)
        shown_kinds[0] = True
    found = []
    for o in objects:
        b = o.get("bounds_mm") or {}
        if want in str(o.get("kind", "")).lower() and b.get("min") and b.get("max"):
            found.append((o.get("object"), b["min"], b["max"]))
    return found


shown_kinds = [False]


def table_boxes():
    """Each table on the first sheet as (id, min, max) in paper mm: drawing.scene leaves tables out (#34900), so the ids
    come from drawing.inspect and each outline from drawing.table.inspect."""
    sheet = ((run("drawing.inspect", {}) or {}).get("sheets") or [{}])[0]
    found = []
    for tid in sheet.get("tables") or []:
        o = (run("drawing.table.inspect", {"table": tid}) or {}).get("outline_mm")
        if o and len(o) == 4:
            found.append((tid, [o[0], o[1]], [o[2], o[3]]))
    return found


def title_block_box(margins):
    """The title block on paper: anchored in the drawing border's lower-right corner, as wide and high as its cells
    (cell rects are relative to that corner). The border's inside comes from `margins` on the sheet's paper."""
    sheet = ((run("drawing.inspect", {}) or {}).get("sheets") or [{}])[0]
    cells = ((sheet.get("title_block") or {}).get("cells")) or []
    rects = [c.get("rect_mm") for c in cells if isinstance(c.get("rect_mm"), list) and len(c["rect_mm"]) == 4]
    size = sheet.get("size_mm") or [420, 297]
    if not rects:
        return None
    w, h = -min(r[0] for r in rects), max(r[3] for r in rects)
    right, bottom = size[0] - margins["right_mm"], margins["bottom_mm"]
    return ([right - w, bottom], [right, bottom + h])



def undo_back(name, was, now_fn):
    # Only a change is undone: an undo after a move that made no step would take back the step
    # before it (run 3 lost DETAIL B that way).
    if now_fn() == was:
        print(f"UNDO {name}: nothing changed, nothing undone", flush=True)
        return
    run("edit.undo", {})
    settle()
    # The undo lands on the next frame; wait up to 3 s for it before judging, and show any difference.
    now = now_fn()
    for _ in range(6):
        if now == was:
            break
        time.sleep(0.5)
        now = now_fn()
    diff = [f"{i}: {a[:140]} -> {b[:140]}" for i, (a, b) in enumerate(zip(was, now)) if a != b]
    if now != was:
        # A missing line here means the grips didn't show after the undo and a click on the line: the picture says why.
        shot(f"undo-{name}-differs")
        print("UNDO selection", json.dumps((call("ui.inspect") or {}).get("selection"))[:300], flush=True)
    check(f"{name}-one-undo-step", now == was, "; ".join(diff))


try:
    call("ui.resize", {"width": 1280, "height": 720})
    # The part.
    run("solid.box", {"length": 160, "width": 100, "height": 12, "body_name": "Mounting plate"})
    run("solid.cylinder", {"diameter": 50, "height": 30, "base": [80, 50, 12], "axis": "Z", "operation": "join", "targets": ["Mounting plate"]})
    run("solid.cylinder", {"diameter": 30, "height": 60, "base": [80, 50, -5], "axis": "Z", "operation": "cut", "targets": ["Mounting plate"], "name": "Bore"})
    for i, ((x, y), r) in enumerate([((12, 12), 4.5), ((148, 12), 4.5), ((12, 88), 4.5), ((148, 88), 4.5), ((40, 50), 3), ((120, 50), 3)]):
        run("solid.cylinder", {"radius": r, "height": 20, "base": [x, y, -4], "axis": "Z", "operation": "cut", "targets": ["Mounting plate"],
                               "name": f"Hole {i + 1}"})
    # The drawing.
    run("drawing.create", {})
    top = (run("drawing.view.base", {"sheet": "Sheet 1", "view": "top", "scale": "1:1", "position_mm": [120, 205]}) or {}).get("view")
    right = (run("drawing.view.projected", {"parent": top, "side": "right"}) or {}).get("view")
    line = {"kind": "full", "points": [[-10.0, 50.0], [170.0, 50.0]], "arrows": "left"}
    section = (run("drawing.view.section", {"parent": top, "line": line}) or {}).get("view")
    detail = (run("drawing.view.detail", {"parent": section, "boundary": {"circle": {"centre": [55, 12], "radius": 8}},
                                          "scale": "3:1", "place": {"at": [330, 115]}}) or {}).get("view")
    check("four-views", all([top, right, section, detail]), f"top {top} right {right} section {section} detail {detail}")
    check("settled", settle())
    # A computer with a 3D mouse shows a message to calibrate it, over the sheet in every picture: "Never show again".
    call("ui.click", {"x": 1119, "y": 636})
    time.sleep(1.0)
    shot("1-drawing")
    tx, ty = view_min(top, (160, 100)) or [40, 155]
    print(f"top view corner ({tx:.1f}, {ty:.1f})", flush=True)

    # 1a. The whole cut, dragged by its line where it runs past the plate's left edge.
    # Pressed mid-line over the plate (as the unit test presses), clear of the arrow and letter at
    # the line's end, where run 3 pressed and nothing moved. Selected first: the grips show only then.
    on_line = screen_of(tx + 20, ty + 50)
    ON_LINE[0] = on_line
    was = cut_of(section)
    check("cut-read", json.loads(was[0]).get("points") is not None, was[0])
    drag(on_line, screen_of(tx + 20, ty + 40))
    shot("2-cut-moved")
    now = cut_of(section)
    check("cut-moved", now[0] != was[0], f"{points_of(was[0])} -> {points_of(now[0])}")
    check("cut-keeps-letter-and-place", now[1:] == was[1:], f"{was[1:]} -> {now[1:]}")
    undo_back("cut-move", was, lambda: cut_of(section))

    # 1b. Selected, its far end's grip dragged up 12 mm: the line tilts.
    cut_of(section)
    end = handle("cut_end_1")
    check("end-grip-shown", end is not None, f"{end}")
    if end:
        up = screen_of(0, 0)[1] - screen_of(0, 12)[1]          # 12 paper mm, in screen points (y grows down)
        drag(end, [end[0], end[1] - up])
        shot("3-cut-end-dragged")
        tilted = cut_of(section)
        check("cut-end-moved", tilted[0] != was[0], f"{points_of(tilted[0])}")
        # 1c. Make Horizontal from the section's menu: level again, one more undo step.
        call("ui.menu", {"x": on_line[0], "y": on_line[1]})
        time.sleep(0.4)
        shot("4-section-menu")
        call("ui.menuPick", {"item": "Make Horizontal"})
        settle()
        shot("5-made-horizontal")
        level = points_of(cut_of(section)[0]) or []
        check("made-horizontal", len(level) == 2 and abs(level[0][1] - level[1][1]) < 0.05, f"{level}")
        run("edit.undo", {})
        undo_back("cut-end", was, lambda: cut_of(section))

    # 1d. An arrow double-clicked: the section looks the other way.
    cut_of(section)
    arrow = handle("cut_arrow_0")
    check("arrow-grip-shown", arrow is not None, f"{arrow}")
    if arrow:
        call("ui.click", {"x": arrow[0], "y": arrow[1], "double": True})
        settle()
        shot("6-section-flipped")
        check("section-flipped", cut_of(section)[0] != was[0], f"{cut_of(section)[0][:160]}")
        undo_back("flip", was, lambda: cut_of(section))
    call("ui.click", {"x": 1, "y": 1})

    # 2. Tables against the border and the title block. The border's inside is the paper less its margins:
    # drawing.inspect carries no border profile, so the default template's margins are used and named as assumed:
    # 10 mm on every side (no filing margin; run 5g's picture shows the left line 10 mm in, as the right and top are).
    margins = {"left_mm": 10.0, "right_mm": 10.0, "top_mm": 10.0, "bottom_mm": 10.0}
    print("border margins (assumed, template default)", json.dumps(margins), flush=True)
    size = (((run("drawing.inspect", {}) or {}).get("sheets") or [{}])[0]).get("size_mm") or [420, 297]
    dmin, dmax = (margins["left_mm"], margins["bottom_mm"]), (size[0] - margins["right_mm"], size[1] - margins["top_mm"])
    print(f"drawing border inside ({dmin[0]:.2f}, {dmin[1]:.2f}) - ({dmax[0]:.2f}, {dmax[1]:.2f})", flush=True)

    # 2a. A parts list dragged to 2 mm above the title block: it lands flush on the block's top.
    block = title_block_box(margins)
    before_tables = {o for o, _, _ in table_boxes()}
    run("drawing.table.add", {"sheet": "Sheet 1", "kind": "parts_list"})
    settle()
    tables = [t for t in table_boxes() if t[0] not in before_tables]
    if block and tables:
        bmin, bmax = block
        tid, tmin, tmax = tables[0]
        grab = screen_of((tmin[0] + tmax[0]) / 2, (tmin[1] + tmax[1]) / 2)
        # Its middle to where its bottom sits 2 mm above the block's top and its right side 1 mm in from the block's.
        to = (bmax[0] - (tmax[0] - tmin[0]) / 2 - 1, bmax[1] + 2 + (tmax[1] - tmin[1]) / 2)
        drag(grab, screen_of(*to))
        shot("7-parts-list-on-title-block")
        _, nmin, nmax = next((t for t in table_boxes() if t[0] == tid), (None, [0, 0], [0, 0]))
        check("parts-list-flush-on-title-block", abs(nmin[1] - bmax[1]) < 0.05, f"table bottom {nmin[1]:.2f}, block top {bmax[1]:.2f}")
        run("edit.undo", {})
        settle()
    else:
        check("parts-list-and-title-block", False, f"block {block} tables {len(tables)}")

    # 2b. Revision Table: the command adds it at once, in the border's bottom-left corner (dab1cc1fd7 kept main's one
    # click), and an undo takes it back.
    before_tables = {o for o, _, _ in table_boxes()}
    call("ui.start", {"command": "drawing.revision_table"})
    time.sleep(0.5)
    settle()
    shot("9-revision-table-placed")
    new = [t for t in table_boxes() if t[0] not in before_tables]
    check("revision-table-added", len(new) == 1, f"{len(new)}")
    if new:
        _, rmin, rmax = new[0]
        check("revision-table-in-the-corner", abs(rmin[0] - dmin[0]) < 0.05 and abs(rmin[1] - dmin[1]) < 0.05,
              f"table bottom-left ({rmin[0]:.2f}, {rmin[1]:.2f}), top-right ({rmax[0]:.2f}, {rmax[1]:.2f}), border corner ({dmin[0]:.2f}, {dmin[1]:.2f})")
    run("edit.undo", {})
    settle()
    check("revision-table-one-undo-step", {o for o, _, _ in table_boxes()} == before_tables, f"{len(before_tables)} tables before, {len(table_boxes())} now")
    run("edit.redo", {})
    settle()
    # 3. The bore's diameter as a horizontal linear dimension, and a length's text set aligned.
    lin = run("drawing.dimension.add", {"view": top, "kind": {"radial": {"edge": [95, 50, 42], "diameter": True, "linear": "horizontal"}}}) or {}
    rec = (run("drawing.dimension.inspect", {"dimension": lin.get("dimension")}) or {}) if lin.get("dimension") else {}
    check("diameter-shown-linear", "linear" in json.dumps(rec.get("record") or {}), f"{json.dumps(rec.get('record') or {})[:200]}")
    length = run("drawing.dimension.add", {"view": top, "kind": {"length": {"edge": [80, 0, 12]}}}) or {}
    if length.get("dimension"):
        run("drawing.dimension.edit", {"dimension": length["dimension"], "set": {"text_direction": "aligned"}})
        own = ((run("drawing.dimension.inspect", {"dimension": length["dimension"]}) or {}).get("record") or {}).get("text_direction")
        check("text-direction-aligned", own == "aligned", f"{own}")
    else:
        check("length-added", False, "")
    settle()
    shot("10-dimensions")

    # 4. A placed symbol dragged on its own: one undo step.
    # Each stroke's pieces run end to start, so the tick is two strokes from the one corner.
    pieces = [{"stroke": {"path": [{"type": "line", "a": [0, 0], "b": [8, 0]}], "line": "visible"}},
              {"stroke": {"path": [{"type": "line", "a": [0, 0], "b": [4, 6]}], "line": "visible"}},
              {"text": {"at": [5, 1], "content": [{"text": "Ra 1.6"}]}}]
    mark = (run("drawing.symbol.define", {"name": "Finish", "pieces": pieces}) or {}).get("symbol")
    placed = (run("drawing.symbol.place", {"symbol": mark, "anchor": {"sheet": "Sheet 1"}, "at": [60, 120]}) or {}).get("placement") if mark else None
    settle()
    if placed:
        where = lambda: json.dumps([b for b in scene_boxes("symbol") if b[0] == placed], sort_keys=True)
        was_s = where()
        drag(screen_of(62, 121), screen_of(92, 101))
        shot("11-symbol-dragged")
        check("symbol-moved", where() != was_s, f"{was_s[:120]} -> {where()[:120]}")
        undo_back("symbol", was_s, where)
        run("edit.redo", {})
        settle()
    else:
        check("symbol-placed", False, f"symbol {mark} placement {placed}")

    # 5. The whole sheet, and a small window.
    shot("12-sheet")
    call("ui.resize", {"width": 900, "height": 600})
    settle()
    shot("13-small-window")
finally:
    print("RESULT", "FAIL " + ",".join(failed) if failed else "PASS", flush=True)
    try:
        app.terminate()
    except Exception:
        pass
sys.exit(1 if failed else 0)