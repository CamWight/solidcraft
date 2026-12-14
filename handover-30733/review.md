# Review: #30733, sheet edits read the design once (11 Dec, PP)

Head 927d7f0fa9 (d5ec9e2b9c + test compares) on main 25c72c7835, local only. Read against plan.md §3.1-3.2,
the codebase, open PRs nearby, and the dispatcher's two review points (11 Dec).

## What changed (module, interface, seam)
- New module `crates/engine/src/design_reads.rs`: `DesignReads` behind `Session::design_reads`. Interface: two
  reads (`weighed_component(id)`, `listed_rows(table, key, make)`) and one carry (`carry_design_reads(from, to)`).
  The seam is the session: every reader of a drawing's design values asks it, so the rule "a design value is read
  once per state of the design" lives in one place (rule 22).
- `title_block_text::{shown, shown_with, read, with_values}` lose their `&mut Tree` parameter. Six callers get
  shorter (no `Tree::new` at drawing_scene.rs x4, drawing_note.rs, drawing_symbol.rs). Deletion test: delete the
  module and the weighing and listing logic returns to seven call sites, each building its own tree.
- `Session::edit_drawing` carries the memo from the document it left to the one it made.

## Dispatcher point 1: every key carries what the result depends on
- The memo holds **design values only**: a component's mass and materials, a parts list's rows. Fonts, fallback
  state, language, the line group and the sheet's colours are applied **after** it, on every rebuild, exactly as
  before. Nothing text-shaped or paper-shaped is cached, so none of those can go stale through this change.
- The design key is the document `Arc` itself (held, so any edit gives a new pointer) and the model state (`Weak`
  pointer). This is stricter than a change counter: the session has no single design counter (`s.revision` is
  bumped command by command, 100+ sites), and an `Arc` held by the memo cannot be mutated in place.
- `carry` is exact: `edit_drawing` changes only `doc.drawings` (`put_drawing`), checked by reading it (lib.rs).
  Other paths that put a drawing (delete.rs x2, drawing.rs:251 open, undo) don't carry: they read again, which is
  correct, only slower.
- Parts list rows: `PartsList::rows_with` (doc/drawing/table.rs:157) reads the list's settings (its mass format
  included), the BOM, the hardware and the units. The key holds the list (`PartsList`, `Copy + PartialEq`), the
  mass column flag, the balloons' occurrences, and the drawing's units. The drafting profile doesn't reach rows.
- The guard: the engine test compares the scene with a fresh read (memo emptied) after the drags, after a cell typed
  over, and after a design change, and checks the mass changes with the design.

## Dispatcher point 2: where the caches live
- No global, `static` or `thread_local` state: the memo is a field of `Session`, like the session's 14 other
  `Mutex<…Cache>` fields (lib.rs ~1517-1560, e.g. `disabled_cache`, `consumed_sketches_cache`), and a scratch copy
  starts with an empty one.
- **Not** in `drawing_scenes`, on purpose: its readers include `drawing.inspect`, a note's and a symbol's inspect,
  and Check Drawing. They hold `&Session`, and the cell editor's 3 s (Cam) is one of them. In the scene cache
  they couldn't reach it without `&mut`. Moving it there would leave those commands slow, or give the scene a
  second copy of the rule.

## Dispatcher point 3: the memo is bounded (11 Dec)
- It holds one state of the design by construction: one `from` (document, state), and `DesignReads::of` empties
  both maps whenever either changes, before anything is added. Within one state it holds one entry per component
  weighed (the documented ones) and one per parts list (by table id, replaced when its key changes).
- The test makes four design changes and then asserts `held() == 2` (one weighed part, one list), then compares
  with a fresh read. Head 65811e8940.
