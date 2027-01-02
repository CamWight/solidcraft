//! The Drawing workspace's Ordinate and Baseline tools (#33833): a whole set of dimensions from one
//! origin, placed in one go as one dimension. The first click picks the origin, each next one a
//! target, on one view: the centre of a round edge, also seen edge-on, or the end of a straight edge
//! nearest the click ([`drawing_picked_corner`]), or the point of a centre mark, a centre line or a pitch
//! circle ([`set_point`]), picked over the model line under it as the Dimension tool picks it. A point
//! picked again is refused, and so is a target past the engine's [`MAX_SET_TARGETS`], a line with no
//! such point, a line of another view and any line of a view a set can't be placed on, a broken one: so
//! the first click says why, not the last.
//!
//! From the first target on, the set follows the pointer as the placed one will be, laid out as
//! `drawing.dimension.add` lays it out (the Dimension tool's [`laid_out`]): its line passes through the
//! pointer, and it measures across the way the pointer is pulled off the view, or along a tilted edge
//! picked while the pointer is beside it ([`Draft::direction`]), unless the Dimension tool's direction
//! lock, which these tools share, says which way ([`params_for`]). A click on the paper away from the
//! views' lines, Enter, or the panel's Finish button places it, or says what is missing;
//! Backspace drops the last pick, and Esc drops them all, through the workspace's own Esc. The picks go
//! with the tool: closing its panel, taking another tool or leaving Drawing drops them.
//!
//! A placed set's points are changed in its options, as its other settings are ([`Placed`]): each has a
//! row that makes it the origin or takes it out, and with Add Points on, a click on a line of the set's
//! view adds that line's point. Each is one `drawing.dimension.edit`, one undo step.
use cad_geom::sketch::{farthest_way, line_direction};
use cad_values::Vec2;
use serde_json::{Value, json};
use solidcraft_engine::cmd::{DrawingNoCorner, DrawingSetPoint, drawing_picked_corner, drawing_set_points};
use solidcraft_engine::doc::drawing::dimension::{MAX_SET_TARGETS, SetKind, check_set_targets};
use solidcraft_engine::doc::ids;
use solidcraft_engine::drawing_dimension_paper::Turn;
use solidcraft_engine::drawing_scene::{self, SheetObject};
use solidcraft_engine::geom::{Vec2Geom, paper::ObjectKind};
use solidcraft_engine::sketch::{LinearAxis, linear_axis};
use solidcraft_theme::Tokens;
use solidcraft_ui_intent::NodeId;
use solidcraft_ui_intent::form::Field;
use solidcraft_ui_intent::form::registration::{Input, Mode, Registration, Route};

use super::dimension::{COMMAND, Placings, Preview, across, centre_at, click_sets_way, hovered_centre, laid_out, lock, lock_rows, set_point};
use super::edge_pick::{Of, Picked, RELAYOUT_PX, Shape, at_scale, hovered, paint_pick, pick};
use super::{Tool, close_panel};
use crate::{
    SolveApp,
    drawing_sheet_page::OnScreen,
    ui_kit::{self, Button},
};

/// A set's picks and its preview, on one sheet as of one revision of the design.
pub(super) struct Draft {
    sheet: u64,
    revision: u64,
    view: u64,
    kind: SetKind,
    /// How far the view is turned on its sheet: which way the set measures is read on its own axes.
    turn: Turn,
    /// The corners of the box round what the view draws, on its own axes: what the pointer is pulled off.
    drawn: Vec<Vec2>,
    /// The origin first, then the targets.
    points: Vec<Point>,
    /// Where the pointer was last on the sheet: where Enter places the set with no preview to go by.
    at: Vec2,
    preview: Option<Preview>,
    placings: Placings,
    /// How many previews were laid out: the work-per-move test reads it.
    #[cfg(test)]
    laid_out: usize,
}

/// A picked point: as `drawing.dimension.add` names a corner or a centre annotation, and where the view
/// draws it on the sheet.
struct Point {
    corner: Value,
    at: Vec2,
    /// The edge it was picked on, on the view's own axes, when that runs neither across nor up the view:
    /// a way the set can measure.
    tilted: Option<[Vec2; 2]>,
}

fn kind_name(kind: SetKind) -> &'static str {
    match kind {
        SetKind::Ordinate => "ordinate",
        SetKind::Baseline => "baseline",
    }
}

/// Which way a set of `points` measures with the pointer at `at`, all on the view's own axes. Pulled up
/// or down off the view it measures along the view's width, pulled sideways along its height, `drawn`
/// being the corners of the box round what the view draws: anywhere below a part is below it, however
/// near together the points are. Within that box the points' own box counts, and within both the set
/// measures along the width.
fn set_axis(drawn: &[Vec2], points: &[Vec2], at: Vec2) -> &'static str {
    // How far the pointer is past the box round `of`, across and up: 0 within it.
    let past = |of: &[Vec2]| {
        let outside = |v: f64, along: fn(&Vec2) -> f64| {
            let (lo, hi) = of.iter().map(along).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)));
            (lo - v).max(v - hi).max(0.0)
        };
        (outside(at.x, |p| p.x), outside(at.y, |p| p.y))
    };
    let (across, up) = Some(past(drawn)).filter(|off| !drawn.is_empty() && *off != (0.0, 0.0)).unwrap_or_else(|| past(points));
    if across > up { "vertical" } else { "horizontal" }
}

impl Draft {
    /// Which way the set measures, `points` being its own on the view's axes. With the pointer at `at`
    /// it is along a tilted edge picked, the last one first, while the pointer is beside that edge: as
    /// the Dimension tool measures the edge itself ([`linear_axis`]). Else it is as [`set_axis`] says.
    /// With no pointer to go by, it is the way the points reach furthest: along the view's width, its
    /// height, or such an edge.
    fn direction(&self, points: &[Vec2], at: Option<Vec2>) -> Value {
        let along = |[a, b]: [Vec2; 2]| across((b - a).perp());
        let mut tilted = self.points.iter().rev().filter_map(|p| p.tilted);
        if let Some(at) = at {
            let beside = tilted.find(|[a, b]| matches!(linear_axis(*a, *b, at), LinearAxis::Aligned));
            return beside.map_or_else(|| json!(set_axis(&self.drawn, points, at)), along);
        }
        let level = [(Vec2::X, json!("horizontal")), (Vec2::Y, json!("vertical"))];
        let tilted = tilted.filter_map(|edge| Some((line_direction(edge[0], edge[1])?, along(edge))));
        let (ways, names): (Vec<Vec2>, Vec<Value>) = level.into_iter().chain(tilted).unzip();
        let furthest = farthest_way(points, &ways, 1e-6).and_then(|i| names.into_iter().nth(i));
        furthest.unwrap_or_else(|| json!("horizontal"))
    }

