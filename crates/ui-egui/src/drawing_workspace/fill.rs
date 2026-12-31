//! The Hatch tool (#19046): the closed shape of a sketch under the pointer lights up, on the sheet's own
//! sketches and on its views', and a click fills it with the window's paint. A shape filled already takes
//! the paint instead of a second fill over the first. A selected fill shows the same window, where a
//! change of its paint counts at once, and can take the next click for another shape of its sketch. Every
//! click and every change is one `drawing.sketch.fill` or `drawing.fill.edit`.
use std::borrow::Cow;

use cad_values::{Region2, Vec2};
use serde_json::{Value, json};
use solidcraft_engine::doc::drawing::hatch::{Pattern, within_a_turn};
use solidcraft_engine::doc::drawing::{Drawing, FillPaint, Units};
use solidcraft_engine::doc::{WholeProfileBoundary, expr, ids};
use solidcraft_engine::drawing_scene::{
    self, FillState, FillTarget, NO_FILL_REGION, NO_LINES, SheetView, SketchState, TOO_MANY_HOLES, TOO_MANY_LINES, UNCERTIFIED_FILL_REGION,
};
use solidcraft_engine::geom::paper::line::LineKind;
use solidcraft_engine::geom::paper::{Group, Item, ObjectKind, Scene};
use solidcraft_engine::io::{self, PatUnits};
use solidcraft_theme::Tokens;

use super::close_panel;
use super::hatch_window::{self, Asked, Controls, Note, Patterns, Pictures};
use crate::{
    SolveApp,
    drawing_sheet_page::{Marks, OnScreen},
};

/// How finely the lit shape is flattened, on paper, as the other tools' previews are.
const PREVIEW_TOLERANCE_MM: f64 = 0.01;
/// How much of the accent colour the lit shape keeps, so the lines under it still show.
const LIT: f32 = 0.35;

/// How a pattern's lines are drawn, as the window has it set.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lines {
    /// None until one is set: the drawing's thin line.
    width_mm: Option<f64>,
    scale: f64,
    angle_deg: f64,
}

impl Default for Lines {
    fn default() -> Self {
        Self { width_mm: None, scale: 1.0, angle_deg: 0.0 }
    }
}

/// What a fill can be painted with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Choice {
    Solid,
    /// A built-in pattern, by the name `drawing.sketch.fill` takes.
    #[default]
    Lines45,
    CrossHatch,
    /// A pattern saved in the drawing, by its id.
    Saved(u64),
}

impl Choice {
    /// `paint` as the window shows it, with its lines.
    fn of(drawing: &Drawing, paint: &FillPaint) -> (Self, Option<Lines>) {
        let FillPaint::Hatch { pattern, pen_width_mm, scale, angle_deg } = paint else { return (Self::Solid, None) };
        (Self::saved(drawing, *pattern), Some(Lines { width_mm: Some(*pen_width_mm), scale: *scale, angle_deg: *angle_deg }))
    }

    /// Pattern `id` of the drawing: a snapshot of a built-in is that built-in.
    fn saved(drawing: &Drawing, id: u64) -> Self {
        drawing.hatch_pattern(id).and_then(|saved| Self::built_in(&saved.pattern)).unwrap_or(Self::Saved(id))
    }

    pub(super) fn built_in(pattern: &Pattern) -> Option<Self> {
        if *pattern == Pattern::lines_45() {
            Some(Self::Lines45)
        } else if *pattern == Pattern::cross_hatch() {
            Some(Self::CrossHatch)
        } else {
            None
        }
    }

