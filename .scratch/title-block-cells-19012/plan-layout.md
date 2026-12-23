# Title Block window: the Layout tab (#19012) — whole-feature plan

23 Dec 2026. Plan only, no code. Goes into #19012 as commits after the current ones (head 260ab57a33).
Read for it: #19012's window, `geom/title_block.rs`, `drawing.sheet.set`, templates, #22084's held block, #23141, #37940. Section 4 follows Cam's page (`title-block-editor/index.html`), as the dispatcher described its code; I haven't read the page itself. Pictures of the tab: `title-block-editor/layout-tab/` on this branch.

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

Layout has, top to bottom: the picture with its **Fit / 2x** switch; a line saying what a drag would do; the picked cell's name, **Width**, **Height** and **Remove**; **Extend up / Extend down** and **Move row up / down**; the **Cells to add**; the label warning with **Fit all languages**; **Use on: This sheet / Every sheet**.

The picture shows **what prints**, not the names of the linked values as the Text tab does. In a small cell those names are longer than the values and would be cut, which says nothing about the layout.

### Grabbing: a line or the cell
- A line is grabbed within 4 screen points of it, and never more than a quarter of the shorter side of the cell the pointer is in. At least the middle half of every cell, each way, moves the cell.
- The pointer shows which: a two-way arrow on a line, a hand on a cell. The line or the cell also lights up before the press.
- What was pressed is decided at the press and stays so for the whole drag.
- Both sides of a line grab the same line.
- The picture is never drawn so small that the smallest cell's shorter side is under 24 points. If that doesn't fit, the picture scrolls, and scrolls by itself when a drag is held near its edge. A **Fit / 2x** switch makes it larger.

### Dragging a line
- Steps of 0.5 mm. Within 2.5 screen points of another line of the block it catches on that one, and the text says "In line with another line". A dashed line shows which.
- The cells on both sides change, so no gap or overlap can come.
- Which part of the line moves: an upright one only as far as the cells beside it go, so lines in the rows above and below stay. A level one moves with its whole row.
- It stops where the next cell would get too small: the least the block's own check takes, and never under 5 mm wide. The text says which cell stopped it.
- The block's left and top edges drag too and set its size, up to the room inside the border. Its lower right corner stays in the sheet's corner.

### Dropping a cell: the page's five targets

| Where the pointer is | What happens |
|---|---|
| On the line between two rows, or the block's top or bottom edge | A new row across the whole block |
| The outer 30% of a cell's width, 12 points at most | Left or right of that cell, which gives up the room |
| The upper or lower 32% of a cell | Above or below it, in the same column |
| The middle of a cell, for a cell of the block | The two swap places |
| The middle of a cell, for one from the list | It takes that place, and the other goes back to the list |

They are asked in that order. The target is drawn while dragging, with the new cell's size. A place that can't take the cell is drawn in the error colour with the reason, and a drop there changes nothing.

