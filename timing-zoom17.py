"""The sharp redraw's timing (24 Dec), for a build with probe17-make.py applied. One app start for each arrangement.
usage: python -I timing-zoom17.py <solidcraft.exe> <out dir> <port> <design>
<design>: the sample rover used for #36458's table (its drawing is made here: one sheet, the standard views).
Nothing else may run on the PC. Keep the mouse still: the pointer is the control channel's.

Rows, each twice, at 1280 x 720:
  slow  20 wheel steps, one every 1/6 s (a step every 10 frames), in and out
  fast  60 wheel steps, one every 1/60 s
  pan   30 small moves, then a rest of 0.6 s (the redraw 0.25 s after a pan)
  rest  the pointer moving 1 to 3 points over empty paper for 3 s, nothing else changing (paper and shaded only)
Arrangements: pointer on a view / on empty paper / on a view with the highlight left out (PROBE17_NO_LIT) /
shaded: empty paper again, with one of the views set to shaded with edges (#38674) / threads.
"shaded" is read against "on-paper": the same lines on the sheet, plus one picture. A sheet with a shaded view keeps no
picture of its lines, so "redraws 0" is what the code should give there. Its frame gaps are the answer.
Printed for each row: frames, median, p95 and longest gap in ms, frames over 16.7 ms, the app's own time in a frame,
how many redraws and what the middle one's parts took. The raw lines stay in <out dir>.
"""
import json, os, re, secrets, socket, statistics, subprocess, sys, time
from pathlib import Path

exe, out, port, design = sys.argv[1], Path(sys.argv[2]), int(sys.argv[3]), Path(sys.argv[4])
out.mkdir(parents=True, exist_ok=True)


class App:
    def __init__(self, tag, extra):
        self.log_path = out / f"{tag}-stderr.log"
        profile = out / f"profile-{tag}-{int(time.time())}"
        env = dict(os.environ, PROBE17_SPIN="1", **extra)
        for name, sub in [("SETTINGS", "settings"), ("RECOVERY", "recovery"), ("CRASH", "crash"), ("CONTROL", "control")]:
            (profile / sub).mkdir(parents=True)
            env[f"SOLIDCRAFT_{name}_DIR"] = str((profile / sub).resolve())
        self.token = env["SOLIDCRAFT_CONTROL_TOKEN"] = secrets.token_hex(32)
        self.log = open(self.log_path, "w", encoding="utf-8")
        self.process = subprocess.Popen([exe, "--control", str(port)], env=env, stderr=self.log)
        self.next = 0
        for _ in range(120):
            try:
                self.sock = socket.create_connection(("127.0.0.1", port), timeout=5)
                break
            except OSError:
                time.sleep(1)
        else:
            self.process.terminate()
            sys.exit("no control channel")
        self.sock.settimeout(300)
        self.reader = self.sock.makefile("r", encoding="utf-8")

    def request(self, method, params):
        self.next += 1
        message = {"id": self.next, "method": method, "params": params}
        if self.next == 1:
            message["token"] = self.token
        self.sock.sendall((json.dumps(message) + "\n").encode())
        while True:
            line = self.reader.readline()
            if not line:
                sys.exit(f"the app closed the channel during {method}")
            reply = json.loads(line)
            if reply.get("id") == self.next:
                return reply

    def call(self, method, **params):
        reply = self.request(method, params)
        while reply.get("running"):
            time.sleep(1)
            pending = self.request("control.pending", {}).get("result") or {}
            if pending.get("done"):
                reply = pending.get("reply") or {}
        if "error" in reply:
            print("ERROR", method, json.dumps(params)[:160], reply["error"], flush=True)
        return reply.get("result") or {}

    def run(self, command, **params):
        return self.call("engine.execute", command=command, params=params)

    def page(self):
        state = self.call("ui.inspect")
        return state, state.get("sheet_page") or {}

    def settle(self, limit=300):
        last, still, began = None, 0, time.perf_counter()
        while still < 8 and time.perf_counter() - began < limit:
            page = self.page()[1]
            now = page.get("generation")
            still = still + 1 if now == last and not page.get("working") and not page.get("waiting_views") else 0
            last = now
            time.sleep(0.15)
        if still < 8:
            print("NOT SETTLED", flush=True)

    def close(self):
        self.sock.close()
        self.process.terminate()
        self.process.wait(30)
        self.log.close()


def points(app):
    """A point on the largest view and a point of the paper with nothing under it, found by hovering."""
    state, page = app.page()
    left, top, width, height = state["viewport"]
    found = {}
    for row in range(1, 16):
        for column in range(1, 24):
            x, y = left + width * column / 24, top + height * row / 16
            app.call("ui.move", x=x, y=y)
            time.sleep(0.05)
            hover = app.page()[1].get("hover")
            found.setdefault("view" if hover else "paper", []).append((x, y, (hover or {}).get("object")))
    middle = (left + width / 2, top + height / 2)
    near = lambda p: (p[0] - middle[0]) ** 2 + (p[1] - middle[1]) ** 2
    views = {o["object"] for o in app.run("drawing.scene", sheet="Sheet 1").get("objects", []) if o.get("kind") == "view"}
    on_view = [p for p in found.get("view", []) if p[2] in views]
    return min(on_view, key=near, default=None), min(found.get("paper", []), key=near, default=None)


