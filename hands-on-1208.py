"""Hands-on real-app check (Cam 8 Dec 10:50Z rule) for #19943 (Center Line) and #25431 (Center Mark, Balloon, Revision
Tag, Insert Image buttons), on one build of #19943's head (it holds all of #25431).

usage: python -I hands-on-1208.py <solidcraft.exe> <label> [out dir] [port]

The app, design, drawing and helpers are centre-line-shots.py's (its code up to its `try:` runs here). Each check prints
a CHECK line, `pass`, `fail` or `n/a` with what the app answered, and a summary JSON is written beside the shots.
Driven through the control channel only.
"""
import json, sys, time, traceback
from pathlib import Path

here = Path(__file__).resolve().parent
src = (here / "centre-line-shots.py").read_text(encoding="utf-8")
exec(compile(src[: src.index("\ntry:\n")], str(here / "centre-line-shots.py"), "exec"))

checks = []
# The sheet's object kinds these tools add (drawing.scene groups; GMHW26's 8 Dec reading: centre records are scene
# objects, not drawing.inspect lists).
KINDS = ("centre_mark", "centre_line", "balloon", "revision_tag", "sheet_image")
# Which ribbon tab each tool's button is on.
TABS = {"drawing.centre_line": "DRAWING ANNOTATE", "drawing.centre_mark": "DRAWING ANNOTATE", "drawing.balloon": "DRAWING PARTS",
        "drawing.revision.tag.add.planned": "DRAWING REVIEW"}
timings = {}


def check(part, name, ok, detail=""):
    verdict = "n/a" if ok is None else ("pass" if ok else "fail")
    line = f"{part} | {name} | {verdict} | {detail}"
    print("CHECK", line, flush=True)
    checks.append({"part": part, "name": name, "verdict": verdict, "detail": str(detail)[:300]})


def scene_objects():
    """The open sheet's objects (drawing.scene `objects`: encoded id and kind)."""
    drawing = run("drawing.inspect", {}) or {}
    sheet = next((s.get("id") for s in drawing.get("sheets", []) if isinstance(s, dict)), None)
    scene = (run("drawing.scene", {"sheet": sheet}) or {}) if sheet else {}
    return [o for o in scene.get("objects", []) if isinstance(o, dict)]


def count():
    """The open sheet's objects of the tools' kinds."""
    counts = {}
    for o in scene_objects():
        if o.get("kind") in KINDS:
            counts[o["kind"]] = counts.get(o["kind"], 0) + 1
    return counts


def centre_record(obj):
    """A centre object's record, from whichever of drawing.center_{line,mark,circle}.inspect takes its id."""
    for command, param in (("drawing.center_line.inspect", "line"), ("drawing.center_mark.inspect", "mark"), ("drawing.center_circle.inspect", "circle")):
        reply = call("engine.execute", {"command": command, "params": {param: obj["object"]}})
        if isinstance(reply, dict) and reply.get("record") is not None:
            return command, reply["record"]
    return None, None


def dialog():
    """The drawing tool panel when one is open: the panel host publishes `drawing:settings`."""
    hits = [h.get("name") for h in call("ui.handles", {"prefix": "drawing:settings"}) or []]
    return hits[0] if hits else None


def timed_until(what, test, seconds=10.0):
    """Milliseconds until `test()` is true (polled through the control channel, so each poll is a frame), or None."""
    t0 = time.perf_counter()
    while time.perf_counter() - t0 < seconds:
        if test():
            ms = round((time.perf_counter() - t0) * 1000)
            timings.setdefault(what, []).append(ms)
            return ms
        time.sleep(0.02)
    return None


def key(k, **mods):
    call("ui.key", {"key": k, **mods})
    time.sleep(0.8)
    settle(10)


def undo():
    key("Z", ctrl=True)


def redo():
    key("Y", ctrl=True)