### Rows
- **Extend up / Extend down** (Cam's yes to the names, 17:59Z): the cell grows into the next row. Tip: "Make this cell taller, into the row above. The cells there move over to make room.", and the same with "below". They move over down to their least width; if they can't, the button is off and says why. On a cell that already has two rows: back to one. In every language the name says that the cell grows, not that something is covered.
- **Move row up / down:** the row changes places with its neighbour. Rows tied together by a cell that covers both move as one.

### Removing a cell
- The Remove button, Delete, or dragging it off the block.
- As in the page: the cell on its left takes the room, or the one on its right if it was first. In a column of stacked cells, the one below or above. A row of one cell goes, and the block gets lower by it. **So rows and columns stay whole.**
- One rare case is left, found by 30,000 random rearrangements: a cell with a longer cell on each of its four sides, like the middle of a pinwheel. No neighbour can take that place and stay a rectangle, so it's left empty and drawn hatched, and a cell can be dropped into it. A template's own block can have such places too.
- A row that comes to lie on the block's thicker outline gets 0.5 mm higher when its letters need it.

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
- **Where:** the five targets of section 4. Its size on paper is in the text under the picture.
- **Size:** the size it has in the built-in block, cut to what the place can give, and never under the least size the block's check takes.
- **What gives way:** the cell it's dropped beside, down to that cell's own least size.
- **No room:** the drop is refused there with the reason. A new row makes the block higher, until the border's room is used up.
- **Without dragging:** a click, or Enter, in the list puts it to the right of the picked cell if every text still fits, else in a new row on top.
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
- `crates/doc/src/drawing/title_block_layout.rs`: pure functions on a `TitleBlock`: `ready_made`, `move_line`, `grab`, `target`, `put`, `move_cell`, `remove`, `cover`, `uncover`, `move_row`, `set_side`. Not in geom, which may only shrink.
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

### 5.8 Labels in all 39 languages
The page lists every label that gets cut and in which languages. The app does the same: "3 labels are cut: Dimensions in and Scale in Finnish, Sheet in Georgian", with the rest behind a click when it's long. **Fit all languages** widens those cells from the neighbour in the row with the most room to spare, and names what still doesn't fit.

- **What it checks:** the built-in labels, by the sheet's own rule (the width of the whole word at the label's height). Labels someone typed have one language. Values aren't checked in other languages.
- **Where it lands:** in #19012, which lands after #22084 and so has its translated labels.
- **What it costs:** the widths don't depend on the layout. Each label is measured once per language, 19 x 39 = 741 short words, when the Layout tab first opens, on another thread, and kept while the app runs. While dragging it's only 741 comparisons a step. The web app has no second thread, so there it measures a few words a frame.
- **To measure before it's called done:** the time for the 741 words, cold and warm, on this PC; the limit is no frame over 16 ms. Finding fonts for Georgian, Hindi and others is likely the slow part, not the measuring.
- **A missing font** (a computer with none for Georgian): that language is named as not checked, never as fine.

### 5.9 Locking a cell's size
Cam: "the ability to lock a cell so other cells can't change its size". Pictures 5 to 8 in `title-block-editor/layout-tab/`.

**The symbol:** the kit's padlock badge, the one locked bodies have in the Browser. There is no "unlocked" padlock in the icon set, so one symbol is used and its strength says the state.

| State | Look |
|---|---|
| At rest | 11 points, 22% strong |
| Pointer on the cell | full dark |
| Pointer on the symbol | 14 points, tip "Lock its size" or "Unlock its size" |
| Pressed | 12.5 points, darker accent |
| Locked | accent blue, always clear |

The badge draws its bow at a fixed size today. One small kit change lets it follow the size it's given; at 14 points it stays the same.

**What a lock does**
- **Its size stays, its place may move.** Nothing done to other cells, the block's size, Extend or Fit all languages changes its width or height. In a row that gives or gets room it slides along, and the unlocked cells give or take.
- **Its own lines don't drag.** The pointer says so, the line turns red while pressed, and the text names the cell: "Finish is locked at 50 × 10 mm. Unlock it to move this line." A row's line belongs to every cell on it, so one locked cell holds its row's height.
- **Width, Height, Extend up and Extend down are off** for it, with the reason.
- **Moving it:** along its row, or to a place that takes it at exactly its size. Swapping only with a cell of the same size. Else the drop is refused with the reason.
- **Dropping one beside it:** the row's unlocked cells give the room. With none, it's refused as for no room. From the list onto a locked cell: refused, as it would put it out.
- **Removing it** is allowed, and takes its lock off.
- **Removing another cell when everything beside it is locked:** the unlocked cells of the row take the room and the locked ones slide. With the whole row locked, the cell below or above takes the place; with those locked too, it stays empty and is drawn hatched.
- **The 0.5 mm a row gets on the thicker outline** (section 4): with a locked cell in that row, the step is refused with the reason.
- The Text tab isn't touched by it. A lock is about size, not text.
- Every sheet: locks hold only for the layout being edited. The other sheets get the finished layout.

