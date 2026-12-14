"""Probe 12 (14 Dec, #30733 x12, local only, never committed): probe 11's stage laps, plus laps inside the two
sheet-page stages that hold the frame, and the window's own stages from the runner the app really runs on.

Probe 11's laps are all kept, under the same names, so the tables line up. New laps run on a second timer (`p12`),
so each probe-11 stage is still one number and its new laps add up to it:
- `sheet_tools_hit` (the hover hit, every tool's block, the right-click and double-click blocks) as `t_*` laps;
- inside `view_tools::Canvas::show` (the select-and-drag tool, which paints a drag) as `vt_*` laps;
- `sheet_lit` (view states, the lit list, `paint_lit`) as `lit_*` laps;
- inside `Marks::paint_some`, only when `paint_lit` calls it, as `pl_*` laps and counts (`pl_n_*`: counts, not ms).
x11b printed no `PROBE11 E` line: the app runs on its own runner (`apps/solidcraft/src/own_runner.rs`, the default
unless SOLIDCRAFT_WINDOW_RUNNER=eframe or safe graphics), whose frame loop is `crates/window-gpu/src/runner.rs`, not
vendor eframe's `wgpu_integration.rs`. Probe 12 prints the E line from that runner instead, with the same fields.

Writes over the build worktree:
- crates/ui-egui/src/drawing_sheet_page.rs from the light worktree (the drag picture), probe 9's zoom file and drag
  lines, the phase file, probe 11's laps and the new t_* / lit_* laps; `paint_some`'s pl_* laps;
- crates/ui-egui/src/drawing_sheet_page/view_tools.rs: the vt_* laps;
- crates/ui-egui/src/probe11.rs (new) and its `pub mod` line in lib.rs; laps through `SolveApp::ui` and `cad_ui`;
- crates/ui-egui/src/panel_runtime/app.rs: laps through the workspace;
- apps/solidcraft/src/lib.rs (main.rs until main's 2a245f8696): the frame's logic pass;
- crates/window-gpu/src/runner.rs: one `PROBE11 E` line a main-window frame (prep, update, tess, paint, vsync).
The module and the line tags keep probe 11's names (`probe11`, `PROBE11 U`, `PROBE11 E`), so stage-table.py reads them.
Any anchor not found exactly once stops the script with exit 2, naming the file and the anchor, before a file is written.

14 Dec, the dimension drag (dim-drag-notes.md): a drag with a dimension in it still moves the design every frame
(`dim_view::drag_to` runs `drawing.object.move`), so the next frame extracts a new scene, lays the dimension out again,
assembles the sheet and rebuilds `Marks`. New laps for that path:
- `scene_for_frame` split: `sc_extract_first`, `sc_jobs_tick` (the dimension laid out again), `sc_extract_second`;
- `marks_build` around `Marks::for_sheet` (with `marks_rebuilt` = 1, a count), `ink_fresh` = 1 when the still sheet's
  kept ink is empty and so tessellated again (a count);
- `owns_drag` (the hit tests that decide who takes the pointer, run every frame before the scene is painted);
- in `dim_view::drag_to`: `dd_move_cmd` (the per-frame `drawing.object.move`) and `dd_undo_trim`, the flag
  `drag_dim_moved` or `drag_dim_rest`, `dd_moved` (a count), and one `PROBE dimdrag` stderr line a call;
- engine, through `drawing_scene::probe12` (atomics the window's line takes each frame): `eng_text_read`,
  `eng_text_alone`, `eng_text_drag` (the move's three steps in `text_moved`), `eng_edit_drawing` (the move's journal
  and undo push), `eng_dim_redraw` (`step_dimensions`' `draw_dimensions`), `eng_assemble` (extract's re-assembly
  arm), `eng_sheet_text` (extract's title block, notes, labels and tables read again for a new drawing).
Writes over the build worktree, as well as the files above: crates/ui-egui/src/dim_view.rs, crates/engine/src/drawing_scene.rs,
crates/engine/src/cmd/drawing_dimension.rs, crates/engine/src/cmd/drawing_object.rs.
usage: python -I probe12-make.py <sheet page source worktree> <build worktree>
14 Dec merged head: the run passes the build worktree as both (clean, at 6d104df6ea), so only committed content is used;
never the light worktree, whose uncommitted snap must not be built."""
import sys
from pathlib import Path

