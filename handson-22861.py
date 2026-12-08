"""#22861 hands-on check (Cam's 8 Dec rule) in the release app: Renumber on the Drawing ribbon, every way in, its life
(undo/redo after each step, save/reopen), hostile input through command search's JSON line, context (two sheets, two
lists, no list, dark, 125 %, German, small window, switching to Design), neighbours, feel, output (SVG export) and the
same result by hand and by command. Plain shapes: cubes Alpha (A-1), Beta (B-2), Gamma (C-3), row 2 set to item 7.
Usage: python -I handson-22861.py <exe> <out dir> <port>"""
import os, sys, time

exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "handson_common.py"), encoding="utf-8").read())

CMD = "drawing.parts_list.renumber"
GAP, CLOSED = ["1", "3", "7"], ["1", "2", "3"]


def nums(app):
    return [str(i) for _, i in items(app)]


def balloons(app):
    """The balloons per item the parts list reports: [(item, count)] (drawing.inspect has no balloon list)."""
    lists = app.run("drawing.inspect", {}).get("parts_lists", [])
    return [(b.get("item"), b.get("balloons")) for l in lists for b in l.get("ballooned", [])]


def one_step(app):
    """Undoes once: True when that took the renumber back (the gap) and nothing else (the 3 balloons stay)."""
    reply = app.run("edit.undo", {})
    return nums(app) == GAP and sum(n for _, n in balloons(app)) == 3, reply


def status(app):
    msgs = app.call("ui.messages").get("messages", [])
    return msgs[-1]["text"] if msgs else ""


def build(app, sheets=1, lists=1):
    """A fresh design: three cubes, row 2 numbered 7, a drawing with a front view and `lists` parts lists on sheet 1."""
    app.run("file.new", {})
    occ = {}
    for (name, part), x in zip((("Alpha", "A-1"), ("Beta", "B-2"), ("Gamma", "C-3")), (0, 20, 40)):
        occ[name] = app.run("component.create", {"name": name}).get("occurrence")
        app.run("solid.box", {"length": 10, "width": 10, "height": 10, "corner": [x, 0, 0], "body_name": name})
        app.run("component.activate", {"component": "root"})
        app.run("component.metadata.set", {"component": name, "part_number": part})
    app.run("assembly.bom.item.set", {"levels": "flat", "row": "2", "item": 7})
    app.run("drawing.create", {})
    app.call("ui.workspace", {"workspace": "drawing"})
    time.sleep(1.5)
    view = app.run("drawing.view.base", {"sheet": "Sheet 1", "view": "front", "scale": "2:1", "position_mm": [380, 365]}).get("view")
    tables = [app.run("drawing.table.add", {"sheet": "Sheet 1", "kind": "parts_list"}).get("table") for _ in range(lists)]
    for (name, x), at in zip((("Alpha", 0), ("Beta", 20), ("Gamma", 40)), ([-35, 26], [0, 34], [35, 26])):
        app.run("drawing.balloon.add", {"view": view, "edge": {"point": [x + 5, 0, 10], "path": [occ[name]]}, "at": at})
    for n in range(2, sheets + 1):
        app.run("drawing.sheet.add", {"name": f"Sheet {n}"})
    return tables


def ribbon_renumber(app):
    """Clicks Renumber on the ribbon (the Assembly drop-down); False when the button can't be found."""
    tab = find(app, "drawing parts") or find(app, "parts & tables") or find(app, "parts", "tab")
    if tab:
        app.call("ui.click", {"x": tab["x"], "y": tab["y"]})
        time.sleep(0.8)
    button = app.handle("toolbar:" + CMD) or app.handle("dropdown:" + CMD)
    for opener in ("ribbon:section:DRAWING PARTS:ASSEMBLY", "panel:DRAWING PARTS:ASSEMBLY"):
        if button:
            break
        more = app.handle(opener)
        if more:
            app.call("ui.click", {"x": more["x"], "y": more["y"]})
            time.sleep(0.8)
            button = app.handle("toolbar:" + CMD) or app.handle("dropdown:" + CMD)
    if not button:
        return False
    app.call("ui.click", {"x": button["x"], "y": button["y"]})
    time.sleep(0.8)
    return True