**Where it's kept**

| Way | Cost | Result |
|---|---|---|
| **In the open app, per drawing (picked)** | About 15 lines | Stays when the window is closed and opened again. Gone when the drawing is closed |
| In the file | A new top-level field like the one #22084 has for its words, a step in the drawing's format, clearing up when a sheet or cell goes, a parameter so commands can set it, templates, and opening tests with 0.69.2 and 0.70.0. About 150 to 200 lines and an engine build | Stays for good. Locking a cell then changes the drawing and asks to be saved |
| In the block's definition | Nothing works: older releases refuse the whole sheet for an unknown key | Not possible |

I agree with the dispatcher's pick: it's a help while arranging, not a property of the drawing. The file way can come later without undoing anything.

- **Undo in the window** takes a lock back like any other step. Undo of the drawing under the window doesn't touch locks; a lock whose cell is gone goes too.
- **Never printed:** it's drawn by the window over the picture. The sheet's scene never hears of it.

**Where the symbol goes**
- Top right, its middle 11 points in from both sides, so the line's 4 points stay free.
- **Clash:** when the label's or the value's letters reach it, it goes to the first free one of: bottom right, top left, bottom left. This happens in English too: "Dimensions in" fills its cell, as pictures 5 to 8 show.
- **Arabic and Hebrew:** labels start top right, so there it's bottom right first. Asked for each cell by where its letters are, not by the language, so a mixed block is right too.
- **Too small:** where no corner has room outside the cell's middle half, there's no symbol on the cell. A locked one then gets a 2 point accent frame, and the toggle does the locking.
- **The toggle** beside Width and Height does the same for every cell, with the keyboard too (Space or Enter).

**Others:** spreadsheets lock sizes for a whole row, column or sheet, and mostly by protecting the sheet; one program has no such lock at all and people ask for it. A lock per cell, on the cell, wasn't found.

### 5.10 The window's controls against the UI kit
Read: `docs/ui-kit.md`, the gallery and the parts themselves, on main of 23 Dec.

| Control | Now | Best kit part | |
|---|---|---|---|
| Window, title, OK, Cancel, Apply | `Window` | `Window` | Keep |
| Text and Layout | `segmented` in pictures 1 to 3 | `PageSwitch`: pages of one window, read out as tabs. The Parameters window has it | **Change** |
| Fit and 2x | `segmented` | `segmented` | Keep |
| Width and Height | hand-drawn fields in pictures 1 to 3 | two `number_field`s, each with its own word before it. `number_pair_preserving` has one word for both, so the reader has to guess which is which | **Change** |
| Lock beside them | new | `painted_button` with the padlock badge, `SmallSelected` while on. `icon_toggle_at` wants an icon from the set, which has no padlock | New |
| Lock on the cell | new | `bare_icon_button_at` is nearest (brightens, no box), but it's 22 points and wants an icon from the set | **Hand-made**, with the kit's badge |
| Remove, Extend, Move row | `button` | `button` with `Button::Enabled` for the ones that can be off | Keep |
| Cells to add: heading | text | `section_heading` | **Change** |
| Cells to add: list | hand-drawn in pictures 1 to 3 | the tile of Preferences › Navigation (`navigation_tile`), with the kit's dotted drag mark (`panel_grip`) in place of its icon, and grey words after the name | **Change**, one small kit change |
| Text under the picture | `Text::Note` | `Text::Note`; `status_line` in the warning tone for a refusal | **Change** |
| Label warning | a symbol and text in picture 1 | `status_line`, warning tone, with the set's `status_warning` icon before it: colour alone isn't enough. It wraps, so long lists of languages fit | **Change** |
| Use on | `segmented` in a `row` | the same | Keep |
| Edit title block (Sheet settings) | `button` | `button`, as Edit border margins above it | Keep |
| The block's picture | drawn by the window | none: paper has no kit part. Colours come from the theme | **Hand-made** |
| Cells of the picture | clicks worked out from the picture | none, but each cell should be its own named, pickable thing for screen readers. Today they hear nothing | **Change**, both tabs |
| Bold, italic, underline and the other text tools | **hand-made** (`format_row::tool_with`) | `painted_button` with the same drawings: it brings the kit's hover, pressed, focus and off looks. The icon set has none of these icons, and `text_emphasis` has only bold and italic | **Change** |
| Lines between the tools | hand-made | none in the kit for an upright line in a row | Hand-made, keep |
| Frame round the tools | plain egui frame in theme colours | none that fits: the kit's cards have a heading | Hand-made, keep |
| Text colour | `mixed_color_field` | the same | Keep |
| Text height, line spacing | `ValueCombo` | the same | Keep |
| Design Info search | `DesignInfo` | the same | Keep |
| The text itself | plain egui text box with our styles | none: `token_text_area` has linked values but no styles | Hand-made, **with one fault:** every kit text box has a right-click menu with Cut, Copy, Paste and Select All, and this one hasn't. The kit keeps that menu to itself; let it take a styled box, for the Note window (#27222) too |
| Logo, Use its own content, For the whole drawing | `button`, small | the same | Keep |
| Notes, errors | `Text::Note`, `Text::Report` | the same | Keep |