light, wt = Path(sys.argv[1]), Path(sys.argv[2])


def fail(message):
    print(f"PROBE12 ANCHOR FAILED: {message}", file=sys.stderr)
    sys.exit(2)


class Source:
    def __init__(self, path, text=None):
        self.path = path
        raw = text if text is not None else path.read_bytes().decode("utf-8")
        self.nl = "\r\n" if "\r\n" in raw else "\n"
        self.t = raw.replace("\r\n", "\n")

    def swap(self, old, new):
        n = self.t.count(old)
        if n != 1:
            fail(f"{self.path.name}: text {old[:90]!r} found {n} times")
        self.t = self.t.replace(old, new)

    def _line(self, anchor, start=None):
        """The one line equal to `anchor` (stripped); with `start`, the first one after the one line equal to `start`."""
        lines = self.t.split("\n")
        hits = [i for i, line in enumerate(lines) if line.strip() == anchor]
        if start is not None:
            _, s = self._line(start)
            hits = [i for i in hits if i > s][:1]
        if len(hits) != 1:
            where = f" after {start[:60]!r}" if start is not None else ""
            fail(f"{self.path.name}: line {anchor[:90]!r}{where} found {len(hits)} times")
        return lines, hits[0]

    def before(self, anchor, code, start=None):
        lines, i = self._line(anchor, start)
        pad = lines[i][: len(lines[i]) - len(lines[i].lstrip())]
        lines[i:i] = [pad + c for c in code.split("\n")]
        self.t = "\n".join(lines)

    def after(self, anchor, code, start=None):
        lines, i = self._line(anchor, start)
        pad = lines[i][: len(lines[i]) - len(lines[i].lstrip())]
        lines[i + 1:i + 1] = [pad + c for c in code.split("\n")]
        self.t = "\n".join(lines)

    def write(self, path=None):
        (path or self.path).write_bytes(self.t.replace("\n", self.nl).encode("utf-8"))


def lap(name):
    return f'crate::probe11::lap("{name}", &mut p11);'


def lap12(name, timer="p12"):
    return f'crate::probe11::lap("{name}", &mut {timer});'


# Every file is edited in memory first; nothing is written until every anchor has been found.
out = []

# The collector: probe 11's, plus the flag that limits paint_some's laps to paint_lit's call.
collector = '''//! PROBE 12 (local only, never committed): each frame's stage times, one stderr line a frame.
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

thread_local! {
    static STAGES: RefCell<Vec<(&'static str, f64)>> = const { RefCell::new(Vec::new()) };
    static FLAGS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static PHASE: RefCell<String> = const { RefCell::new(String::new()) };
    static INNER: Cell<bool> = const { Cell::new(false) };
}
static FRAME: AtomicU64 = AtomicU64::new(0);

pub fn add(name: &'static str, ms: f64) {
    STAGES.with(|s| s.borrow_mut().push((name, ms)));
}

pub fn add_since(name: &'static str, since: Instant) {
    add(name, since.elapsed().as_secs_f64() * 1000.0);
}

/// The time since `last` as `name`, and `last` moved to now.
pub fn lap(name: &'static str, last: &mut Instant) {
    let now = Instant::now();
    add(name, (now - *last).as_secs_f64() * 1000.0);
    *last = now;
}

/// Whether the marks being painted are paint_lit's (its laps are kept only then).
pub fn set_inner(on: bool) {
    INNER.with(|i| i.set(on));
}

pub fn inner() -> bool {
    INNER.with(|i| i.get())
}

pub fn flag(name: &'static str) {
    FLAGS.with(|f| f.borrow_mut().push(name));
}

/// The phase the capture script wrote to SOLIDCRAFT_PROBE_PHASE_FILE, then the file removed.
pub fn read_phase() {
    if let Some(file) = std::env::var_os("SOLIDCRAFT_PROBE_PHASE_FILE")
        && let Ok(text) = std::fs::read_to_string(&file)
    {
        let _ = std::fs::remove_file(&file);
        PHASE.with(|p| *p.borrow_mut() = text.trim().to_string());
    }
}

pub fn flush() {
    // The engine's stage times since the last frame (drawing_scene::probe12), only those that ran.
    for (slot, name) in solidcraft_engine::drawing_scene::probe12::NAMES.into_iter().enumerate() {
        let ms = solidcraft_engine::drawing_scene::probe12::take(slot);
        if ms > 0.0 {
            add(name, ms);
        }
    }
    let n = FRAME.fetch_add(1, Ordering::Relaxed);
    let stages = STAGES.with(|s| std::mem::take(&mut *s.borrow_mut()));
    let flags = FLAGS.with(|f| std::mem::take(&mut *f.borrow_mut()));
    let phase = PHASE.with(|p| p.borrow().clone());
    let mut line = format!("PROBE11 U n={n} phase={} flags={}", if phase.is_empty() { "-" } else { &phase }, if flags.is_empty() { "-".to_string() } else { flags.join(",") });
    for (name, ms) in stages {
        line.push_str(&format!(" {name}={ms:.3}"));
    }
    eprintln!("{line}");
}
'''