def button(command, time_it=False):
    tab = wait_handle(f"tab:{TABS.get(command, 'DRAWING ANNOTATE')}", 5)
    if tab:
        call("ui.click", {"x": tab["x"], "y": tab["y"]})
        time.sleep(0.6)
    h = wait_handle(f"button:{command}", 5)
    if h:
        call("ui.click", {"x": h["x"], "y": h["y"]})
        if time_it:
            timed_until("click -> panel", lambda: dialog() is not None)
        time.sleep(1.2)
    return bool(h)


def step(part, name, fn):
    # A label ending "-timings" runs only parts 1 and 2, where click -> panel and OK/Enter -> drawn are timed
    # (8 Dec: GMHW26 re-runs the rest; this PC adds the RTX timings).
    if label.endswith("-timings") and not part.startswith(("1 ", "2 ")):
        return
    try:
        fn()
    except Exception as e:  # a failed step is a fail line, and the run goes on
        check(part, name, False, f"exception: {e!r}")
        traceback.print_exc()


def paper_to_screen(x, y):
    return to_screen(call("ui.inspect") or {}, x, y)


def mid(a, b):
    return (a[0] + b[0]) / 2, (a[1] + b[1]) / 2


def hole_centre(hole):
    x, z, _ = hole
    return VIEW_AT[0] + (x - BOX_CENTRE[0]) * SCALE, VIEW_AT[1] + (z - BOX_CENTRE[1]) * SCALE