    /// What `drawing.dimension.add` takes for the set with its line through `at`, or beside the part at
    /// the distance a new dimension takes when none is given; or why not yet. It measures the way
    /// `locked` says, else by where the pointer is ([`Draft::direction`]).
    fn params(&self, locked: Option<Value>, at: Option<Vec2>) -> Result<Value, String> {
        let [origin, targets @ ..] = self.points.as_slice() else { return Err(String::new()) };
        check_set_targets(self.kind, targets.len()).map_err(|why| crate::i18n::tr_diagnostic(&why.to_string()))?;
        let on_view: Vec<Vec2> = self.points.iter().map(|p| self.turn.back(p.at)).collect();
        let set = json!({
            "origin": origin.corner,
            "targets": targets.iter().map(|p| &p.corner).collect::<Vec<_>>(),
            "direction": locked.unwrap_or_else(|| self.direction(&on_view, at.map(|at| self.turn.back(at)))),
        });
        let mut params = json!({"view": ids::encode(self.view), "kind": {kind_name(self.kind): set}});
        if let Some(at) = at {
            params["line_through_mm"] = json!([at.x, at.y]);
        }
        Ok(params)
    }

    /// Takes `point` into the set, or says why not.
    fn add(&mut self, point: Point) -> Result<(), String> {
        if already_in(self.points.iter().map(|p| p.at), point.at) {
            return Err(tr!("ui.drawing_set_tool.twice").to_owned());
        }
        // The origin and MAX_SET_TARGETS targets are in: one more is past the engine's cap.
        if self.points.len() > MAX_SET_TARGETS {
            let why = check_set_targets(self.kind, self.points.len()).err().map(|why| why.to_string()).unwrap_or_default();
            return Err(crate::i18n::tr_diagnostic(&why));
        }
        self.points.push(point);
        self.preview = None;
        Ok(())
    }
}

/// [`Draft::params`] with the direction lock as it is now, or why its Rotated has no way to run yet: a
/// lock the set can't follow is said, never passed over.
fn params_for(app: &SolveApp, draft: &Draft, at: Option<Vec2>) -> Result<Value, String> {
    draft.params(lock(app).fixed(&app.session.doc)?, at)
}

/// The picks' preview is laid out again at the next move, the direction lock having changed.
pub(super) fn drop_preview(app: &mut SolveApp) {
    if let Some(draft) = app.drawing_workspace.dimension_set.as_mut() {
        draft.preview = None;
    }
}

/// The point `picked` names for a set, picked at `at` on the sheet ([`drawing_picked_corner`]): a round
/// edge's centre, also where its view draws it as an ellipse, or the end of a straight edge nearest
/// `at`, marked where the set measures it. Refused for a line that names neither, such as an outline or a
/// spline, and for a point outside a detail.
fn point_of(app: &SolveApp, view: u64, picked: &Picked, at: Vec2) -> Result<Point, DrawingNoCorner> {
    let Of::Edge(edge) = &picked.of else { return Err(DrawingNoCorner::None) };
    let (corner, at) = drawing_picked_corner(&app.session, view, &picked.body, *edge, &picked.path, at)?;
    let tilted = match picked.on_view() {
        Shape::Straight([a, b]) => Some([a, b]).filter(|[a, b]| across((*b - *a).perp()).is_object()),
        _ => None,
    };
    Ok(Point { corner, at, tilted })
}

/// The corners of the box round what `view` draws, among a sheet's `objects`, on the view's own axes.
fn drawn_corners(objects: &[SheetObject], view: u64, turn: Turn) -> Vec<Vec2> {
    let of_view = objects.iter().find(|o| o.kind == ObjectKind::View && o.object == view).map(|o| o.bounds_mm);
    of_view.map_or_else(Vec::new, |b| [b.min, Vec2::new(b.max.x, b.min.y), b.max, Vec2::new(b.min.x, b.max.y)].map(|p| turn.back(p)).to_vec())
}

/// What tool `command`, Ordinate or Baseline, takes, for [`crate::tools::REGISTRATIONS`]: its points and its
/// place are clicked on the sheet, and its card is the direction lock's ([`lock_rows`]).
pub(crate) fn registered(command: &'static str) -> Result<Registration, String> {
    let id = |path: &str| NodeId::new(path).map_err(|e| e.to_string());
    let (mut way, mut angle, ways) = (0, String::new(), [tr!("ui.drawing_dimension_tool.rotated")]);
    let fields = [
        Field::choice("direction", tr!("sketch.dimension_orientation"), &mut way, &ways),
        Field::expr("angle", tr!("ui.drawing_dimension_tool.angle"), &mut angle, ""),
    ];
    let clicked = |parameter: &'static str, reason: &'static str| Input { parameter: Some(parameter), route: Route::System { reason } };
    let inputs = [
        clicked("origin", "the first point clicked on the sheet"),
        clicked("targets", "the points clicked on the sheet after it"),
        clicked("line_through_mm", "the click on empty paper that places the set"),
        Input { parameter: Some("direction"), route: Route::Panel(id("tool/direction")?) },
        Input {
            parameter: None,
            route: Route::NonSpatial { field: id("tool/angle")?, reason: "an angle on the sheet, which has no model view to drag it in" },
        },
    ];
    let mode = Mode::bind(id("set")?, &id("tool")?, &fields, &inputs, None)?;
    let inventory = Some(["origin", "targets", "line_through_mm", "direction"].as_slice());
    Ok(Registration::Interactive { command, boundary: id("tool")?, modes: vec![mode], inventory })
}

