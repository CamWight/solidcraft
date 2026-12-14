# #30733: the dimension drag (14 Dec, light lane, no cargo, no app run)

A contributor reports that dragging dimensions on a sheet is still very slow. This note traces the dimension drag at
head 7a19bfdc05, says what #30733's commits change for it, and gives the x12 runs that time it. Line numbers are at
7a19bfdc05 (read in `.scratch/table-lag-30731-light`, which is clean at that head).

Short answer: a drag with a dimension in it never takes #30733's preview path. `begin_sheet_drag` sends it to the
old per-frame drag on purpose. So every frame of a dimension drag still runs a real `drawing.object.move`. The next
frame then reads the scene again, lays the dimension out again, assembles the whole sheet, rebuilds `Marks` and
tessellates the whole visible sheet again. #30733's kept ink, picture and kept highlight all live in one `Marks`,
and that `Marks` is replaced every frame, so none of them can help. Only 610fc71a92 (the cheaper commit compare)
cuts per-frame work. What is left is a small, separate cause: the dimension needs a preview of its own. The engine
already has all the parts of that preview. See "The fix" below.

## 1. The path, end to end

### Frame N: the drag starts (pointer pressed on the dimension, moved past egui's drag threshold)

- `drawing_sheet_page::show` (drawing_sheet_page.rs:656-1022). The scene is read first (`scene_for_frame`, 676; see
  frame N+1). Then `view_tools::owns_drag` (712) decides that the sheet's tools take the drag, not navigation.
