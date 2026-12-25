# #38702: app rows, pictures and languages for the build that goes ready

Written 25 Dec 09:0xZ. Every row is NOT RUN until it has a result here. The rows of 25 Dec early (2bd35e6efe) are in review-joined.md.

- **Build:** release, at the green head of `wip/38702-joined` (849d16505a or later).
- **How:** by the window only, through the control channel (`ui.click`), never by the command the row is about. 1280x720 unless the row says otherwise. Isolated settings, recovery, crash and control folders.
- **Design:** a plate with counterbored, tapped and patterned holes and two chamfers, made by script. Never a private design.

## Rows
| Row | Do | Expect |
|---|---|---|
| H1 | Hole Callout: three holes of one feature, place it. Then a hole of another feature | One callout, three arrows. The other hole is refused with a reason |
| H2 | On its card: text, `{x}`, a very long text, Quantity, decimals, height "3,5", alignment, wrap width | Each shows on the sheet, one undo step each. `{x}` is refused in words |
| H3 | Change the hole's size, then suppress it, then delete it. Save and reopen after each | The text follows; then the last text stays and the card says why |
| H4 | Drag the arrow along the edge, onto another hole, onto empty paper; Reset Arrow Tip | The first two hold, the third is refused; Reset puts it back |
| H5 | A plain hole with a Thread feature on its wall | The thread is in the text (#36468) |
| H6 | Hole Callout on a plain round cut, a sheet-metal hole and a view with breaks. Then Break View on a view with a callout | No callout at the first click, and the status line says why without a command's name. The break is refused too, and the callout stays |
| N1 | Chamfer Note on a 2 mm, a 2 x 30 degrees and a 2 x 3 chamfer; change one | `2 x 45°`, `2 x 30°`, `2 x 3` with the real sign; the changed one follows |
| V1 | Edit View: each new row in turn, Apply, Undo, on a base, projected, detail and section view | One undo step each; a row that doesn't fit a view isn't there |
| V2 | Edit View at 1280x720 and 960x600, before and after scrolling; dialog buttons set to Top | Cancel, Apply and OK in sight |
| R1 | Revision Table: Issue, edit the issued row, Remove, space bar on each cell | The row says it is issued or changed since; Remove asks; the space bar acts on its own cell |
| B1 | Base View, standard views on an existing sheet, twice; a gap; a saved view | Placed as shown; the second time the status line says they lie on others |
| S1 | Drawing Settings: units, center line look, automatic marks. Sheet Settings: line group | The sheet follows; Undo |
| E1 | Export: PNG and SVG on each paper, PNG in each color, PDF and DXF | The files match the choice; PDF and DXF show no such rows |
| T1 | Apply Template, Import SVG, then apply the made template | The sheet has it |
| M1 | Right-click: Move Table to Sheet, Move Tag to Sheet, Break Alignment and back; drag a pitch circle's end | One undo step each |
| X1 | PDF, SVG and DXF of a sheet with H1 and N1 | Letters and signs right; the PDF's text reads back |
| O1 | Open a drawing with callouts in 0.69.2 | Opens with a warning; write down what it shows (for the PR text) |

## Languages (step 6c): one line per language, PASS, FAIL or NOT RUN
English (US), English (UK), Japanese, Chinese, Arabic, Hindi, German, each at 100% and 150%:
- L1 the Hole Callout card and its warnings
- L2 Edit View with all parts open, and Sheet Settings with "Zoll als Bruch"
- L3 the revision table, Export and Drawing Settings
- L4 a callout's text typed in that script: shown, edited, saved, reopened, undone; then PDF, SVG and DXF
- L5 decimal comma typed in height, wrap width, turn and scale; dates in US and UK form in the revision table

## Pictures (attach to the PR; no picture goes into the branch)
| No. | Name | Shows | Now |
|---|---|---|---|
| 1 | hole-callout | The plate with a callout of three holes, its card open | None yet |
| 2 | chamfer-note | A chamfer note with its arrow | None yet |
| 3 | edit-view-before | Edit View on main, same view and window | None yet: needs main's build |
| 4 | edit-view-after | The same with the new rows and the buttons in sight | `app-1225\3` and `4` are from before the fix: take again |
| 5 | revision-table | An issued row and one changed since | None yet |
| 6 | small-window | 960x600 with the callout card | None yet |
For the dispatcher, not the PR: Export with PNG on white and SVG on blueprint (`app-1225\1` and `2`, unchanged since).