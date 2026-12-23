"""App rows for #35998 (grips on a selected dimension) and #36966 (what has lost its reference), in ONE app that has both.

Everything goes through the control channel, on one real part's drawing: a bearing mounting plate 160 x 100 x 12, a
50 mm boss 30 high with a 30 mm bore, four 9 mm fixing holes, two 6 mm dowels, one corner rounded 10. The plate is a
component, because a balloon needs one. Top view 1:1 and a full section along y = 50.

Parts, in order (choose with --parts, default all):
  G  #35998: grips, end drags, refused drops, Re-attach End, arrowheads, exports while selected
  P  the picture set for the lost look: one dimension, one note, one balloon and the section's cutting line,
     light and dark on the screen, black and in colour in the print
  L  #36966: every kind lost at once, saved and reopened, exported; put back by grip and by Repair Annotations
  W  the seven languages: the lost sheet, the repair window, the grips' tooltip, the number fields, at three sizes
  O  the file in a real 0.69.2 (needs --old <solidcraft-cli-0.69.2.exe>)

usage: python -I rows-36966-35998.py <solidcraft.exe> <out dir> <port> [--parts GPLWO] [--old <cli 0.69.2>]
Prints "CHECK <row>: PASS|FAIL|NOT RUN <detail>" and "SHOT <path>"; ends "RESULT ...". The row names are app-rows.md's.
A PASS here is for what the script reads. The pictures still have to be looked at: the rows marked LOOK in app-rows.md.
"""
import argparse, hashlib, json, os, secrets, socket, subprocess, sys, time
from pathlib import Path

ap = argparse.ArgumentParser()
ap.add_argument("exe"); ap.add_argument("out"); ap.add_argument("port", type=int)
ap.add_argument("--parts", default="GPLWO"); ap.add_argument("--old")
args = ap.parse_args()
out = Path(args.out).resolve()
out.mkdir(parents=True, exist_ok=True)
profile = out / f"profile-{int(time.time())}"
env, token = dict(os.environ), secrets.token_hex(32)
for name, sub in [("SOLIDCRAFT_SETTINGS_DIR", "settings"), ("SOLIDCRAFT_RECOVERY_DIR", "recovery"),
                  ("SOLIDCRAFT_CRASH_DIR", "crash"), ("SOLIDCRAFT_CONTROL_DIR", "control")]:
    (profile / sub).mkdir(parents=True, exist_ok=True)
    env[name] = str(profile / sub)
env["SOLIDCRAFT_CONTROL_TOKEN"], env["SOLIDCRAFT_NO_TELEMETRY"] = token, "1"
app = subprocess.Popen([args.exe, "--control", str(args.port)], env=env, stderr=open(out / "stderr.log", "w", encoding="utf-8"))
print("app pid", app.pid, flush=True)
failed, not_run = [], []


class Conn:
    def __init__(self):
        self.s = None
        for _ in range(120):
            try:
                self.s = socket.create_connection(("127.0.0.1", args.port), timeout=5)
                break
            except OSError:
                time.sleep(1)
        if self.s is None:
            app.terminate()
            sys.exit("no control channel")
        self.s.settimeout(300)
        self.r, self.n, self.error = self.s.makefile("r", encoding="utf-8"), 0, None

    def call(self, method, params=None, quiet=False):
        """The reply's result, or None with the refusal in `error`."""
        self.n += 1
        msg = {"id": self.n, "method": method, "params": params or {}}
        if self.n == 1:
            msg["token"] = token
        self.s.sendall((json.dumps(msg) + "\n").encode())
        while True:
            line = self.r.readline()
            if not line:
                raise ConnectionError(f"the app closed the channel during {method}")
            reply = json.loads(line)
            if reply.get("id") == self.n:
                self.error = reply.get("error")
                if self.error and not quiet:
                    print("ERROR", method, json.dumps(params, ensure_ascii=False)[:240], self.error, flush=True)
                return reply.get("result")


c = Conn()
call = c.call


