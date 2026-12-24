# Title Block window: test report (24 Dec 2026)

**Result: all five failed rows pass on the new app, and the date's gap is even in German, Arabic and Hindi.**

| | PASS | FAIL | NOT CHECKED |
|---|---|---|---|
| First app | 84 | 5 | 2 |
| The five failed rows on the new app | 5 | 0 | 0 |
| The date's gap on the new app | 3 | 0 | 0 |
| Long table headings in eight languages | | | 8 |

**What was tested**
- First app: title-block-3.exe, built from 01e422657b. All rows below ran on it.
- New app: title-block-4.exe, built from e24e4193aa. The five failed rows and the date's gap run again on it.
- How: by clicks and keys through the app's control channel, not by hand.

**Not in the new app:** the final rule for long table headings (5c09b1bc10; #22084 f1bafe0841). The new app has the older one. **The revision table's headings in Arabic, German, Finnish, Hungarian, Dutch, Polish, Brazilian Portuguese and Russian: NOT CHECKED until #22084's last app.**

## The five failed rows, again
| Row | Before | On the new app | Picture |
|---|---|---|---|
| Letters picked in the text box | Not readable, dark and light | PASS: readable in both, in the colour every text box of the app has for picked letters | 1-picked-letters-dark.png, 1-picked-letters-light.png |
| A new cell's name | Lost, whether typed after 0.3, 0.7, 2 or 4 seconds. A width typed over while the line about long labels was there: lost too | PASS: kept at all four waits, on the sheet too; the width as well | 2-new-cell-named.png |
| A name of 400 letters | The pencil and Remove lay over each other, and the window grew | PASS: one row with the first 40 letters, the pencil beside it, Remove at the end, the window as wide as before. The block and the name's box keep all 400 | 3-name-of-400-letters.png |
| Japanese | Names and tool letters stood about 4 points high in their rows | PASS: in the middle of their rows, on both tabs | 4-japanese-text.png, 4-japanese-layout.png |
| Arrows of Extend and Move row, light theme | No frame | PASS: a frame, as the boxes beside them have | 5-arrows-light.png |

## The date's gap in German, Arabic and Hindi
PASS in all three, on both tabs. The date's format stands 0.3 mm lower. No letters touch, also not for the longest form, "(Revisionsdatum)". The engine's test measures 0.85 mm from the date to the format and 0.875 mm from the format to the line.
Pictures: 6-date-close-up.png (Layout tab, before and after), 6-date-text-tab-after.png (Text tab), and the whole windows 6-date-de.png, 6-date-ar.png, 6-date-hi.png.

## Planted faults
- Lock: caught
- Rows: caught by 11 tests
- Limit: caught by 5 tests
- Old saved text: caught by 5 tests

## Automatic tests at e24e4193aa
- Window: 66 passed, 0 failed
- UI kit: 857 passed, 0 failed
- Engine (title block, tables, exports, print): 277 passed, 1 failed. The one is a table test, `inspect_says_where_a_table_is_and_what_it_shows`: the older heading rule overruled a width the user set. Repaired in 5c09b1bc10; its test runs again in the queue.

## All rows of the first app
- PASS: Text: bold
- PASS: Text: italic
- PASS: Text: underline
- PASS: Text: strike
- PASS: Text: super
- PASS: Text: sub
- PASS: Text: list_bullet
- PASS: Text: list_number
- PASS: Text: indent_more
- PASS: Text: align_centre
- PASS: Text: align_right
- PASS: Text: indent less takes it back
- PASS: Text: size from its list
- PASS: Text: line spacing from its list
- PASS: Text: colour opens its picker
- PASS: Text: Design Info puts in a value
- PASS: Text: Tab and Shift+Tab go through the cells
- PASS: Text: ready words for Document type
- PASS: Text: Use the block's own content
- PASS: Text: Change for the whole drawing
- PASS: Text: the button of finish opens Design Properties
- PASS: Text: the button of scale opens Sheet Settings
- PASS: Text: the button of language opens Drawing Settings
- PASS: Text: the button of created_by opens Drawing Revision
- PASS: Text: the button of title opens Design Properties
- PASS: Text: Reference says where its value is (read in the picture: "This is the name of the file the drawing is in.")
- PASS: Apply saves and keeps the window; Cancel after it changes nothing more
- PASS: Esc closes the window and saves nothing
- PASS: OK is one undo step
- PASS: Layout: click a cell picks it
- PASS: Layout: width typed, the neighbour gives way
- PASS: Layout: height typed
- PASS: Layout: the lock button holds the width
- PASS: Layout: the padlock on a cell locks and unlocks
- PASS: Layout: a line dragged makes a cell wider
- PASS: Layout: a cell dropped on another swaps them
- PASS: Layout: a cell dragged off the block is taken out
- PASS: Layout: Extend up, then Back to one row
- PASS: Layout: Extend down, then Back to one row
- PASS: Layout: Move row up
- PASS: Layout: Move row down
- PASS: Layout: a click on the name renames the cell
- PASS: Layout: a click on the pencil renames the cell
- PASS: Layout: Esc in the name's box keeps the old name and the window
- PASS: Layout: Remove
- PASS: Layout: Delete key
- PASS: Layout: arrow keys pick, Alt+arrow swaps
- PASS: Layout: Ctrl+Z and Ctrl+Y
- PASS: Layout: a click on + puts a ready cell in
- PASS: Layout: a click on the tile puts a ready cell in
- PASS: Layout: a ready cell dragged into the block
- FAIL: Layout: New cell is put in and named at once (the name typed is lost when the line about a label too long in another language comes first; repaired in 900bc3d035)
- PASS: Layout: Fit and 2x
- PASS: Layout: Preview in another language changes only the picture
- PASS: Layout: Fit all languages widens a cell that is too narrow
- PASS: Layout: Use on every sheet
- PASS: Layout: Use on this sheet leaves the other
- PASS: Layout: Cancel changes nothing
- PASS: 6b: width typed as 0
- PASS: 6b: width typed as negative
- PASS: 6b: width typed as wider than the sheet
- PASS: 6b: width typed as letters
- PASS: 6b: width typed as a comma
- PASS: 6b: width typed as a sum
- PASS: 6b: width typed as very long
- PASS: 6b: a line dragged far past the other side
- NOT CHECKED: 6b: Esc in the middle of a drag gives it back and keeps the window (the control channel sends the key after the drag has ended; a window test has it)
- PASS: 6b: 60 quick clicks on the arrows and the lock
- PASS: 6b: 40 random drags keep the block whole: no overlap, no hole
- PASS: 6b: every cell removed but one
- PASS: 6b: cells added until no more fit
- FAIL: 6b: a cell named with 400 letters (kept, but the pencil and Remove lie over each other and the window grows; repaired in 900bc3d035)
- PASS: 6b: a cell named with nothing
- PASS: 6b: a cell named with Arabic with numbers
- PASS: 6b: a cell named with emoji and braces
- PASS: 6b: the block changed under the window by a script
- PASS: 6b: the design undone under the window
- PASS: Text: a green value double-clicked opens its source (Finish, Scale, Title)
- PASS: Text: the date's button on a sheet without a revision table says Add Drawing Revision and opens it
- FAIL: Text: letters picked in the text box can't be read, in both themes (repaired in 4ee2d6dae4)
- FAIL: Light theme: Extend's and Move row's arrows have no frame (repaired in 4ee2d6dae4)
- PASS: Light theme: everything else on both tabs
- NOT CHECKED: Text: Logo... (it opens Windows' own file window; window tests have the logo)
- PASS: Both tabs in American English, read in full size
- PASS: Both tabs in British English, read in full size
- PASS: Both tabs in German, read in full size
- PASS: Both tabs in Arabic, read in full size
- PASS: Both tabs in Hindi, read in full size
- PASS: Both tabs in Chinese, read in full size
- FAIL: Both tabs in Japanese: names and tool letters stand about 4 points high in their rows (repaired in 48ea4e67ce)
- PASS: Planted faults: all four caught
