//! Picking a line in a drawing view, shared by the Drawing tools that pick one (Dimension, Balloon,
//! Center Mark, Center Line) and by the drag of a dimension's end onto one: what is under the pointer ([`pick`]), shaded before the click and looked up once
//! for each place the pointer rests ([`hovered`]), and how the drawing commands name it
//! ([`Picked::edge`]). One tool is in hand at a time, so they share the one hover.
use std::sync::Arc;

use cad_values::{Seg2, Vec2};
use serde_json::{Value, json};
use solidcraft_engine::cmd::{DrawingOutline, drawing_picked_corner};
use solidcraft_engine::{
    doc::{
        ModelState,
        drawing::{
            dimension::{EdgePick, ModelEdge, RoundFace},
            flat_ref::FlatRef,
        },
    },
    drawing_dimension_paper::Turn,
    drawing_scene::{self, Again, KeptLine, LineHit},
    geom::{Seg2Geom, Vec2Geom},
};
use solidcraft_kernel::hlr::Source;
use solidcraft_theme::Tokens;

use crate::{SolveApp, drawing_sheet_page::OnScreen};

/// How far the pointer moves on paper, in screen points, before what is under it is looked up again
/// (and the Dimension tool's preview, or a dragged dimension, laid out again).
pub(crate) const RELAYOUT_PX: f64 = 1.0;

/// What a click would pick where the pointer is, looked up once for each place the pointer rests:
/// it is shaded before the click, as a sketch shades the curve under the pointer.
pub(super) struct Hover {
    sheet: u64,
    revision: u64,
    /// The sheet as drawn when it was picked ([`drawing_scene::drawn_serial`]): a view drawn again
    /// since, as Update draws a held drawing's, may show other lines there.
    drawn: u64,
    at: Vec2,
    from: Among,
    prefer_hidden: bool,
    /// The band it was picked in, on paper: a zoom about a resting pointer changes it.
    band: f64,
    hit: Option<(u64, Picked)>,
    /// Tab asked for the line itself, not the corner at its end ([`toggle_corner`]), until the pointer
    /// moves on.
    line_first: bool,
}

impl Hover {
    /// Whether a line is under the pointer, for the Dimension tool's Tab ([super::dimension::cycle_pick]).
    pub(super) fn has_line(&self) -> bool {
        self.hit.is_some()
    }

    /// The corner under the pointer at the end of the line there ([`end_under`]). None on a section's last
    /// cut, where a click takes the line ([`pick_on_last_cut`]).
    fn corner(&self) -> Option<Vec2> {
        let (_, picked) = self.hit.as_ref()?;
        (matches!(picked.of, Of::Edge(_)) && self.from != Among::LastCut).then(|| end_under(picked.shape, self.at, self.band)).flatten()
    }
}

/// The end of a straight line `at` is on, within `band`: a click there takes the corner, not the line. The
/// two ends never take more than a third of the line each, so a short line can still be picked by its
/// middle. None for any other shape and for a line of no length.
pub(super) fn end_under(shape: Shape, at: Vec2, band: f64) -> Option<Vec2> {
    let Shape::Straight([a, b]) = shape else { return None };
    let len = a.dist(b);
    let end = if at.dist(a) <= at.dist(b) { a } else { b };
    (len > 0.0 && at.dist(end) <= band.min(len / 3.0)).then_some(end)
}

/// The corner a click would take instead of the line shaded under the pointer, for the Dimension tool to
/// light: read off the line drawn, with nothing asked of the model until the click ([`take_corner`]).
pub(crate) fn hovered_corner(app: &SolveApp) -> Option<Vec2> {
    app.drawing_workspace.edge_hover.as_ref().filter(|hover| !hover.line_first)?.corner()
}

/// Whether the pointer rests on a corner Tab would change for its line, or on a line Tab would change back.
pub(super) fn has_corner(app: &SolveApp) -> bool {
    app.drawing_workspace.edge_hover.as_ref().is_some_and(|hover| hover.corner().is_some())
}