# ---- The sheet page: the light worktree's, probe 9's hooks, the phase file, probe 11's laps, then probe 12's.
page = Source(wt / "crates/ui-egui/src/drawing_sheet_page.rs", (light / "crates/ui-egui/src/drawing_sheet_page.rs").read_bytes().decode("utf-8"))
page.swap("""pub fn show(app: &mut SolveApp, ui: &mut egui::Ui) -> bool {
""", """pub fn show(app: &mut SolveApp, ui: &mut egui::Ui) -> bool {
    let mut p11 = std::time::Instant::now();
    let mut p12 = std::time::Instant::now();
    crate::probe11::read_phase();
    // PROBE (local only): a zoom written to the file SOLIDCRAFT_PROBE_ZOOM_FILE names is set, then the file removed.
    if let Some(file) = std::env::var_os("SOLIDCRAFT_PROBE_ZOOM_FILE")
        && let Ok(text) = std::fs::read_to_string(&file)
        && let Ok(zoom) = text.trim().parse::<f64>()
    {
        let _ = std::fs::remove_file(&file);
        let ctx = ui.ctx().clone();
        set_zoom(app, &ctx, zoom);
    }
    crate::probe11::lap("sheet_probe_files", &mut p11);
""")
page.swap("""            if self.paint_picture(ink, painter, clip, by, colours, ppp, options) {
                return;
            }""", """            if self.paint_picture(ink, painter, clip, by, colours, ppp, options) {
                eprintln!("PROBE dragsend picture");
                crate::probe11::flag("drag_picture");
                return;
            }""")
page.swap("""        let painted = in_order(&ink.meshes, &shown);
""", """        let painted = in_order(&ink.meshes, &shown);
        if only.is_some() {
            eprintln!("PROBE dragsend runs {} of {} (meshes)", shown.len(), ink.runs.len());
            crate::probe11::flag("drag_meshes");
        }
""")
page.swap("""            let image = egui::ColorImage::new(size, picture_of(meshes, origin, size, ppp));""",
          """            let made = std::time::Instant::now();
            let image = egui::ColorImage::new(size, picture_of(meshes, origin, size, ppp));
            crate::probe11::add_since("picture_draw", made);
            eprintln!("PROBE picture {}x{} drawn in {:.1} ms", size[0], size[1], made.elapsed().as_secs_f64() * 1000.0);""")

# Probe 11's laps, unchanged.
nav = "let input = crate::navigation::handle(app, ui, canvas, &response, crate::navigation::NavCaps { orbit: false, pick: false });"
page.before(nav, lap("sheet_scene"))
page.after(nav, lap("sheet_nav"))
page.before("let painter = ui.painter().with_clip_rect(canvas.intersect(ui.clip_rect()));", lap("sheet_marks_cache"))
paint = "marks.paint(&painter, &at, visible, colours, ppp as f32, &page.pictures);"
page.before(paint, lap("sheet_paper"))
page.after(paint, lap("sheet_paint"))
view_states = "let (states, state_words) = view_states(&painter, &at, &view.views, &view.stale, &view.objects);"
paint_lit = "marks.paint_lit(&painter, &at, visible, ppp as f32, &app.drawing_workspace.page.pictures, &view.objects, &lit, t.accent);"
# sheet_tools_hit ends where sheet_lit's span starts; p12 restarts there so the lit_* laps count from it.
page.before(view_states, lap("sheet_tools_hit") + "\np12 = std::time::Instant::now();")
# sheet_lit's lap goes in first, so probe 12's lines after paint_lit (added below) sit between paint_lit and it.
page.after(paint_lit, lap("sheet_lit"))
page.before("let encode = solidcraft_engine::doc::ids::encode;", lap("sheet_rest"))
toasts = "crate::viewport::transient_messages(app, ui, canvas, None);"
page.before(toasts, lap("sheet_inspect_json"))
page.after(toasts, lap("sheet_toasts"))