    /// Its pattern; none for a solid one, or one that `drawing` no longer has.
    pub(super) fn pattern(self, drawing: &Drawing) -> Option<Cow<'_, Pattern>> {
        match self {
            Self::Solid => None,
            Self::Lines45 => Some(Cow::Owned(Pattern::lines_45())),
            Self::CrossHatch => Some(Cow::Owned(Pattern::cross_hatch())),
            Self::Saved(id) => drawing.hatch_pattern(id).map(|saved| Cow::Borrowed(&saved.pattern)),
        }
    }

    /// The paint `drawing.sketch.fill` and `drawing.fill.edit` take, with `lines`, `thin_mm` wide where no width
    /// is set.
    fn paint(self, lines: Lines, thin_mm: f64) -> Value {
        let (kind, pattern) = match self {
            Self::Solid => return json!({"kind": "solid"}),
            Self::Lines45 => ("builtin_hatch", "lines_45".to_owned()),
            Self::CrossHatch => ("builtin_hatch", "cross_hatch".to_owned()),
            Self::Saved(pattern) => ("hatch", ids::encode(pattern)),
        };
        let Lines { width_mm, scale, angle_deg } = lines;
        json!({"kind": kind, "pattern": pattern, "pen_width_mm": width_mm.unwrap_or(thin_mm), "scale": scale, "angle_deg": angle_deg})
    }
}

/// What the window holds, for the fill it shows (none while filling).
#[derive(Default)]
pub(super) struct Draft {
    fill: Option<u64>,
    /// The fill's paint as it was last read: a change of it, by the window, an undo or anyone, is read again.
    read: Option<FillPaint>,
    choice: Choice,
    lines: Lines,
    /// The control being typed in or dragged on the last frame.
    setting: Option<&'static str>,
    /// Whether that one is dragged: the hatch on the sheet follows it.
    dragging: bool,
    dragged: Option<Dragged>,
    /// Why the fill can't be seen on the sheet, as the last frame drew it.
    says: Option<&'static str>,
    query: String,
    pictures: Pictures,
    /// The next click gives the fill another shape of its sketch.
    picking: bool,
    /// The shape under the pointer while filling or `picking`.
    under: Option<Under>,
    /// Whether the fill's shape is gone from its sketch, as read at a revision.
    lost: Option<(u64, bool)>,
}

/// The selected hatch as a drag of its scale, angle or line width makes it, before the drawing has it.
struct Dragged {
    paint: FillPaint,
    /// The last one that could be drawn; none when none could.
    marks: Option<Marks>,
    /// Why `paint` can't be seen.
    says: Option<&'static str>,
    /// The shape and the pattern's origin it was worked out for. Not the number of the sheet's drawing: that is a
    /// new one on each frame while two sheets are shown side by side.
    region: Region2,
    origin_mm: Vec2,
}

/// The shape found at a paper point, and what lights it.
struct Under {
    point: Vec2,
    /// The design and the sheet as they were when it was found ([`drawing_scene::drawn_serial`]).
    at: (u64, u64),
    found: Result<(FillTarget, Marks), String>,
}

/// The width a new pattern's lines have: the drawing's thin line, as hatching is drawn (ISO 128).
fn thin_line_mm(app: &SolveApp, drawing: &Drawing) -> f64 {
    let sheet = crate::drawing_sheet_page::active_sheet(app).and_then(|id| drawing.sheets.iter().find(|sheet| sheet.id == id));
    LineKind::Thin.width_mm(sheet.and_then(|sheet| sheet.line_group).unwrap_or(drawing.line_group))
}

/// The words that `why` ends with, one of those the engine tells a person of a hatch that can't be seen: a
/// command's refusal names the command and the fill before them.
fn unseen(why: &str) -> Option<&'static str> {
    [TOO_MANY_HOLES, TOO_MANY_LINES, NO_LINES].into_iter().find(|words| why.ends_with(words))
}

/// Why a shape can't be found or filled, in the app's language where the engine names the reason.
pub(crate) fn refusal(why: String) -> String {
    match unseen(&why).unwrap_or(&why) {
        NO_FILL_REGION => tr!("ui.drawing_fill_tool.no_shape").to_string(),
        UNCERTIFIED_FILL_REGION => tr!("ui.drawing_fill_tool.not_whole").to_string(),
        TOO_MANY_HOLES => tr!("ui.drawing_fill_tool.too_many_holes").to_string(),
        TOO_MANY_LINES => tr!("ui.drawing_fill_tool.too_many_lines").to_string(),
        NO_LINES => tr!("ui.drawing_fill_tool.no_lines").to_string(),
        _ => crate::i18n::tr_engine_error(&why),
    }
}