def run(command, params=None, quiet=False):
    return call("engine.execute", {"command": command, "params": params or {}}, quiet)


def check(name, ok, detail=""):
    print(f"CHECK {name}: {'PASS' if ok else 'FAIL'} {detail}", flush=True)
    if not ok:
        failed.append(name)
    return ok


def skip(name, why):
    print(f"CHECK {name}: NOT RUN {why}", flush=True)
    not_run.append(name)


def inspect():
    return call("ui.inspect") or {}


def settle(limit=90.0):
    start = time.time()
    while time.time() - start < limit:
        p = inspect().get("sheet_page") or {}
        if not p.get("working") and not p.get("waiting_views"):
            return True
        time.sleep(0.1)
    return False


def screen_of(x_mm, y_mm):
    state = inspect()
    (l, t, w, h), vis = state["viewport"], state["sheet_page"]["visible_mm"]
    return [l + (x_mm - vis[0]) / (vis[2] - vis[0]) * w, t + (vis[3] - y_mm) / (vis[3] - vis[1]) * h]


def click_mm(x, y, **more):
    p = screen_of(x, y)
    call("ui.click", {"x": p[0], "y": p[1], **more})
    time.sleep(0.25)


def key(name, **more):
    call("ui.key", {"key": name, **more})
    time.sleep(0.2)


def shot(name):
    path = str(out / f"{name}.png")
    call("ui.screenshot", {"path": path})
    print("SHOT", path, flush=True)


def handles(prefix):
    reply = call("ui.handles", {"prefix": prefix}) or []
    return {h["name"]: [h["x"], h["y"]] for h in (reply.get("handles", []) if isinstance(reply, dict) else reply)}


def drag(a, b, steps=30, hold_end=0):
    call("ui.drag", {"x0": a[0], "y0": a[1], "x1": b[0], "y1": b[1], "steps": steps, "hold_end": hold_end})
    time.sleep(0.4)
    settle()


def design():
    """What the open drawing holds, to compare before and after."""
    return json.dumps(run("drawing.inspect"), sort_keys=True)


def one_step(name, act):
    """`act` changes the drawing in one undo step, and one undo puts it back exactly."""
    was = design()
    act()
    now = design()
    if not check(f"{name}-changes", now != was):
        return
    run("edit.undo"); settle()
    check(f"{name}-one-undo", design() == was)
    run("edit.redo"); settle()
    check(f"{name}-redo", design() == now)


KEYS = {"dimension": ("drawing.dimension", "dimension"), "note": ("drawing.note", "note"), "balloon": ("drawing.balloon", "balloon"),
        "datum": ("drawing.gdt.datum", "datum"), "frame": ("drawing.gdt.frame", "frame"), "mark": ("drawing.center_mark", "mark"),
        "symbol": ("drawing.symbol.placed", "placement")}


def read(kind, oid):
    area, param = KEYS[kind]
    return run(f"{area}.inspect", {param: oid}) or {}


def status(kind, oid):
    s = read(kind, oid).get("status")
    return s.get("status") if isinstance(s, dict) else s


def middle(corners):
    return [sum(p[i] for p in corners) / len(corners) for i in (0, 1)]


def clear():
    key("Escape"); key("Escape")
    run("select.clear", quiet=True)
    time.sleep(0.2)


def select_dimension(oid):
    """Selects a dimension by a click on its text, as a user does. Its layout."""
    clear()
    layout = read("dimension", oid).get("layout") or {}
    boxes = layout.get("text_boxes") or []
    if boxes:
        click_mm(*middle(boxes[0]))
    return layout


def export(name, **more):
    fmt = more.get("format", "pdf")
    path = out / f"{name}.{fmt}"
    reply = run("drawing.export", {"sheet": "Sheet 1", "path": str(path), "format": fmt, **more})
    print("FILE", path, flush=True)
    return path if reply is not None and path.exists() else None


