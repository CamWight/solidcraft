"""#32741: the hands-on rows that need no real mouse, through the control channel (22 Dec).

Helpers and the app's start come from realuse-32741.py beside this file (everything above its `try:`), so the two
scripts read the sheet the same way. ui.drag queues its events, one a frame, and answers at once: with `hold_end` the
button stays down while the next requests run, so an undo or a model change can land in the middle of a drag. (A key
can't: ui.key joins the same queue, after the release. Esc and Ctrl+Z from the keyboard stay real-mouse rows.)

Rows: M mid-drag changes, A abuse, S save and reopen, Z sheet sizes, T theme and scale, P pictures, F frame times.
Each prints "CHECK <name>: PASS|FAIL <detail>"; the last line is RESULT.
usage: python -I rows-32741.py <solidcraft.exe> <out dir> <port>
"""
import math, shutil, statistics
from pathlib import Path

_helpers = (Path(__file__).resolve().parent / "realuse-32741.py").read_text(encoding="utf-8")
_cut_at = _helpers.index("\ntry:\n    call(\"ui.resize\"")
exec(compile(_helpers[:_cut_at], "realuse-32741.py", "exec"))

LINE = {"kind": "full", "points": [[-10.0, 50.0], [170.0, 50.0]], "arrows": "left"}


def plate():
    run("solid.box", {"length": 160, "width": 100, "height": 12, "body_name": "Mounting plate"})
    run("solid.cylinder", {"diameter": 50, "height": 30, "base": [80, 50, 12], "axis": "Z", "operation": "join", "targets": ["Mounting plate"]})
    for x, y, d in [(80, 50, 30), (12, 12, 9), (148, 12, 9), (12, 88, 9), (148, 88, 9)]:
        run("solid.cylinder", {"diameter": d, "height": 60, "base": [x, y, -5], "axis": "Z", "operation": "cut", "targets": ["Mounting plate"]})


def drawing(size=None, scale="1:1", at=(120, 205), new=False):
    """A plate's drawing: the top view at `at` and a full section below it. Returns (top, section, corner, k): the
    view's lower-left corner on paper and its paper mm to a model mm."""
    # `new`: another drawing in the same design (the channel has no way to start a new design).
    plate()
    run("drawing.create", {})
    if size:
        run("drawing.sheet.set", {"sheet": "Sheet 1", "size": {"custom": {"sides_mm": list(size)}}})
    top = (run("drawing.view.base", {"sheet": "Sheet 1", "view": "top", "scale": scale, "position_mm": list(at)}) or {}).get("view")
    section = (run("drawing.view.section", {"parent": top, "line": LINE}) or {}).get("view")
    settle()
    a, b = (float(x) for x in scale.split(":"))
    k = a / b
    corner = view_min(top, (160 * k, 100 * k)) or [at[0] - 80 * k, at[1] - 50 * k]
    call("ui.view", {"view": "fit"})
    time.sleep(0.6)
    ON_LINE[0] = screen_of(corner[0] + 20 * k, corner[1] + 50 * k)
    return top, section, corner, k


def alive():
    return isinstance(call("ui.inspect", {}), dict) and app.poll() is None


def status():
    return ((call("ui.inspect", {}) or {}).get("status") or {}).get("text") or ""


def held(a, b, steps=20, hold=300):
    """A drag from `a` to `b` whose button is still down when this returns."""
    call("ui.drag", {"x0": a[0], "y0": a[1], "x1": b[0], "y1": b[1], "steps": steps, "hold_end": hold})
    # Wait for the pointer to arrive: the frames count up while the queue plays.
    time.sleep(0.8)


def let_go(limit=30.0):
    """The held drag's frames played out: a move queued behind them has been answered by its hover."""
    call("ui.move", {"x": 3, "y": 3})
    start = time.time()
    while time.time() - start < limit:
        if (page().get("hover")) is None and time.time() - start > 6.0:
            break
        time.sleep(0.1)
    settle()


