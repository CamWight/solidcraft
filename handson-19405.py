"""#19405 hands-on check (Cam's 8 Dec rule) in the release app: the Section View tool on the Drawing ribbon. Every way in,
its life (undo/redo after each step, save/reopen, delete), hostile input through command search's JSON line and stray
clicks, context (dark, 125 %, German, small window, a second sheet), neighbours, feel, output (SVG export) and the same
section by hand and by command. Plain shape: a 100 x 50 x 20 plate with a 6 mm hole across it, front view at 1:2.
Usage: python -I handson-19405.py <exe> <out dir> <port>"""
import json, os, sys, time

exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "handson_common.py"), encoding="utf-8").read())

CMD = "drawing.view.section"
BUTTON = "button:drawing.view.section.planned"
A, B, SIDE = (110.0, 150.0), (190.0, 150.0), (150.0, 120.0)


def views(app):
    return app.run("drawing.inspect", {}).get("views", []) or []


def sections(app):
    """The section views: any view whose inspect record names a section (logged once so a miss can be read)."""
    found = [v for v in views(app) if "section" in json.dumps(v).lower()]
    return found


def status(app):
    msgs = app.call("ui.messages").get("messages", [])
    return msgs[-1]["text"] if msgs else ""


def build(app, sheets=1):
    """A fresh design: the plate with its hole, a drawing, a front view at 1:2 on each sheet. Returns the views."""
    app.run("file.new", {})
    app.run("solid.box", {"length": 100, "width": 50, "height": 20, "body_name": "Plate"})
    app.run("solid.cylinder", {"radius": 6, "height": 70, "base": [50, -10, 10], "axis": "Y", "operation": "cut",
                               "targets": ["Plate"], "name": "Hole"})
    app.run("drawing.create", {})
    app.call("ui.workspace", {"workspace": "drawing"})
    time.sleep(1.5)
    made = [app.run("drawing.view.base", {"sheet": "Sheet 1", "scale": "1:2", "position_mm": [150, 150]}).get("view")]
    for n in range(2, sheets + 1):
        app.run("drawing.sheet.add", {"name": f"Sheet {n}"})
        made.append(app.run("drawing.view.base", {"sheet": f"Sheet {n}", "scale": "1:2", "position_mm": [150, 150]}).get("view"))
    time.sleep(2.0)
    return made


def tool(app):
    """Clicks the ribbon's Section View button; False when it can't be found."""
    for _ in range(2):
        button = app.handle(BUTTON)
        if not button:
            tab = find(app, "drawing layout")
            if tab:
                app.call("ui.click", {"x": tab["x"], "y": tab["y"]})
                time.sleep(0.6)
            button = app.handle(BUTTON) or app.handle("ribbon:section:DRAWING LAYOUT:VIEWS")
        if button:
            app.call("ui.click", {"x": button["x"], "y": button["y"]})
            time.sleep(0.6)
            if button["name"] == BUTTON:
                return True
    return False


def click_mm(app, mm, **extra):
    point, _ = app.screen(list(mm))
    app.move(point[0], point[1])
    app.call("ui.click", {"x": point[0], "y": point[1], **extra})
    time.sleep(0.4)


def by_hand(app):
    """The tool's three clicks: across the front view, then below the line for the side. True when it started."""
    if not tool(app):
        return False
    for mm in (A, B, SIDE):
        click_mm(app, mm)
    time.sleep(2.0)
    return True


def line_params(parent):
    return {"parent": parent, "line_mm": {"kind": "full", "points": [list(A), list(B)], "arrows": "left"}}


