//! The Drawing workspace's Ordinate and Baseline tools (#33833): a whole set of dimensions from one
//! origin, placed in one go as one dimension. The first click picks the origin, each next one a
//! target, on one view: the centre of a round edge, also seen edge-on, or the end of a straight edge
//! nearest the click ([`drawing_picked_corner`]), or the point of a centre mark, a centre line or a pitch
//! circle ([`set_point`]), picked over the model line under it as the Dimension tool picks it. A point
//! picked again is refused, and so is a target past the engine's [`MAX_SET_TARGETS`], a line with no
//! such point, a line of another view and any line of a view a set can't be placed on, a broken one: so
//! the first click says why, not the last. The crossing of two lines is a point too ([`crossing`]).
//!
//! A box dragged over the view takes every visible corner and hole in it at once ([`on_box`]): Shift or no
//! key adds them, Ctrl takes them out. Of those a box took, the set measures one for each place along its
//! way ([`measured`]), as a row of holes over another reads the same. Any point can be made the origin
//! before the set is placed, with O over it ([`make_origin_under`]) or with its row on the card.
//!
//! From the first target on, the set follows the pointer as the placed one will be, laid out by
//! `drawing.dimension.add` itself (the Dimension tool's [`laid_out`]): its line passes through the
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
use cad_geom::sketch::{self, farthest_way, line_direction};
use cad_values::Vec2;
use serde_json::{Value, json};
use solidcraft_engine::cmd::{DrawingNoCorner, DrawingSetPoint, drawing_named_points, drawing_picked_corner, drawing_set_points};
use solidcraft_engine::doc::drawing::dimension::{MAX_SET_TARGETS, SetKind, check_set_targets};
use solidcraft_engine::doc::drawing::measure::LinearDirection;
use solidcraft_engine::doc::ids;
use solidcraft_engine::drawing_dimension_paper::Turn;
use solidcraft_engine::drawing_scene::{self, DrawnPoint, SheetObject};
use solidcraft_engine::geom::{Vec2Geom, paper::ObjectKind};
use solidcraft_engine::sketch::{LinearAxis, linear_axis};
use solidcraft_theme::Tokens;

use super::dimension::{COMMAND, Preview, across, centre_at, click_sets_way, hovered_centre, laid_out, lock, lock_rows, set_point, wants_line};
use super::edge_pick::{Of, Picked, RELAYOUT_PX, Shape, at_scale, hovered, paint_pick, pick};
use super::{Tool, close_panel, crossing};
use crate::{
    SolveApp,
    drawing_sheet_page::OnScreen,
    selection::BoxSel,
    ui_kit::{self, Button},
};

/// The most points a set being placed holds, and a box takes at once: more than a set has targets, as those
/// in line are measured once ([`measured`]). Each is named on the model as the box ends.
const MAX_HELD: usize = 256;
/// How many of a set's points the tool's card lists; the rest are on the sheet.
const MAX_ROWS: usize = 12;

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
    /// How near that a point is under it.
    band: f64,
    /// The point whose row on the card the pointer is over: shown on the sheet.
    lit: Option<usize>,
    preview: Option<Preview>,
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
    /// A box took it, with others: it is measured unless one in line with it is ([`measured`]).
    boxed: bool,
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

/// The way a set's `direction` runs on the view's own axes, as [`Draft::direction`] or the direction lock
/// gives it; none for one that names no single way.
fn way_of(direction: &Value) -> Option<Vec2> {
    match direction.as_str() {
        Some("horizontal") => Some(Vec2::X),
        Some("vertical") => Some(Vec2::Y),
        Some(_) => None,
        None => {
            let along = |i: usize| direction.get("along")?.get(i)?.as_f64();
            line_direction(Vec2::ZERO, Vec2::new(along(0)?, along(1)?))
        }
    }
}

/// Which of a set's `points` (each its place on the view and whether a box took it, the origin first) it
/// measures along `way`: the origin, every point clicked, and of those a box took one for each place along
/// the way not measured yet, the nearest to the pointer at `to` across it, whose line there is the shortest.
/// In their own order. With no one way, all of them.
fn measured(points: &[(Vec2, bool)], way: Option<Vec2>, to: Option<Vec2>) -> Vec<usize> {
    /// Two points this near along the way read the same distance.
    const IN_LINE_MM: f64 = 1e-6;
    let Some(way) = way else { return (0..points.len()).collect() };
    let (mut kept, boxed): (Vec<usize>, Vec<usize>) = (0..points.len()).partition(|i| *i == 0 || points.get(*i).is_some_and(|(_, boxed)| !boxed));
    let mut taken: Vec<f64> = kept.iter().filter_map(|i| points.get(*i)).map(|(p, _)| sketch::along(*p, way)).collect();
    let mut boxed: Vec<(usize, f64, f64)> = (boxed.into_iter())
        .filter_map(|i| points.get(i).map(|(p, _)| (i, sketch::along(*p, way), to.map_or(0.0, |to| sketch::along(*p - to, way.perp()).abs()))))
        .collect();
    boxed.sort_by(|a, b| a.2.total_cmp(&b.2));
    for (i, along, _) in boxed {
        if !taken.iter().any(|t| (t - along).abs() <= IN_LINE_MM) {
            taken.push(along);
            kept.push(i);
        }
    }
    kept.sort_unstable();
    kept
}