The kit changes are small: the badge's size, the tile's words, and the text box's menu. `painted_button` isn't on main yet: it's in #27222, which lands before #19012. If the text tools don't fit a language's row, the row gets a second line; the buttons keep their size.

**The Cells to add list** (Cam, 17:57Z: "Why is there a T on the cells to add, where has their dragging mark gone?")
- Each cell has the dotted drag mark on its left, the one the panels' and the Browser's headers have (`panel_grip`). No T and no link icon.
- A cell that fills in by itself says from where in small grey words: "from the model", "from the drawing", "from the sheet", "from the revision table". A cell for one's own text says nothing.
- The + is for a click. New cell has the + and no drag mark, as it isn't dragged.
- **In the kit:** `navigation_tile` has one user, the navigation bar's page in Preferences, and one gallery picture. It stays as it is, to the pixel. A second function beside it draws the same tile with a drag mark and grey words; the two share their painting. The gallery gets a picture of it.
- **Long names:** checked with the German and the Finnish names. The tiles wrap, and the window fits 1280 x 720 with these five. With nine German tiles it would be a few points too high, so the list shows three rows at most and scrolls by itself. OK stays in sight.

**What the kit's parts had lost.** Each of the changes compared once more, pictures 1 to 3 against 5 to 8 as they first were:

| Change | Lost or less clear | Now |
|---|---|---|
| Cells to add: list | The drag mark, and where a value comes from | Both back |
| Width and Height | The two words. Nothing said which was which | Back |
| Text under the picture | "Drop a cell on another to swap them" | Back |
| Cells to add: heading | The line that says how: drag it in, or click | Back |
| Label warning | The warning symbol: only the colour was left | Back, with the set's own icon |
| Use on (not one of the changes) | The block's size and the sheet's room | Back |
| Text and Layout | Nothing lost. The chosen page is grey, not blue, so it stands out a little less. It's how the Parameters window looks | As the kit has it |
| Text tools (Text tab) | Nothing lost by the code: same tips, same lit state. The gaps are 1 point instead of 2. No picture yet, so not seen | To be looked at in the first build |

**Where it lands:** the Layout tab is made of these from the start. The Text tab's tools and the right-click menu are written, the menu in #27222 for the Note window first; neither has been compiled yet. The cells for screen readers come with the tab. The Note window's format bar has the kit's buttons already.

### 5.11 Looking at the block in another language
Cam, 17:58Z: "Next to the fit all languages button can we have a drop down to scroll through the languages to see what they look like and check them, this is only a check and doesn't change the Solidcraft setting". Pictures 9 (list open) and 10 (Arabic).