pub(super) fn panel(app: &mut SolveApp, ui: &mut egui::Ui) {
    let draft = app.drawing_workspace.dimension_set.as_ref();
    let refused = draft.and_then(|d| d.preview.as_ref()).and_then(|p| p.refused.clone());
    let key = match (draft.map_or(0, |d| d.points.len()), &refused) {
        (0, _) => "ui.drawing_set_tool.origin",
        (_, Some(_)) => "ui.drawing_dimension_tool.refused",
        _ => "ui.drawing_set_tool.targets",
    };
    let text = match &refused {
        Some(reason) if key == "ui.drawing_dimension_tool.refused" => solidcraft_ui_text::format(key, &[("reason", reason)]),
        _ => solidcraft_ui_text::tr_by_id(key).to_owned(),
    };
    let (finished, cancelled) = super::inset(ui, |ui| {
        ui_kit::text(ui, &text, ui_kit::Text::Note(key));
        lock_rows(app, ui);
        super::panels::finish_row(ui, true)
    });
    if cancelled || finished && finish(app) {
        close_panel(app);
    }
}

/// The panel's Finish button: places the set beside the part, the pointer being on the button and not
/// on the sheet. Whether the tool is done with: also with nothing picked, but not while the set can't
/// be placed, when the status bar says why and the picks stay.
fn finish(app: &mut SolveApp) -> bool {
    let Some(draft) = take_current(app) else { return true };
    let placed = place(app, &draft, None);
    if !placed {
        app.drawing_workspace.dimension_set = Some(draft);
    }
    placed
}

/// Takes the tool's picks out, when they stand: made with the tool in hand, on the drawing's open
/// sheet, as of this revision. Others are dropped.
fn take_current(app: &mut SolveApp) -> Option<Draft> {
    let (kind, revision) = (super::placing_dimension_set(app), app.session.revision);
    let sheet = crate::drawing_sheet_page::active_sheet(app);
    let draft = app.drawing_workspace.dimension_set.take()?;
    (Some(draft.kind) == kind && Some(draft.sheet) == sheet && draft.revision == revision).then_some(draft)
}

/// Whether the tool has picked something for the set it is making.
pub(crate) fn has_picks(app: &SolveApp) -> bool {
    app.drawing_workspace.dimension_set.as_ref().is_some_and(|draft| !draft.points.is_empty())
}

/// Drops the tool's picks, keeping the tool, or turns Add Points off, keeping the options open: the
/// first Esc. Whether there was either.
pub(crate) fn clear_picks(app: &mut SolveApp) -> bool {
    app.drawing_workspace.dimension_set.take().is_some_and(|draft| !draft.points.is_empty()) || stop_adding(app)
}

/// Backspace: drops the last pick, the origin once no target is left, and with it the view the set was
/// on. Whether the tool took the key: always while it is in hand, so one Backspace too many deletes
/// nothing on the sheet. While Add Points is on it does nothing: each point is already in, and the set
/// selected is not what it should delete.
pub(crate) fn drop_last(app: &mut SolveApp) -> bool {
    if adding(app).is_some() {
        return true;
    }
    if super::placing_dimension_set(app).is_none() {
        return false;
    }
    if let Some(mut draft) = app.drawing_workspace.dimension_set.take() {
        draft.preview = None;
        draft.points.pop();
        app.drawing_workspace.dimension_set = Some(draft).filter(|draft| !draft.points.is_empty());
    }
    true
}

/// Adds the set as [`params_for`] places it, as one dimension; on a refusal the status bar says why
/// and the picks stay. Whether it was added.
fn place(app: &mut SolveApp, draft: &Draft, at: Option<Vec2>) -> bool {
    match params_for(app, draft, at) {
        Ok(params) => run_or_say_why(app, COMMAND, params),
        Err(why) => {
            app.set_status(why, true);
            false
        }
    }
}

/// Enter: places the set where its preview is, as a click there would, or says why it can't, such as
/// too few points picked. Whether the tool took the key: only while it has picks on the drawing's open
/// sheet, as of this revision.
pub(crate) fn place_preview(app: &mut SolveApp) -> bool {
    let Some(draft) = take_current(app) else { return false };
    let at = draft.preview.as_ref().map_or(draft.at, |p| p.at);
    if !place(app, &draft, Some(at)) {
        app.drawing_workspace.dimension_set = Some(draft);
    }
    true
}

/// What a click at `point` on `sheet` picks for a set on view `of` (none: on whichever it lands): the
/// view, its turn and the point. None on empty paper; an error, in words, on a line with no point to
/// measure, of another view, or of a view that can't hold a set. A centre annotation nearer than the
/// model line there, or as near, is picked instead of it, unless Tab asked for the line ([`centre_at`]).
fn clicked_point(app: &mut SolveApp, sheet: u64, point: Vec2, band: f64, of: Option<u64>) -> Option<Result<(u64, Turn, Point), String>> {
    let no_point = || tr!("ui.drawing_set_tool.no_point").to_owned();
    let line = match pick(app, sheet, point, band, true) {
        Ok(line) => line,
        Err(error) => return Some(Err(error)),
    };
    let centre = centre_at(app, sheet, point, band, line.as_ref().map(|(_, picked)| picked.stroke.as_slice()));
    let Some(view) = centre.as_ref().map(|hit| hit.view).or(line.as_ref().map(|(view, _)| *view)) else {
        return drawing_scene::on_view_line(&mut app.session, sheet, point, band).unwrap_or(false).then(|| Err(no_point()));
    };
    if of.is_some_and(|of| of != view) {
        return Some(Err(tr!("ui.drawing_set_tool.other_view").to_owned()));
    }
    if let Some(Err(why)) = app.session.drawing(COMMAND).ok().map(|d| d.check_set_view(view)) {
        return Some(Err(crate::i18n::tr_diagnostic(&why.to_string())));
    }
    let new = match (centre, line) {
        (Some(hit), _) => {
            let new = set_point(app, &hit, point).ok_or(DrawingNoCorner::None);
            new.map(|(corner, at)| (view, hit.turn, Point { corner, at, tilted: None }))
        }
        (None, Some((_, picked))) => point_of(app, view, &picked, point).map(|new| (view, picked.turn, new)),
        (None, None) => Err(DrawingNoCorner::None),
    };
    Some(new.map_err(|why| match why {
        DrawingNoCorner::None => no_point(),
        DrawingNoCorner::OutsideDetail => tr!("diagnostic.drawing_point_outside_detail").to_owned(),
    }))
}

