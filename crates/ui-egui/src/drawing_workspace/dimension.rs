//! The Drawing workspace's Dimension tool, as the sketch's: pick one edge of a view for its length,
//! or a circle's or an arc's radius or diameter; pick a second for the distance between the two, or
//! the angle between two lines that aren't parallel. A slot's round end gives its arc's centre, or the
//! slot's own with the panel's option. A curved face seen side on shows no circle: one
//! of its two outline lines, or both, gives a cylinder's diameter, a cone's included angle or a
//! sphere's SØ or SR, by the surface the face lies on in the model. The outline of only part of a
//! cylinder, such as a rounded corner, has no diameter: picked with another outline it gives the
//! distance between them. An outline of any other surface, such as a torus, has no size of its own
//! and is not picked, with a reason. Once the picks say what it measures, the
//! dimension follows the pointer until a click on the sheet, or Enter, places it, horizontal, vertical or
//! aligned by where the pointer is on the paper ([`linear_axis_past`], the sketch tool's rule), with the
//! word for it at the pointer ([`show_way`]), and
//! an angle in the sector the pointer is in ([`in_sector`]). A circle or an arc picked with a line
//! or another is measured from its centre, or from its near or far side by the panel's choice
//! ([`RoundEnd`]). A straight edge picked with a sphere's outline measures from the flat face beside
//! the edge to the sphere's far side. A cylinder's outline picked with a straight edge or another
//! cylinder's outline measures as two edges do: the angle between them, or the distance across to
//! the side picked. A click on another edge of the same view while one is picked
//! takes it as the second pick. A first click on a
//! pitch circle, nearer than the model line there or as near, picks the circle alone, for its
//! diameter, the PCD ([`centre_at`]). A centre mark or a centre line picked that way, or one
//! picked second to a model line, measures between them ([`CentreDraft`]), as does an automatic
//! centre mark or a hole grid line's end, picked as the hole centre it marks. Where a centre annotation
//! lies over a model line, Tab takes the line instead, and Tab again the annotation ([`cycle_pick`]).
//!
//! A drawing's dimensions are reference dimensions: each measures the view as it shows the model
//! and never drives it. The preview is `drawing.dimension.add` itself, dry run with the pointer as
//! its place (`line_through_mm`, or a radius's or a sphere's `text_to_mm`), so it is laid out as the placed one will be; the click adds the
//! same thing, and Enter adds it where the preview is ([`place_preview`]). Esc drops the picks, then leaves the tool,
//! through the workspace's own Esc.
use cad_geom::circle_points;
use cad_geom::det::DetMath;
use cad_geom::sketch::{along, end_margin, line_direction};
use cad_values::{Seg2, Vec2, Vec3};
use serde_json::{Value, json};
use solidcraft_engine::drawing_scene::{CentreHit, CentreObject};
use solidcraft_engine::sketch::{LinearAxis, in_sector, linear_axis_past};
use solidcraft_engine::{
    doc::{
        Document,
        drawing::{
            dimension::{EdgePick, RoundFace},
            flat_ref::FlatRef,
            line_maths::LineCoords,
            measure::LinearDirection,
        },
        expr::Kind,
        ids,
    },
    drawing_dimension_paper::Turn,
    geom::{PlaneGeom, Seg2Geom, Vec2Geom, Vec3Geom},
};
use solidcraft_theme::Tokens;

use super::close_panel;
use super::edge_pick::{Of, Picked, RELAYOUT_PX, Shape, at_scale, hovered_with_flat, paint_pick, pick_with_flat, with_outline, with_traced};
use crate::{
    SolveApp,
    dim_view::DimensionOrientation,
    drawing_sheet_page::{OnScreen, text_snap::TextSnap},
    ui_kit::{self, Button},
};

const COMMAND: &str = "drawing.dimension.add";
/// How finely a preview's curves and letters are flattened, on paper: finer than the sheet needs at
/// any zoom it shows a dimension being placed at.
const PREVIEW_TOLERANCE_MM: f64 = 0.01;
/// Two lines whose directions' cross product is under this are parallel.
const PARALLEL: f64 = 1e-6;
/// The box below and right of the pointer that its arrow covers, in points: the label at the pointer
/// stays clear of it, as far as the kit's tooltips at the pointer do.
const ARROW: f32 = 12.0;
/// The label at the pointer, for scenarios.
const WAY_LABEL: &str = "drawing:dimension:way";

/// What the tool keeps of the pointer for the picks it has, from one place of the preview to the next.
#[derive(Clone, Copy, Debug, Default)]
struct Pull {
    /// The way the lock last said the picks measure on the paper ([`Lock::axis`]): what the label at the
    /// pointer shows.
    said: Option<LinearAxis>,
    /// The least pull past an end that leaves Aligned, on paper: the band the tool picks with, so that a
    /// short edge takes a clear pull too.
    least_mm: f64,
}

impl Pull {
    /// How far past an end of the line from `a` to `b` the pointer still measures aligned: a tenth of the
    /// line, or nothing once it has left Aligned, which so comes back at the end itself and doesn't
    /// flicker where it changes.
    fn margin(self, a: Vec2, b: Vec2) -> f64 {
        match self.said {
            Some(LinearAxis::Horizontal | LinearAxis::Vertical) => 0.0,
            Some(LinearAxis::Aligned) | None => end_margin(a, b).max(self.least_mm),
        }
    }
}

/// Where the pointer is, and what the tool keeps of it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pointer {
    at: Vec2,
    pull: Pull,
}

impl From<Vec2> for Pointer {
    /// The pointer at `at`, with nothing said before.
    fn from(at: Vec2) -> Pointer {
        Pointer { at, pull: Pull::default() }
    }
}

impl Pointer {
    /// A pointer on the sheet, on the axes of a view turned by `turn`.
    fn back(self, turn: Turn) -> Pointer {
        Pointer { at: turn.back(self.at), ..self }
    }
}

/// The tool's picks and its preview, on one sheet as of one revision of the design.
pub(super) struct Draft {
    sheet: u64,
    revision: u64,
    view: u64,
    picks: Vec<Picked>,
    /// A straight edge picked alone makes the body's overall width or height, rounded corners
    /// included, not the edge's own length: set by a double-click on the edge or the panel's option.
    overall: bool,
    /// A slot's round end measures from the slot's centre, halfway between its two ends, not from
    /// the end's own (#38838): the panel's option.
    slot_centres: bool,
    /// Where the dimension ends on a picked circle or arc, set by the panel's choice.
    round_end: RoundEnd,
    pull: Pull,
    preview: Option<Preview>,
    /// Where the new dimension's text snaps, asked for the kind the picks made then (its direction
    /// follows the pointer): none asked yet, or the kind and its snaps if it has any.
    snap: Option<(Value, Option<TextSnap>)>,
}

/// A centre annotation picked (a centre mark, a centre line or a pitch circle), beside [`Draft`],
/// which picks model lines: alone, a pitch circle makes its diameter, its PCD; with a second pick,
/// a centre annotation or a model line, the distance between them ([`CentreDraft::params`]). A
/// model line picked first takes a centre annotation as its second this way too.
pub(super) struct CentreDraft {
    sheet: u64,
    revision: u64,
    view: u64,
    first: CentrePicked,
    second: Option<CentrePicked>,
    pull: Pull,
    preview: Option<Preview>,
}

/// One end of a [`CentreDraft`], as the sheet drew it when it was picked.
#[derive(Clone)]
enum CentrePicked {
    Centre(CentreHit),
    Model(Box<Picked>),
}

impl CentrePicked {
    /// The end `drawing.dimension.add` takes for it in a dimension between centres: a centre
    /// annotation by id, a straight model edge as the line it lies on, or a round one's centre, as
    /// the hole centre an automatic mark marks is (its rim, picked as the model has it now). None for
    /// anything else, which has no one point or line. `view` is the one it was picked on, which may
    /// draw a circle where the model has none ([`Picked::has_centre`]).
    fn end(&self, app: &SolveApp, view: u64) -> Option<Value> {
        match self {
            CentrePicked::Centre(hit) => match hit.object {
                CentreObject::Mark(id) => Some(json!({"mark": ids::encode(id)})),
                CentreObject::Line(id) => Some(json!({"line": ids::encode(id)})),
                CentreObject::Circle(id) => Some(json!({"circle": ids::encode(id)})),
                CentreObject::LineEnd(id, end) => {
                    let end = solidcraft_engine::doc::drawing::centre_line::ENDS.get(usize::from(end))?;
                    Some(json!({"line_end": {"line": ids::encode(id), "end": end}}))
                }
                // A radius measures only an angle.
                CentreObject::Radius(..) => None,
                CentreObject::Automatic(..) => {
                    let rim = hit.rim.as_ref()?;
                    let EdgePick::Index { body, index } = app.session.doc.edge_pick(&app.session.model, rim)? else { return None };
                    Some(json!({"point": {"centre": {"body": body, "index": index}, "path": rim.path}}))
                }
            },
            CentrePicked::Model(picked) if picked.is_outline() => None,
            CentrePicked::Model(picked) => match picked.on_view() {
                Shape::Straight(_) => Some(json!({"edge": picked.edge()})),
                Shape::Round(_) if picked.has_centre(app, Some(view)) => Some(json!({"point": picked.centre()})),
                _ => None,
            },
        }
    }

    /// The line `drawing.dimension.add` takes for it in an angle between centre lines: a centre line
    /// or a pitch circle's radius by id, or a straight model edge. None for anything else.
    fn angle_line(&self) -> Option<Value> {
        match self {
            CentrePicked::Centre(hit) => match hit.object {
                CentreObject::Line(id) => Some(json!({"line": ids::encode(id)})),
                CentreObject::Radius(circle, hole) => Some(json!({"radius": {"circle": ids::encode(circle), "hole": hole}})),
                CentreObject::Mark(_) | CentreObject::Circle(_) | CentreObject::LineEnd(..) | CentreObject::Automatic(..) => None,
            },
            CentrePicked::Model(picked) if picked.is_outline() => None,
            CentrePicked::Model(picked) => matches!(picked.on_view(), Shape::Straight(_)).then(|| json!({"edge": picked.edge()})),
        }
    }

    /// Its line on the view's own axes, before the view's turn, for a line or a radius.
    fn line_on_view(&self) -> Option<[Vec2; 2]> {
        match self {
            CentrePicked::Centre(hit) if matches!(hit.object, CentreObject::Line(_) | CentreObject::Radius(..)) => {
                let (first, last) = (hit.path.first()?.point_at(0.0), hit.path.last()?.point_at(1.0));
                Some([first, last].map(|p| hit.turn.back(p)))
            }
            CentrePicked::Centre(_) => None,
            CentrePicked::Model(picked) => match picked.on_view() {
                Shape::Straight(ends) => Some(ends),
                _ => None,
            },
        }
    }

    fn is_radius(&self) -> bool {
        matches!(self, CentrePicked::Centre(CentreHit { object: CentreObject::Radius(..), .. }))
    }

    /// Where it is on the view's own axes, before the view's turn: a point, or none for a line.
    fn point_on_view(&self) -> Option<Vec2> {
        match self {
            CentrePicked::Centre(hit) => hit.centre.map(|centre| hit.turn.back(centre)),
            CentrePicked::Model(picked) => match picked.on_view() {
                Shape::Round(centre) => Some(centre),
                _ => None,
            },
        }
    }

    fn paint(&self, painter: &egui::Painter, at: OnScreen) {
        match self {
            CentrePicked::Centre(hit) => paint_pick(painter, at, Shape::Other, &hit.path),
            CentrePicked::Model(picked) => paint_pick(painter, at, picked.shape, &picked.stroke),
        }
    }
}

impl CentreDraft {
    /// What `drawing.dimension.add` takes for the picks with the pointer at `at`, or none while
    /// they make nothing yet. A pitch circle alone: its PCD, the text where the pointer is, its
    /// leader turned to it, as a radius's is. Two ends: the distance between them, its line through
    /// the pointer; square to a line, or between two points the way the tool's [`Lock`] says, on the
    /// view's own axes.
    fn params(&self, app: &SolveApp, at: Vec2) -> Option<Value> {
        let view = ids::encode(self.view);
        let Some(second) = &self.second else {
            let CentrePicked::Centre(CentreHit { object: CentreObject::Circle(circle), .. }) = &self.first else { return None };
            return Some(json!({"view": view, "kind": {"pitch": {"circle": ids::encode(*circle)}}, "text_to_mm": [at.x, at.y]}));
        };
        let turn = self.turn();
        // Two lines that meet, or a pitch circle's radius with a line: the angle between them, in
        // the sector the pointer is in; two radii, the angle at the circle's centre, round the other
        // side of it (reflex) with the pointer on the far side of the centre from the holes.
        if let Some((one, other)) = self.first.line_on_view().zip(second.line_on_view()) {
            let meet = smaller_angle(one, other);
            let radii = (self.first.is_radius(), second.is_radius());
            if meet.is_some() || radii.0 || radii.1 {
                let (a, b) = (self.first.angle_line()?, second.angle_line()?);
                let t = turn.back(at);
                let outside = |(vertex, d0, sweep): (Vec2, Vec2, f64)| !(in_sector(d0, sweep, t - vertex) || in_sector(-d0, sweep, t - vertex));
                let holes_side = |(vertex, ..): (Vec2, Vec2, f64)| {
                    let out = |radius: [Vec2; 2]| circle_points::ray_out(vertex, radius);
                    out(one).zip(out(other)).is_none_or(|(u, v)| circle_points::opens_towards(vertex, u, v, t))
                };
                let other_side = if radii.0 && radii.1 { meet.is_some_and(|m| !holes_side(m)) } else { meet.is_some_and(outside) };
                let kind = json!({"centre_angle": {"a": a, "b": b, "other_side": other_side}});
                return Some(json!({"view": view, "kind": kind, "line_through_mm": [at.x, at.y]}));
            }
        }
        let (a, b) = (self.first.end(app, self.view)?, second.end(app, self.view)?);
        let direction = match (self.first.point_on_view(), second.point_on_view()) {
            (Some(p), Some(q)) => lock(app).direction(&app.session.doc, turn, Some([p, q]), Pointer { at, pull: self.pull }.back(turn))?,
            _ => LinearDirection::Aligned,
        };
        Some(json!({"view": view, "kind": {"centres": {"a": a, "b": b, "direction": direction}}, "line_through_mm": [at.x, at.y]}))
    }

    /// The turn of the view it is picked on.
    fn turn(&self) -> Turn {
        match &self.first {
            CentrePicked::Centre(hit) => hit.turn,
            CentrePicked::Model(picked) => picked.turn,
        }
    }

    /// [`Draft::says`], between two points.
    fn says(&self, app: &SolveApp, at: Vec2) -> Option<LinearAxis> {
        let ends = [self.first.point_on_view()?, self.second.as_ref()?.point_on_view()?];
        lock(app).axis(self.turn(), Some(ends), Pointer { at, pull: self.pull }.back(self.turn()))
    }

    /// Whether it waits for a second pick: anything but a pitch circle alone.
    fn waits_for_second(&self) -> bool {
        self.second.is_none() && !matches!(&self.first, CentrePicked::Centre(CentreHit { object: CentreObject::Circle(_), .. }))
    }
}

/// How much farther than the model line under the pointer a centre annotation may be and still be
/// picked instead, on paper: a tie goes to the annotation, drawn over the lines it marks.
const CENTRE_TIE_MM: f64 = 0.05;

/// The centre annotation a click at `point` takes instead of the model line there (`line`, its
/// stroke): the one under the pointer ([`nearest_centre`]), unless Tab asked for the line there
/// ([`cycle_pick`]).
fn centre_at(app: &mut SolveApp, sheet: u64, point: Vec2, band: f64, line: Option<&[Seg2]>) -> Option<CentreHit> {
    let hover = app.drawing_workspace.centre_hover.as_ref();
    if hover.is_some_and(|h| h.line_first && h.sheet == sheet && h.at.dist(point) <= band) {
        return None;
    }
    nearest_centre(app, sheet, point, band, line)
}

/// The centre annotation under the pointer at `point`, when it is no farther than the model line
/// there (`line`, its stroke), give or take [`CENTRE_TIE_MM`].
fn nearest_centre(app: &mut SolveApp, sheet: u64, point: Vec2, band: f64, line: Option<&[Seg2]>) -> Option<CentreHit> {
    let hit = solidcraft_engine::drawing_scene::centre_at(&mut app.session, sheet, point, band).ok().flatten()?;
    let off = |seg: &Seg2| seg.point_at(seg.closest_param(point)).dist(point);
    let to_line = line.map_or(f64::INFINITY, |stroke| stroke.iter().map(off).fold(f64::INFINITY, f64::min));
    if hit.distance_mm > to_line + CENTRE_TIE_MM {
        return None;
    }
    Some(hit)
}

/// The centre annotation shaded under the pointer, kept while the pointer rests there and the sheet
/// is as drawn, as [`hovered`] keeps the line.
pub(super) struct CentreHover {
    sheet: u64,
    revision: u64,
    drawn: u64,
    at: Vec2,
    hit: CentreHit,
    /// Tab asked for the model line under it instead ([`cycle_pick`]), until the pointer moves on.
    line_first: bool,
}

/// The centre annotation a click at `point` would pick ([`centre_at`]), looked up once for each
/// place the pointer rests. A miss isn't kept, as [`hovered`] keeps none; one Tab set aside is kept,
/// for the next Tab to take back, and shades nothing.
fn hovered_centre(app: &mut SolveApp, at: OnScreen, sheet: u64, point: Vec2, band: f64, line: Option<&[Seg2]>) -> Option<CentreHit> {
    let revision = app.session.revision;
    let drawn = solidcraft_engine::drawing_scene::drawn_serial(&app.session);
    let kept = app
        .drawing_workspace
        .centre_hover
        .take()
        .filter(|h| h.sheet == sheet && h.revision == revision && h.drawn == drawn && h.at.dist(point) * at_scale(at) <= RELAYOUT_PX);
    let fresh = |app: &mut SolveApp| nearest_centre(app, sheet, point, band, line);
    let hover = kept.or_else(|| fresh(app).map(|hit| CentreHover { sheet, revision, drawn, at: point, hit, line_first: false }))?;
    let hit = (!hover.line_first).then(|| hover.hit.clone());
    app.drawing_workspace.centre_hover = Some(hover);
    hit
}

/// Tab (#32487): where the pointer rests on a centre annotation that lies over a model line, a click
/// takes the line instead; Tab again takes the annotation back. Moving the pointer on forgets the
/// choice. Whether the tool took the key: only while the Dimension tool shades such a pair, so
/// otherwise Tab is left to the rest of the app.
pub(crate) fn cycle_pick(app: &mut SolveApp) -> bool {
    let line_under = app.drawing_workspace.edge_hover.as_ref().is_some_and(super::edge_pick::Hover::has_line);
    let Some(hover) = app.drawing_workspace.centre_hover.as_mut() else { return false };
    if !(line_under || hover.line_first) {
        return false;
    }
    hover.line_first = !hover.line_first;
    true
}

/// The second end a click at `point` takes for `draft`, on its view: a centre annotation, nearer
/// than the model line there or as near ([`centre_at`]), other than the first; else the model line,
/// when it makes an end ([`CentrePicked::end`]). The line is the one the tool's other picks take, so
/// the covered one with "Prefer hidden lines" ticked ([`pick_with_flat`]).
fn second_end(app: &mut SolveApp, sheet: u64, point: Vec2, band: f64, draft: &CentreDraft) -> Option<CentrePicked> {
    let line = match pick_with_flat(app, sheet, point, band, true) {
        Ok(line) => line,
        Err(error) => {
            app.set_status(error, true);
            None
        }
    };
    let first = match &draft.first {
        CentrePicked::Centre(hit) => Some(hit.object),
        CentrePicked::Model(_) => None,
    };
    let stroke = line.as_ref().map(|(_, picked)| picked.stroke.as_slice());
    if let Some(hit) = centre_at(app, sheet, point, band, stroke).filter(|hit| hit.view == draft.view && Some(hit.object) != first) {
        return Some(CentrePicked::Centre(hit));
    }
    let model = line.filter(|(view, _)| *view == draft.view).map(|(_, picked)| CentrePicked::Model(Box::new(picked)))?;
    model.end(app, draft.view).is_some().then_some(model)
}

