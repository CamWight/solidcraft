"""Writes the text of #27222: body-row-gone.md. usage: python -I make-body.py
Edit template.md only. [[KEPT||GONE]] has two wordings: the row went on Cam's word (25 Dec 18:30Z), so the second is used. Every [AFTER THE RUN: ...] has to be filled in or taken out before it is used."""
import re
from pathlib import Path
here = Path(__file__).parent
text = (here / "template.md").read_text(encoding="utf-8")
for at, name in ((1, "body-row-gone.md"),):
    out = re.sub(r"\[\[(.*?)\|\|(.*?)\]\]", lambda m: m[at + 1], text, flags=re.S)
    out = re.sub(r"\n{3,}", "\n\n", out)
    assert "[[" not in out and "||" not in out, name
    (here / name).write_text(out, encoding="utf-8", newline="\n")
    print(name, len(out), "characters,", out.count("[AFTER THE RUN"), "places to fill in")
