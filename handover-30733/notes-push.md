# #30733: push-ready notes (14 Dec, light lane, no cargo run)

Worktree `.scratch/table-lag-30731-light`, branch `table-lag-30731-light`. Nothing pushed.

## Hashes

| commit | what |
|---|---|
| 1264542776 | the texture commit (a dragged object is painted as one picture of its lines) |
| 55268ed923 | merge of upstream/main 79fe2616c3 (`--no-ff`, no conflicts, message written without a BOM) |
| 33a2aeb2a4 | two new tests for the picture (tests only) |
| **b6b0f258f2** (b6b0f258f26707e40a4e5b3e0721d60b3f20610d) | **final head**: `Document::same_apart_from` names main's two new fields |

- Main has moved 37 commits since 79fe2616c3 (upstream/main 4a03a061e7 at 10:5xZ). `git merge-tree` of the head with it: clean. None of the 37 touch the PR's files except `crates/engine/src/lib.rs`, which the PR no longer changes. Don't merge again only to catch up.
- **The uncommitted 3-line edit stays uncommitted** (`drawing_sheet_page.rs`, in `paint_picture`, now at line 1660: `let by = (by * ppp).round() / ppp;`). Saved as `snap-by-uncommitted.patch`. Why it doesn't belong:
  - `paint_picture`'s only caller, `paint_kept`, already rounds `by` to whole device pixels (line 1566: `let by = ((at.screen(Vec2::ZERO) - ink.made_at.screen(Vec2::ZERO)) * ppp).round() / ppp;`). Rounding a whole number of pixels again gives the same number, so the edit changes nothing. No test can show it: no input gives a different result.
  - The pictures agree. The x11b shots were taken with the edit in, the x9 shots without it, and the ghost diffs against the mesh painting are the same: 2.26 % (x9) and 2.29 % (x11b) at fit.
  - New check (`shift-diff.py`, in this folder): x11b's picture ghost against the mesh ghost, shifted by -1, 0 and +1 pixels each way. At (0, 0) only 52 pixels differ by more than 8 at fit (largest 71) and 30 at 100 % (largest 46). Any one-pixel shift gives 48,000 to 114,000 such pixels. So the picture lands on the same pixels as the meshes. The remaining small differences are 8-bit rounding (32,977 pixels at fit, all but 52 within 8).
  - **The heavy run must build HEAD, not the working tree:** copy files with `git -C <light> show b6b0f258f2:<path>`, or apply `snap-by-uncommitted.patch -R` first. The line numbers below are HEAD's. With the edit in place, lines after 1659 in `drawing_sheet_page.rs` move down by 3.

## What the merge needed (checked by reading; grep of the merged tree)