impl Draft {
    /// A set of `kind` with nothing picked yet, on `view` of `sheet`, whose objects are `objects`.
    #[allow(clippy::too_many_arguments)]
    fn on(app: &SolveApp, sheet: u64, view: u64, turn: Turn, kind: SetKind, objects: &[SheetObject], at: Vec2, band: f64) -> Draft {
        Draft {
            sheet,
            revision: app.session.revision,
            view,
            kind,
            turn,
            drawn: drawn_corners(objects, view, turn),
            points: Vec::new(),
            at,
            band,
            lit: None,
            preview: None,
            #[cfg(test)]
            laid_out: 0,
        }
    }

    /// Makes point `n` the origin; the one before it becomes a target.
    fn make_origin(&mut self, n: usize) {
        if n < self.points.len() {
            let point = self.points.remove(n);
            self.points.insert(0, point);
            self.preview = None;
        }
    }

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
        let on_view: Vec<Vec2> = self.points.iter().map(|p| self.turn.back(p.at)).collect();
        let to = at.map(|at| self.turn.back(at));
        let direction = locked.unwrap_or_else(|| self.direction(&on_view, to));
        let places: Vec<(Vec2, bool)> = on_view.iter().zip(&self.points).map(|(p, point)| (*p, point.boxed)).collect();
        let points: Vec<&Point> = measured(&places, way_of(&direction), to).into_iter().filter_map(|i| self.points.get(i)).collect();
        let [origin, targets @ ..] = points.as_slice() else { return Err(String::new()) };
        check_set_targets(self.kind, targets.len()).map_err(|why| crate::i18n::tr_diagnostic(&why.to_string()))?;
        let set = json!({
            "origin": origin.corner,
            "targets": targets.iter().map(|p| &p.corner).collect::<Vec<_>>(),
            "direction": direction,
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
        // The origin and MAX_SET_TARGETS targets clicked are in: one more is past the engine's cap. Those a
        // box took are counted once they are measured ([`Draft::params`]).
        let clicked = self.points.iter().filter(|p| !p.boxed).count();
        if !point.boxed && clicked > MAX_SET_TARGETS {
            let why = check_set_targets(self.kind, clicked).err().map(|why| why.to_string()).unwrap_or_default();
            return Err(crate::i18n::tr_diagnostic(&why));
        }
        if self.points.len() >= MAX_HELD {
            return Err(too_many(self.points.len() + 1));
        }
        self.points.push(point);
        self.preview = None;
        Ok(())
    }
}

/// Why a box that holds `count` points is not taken.
fn too_many(count: usize) -> String {
    tr!("ui.drawing_set_tool.box_too_many", count = &count.to_string(), max = &MAX_HELD.to_string())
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
    Ok(Point { corner, at, tilted, boxed: false })
}

/// The corners of the box round what `view` draws, among a sheet's `objects`, on the view's own axes.
fn drawn_corners(objects: &[SheetObject], view: u64, turn: Turn) -> Vec<Vec2> {
    let of_view = objects.iter().find(|o| o.kind == ObjectKind::View && o.object == view).map(|o| o.bounds_mm);
    of_view.map_or_else(Vec::new, |b| [b.min, Vec2::new(b.max.x, b.min.y), b.max, Vec2::new(b.min.x, b.max.y)].map(|p| turn.back(p)).to_vec())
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
        let hint = "ui.drawing_set_tool.box_hint";
        ui_kit::text(ui, solidcraft_ui_text::tr_by_id(hint), ui_kit::Text::Note(hint));
        lock_rows(app, ui);
        crossing::row(app, ui);
        picked_rows(app, ui);
        super::panels::finish_row(ui, true)
    });
    if cancelled || finished && finish(app) {
        close_panel(app);
    }
}

/// The points picked so far on the tool's card, the first [`MAX_ROWS`]: each with Make Origin and a bin, as
/// a placed set's have ([`Placed::rows`]). The one the pointer is over is shown on the sheet.
fn picked_rows(app: &mut SolveApp, ui: &mut egui::Ui) {
    let Some(draft) = app.drawing_workspace.dimension_set.as_mut() else { return };
    ui_kit::section_heading(ui, tr!("ui.points"));
    let (mut lit, mut press) = (None, None);
    for n in 0..draft.points.len().min(MAX_ROWS) {
        let (over, pressed) = point_row(ui, n, "", true);
        lit = lit.or(over.then_some(n));
        press = press.or(pressed);
    }
    if let Some(more) = draft.points.len().checked_sub(MAX_ROWS + 1) {
        let key = "ui.drawing_set_tool.more_points";
        ui_kit::text(ui, &tr!("ui.drawing_set_tool.more_points", count = &(more + 1).to_string()), ui_kit::Text::Note(key));
    }
    draft.lit = lit;
    match press {
        Some(Press::Origin(target)) => draft.make_origin(target + 1),
        Some(Press::Remove(target)) => {
            draft.points.remove(target + 1);
            draft.preview = None;
        }
        None => {}
    }
}