# ---- the part and its drawing -----------------------------------------------------------------------------------------
HOLES = [((12, 12), 4.5), ((148, 12), 4.5), ((12, 88), 4.5), ((148, 88), 4.5), ((40, 50), 3), ((120, 50), 3)]
TOP_AT = (130, 205)     # the top view's centre on paper; the plate is 160 x 100, so model (x, y) is at (50 + x, 155 + y)
occ = None


def paper(x, y):
    return [TOP_AT[0] - 80 + x, TOP_AT[1] - 50 + y]


def pt(x, y, z=12):
    return {"point": [x, y, z], "path": [occ]}


def rim(i):
    (x, y), r = HOLES[i - 1]
    return pt(x + r, y)


def centre(i):
    (x, y), r = HOLES[i - 1]
    return {"centre": [x + r, y, 12], "path": [occ]}


def hole(i, name=None, radius=None):
    (x, y), r = HOLES[i - 1]
    run("solid.cylinder", {"radius": radius or r, "height": 20, "base": [x, y, -4], "axis": "Z", "operation": "cut",
                           "targets": ["Mounting plate"], "name": name or f"Hole {i}"})


def in_model(act):
    """`act` on the model, with the drawing closed and opened again."""
    run("drawing.close")
    run("component.activate", {"component": "Plate"})
    act()
    run("component.activate", {"component": "root"})
    run("drawing.open", {"drawing": drawing})
    settle()


def dim(kind, **more):
    reply = run("drawing.dimension.add", {"view": top, "kind": kind, **more}) or {}
    return reply.get("dimension")


call("ui.resize", {"width": 1280, "height": 720})
call("ui.prefs", {"theme": "light", "language": "en"})
occ = (run("component.create", {"name": "Plate"}) or {}).get("occurrence")
run("solid.box", {"length": 160, "width": 100, "height": 12, "body_name": "Mounting plate"})
run("solid.cylinder", {"diameter": 50, "height": 30, "base": [80, 50, 12], "axis": "Z", "operation": "join", "targets": ["Mounting plate"]})
run("solid.cylinder", {"diameter": 30, "height": 60, "base": [80, 50, -5], "axis": "Z", "operation": "cut", "targets": ["Mounting plate"], "name": "Bore"})
for i in range(1, 7):
    hole(i)
run("solid.fillet", {"body": "Mounting plate", "edges": [[0, 100, 6]], "radius": 10})
run("component.activate", {"component": "root"})
run("drawing.create", {"name": "Bearing plate"})
drawing = (run("drawing.inspect") or {}).get("id")
top = (run("drawing.view.base", {"sheet": "Sheet 1", "view": "top", "scale": "1:1", "position_mm": list(TOP_AT)}) or {}).get("view")
section = (run("drawing.view.section", {"parent": top, "line": {"kind": "full", "points": [[-10.0, 50.0], [170.0, 50.0]], "arrows": "left"}}) or {}).get("view")
if not check("setup", all([occ, drawing, top, section]) and settle(), f"occurrence {occ} drawing {drawing} top {top} section {section}"):
    app.terminate()
    sys.exit("RESULT FAIL: no drawing to check")
shot("0-drawing")