/// Whether the next click gives the selected fill another shape.
pub(super) fn picking(app: &SolveApp) -> bool {
    app.drawing_workspace.fill.as_ref().is_some_and(|draft| draft.picking)
}

/// Opens fill `fill`'s window with the next click picking another shape for it.
pub(crate) fn pick_another_shape(app: &mut SolveApp, fill: u64) {
    super::edit_object(app, "fill", fill);
    if super::fill_shown(app) == Some(fill) {
        app.drawing_workspace.fill = Some(Draft { fill: Some(fill), picking: true, ..Draft::default() });
    }
}

/// Keeps the selected fill's shape after all, with its window open. Whether another was being picked.
pub(super) fn stop_picking(app: &mut SolveApp) -> bool {
    let Some(draft) = app.drawing_workspace.fill.as_mut().filter(|draft| draft.picking) else { return false };
    draft.picking = false;
    draft.under = None;
    true
}

pub(super) fn window(app: &mut SolveApp, ctx: &egui::Context, selected: Option<u64>) {
    let Ok(drawing) = app.session.drawing("drawing.inspect").cloned() else { return };
    let paint = selected.and_then(|id| drawing.sheet_fill(id)).map(|fill| fill.paint.clone());
    if selected.is_some() && paint.is_none() {
        close_panel(app);
        return;
    }
    let draft = app.drawing_workspace.fill.take().filter(|draft| draft.fill == selected);
    let mut draft = draft.unwrap_or_else(|| Draft { fill: selected, ..Draft::default() });
    let (painted, set) = paint.as_ref().map_or((None, None), |paint| {
        let (choice, lines) = Choice::of(&drawing, paint);
        (Some(choice), lines)
    });
    if draft.read != paint {
        draft.choice = painted.unwrap_or_default();
        // A solid fill has no lines: those set before wait for the next pattern.
        draft.lines = set.unwrap_or(draft.lines);
        draft.read = paint;
    }
    if matches!(draft.choice, Choice::Saved(id) if drawing.hatch_pattern(id).is_none()) {
        draft.choice = Choice::default();
    }
    let lost = selected.is_some_and(|fill| !draft.picking && shape_lost(app, &mut draft, fill));
    let thin_mm = thin_line_mm(app, &drawing);
    let shown_mm = draft.lines.width_mm.unwrap_or(thin_mm);
    let says = draft.dragged.as_ref().filter(|_| draft.dragging).map_or(draft.says, |dragged| dragged.says);
    let touching = draft.choice.pattern(&drawing).is_some_and(|pattern| pattern.lines_touch(draft.lines.scale, shown_mm));
    let note = match selected {
        Some(_) if draft.picking => Some(Note::Hint(tr!("ui.drawing_fill_tool.pick_shape").to_string())),
        Some(_) if lost => Some(Note::Hint(tr!("ui.drawing_fill_tool.lost").to_string())),
        None if !has_sketch(app, &drawing) => Some(Note::Hint(tr!("ui.drawing_fill_tool.no_sketch", command = tr!("cmd.drawing.sheet_sketch")))),
        Some(_) if let Some(says) = says => Some(Note::Unseen(refusal(says.into()))),
        _ if touching => Some(Note::Warning(tr!("ui.drawing_fill_tool.lines_touch").to_string())),
        Some(_) => None,
        None => Some(Note::Hint(tr!("ui.drawing_fill_tool.pick").to_string())),
    };
    let mut controls = Controls {
        width_mm: shown_mm,
        scale: draft.lines.scale,
        angle_deg: draft.lines.angle_deg,
        lines: draft.choice != Choice::Solid,
        deletes: selected.is_some(),
        setting: None,
        dragging: false,
        delete: false,
    };
    let (mut asked, mut mend) = (None, false);
    let rows = crate::drawing_fill_tool_panel::Rows {
        note: note.as_ref(),
        mend: lost.then_some(&mut mend),
        patterns: Patterns { drawing: &drawing, picked: draft.choice, pictures: &draft.pictures },
        query: &mut draft.query,
        asked: &mut asked,
    };
    let closed = crate::drawing_fill_tool_panel::window(app, ctx, selected.is_none(), rows, |ui| {
        // Its own for each fill, so what is typed for one never lands in the next.
        ui.push_id(selected, |ui| hatch_window::controls(ui, &mut controls));
    });
    if controls.width_mm != shown_mm {
        draft.lines.width_mm = Some(controls.width_mm);
    }
    draft.lines.scale = controls.scale;
    // While it is typed the angle stays as it is: 40 on the way to 400 is not 40.
    draft.lines.angle_deg = if controls.setting.is_some() { controls.angle_deg } else { within_a_turn(controls.angle_deg) };
    if mend {
        draft.picking = true;
    }
    if app.esc_handled {
        // Esc drops what is still being typed or dragged.
        draft.lines = set.unwrap_or(draft.lines);
    }
    let choice = draft.choice;
    // Each control counts when it is left, also for the next one.
    let left = controls.setting.is_none() || (draft.setting.is_some() && controls.setting != draft.setting);
    let unsaved = left && set.is_some_and(|set| set != draft.lines);
    draft.setting = controls.setting;
    draft.dragging = controls.dragging && !app.esc_handled;
    if draft.dragging && draft.dragged.as_ref().map(|dragged| &dragged.paint) != draft.dragged_paint().as_ref() {
        // The sheet draws it on its next frame.
        ctx.request_repaint();
    }
    app.drawing_workspace.fill = Some(draft);
    // The first Esc only keeps the fill's shape; the next closes the window.
    if closed && app.esc_handled && stop_picking(app) {
        return;
    }
    if unsaved {
        paint_with(app, choice);
    }
    match asked {
        Some(Asked::Paint(choice)) => paint_with(app, choice),
        Some(Asked::File) => from_file(app),
        Some(Asked::Delete(pattern)) => {
            if let Err(why) = app.run("drawing.pattern.delete", json!({"pattern": ids::encode(pattern)})) {
                app.set_status(refusal(why), true);
            }
        }
        None => {}
    }
    if unsaved || asked.is_some() {
        ctx.request_repaint();
    }
    let deleted = selected.filter(|_| controls.delete).map(|fill| app.run("drawing.fill.delete", json!({"fill": ids::encode(fill)})));
    match deleted {
        Some(Err(why)) => app.set_status(refusal(why), true),
        Some(Ok(_)) => {
            close_panel(app);
        }
        None if closed => {
            close_panel(app);
        }
        None => {}
    }
}

