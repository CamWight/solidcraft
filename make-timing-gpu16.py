"""Makes timing-gpu16-1218.py (#32725's timing, 18 Dec) from dimension-drag-b/timing-x15-1218.py: one more step,
`gpustill`, on a probe 16 build. It logs the graphics card, then at PERKIND_ZOOM (wheel steps) or the fit times the
still sheet (the pointer moving, nothing dragged), a pan right and back, and the base view dragged 120 steps, each by the
app's own frame_ms and by probe 16's GPU times read from stderr (`PROBE16 gpu <piece> us=<n>`: egui_frame, the window's
whole egui drawing; mesh_picture, #32725's picture pass). PROBE16_NO_PICTURES=1 (set by the run) forces the mesh fallback.
usage: python -I make-timing-gpu16.py <timing-x15-1218.py> <timing-gpu16-1218.py>"""
import sys
from pathlib import Path

src, dst = Path(sys.argv[1]), Path(sys.argv[2])
r = src.read_text(encoding="utf-8").replace("\r\n", "\n")

STEP = '''def stderr_lines():
    return (out / f"{tag}-stderr.log").read_text(encoding="utf-8", errors="replace").splitlines()


def gpu_line(label, since):
    """Probe 16's GPU times in stderr from line `since` on, per piece: median, p95, max in ms."""
    by = {}
    for line in stderr_lines()[since:]:
        parts = line.split()
        if len(parts) >= 4 and parts[:2] == ["PROBE16", "gpu"] and parts[3].startswith("us="):
            try:
                by.setdefault(parts[2], []).append(float(parts[3][3:]) / 1000)
            except ValueError:
                pass
    if not by:
        print(f"GPU {label}: no PROBE16 times", flush=True)
    for piece, ms in sorted(by.items()):
        ms.sort()
        print(f"GPU {label} {piece}: median {statistics.median(ms):.3f} ms p95 {ms[int(0.95 * (len(ms) - 1))]:.3f} max {ms[-1]:.3f} "
              f"(n {len(ms)})", flush=True)


def gpustill():
    state = call("ui.inspect", {}) or {}
    print("ADAPTER", json.dumps(state.get("adapter")), "renderer", state.get("renderer"),
          "pictures", "off (PROBE16_NO_PICTURES)" if os.environ.get("PROBE16_NO_PICTURES") else "on", flush=True)
    for line in stderr_lines():
        if line.startswith("PROBE16 off"):
            print(line, flush=True)
            break
    zoom = os.environ.get("PERKIND_ZOOM")
    if zoom:
        wheel_zoom(float(zoom))
    else:
        print("ZOOM fit", json.dumps(page()[1].get("zoom")), flush=True)
    shot("gpu-still")
    vp = page()[0].get("viewport")
    if not vp:
        print("GPUSTILL: no viewport", flush=True)
        return
    x, y = vp[0] + vp[2] * 0.45, vp[1] + vp[3] * 0.5
    n = len(stderr_lines())
    floor_row(x, y)
    gpu_line("still", n)
    n = len(stderr_lines())
    pan("the sheet", 90)
    pan("the sheet, back", -90)
    gpu_line("pan", n)
    base = base_view()
    target = next((o for o in objects() if o["object"] == base), None) if base else None
    if not target:
        print("GPUSTILL: no base view among the scene's objects", flush=True)
        return
    n = len(stderr_lines())
    drag("the base view", target, moves=False)
    gpu_line("view drag", n)


'''

anchor = "try:\n    wanted = "
assert r.count(anchor) == 1, "main block anchor"
r = r.replace(anchor, STEP + anchor)
reg = '("dims", dims)]:'
assert r.count(reg) == 1, "step list anchor"
r = r.replace(reg, '("dims", dims), ("gpustill", gpustill)]:')
skip = 'name not in ("capshot", "ghost", "viewdrag", "dims")'
assert r.count(skip) == 1, "default steps anchor"
r = r.replace(skip, 'name not in ("capshot", "ghost", "viewdrag", "dims", "gpustill")')
r = '# Made by gpu-still-sheet-32723/make-timing-gpu16.py from timing-x15-1218.py (18 Dec): the gpustill step added.\n' + r
dst.write_text(r, encoding="utf-8", newline="\n")
print("wrote", dst)