/// O (#36966): the point of the set being placed that the pointer is on becomes its origin. Whether the
/// tool took the key: only over one of its points, so elsewhere O is left to the rest of the app.
pub(crate) fn make_origin_under(app: &mut SolveApp) -> bool {
    if super::placing_dimension_set(app).is_none() {
        return false;
    }
    let Some(draft) = app.drawing_workspace.dimension_set.as_mut() else { return false };
    let away = draft.points.iter().map(|p| p.at.dist(draft.at)).enumerate().filter(|(_, away)| *away <= draft.band);
    let Some((n, _)) = away.min_by(|a, b| a.1.total_cmp(&b.1)) else { return false };
    if n > 0 {
        draft.make_origin(n);
    }
    true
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
/// measure or of another view. A centre annotation nearer than the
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
    let new = match (centre, line) {
        (Some(hit), _) => {
            let new = set_point(app, &hit, point).ok_or(DrawingNoCorner::None);
            new.map(|(corner, at)| (view, hit.turn, Point { corner, at, tilted: None, boxed: false }))
        }
        (None, Some((_, picked))) => point_of(app, view, &picked, point).map(|new| (view, picked.turn, new)),
        (None, None) => Err(DrawingNoCorner::None),
    };
    Some(new.map_err(|why| match why {
        DrawingNoCorner::None => no_point(),
        DrawingNoCorner::OutsideDetail => tr!("diagnostic.drawing_point_outside_detail").to_owned(),
    }))
}

/// The crossing of two lines picked on `view` as a set's point, as [`clicked_point`] gives one.
fn crossed_point(view: u64, crossed: Picked) -> Result<(u64, Turn, Point), String> {
    let turn = crossed.turn;
    match (crossed.of, crossed.shape) {
        (Of::Crossing(corner), Shape::Point(at)) => Ok((view, turn, Point { corner, at, tilted: None, boxed: false })),
        _ => Err(tr!("ui.drawing_set_tool.no_point").to_owned()),
    }
}