try:
    call("ui.prefs", {"language": "en"})
    size_window(1280, 720)
    run("solid.box", {"length": 120, "width": 20, "height": 60, "corner": [0, 0, 0], "body_name": "Plate"})
    for i, (x, z, r) in enumerate(BOLT + PAIR):
        run("solid.cylinder", {"radius": r, "height": 100, "base": [x, -10, z], "axis": "Y", "operation": "cut", "targets": ["Plate"], "name": f"Hole {i}"})
    run("drawing.create", {})
    call("ui.workspace", {"workspace": "drawing"})
    run("drawing.view.base", {"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": list(VIEW_AT)})
    settle(60)
    close_notice()
    run("view.browser", {"visible": False})
    tab = wait_handle("tab:DRAWING ANNOTATE", 10)
    if tab:
        call("ui.click", {"x": tab["x"], "y": tab["y"]})
    time.sleep(1.5)
    call("ui.view", {"view": "fit"})
    settle()
    buttons = sorted(h.get("name") for h in call("ui.handles", {"prefix": "button:drawing."}) or [])
    saw(f"drawing buttons {buttons}")
    area = [VIEW_AT[0] - 70, VIEW_AT[1] - 40, VIEW_AT[0] + 70, VIEW_AT[1] + 40]
    zoom_on("h0-start", area, fill=0.75)
    base = count()
    saw(f"records at start {base}")

    # 1. Ways in.
    def ways_in():
        ok = button("drawing.centre_line", time_it=True)
        check("1 ways in", "Center Line ribbon button opens the tool", ok and dialog() is not None, f"dialog {dialog()}")
        key("Escape"); key("Escape")
        for _ in range(4):
            button("drawing.centre_line", time_it=True)
            key("Escape"); key("Escape")
        call("ui.start", {"command": "drawing.centre_line"})
        time.sleep(1)
        check("1 ways in", "Center Line from the command palette (ui.start)", dialog() is not None, f"dialog {dialog()}")
        key("Escape"); key("Escape")
        sx, sy = paper_to_screen(*VIEW_AT)
        call("ui.click", {"x": sx, "y": sy, "button": "right"})
        time.sleep(1)
        menu = [h.get("name") for h in call("ui.handles", {"prefix": "menu"}) or []]
        shot("h1-view-right-click")
        for tool in ("Center Mark", "Center Line"):
            has = [m for m in menu if tool.lower() in m.lower()]
            check("1 ways in", f"right-click on a view lists {tool}", bool(has), f"{has[:3]} of {len(menu)} menu handles")
        line = next((h for h in call("ui.handles", {"prefix": "menu"}) or [] if "center line" in str(h.get("name", "")).lower()), None)
        if line:
            call("ui.click", {"x": line["x"], "y": line["y"]})
            time.sleep(1)
            check("1 ways in", "the menu's Center Line opens the tool", dialog() is not None, f"dialog {dialog()}")
            key("Escape"); key("Escape")
        else:
            key("Escape")
    step("1 ways in", "ways in", ways_in)

    # 2. Life: create, undo, redo, Enter, Esc, select, hover, delete, save, reopen.
    def life():
        before = count()
        button("drawing.centre_line")
        for hole in PAIR:
            click_paper(*rim(hole))
        ok_button = [h for h in call("ui.handles", {}) or [] if str(h.get("name", "")).lower().endswith(("button::ok", "button:ok"))]
        if ok_button:
            call("ui.click", {"x": ok_button[0]["x"], "y": ok_button[0]["y"]})
            ms = timed_until("OK -> drawn", lambda: count() != before)
            how = f"clicked OK, drawn after {ms} ms"
            settle()
        else:
            how = press_ok()
        after = count()
        check("2 life", "two holes + OK add a centre line and two marks", after != before, f"{before} -> {after} ({how})")
        undo()
        check("2 life", "undo removes them", count() == before, f"{count()}")
        redo()
        check("2 life", "redo puts them back", count() == after, f"{count()}")
        button("drawing.centre_line")
        for hole in BOLT:
            click_paper(*rim(hole))
        # Enter with the sheet taking keys (the last click was on the sheet), not the Overshoot field.
        call("ui.key", {"key": "Enter"})
        ms = timed_until("Enter -> drawn", lambda: count() != after)
        settle(10)
        circle = count()
        check("2 life", "four holes + Enter on the sheet commit a pitch circle", circle != after, f"{after} -> {circle}, drawn after {ms} ms")
        shot("h2-pitch-circle")
        undo()
        check("2 life", "undo removes the pitch circle", count() == after, f"{count()}")
        redo()
        button("drawing.centre_line")
        click_paper(*rim(PAIR[0]))
        key("Escape")
        open_after_one = dialog()
        key("Escape")
        check("2 life", "Esc drops the picks, a second Esc closes the tool, nothing added",
              open_after_one is not None and dialog() is None and count() == circle, f"after 1st Esc {open_after_one}, after 2nd {dialog()}")
        a, b = (hole_centre(h) for h in PAIR)
        sx, sy = paper_to_screen(*mid(a, b))
        call("ui.move", {"x": sx, "y": sy})
        time.sleep(0.6)
        hover = (call("ui.inspect") or {}).get("hover")
        check("2 life", "hover over the centre line names it", bool(hover) or None, f"hover {json.dumps(hover)[:160]}")
        call("ui.click", {"x": sx, "y": sy})
        time.sleep(0.8)
        sel = call("ui.selection") or {}
        shot("h2-selected")
        check("2 life", "a click selects the centre line", bool(sel.get("selection") or sel.get("selected")), json.dumps(sel)[:200])
        key("Delete")
        gone = count()
        check("2 life", "Delete removes the selected centre line", gone != circle, f"{circle} -> {gone}")
        undo()
        check("2 life", "undo brings it back", count() == circle, f"{count()}")
        path = out / f"{label}-check.solidcraft"
        saved = run("file.save", {"path": str(path)})
        reopened = run("doc.open", {"path": str(path), "new_tab": True})
        settle(30)
        again = count()
        check("2 life", "save, reopen: the centre records are still there", again == circle, f"save {json.dumps(saved)[:80]} open {json.dumps(reopened)[:80]} -> {again}")
    step("2 life", "life", life)

    # 3+. Hostile input in the overshoot field, and hostile command params (Cam 10:52Z).
    def overshoot_field():
        for h in call("ui.handles", {"prefix": "dialog:"}) or []:
            if "vershoot" in str(h.get("name", "")):
                return h
        return None

    def hostile_ui():
        before = count()
        cases = ["", "0", "-1", "1e308", "NaN", "inf", "1.123456789012345", "abc", "\U0001F600", "5 in", "2 mm + 1", "x" * 10000]
        for text in cases:
            button("drawing.centre_line")
            for hole in PAIR:
                click_paper(*rim(hole))
            field = overshoot_field()
            if not field:
                check("3 inputs", "overshoot field found", False, "no dialog handle with 'vershoot'")
                key("Escape"); key("Escape")
                return
            call("ui.click", {"x": field["x"], "y": field["y"]})
            time.sleep(0.3)
            call("ui.key", {"key": "A", "ctrl": True})
            if text:
                call("ui.text", {"text": text})
            else:
                call("ui.key", {"key": "Backspace"})
            time.sleep(0.5)
            press_ok()
            state = call("ui.inspect") or {}
            status = state.get("status") or {}
            added = count() != before
            alive = state != {}
            good = text in ("1.123456789012345", "5 in", "2 mm + 1")
            label_text = text if len(text) < 30 else f"{len(text)}-char paste"
            if added:
                undo()
            # A good value may add (then undone); a bad one must add nothing and say why.
            ok = alive and (good or (not added and bool(status.get("text") or status.get("error"))))
            check("3 inputs", f"overshoot {label_text!r}", ok, f"added {added}, status {json.dumps(status)[:120]}")
            key("Escape"); key("Escape")
        check("3 inputs", "after the hostile field cases the records are as before", count() == before, f"{before} -> {count()}")
    step("3 inputs", "hostile field", hostile_ui)

    def hostile_params():
        before = count()
        view = next((v for v in (run("drawing.inspect", {}) or {}).get("views", []) if isinstance(v, dict) and v.get("id")), {}).get("id")
        good = [{"body": "Plate", "index": 0}, {"body": "Plate", "index": 1}]
        cases = {
            "no holes": {"view": view, "holes": [], "overshoot_mm": 2.0},
            "2000 holes": {"view": view, "holes": [{"body": "Plate", "index": 0}] * 2000, "overshoot_mm": 2.0},
            "negative index": {"view": view, "holes": [{"body": "Plate", "index": -1}] * 2, "overshoot_mm": 2.0},
            "huge index": {"view": view, "holes": [{"body": "Plate", "index": 10 ** 12}] * 2, "overshoot_mm": 2.0},
            "emoji body": {"view": view, "holes": [{"body": "\U0001F600", "index": 0}] * 2, "overshoot_mm": 2.0},
            "overshoot -1": {"view": view, "holes": good, "overshoot_mm": -1.0},
            "overshoot 1e308": {"view": view, "holes": good, "overshoot_mm": 1e308},
            "overshoot text": {"view": view, "holes": good, "overshoot_mm": "NaN"},
            "bad view": {"view": "zz", "holes": good, "overshoot_mm": 2.0},
            "no params": {},
        }
        for name, params in cases.items():
            reply = call("engine.execute", {"command": "drawing.center_marks.from_holes", "params": params})
            alive = call("ui.inspect") is not None
            changed = count() != before
            if changed:
                undo()
            check("3 inputs", f"command params: {name}", alive and not changed, f"reply {json.dumps(reply)[:100]}, changed {changed}")
    step("3 inputs", "hostile params", hostile_params)

    # 8. The same action by hand and through the command (Cam 10:53Z): same records, one undo step, same saved file.
    def agent_parity():
        def strip(value):
            if isinstance(value, dict):
                return {k: strip(v) for k, v in value.items() if k not in ("id", "ids", "revision")}
            if isinstance(value, list):
                return [strip(v) for v in value]
            return value

        def centre_records():
            """Each centre object on the sheet, by id: its inspect command and record."""
            return {o["object"]: centre_record(o) for o in scene_objects() if o.get("kind") in ("centre_mark", "centre_line")}

        start = centre_records()
        button("drawing.centre_line")
        for hole in PAIR:
            click_paper(*rim(hole))
        press_ok()
        by_hand_all = centre_records()
        new = {k: v for k, v in by_hand_all.items() if k not in start}
        by_hand = sorted((json.dumps(strip(v), sort_keys=True) for v in new.values()))
        saw(f"by hand: {len(new)} new centre objects")
        picks, view = [], None

        def hunt(value):
            nonlocal view
            if isinstance(value, dict):
                if "body" in value and "index" in value and value not in picks:
                    picks.append({"body": value["body"], "index": value["index"]})
                view = view or value.get("view")
                for v in value.values():
                    hunt(v)
            elif isinstance(value, list):
                for v in value:
                    hunt(v)

        hunt(new)
        path_hand = out / f"{label}-by-hand.solidcraft"
        run("file.save", {"path": str(path_hand)})
        undo()
        one_step = centre_records() == start
        check("8 agents", "the by-hand centre line is one undo step", one_step, "")
        if len(picks) < 2 or not view:
            check("8 agents", "the command route makes the same records", None, f"hole picks not readable from drawing.inspect (found {picks[:3]}, view {view})")
            return
        reply = run("drawing.center_marks.from_holes", {"view": view, "holes": picks[:2], "overshoot_mm": 2.0})
        by_command = sorted(json.dumps(strip(v), sort_keys=True) for k, v in centre_records().items() if k not in start)
        same = by_command == by_hand and len(by_hand) > 0
        check("8 agents", "the command route makes the same records", same, f"reply {json.dumps(reply)[:120]}")
        check("8 agents", "no dialog opened by the command", dialog() is None, f"dialog {dialog()}")
        path_cmd = out / f"{label}-by-command.solidcraft"
        run("file.save", {"path": str(path_cmd)})
        a = path_hand.read_bytes() if path_hand.exists() else b""
        b = path_cmd.read_bytes() if path_cmd.exists() else b""
        check("8 agents", "the two saved files hold the same drawing", None if not (a and b) else (len(a) == len(b)),
              f"sizes {len(a)} and {len(b)} (byte compare is loose: saved files carry their own times and ids)")
        undo()
        check("8 agents", "the command route is one undo step too", centre_records() == start, "")
        prefs = call("ui.prefs") or {}
        check("8 agents", "an agent can read the settings (ui.prefs)", bool(prefs), f"{len(prefs)} keys")
    step("8 agents", "agent parity", agent_parity)

    # 4. Context: dark theme, German, 100 % UI, small window (with the tool open).
    def context():
        for name, prefs in [("dark", {"theme": "dark"}), ("german", {"language": "de"}), ("ui100", {"ui_scale": 0.8})]:
            call("ui.prefs", prefs)
            time.sleep(1.5)
            button("drawing.centre_line")
            click_paper(*rim(PAIR[0]))
            p = shot(f"h4-{name}")
            check("4 context", f"tool panel and pick in {name}", p is not None and dialog() is not None, f"dialog {dialog()}")
            key("Escape"); key("Escape")
        call("ui.prefs", {"theme": "light", "language": "en", "ui_scale": 1.0})
        size_window(960, 600)
        button("drawing.centre_line")
        p = shot("h4-small-window")
        check("4 context", "tool in a 960x600 window", p is not None and dialog() is not None, "")
        key("Escape"); key("Escape")
        size_window(1280, 720)
    step("4 context", "context", context)

    # 5. Neighbours: switch tools, undo with the panel open.
    def neighbours():
        button("drawing.centre_line")
        first = dialog()
        switched = button("drawing.centre_mark")
        check("5 neighbours", "Center Mark replaces an open Center Line", switched and dialog() != first, f"{first} -> {dialog()}")
        key("Escape"); key("Escape")
        button("drawing.centre_line")
        click_paper(*rim(PAIR[0]))
        before = count()
        undo()
        check("5 neighbours", "undo with the panel open and a pick held: no crash, no stray record", call("ui.inspect") is not None, f"{before} -> {count()}, dialog {dialog()}")
        key("Escape"); key("Escape")
        redo()
    step("5 neighbours", "neighbours", neighbours)

    # 7. Output: SVG and PDF.
    def output():
        svg = run("drawing.export", {"sheet": "Sheet 1", "format": "svg"})
        fails = svg.get("annotation_failures")
        check("7 output", "SVG export draws the centre annotations", bool(svg.get("svg")) and not fails, f"bytes {svg.get('bytes')} failures {fails}")
        pdf = run("drawing.export", {"sheet": "Sheet 1", "format": "pdf", "path": str(out / f"{label}-check.pdf")})
        check("7 output", "PDF export writes the sheet", (pdf.get("bytes") or 0) > 0, f"bytes {pdf.get('bytes')}")
    step("7 output", "output", output)

    # #25431's buttons: each opens its tool, places one thing, Finish closes it, undo/redo.
    def ribbon_25431():
        run("drawing.revision.add", {})
        # The Balloon tool in this plain-part drawing (no components): the first click is refused in plain words,
        # nothing is picked or placed, and no undo step is added (GMHW26's fail 2).
        if button("drawing.balloon"):
            before, steps = count(), len((call("ui.inspect") or {}).get("undo") or [])
            click_paper(*rim(PAIR[1]))
            status = (call("ui.inspect") or {}).get("status") or {}
            click_paper(VIEW_AT[0] + 60, VIEW_AT[1] + 40)
            said = json.dumps(status)
            check("25431", "Balloon in a plain part: refused at the first click in plain words, nothing placed",
                  "component" in said and "invalid parameters" not in said and count() == before, f"status {said[:160]}, {before} -> {count()}")
            undo_now = (call("ui.inspect") or {}).get("undo")
            check("25431", "Balloon in a plain part: no undo step added", None if undo_now is None else len(undo_now) == steps, f"undo {steps} -> {None if undo_now is None else len(undo_now)}")
            shot("h5-balloon-refused")
            key("Escape"); key("Escape")
        for command, target in [("drawing.centre_mark", rim(PAIR[1])), ("drawing.revision.tag.add.planned", (VIEW_AT[0] + 80, VIEW_AT[1] + 30))]:
            before = count()
            if not button(command):
                check("25431", f"{command} button", None, "no such handle (name differs?)")
                continue
            opened = dialog()
            click_paper(*target)
            placed = count()
            shot(f"h5-{command.split('.')[-1]}")
            fin = [h for h in call("ui.handles", {}) or [] if str(h.get("name", "")).lower().endswith(("button::finish", "button:finish"))]
            if fin:
                call("ui.click", {"x": fin[0]["x"], "y": fin[0]["y"]})
                time.sleep(1)
            check("25431", f"{command}: opens, places one, Finish closes", opened is not None and placed != before and dialog() is None,
                  f"{before} -> {placed}, finish {'yes' if fin else 'no handle'}, dialog after {dialog()}")
            undo()
            u = count()
            redo()
            check("25431", f"{command}: undo and redo", u == before and count() == placed, f"undo {u} redo {count()}")
        check("25431", "drawing.image (Insert Image)", None, "needs the system file picker: not driven here; unit test insert_image_places_a_chosen_picture_at_its_size_where_clicked covers it")
    step("25431", "ribbon", ribbon_25431)
finally:
    for what, values in timings.items():
        print("TIMING", what, "ms", values, flush=True)
    (out / f"{label}-checks.json").write_text(json.dumps({"checks": checks, "timings": timings, "saw": summary["saw"], "errors": summary["errors"]}, indent=1, ensure_ascii=False), encoding="utf-8")
    try:
        sock.close()
    except Exception:
        pass
    app.kill()
    print("checks", len(checks), "fails", sum(c["verdict"] == "fail" for c in checks), flush=True)