- `view_tools::owns_drag` (view_tools.rs:93-126) is one boolean chain. Its order is: the nav mode, nine
  `placing_*` reads, the view drag, the region drag, `detail_region::owns(...)` (117), `dragging_dimension()` (118),
  and then the press hit tests: `origin`, `selected_origin` and `balloon_tip_origin`, then `placed_origin` (200-208,
  `drawing_scene::hit` over the sheet's objects). `detail_region::owns` is evaluated before `dragging_dimension()`, so
  it runs on every frame of the drag too.
- `Canvas::show` (view_tools.rs:342-486), placed branch (403-414). `placed_origin` finds the dimension. With the
  Dimension tool in hand, `over_text` (213-232) must also find the press on its text. The dimension is selected (412),
  and then `begin_sheet_drag(app, drawing, [(Dragged::Drawing(id), 0)], pointer)` runs (414).
- `begin_sheet_drag` (view_tools.rs:157-171). This is where the dimension leaves #30733's path:
  `items.iter().any(|item| drawing.dimension(id).is_some())` sends it to `dim_view::begin_group_drag`, not
  `begin_preview_drag`. The doc comment says why: "the engine can't yet lay out one dimension at a new place for a
  preview. When it can, this branch goes." A selection that holds a dimension goes this way too, with every table,
  note or balloon in it.
- `dim_view::begin_group_drag` -> `begin` (dim_view.rs:1710-1727). `DRAG` = `Drag { items, depth: undo.len(), press,
  moved: 0, preview: false, .. }`.
- Later in the same `Canvas::show`: `dragging_dimension()` (449, dim_view.rs `dragged`, 1735) is true, so
  `dim_view::drag_to(app, at.paper(pointer))` runs (457). `preview_placed` (462) is never reached: `dim_view::preview()`
  (1840-1842) filters on `drag.preview`.

### Every frame the pointer moves: `dim_view::drag_to` (dim_view.rs:1741-1797)

- `drag.preview` is false, so the early return (1744-1755) is skipped.
- `Dragged::Drawing(id)` is pushed to `objects` (1774). `step = by - drag.moved` (1784).
- **A real command, every frame**: `app.session.execute("drawing.object.move", {objects, labels, by_mm: step})`
  (1785-1787). This is not a dry run or a preview: it edits the design and pushes an undo step.
- `app.session.undo.truncate(drag.depth + 1)` (1796) keeps one undo step for the whole drag.
- A resting frame (`step == 0`) runs no command.

`drawing.object.move` on a dimension (cmd/drawing_object.rs:63-213):
- `(**s.drawing(MOVE)?).clone()` twice (76-77) and `d.clone()` (108). These copy the whole `Drawing` record.
- The dimension branch (115-129) calls `drawing_dimension::text_moved(s, &staged, id, way, MOVE)`
  (cmd/drawing_dimension.rs:984-994), which does this:
  - `ViewSessions::new(s).read_on(.., Document::resolve_dimensions)`: **read 1** of what the dimension measures, from
    the model;
  - `alone_on_sheet` (1155-1179): `drawing_view::view_on_sheet` (drawing_view.rs:1300-1320: the view's `on_sheet` box
    and frame, measured from the shown set), then `paper_group` (drawing_dimension_paper.rs:280-334: anchor points,
    `pieces` 462-513 with the text set in the drawing's fonts, the layout, the arrows), then `alone_scene` (1185-1193:
    the group moved, then `Scene::validate`). This is **layout 1**, done only to find where the text's centre is now;
  - `drag_on_sheet` (762-797): **read 2** (`resolve_dimensions` again), `view_on_sheet` again, then
    `drawing_dimension_paper::dragged` (560-637: the text set again, then the offset and text place for the new point).
- `place_text` (997-1002) into the copied drawing, then `s.edit_drawing(MOVE, ..)` (205-210). That is the journal,
  the undo push, and the design compare that 610fc71a92 made cheaper. The `Document` copy (`Arc::make_mut`) stays
  (review.md follow-up 2).

### Frame N+1 (and every later moving frame, since each one also moves): the sheet catches up

`scene_for_frame` (drawing_sheet_page.rs:647-652) is `extract`, then `drawing_jobs::tick`, then `extract`:
- **extract, first call** (engine drawing_scene.rs:4341-4535). `last.reads(..)` (4358; `Assembled::reads` 3970-3976)
  is false because the drawing `Arc` changed. So the sheet's text is read and set again (4368-4380): `cell_texts`,
  `block_text` (the title block), `sheet_texts` (the sheet's notes), `view_labels` and `sheet_tables` (each table laid
  out again). `catch_up`, the sketch and fill checks follow, then `stale_dimensions` (4398; `Cache::dimensions_where`
  4245-4276). The moved record no longer `is` its cache entry, so the dimension is out of date. The inputs still name
  the old dimension serial, so the reuse arm (4404-4438) hands back the old scene. Generation unchanged.
- **drawing_jobs::tick** (drawing_jobs.rs:42-77). `drawing_scene::begin` (5002-5013) returns `None` for
  `Next::Dimensions`, so `drawing_scene::step` runs on the window thread (61; `step_within` 4641-4668) and calls
  `step_dimensions` (5145-5163). That calls `draw_dimensions` (2111-2204): **read 3** (`read_with` ..
  `resolve_dimensions`, 2124), then **layout 2**, `paper_group` (2136). `keep_dimensions` bumps the cache serial.
- **extract, second call**. The serial moved, so the inputs differ and the **whole sheet is assembled again**
  (4439-4486):
  - `assemble` (3150-3281): every view's group goes through `Assembly::add` -> `admit` (2737-2761), which copies the
    group, moved to its centre (`moved`), and then runs `Scene::validate` on it;
  - `add_dimensions` (2766-...), `provider_marks` (4449: centre marks and lines against the frames), labels, tables,
    sheet notes, fills, sketches and symbols;
  - `assembly.finish()`, then a **new generation** (4470);
  - `sheet_pictures` (4487).
- **Marks rebuilt** (drawing_sheet_page.rs:743-745). The generation changed, so `Marks::for_sheet` -> `Marks::build`
  (1542-1573) -> `mark_groups` (2360-2382) runs. That is `scene.prepare()` on the whole scene, then a deep `==` of
  every group against the old scene. Main's b63e80a0f8 (5 Dec, "reuse unchanged sheet marks during a dimension drag")
  reuses each unchanged group, so only the moved dimension's group is flattened again (`mark_group` 2384-2448, its
  glyphs filled). **The new `Marks` starts with empty `ink`, `dragged`, `lit` and `lit_before`** (1551-1554).