- **The list:** `dropdown_icons`, beside Fit all languages, starting on the drawing's own language. Every language by its own name, in the order Drawing Settings has them. One with a cut label has the set's warning icon before its name.
- **Picking one** draws the window's picture as that language prints: the labels, the built-in tolerances note, and words at their start side, which is the right in Arabic and Hebrew. The cells whose label is cut get a frame in the warning colour. What someone typed stays as typed.
- **Document type** changes too: "Part drawing" and "Assembly" from the built-in templates are translated words on #22084 already. Typed over, they stay as typed.
- **Small words by the tabs:** "Preview: Suomi. The drawing stays in English (US)." and under it "Text you typed is not translated." (Cam, 18:51Z). What follows the language and what doesn't: `words-in-cells.md` beside this plan.
- **English is called English (US)** in every language list, beside English (UK) (Cam, 18:51Z). That is #22084's.
- **Going through them:** with the closed list focused, Up and Down go to the next language. The kit's lists don't do that by themselves, so the window does it. The mouse wheel over a closed list does nothing in the kit, and stays so: it would change the language by accident while the window is scrolled.
- **A preview only.** It lives in the window and nowhere else. No command, no undo step, Apply stays as it was, and the drawing's language, the saved block and SolidCraft's own language are untouched. Closing the window, OK and Apply keep the drawing's language, and the window opens on it.
- **Working while previewing:** moving, resizing, adding and locking go on as usual and show at once in that language. The Text tab always shows the drawing's own.
- **Speed:** one pick lays out one language's 16 to 19 cells, the same work as one step of a drag, plus finding a font the first time a script is shown. Measured with the rest: under 16 ms warm; the first time for each script is reported by itself. While a font is still being looked for, the last picture stays.
- **Landing order** (dispatcher, 23 Dec): #27222 and #22084 first, then #19012, which takes both in. So the list, the warning row and Fit all languages are in #19012 from the start. Should #19012 land first after all, they aren't there at all, rather than greyed out, as the paper's labels exist in English only.

### 5.12 Text that is too long for its cell
Cam, 19:35Z: "Yes, no "…" on the title block, always go to 2 rows and drop font size. just make the block go red with a warning if it's too long. And a warning prompt when the user tries to export while any cell is like this". Pictures 11 (sheet), 12 (window) and 13 (prompt).

**The rule itself is written, in #22084:** every text of the block is whole, in the largest letters that fit on one row or two, 1.8 mm at the least. What doesn't fit even then is "too long": it gets smaller until it does, and `drawing.inspect` and Check Drawing say so. Drawings saved before print as they did.

**On the sheet and in the window's picture**
- The cell has a red fill and frame in the kit's error colour, and a warning triangle in its label's row. So it's never colour alone.
- **The sign covers no letters:** it's as high as the label's row and stands at its right end, or its left end in Arabic and Hebrew. A label that fills its row: the sign stands on the cell's upper line. Zoomed out so far that the cell is under 16 points high, the sign stands above the block's corner instead, once for all of them.
- **Tooltip:** "Too long for this cell. Shorten the text or make the cell bigger." Under it, as today, "Click to edit the title block". A click opens the window on that cell.
- In the window a line says the same with the cell's name, on both tabs. In the Layout tab that line takes the place of the warning about languages while there is one of these.
- **Sign and padlock together** (Layout tab): both stand in the label's row, the padlock at its end as on the other cells, the sign beside it, towards the label. Mirrored in Arabic and Hebrew. The label itself is never shortened for them, as the picture shows what prints.
- **Too little room for both beside the label:** the sign stays and the padlock gives way, but it's back while the pointer is on the cell, over the sign. Under 44 points wide neither the padlock nor the sign is on the cell: the red frame stays, the sign stands above the block's corner, and the lock button beside Height always works.
- **A drawing saved before** has its text cut with "...", and it's red as well. Its tooltip says: "This text is cut. Shorten it, make the cell bigger, or set the drawing's language again to print it whole."
- **On screen only.** It's drawn by the page over the sheet, as the selection is, and never put in the sheet's scene. So no export or print can have it. A test compares every format with and without.

