//! Crossing of Two Lines (#36966): the point where the lines two straight edges lie on cross, such as the
//! corner a chamfer or a rounded edge took away, picked with two clicks. The Dimension tool, the Ordinate
//! and Baseline tools and a placed set's Add Points share it: with it on, the next two clicks on straight
//! lines of one view give that tool one pick, as if it had been clicked itself, and it is off again.
//! Whether the two lines cross is asked of the engine once, at the second click ([`drawing_picked_crossing`]):
//! parallel lines and lines that cross on paper alone are refused with the reason, and the first line stays.
//! It goes with the tool, and Esc turns it off first.
use cad_values::{Seg2, Vec2};
use solidcraft_engine::cmd::{DrawingEdgeAt, drawing_picked_crossing};
use solidcraft_engine::geom::Vec2Geom;

use super::edge_pick::{Of, Picked, Shape, paint_pick, pick};
use crate::{
    SolveApp,
    drawing_sheet_page::OnScreen,
    ui_kit::{self, Button},
};

/// Crossing of Two Lines while it is on: the first line once it is clicked.
#[derive(Default)]
pub(super) struct Crossing {
    first: Option<First>,
}

/// The first line clicked, on one sheet as of one revision of the design.
struct First {
    sheet: u64,
    revision: u64,
    view: u64,
    line: Picked,
}

/// Whether the next clicks pick the two lines, and so nothing else.
pub(super) fn on(app: &SolveApp) -> bool {
    app.drawing_workspace.crossing.is_some()
}

/// Turns it on, for the tool in hand. Pick edge, which also takes the next line clicked, goes off.
pub(crate) fn start(app: &mut SolveApp) {
    super::dimension::stop_picking_edge(app);
    app.drawing_workspace.crossing = Some(Crossing::default());
}

/// Turns it off. Whether it was on.
pub(crate) fn stop(app: &mut SolveApp) -> bool {
    app.drawing_workspace.crossing.take().is_some()
}

/// Its button on a tool's card and in a placed set's options, with what to click next while it is on.
/// Whether it was just turned on.
pub(super) fn row(app: &mut SolveApp, ui: &mut egui::Ui) -> bool {
    let was = on(app);
    let style = if was { Button::SmallSelected } else { Button::Small };
    let pressed = ui_kit::button(ui, tr!("ui.drawing_crossing.button"), style).clicked();
    if pressed && was {
        stop(app);
    } else if pressed {
        start(app);
    }
    if let Some(crossing) = &app.drawing_workspace.crossing {
        let key = if crossing.first.is_some() { "ui.drawing_crossing.second" } else { "ui.drawing_crossing.first" };
        ui_kit::text(ui, solidcraft_ui_text::tr_by_id(key), ui_kit::Text::Note(key));
    }
    pressed && !was
}

/// A frame's click at `point` for a tool that has picked on view `of` (none: any): whether it is still the
/// tool's own to read, and the crossing it gave, on its view. A click that picks one of the two lines, or
/// is refused with the reason in the status bar, is not the tool's.
pub(super) fn taken(app: &mut SolveApp, sheet: u64, point: Vec2, band: f64, clicked: bool, of: Option<u64>) -> (bool, Option<(u64, Picked)>) {
    if !clicked || !on(app) {
        return (clicked, None);
    }
    match click(app, sheet, point, band, of) {
        Ok(None) => (false, None),
        Ok(crossed) => (true, crossed),
        Err(why) => {
            app.set_status(why, true);
            (false, None)
        }
    }
}

/// The click itself: none while it takes the first line, else the crossing with the second; or why not.
fn click(app: &mut SolveApp, sheet: u64, point: Vec2, band: f64, of: Option<u64>) -> Result<Option<(u64, Picked)>, String> {
    let straight = |line: &Picked| matches!((&line.of, line.shape), (Of::Edge(_), Shape::Straight(_)));
    let Some((view, line)) = pick(app, sheet, point, band, true)?.filter(|(_, line)| straight(line)) else {
        return Err(tr!("ui.drawing_crossing.not_a_line").to_owned());
    };
    let revision = app.session.revision;
    let first = app.drawing_workspace.crossing.take().and_then(|crossing| crossing.first);
    let first = first.filter(|first| first.sheet == sheet && first.revision == revision);
    if of.or(first.as_ref().map(|first| first.view)).is_some_and(|of| of != view) {
        app.drawing_workspace.crossing = Some(Crossing { first });
        return Err(tr!("ui.drawing_crossing.other_view").to_owned());
    }
    let Some(first) = first else {
        app.drawing_workspace.crossing = Some(Crossing { first: Some(First { sheet, revision, view, line }) });
        return Ok(None);
    };
    fn edge(line: &Picked) -> DrawingEdgeAt<'_> {
        DrawingEdgeAt { body: &line.body, index: line.index(), path: &line.path }
    }
    match drawing_picked_crossing(&app.session, view, edge(&first.line), edge(&line)) {
        Ok((corner, at)) => {
            let to = [&first.line, &line].into_iter().filter_map(|line| reach(line.shape, at)).collect();
            Ok(Some((view, Picked { of: Of::Crossing(corner), shape: Shape::Point(at), stroke: to, ..line })))
        }
        Err(why) => {
            app.drawing_workspace.crossing = Some(Crossing { first: Some(first) });
            Err(crate::i18n::tr_diagnostic(&why))
        }
    }
}

/// The thin line from a straight line's nearer end to the crossing `at`; none where the line itself reaches
/// it or runs past it.
fn reach(shape: Shape, at: Vec2) -> Option<Seg2> {
    let Shape::Straight([a, b]) = shape else { return None };
    let (near, far) = if a.dist(at) <= b.dist(at) { (a, b) } else { (b, a) };
    let past = near.dist(at) > 0.0 && far.dist(at) > near.dist(far);
    past.then_some(Seg2::Line { a: near, b: at })
}

/// Marks the first line picked on `sheet`, with the tool's own picks.
pub(super) fn paint(app: &SolveApp, painter: &egui::Painter, at: OnScreen, sheet: u64) {
    let first = app.drawing_workspace.crossing.as_ref().and_then(|crossing| crossing.first.as_ref());
    if let Some(first) = first.filter(|first| first.sheet == sheet && first.revision == app.session.revision) {
        paint_pick(painter, at, first.line.shape, &first.line.stroke);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    proptest::proptest! {
        /// Fuzz (#36966): for any straight line, short, of no length or huge, and any crossing, the thin
        /// line drawn to it starts at an end of the line, ends at the crossing, and is there only when the
        /// crossing is off the line's own run.
        #[test]
        fn the_line_to_a_crossing_starts_at_the_nearer_end(
            (ax, ay, bx, by) in (-1e4f64..1e4, -1e4f64..1e4, -1e4f64..1e4, -1e4f64..1e4),
            along in -3.0f64..4.0,
            short in proptest::bool::ANY,
        ) {
            let a = Vec2::new(ax, ay);
            let b = if short { a } else { Vec2::new(bx, by) };
            let at = a + (b - a) * along;
            match reach(Shape::Straight([a, b]), at) {
                Some(Seg2::Line { a: from, b: to }) => {
                    proptest::prop_assert!((from == a || from == b) && to == at);
                    proptest::prop_assert!(!(0.001..=0.999).contains(&along), "{along} is on the line");
                }
                other => proptest::prop_assert!(other.is_none() && (short || (-0.001..=1.001).contains(&along)), "{along}: {other:?}"),
            }
            proptest::prop_assert!(reach(Shape::Other, at).is_none() && reach(Shape::Round(a), at).is_none());
        }
    }
}
