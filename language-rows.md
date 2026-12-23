# Step 6c, language checks (Cam, 22 Dec 11:28Z)
Languages: en, en-GB, ja, zh, ar, hi, de. PASS / FAIL / NOT RUN per language. Hindi: none of the new words are translated, so it shows English there.

## New words in the pending files (read 22 Dec)
- #32741: en, ar, de, he, ja, ko, vi, zh complete. FAIL found and fixed in 26964839c3: the reason after "Not kept" was English in every language;
  0.5 mm had no decimal comma in German and Vietnamese; English (UK) had no "centre" for two messages.
- #33834 (14 messages) and #33839 (1 message): en, ar, de, he, ja, ko, vi, zh complete. No US/UK difference in them.
- #35998 (12 messages): the same eight complete. FAIL found and fixed in 9b3fd71b14: "centre" in the US English.

## In the app, #32741 (control channel; each at 100% and 150%, panel at its narrowest, one picture each)
| Row | What | Look for |
| --- | --- | --- |
| L1 | Edit View card of a section: Cutting line, Show cutting line, Flip direction | cut off, overlap, order, English left over |
| L2 | The section's right-click menu: Make Horizontal, Make Vertical, Through View Center | the same; en-GB reads Centre |
| L3 | Dimension card: Text direction and Shown as, with their lists open | the same |
| L4 | Dimension tool: Rotated, Angle, Pick edge and its hint | the same; in German, 22,5 typed as the angle is taken |
| L5 | Center Line tool's hint on a hole's side, and Automatic center marks | the same; en-GB reads centre |
| L6 | A placed symbol's card, and its row in the Browser | the same |
| L7 | Held drag that is refused: a half line's end past its corner, a full line's end on its other end | reason in the language, German 0,5 mm, Arabic in the right order |
| L8 | A 12.5 mm hole's diameter shown as Horizontal on a German and an English drawing: sheet, SVG, DXF, PDF | the same number text as Shown as Leader; the PDF's text reads back |
Typed text: no new text field, so not touched.