/// Tab over a corner takes its line instead, and Tab again the corner. Whether one is under the pointer.
pub(super) fn toggle_corner(app: &mut SolveApp) -> bool {
    let Some(hover) = app.drawing_workspace.edge_hover.as_mut().filter(|hover| hover.corner().is_some()) else { return false };
    hover.line_first = !hover.line_first;
    true
}

/// The corner a click at `point` takes at the end of `line`, a line of `view` ([`end_under`]), named by the
/// edges that meet there ([`drawing_picked_corner`]); none for the line itself: away from its ends, or where
/// Tab asked for it. A line also ends where another part hides the rest of it, or where a section cuts it,
/// with no corner of the part there: the line is taken, and the status bar says so.
pub(super) fn take_corner(app: &mut SolveApp, view: u64, line: &Picked, point: Vec2, band: f64) -> Option<Picked> {
    /// A corner and the end of the line drawn to it differ by rounding alone.
    const SAME_PLACE_MM: f64 = 0.01;
    let Of::Edge(edge) = line.of else { return None };
    if app.drawing_workspace.edge_hover.as_ref().is_some_and(|hover| hover.line_first && hover.at.dist(point) <= band) {
        return None;
    }
    let end = end_under(line.shape, point, band)?;
    match drawing_picked_corner(&app.session, view, &line.body, edge, &line.path, point) {
        Ok((corner, at)) if at.dist(end) <= SAME_PLACE_MM => {
            Some(Picked { of: Of::Point(corner), shape: Shape::Point(at), stroke: Vec::new(), ..line.clone() })
        }
        _ => {
            app.set_status(tr!("ui.drawing_dimension_tool.corner_unnamed"), false);
            None
        }
    }
}

/// What a hover looks among, for the click that would follow.
#[derive(Clone, Copy, PartialEq)]
enum Among {
    /// The views' lines ([`pick`]).
    Lines,
    /// And the places of a flat pattern view's flat ([`pick_with_flat`]).
    WithFlat,
    /// Those, with the last cut of a section being cut again ([`pick_on_last_cut`]).
    LastCut,
}

/// A line picked on a view: what drew it, how the drawing commands name that, and its shape on
/// paper.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Picked {
    pub(crate) body: String,
    pub(super) of: Of,
    pub(crate) path: Vec<u64>,
    pub(crate) shape: Shape,
    /// Its stroke on paper, as the view drew it when it was picked: the draft ends with the
    /// revision, so it never outlives a moved view, and a [`LastPick`] knows how its view was drawn.
    pub(crate) stroke: Vec<Seg2>,
    /// How far its view is turned on the sheet, which `shape` and `stroke` are drawn with.
    pub(super) turn: Turn,
    /// For an outline, the cylinder its face lies on as the view shows it and which of its
    /// silhouettes the stroke is, read once at the click ([`with_outline`]); none for an edge, a
    /// hover, or a face on no cylinder.
    pub(super) outline: Option<DrawingOutline>,
    /// For an outline, the surface its face lies on, read off the face of the model its view draws
    /// once at the click ([`with_outline`]): what one outline measures (the Dimension tool's
    /// `outline_kind`). An outline whose face is on another surface (a torus) is not picked. None for
    /// an edge, a hover, or a face that couldn't be read, which goes on as a cylinder's so the engine
    /// says why.
    pub(super) round: Option<RoundFace>,
    /// For an outline, its face's two round edges by their index among the body's edges (a whole
    /// cylinder's rims, a rounded corner's end arcs), read once at the click ([`with_outline`]):
    /// the outline's own length runs between their centres. None for an edge, a hover, or a face
    /// without exactly two.
    pub(super) ends: Option<[usize; 2]>,
}