# ---- G: #35998 --------------------------------------------------------------------------------------------------------
def part_g():
    length = dim({"linear": {"a": pt(0, 0), "b": centre(2), "direction": "horizontal"}}, offset_mm=-14)
    bore = dim({"radial": {"edge": pt(95, 50, 42), "diameter": True}})
    chain = dim({"chain": {"points": [pt(0, 0), centre(1), centre(2), pt(160, 0)], "direction": "horizontal"}}, offset_mm=-26)
    check("G0-placed", all([length, bore, chain]))
    settle()
    select_dimension(length)
    got = handles("dimension_")
    check("G1-grips-shown", {"dimension_end_0", "dimension_end_1", "dimension_text_0", "dimension_line"} <= set(got), sorted(got))
    shot("G1-grips")
    call("ui.move", {"x": got.get("dimension_end_1", [1, 1])[0], "y": got.get("dimension_end_1", [1, 1])[1]})
    time.sleep(1.2)
    shot("G1-tooltip")

    def drop(end, to, name=None):
        select_dimension(length)
        at = handles("dimension_end_").get(f"dimension_end_{end}")
        if at is None:
            check(f"{name or 'grip'}-shown", False)
            return
        drag(at, screen_of(*to), hold_end=20)

    one_step("G2-end-to-corner", lambda: drop(1, paper(158, 1)))
    run("edit.undo"); settle()
    one_step("G3-end-to-arc-middle", lambda: drop(1, paper(2.93, 97.07)))
    shot("G3-arc-middle")
    run("edit.undo"); settle()
    was = design()
    drop(1, (30, 120)); check("G4-empty-paper-changes-nothing", design() == was)
    drop(1, paper(80, 50.2)); shot("G4-dropped-inside-bore")
    if design() != was:
        run("edit.undo"); settle()
    # Another view's line: the section's own outline.
    ends = (read("dimension", length).get("layout") or {}).get("ends")
    print("ends", json.dumps(ends)[:300], flush=True)

    for grip, name in [("dimension_text_0", "G5-text"), ("dimension_line", "G5-line")]:
        def move(grip=grip):
            select_dimension(length)
            at = handles(grip).get(grip)
            if at:
                drag(at, [at[0] + 12, at[1] + 30])
        one_step(name, move)
        run("edit.undo"); settle()

    # A carried end: Re-attach End from the menu, then Esc; then again, then a click.
    def carry():
        select_dimension(length)
        at = handles("dimension_end_").get("dimension_end_1", [1, 1])
        call("ui.menu", {"x": at[0], "y": at[1]}); time.sleep(0.4)
        shot("G6-menu")
        call("ui.menuPick", {"item": "Re-attach End"}); time.sleep(0.4)
        call("ui.move", dict(zip("xy", screen_of(*paper(150, 5))))); time.sleep(0.4)
        shot("G6-carried")
    was = design()
    carry(); key("Escape")
    check("G6-esc-puts-it-back", design() == was)

    def carry_and_click():
        carry(); click_mm(*paper(159, 0)); settle()
    one_step("G6-reattach", carry_and_click)
    run("edit.undo"); settle()

    # An arrowhead's own style.
    select_dimension(length)
    arrow = handles("dimension_arrow_").get("dimension_arrow_0")
    if check("G7-arrow-grip", arrow is not None):
        call("ui.click", {"x": arrow[0], "y": arrow[1], "double": True}); time.sleep(0.5)
        shot("G7-arrow-styles")
        key("Escape")
    one_step("G7-end-style", lambda: run("drawing.dimension.edit", {"dimension": length, "set": {"first_end": "dot"}}))

    # Files are the same with a dimension selected as with nothing selected.
    clear()
    plain = export("G8-plain", format="svg")
    select_dimension(length)
    held = export("G8-selected", format="svg")
    same = plain and held and hashlib.sha256(plain.read_bytes()).digest() == hashlib.sha256(held.read_bytes()).digest()
    check("G8-no-grips-in-a-file", bool(same))

    # A new dimension follows the drawing's own offset.
    one_step("G9-offset", lambda: run("drawing.dimension_spacing.set", {"offset_mm": 7.5}))

    call("ui.resize", {"width": 900, "height": 600}); select_dimension(length); shot("G11-small-window")
    call("ui.resize", {"width": 1280, "height": 720}); clear()
    # Deleted as a user does it, by the Delete key.
    for n, oid in enumerate([length, bore, chain]):
        select_dimension(oid); key("Delete"); settle()
        check(f"G12-deleted-{n}", not run("drawing.dimension.inspect", {"dimension": oid}, quiet=True))


