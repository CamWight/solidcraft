"""PRIVATE, for #38659's measuring only, never for a pull request: how long a drawing sheet takes to open.

usage: python -I sheet-times.py <main's exe> <our exe> <out folder> <port> <rover design> [--runs 5] [--only small|large] [--only-with card|software] [--rows 135] [--bare]
<rover design>: assets/render/selene/models/SELENE-functional.solidcraft. The small sheet's plate is made here.

--bare: the large sheet without its title block, its views where they were (bare.sc), in place of large. Row 1 needs only main's exe:
give it twice. After each run the script prints the frames that drew something new: what of each frame on the window's thread was
neither marks nor picture, in ms, and the parts of it (p_...) when the build writes them.

Both builds come from the two private branches, so both write the same lines (SHEETTIME_LOG). Rows:
  1 main   2 slice 1   3 slice 1 + F   4 slice 1 + E2   5 slice 1 + F + E2   6 main, keeps more
Row 6 is main's exe with SHEETTIME_KEEP_MB=8192: the sheet and each of its stores may keep 8 GB in place of 512 and 256 MB.
Rows 2 to 5 are one exe; F and E2 are switched off with SHEETTIME_NO_F=1 and SHEETTIME_NO_E2=1.
Each run starts the app with empty settings, opens the design, rests, then shows the drawing. Nothing is asked of the
app while the sheet opens, as each question would make it draw a frame. The rows take turns, and every other round goes
backwards. Nothing else may run on the PC; keep the window in front and the mouse still.

Written for each run to <out>/runs.csv, and at the end the median (lowest to highest) of each row:
  first       ms from the sheet's first frame to the end of the first frame with a view's lines
  complete    ms from the sheet's first frame until the graphics have drawn the last new picture
  frames/ink  frames until complete, and how many of them made or showed new ink
  longest     the window thread's longest frame until complete, ms (triangles and painting in, the wait for the screen out)
  over        how many of those frames took over 16.7 ms
  marks, strokes, picture    ms in all on the window's thread until complete (picture holds the strokes made for it)
  made/kept   groups of the sheet cut again, and kept from the scene before
  taken       pictures shown that a worker made
  worked, waited             ms in all: the views' own time on their workers, and how long finished views waited
  still, moving              ms from one frame to the next once complete, drawn without a rest, the pointer still or moving
  still_cpu, moving_cpu      the window thread's part of that
  edit1, edit2           once all that is done, the right view gets another line style, and then its old one: the view
              jobs' own time for it, ms. edit_views says how many views were drawn for the two together
  peak_edits  the app's highest memory after the two edits, MB
  least_free  the PC's least free memory in the whole run, MB. Under 6 GB the run is stopped, and its row isn't run again
  peak        the app's highest memory, MB
  app_cpu     s of processor time the app used while the sheet opened, all its threads
  speed       the processors' speed in that time, % of their rated speed (Windows' "% Processor Performance"), mean
  busy        how busy all processors were in that time, %, everything on the PC, mean
"""
import csv, ctypes, json, math, os, re, secrets, shutil, socket, statistics, subprocess, sys, time
from pathlib import Path

ROWS = [("1 main", True, {}),
        ("2 slice 1", False, {"SHEETTIME_NO_F": "1", "SHEETTIME_NO_E2": "1"}),
        ("3 slice 1 + F", False, {"SHEETTIME_NO_E2": "1"}),
        ("4 slice 1 + E2", False, {"SHEETTIME_NO_F": "1"}),
        ("5 slice 1 + F + E2", False, {}),
        ("6 main, keeps more", True, {"SHEETTIME_KEEP_MB": "8192"})]
NUMBERS = ["first", "complete", "frames", "ink", "longest", "over", "marks", "strokes", "picture", "made", "kept", "taken",
           "worked", "waited", "still", "still_cpu", "moving", "moving_cpu", "peak", "app_cpu", "speed", "busy",
           "edit1", "edit2", "edit_views", "peak_edits", "least_free"]
COUNTERS = (r"\Processor Information(_Total)\% Processor Performance", r"\Processor(_Total)\% Processor Time")
SWITCHES = ("SHEETTIME_LOG", "SHEETTIME_SPIN", "SHEETTIME_NO_F", "SHEETTIME_NO_E2", "SHEETTIME_KEEP_MB", "SOLIDCRAFT_RENDERER", "WGPU_BACKEND")
LONGEST_WAIT = 600
LEAST_FREE_MB = 6 * 1024