impl Draft {
    /// The selected hatch's paint as its lines are set in the window.
    fn dragged_paint(&self) -> Option<FillPaint> {
        let Some(FillPaint::Hatch { pattern, pen_width_mm, .. }) = &self.read else { return None };
        let Lines { width_mm, scale, angle_deg } = self.lines;
        let pen_width_mm = width_mm.unwrap_or(*pen_width_mm);
        Some(FillPaint::Hatch { pattern: *pattern, pen_width_mm, scale, angle_deg: within_a_turn(angle_deg) })
    }
}

/// The fill that [`paint_dragged`] draws instead of the sheet `view`, one of its own, in the window of `ctx`.
/// The view whose tools are in use, `owns`, first works it out for the window ([`work_out`]). Any other view, of
/// this sheet or another, only shows what that one made.
pub(crate) fn follow_sheet(app: &mut SolveApp, ctx: &egui::Context, owns: bool, view: &SheetView) -> Option<u64> {
    let mut draft = app.drawing_workspace.fill.take()?;
    let shown = draft.fill.and_then(|fill| view.fills.iter().find(|state| state.fill == fill));
    if owns {
        let dragged = draft.dragged.is_some();
        work_out(app, &mut draft, shown, view);
        if dragged && draft.dragged.is_none() {
            // A view drawn earlier in this frame still showed it.
            ctx.request_repaint();
        }
    }
    let instead = shown.map(|state| state.fill).filter(|_| draft.dragged.as_ref().is_some_and(|dragged| dragged.marks.is_some()));
    app.drawing_workspace.fill = Some(draft);
    instead
}