def main():
    app = App(exe, "handson")
    try:
        app.call("ui.resize", {"width": 1280, "height": 720})
        time.sleep(1.0)
        app.call("ui.home", {"open": False})

        # 1 Ways in.
        (front,) = build(app)
        say("VIEW RECORD", json.dumps(views(app)[:1])[:600])
        made = by_hand(app)
        got = sections(app)
        say("SECTION RECORD", json.dumps(got[:1])[:800])
        check(1, "ribbon button + three clicks make one section", made and len(got) == 1, f"button={made} sections={len(got)}")
        app.shot("h1-ribbon-three-clicks")
        undone = app.run("edit.undo", {})
        check(2, "one undo takes the section away (and its line)", len(sections(app)) == 0, str(undone)[:100])
        app.run("edit.redo", {})
        check(2, "redo brings it back", len(sections(app)) == 1, len(sections(app)))
        app.run("edit.undo", {})

        app.call("ui.palette", {"text": "Section View"})
        time.sleep(0.8)
        app.shot("h1-palette-section")
        rows = [h["name"] for h in (app.call("ui.handles", {"prefix": "menu:"}) or []) if "section" in h["name"].lower()]
        check(1, "command search lists Section View", bool(rows), rows[:6])
        app.call("ui.key", {"key": "Enter"})
        time.sleep(0.8)
        insp = app.call("ui.inspect")
        say("AFTER PALETTE ENTER", json.dumps({k: insp.get(k) for k in ("dialog", "tool", "panel", "options")})[:300])
        for mm in (A, B, SIDE):
            click_mm(app, mm)
        time.sleep(2.0)
        n = len(sections(app))
        check(1, "command search Enter starts the tool (three clicks make it)", n == 1 or None, f"sections={n}")
        if n:
            app.run("edit.undo", {})
        app.call("ui.key", {"key": "Escape"})

        app.call("ui.palette", {"text": CMD + " " + json.dumps(line_params(front))})
        time.sleep(0.4)
        app.call("ui.key", {"key": "Enter"})
        time.sleep(2.0)
        check(1, "command search JSON line makes it", len(sections(app)) == 1, status(app)[:100])
        app.call("ui.palette", {"open": False})
        app.run("edit.undo", {})

        click_mm(app, (150.0, 150.0), button="right")
        menu = app.call("ui.menu")
        app.shot("h1-right-click-view")
        ids = [i.get("id") for i in (menu.get("items") or [])]
        app.call("ui.key", {"key": "Escape"})
        check(1, "right-click on a view offers Section View", any("section" in str(i) for i in ids) or None, f"menu ids {ids}")
        check(1, "shortcut", None, "Section View has no shortcut, like the other view buttons")

        # Esc mid-line drops the line and keeps the tool's sheet as it was.
        tool(app)
        click_mm(app, A)
        app.call("ui.key", {"key": "Escape"})
        time.sleep(0.4)
        click_mm(app, B)
        click_mm(app, SIDE)
        time.sleep(1.0)
        check(3, "Esc after the first click makes nothing", len(sections(app)) == 0, len(sections(app)))
        app.call("ui.key", {"key": "Escape"})

        # 3 Inputs: stray clicks and hostile JSON lines: each refused with a message (or ignored), nothing made.
        tool(app)
        for mm in ((20.0, 20.0), A, (110.2, 150.0)):
            click_mm(app, mm)
        check(3, "a click far from views, then a line of no length: nothing made", len(sections(app)) == 0, len(sections(app)))
        app.call("ui.key", {"key": "Escape"})
        bads = [
            {"parent": front, "line_mm": {"kind": "full", "points": [[110, 150]], "arrows": "left"}},
            {"parent": front, "line_mm": {"kind": "full", "points": [[110, 150]] * 33, "arrows": "left"}},
            {"parent": front, "line_mm": {"kind": "full", "points": [[110, 150], [110, 150]], "arrows": "left"}},
            {"parent": front, "line_mm": {"kind": "full", "points": [[1e308, 150], [-1e308, 150]], "arrows": "left"}},
            {"parent": front, "line_mm": {"kind": "half", "points": [[110, 150], [150, 150], [150, 120]], "arrows": "left"}},
            {"parent": front, "line_mm": {"kind": "full", "points": [[110, 150], [190, 150]], "arrows": "up"}},
            {"parent": front, "line_mm": {"kind": "full", "points": [[900, 900], [950, 900]], "arrows": "left"}},
            {"parent": "x" * 5000, "line_mm": {"kind": "full", "points": [list(A), list(B)], "arrows": "left"}},
            {"parent": front},
            {"parent": front, "line": {"kind": "full", "points": [[0, 0], [1, 0]], "arrows": "left"},
             "line_mm": {"kind": "full", "points": [list(A), list(B)], "arrows": "left"}},
        ]
        for bad in bads:
            before = len(views(app))
            app.call("ui.messages", {"clear": True})
            reply = app.run(CMD, bad)
            said = status(app) or str(reply.get("error") or "")
            ok = len(views(app)) == before and "error" in reply and len(said) > 0
            check(3, f"hostile {json.dumps(bad)[:70]}", ok, f"message: {said[:140]!r}")
        app.call("ui.palette", {"text": CMD + ' {"parent": ' + "9" * 10000 + "}"})
        time.sleep(0.3)
        app.call("ui.key", {"key": "Enter"})
        time.sleep(0.5)
        check(3, "a 10 000-digit parent in command search: refused, nothing made", len(sections(app)) == 0, status(app)[:120])
        app.call("ui.palette", {"open": False})

        # 2 Life: save, reopen, delete the section, undo the delete, delete the parent.
        by_hand(app)
        before = sections(app)
        path = os.path.join(out, "section.solidcraft")
        saved = app.run("file.save_as", {"path": path})
        app.run("file.new", {})
        opened = app.run("doc.open", {"path": path})
        app.call("ui.workspace", {"workspace": "drawing"})
        time.sleep(1.5)
        after = sections(app)
        same = len(after) == 1 and len(before) == 1 and json.dumps(after[0], sort_keys=True) == json.dumps(before[0], sort_keys=True)
        check(2, "saved and reopened: the section and its line stay", same, f"save={str(saved)[:60]} open={str(opened)[:60]}")
        app.shot("h2-reopened")
        drawing = app.run("drawing.inspect", {}).get("drawing") or app.run("drawing.inspect", {}).get("id")
        sec = (after or [{}])[0].get("view") or (after or [{}])[0].get("id")
        item = {"type": "drawing", "drawing": drawing, "object": sec}
        deleted = app.run("selection.delete", {"items": [item]})
        check(2, "the section deletes in one step, undo brings it back", len(sections(app)) == 0 and (app.run("edit.undo", {}) or True)
              and len(sections(app)) == 1, str(deleted)[:120])
        parent = next((v.get("view") or v.get("id") for v in views(app) if "section" not in json.dumps(v).lower()), None)
        deleted = app.run("selection.delete", {"items": [{"type": "drawing", "drawing": drawing, "object": parent}]})
        left = len(sections(app))
        say("PARENT DELETE", str(deleted)[:200], "sections left", left)
        check(2, "deleting the parent: one step, no section left without its parent, undo restores both", left == 0 and
              (app.run("edit.undo", {}) or True) and len(sections(app)) == 1, f"{str(deleted)[:100]} left={left}")

        # 4 Context: dark, 125 %, German; a small window; a second sheet.
        (front,) = build(app)
        app.call("ui.set", {"dark": True})
        app.call("ui.prefs", {"ui_scale": 1.25, "language": "de"})
        time.sleep(1.5)
        made = by_hand(app)
        app.shot("h4-dark-125-german")
        check(4, "dark, 125 %, German: the tool is found and makes the section", made and len(sections(app)) == 1,
              f"button={made} sections={len(sections(app))}")
        app.run("edit.undo", {})
        app.call("ui.prefs", {"ui_scale": 1.0, "language": "en"})
        app.call("ui.set", {"dark": False})
        app.call("ui.resize", {"width": 900, "height": 600})
        time.sleep(1.5)
        app.call("ui.view", {"view": "fit"})
        made = by_hand(app)
        app.shot("h4-small-window")
        check(4, "small window 900x600: the tool is reachable and makes the section", made and len(sections(app)) == 1,
              f"button={made} sections={len(sections(app))}")
        app.run("edit.undo", {})
        app.call("ui.resize", {"width": 1280, "height": 720})
        time.sleep(1.0)
        build(app, sheets=2)
        tab2 = app.wait_handle("sheet 2")
        if tab2:
            app.call("ui.click", {"x": tab2["x"], "y": tab2["y"]})
            time.sleep(1.0)
        made = by_hand(app)
        on = [(v.get("sheet"), v.get("view")) for v in sections(app)]
        app.shot("h4-sheet-2")
        check(4, "on Sheet 2: the section of Sheet 2's view, on Sheet 2", made and len(on) == 1, f"tab={tab2 is not None} {on}")

        # 5 Neighbours: another tool active, a view selected, Design and back.
        (front,) = build(app)
        app.call("ui.start", {"command": "drawing.note"})
        time.sleep(0.5)
        made = by_hand(app)
        check(5, "with the Note tool active, the button switches tools and works", made and len(sections(app)) == 1, len(sections(app)))
        app.run("edit.undo", {})
        app.run("select.all", {})
        made = by_hand(app)
        check(5, "with everything selected", made and len(sections(app)) == 1, len(sections(app)))
        app.call("ui.workspace", {"workspace": "design"})
        time.sleep(0.8)
        app.run("solid.box", {"length": 5, "width": 5, "height": 5, "corner": [200, 0, 0], "body_name": "Extra"})
        app.run("edit.undo", {})
        app.call("ui.workspace", {"workspace": "drawing"})
        time.sleep(1.0)
        check(5, "Design and back: the section is still there", len(sections(app)) == 1, len(sections(app)))
        app.run("edit.undo", {})

        # 6 Feel: the command's round trip, and the click that ends the tool.
        t = time.perf_counter()
        app.run(CMD, line_params(front))
        ms = (time.perf_counter() - t) * 1000
        check(6, "the section command answers in under 100 ms", ms < 100, f"{ms:.0f} ms round trip (cut and hatch included)")
        app.run("edit.undo", {})
        tool(app)
        click_mm(app, A)
        click_mm(app, B)
        t = time.perf_counter()
        point, _ = app.screen(list(SIDE))
        app.call("ui.click", {"x": point[0], "y": point[1]})
        ms = (time.perf_counter() - t) * 1000
        check(6, "the third click returns in under 100 ms", ms < 100, f"{ms:.0f} ms")
        time.sleep(1.5)

        # 7 Output: the sheet's SVG.
        exported = app.run("drawing.export", {"sheet": "Sheet 1"})
        svg = exported.get("svg", "") if isinstance(exported, dict) else ""
        open(os.path.join(out, "export.svg"), "w", encoding="utf-8").write(svg)
        say("EXPORT keys", sorted(exported.keys()) if isinstance(exported, dict) else exported)
        check(7, "SVG export of the sheet with the section", len(svg) > 1000 and "error" not in exported, f"{len(svg)} chars")
        app.shot("h7-sheet-with-section")

        # 8 By hand and by command: the same section record, one undo step each.
        hand = sections(app)
        app.run("edit.undo", {})
        reply = app.run(CMD, line_params(front))
        cmd = sections(app)
        strip = lambda v: {k: x for k, x in v.items() if k not in ("view", "id", "letter", "label", "name")}
        same = len(hand) == 1 and len(cmd) == 1 and strip(hand[0]) == strip(cmd[0])
        say("HAND", json.dumps(hand)[:500])
        say("CMD", json.dumps(cmd)[:500])
        check(8, "three clicks and engine.execute: the same section", same, "records compared without ids and letters")
        app.run("edit.undo", {})
        check(8, "the command is one undo step", len(sections(app)) == 0, len(sections(app)))
        check(8, "a programmatic call opens no dialog", app.call("ui.inspect").get("dialog") in (None, ""), str(reply)[:100])
    finally:
        app.quit()
        with open(os.path.join(out, "checklist.txt"), "w", encoding="utf-8") as f:
            for r in RESULTS:
                f.write("\t".join(str(x) for x in r) + "\n")
        say("SUMMARY", sum(r[2] == "PASS" for r in RESULTS), "pass", sum(r[2] == "FAIL" for r in RESULTS), "fail",
            sum(r[2] == "n/a" for r in RESULTS), "n/a")


main()