**The prompt before an export or a print**
- **Today nothing asks.** Export opens the save window at once, and Print the PDF. Afterwards the status line says how many objects are outside the sheet. So there is no prompt to join; that line stays as it is.
- **Where it comes:** after the click on Export or Print and before the save window: one sheet, all sheets and picked sheets as PDF, SVG, PNG and DXF, and Print from the ribbon, the File menu and Ctrl+P. One check in front of these three ways out.
- **What it names:** only the sheets that are exported, each with its cells. More than six lines scroll.
- **Go back** (Enter, Esc, the cross) changes nothing, and the Export panel is as it was. **Export anyway** goes on, and says **Print anyway** for a print. It asks each time: there's no "don't ask again", as this is what Cam wants it for.
- **Never from a command or a script:** `drawing.export` and `drawing.print` open nothing. Their reply gets `too_long: [{sheet, cell}]`, beside `outside_sheet`.

**The kit's parts:** `Confirm` with its warning tone, as "Save changes?" has; `status_line` in the error tone; the set's `status_warning` icon; the page's own tooltip. Nothing new in the kit.

**Speed**
- Which cells are too long comes out of laying out the block's text, which already happens only when the text, the layout, the language or the model changes. Kept with the sheet, nothing is worked out in a frame.
- The prompt lays out the block of each sheet it exports, once, at the click. To be measured with 20 sheets; limit 50 ms, else it's done beside the window.

**Words:** eight, in the nine languages of the window's other words, looked at in en-US, en-GB, ja, zh, ar, hi and de, the prompt's buttons in German and the sign's place in Arabic first. No native check.

**Tests**
1. A text made longer letter by letter: the cell is red from exactly where the drawing says "too long", and no longer once it's shortened or the cell is made larger. Undo too.
2. SVG, PDF, PNG and DXF of a sheet with a red cell are the same to the byte with the window open or closed, and hold nothing red.
3. The sign covers no letters, in English, German, Finnish, Arabic and Hebrew, with the built-in blocks.
4. Each way out asks once: Go back writes nothing and opens no save window, Export anyway writes. With nothing too long, none asks.
5. Commands and scripts never ask, and their reply names the cells.
6. A drawing saved before, with a cut text, asks too: it's cut there, and the prompt says so ("cut" in place of "in letters too small").

**Size:** about 200 lines and 40 of words. In #19012, after the tab. The reply's `too_long` alone is about 20 lines and could go in #22084; my pick is to keep it with the prompt.

## 6. Speed
- Pressing, following and drawing a drag uses only the draft: no command, no copy of the design, no redraw of the sheet. The sheet is drawn once, after OK.
- The layout is worked out again only when the pointer reaches another 0.5 mm step. The furthest allowed step is found by halving, about 11 checks of at most 64 cells.
- The block's text is laid out again at most once per step. **Measure this first**, on the 19 cells and on 64 cells with long text. Over 2 ms: text stays as it was during the drag, with the new frames drawn over it, and is laid out at the release.
- Limit: 60 frames a second while dragging in the largest shipped sample's drawing, and no longer than without the window open. Report the median and the longest frame of 200 steps.

## 7. Whole job
Open the window on a block → Layout → drag a line each way, to its stop, and the outer edges → move by swap, beside, into an empty place → remove, put back → add by drag to each of the five targets, by click, by Enter → cover a row and back, move a row → type sizes → make an own cell → edit its text on the Text tab → undo and redo in the window → Apply → OK → undo and redo in the drawing → every sheet → save, close, open → print, PDF, SVG, DXF → save as template → new drawing from it → apply it to an older drawing.

**Also:** a sheet without a block (no window, as today); a block with no cells (the list only); a block with 64 cells (the list is off, with the reason); a linked design's drawing; a read-only drawing; two app windows; the design changed under the window.