/// What drew a picked line: an edge of the body, or the outline (silhouette) of its curved face, by
/// their index among the body's edges or faces. A cylinder seen side on shows two outline lines. On
/// a flat pattern view, for the Dimension tool only, a place of the body's flat: a straight edge, a
/// bend line or a round cut-out (#19754). Or a point: a corner at a line's end ([`take_corner`]) or the
/// crossing of two lines ([`super::crossing`]), as `drawing.dimension.add` takes a corner.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Of {
    Edge(usize),
    Outline(usize),
    Flat(FlatRef),
    Point(Value),
}

impl From<Source> for Of {
    fn from(source: Source) -> Of {
        match source {
            Source::Edge { edge, .. } => Of::Edge(edge),
            Source::Silhouette { face } => Of::Outline(face),
        }
    }
}

/// What a picked edge is on paper, read from the stroke the view draws for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Shape {
    /// A line from one end to the other.
    Straight([Vec2; 2]),
    /// A circle or an arc about its centre: drawn as arcs, or as short lines that all lie on one
    /// circle.
    Round(Vec2),
    /// Neither: a spline, or an ellipse a tilted circle makes.
    Other,
    /// A corner, or the crossing of two lines, not a line at all; the stroke is the thin lines to it.
    Point(Vec2),
}

/// What a stroke drawn on paper is: one line (its pieces on one line, as hidden-line removal
/// splits it), a circle or an arc, or something else.
///
/// An edge the kernel holds as a spline is drawn as short lines even where it lies on a circle on
/// paper, such as where two fillets meet, seen along one fillet's axis (#25975). It is round here
/// too when the kernel finds the ends of its lines on one circle, to a millionth of one more than
/// the stroke's span, and none of the lines longer than the radius (`planar::lines_on_circle`): a few lines
/// meeting at corners are no arc. The engine measures its radius when it bounds a cylinder the
/// view looks along (`cylinder_edge_projection`) or keeps to the circle its ends and end
/// directions give (`end_tangent_circle_projection`), and says why not otherwise. A stroke that
/// keeps to a circle only more loosely, such as a variable fillet's end (#26625), is no circle
/// here: a click on it asks the engine (the Dimension tool's `measured_round`).
pub(crate) fn shape_of(path: &[Seg2]) -> Shape {
    let mut ends: Vec<Vec2> = Vec::new();
    let mut centre = None;
    for seg in path {
        match *seg {
            Seg2::Line { a, b } => ends.extend([a, b]),
            Seg2::Arc { center, .. } => centre = Some(center),
            _ => return Shape::Other,
        }
    }
    if let Some(centre) = centre {
        return if ends.is_empty() { Shape::Round(centre) } else { Shape::Other };
    }
    let (Some(first), Some(last)) = (ends.first().copied(), ends.last().copied()) else { return Shape::Other };
    let len = first.dist(last);
    let straight = (last - first).normalized().filter(|dir| ends.iter().all(|p| (*p - first).cross(*dir).abs() <= 1e-6 * len.max(1.0)));
    let Some(dir) = straight else {
        let lines: Vec<[[f64; 2]; 2]> = ends.as_chunks::<2>().0.iter().map(|[a, b]| [(*a).into(), (*b).into()]).collect();
        return solidcraft_kernel::planar::lines_on_circle(&lines, 1e-6).map_or(Shape::Other, |(centre, _)| Shape::Round(centre.into()));
    };
    let along = |p: &Vec2| (*p - first).dot(dir);
    let lo = ends.iter().copied().min_by(|p, q| along(p).total_cmp(&along(q))).unwrap_or(first);
    let hi = ends.iter().copied().max_by(|p, q| along(p).total_cmp(&along(q))).unwrap_or(last);
    Shape::Straight([lo, hi])
}