/// A click at `point` on the paper of `sheet`, whose objects are `objects`: on a line of a view, that
/// line's point goes into the set, or the crossing it gave (`crossed`); on empty paper the set is placed
/// there. A line with no point to measure or of another view than the set's
/// does neither, and the status bar says so.
#[allow(clippy::too_many_arguments)]
fn click(
    app: &mut SolveApp,
    draft: &mut Option<Draft>,
    sheet: u64,
    point: Vec2,
    band: f64,
    crossed: Option<(u64, Picked)>,
    kind: SetKind,
    objects: &[SheetObject],
) {
    let picked = match crossed {
        Some((view, crossed)) => Some(crossed_point(view, crossed)),
        None => clicked_point(app, sheet, point, band, draft.as_ref().map(|d| d.view)),
    };
    let (view, turn, new) = match picked {
        Some(Ok(picked)) => picked,
        Some(Err(why)) => return app.set_status(why, true),
        None => {
            if draft.as_ref().is_some_and(|d| place(app, d, Some(point))) {
                *draft = None;
            }
            return;
        }
    };
    let d = draft.get_or_insert_with(|| Draft::on(app, sheet, view, turn, kind, objects, point, band));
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
    let (clicked, crossed) = crossing::taken(app, sheet, point, band, clicked, draft.as_ref().map(|d| d.view));
    if clicked {
        click(app, &mut draft, sheet, point, band, crossed, kind, objects);
    }
    crossing::paint(app, painter, at, sheet);
    shade(app, painter, at, sheet, point, band, draft.as_ref().map(|d| d.view));
    if let Some(d) = &mut draft {
        (d.at, d.band) = (point, band);
        let stale = d.preview.as_ref().is_none_or(|p| p.at.dist(point) * at_scale(at) > RELAYOUT_PX);
        if stale && d.points.len() > 1 {
            // What a box took and can't be measured, the card says before the click; too few clicked, it
            // asks for more.
            let over = d.points.iter().any(|p| p.boxed);
            d.preview = match params_for(app, d, Some(point)) {
                Ok(params) => Some(laid_out(app, &params, point)),
                Err(why) => over.then_some(Preview { at: point, marks: None, refused: Some(why) }),
            };
            #[cfg(test)]
            {
                d.laid_out += 1;
            }
        }
        let accent = Tokens::get().accent;
        mark(painter, at, d.points.iter().map(|p| p.at));
        if let Some(lit) = d.lit.and_then(|n| d.points.get(n)) {
            painter.circle_filled(at.screen(lit.at), 4.0, accent);
        }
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
    // With Pick edge or Crossing of Two Lines on the click takes the line, never the annotation over it.
    let centre = if wants_line(app) { None } else { hovered_centre(app, at, sheet, point, band, stroke) };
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
    /// Which of `points` a break of the view takes out.
    in_break: Vec<usize>,
    /// Why the set, or some of its numbers, isn't on its sheet though all its points are there, in words.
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
    let hidden = read["layout"]["in_break"].as_array().into_iter().flatten();
    let in_break: Vec<usize> = hidden.filter_map(|n| usize::try_from(n.as_u64()?).ok()).collect();
    // A lost point's row says what is wrong with a lost set.
    let why = if read["status"] != "ok" { &read["why"] } else { &read["layout_why"] };
    let why = why.as_str().filter(|_| points.iter().all(|p| p.found)).map(crate::i18n::tr_diagnostic);
    Some(Placed {
        dimension: id,
        revision: app.session.revision,
        view,
        points,
        numbers,
        origins: origins(kind, &values),
        in_break,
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

/// What a row of a set's points asks: this target, by its number among the targets, made the origin or
/// taken out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    Origin(usize),
    Remove(usize),
}

/// One point of a set, in the tool's card or a placed set's options: its name, what it reads, and for a
/// target (the origin is the first, `n` 0) Make Origin, where it `can` be one, and a bin. Whether the
/// pointer is over it, and what was pressed.
fn point_row(ui: &mut egui::Ui, n: usize, reading: &str, can: bool) -> (bool, Option<Press>) {
    let target = n.checked_sub(1);
    let name = if target.is_some() { tr!("ui.drawing_set_tool.point", number = &n.to_string()) } else { tr!("ui.origin").to_owned() };
    let mut press = None;
    let row = ui.push_id(n, |ui| {
        ui.horizontal(|ui| {
            ui_kit::text(ui, &name, ui_kit::Text::Inline);
            ui_kit::text(ui, reading, ui_kit::Text::MonoInline);
            let Some(target) = target else { return };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let remove = ui_kit::bin_button(ui, tr!("ui.drawing_set_tool.remove_point"));
                crate::scenario::publish_handle(&format!("drawing:set:remove:{n}"), remove.rect.center());
                if remove.clicked() {
                    press = Some(Press::Remove(target));
                }
                let make = |ui: &mut egui::Ui| ui_kit::button(ui, tr!("ui.drawing_set_tool.make_origin"), Button::Normal);
                let origin = ui.add_enabled_ui(can, make).inner;
                crate::scenario::publish_handle(&format!("drawing:set:make_origin:{n}"), origin.rect.center());
                if origin.clicked() {
                    press = Some(Press::Origin(target));
                }
            });
        })
        .response
        .contains_pointer()
    });
    (row.inner, press)
}

impl Placed {
    /// Crossing of Two Lines in the set's options: it gives Add Points its next point, so it turns that on
    /// and goes off with it.
    pub(super) fn crossing_row(&mut self, app: &mut SolveApp, ui: &mut egui::Ui) {
        if crossing::row(app, ui) {
            self.adding = true;
        } else if !self.adding {
            crossing::stop(app);
        }
    }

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
            let number = target.and_then(|target| self.numbers.get(target)).map_or("", String::as_str);
            let hidden = self.in_break.contains(&n);
            let taken = hidden.then(|| tr!("ui.drawing_set_tool.in_break", number = if target.is_some() { number } else { "0" }));
            let reading = if point.found { taken.as_deref().unwrap_or(number) } else { tr!("ui.drawing_set_tool.not_matched") };
            let can = point.found && target.and_then(|target| self.origins.get(target)).copied().unwrap_or(true);
            match point_row(ui, n, reading, can).1 {
                Some(Press::Origin(target)) => change = Some(json!({"origin": {"target": target}})),
                Some(Press::Remove(target)) => change = Some(json!({"targets": {"remove": [target]}})),
                None => {}
            }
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

/// Opens set `id`'s options with Add Points on and Crossing of Two Lines on for its next point: the
/// right-click menu's Crossing of Two Lines.
pub(crate) fn start_crossing(app: &mut SolveApp, id: u64) {
    start_adding(app, id);
    crossing::start(app);
}

/// Turns Add Points off, the options staying open. Whether it was on.
pub(crate) fn stop_adding(app: &mut SolveApp) -> bool {
    let on = adding(app).is_some();
    if on {
        crossing::stop(app);
    }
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
        let (clicked, crossed) = crossing::taken(app, sheet, point, band, clicked, Some(set.view));
        let picked = match crossed {
            Some((view, crossed)) => Some(crossed_point(view, crossed)),
            None => clicked.then(|| clicked_point(app, sheet, point, band, Some(set.view))).flatten(),
        };
        crossing::paint(app, painter, at, sheet);
        match picked {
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

/// The points a box over a sheet can take, read once as the box starts ([`drawing_scene::points_shown`]).
pub(super) struct BoxPoints {
    sheet: u64,
    revision: u64,
    drawn: u64,
    points: Vec<DrawnPoint>,
}

/// A box or lasso dragged over `sheet`, whose objects are `objects`, with the Ordinate or Baseline tool in
/// hand or Add Points on (#36966): while it is dragged the points it holds are dotted, of the set's view
/// alone once it has one, and at its end (`done`) they go into the set, or with Ctrl (`remove`) out of it.
pub(crate) fn on_box(
    app: &mut SolveApp,
    painter: &egui::Painter,
    at: OnScreen,
    sheet: u64,
    objects: &[SheetObject],
    done: Option<BoxSel>,
    remove: bool,
) {
    let Some(drawn_box) = done.as_ref().or(app.viewport.boxsel.as_ref()).cloned() else {
        app.drawing_workspace.box_points = None;
        return;
    };
    let (revision, drawn) = (app.session.revision, drawing_scene::drawn_serial(&app.session));
    let kept = app.drawing_workspace.box_points.take().filter(|b| b.sheet == sheet && b.revision == revision && b.drawn == drawn);
    let kept = kept.unwrap_or_else(|| {
        let points = drawing_scene::points_shown(&app.session, sheet).unwrap_or_default();
        BoxPoints { sheet, revision, drawn, points }
    });
    let of = match &app.drawing_workspace.placed_set {
        Some(set) if set.adding => Some(set.view),
        _ => app.drawing_workspace.dimension_set.as_ref().filter(|d| d.sheet == sheet && d.revision == revision).map(|d| d.view),
    };
    let within = |p: Vec2| drawn_box.takes(&[at.screen(p)]);
    let inside: Vec<DrawnPoint> =
        if remove { Vec::new() } else { kept.points.iter().filter(|p| of.is_none_or(|of| of == p.view) && within(p.at_mm)).cloned().collect() };
    if done.is_none() {
        let own = own_points(app).into_iter().filter(|p| remove && within(*p));
        for point in inside.iter().map(|p| p.at_mm).chain(own) {
            painter.circle_filled(at.screen(point), 3.0, Tokens::get().accent);
        }
        app.drawing_workspace.box_points = Some(kept);
        return;
    }
    let band = crate::drawing_sheet_page::HOVER_BAND / at_scale(at);
    let taken = if remove { drop_boxed(app, within) } else { take_box(app, sheet, objects, &inside, band) };
    if let Err(why) = taken {
        app.set_status(why, true);
    }
}

/// Where the points of the set being placed are on the sheet, or of the placed one with Add Points on.
fn own_points(app: &SolveApp) -> Vec<Vec2> {
    match &app.drawing_workspace.placed_set {
        Some(set) if set.adding => set.points.iter().filter_map(|p| p.at).collect(),
        _ => app.drawing_workspace.dimension_set.as_ref().map_or_else(Vec::new, |d| d.points.iter().map(|p| p.at).collect()),
    }
}

/// Takes the points `within` a box out of the set, a placed set's targets in one undo step; its origin
/// stays, as its row has no bin. Or why it takes none.
fn drop_boxed(app: &mut SolveApp, within: impl Fn(Vec2) -> bool) -> Result<(), String> {
    let nothing = || tr!("ui.drawing_set_tool.box_none").to_owned();
    if let Some(id) = adding(app) {
        let points = app.drawing_workspace.placed_set.as_ref().map_or(&[][..], |set| set.points.as_slice());
        let targets: Vec<usize> =
            points.iter().enumerate().filter(|(_, p)| p.at.is_some_and(&within)).filter_map(|(n, _)| n.checked_sub(1)).collect();
        if targets.is_empty() {
            return Err(nothing());
        }
        change(app, id, json!({"targets": {"remove": targets}}));
        return Ok(());
    }
    let Some(mut draft) = app.drawing_workspace.dimension_set.take() else { return Err(nothing()) };
    let before = draft.points.len();
    draft.points.retain(|p| !within(p.at));
    draft.preview = None;
    let dropped = draft.points.len() < before;
    app.drawing_workspace.dimension_set = Some(draft).filter(|d| !d.points.is_empty());
    if dropped { Ok(()) } else { Err(nothing()) }
}

/// Puts the points a box held into the set being placed, or into the placed one with Add Points on; or why
/// it changes nothing. `band` is how near on paper the pointer is to what it is on.
fn take_box(app: &mut SolveApp, sheet: u64, objects: &[SheetObject], inside: &[DrawnPoint], band: f64) -> Result<(), String> {
    let nothing = || tr!("ui.drawing_set_tool.box_none").to_owned();
    let view = inside.first().map(|p| p.view).ok_or_else(nothing)?;
    if inside.iter().any(|p| p.view != view) {
        return Err(tr!("ui.drawing_set_tool.box_two_views").to_owned());
    }
    if inside.len() > MAX_HELD {
        return Err(too_many(inside.len()));
    }
    let drawing = app.session.drawing(COMMAND).map_err(|error| error.to_string())?;
    let turn = Turn::of(drawing.view(view).map_or(0.0, |view| view.rotation));
    if let Some(id) = adding(app) {
        let way = drawing.dimension(id).and_then(|d| along(d.kind.direction()?));
        let set = placed(app, id).ok_or_else(nothing)?;
        let has: Vec<Vec2> = set.points.iter().filter_map(|p| p.at).collect();
        app.drawing_workspace.placed_set = Some(set);
        // The set's own points count as clicked: a new one in line with any of them reads the same.
        let new = drawing_named_points(&app.session, view, inside);
        let places: Vec<(Vec2, bool)> = has.iter().map(|p| (turn.back(*p), false)).chain(new.iter().map(|(_, at)| (turn.back(*at), true))).collect();
        let add: Vec<&Value> = (measured(&places, way, None).into_iter())
            .filter_map(|i| i.checked_sub(has.len()))
            .filter_map(|i| new.get(i))
            .filter(|(_, at)| !already_in(has.iter().copied(), *at))
            .map(|(corner, _)| corner)
            .collect();
        if add.is_empty() {
            return Err(nothing());
        }
        change(app, id, json!({"targets": {"add": add}}));
        return Ok(());
    }
    let kind = super::placing_dimension_set(app).ok_or_else(nothing)?;
    let revision = app.session.revision;
    let draft = app.drawing_workspace.dimension_set.take().filter(|d| d.sheet == sheet && d.revision == revision && d.kind == kind);
    let mut new = drawing_named_points(&app.session, view, inside);
    let first = new.first().map(|(_, at)| *at);
    let mut draft = draft.or_else(|| Some(Draft::on(app, sheet, view, turn, kind, objects, first?, band)));
    let taken = draft.as_mut().map_or_else(|| Err(nothing()), |draft| draft.take_boxed(&mut new));
    app.drawing_workspace.dimension_set = draft.filter(|d| !d.points.is_empty());
    taken
}

/// The way a placed set's direction runs on its view's own axes: none for one read off its points.
fn along(direction: LinearDirection) -> Option<Vec2> {
    match direction {
        LinearDirection::Horizontal => Some(Vec2::X),
        LinearDirection::Vertical => Some(Vec2::Y),
        LinearDirection::Along(way) => line_direction(Vec2::ZERO, way),
        LinearDirection::Aligned => None,
    }
}

impl Draft {
    /// Takes the points of a box, those the set has already passed over: the first one, for a set with no
    /// origin yet, the lowest and leftmost on the view, so its numbers run up from it. Refused when the box
    /// holds no new one, and past [`MAX_HELD`]: the set then keeps what it had.
    fn take_boxed(&mut self, new: &mut [(Value, Vec2)]) -> Result<(), String> {
        let turn = self.turn;
        // Up and to the right alike. Only the order counts, so it needn't be a unit.
        let from_corner = |at: Vec2| sketch::along(turn.back(at), Vec2::new(1.0, 1.0));
        new.sort_by(|a, b| from_corner(a.1).total_cmp(&from_corner(b.1)));
        let before = self.points.len();
        for (corner, at) in new.iter() {
            if !already_in(self.points.iter().map(|p| p.at), *at) {
                let taken = self.add(Point { corner: corner.clone(), at: *at, tilted: None, boxed: true });
                if taken.is_err() {
                    self.points.truncate(before);
                    return taken;
                }
            }
        }
        if self.points.len() == before { Err(tr!("ui.drawing_set_tool.box_none").to_owned()) } else { Ok(()) }
    }
}

/// How many points the open set tool has picked, and previews it has laid out, for tests.
#[cfg(test)]
pub(crate) fn counts(app: &SolveApp) -> (usize, usize) {
    app.drawing_workspace.dimension_set.as_ref().map_or((0, 0), |d| (d.points.len(), d.laid_out))
}

/// What the options of a placed set say of its view's breaks: the points one takes out, its origin 0, and why, for
/// tests.
#[cfg(test)]
pub(crate) fn in_break(app: &SolveApp) -> Option<(Vec<usize>, Option<String>)> {
    app.drawing_workspace.placed_set.as_ref().map(|set| (set.in_break.clone(), set.why.clone()))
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
        let point = |at: Vec2, tilted| Point { corner: json!([at.x, at.y]), at, tilted, boxed: false };
        let mut draft = Draft {
            sheet: 1,
            revision: 0,
            view: 1,
            kind: SetKind::Ordinate,
            turn: Turn::default(),
            drawn: vec![Vec2::new(0.0, 0.0), Vec2::new(200.0, 40.0)],
            points: vec![point(edge[0], Some(edge)), point(edge[1], Some(edge))],
            at: Vec2::ZERO,
            band: 1.0,
            lit: None,
            preview: None,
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
        let point = |i: usize| Point { corner: json!({"probe": i}), at: Vec2::new(i as f64, 0.0), tilted: None, boxed: false };
        let mut draft = Draft {
            sheet: 1,
            revision: 0,
            view: 1,
            kind: SetKind::Ordinate,
            turn: Turn::default(),
            drawn: Vec::new(),
            points: Vec::new(),
            at: Vec2::ZERO,
            band: 1.0,
            lit: None,
            preview: None,
            laid_out: 0,
        };
        for i in 0..=MAX_SET_TARGETS {
            assert_eq!(draft.add(point(i)), Ok(()), "pick {i}");
        }
        assert_eq!(draft.add(point(3)), Err(tr!("ui.drawing_set_tool.twice").to_owned()), "a point drawn where one is");
        let why = draft.add(point(MAX_SET_TARGETS + 1)).unwrap_err();
        assert!(why.contains(&MAX_SET_TARGETS.to_string()), "{why}");
        assert_eq!(draft.points.len(), MAX_SET_TARGETS + 1, "the set keeps its origin and {MAX_SET_TARGETS} targets");
        let mut boxed: Vec<(Value, Vec2)> = (0..MAX_HELD).map(|i| (json!({"probe": i}), Vec2::new(i as f64, 5.0))).collect();
        assert_eq!(draft.take_boxed(&mut boxed), Err(too_many(MAX_HELD + 1)));
        assert_eq!(draft.points.len(), MAX_SET_TARGETS + 1, "a box with too many leaves none of its own");
    }

    /// A fixed-seed xorshift, so a failure replays.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        /// A whole number in `-r..=r`, so moved and mirrored points stay exact.
        fn whole(&mut self, r: u64) -> f64 {
            let span = 2 * r + 1;
            (self.next() % span) as f64 - r as f64
        }

        fn pick(&mut self, n: usize) -> usize {
            usize::try_from(self.next() % n as u64).unwrap_or(0)
        }
    }

    /// Fuzz (#33833): for any points and pointer, from a millimetre to a kilometre apart, which way a
    /// set measures is the same when everything moves together or is mirrored either way, with the box
    /// the view draws round the points or none; and a pointer past that box (the points' own when there
    /// is none) on one axis only measures across that pull: past it sideways, along the view's height
    /// ("vertical"); above or below, along its width.
    #[test]
    fn which_way_a_set_measures_holds_for_any_points() {
        let mut rng = Rng(0x3383_3001);
        for case in 0..4000 {
            let r = [1, 100, 10_000, 1_000_000][rng.pick(4)];
            let points: Vec<Vec2> = (0..1 + rng.pick(8)).map(|_| Vec2::new(rng.whole(r), rng.whole(r))).collect();
            let at = Vec2::new(rng.whole(2 * r), rng.whole(2 * r));
            let (mut lo, mut hi) = points.iter().fold((Vec2::new(f64::MAX, f64::MAX), Vec2::new(f64::MIN, f64::MIN)), |(lo, hi), p| {
                (Vec2::new(lo.x.min(p.x), lo.y.min(p.y)), Vec2::new(hi.x.max(p.x), hi.y.max(p.y)))
            });
            let mut drawn = Vec::new();
            if rng.pick(2) == 0 {
                lo -= Vec2::new(rng.whole(r).abs(), rng.whole(r).abs());
                hi += Vec2::new(rng.whole(r).abs(), rng.whole(r).abs());
                drawn = vec![lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
            }
            let way = set_axis(&drawn, &points, at);
            let by = Vec2::new(rng.whole(r), rng.whole(r));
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
        let mut rng = Rng(0x3383_3002);
        for case in 0..2000 {
            let kind = if rng.pick(2) == 0 { SetKind::Ordinate } else { SetKind::Baseline };
            let turn = Turn::of(rng.whole(720));
            let mut draft = Draft {
                sheet: 1,
                revision: 0,
                view: 1,
                kind,
                turn,
                drawn: Vec::new(),
                points: Vec::new(),
                at: Vec2::ZERO,
                band: 1.0,
                lit: None,
                preview: None,
                laid_out: 0,
            };
            let r = [1, 1_000, 1_000_000][rng.pick(3)];
            for _ in 0..rng.pick(MAX_SET_TARGETS + 8) {
                let corner = json!({"probe": draft.points.len()});
                let at = Vec2::new(rng.whole(r), rng.whole(r));
                let (before, twice) = (draft.points.len(), draft.points.iter().any(|p| p.at == at));
                match draft.add(Point { corner, at, tilted: None, boxed: false }) {
                    Ok(()) => assert!(!twice && before <= MAX_SET_TARGETS && draft.points.len() == before + 1, "case {case}: taken"),
                    Err(_) => assert!((twice || before > MAX_SET_TARGETS) && draft.points.len() == before, "case {case}: refused"),
                }
            }
            assert!(draft.points.len() <= MAX_SET_TARGETS + 1, "case {case}: past the cap");
            let at = Vec2::new(rng.whole(2 * r), rng.whole(2 * r));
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

    /// Of points a box took, a set measures one for each place along its way, the nearest to the pointer;
    /// a clicked point and the origin are always measured, and one a box took in line with either is not.
    #[test]
    fn a_boxed_point_in_line_with_another_is_measured_once() {
        let p = |x: f64, y: f64, boxed| (Vec2::new(x, y), boxed);
        let plate = [p(0.0, 0.0, true), p(80.0, 0.0, true), p(0.0, 40.0, true), p(80.0, 40.0, true), p(20.0, 40.0, true)];
        let below = Some(Vec2::new(10.0, -20.0));
        assert_eq!(measured(&plate, Some(Vec2::X), below), [0, 1, 4], "the corner nearest the pointer");
        assert_eq!(measured(&plate, Some(Vec2::X), Some(Vec2::new(10.0, 60.0))), [0, 3, 4], "from above, the upper corner");
        assert_eq!(measured(&plate, Some(Vec2::Y), Some(Vec2::new(90.0, 5.0))), [0, 3], "up the plate");
        let clicked = [p(0.0, 0.0, false), p(80.0, 40.0, false), p(80.0, 0.0, true), p(0.0, 40.0, false)];
        assert_eq!(measured(&clicked, Some(Vec2::X), below), [0, 1, 3], "every point clicked stays");
        assert_eq!(measured(&plate, None, below), [0, 1, 2, 3, 4], "no one way");
        assert!(measured(&[], Some(Vec2::X), below).is_empty());
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(400))]
        /// Fuzz (#36966): for any points, repeated and in line, clicked or boxed, a set measures its origin and
        /// every one clicked, in order, no two boxed ones at one place along its way, and leaves out only one
        /// that is in line with one it measures.
        #[test]
        fn a_set_measures_every_place_its_points_reach(
            points in proptest::collection::vec((-9i32..9, -9i32..9, proptest::bool::ANY), 0..40),
            (up, to) in (proptest::bool::ANY, proptest::option::of((-30i32..30, -30i32..30))),
        ) {
            let at = |x: i32, y: i32| Vec2::new(f64::from(x), f64::from(y));
            let points: Vec<(Vec2, bool)> = points.iter().map(|(x, y, boxed)| (at(*x, *y), *boxed)).collect();
            let way = if up { Vec2::Y } else { Vec2::X };
            let kept = measured(&points, Some(way), to.map(|(x, y)| at(x, y)));
            proptest::prop_assert!(kept.windows(2).all(|two| two[0] < two[1]) && kept.first().copied().unwrap_or(0) == 0);
            let along = |i: usize| points[i].0.dot(way);
            for (i, (_, boxed)) in points.iter().enumerate() {
                if i == 0 || !boxed {
                    proptest::prop_assert!(kept.contains(&i), "{i} was clicked");
                }
                let same = kept.iter().filter(|k| along(**k) == along(i)).count();
                proptest::prop_assert!(same > 0, "{i} is measured by none");
                proptest::prop_assert!(!(*boxed && i > 0 && kept.contains(&i)) || same == 1, "{i} is measured twice");
            }
        }

        /// Fuzz (#33834): with points on any tilted edges a set measures along the last one picked that
        /// the pointer is beside, from a tenth of its length before one end to a tenth past the other,
        /// and as [`set_axis`] says beside none of them. With no pointer, its points reach no farther
        /// along the view's width, its height or any of those edges than along the way it takes.
        #[test]
        fn a_set_measures_along_any_tilted_edge_it_is_beside(
            edges in proptest::collection::vec(((-1e3f64..1e3, -1e3f64..1e3), (1.0f64..800.0, 1.0f64..800.0), proptest::bool::ANY), 1..5),
            holes in proptest::collection::vec((-1e3f64..1e3, -1e3f64..1e3), 0..4),
            at in (-1.5e3f64..1.5e3, -1.5e3f64..1.5e3),
        ) {
            let edges: Vec<[Vec2; 2]> = edges
                .iter()
                .map(|((x, y), (across, up), falls)| {
                    let start = Vec2::new(*x, *y);
                    [start, start + Vec2::new(*across, if *falls { -*up } else { *up })]
                })
                .collect();
            let on_edges = edges.iter().map(|edge| Point { corner: Value::Null, at: edge[0], tilted: Some(*edge), boxed: false });
            let on_holes = holes.iter().map(|(x, y)| Point { corner: Value::Null, at: Vec2::new(*x, *y), tilted: None, boxed: false });
            let draft = Draft {
                sheet: 1,
                revision: 0,
                view: 1,
                kind: SetKind::Ordinate,
                turn: Turn::default(),
                drawn: vec![Vec2::new(-1e3, -1e3), Vec2::new(1e3, 1e3)],
                points: on_edges.chain(on_holes).collect(),
                at: Vec2::ZERO,
                band: 1.0,
                lit: None,
                preview: None,
                laid_out: 0,
            };
            let points: Vec<Vec2> = draft.points.iter().map(|p| p.at).collect();
            let at = Vec2::new(at.0, at.1);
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
                    let off = unit(&way).perp().dot(line_direction(*a, *b).unwrap()).abs();
                    proptest::prop_assert!(way["along"].is_array() && off < 1e-9, "{way} beside {a:?} to {b:?}");
                }
                None => proptest::prop_assert_eq!(way, json!(set_axis(&draft.drawn, &points, at))),
            }

            let reach = |way: Vec2| points.iter().flat_map(|a| points.iter().map(move |b| (*b - *a).dot(way))).fold(0.0, f64::max);
            let furthest = draft.direction(&points, None);
            let far = reach(unit(&furthest));
            for other in edges.iter().filter_map(|[a, b]| line_direction(*a, *b)).chain([Vec2::X, Vec2::Y]) {
                proptest::prop_assert!(reach(other) <= far + 2e-6, "{furthest} reaches {far}, {other:?} {}", reach(other));
            }
        }

        /// Fuzz (#33834): anywhere on a sheet and off it, a point a hair within a millionth of a
        /// millimetre of one the set has is that one, and a hair farther off it isn't, whichever of its
        /// points it is.
        #[test]
        fn a_set_has_a_point_drawn_within_a_millionth_of_a_millimetre(
            points in proptest::collection::vec((-1e3f64..1e3, -1e3f64..1e3), 1..8),
            pick in 0usize..8,
            way in 0usize..4,
        ) {
            let points: Vec<Vec2> = points.iter().map(|(x, y)| Vec2::new(*x, *y)).collect();
            let near = points[pick % points.len()];
            let way = [Vec2::new(0.6, 0.8), Vec2::new(-0.8, 0.6), Vec2::X, -Vec2::Y][way];
            for (off, same) in [(0.0, true), (0.99e-6, true), (1.01e-6, false), (1e-5, false)] {
                proptest::prop_assert_eq!(already_in(points.iter().copied(), near + way * off), same, "{} mm off {:?}", off, near);
            }
        }
    }
}