# Probe 12, the sheet_tools_hit span (from sheet_paint's lap to view_states): each lap follows its block.
page.before('crate::scenario::publish_rect("sheet:paper", sheet_rect);', "p12 = std::time::Instant::now();")
page.before("let placement_painter = painter.with_clip_rect(sheet_rect.intersect(painter.clip_rect()));", lap12("t_hover_pos"))
page.after("owns_tools && crate::drawing_workspace::placement::on_sheet(app, &placement_painter, at, &drawing, sheet, on_paper, response.clicked());",
           lap12("t_placement"))
page.before("let placing_break = owns_tools && crate::drawing_workspace::placing_break(app);", lap12("t_detail"))
page.before("let placing_note = owns_tools && crate::drawing_workspace::placing_note(app);", lap12("t_break"))
page.before("// Read before the tool runs, as the note's: the click that places a list opens its panel, and", lap12("t_note"))
page.before("// A GD&T tool picks what it controls, then places it; an open editor draws its changes.", lap12("t_parts_list"))
page.before("let placing_dimension = owns_tools && crate::drawing_workspace::placing_dimension(app);", lap12("t_gdt"))
# The annotation hit (what is placed under the pointer, for the Dimension tool).
page.before("if placing_dimension", lap12("t_annotation_hit"))
page.before("// With the tool in hand a double-click on a placed dimension's text edits it where it is, as", lap12("t_dimension"))
page.before("let placing = placing", lap12("t_dimension_dblclick"))
page.before("view_tools::Canvas {", lap12("t_placing_any"))
# The select-and-drag tool (view_tools::Canvas::show): starts a drag and paints it; vt_* laps inside.
page.after(".show(app, ui, placing);", lap12("t_view_tools"))
page.before("let selected_balloon = view_tools::sole_selected_balloon(app, &drawing);", lap12("t_box_select"))
# The hover hit: the balloon tip, `drawing_scene::hit`, the page's hover and drawn_at.
page.before("// A right-click, as in the model and a sketch: it finishes the tool in hand, or else opens the", lap12("t_hover_hit"))
page.swap("""            crate::context_menu::open(app, point, held);
        }
    }
    if owns_tools
        && response.double_clicked()
        && !placing
        && let Some(hit) = hit
""", """            crate::context_menu::open(app, point, held);
        }
    }
    crate::probe11::lap("t_right_click", &mut p12);
    if owns_tools
        && response.double_clicked()
        && !placing
        && let Some(hit) = hit
""")
page.before("// A text cell of the title block likewise: what it shows is typed where it is.", lap12("t_double_click"))
page.swap("""        crate::drawing_workspace::edit_title_cell(app, sheet, point, at);
    }
    if owns_tools {
        crate::dim_view::show_sheet_editor(app, ui.ctx());
    }
""", """        crate::drawing_workspace::edit_title_cell(app, sheet, point, at);
    }
    crate::probe11::lap("t_title_cell", &mut p12);
    if owns_tools {
        crate::dim_view::show_sheet_editor(app, ui.ctx());
    }
    crate::probe11::lap("t_sheet_editor", &mut p12);
""")

# Probe 12, the sheet_lit span (view_states to paint_lit).
page.after(view_states, lap12("lit_view_states"))
page.after("let mut lit = view_tools::selected(app, drawing.id);", lap12("lit_selected"))
page.before("if !lit.is_empty()", lap12("lit_build") + '\ncrate::probe11::add("lit_n_objects", lit.len() as f64);')
page.before(paint_lit, "crate::probe11::set_inner(true);\np12 = std::time::Instant::now();")
page.after(paint_lit, "crate::probe11::set_inner(false);\n" + lap12("lit_paint_lit"))