impl Picked {
    pub(crate) fn index(&self) -> usize {
        match self.of {
            Of::Edge(index) | Of::Outline(index) => index,
            // A flat's place is named by where it lies ([`Picked::flat_place`]), never by an index.
            // A point by its corner ([`Picked::point`]).
            Of::Flat(_) | Of::Point(_) => usize::MAX,
        }
    }

    /// The edge, or the outline's face: both are named by the body, the index and the path.
    pub(crate) fn edge(&self) -> Value {
        json!({"body": self.body, "index": self.index(), "path": self.path})
    }

    /// The edge by the name a view's sketch gives it in a snap or a reference.
    pub(super) fn name(&self) -> String {
        solidcraft_engine::cmd::view_edge_name(&self.body, self.index(), &self.path)
    }

    pub(super) fn centre(&self) -> Value {
        self.centre_of(self.index())
    }

    /// The centre of edge `edge` of this pick's body, placed as this pick is.
    pub(super) fn centre_of(&self, edge: usize) -> Value {
        json!({"centre": {"body": self.body, "index": edge}, "path": self.path})
    }

    /// The point it is, as `drawing.dimension.add` takes a corner: a corner or a crossing itself, or a
    /// round edge's centre. None for a line, and for a curve round only as the view sees it.
    pub(super) fn point(&self, app: &SolveApp) -> Option<Value> {
        match (&self.of, self.shape) {
            (Of::Point(corner), _) => Some(corner.clone()),
            (_, Shape::Round(_)) => self.has_centre(app).then(|| self.centre()),
            _ => None,
        }
    }

    /// Whether the engine finds this edge's centre: it is a circle or an arc in the model. A curve
    /// round only as the view sees it, such as where two fillets meet (#25975), has a radius the
    /// engine measures but no centre to measure from.
    pub(super) fn has_centre(&self, app: &SolveApp) -> bool {
        let pick = EdgePick::Index { body: self.body.clone(), index: self.index() };
        app.session.doc.edge_is_round(&app.session.model, &pick, &self.path)
    }

    /// The edge as a drawing's record names it, found on the model now: `None` when it isn't found
    /// as one edge.
    pub(super) fn reference(&self, app: &SolveApp) -> Option<ModelEdge> {
        let pick = EdgePick::Index { body: self.body.clone(), index: self.index() };
        app.session.doc.edge_reference(&app.session.model, &pick, &self.path).ok()
    }

    /// Its shape on the view's own axes, before the view's turn on the sheet: what
    /// `drawing.dimension.add` reads a dimension's direction on (#27445). [`Picked::shape`] is for
    /// painting on the sheet.
    pub(super) fn on_view(&self) -> Shape {
        match self.shape {
            Shape::Straight(ends) => Shape::Straight(ends.map(|p| self.turn.back(p))),
            Shape::Round(centre) => Shape::Round(self.turn.back(centre)),
            Shape::Point(at) => Shape::Point(self.turn.back(at)),
            Shape::Other => Shape::Other,
        }
    }

    pub(crate) fn is_outline(&self) -> bool {
        matches!(self.of, Of::Outline(_))
    }

    /// Its place on a flat pattern view's flat, as `drawing.dimension.add`'s flat kinds take one.
    pub(super) fn flat_place(&self) -> Option<Value> {
        let Of::Flat(place) = &self.of else { return None };
        Some(json!({ place.kind().name(): place.at() }))
    }

    /// Whether it is the outline of only part of a cylinder in its view, such as a fillet's
    /// quarter round: one of the cylinder's silhouettes is not on the body, so it has no diameter.
    pub(super) fn is_part_of_cylinder(&self) -> bool {
        self.outline.is_some_and(|outline| !outline.whole())
    }

    /// Whether `other` is this pick again: the same edge, or the same outline line (a cylinder's two
    /// outline lines share their face, so their strokes tell them apart).
    pub(crate) fn same(&self, other: &Picked) -> bool {
        self.body == other.body && self.of == other.of && self.path == other.path && (!self.is_outline() || self.stroke == other.stroke)
    }

