# x12 (14 Dec, #30733): probe 12, the drag frame's big stages split

Files (scratch only, never committed):
- `probe12-make.py`: writes probe 12 over the build worktree. It is run by the run script only.
- `run/run-x12-1214.ps1`: the build, the four runs and the restore. The parse check passed with 0 errors, and the file is ASCII only.
- `stage-table.py`: the new names are added to `ORDER`, so each new lap is listed under its parent stage. It already read any `name=ms` pair, and frames with no E line are kept.

## A correction to the brief: what the two stages cover

In probe 11, the `sheet_tools_hit` lap goes before `view_states`, so it already covers these: the hover hit, every placing tool's block, the select-and-drag tool, box select, and the right-click and double-click blocks. So `sheet_lit` (20.1 ms at fit) covers only lines 899-914 of the light page: `view_states`, building `lit`, and `paint_lit`. The pick-up frame's 78 ms is in `sheet_tools_hit`.

Probe 12 splits both stages. All probe 11 laps keep their names and places. The new laps run on a second timer, so each probe 11 stage is still one number, and its new laps add up to it.

There is no sketch tool block in this span. Its nearest match is the select-and-drag tool, `view_tools::Canvas::show`, which starts a sheet drag and paints it. It is lapped as `t_view_tools`, and inside as `vt_*`.

## New laps (each one measures from the previous lap on its timer)

`crates/ui-egui/src/drawing_sheet_page.rs`, inside `sheet_tools_hit`, timer `p12`. The timer restarts before `crate::scenario::publish_rect("sheet:paper", sheet_rect);`.

