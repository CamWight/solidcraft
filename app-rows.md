# App rows and pictures: #36966 (lost references) and #35998 (dimension grips), in one app

Script: `rows-36966-35998.py`, beside this file. One app, one real part's drawing (bearing mounting plate), all through the control
channel. **Written 23 Dec, never run.** Its syntax and its command names were checked against cdfbadb6f5; nothing else.
Build: #36966's next head, which holds #35998, #33834 and #32741. Not cdfbadb6f5: that one still has the clippy lines to fix.

    python -I rows-36966-35998.py <solidcraft.exe> <out dir> <port> [--parts GPLWO] [--old <solidcraft-cli-0.69.2.exe>]

Results: PASS, FAIL or NOT RUN. **S** = the script reads the answer. **LOOK** = someone looks at the picture; the script can't judge it.
**H** = not in the script: it needs the real mouse or a design of its own. A row that isn't run stays NOT RUN, with why.

## 1. #35998, the grips (part G)

| Row | What | How | Result |
|---|---|---|---|
| G1 | A selected dimension shows its grips; an end's tooltip is whole | S, LOOK | NOT RUN |
| G2 | An end onto another corner: one undo step, undo and redo | S | NOT RUN |
| G3 | An end onto the middle of the rounded corner's arc | S, LOOK | NOT RUN |
| G4 | An end let go on empty paper changes nothing; inside the bore: what it does | S, LOOK | NOT RUN |
| G5 | The text grip and the line grip: one undo step each | S | NOT RUN |
| G6 | Re-attach End: Esc puts it back; a click attaches it | S, LOOK | NOT RUN |
| G7 | An arrowhead double-clicked opens its styles; one end's style is one undo step | S, LOOK | NOT RUN |
| G8 | An SVG with a dimension selected is the same, byte for byte, as with nothing selected | S | NOT RUN |
| G9 | The dimension offset changed: one undo step | S | NOT RUN |
| G11 | 900 x 600 window | LOOK | NOT RUN |
| G12 | Three dimensions deleted with the Delete key | S | NOT RUN |
| G13 | An end dropped on an edge the section cuts; ends in a detail, broken and turned view | H | NOT RUN |
| G14 | Ends of a radius, an angle and a face distance; a second drop on the same place | H | NOT RUN |
| G15 | In mid-drag: Esc, Ctrl+Z, wheel, middle button, leaving the window, another program in front | H | NOT RUN |
| G16 | Longest frame of an end drag in a cut section view: 16 ms or less | `wip/35998-measure`, large drawing | NOT RUN |

G16 decides whether #35998 goes ready. This script doesn't time anything.

## 2. The picture set for the lost look (part P)

One dimension, one note, one balloon, and the section's cutting line, on one sheet.

| Picture | File |
|---|---|
| Before anything is lost, light | `P1-before-light.png` |
| Lost, on the screen, light | `P3-lost-light.png` |
| Lost, on the screen, dark | `P3-lost-dark.png` |
| Lost, in the print, all black (the default) | `P4-print-black.pdf`, `P5-print-black.png` |
| Lost, in the print, each kind in its own colour | `P4-print-colour.pdf`, `P5-print-colour.png` |

- **A section's cutting line can't be lost.** It is saved as points of its parent view (`CuttingLine.points`), not on an edge. When the
  parent view goes, it goes too. So the pictures show it as it always looks, beside what is lost.
- Paper has no dark theme. "Light and dark" is the screen; the print's two forms are black and colour.
- Take the print's picture from the PDF in a viewer. The PNG is the same sheet through another exporter.
- LOOK at each: lines dashed, the number struck out, LOST under it and centred, a cross only at the lost end, no arrowheads, nothing
  overlapping, magenta clear of the hidden lines' colour. In black the dashes, the strike and the cross have to say it alone.
- P6 (S): the hole is made again and Repair Annotations puts all three back.

## 3. #36966, everything lost (part L)