/// A click at `point` on the paper of `sheet`, whose objects are `objects`: on a line of a view, that
/// line's point goes into the set; on empty paper the set is placed there. A line with no point to
/// measure, of another view than the set's or of one that can't hold a set does neither, and the status
/// bar says so.
fn click(app: &mut SolveApp, draft: &mut Option<Draft>, sheet: u64, point: Vec2, band: f64, kind: SetKind, objects: &[SheetObject]) {
    let (view, turn, new) = match clicked_point(app, sheet, point, band, draft.as_ref().map(|d| d.view)) {
        Some(Ok(picked)) => picked,
        Some(Err(why)) => return app.set_status(why, true),
        None => {
            if draft.as_ref().is_some_and(|d| place(app, d, Some(point))) {
                *draft = None;
            }
            return;
        }
    };
    let d = draft.get_or_insert_with(|| Draft {
        sheet,
        revision: app.session.revision,
        view,
        kind,
        turn,
        drawn: drawn_corners(objects, view, turn),
        points: Vec::new(),
        at: point,
        preview: None,
        placings: Placings::default(),
        #[cfg(test)]
        laid_out: 0,
    });
    if let Err(why) = d.add(new) {
        app.set_status(why, true);
    }
}

pub(crate) fn on_sheet(
    app: &mut SolveApp,
    painter: &egui::Painter,
    at: OnScreen,
    sheet: u64,
    point: Vec2,
    band: f64,
    clicked: bool,
    kind: SetKind,
    objects: &[SheetObject],
) {
    let revision = app.session.revision;
    // With Pick edge on the click sets the way the set measures and picks nothing, as in the Dimension
    // tool.
    let clicked = clicked && !click_sets_way(app, sheet, point, band);
    let mut draft = app.drawing_workspace.dimension_set.take().filter(|d| d.sheet == sheet && d.revision == revision && d.kind == kind);
    if clicked {
        click(app, &mut draft, sheet, point, band, kind, objects);
    }
    shade(app, painter, at, sheet, point, band, draft.as_ref().map(|d| d.view));
    if let Some(d) = &mut draft {
        d.at = point;
        let stale = d.preview.as_ref().is_none_or(|p| p.at.dist(point) * at_scale(at) > RELAYOUT_PX);
        if stale && d.points.len() > 1 {
            d.preview = params_for(app, d, Some(point)).ok().map(|params| laid_out(app, &mut d.placings, &params, point));
            #[cfg(test)]
            {
                d.laid_out += 1;
            }
        }
        let accent = Tokens::get().accent;
        mark(painter, at, d.points.iter().map(|p| p.at));
        if let Some(marks) = d.preview.as_ref().and_then(|p| p.marks.as_ref()) {
            at.paint_preview(painter, marks, Vec2::ZERO, accent);
        }
        painter.ctx().request_repaint();
    }
    app.drawing_workspace.dimension_set = draft;
}

/// Shades the centre annotation or the line a click at `point` would pick, on view `of` alone when a set
/// is on one, as the Dimension tool does before its first click.
fn shade(app: &mut SolveApp, painter: &egui::Painter, at: OnScreen, sheet: u64, point: Vec2, band: f64, of: Option<u64>) {
    let on_set = |view: u64| of.is_none_or(|of| of == view);
    let line = hovered(app, at, sheet, point, band, true);
    let stroke = line.as_ref().map(|(_, line)| line.stroke.as_slice());
    // With Pick edge on the click takes the line's way, never the annotation over it.
    let centre = if lock(app).picking_edge { None } else { hovered_centre(app, at, sheet, point, band, stroke) };
    if let Some(hit) = centre {
        if on_set(hit.view) {
            paint_pick(painter, at, Shape::Other, &hit.path);
        }
    } else if let Some((view, line)) = line
        && on_set(view)
    {
        paint_pick(painter, at, line.shape, &line.stroke);
    }
}

/// Rings a set's points where the sheet draws them.
fn mark(painter: &egui::Painter, at: OnScreen, points: impl Iterator<Item = Vec2>) {
    for point in points {
        painter.circle_stroke(at.screen(point), 4.0, egui::Stroke::new(2.0, Tokens::get().accent));
    }
}

/// Whether a set with `points` on the sheet already has the one drawn at `new`: two drawn at one place
/// read the same distance, so the second adds nothing.
fn already_in(mut points: impl Iterator<Item = Vec2>, new: Vec2) -> bool {
    const SAME_PLACE_MM: f64 = 1e-6;
    points.any(|p| p.dist(new) < SAME_PLACE_MM)
}

/// The placed set whose options are open, its points read as of one revision of the design.
pub(super) struct Placed {
    dimension: u64,
    revision: u64,
    view: u64,
    /// The origin first, then the targets.
    points: Vec<DrawingSetPoint>,
    /// Each target's number as the set shows it; empty while the set can't be measured.
    numbers: Vec<String>,
    /// Whether each target can be made the origin, as far as the numbers say ([`origins`]).
    origins: Vec<bool>,
    /// Why the set isn't on its sheet though all its points are there, in words.
    why: Option<String>,
    /// Whether clicks on the sheet add points: Add Points.
    adding: bool,
}

/// Placed set `id`, taken out of the workspace and read again only when the design has changed. None for
/// a dimension that isn't a set.
pub(super) fn placed(app: &mut SolveApp, id: u64) -> Option<Placed> {
    let revision = app.session.revision;
    let was = app.drawing_workspace.placed_set.take().filter(|set| set.dimension == id);
    if was.as_ref().is_some_and(|set| set.revision == revision) {
        return was;
    }
    let (view, kind) = app.session.drawing("drawing.inspect").ok()?.dimension(id).and_then(|d| Some((d.view, d.kind.set()?)))?;
    let points = drawing_set_points(&app.session, id)?;
    // Past `run`, which refuses every command while a file is being saved: this one only reads.
    let read = app.session.execute("drawing.dimension.inspect", &json!({"dimension": ids::encode(id)})).unwrap_or_default();
    let members = || read["members"].as_array().into_iter().flatten();
    let numbers = members().map(|m| m["text"].as_str().unwrap_or_default().to_owned()).collect();
    let values: Vec<f64> = members().filter_map(|m| m["value"].as_f64()).collect();
    // A lost point's row says what is wrong with a lost set.
    let why = read["why"].as_str().filter(|_| read["status"] != "ok" && points.iter().all(|p| p.found)).map(crate::i18n::tr_diagnostic);
    Some(Placed {
        dimension: id,
        revision: app.session.revision,
        view,
        points,
        numbers,
        origins: origins(kind, &values),
        why,
        adding: was.is_some_and(|set| set.adding),
    })
}