/// The centre draft on the sheet: a click takes a second end, or places what the picks make where
/// the engine takes it, else keeps them, with the status bar saying why. The picks are shaded with
/// the dimension following the pointer, and before the second pick the end a click would take.
fn on_centre(
    app: &mut SolveApp,
    painter: &egui::Painter,
    at: OnScreen,
    (sheet, point, band): (u64, Vec2, f64),
    clicked: bool,
    mut draft: CentreDraft,
) -> Option<CentreDraft> {
    if clicked {
        let second = if draft.second.is_none() { second_end(app, sheet, point, band, &draft) } else { None };
        match second {
            Some(second) => {
                draft.second = Some(second);
                draft.pull.said = None;
                draft.preview = None;
            }
            // `run` puts a refusal's reason in the status bar itself.
            None => match draft.params(app, point) {
                Some(params) => {
                    if app.run(COMMAND, params).is_ok() {
                        return None;
                    }
                }
                None if draft.second.is_some() => app.set_status(tr!("ui.drawing_dimension_tool.measures_nothing"), true),
                None => app.set_status(tr!("ui.drawing_dimension_tool.second"), true),
            },
        }
    }
    if draft.second.is_none() {
        let line = hovered_with_flat(app, at, sheet, point, band, true).filter(|(view, _)| *view == draft.view);
        let stroke = line.as_ref().map(|(_, edge)| edge.stroke.as_slice());
        // Pick edge takes only an edge.
        let centre = if lock(app).picking_edge { None } else { hovered_centre(app, at, sheet, point, band, stroke) };
        match centre {
            Some(hit) if hit.view == draft.view => paint_pick(painter, at, Shape::Other, &hit.path),
            _ => {
                if let Some((_, edge)) = line {
                    paint_pick(painter, at, edge.shape, &edge.stroke);
                }
            }
        }
    }
    if draft.preview.as_ref().is_none_or(|p| p.at.dist(point) * at_scale(at) > RELAYOUT_PX) {
        draft.pull.least_mm = band;
        draft.preview = draft.params(app, point).map(|params| laid_out(app, &params, point));
        draft.pull.said = draft.says(app, point);
    }
    draft.first.paint(painter, at);
    if let Some(second) = &draft.second {
        second.paint(painter, at);
    }
    if let Some(marks) = draft.preview.as_ref().and_then(|p| p.marks.as_ref()) {
        at.paint_preview(painter, marks, Vec2::ZERO, Tokens::get().accent);
        show_way(app, painter, draft.pull.said);
    }
    painter.ctx().request_repaint();
    Some(draft)
}

/// Where a dimension of a circle or an arc with a line or another ends on it (#35223): its centre,
/// or the side of it nearest to or farthest from the other pick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RoundEnd {
    #[default]
    Centre,
    Near,
    Far,
}

/// The panel's choices, in the order it lists them.
const ROUND_ENDS: [RoundEnd; 3] = [RoundEnd::Centre, RoundEnd::Near, RoundEnd::Far];

/// What the pointer did on the sheet this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Clicks {
    /// A click that isn't the second of a double-click.
    pub clicked: bool,
    /// A double-click.
    pub double: bool,
}

impl Clicks {
    /// The frame's clicks from egui's two answers. A user's double-click is two frames: the first
    /// click only `clicked`, the second `clicked` and `double_clicked` both, which is the
    /// double-click alone, not another click for the tool to place something with.
    pub(crate) fn of_frame(clicked: bool, double_clicked: bool) -> Clicks {
        Clicks { clicked: clicked && !double_clicked, double: double_clicked }
    }

    /// Whether this frame offers the overall size option (a hint at the panel's checkbox): a
    /// double-click, on a draft that offers it, on the edge it picked (`on_picked_edge` is only asked
    /// when the rest holds). It sets nothing.
    pub(crate) fn offers_overall(self, offers: bool, on_picked_edge: impl FnOnce() -> bool) -> bool {
        self.double && offers && on_picked_edge()
    }
}

impl Draft {
    /// Whether the picks are one straight edge along the view's width or height, the only thing an
    /// overall size is asked of: a slanted edge is not offered it, since it would measure the edge.
    fn offers_overall(&self) -> bool {
        // A flat pattern view's edge has no model body to size: its blank is between two edges.
        let model = |one: &Picked| !matches!(one.of, Of::Flat(_));
        matches!(self.picks.as_slice(), [one] if model(one) && matches!(one.on_view(), Shape::Straight([a, b]) if overall_direction(a, b).is_some()))
    }

    /// Whether the picks are a circle or an arc with a centre and a straight edge or another such,
    /// which is what the choice between its centre and its sides is offered for. Not on a section
    /// view or a detail of one, where the command takes no outermost point.
    fn offers_round_end(&self, app: &SolveApp) -> bool {
        let drawing = app.session.drawing(COMMAND).ok();
        if drawing.and_then(|d| d.resolve_view(self.view).ok()).is_some_and(|view| view.cut.is_some()) {
            return false;
        }
        let round = |one: &Picked| matches!(one.on_view(), Shape::Round(_));
        let takes = |one: &Picked| {
            matches!(one.of, Of::Edge(_))
                && match one.on_view() {
                    Shape::Straight(_) => true,
                    Shape::Round(_) => one.has_centre(app, None),
                    // A circle drawn as an ellipse is measured from its centre only.
                    Shape::Ellipse(_) | Shape::Other => false,
                }
        };
        matches!(self.picks.as_slice(), [a, b] if (round(a) || round(b)) && takes(a) && takes(b))
    }

    /// Where the dimension ends on a picked circle or arc.
    fn set_round_end(&mut self, end: RoundEnd) {
        self.round_end = end;
        self.preview = None;
    }

    /// Whether the picks are one outline of part of a cylinder (a fillet's quarter round), which
    /// has no size alone: past its ends it waits for a second line to measure to (#27328). Beside
    /// it, where it shows its own length (#23177), a preview shows instead. So is a lone ellipse a
    /// tilted circle makes, picked for its centre (#33120).
    fn waits_for_second(&self) -> bool {
        let waits = |one: &Picked| one.is_part_of_cylinder() || matches!(one.shape, Shape::Ellipse(_));
        !self.overall && self.preview.is_none() && matches!(self.picks.as_slice(), [one] if waits(one))
    }

    /// Asks for the body's overall size (or the edge's own length) when [`Draft::offers_overall`].
    fn set_overall(&mut self, on: bool) {
        if self.offers_overall() {
            self.overall = on;
            self.preview = None;
        }
    }
}

/// The centre of the end and the slot's, in the design's frame, when `picked` is a slot's round end.
fn slot_end(app: &SolveApp, picked: &Picked) -> Option<[Vec3; 2]> {
    let (Of::Edge(index), Shape::Round(_)) = (&picked.of, picked.shape) else { return None };
    app.session.doc.slot_centre(&app.session.model, &EdgePick::Index { body: picked.body.clone(), index: *index }, &picked.path)
}

/// Whether the open draft's picks can measure from a slot's centre ([`has_slot_centre`]).
fn offers_slot_centres(app: &SolveApp) -> bool {
    app.drawing_workspace.dimension.as_ref().is_some_and(|draft| has_slot_centre(app, &draft.picks))
}

/// Whether two picks can measure from a slot's centre: at least one is a slot's round end, and they
/// aren't the two ends of one slot, whose centre is one point.
fn has_slot_centre(app: &SolveApp, picks: &[Picked]) -> bool {
    let [first, second] = picks else { return false };
    match (slot_end(app, first), slot_end(app, second)) {
        (Some([_, a]), Some([_, b])) => a.dist(b) > 1e-6,
        (a, b) => a.is_some() || b.is_some(),
    }
}

/// Measures the open draft's slot ends from their slots' centres, or from their own again, as the
/// panel's checkbox does. Whether the draft offers it.
pub(crate) fn set_slot_centres(app: &mut SolveApp, on: bool) -> bool {
    let offers = offers_slot_centres(app);
    if offers && let Some(draft) = app.drawing_workspace.dimension.as_mut() {
        draft.slot_centres = on;
        draft.pull.said = None;
        draft.preview = None;
    }
    offers
}

/// The picks with their circles moved to the slots' centres on paper, where each slot's round end is
/// measured from the slot's centre.
fn slot_centre_picks(app: &SolveApp, draft: &Draft) -> Option<Vec<Picked>> {
    if !draft.slot_centres || !has_slot_centre(app, &draft.picks) {
        return None;
    }
    let view = app.session.drawing(COMMAND).ok()?.resolve_view(draft.view).ok()?;
    let moved = |picked: &Picked| -> Picked {
        let mut picked = picked.clone();
        if let (Shape::Round(centre), Some([end, slot])) = (picked.shape, slot_end(app, &picked)) {
            let along = (view.basis.to_local(slot) - view.basis.to_local(end)) * view.scale.value.factor();
            picked.shape = Shape::Round(centre + picked.turn.on(along));
        }
        picked
    };
    Some(draft.picks.iter().map(moved).collect())
}

/// The picks' dimension with each slot's round end measured from the slot's centre: as [`kind_for`]
/// makes it of those picks ([`slot_centre_picks`]).
fn slot_centre_kind(app: &SolveApp, draft: &Draft, at: Vec2) -> Option<Value> {
    let picks = slot_centre_picks(app, draft)?;
    let mut kind = kind_for(app, draft.view, &picks, Pointer { at, pull: draft.pull })?;
    let linear = kind.get_mut("linear")?;
    for picked in picks.iter().filter(|picked| slot_end(app, picked).is_some()) {
        for end in ["a", "b"] {
            if linear[end] == picked.centre() {
                linear[end] = json!({"slot_centre": picked.centre()["centre"], "path": picked.path});
            }
        }
    }
    Some(kind)
}

/// Sets the open draft's overall size option, as the panel's checkbox does. Whether the draft offers it.
pub(crate) fn set_overall(app: &mut SolveApp, on: bool) -> bool {
    app.drawing_workspace.dimension.as_mut().is_some_and(|draft| {
        draft.set_overall(on);
        draft.offers_overall()
    })
}

/// Sets the open draft's choice of where on a circle or an arc it ends, as the panel's choice does.
/// Whether the draft offers it.
pub(crate) fn set_round_end(app: &mut SolveApp, end: RoundEnd) -> bool {
    let Some(mut draft) = app.drawing_workspace.dimension.take() else { return false };
    let offered = draft.offers_round_end(app);
    if offered {
        draft.set_round_end(end);
    }
    app.drawing_workspace.dimension = Some(draft);
    offered
}

/// The dimension the picks make with the pointer at `at`, drawn as it will be placed.
struct Preview {
    at: Vec2,
    /// The dimension alone on its sheet, as the sheet will draw it once placed.
    marks: Option<crate::drawing_sheet_page::Marks>,
    /// Why the engine won't place it here, when it won't (#20181): the panel says so before the
    /// click, where the preview would otherwise just be missing.
    refused: Option<String>,
}

/// A picked stroke [`shape_of`](super::edge_pick::shape_of) finds neither straight nor round, as round when the engine measures
/// its radius in `view` all the same: the end of a variable fillet (#26625) keeps to the circle its
/// ends and end directions give only within the tolerance the engine reads that circle to, not the
/// millionth a stroke is held to on paper. The radius is added on a copy of the session, as the
/// preview is ([`preview`]), so nothing is added, and nothing the session counts or records (usage,
/// the crash journal, an edit about to start) sees it. Its centre on paper is [`stroke_centre`]'s:
/// it only tells which way a dimension between two centres runs.
fn measured_round(app: &SolveApp, view: u64, picked: &Picked) -> Option<Shape> {
    let params = json!({"view": ids::encode(view), "kind": {"radial": {"edge": picked.edge()}}});
    app.session.scratch().execute(COMMAND, &params).ok()?;
    stroke_centre(&picked.stroke).map(Shape::Round)
}

/// A circle the view shows as an ellipse (a tilted circle's edge, #33120) is picked all the same
/// where the engine finds its centre: it pairs with a line or a circle by that centre, though it has
/// no radius in this view to measure alone ([`Shape::Ellipse`]). Its centre on paper only tells which
/// way a dimension between two centres runs, and is exact only for a closed stroke (the middle of
/// its bounds); an arc of the ellipse, drawn where hidden lines cut it, has no centre that three of
/// its points give, so none is read and such a pair measures aligned.
fn centre_round(app: &SolveApp, picked: &Picked) -> Option<Shape> {
    if !picked.has_centre(app, None) {
        return None;
    }
    let (first, last) = (picked.stroke.first()?.point_at(0.0), picked.stroke.last()?.point_at(1.0));
    if first.dist(last) > 1e-6 {
        return Some(Shape::Ellipse(None));
    }
    let points = picked.stroke.iter().flat_map(|seg| (0..=24).map(|i| seg.point_at(f64::from(i) / 24.0)));
    let (lo, hi) = points.fold((first, first), |(lo, hi), p| (Vec2::new(lo.x.min(p.x), lo.y.min(p.y)), Vec2::new(hi.x.max(p.x), hi.y.max(p.y))));
    Some(Shape::Ellipse(Some((lo + hi) * 0.5)))
}

/// Whether a shape has a centre to pair by ([`Picked::has_centre`] asks the engine).
fn is_round(shape: Shape) -> bool {
    matches!(shape, Shape::Round(_) | Shape::Ellipse(_))
}

/// Its centre on paper, where the shape reads one.
fn paper_centre(shape: Shape) -> Option<Vec2> {
    match shape {
        Shape::Round(centre) => Some(centre),
        Shape::Ellipse(centre) => centre,
        _ => None,
    }
}

/// Both shapes' centres on paper, where each reads one.
fn paper_centres(a: Shape, b: Shape) -> Option<[Vec2; 2]> {
    Some([paper_centre(a)?, paper_centre(b)?])
}

/// The centre on paper of the circle through a stroke's start, a point in its middle and its end,
/// as the engine finds an edge's centre (`edge_circle`). The middle point is where the middle
/// piece starts, a point the view drew on the curve, or the middle of a stroke drawn as one piece
/// (a spline the view keeps as one Bézier). `None` for a stroke whose three points lie on one line.
fn stroke_centre(stroke: &[Seg2]) -> Option<Vec2> {
    let (first, last) = (stroke.first()?.point_at(0.0), stroke.last()?.point_at(1.0));
    let middle = match stroke {
        [only] => only.point_at(0.5),
        _ => stroke.get(stroke.len() / 2)?.point_at(0.0),
    };
    solidcraft_kernel::planar::circumcentre(first.into(), middle.into(), last.into()).map(Into::into)
}

/// A lone outline as the edge it traces, when the engine refuses what the outline alone measures: a
/// torus shows its radius only side on, and seen along its axis its outline traces a rim (#33716).
/// Dry run on a copy of the session, as [`measured_round`] is.
fn refused_alone(app: &SolveApp, view: u64, picked: &Picked) -> Option<Picked> {
    let edge = picked.traced_edge()?;
    if picked.round != Some(RoundFace::Torus) {
        return None;
    }
    let params = json!({"view": ids::encode(view), "kind": {"torus": {"face": picked.edge()}}});
    app.session.scratch().execute(COMMAND, &params).is_err().then_some(edge)
}

/// The picks that make a dimension at `at`: as they are when they do, so an outline keeps its own
/// meaning, else with one outline, or both, taken as the edge it traces (#33716). None when neither way does.
fn dimensionable(app: &SolveApp, view: u64, picks: &[Picked], at: Vec2) -> Option<Vec<Picked>> {
    if made_kind(app, view, picks, at, RoundEnd::Centre).is_some() {
        return Some(picks.to_vec());
    }
    let [first, second] = picks else { return None };
    let (a, b) = (first.traced_edge(), second.traced_edge());
    [[Some(first.clone()), b.clone()], [a.clone(), Some(second.clone())], [a, b]]
        .into_iter()
        .filter_map(|pair| {
            let [a, b] = pair;
            Some(vec![a?, b?])
        })
        .find(|picks| made_kind(app, view, picks, at, RoundEnd::Centre).is_some())
}

/// A linear dimension's direction as `drawing.dimension.add` takes it, square to a line running
/// along `dir`: horizontal or vertical when that is one, else along it.
fn across(dir: Vec2) -> Value {
    across_axis(dir).0
}

/// [`across`], with the axis it measures along on the view's own axes.
fn across_axis(dir: Vec2) -> (Value, Vec2) {
    let n = dir.perp();
    if n.y.abs() <= PARALLEL * n.len() {
        (json!("horizontal"), Vec2::new(1.0, 0.0))
    } else if n.x.abs() <= PARALLEL * n.len() {
        (json!("vertical"), Vec2::new(0.0, 1.0))
    } else {
        (json!({"along": [n.x, n.y]}), n)
    }
}

/// Which way the tool's linear dimensions measure, kept from one dimension to the next until it is
/// changed, as the sketch's Dimension tool keeps its choice (#32740). It applies where Auto would
/// read the pointer: an edge's length, and the distance between two centres or two circles' sides.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Lock {
    /// The sketch tool's choice, the same rule ([`DimensionOrientation::axis`]), Horizontal and
    /// Vertical on the paper; unused while `rotated`.
    orientation: DimensionOrientation,
    /// Along a way of the user's: the typed `angle`, or the edge picked for it.
    rotated: bool,
    /// The angle from the paper's horizontal, anticlockwise: a number in degrees, a parameter or a
    /// formula.
    angle: String,
    /// The run of the edge "Pick edge" took, on the paper; typing an angle drops it.
    along: Option<Vec2>,
    /// The next click on a straight edge sets the way along it, instead of picking it.
    picking_edge: bool,
}

impl Lock {
    /// Which way a dimension between the two `ends` measures on the paper with the pointer at `pointer`,
    /// both on the axes of a view turned by `turn`: Auto reads the ends and the pointer as they lie on the
    /// paper ([`Turn::ends_on`]), by the sketch tool's rule ([`linear_axis_past`]), and is aligned where the
    /// paper doesn't give the ends ([`paper_centre`]). None while Rotated, which has a way of its own.
    fn axis(&self, turn: Turn, ends: Option<[Vec2; 2]>, pointer: Pointer) -> Option<LinearAxis> {
        let auto = || {
            let Some([a, b]) = ends.map(|ends| turn.ends_on(ends)) else { return LinearAxis::Aligned };
            linear_axis_past(a, b, turn.on(pointer.at), pointer.pull.margin(a, b))
        };
        (!self.rotated).then(|| self.orientation.axis(auto))
    }

    /// The `direction` a linear dimension between the two `ends` takes with the pointer at `pointer`, all on
    /// the axes of a view turned by `turn`. Every way but aligned is the paper's ([`Lock::axis`]).
    fn direction(&self, doc: &Document, turn: Turn, ends: Option<[Vec2; 2]>, pointer: Pointer) -> Option<LinearDirection> {
        let way = match self.axis(turn, ends, pointer) {
            Some(LinearAxis::Aligned) => LinearDirection::Aligned,
            Some(LinearAxis::Horizontal) => LinearDirection::Horizontal,
            Some(LinearAxis::Vertical) => LinearDirection::Vertical,
            None => LinearDirection::Along(self.rotation(doc)?),
        };
        Some(turn.on_view(way))
    }

    /// The `direction` between two circles of centres `a` and `b` that ends on their sides, with the
    /// unit way it runs along on the view's own axes: [`Lock::direction`], but an outermost point
    /// needs a way of its own, so aligned is given as the way from `a` to `b`.
    fn way(&self, doc: &Document, turn: Turn, a: Vec2, b: Vec2, pointer: Pointer) -> Option<(LinearDirection, Vec2)> {
        let way = match self.direction(doc, turn, Some([a, b]), pointer)? {
            axis @ LinearDirection::Horizontal => return Some((axis, Vec2::new(1.0, 0.0))),
            axis @ LinearDirection::Vertical => return Some((axis, Vec2::new(0.0, 1.0))),
            LinearDirection::Aligned => line_direction(a, b)?,
            LinearDirection::Along(way) => line_direction(Vec2::ZERO, way)?,
        };
        Some((LinearDirection::Along(way), way))
    }

    /// Rotated's way on the paper: the picked edge's run, else the unit way at the typed angle, which
    /// is 0 while the field is empty; `None` when what is typed isn't an angle.
    fn rotation(&self, doc: &Document) -> Option<Vec2> {
        if self.along.is_some() {
            return self.along;
        }
        // The field keeps no expression, so `name = value` defines nothing here (#4071).
        crate::length_input::no_definition(&self.angle, "").ok()?;
        crate::length_input::eval_or_zero(doc, &self.angle, Kind::Angle).ok().map(Vec2::from_angle)
    }
}

/// The open drawing tool's lock, for the card and the tests.
pub(crate) fn lock(app: &SolveApp) -> &Lock {
    &app.drawing_workspace.dimension_lock
}

/// Changes the lock and lays the open dimension's preview out again at once.
fn set_lock(app: &mut SolveApp, lock: Lock) {
    if app.drawing_workspace.dimension_lock != lock {
        app.drawing_workspace.dimension_lock = lock;
        if let Some(draft) = app.drawing_workspace.dimension.as_mut() {
            draft.pull.said = None;
            draft.preview = None;
        }
        if let Some(draft) = app.drawing_workspace.dimension_centre.as_mut() {
            draft.pull.said = None;
            draft.preview = None;
        }
    }
}

/// Ends Pick edge, as putting the tool away does: the next time the tool starts, a click picks. The
/// way it measures stays.
pub(super) fn stop_picking_edge(app: &mut SolveApp) {
    app.drawing_workspace.dimension_lock.picking_edge = false;
}

/// Locks the tool to `orientation`, as its card's choice does.
pub(crate) fn set_orientation(app: &mut SolveApp, orientation: DimensionOrientation) {
    let lock = Lock { orientation, rotated: false, picking_edge: false, ..lock(app).clone() };
    set_lock(app, lock);
}

/// Locks the tool to Rotated at `angle`, as the card's choice and its Angle field do.
pub(crate) fn set_rotated(app: &mut SolveApp, angle: &str) {
    let lock = Lock { rotated: true, angle: angle.into(), along: None, ..lock(app).clone() };
    set_lock(app, lock);
}

/// The card's Rotated choice: the angle typed before, or 0 the first time, so the field never opens
/// empty.
pub(crate) fn choose_rotated(app: &mut SolveApp) {
    let angle = lock(app).angle.trim().to_owned();
    set_rotated(app, if angle.is_empty() { "0" } else { &angle });
}