**An own cell:** last entry in the list, "New cell": its label is typed, its text is typed on the Text tab. Any cell's label can be changed. A changed built-in label no longer follows the language, and the tab says so.

**Left out, on purpose:** line widths, letter heights and colours per cell; a block anywhere but the lower right corner; cells that aren't rectangles. None is needed to rearrange the block, and the command takes the first of them today.

## 8. Common sense
- Nobody loses typed text without it being named first and one Undo bringing it back.
- What is seen while dragging is what prints: the picture is drawn by the sheet's own code. Only the locks lie on top of it.
- Nothing changes until OK or Apply. A drawing whose block isn't touched stays the same to the byte.
- Changes a default: no.

## 9. Respect
- #37940 (another contributor's, open) anchors tables to the block. It shares no source file with this but `drawing_sheet_page_tests.rs`; its behaviour stays theirs. If it lands first, add one test: a table on the block follows a taller block.
- #21171's blocks are our own; its cells show up under "other" through the rule in 5.2.
- The PR text says that ISO 7200 calls some cells mandatory, and that the window doesn't stop anyone removing one.

## 10. Languages
- About 50 new texts, in en-US, en-GB, ja, zh, ar, hi, de and the other locales by the usual lists.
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
9. No sequence of the tab's own steps leaves an empty place in a built-in block, except where no neighbour fits it.
10. The list and the block together always hold each ready-made cell exactly once.
11. A drag of 200 steps sends no command and draws the sheet no time.
12. Sheet settings: the button opens the Layout tab; standard brings back the built-in block, and the cells that lose text are named.
13. On #22084: a cell removed and put back changes its label with the drawing's language; the label check finds the one cut label of the 170 x 45 layout (Dimensions in, Finnish) and no others.

14. **Lock:** over random steps every locked cell keeps its width and height to the last bit, wherever it goes. Undo in the window brings the lock back or takes it off.
15. **Lock:** a drag of its line, a drop beside it with no unlocked cell in the row, a swap with another size, and Extend each leave the block as it was and name the cell.
16. **Lock:** the sheet's scene, PDF, SVG, DXF and the saved file are the same to the byte with and without locks.
17. The symbol covers no letter: every cell of the built-in blocks in English, Finnish, Georgian, Arabic and Hebrew, at Fit and 2x.
18. **Preview:** picking each of the 39 languages, with a move and a lock between, leaves the drawing the same to the byte, its undo history as long as it was, and Apply off when nothing else was edited. The picture is the one the sheet draws when its language is really set to that one.

**Planted faults (4):** the quarter-of-the-cell rule taken out (2); each sheet's own logo not kept (6); text sent before the layout (5); the list not hiding a cell in the block (10).

## 12. Commits, each one compiling
1. `ready_made` and the layout functions with their tests. This one doesn't depend on the look, so it's written first.
2. The lock in the layout functions: which cells may not change, and which one said no. No look in it.
3. The tab: picture, lines, moving, removing, the list, sizes, undo in the window; the button and the lost-text line in Sheet settings.
4. Every sheet.
5. Own cells and labels.
6. The Text tab's tools as kit buttons (written).
7. Once #22084 is on main and merged in: the label check in all languages, Fit all languages, and the language list with its preview.

Then the app check on the shared app of #19012 and #27222, with section 7 as its list, and the 0.69.2 and 0.70.0 opening check.
The build waits its turn: nothing here goes ahead of #36458, #18875 or #32741.

## 13. For Cam
The look needs Cam's yes to the pictures before any of it is coded. Two choices are in them, with what I'd pick:
- **Own cells with a typed label:** yes; a shop's "Customer" or "Order number" has no other way in.
- **Use on:** This sheet at first, Every sheet one click away.
- **Locks** stay while the drawing is open, and aren't saved in the file.

Pictures 1 to 4 are the first round. 5 to 8 have the lock and the kit's own parts; where they differ, 5 to 13 count.