/// Which targets of a `kind` set that reads `values` can be made its origin. An ordinate set takes any. A
/// baseline set refuses a target before its origin and one in line with it, so only its farthest can be
/// one, and none when two are as far.
fn origins(kind: SetKind, values: &[f64]) -> Vec<bool> {
    let in_line = |v: f64| values.iter().filter(|other| (**other - v).abs() <= 1e-6).count();
    let farthest = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    values.iter().map(|v| kind == SetKind::Ordinate || *v == farthest && in_line(*v) == 1).collect()
}

impl Placed {
    /// The set's points in its options: a row each with its number, Make Origin and a bin, then Add
    /// Points. What was pressed, as `drawing.dimension.edit`'s `set`.
    pub(super) fn rows(&mut self, ui: &mut egui::Ui) -> Option<Value> {
        let mut change = None;
        ui_kit::section_heading(ui, tr!("ui.points"));
        if let Some(why) = &self.why {
            ui_kit::text(ui, why, ui_kit::Text::Note("drawing:set:why"));
        }
        for (n, point) in self.points.iter().enumerate() {
            let target = n.checked_sub(1);
            let name = if target.is_some() { tr!("ui.drawing_set_tool.point", number = &n.to_string()) } else { tr!("ui.origin").to_owned() };
            let number = target.and_then(|target| self.numbers.get(target)).map_or("", String::as_str);
            let reading = if point.found { number } else { tr!("ui.drawing_set_tool.not_matched") };
            ui.push_id(n, |ui| {
                ui.horizontal(|ui| {
                    ui_kit::text(ui, &name, ui_kit::Text::Inline);
                    ui_kit::text(ui, reading, ui_kit::Text::MonoInline);
                    let Some(target) = target else { return };
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let remove = ui_kit::bin_button(ui, tr!("ui.drawing_set_tool.remove_point"));
                        crate::scenario::publish_handle(&format!("drawing:set:remove:{n}"), remove.rect.center());
                        if remove.clicked() {
                            change = Some(json!({"targets": {"remove": [target]}}));
                        }
                        let make = |ui: &mut egui::Ui| ui_kit::button(ui, tr!("ui.drawing_set_tool.make_origin"), Button::Normal);
                        let can = point.found && self.origins.get(target).copied().unwrap_or(true);
                        let origin = ui.add_enabled_ui(can, make).inner;
                        crate::scenario::publish_handle(&format!("drawing:set:make_origin:{n}"), origin.rect.center());
                        if origin.clicked() {
                            change = Some(json!({"origin": {"target": target}}));
                        }
                    });
                });
            });
        }
        if self.adding {
            let key = "ui.drawing_set_tool.adding";
            ui_kit::text(ui, solidcraft_ui_text::tr_by_id(key), ui_kit::Text::Note(key));
        }
        let label = if self.adding { tr!("ui.drawing_panel.finish") } else { tr!("ui.drawing_set_tool.add_points") };
        if ui_kit::button(ui, label, Button::Normal).clicked() {
            self.adding = !self.adding;
        }
        change
    }
}

/// Changes set `id`'s points as `set` says, in one undo step, or says why not.
pub(super) fn change(app: &mut SolveApp, id: u64, set: Value) {
    run_or_say_why(app, "drawing.dimension.edit", json!({"dimension": ids::encode(id), "set": set}));
}

/// Runs `command` and says whether it ran. `run` puts the engine's refusal in the status bar itself; one
/// it makes before the command runs, as while a file is being saved, is put there here.
fn run_or_say_why(app: &mut SolveApp, command: &str, params: Value) -> bool {
    let said = app.notice_frame.status_revision;
    let ran = app.run(command, params);
    if let Err(why) = &ran
        && app.notice_frame.status_revision == said
    {
        app.set_status(why.as_str(), true);
    }
    ran.is_ok()
}

/// The placed set that clicks on the sheet add points to: its options are open, with Add Points on.
pub(crate) fn adding(app: &SolveApp) -> Option<u64> {
    let set = app.drawing_workspace.placed_set.as_ref().filter(|set| set.adding)?;
    (app.drawing_workspace.options == Some(Tool::Dimension(Some(set.dimension)))).then_some(set.dimension)
}

/// Opens set `id`'s options with Add Points on: the right-click menu's Add Points. They close, and Add
/// Points ends, when the set is no longer selected, as the options its selection opens do.
pub(crate) fn start_adding(app: &mut SolveApp, id: u64) {
    super::edit_object(app, "dimension", id);
    app.drawing_workspace.shown_for = Some(id);
    app.drawing_workspace.placed_set = placed(app, id).map(|set| Placed { adding: true, ..set });
}

/// Turns Add Points off, the options staying open. Whether it was on.
pub(crate) fn stop_adding(app: &mut SolveApp) -> bool {
    let on = adding(app).is_some();
    if let Some(set) = &mut app.drawing_workspace.placed_set {
        set.adding = false;
    }
    on
}

/// Add Points on the paper of `sheet`, whose objects are `objects`, with the pointer at `point`: rings
/// the set's points, shades what is under the pointer, and a click adds its point.
pub(crate) fn add_on_sheet(
    app: &mut SolveApp,
    painter: &egui::Painter,
    at: OnScreen,
    sheet: u64,
    point: Vec2,
    band: f64,
    clicked: bool,
    objects: &[SheetObject],
) {
    let Some(set) = adding(app).and_then(|id| placed(app, id)) else { return };
    // Another sheet than the set's has none of its lines.
    if objects.iter().any(|o| o.kind == ObjectKind::View && o.object == set.view) {
        match clicked.then(|| clicked_point(app, sheet, point, band, Some(set.view))).flatten() {
            Some(Ok((.., new))) if already_in(set.points.iter().filter_map(|p| p.at), new.at) => {
                app.set_status(tr!("ui.drawing_set_tool.twice"), true);
            }
            Some(Ok((.., new))) => change(app, set.dimension, json!({"targets": {"add": [new.corner]}})),
            Some(Err(why)) => app.set_status(why, true),
            None => {}
        }
        shade(app, painter, at, sheet, point, band, Some(set.view));
        mark(painter, at, set.points.iter().filter_map(|p| p.at));
        if clicked {
            painter.ctx().request_repaint();
        }
    }
    app.drawing_workspace.placed_set = Some(set);
}

/// How many points the open set tool has picked, and previews it has laid out, for tests.
#[cfg(test)]
pub(crate) fn counts(app: &SolveApp) -> (usize, usize) {
    app.drawing_workspace.dimension_set.as_ref().map_or((0, 0), |d| (d.points.len(), d.laid_out))
}