def moved(p, mm_x, mm_y):
    o, q = screen_of(0, 0), screen_of(mm_x, mm_y)
    return [p[0] + q[0] - o[0], p[1] + q[1] - o[1]]


def end_of(section, name="cut_end_1"):
    cut_of(section)
    return handle(name)


def line_of(section):
    return points_of(cut_of(section)[0])


def near(a, b, by=0.35):
    return bool(a and b) and all(math.dist(p, q) <= by for p, q in zip(a, b))


try:
    call("ui.resize", {"width": 1280, "height": 720})
    top, section, corner, k = drawing()
    # A computer with a 3D mouse shows a message to calibrate it, over the sheet in every picture: "Never show again".
    call("ui.click", {"x": 1119, "y": 636})
    time.sleep(1.0)
    check("setup", bool(top and section) and settle(), f"top {top} section {section}")
    first = line_of(section)
    check("setup-line", first is not None, f"{first}")

    # M1. Undo while an end is held: the drag drops, the earlier edit alone is undone, nothing more is sent.
    end = end_of(section)
    drag(end, moved(end, 0, 12))
    tilted = line_of(section)
    check("M1-first-edit", not near(first, tilted), f"{first} -> {tilted}")
    end = end_of(section)
    held(end, moved(end, -15, -20))
    shot("m1-held")
    run("edit.undo", {})
    time.sleep(0.4)
    shot("m1-after-undo-still-held")
    let_go()
    check("M1-undo-mid-drag", near(first, line_of(section)), f"{line_of(section)} want {first}")
    run("edit.redo", {})
    settle()
    check("M1-redo-brings-the-edit-back", near(tilted, line_of(section)), f"{line_of(section)} want {tilted}")
    run("edit.undo", {})
    settle()

    # M2. The model changes while the line is held: the drag drops, the line stays, the views redraw.
    end = end_of(section)
    held(end, moved(end, -15, -20))
    run("solid.cylinder", {"diameter": 6, "height": 60, "base": [40, 50, -5], "axis": "Z", "operation": "cut", "targets": ["Mounting plate"]})
    time.sleep(0.4)
    shot("m2-model-changed-still-held")
    let_go()
    check("M2-model-change-mid-drag", alive() and near(first, line_of(section)), f"{line_of(section)} want {first}")
    shot("m2-after")

    # M3. The section itself is deleted while its line is held, then brought back.
    end = end_of(section)
    held(end, moved(end, -15, -20))
    run("selection.delete", {"items": [{"type": "drawing", "drawing": page().get("drawing"), "object": section}]})
    let_go()
    gone = run("drawing.view.inspect", {"view": section}) is None
    check("M3-deleted-mid-drag", alive() and gone, f"gone {gone}")
    if gone:
        run("edit.undo", {})
        settle()
    check("M3-undo-brings-it-back", near(first, line_of(section)), f"{line_of(section)}")

    # A1. An end dropped on the other end: refused while held, nothing sent.
    a, b = end_of(section, "cut_end_0"), handle("cut_end_1")
    held(b, a)
    shot("a1-refused-held")
    let_go()
    check("A1-zero-length-refused", near(first, line_of(section)), f"{line_of(section)}; status: {status()[:140]}")
    shot("a1-refused-after")

    # A2. Lines no drag can make, sent as the command: each refused or kept whole, never a crash.
    for name, points in [("zero", [[0, 0], [0, 0]]), ("huge", [[-1e12, 50], [1e12, 50]]), ("negative", [[-1000, -1000], [-900, -1000]]),
                         ("tiny", [[0, 50], [1e-9, 50]]), ("one-point", [[0, 50]]), ("text", [["x", 50], [1, 50]]), ("null", [[None, 50], [1, 50]])]:
        ok = run("drawing.view.edit", {"view": section, "set": {"line": {"kind": "full", "points": points, "arrows": "left"}}})
        settle()
        check(f"A2-{name}", alive(), f"{'taken' if ok else 'refused'}")
        if ok:
            run("edit.undo", {})
            settle()
    check("A2-line-as-before", near(first, line_of(section)), f"{line_of(section)}")

    # A3. An end dragged far past the window's edge: it lands, and one undo brings it back.
    end = end_of(section)
    drag(end, [end[0] + 4000, end[1] - 3000])
    far = line_of(section) if handle("cut_end_0") else None
    check("A3-far-off-the-window", alive(), f"{far}; status: {status()[:120]}")
    was = json.dumps((run("drawing.view.inspect", {"view": section}) or {}).get("place"), sort_keys=True)
    run("edit.undo", {})
    settle()
    if not near(first, line_of(section)):
        run("edit.redo", {})
        settle()
    check("A3-line-back", near(first, line_of(section)), f"{line_of(section)}")

    # A4. Twenty quick double-clicks on an arrow: each is one flip or none, and the undos lead back to the start.
    cut_of(section)
    arrow = handle("cut_arrow_0")
    before = cut_of(section)[0]
    for _ in range(20):
        call("ui.click", {"x": arrow[0], "y": arrow[1], "double": True})
    time.sleep(4.0)
    settle()
    check("A4-rapid-double-clicks", alive() and near(first, line_of(section)), f"{cut_of(section)[0]}")
    for _ in range(20):
        if cut_of(section)[0] == before:
            break
        run("edit.undo", {})
        settle()
    check("A4-undone", cut_of(section)[0] == before, cut_of(section)[0])

    # A5. A line only 12 mm long (its slide grip hides under 24 px): its slide grip hides, its end grips still show, and an end still drags. (The sheet
    # doesn't zoom out far enough to make the long line short on screen.)
    run("drawing.view.edit", {"view": section, "set": {"line": {**LINE, "points": [[74.0, 50.0], [86.0, 50.0]]}}})
    settle()
    ON_LINE[0] = screen_of(corner[0] + 76, corner[1] + 50)
    short = line_of(section)
    drawn = math.dist(handle("cut_end_0") or (0, 0), handle("cut_end_1") or (0, 0))
    shot("a5-short-leg")
    check("A5-short-leg", handle("cut_end_0") is not None and handle("cut_leg_0") is None, f"line {short}, {drawn:.0f} px; leg grip {handle('cut_leg_0')}")
    end = handle("cut_end_1")
    if end:
        drag(end, moved(end, 0, 12))
        check("A5-end-still-drags", not near(short, line_of(section)), f"{line_of(section)}")
        run("edit.undo", {})
        settle()
    run("edit.undo", {})
    settle()
    ON_LINE[0] = screen_of(corner[0] + 20, corner[1] + 50)
    check("A5-line-back", near(first, line_of(section)), f"{line_of(section)}")

    # D. A section that has a detail, flipped, flipped back, and both undone: the detail shows the same part each time.
    detail = (run("drawing.view.detail", {"parent": section, "boundary": {"circle": {"centre": [55, 12], "radius": 8}},
                                          "scale": "3:1", "place": {"at": [330, 115]}}) or {}).get("view")
    settle()

    def shown():
        """The size of what the detail draws on the sheet, in mm, and the sheet's drawing in bytes: an empty detail has less."""
        box = next((b for b in scene_boxes("view") if b[0] == detail), None)
        svg = (run("drawing.export", {"sheet": "Sheet 1", "format": "svg"}) or {}).get("svg") or ""
        return [round(box[2][i] - box[1][i], 1) for i in (0, 1)] if box else None, len(svg)

    def arrow_twice():
        cut_of(section)
        at = handle("cut_arrow_0")
        call("ui.click", {"x": at[0], "y": at[1], "double": True})
        time.sleep(0.5)
        settle()

    full = shown()
    shot("d1-detail")
    arrow_twice()
    once = shown()
    shot("d2-flipped")
    # An empty detail took 1851 bytes off the sheet's 245004 (main of 20 December); one that shows the part turned keeps them.
    same = lambda a: abs(a[1] - full[1]) < 1000
    check("D1-flipped-detail-shows-its-part", same(once), f"{full} -> {once} (size mm, svg bytes)")
    arrow_twice()
    check("D2-flipped-back", same(shown()), f"{shown()}")
    for i in (1, 2):
        run("edit.undo", {})
        settle()
        check(f"D3-undo-{i}", same(shown()), f"{shown()}")
    check("D3-line-back", near(first, line_of(section)), f"{line_of(section)}")
    run("edit.undo", {})
    settle()

    # P. The pictures the body still needs: a drag held on the part, the placing snap, the direction lock.
    end = end_of(section)
    held(end, moved(end, 0, 12), hold=120)
    shot("p1-end-held")
    let_go()
    run("edit.undo", {})
    settle()
    call("ui.click", {"x": 3, "y": 3})
    call("ui.start", {"command": "drawing.view.section.planned"})
    time.sleep(0.5)
    move_mm(corner[0] + 12.6, corner[1] + 88.5)
    time.sleep(0.5)
    shot("p2-section-tool-snap")
    key("Escape")
    key("Escape")
    call("ui.start", {"command": "drawing.dimension"})
    time.sleep(0.5)
    click_mm(corner[0] + 60, corner[1])
    move_mm(corner[0] + 60, corner[1] - 14)
    time.sleep(0.5)
    shot("p3-dimension-tool-direction")
    key("Escape")
    key("Escape")

    # F. Frame times: 120 moves with no button, then an end dragged 120 steps, then the whole line.
    def frames(label, play, seconds=3.0):
        g0, times, start = page().get("generation"), [], time.time()
        play()
        while time.time() - start < seconds:
            f = (call("ui.inspect", {}) or {}).get("frame_ms")
            if isinstance(f, (int, float)):
                times.append(f)
            time.sleep(0.008)
        times.sort()
        print(f"FRAMES {label}: n {len(times)} median {statistics.median(times):.2f} p95 {times[int(len(times) * 0.95) - 1]:.2f} "
              f"max {times[-1]:.2f}; generation {g0} -> {page().get('generation')}", flush=True)

    end = end_of(section)
    free = screen_of(corner[0] + 80, corner[1] - 12)
    frames("no-drag", lambda: [call("ui.move", {"x": free[0] + (i % 40), "y": free[1]}) for i in range(120)])
    frames("end-held", lambda: call("ui.drag", {"x0": end[0], "y0": end[1], "x1": end[0] - 60, "y1": end[1] - 80, "steps": 120, "hold_end": 300}), 1.8)
    let_go()
    run("edit.undo", {})
    settle()
    cut_of(section)
    grab = ON_LINE[0]
    frames("whole-held", lambda: call("ui.drag", {"x0": grab[0], "y0": grab[1], "x1": grab[0] + 40, "y1": grab[1] - 60, "steps": 120, "hold_end": 300}), 1.8)
    let_go()
    run("edit.undo", {})
    settle()

    # T. Dark and light, 100% and 150%: the grips, the held line and the refusal in each.
    for theme in ("dark", "light"):
        for scale in (1.0, 1.5):
            call("ui.prefs", {"theme": theme, "ui_scale": scale})
            time.sleep(1.5)
            call("ui.view", {"view": "fit"})
            time.sleep(0.6)
            ON_LINE[0] = screen_of(corner[0] + 20, corner[1] + 50)
            tag = f"t-{theme}-{int(scale * 100)}"
            a, b = end_of(section, "cut_end_0"), handle("cut_end_1")
            check(f"T-{theme}-{int(scale * 100)}-grips", a is not None and b is not None, f"{a} {b}")
            if a and b:
                held(b, moved(b, 0, 12), hold=120)
                shot(f"{tag}-held")
                let_go()
                check(f"T-{theme}-{int(scale * 100)}-drag", not near(first, line_of(section)), f"{line_of(section)}")
                run("edit.undo", {})
                settle()
                a, b = end_of(section, "cut_end_0"), handle("cut_end_1")
                held(b, a, hold=120)
                shot(f"{tag}-refused")
                let_go()
                # A drop a hair off the other end is no zero-length line: is it refused, and if not does one undo mend it?
                now = line_of(section)
                check(f"T-{theme}-{int(scale * 100)}-end-on-end-refused", near(first, now), f"{now}")
                if not near(first, now):
                    run("edit.undo", {})
                    settle()
                    check(f"T-{theme}-{int(scale * 100)}-one-undo-mends-it", near(first, line_of(section)), f"{line_of(section)}")
    call("ui.prefs", {"theme": "dark", "ui_scale": 1.0})
    time.sleep(1.0)
    call("ui.view", {"view": "fit"})
    time.sleep(0.6)
    ON_LINE[0] = screen_of(corner[0] + 20, corner[1] + 50)

    # S. Save in the middle of a drag, then after one; reopen a copy; exports hold the line and no grips.
    end = end_of(section)
    held(end, moved(end, 0, 12))
    saved = (out / "rows-saved.solidcraft").resolve()
    run("file.save_as", {"path": str(saved)})
    let_go()
    check("S1-saved-mid-drag", saved.exists() and alive(), f"{saved.exists()}; line {line_of(section)}")
    if near(first, line_of(section)):
        end = end_of(section)
        drag(end, moved(end, 0, 12))
    want = line_of(section)
    run("file.save", {})
    time.sleep(2.0)
    copy = (out / "rows-reopened.solidcraft").resolve()
    shutil.copyfile(saved, copy)
    shot("s2-before")
    for fmt in ("pdf", "svg", "dxf"):
        path = (out / f"rows-sheet.{fmt}").resolve()
        run("drawing.export", {"sheet": "Sheet 1", "format": fmt, "path": str(path)})
        check(f"S3-export-{fmt}", path.exists() and path.stat().st_size > 1000, f"{path.stat().st_size if path.exists() else 0} bytes")
    run("doc.open", {"path": str(copy), "new_tab": True})
    time.sleep(8.0)
    call("ui.workspace", {"workspace": "drawing"})
    settle()
    call("ui.view", {"view": "fit"})
    time.sleep(0.6)
    ON_LINE[0] = screen_of(*[(p + q) / 2 + (0 if i else -30) for i, (p, q) in enumerate(zip(*want))]) if want else None
    if want:
        (x0, y0), (x1, y1) = want
        t = 0.2
        ON_LINE[0] = screen_of(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t)
    check("S2-reopened", near(want, line_of(section)), f"{line_of(section)} want {want}")
    shot("s2-reopened")

    # Z. A tiny sheet and a huge one: the same drag, the same one step.
    for tag, size, scale, at in [("tiny", (210, 148), "1:4", (60, 115)), ("huge", (5000, 3500), "10:1", (2500, 2300))]:
        t, s, corner2, k2 = drawing(size, scale, at, new=True)
        was = line_of(s) if s else None
        check(f"Z-{tag}-sheet", page().get("size_mm") == [float(x) for x in size], f"{page().get('size_mm')} want {size}")
        check(f"Z-{tag}-grips", was is not None, f"sheet {page().get('size_mm')} line {was}")
        shot(f"z-{tag}")
        if was:
            end = end_of(s)
            drag(end, [end[0], end[1] - 25])
            now = line_of(s)
            check(f"Z-{tag}-drag", not near(was, now, 0.02 * k2), f"{was} -> {now}")
            shot(f"z-{tag}-dragged")
            run("edit.undo", {})
            settle()
            check(f"Z-{tag}-one-undo-step", near(was, line_of(s), 0.35 * max(k2, 1)), f"{line_of(s)}")
except Exception as e:  # a row that can't run is a failure with its reason, not a silent stop
    import traceback
    traceback.print_exc(file=sys.stdout)
    failed.append(f"stopped:{type(e).__name__}")
finally:
    print("RESULT", "FAIL " + ",".join(failed) if failed else "PASS", flush=True)
    try:
        app.terminate()
    except Exception:
        pass
sys.exit(1 if failed else 0)
