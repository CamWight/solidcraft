# Build 2: the app rows, languages, pictures and frame times for #33834 and #33839

Written 24 Dec, before the build exists. Every row is NOT RUN until it has a result here.

- **Build:** release, at cadb65ab2577636f19475389ed7b3f67e3543299 (fork branch `wip/build2-joined`): #33834 at 19e2f25f9d joined with #33839 at 241d53c774. Its window tests for the sets and the paper sizes pass, and clippy on the window crate is clean.
- **How:** control channel, 1280x720, isolated settings, recovery, crash and control folders. `realuse-33834.py` runs the rows marked S.
- **Design:** the bearing plate that script makes. A plain plate with a hole pattern for the center marks. Never a private design in a picture.
- **After every row:** Undo until the drawing is as set up. PASS or FAIL with a picture named after the row. A row that can't run is NOT RUN with the reason.
- **Before the first picture:** English (US), light theme, no crash window, no names or paths on screen.

## #33834: Ordinate and Baseline tools

| Row | Do | Expect |
| --- | --- | --- |
| B1 (S) | Ordinate along the plate from its corner; up the plate from the same corner; Baseline on the section | 12, 40, 80, 120, 148; 12, 50, 88; 12, 42. One undo takes each whole set away |
| B2 (S) | Backspace, then Esc, while placing | The last point goes; Esc adds nothing and keeps the tool |
| B3 | A right-click, then Finish, with points picked | Each places the set in one undo step and closes the tool |
| B4 | **New words.** Ordinate, two points picked, then a click level with the part, between it and the free paper | Nothing is placed. The status bar reads "a set's lines stand outside what it measures: place them past everything the view draws". The picks stay. A click further out places the set |
| B5 | **New words.** Drag a placed set's line onto the part and let go | The same reason, and the set stays where it was |
| B6 | Pick edge on, a click on empty paper, then on a hole's rim | The status bar says what to click both times. Nothing is placed |
| B7 | Origin and points on placed center marks, automatic marks, a pitch circle's crosses and a center line | Every number equals the distance in the model |
| B8 | A hole's rim after its mark; Tab over a mark that lies on a rim, also after Add Points has ended | Refused as picked twice; Tab goes through what lies there |
| B9 | The direction lock on both cards: Horizontal, Vertical, Aligned, Rotated 30 | One lock, shared with the Dimension tool |
| B10 | Options of a placed set: Add Points, Make Origin, the bin on a row, down to the fewest points | One undo step each. The last needed point stays, with the reason |
| B11 | Drag the set's line; double-click it; Delete, then Undo | The line follows the pointer; the options open; the whole set goes and comes back |
| B12 | A broken view with each tool; then break a view that has a set | The first click says why and picks nothing; the break is refused with its reason |
| B13 | A set on a projected view, a detail view and a view turned by 30 degrees | The same as on a base view |
| B14 | Save, reopen, move a hole; then delete a hole the set measures to | The set follows. The lost point reads Not matched and its bin takes it out |
| B15 | Export the sheet to PDF, DXF and SVG | The sets look as on the sheet, and the PDF's text reads back |
| B16 | A set of 64 points, its options in a 900x600 window | The rows scroll. Apply and Cancel stay in reach |
| B17 | 15 fast clicks over the holes | No crash, no point twice |
| B18 | Open two saved files in the last release: a set on corners and hole centers, and one with a point on a center mark | The first opens and edits. The second opens with the newer format warning and is kept unchanged on save |

## #33839: paper sizes in one order

| Row | Do | Expect |
| --- | --- | --- |
| Z1 | Set up blank sheet at 1280x720, in a small window, at 150% and in the dark theme | The tiles read A0 to A5, Letter, ANSI B, Custom |
| Z2 | Additional sizes: scroll to the last row, choose it, create | The sheet is A4 × 9 |
| Z3 | Menu open, Esc | Only the menu closes. The choice stays |
| Z4 | A menu size, then a tile, then Custom | Exactly one choice is lit each time |
| Z5 | Custom with 0, a negative number, text and a huge number | Create stays off |
| Z6 | Fast clicks on tiles and the menu | The last one wins |
| Z7 | Add Sheet after an Arch E1 sheet; Undo, Redo, save, reopen | It starts at Arch E1, and the size is kept |
| Z8 | Sheet settings | The same order, names with spaces |
| Z9 | Apply Drawing Template, and Preferences | A0 to A4, the default still marked |
| Z10 | Sheets at Legal, ANSI F and Arch E1 | The border and title block fit |

## Languages

English (US), English (UK), Japanese, Chinese, Arabic, Hindi and German, each at 100% and 150%, with the panel at its narrowest. PASS, FAIL or NOT RUN per language, one picture each. Hindi has its own words since 23 Dec, so English left over in a new Hindi message is a FAIL.

| Row | What | Look for |
| --- | --- | --- |
| N1 | The two ribbon buttons and their tooltips | Cut off, overlap, English left over |
| N2 | The hints while placing and in Add Points | The same; English (UK) reads centre |
| N3 | The direction lock's rows on the two cards | The same; in German, 22,5 typed as the angle is taken |
| N4 | A placed set's options and its right-click menu | The same |
| N5 | The refusals in the status bar: the same point twice, another view, a broken view, too few points | The whole reason can be read |
| N6 | **B4's reason in the status bar.** German is the longest, 124 characters | The whole sentence can be read, also in a 900x600 window, and Arabic is in the right order |
| N7 | A set's numbers with a decimal comma: sheet, PDF, SVG, DXF | 80,00 in all, and the PDF's text reads back |
| N8 | Set up blank sheet and its open menu | Cut off, overlap, order, English left over |

Typed text: no new text field, only the angle in N3.

## Speed

Milliseconds a frame: middle, 95th and worst.

| Row | Do | Limit |
| --- | --- | --- |
| F1 | On the large real drawing: the pointer moving with no tool, then placing an ordinate set, then placing a plain linear dimension. Every move past the distance where the preview is laid out again | 8 ms a frame for each preview. Over it: tell the dispatcher and me at once |
| F2 | One preview of a 64-point set on that drawing | Report it |
| F3 (S) | The script's 5-point set, 120 moves | Near the Dimension tool's |
| F4 | Set up blank sheet with the menu open and closed | Report both |

Numbers only from the large drawing. No picture of it, no name, no file.

## Pictures

At 1280x720 unless it says otherwise. No picture goes into the branch.

| No. | Shows |
| --- | --- |
| 1 | #33834 before: the ribbon's dimension tools on main |
| 2 | An ordinate set being placed on the plate |
| 3 | The three sets together |
| 4 | A set selected, its options open |
| 5 | A set that starts on a center mark |
| 6 | The same sheet at 900x600 |
| 7 | #33839 before and after: Set up blank sheet |
| 8 | #33839 before and after: the menu open |
| 9 | #33839: the dialog in a small window |

"Before" pictures come from a build of main, with the same view, zoom and window.
