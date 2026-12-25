"""#27222's real-use drawing: a machined bracket with the notes a shop drawing carries, styled. Control channel for
setup only; the hands-on rows are done with the real mouse on the file this saves.
usage: python -I real-use.py <exe> <out dir> <port>   (an exe built from #27222; not run yet)"""
import json, os, secrets, socket, subprocess, sys, time
from pathlib import Path
exe, out, port = sys.argv[1], Path(sys.argv[2]), int(sys.argv[3]); out.mkdir(parents=True, exist_ok=True)
prof = out / f"profile-{int(time.time())}"; env, token = dict(os.environ), secrets.token_hex(32)
for n, d in [("SETTINGS", "settings"), ("RECOVERY", "recovery"), ("CRASH", "crash"), ("CONTROL", "control")]:
    (prof / d).mkdir(parents=True, exist_ok=True); env[f"SOLIDCRAFT_{n}_DIR"] = str((prof / d).resolve())
env["SOLIDCRAFT_CONTROL_TOKEN"], env["SOLIDCRAFT_NO_TELEMETRY"] = token, "1"
app = subprocess.Popen([exe, "--control", str(port)], env=env, stderr=open(out / "stderr.log", "w", encoding="utf-8"))
for _ in range(120):
    try: s = socket.create_connection(("127.0.0.1", port), timeout=5); break
    except OSError: time.sleep(1)
else: sys.exit("no control channel")
s.settimeout(300); r, n, bad = s.makefile("r", encoding="utf-8"), 0, []
def call(method, params=None):
    global n
    n += 1; msg = {"id": n, "method": method, "params": params or {}}
    if n == 1: msg["token"] = token
    s.sendall((json.dumps(msg) + "\n").encode())
    while True:
        a = json.loads(r.readline())
        if a.get("id") == n:
            if "error" in a: bad.append(method); print("ERROR", json.dumps(params)[:200], a["error"], flush=True)
            return a.get("result")
def run(c, p): return call("engine.execute", {"command": c, "params": p})
def t(text, **style): return {"content": {"text": text}, **({"style": style} if style else {})}
def f(source, key): return {"content": {"field": {"source": source, "key": key}}}
def p(*runs, **how): return {"runs": list(runs), **how}
RED, BLUE = "#c81010", "#0000ff"
try:
    call("ui.resize", {"width": 1280, "height": 720})
    run("solid.box", {"length": 120, "width": 80, "height": 14, "body_name": "Bracket"})
    run("solid.box", {"length": 120, "width": 14, "height": 60, "corner": [0, 66, 14], "operation": "join", "targets": ["Bracket"], "name": "Upright"})
    for k, (x, y) in enumerate([(16, 16), (104, 16), (16, 50), (104, 50)]):
        run("solid.cylinder", {"radius": 4.5, "height": 20, "base": [x, y, -3], "axis": "Z", "operation": "cut", "targets": ["Bracket"], "name": f"Hole {k + 1}"})
    run("drawing.create", {})
    front = (run("drawing.view.base", {"sheet": "Sheet 1", "view": "top", "scale": "1:1", "position_mm": [110, 200]}) or {}).get("view")
    run("drawing.view.projected", {"parent": front, "side": "right"}); run("drawing.view.projected", {"parent": front, "side": "below"})
    sheet = {"sheet": "Sheet 1"}
    notes = [run("drawing.note.add", {"anchor": sheet, "at": [255, 270], "align": "left", "wrap_mm": 140, "content": [
        p(t("GENERAL NOTES", underline=True, size_mm=5)),
        p(t("All dimensions in mm, after coating."), list="number"),
        p(t("Remove burrs and break sharp edges 0.3 to 0.5 mm."), list="number"),
        p(t("Surface roughness Ra 3.2 µm unless shown."), list="number"),
        p(t("Coat the outside faces only, 60 to 80 µm:"), list="number"),
        p(t("primer, one coat"), list="letter", indent=1), p(t("top coat, RAL 7016"), list="letter", indent=1),
        p(t("DO NOT COAT", colour=RED, underline=True), t(" the four holes or the mounting face."), list="number"),
    ]})]
    notes.append(run("drawing.note.add", {"anchor": sheet, "at": [255, 175], "align": "left", "content": [
        p(t("Part ", italic=True), f("component", "name"), t(", mass "), f("component", "mass"), t(", area 0.031 m"), t("2", baseline="super"))]}))
    notes.append(run("drawing.note.add", {"anchor": sheet, "at": [255, 160], "align": "left", "content": [
        p(t("Superseded: 3 holes", strike=True), t("  "), t("4 holes from revision B", colour=BLUE))]}))
    print("NOTES", [bool(x) for x in notes], flush=True); time.sleep(3)
    call("ui.workspace", {"workspace": "drawing"}); time.sleep(2)
    call("ui.screenshot", {"path": str((out / "sheet.png").resolve())})
    run("file.save_as", {"path": str((out / "bracket-notes.solidcraft").resolve())})
    for fmt in ("pdf", "svg", "dxf"):
        for lines in (("black", "kinds") if fmt != "dxf" else (None,)):
            q = {"sheet": "Sheet 1", "format": fmt, "path": str((out / f"sheet-{lines or 'dxf'}.{fmt}").resolve())}
            if lines: q["lines"] = lines
            a = run("drawing.export", q) or {}; print("EXPORT", fmt, lines, json.dumps(a.get("report")), flush=True)
finally:
    print("RESULT", "FAIL " + ",".join(bad) if bad else "MADE", flush=True)
    try: call("app.quit")
    except Exception: pass
    time.sleep(3)
    if app.poll() is None: app.kill()