def row(app, label, work):
    app.log.flush()
    start = app.log_path.stat().st_size
    work()
    time.sleep(0.8)
    text = app.log_path.read_bytes()[start:].decode("utf-8", "replace")
    gaps = sorted(int(g) / 1000 for g in re.findall(r"PROBE17 frame gap=(\d+)", text))
    own = [int(v) / 1000 for v in re.findall(r"PROBE17 frame gap=\d+ ui_us=(\d+)", text)]
    pictures = [dict((k, int(v)) for k, v in re.findall(r"(\w+)=(\d+)", line)) for line in re.findall(r"PROBE17 picture (.*)", text)]
    lit = [int(v) / 1000 for v in re.findall(r"PROBE17 lit us=(\d+)", text)]
    marks = [int(v) / 1000 for v in re.findall(r"PROBE17 marks us=(\d+)", text)]
    if not gaps:
        print(f"{label}: no frames", flush=True)
        return
    print(f"{label}: frames {len(gaps)} median {statistics.median(gaps):.1f} p95 {gaps[int(0.95 * (len(gaps) - 1))]:.1f} longest "
          f"{gaps[-1]:.1f} over16.7 {sum(g > 16.7 for g in gaps)} | app's own median {statistics.median(own) if own else 0:.1f} | redraws {len(pictures)} | lit median "
          f"{statistics.median(lit) if lit else 0:.2f} longest {max(lit, default=0):.2f} ms | marks made {len(marks)} longest "
          f"{max(marks, default=0):.1f} ms", flush=True)
    if pictures:
        cost = lambda p: sum(p[k] for k in ("marks", "runs", "shapes", "triangles", "clone", "upload", "draw"))
        middle = sorted(pictures, key=cost)[len(pictures) // 2]
        print("   middle redraw (us):", json.dumps(middle), flush=True)
    for n, us in re.findall(r"PROBE17 threads n=(\d+) us=(\d+)", text)[:4]:
        print(f"   triangles with {n} threads: {int(us) / 1000:.1f} ms", flush=True)


def wheel(app, at, steps, gap, delta):
    began = time.perf_counter()
    for i in range(steps):
        app.call("ui.scroll", x=at[0], y=at[1], delta=delta if (i // 5) % 2 == 0 else -delta)
        time.sleep(max(0.0, began + (i + 1) * gap - time.perf_counter()))


def pan(app, at):
    for i in range(30):
        # A touchpad's pan is a wheel turned sideways in points where the app takes it; the middle button always pans.
        app.call("ui.drag", x0=at[0], y0=at[1], x1=at[0] + 4 * (1 if i % 2 else -1), y1=at[1] + 3, steps=2, button="middle")
        time.sleep(0.03)
    time.sleep(0.6)


def rest(app, at):
    for i in range(90):
        app.call("ui.move", x=at[0] + i % 3 + 1, y=at[1] + (i // 3) % 3)
        time.sleep(1 / 30)


def shade(app, tag, view):
    """Sets one view to shaded with edges and checks that it alone is. The one under the pointer's place, else the first.
    A projected view follows its parent's style, so any that followed is given the style it had."""
    style = lambda v: app.run("drawing.view.inspect", view=v).get("settings", {}).get("visual_style", {}).get("value")
    views = [o["object"] for o in app.run("drawing.scene", sheet="Sheet 1").get("objects", []) if o.get("kind") == "view"]
    one = view[2] if view else next(iter(views), None)
    if one is None:
        print(f"{tag}: NO VIEW TO SHADE", flush=True)
        return False
    before = {v: style(v) for v in views}
    app.run("drawing.view.edit", view=one, set={"visual_style": "shaded_with_edges"})
    for v in views:
        if v != one and before[v] and style(v) != before[v]:
            app.run("drawing.view.edit", view=v, set={"visual_style": before[v]})
    app.settle()
    time.sleep(3)  # the view's picture comes after its lines
    app.settle()
    after = {v: style(v) for v in views}
    took = after == {**before, one: "shaded_with_edges"}
    print(f"{tag}: {len(views)} views, {'one shaded' if took else 'STYLES NOT AS ASKED'}: {list(after.values())}", flush=True)
    return took


def arrangement(tag, extra, place, threads=False, shaded=False):
    app = App(tag, extra)
    try:
        app.call("ui.resize", width=1280, height=720)
        copy = out / f"{tag}-design{design.suffix}"
        copy.write_bytes(design.read_bytes())
        app.run("doc.open", path=str(copy.resolve()))
        if not app.run("drawing.inspect").get("sheets"):
            app.run("drawing.create")
            app.run("drawing.view.standard", sheet="Sheet 1")
        app.call("ui.workspace", workspace="drawing")
        app.settle()
        view, paper = points(app)
        at = view if place == "view" else paper
        print(f"== {tag}: pointer on {place} at {at}", flush=True)
        if at is None:
            return
        if shaded and not shade(app, tag, view):
            return
        app.call("ui.move", x=at[0], y=at[1])
        time.sleep(1)
        for turn in (1, 2):
            if place == "paper" and not threads:
                row(app, f"{tag} rest {turn}", lambda: rest(app, at))
            row(app, f"{tag} slow {turn}", lambda: wheel(app, at, 20, 1 / 6, 1))
            if threads:
                break
            if shaded:
                continue
            row(app, f"{tag} fast {turn}", lambda: wheel(app, at, 60, 1 / 60, 1))
            row(app, f"{tag} pan {turn}", lambda: pan(app, at))
        app.call("ui.screenshot", path=str((out / f"{tag}.png").resolve()))
    finally:
        app.close()


arrangement("on-view", {}, "view")
arrangement("on-paper", {}, "paper")
arrangement("no-highlight", {"PROBE17_NO_LIT": "1"}, "view")
arrangement("shaded", {}, "paper", shaded=True)
arrangement("threads", {"PROBE17_THREADS": "1"}, "paper", threads=True)
