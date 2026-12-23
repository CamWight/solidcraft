//! The Leader Note tool (#36965): a note whose leader ends on what is picked first.
//!
//! The first click picks an edge, with the drawing tools' shared pick ([`edge_pick::pick`]), or a centre
//! annotation over it, as the Dimension tool picks one ([`dimension::centre_at`]); what it would take is
//! shaded before the click. An edge's leader ends where the edge was clicked. The next click places the
//! text; with no text typed yet it keeps the place and gives the text box the keyboard, and the note is
//! added by OK, Finish or a click on the sheet once there is some. The text, its panel, its preview and
//! `drawing.note.add` are the Note tool's ([`super::note`]). Esc goes back one step at a time: the place,
//! the pick, then the tool.
use cad_values::{Seg2, Vec2};
use serde_json::{Value, json};
use solidcraft_engine::{
    doc::ids,
    drawing_scene::{CentreHit, CentreObject},
};

use super::edge_pick::{self, Of, Shape};
use super::{dimension, note};
use crate::{SolveApp, drawing_sheet_page::OnScreen};

/// What the leader ends on and the place kept for the text, on one sheet as of one revision of the
/// design: a moved view or an undo drops them, and the text typed stays.
pub(super) struct Draft {
    sheet: u64,
    revision: u64,
    view: u64,
    /// `drawing.note.add`'s anchor for the pick.
    anchor: Value,
    /// How far along the edge it was clicked; none for a centre, or where that can't be told, which
    /// ends the leader on the edge's middle.
    along: Option<f64>,
    shape: Shape,
    stroke: Vec<Seg2>,
    /// The point of the sheet clicked for the text before there was any.
    place: Option<Vec2>,
}

impl Draft {
    /// What the note belongs to, its place measured from its view's centre so it moves with the view.
    fn target(&self, app: &SolveApp) -> Option<note::Target> {
        let from = app.session.drawing("drawing.inspect").ok()?.view_centre(self.view).ok()?;
        Some(note::Target { anchor: self.anchor.clone(), along: self.along, from })
    }
}

/// Whether a place is kept for the text.
pub(crate) fn has_place(app: &SolveApp) -> bool {
    app.drawing_workspace.leader.as_ref().is_some_and(|draft| draft.place.is_some())
}

/// Whether nothing is missing: the pick, the text and its place.
pub(super) fn is_complete(app: &SolveApp) -> bool {
    has_place(app) && note::can_place(app)
}

/// Goes back one step and keeps the tool, as Esc does: drops the text's place, else the pick. Whether
/// there was one.
pub(super) fn clear_picks(app: &mut SolveApp) -> bool {
    let Some(draft) = app.drawing_workspace.leader.as_mut() else { return false };
    if draft.place.take().is_none() {
        app.drawing_workspace.leader = None;
    }
    true
}

/// What to do next, for the panel.
pub(super) fn step(app: &SolveApp) -> &'static str {
    match &app.drawing_workspace.leader {
        None => tr!("ui.drawing_leader_note.pick"),
        Some(draft) if draft.place.is_none() => tr!("ui.drawing_note.place"),
        Some(_) => tr!("ui.drawing_leader_note.write"),
    }
}

/// The draft, taken from the app, when it is of `sheet` as the design is now.
fn take(app: &mut SolveApp, sheet: u64) -> Option<Draft> {
    let revision = app.session.revision;
    app.drawing_workspace.leader.take().filter(|draft| draft.sheet == sheet && draft.revision == revision)
}

/// OK in the panel, or Finish: adds the note at the place kept. Whether it was added; refused, the
/// status line says why and the tool keeps its picks.
pub(super) fn finish(app: &mut SolveApp) -> bool {
    let Some(sheet) = crate::drawing_sheet_page::active_sheet(app) else { return false };
    let Some(draft) = take(app, sheet) else { return false };
    let added = draft.place.zip(draft.target(app)).is_some_and(|(place, target)| note::add(app, place, &target));
    if !added {
        app.drawing_workspace.leader = Some(draft);
    }
    added
}