| lap | anchor line, and where the lap goes |
|---|---|
| t_hover_pos | before `let placement_painter = painter.with_clip_rect(sheet_rect.intersect(painter.clip_rect()));` |
| t_placement | after `owns_tools && crate::drawing_workspace::placement::on_sheet(app, &placement_painter, at, &drawing, sheet, on_paper, response.clicked());` |
| t_detail | before `let placing_break = owns_tools && crate::drawing_workspace::placing_break(app);` |
| t_break | before `let placing_note = owns_tools && crate::drawing_workspace::placing_note(app);` |
| t_note | before `// Read before the tool runs, as the note's: the click that places a list opens its panel, and` |
| t_parts_list | before `// A GD&T tool picks what it controls, then places it; an open editor draws its changes.` |
| t_gdt | before `let placing_dimension = owns_tools && crate::drawing_workspace::placing_dimension(app);` |
| t_annotation_hit | before `if placing_dimension` (covers the `annotation` hit) |
| t_dimension | before `// With the tool in hand a double-click on a placed dimension's text edits it where it is, as` |
| t_dimension_dblclick | before `let placing = placing` |
| t_placing_any | before `view_tools::Canvas {` |
| t_view_tools | after `.show(app, ui, placing);` |
| t_box_select | before `let selected_balloon = view_tools::sole_selected_balloon(app, &drawing);` |
| t_hover_hit | before `// A right-click, as in the model and a sketch: it finishes the tool in hand, or else opens the` (covers the balloon tip, `drawing_scene::hit`, the page's hover and drawn_at) |
| t_right_click | a multi-line swap: after the right-click block's `crate::context_menu::open(app, point, held);` `}` `}`, before the double-click block's `if owns_tools` / `&& response.double_clicked()` / `&& !placing` / `&& let Some(hit) = hit` |
| t_double_click | before `// A text cell of the title block likewise: what it shows is typed where it is.` |
| t_title_cell, t_sheet_editor | a multi-line swap around `crate::drawing_workspace::edit_title_cell(app, sheet, point, at);` `}` `if owns_tools {` `crate::dim_view::show_sheet_editor(app, ui.ctx());` `}` |

`crates/ui-egui/src/drawing_sheet_page/view_tools.rs`, inside `t_view_tools`, timer `p12v`. The timer starts after `let mut state = std::mem::take(&mut app.drawing_workspace.page.view_tools);`.

| lap | anchor line |
|---|---|
| vt_drag_start | before `if let Some(region) = state.region {` (the drag-start chain, with `begin_sheet_drag` on the pick-up) |
| vt_region | before `if dragging_dimension() {`, the first one after the region line (the detail region's drag and paint) |
| vt_drag_to | before `if self.response.drag_stopped() \|\| !ui.input(\|input\| input.pointer.primary_down()) {` (`dim_view::drag_to`; this lap runs only while a sheet drag is on) |
| vt_drag_preview | before `app.drawing_workspace.page.view_tools = state;` (`drag_finish` or `preview_placed`, which calls `paint_dragged` and so holds `picture_draw`; also the view-drag branch) |

`crates/ui-egui/src/drawing_sheet_page.rs`, inside `sheet_lit`, timer `p12`. The timer restarts right after the `sheet_tools_hit` lap, before `view_states`.

| lap | anchor line |
|---|---|
| lit_view_states | after `let (states, state_words) = view_states(&painter, &at, &view.views, &view.stale, &view.objects);` |
| lit_selected | after `let mut lit = view_tools::selected(app, drawing.id);` |
| lit_build | before `if !lit.is_empty()` (the balloon tip and the hit added to the list); `lit_n_objects` = `lit.len()`, a count |
| lit_paint_lit | around `marks.paint_lit(&painter, &at, visible, ppp as f32, &app.drawing_workspace.page.pictures, &view.objects, &lit, t.accent);`: before it, `set_inner(true)` and a timer restart; after it, `set_inner(false)`, the lap, then probe 11's `sheet_lit` lap |

Inside `paint_lit`. `Marks::paint_lit` (in the same file) is one call to `Marks::paint_some`. `paint_some` has more than one step, so it is lapped there. The laps are recorded only when `paint_lit` is the caller: a thread-local flag in `probe11.rs` (`set_inner` / `inner`). `Marks::paint` and the drag paints also call `paint_some`, and they add nothing.

| lap | anchor line, in `paint_some` (each anchor is the first match after `fn paint_some(`) |
|---|---|
| (setup) | after `let hair = 1.0 / ppp.max(0.1);` |
| pl_lines, pl_fills | the line `Mark::Line { .. } \| Mark::Fill { .. } => ink_mark(&mut shapes, &mut mesh, mark, at, visible, ink, hair),` becomes a block with one clock read per mark, summed by kind. The group walk is counted with the mark after it. `pl_n_lines` and `pl_n_fills` are counts. |
| pl_loop_end | before `painter.extend(shapes);`: the time after the last mark (pictures, if any, and the last `flush`). `pl_n_shapes` = shapes handed over, a count. |
| pl_extend | after `painter.extend(shapes);` |

The time left in `lit_paint_lit` after the pl_* laps is the bare-view boxes. Each `pl_*` clock read costs about 25 ns, so the probe adds about `pl_n_lines + pl_n_fills` x 25 ns of its own.

The probe 11 laps through `SolveApp::ui`, `cad_ui`, the workspace (`panel_runtime/app.rs`) and `logic` (`apps/solidcraft/src/main.rs`) are copied unchanged. The module and the line tags keep probe 11's names (`probe11.rs`, `PROBE11 U`, `PROBE11 E`), so `stage-table.py` reads probe 12 as it is.

## The missing E line

Finding: x11b's stderr says "SolidCraft: the window runs on its own runner (SOLIDCRAFT_WINDOW_RUNNER=eframe runs eframe's)". `main()` calls `own_runner::run` (`apps/solidcraft/src/own_runner.rs`) unless the variable says `eframe` or safe graphics is on. That function runs the frames on `solidcraft_window_gpu::runner` (`crates/window-gpu/src/runner.rs`), not on eframe's loop.

vendor/egui *is* patched in (`[patch.crates-io] eframe = { path = "vendor/egui/crates/eframe" }`), and probe 11's edit compiled. But `wgpu_integration.rs` never runs a frame, so no E line was printed.

Fix in probe 12: the vendor eframe edit is dropped, and `crates/window-gpu/src/runner.rs` gets the E line, with the same fields:
- A thread-local `P12_PASS` goes after `use crate::painter::Painter;`.
- In `Runner::paint`, the timer starts after `fn paint(&mut self, event_loop: &ActiveEventLoop, id: ViewportId) {`. `prep` is measured before `let output = match &ui_cb {` (`recover_device`, `take_input`, the raw input hook). `update` is measured before `// The app answers a close with ...` (logic, ui and egui's end of pass). Both are stored only for the main window.
- In `Shared::finish`, `tess` is measured around `let clipped = self.ctx.tessellate(shapes, pixels_per_point);`. `paint` is measured around `self.painter.paint_and_update_textures(...)`, and its return value is the vsync seconds. The line `PROBE11 E prep= update= tess= paint= vsync= shapes= prims=` is printed only when the main window's pass left its numbers, so pop-outs and immediate viewports print nothing.
- The U line still prints first in each frame (at the end of `SolveApp::ui`, inside the pass), and E prints after the paint.

## Checks done (no cargo, no app)

- Dry run of `probe12-make.py` on a scratchpad copy of the six worktree files: every anchor was found, and the diffs read correctly.
- A copy with one anchor broken: exit 2, `PROBE12 ANCHOR FAILED: runner.rs: line 'let output = match &ui_cb {' ... found 0 times`, and no file written. The script edits everything in memory and writes only after every anchor is found. The run script skips the build on a make failure, and still restores the tree.
- `stage-table.py` on a made-up probe 12 log, and again on `shots/x11-pic-fit-stderr.log`: both ran clean.
- `git -C table-lag-30731-wt status`: clean, at 7aab2d1e3a.
- Not checked: compiling. The heavy queue's build is the first compile. The new Rust follows probe 11's patterns (laps inside the same closures and blocks), and probe 11 built.

## 14 Dec merged head

The target is now the PR's merged head 6d104df6ea (7aab2d1e3a + the texture commit 1264542776 + the merge of main 79fe2616c3 + two test commits), not 7aab2d1e3a.

Dry run (no cargo, no app): a throwaway worktree `.scratch/x12-dry` at 6d104df6ea, with `probe12-make.py` run against it as both the source and the build worktree.
- First run: `apps/solidcraft/src/main.rs` is gone. Main's 2a245f8696 ("run the desktop app from a library") moved the app into `apps/solidcraft/src/lib.rs`, and `src/bin/solidcraft.rs` only calls `solidcraft::run()`. The exe is still `target/release/solidcraft.exe`.
- Fix: the `logic` lap now reads `apps/solidcraft/src/lib.rs`. The anchor `self.solve.logic(ctx);` is in that file once, and in no other file. The lap is the same one, around the same call in the same `eframe::App` frame.
- Second run: EXIT 0. Every other anchor was found once, in its old place. The diff was read by eye, and each lap measures the same stage as before:
  - `runner.rs` and `panel_runtime/app.rs` have no change since 7aab.
  - In `view_tools.rs`, main only added five `placing_*` lines in `owns_drag`, outside the lapped `show`.
  - In ui-egui `lib.rs`, main's only change in `SolveApp::ui` is four value-box dock lines, inside `ui_pre`.
  - `paint_and_update_textures` still returns the vsync seconds as `f32`.
- `git diff --stat` of the dry run: `apps/solidcraft/src/lib.rs` +2, `drawing_sheet_page.rs` +89/-1, `view_tools.rs` +5, ui-egui `lib.rs` +10, `panel_runtime/app.rs` +10, `runner.rs` +28/-1, plus the new `probe11.rs` (6 files changed, 144 insertions, 2 deletions). The uncommitted snap (`let by = (by * ppp).round() / ppp;`) is not in it.
- The dry worktree was then removed (`worktree remove --force`). The path is gone, and the worktree list no longer has it.

`run/run-x12-1214.ps1` changes:
- The tree guard comes first: a worktree with local changes gets no checkout and no steps. Then `git checkout -q --detach 6d104df6ea8b10ab9c4bd76e4efbe9ce02722b19`, and a check that HEAD is 6d104df6ea and the tree is clean. Then `$want = '6d104df6ea'`, and then `run-steps.ps1` is dot-sourced, so its WRONG TREE check sees the new head. This replaces the HEAD GUARD on 7aab.
- `probe12-make.py` gets `$wt $wt`: the sheet page comes from the clean, checked-out head. Nothing is read from the light worktree.
- `$touched` now has `apps\solidcraft\src\lib.rs` in place of `main.rs`.
- The built exe is copied to `run/solidcraft-probe12-stages.exe`, as before, and also to `run/solidcraft-30733-6d104df6ea-probe.exe`.
- A `finally` block runs on every exit: a make failure, a failed step, or the game gate's throw. It checks out again only the touched files that differ from HEAD, each with a fresh mtime. It removes `probe11.rs` and the PERKIND variables. Then it runs `git checkout -q drawing-revision-table-lag-30731` and prints the changed count, the HEAD and the branch, then END.
- These stay unchanged: the game gate before each app run, probe 8's main exe for the "before" frames, the four runs, the stage tables and the pixel diffs.
- The parse check found 0 errors, and the file is ASCII only. `probe12-make.py` also parses, and it is ASCII only.

Not checked: compiling. The heavy run's c0 and its build are the first compile on the merged head.

## Ticket line

{"script":"A:\\SolidCraft\\solidcraft\\.scratch\\table-lag-30731\\run\\run-x12-1214.ps1","out":"A:\\SolidCraft\\solidcraft\\.scratch\\table-lag-30731\\run\\run-x12-1214.txt"}

Outputs: stage tables in `run/stages-x12-{pic-fit,pic-z100}.txt`, logs in `run/logs/x12-*.log`, stderr logs in `shots/x12-*-stderr.log`, app `run/solidcraft-probe12-stages.exe`. The port starts at 47561.