    /// One end of a straight edge as a corner: named by the edges of this body that meet there
    /// so a corner shared with another touching body is unambiguous (#25108), falling back to the
    /// start point if no unique edge set names an end, or to the circle's centre when the edge is
    /// a round edge seen edge-on (#25581).
    pub(super) fn end(&self, app: &SolveApp) -> Option<Value> {
        let pick = EdgePick::Index { body: self.body.clone(), index: self.index() };
        if let Ok(edges) = app.session.doc.edge_corner_edges(&app.session.model, &pick, &self.path) {
            let edges: Vec<Value> = edges.into_iter().map(|index| json!({"body": self.body, "index": index})).collect();
            return Some(json!({"edges": edges, "path": self.path}));
        }
        if let Ok([start, _]) = app.session.doc.edge_line(&app.session.model, &pick, &self.path) {
            return Some(json!({"point": [start.x, start.y, start.z], "path": self.path}));
        }
        app.session.doc.edge_is_round(&app.session.model, &pick, &self.path).then(|| self.centre())
    }
}

/// The line under `point`, picked: on a drawn view, an edge of a body or the outline of its curved face.
/// A click (`draw`) draws the sheet's views out of date first, so it picks what the model is now;
/// a hover reads the sheet as it shows, so moving the pointer never draws a view on the window's
/// thread.
pub(super) fn pick(app: &mut SolveApp, sheet: u64, point: Vec2, band: f64, draw: bool) -> Result<Option<(u64, Picked)>, String> {
    pick_line(app, sheet, point, band, draw, false)
}

fn pick_line(app: &mut SolveApp, sheet: u64, point: Vec2, band: f64, draw: bool, prefer_hidden: bool) -> Result<Option<(u64, Picked)>, String> {
    let line = if prefer_hidden {
        drawing_scene::line_preferring_hidden(&mut app.session, sheet, point, band, draw)
    } else if draw {
        drawing_scene::line_at(&mut app.session, sheet, point, band)
    } else {
        drawing_scene::line_shown_at(&mut app.session, sheet, point, band)
    };
    let hit = line.map_err(|error| error.to_string())?;
    Ok(hit.map(|hit| (hit.view, of_line(hit))))
}

/// The pick `hit` is.
fn of_line(hit: LineHit) -> Picked {
    Picked {
        body: hit.body.body,
        of: hit.source.into(),
        path: hit.body.path,
        shape: shape_of(&hit.path),
        stroke: hit.path,
        turn: hit.turn,
        outline: None,
        round: None,
        ends: None,
    }
}

/// A pick made while a section of the sheet is cut again, as the sheet showed it then, and what
/// finds it once the cut is drawn ([`pick_again`]).
pub(super) struct LastPick {
    pub(super) picked: Picked,
    kept: Kept,
}

enum Kept {
    Line(Box<KeptLine>),
    /// A flat's place is named by where it lies: on another model that may be another place.
    Flat(Arc<ModelState>),
}

/// The line a click at `point` takes while a section of the sheet is cut again
/// ([`drawing_scene::recutting`]), of its last cut too; nothing is drawn. Refused when the part no
/// longer has what the line was.
pub(super) fn pick_on_last_cut(app: &mut SolveApp, sheet: u64, point: Vec2, band: f64) -> Result<Option<(u64, LastPick)>, String> {
    let Some(hit) = line_on_last_cut(app, sheet, point, band)? else {
        let Some((view, picked)) = flat_pick(app, sheet, point, band, false)? else { return Ok(None) };
        let state = app.session.world_state().map_err(|error| error.to_string())?;
        return Ok(Some((view, LastPick { picked, kept: Kept::Flat(state) })));
    };
    let line = drawing_scene::keep_line(&app.session, hit.clone()).map_err(|error| error.to_string())?;
    let line = line.ok_or_else(|| tr!("ui.drawing_dimension_tool.line_gone").to_owned())?;
    Ok(Some((hit.view, LastPick { picked: of_line(hit), kept: Kept::Line(Box::new(line)) })))
}