- **Compile break, fixed in b6b0f258f2:** main added `Document::first_box_picks` (the `box-pick-first-body` pending format change) and `Document::file_materials` (#25169). `same_apart_from` destructures `Document` with no `..`, so the merged tree did not build. Both are now named and compared as main's derived `PartialEq` compared them. A script check: 65 struct fields, 65 named, every named field compared.
- Unchanged and still matching: `KeptInk` (2 constructors, both in this file), `paint_kept`'s 2 callers, `Dragged` (6 variants, the exhaustive match in `move_sheet_items` still exhaustive), `Drag`'s one literal, `OnScreen`, `Scene`/`Group`/`Item::Stroke` literals in the tests, table `Kind` (still `PartsList` and `Revision`, so the every-kind test's match builds), `Harness::frame_with`/`frames`, `active_sheet`. egui, epaint and eframe are unchanged (vendored 0.37.0, same `Cargo.lock` entries); the toolchain is 1.99.1 (`as_chunks` is stable there).
- Main's new drag tests in the same file (`a_revision_tag_drags_like_a_note`, the balloon tests) read the drawing only after release, so the preview drag gives the same answers. They run in the line below.

## Tests

The texture commit's own tests: one picture when it fits; the fallback to meshes over `max_texture_side`; drawn again after a drag past its edge; the rasteriser's pixel rules (fill rule, shared diagonal, colour at pixel centres, blue over red, ppp 2 with an offset); and the PR's drag test, which now checks that the uploaded picture equals `picture_of` over freshly stroked meshes at the 50-pixel offset, with **0 pixels different**. That is the strictest threshold the codebase already uses for pictures (`crates/viewport/src/raster.rs:1266`, `assert_eq!(differ, 0, ...)`).

Added in 33a2aeb2a4 (tests first, in `drawing_sheet_page_tests.rs`, after `a_drag_past_its_picture_draws_it_again`, with one helper `view_and_parts_list`):
- `a_drag_picture_is_drawn_again_for_a_zoom_or_another_object_and_not_otherwise`. The first frame uploads the picture. Held still, moved 5 mm, then moved 5 mm and 2 mm: the same texture, no picture uploaded, none freed. A zoom to 20 points a millimetre: a new texture, and the old one is in `textures_delta.free`. Then kept at that zoom. Dragging the view instead: a new texture, and the parts list's is freed. Only the font atlas (`TextureId::default()`) may appear in an upload.
- `a_drag_picture_leaves_the_still_sheets_meshes_as_they_were`. The still sheet painted alone gives meshes and no picture. Painted with the drag in the same frame, at the start and 5 mm on: the same kept mesh `Arc`s as before the drag, and one picture, which holds nothing of the view (min x at least 380 points). Painted alone after: no picture, the same meshes.
- No existing test is edited, skipped or deleted.

**STOP item (not edited, for Cam):** `a_dragged_objects_lines_are_tessellated_once_and_moved` (added by this PR in 93e3e03748, changed by the texture commit; not on main) calls `ctx.run_ui` at line 4940 and never clears `out.textures_delta`. epaint's `impl Drop for TexturesDelta` has a `debug_assert!` that it is empty (`vendor/egui/crates/epaint/src/textures.rs:335`). The `ci` profile has `debug-assertions = false` (Cargo.toml:308), so CI and our runs pass, but `cargo test` in the dev profile panics in that drop at the end of the test. The fix is one line before the test ends: `let mut out = ...` and `out.textures_delta.clear();` after the upload is read (as the file's `frame_on` helper does). It changes an existing test, so it waits for Cam's yes. The new tests clear their deltas.

## `--profile ci` lines

This PC (ui-egui and doc):
```
cargo test -p solidcraft-ui-egui --profile ci --jobs 8 --config profile.ci.debug=0 --lib -- drawing_sheet_page::tests:: dim_view::tests::
```
- Expect: every `drawing_sheet_page::tests::` test passes (188 `#[test]` in the file at HEAD, 2 of them `#[ignore]`: `picture_upload_timing`, `profile_sheet_dimension_drag`; none in KNOWN_FAILING_TESTS), plus `dim_view::tests::`. The names that must appear: the 2 new tests above, `a_dragged_object_is_painted_as_one_picture_when_it_fits`, `a_drag_picture_holds_the_pixels_its_meshes_paint`, `a_drag_past_its_picture_draws_it_again`, `a_drag_too_large_for_the_gpus_textures_paints_its_meshes`, `a_dragged_objects_lines_are_tessellated_once_and_moved`, `a_run_cut_by_the_clip_is_tessellated_again_when_a_pan_shows_more_of_it`, `a_sheet_paints_only_the_runs_of_marks_on_screen`, `a_sheets_lines_are_tessellated_once_until_it_moves`, `a_fills_triangles_share_their_corners`, `every_table_kind_drags_as_a_placed_preview_with_its_marks_tessellated_once`, `a_placed_drag_moves_nothing_until_release_then_moves_once`, `esc_during_a_placed_drag_moves_nothing`, `a_rested_drag_then_moved_on_and_let_go_is_one_undo_step_and_one_way`, `a_balloon_tip_drag_edits_once_on_release`, `a_revision_tag_drags_like_a_note`, `every_placed_annotation_drags_like_a_note`, `a_selection_drags_together_in_one_undo_step`, `navigation_stops_a_live_drawing_drag`.
- Q1 note: on the Personal PC a ui-egui package test build has hit the memory guard before. If it does, this line moves to GMHW30 unchanged.
```
cargo test -p solidcraft-doc --profile ci --jobs 8 --config profile.ci.debug=0 --lib -- drawing_tests::a_design_differs_only_in_its_drawings_when_nothing_else_changed appearance:: render_settings:: metadata:: bom_tests:: tests::shared_records_in_feature_import_wire_format_digest_and_ptr_eq
```
- Expect: all pass. They are every doc caller of `differs_only_in_*` and the NaN `SharedRecords` precedent. They check the two new fields' compare through `PartialEq`, and the appearance test's "a material change is not appearance-only".

GMHW30 (engine, per "engine tests to GMHW30"):
```
cargo check -p solidcraft-engine --profile ci --jobs 8 --all-targets
cargo test -p solidcraft-engine --profile ci --jobs 8 --config profile.ci.debug=0 --lib -- cmd::metadata::tests::opening_a_design_that_differs_only_in_its_properties_refreshes_it cmd::render::settings_tests
```

Once on the final head (rule 30b): `cargo xtask ci` (fmt, workspace clippy, wasm, repo checks). The new test lines were laid out by hand to rustfmt's `max_width = 150`. If `cargo fmt --check` moves any, run `cargo fmt -p solidcraft-ui-egui` and fold that into 33a2aeb2a4's commit before the push.

## Clippy

```
cargo clippy -p solidcraft-ui-egui --profile ci --jobs 8 --all-targets --locked -- -D warnings
cargo clippy -p solidcraft-doc --profile ci --jobs 8 --all-targets --locked -- -D warnings
```

## Planted faults (on HEAD b6b0f258f2; each restores the file with a fresh mtime; then a clean run)

| # | file:line | original | faulted | must fail |
|---|---|---|---|---|
| f1 drawn every frame | `crates/ui-egui/src/drawing_sheet_page.rs:1647` | `        if ink.picture.as_ref().is_none_or(\|picture\| !holds(picture.origin, picture.size, needed)) {` | `        if true {` | `a_drag_picture_is_drawn_again_for_a_zoom_or_another_object_and_not_otherwise` ("the same picture"), `a_dragged_object_is_painted_as_one_picture_when_it_fits` |
| f2 kept for any object | `crates/ui-egui/src/drawing_sheet_page.rs:1554` | `            only: only.map(\|only\| (only.owners.to_vec(), only.labels.to_vec())),` | `            only: None,` | `a_drag_picture_is_drawn_again_for_a_zoom_or_another_object_and_not_otherwise` ("another object's picture") |
| f3 the still sheet as a picture | `crates/ui-egui/src/drawing_sheet_page.rs:1530` | `        self.paint_kept(&mut kept, painter, at, visible, colours, ppp, None, false, false);` | `        self.paint_kept(&mut kept, painter, at, visible, colours, ppp, None, false, true);` | `a_drag_picture_leaves_the_still_sheets_meshes_as_they_were`; also expected: `a_sheets_lines_are_tessellated_once_until_it_moves` (no atlas discs), `a_sheet_paints_only_the_runs_of_marks_on_screen` and `a_run_cut_by_the_clip_is_tessellated_again_when_a_pan_shows_more_of_it` (they read mesh vertices) |
| f4 pixel corner, not centre | `crates/ui-egui/src/drawing_sheet_page.rs:2035` | `                    let p = [x as f32 + 0.5, y as f32 + 0.5];` | `                    let p = [x as f32, y as f32];` | `a_drag_picture_holds_the_pixels_its_meshes_paint` |

Spare, if one is caught by another test: f5 zoom kept, line 1555 `            scale: at.scale.to_bits(),` to `            scale: 0,`. It must fail the new zoom test ("a zoom draws a new picture") and `a_sheets_lines_are_tessellated_once_until_it_moves` ("a zoom tessellates again").

Not reached by a test: in `same_apart_from`, a field that is named but not compared (for example, dropping `&& *file_materials == other.file_materials`). The no-`..` destructure forces each field to be named, not compared. The same holds for the other 63 fields, as before.

## Pictures plan (Cam's rule 29: 1280x720 and a small window; the app scales 125 %, so shots are 1600x900 px)

Exes (release, `cargo build --release -p solidcraft`, each in its own build folder, one heavy job at a time):
1. **main**: upstream/main 79fe2616c3, the merge's base. A drag moves the table on every frame.
2. **head**: b6b0f258f2 (without the uncommitted edit).
3. Optional, **mesh**: head with `paint_dragged`'s last argument `true` changed to `false` (line 1793), never committed. It is the old mesh painting on the same tree, for a revision-table pixel diff. Without it, cite x11b (SELENE parts list, shown above), since the merge changed nothing in the picture path.
The timing run uses the same main and head exes.

Script: `shots-push-1214.py` (written today from `tables-x11-1214.py`; it parses, but it hasn't run). Changes from x11:
- 100 % comes from `ui.view {"view": "actual_size"}`, not the probe zoom file.
- `PUSH_KIND` sets the table, revision by default.
- The held drag frame is shot after `PUSH_HELD_WAIT` (1.5 s), because a plain build prints no `PROBE dragsend`.
- The small window drags the revision table too.
- Mid-drag shots are named `g-revision-*`, `9-revision-small-*`.
Design: SELENE (`assets/render/selene/models/SELENE-functional.solidcraft`, in the repo, so public) as the 5th argument. Plain box when it's left out.

Runs (each with `. game-gate.ps1` first, ports from 47581, `Tee-Object` to `run/logs/push-*.log`):
| tag | exe | env | gives |
|---|---|---|---|
| push-main-fit / push-head-fit | main / head | `PERKIND_STEPS=setup,revision,small_window` | `4-revision-mid-drag`, `4-revision-after`: before/after at fit; `9-small-window`, `9-revision-small-mid-drag`: the small-window check (900x600) |
| push-main-z100 / push-head-z100 | main / head | `PERKIND_STEPS=setup,ghost`, `PERKIND_ZOOM=1.0` | `still`, `ghost` (held frame 88, -32 points = 110, -40 px), `g-revision-mid-drag`: before/after at 100 % |
| push-mesh-fit / push-mesh-z100 (optional) | mesh | `PERKIND_STEPS=setup,ghost`, zoom as above | the old mesh painting's held frame |

Pixel diffs (`png-diff.py`, the canvas box `420 300 1500 840` as in x11, then the whole shot):
- head `still` against main `still`: expected 0 pixels in the box (the still sheet is unchanged; x11b 0 at both zooms).
- head `ghost` against mesh `ghost`: expected as x11b. Then the shift check (`shift-diff.py` in this folder, same box): only 8-bit rounding at (0, 0), and far more at every one-pixel shift.
- If the edges differ visibly: stop and show the dispatcher (plan 10.6).
Crops for the PR: the revision table mid-drag, main against head, at fit and 100 %; the small window. They go up as GitHub attachments (Chrome upload), not as committed files.

## 14 Dec, light: the kept highlight (f8bfe7c90b, on 6d104df6ea)

Head **f8bfe7c90b** (f8bfe7c90b7901a97fb3e68012fefee0b2e681eb), one commit: "Drawings: a selected object's highlight is drawn once and kept while the sheet moves (#30733)". Not built, not run: no cargo in this lane. Message file `commit-msg-lit.txt`, no BOM. The unwanted 3-line edit was saved again as `snap-by-uncommitted-2.patch`. It holds the same three lines as `snap-by-uncommitted.patch`; only the hunk offset (1657 now, was 1600) and the blob index differ. The file was restored before the work began.

### What changed
- `Marks::paint_lit` now uses a third `KeptInk`, `Marks::lit`, through `paint_kept`.
- That `KeptInk` is stroked once for the objects lit (sorted, deduplicated), the zoom, the accent, the pixels a point and the options.
- It is re-shown each frame after, moved by whole pixels.
- It keeps **shapes, not tessellated meshes**: `KeptAs::Shapes`, `InkKey::tessellated = false`. Why: see the STOP item below.
- `as_picture: bool` became `KeptAs { Meshes, Picture, Shapes }`.
- `paint_boxes` (bare views) is pulled out of `paint_some`, and `pictured` is pulled out of `paint` and `paint_dragged`.

### STOP item (for Cam): the highlight as tessellated meshes needs 3 test edits on main
With `KeptAs::Meshes` for the highlight, its output is meshes, with feathered vertices that are `TRANSPARENT`. Three tests on upstream/main read `paint_lit`'s output as paths and colours, and would fail:
1. `a_drags_preview_leaves_a_details_callout_where_it_is`: `assert_eq!(paths(&lit).len(), 2, ...)`.
2. `a_lit_object_with_no_marks_shows_its_box`: `assert_eq!(paths(&lit).len(), 1, ...)`.
3. `each_kind_of_line_is_painted_in_its_colour`: `painted_colours(&lit.shapes).iter().all(|c| *c == accent)`. The feather vertices are transparent.

So the commit keeps the stroked shapes and changes no test. Moving the highlight to meshes is one word at drawing_sheet_page.rs:1788 (`KeptAs::Shapes` to `KeptAs::Meshes`) plus those three tests rewritten to read the kept meshes. That needs Cam's yes. Fault f3 below is that change, and it shows the three failures.

### Test lines (add to the ui-egui line; same filter `drawing_sheet_page::tests::`)
- New, in `drawing_sheet_page_tests.rs` after `a_drag_picture_leaves_the_still_sheets_meshes_as_they_were` (helpers `filled_view_and_parts_list`, `kept_lit`, `painted_meshes`, `same_meshes`):
  - `a_lit_objects_marks_are_stroked_once_and_shown_again_each_frame` (5254): the same kept fill `Arc` over frames, also for `[2, 2]`; the same paths. The vertices equal `paint_some`'s, tessellated the same way (place and colour, exact). Panned 50 points: still the same kept ink, and the vertices match stroking it there within 1e-3.
  - `a_lit_highlight_is_stroked_again_for_a_zoom_another_selection_or_another_colour` (5304): a new kept ink on a zoom, on `[1, 2]` and on a blue accent; the same ink for `[2, 1]` after `[1, 2]`, and at the same zoom again. Every colour is the new accent.
- Must still pass, unedited: the 3 tests above, `a_selected_view_that_cant_be_drawn_shows_its_accent_box_over_its_state`, and every texture-commit and kept-ink test named in the line above.
- No frame here uploads a texture; every new frame goes through `frame_on` anyway.

### Planted faults (on f8bfe7c90b; restore each with a fresh mtime, then a clean run)
| # | file:line | original | faulted | must fail |
|---|---|---|---|---|
| L1 stroked every frame | `crates/ui-egui/src/drawing_sheet_page.rs:1788` | `        self.paint_kept(&mut kept, painter, at, visible, [accent; 5], ppp, Some(only), false, KeptAs::Shapes);` | `        { *kept = None; self.paint_kept(&mut kept, painter, at, visible, [accent; 5], ppp, Some(only), false, KeptAs::Shapes); }` | `a_lit_objects_marks_are_stroked_once_and_shown_again_each_frame` ("the same kept ink, not stroked again"); also `a_lit_highlight_is_stroked_again_for_a_zoom_another_selection_or_another_colour` ("then kept at that zoom") |
| L2 the same object twice is another highlight | `crates/ui-egui/src/drawing_sheet_page.rs:1782` | `        owners.dedup();` | `` (the line emptied) | `a_lit_objects_marks_are_stroked_once_and_shown_again_each_frame` ("[2, 2]: the same kept ink") |
| L3 (STOP proof) the highlight as meshes | `crates/ui-egui/src/drawing_sheet_page.rs:1788` | `...false, KeptAs::Shapes);` | `...false, KeptAs::Meshes);` | `a_lit_objects_marks_are_stroked_once_and_shown_again_each_frame` (no paths), `a_drags_preview_leaves_a_details_callout_where_it_is`, `a_lit_object_with_no_marks_shows_its_box`, `each_kind_of_line_is_painted_in_its_colour` |

Spare: L4, colour left out of the key, line 1575 `            colours,` to `            colours: [Color32::BLACK; 5],`. It must fail the new zoom/selection/colour test ("another colour strokes it again").

### What the x12 timing must show on this head
- x12 as queued builds `table-lag-30731-wt` at 7aab2d1e3a, so it is the BEFORE split. To time this commit, run the same script on f8bfe7c90b. The probe-12 anchors are unchanged here (checked by reading `probe12-make.py`: `paint_lit`'s call line and `paint_some`'s three anchors).
- On this head, `paint_lit` no longer calls `paint_some` unless a lit group holds a picture, so `pl_*` laps should be absent or 0. That is expected, not a probe fault.
- `lit_paint_lit` per drag frame is the clone of the kept shapes: one allocation and copy per path, Arc clones for fills, plus a walk of the lit groups' marks for pictures. **Expected (a guess, by reading): sheet_lit about 3-7 ms at fit (was 20.1) and 1.5-3.5 ms at 100 % (was 10.5).**
- `lit_view_states`, `lit_selected` and `lit_build` should stay as before.
- A frame where the lit list changes pays today's full stroke once (about 20 ms at fit), plus building runs.
- egui's `tess` (the E line) is unchanged by this commit: it still tessellates the highlight's paths each frame.
- The 1 ms target is NOT reached by this commit. It needs the STOP item: with `KeptAs::Meshes`, `sheet_lit` would be Arc clones only (expected under 0.3 ms), and egui's tess for the highlight becomes a vertex copy.
## 14 Dec, light: highlights kept before a hover (7a19bfdc05, on f8bfe7c90b)

Head **7a19bfdc05** (7a19bfdc055c3f0e58f3568b8272d1d9807f5a8d), one commit: "Drawings: a highlight lit again after a hover is the one kept before (#30733)". Message `commit-msg-lit-before.txt`, no BOM. Not built, not run (no cargo in this lane). rustfmt 1.99.1 run on both files.

### Task 1 (the highlight as meshes without test edits): NOT committed, no honest way
- The three tests read `FullOutput.shapes` from `frame_on`, the shapes painted that frame, before egui tessellates. `paths` counts `Shape::Path` (also inside `Shape::Vec`). `painted_colours` takes a `Path`'s solid stroke colour and every vertex colour of a `Shape::Mesh`.
- (a) A logical record of paths and colours beside the kept meshes: no help. The tests read nothing but the painted shapes. A record they don't read can't make them pass.
- (b) Meshes only during a drag: none of the three runs a drag. Each calls `paint_lit` on a still `Marks` in one frame. So a drag-only branch would keep them true, but only because the tests are not drags. The shapes form has no other use: its output equals the meshes' vertex for vertex, and a still sheet repaints on every hover and pan, where meshes would help too. The branch would exist for the tests alone. Not honest.
- (c) egui: `Shape::Path` owns its points (`PathShape { points: Vec<Pos2> }`, no `Arc`), so painting paths costs a copy per path each frame. `Shape::Mesh(Arc<Mesh>)` and `Shape::Callback` count as 0 paths. `Mesh` also gives transparent feather vertices. epaint 0.37 has no tessellation cache: `Context::tessellate` tessellates `FullOutput.shapes` every frame (vendor `epaint/src/tessellator.rs`). Turning feathering off would make every vertex the accent, but the path counts still fail, and the lines would lose their anti-aliasing.
- So mesh speed needs `paint_lit` to paint no paths. Two of the three tests count paths at rest, so the STOP item stands: Cam's yes to change those three tests (L3 shows them failing).

### Task 2: what changed
- `Marks::lit_before: Mutex<Vec<KeptInk>>`: the highlights shown before `Marks::lit`'s, oldest first. `Marks::lit` stays `Mutex<Option<KeptInk>>`, the one shown, so the helper `kept_lit` is unchanged.
- `reuse_kept(current, before, key)` (free fn, beside `InkKey`):
  - nothing to do when `current` is for `key`;
  - otherwise it drops the inks that don't `looks_like` the key (another zoom, colour, ppp, options or form);
  - it puts `current` at the end of `before` and takes the ink for `key` out of `before` into `current`, or leaves `current` empty for `paint_kept` to make;
  - then it trims the oldest until `before` holds `LIT_INKS - 1` = 3.
- `InkKey::new`: the key built in one place, for `paint_kept` and `paint_lit`. `InkKey::looks_like` names every field (no `..`), so a new field must be placed.
- `LIT_INKS = 4`, the shown one included. Why 4: while something is selected, the lit set is the selection, or the selection plus the one object under the pointer. So 4 keeps the selection alone and the last 3 objects crossed. Each entry copies the selection's shapes, so memory is at most 4 highlights (follow-up B: let go when nothing is lit, now for `lit_before` too).

### New tests (in `drawing_sheet_page_tests.rs` after `a_lit_highlight_is_stroked_again_for_a_zoom_another_selection_or_another_colour`; helper `filled_rings(count)`)
- `a_highlight_lit_again_after_a_hover_is_the_one_kept_before` (5365):
  - [1], then [1, 2], then [1] gives the first ink back, pointer for pointer, and paints from it;
  - [2, 1] gives the [1, 2] ink;
  - a pan keeps them;
  - a zoom strokes a new ink and leaves `lit_before` empty;
  - back at the first zoom, [1, 2] is stroked again.
- `the_highlights_kept_before_are_bounded_and_the_oldest_goes_first` (5404):
  - [1], [1,2], [1,3], [1,4], [1,5] leave `lit_before.len() == 3`;
  - [1,3] and [1,5] are shown again from their inks;
  - [1] is stroked again, because it was the oldest;
  - after that, still 3;
  - [1,4] is kept, and [1,2] went.
- Must still pass, unedited: `a_lit_objects_marks_are_stroked_once_and_shown_again_each_frame`, `a_lit_highlight_is_stroked_again_for_a_zoom_another_selection_or_another_colour`, and the three main tests above. Traced by hand: each reaches `reuse_kept` with either the same key (returns at once) or a new key with no kept match.
- No texture is uploaded in these frames; all go through `frame_on`.

### Planted faults (on 7a19bfdc05, `crates/ui-egui/src/drawing_sheet_page.rs`; restore with a fresh mtime, then a clean run)
| # | line | original | faulted | must fail |
|---|---|---|---|---|
| T1 nothing kept before | 1391 | `    before.extend(current.take().filter(\|ink\| ink.key.looks_like(key)));` | `    drop(current.take());` | `a_highlight_lit_again_after_a_hover_is_the_one_kept_before` ("back to the selection alone"); also the bound test ("a kept one is shown again") |
| T2 a zoom keeps the old zoom's | 1390 | `    before.retain(\|ink\| ink.key.looks_like(key));` | `` (emptied) | `a_highlight_lit_again_after_a_hover_is_the_one_kept_before` ("and lets the old zoom's highlights go") |
| T3 unbounded | 1393 | `    let over = before.len().saturating_sub(LIT_INKS - 1);` | `    let over = 0;` | `the_highlights_kept_before_are_bounded_and_the_oldest_goes_first` ("the one shown and 3 before it") |
Spare: T4, the newest evicted. Line 1394, `    before.drain(..over);` to `    before.truncate(LIT_INKS - 1);`. It must fail the bound test ("the oldest was let go").

### Expected cost (guesses by reading; x12 laps on this head measure them)
- `sheet_lit` per drag frame is unchanged from f8bfe7c90b: about 3-7 ms at fit and 1.5-3.5 ms at 100 %. That is the clone of the kept shapes. The 1 ms floor still needs the STOP item.
- A hover crossing to a lit set kept before: no stroke. The frame costs the same as a kept frame, plus `reuse_kept`: at most 4 key compares and a move of at most 4 entries, under 0.01 ms.
- The first crossing to a new set still strokes once (about 20 ms at fit, 10 at 100 %, as before).
- One extra `InkKey::new` per lit frame (two small `Vec` copies of the owners, one options read): negligible.