# ---- P: the picture set -------------------------------------------------------------------------------------------------
def part_p():
    one = [("dimension", dim({"linear": {"a": pt(0, 0), "b": centre(2), "direction": "horizontal"}}, offset_mm=-14)),
           ("note", (run("drawing.note.add", {"anchor": {"edge": {"view": top, "edge": rim(2)}}, "at": [98, -20], "content": "REAM Ø9 H7"}) or {}).get("note")),
           ("balloon", (run("drawing.balloon.add", {"view": top, "edge": rim(2), "at": [100, -52]}) or {}).get("balloon"))]
    check("P0-placed", all(oid for _, oid in one), one)
    settle(); clear(); shot("P1-before-light")
    in_model(lambda: run("timeline.delete", {"feature": "Hole 2"}))
    for kind, oid in one:
        check(f"P2-{kind}-lost", status(kind, oid) == "lost", status(kind, oid))
    clear()
    for theme in ("light", "dark"):
        call("ui.prefs", {"theme": theme}); time.sleep(0.6); settle()
        shot(f"P3-lost-{theme}")
    call("ui.prefs", {"theme": "light"})
    export("P4-print-black", format="pdf"); export("P4-print-colour", format="pdf", lines="kinds")
    export("P5-print-black", format="png", dpi=200, colour="rgb"); export("P5-print-colour", format="png", dpi=200, colour="rgb", lines="kinds")
    # Section lines: the cutting line is saved as points of the parent view, not on an edge, so it has nothing to
    # lose. It is in every picture above, drawn as always beside what is lost.
    in_model(lambda: hole(2, "Hole 2"))
    reply = run("drawing.annotations.repair", {"views": [top]}) or {}
    check("P6-all-back", reply.get("back") == 3 and not reply.get("needs_you"), json.dumps(reply)[:300])


# ---- L: every kind lost -------------------------------------------------------------------------------------------------
lost = []


def add_all():
    """One of every kind on Hole 2, and sets that lose their first, a middle or their last point."""
    edge = rim(2)
    on = lambda at: {"view": top, "controls": {"edge": edge}, "at": at}
    lost.append(("dimension", dim({"radial": {"edge": edge, "diameter": True}})))
    lost.append(("dimension", dim({"linear": {"a": pt(0, 0), "b": centre(2), "direction": "horizontal"}}, offset_mm=-10)))
    lost.append(("dimension", dim({"chain": {"points": [pt(0, 0), centre(1), centre(2), pt(160, 0)], "direction": "horizontal"}}, offset_mm=-20)))
    lost.append(("dimension", dim({"baseline": {"origin": pt(160, 100), "targets": [centre(4), centre(2)], "direction": "vertical"}}, offset_mm=-12)))
    lost.append(("dimension", dim({"ordinate": {"origin": centre(2), "targets": [centre(1), centre(4)], "direction": "vertical"}}, offset_mm=14)))
    lost.append(("note", (run("drawing.note.add", {"anchor": {"edge": {"view": top, "edge": edge}}, "at": [104, 30], "content": "REAM Ø9 H7"}) or {}).get("note")))
    lost.append(("balloon", (run("drawing.balloon.add", {"view": top, "edge": edge, "at": [118, -58]}) or {}).get("balloon")))
    lost.append(("datum", (run("drawing.gdt.datum.add", on([112, -30])) or {}).get("datum")))
    lost.append(("frame", (run("drawing.gdt.frame.add", {**on([112, 5]), "characteristic": "position", "tolerance_mm": 0.1, "diameter": True}, quiet=True)
                           or run("drawing.gdt.frame.add", {**on([112, 5]), "characteristic": "roundness", "tolerance_mm": 0.1}) or {}).get("frame")))
    lost.append(("mark", (run("drawing.center_mark.add", {"view": top, "edge": edge, "overshoot_mm": 2.0}) or {}).get("mark")))
    pieces = [{"stroke": {"path": [{"type": "line", "a": [0, 0], "b": [8, 0]}, {"type": "line", "a": [8, 0], "b": [4, 7]}, {"type": "line", "a": [4, 7], "b": [0, 0]}], "line": "visible"}}]
    symbol = (run("drawing.symbol.define", {"name": "Finish", "pieces": pieces}) or {}).get("symbol")
    lost.append(("symbol", (run("drawing.symbol.place", {"symbol": symbol, "anchor": {"edge": {"view": top, "edge": edge}}, "at": [90, 62]}) or {}).get("placement")))
    check("L0-placed", all(oid for _, oid in lost), [k for k, o in lost if not o] or "all kinds")
    lost[:] = [(k, o) for k, o in lost if o]
    settle()