fn line_on_last_cut(app: &mut SolveApp, sheet: u64, point: Vec2, band: f64) -> Result<Option<LineHit>, String> {
    let prefer_hidden = app.drawing_workspace.prefer_hidden_dimension;
    drawing_scene::line_on_last_cut(&mut app.session, sheet, point, band, prefer_hidden).map_err(|error| error.to_string())
}

/// `pick` as its view draws that edge, face or place now, or why it can't be told.
pub(super) fn pick_again(app: &SolveApp, pick: &LastPick) -> Result<Picked, String> {
    let line = match &pick.kept {
        Kept::Line(line) => line,
        Kept::Flat(state) => {
            let same = app.session.world_state().is_ok_and(|now| Arc::ptr_eq(state, &now));
            return if same { Ok(pick.picked.clone()) } else { Err(tr!("ui.drawing_dimension_tool.line_gone").to_owned()) };
        }
    };
    let refused = match drawing_scene::line_again(&app.session, line).map_err(|error| error.to_string())? {
        Again::Line(hit) => return Ok(of_line(hit)),
        Again::Gone => tr!("ui.drawing_dimension_tool.line_gone"),
        Again::Turned => tr!("ui.drawing_dimension_tool.looks_another_way"),
        Again::NotDrawn => tr!("ui.drawing_dimension_tool.not_cut"),
    };
    Err(refused.to_owned())
}

/// [`pick`], and on a flat pattern view, which draws no model lines, a place of its body's flat
/// (#19754): what the Dimension tool picks. The other tools never pick a flat's place.
pub(super) fn pick_with_flat(app: &mut SolveApp, sheet: u64, point: Vec2, band: f64, draw: bool) -> Result<Option<(u64, Picked)>, String> {
    let prefer_hidden = app.drawing_workspace.prefer_hidden_dimension;
    if let Some(hit) = pick_line(app, sheet, point, band, draw, prefer_hidden)? {
        return Ok(Some(hit));
    }
    flat_pick(app, sheet, point, band, draw)
}

/// The place of a flat pattern view's flat under `point`, picked.
fn flat_pick(app: &mut SolveApp, sheet: u64, point: Vec2, band: f64, draw: bool) -> Result<Option<(u64, Picked)>, String> {
    let flat = drawing_scene::flat_line_at(&mut app.session, sheet, point, band, draw).map_err(|error| error.to_string())?;
    Ok(flat.map(|hit| {
        let picked = Picked {
            body: hit.body,
            of: Of::Flat(hit.place),
            path: Vec::new(),
            shape: shape_of(&hit.path),
            stroke: hit.path,
            turn: hit.turn,
            outline: None,
            round: None,
            ends: None,
        };
        (hit.view, picked)
    }))
}

/// `picked` with its outline read: for an outline, the surface its face lies on ([`Picked::round`])
/// and, on a cylinder, the cylinder as `view` shows it and which of its silhouettes the picked
/// stroke is ([`Picked::outline`]), from a point in the stroke's middle; both on the model the view
/// draws. Read once at the click, since a hover need not know.
pub(super) fn with_outline(app: &SolveApp, view: u64, picked: Picked) -> Picked {
    let Of::Outline(face) = picked.of else { return picked };
    let at = picked.stroke.first().map(|seg| seg.point_at(0.5));
    let read = at.and_then(|at| solidcraft_engine::cmd::drawing_picked_outline(&app.session, view, &picked.body, face, &picked.path, at));
    Picked { outline: read.and_then(|r| r.outline), round: read.map(|r| r.round), ends: read.and_then(|r| r.ends), ..picked }
}

