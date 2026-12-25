"""Writes the two texts of #27222: body-row-kept.md and body-row-gone.md. usage: python -I make-body.py
Edit template.md only. [[KEPT|GONE]] picks a wording. Every [AFTER THE RUN: ...] has to be filled in or taken out before it is used."""
import re
from pathlib import Path
here = Path(__file__).parent
text = (here / "template.md").read_text(encoding="utf-8")
for at, name in enumerate(("body-row-kept.md", "body-row-gone.md")):
    out = re.sub(r"\[\[(.*?)\|\|(.*?)\]\]", lambda m: m[at + 1], text, flags=re.S)
    out = re.sub(r"\n{3,}", "\n\n", out)
    assert "[[" not in out and "||" not in out, name
    (here / name).write_text(out, encoding="utf-8", newline="\n")
    print(name, len(out), "characters,", out.count("[AFTER THE RUN"), "places to fill in")
