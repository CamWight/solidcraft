# #27222: rows for the app. Takes the place of rows.md
Written 25 Dec from the code at 690b0a8dab; brought up to the corner dots, the keys and the help on 25 Dec, 18:5xZ. Nothing here has been run. PASS / FAIL / NOT RUN each; a missing part is a FAIL.

**How:** in the window, by pointer and keys sent through the control channel; commands only set up and read. After each row: one undo takes it back, save and open gives the same, no `ui.` words on screen. Report as "through the control channel, not by hand".
**The Wrap width row goes** (Cam, 25 Dec 18:30Z: "Drop the wrap width row"). The dots are on the corners (Cam, same message).
**Files:** `bracket-notes` (../real-use.py: a machined bracket with a general note, a note with fields, a note with a crossed-out line); `heavy` (heavy.py: A1, 4 views, 200 notes, plain and styled); `old` (a drawing saved by 0.70.0 with plain notes, one with a width, one with a leader).

## H. Help first
- H1 Command help: does `drawing.note.add` name styled text, lists and colors? Written at 48e60883db: read it in the app.
- H2 Which help page tells about notes on a drawing? None found in docs/book at 690b0a8dab. Say so, or write one.

## A. Place
- A1 Note tool, type, click on the sheet: the preview is what is placed; the card closes; the note is selected with its frame and a dot on each corner.
- A2 Style before placing: a bold word, a color, a numbered list, a field. The preview shows them.
- A3 Leave by Esc and by Cancel at each step, change tool, sheet and tab halfway: nothing placed, nothing left behind.
- A4 Place at the sheet's edge and past it: the warning is said.
- A5 A note with a leader (made by command, as main's button for it doesn't work yet, #36967): takes styles, a width and undo as any other.

## B. Edit, every option on the card
- B1 One click on a note opens its card with its styles, lists and fields. Double-click a plain one-line note: words edited where they are. Double-click a styled one, one with a field, one of two lines: the card.
- B2 Each of bold, italic, underline, strikethrough, super, sub: on a selection, on a mixed selection, with nothing selected then typing, off again. Super takes sub away.
- B3 Two styles after another on the same selected words: the selection stays.
- B4 Text height: from the list, typed, `2,5`, 0.5, 100, 0, `abc`; Mixed; Default height.
- B5 Color: pick, Mixed, Default color.
- B6 Symbols: every one; put in at the caret, typing goes on after it.
- B7 Fields: every one of Component (7), Drawing (7) and Sheet (4); Backspace takes a field whole; style on a field.
- B8 Lists: none, bullets, numbers, letters; 12 items (10. to 12. clear of the text); an inner list, then the outer goes on counting; indent out and in to the limit.
- B9 Line spacing: list, typed, 0.5, 5, 9. Alignment of one paragraph and of the note; a note saved before alignments keeps its own choice.
- B10 Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z in the card: styles and typing, never the drawing behind it.
- B11 Ctrl+B, Ctrl+I, Ctrl+U on selected words and with nothing selected; Ctrl+U takes no text away; the three tips name the keys. With the keyboard in another box, or in none, the note stays as it was. AltGr with B, I or U types its letter.
- B12 Right-click in the text: the text menu, and its Paste goes into the text.
- B13 OK, Cancel, Esc, another note clicked, the sheet changed with an edit not saved: what happens to the edit is said or kept. One undo per OK, none when nothing changed.

## C. The width on the sheet
- C1 Frame and four corner dots on a selected note, none on its sides, card open or closed; none with two notes or nothing selected; none on a note of the sheet's template. The pointer over each dot shows left-right. A low note has only the lower two, zoomed in all four; a tiny one has none until zoomed in.
- C2 Drag each of the four dots in and out, also straight up and down: lines wrap under the pointer, the opposite side stays, up and down does nothing, the dots stay on the frame's corners, one undo step.
- C3 Past the widest word: stops. Past the other side: stops. Past the sheet's edge: nothing lost.
- C4 Double-click each of the four dots: as long as its text again, one step; its words don't open. On a note with no width: no step.
- C5 Esc, Ctrl+Z, wheel, middle button, right-click, Alt+Tab and a release outside the window during a drag.
- C6 The same with left, middle and right alignment, Arabic text, a view turned 30 degrees, and a leader (it meets the new box).
- C7 Change the text on the card, drag a dot, then OK: both kept. Same with Cancel: the width stays, the text goes back.
- C8 No Wrap width row, and no words left of it, in all seven languages. A note with a width saved by main keeps it after OK, and a dot changes it.
- C9 Look: the dots don't cover a leader's end, a word, or the frame of a note beside it.

## D. Move, delete, undo
- D1 Drag the text itself: the note moves, its width stays. With its leader; on a view; to where it covers another note.
- D2 Delete by key, by menu, from the Browser row. Undo: styles, width and leader are back.
- D3 Undo and redo ten steps of mixed changes: text, style, width, move, delete.
- D4 Delete the hole a leader points at, delete the view a note stands on, undo each.
- D5 Copying a note is not in this PR (#13066 copies notes with their view or sheet): copy a view and a sheet with styled notes, all styles come along.

## E. Dimensions
- E1 Right-click, Edit Dimension…: the window. Double-click: the text where it is; a text of several lines or a chain's member opens the window.
- E2 Notes above and below, words before and after, every symbol, every GD&T symbol, `{qty}` on a hole and off a hole (refused in words), `{sheet.number}` typed.
- E3 Text height, gap 0.1 and 10, decimals 0 and most, `2,5`.
- E4 Text position and Text line on a level, an upright and a short dimension, on a turned view, on an angle. A radius offers neither. "Where dragged" after a drag.
- E5 Preview follows each change; a refused one says why; Apply, OK, Cancel, Revert, Esc; one undo step each.
- E6 Undo behind the open window: what wasn't touched follows, what was typed stays.

## F. Save, open, print
- F1 Save, close, open: every note and dimension as before, to the pixel at the same zoom. Again after an edit.
- F2 Change the part's name, material and size: the fields follow, in styled notes too.
- F3 PDF, SVG and full color PNG, "All black" and "By line kind": styles, colors, underlines and list marks. Black in the first, colored in the second.
- F4 DXF: letters, colors to the nearest, `colours_rounded` counted. Is the user told in the window? No code for it found: write down what is said.
- F5 Print to PDF: as F3.
- F6 Text copied out of the PDF: words whole and in order; Arabic too.
- F7 A drawing with no styled notes: SVG, PDF, PNG and DXF the same bytes as from main, the stamp aside.

## G. Hard use
- G1 2,000 letters; one word of 300 letters; 300 lines (plain opens as before; one bold word in it is refused in words); 1,024 style changes; an emoji; `{x}`, `<b>`; control characters pasted.
- G2 Paste from a word processor and from a web page: plain text, said nowhere as an error.
- G3 Ten quick double-clicks on a dot; twenty colors one after another; dots dragged while the card's text is changed.
- G4 Bold in the built-in font, in a font with a bold face, in a missing font; bold Japanese.
- G5 Dark theme: black, yellow and dark blue words readable on screen; the PDF keeps the chosen colors.
- G6 1280 x 720, 960 x 600 and 1000 px wide: every control of the card reached, OK in sight or by scrolling.
- G7 Two windows of the same drawing; the note deleted by undo while its card is open.
- G8 A broken file: a color `#zzz`, a height of 1e9, an unknown list word: refused in words or set aside, never a crash.

## L. Languages: en-US, en-GB, ja, zh, ar, hi, de. PASS / FAIL / NOT RUN each
| Picture | en-US | en-GB | ja | zh | ar | hi | de |
|---|---|---|---|---|---|---|---|
| L1 Note card with a styled note | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN |
| L2 Symbols and Fields menus open | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN |
| L3 Edit Dimension, top and bottom | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN |
| L4 Text in that language: typed, styled, wrapped by a drag, saved, opened | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN |
| L5 The sheet, PDF and DXF of L4 | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN |

100 % for all; 150 % and 960 x 600 for de, ar and hi. Look first at: de's "Default height" and "Default color" buttons and the list and alignment rows (longest words); ar and L5 for lines in reverse order (known limit in main, #36567) and a color across joined letters; ja and zh for lines broken before a closing mark; hi for the nine marks (B, I, U, …) that stay as in English on purpose; en-GB for Colour, Centred, millimetres. `2,5` in de.

## T. Times on the heavy drawing (1280 x 720, one quiet app, release builds, three runs, middle one)
Main's app of the same day with `heavy plain`; ours with `heavy plain` and `heavy styled`. Gestures by 32725/timing2.py.

| Time | main, plain | ours, plain | ours, styled |
|---|---|---|---|
| T1 Open the file, sheet shown | NOT RUN | NOT RUN | NOT RUN |
| T2 Still frame | NOT RUN | NOT RUN | NOT RUN |
| T3 Pan and zoom, middle and longest frame | NOT RUN | NOT RUN | NOT RUN |
| T4 Drag a note | NOT RUN | NOT RUN | NOT RUN |
| T5 Drag a corner dot | not in main | NOT RUN | NOT RUN |
| T6 OK on the card, until the sheet shows it | NOT RUN | NOT RUN | NOT RUN |
| T7 PDF, seconds and size | NOT RUN | NOT RUN | NOT RUN |
| T8 One note of 2,000 letters with 60 style changes: typing, and T5 | not in main | not needed | NOT RUN |

FAIL if ours, plain is more than 10 % slower than main, or a frame in T5 or T8 is over 33 ms.

## R. Release 0.70.0 (old-releases/solidcraft-cli-0.70.0.exe; 0.69.2 the same)
- R1 `old` opens here and prints the same; edited and saved here with no style, it opens in 0.70.0 with no warning beyond what main's own files give.
- R2 `bracket-notes` in 0.70.0: opens with the warning, styled notes not shown; edit a view, save; open here: every note back with its styles, width and leader.
- R3 A note that wraps Japanese text (`line_breaks`), a dimension with a gap, one with a text position: the same as R2.
- R4 A dimension text with `{position}`, `{qty}`, `{sheet.number}`: 0.70.0 refuses the drawing and asks for an update; the file is not changed.
- R5 The width dragged on a plain note: 0.70.0 shows it, as main's files with a width.

## P. Pictures (Cam sees them first; none with a cut-off, an overlap or a box that runs over)
1. The Note card with a styled note selected, its frame and corner dots on the sheet. Beside it: the same in main.
2. A corner dot in the middle of a drag: before, during, after, side by side.
3. The bracket sheet whole, at 1280 x 720.
4. The general note close up: heading, numbers, letters, the red words.
5. The PDF of the sheet with "By line kind", close up.
6. The Edit Dimension window with a preview; the same dimension on the sheet with each text position.
7. The card in German and in Arabic, without the Wrap width row.