/// The tool on sheet `sheet`, the pointer at `hover` if it is over the canvas: picks within `band`
/// millimetres, then places the text.
pub(crate) fn on_sheet(app: &mut SolveApp, painter: &egui::Painter, at: OnScreen, sheet: u64, hover: Option<Vec2>, band: f64, clicked: bool) {
    let Some(mut draft) = take(app, sheet) else {
        let Some(point) = hover else { return };
        if clicked {
            app.drawing_workspace.leader = pick(app, sheet, point, band);
            painter.ctx().request_repaint();
        } else {
            shade(app, painter, at, sheet, point, band);
        }
        return;
    };
    let target = draft.target(app);
    if clicked && let Some(point) = hover {
        if !note::can_place(app) {
            draft.place = Some(point);
            note::focus_text(app);
            painter.ctx().request_repaint();
        } else if let Some(target) = &target
            && note::add(app, draft.place.unwrap_or(point), target)
        {
            return;
        }
    }
    edge_pick::paint_pick(painter, at, draft.shape, &draft.stroke);
    if let Some((place, target)) = draft.place.or(hover).zip(target) {
        note::preview(app, painter, at, place, &target);
    }
    app.drawing_workspace.leader = Some(draft);
}

/// Whether a leader can end on `hit`: any centre annotation but a pitch circle's radius to a hole.
fn takes_leader(hit: &CentreHit) -> bool {
    !matches!(hit.object, CentreObject::Radius(..))
}

/// What a click at `point` picks. What a leader can't end on says so on the status line.
fn pick(app: &mut SolveApp, sheet: u64, point: Vec2, band: f64) -> Option<Draft> {
    let line = match edge_pick::pick(app, sheet, point, band, true) {
        Ok(line) => line,
        Err(error) => {
            app.set_status(error, true);
            return None;
        }
    };
    let stroke = line.as_ref().map(|(_, edge)| edge.stroke.as_slice());
    let centre = dimension::centre_at(app, sheet, point, band, stroke).filter(takes_leader);
    // Nothing is shaded once the pick is made.
    app.drawing_workspace.centre_hover = None;
    app.drawing_workspace.edge_hover = None;
    let revision = app.session.revision;
    if let Some(hit) = centre
        && let Some(anchor) = centre_anchor(app, &hit)
    {
        return Some(Draft { sheet, revision, view: hit.view, anchor, along: None, shape: Shape::Other, stroke: hit.path, place: None });
    }
    let Some((view, edge)) = line else {
        app.set_status(tr!("ui.drawing_leader_note.pick").to_owned(), false);
        return None;
    };
    let Of::Edge(index) = edge.of else {
        app.set_status(tr!("ui.drawing_leader_note.outline").to_owned(), true);
        return None;
    };
    let along = solidcraft_engine::cmd::drawing_along_edge(&app.session, view, &edge.body, index, &edge.path, point);
    let anchor = json!({"edge": {"view": ids::encode(view), "edge": edge.edge()}});
    Some(Draft { sheet, revision, view, anchor, along, shape: edge.shape, stroke: edge.stroke, place: None })
}

/// The anchor for centre annotation `hit`: by id, or for an automatic mark, which has none, the centre
/// of its rim as a point of the model.
fn centre_anchor(app: &SolveApp, hit: &CentreHit) -> Option<Value> {
    let view = ids::encode(hit.view);
    let end = dimension::centre_end(app, hit)?;
    Some(match end.get("point") {
        Some(rim) => json!({"corner": {"view": view, "corner": rim}}),
        None => json!({"centre": {"view": view, "centre": end}}),
    })
}

/// Shades what a click at `point` would pick.
fn shade(app: &mut SolveApp, painter: &egui::Painter, at: OnScreen, sheet: u64, point: Vec2, band: f64) {
    let line = edge_pick::hovered(app, at, sheet, point, band, true);
    let stroke = line.as_ref().map(|(_, edge)| edge.stroke.as_slice());
    if let Some(hit) = dimension::hovered_centre(app, at, sheet, point, band, stroke).filter(takes_leader) {
        edge_pick::paint_pick(painter, at, Shape::Other, &hit.path);
    } else if let Some((_, edge)) = line.filter(|(_, edge)| !edge.is_outline()) {
        edge_pick::paint_pick(painter, at, edge.shape, &edge.stroke);
    }
}

/// Whether what the leader ends on is picked, for tests.
#[cfg(test)]
pub(crate) fn has_pick(app: &SolveApp) -> bool {
    app.drawing_workspace.leader.is_some()
}

/// The anchor picked, for tests.
#[cfg(test)]
pub(crate) fn anchor(app: &SolveApp) -> Option<Value> {
    app.drawing_workspace.leader.as_ref().map(|draft| draft.anchor.clone())
}