/// Where two lines meet on paper, and the smaller angle between them there as the layout draws it
/// (the first ray and the sweep): the frame [`in_sector`] tests the pointer against.
fn smaller_angle(a: [Vec2; 2], b: [Vec2; 2]) -> Option<(Vec2, Vec2, f64)> {
    let (da, db) = ((a[1] - a[0]).normalized()?, (b[1] - b[0]).normalized()?);
    let turn = da.perp().dot(db);
    if turn.abs() < PARALLEL {
        return None;
    }
    let vertex = a[0] + da * ((b[0] - a[0]).perp().dot(db) / turn);
    let ray = |p: Vec2, q: Vec2| (if p.dist(vertex) >= q.dist(vertex) { p } else { q } - vertex).normalized();
    let (from_a, from_b) = (ray(a[0], a[1]).unwrap_or(da), ray(b[0], b[1]).unwrap_or(db));
    let from_b = if from_a.dot(from_b) < 0.0 { -from_b } else { from_b };
    let cross = from_a.perp().dot(from_b);
    let d0 = if cross >= 0.0 { from_a } else { from_b };
    Some((vertex, d0, cross.abs().det_atan2(from_a.dot(from_b))))
}

/// The `kind` of `drawing.dimension.add` the picks make with the pointer at `at`, as the sketch's
/// Dimension tool reads the same picks: one line its length, one circle or arc its size, two lines
/// the angle between them or, parallel, the distance across them, a line and a circle from the line
/// to the centre, two circles between their centres. A curve the view draws as a whole circle has a
/// centre there, round in the model or not ([`Picked::has_centre`]). Outlines are measured by
/// [`outline_kind`].
///
/// `at` is on the sheet, as the picks of view `view` are drawn. Which way it measures is worked out on the view's own
/// axes ([`Picked::on_view`]), as the command reads it. A length or a distance between centres measures
/// as the tool's [`Lock`] says ([`lock_ends`]).
pub(crate) fn kind_for(app: &SolveApp, view: u64, picks: &[Picked], at: impl Into<Pointer>) -> Option<Value> {
    // The picks are all of one view, so of one turn.
    let turn = picks.first()?.turn;
    let pointer = at.into().back(turn);
    let at = pointer.at;
    let lock = &app.drawing_workspace.dimension_lock;
    if picks.iter().any(Picked::is_outline) {
        return outline_kind(picks, at);
    }
    if picks.iter().any(|p| matches!(p.of, Of::Flat(_))) {
        return flat_kind(&app.session.doc, lock, turn, picks, pointer);
    }
    Some(match picks {
        [one] => match one.on_view() {
            Shape::Straight(ends) => {
                json!({"length": {"edge": one.edge(), "direction": lock.direction(&app.session.doc, turn, Some(ends), pointer)?}})
            }
            Shape::Round(_) => json!({"radial": {"edge": one.edge()}}),
            Shape::Ellipse(_) | Shape::Other => return None,
        },
        [first, second] => match (first.on_view(), second.on_view()) {
            (Shape::Straight(a), Shape::Straight(b)) => match smaller_angle(a, b) {
                Some((vertex, d0, sweep)) => {
                    let t = at - vertex;
                    let other_side = !(in_sector(d0, sweep, t) || in_sector(-d0, sweep, t));
                    json!({"angle": {"a": first.edge(), "b": second.edge(), "other_side": other_side}})
                }
                None => {
                    let dir = (a[1] - a[0]).normalized()?;
                    json!({"linear": {"a": first.end(app, view)?, "b": second.end(app, view)?, "direction": across(dir)}})
                }
            },
            (Shape::Straight([p, q]), Shape::Round(_) | Shape::Ellipse(_)) if second.has_centre(app, Some(view)) => {
                json!({"linear": {"a": second.centre(), "b": first.end(app, view)?, "direction": across((q - p).normalized()?)}})
            }
            (Shape::Round(_) | Shape::Ellipse(_), Shape::Straight([p, q])) if first.has_centre(app, Some(view)) => {
                json!({"linear": {"a": first.centre(), "b": second.end(app, view)?, "direction": across((q - p).normalized()?)}})
            }
            (a, b) if is_round(a) && is_round(b) && first.has_centre(app, Some(view)) && second.has_centre(app, Some(view)) => {
                let direction = lock.direction(&app.session.doc, turn, paper_centres(a, b), pointer)?;
                json!({"linear": {"a": first.centre(), "b": second.centre(), "direction": direction}})
            }
            _ => return None,
        },
        _ => return None,
    })
}

/// The two points, on the view's own axes, between which the tool's [`Lock`] says the way `picks`
/// measure: one straight edge's ends, or two circles' centres where the paper gives both
/// ([`paper_centres`]). None for picks that measure one way only, wherever the pointer is.
fn lock_ends(picks: &[Picked]) -> Option<Option<[Vec2; 2]>> {
    if picks.iter().any(Picked::is_outline) {
        return None;
    }
    match picks {
        [one] => match one.on_view() {
            Shape::Straight(ends) => Some(Some(ends)),
            Shape::Round(_) | Shape::Ellipse(_) | Shape::Other => None,
        },
        [first, second] => {
            let (a, b) = (first.on_view(), second.on_view());
            (is_round(a) && is_round(b)).then(|| paper_centres(a, b))
        }
        _ => None,
    }
}

/// The `kind` the picks of view `view` make with the pointer at `at` and the circles and arcs among
/// them ending at `end`.
fn made_kind(app: &SolveApp, view: u64, picks: &[Picked], at: impl Into<Pointer>, end: RoundEnd) -> Option<Value> {
    let at = at.into();
    match end {
        RoundEnd::Centre => sphere_kind(app, view, picks).or_else(|| cylinder_kind(app, view, picks, at)).or_else(|| kind_for(app, view, picks, at)),
        RoundEnd::Near => side_kind(app, view, picks, at, false),
        RoundEnd::Far => side_kind(app, view, picks, at, true),
    }
}

/// A straight edge with a sphere's outline: from the flat face beside the edge to the sphere's far
/// side, as a part's height over a domed top (#35223). The command measures between a flat face and
/// the tangent away from it, so that is the one side offered.
fn sphere_kind(app: &SolveApp, view: u64, picks: &[Picked]) -> Option<Value> {
    let sphere = |one: &Picked| one.is_outline() && one.round == Some(RoundFace::Sphere);
    let (line, ball) = match picks {
        [line, ball] | [ball, line] if sphere(ball) && matches!(line.of, Of::Edge(_)) => (line, ball),
        _ => return None,
    };
    let Shape::Straight([p, q]) = line.on_view() else { return None };
    let (direction, axis) = across_axis(line_direction(p, q)?);
    Some(json!({"faces": {"a": line.face_across(app, view, axis)?, "b": ball.edge(), "direction": direction}}))
}

/// A cylinder's outline line with another line or a circle, as the same picks of straight edges read:
/// at an angle, the angle between them, the outline's read at the cylinder's axis, which runs
/// beside it; parallel, the distance across to the side of the cylinder picked, near or far; with a
/// circle, from its centre. Where no round edge ends the cylinder (a mitred or coped tube), the
/// distance to its far side runs from the flat face beside the edge, and the near side has nothing
/// to end on. `None` for other picks: two parallel outlines are [`outline_kind`]'s, and a cone's
/// line, which runs at an angle to its axis, pairs with nothing.
fn cylinder_kind(app: &SolveApp, view: u64, picks: &[Picked], at: Pointer) -> Option<Value> {
    let [first, second] = picks else { return None };
    let outline = |p: &Picked| if p.is_outline() && p.round == Some(RoundFace::Cylinder) { p.outline } else { None };
    if picks.iter().any(|p| outline(p).is_none() && !matches!(p.of, Of::Edge(_))) {
        return None;
    }
    let (round, other) = match (outline(first), outline(second)) {
        (Some(_), _) => (first, second),
        (None, Some(_)) => (second, first),
        (None, None) => return None,
    };
    let at = at.back(first.turn).at;
    let offset = outline(round)?.offset();
    let Shape::Straight(on_round) = round.on_view() else { return None };
    match other.on_view() {
        Shape::Straight(on_other) if smaller_angle(on_round, on_other).is_some() => {
            let line = |p: &Picked| match (p.on_view(), outline(p)) {
                (Shape::Straight(on), Some(outline)) => Some((on.map(|q| q - outline.offset()), json!({"axis": p.edge()}))),
                (Shape::Straight(on), None) => Some((on, p.edge())),
                _ => None,
            };
            let ((on_a, a), (on_b, b)) = (line(first)?, line(second)?);
            let (vertex, d0, sweep) = smaller_angle(on_a, on_b)?;
            let t = at - vertex;
            let other_side = !(in_sector(d0, sweep, t) || in_sector(-d0, sweep, t));
            Some(json!({"angle": {"a": a, "b": b, "other_side": other_side}}))
        }
        Shape::Straight([p, q]) if outline(other).is_none() => {
            let (direction, axis) = across_axis(line_direction(p, q)?);
            let high = along(offset, axis) > 0.0;
            if let (Some(a), Some(b)) = (round.outline_end(app, view, axis, high, at), other.end(app, view)) {
                return Some(json!({"linear": {"a": a, "b": b, "direction": direction}}));
            }
            let ahead = along(on_round[0] - offset - p, axis) >= 0.0;
            if ahead != high {
                return None;
            }
            Some(json!({"faces": {"a": other.face_across(app, view, axis)?, "b": round.edge(), "direction": direction}}))
        }
        Shape::Round(_) if other.has_centre(app, Some(view)) => {
            let (direction, axis) = across_axis(line_direction(on_round[0], on_round[1])?);
            let end = round.outline_end(app, view, axis, along(offset, axis) > 0.0, at)?;
            Some(json!({"linear": {"a": other.centre(), "b": end, "direction": direction}}))
        }
        _ => None,
    }
}

/// A circle or an arc with a straight edge or another, ending on the near or the `far` side of each
/// circle instead of its centre: the outermost point toward the other pick, or away from it. `None`
/// for other picks, or when an arc doesn't reach that side.
fn side_kind(app: &SolveApp, view: u64, picks: &[Picked], at: Pointer, far: bool) -> Option<Value> {
    let [first, second] = picks else { return None };
    if picks.iter().any(|p| !matches!(p.of, Of::Edge(_))) {
        return None;
    }
    // From a line, square to it: the far side is the one past the centre as seen from the line.
    let from_line = |line: &Picked, [p, q]: [Vec2; 2], round: &Picked, centre: Vec2| -> Option<Value> {
        let (direction, axis) = across_axis(line_direction(p, q)?);
        let ahead = along(centre - p, axis) >= 0.0;
        Some(json!({"linear": {"a": round.extreme(app, view, axis, ahead == far)?, "b": line.end(app, view)?, "direction": direction}}))
    };
    match (first.on_view(), second.on_view()) {
        (Shape::Straight(on), Shape::Round(c)) => from_line(first, on, second, c),
        (Shape::Round(c), Shape::Straight(on)) => from_line(second, on, first, c),
        (Shape::Round(c), Shape::Round(d)) => {
            let turn = first.turn;
            let (direction, axis) = lock(app).way(&app.session.doc, turn, c, d, at.back(turn))?;
            let ahead = along(d - c, axis) >= 0.0;
            let a = first.extreme(app, view, axis, ahead != far)?;
            let b = second.extreme(app, view, axis, ahead == far)?;
            Some(json!({"linear": {"a": a, "b": b, "direction": direction}}))
        }
        _ => None,
    }
}

/// The `kind` outline picks make with the pointer at `at`, on the view's own axes. A curved face
/// seen side on is measured by its outline, by the surface the face lies on ([`Picked::round`]):
/// one of its outline lines, or both, is a cylinder's Ø, a cone's included angle (#24658) or a
/// sphere's SØ or SR. One outline line of a cylinder with the pointer beside it, not past one of
/// its ends, is its own length (#23177): between the centres of its face's two round edges
/// ([`Picked::ends`]), a cylinder's height or a rounded corner's length. A cone's line gives its
/// angle there too: between its rims' centres runs its axis, not the slanted line. Otherwise one outline of only part of a
/// cylinder (a fillet's quarter round) has no Ø and measures nothing until a second line is
/// picked (#27328); an outline of any other surface (a torus) is never picked (`no_size` in
/// [`on_sheet`]). Two outlines of different cylinders, parallel on paper, are the distance across
/// them, each by the silhouette it is
/// ([`DrawingOutline::sides`](solidcraft_engine::cmd::DrawingOutline::sides)). A cylinder's outline
/// with an edge, or with another at an angle, is [`cylinder_kind`]'s; any other outline with an edge
/// measures nothing, and the tool then takes it as the edge it traces, where it traces one
/// ([`dimensionable`]).
fn outline_kind(picks: &[Picked], at: Vec2) -> Option<Value> {
    // A face that couldn't be read goes as a cylinder's, as before the tool read surfaces, so the
    // engine's own reason shows.
    let of_face = |p: &Picked, part_waits: bool| {
        let face = json!({"face": p.edge()});
        match p.round {
            Some(RoundFace::Cylinder) | None => (!(part_waits && p.is_part_of_cylinder())).then(|| json!({"cylinder": face})),
            Some(RoundFace::Cone) => Some(json!({"cone": face})),
            Some(RoundFace::Sphere) => Some(json!({"sphere": face})),
            Some(RoundFace::Torus) => Some(json!({"torus": face})),
            Some(RoundFace::Other) => None,
        }
    };
    match picks {
        [one] => match (one.ends, one.on_view()) {
            (Some([a, b]), Shape::Straight([from, to]))
                if one.round == Some(RoundFace::Cylinder) && cad_geom::sketch::end_passed(from, to, at).is_none() =>
            {
                Some(json!({"linear": {"a": one.centre_of(a), "b": one.centre_of(b), "direction": "aligned"}}))
            }
            _ => of_face(one, true),
        },
        // Two outlines of one face: its size, or for part of a cylinder the engine's reason why not.
        [a, b] if a.body == b.body && a.of == b.of && a.path == b.path => of_face(a, false),
        [a, b] => {
            let (Shape::Straight(on_a), Shape::Straight(on_b)) = (a.shape, b.shape) else { return None };
            // Lines that meet at an angle ([`smaller_angle`]) aren't parallel: no distance across.
            if smaller_angle(on_a, on_b).is_some() {
                return None;
            }
            let [side_a, side_b] = a.outline?.sides(&b.outline?)?;
            let silhouette = |p: &Picked, side| json!({"face": p.edge(), "side": side});
            // No direction: the engine measures square to the silhouettes. One read off the strokes would
            // be wrong in a turned view, whose strokes are turned and whose measuring isn't.
            Some(json!({"silhouettes": {"a": silhouette(a, side_a), "b": silhouette(b, side_b)}}))
        }
        _ => None,
    }
}

/// The card's direction lock (#32740): the sketch tool's four choices, in its words and order, then
/// Rotated with its Angle field and Pick edge button. A change shows in the preview at once.
fn lock_rows(app: &mut SolveApp, ui: &mut egui::Ui) {
    let current = lock(app).clone();
    let mut options: Vec<&str> = DimensionOrientation::ALL.iter().map(|choice| app.tr_by_id(choice.label_id())).collect();
    options.push(tr!("ui.drawing_dimension_tool.rotated"));
    let mut selected = if current.rotated {
        DimensionOrientation::ALL.len()
    } else {
        DimensionOrientation::ALL.iter().position(|choice| *choice == current.orientation).unwrap_or(0)
    };
    let mut changed = false;
    ui_kit::row(ui, app.tr_by_id("sketch.dimension_orientation"), |ui| {
        changed = ui_kit::dropdown(ui, "drawing_dimension_orientation", &mut selected, &options).changed();
    });
    if changed {
        match DimensionOrientation::ALL.get(selected) {
            Some(choice) => set_orientation(app, *choice),
            None => choose_rotated(app),
        }
    }
    if !lock(app).rotated {
        return;
    }
    let (mut angle, picking) = (lock(app).angle.clone(), lock(app).picking_edge);
    let typed = angle.clone();
    ui_kit::row(ui, tr!("ui.drawing_dimension_tool.angle"), |ui| {
        ui_kit::field(ui, &mut angle);
    });
    if angle != typed {
        set_rotated(app, &angle);
    }
    let style = if picking { Button::SmallSelected } else { Button::Small };
    if ui_kit::button(ui, tr!("ui.drawing_dimension_tool.pick_edge"), style).clicked() {
        let lock = Lock { picking_edge: !picking, ..lock(app).clone() };
        set_lock(app, lock);
    }
    if lock(app).picking_edge {
        ui_kit::text(ui, tr!("ui.drawing_dimension_tool.pick_edge_hint"), ui_kit::Text::Note("ui.drawing_dimension_tool.pick_edge_hint"));
    } else if lock(app).rotation(&app.session.doc).is_none() {
        ui_kit::text(ui, tr!("ui.drawing_dimension_tool.not_an_angle"), ui_kit::Text::Error("ui.drawing_dimension_tool.not_an_angle"));
    }
}

/// Rotated along `run`, a picked edge's run on the axes of its view turned by `turn`, as it lies on the
/// paper; the Angle field shows its angle there in degrees, over -90 up to 90 whichever way it runs.
fn take_edge(app: &mut SolveApp, turn: Turn, run: Vec2) {
    let run = turn.on(run);
    let degrees = LineCoords::turned(run).unit.angle().to_degrees();
    // Rounded first, so a level edge never shows as -0.
    let degrees = (degrees * 1e4).round() / 1e4 + 0.0;
    let lock = Lock { rotated: true, angle: format!("{degrees:.4}"), along: Some(run), picking_edge: false, ..lock(app).clone() };
    set_lock(app, lock);
}

/// The `kind` picks on a flat pattern view turned by `turn` make (#19754), with the pointer at `at` on
/// the view's own axes: one straight edge or bend line is its length, one round cut-out its diameter; two places
/// the distance between them: across two parallel lines, square to a line from a hole, or between
/// two holes. A length and the distance between two holes run as `lock` says, as on any view; with
/// Auto, along the axis the pointer is off them. Two lines at an angle measure nothing.
fn flat_kind(doc: &Document, lock: &Lock, turn: Turn, picks: &[Picked], at: Pointer) -> Option<Value> {
    match picks {
        [one] => match (&one.of, one.on_view()) {
            (Of::Flat(FlatRef::Hole { .. }), _) => Some(json!({"flat_radial": {"hole": one.flat_place()?}})),
            (Of::Flat(_), Shape::Straight(ends)) => {
                Some(json!({"flat_length": {"line": one.flat_place()?, "direction": lock.direction(doc, turn, Some(ends), at)?}}))
            }
            _ => None,
        },
        [first, second] => {
            let direction = match (first.on_view(), second.on_view()) {
                (Shape::Round(c), Shape::Round(d)) => lock.direction(doc, turn, Some([c, d]), at)?,
                (Shape::Straight(a), Shape::Straight(b)) if smaller_angle(a, b).is_some() => return None,
                _ => LinearDirection::Aligned,
            };
            Some(json!({"flat_distance": {"a": first.flat_place()?, "b": second.flat_place()?, "direction": direction}}))
        }
        _ => None,
    }
}

pub(super) fn panel(app: &mut SolveApp, ui: &mut egui::Ui) {
    let picked = has_picks(app);
    let refused = refusal(app).map(str::to_owned);
    let waits = app.drawing_workspace.dimension.as_ref().is_some_and(Draft::waits_for_second)
        || app.drawing_workspace.dimension_centre.as_ref().is_some_and(CentreDraft::waits_for_second);
    let key = match (picked, &refused) {
        (true, Some(_)) => "ui.drawing_dimension_tool.refused",
        (true, None) if waits => "ui.drawing_dimension_tool.second",
        (true, None) => "ui.drawing_dimension_tool.place",
        (false, _) => "ui.drawing_dimension_tool.pick",
    };
    let text = match &refused {
        Some(reason) => solidcraft_ui_text::format(key, &[("reason", reason)]),
        None => solidcraft_ui_text::tr_by_id(key).to_owned(),
    };
    // The option is for a lone straight edge: what it picks stays the edge's own length without it.
    let straight = app.drawing_workspace.dimension.as_ref().is_some_and(Draft::offers_overall);
    let mut overall = app.drawing_workspace.dimension.as_ref().is_some_and(|draft| draft.overall);
    // So is this one for two picks with a slot's round end among them (#38838).
    let slots = offers_slot_centres(app);
    let mut slot_centres = app.drawing_workspace.dimension.as_ref().is_some_and(|draft| draft.slot_centres);
    let round_end =
        app.drawing_workspace.dimension.as_ref().filter(|draft| !(slots && slot_centres) && draft.offers_round_end(app)).map(|draft| draft.round_end);
    let close = super::inset(ui, |ui| {
        ui_kit::text(ui, &text, ui_kit::Text::Note(key));
        lock_rows(app, ui);
        ui_kit::checkbox(ui, tr!("ui.drawing_dimension_tool.prefer_hidden"), &mut app.drawing_workspace.prefer_hidden_dimension);
        if straight && ui_kit::checkbox(ui, tr!("ui.drawing_dimension_tool.overall"), &mut overall).changed() {
            set_overall(app, overall);
        }
        if slots && ui_kit::checkbox(ui, tr!("ui.drawing_dimension_tool.slot_centre"), &mut slot_centres).changed() {
            set_slot_centres(app, slot_centres);
        }
        if let Some(end) = round_end {
            let labels = [
                tr!("ui.drawing_dimension_tool.round_end.centre"),
                tr!("ui.drawing_dimension_tool.round_end.near"),
                tr!("ui.drawing_dimension_tool.round_end.far"),
            ];
            let mut chosen = ROUND_ENDS.iter().position(|one| *one == end).unwrap_or(0);
            ui_kit::choice_row(ui, tr!("ui.drawing_dimension_tool.round_end"), "drawing:dimension:round-end", &mut chosen, &labels);
            if let Some(&chosen) = ROUND_ENDS.get(chosen)
                && chosen != end
            {
                set_round_end(app, chosen);
            }
        }
        ui.separator();
        ui_kit::button(ui, tr!("ui.cancel"), Button::Normal).clicked()
    });
    if close {
        close_panel(app);
    }
}

