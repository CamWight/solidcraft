# Title Block window: the Layout tab (#19012) — whole-feature plan

23 Dec 2026. Plan only, no code. Goes into #19012 as commits after the current ones (head 260ab57a33).
Read for it: #19012's window, `geom/title_block.rs`, `drawing.sheet.set`, templates, #22084's held block, #23141, #37940. The project page `title-block-editor/index.html` was not available to me; check section 3 against it once Cam has finished with it.

## 1. What Cam asked for

- "I really like the title block editor, can we implement that into our work."
- A list of the ready-made cells to drag in, the ones dropped earlier too. A cell in the block is not in the list; removing it puts it back there.
- Dragging the lines between cells is wanted. In the page it got in the way of moving the cells on a small screen.
- The default layout is still Cam's to finish. This plan doesn't touch it, and needs no decision on it.

## 2. Findings checked

| Claim | Result |
|---|---|
| No new command | **True.** `drawing.sheet.set` takes a whole `title_block` and, in the same call, typed text for its cells, a cell added by that call too. One undo takes back both. |
| Cells whose text is dropped are listed | **True.** The reply's `lost`. |
| No format change | **True.** Block and cells are saved per sheet already. |
| Old releases open it | **0.69.2: yes, run today.** Cells moved, 14 removed and one of our own added (160 x 41): taken, saved, reopened the same, undo gave back the block and all typed text. **0.70.0: not run**; its program is built by a queued job, and the same script then runs through it. |
| Templates carry it | **True by the code.** Save as Drawing Template takes the blocks and logos; applying one keeps typed text by cell name and lists what is lost. |
| The limits are enforced | **True.** 64 cells, no overlap, one line of the value fits, smallest symbol 13.75 x 6.25 mm. The old block's 5 mm title is refused in a 12 mm row, so the least size of a cell depends on its letters. |

**Two traps found**
1. *Logos.* A cell's logo is inside the block's definition. Copying one sheet's block to the others would put its logo on all of them. The copy must keep each sheet's own logo for a cell of the same name.
2. *Undo under the open window.* The window reads the drawing again after an undo and keeps edited text. Layout edits need a rule too: kept when the saved block is the one they started from, else dropped, and the window says so.

## 3. How others do it

Sources with links are in a local file, as commercial programs are not named on GitHub.

- **One commercial program, own editor:** a separate drawing mode with loose lines, texts and fields. Its support page says that resizing means moving each line by hand and that there is no scale. The default block can't be edited, only copied.
- **Others, sketch-like editor:** the block is a sketch with property fields. Users report field links lost after an edit. The changed block reaches new drawings only.
- **Browser-based CAD:** the block is edited in a second program and imported again. Users report blank or locked results.
- **FreeCAD:** an SVG template edited in a drawing program, each field marked by hand in the XML.
- **KiCad:** a separate sheet editor; each item is placed from a page corner by numbers.
- **Resizing by lines in tables elsewhere:** the usual complaints are a grab area of 1–2 pixels, and a press beside the line resizing the wrong column. One developer's try at 5 pixels got in the way of very small columns: Cam's clash.

**What we take from it**
- Cells, not loose lines: the block can't have a gap in its frame or a field outside it.
- A field keeps its link wherever it is moved.
- The built-in block can be edited straight away.
- Existing drawings: applying a template already restyles them and keeps typed text. The window says where that is.

## 4. The tab