# Inside paint_some, when paint_lit called it: the lines' and fills' time (one clock read per mark, the group walk
# counted with the mark after it), the loop's end and the last fill mesh, the shapes handed to the painter.
# What is left of lit_paint_lit is the bare-view boxes after them.
page.after("let hair = 1.0 / ppp.max(0.1);", """let p12_on = crate::probe11::inner();
let mut p12_last = std::time::Instant::now();
let (mut p12_lines, mut p12_fills, mut p12_n_lines, mut p12_n_fills) = (0.0f64, 0.0f64, 0usize, 0usize);""", start="fn paint_some(")
page.swap("""                Mark::Line { .. } | Mark::Fill { .. } => ink_mark(&mut shapes, &mut mesh, mark, at, visible, ink, hair),
""", """                Mark::Line { .. } | Mark::Fill { .. } => {
                    ink_mark(&mut shapes, &mut mesh, mark, at, visible, ink, hair);
                    if p12_on {
                        let now = std::time::Instant::now();
                        let ms = (now - p12_last).as_secs_f64() * 1000.0;
                        if matches!(mark, Mark::Line { .. }) {
                            p12_lines += ms;
                            p12_n_lines += 1;
                        } else {
                            p12_fills += ms;
                            p12_n_fills += 1;
                        }
                        p12_last = now;
                    }
                }
""")
page.before("painter.extend(shapes);", """if p12_on {
    crate::probe11::lap("pl_loop_end", &mut p12_last);
    crate::probe11::add("pl_lines", p12_lines);
    crate::probe11::add("pl_fills", p12_fills);
    crate::probe11::add("pl_n_lines", p12_n_lines as f64);
    crate::probe11::add("pl_n_fills", p12_n_fills as f64);
    crate::probe11::add("pl_n_shapes", shapes.len() as f64);
}""", start="fn paint_some(")
page.after("painter.extend(shapes);", 'if p12_on {\n    crate::probe11::lap("pl_extend", &mut p12_last);\n}', start="fn paint_some(")

# The dimension drag (14 Dec): the scene's three steps, the marks rebuilt, the still sheet's ink tessellated again.
page.swap("""    drawing_scene::extract(&mut app.session, sheet)?;
    let working = crate::drawing_jobs::tick(app);
    let view = drawing_scene::extract(&mut app.session, sheet)?;
""", """    let p12s = std::time::Instant::now();
    drawing_scene::extract(&mut app.session, sheet)?;
    crate::probe11::add_since("sc_extract_first", p12s);
    let p12s = std::time::Instant::now();
    let working = crate::drawing_jobs::tick(app);
    crate::probe11::add_since("sc_jobs_tick", p12s);
    let p12s = std::time::Instant::now();
    let view = drawing_scene::extract(&mut app.session, sheet)?;
    crate::probe11::add_since("sc_extract_second", p12s);
""")
page.swap("""        page.marks = Some(Marks::for_sheet(&view.scene, view.generation, tolerance, detail, page.marks.take()));
""", """        let p12m = std::time::Instant::now();
        page.marks = Some(Marks::for_sheet(&view.scene, view.generation, tolerance, detail, page.marks.take()));
        crate::probe11::add_since("marks_build", p12m);
        crate::probe11::add("marks_rebuilt", 1.0);
""")
page.before("self.paint_kept(&mut kept, painter, at, visible, colours, ppp, None, false, KeptAs::Meshes);",
            'crate::probe11::add("ink_fresh", if kept.is_none() { 1.0 } else { 0.0 });')
out.append(page)