- **The still sheet tessellated again** (758-760). In `Marks::paint` (1588-1594), `paint_kept` (1608-1646) finds no
  kept ink. So it makes `ink_runs` for every mark (1738-1764) and tessellates every run that shows (`made_runs`
  1652-1691). In a table drag this cost is paid once; in a dimension drag it is paid on every frame.
- With the Dimension tool in hand, the annotation hit (817-822) calls `view_tools::over_text`, whose text-box cache is
  keyed on `app.session.revision` (view_tools.rs:215). The revision moves every frame, so
  **`drawing.dimension.inspect` runs every frame** too (one more read and layout).
- The hover hit (899, `drawing_scene::hit`) is O(objects) and cheap.
- **The highlight** (962-971). The dimension is selected, so `paint_lit` (1809-1837) strokes it into the new
  `Marks::lit`. It is small: one dimension's lines and glyphs.
- egui then tessellates the frame's shapes (the E line's `tess`). The sheet's meshes are already tessellated, so this
  is a copy of their vertices.

### Release

`Canvas::show` (459-460) calls `dim_view::drag_finish` (1859-1864). For a drag that isn't a preview, this only ends
the drag: the last move already ran. There is no Esc for this drag: `drag_cancel` is reached only when `preview()`
is `Some` (450).

## 2. Against the table drag that #30733 fixes

| per moving frame | table, note, balloon (preview drag) | dimension (per-frame drag) |
|---|---|---|
| command | none (one `drawing.object.move` on a rest or release) | `drawing.object.move`: 3 `Drawing` copies, 2 reads, 2 view places, 1 layout and 1 drag layout, the edit and the undo push |
| scene | reused (`extract` returns `last.answer`) | read again: sheet text set again; the dimension read a 3rd time and laid out a 2nd time; whole sheet assembled; new generation |
| `Marks` | kept | rebuilt: prepare, compare every group, the moved group flattened |
| still sheet's ink | kept meshes moved by whole pixels (fe4610b348) | tessellated again, every visible run |
| what moves | one picture, 4 corners (1264542776) | the real dimension, in the new scene |
| highlight | kept shapes (f8bfe7c90b), kept across hovers (7a19bfdc05) | stroked again into a new `Marks::lit` (small) |
| Dimension tool in hand | text box kept for the revision | `drawing.dimension.inspect` every frame |

## 3. What #30733 fixes for a dimension drag

- **610fc71a92** (a drawing edit proves it changed only drawings without copying the design): it does help. Each
  per-frame `drawing.object.move` commits through `edit_drawing`, and x5 measured that stage at 6.72 -> 1.81 ms
  (`render_only_change`) and 1.79 -> 0.02 ms (the token compare). That saves **about 6.7 ms a moving frame**.
- **fe4610b348** (kept runs culled to the screen, shared fill corners): it helps in part. Each frame's fresh
  tessellation now covers only the runs on screen, which saves a lot at 100 % and little at the fit. The shared fill
  corners mean fewer vertices for egui to copy. The keeping itself never helps, because `Marks` is new every frame.
- **1264542776** (texture), **93e3e03748** (kept drag meshes), **d09826543c / 02bc860f94 / 78154b93b3** (the
  placed preview, its rest and Esc): no help. A dimension drag never reaches `begin_preview_drag` or
  `paint_dragged`.
- **f8bfe7c90b, 7a19bfdc05** (kept highlight): no help. `Marks::lit` and `lit_before` are fields of the `Marks`
  rebuilt every frame. They cost nothing either: the dimension's highlight is small.