def free_mb():
    """The PC's free memory now."""
    class Status(ctypes.Structure):
        _fields_ = [("length", ctypes.c_uint32), ("load", ctypes.c_uint32)] + [
            (f, ctypes.c_uint64) for f in ("total", "free", "total_page", "free_page", "total_virtual", "free_virtual", "extended")]
    status = Status()
    status.length = ctypes.sizeof(status)
    if not ctypes.WinDLL("kernel32").GlobalMemoryStatusEx(ctypes.byref(status)):
        raise RuntimeError("the free memory can't be read")
    return status.free / 2**20


class TooFull(RuntimeError):
    """Stopped, because the PC had less free memory than LEAST_FREE_MB."""


class App:
    def __init__(self, exe, folder, port, extra):
        self.folder = folder
        self.least_free = math.inf
        env = {k: v for k, v in os.environ.items() if k not in SWITCHES}
        env.update(extra, SOLIDCRAFT_GPU_PROBE="off", SOLIDCRAFT_NO_TELEMETRY="1")
        for name in ("SETTINGS", "RECOVERY", "CRASH", "CONTROL"):
            (folder / name.lower()).mkdir(parents=True)
            env[f"SOLIDCRAFT_{name}_DIR"] = str((folder / name.lower()).resolve())
        self.token = env["SOLIDCRAFT_CONTROL_TOKEN"] = secrets.token_hex(32)
        self.errors = open(folder / "stderr.log", "w", encoding="utf-8")
        self.process = subprocess.Popen([exe, "--control", str(port)], env=env, stderr=self.errors)
        self.next = 0
        for _ in range(120):
            try:
                self.sock = socket.create_connection(("127.0.0.1", port), timeout=5)
                break
            except OSError:
                time.sleep(1)
        else:
            self.process.terminate()
            raise RuntimeError("no control channel")
        self.sock.settimeout(600)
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
                raise RuntimeError(f"the app closed the channel during {method}")
            reply = json.loads(line)
            if reply.get("id") == self.next:
                return reply

    def call(self, method, **params):
        reply = self.request(method, params)
        if "still running in the app" in str(reply.get("error", "")):
            while True:
                time.sleep(1)
                pending = self.request("control.pending", {}).get("result") or {}
                if pending.get("done"):
                    reply = pending.get("reply") or {}
                    break
                if pending.get("lost") or pending.get("pending") is None:
                    raise RuntimeError(f"{method}: its answer was lost")
        if "error" in reply:
            raise RuntimeError(f"{method} {json.dumps(params)[:200]}: {reply['error']}")
        return reply.get("result") or {}

    def run(self, command, **params):
        return self.call("engine.execute", command=command, params=params)

    def peak_mb(self):
        class Counters(ctypes.Structure):
            _fields_ = [("cb", ctypes.c_uint32), ("faults", ctypes.c_uint32)] + [
                (f, ctypes.c_size_t) for f in ("peak", "now", "a", "b", "c", "d", "pagefile", "peak_pagefile")]
        counters = Counters()
        counters.cb = ctypes.sizeof(counters)
        read = ctypes.WinDLL("psapi").GetProcessMemoryInfo
        read.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint32]
        return counters.peak / 2**20 if read(int(self.process._handle), ctypes.byref(counters), counters.cb) else float("nan")

    def watch_memory(self):
        """Notes the least free memory so far, and stops the run when it is too little."""
        free = free_mb()
        self.least_free = min(self.least_free, free)
        if free < LEAST_FREE_MB:
            raise TooFull(f"stopped at {free:.0f} MB free, the app's peak was {self.peak_mb():.0f} MB")

    def cpu_s(self):
        times = [ctypes.c_uint64() for _ in range(4)]
        read = ctypes.WinDLL("kernel32").GetProcessTimes
        read.argtypes = [ctypes.c_void_p] + [ctypes.POINTER(ctypes.c_uint64)] * 4
        ok = read(int(self.process._handle), *map(ctypes.byref, times))
        return (times[2].value + times[3].value) / 1e7 if ok else float("nan")

    def close(self):
        self.sock.close()
        self.process.terminate()
        self.process.wait(60)
        self.errors.close()