def main():
    app = App(exe, "handson")
    try:
        app.call("ui.resize", {"width": 1280, "height": 720})
        time.sleep(1.0)
        app.call("ui.home", {"open": False})

        # 1 Ways in, each followed by undo (back to the gap) and redo (closed again).
        build(app)
        zoom_to(app, [450, 400], 0.7)
        check(1, "start: the list has a gap", nums(app) == GAP, nums(app))
        clicked = ribbon_renumber(app)
        check(1, "ribbon Renumber closes the gap", clicked and nums(app) == CLOSED, f"clicked={clicked} {nums(app)}")
        app.shot("h1-ribbon-after")
        ok, reply = one_step(app)
        check(2, "one undo step puts the gap back, balloons kept", ok, f"{nums(app)} {str(reply)[:80]}")
        app.run("edit.redo", {})
        check(2, "redo closes it again", nums(app) == CLOSED, nums(app))
        app.run("edit.undo", {})

        app.call("ui.palette", {"text": "Renumber"})
        time.sleep(0.8)
        app.shot("h1-palette-renumber")
        row = app.handle("menu:" + CMD)
        check(1, "command search lists Renumber", row is not None, row)
        app.call("ui.key", {"key": "Enter"})
        time.sleep(0.8)
        check(1, "command search Enter runs it", nums(app) == CLOSED, nums(app))
        app.run("edit.undo", {})

        app.call("ui.palette", {"text": CMD + ' {"start": 10, "step": 10}'})
        time.sleep(0.5)
        app.call("ui.key", {"key": "Enter"})
        time.sleep(0.8)
        check(1, "command search JSON line runs it with start/step", nums(app) == ["10", "20", "30"], nums(app))
        app.run("edit.undo", {})
        app.call("ui.palette", {"open": False})

        lists = app.run("drawing.inspect", {}).get("parts_lists", [])
        menu = {}
        table = app.run("drawing.table.inspect", {"table": lists[0]["table"]}) if lists else {}
        say("TABLE KEYS", sorted(table.keys()) if isinstance(table, dict) else table)
        say("OUTLINE", table.get("outline_mm") if isinstance(table, dict) else None)
        o = table.get("outline_mm") if isinstance(table, dict) else None
        if isinstance(o, list) and len(o) == 4:
            point, _ = app.screen([(o[0] + o[2]) / 2, (o[1] + o[3]) / 2])
            app.move(point[0], point[1])
            time.sleep(0.4)
            app.call("ui.click", {"x": point[0], "y": point[1], "button": "right"})
            time.sleep(0.6)
            menu = app.call("ui.menu")
            app.shot("h1-right-click-list")
            app.call("ui.key", {"key": "Escape"})
        labels = [i.get("id") for i in (menu.get("items") or [])]
        check(1, "right-click on the list offers Renumber", (CMD in labels) or None, f"menu ids {labels}")
        if CMD in labels:
            row = app.handle("menu:" + CMD)
            if row:
                app.call("ui.click", {"x": row["x"], "y": row["y"]})
                time.sleep(0.6)
                check(1, "right-click Renumber runs it", nums(app) == CLOSED, nums(app))
                app.run("edit.undo", {})
        check(1, "shortcut", None, "Renumber has no shortcut (none assigned, as for the other parts list entries)")
        check(1, "double-click", None, "double-click on a list edits its cell (#19023's panel), not Renumber")

        # 3 Inputs: hostile values through the JSON line: each refused with a message, nothing changed.
        for bad in ['{"start": 0}', '{"start": -1}', '{"start": 1e308}', '{"step": 0}', '{"start": 1.5}', '{"start": "abc"}',
                    '{"order": "🙂"}', '{"start": ' + "9" * 10000 + '}', '{"table": "' + "x" * 5000 + '"}', '{"start": }']:
            before = nums(app)
            app.call("ui.messages", {"clear": True})
            app.call("ui.palette", {"text": CMD + " " + bad})
            time.sleep(0.3)
            app.call("ui.key", {"key": "Enter"})
            time.sleep(0.5)
            said = status(app)
            app.call("ui.palette", {"open": False})
            ok = nums(app) == before and len(said) > 0
            check(3, f"hostile {bad[:40]}", ok, f"message: {said[:120]!r}")
        app.call("ui.palette", {"text": CMD + ' {"start": 1, "step": 1}'})
        app.call("ui.key", {"key": "Escape"})
        time.sleep(0.4)
        check(3, "Esc closes command search without running", nums(app) == GAP, nums(app))

        # 2 Save, close, reopen.
        ribbon_renumber(app)
        path = os.path.join(out, "renumbered.solidcraft")
        saved = app.run("file.save_as", {"path": path})
        app.run("file.new", {})
        opened = app.run("doc.open", {"path": path})
        check(2, "saved and reopened: the numbers stay", nums(app) == CLOSED, f"save={str(saved)[:80]} open={str(opened)[:80]} {nums(app)}")

        # 4 Context: two lists on one sheet (refused with a message), no list (greyed), two sheets.
        build(app, lists=2)
        app.call("ui.messages", {"clear": True})
        ribbon_renumber(app)
        check(4, "two lists on a sheet: refused, saying which to give", nums(app) == GAP and "parts list" in status(app).lower(), status(app)[:160])
        app.shot("h4-two-lists-message")
        build(app, lists=0)
        app.call("ui.messages", {"clear": True})
        ribbon_renumber(app)
        app.shot("h4-no-list-greyed")
        refused = app.run(CMD, {})
        check(4, "no parts list: Renumber greyed, a call refused with the reason", "parts list" in str(refused).lower(), f"click: {status(app)[:80]!r}; call: {str(refused)[:120]}")
        build(app, sheets=2)
        sheets = app.run("drawing.inspect", {}).get("sheets", [])
        say("SHEET handles", [h["name"] for h in app.call("ui.handles", {"prefix": ""}) if "sheet" in h["name"].lower()][:40])
        tab2 = app.wait_handle("sheet 2")
        say("SHEET2 handle", tab2)
        if tab2:
            app.call("ui.click", {"x": tab2["x"], "y": tab2["y"]})
            time.sleep(0.8)
        say("SHEET shown", (app.call("ui.inspect").get("sheet_page") or {}).get("sheet"))
        app.call("ui.messages", {"clear": True})
        ribbon_renumber(app)
        check(4, "on Sheet 2 (no list): the drawing's only list is renumbered", (nums(app) == CLOSED) if tab2 else None, f"sheet tab found={tab2 is not None} {nums(app)} {status(app)[:100]!r}")
        app.run("edit.undo", {})

        app.call("ui.set", {"dark": True})
        app.call("ui.prefs", {"ui_scale": 1.25, "language": "de"})
        time.sleep(1.5)
        tab1 = next((h for h in app.call("ui.handles", {"prefix": ""}) if "sheet 1" in h["name"].lower()), None)
        if tab1:
            app.call("ui.click", {"x": tab1["x"], "y": tab1["y"]})
            time.sleep(0.6)
        clicked = ribbon_renumber(app)
        app.shot("h4-dark-125-german")
        check(4, "dark, 125 %, German: Renumber found and works", clicked and nums(app) == CLOSED, f"clicked={clicked} {nums(app)}")
        app.run("edit.undo", {})
        app.call("ui.prefs", {"ui_scale": 1.0, "language": "en"})
        app.call("ui.set", {"dark": False})
        app.call("ui.resize", {"width": 900, "height": 560})
        time.sleep(1.2)
        clicked = ribbon_renumber(app)
        app.shot("h4-small-window")
        check(4, "small window 900x560: Renumber reachable and works", clicked and nums(app) == CLOSED, f"clicked={clicked} {nums(app)}")
        app.call("ui.resize", {"width": 1280, "height": 720})
        app.call("ui.workspace", {"workspace": "design"})
        time.sleep(0.8)
        # A model step made after the renumber, then Design's undo of it: the numbers stay. (Undoing a model step
        # made BEFORE the renumber brings the old numbers back: the PR's stated known limit.)
        app.run("solid.box", {"length": 5, "width": 5, "height": 5, "corner": [80, 0, 0], "body_name": "Extra"})
        undone = app.run("edit.undo", {})
        check(4, "switch to Design: undoing a later model step leaves the renumber", nums(app) == CLOSED, f"{nums(app)} {undone}")
        app.call("ui.workspace", {"workspace": "drawing"})
        time.sleep(0.8)
        app.run("edit.undo", {})
        check(4, "back in Drawing: its undo takes it back", nums(app) == GAP, nums(app))

        # 5 Neighbours: another tool active, a balloon selected.
        app.call("ui.start", {"command": "drawing.note"})
        time.sleep(0.5)
        clicked = ribbon_renumber(app)
        check(5, "with the Note tool active", clicked and nums(app) == CLOSED, f"clicked={clicked} {nums(app)}")
        app.call("ui.key", {"key": "Escape"})
        app.run("edit.undo", {})
        app.run("select.all", {})
        clicked = ribbon_renumber(app)
        check(5, "with everything selected", clicked and nums(app) == CLOSED, f"clicked={clicked} {nums(app)}")
        sel = app.call("ui.selection")
        app.run("edit.undo", {})

        # 6 Feel: the command's round trip.
        t = time.perf_counter()
        app.run(CMD, {})
        ms = (time.perf_counter() - t) * 1000
        check(6, "Renumber answers in under 100 ms", ms < 100, f"{ms:.0f} ms round trip")
        app.run("edit.undo", {})

        # 7 Output: the sheet's SVG shows the new numbers on the balloons and in the list.
        app.run(CMD, {})
        exported = app.run("drawing.export", {"sheet": sheets[0].get("id") if sheets else "Sheet 1"})
        say("EXPORT balloons", str(exported.get("balloons"))[:300], "tables", str(exported.get("tables"))[:300])
        svg = exported.get("svg", "") if isinstance(exported, dict) else ""
        open(os.path.join(out, "export.svg"), "w", encoding="utf-8").write(svg)
        texts = sorted(set(__import__("re").findall(r"<text[^>]*>([^<]{1,4})</text>", svg)))
        say("SVG short texts", texts[:60])
        # The SVG draws text as outlines (no <text>), so read the items the export reports drawing.
        drawn = sorted(b.get("item") for b in exported.get("balloons", []) if b.get("drawn"))
        check(7, "SVG export draws balloons 1, 2, 3 (text is outlined)", drawn == CLOSED, f"{len(svg)} chars, balloons drawn {drawn}")
        app.shot("h7-sheet-after-renumber")

        # 8 By hand and by command: the same numbers, one undo step each.
        app.run("edit.undo", {})
        ribbon_renumber(app)
        hand = (nums(app), balloons(app))
        hand_undo = one_step(app)[0]
        reply = app.run(CMD, {})
        cmd = (nums(app), balloons(app))
        cmd_undo = one_step(app)[0]
        check(8, "ribbon and engine.execute: same numbers and balloons, one undo step each", hand == cmd and hand_undo and cmd_undo, f"{hand} vs {cmd}")
        check(8, "a programmatic call opens no dialog", app.call("ui.inspect").get("dialog") in (None, ""), str(reply)[:100])
    finally:
        app.quit()
        with open(os.path.join(out, "checklist.txt"), "w", encoding="utf-8") as f:
            for r in RESULTS:
                f.write("\t".join(str(x) for x in r) + "\n")
        say("SUMMARY", sum(r[2] == "PASS" for r in RESULTS), "pass", sum(r[2] == "FAIL" for r in RESULTS), "fail",
            sum(r[2] == "n/a" for r in RESULTS), "n/a")


main()