/// Reads why the selected hatch can't be seen from `shown`, its state on the sheet `view`, and works out how it
/// looks while one of its values is dragged.
fn work_out(app: &SolveApp, draft: &mut Draft, shown: Option<&FillState>, view: &SheetView) {
    draft.says = shown.and_then(|state| state.says);
    let drawing = app.session.drawing("drawing.inspect").ok().cloned();
    let paint = draft.dragged_paint().filter(|_| draft.dragging);
    if let (Some(state), Some(region), Some(drawing), Some(paint)) = (shown, shown.and_then(|state| state.region.as_ref()), &drawing, paint) {
        let same = |dragged: &Dragged| dragged.paint == paint && dragged.origin_mm == state.origin_mm && dragged.region == *region;
        if !draft.dragged.as_ref().is_some_and(same) {
            let before = draft.dragged.take().and_then(|dragged| dragged.marks);
            let (marks, says) = match drawing_scene::fill_preview(drawing, view.scene.size_mm, state, &paint) {
                Ok(scene) => {
                    let empty = scene.groups.iter().all(|group| group.items.is_empty());
                    (Some(Marks::of(&scene, 0, PREVIEW_TOLERANCE_MM)), empty.then_some(NO_LINES))
                }
                Err(why) => (before, unseen(&why)),
            };
            draft.dragged = Some(Dragged { paint, marks, says, region: region.clone(), origin_mm: state.origin_mm });
        }
    } else {
        // Let go: it stays until the sheet has drawn the hatch as the drawing now has it.
        let has = drawing.as_ref().zip(draft.fill).and_then(|(drawing, fill)| drawing.sheet_fill(fill)).map(|fill| &fill.paint);
        let waiting = draft.fill.is_some_and(|fill| view.stale_fills.contains(&fill));
        draft.dragged = draft.dragged.take().filter(|dragged| waiting && has == Some(&dragged.paint));
    }
}

/// Draws the selected hatch as a drag makes it, in the colour of what is selected, on a sheet that has it
/// ([`follow_sheet`]).
pub(crate) fn paint_dragged(app: &SolveApp, painter: &egui::Painter, at: OnScreen) {
    let draft = app.drawing_workspace.fill.as_ref();
    if let Some(marks) = draft.and_then(|draft| draft.dragged.as_ref()).and_then(|dragged| dragged.marks.as_ref()) {
        at.paint_preview(painter, marks, Vec2::ZERO, Tokens::get().accent);
    }
}

/// Paints with `choice` and the window's lines: the selected fill at once, in one undo step, or else each
/// shape clicked from now on.
fn paint_with(app: &mut SolveApp, choice: Choice) {
    let Some(thin) = app.session.drawing("drawing.inspect").ok().map(|drawing| thin_line_mm(app, drawing)) else { return };
    let Some(draft) = app.drawing_workspace.fill.as_mut() else { return };
    let Some(fill) = draft.fill else {
        draft.choice = choice;
        return;
    };
    let paint = choice.paint(draft.lines, thin);
    if let Err(why) = app.run("drawing.fill.edit", json!({"fill": ids::encode(fill), "paint": paint})) {
        app.set_status(refusal(why), true);
    }
    // The window shows what the fill has now, after a refusal too.
    if let Some(draft) = app.drawing_workspace.fill.as_mut() {
        draft.read = None;
    }
}