- The `DesignReads` memo (927d7f0fa9, review.md's first section) is **not** at this head
  (`crates/engine/src/design_reads.rs` doesn't exist), so a title block that weighs parts reads them again on every
  moving frame.

## 4. What is left, per moving frame (estimates by reading, named as guesses; x12's laps measure each)

SELENE at the fit, first; at 100 % second where it differs.

| stage (new lap) | what | guess |
|---|---|---|
| `dd_move_cmd` (`eng_text_read`, `eng_text_alone`, `eng_text_drag`, `eng_edit_drawing`) | the move command: `run`'s `Document` copy (x5: 5.5 ms), the compare (1.8 ms after 610fc71a92), 2 reads, 2 view places, 2 layouts | 9-17 ms |
| `sc_extract_first` (`eng_sheet_text`) | title block, sheet notes, labels and tables read and set again | 1-5 ms; plus 5-30 ms if a table is on the sheet |
| `sc_jobs_tick` (`eng_dim_redraw`) | read 3 and layout 2 of the dimension | 1-5 ms |
| `sc_extract_second` (`eng_assemble`) | every view's group copied and validated, centre marks, finish | 5-25 ms |
| `marks_build` | `prepare`, compare every group, the moved group flattened | 5-30 ms |
| `sheet_paint` (with `ink_fresh` = 1) | the still sheet tessellated again. x11b measured this cost on a release frame (held phase, `sheet_paint` max): 68 ms at the fit, 25 ms at 100 % | 25-70 ms |
| `sheet_lit` | the dimension's highlight stroked into the new `Marks` | under 1 ms |
| `owns_drag` | `detail_region::owns` before `dragging_dimension()`, then the press hit tests | under 0.5 ms |
| E `tess` | egui copies the sheet's ready meshes (about 800k vertices at the fit) | 2-5 ms |

Guessed total: **about 90-170 ms a moving frame at the fit, about 45-100 ms at 100 %**. For comparison, the table
drag is now 24.2 ms (x11b), most of it the highlight. Probe 8 (main) should be the same, plus about 6.7 ms
(610fc71a92 isn't in it). A resting frame is cheap again after the first one (no move, so no new scene). So the lag
shows only while the pointer moves, which matches the report. Worst case: a selection with a dimension and a table
drags the table this way too, and the table is laid out again on every frame.

## 5. Small or large: small, a separate cause, one slice

The whole remaining cost has one cause: the design is changed on every frame. The preview drag already removes that
for every other placed object. The engine already lays a dimension out at a pointer point without changing the
design. The Dimension tool's placement preview does exactly that (`preview_scene`, cmd/drawing_dimension.rs:1199-1211,
used at drawing_workspace/dimension.rs:378-384 and painted at 497-508 with a re-layout only past `RELAYOUT_PX`). A
moved dimension needs only the existing-record version of it. So the comment in `begin_sheet_drag` ("when it can,
this branch goes") can now be acted on. Nothing large stands in the way: no new GPU path, no format change, no
shared-list rewrite.

### Slice D: a dimension drags as a placed preview (#30733 follow-up; one commit in the PR, after Cam's yes to the look)

**Functions to change.**
1. Engine, `cmd/drawing_dimension.rs`: split `text_moved` (984-994) so that the read (`Resolved`) and the view's place
   (`ViewOnSheet`) are passed in. Both `text_moved` and a new
   `pub fn drag_preview_scene(s: &Session, id: u64, by: Vec2) -> Result<Scene>` call the split part. The new function
   reads once and places the view once, takes the `(offset, text)` the move would save, applies it to a clone of
   that one `Dimension` record (not the drawing), and returns
   `alone_on_sheet(..).scene`. Export it as `cmd::drawing_dimension_drag_preview`, beside `drawing_dimension_preview`
   (cmd/mod.rs:140). One rule in one place: the preview and the move share the code that turns a drag into a text
   place, so the ghost is what the release saves.
2. UI, `view_tools::begin_sheet_drag` (157-171): delete the dimension branch and its doc paragraph. Every sheet drag
   takes `begin_preview_drag`.
3. UI, `Canvas::preview_placed` (514-550):
   - give `paint_dragged` only the owners that aren't dimensions (a dimension's lines route again; a rigid ghost would
     be wrong);
   - for each dimension, paint a kept preview: `State` holds `(id, way, Option<Marks>)` per dimension, laid out again
     only when `way` moved more than `RELAYOUT_PX` on screen, and painted with `OnScreen::paint_preview(painter,
     marks, Vec2::ZERO, accent)`. This is the pattern of drawing_workspace/dimension.rs:497-508. A refused place
     keeps the last good preview, as a refused per-frame move kept the last place.
4. Nothing in `dim_view`. The release (`drag_finish` -> `move_sheet_items`), the rest commit (`PAUSE`) and Esc
   (`drag_cancel`) already serve preview drags, and `drawing.object.move` already moves a dimension's text.

What it fixes: no command, scene read, assembly, `Marks` rebuild or re-tessellation while the pointer moves. #30733's
kept ink, kept highlight and texture all apply again. The Dimension tool's per-frame inspect also goes, because the
revision holds still. **Expected after (a guess): about 1-5 ms of layout per moving frame on top of the table
drag's frame.** Reading and placing the view once at the drag's start would cut that to the layout alone; measure
first.

**Tests first** (red before the change):
- engine `drawing_dimension_tests.rs`: `a_dragged_dimensions_preview_is_its_scene_after_the_move`.
  `drag_preview_scene(s, id, by)` must equal, byte for byte, the dimension's alone scene after
  `drawing.object.move` by `by` (the `drawing_jobs` test compares scenes this way). The session must be unchanged
  (document JSON, undo length, revision).
- ui-egui `drawing_sheet_page_tests.rs`, after `a_placed_drag_moves_nothing_until_release_then_moves_once`:
  - `a_dimension_drag_moves_nothing_until_release_then_moves_once`: the revision, the undo length and the scene
    generation hold while the pointer moves. On release the text is at the pointer, in one undo step;
  - `a_dimension_drags_preview_is_the_dimension_where_it_lands`: the preview's group equals the group drawn after
    the release, as `a_dimension_previews_exactly_as_it_is_placed` (3555) checks the placement;
  - `a_dimension_drag_lays_its_preview_out_only_when_the_pointer_moves`: a `cfg(test)` counter, with no layout on
    held frames.
- These must still pass, unedited: `a_drawing_dimensions_text_drags_like_a_sketch_dimensions` (3100),
  `a_placed_dimension_drags_while_the_dimension_tool_is_in_hand` (2917), `every_placed_annotation_drags_like_a_note`,
  `a_selection_drags_together_in_one_undo_step`, `esc_during_a_placed_drag_moves_nothing` and
  `dragging_a_dimension_does_not_retessellate_unchanged_sheet_fills` (7170). In the last one, the assertion "the
  moving dimension's fills are tessellated" would then count the preview's fills (`Marks::of` -> `fill`, 2538-2544),
  so by reading it holds. **If it doesn't, STOP for Cam (no test edits on main).**

**Faults.**
- D1: keep the dimension branch in `begin_sheet_drag`. This must fail "moves nothing until release".
- D2: lay out on every frame (drop the `RELAYOUT_PX` gate). This must fail "lays out only when the pointer moves".
- D3: `by` ignored (`Vec2::ZERO`) in the preview. This must fail "preview is the dimension where it lands".
- D4: `paint_dragged` still given the dimension owner. This must fail the same test (extra shapes).
- Spare: `drag_preview_scene` without the new text place. This must fail the engine test.

**The look (Cam's call, `show-visual-choices`).** Today a dragged dimension moves itself, live. After the slice, its
accent preview follows the pointer and its own lines stay until the release (or a rest). This is what every other
placed object has done since #30731. Real-app shots of before and after go to Cam before the slice is built into the
PR.

**Others nearby.** `dim_view.rs` has 13 open PRs (review.md: #29997 is large, plus #28841 and #25639). The slice
doesn't touch `dim_view`. `view_tools.rs`: #29987 (ours), #22006 (ours) and #21448.

### Way 2 (the dispatcher's): the dimension itself moves live, alone, on the kept sheet

In Way 2 the dimension still moves live, as it does today. But each frame lays out only that one dimension. The rest
of the sheet keeps its ink, as a table drag keeps it. One `drawing.object.move` is committed on release (or at a
rest). Slice D above is "Way 1".

**Per-frame layout: can it run alone, and which layer owns it?** Yes, without the command. The engine (L4) owns it:
`drawing_dimension_paper::paper_group` (drawing_dimension_paper.rs:280-334, `pub`) and `dragged` (560-637,
`pub(crate)`). They need two inputs:
- the dimension's reading from the model (`Document::resolve_dimensions` through `ViewSessions::read_on`);
- its view's frame on the sheet (`drawing_view::view_on_sheet`, drawing_view.rs:1300, `pub(crate)`).
The UI (L5) can't make either input, so the per-frame call is one `pub` engine function. It is the same function
Way 1 needs: `drag_preview_scene(s, id, by) -> Scene`, beside `preview_scene` (cmd/drawing_dimension.rs:1199-1211),
which is the precedent for a non-command engine entry point the UI calls each frame
(drawing_workspace/dimension.rs:380). The engine part is identical in both ways. Only the painting differs. (The
dimension layout maths lives in the engine today; neither way moves it.)

**How the kept ink leaves the dragged dimension out.**
- `InkKey` (drawing_sheet_page.rs:1351-1358) gains `except: Vec<u64>`. `InkKey::new` (1363) takes it, and
  `looks_like` (1376-1379) has to place it: its destructure has no `..`, so the build says so.
- `paint_kept` (1608) gains an `except` parameter, and `ink_runs` (1738) skips groups whose owner is in it. The
  `paint_some` fallback (1883, used when a group holds a sheet picture) skips them too.
- New `Marks::paint_except(.., except)`. `Marks::paint` (1588) keeps its signature and calls it with `&[]`. That
  matters: 9 tests call `marks.paint(..)` directly (drawing_sheet_page_tests.rs:4724, 4845-4855, 5182, 5468, 5476,
  5505, 5773), and tests build `Only { owners, labels }` literals (4928, 5265). So `Only` and `picked` stay as they
  are.
- `show` (drawing_sheet_page.rs:758-760) passes the dragged dimensions' ids from `dim_view::preview()`. The changed
  key re-makes the still sheet's ink once, at the pickup, without the dimension. From then on it is kept and moved
  as now.
- The highlight: `lit` (962-971) drops the dragged dimensions too. Otherwise `paint_lit` would draw an accent copy at
  the old place.
- Then `preview_placed` paints the live layout in the accent (it is selected), from a small `Marks::of(scene)`,
  through `OnScreen::paint_preview`. This is the same call as Way 1. Only the old place differs: Way 1 leaves the
  old dimension drawn, Way 2 doesn't.

**Hit and snap during the drag.** A dimension drag snaps to nothing today (`drag_to` adds the pointer's way), and
neither way adds a snap.
- `owns_drag` short-circuits on `dragging_dimension()` once the drag is on (`detail_region::owns` still runs first,
  under 0.5 ms).
- The hover hit (899) still reads the scene's old boxes. It may light what lies under the pointer, as it already does
  in a table drag (the kept highlights of 7a19bfdc05 bound that cost). That is shared by both ways and by tables.
  Turning hover lighting off during a sheet drag would be a separate decision.

**Undo.** Both ways ride the preview machinery unchanged. `move_sheet_items` (dim_view.rs:1869-1900) truncates to
one undo step. The rest commit (`PAUSE`) and Esc (`drag_cancel`) both work.

**Costs that are Way 2's own.**
- The pickup frame tessellates the still sheet again without the dimension, once: 25-70 ms at the fit and about
  25 ms at 100 % (a guess, from x11b's release-frame `sheet_paint` max).
- An Esc with no rest pays that again, because `except` empties.
- A rest commit rebuilds `Marks`, so both ways pay one fresh tessellation at each rest.
- A release changes the scene in both ways, so the cost there is the same.

**Look difference.**
- Way 2 looks like today: the dimension moves with the pointer, in the accent, and nothing stays behind.
- Two small differences from today: what depends on the dimension's place only follows at a rest or the release
  (the gaps its text cuts in other lines, `gap_obstacles`; a datum feature on its line, `dimension_lines` ->
  `provider_marks`). And while dragged, it paints above every band (the title block included) instead of in the
  dimension band.
- Way 1 changes the look to match tables: the old dimension stays, and a ghost follows the pointer.

**Tests first (Way 2).**
- The engine test and `a_dimension_drag_moves_nothing_until_release_then_moves_once`, as Way 1.
- `a_dragged_dimension_is_drawn_where_it_goes_and_not_where_it_was`. While dragging, the frame's shapes hold the live
  group (equal to the group after the release, in the accent), and none of the old dimension's marks, neither its ink
  nor an accent copy.
- `a_dimension_drag_keeps_the_sheets_ink_from_its_first_frame`. The same kept ink `Arc` over the moving frames (by
  pointer identity, as the kept-ink tests check it).
- `esc_during_a_dimension_drag_puts_its_ink_back`.
- Unedited, as in Way 1: 3100, 2917 and 7170. In 7170, `FILL_TESSELLATIONS` counts in `fill()` when marks are
  built (2538-2544), not when ink is tessellated. So by reading, the pickup's re-made ink adds nothing, and the live
  layout's fills give "any > 0".

**Faults (Way 2).**
- W1: `except` ignored in `ink_runs`. This must fail "not where it was".
- W2: `except` left out of the key. Then the pre-drag ink is reused with the dimension still in it, which must fail
  the same test.
- W3: `lit` not filtered (an accent copy at the old place). This must fail the same test.
- Spare W4: the ink re-made every frame. This must fail "keeps the sheet's ink".

### Side by side (all costs are guesses by reading, SELENE; x12's dimension runs give today's numbers)

| | Way 1: ghost (slice D) | Way 2: live, alone |
|---|---|---|
| files | cmd/drawing_dimension.rs (split `text_moved`, new `drag_preview_scene`), cmd/mod.rs (export), view_tools.rs (`begin_sheet_drag`, `preview_placed`, `State`) | Way 1's files, plus drawing_sheet_page.rs (`InkKey`, `InkKey::new`, `looks_like`, `paint_except`, `paint_kept`, `ink_runs`, `paint_some`, `show` 758-760 and 962-971) |
| code, roughly | engine 30 + UI 40 lines; tests 130 | engine 30 + UI 75 lines; tests 160 |
| moving frame at the fit | table drag's frame without its big highlight (x11b: about 4 ms) + layout 1-5 ms = about 5-10 ms | the same, about 5-10 ms |
| moving frame at 100 % | about 4-9 ms | about 4-9 ms |
| pickup frame | one layout | one layout + the still sheet tessellated again (25-70 ms fit, about 25 ms 100 %) |
| Esc without a rest | nothing re-made | the sheet's ink re-made once |
| existing test lines touched | none (7170 holds by reading; STOP if not) | none (`paint` and `Only` keep their shapes; 7170 likewise) |
| faults | D1-D4 | W1-W3 (+ W4) |
| look | the old dimension stays; an accent ghost follows; it moves on release or rest (as tables, notes and balloons do since #30731) | the dimension itself moves, as today; what hangs on it (gaps, a datum on its line) follows at rest or release; it paints above the title block while dragged |

Both remove the cause, which is the design changing every frame. Way 2 keeps today's look at the price of about 35
more UI lines, one costly pickup frame, and a second ink key. Way 1 is smaller and matches every other placed object.
The look is Cam's call: he gets real-app shots of both before either is built into the PR.

## 6. The x12 runs for it (written, not run)

**Probe** (`probe12-make.py`). New laps on the dimension path; every earlier lap is unchanged:
- `scene_for_frame` split into `sc_extract_first`, `sc_jobs_tick` and `sc_extract_second`;
- `marks_build` around `Marks::for_sheet`, with the counts `marks_rebuilt` and `ink_fresh` (the still sheet's kept
  ink was empty and was tessellated again);
- `owns_drag` around the whole hit-test chain;
- in `dim_view::drag_to`: `dd_move_cmd`, `dd_undo_trim`, the count `dd_moved`, the flag `drag_dim_moved` or
  `drag_dim_rest`, and one `PROBE dimdrag moved=0|1` stderr line a call;
- engine, `drawing_scene::probe12`: atomics that `probe11::flush` takes each frame. The slots are `eng_text_read`,
  `eng_text_alone`, `eng_text_drag` (text_moved's three steps), `eng_edit_drawing`, `eng_dim_redraw`
  (`step_dimensions`), `eng_assemble` (extract's re-assembly arm) and `eng_sheet_text` (extract's sheet text). All
  of them run on the window thread during a drag. A view job on a worker thread calls none of them.
- The dry run: `.scratch/x12-dry2` was made at 7a19bfdc05 and probe12-make ran as source and build. EXIT 0. 10 files
  changed, 205 insertions and 5 deletions, plus `probe11.rs`. All added lines are ASCII, and the line endings were
  kept. The engine diff and the ui-egui diff were read by eye. Then `worktree remove --force` ran; the path is gone,
  and `worktree list` no longer has it.

**Driver** (`tables-x11-1214.py`, step `dims`, `PERKIND_DIM` lin or dia):
- The base view's visible strokes are read from `drawing.scene`. Each candidate (a straight stroke of 5 mm or more,
  or a whole or half circle; largest first, up to 15) is named with `drawing.scene.line` and added as a dimension:
  `{length: {edge}}` for a straight edge, `{radial: {edge, diameter: true}}` for a round one.
- Both dimensions are added on every run. The one asked for is grabbed at its text's middle
  (`drawing.dimension.inspect` layout) and panned to the canvas centre.
- Then it times still frames, one held drag frame (600 resting frames on the probe exe, 120 on main), and the
  120-step drag, with undo and a redo check after.
- On main's exe the hold waits a fixed time, because main prints no `PROBE dimdrag` lines.

**Stage table** (`stage-table.py`): the new names are in `ORDER`. A dimension drag's held and drag phases also get
`moved` and `rested` tables. The first resting frame after the held move carries the new scene, so it is the
`rested` table's max.

**Run script** (`run/run-x12-1214.ps1`):
- `$touched` gains `dim_view.rs` and the three engine files (restored in the `finally` block as before).
- After the table runs: `dim-lin-fit`, `dim-lin-z100`, `dim-dia-fit` and `dim-dia-z100` on the probe exe (stage
  tables in `run/stages-x12-dim-*.txt`), then `main-dim-*` on probe 8 as "before" (frame_ms only).
- The table runs are kept. The parse check found 0 errors, the three .py files pass `py_compile`, and all four files
  are ASCII only. `stage-table.py` ran clean on a made-up dimension log (still, held, drag, moved and rested tables).
- The build now also compiles the engine (three probe edits). That makes it slower than x12's first plan, but it is
  still one release build.

**Not checked:** compiling (the heavy run's build is the first compile of the new probe lines). Whether SELENE's base
view gives a straight edge and a round edge the dimension command takes: the run prints `DIM lin` and `DIM dia` lines,
and `DIMS: no ... dimension to drag` if not.

## Ticket line

{"script":"A:\\SolidCraft\\solidcraft\\.scratch\\table-lag-30731\\run\\run-x12-1214.ps1","out":"A:\\SolidCraft\\solidcraft\\.scratch\\table-lag-30731\\run\\run-x12-1214.txt"}