/// How many sets the open set tool's picks were made ready for, for tests.
#[cfg(test)]
pub(crate) fn made_ready(app: &SolveApp) -> usize {
    app.drawing_workspace.dimension_set.as_ref().map_or(0, |d| d.placings.made)
}

/// What the open set tool shows, and the same laid out with nothing kept, for tests.
#[cfg(test)]
pub(crate) fn shown_and_fresh(app: &SolveApp) -> Option<[String; 2]> {
    let d = app.drawing_workspace.dimension_set.as_ref()?;
    let shown = d.preview.as_ref()?;
    let fresh = laid_out(app, &mut Placings::default(), &params_for(app, d, Some(shown.at)).ok()?, shown.at);
    let marks = |preview: &Preview| preview.marks.as_ref().map(|marks| marks.iter().map(|mark| format!("{mark:?}")).collect::<String>());
    Some([marks(shown)?, marks(&fresh)?])
}

/// The points the open set tool has picked, as `drawing.dimension.add` names them, for tests.
#[cfg(test)]
pub(crate) fn picks(app: &SolveApp) -> Vec<Value> {
    app.drawing_workspace.dimension_set.as_ref().map_or_else(Vec::new, |d| d.points.iter().map(|p| p.corner.clone()).collect())
}

/// Which points of the set whose options are open are still there, its origin first, for tests.
#[cfg(test)]
pub(crate) fn found(app: &SolveApp) -> Vec<bool> {
    app.drawing_workspace.placed_set.as_ref().map_or_else(Vec::new, |set| set.points.iter().map(|p| p.found).collect())
}