def find(value, key):
    if isinstance(value, dict):
        if value.get(key):
            return value[key]
        value = list(value.values())
    if isinstance(value, list):
        return next((hit for hit in (find(v, key) for v in value) if hit), None)
    return None


def make_sheets(exe, out, port, rover, large):
    """The two designs, each with one sheet of the standard views, saved once by main's build and copied for every run."""
    made = {}
    for name in ("small", large):
        target = out / f"{name}.sc"
        made[name] = target
        if target.exists() and target.with_suffix(".view").exists():
            continue
        folder = out / f"make-{name}-{int(time.time())}"
        app = App(exe, folder, port, {})
        try:
            app.call("ui.resize", width=1280, height=720)
            if name == "small":
                app.run("solid.box", length=160, width=100, height=12, body_name="Mounting plate")
                app.run("solid.cylinder", diameter=50, height=30, base=[80, 50, 12], axis="Z", operation="join", targets=["Mounting plate"])
                for x, y, d in [(80, 50, 30), (12, 12, 9), (148, 12, 9), (12, 88, 9), (148, 88, 9)]:
                    app.run("solid.cylinder", diameter=d, height=60, base=[x, y, -5], axis="Z", operation="cut", targets=["Mounting plate"])
            else:
                copy = folder / f"rover{rover.suffix}"
                shutil.copyfile(rover, copy)
                app.run("doc.open", path=str(copy.resolve()))
            app.run("drawing.create")
            standard = app.run("drawing.view.standard", sheet="Sheet 1")
            if name == "bare":
                app.run("drawing.sheet.set", sheet="Sheet 1", title_block=None)
            app.run("file.save_as", path=str(target.resolve()))
            objects = app.run("drawing.scene", sheet="Sheet 1").get("objects", [])
            target.with_suffix(".view").write_text(standard["right"], "utf-8")
            print(f"made {name}: {sum(o.get('kind') == 'view' for o in objects)} views, {target.stat().st_size} bytes", flush=True)
        finally:
            app.close()
    return made


LINE = re.compile(r"^t_us=(\d+) (\w+)(.*)$")


def read(path):
    events = []
    for line in path.read_text("utf-8", "replace").splitlines():
        hit = LINE.match(line)
        if hit:
            events.append((int(hit[1]), hit[2], {k: int(v) for k, v in re.findall(r"(\w+)=(-?\d+)", hit[3])}))
    return events


