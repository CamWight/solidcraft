//! The Section View tool's first steps (#19019): a click on a view picks the parent, then two more
//! draw its cutting line. Placing the section view beside it is [`Placement`]'s section mode.
use egui::Stroke;
use solidcore_record::Vec2;
use solidcraft_engine::doc::drawing::Drawing;
use solidcraft_engine::doc::drawing::cutting_line::{self, ArrowSide, CuttingLine, SectionKind};
use solidcraft_engine::drawing_scene::{self, SheetObject, SheetView};
use solidcraft_engine::drawing_view;
use solidcraft_engine::geom::Vec2Geom;
use solidcraft_engine::geom::cell::Projection;
use solidcraft_engine::geom::drawing_view::{ProjectedSide, ViewFrame};
use solidcraft_engine::geom::paper::ObjectKind;
use solidcraft_theme::Tokens;

use super::{close_panel, placement::Placement};
use crate::{
    SolveApp,
    drawing_sheet_page::OnScreen,
    ui_kit::{self, Button},
};

const COMMAND: &str = "drawing.view.section";

/// A cutting line being drawn on `parent`, as the design was at `revision`.
pub(super) struct Draft {
    revision: u64,
    parent: u64,
    /// How the parent sits on paper: its plane to paper, and back ([`cutting_line::plane_point`]).
    frame: ViewFrame,
    /// The line's first point on the parent's plane, once clicked.
    start: Option<Vec2>,
}

impl Draft {
    /// A line not started yet on `parent`, or why `parent` can't have one.
    pub(super) fn of(app: &SolveApp, parent: u64) -> Result<Draft, String> {
        let drawing = app.session.drawing(COMMAND).map_err(|error| error.to_string())?;
        drawing.can_project_from(parent).map_err(|error| error.to_string())?;
        Ok(Draft { revision: app.session.revision, parent, frame: parent_frame(app, drawing, parent)?, start: None })
    }
}

/// The frame saved view `parent` is drawn through on its sheet: its model's middle on its centre.
pub(super) fn parent_frame(app: &SolveApp, drawing: &Drawing, parent: u64) -> Result<ViewFrame, String> {
    let placed = drawing_view::on_sheet(&app.session, drawing, parent, COMMAND).map_err(|error| error.to_string())?;
    let view = drawing.resolve_view(parent).map_err(|error| error.to_string())?;
    let centre = drawing.view_centre(parent).map_err(|error| error.to_string())?;
    drawing_view::frame(view.basis, view.scale.value, &placed.extents.model, centre, COMMAND).map_err(|error| error.to_string())
}

pub(super) fn panel(app: &mut SolveApp, ui: &mut egui::Ui) {
    let key = match &app.drawing_workspace.section {
        None => "ui.drawing_section_tool.pick_view",
        Some(Draft { start: None, .. }) => "ui.drawing_section_tool.start",
        Some(_) => "ui.drawing_section_tool.end",
    };
    let close = super::inset(ui, |ui| {
        ui_kit::text(ui, solidcraft_ui_text::tr(key), ui_kit::Text::Note(key));
        ui.separator();
        ui_kit::button(ui, solidcraft_ui_text::tr("ui.cancel"), Button::Normal).clicked()
    });
    if close {
        close_panel(app);
    }
}

/// The tool on the sheet until its line is drawn. A line from before an undo, or on a view this
/// sheet no longer shows, is dropped, and the next click picks a parent again.
pub(crate) fn on_sheet(app: &mut SolveApp, painter: &egui::Painter, at: OnScreen, scene: &SheetView, point: Option<Vec2>, clicked: bool) {
    if app.drawing_workspace.placement.is_some() {
        return;
    }
    let shown = |id: u64| scene.objects.iter().any(|object| object.object == id && object.kind == ObjectKind::View);
    let revision = app.session.revision;
    let draft = app.drawing_workspace.section.take().filter(|draft| draft.revision == revision && shown(draft.parent));
    let Some(point) = point else {
        app.drawing_workspace.section = draft;
        return;
    };
    app.drawing_workspace.section = match draft {
        Some(draft) => draw(app, painter, at, scene, draft, point, clicked),
        None if clicked => pick(app, scene, point),
        None => None,
    };
}

/// The parent under `point`, its line not started; none when no view is there, or when the view
/// can't have one (its reason on the status line).
fn pick(app: &mut SolveApp, scene: &SheetView, point: Vec2) -> Option<Draft> {
    let views: Vec<SheetObject> = scene.objects.iter().filter(|object| object.kind == ObjectKind::View).copied().collect();
    let parent = drawing_scene::hit(&views, point, 0.0)?.object;
    match Draft::of(app, parent) {
        Ok(draft) => Some(draft),
        Err(error) => {
            app.set_status(error, true);
            None
        }
    }
}