/// What the options say of why the set isn't on its sheet, and which targets they offer as its origin, for
/// tests.
#[cfg(test)]
pub(crate) fn offered(app: &SolveApp) -> (Option<String>, Vec<bool>) {
    app.drawing_workspace.placed_set.as_ref().map_or_else(Default::default, |set| (set.why.clone(), set.origins.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing_sheet_page::random::{Rng, between, point};

    /// While a file is being saved the buttons still work and every command waits: a change to a set's
    /// points says so in the status bar, where `run` alone says nothing. An open file dialog takes the
    /// window's clicks, so none gets here.
    #[test]
    fn a_change_refused_while_a_file_is_saved_says_why() {
        let mut h = crate::scenario::Harness::new();
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        let path = h.dir.join("Plate.solidcraft");
        assert!(crate::save_job::start(&mut h.app, "file.save_as", json!({"path": path.to_string_lossy()})), "under way on a worker");
        h.app.status = None;
        change(&mut h.app, 1, json!({"targets": {"remove": [0]}}));
        let status = h.app.status.as_ref().map(|(text, _, error)| (text.as_str(), *error));
        assert_eq!(status, Some(("a file operation is in progress", true)));
        h.settle();
    }

    /// Any target of an ordinate set can be made its origin; of a baseline set only the farthest, and none
    /// when two are as far.
    #[test]
    fn a_baseline_set_offers_only_its_farthest_target_as_origin() {
        assert_eq!(origins(SetKind::Ordinate, &[-5.0, 0.0, 9.0]), [true; 3]);
        assert_eq!(origins(SetKind::Baseline, &[20.0, 80.0, 50.0]), [false, true, false]);
        assert_eq!(origins(SetKind::Baseline, &[20.0, 50.0, 50.0]), [false; 3]);
        assert!(origins(SetKind::Baseline, &[]).is_empty());
    }

    /// Pulled up or down off its points a set measures along the view's width, sideways along its
    /// height, and inside them along its width.
    #[test]
    fn a_set_measures_across_the_way_the_pointer_is_pulled() {
        let points = [Vec2::new(0.0, 0.0), Vec2::new(30.0, 10.0), Vec2::new(60.0, 0.0)];
        assert_eq!(set_axis(&[], &points, Vec2::new(20.0, -15.0)), "horizontal");
        assert_eq!(set_axis(&[], &points, Vec2::new(20.0, 40.0)), "horizontal");
        assert_eq!(set_axis(&[], &points, Vec2::new(80.0, 5.0)), "vertical");
        assert_eq!(set_axis(&[], &points, Vec2::new(-30.0, 12.0)), "vertical");
        assert_eq!(set_axis(&[], &points, Vec2::new(30.0, 5.0)), "horizontal");
    }

    /// Below a part 100 wide a set measures along its width wherever the pointer is, though its two
    /// points are close together at one end; beside the part, along its height. Within the part the
    /// points' own box counts.
    #[test]
    fn a_set_measures_across_the_way_the_pointer_is_pulled_off_the_view() {
        let part = [Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), Vec2::new(100.0, 20.0), Vec2::new(0.0, 20.0)];
        let points = [Vec2::new(0.0, 0.0), Vec2::new(10.0, 10.0)];
        for x in [5.0, 50.0, 95.0] {
            assert_eq!(set_axis(&part, &points, Vec2::new(x, -8.0)), "horizontal", "below it at {x}");
            assert_eq!(set_axis(&part, &points, Vec2::new(x, 28.0)), "horizontal", "above it at {x}");
        }
        assert_eq!(set_axis(&part, &points, Vec2::new(110.0, 10.0)), "vertical", "beside it");
        assert_eq!(set_axis(&part, &points, Vec2::new(40.0, 5.0)), "vertical", "within it, beside the points");
    }

    /// A set with a point on a tilted edge measures along that edge while the pointer is beside it, and
    /// as any other set past its ends. With no pointer it measures the way its points reach furthest,
    /// so a hole far along the part from a chamfer still gives a level set.
    #[test]
    fn a_set_measures_along_a_tilted_edge_from_beside_it() {
        let edge = [Vec2::new(0.0, 0.0), Vec2::new(30.0, 40.0)];
        let point = |at: Vec2, tilted| Point { corner: json!([at.x, at.y]), at, tilted };
        let mut draft = Draft {
            sheet: 1,
            revision: 0,
            view: 1,
            kind: SetKind::Ordinate,
            turn: Turn::default(),
            drawn: vec![Vec2::new(0.0, 0.0), Vec2::new(200.0, 40.0)],
            points: vec![point(edge[0], Some(edge)), point(edge[1], Some(edge))],
            at: Vec2::ZERO,
            preview: None,
            placings: Placings::default(),
            laid_out: 0,
        };
        let way = |draft: &Draft, at: Option<Vec2>| {
            let points: Vec<Vec2> = draft.points.iter().map(|p| p.at).collect();
            draft.direction(&points, at)
        };
        // Along (3, 4), either way round.
        let runs_along = |way: &Value| {
            let (x, y) = (way["along"][0].as_f64().unwrap_or(0.0), way["along"][1].as_f64().unwrap_or(0.0));
            (x, y) != (0.0, 0.0) && (4.0 * x - 3.0 * y).abs() < 1e-9
        };
        let beside = way(&draft, Some(Vec2::new(-25.0, 50.0)));
        assert!(runs_along(&beside), "{beside}");
        assert_eq!(way(&draft, Some(Vec2::new(60.0, -90.0))), "horizontal", "past its end, below the part");
        assert_eq!(way(&draft, Some(Vec2::new(300.0, 30.0))), "vertical", "past its end, beside the part");
        let furthest = way(&draft, None);
        assert!(runs_along(&furthest), "no pointer: {furthest}");
        draft.points.push(point(Vec2::new(150.0, 20.0), None));
        assert_eq!(way(&draft, None), "horizontal", "no pointer, a hole 150 along the part");
    }

    /// A set takes its origin and MAX_SET_TARGETS targets. The next pick is refused with the engine's
    /// reason, which the tool puts in the status bar, and the set keeps what it had.
    #[test]
    fn a_target_past_the_cap_is_refused_and_says_why() {
        let point = |i: usize| Point { corner: json!({"probe": i}), at: Vec2::new(i as f64, 0.0), tilted: None };
        let mut draft = Draft {
            sheet: 1,
            revision: 0,
            view: 1,
            kind: SetKind::Ordinate,
            turn: Turn::default(),
            drawn: Vec::new(),
            points: Vec::new(),
            at: Vec2::ZERO,
            preview: None,
            placings: Placings::default(),
            laid_out: 0,
        };
        for i in 0..=MAX_SET_TARGETS {
            assert_eq!(draft.add(point(i)), Ok(()), "pick {i}");
        }
        assert_eq!(draft.add(point(3)), Err(tr!("ui.drawing_set_tool.twice").to_owned()), "a point drawn where one is");
        let why = draft.add(point(MAX_SET_TARGETS + 1)).unwrap_err();
        assert!(why.contains(&MAX_SET_TARGETS.to_string()), "{why}");
        assert_eq!(draft.points.len(), MAX_SET_TARGETS + 1, "the set keeps its origin and {MAX_SET_TARGETS} targets");
    }

    /// A whole number no farther than `reach` from 0, so moved and mirrored points stay exact.
    fn whole(rng: &mut Rng, reach: f64) -> f64 {
        rng.grid(-reach, reach, 1.0)
    }

    /// A point of [`whole`] numbers.
    fn whole_point(rng: &mut Rng, reach: f64) -> Vec2 {
        Vec2::new(whole(rng, reach), whole(rng, reach))
    }

    /// Fuzz (#33833): for any points and pointer, from a millimetre to a kilometre apart, which way a
    /// set measures is the same when everything moves together or is mirrored either way, with the box
    /// the view draws round the points or none; and a pointer past that box (the points' own when there
    /// is none) on one axis only measures across that pull: past it sideways, along the view's height
    /// ("vertical"); above or below, along its width.
    #[test]
    fn which_way_a_set_measures_holds_for_any_points() {
        let mut rng = Rng::new(0x3383_3001);
        for case in 0..4000 {
            let r = [1.0, 1e2, 1e4, 1e6][rng.below(4)];
            let points: Vec<Vec2> = (0..1 + rng.below(8)).map(|_| whole_point(&mut rng, r)).collect();
            let at = whole_point(&mut rng, 2.0 * r);
            let (mut lo, mut hi) = points.iter().fold((Vec2::new(f64::MAX, f64::MAX), Vec2::new(f64::MIN, f64::MIN)), |(lo, hi), p| {
                (Vec2::new(lo.x.min(p.x), lo.y.min(p.y)), Vec2::new(hi.x.max(p.x), hi.y.max(p.y)))
            });
            let mut drawn = Vec::new();
            if rng.below(2) == 0 {
                lo -= Vec2::new(whole(&mut rng, r).abs(), whole(&mut rng, r).abs());
                hi += Vec2::new(whole(&mut rng, r).abs(), whole(&mut rng, r).abs());
                drawn = vec![lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
            }
            let way = set_axis(&drawn, &points, at);
            let by = whole_point(&mut rng, r);
            let moved: Vec<Vec2> = points.iter().map(|p| *p + by).collect();
            let box_moved: Vec<Vec2> = drawn.iter().map(|p| *p + by).collect();
            assert_eq!(set_axis(&box_moved, &moved, at + by), way, "case {case}: moved");
            let mirror = |p: &Vec2, x: f64, y: f64| Vec2::new(p.x * x, p.y * y);
            for (x, y) in [(-1.0, 1.0), (1.0, -1.0)] {
                let mirrored: Vec<Vec2> = points.iter().map(|p| mirror(p, x, y)).collect();
                let box_mirrored: Vec<Vec2> = drawn.iter().map(|p| mirror(p, x, y)).collect();
                assert_eq!(set_axis(&box_mirrored, &mirrored, mirror(&at, x, y)), way, "case {case}: mirrored");
            }
            let middle = (lo + hi) * 0.5;
            assert_eq!(set_axis(&drawn, &points, Vec2::new(hi.x + 1.0, middle.y)), "vertical", "case {case}: past them sideways");
            assert_eq!(set_axis(&drawn, &points, Vec2::new(middle.x, lo.y - 1.0)), "horizontal", "case {case}: below them");
        }
    }

    /// Fuzz (#33833): any run of picks, some repeated and some past the cap, on a view turned any way:
    /// a pick is taken unless the set has a point at its place or is full, a refused one changes
    /// nothing, and the set never holds more than its origin and MAX_SET_TARGETS targets. The set's
    /// parameters, once it has enough targets for its kind, name every target and measure the way
    /// [`set_axis`] says on the view's own axes; with too few they say so.
    #[test]
    fn a_set_tools_picks_and_parameters_hold_for_any_run_of_picks() {
        let mut rng = Rng::new(0x3383_3002);
        for case in 0..2000 {
            let kind = if rng.below(2) == 0 { SetKind::Ordinate } else { SetKind::Baseline };
            let turn = Turn::of(whole(&mut rng, 720.0));
            let mut draft = Draft {
                sheet: 1,
                revision: 0,
                view: 1,
                kind,
                turn,
                drawn: Vec::new(),
                points: Vec::new(),
                at: Vec2::ZERO,
                preview: None,
                placings: Placings::default(),
                laid_out: 0,
            };
            let r = [1.0, 1e3, 1e6][rng.below(3)];
            for _ in 0..rng.below(MAX_SET_TARGETS + 8) {
                let corner = json!({"probe": draft.points.len()});
                let at = whole_point(&mut rng, r);
                let (before, twice) = (draft.points.len(), draft.points.iter().any(|p| p.at == at));
                match draft.add(Point { corner, at, tilted: None }) {
                    Ok(()) => assert!(!twice && before <= MAX_SET_TARGETS && draft.points.len() == before + 1, "case {case}: taken"),
                    Err(_) => assert!((twice || before > MAX_SET_TARGETS) && draft.points.len() == before, "case {case}: refused"),
                }
            }
            assert!(draft.points.len() <= MAX_SET_TARGETS + 1, "case {case}: past the cap");
            let at = whole_point(&mut rng, 2.0 * r);
            let targets = draft.points.len().saturating_sub(1);
            match draft.params(None, Some(at)) {
                Ok(params) => {
                    assert!(check_set_targets(kind, targets).is_ok(), "case {case}: {targets} targets taken");
                    let set = &params["kind"][kind_name(kind)];
                    assert_eq!(set["targets"].as_array().map(Vec::len), Some(targets), "case {case}");
                    let on_view: Vec<Vec2> = draft.points.iter().map(|p| turn.back(p.at)).collect();
                    assert_eq!(set["direction"], json!(set_axis(&[], &on_view, turn.back(at))), "case {case}");
                }
                Err(_) => assert!(draft.points.is_empty() || check_set_targets(kind, targets).is_err(), "case {case}: refused"),
            }
        }
    }

    /// Fuzz (#33834), from a fixed seed: with points on any tilted edges a set measures along the last one
    /// picked that the pointer is beside, from a tenth of its length before one end to a tenth past the other,
    /// and as [`set_axis`] says beside none of them. With no pointer, its points reach no farther
    /// along the view's width, its height or any of those edges than along the way it takes.
    #[test]
    fn a_set_measures_along_any_tilted_edge_it_is_beside() {
        let mut rng = Rng::new(33834);
        let mut beside_one = 0;
        for case in 0..4000 {
            let edges: Vec<[Vec2; 2]> = (0..1 + rng.below(4))
                .map(|_| {
                    let start = point(&mut rng, 1e3);
                    let (across, up) = (between(&mut rng, 1.0, 800.0), between(&mut rng, 1.0, 800.0));
                    [start, start + Vec2::new(across, if rng.chance(0.5) { -up } else { up })]
                })
                .collect();
            let holes: Vec<Vec2> = (0..rng.below(4)).map(|_| point(&mut rng, 1e3)).collect();
            let at = point(&mut rng, 1.5e3);
            let on_edges = edges.iter().map(|edge| Point { corner: Value::Null, at: edge[0], tilted: Some(*edge) });
            let on_holes = holes.iter().map(|hole| Point { corner: Value::Null, at: *hole, tilted: None });
            let draft = Draft {
                sheet: 1,
                revision: 0,
                view: 1,
                kind: SetKind::Ordinate,
                turn: Turn::default(),
                drawn: vec![Vec2::new(-1e3, -1e3), Vec2::new(1e3, 1e3)],
                points: on_edges.chain(on_holes).collect(),
                at: Vec2::ZERO,
                preview: None,
                placings: Placings::default(),
                laid_out: 0,
            };
            let points: Vec<Vec2> = draft.points.iter().map(|p| p.at).collect();
            let unit = |way: &Value| match way.as_str() {
                Some("horizontal") => Vec2::X,
                Some(_) => Vec2::Y,
                None => {
                    let along = |i: usize| way["along"][i].as_f64().unwrap_or(0.0);
                    line_direction(Vec2::ZERO, Vec2::new(along(0), along(1))).unwrap()
                }
            };

            let beside = edges.iter().rev().find(|[a, b]| {
                let edge = *b - *a;
                (-0.1..=1.1).contains(&((at - *a).dot(edge) / edge.dot(edge)))
            });
            let way = draft.direction(&points, Some(at));
            match beside {
                Some([a, b]) => {
                    beside_one += 1;
                    let off = unit(&way).perp().dot(line_direction(*a, *b).unwrap()).abs();
                    assert!(way["along"].is_array() && off < 1e-9, "case {case}: {way} beside {a:?} to {b:?}");
                }
                None => assert_eq!(way, json!(set_axis(&draft.drawn, &points, at)), "case {case}"),
            }

            let reach = |way: Vec2| points.iter().flat_map(|a| points.iter().map(move |b| (*b - *a).dot(way))).fold(0.0, f64::max);
            let furthest = draft.direction(&points, None);
            let far = reach(unit(&furthest));
            for other in edges.iter().filter_map(|[a, b]| line_direction(*a, *b)).chain([Vec2::X, Vec2::Y]) {
                assert!(reach(other) <= far + 2e-6, "case {case}: {furthest} reaches {far}, {other:?} {}", reach(other));
            }
        }
        assert!((400..3600).contains(&beside_one), "{beside_one} pointers were beside an edge");
    }

    /// Fuzz (#33834), from a fixed seed: anywhere on a sheet and off it, a point a hair within a millionth of a
    /// millimetre of one the set has is that one, and a hair farther off it isn't, whichever of its
    /// points it is.
    #[test]
    fn a_set_has_a_point_drawn_within_a_millionth_of_a_millimetre() {
        let mut rng = Rng::new(33835);
        for case in 0..4000 {
            let points: Vec<Vec2> = (0..1 + rng.below(7)).map(|_| point(&mut rng, 1e3)).collect();
            let near = rng.pick(&points).unwrap();
            let way = rng.pick(&[Vec2::new(0.6, 0.8), Vec2::new(-0.8, 0.6), Vec2::X, -Vec2::Y]).unwrap();
            for (off, same) in [(0.0, true), (0.99e-6, true), (1.01e-6, false), (1e-5, false)] {
                assert_eq!(already_in(points.iter().copied(), near + way * off), same, "case {case}: {off} mm off {near:?}");
            }
        }
    }
}
