"""#32725 (22 Dec): the first drawing sheet shown after the app starts, and the frames after it, compared between
builds: main, the PR (pr) and the PR with one renderer (one). Each is built with first-sheet-patch.py. Each round starts each
app fresh, a different one first each time:
  1. opens the design (its drawing is made once, before the rounds) and waits until it is still;
  2. FIRST: opens the drawing, until the sheet is still;
  3. PAN: six middle-button pans of 120 steps over the still sheet;
  4. AGAIN: back to the model and to the same drawing. What FIRST has over AGAIN is paid once per app start.
Per part: frame time less the wait for the screen: worst, median, p95. For FIRST also the renderers made in it (total,
shader, pipeline) and the frame that made one. The driver keeps compiled shaders on disk, so round 1 is listed by itself:
this can't show a driver that has never seen the shader.
A picture's own time isn't comparable between pr and one: one's also has its texture and copied meshes. Compare the frames.
usage: python -I first-sheet-timing.py <out dir> <port> <design> <rounds> main=<exe> pr=<exe> [one=<exe>]
       python -I first-sheet-timing.py --selftest
"""
import json, os, secrets, shutil, socket, statistics, subprocess, sys, time
from pathlib import Path


def read_log(text):
    """The log's events: frames of the main window, renderers, pictures, and the adapter's line."""
    frames, renderers, pictures, adapter = [], [], [], None
    for line in text.splitlines():
        p = line.split()
        try:
            if p[0] == "F" and len(p) == 9 and p[2] == "1":
                end, total, ui, tess, paint, wait, verts = (int(v) for v in (p[1], *p[3:]))
                frames.append({"end": end, "start": end - total, "ms": max(total - wait, 0) / 1000, "ui": ui / 1000, "tess": tess / 1000,
                               "paint": max(paint - wait, 0) / 1000, "verts": verts})
            elif p[0] == "R" and len(p) == 5:
                renderers.append({"end": int(p[1]), "ms": int(p[2]) / 1000, "shader": int(p[3]) / 1000, "pipeline": int(p[4]) / 1000})
            elif p[0] == "P" and len(p) == 4:
                pictures.append({"end": int(p[1]), "ms": int(p[2]) / 1000, "size": p[3]})
            elif p[0] == "A":
                adapter = line.split(" ", 2)[2]
        except (ValueError, IndexError):
            pass  # a line cut short when the app was closed
    return frames, renderers, pictures, adapter


def p95(values):
    s = sorted(values)
    return s[int(0.95 * (len(s) - 1))] if s else float("nan")


def part(log, since, until):
    """What happened between two times (unix us): the frames that ENDED in it, and the renderers and pictures made."""
    frames, renderers, pictures, _ = log
    within = lambda rows: [r for r in rows if since <= r["end"] <= until]
    shown = within(frames)
    ms = [f["ms"] for f in shown]
    made = within(renderers)
    for r in made:
        f = next((f for f in shown if f["start"] <= r["end"] <= f["end"]), None)
        r["frame_ms"] = f and f["ms"]
    worst = max(shown, key=lambda f: f["ms"], default=None)
    return {"n": len(ms), "worst": worst, "median": statistics.median(ms) if ms else float("nan"), "p95": p95(ms), "ms": ms,
            "renderers": made, "pictures": within(pictures), "verts": statistics.median([f["verts"] for f in shown]) if shown else 0}


def selftest():
    log = "\n".join(["A 1 Dx12 DiscreteGpu drv 1.0 | Card", "R 100 90 40 45", "F 10000 1 5000 1000 500 3500 3000 100",
                     "R 30000 9000 4000 4500", "P 30500 9600 800x600", "F 40000 1 20000 5000 1000 14000 2000 900", "F 41000 0 99999 0 0 0 0 5",
                     "F 60000 1 4000 1000 500 2500 2000 50", "F 60"])
    got = read_log(log)
    assert got[3] == "Dx12 DiscreteGpu drv 1.0 | Card"
    assert [f["ms"] for f in got[0]] == [2.0, 18.0, 2.0], "the wait is taken off, other windows and cut lines left out"
    first = part(got, 20000, 50000)
    assert (first["n"], first["worst"]["ms"], len(first["renderers"]), first["renderers"][0]["frame_ms"]) == (1, 18.0, 1, 18.0)
    assert first["worst"]["paint"] == 12.0 and first["pictures"][0]["ms"] == 9.6
    assert part(got, 50000, 70000)["renderers"] == [] and part(got, 70000, 80000)["worst"] is None
    assert p95(list(range(100))) == 94
    print("selftest passed")


