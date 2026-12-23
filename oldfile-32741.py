"""#32741: an older drawing whose section hides only its letter. usage: python -I run.py <exe> <out dir> <port> rest <file>
make: build the drawing, save old-hidden-letter.sc, export; also export with the letter shown, to see what the line looks like.
open: open a COPY of the file, export the same three."""
import json, os, secrets, socket, subprocess, sys, time, shutil, hashlib
from pathlib import Path
exe, out, port, mode = sys.argv[1], Path(sys.argv[2]), int(sys.argv[3]), sys.argv[4]; out.mkdir(parents=True, exist_ok=True)
prof = out / f"profile-{int(time.time())}"; env, token = dict(os.environ), secrets.token_hex(32)
for n, d in [("SETTINGS", "settings"), ("RECOVERY", "recovery"), ("CRASH", "crash"), ("CONTROL", "control")]:
    (prof / d).mkdir(parents=True, exist_ok=True); env[f"SOLIDCRAFT_{n}_DIR"] = str((prof / d).resolve())
env["SOLIDCRAFT_CONTROL_TOKEN"], env["SOLIDCRAFT_NO_TELEMETRY"] = token, "1"
app = subprocess.Popen([exe, "--control", str(port)], env=env, stderr=open(out / "stderr.log", "w", encoding="utf-8")); print("PID", app.pid)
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
            if "error" in a: bad.append(method); print("ERROR", json.dumps(params)[:300], str(a["error"])[:400], flush=True)
            return a.get("result")
def run(c, p): return call("engine.execute", {"command": c, "params": p})
def export(tag):
    for f in ("svg", "dxf", "pdf"):
        path = (out / f"{tag}.{f}").resolve(); q = {"sheet": "Sheet 1", "format": f, "path": str(path)}
        a = run("drawing.export", q) or {}
        if path.exists(): b = path.read_bytes(); print("FILE", path.name, len(b), hashlib.sha256(b).hexdigest()[:16], "views", json.dumps([(v.get("view"), v.get("status")) for v in a.get("views", [])]), flush=True)
def section():
    info = run("drawing.inspect", {}) or {}
    return next((v for sh in info.get("sheets") or [] for v in sh.get("views") or [] if v.get("kind") == "section" or "section" in json.dumps(v.get("kind"))), None)
try:
    call("ui.resize", {"width": 1280, "height": 720})
    src = Path(sys.argv[5]); (out / "rest").mkdir(exist_ok=True)
    copy = (out / "rest" / src.name).resolve(); shutil.copyfile(src, copy)
    def shot(n): call("ui.screenshot", {"path": str((out / f"{n}.png").resolve())})
    def quiet():
        time.sleep(1.0)
        for _ in range(100):
            p = (call("ui.inspect", {}) or {}).get("sheet_page") or {}
            if not p.get("working") and not p.get("waiting_views"): break
            time.sleep(0.1)
        time.sleep(0.5)
    def at(x, y):
        st = call("ui.inspect", {}); l, t, w, h = st["viewport"]; v = st["sheet_page"]["visible_mm"]
        return l + (x - v[0]) / (v[2] - v[0]) * w, t + (v[3] - y) / (v[3] - v[1]) * h
    def opened(path):
        run("doc.open", {"path": str(path)}); time.sleep(2)
        ds = (run("drawing.list", {}) or {}).get("drawings") or []
        run("drawing.open", {"drawing": ds[0]["id"]}); call("ui.workspace", {"workspace": "drawing"}); time.sleep(3); quiet()
    def label():
        sheets = (run("drawing.inspect", {}) or {}).get("sheets") or []
        for sh in sheets:
            for v in sh.get("views") or []:
                i = v if isinstance(v, str) else v.get("id") or v.get("view")
                d = run("drawing.view.inspect", {"view": i}) or {}
                if d.get("kind") == "section" or "section" in str(d.get("kind")): return i, d
        return None, {}
    opened(copy); sec, d = label(); print("LABEL opened", json.dumps(d.get("label")), flush=True); export("r0-opened")
    b = next((o["bounds_mm"] for o in (run("drawing.scene", {"sheet": "Sheet 1"}) or {}).get("objects", []) if sec in (o.get("object"), o.get("id"))), None) or d.get("boundary_mm")
    print("SECTION", sec, b, flush=True)
    x, y = at(b["min"][0] + 4, b["min"][1] + 0.0); call("ui.click", {"x": x, "y": y}); quiet(); shot("r1-selected")
    call("ui.click", {"x": 976, "y": 293}); quiet(); shot("r2-ticked"); print("LABEL ticked", json.dumps((label()[1]).get("label")), flush=True); export("r2-ticked")
    print("UNDO", json.dumps(run("edit.undo", {})), flush=True); quiet(); shot("r3-undone"); print("LABEL undone", json.dumps((label()[1]).get("label")), flush=True); export("r3-undone")
    run("file.save", {}); time.sleep(2); again = (out / "rest" / "again"); again.mkdir(exist_ok=True); shutil.copyfile(copy, again / src.name)
    opened((again / src.name).resolve()); print("LABEL reopened", json.dumps((label()[1]).get("label")), flush=True); shot("r4-reopened"); export("r4-reopened")
finally:
    print("RESULT", "ERRORS " + ",".join(bad) if bad else "DONE", flush=True)
    try: call("app.quit")
    except Exception: pass
    time.sleep(3)
    if app.poll() is None: app.kill()