- Faults for GMHW30's engine run (each must fail `moving_a_table_or_typing_over_a_cell_reads_the_design_once`):
  - f1 keeps old snapshots' values: in `DesignReads::of`, delete `self.weighed.clear();` and `self.lists.clear();`
    (the mass stays the old design's: `assert_ne!(mass…)` and the fresh compare fail);
  - f2 no carry: in `Session::edit_drawing`, delete `self.carry_design_reads(&before, &self.doc);` (each drag step
    reads again: "a drag reads nothing of the design again" fails);
  - f3 a list key without its balloons: in `rows_of`, `balloons: Vec::new()` (wrong counts after a balloon change,
    which this test doesn't make; expected MISSED here, caught by drawing_table_tests' ballooned-count tests, named
    in the run).

## Effects checked
- Correctness: a miss is always a fresh read; a hit needs the same document `Arc` (or one carried by a drawing-only
  edit) and the same state. Linked designs: `rows_of` asks the session `drawn` returns, keyed by that session's own
  document. The title block weighs only when the design is the session's own (unchanged `ptr::eq` check).
- Locking: the tree is built outside the lock, so a slow read never blocks another reader. A race costs one read
  twice. A poisoned lock reads each time.
- Memory: the memo keeps one older `Document` alive until the next read (the scene's `last` already does the same).
  Rows per parts list: one entry per table id, replaced when its key changes, so it can't grow without bound.
- wasm: `std::sync::Mutex`, as the other caches; nothing platform-specific.
- File format, commands, schemas, UI: unchanged. No user-visible text. `Changes a default: no`.
- Open PRs nearby: #18984 (revision table window) and #19012 (title block window, held) call no field reader
  (checked with `git grep title_block_text::` on their heads). #23237 (table delete) is in other code.

## What the tests can't reach
- The window's own frame cost: measured instead (run a, SELENE before and after, release builds).
- `drawing.inspect`'s parts lists (`ballooned`, cmd/drawing.rs:636) still list each list per call through their own
  tree: they count balloons per row, which the memo's rows already hold. That is a follow-up if the INSPECT timing
  shows it matters.

## Follow-ups (named, not in this PR)
1. Each table is still laid out and its words measured on every scene rebuild (`Words` lives one call,
   drawing_table_paper.rs:157). Decide after SELENE's after numbers.
2. A drawing edit copies the whole `Document` (`Arc::make_mut` in `doc_mut`, drawings live inside it): O(design)
   per drag step. Goes in the redraw audit.
3. `title_block_text::sheet_metal` reads sheet metal bodies per rebuild when a cell shows a sheet metal field:
   small, uncached; the audit can say whether it matters.

## 12 Dec: every table kind, and where a new one plugs in (f0d5b106eb)

Cam asked whether the fix is for all tables, custom ones included.
- **The drag never asks a table's kind.** `begin_sheet_drag` (view_tools.rs) picks one of two ways by
  one question: is a dimension's text in what moves? Everything else, every table kind, a note or a
  balloon, takes the placed preview. The kept meshes (`Marks::paint_dragged`, `DraggedInk`) are keyed on
  the dragged objects' ids and the visible box, not on a kind. The paper scene draws each table as its
  own group (`ObjectKind::PartsList` or the revision table's kind) through the same `Marks` path.
- **Kinds on main:** `doc::drawing::table::Kind` has `PartsList` and `Revision`; both go the shared way.
- **A new kind** (#13058's hole, general, family, bend and punch tables; #22006's parts list custom
  columns) plugs in where the engine draws its group into the paper scene. The drag needs nothing more.
  The new test `every_table_kind_drags_as_a_placed_preview_with_its_marks_tessellated_once` drags one
  table of each kind. Its `added_as` match has no catch-all, so a new `Kind` variant stops the test
  building until it is named there and dragged too.
- **Not covered by this PR:** a kind whose own drawing is slow to build (a big hole table) still pays
  that cost once, on release, when the move runs. The 7 ms journal and undo-push stage is next in this
  PR, per Cam ("Why not combine them?"), as its own commits.
- **Checks:** k1 queued (ui-egui clippy, the new test and the drag tests, faults: a parts list sent the
  per-frame way, the mesh cache never kept; clean).

## 12 Dec: the journal and undo-push stage, without copying the design (light 7ffbc6e5b6, plan section 9)

- **Against the plan:** section 9's way 1, as planned. x4 measured `render_only_change` at 6.72 ms
  (move) and 5.39 ms (undo), and the design-token compare at 1.79 / 0.99 ms.
- **Against the codebase (rule 22):** four copies of one rule (copy the previous design, put one part
  in, compare it all) in `differs_only_in_render`, `_appearance`, `_drawings` (document.rs) and
  `_browser` (browser_tree.rs) become one function, `Document::same_apart_from(other, apart)`, with a
  `DesignPart` enum naming the parts. It names all 63 fields with no `..`, so the whole-Document proof
  the comments ask for still holds: a new field doesn't build until it is compared. `PartialEq for
  Document` is that function with nothing left out, so every `==` on a design (the design token,
  `note_redo_changes`, `cable_routes_only_change`, tests) gets the same order. `_part_properties` and
  `_sketch_colors` change fields inside lists (component metadata, a sketch's colour), so they keep
  their copy. They copy only when those fields differ, so a drawing move never reaches it.
- **Effects:** no change of meaning: the same fields are compared, in another order. The drawings
  and render settings are compared pointer first, and the same `Arc` counts as the same value. The one
  difference: a record holding a NaN used to be unequal to itself. Now the same shared record is
  equal, which is the right answer, and what `Arc` does for `Eq` types. No file format, wasm or UI
  change. Main's checks call these functions unchanged.
- **Others' work:** any open PR that adds a `Document` field fails to build after this lands until it
  adds the field to `same_apart_from`. The error names the missing field. That is the point (the
  derived `PartialEq` did it silently), and it goes in the body for the maintainers.
- **Optimisations left:** a drawing move still compares every unchanged field once, about the 1.8 ms
  the token compare took, plus the deep copy of the design inside the command (`run`, 5.5 ms; to
  measure). Both are the floor of a design held in plain `Vec`s. Under 1 ms needs shared lists
  (`Arc` or persistent vectors, as `drawings` already is), which changes every command that edits the
  design: named to Cam as its own piece of work, with x5's numbers as the proof of the floor.
- **Tests:** `a_design_differs_only_in_its_drawings_when_nothing_else_changed` (drawing_tests.rs),
  written first; the render, appearance, part-property and browser tests stay unedited. Faults: a
  field never compared; drawings left out when not asked; `Browser` without `next_id`.

### 12 Dec, dispatcher's two checks before k2 pushes (light c3d0ccd875)
- **NaN and pointer-first equality.** The only change of result: a design holding a NaN inside a
  shared drawing or render settings `Arc` now equals a copy of itself. It used to be unequal. Callers:
  - Every "changed?" check that matters first asks `Arc::ptr_eq(&self.doc, &before.doc)` (the
    `changed` flag), and a NaN a command stores always arrives in a new `Arc`, so it is still compared
    by value and still differs.
  - The old behaviour was the wrong one: a no-op command on a design holding a NaN looked like a
    change and moved the design token.
  - JSON cannot hold a NaN, so no saved design has one.
  - A scan of every function body in doc, engine, io, ui-egui and apps that mentions NaN and compares
    designs: 98, all asserting a refused NaN left the design equal (unaffected). Two `assert_ne!`; one
    compares cameras.
  - The other is `shared_records_in_feature_import_wire_format_digest_and_ptr_eq` (doc/src/tests.rs:7608).
    It is the precedent: `SharedRecords` already short-cuts `Document`'s equality through
    `Arc::ptr_eq` "even with NaN data" (`assert_eq!(doc, doc.clone())`), and separate `Arc`s fall back
    to values (`assert_ne!`). Our drawings and render rule is the same one, so pointer-first stays in
    `PartialEq`. That test now runs in k2, unedited.
- **For the maintainers (also in the body):** `Document` no longer derives `PartialEq`. A new field
  must be added to `Document::same_apart_from`, and the build says so: the destructure has no `..`.
  An open PR adding a field gets that build error once this lands.
- **Every non-test `==`/`!=` on a Document** (engine lib.rs:2742, 2818, 2823, 3843, 4657, 5473, 5713, 6404, 6641, 6913, 6947; recovery.rs:600; cmd/edit.rs:1247; a ui-egui test helper; doc document.rs:7880, 7943; routes.rs:223): none relies on a NaN design being unequal to itself. Four already ask `Arc::ptr_eq` first themselves. The rest ask "did this change anything?" (dirty, commit, undo step), where the old answer for a NaN in a shared drawing was a false "changed": a design that never shows saved, and empty undo steps. The render `!=`s compare RenderSettings, not Documents.
- **k1 (f0d5b106eb, 13 Dec 00:19Z):** ui-egui clippy green; 7/7 drag tests; f1 (a parts list sent the per-frame way) caught only by the new every-kind test, which the revision-table tests miss; f2 (meshes never kept) caught by `a_dragged_objects_lines_are_tessellated_once_and_moved`, the test that owns that rule (the new test checks the meshes are built and moved, not that they're reused frame to frame; the run script named the wrong expected test); clean 7/7; tree clean.
- **k2 (610fc71a92, 13 Dec 01:06Z):** doc and engine c0 and clippy green; 6/6 doc tests (the NaN `SharedRecords` precedent unedited); f1 (name never compared), f2 (drawings always left out), f3 (Browser not left out) each failed only `a_design_differs_only_in_its_drawings_when_nothing_else_changed`; clean 6/6. Pushed 610fc71a92 with the dispatcher's OK, and the body was rewritten (no private names).
- **x5 (SELENE, release, probe 1e3fcfbe16 = 178ee836d2 + c3d0ccd875; medians x4 → x5):** move total 15.27 → 8.50 ms, undo 14.01 → 8.55 ms; `render_only_change` 6.72 → 1.81 / 5.39 → 1.11; token compare 1.79 → 0.02; drag release commit 15.39 → 8.43; rest-pause commit 17.59 → 11.73. Left: `run` 5.50 / 6.97 ms, and the 1.8 ms compare of unchanged fields (the floor for a design in plain `Vec`s).

## 13 Dec: kept marks in runs culled to the screen, shared fill corners (fe4610b348)

**What changed.** `Marks::ink` and `Marks::dragged` are one `KeptInk` each: the picked marks in runs
(neighbours in the sheet's order, at most 512 marks or 256 points across), each tessellated the
first time it shows, within the painter's clip, and kept. A frame sends only the runs on screen,
moved by whole physical pixels as far as the sheet has moved since `made_at`; lines of every shown run
go before fills, the order `paint_some` paints. A run made within a clip is reused while the clip is
the same, or when the run lay wholly inside it (nothing was left out); otherwise it is made again and
`compact` drops meshes no run uses. A fill's triangles share corners (a `HashMap` of screen positions
per fill). `GroupMarks::ink_of` is the one colour rule (`inked` uses it).

**Against the plan and the dispatcher's order.** Both steps in the shared paint path (still sheet and
drag), not a drag-only branch (rule 19). Tests first: `a_sheet_paints_only_the_runs_of_marks_on_screen`,
`a_fills_triangles_share_their_corners`.

**The existing codebase.** Follows the existing kept-ink pattern (`InkKey`, the tessellator without the
font atlas's discs). The old static key held the canvas position and visible box, so every pan frame
tessellated every visible mark; now a pan re-tessellates only runs crossing the canvas edge.
`ink_shapes` stays as a `#[cfg(test)]` seam: an existing test (`drawing_sheet_page_tests.rs:3655`)
calls it and #30733 edits no test; it is built from the same `picked` and `shapes_of` the runs use.

**Effects.** The previews (`paint_preview`) and the lit/moving paths (`paint_some`) are unchanged
apart from shared fill corners. The tessellation clip is the painter's, as before. No file format,
command, wasm or UI-text change. Memory: a kept run holds its meshes until the key changes (scale,
colours, pixels a point, options, which marks); compaction bounds the garbage at twice the live meshes.

**Checks (k3c, fe4610b348).** ui-egui clippy; the sheet page's 145 tests; 4 faults each caught by the
test meant for it (no culling and culling without the move: the culling test; no sharing: the
corners test; fills first: both kept-ink tests); clean 145/145. Not caught by a fault: a run reused
after a pan when it should have been made again (the clip rule); the culling test pans to a run made
fresh, not one made within an older clip.

**Measured (r2, SELENE, same script, 120 steps; main a36cbd6c61 / pushed 610fc71a92 / this head).**
Parts list drag 28.8 / 30.6 / 9.1 s; with both tables 29.0 / 30.6 / 9.2 s; small window 16.1 / 27.5
/ 3.0 s; revision table beside the parts list 11.0 / (missed) / 3.0 s; pan right 2.9 / 11.5 / 1.6 s;
note 5.9 / 3.5 / 3.0 s; revision table 6.0 / 3.4 / 3.0 s. Reopen keeps both tables' boxes. The parts
list drag is still ~76 ms a step: the on-screen half of the table is still ~2M vertices.

**Follow-ups (named, not here).** A cached texture for a dragged table (graphics/driver rule: the
dispatcher decides); the glyph outline strokes' round caps at sub-pixel widths (~half a glyph's
vertices) as a look-neutral cut, measured first.

## 13 Dec: test for a run cut by the clip (7aab2d1e3a)

**What changed.** One new test, no code: `a_run_cut_by_the_clip_is_tessellated_again_when_a_pan_shows_more_of_it`. One
run of two squares, one inside the painter's clip and one just past its right edge; the first frame paints only the
first square. A 10 mm pan brings the second inside the clip: the run must be tessellated again (the kept meshes were
made within the old clip and leave it out), so the second square is painted, not cut off. This closes the case the
fe4610b348 section named as uncovered (a run reused after a pan when it should be remade).

**Fault.** k4: `Some(made) => made.clone()` (a made run always reused) must fail the new test. No existing test edited.

**Checks (k4c).** The sheet page's 146 tests pass (145 + the new one); fault and clean follow in the same run.

## 13 Dec: a drag paints what it moves as one picture (LOCAL ONLY, waits for Cam's go)

**What changes** (`drawing_sheet_page.rs`, plan §10). A drag's kept runs are drawn once into a texture by
`picture_of`: our own tessellated meshes, drawn the way egui-wgpu draws them (pixel-centre sampling, top-left fill rule,
premultiplied vertex colours interpolated, premultiplied "over", 8-bit after each triangle). The texture is uploaded with
`ctx.load_texture`, as sheet pictures already are. Each frame then paints one textured rectangle moved by the drag's
whole-pixel offset. The picture covers the ink the clip shows, grown a quarter of the clip each way. It is drawn again
when the drag shows ink outside it. Over the GPU's `max_texture_side`, or over 16 Mpx, the drag paints the meshes as
before. `paint_kept`'s run loop moved, unchanged, into `made_runs`, and its paint order into `in_order`, so the mesh path
and the picture share them (one rule, one place). The still sheet is untouched.

**Why our own rasteriser, not tiny-skia** (48 lines, 44 of code). tiny-skia can't interpolate per-vertex colours, so it
can't draw egui's feathered meshes. Drawing from paper geometry instead gives tiny-skia's own anti-aliased edges, which x8
showed differ by up to 212 per channel. A GPU offscreen pass would be exact, but it's a new GPU path (graphics rule).

**Tests.**
- New: `a_dragged_object_is_painted_as_one_picture_when_it_fits`.
- New: `a_drag_picture_holds_the_pixels_its_meshes_paint`, which covers the fill rule, a shared diagonal painted once,
  a colour ramp at pixel centres, blue over red, and ppp 2 with an offset origin.
- New: `a_drag_past_its_picture_draws_it_again`.
- New: `a_drag_too_large_for_the_gpus_textures_paints_its_meshes`, the fallback at `max_texture_side` 16.

**The PR's own drag test changed (not on main: added by this PR's 93e3e03748).**
`a_dragged_objects_lines_are_tessellated_once_and_moved` keeps every earlier assert word for word: drawn once, the same
kept meshes on the second frame, only the parts list's ink, as many vertices on both frames. Its last pair compared the
moved frame's vertices with stroking the marks in place. That pair is replaced by the same rule for the picture: the
picture, drawn from the kept meshes and read back from its upload, equals `picture_of` over the marks stroked and
tessellated in place, at the whole-pixel offset (50 px), with 0 pixels different. Its doc comment adds "as one picture
of them". No test on main is touched.

**Faults (t2).**
- No picture: the fit, past and drag tests must fail.
- Never drawn again: the past test must fail.
- Pixel corner instead of centre: the pixel test must fail.
- Every edge counts: the pixel test must fail (double blend on the diagonal, pixels past the right edge).

**Effects.** Only the drag preview changes. Memory: one texture of at most 16 Mpx while dragging; it is released when
the drag's kept ink is. wasm: no platform code. Still to come before any push: pixel diffs against main for the parts
list drag frame and the accent ghost at 29% and 100%, SELENE drag timings, and before/after crops.

## 14 Dec: the texture commit and the merge of main (light b6b0f258f2; notes-push.md)

**Head.** 1264542776 (texture), 55268ed923 (merge of main 79fe2616c3, no conflicts), 33a2aeb2a4 (two tests),
b6b0f258f2 (main's two new `Document` fields compared). The 02:03 three-line edit (`let by = (by * ppp).round() / ppp;`
in `paint_picture`) stays uncommitted: its only caller already rounds `by` to whole device pixels, so it changes
nothing, and the shift check shows the picture already lands on the meshes' pixels (notes-push.md).

**Module, interface, seam.**
- The module is the sheet page's kept ink (`KeptInk`, `drawing_sheet_page.rs`). The texture commit adds one option to
  its one entry, `paint_kept(.., as_picture)`. Only `paint_dragged` passes `true`; `paint` (the still sheet) passes
  `false`.
- The interface callers see is unchanged: `Marks::paint_dragged` has the same signature, and its one caller,
  `view_tools::preview_placed`, is untouched.
- Behind it: `made_runs` (the run loop, moved unchanged out of `paint_kept`) and `in_order` (the paint order) are shared
  by the mesh path and the picture path, so the two can't drift (one rule, one place). `paint_picture` decides when to
  draw the picture again (`pixel_window`, `holds`, `picture_area`). `picture_of` rasterises `epaint::Mesh`es by the GPU's
  rules.
- `picture_of` is deep: about 50 lines hide the fill rule, pixel-centre sampling, interpolated premultiplied colours and
  "over". Its own test pins each rule. It is display data in L5 (ui-egui), with no paper or model geometry, so the
  solidcore maths rule doesn't reach it (`drawing-maths-location`: geometry maths, not pixels).
- Deletion test: delete `paint_picture` and `picture_of` and the drag paints its kept meshes as before (the fallback
  path, still tested). Nothing else knows the picture exists.
- The seam for a later GPU path (an offscreen pass, if the graphics rule ever allows one) is `paint_picture`: the
  same key, the same redraw rule, another way to fill the texture.

**The merge.**
- Compile break, fixed (b6b0f258f2): main added `Document::first_box_picks` and `Document::file_materials`.
  `same_apart_from` names every field with no `..`, which is how the break showed. Both are compared, as main's derived
  `PartialEq` did. This is the PR's own maintainer note at work: a new field doesn't build until it is compared.
- Nothing else the PR uses moved: `KeptInk` constructors, `paint_kept` callers, `Dragged` (exhaustive match in
  `move_sheet_items`), `Drag`, `OnScreen`, paper `Scene`/`Group`/`Item`, table `Kind` (still two variants), the
  harness calls. egui is the same vendored 0.37.0.
- Main's new placed-drag tests (`a_revision_tag_drags_like_a_note`, the balloon ones) read the drawing only after
  release. A preview drag gives the same end state. They are in the ui-egui line.
- `same_apart_from` now names 65 fields (was 63).

**Effects.**
- Other drawing objects: every placed object that takes the preview drag gets the picture: tables of each kind, notes,
  balloons, GD&T frames, datum features, revision tags and view labels.
  - A group holding a sheet picture (`Mark::Picture`: a placed image, a shaded view) keeps `paint_some`, as before.
  - Views keep their own drag (`paint_moving`).
  - A drag with a dimension's text still moves on every frame and never reaches `paint_dragged`.
  - The lit highlight (`paint_lit`) is unchanged.
- The key: the picture lives in the `KeptInk`, so anything in `InkKey` draws it again: the objects, the zoom, the
  colours (theme or accent), pixels a point (another monitor) and the tessellation options. A drag past the picture
  draws it again where the drag is now. Nothing else does: tested (a frame held still or moved uploads nothing).
- Memory per picture: at most `PICTURE_PIXELS` = 16 Mpx.
  - That is 64 MiB on the CPU while the `ColorImage` is built. egui takes it into the upload and drops it after.
  - On the GPU it is up to 64 MiB while it is held.
  - Measured on SELENE: 1252 x 1287 px (1.6 Mpx, 6.4 MB) at 100 % (x9).
  - It is freed when the `KeptInk` is replaced or the `Marks` are rebuilt. A release moves the object, rebuilds the
    scene and frees it. **Esc with no rest commit runs no command, so the picture stays until the next scene change
    or drag.** The kept meshes before it stayed the same way (about 789k vertices at fit on SELENE). Follow-up 2.
- GPU texture limits: `ctx.input(|i| i.max_texture_side)` comes from the device's limits (desktop wgpu commonly
  8192-16384; WebGL2's downlevel limit 2048).
  - Each side is checked, and so is the 16 Mpx total.
  - When the grown window doesn't fit, the picture shrinks to what the clip shows. When even that doesn't fit, the
    drag paints the meshes (tested at 1024).
  - A 4K browser window on WebGL2 therefore drags with meshes, as today.
- wasm: no platform code, and it builds as ui-egui does (`cargo xtask wasm` in `xtask ci`). The rasteriser runs on
  the window thread: 19-27 ms per picture natively in release (`picture_draw`, x9/x11b), once when the drag is
  picked up and again only when the drag shows ink outside the picture. In the browser it will be slower. That is a
  guess, not measured: it goes in the timing run if a web build is available.
- Frame cost (x11b, SELENE parts list, release):
  - At fit the drag frame is 24.2 ms. `sheet_lit` is 20.1 ms of it: the selected object's highlight, repainted by
    `paint_some` every frame. At 100 % the frame is 13.9 ms, 10.5 of it `sheet_lit`.
  - The picture took the drag's own paint to 0.07 ms (`sheet_paint`).
  - The pick-up frame is 111 ms at fit: `sheet_tools_hit` 78 ms (begin_sheet_drag and the hit tests; x12 splits it)
    and `picture_draw` 27 ms.
  - So the 1 ms target isn't reached yet. Neither of those two costs is the texture commit's. Follow-up 1.
- File format, commands, schemas, UI text: unchanged. `Changes a default: no`. No test on main is changed.

**Others' open PRs on these files** (read-only `gh pr list ... --json number,title,files`, 893 open):
- `drawing_sheet_page.rs`:
  - #31310 (TomaszKn, ideal line width) adds `pen` to `InkKey` and its construction, next to the lines this PR
    changes. That is a textual conflict for whichever lands second. In meaning they fit: a pen change replaces the
    `KeptInk`, so the picture is drawn again at the new width.
  - #26752 (PaddleStroke, dash gaps) adds `Mark::Dashed`. The exhaustive matches in `ink_runs` (`reach`) and
    `ink_mark` need its arm in whichever lands second. The picture draws whatever meshes the runs make, so nothing
    else is needed.
  - Small edits elsewhere in the file: ours #29987, #22861, #22006, #19405, #19026, #19012, #25507, #13062, #4893;
    others' #20157, #16310.
- `drawing_sheet_page_tests.rs`: about 20 PRs add tests. They append in different places, so expect only easy
  conflicts.
- `dim_view.rs`: 13 open PRs. #29997 (CiN7919, about 1000 lines) and #28841 / #25639 (SvenCarstensen) are large and
  may meet this PR's `drag_to` / `drag_finish` changes.
- `view_tools.rs`: #29987 (ours), #22006 (ours), #21448 (ConstantijnCrijnen).
- `document.rs`: 84 open PRs touch it. Any that adds a `Document` field stops building once this lands, until the field
  is added to `same_apart_from`, and the error names it. The body says so for the maintainers. Scanning those 84 for
  new fields means reading every diff: that is follow-up 3, not done here.

**Tests (written 14 Dec, not run: no cargo in this lane).**
- `a_drag_picture_is_drawn_again_for_a_zoom_or_another_object_and_not_otherwise`.
- `a_drag_picture_leaves_the_still_sheets_meshes_as_they_were`.
- The picture-against-meshes check stays the PR's drag test, at 0 pixels different, the strictest threshold already
  used (`crates/viewport/src/raster.rs:1266`). The rasteriser's own rules are in its pixel test.
- Found, not fixed (STOP, an existing test of this PR): `a_dragged_objects_lines_are_tessellated_once_and_moved` drops
  a `TexturesDelta` it never cleared. That passes only because the `ci` profile turns debug assertions off. Detail and
  the one-line fix are in notes-push.md.

**Follow-ups (named, not in this commit).**
1. `sheet_lit` during a drag: 20.1 ms at fit, 10.5 at 100 %. It paints the highlight of the selected, dragged object
   through `paint_some` every frame. The kept-ink path (`paint_kept` with `only = lit`) would make it the kept meshes,
   moved. That is the same rule the still sheet and the drag already follow, so it adds no new code path. x12 splits
   the stage first.
2. Let go of `Marks::dragged` (meshes and picture) when a drag ends with Esc, in `drag_cancel`/`drag_end`. Before
   the picture this held the meshes; now it also holds a texture until the next scene change.
3. Before the push: scan the 84 open PRs that touch `document.rs` for new `Document` fields, and say on the PR which
   ones will need a `same_apart_from` line.
4. The pick-up frame: `sheet_tools_hit` 78 ms (x12 splits it), and the picture's 19-27 ms raster. The raster could run
   only over the runs that changed. Measure first.

## 14 Dec: the selected object's highlight kept (light f8bfe7c90b; follow-up 1)

**Against the plan.** This is follow-up 1 of the 14 Dec section: "the kept-ink path (`paint_kept` with `only = lit`)".
- Built as named, with one difference, forced by tests on main. The highlight keeps its stroked shapes (`KeptAs::Shapes`), not tessellated meshes.
- `a_drags_preview_leaves_a_details_callout_where_it_is` and `a_lit_object_with_no_marks_shows_its_box` count `Shape::Path`s in `paint_lit`'s output.
- `each_kind_of_line_is_painted_in_its_colour` asserts every painted colour is the accent, and tessellation's feather vertices are `TRANSPARENT`.
- All three are on upstream/main, and the hard rule is no test edits there. So meshes wait for Cam's yes. Planted fault L3 (notes-push.md) shows the three failures.

**Module, interface, seam.**
- The module is still the sheet page's kept ink. `Marks` gains `lit`, a third `KeptInk` beside `ink` and `dragged`.
- `paint_kept`'s one option grows from a bool to `KeptAs { Meshes, Picture, Shapes }`. `InkKey` gains `tessellated`, so a kept ink can't be read in the wrong form.
- `made_runs` has one branch: tessellate, or keep the shapes. Kept shapes get the clip `Rect::EVERYTHING`, so the existing reuse rule (`contains_rect`) serves every clip with no new rule.
- The interface is unchanged: `paint_lit` has the same signature and its one caller (`show`) is untouched. The seam for the mesh form is that one `KeptAs` word.
- Rule 22: no second mechanism. The key, runs, culling, whole-pixel move, compaction and paint order are the existing ones.
- Two copies merged in passing, both in the code this change touches:
  - `pictured` was written out in `paint` and in `paint_dragged`, and `paint_lit` needed it a third time.
  - The bare-view boxes become `paint_boxes`, shared by `paint_some` and the kept highlight.
- Deletion test: delete `Marks::lit` and the `KeptAs::Shapes` branch, and `paint_lit` goes back to `paint_some`, with nothing else knowing.

**Effects.**
- Output: shape for shape what `paint_some` painted (test: exact vertices and colours, tessellated the same way).
  - One difference: a kept run holds every mark of the run, even past the `visible` edge, where `paint_some` dropped marks one by one. egui culls those off-screen shapes in its tessellation.
  - Order is unchanged: lines, then fills, then boxes.
- Placement: after a pan, the highlight moves by whole pixels, like the sheet's kept meshes beneath it. Before, it was stroked exactly at the sub-pixel position.
  - When both inks were made at the same pan, they stay on the same pixels.
  - When they were made at different sub-pixel pans, they can be up to one pixel apart. Each is within half a pixel of its true place.
- Rebuilds: a change of the lit list (hover entering or leaving an object) strokes the whole highlight again. That costs today's per-frame stroke, once. During a drag, the pointer crossing objects does this at each crossing. Follow-up A.
- Pictures: a lit group with a sheet picture (a shaded view) still goes through `paint_some`, as the drag does.
- Memory: the kept shapes of the shown runs of the lit objects. They are freed on the next lit change, zoom or scene rebuild. After a deselect they stay until one of those (follow-up B, the same shape as follow-up 2 above).
- File format, commands, schemas, UI text and wasm: unchanged; no platform code. `Changes a default: no`.
- Others' open PRs: #31310 adds `pen` to `InkKey` next to the new `tessellated` field, a textual conflict only. #26752's `Mark::Dashed` needs nothing more here.

**Cost.**
- Before: `sheet_lit` 20.1 ms at fit and 10.5 ms at 100 %, all of it building shapes (stroke runs, screen points, fill corners).
- After: each frame clones the kept shapes (one allocation and copy per path, Arc clones for fills) and walks the lit groups' marks for pictures.
- Expected about 3-7 ms at fit and 1.5-3.5 ms at 100 %. That is a guess by reading; the x12 laps on this head measure it (notes-push.md).
- egui's own tessellation of the highlight is unchanged.
- **The 1 ms floor is not reached.** The remaining per-frame cost is O(paths) because the form is shapes. With meshes (the STOP item) it becomes O(runs) Arc clones, and egui's tessellation of the highlight becomes a vertex copy.

**Tests (written, not run).** `a_lit_objects_marks_are_stroked_once_and_shown_again_each_frame` and `a_lit_highlight_is_stroked_again_for_a_zoom_another_selection_or_another_colour`. No existing test edited. The identity checks hold the `Arc`s, so a freed mesh's address can't be reused and fake a match.

**Follow-ups (named, not here).**
- **A.** Keep the selection's highlight and the hover's apart (two kept inks), so a hover never re-strokes a selected table. In one accent colour, "over" gives the same result in either order, up to 8-bit rounding. Or don't light what is under the pointer during a drag: that is a behaviour change, for Cam.
- **B.** Let go of `Marks::lit` when nothing is lit.
- **C.** The highlight as meshes (`KeptAs::Meshes`): needs Cam's yes to rewrite the three tests above to read the kept meshes.
## 14 Dec: highlights kept before a hover (light 7a19bfdc05; follow-up A, in part)

**Against the plan.** The dispatcher's task 2: cache the kept highlight for each lit set, keyed as now, bounded at 4, the oldest out first. Built as asked. Task 1 (the highlight as meshes with the three main tests unchanged) has no honest way, so nothing was committed for it. Reasons are in notes-push.md:
- the tests read the painted `FullOutput.shapes`, not a record beside them;
- none of the three runs a drag, so a drag-only mesh branch would exist only because the tests are still frames;
- a `Shape::Path` owns its points, and egui keeps no tessellation cache.
The STOP item (Cam's yes to rewrite the three tests) stands.

**Module, interface, seam.**
- Still the sheet page's kept ink. `Marks` gains `lit_before`, the highlights shown before `lit`'s.
- `paint_lit` gains one call, `reuse_kept`, before `paint_kept`. Its signature and its one caller (`show`) are unchanged.
- `paint_kept` is unchanged apart from building its key through `InkKey::new`, now the one place a key is built (rule 22: the key literal was about to be written twice).
- `reuse_kept` is a small deep function. In: the current ink, the earlier ones, the key. Out: the current ink for the key, or none. It hides the order, the eviction and the zoom rule.
- `Marks::lit` keeps its type, so the kept-ink tests and `kept_lit` read the highlight shown, as before.
- Deletion test: delete `lit_before` and `reuse_kept`, and `paint_lit` goes back to one kept highlight. Nothing else knows.

**Why a list of 4, oldest first.**
- While something is selected, the lit set is the selection, or the selection plus the one hovered object (`show`, line 962).
- So the sets a drag makes alternate between [sel] and [sel, h] for each object h the pointer crosses. 4 keeps [sel] and the last three crossings.
- Each entry copies the selection's shapes. Memory grows with the count, so it is capped.
- A linear scan of at most 4 keys is cheaper than any map, and the order gives the eviction for free.
- "Oldest" means shown longest ago: an ink shown again moves to the newest end.

**The zoom rule.** Inks for another scale, colour, ppp, options or form are dropped at the next lit change (`InkKey::looks_like`).
- A zoom comes back to the exact same scale only by chance, so keeping them would hold up to 3 dead highlights.
- A theme change drops them the same way.
- `looks_like` destructures `InkKey` with no `..`, so a new key field (#31310's `pen`) fails to build until it is placed. That is the `same_apart_from` pattern this PR already uses.

**Effects.**
- Output: unchanged. A reused ink is the same shapes, moved by whole pixels as before.
- Hover during a drag: crossing back to a set shown in the last 4 strokes nothing. A new set strokes once, as before.
- Memory: up to 4 highlights in place of 1. They are freed on a zoom, a colour change or a scene rebuild (new `Marks`). Follow-up B (let go when nothing is lit) now covers `lit_before` too.
- Locks: `paint_lit` holds `lit` and then `lit_before`, and nothing else takes `lit_before`, so lock order can't invert. A poisoned `lit_before` skips the reuse and keeps the old behaviour.
- File format, commands, schemas, UI text, wasm: unchanged. `Changes a default: no`.
- Others' open PRs: #31310 adds `pen` to `InkKey`. Whichever lands second must add it to `InkKey::new` and `looks_like` too, and the compiler says so.

**Tests (written, not run).** `a_highlight_lit_again_after_a_hover_is_the_one_kept_before`, `the_highlights_kept_before_are_bounded_and_the_oldest_goes_first`, with the helper `filled_rings`. Pointer identity on held `Arc`s, as the other kept-ink tests use. No existing test edited.

**What the tests can't reach.** A poisoned `lit_before` lock (the skip path). A `KeptAs` other than `Shapes` in `reuse_kept`: only `paint_lit` calls it.

**Follow-ups (named, not here).**
- A's other half: keep the selection's highlight apart from the hover's, so even a first crossing doesn't re-stroke a large selected table. The cache makes this matter less.
- B, now for both fields.
- C, the STOP item: the highlight as meshes, with Cam's yes to rewrite the three main tests.