class App:
    def __init__(self, exe, tag, out, port):
        self.log = (out / f"{tag}.log").resolve()
        self.log.unlink(missing_ok=True)
        profile = out / f"profile-{tag}-{int(time.time())}"
        env, self.token = dict(os.environ), secrets.token_hex(32)
        for name in ("SETTINGS", "RECOVERY", "CRASH", "CONTROL"):
            (profile / name.lower()).mkdir(parents=True, exist_ok=True)
            env[f"SOLIDCRAFT_{name}_DIR"] = str((profile / name.lower()).resolve())
        env.update(SOLIDCRAFT_CONTROL_TOKEN=self.token, SOLIDCRAFT_NO_TELEMETRY="1", SC_FIRST_SHEET_LOG=str(self.log))
        self.stderr = open(out / f"{tag}-stderr.txt", "w", encoding="utf-8")
        self.next_id = 0
        self.process = subprocess.Popen([exe, "--control", str(port)], env=env, stderr=self.stderr)
        try:
            self.connect(port)
        except BaseException:
            self.close()
            raise

    def connect(self, port):
        for _ in range(120):
            if self.process.poll() is not None:
                raise RuntimeError(f"the app ended by itself ({self.process.poll()})")
            try:
                self.sock = socket.create_connection(("127.0.0.1", port), timeout=5)
                break
            except OSError:
                time.sleep(1)
        else:
            raise RuntimeError("no control channel")
        self.sock.settimeout(300)
        self.reader = self.sock.makefile("r", encoding="utf-8")

    def ask(self, method, params):
        self.next_id += 1
        message = {"id": self.next_id, "method": method, "params": params}
        if self.next_id == 1:
            message["token"] = self.token
        self.sock.sendall((json.dumps(message) + "\n").encode())
        while True:
            line = self.reader.readline()
            if not line:
                raise RuntimeError(f"the app closed the channel during {method}")
            reply = json.loads(line)
            if reply.get("id") == self.next_id:
                return reply

    def call(self, method, params=None):
        reply = self.ask(method, params or {})
        # A request over the channel's 60 s keeps running: wait for its own reply.
        while reply.get("running"):
            time.sleep(1)
            pending = self.ask("control.pending", {}).get("result") or {}
            if pending.get("done"):
                reply = pending.get("reply") or {}
        if reply.get("ok") is False or "error" in reply:
            raise RuntimeError(f"{method} {json.dumps(params)[:160]}: {json.dumps(reply)[:300]}")
        return reply.get("result")

    def run(self, command, params):
        return self.call("engine.execute", {"command": command, "params": params})

    def settle(self, sheet, limit=180):
        """Until nothing has changed for a second (with `sheet`, the sheet page's own word for it too)."""
        started, last, since = time.time(), None, time.time()
        while time.time() - started < limit:
            page = (self.call("ui.inspect") or {}).get("sheet_page") or {}
            now = (page.get("generation"), json.dumps(page.get("visible_mm")))
            busy = sheet and (not page or page.get("generation") is None or page.get("working") or page.get("waiting_views"))
            if busy or now != last:
                last, since = now, time.time()
            elif time.time() - since > 1:
                return
            time.sleep(0.05)
        raise RuntimeError(f"not still after {limit} s")

    def close(self):
        try:
            self.call("app.quit")
        except Exception:
            pass
        for _ in range(20):
            if self.process.poll() is not None:
                break
            time.sleep(0.25)
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait(10)
        self.stderr.close()


def us():
    return int(time.time() * 1e6)


def prepare(exe, out, port, design):
    """The design with a drawing of its standard views, saved once for every round. Returns the file and the drawing."""
    copy, saved = (out / "design-in.solidcraft").resolve(), (out / "design-with-sheet.solidcraft").resolve()
    shutil.copyfile(design, copy)
    saved.unlink(missing_ok=True)
    app = App(exe, "prepare", out, port)
    try:
        app.run("doc.open", {"path": str(copy)})
        made = app.run("drawing.create", {})
        app.run("drawing.view.standard", {"sheet": "Sheet 1"})
        app.call("ui.workspace", {"workspace": "drawing"})
        app.settle(True)
        app.run("file.save_as", {"path": str(saved)})
        app.call("ui.screenshot", {"path": str((out / "prepared.png").resolve())})
    finally:
        app.close()
    if not saved.exists():
        sys.exit("the prepared design was not saved")
    return saved, made["id"]