/// The line from its first point to `point`, and what a click there does: start the line, or end it
/// and go on to placing the view. A view out of date may show its lines elsewhere than they are, so
/// no point is taken on it until it is drawn again.
fn draw(app: &mut SolveApp, painter: &egui::Painter, at: OnScreen, scene: &SheetView, mut draft: Draft, point: Vec2, clicked: bool) -> Option<Draft> {
    let map = draft.frame.paper_map();
    let start = draft.start.map(|start| map.apply(start));
    let end = match start {
        Some(start) if !painter.ctx().input(|input| input.modifiers.alt) => snapped(at, start, point),
        _ => point,
    };
    if let Some(start) = start {
        paint(painter, at, [start, end], None);
    }
    if !clicked {
        return Some(draft);
    }
    if scene.stale.contains(&draft.parent) {
        app.set_status(solidcraft_ui_text::tr("ui.drawing_view_tool.out_of_date"), true);
        return Some(draft);
    }
    // A line too short to see on screen has no way it runs: the click is ignored.
    let short = start.is_some_and(|start| at.screen(start).distance(at.screen(end)) < Tokens::get().space_8);
    let Some(plane) = cutting_line::plane_point(&draft.frame, end).filter(|_| !short) else { return Some(draft) };
    let Some(first) = draft.start else {
        draft.start = Some(plane);
        painter.ctx().request_repaint();
        return Some(draft);
    };
    app.drawing_workspace.placement = Placement::section(app, draft.parent, [first, plane], draft.frame);
    None
}

/// `point` with its x or y made `start`'s where it is within 8 points of it on screen (the view
/// drag's snap), so a line drawn near level or upright is exactly so.
fn snapped(at: OnScreen, start: Vec2, point: Vec2) -> Vec2 {
    let limit = Tokens::get().space_8;
    let gap = at.screen(point) - at.screen(start);
    Vec2::new(if gap.x.abs() < limit { start.x } else { point.x }, if gap.y.abs() < limit { start.y } else { point.y })
}

/// Of the full cutting lines through `points`, the one whose section view sits on the side of its
/// parent that `offset` (from the parent's centre, on paper) reaches furthest toward, in `projection`.
pub(super) fn facing(points: [Vec2; 2], offset: Vec2, projection: Projection) -> Option<CuttingLine> {
    let toward = |line: &CuttingLine| match line.side(projection) {
        ProjectedSide::Right => offset.x,
        ProjectedSide::Left => -offset.x,
        ProjectedSide::Above => offset.y,
        ProjectedSide::Below => -offset.y,
    };
    ArrowSide::ALL
        .into_iter()
        .filter_map(|arrows| CuttingLine::new(SectionKind::Full, points.to_vec(), arrows).ok())
        .max_by(|a, b| toward(a).total_cmp(&toward(b)))
}

/// A cutting line from `ends[0]` to `ends[1]` (paper mm) as the tool draws it: dashed, with short
/// thick ends, and once its side is chosen an arrow at each end, pointing to the side `arrows` keeps.
pub(super) fn paint(painter: &egui::Painter, at: OnScreen, ends: [Vec2; 2], arrows: Option<ArrowSide>) {
    let t = Tokens::get();
    let [a, b] = ends;
    let (thin, thick) = (Stroke::new(1.0, t.accent), Stroke::new(t.space_2, t.accent));
    painter.extend(egui::Shape::dashed_line(&[at.screen(a), at.screen(b)], thin, t.space_8, t.space_4));
    // The arrows' side, walked from the first point; a view's frame turns no side over.
    let across = arrows.map(|arrows| match arrows {
        ArrowSide::Left => (b - a).perp(),
        ArrowSide::Right => -(b - a).perp(),
    });
    for (end, other) in [(a, b), (b, a)] {
        let tail = at.screen(end);
        painter.line_segment([tail, tail + (at.screen(other) - tail).normalized() * t.space_12], thick);
        if let Some(across) = across {
            let way = (at.screen(end + across) - tail).normalized();
            let tip = tail + way * t.space_16;
            let (base, wing) = (tip - way * t.space_8, way.rot90() * t.space_4);
            painter.line_segment([tail, tip], thin);
            painter.add(egui::Shape::convex_polygon(vec![tip, base + wing, base - wing], t.accent, Stroke::NONE));
        }
    }
}