# ---- The select-and-drag tool: the drag-start chain, the detail region, the sheet drag's move and its preview.
vt = Source(wt / "crates/ui-egui/src/drawing_sheet_page/view_tools.rs")
vt.after("let mut state = std::mem::take(&mut app.drawing_workspace.page.view_tools);", "let mut p12v = std::time::Instant::now();")
vt.before("if let Some(region) = state.region {", lap12("vt_drag_start", "p12v"))
vt.before("if dragging_dimension() {", lap12("vt_region", "p12v"), start="if let Some(region) = state.region {")
vt.before("if self.response.drag_stopped() || !ui.input(|input| input.pointer.primary_down()) {", lap12("vt_drag_to", "p12v"))
vt.before("app.drawing_workspace.page.view_tools = state;", lap12("vt_drag_preview", "p12v"))
# The hit tests that decide each frame whether the sheet's tools or navigation take the pointer.
vt.swap("""    let tool = drawing_workspace::placing_dimension(app);
    !matches!(app.viewport.nav,""", """    let tool = drawing_workspace::placing_dimension(app);
    let p12o = std::time::Instant::now();
    let p12r = !matches!(app.viewport.nav,""")
vt.swap("""                        .is_some_and(|(hit, pointer)| !tool || in_tool(app, &hit, pointer, HOVER_BAND / at.scale)))))
}""", """                        .is_some_and(|(hit, pointer)| !tool || in_tool(app, &hit, pointer, HOVER_BAND / at.scale)))));
    crate::probe11::add_since("owns_drag", p12o);
    p12r
}""")
out.append(vt)

# ---- A drag with a dimension in it (dim_view::drag_to): the move run every frame, and its undo trim.
dv = Source(wt / "crates/ui-egui/src/dim_view.rs")
drag_to = "pub fn drag_to(app: &mut SolveApp, to: Vec2) {"
dv.after("let encode = solidcraft_engine::doc::ids::encode;", "let p12d = std::time::Instant::now();", start=drag_to)
dv.before("// Each step keeps the design as it was before it: the first, from before the drag, undoes it all.", """crate::probe11::add_since("dd_move_cmd", p12d);
let p12_moved = step.x != 0.0 || step.y != 0.0;
crate::probe11::flag(if p12_moved { "drag_dim_moved" } else { "drag_dim_rest" });
crate::probe11::add("dd_moved", if p12_moved { 1.0 } else { 0.0 });
eprintln!("PROBE dimdrag moved={}", u8::from(p12_moved));
let p12d = std::time::Instant::now();""")
dv.after("app.session.undo.truncate(drag.depth + 1);", 'crate::probe11::add_since("dd_undo_trim", p12d);', start=drag_to)
out.append(dv)

# ---- The engine (14 Dec): stage times kept in atomics, taken by the window's line (probe11::flush).
ds = Source(wt / "crates/engine/src/drawing_scene.rs")
ds.before("/// Sheet `sheet` of the drawing open, as the provider last drew it: at once, as nothing is drawn", """/// PROBE 12 (local only, never committed): engine stage times, summed in nanoseconds until the
/// window's probe line takes them.
pub mod probe12 {
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Each slot's name on the probe line.
    pub const NAMES: [&str; 7] = ["eng_text_read", "eng_text_alone", "eng_text_drag", "eng_edit_drawing", "eng_dim_redraw", "eng_assemble", "eng_sheet_text"];
    static SLOTS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

    /// The time since `since` added to `slot`.
    pub fn add(slot: usize, since: web_time::Instant) {
        if let Some(sum) = SLOTS.get(slot) {
            sum.fetch_add(u64::try_from(since.elapsed().as_nanos()).unwrap_or(u64::MAX), Ordering::Relaxed);
        }
    }

    /// `slot`'s sum in ms, and the slot emptied.
    pub fn take(slot: usize) -> f64 {
        SLOTS.get(slot).map_or(0.0, |sum| sum.swap(0, Ordering::Relaxed) as f64 / 1e6)
    }
}
""")
ds.swap("""        None => {
            let cells = cell_texts(s, &d, sheet);
""", """        None => {
            let p12t = web_time::Instant::now();
            let cells = cell_texts(s, &d, sheet);
""")
ds.before("(cells, Arc::new(text), Arc::new(notes), Arc::new(labels), Arc::new(tables), pending)", "probe12::add(6, p12t);")
ds.swap("""            _ => {
                // Views and annotations no longer in the drawing are forgotten: each holds a world state.
""", """            _ => {
                let p12a = web_time::Instant::now();
                // Views and annotations no longer in the drawing are forgotten: each holds a world state.
""")
ds.after("let generation = GENERATION.fetch_add(1, Ordering::Relaxed).wrapping_add(1);", "probe12::add(5, p12a);")
ds.swap("""    let lines = draw_dimensions(s, Some(&mut ViewSessions::new(s)), d, &these, |_| frame, shape, false);
""", """    let p12d = web_time::Instant::now();
    let lines = draw_dimensions(s, Some(&mut ViewSessions::new(s)), d, &these, |_| frame, shape, false);
    probe12::add(4, p12d);
""")
out.append(ds)

