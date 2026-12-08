"""Shared helpers for the hands-on scripts (handson-22861.py, handson-19405.py): start the release app with a fresh
control token and its own settings, recovery and crash folders, drive it over the control channel, take screenshots,
and record each checklist item as PASS, FAIL or n/a. Each step is read back and logged to <out dir>/log.txt.
Standard library only. Not run on its own: each script loads it with exec()."""
import json, os, secrets, shutil, socket, subprocess, sys, time

sys.stdout.reconfigure(encoding="utf-8")
exe, out, port = sys.argv[1], os.path.abspath(sys.argv[2]), int(sys.argv[3])
RESULTS = []


def check(item, name, ok, evidence=""):
    RESULTS.append((item, name, "PASS" if ok is True else ("n/a" if ok is None else "FAIL"), evidence))
    say("CHECK", item, name, RESULTS[-1][2], evidence)

os.makedirs(out, exist_ok=True)
log = open(os.path.join(out, "log.txt"), "a", encoding="utf-8")


def say(*a):
    line = " ".join(str(x) for x in a)
    print(line, flush=True)
    log.write(line + "\n")
    log.flush()


class App:
    def __init__(self, exe, tag):
        self.tag, self.n, self.pointer = tag, 0, None
        data = os.path.join(out, f"app-data-{tag}")
        shutil.rmtree(data, ignore_errors=True)
        for d in ("settings", "recovery", "crashes"):
            os.makedirs(os.path.join(data, d), exist_ok=True)
        self.token = secrets.token_hex(32)
        env = dict(os.environ, SOLIDCRAFT_NO_TELEMETRY="1", SOLIDCRAFT_CONTROL_TOKEN=self.token,
                   SOLIDCRAFT_SETTINGS_DIR=os.path.join(data, "settings"), SOLIDCRAFT_RECOVERY_DIR=os.path.join(data, "recovery"),
                   SOLIDCRAFT_CRASH_DIR=os.path.join(data, "crashes"))
        self.err = open(os.path.join(out, f"stderr-{tag}.txt"), "w", encoding="utf-8")
        self.proc = subprocess.Popen([exe, "--control", str(port)], env=env, stderr=self.err)
        sock = None
        for _ in range(240):
            try:
                sock = socket.create_connection(("127.0.0.1", port), timeout=60)
                break
            except OSError:
                time.sleep(0.5)
        if sock is None:
            raise SystemExit(f"{tag}: no control channel")
        self.f = sock.makefile("rw", encoding="utf-8", newline="\n")

    def call(self, method, params=None):
        self.n += 1
        req = {"id": self.n, "method": method, "params": params or {}}
        if self.n == 1:
            req["token"] = self.token
        self.f.write(json.dumps(req) + "\n")
        self.f.flush()
        reply = json.loads(self.f.readline())
        say(self.tag, method, json.dumps(params)[:100], "->", json.dumps(reply.get("result", reply))[:160])
        return reply.get("result", {}) if "result" in reply else {"error": reply.get("error")}

    def run(self, command, params):
        return self.call("engine.execute", {"command": command, "params": params})

    def move(self, x, y):
        self.pointer = (x, y)
        self.call("ui.move", {"x": x, "y": y})

    def shot(self, name, wait=1.5):
        time.sleep(wait)
        toasts = [h for h in (self.call("ui.handles", {"prefix": "toast:"}) or []) if h["name"].endswith(":close")]
        for toast in toasts:
            self.call("ui.click", {"x": toast["x"], "y": toast["y"]})
        # Closing a toast moves the pointer onto it: put it back where the step left it.
        if toasts and self.pointer:
            self.call("ui.move", {"x": self.pointer[0], "y": self.pointer[1]})
        time.sleep(0.8)
        path = os.path.join(out, f"{name}.png")
        self.call("ui.screenshot", {"path": path})
        time.sleep(0.5)
        say("PICTURE", path)

    def quit(self):
        try:
            self.call("app.quit", {"force": True})
        except Exception:
            pass
        time.sleep(2.0)
        if self.proc.poll() is None:
            self.proc.kill()

    def screen(self, mm):
        """The screen point of paper point `mm`: the canvas is the viewport rect, and visible_mm the paper over it."""
        for _ in range(20):  # the sheet page appears a frame or two after a switch
            state = self.call("ui.inspect")
            if state.get("sheet_page"):
                break
            time.sleep(0.25)
        page, (left, top, w, h) = state["sheet_page"], state["viewport"]
        x0, y0, x1, y1 = page["visible_mm"]
        return [left + w * (mm[0] - x0) / (x1 - x0), top + h - h * (mm[1] - y0) / (y1 - y0)], page

    def wait_handle(self, part, tries=20):
        """The first handle whose name holds `part` (any case), waiting for the frame that draws it."""
        for _ in range(tries):
            found = next((h for h in (self.call("ui.handles", {"prefix": ""}) or []) if part in h["name"].lower()), None)
            if found:
                return found
            time.sleep(0.25)
        return None

    def handle(self, name):
        return next((h for h in (self.call("ui.handles", {"prefix": name}) or []) if h["name"] == name), None)

    def tables(self):
        return [{"rows": len(l.get("rows", [])), "row_height_mm": l.get("row_height_mm"), "table": l.get("table")} for l in self.run("drawing.inspect", {}).get("parts_lists", [])]




def items(app):
    bom = app.run("assembly.bom", {"levels": "flat"})
    return [(r.get("part_number"), r.get("item")) for r in bom.get("rows", [])]


def balloons(app):
    return [(b.get("item"), b.get("text")) for b in app.run("drawing.inspect", {}).get("balloons", [])]


def find(app, *words):
    """The first handle whose name holds every word (case ignored)."""
    names = app.call("ui.handles", {"prefix": ""}) or []
    return next((h for h in names if all(w in h["name"].lower() for w in words)), None)


def zoom_to(app, mm, target):
    """Wheel-zoom at paper point `mm` until the sheet's zoom reaches `target` (1 is true size)."""
    for _ in range(40):
        point, page = app.screen(mm)
        if page["zoom"] >= target:
            break
        app.call("ui.scroll", {"x": point[0], "y": point[1], "delta": 40, "ctrl": True})
        time.sleep(0.3)
    say("ZOOM", app.screen(mm)[1]["zoom"])