/// Asks for a pattern file and adds its patterns to the drawing. A pattern that is alone in its file is taken
/// at once. The file may come much later: only the drawing it was asked for takes its patterns, and only the
/// window it was asked in paints with one.
fn from_file(app: &mut SolveApp) {
    let drawing = |app: &SolveApp| (app.session.uid, app.session.open_drawing);
    let window = |app: &SolveApp| app.drawing_workspace.fill.as_ref().map(|draft| draft.fill);
    let (asked_for, asked_in) = (drawing(app), window(app));
    app.pick_file(tr!("ui.drawing_fill_tool.files"), &["pat"], move |app, path| {
        let Some(file) = path.filter(|_| drawing(app) == asked_for) else { return };
        match import(app, &file) {
            Ok(patterns) => {
                if let [pattern] = patterns[..]
                    && window(app) == asked_in
                    && let Ok(drawing) = app.session.drawing("drawing.inspect")
                {
                    let choice = Choice::saved(drawing, pattern);
                    paint_with(app, choice);
                }
            }
            Err(why) => app.set_status(refusal(why), true),
        }
    });
}

/// Adds the patterns of `file` to the drawing, and gives their ids. Their lengths are in the unit the file
/// names, else in the drawing's own.
fn import(app: &mut SolveApp, file: &str) -> Result<Vec<u64>, String> {
    let bytes = io::vfs::read(file, io::MAX_PAT_BYTES).map_err(|error| format!("{file}: {error}"))?;
    let source = String::from_utf8_lossy(&bytes);
    let inches = io::pat_units(&source).map_or_else(|| in_inches(app), |units| units == PatUnits::Inches);
    let units = if inches { "inches" } else { "mm" };
    let reply = app.run("drawing.pattern.import", json!({"kind": "pat", "source": source, "units": units}))?;
    Ok(reply["patterns"].as_array().into_iter().flatten().filter_map(|pattern| ids::decode(pattern["id"].as_str()?)).collect())
}

/// Whether the open drawing's lengths are in inches or feet.
fn in_inches(app: &SolveApp) -> bool {
    let units = match app.session.drawing("drawing.inspect").map(|drawing| &drawing.units) {
        Ok(Units::Fixed { unit }) => unit,
        _ => &app.session.doc.units,
    };
    matches!(expr::length_unit_or_mm(units), "in" | "inch" | "ft" | "foot")
}

/// Whether the sheet shown has a sketch of the user's own, on it or on a view of it.
fn has_sketch(app: &SolveApp, drawing: &Drawing) -> bool {
    let sheet = crate::drawing_sheet_page::active_sheet(app);
    sheet.is_some() && drawing.sketches.iter().any(|sketch| !sketch.format && drawing.sketch_sheet(sketch) == sheet)
}

/// Whether the shape fill `fill` was given is gone from its sketch, read once for the design as it is.
fn shape_lost(app: &mut SolveApp, draft: &mut Draft, fill: u64) -> bool {
    let revision = app.session.revision;
    if let Some((_, lost)) = draft.lost.filter(|(read_at, _)| *read_at == revision) {
        return lost;
    }
    let reply = app.run("drawing.fill.inspect", json!({"fill": ids::encode(fill)}));
    let lost = reply.is_ok_and(|reply| reply["fills"][0]["status"] == "lost_boundary");
    draft.lost = Some((revision, lost));
    lost
}

/// The marks that light `target`'s shape on a sheet of `size_mm`.
fn lit(target: &FillTarget, size_mm: Vec2) -> Marks {
    let shape = Group { object: target.sketch, kind: ObjectKind::Fill, items: vec![Item::Fill { region: target.on_paper.clone() }] };
    Marks::of(&Scene::new(size_mm, vec![shape]), 0, PREVIEW_TOLERANCE_MM)
}

/// A fill's shape as `drawing.sketch.fill` and `drawing.fill.edit` take it.
fn boundary_param(boundary: &WholeProfileBoundary) -> Value {
    json!({"outer": boundary.outer, "holes": boundary.holes})
}