# ---- `drawing.object.move` on a dimension: its text placed by `text_moved` (read, laid out alone, dragged), then the edit.
dd = Source(wt / "crates/engine/src/cmd/drawing_dimension.rs")
text_moved = "pub(super) fn text_moved(s: &Session, d: &Drawing, id: u64, by: Vec2, cmd: &str) -> Result<(f64, TextPlace)> {"
dd.after(text_moved, "    let p12t = web_time::Instant::now();")
dd.before("let (paper, centre, _) = alone_on_sheet(s, d, dimension, &r).map_err(|why| bad(cmd, why.unwrap_or_else(|| NO_PLACE.to_owned())))?;",
          "crate::drawing_scene::probe12::add(0, p12t);\nlet p12t = web_time::Instant::now();")
dd.swap("""    drag_on_sheet(s, d, id, Drag::Text(text + by), cmd)
}
""", """    crate::drawing_scene::probe12::add(1, p12t);
    let p12t = web_time::Instant::now();
    let p12r = drag_on_sheet(s, d, id, Drag::Text(text + by), cmd);
    crate::drawing_scene::probe12::add(2, p12t);
    p12r
}
""")
out.append(dd)

ob = Source(wt / "crates/engine/src/cmd/drawing_object.rs")
ob.swap("""    if !moved.is_empty() {
        s.edit_drawing(MOVE, |slot| {
            *slot = d;
            Ok(())
        })?;
    }
""", """    if !moved.is_empty() {
        let p12e = web_time::Instant::now();
        s.edit_drawing(MOVE, |slot| {
            *slot = d;
            Ok(())
        })?;
        crate::drawing_scene::probe12::add(3, p12e);
    }
""")
out.append(ob)

# ---- SolveApp::ui and cad_ui (probe 11's).
lib = Source(wt / "crates/ui-egui/src/lib.rs")
lib.before("pub mod preview;", "pub mod probe11;")
lib.after("pub fn ui(&mut self, ui: &mut egui::Ui) {", "let mut p11 = std::time::Instant::now();")
lib.before("let t0 = now_ms();", lap("ui_pre"), start="pub fn ui(&mut self, ui: &mut egui::Ui) {")
lib.before("self.cad_ui(ui, &mut report_input);", lap("ui_text_input"), start="pub fn ui(&mut self, ui: &mut egui::Ui) {")
lib.after("self.cad_ui(ui, &mut report_input);", lap("cad_ui"), start="pub fn ui(&mut self, ui: &mut egui::Ui) {")
lib.before("self.frame_ms = now_ms() - t0;", lap("ui_after_cad"), start="pub fn ui(&mut self, ui: &mut egui::Ui) {")
lib.after("self.view_windows.opening_host(opening_host);", lap("ui_post") + "\ncrate::probe11::flush();", start="pub fn ui(&mut self, ui: &mut egui::Ui) {")
lib.before("self.universal_workspace_ui(ui);", "let p11w = std::time::Instant::now();")
lib.after("self.universal_workspace_ui(ui);", 'crate::probe11::add_since("workspace", p11w);')
out.append(lib)

# ---- The workspace (probe 11's).
ws = Source(wt / "crates/ui-egui/src/panel_runtime/app.rs")
ws.after("pub(crate) fn universal_workspace_ui(&mut self, ui: &mut egui::Ui) {", "let mut p11 = std::time::Instant::now();")
ws.before("self.shell.content = Some(render_domain);", lap("ws_pre"))
ws.before("self.show_workspace(&mut scene);", lap("ws_preview"))
ws.after("self.show_workspace(&mut scene);", lap("ws_page"))
ws.before("crate::status_bar::show(self, ui);", lap("ws_between"))
ws.after("crate::status_bar::show(self, ui);", lap("ws_status_bar"))
ws.after("crate::toolbar::toolbar(self, ui);", lap("ws_ribbon"))
ws.before("// Legacy drawing chrome needs the measured ribbon and Browser bounds.", lap("ws_panels"))
ws.before("crate::drawing_workspace::show_add_sheet(self, ui.ctx());", lap("ws_drawing_chrome"))
ws.after("crate::drawing_workspace::tool_card(self, ui.ctx());", lap("ws_tool_cards"))
out.append(ws)