class Speed:
    """The processors' speed and how busy they are, once a second, by Windows' own typeperf."""

    def __init__(self, path):
        self.path = path
        self.process = subprocess.Popen(["typeperf", *COUNTERS, "-si", "1", "-f", "CSV", "-o", str(path), "-y"],
                                        stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def stop(self):
        self.process.terminate()
        self.process.wait(30)
        found = []
        for line in csv.reader(self.path.read_text("mbcs", "replace").splitlines()[1:]):
            try:
                found.append([float(v) for v in line[1:3]])
            except ValueError:
                continue
        whole = [v for v in found if len(v) == 2]
        return [statistics.mean(c) for c in zip(*whole)] if whole else [math.nan, math.nan]


def apart(events):
    """The time of each frame that drew something new, without its marks and its picture."""
    lines = []
    for _, kind, f in events:
        if kind == "frame" and f["made"]:
            rest = f["ui_us"] - f["marks_us"] - f["picture_us"]
            text = f"    waiting {f['waiting']}: {rest / 1000:.0f} ms"
            parts = {k[2:]: v for k, v in f.items() if k.startswith("p_")}
            if parts:
                steps = sum(parts[k] for k in ("extract1", "finish", "begin", "step", "extract2"))
                text += f" (outside these steps {(rest - steps) / 1000:.0f}) " + " ".join(
                    f"{k} {v / 1000:.0f}" for k, v in parts.items() if not k.startswith(("f_", "mb_")))
                inside = {k: v for k, v in parts.items() if k.startswith("f_")}
                if inside and parts["finish"] >= 1000:
                    text += f"\n        finish {parts['finish'] / 1000:.1f} ms, its parts together {sum(inside.values()) / 1000:.1f}: "
                    text += " ".join(f"{k[2:]} {v / 1000:.1f}" for k, v in inside.items())
                    text += "; MB: " + " ".join(f"{k[3:]} {v / 1024:.0f}" for k, v in parts.items() if k.startswith("mb_"))
            lines.append(text)
    return "\n".join(lines)


def spinning(path):
    return " spin=1" in path.read_text("utf-8", "replace") if path.exists() else False


def numbers(events, moving_from):
    """`moving_from`: the first event of the time the pointer moves."""
    start = next(i for i, e in enumerate(events) if e[1] == "frame")
    began = events[start][0] - events[start][2]["ui_us"]
    spin = next(i for i, e in enumerate(events) if e[1] == "frame" and e[2]["spin"])
    opening = events[start:spin]
    done = [e for e in opening if e[1] == "gpu_done"]
    if not done:
        raise RuntimeError("never complete")
    end, last = done[-1][0], done[-1][2]["n"]
    frames = [e[2] for e in opening if e[1] == "frame" and e[2]["n"] <= last]
    ns = {f["n"] for f in frames}
    whole = [e[2]["whole_us"] / 1000 for e in opening if e[1] == "begin" and e[2]["before"] in ns]
    if not whole or min(whole) <= 0:
        raise RuntimeError("a frame without its time")
    fresh = lambda f: f["runs"] + f["pictures"] + f["taken"] > 0
    views = [e for e in opening if e[1] == "view"]
    first = next((e[0] for e in opening if views and e[0] >= views[0][0] and e[1] == "frame" and fresh(e[2])), end)
    total = lambda key: sum(f[key] for f in frames) / 1000

    def after(part):
        begins = [e for e in part if e[1] == "begin"]
        gaps = [(b[0] - a[0]) / 1000 for a, b in zip(begins, begins[1:]) if b[2]["before"] == a[2]["n"]]
        cpu = [b[2]["whole_us"] / 1000 for b in begins[1:]]
        return (statistics.median(gaps), statistics.median(cpu)) if gaps and cpu else (float("nan"), float("nan"))

    still, moving = after(events[spin + 1:moving_from]), after(events[moving_from:])
    return {"first": (first - began) / 1000, "complete": (end - began) / 1000, "frames": len(frames), "ink": sum(map(fresh, frames)),
            "longest": max(whole, default=float("nan")), "over": sum(w > 16.7 for w in whole),
            "marks": total("marks_us"), "strokes": total("strokes_us"), "picture": total("picture_us"),
            "made": sum(f["made"] for f in frames), "kept": sum(f["kept"] for f in frames), "taken": sum(f["taken"] for f in frames),
            "worked": sum(v[2]["worked_us"] for v in views) / 1000, "waited": sum(v[2]["waited_us"] for v in views) / 1000,
            "still": still[0], "still_cpu": still[1], "moving": moving[0], "moving_cpu": moving[1]}


def edit(app, log, view, style):
    """Changes one view's line style and waits until the sheet rests again: the view jobs' own time, ms, and how many."""
    before, began = len(read(log)), time.perf_counter()
    app.run("drawing.view.edit", view=view, set={"visual_style": style})
    while time.perf_counter() - began < 300:
        time.sleep(0.5)
        app.watch_memory()
        events = read(log)[before:]
        views = [i for i, e in enumerate(events) if e[1] == "view"]
        if views and any(e[1] == "frame" and e[2]["spin"] for e in events[views[-1]:]):
            return sum(events[i][2]["worked_us"] for i in views) / 1000, len(views)
    return math.nan, 0


def one(exe, folder, port, design, switches, software):
    folder.mkdir(parents=True)
    log, copy = folder / "sheet.log", folder / design.name
    shutil.copyfile(design, copy)
    extra = dict(switches, SHEETTIME_LOG=str(log.resolve()), SHEETTIME_SPIN="1")
    if software:
        extra["SOLIDCRAFT_RENDERER"] = "cpu"
    app = App(exe, folder / "profile", port, extra)
    try:
        app.call("ui.resize", width=1280, height=720)
        app.run("doc.open", path=str(copy.resolve()))
        time.sleep(3)
        state = app.call("ui.inspect")
        adapter, (left, top, width, height) = find(state, "adapter"), state["viewport"]
        x, y = left + width / 2, top + height / 2
        app.call("ui.move", x=x, y=y)
        time.sleep(1)
        used, meter = app.cpu_s(), Speed(folder / "speed.csv")
        try:
            app.call("ui.workspace", workspace="drawing")
            began = time.perf_counter()
            while not spinning(log):
                if time.perf_counter() - began > LONGEST_WAIT:
                    raise RuntimeError("the sheet never came to rest")
                app.watch_memory()
                time.sleep(0.25)
            used = app.cpu_s() - used
        finally:
            speed, busy = meter.stop()
        time.sleep(4)
        moving_from = len(read(log))
        began = time.perf_counter()
        step = 0
        while time.perf_counter() - began < 4:
            step += 1
            app.call("ui.move", x=x + step % 3, y=y + (step // 3) % 3)
        peak = app.peak_mb()
        app.call("ui.screenshot", path=str((folder / "sheet.png").resolve()))
        opened = read(log)
        projected = design.with_suffix(".view").read_text("utf-8")
        edits = [edit(app, log, projected, style) for style in ("visible_hidden", "visible")]
        after = dict(edit1=edits[0][0], edit2=edits[1][0], edit_views=edits[0][1] + edits[1][1], peak_edits=app.peak_mb(),
                     least_free=app.least_free)
    finally:
        app.close()
    return dict(numbers(opened, moving_from), peak=peak, app_cpu=used, speed=speed, busy=busy, **after), json.dumps(adapter)


def main():
    large = "bare" if "--bare" in sys.argv else "large"
    given, options = [], {"--runs": "5", "--only": "", "--only-with": "", "--rows": "12345"}
    rest = iter(word for word in sys.argv[1:] if word != "--bare")
    for word in rest:
        if word in options:
            options[word] = next(rest)
        else:
            given.append(word)
    exes, out, port, rover = {True: given[0], False: given[1]}, Path(given[2]), int(given[3]), Path(given[4])
    out.mkdir(parents=True, exist_ok=True)
    sheets = make_sheets(exes[True], out, port, rover, large)
    rows = [row for row in ROWS if row[0][0] in options["--rows"]]
    results, too_full = {}, set()
    with open(out / "runs.csv", "a", newline="", encoding="utf-8") as file:
        table = csv.writer(file)
        table.writerow(["graphics", "sheet", "row", "run", *NUMBERS, "adapter"])
        for graphics in ("card", "software"):
            for sheet in ("small", large):
                if options["--only"] not in ("", sheet.replace("bare", "large")) or options["--only-with"] not in ("", graphics):
                    continue
                for run in range(1, int(options["--runs"]) + 1):
                    for row, is_main, switches in rows if run % 2 else rows[::-1]:
                        if (graphics, sheet, row) in too_full:
                            print(f"SKIPPED {graphics} {sheet} row {row} run {run}: it was stopped before for want of memory", flush=True)
                            continue
                        folder = out / f"{graphics}-{sheet}-{row[0]}-{run}-{int(time.time())}"
                        try:
                            got, adapter = one(exes[is_main], folder, port, sheets[sheet], switches, graphics == "software")
                        except TooFull as error:
                            too_full.add((graphics, sheet, row))
                            print(f"TOO FULL {graphics} {sheet} row {row} run {run}: {error}", flush=True)
                            continue
                        except (RuntimeError, OSError, StopIteration, KeyError, ValueError) as error:
                            print(f"FAILED {graphics} {sheet} row {row} run {run}: {error!r}", flush=True)
                            continue
                        print(apart(read(folder / "sheet.log")), flush=True)
                        table.writerow([graphics, sheet, row, run, *(round(got[k], 2) for k in NUMBERS), adapter])
                        file.flush()
                        results.setdefault((graphics, sheet, row), []).append(got)
                        print(f"{graphics} {sheet} row {row} run {run}: complete {got['complete']:.0f} ms, still {got['still']:.1f} ms, peak {got['peak']:.0f} MB, "
                              f"after the edits {got['peak_edits']:.0f} MB, least free {got['least_free']:.0f} MB, {adapter}", flush=True)
    for (graphics, sheet, row), runs in sorted(results.items()):
        print(f"\n{graphics}, {sheet} sheet, row {row}, {len(runs)} runs: median (lowest to highest)")
        for key in NUMBERS:
            values = [r[key] for r in runs]
            print(f"  {key:<11}{statistics.median(values):10.1f}  ({min(values):.1f} to {max(values):.1f})")


if __name__ == "__main__":
    main()