/// Gives fill `fill` the shape `boundary` of its sketch, unless another fill has it.
fn change_shape(app: &mut SolveApp, drawing: &Drawing, fill: u64, sketch: u64, boundary: &WholeProfileBoundary) -> Result<(), String> {
    if drawing.fills.iter().any(|other| other.id != fill && other.sketch == sketch && other.boundary == *boundary) {
        return Err(tr!("ui.drawing_fill_tool.taken").to_string());
    }
    app.run("drawing.fill.edit", json!({"fill": ids::encode(fill), "boundary": boundary_param(boundary)})).map_err(refusal)?;
    stop_picking(app);
    Ok(())
}

/// While filling: lights the closed shape at paper point `point` of a sheet of `size_mm`, among its drawn
/// `sketches`, and fills it on a click. While another shape is picked for the selected fill ([`picking`]),
/// only its own sketch's shapes, and a click gives it the shape.
pub(crate) fn on_sheet(
    app: &mut SolveApp,
    painter: &egui::Painter,
    at: OnScreen,
    sketches: &[SketchState],
    size_mm: Vec2,
    point: Vec2,
    clicked: bool,
) {
    let Ok(drawing) = app.session.drawing("drawing.inspect").cloned() else { return };
    let mut draft = app.drawing_workspace.fill.take().unwrap_or_default();
    let edited = draft.fill;
    let sketches = match edited.and_then(|id| drawing.sheet_fill(id)) {
        Some(fill) => sketches.iter().position(|state| state.sketch == fill.sketch).and_then(|at| sketches.get(at..=at)).unwrap_or_default(),
        None => sketches,
    };
    let now = (app.session.revision, drawing_scene::drawn_serial(&app.session));
    if draft.under.as_ref().is_none_or(|under| under.point != point || under.at != now) {
        let before = draft.under.take().and_then(|under| under.found.ok());
        let found = drawing_scene::fill_under(&mut app.session, sketches, point).map_err(|why| why.to_string());
        let found = found.map(|target| match before {
            // The pointer is still in the same shape: what lights it stays.
            Some((was, marks)) if was.sketch == target.sketch && was.on_paper == target.on_paper => (target, marks),
            _ => {
                let marks = lit(&target, size_mm);
                (target, marks)
            }
        });
        draft.under = Some(Under { point, at: now, found });
    }
    if let Some(Under { found: Ok((_, marks)), .. }) = &draft.under {
        at.paint_preview(painter, marks, Vec2::ZERO, Tokens::get().accent.gamma_multiply(LIT));
    }
    if clicked {
        let taken = match &draft.under {
            Some(Under { found: Ok((target, _)), .. }) => Ok((target.sketch, target.profile.boundary.clone())),
            Some(Under { found: Err(why), .. }) => Err(refusal(why.clone())),
            None => Err(refusal(NO_FILL_REGION.into())),
        };
        if let Some(fill) = edited {
            app.drawing_workspace.fill = Some(draft);
            if let Err(why) = taken.and_then(|(sketch, boundary)| change_shape(app, &drawing, fill, sketch, &boundary)) {
                app.set_status(why, true);
            }
            return;
        }
        let filled = taken.and_then(|(sketch, boundary)| {
            let paint = draft.choice.paint(draft.lines, thin_line_mm(app, &drawing));
            let there = drawing.fills.iter().find(|fill| fill.sketch == sketch && fill.boundary == boundary);
            let (command, params) = match there {
                Some(fill) => ("drawing.fill.edit", json!({"fill": ids::encode(fill.id), "paint": paint})),
                None => ("drawing.sketch.fill", json!({"sketch": ids::encode(sketch), "boundary": boundary_param(&boundary), "paint": paint})),
            };
            app.run(command, params).map_err(refusal)
        });
        match filled {
            Err(why) => app.set_status(why, true),
            // Made, but none of its lines is in the shape.
            Ok(reply) => {
                if let Some(note) = reply["note"].as_str() {
                    app.set_status(refusal(note.to_owned()), true);
                }
            }
        }
    }
    app.drawing_workspace.fill = Some(draft);
}