# ---- The app's logic pass (probe 11's). Main's 2a245f8696 moved the app from main.rs into lib.rs (main.rs is gone;
# src/bin/solidcraft.rs calls `solidcraft::run`), so the anchor is now in lib.rs.
main = Source(wt / "apps/solidcraft/src/lib.rs")
main.before("self.solve.logic(ctx);", "let p11 = std::time::Instant::now();")
main.after("self.solve.logic(ctx);", 'solidcraft_ui_egui::probe11::add_since("logic", p11);')
out.append(main)

# ---- The window's runner (the app's default, `own_runner`): the main window's prep, update (logic + ui + egui's end
# of pass), tessellation, paint and vsync, printed after its paint as eframe's line was meant to be. `paint` hands
# `finish` the pass's prep and update through a thread-local; only the main window's pass sets it, so a pop-out's or an
# immediate viewport's `finish` prints nothing.
rn = Source(wt / "crates/window-gpu/src/runner.rs")
rn.after("use crate::painter::Painter;", """// PROBE 12 (local only): the main window's prep and update, from `paint` to `finish`.
thread_local! {
    static P12_PASS: std::cell::Cell<Option<(f64, f64)>> = const { std::cell::Cell::new(None) };
}""")
rn.after("fn paint(&mut self, event_loop: &ActiveEventLoop, id: ViewportId) {", "let p12_t = std::time::Instant::now();")
rn.before("let output = match &ui_cb {", "let p12_prep = p12_t.elapsed().as_secs_f64() * 1000.0;\nlet p12_t = std::time::Instant::now();",
          start="fn paint(&mut self, event_loop: &ActiveEventLoop, id: ViewportId) {")
rn.before("// The app answers a close with `ViewportCommand::CancelClose` in the same pass.",
          "let p12_update = p12_t.elapsed().as_secs_f64() * 1000.0;\nif root {\n    P12_PASS.with(|p| p.set(Some((p12_prep, p12_update))));\n}")
rn.swap("""                let clipped = self.ctx.tessellate(shapes, pixels_per_point);
""", """                let p12_shapes = shapes.len();
                let p12_t = std::time::Instant::now();
                let clipped = self.ctx.tessellate(shapes, pixels_per_point);
                let p12_tess = p12_t.elapsed().as_secs_f64() * 1000.0;
""")
rn.swap("""                self.painter.paint_and_update_textures(id, pixels_per_point, clear, &clipped, &mut viewport.pending_delta, screenshots, &window);
""", """                let p12_t = std::time::Instant::now();
                let p12_vsync = self.painter.paint_and_update_textures(id, pixels_per_point, clear, &clipped, &mut viewport.pending_delta, screenshots, &window);
                if let Some((p12_prep, p12_update)) = P12_PASS.with(|p| p.take()) {
                    eprintln!(
                        "PROBE11 E prep={:.3} update={:.3} tess={:.3} paint={:.3} vsync={:.3} shapes={} prims={}",
                        p12_prep,
                        p12_update,
                        p12_tess,
                        p12_t.elapsed().as_secs_f64() * 1000.0,
                        f64::from(p12_vsync) * 1000.0,
                        p12_shapes,
                        clipped.len()
                    );
                }
""")
out.append(rn)

# Every anchor was found: write.
(wt / "crates/ui-egui/src/probe11.rs").write_text(collector, encoding="utf-8")
for source in out:
    source.write()
print("probe 12 written: sheet page, view_tools.rs, dim_view.rs, probe11.rs, lib.rs, panel_runtime/app.rs, the app's lib.rs, window-gpu runner.rs, "
      "engine drawing_scene.rs, cmd/drawing_dimension.rs, cmd/drawing_object.rs")