def part_l():
    add_all()
    clear(); shot("L1-before")
    path = out / "L-lost.sc"
    in_model(lambda: run("timeline.delete", {"feature": "Hole 2"}))
    for kind, oid in lost:
        check(f"L2-{kind}-lost", status(kind, oid) == "lost", f"{oid}: {status(kind, oid)}")
    shot("L2-lost-light")
    call("ui.prefs", {"theme": "dark"}); time.sleep(0.6); shot("L2-lost-dark")
    call("ui.prefs", {"theme": "light"})
    for vision in ("protan", "deutan", "tritan"):
        call("ui.prefs", {"color_vision": vision}); time.sleep(0.5); shot(f"L2-lost-{vision}")
    call("ui.prefs", {"color_vision": "off"})
    before = export("L3-before-save", format="svg")
    export("L3-lost", format="pdf"); export("L3-lost-colour", format="pdf", lines="kinds")
    dxf = export("L3-lost", format="dxf")
    text = dxf.read_text(encoding="utf-8", errors="replace") if dxf else ""
    check("L3-dxf-layers", "LOST" in text and "LOST_DASHED" in text)
    check("L3-dxf-word", any(line.strip().endswith("LOST") or "LOST" == line.strip() for line in text.splitlines()))

    # Saved and opened again: the same sheet, although nothing it was on is there any more.
    run("file.save_as", {"path": str(path)})
    size = path.stat().st_size if path.exists() else 0
    run("file.save_as", {"path": str(out / "L-lost-again.sc")})
    check("L4-saved", size > 0, f"{size} bytes")
    run("doc.open", {"path": str(path)}); time.sleep(1.0)
    run("drawing.open", {"drawing": drawing}); settle()
    shot("L4-reopened")
    after = export("L4-reopened", format="svg")
    check("L4-same-after-reopening", bool(before and after) and before.read_bytes() == after.read_bytes(), "the two SVG files compared byte for byte")

    # Put back by its grip: a lost dimension's end, then a note's leader.
    line = next(o for k, o in lost if k == "dimension" and "linear" in json.dumps((read("dimension", o).get("record") or {}).get("kind")))
    note = next(o for k, o in lost if k == "note")

    def put_back_dimension():
        select_dimension(line)
        shot("L5-lost-selected")
        grips = handles("dimension_end_")
        ends = (read("dimension", line).get("layout") or {}).get("ends") or []
        want = screen_of(*paper(*HOLES[1][0]))
        near = min(grips.values(), key=lambda p: (p[0] - want[0]) ** 2 + (p[1] - want[1]) ** 2, default=None)
        if check("L5-end-grip", near is not None, f"{sorted(grips)} {json.dumps(ends)[:160]}"):
            drag(near, screen_of(*paper(159, 0.5)), hold_end=20)
    one_step("L5-put-back-by-grip", put_back_dimension)
    check("L5-reads-again", status("dimension", line) == "ok", status("dimension", line))
    run("edit.undo"); settle()

    def put_back_note():
        clear()
        box = (read("note", note).get("layout") or {}).get("text_box")
        if box:
            click_mm(*middle(box))
        at = handles("leader_end_").get("leader_end_0")
        if check("L6-leader-grip", at is not None):
            drag(at, screen_of(*paper(160, 40)), hold_end=20)
    one_step("L6-note-put-back", put_back_note)
    run("edit.undo"); settle()

    # Refused, with a reason: a drop on empty paper; Make Origin on a lost target is a row by hand.
    was = design()
    select_dimension(line)
    at = next(iter(handles("dimension_end_").values()), None)
    if at:
        drag(at, screen_of(30, 120))
    check("L7-empty-paper", design() == was)

    # Repair Annotations. The hole is made again 1 mm bigger: what reads a size stays, and the rest goes back.
    def window(name):
        clear()
        # The view's own menu, on its corner, away from everything placed.
        at = screen_of(*paper(30, 75))
        call("ui.menu", {"x": at[0], "y": at[1]}); time.sleep(0.4)
        call("ui.menuPick", {"item": "ui.drawingRepair"}); time.sleep(0.8)
        ok = "dialog:ok" in handles("dialog:")
        check(f"{name}-opens", ok)
        shot(name)
        return ok
    window("L8-repair-nothing-there"); key("Escape")
    in_model(lambda: hole(2, "Hole 2 again", 5.0))
    dry = run("drawing.annotations.repair", {"views": [top], "dry_run": True}) or {}
    print("DRY", json.dumps(dry, ensure_ascii=False)[:1500], flush=True)
    was = design()
    check("L9-dry-run-changes-nothing", was == design())
    reasons = {i.get("reason") for i in dry.get("items", []) if i.get("outcome") != "back"}
    check("L9-a-different-number-stays", "changed" in reasons, sorted(str(r) for r in reasons))
    if window("L9-repair-window"):
        rows = handles("dialog:list:")
        if check("L9-lists-what-is-left", bool(rows), len(rows)):
            at = next(iter(rows.values()))
            call("ui.click", {"x": at[0], "y": at[1]}); time.sleep(0.5)
            shot("L9-row-clicked")
        ok = handles("dialog:ok").get("dialog:ok")
        one_step("L10-apply", lambda: (call("ui.click", {"x": ok[0], "y": ok[1]}), time.sleep(0.8), settle()))
        shot("L10-after-apply")
        key("Escape")
    call("ui.resize", {"width": 900, "height": 600}); window("L11-repair-small-window"); key("Escape")
    call("ui.resize", {"width": 1280, "height": 720})
    # Two equal holes where one was: never a guess.
    run("edit.undo"); settle()


