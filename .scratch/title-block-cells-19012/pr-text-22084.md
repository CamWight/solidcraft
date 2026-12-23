<!-- Parts for #22084's description, 23 Dec 2026. Not sent. The title and the rest are updated on the merge. -->

Changes a default: yes — a new drawing's title block is 170 x 45 mm with 16 cells instead of 180 x 61 mm with 19, old behaviour kept behind preference iso-7200

## A smaller title block for new drawings

**This part changes what a new drawing looks like, so it needs a maintainer's decision.**

A new drawing now starts with a title block of 170 x 45 mm. Today's is 180 x 61 mm.

PICTURE: cam-170x45/a4-today-and-170x45.png (today's and the new one on A4, at the same scale)
PICTURE: cam-170x45/a3-today-and-170x45.png (the same on A3)

**Why:** today's block takes too much of a small sheet. On A4 upright it leaves 10 mm of width beside it and takes 61 mm of height. The new one is 16 mm lower and 10 mm narrower: 7,650 instead of 10,980 square millimetres, 30% less.

**What changes in it**
- Its values are 2.5 mm high and its labels 1.8 mm, the smallest letters ISO 3098 has. The title and the reference are 3.5 mm. Today they are 3.5, 2.5 and 5 mm.
- **Reference** takes the place of Identification number: it's the name of the file, without its extension.
- **Revision, Document status and Department** aren't in it. ISO 7200 asks for an identification number, so the new block isn't an ISO 7200 one; the old one stays for that.

**What stays**
- **Every saved drawing** keeps its block and prints as before.
- **Templates people saved** keep theirs, and new drawings from them too.
- **The old block** is one pick away, for any sheet: Sheet Settings or Add Sheet, Title block, "SolidCraft · ISO 7200". It's the same block as today, line for line; a test compares it with the one release 0.69.0 saved. Scripts get it with `"title_block": "iso-7200"`.
- **The old 12-cell block** stays too. It's now called "SolidCraft · 180 × 49 mm", as "compact" would be wrong for the larger one.

## A fix: no material and no mass where no material is chosen

A drawing of a part with no material printed "Default" as its material and a mass. That mass came from an assumed density of 1.29 g/cm³, so a steel part would read about a sixth of its real weight, with nothing to say so. "Default" isn't a real material.

Both are now empty in the title block, the parts list and notes, until each body that counts has a material. Check Drawing says which bodies have none. A material typed as a property prints, but gives no mass. A mass typed over the cell stays. Saved drawings print as before until their language or drafting profile is set.

## Every text in the title block is whole

A text too long for its cell was cut with "...". Now it gets smaller, down to 1.8 mm, and goes on a second row. Labels do the same. If it still doesn't fit, it keeps getting smaller until all of it is there, and Check Drawing and `drawing.inspect` say that it's too long.

In a 50 x 10 mm cell about 900 letters come out 0.5 mm high, and the 4,096 a cell can hold about 0.24 mm. Those two figures are calculated, not measured on paper.

## Materials and finishes in the drawing's language

- The 13 materials of SolidCraft's library and the 9 finishes of its list print in the drawing's language, wherever the sheet shows them. The design keeps what it has.
- Only a whole text that is exactly one of ours is translated. "Anodised 15 µm, black" stays as typed; "Steel" typed by hand becomes "Stahl" on a German drawing.
- **Six wrong finish words are corrected.** A design that already has the old words prints them as saved.

| Language | Was | Now | What was wrong |
|---|---|---|---|
| Spanish, mill finish | Bruto de fresado | Bruto de laminación | said milled with a cutter |
| Catalan, mill finish | Brut de fresat | Brut de laminació | said milled with a cutter |
| Ukrainian, mill finish | Поверхня після фрезерування | Поверхня після прокатування | said milled with a cutter |
| Georgian, brushed | ხეხილი, #4, … | გახეხილი, #4, … | the word for fruit trees |
| Brazilian Portuguese, both powder coats | Pó de revestimento, … | Pintura a pó, … | said the powder itself |

**No native speaker has checked the new words.** These stay English, as I wasn't sure of a word: Nylon in Hebrew and Turkish; Titanium, Cast Iron, Polycarbonate and Oak in Lao; Oak in Malay; all finishes in Lao; six finishes in Malay; brushed and mill finish in Hindi and Indonesian; mill finish in Finnish and Bulgarian.

## English (US)

The language lists of Preferences and Drawing Settings now say "English (US)" beside "English (UK)". Languages are saved by their code, so nothing saved changes.