def one(exe, tag, out, port, design, drawing):
    copy = (out / f"{tag}.solidcraft").resolve()
    shutil.copyfile(design, copy)
    app = App(exe, tag, out, port)
    marks = {}
    try:
        app.call("ui.resize", {"width": 1600, "height": 900})
        app.run("doc.open", {"path": str(copy)})
        app.call("ui.workspace", {"workspace": "design"})
        app.settle(False)
        time.sleep(3)  # the 3D view's shaders are made in the background: not in the first sheet's time
        started = us()
        app.run("drawing.open", {"drawing": drawing})
        app.call("ui.workspace", {"workspace": "drawing"})
        app.settle(True)
        marks["first"] = (started, us())
        x, y, w, h = app.call("ui.inspect")["viewport"]
        started = us()
        for i in range(6):
            way = 120 if i % 2 == 0 else -120
            app.call("ui.drag", {"x0": x + w * 0.45, "y0": y + h * 0.5, "x1": x + w * 0.45 + way, "y1": y + h * 0.5, "steps": 120, "button": "middle"})
            time.sleep(0.3)
            app.settle(True)
        marks["pan"] = (started, us())
        app.call("ui.screenshot", {"path": str((out / f"{tag}.png").resolve())})
        app.call("ui.workspace", {"workspace": "design"})
        app.settle(False)
        started = us()
        app.call("ui.workspace", {"workspace": "drawing"})
        app.settle(True)
        marks["again"] = (started, us())
    finally:
        app.close()
        copy.unlink(missing_ok=True)
    log = read_log(app.log.read_text(encoding="utf-8", errors="replace"))
    return {name: part(log, *times) for name, times in marks.items()} | {"adapter": log[3], "started": len(log[1])}


def main():
    out, port, design, rounds = Path(sys.argv[1]), int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
    exes = dict(arg.split("=", 1) for arg in sys.argv[5:])
    if "main" not in exes or len(exes) < 2 or not all(Path(exe).is_file() for exe in exes.values()):
        sys.exit("give main=<exe> and at least one other build, each a file that is there")
    out.mkdir(parents=True, exist_ok=True)
    prepared, drawing = prepare(exes["main"], out, port, design)
    sides = list(exes)
    rows = {side: [] for side in sides}
    for n in range(rounds):
        for side in sides[n % len(sides):] + sides[:n % len(sides)]:
            port += 1
            row = one(exes[side], f"{side}-{n + 1}", out, port, prepared, drawing)
            rows[side].append(row)
            first, worst = row["first"], row["first"]["worst"]
            if n == 0:
                print(f"ADAPTER {side}: {row['adapter']}", flush=True)
            if not worst:
                sys.exit(f"RESULT FAIL {side} round {n + 1}: no frames in the log (is the app built with first-sheet-patch.py?)")
            print(f"FIRST {side} round {n + 1}: worst frame {worst['ms']:.1f} ms (interface {worst['ui']:.1f}, tessellate {worst['tess']:.1f}, "
                  f"paint {worst['paint']:.1f}), n {first['n']}; shown again: worst {row['again']['worst']['ms'] if row['again']['worst'] else float('nan'):.1f} ms", flush=True)
            for r in first["renderers"]:
                print(f"  RENDERER {side} round {n + 1}: {r['ms']:.2f} ms (shader {r['shader']:.2f}, pipeline {r['pipeline']:.2f}) in a frame of "
                      f"{r['frame_ms'] if r['frame_ms'] is not None else float('nan'):.1f} ms", flush=True)
            for p in first["pictures"][:3]:
                print(f"  PICTURE {side} round {n + 1}: {p['ms']:.2f} ms, {p['size']}", flush=True)
    summary = {}
    for side, got in rows.items():
        worst = [r["first"]["worst"]["ms"] for r in got]
        again = [r["again"]["worst"]["ms"] for r in got if r["again"]["worst"]]
        pan = [ms for r in got for ms in r["pan"]["ms"]]
        made = [x["ms"] for r in got for x in r["first"]["renderers"]]
        summary[side] = {"first_worst": worst, "again_worst": again, "renderer_ms": made, "pan_n": len(pan),
                         "pan_median": statistics.median(pan) if pan else None, "pan_p95": p95(pan) if pan else None, "pan_worst": max(pan, default=None),
                         "pan_vertices": statistics.median([r["pan"]["verts"] for r in got])}
        s = summary[side]
        print(f"SUMMARY {side}: first sheet, worst frame: median {statistics.median(worst):.1f}, highest {max(worst):.1f} ms over {len(worst)} starts; "
              f"shown again: median {statistics.median(again) if again else float('nan'):.1f} ms; renderer made: "
              f"{f'median {statistics.median(made):.2f}, highest {max(made):.2f} ms' if made else 'none'}", flush=True)
        if pan:
            print(f"SUMMARY {side}: pans: median {s['pan_median']:.2f}, p95 {s['pan_p95']:.2f}, worst {s['pan_worst']:.1f} ms (n {len(pan)}), "
                  f"{s['pan_vertices']:.0f} vertices a frame", flush=True)
    (out / "summary.json").write_text(json.dumps(summary, indent=1))
    if not all(s["pan_n"] for s in summary.values()):
        sys.exit("RESULT FAIL: a side has no pan frames")
    for side in (s for s in sides if s != "main"):
        if any(not r["first"]["pictures"] for r in rows[side]) or summary[side]["pan_vertices"] > 0.9 * summary["main"]["pan_vertices"]:
            sys.exit(f"RESULT INVALID: {side} didn't use its picture, so this doesn't compare the ways (a shaded view, or a window that takes none?)")
    print("RESULT DONE", flush=True)


if __name__ == "__main__":
    selftest() if sys.argv[1:] == ["--selftest"] else main()