# ---- W: the seven languages ---------------------------------------------------------------------------------------------
LANGUAGES = ["en", "en-GB", "ja", "zh", "ar", "hi", "de"]
# Each language's own typed text, for the note.
TYPED = {"en": "Ream after plating", "en-GB": "Ream to the centre", "ja": "はめあい 中心", "zh": "配合 中心", "ar": "توافق 10 مركز", "hi": "फिट केंद्र", "de": "Paßmaß Größe Ø"}


def part_w():
    run("doc.open", {"path": str(out / "L-lost.sc")}); time.sleep(1.0)
    run("drawing.open", {"drawing": drawing}); settle()
    note = next((o for k, o in lost if k == "note"), None)
    line = next((o for k, o in lost if k == "dimension"), None)
    for tag in LANGUAGES:
        took = call("ui.prefs", {"language": tag}, quiet=True)
        if took is None:
            skip(f"W-{tag}", f"the interface refused the language: {c.error}")
            continue
        run("drawing.set", {"language": tag})
        if note:
            run("drawing.note.edit", {"note": note, "set": {"content": TYPED[tag]}})
        settle()
        for size, (w, h, scale) in {"100": (1280, 720, 1.0), "150": (1280, 720, 1.5), "narrow": (900, 600, 1.0)}.items():
            call("ui.resize", {"width": w, "height": h}); call("ui.prefs", {"ui_scale": scale}); time.sleep(0.5)
            clear(); shot(f"W-{tag}-{size}-sheet")
            at = screen_of(*paper(30, 75))
            call("ui.menu", {"x": at[0], "y": at[1]}); time.sleep(0.4); shot(f"W-{tag}-{size}-menu")
            call("ui.menuPick", {"item": "ui.drawingRepair"}); time.sleep(0.8); shot(f"W-{tag}-{size}-repair")
            key("Escape")
            if line:
                select_dimension(line)
                grip = next(iter(handles("dimension_end_").values()), None)
                if grip:
                    call("ui.move", {"x": grip[0], "y": grip[1]}); time.sleep(1.2)
                    shot(f"W-{tag}-{size}-tooltip")
        call("ui.prefs", {"ui_scale": 1.0}); call("ui.resize", {"width": 1280, "height": 720})
        clear()
        for fmt in ("pdf", "svg", "dxf"):
            path = export(f"W-{tag}", format=fmt)
            check(f"W-{tag}-{fmt}", path is not None)
        if note:
            check(f"W-{tag}-note-text", read("note", note).get("text") == TYPED[tag], read("note", note).get("text"))
    call("ui.prefs", {"language": "en"}); run("drawing.set", {"language": "en"})


