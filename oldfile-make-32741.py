"""#32741: an older drawing whose section hides only its letter. usage: python -I run.py <exe> <out dir> <port> make | open <file> [tag]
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
    if mode == "make":
        run("solid.box", {"length": 100, "width": 60, "height": 20, "body_name": "Block"}); run("drawing.create", {})
        front = (run("drawing.view.base", {"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": [120, 200]}) or {}).get("view")
        sec = None
        for line in ({"kind": "full", "points": [[-20, 10], [120, 10]], "arrows": "right"}, {"kind": "full", "points": [[-70, 0], [70, 0]], "arrows": "right"}):
            sec = (run("drawing.view.section", {"parent": front, "line": line}) or {}).get("view")
            if sec: print("SECTION line", json.dumps(line)); break
        print("VIEWS front", front, "section", sec); time.sleep(2)
        export("letter-shown")
        run("drawing.view.edit", {"view": sec, "set": {"label": {"shown": True, "show_letter": False}}}); time.sleep(2)
        print("SECTION now", json.dumps(run("drawing.view.inspect", {"view": sec}))[:900])
        print("SAVED", json.dumps(run("file.save_as", {"path": str((out / "old-hidden-letter.sc").resolve())}))[:200])
        export("old"); call("ui.workspace", {"workspace": "drawing"}); time.sleep(2); call("ui.screenshot", {"path": str((out / "old.png").resolve())})
    else:
        src, tag = Path(sys.argv[5]), sys.argv[6] if len(sys.argv) > 6 else "new"
        (out / tag).mkdir(exist_ok=True)
        # The same file name: the title block prints it.
        copy = (out / tag / src.name).resolve(); shutil.copyfile(src, copy)
        print("OPEN", json.dumps(run("doc.open", {"path": str(copy)}))[:200]); time.sleep(2)
        d = (run("drawing.list", {}) or {}); print("DRAWINGS", json.dumps(d)[:300])
        ds = d.get("drawings") or []
        if ds: print("OPENED", json.dumps(run("drawing.open", {"drawing": ds[0].get("id") or ds[0].get("drawing")}))[:200])
        call("ui.workspace", {"workspace": "drawing"}); time.sleep(4); export(tag)
        call("ui.screenshot", {"path": str((out / f"{tag}.png").resolve())})
finally:
    print("RESULT", "ERRORS " + ",".join(bad) if bad else "DONE", flush=True)
    try: call("app.quit")
    except Exception: pass
    time.sleep(3)
    if app.poll() is None: app.kill()