Two tabs at the top of the window, **Text** (today's window) and **Layout**. One draft and one OK, Apply and Cancel for both.

Layout has, top to bottom: the picture; a line saying what is picked with **Width** and **Height**; the **Cells to add** list; **Use on: This sheet / Every sheet**.

### Grabbing: a line or the cell
- A line is grabbed within 4 screen points of it, and never more than a quarter of the shorter side of the cell the pointer is in. At least the middle half of every cell, each way, moves the cell.
- The pointer shows which: a two-way arrow on a line, a hand on a cell. The line or the cell also lights up before the press.
- What was pressed is decided at the press and stays so for the whole drag.
- Both sides of a line grab the same line.
- The picture is never drawn so small that the smallest cell's shorter side is under 24 points. If that doesn't fit, the picture scrolls, and scrolls by itself when a drag is held near its edge. A **Fit / 2x** switch makes it larger.

### Dragging a line
- Steps of 0.5 mm. The cells on both sides change, so no gap or overlap can come.
- Which part of the line moves: the shortest part that has whole cells on both sides. In a line shared by two rows of different cells the rest stays.
- It stops where the next cell would get too small: the last layout the block's own check takes. The status line says which cell stopped it.
- The block's left and top edges drag too and set its size, up to the room inside the border. Its lower right corner stays in the sheet's corner.

### Moving a cell
- Dropped on the middle of another cell: the two swap places.
- Dropped near a side of another cell: it goes in beside it, and that cell gives up room.
- Dropped on an empty place: it fills it.
- The target is drawn while dragging. A place that can't take it is drawn in the error colour with the reason, and a drop there changes nothing.

### Removing a cell
- The Remove button, Delete, or dragging it onto the list.
- Its room goes to a neighbour that shares its whole side: left, right, below, then above. With none, the place stays empty and is drawn hatched. An empty place is allowed on paper, and prints as an empty frame.

## 5. The points to answer

### 5.1 One list of ready-made cells
The built-in blocks **are** the list. `ready_made()` in the drawing code answers every cell of the built-in blocks, each name once, the default block's first. Names, labels, fields and sizes are written nowhere else.
- On #19012 that is `default_block()`'s 19 cells; `compact_block()` is already made from it.
- With #22084 it is the new default plus the ISO 7200 block. Department, Document type, Document status, Revision and Identification number come from there with no extra code.
- **Translation:** the cell is copied from the built-in block, so on #22084 its label is the built-in message and still follows the drawing's language, and it's kept for old releases by the code that does so for every cell. On #19012 alone the labels are English, as the block's are today.
- **#23141** moves the file as it is. `ready_made()` already sits in the drawing code and only its `use` line changes.
- For #22084: its two blocks repeat the field of the same cell. Give them one function by cell name, so the list can't say one thing and the block another.

A cell put in takes the label height most cells of the block have, and the value height most have (lower if its room is small), so a cell of the 180 x 61 block looks right in the 160 x 45 one.

### 5.2 Removing a cell that holds something
- Until OK or Apply nothing is lost. The window keeps the whole cell: typed and styled text, logo, letter heights, its own label. Put back, it's as it was.
- A cell that isn't one of ours (a template's, or one's own) goes to the same list under its own label, so it can come back.
- The list also offers cells that other sheets of the drawing have, so an own cell can be used again.
- Under the picture, before OK: "Removed with text or a logo: Department, Customer".
- After OK or Apply its text and logo are gone from the drawing, and **one Undo brings back the block, the text and the logo**. Put in again from the list later, one of ours comes back empty.

### 5.3 Dropping a cell in
- **Where:** the same three rules as moving a cell. Its size on paper shows under the pointer.
- **Size:** the size it has in the built-in block, cut to what the place can give, and never under the least size the block's check takes.
- **What gives way:** the cell it's dropped beside, down to that cell's own least size.
- **No room:** the drop is refused there with the reason. Dropped above the block, it gets a new row on top and the block grows by that row, until the border's room is used up.
- **Without dragging:** Enter or a double-click in the list puts it in the first empty place it fits, else in a new row on top.
- Text too long for its new cell gives the same note the Text tab gives today. Nothing is stopped for it.

### 5.4 Which sheets, templates, small sheets
- **This sheet** is the default; it's what the window does today. **Every sheet** sets each sheet that has a title block, in one undo step, all or none.
- Before OK it names the sheets with another layout, which would be replaced, and the cells whose typed text would go, per sheet.
- Each sheet keeps its own typed text and its own logos by cell name (trap 1).
- **Too wide for a small sheet:** each sheet's room is checked while editing. A sheet it doesn't fit is named with its room ("Sheet 3 has room for 180 mm") and Every sheet can't be OK'd until it fits.
- **A taller block** can cover views. The existing warning of Sheet Settings about views outside the drawing area is shown. Tables standing on the block (#37940) follow it by themselves; check once both are on main.
- **As a template:** the existing Save as Drawing Template. No second button; a line in the tab says that it keeps this layout for new drawings and that applying it changes older ones.
- **Back to ours:** the Title block choice in Sheet settings (5.7).

### 5.5 Keyboard, small windows, Esc, undo
- Tab goes to the next cell, as in the Text tab. Arrows pick the neighbour. Alt+arrows swap with it. Delete removes. Width and Height are typed. Everything can be done with no drag.
- Esc during a drag ends only the drag; the window stays open. Esc with no drag closes the window, as today.
- Ctrl+Z and Ctrl+Y in the Layout tab step through the layout edits since the window opened. With none left, Ctrl+Z does nothing there, so it can't undo the design under the window by surprise.
- OK is one undo step for layout, text and logos together. The layout is sent first, as text and logos need their cell to be there.
- **Small window:** the kit's window scrolls its body. The list goes under the picture, never beside it.

### 5.6 The least code

| Needed | Exists already |
|---|---|
| Window, footer, tabs, list rows, number pairs | `ui_kit::Window`, `segmented`, `list_row`, `number_pair_preserving` |
| Picture and places on screen | `title_block_picture`, `Marks`, `OnScreen` |
| Scrolling while a drag is held | `ui_kit::held_drag_scroll` |
| Dragging from a list | egui's drag payload, as the Parameters table has |
| All limits | `TitleBlock::validate` and `layout`; no second copy of a rule |
| One undo step | `run_as_one` |
| Views left outside | `note_outside` |
| Lost text | the reply's `lost`, `Sheet::set_title_block` |

The sheet's shared grips (`grips.rs`) can't be used: they are bound to one command per release and to the sheet's selection. Their way of working is kept: shape at the press, shape now, nothing sent until the end.

**New code**
- `crates/doc/src/drawing/title_block_layout.rs`: pure functions on a `TitleBlock`: `ready_made`, `move_line`, `swap`, `put_beside`, `remove`, `add_row`, `resize`. Not in geom, which may only shrink.
- `crates/ui-egui/src/drawing_workspace/title_block/layout.rs`: the tab.
- Nothing in the engine's commands.

### 5.7 The Sheet settings panel (main's; #30392 and #30663 by @EliteEng)
Everything in it stays. What each part does with this change:

| In the panel | After #19012 | After #22084's new default |
|---|---|---|
| **SolidCraft · standard** | Today's 180 x 61 block. This is the way back from a layout of one's own. | The new default. |
| **SolidCraft · compact** | As today, 180 x 49, twelve cells. | Still the same block, but no longer the smaller one: at 160 x 45 the standard would be narrower and lower. **The name would be wrong.** Keep the block and the command's word `compact`, and name it in the list by its size and cells instead. That's #22084's change, not this one's. |
| **None** | As today. The Layout tab then has nothing to open on. | Same. |
| **Custom** (shown, not a choice) | Shown for a layout of one's own. It already is, for any block that isn't exactly a built-in one. | Same. A drawing with the old 180 x 61 block shows as ISO 7200, not Custom. |
| **Title block reads the design** | Unchanged. It decides whether linked cells have a design to read; the layout decides which cells there are. A cell put in reads the design or not by the same tick. | Same. |

**Added:** one button under the list, **Edit Title Block…**, which opens the window on its Layout tab. Off, with the reason, on a sheet with no title block.

**Two things found in the panel's code**
- A built-in block with a logo shows as Custom today, as the logo is part of the definition. Leave it: Custom is true enough, and it keeps "standard" pickable to go back.
- Choosing another block **drops typed text and logos without a word**. The command answers which cells lost text (`lost`), but the panel doesn't show it. With layouts of one's own, "back to standard" makes this common. Add one status line naming those cells and that Undo brings them back. It's a few lines in `set_sheet`, in commit 2.

The panel's list acts at once and the window on OK. If the block is changed in the panel while the window is open, the rule for trap 2 applies.

## 6. Speed
- Pressing, following and drawing a drag uses only the draft: no command, no copy of the design, no redraw of the sheet. The sheet is drawn once, after OK.
- The layout is worked out again only when the pointer reaches another 0.5 mm step. The furthest allowed step is found by halving, about 11 checks of at most 64 cells.
- The block's text is laid out again at most once per step. **Measure this first**, on the 19 cells and on 64 cells with long text. Over 2 ms: text stays as it was during the drag, with the new frames drawn over it, and is laid out at the release.
- Limit: 60 frames a second while dragging in the largest shipped sample's drawing, and no longer than without the window open. Report the median and the longest frame of 200 steps.

## 7. Whole job
Open the window on a block → Layout → drag a line each way, to its stop, and the outer edges → move by swap, beside, into an empty place → remove, put back → add by drag, Enter, double-click → type sizes → make an own cell → edit its text on the Text tab → undo and redo in the window → Apply → OK → undo and redo in the drawing → every sheet → save, close, open → print, PDF, SVG, DXF → save as template → new drawing from it → apply it to an older drawing.

**Also:** a sheet without a block (no window, as today); a block with no cells (the list only); a block with 64 cells (the list is off, with the reason); a linked design's drawing; a read-only drawing; two app windows; the design changed under the window.

**An own cell:** last entry in the list, "New cell": its label is typed, its text is typed on the Text tab. Any cell's label can be changed. A changed built-in label no longer follows the language, and the tab says so.

**Left out, on purpose:** line widths, letter heights and colours per cell; a block anywhere but the lower right corner; cells that aren't rectangles. None is needed to rearrange the block, and the command takes the first of them today.

## 8. Common sense
- Nobody loses typed text without it being named first and one Undo bringing it back.
- What is seen while dragging is what prints: the picture is drawn by the sheet's own code.
- Nothing changes until OK or Apply. A drawing whose block isn't touched stays the same to the byte.
- Changes a default: no.

## 9. Respect
- #37940 (another contributor's, open) anchors tables to the block. It shares no source file with this but `drawing_sheet_page_tests.rs`; its behaviour stays theirs. If it lands first, add one test: a table on the block follows a taller block.
- #21171's blocks are our own; its cells show up under "other" through the rule in 5.2.
- The PR text says that ISO 7200 calls some cells mandatory, and that the window doesn't stop anyone removing one.

## 10. Languages
- About 25 new texts, in en-US, en-GB, ja, zh, ar, hi, de and the other locales by the usual lists.
- In Arabic the window's rows and list are mirrored. **The block's picture is not:** paper keeps its left and right, so arrows and drags follow the screen.
- Longest text at 100% and 150%: German "Every sheet" and the removed-with-text line, which wraps.
- Cell names in the list are the labels in the drawing's language on #22084, the same words as on the paper.

## 11. Tests
1. Any run of random line drags, moves, removes and adds leaves a block that `validate` takes, with no cell lost (property test).
2. **The smallest cells at 100% and 150%:** a press in the middle of each moves the cell, on each line it drags the line, and the pointer shape says the same. Also with the window at its narrowest.
3. A line stops at the next cell's least size, for a pointer that jumps far past it too.
4. Removed and put back in one window: typed text, styled text and logo are as they were, and nothing is sent.
5. OK with layout, text and logo changed: one Undo gives back all three.
6. Every sheet: each sheet keeps its own logo and text; one sheet too small means nothing changes.
7. Esc during a drag keeps the window and the layout from before the drag.
8. An undo under the window: layout edits kept or dropped by the rule in section 2.
9. The list and the block together always hold each ready-made cell exactly once.
10. A drag of 200 steps sends no command and draws the sheet no time.
11. Sheet settings: the button opens the Layout tab; standard brings back the built-in block, and the cells that lose text are named.
12. On #22084: a cell removed and put back changes its label with the drawing's language.

**Planted faults (4):** the quarter-of-the-cell rule taken out (2); each sheet's own logo not kept (6); text sent before the layout (5); the list not hiding a cell in the block (9).

## 12. Commits, each one compiling
1. `ready_made` and the layout functions with their tests.
2. The tab: picture, lines, moving, removing, the list, sizes, undo in the window; the button and the lost-text line in Sheet settings.
3. Every sheet.
4. Own cells and labels.

Then the app check on the shared app of #19012 and #27222, with section 7 as its list, and the 0.69.2 and 0.70.0 opening check.
The build waits its turn: nothing here goes ahead of #36458, #18875 or #32741.

## 13. For Cam, when there is a picture
The look needs Cam's yes to a finished picture before any of it is coded. Two choices will be in it, with what I'd pick:
- **Own cells with a typed label:** yes; a shop's "Customer" or "Order number" has no other way in.
- **Use on:** This sheet at first, Every sheet one click away.