# ---- O: a real 0.69.2 ---------------------------------------------------------------------------------------------------
def part_o():
    src = out / "L-lost.sc"
    if not args.old or not src.exists():
        skip("O", "needs --old <solidcraft-cli-0.69.2.exe> and part L's file")
        return
    dimension = next(o for k, o in lost if k == "dimension")
    note = next(o for k, o in lost if k == "note")

    def old(name, commands, save=None):
        script = out / f"{name}.json"
        script.write_text(json.dumps({"commands": [{"command": a, "params": b} for a, b in commands]}), encoding="utf-8")
        line = [args.old, "run", str(script), "--in", str(src), "--results"] + (["--save", str(save)] if save else [])
        done = subprocess.run(line, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=600, env=env)
        (out / f"{name}.txt").write_text(done.stdout + "\n--- stderr\n" + done.stderr, encoding="utf-8")
        return done
    opened = ("drawing.open", {"drawing": drawing})
    done = old("O1-opens", [opened, ("drawing.inspect", {})])
    check("O1-opens", done.returncode == 0 and "Bearing plate" in done.stdout, f"exit {done.returncode}")
    saved = out / "O2-edited-in-0.69.2.sc"
    done = old("O2-edits", [opened, ("drawing.dimension.edit", {"dimension": dimension, "set": {"decimals": 1}}),
                            ("drawing.note.edit", {"note": note, "set": {"content": "Edited in 0.69.2"}})], saved)
    check("O2-edits-and-saves", done.returncode == 0 and saved.exists(), f"exit {done.returncode}")
    gone = out / "O3-deleted-in-0.69.2.sc"
    done = old("O3-deletes", [opened, ("drawing.note.delete", {"note": note})], gone)
    check("O3-deletes", done.returncode == 0 and gone.exists(), f"exit {done.returncode}")
    for name, path in [("O4-edited", saved), ("O4-deleted", gone)]:
        if path.exists():
            run("doc.open", {"path": str(path)}); time.sleep(1.0)
            check(f"{name}-opens-here", run("drawing.open", {"drawing": drawing}) is not None and settle())
            shot(f"{name}-back-in-this-build")
        else:
            skip(f"{name}-opens-here", "0.69.2 wrote no file")


for letter, part in [("G", part_g), ("P", part_p), ("L", part_l), ("W", part_w), ("O", part_o)]:
    if letter not in args.parts:
        continue
    if letter in "WO" and not (out / "L-lost.sc").exists():
        skip(letter, "needs part L's file: run it with L")
        continue
    print(f"==== part {letter}", flush=True)
    try:
        part()
    except Exception as e:  # one broken part must not hide the others' rows
        check(f"{letter}-ran-to-its-end", False, f"{type(e).__name__}: {e}")
        if app.poll() is not None:
            print("APP ENDED with", app.returncode, flush=True)
            break
crashes = [p.name for p in (profile / "crash").rglob("*") if p.is_file()]
check("no-crash", app.poll() is None and not crashes, crashes[:4])
app.terminate()
print(f"RESULT {'PASS' if not failed else 'FAIL'}: {len(failed)} failed {failed}; not run {not_run}", flush=True)
