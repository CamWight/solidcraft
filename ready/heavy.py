"""The heavy drawing of #27222: an A1 sheet with four views and 200 notes, as one design file. No window needed. NOT RUN YET.
usage: python -I heavy.py <solidcraft-cli.exe> <out.sc> plain|styled      styled needs a #27222 build; plain also works with main's
Same words, places and widths in both, so plain on main, plain here and styled here can be compared."""
import json, subprocess, sys
from pathlib import Path
cli, out, kind = sys.argv[1], Path(sys.argv[2]).resolve(), sys.argv[3]
assert kind in ("plain", "styled")
WORDS = ["Remove burrs and break sharp edges 0.3 to 0.5 mm", "Coat the outside faces only, 60 to 80 µm", "Do not coat the four holes", "Surface roughness Ra 3.2 µm unless shown"]
def text(t, **style): return {"content": {"text": t}, **({"style": style} if style else {})}
def content(i):
    first, rest = WORDS[i % 4].split(" ", 1)
    if kind == "plain": return f"{first} {rest}"
    style = [{"bold": True}, {"colour": "#c81010"}, {"underline": True}, {"italic": True, "colour": "#0000ff"}][i % 4]
    return [{"runs": [text(first, **style), text(" " + rest)]}]
steps = [("solid.box", {"length": 300, "width": 200, "height": 20, "body_name": "Plate"})]
steps += [("solid.cylinder", {"radius": 4, "height": 30, "base": [15 + 30 * x, 25 + 30 * y, -5], "axis": "Z", "operation": "cut", "targets": ["Plate"], "name": f"Hole {x}-{y}"}) for x in range(10) for y in range(6)]
steps += [("drawing.create", {}), ("drawing.sheet.set", {"sheet": "Sheet 1", "size": {"standard": "a1"}, "orientation": "landscape"})]
steps += [("drawing.view.base", {"sheet": "Sheet 1", "view": v, "scale": "1:2", "position_mm": at}) for v, at in [("top", [150, 450]), ("front", [150, 330]), ("right", [330, 330]), ("iso", [330, 450])]]
steps += [("drawing.note.add", {"anchor": {"sheet": "Sheet 1"}, "at": [430 + 40 * (i % 10), 560 - 24 * (i // 10)], "align": "left", "wrap_mm": 34, "cap_mm": 2.5, "content": content(i)}) for i in range(200)]
script = out.with_suffix(".steps.json"); out.parent.mkdir(parents=True, exist_ok=True)
script.write_text(json.dumps({"commands": [{"command": c, "params": p} for c, p in steps]}), encoding="utf-8")
r = subprocess.run([cli, "run", str(script), "--save", str(out), "--quiet"], capture_output=True, text=True, encoding="utf-8", errors="replace")
print("RESULT", "MADE" if r.returncode == 0 and out.exists() else "FAIL", r.stderr.strip()[:600])
sys.exit(r.returncode)