/// Why the dimension can't go where the pointer is, as the engine says, while it can't (#20181).
pub(crate) fn refusal(app: &SolveApp) -> Option<&str> {
    let workspace = &app.drawing_workspace;
    let preview = match &workspace.dimension_centre {
        Some(centre) => centre.preview.as_ref(),
        None => workspace.dimension.as_ref()?.preview.as_ref(),
    };
    preview?.refused.as_deref()
}

/// The engine's reason without the command's name in front, in the user's language where known.
fn reason(error: &solidcraft_engine::EngineError) -> String {
    let text = error.to_string();
    let prefix = format!("invalid parameters for `{COMMAND}`: ");
    crate::i18n::tr_diagnostic(text.strip_prefix(&prefix).unwrap_or(&text))
}

/// Whether the tool has picked something for the dimension it is making.
pub(crate) fn has_picks(app: &SolveApp) -> bool {
    app.drawing_workspace.dimension_centre.is_some() || app.drawing_workspace.dimension.as_ref().is_some_and(|draft| !draft.picks.is_empty())
}

/// Drops the tool's picks, keeping the tool: the first Esc, as in the sketch. Whether there were any.
pub(crate) fn clear_picks(app: &mut SolveApp) -> bool {
    let centre = app.drawing_workspace.dimension_centre.take().is_some();
    let lines = app.drawing_workspace.dimension.take().is_some_and(|draft| !draft.picks.is_empty());
    centre || lines
}

/// The overall size of the body of a lone straight edge, when the draft asks for it: along the edge,
/// as the view shows it, so the end edge of a plate with rounded corners gives the plate's width. An
/// edge along neither the view's width nor its height (slanted) has none.
fn overall_kind(draft: &Draft) -> Option<Value> {
    let [one] = draft.picks.as_slice() else { return None };
    let Shape::Straight([a, b]) = one.on_view() else { return None };
    if !draft.overall {
        return None;
    }
    let direction = overall_direction(a, b)?;
    Some(json!({"overall": {"body": one.body, "path": one.path, "direction": direction}}))
}

/// Which way an overall size along the straight edge from `a` to `b`, on the view's own axes, reads:
/// `horizontal` along its width, `vertical` along its height, none for a slanted one. The same tolerance as a
/// picked edge's straightness ([`PARALLEL`]).
pub(crate) fn overall_direction(a: Vec2, b: Vec2) -> Option<&'static str> {
    let run = b - a;
    if run.y.abs() <= PARALLEL * run.x.abs().max(1.0) {
        Some("horizontal")
    } else if run.x.abs() <= PARALLEL * run.y.abs().max(1.0) {
        Some("vertical")
    } else {
        None
    }
}

/// What `drawing.dimension.add` takes for the picks with the text at `at`, or `None` when they make
/// no dimension.
fn params_for(app: &SolveApp, draft: &Draft, at: Vec2) -> Option<Value> {
    let kind = overall_kind(draft)
        .or_else(|| slot_centre_kind(app, draft, at))
        .or_else(|| made_kind(app, draft.view, &draft.picks, Pointer { at, pull: draft.pull }, draft.round_end))?;
    // A radius's or a sphere's text goes where the pointer is, its leader turned to it; the others'
    // line or arc passes through the pointer, their text on it, as a sketch dimension's line does.
    let drag = if kind.get("radial").is_some() || kind.get("flat_radial").is_some() || kind.get("sphere").is_some() {
        "text_to_mm"
    } else {
        "line_through_mm"
    };
    let mut params = json!({"view": ids::encode(draft.view), "kind": kind});
    params[drag] = json!([at.x, at.y]);
    Some(params)
}

impl Draft {
    /// The way the lock says the picks measure on the paper with the pointer at `at` ([`Lock::axis`]):
    /// none for picks that don't ask it ([`lock_ends`]), an overall size, or while Rotated.
    fn says(&self, app: &SolveApp, at: Vec2) -> Option<LinearAxis> {
        if overall_kind(self).is_some() {
            return None;
        }
        let slots = slot_centre_picks(app, self);
        let picks = slots.as_deref().unwrap_or(&self.picks);
        let turn = picks.first()?.turn;
        lock(app).axis(turn, lock_ends(picks)?, Pointer { at, pull: self.pull }.back(turn))
    }

    /// Where the new dimension goes with the pointer at `point`: its line moved for its text to sit on
    /// the nearest snap within reach, as a placed one's drag moves it ([`TextSnap`]); `free` (Alt
    /// held) leaves it at the pointer. A radius's or a sphere's text, placed by itself, doesn't snap.
    /// They are asked again when the pointer crosses what it measures, or first leaves it: the first
    /// ask comes with the pointer on the edge just picked, where the line is on either side and has
    /// no extension lines to reach from.
    fn snapped(&mut self, app: &SolveApp, at: OnScreen, point: Vec2, free: bool) -> Vec2 {
        let Some(params) = params_for(app, self, point).filter(|p| p.get("line_through_mm").is_some()) else { return point };
        let stale = |(kind, snap): &(Value, Option<TextSnap>)| {
            *kind != params["kind"] || snap.as_ref().is_some_and(|s| s.crossed(point) || s.left_its_line(point))
        };
        if self.snap.as_ref().is_none_or(stale) {
            let snaps = solidcraft_engine::cmd::drawing_dimension_preview_snaps(&app.session, &params).ok();
            self.snap = Some((params["kind"].clone(), snaps.and_then(|read| TextSnap::of_reply(&read, point))));
        }
        self.snap.as_mut().and_then(|(_, snap)| snap.as_mut()).map_or(point, |snap| snap.pointer(point, at, free))
    }
}

/// The dimension the picks make with the pointer at `at`, drawn as the placed one will be: the same
/// group from the same layout, at its paper size, so the preview is what the click places.
fn preview(app: &mut SolveApp, draft: &Draft, at: Vec2) -> Option<Preview> {
    let Some(params) = params_for(app, draft, at) else {
        // A side an arc doesn't reach is said before the click, as the engine's refusals are.
        if !misses_side(app, draft, at) {
            return None;
        }
        return Some(Preview { at, marks: None, refused: Some(tr!("ui.drawing_dimension_tool.side_missing").to_string()) });
    };
    Some(laid_out(app, &params, at))
}

/// The dimension `params` adds, with the pointer at `at`, laid out as the placed one will be, or the
/// engine's reason why not.
fn laid_out(app: &SolveApp, params: &Value, at: Vec2) -> Preview {
    match solidcraft_engine::cmd::drawing_dimension_preview(&app.session, params) {
        Ok(scene) => Preview { at, marks: Some(crate::drawing_sheet_page::Marks::of(&scene, 0, PREVIEW_TOLERANCE_MM)), refused: None },
        Err(error) => Preview { at, marks: None, refused: Some(reason(&error)) },
    }
}

/// Names the way the dimension being placed measures beside the pointer, in the words of the card's own
/// choice, so it reads before the click: the kit's tooltip, below and right of the pointer's arrow, or on
/// the side that has room at the window's edge.
fn show_way(app: &SolveApp, painter: &egui::Painter, said: Option<LinearAxis>) {
    let choice = match said {
        Some(LinearAxis::Aligned) => DimensionOrientation::Aligned,
        Some(LinearAxis::Horizontal) => DimensionOrientation::Horizontal,
        Some(LinearAxis::Vertical) => DimensionOrientation::Vertical,
        None => return,
    };
    let ctx = painter.ctx();
    let Some(pointer) = ctx.pointer_hover_pos() else { return };
    let arrow = egui::Rect::from_min_size(pointer, egui::Vec2::splat(ARROW));
    let id = egui::Id::unique(WAY_LABEL);
    let mut tip = egui::Tooltip::always_open(ctx.clone(), painter.layer_id(), id, arrow);
    tip.popup = tip.popup.align(egui::RectAlign::outside(egui::Align2::RIGHT_BOTTOM));
    // Never wrapped: the tooltip is offered the width of the word before, which may be a shorter one.
    let word = egui::Label::new(app.tr_by_id(choice.label_id())).extend();
    if let Some(shown) = ui_kit::Container::show_tooltip(id, tip, |ui| ui.add(word)) {
        crate::scenario::publish_rect(WAY_LABEL, shown.response.rect);
    }
}

/// Whether the draft makes nothing because an arc doesn't reach the side chosen: from the centre the
/// same picks make a dimension. An angle the lock can't read isn't that; the card says so itself.
fn misses_side(app: &SolveApp, draft: &Draft, at: Vec2) -> bool {
    draft.round_end != RoundEnd::Centre && made_kind(app, draft.view, &draft.picks, at, RoundEnd::Centre).is_some()
}

/// [`dimensionable`], whichever way the lock has it measure: a Rotated angle that can't be read yet
/// doesn't refuse a second pick.
fn dimensionable_either_way(app: &mut SolveApp, view: u64, picks: &[Picked], at: Vec2) -> Option<Vec<Picked>> {
    let lock = std::mem::take(&mut app.drawing_workspace.dimension_lock);
    let picks = dimensionable(app, view, picks, at);
    app.drawing_workspace.dimension_lock = lock;
    picks
}

/// Adds the dimension the picks make with its text at `at`, as a click there does; on a refusal the
/// status bar says why and the picks stay. Whether it was added.
fn place(app: &mut SolveApp, draft: &Draft, at: Vec2) -> bool {
    let Some(params) = params_for(app, draft, at) else {
        let why = if draft.waits_for_second() {
            tr!("ui.drawing_dimension_tool.second")
        } else if misses_side(app, draft, at) {
            tr!("ui.drawing_dimension_tool.side_missing")
        } else {
            tr!("ui.drawing_dimension_tool.measures_nothing")
        };
        app.set_status(why, true);
        return false;
    };
    // `run` puts a refusal's reason in the status bar itself.
    app.run(COMMAND, params).is_ok()
}

/// Enter (#22661): places the dimension where its preview is, the place the tool last laid it out,
/// as a click there would. Whether the tool took the key: only while a preview of the picks shows
/// on the drawing's open sheet, as of this revision; otherwise Enter is left to the rest of the app.
pub(crate) fn place_preview(app: &mut SolveApp) -> bool {
    let revision = app.session.revision;
    let sheet = crate::drawing_sheet_page::active_sheet(app);
    if let Some(centre) = app.drawing_workspace.dimension_centre.take() {
        let at = centre.preview.as_ref().map(|p| p.at).filter(|_| Some(centre.sheet) == sheet && centre.revision == revision);
        let params = at.and_then(|at| centre.params(app, at));
        let placed = params.is_some_and(|params| app.run(COMMAND, params).is_ok());
        if !placed {
            app.drawing_workspace.dimension_centre = Some(centre);
        }
        return at.is_some();
    }
    let Some(draft) = app.drawing_workspace.dimension.take() else { return false };
    let Some(at) = draft.preview.as_ref().map(|p| p.at).filter(|_| Some(draft.sheet) == sheet && draft.revision == revision) else {
        app.drawing_workspace.dimension = Some(draft);
        return false;
    };
    if !place(app, &draft, at) {
        app.drawing_workspace.dimension = Some(draft);
    }
    true
}

pub(crate) fn on_sheet(app: &mut SolveApp, painter: &egui::Painter, at: OnScreen, sheet: u64, point: Vec2, band: f64, clicks: Clicks) {
    let Clicks { clicked, .. } = clicks;
    let free = painter.ctx().input(|input| input.modifiers.alt);
    let revision = app.session.revision;
    // With Pick edge on, the click sets the Rotated way along a straight edge instead of picking it,
    // whatever is picked so far.
    let picking = lock(app).picking_edge;
    if clicked && picking {
        match pick_with_flat(app, sheet, point, band, true) {
            Ok(Some((_, edge))) => match edge.on_view() {
                Shape::Straight([a, b]) if a != b => take_edge(app, edge.turn, b - a),
                _ => app.set_status(tr!("ui.drawing_dimension_tool.not_straight"), true),
            },
            Ok(None) => {}
            Err(error) => app.set_status(error, true),
        }
        painter.ctx().request_repaint();
        return;
    }
    if let Some(centre) = app.drawing_workspace.dimension_centre.take().filter(|centre| centre.sheet == sheet && centre.revision == revision) {
        app.drawing_workspace.dimension_centre = on_centre(app, painter, at, (sheet, point, band), clicked, centre);
        return;
    }
    let mut draft = app.drawing_workspace.dimension.take().filter(|draft| draft.sheet == sheet && draft.revision == revision);
    // A double-click on the lone picked straight edge only offers the overall size, pointing to the
    // panel's option: placing stays what it was, the edge's own length, until the option is ticked.
    if let Some(d) = &draft
        && let [only] = d.picks.as_slice()
        && clicks.offers_overall(
            d.offers_overall(),
            || matches!(pick_with_flat(app, sheet, point, band, true), Ok(Some((view, ref hit))) if view == d.view && hit.same(only)),
        )
    {
        app.set_status(tr!("ui.drawing_dimension_tool.overall_hint"), false);
    }
    if clicked {
        let more = draft.as_ref().is_none_or(|draft| draft.picks.len() < 2);
        let hit = if more {
            match pick_with_flat(app, sheet, point, band, true) {
                Ok(hit) => hit,
                Err(error) => {
                    app.set_status(error, true);
                    None
                }
            }
        } else {
            None
        };
        // A click on a centre annotation, nearer than the line there or as near, picks it: first,
        // or second to one model line of its view. A pitch circle alone then places its PCD.
        let first = match &draft {
            None => Some(None),
            Some(d) => match d.picks.as_slice() {
                [one] => Some(Some((d.view, one.clone()))),
                _ => None,
            },
        };
        if let Some(first) = first
            && let Some(hit) = centre_at(app, sheet, point, band, hit.as_ref().map(|(_, picked)| picked.stroke.as_slice()))
            && first.as_ref().is_none_or(|(view, _)| *view == hit.view)
        {
            let view = hit.view;
            let (first, second) = match first {
                Some((_, line)) => (CentrePicked::Model(Box::new(line)), Some(CentrePicked::Centre(hit))),
                None => (CentrePicked::Centre(hit), None),
            };
            // A line with no one point or line to measure from (an outline) keeps its picks.
            if second.is_some() && first.end(app, view).is_none() {
                app.set_status(tr!("ui.drawing_dimension_tool.measures_nothing"), true);
                app.drawing_workspace.dimension = draft;
            } else {
                app.drawing_workspace.dimension_centre =
                    Some(CentreDraft { sheet, revision, view, first, second, pull: Pull { said: None, least_mm: band }, preview: None });
            }
            painter.ctx().request_repaint();
            return;
        }
        // A curve that is neither a line nor a circle on paper (a tilted circle, a spline) is
        // picked as round when the engine measures its radius all the same ([`measured_round`]),
        // or as an ellipse when the engine finds its centre ([`centre_round`]); otherwise the tool
        // says it can't be dimensioned rather than pick it.
        let hit = match hit {
            Some((view, picked)) if picked.shape == Shape::Other && !picked.is_outline() => match measured_round(app, view, &picked) {
                Some(shape) => Some((view, Picked { shape, ..picked })),
                None if let Some(shape) = centre_round(app, &picked) => Some((view, Picked { shape, ..picked })),
                None => {
                    app.set_status(tr!("ui.drawing_dimension_tool.curve"), true);
                    None
                }
            },
            hit => hit,
        };
        let hit = hit.map(|(view, picked)| (view, with_traced(app, view, with_outline(app, view, picked), point)));
        // A first pick's outline that the engine won't measure alone is the edge it traces.
        let hit = hit.map(|(view, picked)| match refused_alone(app, view, &picked) {
            Some(edge) if draft.is_none() => (view, edge),
            _ => (view, picked),
        });
        // An outline of a face on a surface the tool reads no size off (a torus) has none of its own
        // and pairs with no second line: the click ends there, the picks stay, nothing is placed, and
        // the status bar says why.
        let no_size = hit.as_ref().is_some_and(|(_, picked)| picked.is_outline() && picked.round == Some(RoundFace::Other));
        if no_size {
            app.set_status(tr!("ui.drawing_dimension_tool.outline_no_size"), true);
        }
        match (&mut draft, hit) {
            _ if no_size => {}
            // A first pick, or another edge of the same view as the first.
            (None, Some((view, picked))) => {
                let round_end = RoundEnd::Centre;
                draft = Some(Draft {
                    sheet,
                    revision,
                    view,
                    picks: vec![picked],
                    overall: false,
                    slot_centres: false,
                    round_end,
                    pull: Pull { said: None, least_mm: band },
                    preview: None,
                    snap: None,
                })
            }
            (Some(d), Some((view, picked))) if view == d.view && !d.picks.iter().any(|p| p.same(&picked)) => {
                // A second pick that makes no dimension with the first is refused with a reason,
                // rather than taken and then a place on the sheet asked for in vain (#20181).
                let mut picks = d.picks.clone();
                picks.push(picked);
                if let Some(picks) = dimensionable_either_way(app, d.view, &picks, point) {
                    d.picks = picks;
                    d.pull.said = None;
                    d.preview = None;
                } else {
                    app.set_status(tr!("ui.drawing_dimension_tool.measures_nothing"), true);
                }
            }
            // Anywhere else: the dimension the picks make goes where the pointer is, or its snap.
            (Some(d), _) => {
                let to = d.snapped(app, at, point, free);
                if place(app, d, to) {
                    draft = None;
                }
            }
            (None, None) => {}
        }
    }
    // The edge a click would take is shaded before the click, as the sketch's Dimension tool shades
    // the curve under the pointer: an edge of the picked view that is not picked yet.
    let more = draft.as_ref().is_none_or(|draft| draft.picks.len() < 2);
    let line = hovered_with_flat(app, at, sheet, point, band, more);
    // Before the first pick, or with one line picked, a centre annotation of its view a click would
    // take instead is shaded instead; Pick edge takes only an edge.
    let lone = !picking && draft.as_ref().is_none_or(|d| d.picks.len() == 1);
    let centre = if lone { hovered_centre(app, at, sheet, point, band, line.as_ref().map(|(_, edge)| edge.stroke.as_slice())) } else { None };
    if let Some(hit) = centre.filter(|hit| draft.as_ref().is_none_or(|d| d.view == hit.view)) {
        paint_pick(painter, at, Shape::Other, &hit.path);
    } else if let Some((view, edge)) = line
        && draft.as_ref().is_none_or(|d| view == d.view && !d.picks.iter().any(|p| p.same(&edge)))
    {
        paint_pick(painter, at, edge.shape, &edge.stroke);
    }
    if let Some(d) = &mut draft {
        let to = d.snapped(app, at, point, free);
        let stale = d.preview.as_ref().is_none_or(|p| p.at.dist(to) * at_scale(at) > RELAYOUT_PX);
        if stale {
            d.pull.least_mm = band;
            d.preview = preview(app, d, to);
            d.pull.said = d.says(app, to);
        }
        for picked in &d.picks {
            paint_pick(painter, at, picked.shape, &picked.stroke);
        }
        // In the accent colour, as every preview on the sheet is; otherwise just as it will print.
        if let Some(marks) = d.preview.as_ref().and_then(|p| p.marks.as_ref()) {
            at.paint_preview(painter, marks, Vec2::ZERO, Tokens::get().accent);
            if let Some((_, Some(snap))) = &d.snap {
                snap.paint(painter, at, crate::drawing_sheet_page::sheet_colours(app).1, Tokens::get().accent);
            }
            show_way(app, painter, d.pull.said);
        }
        painter.ctx().request_repaint();
    }
    app.drawing_workspace.dimension = draft;
}

/// The pitch circle picked alone, for tests.
#[cfg(test)]
pub(crate) fn picked_pitch(app: &SolveApp) -> Option<u64> {
    let draft = app.drawing_workspace.dimension_centre.as_ref().filter(|draft| draft.second.is_none())?;
    match &draft.first {
        CentrePicked::Centre(CentreHit { object: CentreObject::Circle(circle), .. }) => Some(*circle),
        _ => None,
    }
}

/// The pitch circle shaded under the pointer, for tests.
#[cfg(test)]
pub(crate) fn hovered_pitch_circle(app: &SolveApp) -> Option<u64> {
    match app.drawing_workspace.centre_hover.as_ref()?.hit.object {
        CentreObject::Circle(circle) => Some(circle),
        _ => None,
    }
}

/// The centre draft's ends, for tests: each a centre annotation, or none for a model line.
#[cfg(test)]
pub(crate) fn picked_centres(app: &SolveApp) -> Vec<Option<CentreObject>> {
    let Some(draft) = app.drawing_workspace.dimension_centre.as_ref() else { return Vec::new() };
    let of = |picked: &CentrePicked| match picked {
        CentrePicked::Centre(hit) => Some(hit.object),
        CentrePicked::Model(_) => None,
    };
    std::iter::once(&draft.first).chain(&draft.second).map(of).collect()
}

/// Sets the tool panel's "Prefer hidden lines", for tests.
#[cfg(test)]
pub(crate) fn set_prefer_hidden(app: &mut SolveApp, on: bool) {
    app.drawing_workspace.prefer_hidden_dimension = on;
}