| Row | What | How | Result |
|---|---|---|---|
| L2 | A diameter, a linear, a chain, a baseline set, an ordinate set, a note, a balloon, a datum, a frame, a centre mark and a symbol lose Hole 2: each reads lost | S | NOT RUN |
| L2 | How they look: light, dark and three colour vision modes. The chain has lost a middle point, the baseline its last, the ordinate its origin | LOOK | NOT RUN |
| L3 | PDF black and colour; DXF has LOST and LOST_DASHED layers and the word | S, LOOK | NOT RUN |
| L4 | Saved, opened again: the SVG is the same, byte for byte | S | NOT RUN |
| L5 | A lost dimension's end dragged onto a corner: reads again, one undo step | S | NOT RUN |
| L6 | A lost note's leader dragged onto an edge: one undo step | S | NOT RUN |
| L7 | Let go on empty paper: nothing changes | S | NOT RUN |
| L8 | The repair window when nothing like it is there | LOOK | NOT RUN |
| L9 | The hole made again 1 mm bigger: what would read another number stays, with why; a click on a row selects it | S, LOOK | NOT RUN |
| L10 | Apply: one undo step, and the window stays on what is left | S, LOOK | NOT RUN |
| L11 | The window in 900 x 600 | LOOK | NOT RUN |
| L12 | Two equal edges where one was: neither is chosen, the reason says so | H | NOT RUN |
| L13 | 64 targets, 63 lost; suppress and unsuppress the holes | H | NOT RUN |
| L14 | Make Origin on a lost target is refused, with a reason | H | NOT RUN |
| L15 | LOST on a short span: does the word cross an extension line? | H, LOOK | NOT RUN |
| L16 | 300 lost at once: still readable; Repair pressed twice; closed half way | H | NOT RUN |
| L17 | One lost on a broken view, inside the part taken out; on a turned view | H | NOT RUN |
| L18 | A balloon, datum, frame and symbol dragged back by their grips | H (each has a window test) | NOT RUN |
| L19 | Number fields: "7,5", "7.5", "1 1/2", "10 mm mm", "abc" in tolerance, sheet size, margins, note width, symbol, scale "1:2,5" | H | NOT RUN |
| L20 | In mid-drag: Esc, Ctrl+Z, wheel, leaving the window; a read-only file | H | NOT RUN |
| L21 | A lost chain across a second sheet copied with its view: the copy has its own places | H | NOT RUN |

## 4. Languages (part W)

For each of en-US, en-GB, ja, zh, ar, hi and de: the script sets the interface's and the drawing's language, types a note in that
script, and takes the sheet, the view's menu, the repair window and an end grip's tooltip at 100 %, at 150 % and in 900 x 600. Then
PDF, SVG and DXF. The script reads only that the note's text is the one typed and that the files are written.
Everything else is LOOK. The narrowest window the app allows is smaller than 900 x 600: that size is H.

| Row | Look for | en-US | en-GB | ja | zh | ar | hi | de |
|---|---|---|---|---|---|---|---|---|
| W1 | LOST under the number, centred, every letter drawn, clear of the next dimension; it follows the drawing's language | NR | NR | NR | NR | NR | NR | NR |
| W2 | The repair window: nothing cut off or overlapping; order of words and numbers in Arabic | NR | NR | NR | NR | NR | NR | NR |
| W3 | Repair Annotations in the view's menu, whole | NR | NR | NR | NR | NR | NR | NR |
| W4 | The end grip's tooltip, whole and inside the window | NR | NR | NR | NR | NR | NR | NR |
| W5 | PDF: letters joined, right order, no empty boxes; text copied out reads the same | NR | NR | NR | NR | NR | NR | NR |
| W6 | SVG in a browser and DXF in a viewer: the same words | NR | NR | NR | NR | NR | NR | NR |
| W7 | Typed, saved, reopened, undone: the same text | NR | NR | NR | NR | NR | NR | NR |
| W8 | A comma profile: 12,5 struck out on the sheet and in the files | NR | NR | NR | NR | NR | NR | NR |

Hindi's interface is mostly English on main: expected. Its typed text and LOST on the sheet still have to be right.
#35998's own language rows (D1 to D18, T1 to T4, F1 to F5, N1, N2, S1 to S4) stay in
`..\dimension-grips-32542\language-rows.md`; W4 and W5 fill part of D2, F1 and F2 there, nothing more.

## 5. A real 0.69.2 (part O, needs `--old`)

| Row | What | How | Result |
|---|---|---|---|
| O1 | 0.69.2 opens part L's file and its drawing | S | NOT RUN |
| O2 | It edits a lost dimension's decimals and a note's text, and saves | S | NOT RUN |
| O3 | It deletes a lost note, and saves | S | NOT RUN |
| O4 | This build opens both files again | S, LOOK | NOT RUN |

O2 is only right if 0.69.2 takes those two edits on something lost; if it refuses, its words are in `O2-edits.txt`: report them, don't
count it as our fault before reading them. The warning 0.69.2 shows is in `O1-opens.txt`.

## 6. Pictures for the two PR texts

- **#35998** (list in `..\dimension-grips-32542\ready-body-35998.md`): before on main (H, the other app); G1-grips; an end held over a
  corner (H, needs the button down); G3-arc-middle; G6-menu, then Line ends open (H); Drawing Settings (H); G11-small-window.
- **#36966**: before on main (H: the same drawing in main's app, where the dimension just goes); P3 light and dark; P4 both; L2 light;
  L5-lost-selected; L9-repair-window; L10-after-apply; L11; W-de-100-repair and W-ar-100-repair.
- All at 1280 x 720 except L11 and G11. Look at each before it is used: no private design, no path, no PC name.