/// Paints a picked edge's stroke, so the picks show.
pub(crate) fn paint_pick(painter: &egui::Painter, at: OnScreen, shape: Shape, path: &[Seg2]) {
    paint_through(painter, at, shape, path, Some);
}

/// [`paint_pick`] for a pick of `view` that waits for its cut, where the view is on the sheet now.
pub(super) fn paint_last_pick(app: &SolveApp, painter: &egui::Painter, at: OnScreen, view: u64, pick: &LastPick) {
    let now = drawing_scene::drawn_as(&app.session, view);
    paint_through(painter, at, pick.picked.shape, &pick.picked.stroke, |p| match (&pick.kept, &now) {
        (Kept::Line(line), Some(now)) => line.drawn.carry(p, now),
        _ => Some(p),
    });
}

/// [`paint_pick`] with each point where `place` puts it; a stroke with a point it doesn't isn't painted.
fn paint_through(painter: &egui::Painter, at: OnScreen, shape: Shape, path: &[Seg2], place: impl Fn(Vec2) -> Option<Vec2>) {
    let accent = Tokens::get().accent;
    let stroke = egui::Stroke::new(if matches!(shape, Shape::Point(_)) { 1.0 } else { 2.5 }, accent);
    if let Shape::Point(point) = shape
        && let Some(point) = place(point)
    {
        painter.circle_filled(at.screen(point), 4.0, accent);
    }
    if let Shape::Straight([a, b]) = shape {
        if let (Some(a), Some(b)) = (place(a), place(b)) {
            painter.line_segment([at.screen(a), at.screen(b)], stroke);
        }
        return;
    }
    for seg in path {
        let line: Option<Vec<egui::Pos2>> = (0..=24).map(|i| Some(at.screen(place(seg.point_at(f64::from(i) / 24.0))?))).collect();
        painter.extend(line.map(|line| egui::Shape::line(line, stroke)));
    }
}

/// The edge a click at `point` would pick, kept while the pointer rests there. None when the tool
/// picks nothing more (`more` false), where a click places what it picked instead.
pub(crate) fn hovered(app: &mut SolveApp, at: OnScreen, sheet: u64, point: Vec2, band: f64, more: bool) -> Option<(u64, Picked)> {
    hovered_in(app, at, sheet, point, band, more, Among::Lines)
}

/// [`hovered`], with a flat pattern view's places too ([`pick_with_flat`]): the Dimension tool's.
pub(super) fn hovered_with_flat(app: &mut SolveApp, at: OnScreen, sheet: u64, point: Vec2, band: f64, more: bool) -> Option<(u64, Picked)> {
    hovered_in(app, at, sheet, point, band, more, Among::WithFlat)
}

/// [`hovered_with_flat`] while a section of the sheet is cut again, for [`pick_on_last_cut`].
pub(super) fn hovered_on_last_cut(app: &mut SolveApp, at: OnScreen, sheet: u64, point: Vec2, band: f64, more: bool) -> Option<(u64, Picked)> {
    hovered_in(app, at, sheet, point, band, more, Among::LastCut)
}