/// The picks so far, for tests: their shapes on paper.
#[cfg(test)]
pub(crate) fn picked_shapes(app: &SolveApp) -> Vec<Shape> {
    app.drawing_workspace.dimension.as_ref().map(|d| d.picks.iter().map(|p| p.shape).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::edge_pick::{Of, pick, shape_of};
    use cad_geom::det;
    use cad_geom::det::DetMath;
    use cad_values::Vec3;

    use super::*;

    /// A box with a 6 mm hole through it inside component Block, and a front view of it.
    fn block_in_a_component() -> (SolveApp, Value, u64) {
        let mut s = solidcraft_engine_app::session();
        let block = s.execute("component.create", &json!({"name": "Block"})).unwrap()["occurrence"].as_u64().unwrap();
        s.execute("solid.box", &json!({"length": 20, "width": 30, "height": 10, "body_name": "Block", "operation": "new"})).unwrap();
        s.execute("solid.hole", &json!({"position": [10, 15, 10], "direction": [0, 0, -1], "diameter": 6})).unwrap();
        s.execute("component.activate", &json!({"component": 0})).unwrap();
        s.execute("drawing.create", &json!({})).unwrap();
        let view = s.execute("drawing.view.base", &json!({"sheet": "Sheet 1", "scale": "1:1", "position_mm": [200, 150]})).unwrap()["view"].clone();
        (SolveApp::new(s, crate::Services::default()), view, block)
    }

    /// The index of Block's edge whose points all pass `on`.
    fn edge_of(app: &SolveApp, on: impl Fn(Vec3) -> bool) -> usize {
        let state = app.session.model.state();
        let mesh = state.body("Block").unwrap().mesh();
        mesh.edges.iter().position(|line| line.iter().all(|p| on(*p))).unwrap()
    }

    /// The id of the view `drawing.view.base` replied with, as a pick's draft keeps it.
    fn view_id(view: &Value) -> u64 {
        solidcraft_engine::doc::ids::decode(view.as_str().expect("a view id")).expect("an encoded view id")
    }

    fn add(app: &mut SolveApp, view: &Value, kind: Value) -> Result<Value, String> {
        app.session.execute("drawing.dimension.add", &json!({"view": view, "kind": kind})).map_err(|e| e.to_string())
    }

    /// The option changes the dimension hover without a mouse move. Other tools
    /// still pick the cover, and leaving Dimension restores its normal priority.
    #[test]
    fn hidden_dimension_priority_is_local_to_the_tool_and_its_hover() {
        let mut s = solidcraft_engine_app::session();
        s.execute("solid.box", &json!({"length": 100, "width": 50, "height": 20, "body_name": "Plate"})).unwrap();
        let cover = json!({"corner": [15, -10, 0], "length": 45, "width": 5, "height": 20, "body_name": "Cover", "operation": "new"});
        s.execute("solid.box", &cover).unwrap();
        s.execute("drawing.create", &json!({})).unwrap();
        let base = json!({"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": [100, 160], "visual_style": "visible_hidden"});
        let view = s.execute("drawing.view.base", &base).unwrap()["view"].clone();
        let sheet = s.doc.drawings[0].sheets[0].id;
        let mut app = SolveApp::new(s, crate::Services::default());
        let point = Vec2::new(100.0, 170.0);
        let click = |app: &mut SolveApp| pick_with_flat(app, sheet, point, 0.15, true).unwrap().unwrap().1;
        let hover = |app: &mut SolveApp| hovered_with_flat(app, OnScreen::for_test(), sheet, point, 0.15, true).unwrap().1;
        assert_eq!(click(&mut app).body, "Cover");
        assert_eq!(hover(&mut app).body, "Cover");
        app.drawing_workspace.prefer_hidden_dimension = true;
        let rear = hover(&mut app);
        assert_eq!(rear.body, "Plate");
        assert!(rear.same(&click(&mut app)));
        assert_eq!(pick(&mut app, sheet, point, 0.15, true).unwrap().unwrap().1.body, "Cover");
        let kind = kind_for(&app, 0, &[rear], Vec2::new(100.0, 190.0)).unwrap();
        let dimension = add(&mut app, &view, kind).unwrap();
        assert!((dimension["value"].as_f64().unwrap() - 100.0).abs() < 1e-6, "{dimension}");
        close_panel(&mut app);
        assert_eq!(click(&mut app).body, "Cover");
    }

    /// A straight edge with a sphere's outline measures from the flat face beside the edge to the
    /// sphere's far side (#35223): a block 20 high with a dome of radius 12 on top reads
    /// 20 + 12 = 32 from its bottom edge.
    #[test]
    fn a_bottom_edge_and_a_domes_outline_give_the_height_over_the_dome() {
        let mut s = solidcraft_engine_app::session();
        s.execute("solid.box", &json!({"length": 30, "width": 30, "height": 20, "body_name": "Stop"})).unwrap();
        s.execute("solid.sphere", &json!({"radius": 12, "center": [15, 15, 20], "operation": "join", "targets": ["Stop"]})).unwrap();
        s.execute("drawing.create", &json!({})).unwrap();
        let view = s.execute("drawing.view.base", &json!({"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": [200, 150]})).unwrap()
            ["view"]
            .clone();
        let mut app = SolveApp::new(s, crate::Services::default());
        let (sheet, id) = (app.session.doc.drawings[0].sheets[0].id, app.session.doc.drawings[0].views[0].id);
        // At 1:1 the part (z 0..32) is centred on (200, 150): its bottom edge at y = 134 and the
        // dome's centre at (200, 154). The outline is picked 30 degrees up from there.
        let (_, bottom) = pick(&mut app, sheet, Vec2::new(195.0, 134.0), 1.0, true).unwrap().expect("the bottom edge");
        let at = Vec2::new(200.0 + 6.0 * det::sqrt(3.0), 160.0);
        let (picked_view, dome) = pick(&mut app, sheet, at, 1.0, true).unwrap().expect("the dome's outline");
        let dome = with_outline(&app, picked_view, dome);
        assert_eq!((dome.is_outline(), dome.round), (true, Some(RoundFace::Sphere)), "{dome:?}");
        for picks in [[bottom.clone(), dome.clone()], [dome, bottom]] {
            let kind = made_kind(&app, id, &picks, Vec2::new(240.0, 150.0), RoundEnd::Centre).expect("a dimension");
            let added = add(&mut app, &view, kind.clone()).unwrap_or_else(|e| panic!("{kind}: {e}"));
            let value = added["value"].as_f64().unwrap();
            assert!((value - 32.0).abs() < 1e-6, "got {value}, expected 32: {added}");
        }
    }

    /// An edge picked on a part inside a component is dimensioned.
    #[test]
    fn an_edge_of_a_part_in_a_component_can_be_dimensioned() {
        let (mut app, view, block) = block_in_a_component();
        let index = edge_of(&app, |p| p.y.abs() < 1e-9 && p.z.abs() < 1e-9);
        let picked = Picked {
            body: "Block".into(),
            of: Of::Edge(index),
            path: vec![block],
            shape: Shape::Other,
            stroke: Vec::new(),
            turn: Turn::default(),
            outline: None,
            round: None,
            ends: None,
            traced: None,
        };
        add(&mut app, &view, json!({"length": {"edge": picked.edge()}})).unwrap();
    }

    /// Two parallel edges, and a hole's rim with an edge, picked on a part inside a component are
    /// dimensioned across: the picks' ends and centres carry the path too.
    #[test]
    fn two_picks_on_a_part_in_a_component_can_be_dimensioned_across() {
        let (mut app, view, block) = block_in_a_component();
        let bottom = edge_of(&app, |p| p.y.abs() < 1e-9 && p.z.abs() < 1e-9);
        let top = edge_of(&app, |p| p.y.abs() < 1e-9 && (p.z - 10.0).abs() < 1e-9);
        let rim = edge_of(&app, |p| (p.z - 10.0).abs() < 1e-9 && ((p.x - 10.0).det_hypot(p.y - 15.0) - 3.0).abs() < 1e-6);
        let pick = |index, shape| Picked {
            body: "Block".into(),
            of: Of::Edge(index),
            path: vec![block],
            shape,
            stroke: Vec::new(),
            turn: Turn::default(),
            outline: None,
            round: None,
            ends: None,
            traced: None,
        };
        let line = |z: f64| Shape::Straight([Vec2::new(0.0, z), Vec2::new(20.0, z)]);
        for picks in [[pick(bottom, line(0.0)), pick(top, line(10.0))], [pick(rim, Shape::Round(Vec2::new(10.0, 10.0))), pick(bottom, line(0.0))]] {
            let kind = kind_for(&app, 0, &picks, Vec2::new(30.0, 5.0)).unwrap();
            add(&mut app, &view, kind.clone()).unwrap_or_else(|e| panic!("{kind}: {e}"));
        }
    }

    /// Dimensioning across edges whose corners touch another body names each corner by its body's
    /// edges instead of a bare point, avoiding "is a corner of more than one body" (#25108).
    #[test]
    fn touching_bodies_at_a_shared_corner_can_be_dimensioned() {
        let mut s = solidcraft_engine_app::session();
        s.execute("solid.box", &json!({"length": 20, "width": 30, "height": 10, "corner": [0, 0, 0], "body_name": "Lower", "operation": "new"}))
            .unwrap();
        s.execute("solid.hole", &json!({"position": [10, 0, 5], "direction": [0, 1, 0], "diameter": 4, "targets": ["Lower"]})).unwrap();
        s.execute("solid.box", &json!({"length": 20, "width": 30, "height": 15, "corner": [0, 0, 10], "body_name": "Upper", "operation": "new"}))
            .unwrap();
        s.execute("drawing.create", &json!({})).unwrap();
        let view = s.execute("drawing.view.base", &json!({"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": [200, 150]})).unwrap()
            ["view"]
            .clone();
        let mut app = SolveApp::new(s, crate::Services::default());

        // Sanity: a bare point at the shared corner is indeed refused as ambiguous.
        let bare = add(&mut app, &view, json!({"linear": {"a": [0, 0, 10], "b": [0, 0, 25], "direction": "vertical"}})).unwrap_err();
        assert!(bare.contains("is a corner of more than one body"), "{bare}");

        let edge_on = |app: &SolveApp, body: &str, on: &dyn Fn(Vec3) -> bool| -> usize {
            let state = app.session.model.state();
            let mesh = state.body(body).unwrap().mesh();
            mesh.edges.iter().position(|line| line.iter().all(|p| on(*p))).unwrap()
        };
        let pick = |body: &str, index: usize, shape| Picked {
            body: body.into(),
            of: Of::Edge(index),
            path: Vec::new(),
            shape,
            stroke: Vec::new(),
            turn: Turn::default(),
            outline: None,
            round: None,
            ends: None,
            traced: None,
        };
        let line = |z: f64| Shape::Straight([Vec2::new(0.0, z), Vec2::new(20.0, z)]);

        let upper_seam = edge_on(&app, "Upper", &|p| p.y.abs() < 1e-9 && (p.z - 10.0).abs() < 1e-9);
        let upper_top = edge_on(&app, "Upper", &|p| p.y.abs() < 1e-9 && (p.z - 25.0).abs() < 1e-9);
        let lower_seam = edge_on(&app, "Lower", &|p| p.y.abs() < 1e-9 && (p.z - 10.0).abs() < 1e-9);
        let lower_bot = edge_on(&app, "Lower", &|p| p.y.abs() < 1e-9 && p.z.abs() < 1e-9);
        let hole_rim = edge_on(&app, "Lower", &|p| p.y.abs() < 1e-9 && ((p.x - 10.0).det_hypot(p.z - 5.0) - 2.0).abs() < 1e-6);

        for (picks, want_value) in [
            ([pick("Upper", upper_seam, line(10.0)), pick("Upper", upper_top, line(25.0))], 15.0),
            ([pick("Lower", lower_bot, line(0.0)), pick("Lower", lower_seam, line(10.0))], 10.0),
            ([pick("Lower", hole_rim, Shape::Round(Vec2::new(10.0, 5.0))), pick("Lower", lower_seam, line(10.0))], 5.0),
        ] {
            let kind = kind_for(&app, 0, &picks, Vec2::new(30.0, 12.0)).unwrap();
            let added = add(&mut app, &view, kind.clone()).unwrap_or_else(|e| panic!("{kind}: {e}"));
            let value = added["value"].as_f64().unwrap_or_else(|| panic!("no value in {added}"));
            assert!((value - want_value).abs() < 1e-6, "got {value}, expected {want_value}: {added}");
        }
    }

    /// Touching component occurrences sharing a world corner can also be dimensioned across (#25108).
    #[test]
    fn touching_component_occurrences_at_a_shared_corner_can_be_dimensioned() {
        let mut s = solidcraft_engine_app::session();
        let occ1 = s.execute("component.create", &json!({"name": "Board"})).unwrap()["occurrence"].as_u64().unwrap();
        s.execute("solid.box", &json!({"length": 20, "width": 30, "height": 10, "corner": [0, 0, 0], "body_name": "Board", "operation": "new"}))
            .unwrap();
        s.execute("component.activate", &json!({"component": 0})).unwrap();
        let occ2 = s.execute("occurrence.copy", &json!({"component": "Board", "translate": [0, 0, 10]})).unwrap()["occurrence"].as_u64().unwrap();
        s.execute("drawing.create", &json!({})).unwrap();
        let view = s.execute("drawing.view.base", &json!({"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": [200, 150]})).unwrap()
            ["view"]
            .clone();
        let mut app = SolveApp::new(s, crate::Services::default());

        let state = app.session.model.state();
        let mesh = state.body("Board").unwrap().mesh();
        let seam = mesh.edges.iter().position(|l| l.iter().all(|p| p.y.abs() < 1e-9 && p.z.abs() < 1e-9)).unwrap();
        let top = mesh.edges.iter().position(|l| l.iter().all(|p| p.y.abs() < 1e-9 && (p.z - 10.0).abs() < 1e-9)).unwrap();
        let line = |z: f64| Shape::Straight([Vec2::new(0.0, z), Vec2::new(20.0, z)]);
        let picks = [
            Picked {
                body: "Board".into(),
                of: Of::Edge(seam),
                path: vec![occ2],
                shape: line(10.0),
                stroke: Vec::new(),
                turn: Turn::default(),
                outline: None,
                round: None,
                ends: None,
                traced: None,
            },
            Picked {
                body: "Board".into(),
                of: Of::Edge(top),
                path: vec![occ2],
                shape: line(20.0),
                stroke: Vec::new(),
                turn: Turn::default(),
                outline: None,
                round: None,
                ends: None,
                traced: None,
            },
        ];
        let _ = occ1;
        let kind = kind_for(&app, 0, &picks, Vec2::new(30.0, 15.0)).unwrap();
        let added = add(&mut app, &view, kind.clone()).unwrap_or_else(|e| panic!("{kind}: {e}"));
        let value = added["value"].as_f64().unwrap_or_else(|| panic!("no value in {added}"));
        assert!((value - 10.0).abs() < 1e-6, "got {value}, expected 10.0: {added}");
    }

    /// A round edge seen edge-on (such as a boss's top rim in a front view) can be dimensioned
    /// against a parallel edge (distance = 18 mm), another parallel edge-on rim (12 mm), a
    /// perpendicular edge (90° angle), and a face-on hole's centre (15 mm) (#25581).
    #[test]
    fn round_edge_seen_edge_on_can_be_dimensioned_against_another_edge() {
        let mut s = solidcraft_engine_app::session();
        s.execute("solid.box", &json!({"length": 80, "width": 50, "height": 6, "body_name": "Plate"})).unwrap();
        s.execute("solid.cylinder", &json!({"radius": 12, "height": 12, "base": [40, 25, 6], "operation": "join", "targets": ["Plate"]})).unwrap();
        s.execute(
            "solid.cylinder",
            &json!({"radius": 1.5, "height": 52, "base": [15, -1, 3], "axis": "Y", "operation": "cut", "targets": ["Plate"]}),
        )
        .unwrap();
        s.execute("drawing.create", &json!({})).unwrap();
        let view = s.execute("drawing.view.base", &json!({"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": [200, 150]})).unwrap()
            ["view"]
            .clone();
        let mut app = SolveApp::new(s, crate::Services::default());

        let edge_on = |app: &SolveApp, on: &dyn Fn(Vec3) -> bool| -> usize {
            let state = app.session.model.state();
            let mesh = state.body("Plate").unwrap().mesh();
            mesh.edges.iter().position(|line| !line.is_empty() && line.iter().all(|p| on(*p))).unwrap()
        };
        let picked = |index: usize, shape| Picked {
            body: "Plate".into(),
            of: Of::Edge(index),
            path: Vec::new(),
            shape,
            stroke: Vec::new(),
            turn: Turn::default(),
            outline: None,
            round: None,
            ends: None,
            traced: None,
        };

        let plate_bottom = edge_on(&app, &|p| p.y.abs() < 1e-6 && p.z.abs() < 1e-6);
        let plate_left = edge_on(&app, &|p| p.x.abs() < 1e-6 && p.y.abs() < 1e-6);
        let boss_top = edge_on(&app, &|p| (p.z - 18.0).abs() < 1e-6 && ((p.x - 40.0).det_hypot(p.y - 25.0) - 12.0).abs() < 1e-4);
        let boss_base = edge_on(&app, &|p| (p.z - 6.0).abs() < 1e-6 && ((p.x - 40.0).det_hypot(p.y - 25.0) - 12.0).abs() < 1e-4);
        let front_hole = edge_on(&app, &|p| p.y.abs() < 1e-6 && ((p.x - 15.0).det_hypot(p.z - 3.0) - 1.5).abs() < 1e-4);

        let horiz = |x0: f64, x1: f64, z: f64| Shape::Straight([Vec2::new(x0, z), Vec2::new(x1, z)]);
        let vert = |x: f64, z0: f64, z1: f64| Shape::Straight([Vec2::new(x, z0), Vec2::new(x, z1)]);

        for (picks, at, want_value) in [
            ([picked(plate_bottom, horiz(0.0, 80.0, 0.0)), picked(boss_top, horiz(28.0, 52.0, 18.0))], Vec2::new(90.0, 9.0), 18.0),
            ([picked(boss_base, horiz(28.0, 52.0, 6.0)), picked(boss_top, horiz(28.0, 52.0, 18.0))], Vec2::new(90.0, 12.0), 12.0),
            ([picked(plate_left, vert(0.0, 0.0, 6.0)), picked(boss_top, horiz(28.0, 52.0, 18.0))], Vec2::new(15.0, 12.0), 90.0),
            ([picked(front_hole, Shape::Round(Vec2::new(15.0, 3.0))), picked(boss_top, horiz(28.0, 52.0, 18.0))], Vec2::new(90.0, 10.0), 15.0),
        ] {
            let kind = kind_for(&app, 0, &picks, at).unwrap_or_else(|| panic!("no kind for {picks:?}"));
            let added = add(&mut app, &view, kind.clone()).unwrap_or_else(|e| panic!("{kind}: {e}"));
            let value = added["value"].as_f64().unwrap_or_else(|| panic!("no value in {added}"));
            assert!((value - want_value).abs() < 1e-6, "got {value}, expected {want_value}: {added}");
        }

        // End-to-end: picking the drawn boss rim and plate bottom directly on the sheet via HLR
        // classifies the rim as straight and places the 18 mm height dimension.
        let sheet = app.session.doc.drawings[0].sheets[0].id;
        // View centre at (200, 150) at 1:1 maps the part's box centre (40, 9) to (200, 150):
        // plate bottom z=0 is at y = 141, boss top z=18 is at y = 159.
        let (_, picked_rim) = pick(&mut app, sheet, Vec2::new(200.0, 159.0), 2.0, true).unwrap().expect("boss top rim hit on sheet");
        let (_, picked_bottom) = pick(&mut app, sheet, Vec2::new(200.0, 141.0), 2.0, true).unwrap().expect("plate bottom hit on sheet");
        assert!(matches!(picked_rim.shape, Shape::Straight(_)), "edge-on rim draws straight: {:?}", picked_rim.shape);
        let kind = kind_for(&app, 0, &[picked_bottom, picked_rim], Vec2::new(260.0, 150.0)).expect("sheet picks make a linear dimension");
        let added = add(&mut app, &view, kind.clone()).unwrap_or_else(|e| panic!("{kind}: {e}"));
        let value = added["value"].as_f64().unwrap();
        assert!((value - 18.0).abs() < 1e-6, "got {value}, expected 18.0: {added}");
    }

    /// A post of radius 10 with a cross hole of radius 3 through it at z = 15, seen from the front:
    /// the hole's rim on the post is no circle in the model, but the view draws it as one (#35510).
    /// Picking that rim and the post's foot, seen edge-on as a line, makes the vertical dimension
    /// between their centres, 15.00, as `drawing.dimension.add` reads it for the same picks.
    #[test]
    fn a_rim_round_only_in_the_view_and_the_foot_line_make_the_15_mm_dimension() {
        let mut s = solidcraft_engine_app::session();
        s.execute("solid.cylinder", &json!({"radius": 10, "height": 30, "base": [0, 0, 0], "body_name": "Box"})).unwrap();
        let hole = json!({"radius": 3, "height": 30, "base": [0, -15, 15], "axis": "Y", "operation": "cut", "targets": ["Box"]});
        s.execute("solid.cylinder", &hole).unwrap();
        s.execute("drawing.create", &json!({})).unwrap();
        let view = s.execute("drawing.view.base", &json!({"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": [200, 150]})).unwrap()
            ["view"]
            .clone();
        let app = SolveApp::new(s, crate::Services::default());
        let edge_on = |on: &dyn Fn(Vec3) -> bool| -> usize {
            let state = app.session.model.state();
            let mesh = state.body("Box").unwrap().mesh();
            mesh.edges.iter().position(|line| !line.is_empty() && line.iter().all(|p| on(*p))).unwrap()
        };
        // The rim on the front of the post, and the foot circle, which the front view draws edge-on.
        let rim = edge_on(&|p| p.y < 0.0 && (p.x.det_hypot(p.z - 15.0) - 3.0).abs() < 1e-4);
        let foot = edge_on(&|p| p.z.abs() < 1e-6 && (p.x.det_hypot(p.y) - 10.0).abs() < 1e-4);
        let picked = |index: usize, shape| Picked {
            body: "Box".into(),
            of: Of::Edge(index),
            path: Vec::new(),
            shape,
            stroke: Vec::new(),
            turn: Turn::default(),
            outline: None,
            round: None,
            ends: None,
            traced: None,
        };
        let picks = [picked(foot, Shape::Straight([Vec2::new(-10.0, 0.0), Vec2::new(10.0, 0.0)])), picked(rim, Shape::Round(Vec2::new(0.0, 15.0)))];
        let kind = kind_for(&app, view_id(&view), &picks, Vec2::new(20.0, 8.0))
            .unwrap_or_else(|| panic!("no dimension for the rim and the foot: {picks:?}"));
        let mut app = app;
        let added = add(&mut app, &view, kind.clone()).unwrap_or_else(|e| panic!("{kind}: {e}"));
        let value = added["value"].as_f64().unwrap_or_else(|| panic!("no value in {added}"));
        assert!((value - 15.0).abs() < 1e-6, "got {value}, expected 15.0: {added}");
    }

    /// An 80 × 40 plate seen face on at 1:1, its top right corner cut off by 15, with a Ø6 hole at each
    /// of `holes`: its window, its front view and its sheet.
    fn plate_with_two_holes(holes: [(i32, i32); 2]) -> (SolveApp, Value, u64) {
        let mut s = solidcraft_engine_app::session();
        s.execute("solid.box", &json!({"length": 80, "width": 10, "height": 40, "body_name": "Plate"})).unwrap();
        for (x, z) in holes {
            let hole = json!({"radius": 3, "height": 12, "base": [x, -1, z], "axis": "Y", "operation": "cut", "targets": ["Plate"]});
            s.execute("solid.cylinder", &hole).unwrap();
        }
        s.execute("solid.chamfer", &json!({"body": "Plate", "edges": [[80, 5, 40]], "distance": 15})).unwrap();
        s.execute("drawing.create", &json!({})).unwrap();
        let at = json!({"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": [200, 150]});
        let view = s.execute("drawing.view.base", &at).unwrap()["view"].clone();
        let app = SolveApp::new(s, crate::Services::default());
        let sheet = app.session.doc.drawings[0].sheets[0].id;
        (app, view, sheet)
    }

    /// The first view's id, and where it draws the part on its sheet.
    fn first_view(app: &SolveApp) -> (u64, solidcraft_engine::geom::drawing_view::ViewFrame) {
        let d = &app.session.doc.drawings[0];
        let (id, centre) = (d.views[0].id, d.view_centre(d.views[0].id).unwrap());
        let on = solidcraft_engine::drawing_view::on_sheet(&app.session, d, id, "test").unwrap();
        (id, solidcraft_engine::drawing_view::view_frame(&d.resolve_view(id).unwrap(), &on.extents, centre, "test").unwrap())
    }

    /// The direction and length the tool gives between the rims of two holes at (20, 20) and (60, 20) of
    /// [`plate_with_two_holes`], with the pointer straight across from them.
    fn between_level_holes(app: &mut SolveApp, sheet: u64) -> (Value, f64) {
        let (id, frame) = first_view(app);
        let paper = |(x, z): (f64, f64)| frame.to_paper(Vec3::new(x, 0.0, z));
        let picks = [(17.0, 20.0), (57.0, 20.0)].iter().map(|p| pick(app, sheet, paper(*p), 1.0, true).unwrap().unwrap().1).collect();
        let (revision, round_end) = (app.session.revision, RoundEnd::Centre);
        let draft = Draft {
            sheet,
            revision,
            view: id,
            picks,
            overall: false,
            slot_centres: false,
            round_end,
            pull: Pull::default(),
            preview: None,
            snap: None,
        };
        let params = params_for(app, &draft, paper((40.0, 60.0))).expect("the holes make a dimension");
        let value = app.session.scratch().execute(COMMAND, &params).unwrap()["value"].as_f64().unwrap();
        (params["kind"]["linear"]["direction"].clone(), value.abs())
    }

    /// Pick edge on the plate's long bottom edge.
    fn take_the_bottom_edge(app: &mut SolveApp, sheet: u64) {
        let at = first_view(app).1.to_paper(Vec3::new(35.0, 0.0, 0.0));
        let bottom = pick(app, sheet, at, 1.0, true).unwrap().unwrap().1;
        let Shape::Straight([a, b]) = bottom.on_view() else { panic!("the bottom edge is straight: {:?}", bottom.shape) };
        take_edge(app, bottom.turn, b - a);
    }

    /// Rotated's angle counts from the paper's level, as Horizontal does: on a view turned 30 degrees, 0
    /// is Horizontal, 90 Vertical, and 30 runs along the part. A picked edge is measured along, saved as
    /// the view's own axis by name, and the field shows the angle that edge has on the paper.
    #[test]
    fn rotated_counts_its_angle_from_a_turned_views_paper() {
        let (sin, cos) = cad_geom::det::sin_cos(30f64.to_radians());
        let (mut app, view, sheet) = plate_with_two_holes([(20, 20), (60, 20)]);
        let cases =
            [(0.0, "0", 40.0), (0.0, "30", 40.0 * cos), (30.0, "0", 40.0 * cos), (30.0, "90", 40.0 * sin), (30.0, "30", 40.0), (90.0, "90", 40.0)];
        for (turn, angle, want) in cases {
            app.session.execute("drawing.view.edit", &json!({"view": view, "set": {"rotation": turn}})).unwrap();
            set_rotated(&mut app, angle);
            let (direction, value) = between_level_holes(&mut app, sheet);
            assert!((value - want).abs() < 1e-6, "turned {turn}, Rotated {angle}: {direction} {value}, expected {want}");
            if angle == "0" {
                set_orientation(&mut app, DimensionOrientation::Horizontal);
                assert_eq!(between_level_holes(&mut app, sheet).0, direction, "turned {turn}: Rotated 0 is Horizontal");
            }

            take_the_bottom_edge(&mut app, sheet);
            assert_eq!(lock(&app).angle.parse::<f64>().unwrap(), turn, "turned {turn}: the edge's angle on the paper");
            let (direction, value) = between_level_holes(&mut app, sheet);
            assert!(direction == "horizontal" && (value - 40.0).abs() < 1e-6, "turned {turn}, along the edge: {direction} {value}");
        }
    }

    /// The way of a picked edge stays as it lies on the paper, as the Angle field says: picked on a view
    /// turned 30 degrees, it runs at 30 degrees on the paper of a view that isn't turned, or is turned 90.
    #[test]
    fn a_picked_edges_angle_stays_on_the_paper_of_another_view() {
        let (sin, cos) = cad_geom::det::sin_cos(30f64.to_radians());
        let (mut app, view, sheet) = plate_with_two_holes([(20, 20), (60, 20)]);
        let turned = |app: &mut SolveApp, degrees: f64| {
            app.session.execute("drawing.view.edit", &json!({"view": view, "set": {"rotation": degrees}})).unwrap();
        };
        turned(&mut app, 30.0);
        take_the_bottom_edge(&mut app, sheet);
        for (turn, want) in [(0.0, 40.0 * cos), (90.0, 40.0 * sin)] {
            turned(&mut app, turn);
            let (direction, value) = between_level_holes(&mut app, sheet);
            assert_eq!(lock(&app).angle.parse::<f64>().unwrap(), 30.0, "turned {turn}");
            let way = Vec2::new(direction["along"][0].as_f64().unwrap(), direction["along"][1].as_f64().unwrap());
            let on_paper = Turn::of(turn).on(way);
            assert!((on_paper.x * sin - on_paper.y * cos).abs() < 1e-6 * way.len(), "turned {turn}: the line runs at 30 degrees: {direction}");
            assert!((value - want).abs() < 1e-6, "turned {turn}: {direction} {value}, expected {want}");
        }
    }

    /// Horizontal and Vertical, chosen on the card, are level and upright on the paper, also on a view
    /// turned on its sheet: two holes 40 mm apart read 34.64 level when their view is turned 30 degrees.
    /// The dimension line lies the way it says, through the pointer. Automatic with the pointer straight
    /// across from the holes, Aligned, and the distance between two parallel edges measure along the
    /// part. A quarter turn saves the view's own axis by its name.
    #[test]
    fn a_chosen_direction_is_level_or_upright_on_a_turned_views_paper() {
        use DimensionOrientation::{Aligned, Auto, Horizontal, Vertical};
        let (sin, cos) = cad_geom::det::sin_cos(30f64.to_radians());
        let (level, apart) = ([(20, 20), (60, 20)], [(20, 10), (50, 30)]);
        let (level_rims, apart_rims) = ([(17.0, 20.0), (57.0, 20.0)], [(17.0, 10.0), (47.0, 30.0)]);
        let (bottom, top) = ((35.0, 0.0), (35.0, 40.0));
        let (centre, near, far) = (RoundEnd::Centre, RoundEnd::Near, RoundEnd::Far);
        // The holes, the view's turn, the choice, the picks and the end at a circle; then the length and,
        // at a quarter turn, the direction saved.
        type Case<'a> = ([(i32, i32); 2], f64, DimensionOrientation, &'a [(f64, f64)], RoundEnd, f64, Option<&'a str>);
        let cases: [Case; 18] = [
            (level, 30.0, Horizontal, &level_rims, centre, 40.0 * cos, None),
            (level, 30.0, Vertical, &level_rims, centre, 40.0 * sin, None),
            (level, 30.0, Aligned, &level_rims, centre, 40.0, None),
            (level, 30.0, Auto, &level_rims, centre, 40.0, None),
            (level, 30.0, Horizontal, &level_rims, near, 40.0 * cos - 6.0, None),
            (level, 30.0, Horizontal, &level_rims, far, 40.0 * cos + 6.0, None),
            (level, 30.0, Vertical, &level_rims, far, 40.0 * sin + 6.0, None),
            (level, 30.0, Horizontal, &[bottom], centre, 80.0 * cos, None),
            (level, 30.0, Vertical, &[bottom], centre, 80.0 * sin, None),
            (level, 30.0, Horizontal, &[bottom, top], centre, 40.0, Some("vertical")),
            (level, 0.0, Horizontal, &level_rims, centre, 40.0, Some("horizontal")),
            (apart, 90.0, Horizontal, &apart_rims, centre, 20.0, Some("vertical")),
            (apart, 90.0, Vertical, &apart_rims, centre, 30.0, Some("horizontal")),
            (apart, 180.0, Horizontal, &apart_rims, centre, 30.0, Some("horizontal")),
            (apart, 180.0, Vertical, &apart_rims, centre, 20.0, Some("vertical")),
            (apart, 270.0, Horizontal, &apart_rims, centre, 20.0, Some("vertical")),
            (apart, 270.0, Vertical, &apart_rims, centre, 30.0, Some("horizontal")),
            (apart, 270.0, Horizontal, &apart_rims, far, 26.0, Some("vertical")),
        ];
        for (holes, turn, choice, over, round_end, want, named) in cases {
            let what = format!("turned {turn}, {choice:?} from {over:?}, {round_end:?}");
            let (mut app, view, sheet) = plate_with_two_holes(holes);
            app.session.execute("drawing.view.edit", &json!({"view": view, "set": {"rotation": turn}})).unwrap();
            let (id, frame) = first_view(&app);
            let paper = |(x, z): (f64, f64)| frame.to_paper(Vec3::new(x, 0.0, z));
            let picks =
                over.iter().map(|p| pick(&mut app, sheet, paper(*p), 1.0, true).unwrap().unwrap_or_else(|| panic!("{what}: {p:?}")).1).collect();
            let revision = app.session.revision;
            let draft = Draft {
                sheet,
                revision,
                view: id,
                picks,
                overall: false,
                slot_centres: false,
                round_end,
                pull: Pull::default(),
                preview: None,
                snap: None,
            };
            set_orientation(&mut app, choice);
            // Straight across from the middle of what is picked, clear of the plate.
            let pointer = paper((40.0, 60.0));
            let params = params_for(&app, &draft, pointer).unwrap_or_else(|| panic!("{what}: no dimension"));
            let direction = &params["kind"].as_object().and_then(|kind| kind.values().next()).unwrap()["direction"];
            assert_eq!(direction.as_str(), named.or((choice == Aligned || choice == Auto).then_some("aligned")), "{what}: {params}");
            let added = app.session.execute(COMMAND, &params).unwrap_or_else(|e| panic!("{what}: {params}: {e}"));
            let value = added["value"].as_f64().unwrap_or_else(|| panic!("{what}: no value in {added}"));
            assert!((value - want).abs() < 1e-6, "{what}: got {value}, expected {want}: {params}");
            if over.len() == 2 && over[0] == bottom || !matches!(choice, Horizontal | Vertical) {
                continue;
            }
            let read = app.session.execute("drawing.dimension.inspect", &json!({"dimension": added["dimension"]})).unwrap();
            let arrows = read["layout"]["arrows"].as_array().filter(|arrows| arrows.len() == 2).unwrap_or_else(|| panic!("{what}: {read}"));
            for arrow in arrows {
                let off =
                    if choice == Horizontal { arrow["tip"][1].as_f64().unwrap() - pointer.y } else { arrow["tip"][0].as_f64().unwrap() - pointer.x };
                assert!(off.abs() < 1e-6, "{what}: the line isn't through the pointer, level or upright: off by {off}: {read}");
            }
        }
    }

    /// The tool's draft with `over`'s lines picked, each at a point (x, z) of the front face of
    /// [`plate_with_two_holes`].
    fn draft_over(app: &mut SolveApp, sheet: u64, over: &[(f64, f64)]) -> Draft {
        let (view, frame) = first_view(app);
        let at = |(x, z): (f64, f64)| frame.to_paper(Vec3::new(x, 0.0, z));
        let picks = over.iter().map(|p| pick(app, sheet, at(*p), 1.0, true).unwrap().unwrap_or_else(|| panic!("nothing at {p:?}")).1).collect();
        Draft {
            sheet,
            revision: app.session.revision,
            view,
            picks,
            overall: false,
            slot_centres: false,
            round_end: RoundEnd::Centre,
            pull: Pull::default(),
            preview: None,
            snap: None,
        }
    }

    /// Automatic reads a turned view on its paper: straight out from an edge or from two holes the
    /// dimension is aligned, near and far; past an end and up or down it is the width on the paper, past it
    /// sideways the height. So the plate's 80 mm edge reads 80, 69.28 and 40 on a view turned 30 degrees.
    /// An edge that lies level or upright on the paper is aligned everywhere, also one that slants on the
    /// part. The label says the same.
    #[test]
    fn automatic_reads_a_turned_views_paper() {
        type Case<'a> = (&'a [(f64, f64)], (f64, f64), (f64, f64));
        let (mut app, view, sheet) = plate_with_two_holes([(20, 10), (50, 30)]);
        let edge: Case = (&[(35.0, 0.0)], (0.0, 0.0), (80.0, 0.0));
        let chamfer: Case = (&[(72.0, 33.0)], (65.0, 40.0), (80.0, 25.0));
        let holes: Case = (&[(17.0, 10.0), (47.0, 30.0)], (20.0, 10.0), (50.0, 30.0));
        for turn in [0.0, 30.0, 45.0, 90.0, 180.0, 211.5, 270.0] {
            app.session.execute("drawing.view.edit", &json!({"view": view, "set": {"rotation": turn}})).unwrap();
            let frame = first_view(&app).1;
            let paper = |(x, z): (f64, f64)| frame.to_paper(Vec3::new(x, 0.0, z));
            for (over, from, to) in [edge, chamfer, holes] {
                let draft = draft_over(&mut app, sheet, over);
                let (a, b) = (paper(from), paper(to));
                let run = b - a;
                let straight = |out: f64| (a + b) * 0.5 + run.perp() * (out / run.len());
                // Past the end at `b`, away from the line.
                let past = |x: f64, y: f64| b + Vec2::new(x * run.x.signum(), y * run.y.signum());
                let lies_on_an_axis = run.x.abs() < 1e-6 || run.y.abs() < 1e-6;
                let or_aligned = |way, length| if lies_on_an_axis { (LinearAxis::Aligned, run.len()) } else { (way, length) };
                let cases = [
                    (straight(15.0), (LinearAxis::Aligned, run.len())),
                    (straight(-15.0), (LinearAxis::Aligned, run.len())),
                    (straight(100.0), (LinearAxis::Aligned, run.len())),
                    (past(10.0, 40.0), or_aligned(LinearAxis::Horizontal, run.x.abs())),
                    (past(40.0, 10.0), or_aligned(LinearAxis::Vertical, run.y.abs())),
                ];
                for (pointer, (way, length)) in cases {
                    let what = format!("turned {turn}: {over:?}, the pointer at {pointer:?}");
                    assert_eq!(draft.says(&app, pointer), Some(way), "{what}");
                    let params = params_for(&app, &draft, pointer).unwrap_or_else(|| panic!("{what}: no dimension"));
                    let added = app.session.scratch().execute(COMMAND, &params).unwrap_or_else(|e| panic!("{what}: {params}: {e}"));
                    let value = added["value"].as_f64().unwrap_or_else(|| panic!("{what}: no value in {added}")).abs();
                    assert!((value - length).abs() < 1e-6, "{what}: got {value}, expected {length}: {params}");
                }
            }
        }
    }

    /// On a view that isn't turned, or is turned by quarters, Automatic says what the sketch tool's rule
    /// says on the view's own axes, as it did before it read the paper.
    #[test]
    fn automatic_is_the_sketch_tools_rule_on_a_view_not_turned_or_by_quarters() {
        let (app, ..) = plate_with_two_holes([(20, 10), (50, 30)]);
        let mut rng = cad_geom::random_shapes::Rng::new(14);
        for k in 0..2000 {
            // On a grid, so that no line is level or upright but for a hair.
            let mut place = || Vec2::new(rng.grid(-100.0, 100.0, 0.5), rng.grid(-100.0, 100.0, 0.5));
            let (a, b, at) = (place(), place(), place());
            // Every fifth line level, and every seventh upright.
            let b = Vec2::new(if k % 7 == 0 { a.x } else { b.x }, if k % 5 == 0 { a.y } else { b.y });
            let before = match solidcraft_engine::sketch::linear_axis(a, b, at) {
                LinearAxis::Aligned => LinearDirection::Aligned,
                LinearAxis::Horizontal => LinearDirection::Horizontal,
                LinearAxis::Vertical => LinearDirection::Vertical,
            };
            for turn in [0.0, 90.0, 180.0, 270.0] {
                let now = Lock::default().direction(&app.session.doc, Turn::of(turn), Some([a, b]), at.into());
                assert_eq!(now, Some(before), "turned {turn}: from {a:?} to {b:?}, the pointer at {at:?}");
            }
        }
    }

    /// A line that its view was turned to make level or upright is aligned everywhere, though the view's
    /// turn is kept to 0.01 degrees, which leaves two holes at a slope of 3:2 a hair off: not the 0.00 mm
    /// they stand apart across the line. So on a view with a turn of its own and on a base view that looks
    /// turned. A line that slants by more keeps its three ways, and a way chosen on the card stays.
    #[test]
    fn a_line_its_view_was_turned_to_make_level_is_aligned_everywhere() {
        use solidcraft_engine::doc::drawing_view::ViewDirection;
        use solidcraft_engine::geom::drawing_view::NamedView;

        let (mut app, view, sheet) = plate_with_two_holes([(20, 10), (50, 30)]);
        let slope = det::atan2(20.0, 30.0).to_degrees();
        let full = 1300f64.sqrt();
        for (to, level) in [(0.0, true), (90.0, false), (180.0, true), (270.0, false)] {
            let turn = solidcraft_engine::doc::drawing::view::kept_turn(to - slope);
            let sets = [
                json!({"view": ViewDirection::Named(NamedView::Front), "rotation": turn}),
                json!({"view": ViewDirection::rotated(NamedView::Front, turn), "rotation": 0}),
            ];
            for set in sets {
                app.session.execute("drawing.view.edit", &json!({"view": view, "set": set})).unwrap();
                let draft = draft_over(&mut app, sheet, &[(17.0, 10.0), (47.0, 30.0)]);
                let frame = first_view(&app).1;
                let [a, b] = [(20.0, 10.0), (50.0, 30.0)].map(|(x, z)| frame.to_paper(Vec3::new(x, 0.0, z)));
                let run = b - a;
                let off = if level { run.y.abs() } else { run.x.abs() };
                assert!((1e-6..1e-3).contains(&off), "{set}: off by {off}, a hair");
                for (end, way) in [(b, run * (1.0 / run.len())), (a, run * (-1.0 / run.len()))] {
                    for out in [way * 40.0 + way.perp() * 10.0, way * 40.0 - way.perp() * 10.0, way * 10.0 + way.perp() * 40.0] {
                        let pointer = end + out;
                        assert_eq!(draft.says(&app, pointer), Some(LinearAxis::Aligned), "{set}: the pointer at {pointer:?}");
                        let params = params_for(&app, &draft, pointer).unwrap();
                        let added = app.session.scratch().execute(COMMAND, &params).unwrap();
                        let value = added["value"].as_f64().unwrap_or_else(|| panic!("no value in {added}"));
                        assert!((value.abs() - full).abs() < 1e-6, "{set}: {params}: {added}");
                    }
                }
            }
        }

        // Slanting by 0.05 degrees, it is measured along the paper past an end.
        let turn = solidcraft_engine::doc::drawing::view::kept_turn(0.05 - slope);
        app.session
            .execute("drawing.view.edit", &json!({"view": view, "set": {"view": ViewDirection::Named(NamedView::Front), "rotation": turn}}))
            .unwrap();
        let draft = draft_over(&mut app, sheet, &[(17.0, 10.0), (47.0, 30.0)]);
        let b = first_view(&app).1.to_paper(Vec3::new(50.0, 0.0, 30.0));
        assert_eq!(draft.says(&app, b + Vec2::new(40.0, 10.0)), Some(LinearAxis::Vertical));
        assert_eq!(draft.says(&app, b + Vec2::new(10.0, 40.0)), Some(LinearAxis::Horizontal));

        // Level again, with Vertical chosen on the card.
        let turn = solidcraft_engine::doc::drawing::view::kept_turn(-slope);
        app.session.execute("drawing.view.edit", &json!({"view": view, "set": {"rotation": turn}})).unwrap();
        let draft = draft_over(&mut app, sheet, &[(17.0, 10.0), (47.0, 30.0)]);
        set_orientation(&mut app, DimensionOrientation::Vertical);
        let b = first_view(&app).1.to_paper(Vec3::new(50.0, 0.0, 30.0));
        assert_eq!(draft.says(&app, b + Vec2::new(40.0, 10.0)), Some(LinearAxis::Vertical), "as chosen");
    }

    /// A pull past an end leaves Aligned after a tenth of the length, or after the tool's pick band where
    /// that is more, as on a short edge. Once it has, Aligned comes back only at the end itself.
    #[test]
    fn aligned_ends_after_a_clear_pull_and_comes_back_at_the_end_itself() {
        use LinearAxis::{Aligned, Horizontal, Vertical};
        let (sin, cos) = det::sin_cos(30f64.to_radians());
        let along = Vec2::new(cos, sin);
        // The length, the band, what was said before, the pull past the end, and whether it stays aligned.
        let cases = [
            (80.0, 3.5, None, 7.9, true),
            (80.0, 3.5, None, 8.1, false),
            (80.0, 3.5, Some(Aligned), 7.9, true),
            (80.0, 3.5, Some(Horizontal), 7.9, false),
            (80.0, 3.5, Some(Vertical), 0.1, false),
            (80.0, 3.5, Some(Horizontal), -0.1, true),
            (4.0, 3.5, None, 0.5, true),
            (4.0, 3.5, None, 3.4, true),
            (4.0, 3.5, None, 3.6, false),
            (4.0, 3.5, Some(Horizontal), 0.1, false),
            (4.0, 3.5, Some(Horizontal), -0.1, true),
        ];
        for (length, least_mm, said, past, aligned) in cases {
            for (end, way) in [(along * length, along), (Vec2::ZERO, -along)] {
                let pointer = Pointer { at: end + way * past + along.perp() * 30.0, pull: Pull { said, least_mm } };
                let now = Lock::default().axis(Turn::default(), Some([Vec2::ZERO, along * length]), pointer);
                assert_eq!(now == Some(Aligned), aligned, "{length} long, {past} past {end:?} after {said:?}: {now:?}");
            }
        }
    }

    /// The label at the pointer reads whole in each language the drawing windows are checked in, clear of
    /// the pointer, and inside the window with the pointer in the middle or in any corner of it.
    #[test]
    fn the_label_at_the_pointer_fits_in_each_language_and_at_each_edge() {
        let mut app = SolveApp::new(solidcraft_engine_app::session(), crate::Services::default());
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(420.0, 300.0));
        let inner = window.shrink(2.0);
        let places = [window.center(), inner.left_top(), inner.right_top(), inner.left_bottom(), inner.right_bottom()];
        for language in ["en", "en-GB", "ja", "zh", "ar", "hi", "de"] {
            app.preferences.language = language.into();
            let ctx = crate::fonts::test_context();
            for (said, choice) in [
                (LinearAxis::Aligned, DimensionOrientation::Aligned),
                (LinearAxis::Horizontal, DimensionOrientation::Horizontal),
                (LinearAxis::Vertical, DimensionOrientation::Vertical),
            ] {
                let word = app.tr_by_id(choice.label_id());
                for pointer in places {
                    let input =
                        || egui::RawInput { screen_rect: Some(window), events: vec![egui::Event::PointerMoved(pointer)], ..Default::default() };
                    let mut shapes = Vec::new();
                    // The first frame only measures it.
                    for _ in 0..3 {
                        let mut out = ctx.run_ui(input(), |ui| show_way(&app, ui.painter(), Some(said)));
                        out.textures_delta.clear();
                        shapes = out.shapes;
                    }
                    let what = format!("{language}, {word}, the pointer at {pointer:?}");
                    let label = crate::scenario::rect_of(WAY_LABEL).unwrap_or_else(|| panic!("{what}: no label"));
                    assert!(window.contains_rect(label), "{what}: {label:?} leaves the window");
                    assert!(!label.contains(pointer), "{what}: {label:?} is under the pointer");
                    let text = shapes.iter().find_map(|s| match &s.shape {
                        egui::Shape::Text(text) => Some(text),
                        _ => None,
                    });
                    let text = text.unwrap_or_else(|| panic!("{what}: no text"));
                    assert!(text.galley.text() == word && !text.galley.elided && text.galley.rows.len() == 1, "{what}: {:?}", text.galley.text());
                    assert!(label.contains_rect(text.visual_bounding_rect()), "{what}: the word leaves its box");
                }
            }
        }
    }

    /// On a view turned on its sheet, the same picks with the pointer at the same place over the part
    /// make the dimension they make on the unturned view (#27445). Only where the pointer is past an end
    /// and Automatic says horizontal or vertical is that the paper's, so another length on a view
    /// that isn't turned by quarters ([`automatic_reads_a_turned_views_paper`]). An 80 × 40 plate seen face on, its top right corner cut off by 15,
    /// with two holes, at (20, 10) and (50, 30).
    #[test]
    fn a_turned_views_picks_make_the_dimension_they_make_unturned() {
        let (mut app, view, sheet) = plate_with_two_holes([(20, 10), (50, 30)]);

        let (bottom, top, left, slant) = ((35.0, 0.0), (35.0, 40.0), (0.0, 20.0), (72.0, 33.0));
        let (low_hole, high_hole) = ((17.0, 10.0), (47.0, 30.0));
        let across_holes = det::hypot(30.0, 20.0);
        let across_corner = det::hypot(15.0, 15.0);
        // The picks, whether the overall size is asked for, the pointer, the direction sent and the value.
        type Case<'a> = (&'a [(f64, f64)], bool, (f64, f64), Option<&'a str>, f64);
        let cases: [Case; 14] = [
            (&[bottom, top], false, (-20.0, 20.0), Some("vertical"), 40.0),
            (&[bottom, high_hole], false, (-20.0, 15.0), Some("vertical"), 30.0),
            (&[left, high_hole], false, (25.0, -20.0), Some("horizontal"), 50.0),
            (&[slant, low_hole], false, (60.0, 10.0), None, 75.0 / f64::sqrt(2.0)),
            (&[low_hole, high_hole], false, (30.0, 28.0), Some("aligned"), across_holes),
            (&[low_hole, high_hole], false, (52.0, 60.0), Some("horizontal"), 30.0),
            (&[low_hole, high_hole], false, (100.0, 32.0), Some("vertical"), 20.0),
            (&[slant], false, (85.0, 45.0), Some("aligned"), across_corner),
            (&[slant], false, (64.0, 70.0), Some("horizontal"), 15.0),
            (&[slant], false, (110.0, 24.0), Some("vertical"), 15.0),
            (&[bottom, left], false, (20.0, 25.0), None, 90.0),
            (&[low_hole], false, (10.0, 25.0), None, 6.0),
            (&[bottom], true, (40.0, -20.0), Some("horizontal"), 80.0),
            (&[left], true, (-20.0, 20.0), Some("vertical"), 40.0),
        ];
        for turn in [0.0, 30.0, 90.0, 180.0, 270.0] {
            app.session.execute("drawing.view.edit", &json!({"view": view, "set": {"rotation": turn}})).unwrap();
            for (over, overall, pointer, direction, want) in cases {
                let asks_the_lock = *over == [slant] || *over == [low_hole, high_hole];
                if turn == 30.0 && asks_the_lock && direction != Some("aligned") {
                    continue;
                }
                // Where the view draws the part's point (x, z) of its front face on the sheet.
                let d = &app.session.doc.drawings[0];
                let (id, centre) = (d.views[0].id, d.view_centre(d.views[0].id).unwrap());
                let on = solidcraft_engine::drawing_view::on_sheet(&app.session, d, id, "test").unwrap();
                let frame = solidcraft_engine::drawing_view::view_frame(&d.resolve_view(id).unwrap(), &on.extents, centre, "test").unwrap();
                let paper = |(x, z): (f64, f64)| frame.to_paper(Vec3::new(x, 0.0, z));
                let what = format!("turned {turn}: {over:?}, the pointer at {pointer:?}");
                let picks: Vec<Picked> = over
                    .iter()
                    .map(|p| pick(&mut app, sheet, paper(*p), 1.0, true).unwrap().unwrap_or_else(|| panic!("{what}: nothing at {p:?}")).1)
                    .collect();
                let mut draft = Draft {
                    sheet,
                    revision: app.session.revision,
                    view: id,
                    picks,
                    overall: false,
                    slot_centres: false,
                    round_end: RoundEnd::Centre,
                    pull: Pull::default(),
                    preview: None,
                    snap: None,
                };
                draft.set_overall(overall);
                assert_eq!(draft.overall, overall, "{what}: the overall size is offered");
                let params = params_for(&app, &draft, paper(pointer)).unwrap_or_else(|| panic!("{what}: no dimension"));
                if let Some(direction) = direction {
                    let kind = params["kind"].as_object().and_then(|kind| kind.values().next()).unwrap();
                    assert_eq!(kind["direction"], direction, "{what}: {params}");
                }
                let added = app.session.execute(COMMAND, &params).unwrap_or_else(|e| panic!("{what}: {params}: {e}"));
                let value = added["value"].as_f64().unwrap_or_else(|| panic!("{what}: no value in {added}"));
                assert!((value - want).abs() < 1e-6, "{what}: got {value}, expected {want}: {params}");
            }
        }
    }

    /// The card's lock between two tilted circles, one of them an arc on paper whose centre can't be
    /// read there (#33120): Horizontal, Vertical and Rotated measure the way they say, and Auto the
    /// aligned distance, though the pointer is where it reads two centres on paper as level.
    #[test]
    fn the_lock_applies_to_a_circle_whose_centre_cannot_be_read_on_paper() {
        let mut s = solidcraft_engine_app::session();
        let (low, high) = (Vec3::new(30.0, 20.0, 10.0), Vec3::new(50.0, 20.0, 30.0));
        s.execute("solid.cylinder", &json!({"radius": 8, "height": 10, "base": [30, 20, 0], "axis": "Z", "body_name": "Low"})).unwrap();
        let above = json!({"radius": 8, "height": 10, "base": [50, 20, 30], "axis": "Z", "body_name": "High", "operation": "new"});
        s.execute("solid.cylinder", &above).unwrap();
        s.execute("drawing.create", &json!({})).unwrap();
        let at = json!({"sheet": "Sheet 1", "view": "iso", "scale": "1:1", "position_mm": [200, 150]});
        s.execute("drawing.view.base", &at).unwrap();
        let mut app = SolveApp::new(s, crate::Services::default());
        let d = &app.session.doc.drawings[0];
        let (sheet, id) = (d.sheets[0].id, d.views[0].id);
        let on = solidcraft_engine::drawing_view::on_sheet(&app.session, d, id, "test").unwrap();
        let seen = d.resolve_view(id).unwrap();
        let frame = solidcraft_engine::drawing_view::view_frame(&seen, &on.extents, d.view_centre(id).unwrap(), "test").unwrap();
        // The lower body's top rim and the upper one's bottom rim, each picked at its place nearest the viewer.
        let sight = seen.basis.normal();
        let near_side = Vec3::new(sight.x, sight.y, 0.0) * (8.0 / sight.x.det_hypot(sight.y));
        let mut rim = |centre: Vec3| {
            let picked = pick(&mut app, sheet, frame.to_paper(centre + near_side), 0.5, true).unwrap().unwrap().1;
            let shape = centre_round(&app, &picked).unwrap_or_else(|| panic!("a tilted circle: {picked:?}"));
            Picked { shape, ..picked }
        };
        let picks = vec![rim(low), rim(high)];
        assert_eq!(picks[1].shape, Shape::Ellipse(None), "the upper rim is an arc on paper");
        let apart = frame.to_paper(high) - frame.to_paper(low);
        let pointer = frame.to_paper(low) + apart * 0.5 + Vec2::new(0.0, 60.0);
        let revision = app.session.revision;
        let draft = Draft {
            sheet,
            revision,
            view: id,
            picks,
            overall: false,
            slot_centres: false,
            round_end: RoundEnd::Centre,
            pull: Pull::default(),
            preview: None,
            snap: None,
        };
        let measures = |app: &SolveApp, direction: Value, want: f64| {
            let params = params_for(app, &draft, pointer).unwrap_or_else(|| panic!("no dimension for {direction}"));
            assert_eq!(params["kind"]["linear"]["direction"], direction);
            let value = app.session.scratch().execute(COMMAND, &params).unwrap()["value"].as_f64().unwrap();
            assert!((value.abs() - want.abs()).abs() < 1e-6, "{direction}: got {value}, expected {want}");
        };
        measures(&app, json!("aligned"), det::hypot(apart.x, apart.y));
        set_orientation(&mut app, DimensionOrientation::Horizontal);
        measures(&app, json!("horizontal"), apart.x);
        set_orientation(&mut app, DimensionOrientation::Vertical);
        measures(&app, json!("vertical"), apart.y);
        set_rotated(&mut app, "30");
        let way = lock(&app).rotation(&app.session.doc).unwrap();
        measures(&app, json!({"along": [way.x, way.y]}), along(apart, way));
    }

    /// The card's lock (#32740), between two holes' centres 30 apart across and 20 up, with the
    /// pointer where Auto gives the aligned distance:
    /// - Horizontal gives 30, Vertical 20;
    /// - Rotated at 30 deg runs along 30 deg;
    /// - Rotated along the picked chamfer runs along it.
    ///
    /// To the holes' far sides, each way reads both radii more (#35223).
    ///
    /// The lock outlives a placed dimension and Esc, and Auto follows the pointer again.
    #[test]
    fn the_lock_measures_the_way_it_says_and_stays_for_the_next_dimension() {
        let (mut app, _, sheet) = plate_with_two_holes([(20, 10), (50, 30)]);
        let d = &app.session.doc.drawings[0];
        let (id, centre) = (d.views[0].id, d.view_centre(d.views[0].id).unwrap());
        let on = solidcraft_engine::drawing_view::on_sheet(&app.session, d, id, "test").unwrap();
        let frame = solidcraft_engine::drawing_view::view_frame(&d.resolve_view(id).unwrap(), &on.extents, centre, "test").unwrap();
        let paper = |(x, z): (f64, f64)| frame.to_paper(Vec3::new(x, 0.0, z));
        let picks: Vec<Picked> =
            [(17.0, 10.0), (47.0, 30.0)].iter().map(|p| pick(&mut app, sheet, paper(*p), 1.0, true).unwrap().unwrap().1).collect();
        let revision = app.session.revision;
        let ending = |picks: Vec<Picked>, round_end| Draft {
            sheet,
            revision,
            view: id,
            picks,
            overall: false,
            slot_centres: false,
            round_end,
            pull: Pull::default(),
            preview: None,
            snap: None,
        };
        let (draft, far) = (ending(picks.clone(), RoundEnd::Centre), ending(picks, RoundEnd::Far));
        let pointer = paper((30.0, 28.0));
        let read = |app: &SolveApp, draft: &Draft| {
            let params = params_for(app, draft, pointer).expect("the holes make a dimension");
            let value = app.session.scratch().execute(COMMAND, &params).unwrap()["value"].as_f64().unwrap();
            (params["kind"]["linear"]["direction"].clone(), value.abs())
        };
        let measured = |app: &SolveApp| read(app, &draft);
        let near = |got: f64, want: f64| (got - want).abs() < 1e-6;

        let (direction, value) = measured(&app);
        assert!(direction == "aligned" && near(value, det::hypot(30.0, 20.0)), "Auto: {direction} {value}");
        for (choice, name, want) in [(DimensionOrientation::Horizontal, "horizontal", 30.0), (DimensionOrientation::Vertical, "vertical", 20.0)] {
            set_orientation(&mut app, choice);
            let (direction, value) = measured(&app);
            assert!(direction == name && near(value, want), "{name}: {direction} {value}");
            let (direction, value) = read(&app, &far);
            assert!(direction == name && near(value, want + 6.0), "{name}, far sides: {direction} {value}");
        }
        choose_rotated(&mut app);
        assert_eq!(lock(&app).angle, "0", "Rotated opens at 0 the first time");
        set_rotated(&mut app, "");
        assert!(lock(&app).rotation(&app.session.doc).is_some(), "an emptied field is 0, not an error");
        assert!(near(measured(&app).1, 30.0), "and measures level");
        set_rotated(&mut app, "30");
        choose_rotated(&mut app);
        assert_eq!(lock(&app).angle, "30", "choosing Rotated again keeps the typed angle");
        let (direction, value) = measured(&app);
        let way = (direction["along"][0].as_f64().unwrap(), direction["along"][1].as_f64().unwrap());
        let (sin, cos) = cad_geom::det::sin_cos(30f64.to_radians());
        assert!(near(way.0, cos) && near(way.1, sin), "Rotated 30: along {direction}");
        assert!(near(value, 30.0 * cos + 20.0 * sin), "Rotated 30: {value}");
        assert!(near(read(&app, &far).1, value + 6.0), "Rotated 30, far sides: {:?}", read(&app, &far));
        set_rotated(&mut app, "thirty");
        assert!(params_for(&app, &draft, pointer).is_none(), "an angle that isn't one places nothing");
        assert!(lock(&app).rotation(&app.session.doc).is_none(), "and the card says so");
        assert!(preview(&mut app, &far, pointer).is_none(), "which is no arc that stops short of its side");
        assert!(dimensionable_either_way(&mut app, id, &draft.picks, pointer).is_some(), "a second pick is still taken");
        assert_eq!(lock(&app).angle, "thirty", "and the typed angle stays to be put right");

        let chamfer = pick(&mut app, sheet, paper((72.0, 33.0)), 1.0, true).unwrap().unwrap().1;
        let Shape::Straight([a, b]) = chamfer.on_view() else { panic!("the chamfer is straight: {:?}", chamfer.shape) };
        take_edge(&mut app, chamfer.turn, b - a);
        let (direction, value) = measured(&app);
        assert!(near(value, 10.0 / f64::sqrt(2.0)), "along the chamfer: {direction} {value}");
        assert!(near(read(&app, &far).1, value + 6.0), "along the chamfer, far sides: {:?}", read(&app, &far));
        let shown: f64 = lock(&app).angle.parse().unwrap();
        assert!([45.0, 135.0].iter().any(|want| (shown.abs() - want).abs() < 1e-3), "the field shows the edge's angle: {shown}");

        assert!(place(&mut app, &draft, pointer), "the dimension is placed");
        clear_picks(&mut app);
        assert!(lock(&app).rotated && lock(&app).along.is_some(), "the lock stays for the next dimension and after Esc");
        app.drawing_workspace.dimension_lock.picking_edge = true;
        super::super::close_panel(&mut app);
        assert!(!lock(&app).picking_edge, "Pick edge ends with the tool: the next click picks");
        assert!(lock(&app).rotated && lock(&app).along.is_some(), "and the way it measures stays");
        set_orientation(&mut app, DimensionOrientation::Auto);
        assert_eq!(measured(&app).0, "aligned", "Auto follows the pointer again");
    }

    /// The Sample Plate's front view draws its two end lines as the outlines of its rounded corners
    /// (fillets, each a quarter of a cylinder). One alone has no Ø and waits for a second line; the
    /// two give the plate's 80 mm width between them (#27328). A corner's outline with the boss's,
    /// a whole cylinder, gives the distance to the boss's near side; the boss's outline alone, its Ø.
    #[test]
    fn outlines_of_rounded_corners_are_dimensioned_between() {
        let mut s = solidcraft_engine_app::session();
        s.run_script(&solidcraft_engine::sample::script()).unwrap();
        s.execute("drawing.create", &json!({})).unwrap();
        let view = s.execute("drawing.view.base", &json!({"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": [200, 150]})).unwrap()
            ["view"]
            .clone();
        let mut app = SolveApp::new(s, crate::Services::default());
        let sheet = app.session.doc.drawings[0].sheets[0].id;
        // At 1:1 the part's box (x 0..80, z 0..22) is centred on (200, 150): the plate's ends are at
        // x = 160 and 240, its 8 mm thickness from y = 139 to 147, the boss's left side at x = 188.
        let mut picked = |at: Vec2| {
            let (picked_view, picked) = pick(&mut app, sheet, at, 1.0, true).unwrap().unwrap_or_else(|| panic!("nothing at {at:?}"));
            assert!(picked.is_outline(), "an outline at {at:?}: {picked:?}");
            with_outline(&app, picked_view, picked)
        };
        let (left, right, boss) = (picked(Vec2::new(160.0, 143.0)), picked(Vec2::new(240.0, 143.0)), picked(Vec2::new(188.0, 155.0)));
        for corner in [&left, &right] {
            assert!(corner.is_part_of_cylinder(), "a corner is part of a cylinder: {corner:?}");
            assert_eq!(kind_for(&app, 0, std::slice::from_ref(corner), Vec2::new(200.0, 120.0)), None, "one corner alone measures nothing");
        }
        assert!(!boss.is_part_of_cylinder(), "the boss is a whole cylinder: {boss:?}");
        let draft = Draft {
            sheet,
            revision: 0,
            view: 0,
            picks: vec![left.clone()],
            overall: false,
            slot_centres: false,
            round_end: RoundEnd::Centre,
            pull: Pull::default(),
            preview: None,
            snap: None,
        };
        assert!(draft.waits_for_second());
        assert!(!Draft { overall: true, ..draft }.waits_for_second(), "the overall size measures one corner's line");

        for (picks, want) in
            [(vec![left.clone(), right.clone()], 80.0), (vec![right, left.clone()], 80.0), (vec![left, boss.clone()], 28.0), (vec![boss], 24.0)]
        {
            let kind = kind_for(&app, 0, &picks, Vec2::new(200.0, 120.0)).unwrap_or_else(|| panic!("no kind for {picks:?}"));
            let added = add(&mut app, &view, kind.clone()).unwrap_or_else(|e| panic!("{kind}: {e}"));
            let value = added["value"].as_f64().unwrap_or_else(|| panic!("no value in {added}"));
            assert!((value - want).abs() < 1e-6, "got {value}, expected {want}: {kind}");
        }
    }

    /// Two tubes of radius 21.2 at right angles: one along X from x = 0 to 250 at z = 0, one along
    /// Z from z = 100 to 400 at x = 0. From the first's end at x = 250 the second's near side is
    /// 250 - 21.2 = 228.8 away and its far side 271.2, whichever is picked first and however the view
    /// is turned; the outlines are at 90 degrees to each other, and to each other's ends.
    #[test]
    fn a_tubes_outline_measures_with_an_edge_to_the_side_picked_and_at_an_angle() {
        let mut s = solidcraft_engine_app::session();
        for (axis, base, height, name) in [("X", [0, 0, 0], 250, "Rail"), ("Z", [0, 0, 100], 300, "Post")] {
            let tube = json!({"radius": 21.2, "height": height, "base": base, "axis": axis, "operation": "new", "body_name": name});
            s.execute("solid.cylinder", &tube).unwrap();
        }
        s.execute("drawing.create", &json!({})).unwrap();
        let base = json!({"sheet": "Sheet 1", "view": "front", "scale": "1:5", "position_mm": [200, 150]});
        let view = s.execute("drawing.view.base", &base).unwrap()["view"].clone();
        let mut app = SolveApp::new(s, crate::Services::default());
        let sheet = app.session.doc.drawings[0].sheets[0].id;
        for turn in [0.0_f64, 30.0, 90.0, 180.0, 270.0] {
            app.session.execute("drawing.view.edit", &json!({"view": view, "set": {"rotation": turn}})).unwrap();
            // Where the turned view draws the parts' point (x, z) on the sheet.
            let d = &app.session.doc.drawings[0];
            let (id, centre) = (d.views[0].id, d.view_centre(d.views[0].id).unwrap());
            let on = solidcraft_engine::drawing_view::on_sheet(&app.session, d, id, "test").unwrap();
            let frame = solidcraft_engine::drawing_view::view_frame(&d.resolve_view(id).unwrap(), &on.extents, centre, "test").unwrap();
            let place = |x: f64, z: f64| frame.to_paper(Vec3::new(x, 0.0, z));
            let mut picked = |x: f64, z: f64, outline: bool| {
                let (picked_view, picked) = pick(&mut app, sheet, place(x, z), 0.5, true).unwrap().unwrap_or_else(|| panic!("nothing at {x}, {z}"));
                assert_eq!(picked.is_outline(), outline, "at {x}, {z}: {picked:?}");
                with_outline(&app, picked_view, picked)
            };
            let end = picked(250.0, 5.0, false);
            let (near, far, rail) = (picked(21.2, 250.0, true), picked(-21.2, 250.0, true), picked(150.0, 21.2, true));
            let post_top = picked(5.0, 400.0, false);
            let beside = place(120.0, 300.0);
            for (picks, want, kind_name) in [
                ([end.clone(), near.clone()], 228.8, "linear"),
                ([near.clone(), end.clone()], 228.8, "linear"),
                ([end.clone(), far.clone()], 271.2, "linear"),
                ([far.clone(), end], 271.2, "linear"),
                ([rail.clone(), post_top.clone()], 400.0 - 21.2, "linear"),
                ([near.clone(), rail.clone()], 90.0, "angle"),
                ([post_top, near], 90.0, "angle"),
            ] {
                let kind = made_kind(&app, id, &picks, beside, RoundEnd::Centre).unwrap_or_else(|| panic!("no kind at {turn}: {picks:?}"));
                assert!(kind.get(kind_name).is_some(), "{kind_name} at {turn}: {kind}");
                let added = add(&mut app, &view, kind.clone()).unwrap_or_else(|e| panic!("{kind}: {e}"));
                let value = added["value"].as_f64().unwrap_or_else(|| panic!("no value in {added}"));
                assert!((value - want).abs() < 1e-6, "at {turn} got {value}, expected {want}: {kind}");
            }
        }
    }

    /// A post of radius 20 at x = 0 between a plate with a hole and a block. Whole, the hole's centre
    /// at x = -100 is 80 from its near side and 120 from its far one. Coped at both ends, no round
    /// edge ends it: from the block's face at x = 100 its far side is still 120 away, and its near
    /// side has nothing to end on and is refused.
    #[test]
    fn a_tubes_outline_measures_from_a_hole_and_a_coped_tubes_far_side_from_an_edge() {
        for coped in [false, true] {
            let mut s = solidcraft_engine_app::session();
            let mut run = |command: &str, params: Value| s.execute(command, &params).unwrap_or_else(|e| panic!("{command}: {e}"));
            run("solid.cylinder", json!({"radius": 20, "height": 300, "base": [0, 0, 0], "axis": "Z", "operation": "new", "body_name": "Post"}));
            run("solid.box", json!({"length": 40, "width": 10, "height": 40, "corner": [-120, -5, 130], "operation": "new", "body_name": "Plate"}));
            run(
                "solid.cylinder",
                json!({"radius": 8, "height": 40, "base": [-100, -20, 150], "axis": "Y", "operation": "cut", "targets": ["Plate"]}),
            );
            run("solid.box", json!({"length": 40, "width": 40, "height": 300, "corner": [100, -20, 0], "operation": "new", "body_name": "Block"}));
            if coped {
                for z in [0, 300] {
                    let across = json!({"radius": 25, "height": 100, "base": [0, -50, z], "axis": "Y", "operation": "cut", "targets": ["Post"]});
                    run("solid.cylinder", across);
                }
            }
            run("drawing.create", json!({}));
            let base = json!({"sheet": "Sheet 1", "view": "front", "scale": "1:2", "position_mm": [200, 150]});
            let view = run("drawing.view.base", base)["view"].clone();
            let mut app = SolveApp::new(s, crate::Services::default());
            let (sheet, id) = (app.session.doc.drawings[0].sheets[0].id, app.session.doc.drawings[0].views[0].id);
            // At 1:2 the parts' box (x -120..140, z 0..300) is centred on (200, 150).
            let place = |x: f64, z: f64| Vec2::new(200.0 + (x - 10.0) / 2.0, 150.0 + (z - 150.0) / 2.0);
            let mut picked = |x: f64, z: f64| {
                let (picked_view, picked) = pick(&mut app, sheet, place(x, z), 0.5, true).unwrap().unwrap_or_else(|| panic!("nothing at {x}, {z}"));
                with_outline(&app, picked_view, picked)
            };
            let (left, right, hole, face) = (picked(-20.0, 200.0), picked(20.0, 200.0), picked(-92.0, 150.0), picked(100.0, 200.0));
            assert!(left.is_outline() && right.is_outline() && !hole.is_outline() && !face.is_outline());
            let cases = if coped {
                vec![([face.clone(), left], Some(120.0)), ([face, right], None)]
            } else {
                vec![([hole.clone(), left], Some(80.0)), ([right.clone(), hole], Some(120.0)), ([face, right], Some(80.0))]
            };
            for (picks, want) in cases {
                let kind = made_kind(&app, id, &picks, place(50.0, 350.0), RoundEnd::Centre);
                let Some(want) = want else {
                    assert_eq!(kind, None, "a coped tube's near side");
                    continue;
                };
                let kind = kind.unwrap_or_else(|| panic!("coped {coped}: no kind for {picks:?}"));
                let added = add(&mut app, &view, kind.clone()).unwrap_or_else(|e| panic!("{kind}: {e}"));
                let value = added["value"].as_f64().unwrap_or_else(|| panic!("no value in {added}"));
                assert!((value - want).abs() < 1e-6, "coped {coped}: got {value}, expected {want}: {kind}");
            }
        }
    }

    /// A post of radius 8 at x = 15 on a 60 x 10 block: it overhangs the block, which splits its
    /// lower rim. Its sides at x = 7 and 23 are 7 and 23 from the block's left end at x = 0, and 53
    /// and 37 from its right end at x = 60, whichever is picked first (#33143).
    #[test]
    fn an_overhanging_cylinders_outline_measures_with_an_edge_on_either_side() {
        let mut s = solidcraft_engine_app::session();
        s.execute("solid.box", &json!({"length": 60, "width": 10, "height": 10})).unwrap();
        s.execute("solid.cylinder", &json!({"radius": 8, "height": 30, "base": [15, 5, 10], "operation": "join"})).unwrap();
        s.execute("drawing.create", &json!({})).unwrap();
        let base = json!({"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": [200, 150]});
        let view = s.execute("drawing.view.base", &base).unwrap()["view"].clone();
        let mut app = SolveApp::new(s, crate::Services::default());
        let (sheet, id) = (app.session.doc.drawings[0].sheets[0].id, app.session.doc.drawings[0].views[0].id);
        // At 1:1 the part's box (x 0..60, z 0..40) is centred on (200, 150).
        let place = |x: f64, z: f64| Vec2::new(200.0 + x - 30.0, 150.0 + z - 20.0);
        let mut picked = |x: f64, z: f64| {
            let (picked_view, picked) = pick(&mut app, sheet, place(x, z), 0.5, true).unwrap().unwrap_or_else(|| panic!("nothing at {x}, {z}"));
            with_outline(&app, picked_view, picked)
        };
        let (near, far, left, right) = (picked(7.0, 25.0), picked(23.0, 25.0), picked(0.0, 5.0), picked(60.0, 5.0));
        assert!(near.is_outline() && far.is_outline() && !left.is_outline() && !right.is_outline());
        for (side, edge, want) in [(&near, &left, 7.0), (&far, &left, 23.0), (&near, &right, 53.0), (&far, &right, 37.0)] {
            for picks in [[side.clone(), edge.clone()], [edge.clone(), side.clone()]] {
                let kind = made_kind(&app, id, &picks, place(30.0, 60.0), RoundEnd::Centre);
                let kind = kind.unwrap_or_else(|| panic!("no kind for {want}: {picks:?}"));
                let added = add(&mut app, &view, kind.clone()).unwrap_or_else(|e| panic!("{kind}: {e}"));
                let value = added["value"].as_f64().unwrap_or_else(|| panic!("no value in {added}"));
                assert!((value - want).abs() < 1e-6, "got {value}, expected {want}: {kind}");
            }
        }
    }

    /// One outline line with the pointer beside it gives its own length (#23177): in the Sample
    /// Plate's front view, the boss's side line its 14 mm height (from the plate's top at z = 8 to
    /// its own at z = 22), a rounded corner's line the plate's 8 mm thickness. Past the line's end
    /// they stay as they were: the boss's Ø, and nothing for the corner until a second line.
    #[test]
    fn one_outline_beside_it_gives_its_length() {
        let mut s = solidcraft_engine_app::session();
        s.run_script(&solidcraft_engine::sample::script()).unwrap();
        s.execute("drawing.create", &json!({})).unwrap();
        let view = s.execute("drawing.view.base", &json!({"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": [200, 150]})).unwrap()
            ["view"]
            .clone();
        let mut app = SolveApp::new(s, crate::Services::default());
        let sheet = app.session.doc.drawings[0].sheets[0].id;
        // As in `outlines_of_rounded_corners_are_dimensioned_between`: the plate's left end at
        // x = 160 from y = 139 to 147, the boss's left side at x = 188 from y = 147 to 161.
        let mut picked = |at: Vec2| {
            let (picked_view, picked) = pick(&mut app, sheet, at, 1.0, true).unwrap().unwrap_or_else(|| panic!("nothing at {at:?}"));
            with_outline(&app, picked_view, picked)
        };
        let (corner, boss) = (picked(Vec2::new(160.0, 143.0)), picked(Vec2::new(188.0, 155.0)));
        for (one, beside, want) in [(&corner, Vec2::new(150.0, 143.0), 8.0), (&boss, Vec2::new(178.0, 154.0), 14.0)] {
            let kind = kind_for(&app, 0, std::slice::from_ref(one), beside).unwrap_or_else(|| panic!("no kind beside {one:?}"));
            assert!(kind.get("linear").is_some(), "a length: {kind}");
            let added = add(&mut app, &view, kind.clone()).unwrap_or_else(|e| panic!("{kind}: {e}"));
            let value = added["value"].as_f64().unwrap_or_else(|| panic!("no value in {added}"));
            assert!((value - want).abs() < 1e-6, "got {value}, expected {want}: {kind}");
        }
        assert_eq!(kind_for(&app, 0, std::slice::from_ref(&corner), Vec2::new(150.0, 120.0)), None, "past its end, a corner alone measures nothing");
        let past = kind_for(&app, 0, std::slice::from_ref(&boss), Vec2::new(178.0, 175.0)).unwrap_or_else(|| panic!("no kind past the boss's end"));
        assert!(past.get("cylinder").is_some(), "past its end, the boss's Ø: {past}");
        // A lone corner's line waits for a second line only where it shows no length.
        let draft = Draft {
            sheet,
            revision: 0,
            view: 0,
            picks: vec![corner],
            overall: false,
            slot_centres: false,
            round_end: RoundEnd::Centre,
            pull: Pull::default(),
            preview: None,
            snap: None,
        };
        assert!(draft.waits_for_second());
        let beside = Preview { at: Vec2::new(150.0, 143.0), marks: None, refused: None };
        assert!(!Draft { preview: Some(beside), ..draft }.waits_for_second(), "beside it, its length shows");
    }

    /// The distance between two outlines is read square to them in a turned view too: the sheet
    /// shows the lines turned, while the engine measures on the view as it is before its turn.
    #[test]
    fn outlines_in_a_turned_view_read_the_same_distance() {
        let mut s = solidcraft_engine_app::session();
        s.run_script(&solidcraft_engine::sample::script()).unwrap();
        s.execute("drawing.create", &json!({})).unwrap();
        let view = s.execute("drawing.view.base", &json!({"sheet": "Sheet 1", "view": "front", "scale": "1:1", "position_mm": [200, 150]})).unwrap()
            ["view"]
            .clone();
        let mut app = SolveApp::new(s, crate::Services::default());
        let sheet = app.session.doc.drawings[0].sheets[0].id;
        for turn in [30.0_f64, 90.0, 180.0, 270.0] {
            app.session.execute("drawing.view.edit", &json!({"view": view, "set": {"rotation": turn}})).unwrap();
            // Where the turned view draws the part's point (x, z) on the sheet.
            let d = &app.session.doc.drawings[0];
            let (id, centre) = (d.views[0].id, d.view_centre(d.views[0].id).unwrap());
            let on = solidcraft_engine::drawing_view::on_sheet(&app.session, d, id, "test").unwrap();
            let frame = solidcraft_engine::drawing_view::view_frame(&d.resolve_view(id).unwrap(), &on.extents, centre, "test").unwrap();
            let mut picked = |x: f64, z: f64| {
                let at = frame.to_paper(Vec3::new(x, 25.0, z));
                let (picked_view, picked) = pick(&mut app, sheet, at, 1.0, true).unwrap().unwrap_or_else(|| panic!("{turn}: nothing at {at:?}"));
                with_outline(&app, picked_view, picked)
            };
            let (left, right, boss) = (picked(0.0, 4.0), picked(80.0, 4.0), picked(28.0, 16.0));
            for (picks, want) in [([left.clone(), right], 80.0), ([left, boss], 28.0)] {
                let kind = kind_for(&app, 0, &picks, Vec2::new(200.0, 120.0)).unwrap_or_else(|| panic!("{turn}: no kind for {picks:?}"));
                let added = add(&mut app, &view, kind.clone()).unwrap_or_else(|e| panic!("{turn}: {kind}: {e}"));
                let value = added["value"].as_f64().unwrap_or_else(|| panic!("{turn}: no value in {added}"));
                assert!((value - want).abs() < 1e-6, "{turn}: got {value}, expected {want}: {kind}");
            }
        }
    }

    /// A stroke of short lines along a circle, as a spline edge is drawn (#25975), is round about
    /// the centre the kernel finds for it (`planar::lines_on_circle`, whose own tests cover the
    /// fit): a quarter, and a whole circle, whose last end is its first. One along an ellipse is
    /// not. The pieces of one line are still straight, from end to end.
    #[test]
    fn a_stroke_of_short_lines_on_one_circle_is_round() {
        use std::f64::consts::{FRAC_PI_2, PI, TAU};
        let centre = Vec2::new(127.0, 183.0);
        let lines = |ry: f64, from: f64, to: f64, n: usize| -> Vec<Seg2> {
            let at = |i: usize| {
                let t = from + (to - from) * i as f64 / n as f64;
                centre + Vec2::new(2.0 * t.det_cos(), ry * t.det_sin())
            };
            (0..n).map(|i| Seg2::Line { a: at(i), b: at(i + 1) }).collect()
        };
        let whole = lines(2.0, 0.0, TAU, 64);
        let (Some(Seg2::Line { a: first, .. }), Some(Seg2::Line { b: last, .. })) = (whole.first(), whole.last()) else { panic!("{whole:?}") };
        assert_eq!(first, last, "the whole circle closes");
        for path in [lines(2.0, FRAC_PI_2, PI, 1000), whole] {
            let shape = shape_of(&path);
            assert!(matches!(shape, Shape::Round(c) if c.dist(centre) < 1e-6), "{shape:?}");
        }
        assert_eq!(shape_of(&lines(1.9, FRAC_PI_2, PI, 1000)), Shape::Other);
        let piece = |a: (f64, f64), b: (f64, f64)| Seg2::Line { a: Vec2::new(a.0, a.1), b: Vec2::new(b.0, b.1) };
        let pieces = [piece((0.0, 0.0), (2.0, 0.0)), piece((5.0, 0.0), (10.0, 0.0))];
        assert_eq!(shape_of(&pieces), Shape::Straight([Vec2::ZERO, Vec2::new(10.0, 0.0)]));
    }

    /// A stroke the engine reads as round has its centre on paper from its start, a point in its
    /// middle and its end, however the view drew it (#26625): a quarter circle of radius 3 about
    /// (123, 192) drawn as 7 short lines, as 8, and as one cubic (whose middle keeps to the circle
    /// within 0.0008). One straight piece has none.
    #[test]
    fn a_strokes_centre_is_the_circles_through_its_start_middle_and_end() {
        use std::f64::consts::{FRAC_PI_2, PI};
        let centre = Vec2::new(123.0, 192.0);
        let at = |angle: f64| centre + Vec2::new(3.0 * angle.det_cos(), 3.0 * angle.det_sin());
        let lines = |n: usize| -> Vec<Seg2> {
            let angle = |i: usize| FRAC_PI_2 + FRAC_PI_2 * i as f64 / n as f64;
            (0..n).map(|i| Seg2::Line { a: at(angle(i)), b: at(angle(i + 1)) }).collect()
        };
        for n in [7, 8] {
            let found = stroke_centre(&lines(n));
            assert!(found.is_some_and(|c| c.dist(centre) < 1e-9), "{n} lines: {found:?}");
        }
        let k = 3.0 * 0.552_284_749_8;
        let (p0, p3) = (at(FRAC_PI_2), at(PI));
        let cubic = [Seg2::Cubic { p0, p1: p0 + Vec2::new(-k, 0.0), p2: p3 + Vec2::new(0.0, k), p3 }];
        let found = stroke_centre(&cubic);
        assert!(found.is_some_and(|c| c.dist(centre) < 0.01), "one cubic: {found:?}");
        assert_eq!(stroke_centre(&[Seg2::Line { a: Vec2::ZERO, b: Vec2::new(10.0, 0.0) }]), None);
    }
}