fn hovered_in(app: &mut SolveApp, at: OnScreen, sheet: u64, point: Vec2, band: f64, more: bool, from: Among) -> Option<(u64, Picked)> {
    if !more {
        app.drawing_workspace.edge_hover = None;
        return None;
    }
    let revision = app.session.revision;
    let drawn = drawing_scene::drawn_serial(&app.session);
    let prefer_hidden = from != Among::Lines && app.drawing_workspace.prefer_hidden_dimension;
    let kept = app
        .drawing_workspace
        .edge_hover
        .take()
        // Both are kept only while the sheet is as drawn then: a line while the pointer stays near, a
        // miss while it rests, since a line may be a pixel away. On a last cut a miss is kept near too:
        // every view there is drawn, and is looked in until it is drawn again.
        .filter(|h| {
            h.sheet == sheet
                && h.revision == revision
                && h.drawn == drawn
                && h.band == band
                && h.from == from
                && h.prefer_hidden == prefer_hidden
                && if h.hit.is_some() || from == Among::LastCut { h.at.dist(point) * at_scale(at) <= RELAYOUT_PX } else { h.at == point }
        });
    let looked_up = |app: &mut SolveApp| match from {
        Among::Lines => pick(app, sheet, point, band, false),
        Among::WithFlat => pick_with_flat(app, sheet, point, band, false),
        Among::LastCut => match line_on_last_cut(app, sheet, point, band)? {
            Some(hit) => Ok(Some((hit.view, of_line(hit)))),
            None => flat_pick(app, sheet, point, band, false),
        },
    };
    let hover = kept.unwrap_or_else(|| Hover {
        sheet,
        revision,
        drawn,
        at: point,
        from,
        prefer_hidden,
        band,
        line_first: false,
        hit: looked_up(app).ok().flatten(),
    });
    let hit = hover.hit.clone();
    app.drawing_workspace.edge_hover = Some(hover);
    hit
}

/// Paper points per millimetre on screen.
pub(super) fn at_scale(at: OnScreen) -> f64 {
    at.screen(Vec2::new(1.0, 0.0)).x as f64 - at.screen(Vec2::ZERO).x as f64
}

/// The body whose line is under the pointer, for tests.
#[cfg(test)]
pub(crate) fn hovered_body(app: &SolveApp) -> Option<&str> {
    app.drawing_workspace.edge_hover.as_ref().and_then(|h| h.hit.as_ref().map(|(_, picked)| picked.body.as_str()))
}

/// Where the pointer was when what is under it was last looked up, for tests.
#[cfg(test)]
pub(crate) fn looked_up_at(app: &SolveApp) -> Option<Vec2> {
    app.drawing_workspace.edge_hover.as_ref().map(|h| h.at)
}

/// What is shaded under the pointer, for tests: its shape on paper.
#[cfg(test)]
pub(crate) fn hovered_shape(app: &SolveApp) -> Option<Shape> {
    app.drawing_workspace.edge_hover.as_ref().and_then(|h| h.hit.as_ref().map(|(_, picked)| picked.shape))
}

#[cfg(test)]
mod tests {
    use super::*;

    proptest::proptest! {
        /// Fuzz (#36966): a corner is taken only at the end of a line the pointer is on, within the band,
        /// and never from the line's middle third, for lines short, of no length and huge.
        #[test]
        fn a_corner_is_taken_only_at_a_lines_end(
            (ax, ay) in (-1e4f64..1e4, -1e4f64..1e4),
            (dx, dy) in proptest::prop_oneof![
                proptest::strategy::Just((0.0, 0.0)),
                (-1e-3f64..1e-3, -1e-3f64..1e-3),
                (-1e3f64..1e3, -1e3f64..1e3),
            ],
            along in -0.5f64..1.5,
            off in -5.0f64..5.0,
            band in 0.0f64..20.0,
        ) {
            let (a, run) = (Vec2::new(ax, ay), Vec2::new(dx, dy));
            let b = a + run;
            let at = a + run * along + run.perp().normalized().unwrap_or(Vec2::X) * off;
            match end_under(Shape::Straight([a, b]), at, band) {
                Some(end) => {
                    proptest::prop_assert!((end == a || end == b) && at.dist(end) <= band && a != b);
                    proptest::prop_assert!(!(0.34..=0.66).contains(&along), "taken from the middle, {along} along");
                    proptest::prop_assert!(at.dist(a).min(at.dist(b)) == at.dist(end), "the nearer end");
                }
                None => proptest::prop_assert!(at.dist(a).min(at.dist(b)) > band.min(a.dist(b) / 3.0) || a == b),
            }
            proptest::prop_assert!(end_under(Shape::Round(a), a, band).is_none() && end_under(Shape::Other, a, band).is_none());
        }
    }
}
