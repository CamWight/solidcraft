use cad_geom::det::DetMath;
use serde_json::{Value, json};
use solidcraft_engine::doc::{FeatureKind, ids};

use super::*;
use crate::scenario::Harness;

/// Where the sketch lies: on the sheet, or on a view of the plate at a scale, turned by degrees.
#[derive(Clone, Copy, Debug)]
enum Place {
    Sheet,
    View(&'static str, f64),
}

const PLACES: [Place; 3] = [Place::Sheet, Place::View("1:1", 0.0), Place::View("1:2", 17.5)];

/// A plate drawn on a sheet, and an empty sketch open at `place`.
fn sketching(place: Place) -> Harness {
    sketching_after(place, |_| {})
}

/// The same, with `before` done to the empty design first.
fn sketching_after(place: Place, before: impl FnOnce(&mut Harness)) -> Harness {
    let mut h = Harness::new();
    h.app.preferences.workspace_follows_view = false;
    h.app.home.open = false;
    before(&mut h);
    // In millimetres whatever the design's units: a bare number is in those.
    h.app.run("solid.box", json!({"length": "40 mm", "width": "20 mm", "height": "3 mm"})).unwrap();
    crate::workspace::enter(&mut h.app, "drawing").unwrap();
    h.app.run("drawing.create", json!({})).unwrap();
    let owner = match place {
        Place::Sheet => json!(ids::encode(h.app.session.drawing("test").unwrap().sheets[0].id)),
        Place::View(scale, turn) => {
            let made = h.app.run("drawing.view.base", json!({"sheet": "Sheet 1", "scale": scale, "position_mm": [150, 150]})).unwrap();
            h.app.run("drawing.view.edit", json!({"view": made["view"], "set": {"rotation": turn}})).unwrap();
            made["view"].clone()
        }
    };
    // A view's sketch has its place on the page once a worker has drawn the view.
    h.settle();
    h.app.run("drawing.sketch.create", json!({"owner": owner})).unwrap();
    h.frames_after_preview(4);
    h
}

/// The ends of the open sketch's lines, in its own millimetres.
fn lines(h: &Harness) -> Vec<[[f64; 2]; 2]> {
    let solved = crate::sketch_view::tool_solved(&h.app).expect("a sketch is open");
    let sketch = &solved.sketch;
    let end = |point: usize| sketch.point(point).map_or([f64::NAN; 2], |p| [p.x, p.y]);
    sketch
        .curves
        .iter()
        .filter_map(|curve| match curve.kind {
            CurveKind::Line { a, b } => Some([end(a), end(b)]),
            _ => None,
        })
        .collect()
}

/// The dimensions of the open sketch: each one's id, its expression and what it holds, in mm.
fn sizes(h: &Harness) -> Vec<(String, String, f64)> {
    let solved = crate::sketch_view::tool_solved(&h.app).expect("a sketch is open");
    let size = |c: &solidcraft_engine::sketch::Constraint| (c.id.clone(), c.param.clone().unwrap_or_default(), c.kind.value().unwrap_or(f64::NAN));
    solved.sketch.constraints.iter().filter(|c| c.kind.is_dimension()).map(size).collect()
}

fn close(got: [f64; 2], want: [f64; 2], within: f64) -> bool {
    (got[0] - want[0]).det_hypot(got[1] - want[1]) <= within
}

fn at(point: [f64; 2]) -> Value {
    json!({"sketch": point})
}

/// The Line tool draws between the points clicked, wherever the sketch lies and whatever its view's
/// scale and turn, as it does in a sketch of the model.
#[test]
fn a_line_clicked_on_a_sheet_joins_the_points_clicked() {
    for place in PLACES {
        let mut h = sketching(place);
        h.run(&json!([{"start": "sketch.line"}, {"click": at([10.0, 10.0])}, {"click": at([30.0, 25.0])}, {"key": "Escape"}, {"frames": 3}]))
            .unwrap();
        let drawn = lines(&h);
        assert_eq!(drawn.len(), 1, "{place:?}: {drawn:?}");
        assert!(close(drawn[0][0], [10.0, 10.0], 1e-9) && close(drawn[0][1], [30.0, 25.0], 1e-9), "{place:?}: {drawn:?}");
    }
}

/// A point dragged on a sheet ends where it is let go, as one step to undo.
#[test]
fn a_point_dragged_on_a_sheet_is_one_step_to_undo() {
    for place in PLACES {
        let mut h = sketching(place);
        h.app.run("sketch.line", json!({"points": [[10, 10], [30, 25]]})).unwrap();
        h.frames(3);
        let steps = h.app.session.undo.len();
        h.run(&json!([{"drag": [at([30.0, 25.0]), at([40.0, 10.0])] }, {"frames": 3}])).unwrap();
        let drawn = lines(&h);
        assert!(close(drawn[0][0], [10.0, 10.0], 1e-6) && close(drawn[0][1], [40.0, 10.0], 0.5), "{place:?}: {drawn:?}");
        assert_eq!(h.app.session.undo.len(), steps + 1, "{place:?}");
        h.app.run("edit.undo", json!({})).unwrap();
        let back = lines(&h);
        assert!(close(back[0][1], [30.0, 25.0], 1e-9), "{place:?}: {back:?}");
    }
}

/// Presses the sketch's point `from` and moves to `to` in five frames, the button still down.
fn press_and_move(h: &mut Harness, from: [f64; 2], to: [f64; 2]) {
    let mut screen = |point: [f64; 2]| h.at(&at(point)).map(|[x, y]| pos2(x as f32, y as f32)).unwrap();
    let (a, b) = (screen(from), screen(to));
    let press = egui::Event::PointerButton { pos: a, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() };
    h.frame_with(vec![egui::Event::PointerMoved(a)]);
    h.frame_with(vec![press]);
    for step in 1..=5 {
        h.frame_with(vec![egui::Event::PointerMoved(a + (b - a) * (step as f32 / 5.0))]);
    }
}

fn release(h: &mut Harness, at_point: egui::Pos2) {
    let up = egui::Event::PointerButton { pos: at_point, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() };
    h.frame_with(vec![up]);
    h.frames(3);
}

/// A drag on a sheet that can't be saved says why and is let go: the sheet shows the sketch as it is
/// saved, and there is nothing to undo.
#[test]
fn a_drag_on_a_sheet_that_cant_be_saved_goes_back() {
    for place in PLACES {
        let mut h = sketching(place);
        h.app.run("sketch.line", json!({"points": [[10, 10], [30, 25]]})).unwrap();
        h.frames(3);
        let (saved, steps) = (lines(&h), h.app.session.undo.len());
        press_and_move(&mut h, [30.0, 25.0], [40.0, 10.0]);
        assert!(h.app.session.sheet_sketch_drag().is_some(), "{place:?}: the drag is under way");
        crate::viewport::save_sketch_drag(&mut h.app, &json!({"cancel": "a value it can't read"}));
        assert!(h.app.session.sheet_sketch_drag().is_none(), "{place:?}: the drag is let go");
        assert!(h.app.status.is_some(), "{place:?}: the status line says why");
        assert_eq!((lines(&h), h.app.session.undo.len()), (saved, steps), "{place:?}");
    }
}

/// While a point is dragged on a sheet the design isn't touched and nothing is rebuilt: only the sketch
/// in hand is solved. Letting go saves the drag in one step, still without rebuilding the model.
#[test]
fn a_drag_on_a_sheet_rebuilds_nothing() {
    for place in PLACES {
        let mut h = sketching(place);
        h.app.run("sketch.line", json!({"points": [[10, 10], [30, 25]]})).unwrap();
        h.frames(3);
        let (doc, steps, built) = (h.app.session.doc.clone(), h.app.session.undo.len(), h.app.session.evaluation_count());
        press_and_move(&mut h, [30.0, 25.0], [40.0, 12.0]);
        assert!(crate::viewport::sketch_dragging(&h.app), "{place:?}: the point is held");
        let live = h.app.session.sheet_sketch_drag().unwrap_or_else(|| panic!("{place:?}: no working copy")).clone();
        assert!(live.sketch.points.iter().any(|p| close([p.pos.x, p.pos.y], [40.0, 12.0], 1.0)), "{place:?}: the line follows the pointer");
        assert!(std::sync::Arc::ptr_eq(&doc, &h.app.session.doc), "{place:?}: the design is saved to while dragging");
        assert_eq!((h.app.session.undo.len(), h.app.session.evaluation_count()), (steps, built), "{place:?}");
        let [x, y] = h.at(&at([40.0, 12.0])).unwrap();
        release(&mut h, pos2(x as f32, y as f32));
        assert!(!crate::viewport::sketch_dragging(&h.app) && h.app.session.sheet_sketch_drag().is_none(), "{place:?}");
        assert!(close(lines(&h)[0][1], [40.0, 12.0], 1.0), "{place:?}: {:?}", lines(&h));
        assert_eq!((h.app.session.undo.len(), h.app.session.evaluation_count()), (steps + 1, built), "{place:?}");
    }
}

/// A sketch closed under a drag, by a script or an agent, ends the drag at the button's release. The
/// next sketch opens with nothing held, and the model has no new step.
#[test]
fn a_sketch_closed_under_a_drag_lets_go_of_it() {
    for close_with in ["sketch.finish", "sketch.cancel"] {
        let mut h = sketching(Place::Sheet);
        h.app.run("sketch.line", json!({"points": [[10, 10], [30, 25]]})).unwrap();
        h.frames(3);
        let features = h.app.session.doc.features.len();
        press_and_move(&mut h, [30.0, 25.0], [40.0, 12.0]);
        assert!(crate::viewport::sketch_dragging(&h.app), "{close_with}: the point is held");
        h.app.run(close_with, json!({})).unwrap();
        h.frames(2);
        release(&mut h, pos2(400.0, 300.0));
        assert!(!crate::viewport::sketch_dragging(&h.app), "{close_with}: the drag is over");
        assert!(h.app.session.sheet_sketch_drag().is_none() && h.app.session.active_sheet_sketch.is_none(), "{close_with}");
        assert_eq!(h.app.session.doc.features.len(), features, "{close_with}");
    }
}

/// Undo under the held button takes the drag back and ends it: moving on moves nothing, draws no
/// selection box, and letting go saves nothing. A second Undo takes the step before, and Redo brings it
/// back, with nothing of the drag in either.
#[test]
fn undo_under_a_held_drag_on_a_sheet_ends_it() {
    let undo = json!({"key": "Z", "cmd": true});
    for (keys, there, undone) in [(vec![undo.clone()], true, 0), (vec![undo.clone(), undo.clone()], false, 1)] {
        let mut h = sketching(Place::Sheet);
        h.app.run("sketch.line", json!({"points": [[10, 10], [30, 25]]})).unwrap();
        h.frames(3);
        let steps = h.app.session.undo.len();
        press_and_move(&mut h, [30.0, 25.0], [40.0, 12.0]);
        assert!(crate::viewport::sketch_dragging(&h.app), "the point is held");
        for key in &keys {
            h.step(key).unwrap();
            h.frames(1);
        }
        let is = |h: &Harness, when: &str| {
            assert!(!crate::viewport::sketch_dragging(&h.app) && h.app.viewport.boxsel.is_none(), "{when}: the drag is over");
            assert!(h.app.session.sheet_sketch_drag().is_none(), "{when}");
            let drawn = lines(h);
            assert_eq!(drawn.len(), usize::from(there), "{when}: {drawn:?}");
            assert!(drawn.iter().all(|line| close(line[1], [30.0, 25.0], 1e-9)), "{when}: {drawn:?}");
            assert_eq!(h.app.session.undo.len(), steps - undone, "{when}");
        };
        is(&h, "undone");
        let corner = h.at(&at([10.0, 10.0])).map(|[x, y]| pos2(x as f32, y as f32)).unwrap();
        for step in 1..=5 {
            h.frame_with(vec![egui::Event::PointerMoved(corner + egui::vec2(20.0, 8.0) * step as f32)]);
        }
        is(&h, "moved on");
        release(&mut h, corner + egui::vec2(100.0, 40.0));
        is(&h, "let go");
        if undone == 1 {
            h.app.run("edit.redo", json!({})).unwrap();
            assert!(close(lines(&h)[0][1], [30.0, 25.0], 1e-9), "Redo brings the line back as drawn: {:?}", lines(&h));
        }
    }
}

/// With a Model view beside the sheet, whichever of the two is drawn first, a drag on the sheet's
/// sketch ends where it is let go, on the snap found there, and a selection box picks what it holds.
#[test]
fn a_model_view_beside_a_sheet_ends_neither_its_drag_nor_its_box() {
    use solidcraft_views::{Edge, ViewKind};
    for edge in [Edge::Left, Edge::Right] {
        let mut h = sketching(Place::Sheet);
        let model = h.app.docs.views.views().iter().find(|view| view.kind == ViewKind::Model).unwrap().id;
        assert_eq!(crate::documents::view_beside(&mut h.app, Some(model), edge), Some(model));
        h.frames_after_preview(4);
        assert!(crate::view_tiles::shown(&h.app), "{edge:?}: both views are shown");
        h.app.run("sketch.line", json!({"points": [[10, 10], [30, 25]], "ids": ["low"]})).unwrap();
        h.app.run("sketch.line", json!({"points": [[60, 10], [60, 40]], "ids": ["target"]})).unwrap();
        h.frames(3);
        let points = |h: &Harness| crate::sketch_view::tool_solved(&h.app).unwrap().sketch.points.len();
        let (steps, before) = (h.app.session.undo.len(), points(&h));
        press_and_move(&mut h, [30.0, 25.0], [60.0, 40.0]);
        let [x, y] = h.at(&at([60.0, 40.0])).unwrap();
        release(&mut h, pos2(x as f32, y as f32));
        assert!(close(lines(&h)[0][1], [60.0, 40.0], 1e-6), "{edge:?}: {:?}", lines(&h));
        assert_eq!(points(&h), before - 1, "{edge:?}: let go on another line's end, the two are one point");
        assert_eq!(h.app.session.undo.len(), steps + 1, "{edge:?}");

        h.app.session.selection.clear();
        press_and_move(&mut h, [5.0, 50.0], [70.0, 2.0]);
        let [x, y] = h.at(&at([70.0, 2.0])).unwrap();
        release(&mut h, pos2(x as f32, y as f32));
        assert!(!h.app.session.selection.is_empty(), "{edge:?}: the box picks the lines it holds");
        assert!(h.app.viewport.boxsel.is_none(), "{edge:?}");
    }
}

/// A line drawn with the mouse is where the printed one is, to a hundredth of a millimetre, however
/// near the sheet is seen.
#[test]
fn a_line_is_drawn_where_it_prints_at_every_zoom() {
    for place in PLACES {
        let mut h = sketching(place);
        h.app.run("sketch.line", json!({"points": [[5, 2], [35, 20]], "infer": false})).unwrap();
        h.frames(3);
        for zoom in [0.25, 1.0, 4.0] {
            crate::drawing_sheet_page::set_navigation_zoom(&mut h.app, zoom);
            h.frames(3);
            let percent = crate::drawing_sheet_page::navigation_percent(&h.app);
            assert!((f64::from(percent) - zoom * 100.0).abs() < 0.5, "{place:?}: seen at {percent} %, not {zoom}");
            let mut on_paper = |point: [f64; 2]| {
                let [x, y] = h.at(&at(point)).unwrap();
                let (sheet, p) = crate::drawing_sheet_page::paper_under(&h.app, pos2(x as f32, y as f32)).unwrap();
                (sheet, [p.x, p.y])
            };
            let ((sheet, a), (_, b)) = (on_paper([5.0, 2.0]), on_paper([35.0, 20.0]));
            let shown = solidcraft_engine::drawing_scene::extract(&mut h.app.session, sheet).unwrap();
            let printed = shown.scene.groups.iter().flat_map(|group| &group.items).any(|item| match item {
                solidcraft_engine::geom::paper::Item::Stroke { path, .. } => match path.as_slice() {
                    [segment] => {
                        let (from, to) = (segment.start(), segment.end());
                        let is = |one: [f64; 2], other: [f64; 2]| close([from.x, from.y], one, 0.01) && close([to.x, to.y], other, 0.01);
                        is(a, b) || is(b, a)
                    }
                    _ => false,
                },
                _ => false,
            });
            assert!(printed, "{place:?} at {zoom}: no printed line from {a:?} to {b:?}");
        }
    }
}

/// A view's sketch is seen where it prints: half size and turned with its view.
#[test]
fn a_views_sketch_is_seen_at_its_views_scale_and_turn() {
    let (sin, cos) = 17.5_f64.to_radians().det_sin_cos();
    let mut h = sketching(Place::View("1:2", 17.5));
    let mut paper = |point: [f64; 2]| {
        let [x, y] = h.at(&at(point)).unwrap();
        crate::drawing_sheet_page::paper_under(&h.app, pos2(x as f32, y as f32)).unwrap().1
    };
    let (origin, along, up) = (paper([0.0, 0.0]), paper([40.0, 0.0]), paper([0.0, 40.0]));
    assert!(close([along.x - origin.x, along.y - origin.y], [20.0 * cos, 20.0 * sin], 0.01), "{origin:?} {along:?}");
    assert!(close([up.x - origin.x, up.y - origin.y], [-20.0 * sin, 20.0 * cos], 0.01), "{origin:?} {up:?}");
}

/// In a view's sketch the Line tool takes the ends and middles of the edges the view draws, which
/// links the edge in the line's own step, and Project takes an edge clicked. The plate's front view
/// draws it 40 wide and 3 high. A sheet's own sketch has no edges, so Project is greyed there.
#[test]
fn a_views_sketch_takes_the_edges_its_view_draws() {
    let linked = |h: &Harness| {
        let solved = crate::sketch_view::tool_solved(&h.app).expect("a sketch is open");
        solved.sketch.links.len()
    };
    for place in [Place::View("1:1", 0.0), Place::View("1:2", 17.5)] {
        let mut h = sketching(place);
        let steps = h.app.session.undo.len();
        h.run(&json!([
            {"start": "sketch.line"}, {"move": at([39.0, 2.9])}, {"frames": 2}, {"click": at([39.0, 2.9])},
            {"click": at([60.0, 40.0])}, {"key": "Escape"}, {"frames": 3}
        ]))
        .unwrap();
        assert_eq!((linked(&h), h.app.session.undo.len()), (1, steps + 1), "{place:?}: linked in the line's own step");
        let drawn = lines(&h);
        assert!(drawn.iter().any(|line| close(line[0], [40.0, 3.0], 1e-6) && line[1][1] > 30.0), "{place:?}: from the corner: {drawn:?}");

        h.run(&json!([{"key": "Escape"}, {"start": "sketch.project"}, {"move": at([10.0, 0.0])}, {"frames": 2}])).unwrap();
        assert!(crate::drawing_workspace::sheet_sketch::snap_edge(&h.app).is_some(), "{place:?}: the edge is lit before the click");
        h.run(&json!([{"click": at([10.0, 0.0])}, {"key": "Escape"}, {"frames": 3}])).unwrap();
        assert_eq!(linked(&h), 2, "{place:?}");
        let bottom = lines(&h).iter().any(|line| line.iter().all(|end| end[1].abs() < 1e-6));
        assert!(bottom, "{place:?}: the bottom edge is projected: {:?}", lines(&h));
    }
    let mut h = sketching(Place::Sheet);
    let why = h.app.run("sketch.project", json!({"refs": ["origin"]})).unwrap_err();
    assert!(why.contains("sketch on a view"), "{why}");
}

/// Project stays on after a click on a view's edge, as in a model sketch, also with the Sketch tab showing
/// and another command run meanwhile, and its hint names only what it takes there.
#[test]
fn project_stays_on_after_an_edge_of_the_view() {
    let mut h = sketching(Place::View("1:1", 0.0));
    h.app.start("sketch.project");
    assert_eq!(h.app.status.as_ref().map(|status| status.0.as_str()), Some(tr!("sketch.hint.project_on_view")));
    assert_eq!(h.app.ui.tab, "SKETCH");
    let links = |h: &Harness| crate::sketch_view::tool_solved(&h.app).unwrap().sketch.links.len();
    for (at, n) in [([10.0, 0.0], 1), ([10.0, 3.0], 2)] {
        h.run(&json!([{"move": self::at(at)}, {"frames": 2}, {"click": self::at(at)}, {"frames": 3}])).unwrap();
        h.app.run("select.clear", json!({})).unwrap();
        assert_eq!((links(&h), h.app.tool.as_ref().map(|tool| tool.cmd)), (n, Some("sketch.project")), "{at:?}");
    }
    h.run(&json!([{"key": "Escape"}, {"frames": 40}])).unwrap();
    assert!(h.app.tool.is_none(), "Esc puts it down");
}

/// A line sketched on a view of the plate, finished: the window, the view, the sketch and its Browser row.
fn a_sketched_view() -> (Harness, u64, u64, String) {
    let mut h = sketching(Place::View("1:1", 0.0));
    h.app.run("sketch.line", json!({"points": [[0, 0], [20, 0]]})).unwrap();
    let entry = h.app.session.active_sheet_sketch.as_ref().unwrap();
    let (sketch, view) = (entry.sketch, entry.owner.view().unwrap());
    h.app.run("sketch.finish", json!({})).unwrap();
    h.frames_after_preview(4);
    let sheet = h.app.session.drawing("test").unwrap().sheets[0].id;
    let row = format!("drawing:browser:sheet:{}:sketch:{}", ids::encode(sheet), ids::encode(sketch));
    (h, view, sketch, row)
}

/// Clicks `target` in Edit View of view `view`, then OK.
fn edit_view(h: &mut Harness, view: u64, target: &str) {
    crate::drawing_workspace::edit(&mut h.app, view, egui::pos2(400.0, 300.0));
    h.frames(4);
    let at = crate::scenario::rect_of(target).unwrap_or_else(|| panic!("{target}")).center();
    h.run(&json!([{"click": [at.x, at.y]}, {"frames": 3}, {"widget": tr!("ui.heading_ok")}])).unwrap();
    h.frames_after_preview(4);
    h.settle();
}

/// Whether the Browser row `row` says that the sketch's view looks another way, with the pointer on it.
fn says_turned_away(h: &mut Harness, row: &str) -> bool {
    let at = crate::scenario::rect_of(row).expect("the sketch's row").center();
    h.run(&json!([{"move": [at.x, at.y]}, {"frames": 60}])).unwrap();
    h.widget(tr!("sketch_sheet.turned_away")).is_some()
}

/// Edit View's 90 degree button turns a view's sketch with the view: the sketch keeps the plane it was
/// drawn on, and has none of its own once the button for 0 degrees turns the view back.
#[test]
fn a_views_sketch_follows_the_angle_buttons_there_and_back() {
    let (mut h, view, sketch, row) = a_sketched_view();
    let record = |h: &Harness| h.app.session.drawing("test").unwrap().sheet_sketch(sketch).unwrap().clone();
    let was = record(&h);
    let drawn_on = h.app.session.drawing("test").unwrap().resolve_view(view).unwrap().basis;
    assert!(was.plane.is_none() && !says_turned_away(&mut h, &row));
    edit_view(&mut h, view, "drawing:edit:angle:90");
    assert_eq!(record(&h).plane, Some(drawn_on));
    assert!(!says_turned_away(&mut h, &row), "it is drawn, turned with its view");
    edit_view(&mut h, view, "drawing:edit:angle:0");
    assert_eq!(record(&h), was, "turned back, as it was");
}

/// A view shown from the top instead has no place for a sketch drawn from the front: the sketch's Browser
/// row says so, opening it says to turn the view back, and Delete removes it.
#[test]
fn a_sketch_whose_view_looks_another_way_keeps_its_row_and_says_why() {
    let (mut h, view, sketch, row) = a_sketched_view();
    edit_view(&mut h, view, "drawing:edit:orientation:top");
    assert!(says_turned_away(&mut h, &row), "the row says why it isn't drawn");
    let name = h.app.session.drawing("test").unwrap().sheet_sketch(sketch).unwrap().name.clone();
    assert!(h.app.run("drawing.export", json!({"sheet": "Sheet 1"})).is_err());
    let said = h.app.status.as_ref().map(|status| status.0.clone()).unwrap_or_default();
    assert!(said.contains(&tr!("sketch_sheet.not_exported_one", sketch = &name)), "{said}");
    crate::drawing_workspace::edit_object(&mut h.app, "sketch", sketch);
    assert!(h.app.session.active_sheet_sketch.is_none());
    assert_eq!(h.app.status.as_ref().map(|status| status.0.as_str()), Some(tr!("sketch_sheet.turned_away")));
    h.run(&json!([{"click": {"handle": row}, "button": "right"}, {"frames": 3}])).unwrap();
    crate::context_menu::pick(&mut h.app, "Delete").unwrap();
    h.frames(4);
    assert!(h.app.session.drawing("test").unwrap().sheet_sketch(sketch).is_none());
}

/// A sketch open for editing turns on the page with its view, with the Line tool still in hand. When the view
/// looks another way the sketch is finished, and the tool goes with it.
#[test]
fn an_open_sketch_turns_with_its_view_and_ends_when_the_view_looks_another_way() {
    use solidcraft_engine::doc::drawing_view::ViewDirection;
    use solidcraft_engine::geom::drawing_view::NamedView;
    let mut h = sketching(Place::View("1:1", 0.0));
    h.app.run("sketch.line", json!({"points": [[0, 0], [20, 0]]})).unwrap();
    let entry = h.app.session.active_sheet_sketch.as_ref().unwrap();
    let (sketch, view) = (entry.sketch, entry.owner.view().unwrap());
    let look = |h: &mut Harness, direction: ViewDirection| {
        h.app.run("drawing.view.edit", json!({"view": ids::encode(view), "set": {"view": direction}})).unwrap();
        h.frames_after_preview(4);
        h.settle();
    };
    let along = |h: &mut Harness| {
        let [a, b] = [[0.0, 0.0], [20.0, 0.0]].map(|point| h.at(&at(point)).unwrap());
        [b[0] - a[0], b[1] - a[1]]
    };
    let [level, _] = along(&mut h);
    h.app.start("sketch.line");
    look(&mut h, ViewDirection::rotated(NamedView::Front, 90.0));
    assert_eq!(h.app.session.active_sheet_sketch.as_ref().map(|open| open.sketch), Some(sketch));
    let [x, y] = along(&mut h);
    assert!(level > 1.0 && x.abs() < 0.01 * level && (y.abs() - level).abs() < 0.01 * level, "{level}: {x}, {y}");
    // Well above the plate, which is 3 mm high: a click beside its edge takes the edge into the sketch.
    h.run(&json!([{"click": at([0.0, 15.0])}, {"click": at([20.0, 15.0])}, {"key": "Escape"}, {"frames": 3}])).unwrap();
    let drawn = lines(&h);
    assert!(drawn.len() == 2 && close(drawn[1][0], [0.0, 15.0], 1e-6) && close(drawn[1][1], [20.0, 15.0], 1e-6), "{drawn:?}");

    h.app.start("sketch.line");
    look(&mut h, ViewDirection::rotated(NamedView::Top, 0.0));
    assert!(h.app.session.active_sheet_sketch.is_none() && h.app.tool.is_none());
    assert!(crate::drawing_sheet_page::sketch_camera(&h.app).is_none());
    assert_eq!(h.app.session.drawing("test").unwrap().sheet_sketch(sketch).map(|record| record.sketch.curves.len()), Some(2));
}

/// A right click on an edge projected into a view's sketch offers Break Link, which works, and none of the
/// commands that manage a model sketch's projection, which would act on the model.
#[test]
fn a_projected_edges_menu_on_a_view_offers_only_what_works_there() {
    let mut h = sketching(Place::View("1:1", 0.0));
    h.run(
        &json!([{"start": "sketch.project"}, {"move": at([10.0, 0.0])}, {"frames": 2}, {"click": at([10.0, 0.0])}, {"key": "Escape"}, {"frames": 3}]),
    )
    .unwrap();
    h.step(&json!({"click": at([12.0, 0.0]), "button": "right"})).unwrap();
    assert!(matches!(h.app.session.selection.as_slice(), [Sel::SketchCurve { .. }]), "{:?}", h.app.session.selection);
    let menu = crate::context_menu::items(&h.app, &crate::context_menu::Target::Viewport);
    let managed =
        ["sketch.update_references", "sketch.freeze_link", "sketch.resume_link", "ui.repairLink", "sketch.link_visibility", "sketch.remove_link"];
    assert!(!menu.iter().any(|item| managed.contains(&item.id.as_str())), "{:?}", menu.iter().map(|item| item.id.as_str()).collect::<Vec<_>>());
    assert!(menu.iter().any(|item| item.id == "sketch.break_link" && item.enabled));
    h.step(&json!({"click": {"handle": "menu:sketch.break_link"}})).unwrap();
    h.frames(2);
    let solved = crate::sketch_view::tool_solved(&h.app).expect("the sketch stays open");
    assert!(solved.sketch.links.is_empty() && !solved.sketch.curves.is_empty(), "the line stays, on its own");
}

/// With a sheet's sketch open, a click and a box drag pick only from it: not the views and marks of
/// the sheet, and never the model's sketch.
#[test]
fn a_sheet_sketch_leaves_the_sheet_and_the_model_alone() {
    let mut h = sketching(Place::View("1:1", 0.0));
    h.app.run("sketch.line", json!({"points": [[10, 10], [30, 25]]})).unwrap();
    h.frames(3);
    let model = |h: &Harness| h.app.session.doc.features.iter().filter(|f| matches!(f.kind, FeatureKind::Sketch { .. })).count();
    let (features, sketches) = (h.app.session.doc.features.len(), model(&h));
    // Beside the line's middle, which is a pick of its own.
    h.run(&json!([{"click": at([14.0, 13.0])}, {"frames": 2}])).unwrap();
    assert!(matches!(h.app.session.selection.as_slice(), [Sel::SketchCurve { sketch: None, .. }]), "{:?}", h.app.session.selection);
    // Over the plate's own outline, away from the line.
    h.run(&json!([{"click": at([0.0, 0.0])}, {"frames": 2}])).unwrap();
    assert!(!h.app.session.selection.iter().any(|sel| matches!(sel, Sel::Drawing { .. })), "{:?}", h.app.session.selection);
    h.run(&json!([{"drag": [at([5.0, 5.0]), at([35.0, 30.0])]}, {"frames": 2}])).unwrap();
    assert!(h.app.session.selection.iter().any(|sel| matches!(sel, Sel::SketchCurve { .. })), "{:?}", h.app.session.selection);
    assert!(!h.app.session.selection.iter().any(|sel| matches!(sel, Sel::Drawing { .. })));
    assert_eq!((h.app.session.doc.features.len(), model(&h)), (features, sketches));
    assert!(h.app.session.active_sketch.is_none());
}

/// With a sheet's sketch open, a key that a sketch tool shares with a model tool is the sketch tool's,
/// "Keep model keys out of sketches" keeps the model's out, and the ring round the pointer is the
/// sketch's. Finished, they are the model's again.
#[test]
fn keys_and_the_ring_are_the_sketchs_on_a_sheet() {
    let mut h = sketching(Place::Sheet);
    let key = |h: &Harness, key: &str| crate::keymap::command_for(&h.app, key);
    let finish = |h: &Harness| crate::context_menu::radial_items(&h.app).iter().any(|item| item.id == "ui.finishSketch" && item.enabled);
    assert_eq!(key(&h, "M"), Some("sketch.move"));
    assert!(finish(&h), "Finish Sketch is in the ring");
    h.app.preferences.sketch_keys_only = true;
    assert_eq!((key(&h, "L"), key(&h, "E")), (Some("sketch.line"), None));
    h.app.preferences.sketch_keys_only = false;
    h.app.run("sketch.finish", json!({})).unwrap();
    assert_eq!(key(&h, "M"), Some("solid.move"));
    assert!(!finish(&h));
}

/// A sketch tool starts by its key on a sheet, D the sketch's own Dimension and not the drawing's, and a
/// model command's key does nothing to the model behind it.
#[test]
fn a_sketch_tools_key_starts_it_on_a_sheet() {
    let mut h = sketching(Place::Sheet);
    for (key, tool) in [("L", "sketch.line"), ("D", "sketch.dimension")] {
        h.run(&json!([{"key": key}, {"frames": 2}])).unwrap();
        assert_eq!(h.app.tool.as_ref().map(|tool| tool.cmd), Some(tool), "{key}");
        assert!(!crate::drawing_workspace::placing_dimension(&h.app), "{key}");
        h.run(&json!([{"key": "Escape"}, {"frames": 40}])).unwrap();
        assert!(h.app.tool.is_none(), "{key}: Esc puts the tool down");
    }
    let model = h.app.session.doc.features.len();
    h.run(&json!([{"key": "E"}, {"frames": 2}])).unwrap();
    assert!(h.app.tool.is_none() && h.app.dialog.is_none() && h.app.session.doc.features.len() == model);
    assert!(h.app.session.active_sheet_sketch.is_some(), "the sketch stays open");
}

/// Every tool of the Sketch tab does something on a sheet, or is greyed with the reason.
#[test]
fn every_sketch_tool_works_on_a_sheet_or_says_why_not() {
    let mut silent = Vec::new();
    for spec in solidcraft_engine_app::command_specs().into_iter().filter(|spec| spec.tab == "SKETCH") {
        let mut h = sketching(Place::Sheet);
        let info = spec.info(&h.app.session);
        if !info.enabled {
            if info.disabled_reason.as_deref().unwrap_or_default().trim().is_empty() {
                silent.push(format!("{}: grey without a reason", spec.id));
            }
            continue;
        }
        // A file dialog that stays open, as a person's does.
        h.app.services.pick_open = Some(Box::new(|_| Box::pin(std::future::pending())));
        let before = h.app.session.doc.clone();
        h.app.status = None;
        h.app.start(spec.id);
        h.frames(2);
        let asks = h.app.file_picker_busy();
        let opened = asks || h.app.tool.is_some() || h.app.dialog.is_some() || h.app.session.active_sheet_sketch.is_none();
        let answered = h.app.status.is_some() || !std::sync::Arc::ptr_eq(&before, &h.app.session.doc);
        if !opened && !answered {
            silent.push(format!("{}: nothing happened", spec.id));
        }
    }
    assert!(silent.is_empty(), "{silent:#?}");
}

/// A dimension is placed with the value typed, opens again on a double-click and takes another one,
/// in the design's units, each time as one step to undo. The model gets no parameter from it.
#[test]
fn a_sheet_dimension_is_typed_and_typed_again() {
    for place in PLACES {
        for (units, first, second) in [("mm", ("25", "25", 25.0), ("32", "32", 32.0)), ("in", ("1", "1 in", 25.4), ("1.5", "1.5 in", 38.1))] {
            let mut h = sketching_after(place, |h| h.app.session.doc_mut().units = units.into());
            h.app.run("sketch.line", json!({"points": [[10, 10], [70, 10]]})).unwrap();
            h.frames(3);
            let params = h.app.session.doc.params.clone();
            let steps = h.app.session.undo.len();
            // Clear of the line's ends and middle, which are picks of their own, at half scale too.
            h.run(&json!([{"start": "sketch.dimension"}, {"click": at([25.0, 10.0])}, {"frames": 2}])).unwrap();
            assert!(crate::dim_view::editing(), "{place:?} {units}: {:?}", h.app.status);
            h.run(&json!([{"text": first.0}, {"key": "Enter"}, {"key": "Escape"}, {"frames": 3}])).unwrap();
            let is = |h: &Harness, want: (&str, &str, f64)| {
                let sizes = sizes(h);
                let [(_, expr, mm)] = sizes.as_slice() else { panic!("{place:?} {units}: {sizes:?}") };
                assert!(expr == want.1 && (mm - want.2).abs() < 1e-6, "{place:?} {units}: {sizes:?}");
                let [[a, b]] = lines(h)[..] else { panic!("{:?}", lines(h)) };
                assert!((close(a, b, want.2 + 1e-5)) && !close(a, b, want.2 - 1e-5), "{place:?} {units}: {a:?} {b:?}");
            };
            is(&h, first);
            assert_eq!(h.app.session.undo.len(), steps + 1, "{place:?} {units}");

            let id = sizes(&h)[0].0.clone();
            h.frames(40);
            h.run(&json!([{"click": {"dimension": id}, "double": true}, {"frames": 2}])).unwrap();
            assert!(crate::dim_view::editing(), "{place:?} {units}: {:?}", h.app.status);
            h.run(&json!([{"text": second.0}, {"key": "Enter"}, {"frames": 3}])).unwrap();
            assert!(!crate::dim_view::editing(), "{place:?} {units}: {:?}", h.app.status);
            is(&h, second);
            assert_eq!(h.app.session.undo.len(), steps + 2, "{place:?} {units}");
            h.app.run("edit.undo", json!({})).unwrap();
            is(&h, first);
            assert_eq!(h.app.session.doc.params, params);
            crate::dim_view::cancel();
        }
    }
}

/// `name = value` typed for a sheet's dimension defines no parameter: it is refused in the app's own words.
#[test]
fn a_sheet_dimension_that_would_define_a_parameter_says_why_not() {
    let mut h = sketching(Place::Sheet);
    h.app.run("sketch.line", json!({"points": [[10, 10], [40, 10]]})).unwrap();
    let line = h.app.session.drawing("test").unwrap().sketches[0].sketch.curves[0].id.clone();
    let sized = |h: &mut Harness, value: &str| h.app.run("sketch.dimension", json!({"entities": [line], "value": value}));
    let why = sized(&mut h, "Width = 30").unwrap_err();
    assert!(crate::friendly_error("sketch.dimension", &why).ends_with(tr!("sketch.error.paper_definition")), "{why}");
    sized(&mut h, "30").unwrap();
    let id = sizes(&h)[0].0.clone();
    let why = h.app.run("sketch.dimension_value", json!({"dimension": id, "value": "Width = 25"})).unwrap_err();
    assert!(crate::friendly_error("sketch.dimension_value", &why).ends_with(tr!("sketch.error.paper_definition")), "{why}");
}

/// The Sheet Sketch button's sketch goes when it is finished with nothing drawn in it, and stays with a
/// line in it.
#[test]
fn a_blank_sheet_sketch_goes_when_it_is_finished() {
    for drawn in [false, true] {
        let mut h = sketching(Place::Sheet);
        h.app.finish_sketch();
        let before = h.app.session.drawing("test").unwrap().sketches.len();
        crate::sketch_view::start_sheet(&mut h.app).unwrap();
        h.frames(3);
        assert!(h.app.session.active_sheet_sketch.is_some());
        if drawn {
            h.app.run("sketch.line", json!({"points": [[10, 10], [40, 10]]})).unwrap();
        }
        h.app.finish_sketch();
        h.frames(3);
        assert!(h.app.session.active_sheet_sketch.is_none());
        assert_eq!(h.app.session.drawing("test").unwrap().sketches.len(), before + usize::from(drawn), "a line drawn: {drawn}");
    }
}

/// Two dimensions may hold the same text: changing one leaves the other. The same value again, and a
/// value that can't be used, change nothing.
#[test]
fn changing_one_sheet_dimension_leaves_its_twin() {
    let mut h = sketching(Place::Sheet);
    for (id, y) in [("low", 10), ("high", 60)] {
        h.app.run("sketch.line", json!({"points": [[10, y], [40, y]], "ids": [id], "connect": false, "infer": false})).unwrap();
        h.app.run("sketch.dimension", json!({"entities": [id], "value": 25})).unwrap();
    }
    h.frames(3);
    let id = sizes(&h)[0].0.clone();
    let held = |h: &Harness| sizes(h).into_iter().map(|(_, expr, _)| expr).collect::<Vec<_>>();
    for (typed, open, want) in [("25", false, ["25", "25"]), ("nosuch * 2", true, ["25", "25"]), ("31", false, ["31", "25"])] {
        let steps = h.app.session.undo.len();
        h.frames(40);
        h.run(&json!([{"click": {"dimension": id}, "double": true}, {"frames": 2}, {"text": typed}, {"key": "Enter"}, {"frames": 3}])).unwrap();
        assert_eq!(crate::dim_view::editing(), open, "{typed}: {:?}", h.app.status);
        assert_eq!(held(&h), want, "{typed}");
        assert_eq!(h.app.session.undo.len(), steps + usize::from(typed == "31"), "{typed}");
        crate::dim_view::cancel();
    }
}

/// Esc twice finishes the sheet's sketch. A blank sketch of the model that has the same number stays.
#[test]
fn escape_twice_never_deletes_a_model_sketch_with_the_same_number() {
    let mut h = sketching_after(Place::Sheet, |h| {
        h.app.run("sketch.create", json!({"plane": "XY"})).unwrap();
        h.app.run("sketch.finish", json!({})).unwrap();
    });
    h.app.preferences.escape_twice_finishes_sketch = true;
    let number = crate::sketch_view::tool_sketch(&h.app).expect("a sketch is open").id();
    // Numbers are drawn at random: the model's sketch is given the sheet sketch's.
    let model = h.app.session.doc_mut().features.iter_mut().find(|f| matches!(f.kind, FeatureKind::Sketch { .. })).unwrap();
    model.id = number;
    assert!(h.app.session.doc.sketch(number).is_ok());
    let features = h.app.session.doc.features.len();
    h.run(&json!([{"key": "Escape"}, {"key": "Escape"}, {"frames": 3}])).unwrap();
    assert!(h.app.session.active_sheet_sketch.is_none(), "Esc twice finishes the sketch");
    assert_eq!(h.app.session.doc.features.len(), features);
}

/// A finished sketch is picked by its line on the sheet, and a double-click, the menu's Edit Sketch and
/// its Browser row each open it again; the menu's Delete takes it away and Undo brings it back.
#[test]
fn a_finished_sketch_is_picked_on_the_sheet_and_opened_again() {
    use solidcraft_engine::{Sel, geom::paper::Item};
    for place in PLACES {
        let mut h = sketching(place);
        h.app.ui.show_browser = true;
        // Below the plate: a turned view's label stands above it, and its words are picked before a line.
        h.app.run("sketch.line", json!({"points": [[10, -30], [30, -15]]})).unwrap();
        let sketch = h.app.session.active_sheet_sketch.as_ref().expect("a sketch is open").sketch;
        let finish = |h: &mut Harness| {
            h.app.run("sketch.finish", json!({})).unwrap();
            h.frames_after_preview(4);
        };
        finish(&mut h);
        let sheet = h.app.session.drawing("test").unwrap().sheets[0].id;
        // The middle of the line, on the screen the sheet is shown on now.
        let line = |h: &mut Harness| {
            let shown = solidcraft_engine::drawing_scene::extract(&mut h.app.session, sheet).unwrap();
            let group = shown.scene.groups.iter().find(|group| group.object == sketch).expect("the sketch is drawn");
            let Item::Stroke { path, .. } = &group.items[0] else { panic!("not a line: {:?}", group.items[0]) };
            let (at, size) = ((path[0].start() + path[0].end()) * 0.5, shown.scene.size_mm);
            let paper = crate::scenario::rect_of("sheet:paper").unwrap();
            [paper.left() + paper.width() * (at.x / size.x) as f32, paper.bottom() - paper.height() * (at.y / size.y) as f32]
        };
        let picked = |h: &Harness| -> Vec<u64> {
            h.app.session.selection.iter().filter_map(|s| if let Sel::Drawing { object, .. } = s { Some(*object) } else { None }).collect()
        };
        let editing = |h: &Harness| h.app.session.active_sheet_sketch.as_ref().map(|open| open.sketch);
        let steps = h.app.session.undo.len();

        let at = line(&mut h);
        h.run(&json!([{"click": at}, {"frames": 3}])).unwrap();
        assert_eq!((picked(&h), editing(&h)), (vec![sketch], None), "{place:?}: a click only picks it: {:?}", h.app.session.selection);
        h.run(&json!([{"click": at, "double": true}, {"frames": 4}])).unwrap();
        assert_eq!(editing(&h), Some(sketch), "{place:?}: a double-click opens it");
        finish(&mut h);

        let at = line(&mut h);
        h.run(&json!([{"click": at, "button": "right"}, {"frames": 3}])).unwrap();
        let menu = crate::context_menu::describe(&h.app);
        let rows: Vec<&str> = menu["items"].as_array().unwrap().iter().filter_map(|item| item["label"].as_str()).collect();
        assert_eq!(&rows[..2], ["Edit Sketch", "Delete"], "{place:?}: {rows:?}");
        crate::context_menu::pick(&mut h.app, "Edit Sketch").unwrap();
        h.frames(4);
        assert_eq!(editing(&h), Some(sketch), "{place:?}: the menu's Edit Sketch opens it");
        finish(&mut h);

        let row = format!("drawing:browser:sheet:{}:sketch:{}", ids::encode(sheet), ids::encode(sketch));
        h.run(&json!([{"click": {"handle": row}, "double": true}, {"frames": 4}])).unwrap();
        assert_eq!(editing(&h), Some(sketch), "{place:?}: its Browser row opens it");
        finish(&mut h);
        assert_eq!(h.app.session.undo.len(), steps, "{place:?}: looking changes nothing");

        h.run(&json!([{"click": {"handle": row}, "button": "right"}, {"frames": 3}])).unwrap();
        crate::context_menu::pick(&mut h.app, "Delete").unwrap();
        h.frames(4);
        assert!(h.app.session.drawing("test").unwrap().sheet_sketch(sketch).is_none(), "{place:?}: Delete");
        h.app.run("edit.undo", json!({})).unwrap();
        assert!(h.app.session.drawing("test").unwrap().sheet_sketch(sketch).is_some(), "{place:?}: Undo");
    }
}

/// The fills of the drawing open, as `(id, sketch, paint)`.
fn fills(h: &Harness) -> Vec<(u64, u64, solidcraft_engine::doc::drawing::FillPaint)> {
    h.app.session.drawing("test").unwrap().fills.iter().map(|fill| (fill.id, fill.sketch, fill.paint.clone())).collect()
}

/// The screen point where the open sketch's `(x, y)` lies on the sheet, for use once it is finished.
fn on_page(h: &mut Harness, x: f64, y: f64) -> [f32; 2] {
    let sheet = h.app.session.drawing("test").unwrap().sheets[0].id;
    let shown = solidcraft_engine::drawing_scene::extract(&mut h.app.session, sheet).unwrap();
    let place = shown.sketches[0].place;
    let at = place.map_or(Vec2::new(x, y), |place| place.apply(Vec2::new(x, y)));
    let paper = crate::scenario::rect_of("sheet:paper").unwrap();
    let size = shown.scene.size_mm;
    [paper.left() + paper.width() * (at.x / size.x) as f32, paper.bottom() - paper.height() * (at.y / size.y) as f32]
}

/// The Hatch button fills the closed shape clicked, on the sheet's sketch or a view's: one undo step a
/// click, a double-click one fill. The hole in the shape is a shape of its own. A shape filled already
/// takes the window's paint instead of a second fill, with the line width set there. Beside every shape, a
/// click makes nothing and says why. The window's close button puts the tool away.
#[test]
fn the_hatch_button_fills_the_closed_shape_clicked() {
    use solidcraft_engine::doc::drawing::FillPaint;
    for place in PLACES {
        let mut h = sketching(place);
        h.app.run("sketch.rectangle.two_point", json!({"p0": [0, 0], "p1": [40, 20]})).unwrap();
        h.app.run("sketch.circle.center", json!({"center": [20, 10], "radius": 6})).unwrap();
        let sketch = h.app.session.active_sheet_sketch.as_ref().unwrap().sketch;
        // The button finishes the open sketch first.
        assert!(crate::drawing_workspace::start(&mut h.app, "drawing.hatch"), "{place:?}");
        h.frames_after_preview(4);
        assert!(h.app.session.active_sheet_sketch.is_none() && crate::drawing_workspace::placing_fill(&h.app), "{place:?}");
        let (ring, hole, beside) = (on_page(&mut h, 4.0, 4.0), on_page(&mut h, 20.0, 10.0), on_page(&mut h, 60.0, 50.0));
        let steps = h.app.session.undo.len();

        h.run(&json!([{"move": ring}, {"frames": 3}])).unwrap();
        assert!(fills(&h).is_empty(), "{place:?}: pointing makes nothing");
        h.run(&json!([{"click": ring}, {"frames": 60}])).unwrap();
        let made = fills(&h);
        assert_eq!((made.len(), made[0].1, h.app.session.undo.len()), (1, sketch, steps + 1), "{place:?}");
        assert!(matches!(made[0].2, FillPaint::Hatch { pen_width_mm, .. } if pen_width_mm == 0.25), "{place:?}: {:?}", made[0].2);
        h.run(&json!([{"click": hole, "double": true}, {"frames": 60}])).unwrap();
        assert_eq!((fills(&h).len(), h.app.session.undo.len()), (2, steps + 2), "{place:?}: the hole, once for a double-click");

        h.run(&json!([{"click": beside}, {"frames": 60}])).unwrap();
        assert_eq!((fills(&h).len(), h.app.session.undo.len()), (2, steps + 2), "{place:?}: nothing beside the shapes");
        let said = h.app.status.as_ref().map(|(text, ..)| text.clone()).unwrap_or_default();
        assert_eq!(said, tr!("ui.drawing_fill_tool.no_shape"), "{place:?}");

        h.app.run("drawing.fill.edit", json!({"fill": ids::encode(made[0].0), "paint": {"kind": "solid"}})).unwrap();
        h.frames_after_preview(4);
        h.run(&json!([{"click": ring}, {"frames": 60}])).unwrap();
        let paint = h.app.session.drawing("test").unwrap().sheet_fill(made[0].0).unwrap().paint.clone();
        assert_eq!((fills(&h).len(), &paint), (2, &made[0].2), "{place:?}: a filled shape takes the window's paint");

        // The width set in the window is the next click's, also while it is still being typed.
        type_width(&mut h, "0.5");
        assert_eq!(h.app.session.undo.len(), steps + 4, "{place:?}: with no hatch chosen a width changes none");
        h.run(&json!([{"click": ring}, {"frames": 60}])).unwrap();
        let paint = h.app.session.drawing("test").unwrap().sheet_fill(made[0].0).unwrap().paint.clone();
        assert!(matches!(paint, FillPaint::Hatch { pen_width_mm, .. } if pen_width_mm == 0.5), "{place:?}: {paint:?}");

        assert!(crate::scenario::handle_at("drawing:fill:delete").is_none(), "{place:?}: no hatch to delete");
        h.run(&json!([{"click": {"handle": "dialog:close"}}, {"frames": 3}])).unwrap();
        assert!(!crate::drawing_workspace::placing_fill(&h.app), "{place:?}");
        for _ in 0..5 {
            h.app.run("edit.undo", json!({})).unwrap();
        }
        assert!(fills(&h).is_empty(), "{place:?}: one undo a click");
    }
}

/// The handle of a pattern's tile in the Hatch window: `tile` of the built-in ones, or a pattern of the drawing.
fn tile(section: &str, tile: &str) -> Value {
    json!({"click": {"handle": format!("drawing:fill:pattern:{section}:tile:{tile}")}})
}

/// Types `text` over the Hatch window's line width, and stays in the field.
fn type_width(h: &mut Harness, text: &str) {
    type_in(h, "pen", text);
}

/// Types `text` over the Hatch window's field `pen`, `scale` or `angle`, and stays in it.
fn type_in(h: &mut Harness, field: &str, text: &str) {
    let field = crate::scenario::rect_of(&format!("drawing:fill:{field}")).unwrap_or_else(|| panic!("{field}")).center();
    h.run(&json!([{"click": [field.x, field.y], "double": true}, {"key": "A", "cmd": true}, {"text": text}, {"frames": 3}])).unwrap();
}

/// The names of the lit tiles in the Hatch window, of the patterns that these tests use.
fn lit_tiles(h: &Harness) -> Vec<String> {
    let nodes = &h.output.accesskit_update.as_ref().unwrap().nodes;
    let lit = nodes.iter().filter(|(_, node)| node.toggled() == Some(egui::accesskit::Toggled::True));
    let names = ["Solid", "Lines", "Crossed", "STEEL", "RUBBER", "GRID"];
    lit.filter_map(|(_, node)| node.label()).filter(|label| names.contains(label)).map(str::to_owned).collect()
}

/// The width of the lines of the first hatch; none for a solid one.
fn pen(h: &Harness) -> Option<f64> {
    match &fills(h)[0].2 {
        solidcraft_engine::doc::drawing::FillPaint::Hatch { pen_width_mm, .. } => Some(*pen_width_mm),
        solidcraft_engine::doc::drawing::FillPaint::Solid => None,
    }
}

/// The scale and the angle of the first hatch.
fn scale_and_angle(h: &Harness) -> (f64, f64) {
    match &fills(h)[0].2 {
        solidcraft_engine::doc::drawing::FillPaint::Hatch { scale, angle_deg, .. } => (*scale, *angle_deg),
        solidcraft_engine::doc::drawing::FillPaint::Solid => panic!("a solid fill"),
    }
}

/// The status line's text.
fn status(h: &Harness) -> String {
    h.app.status.as_ref().map(|(text, ..)| text.clone()).unwrap_or_default()
}

/// The last frame's picture between two points of the screen.
fn picture_between(h: &Harness, [low, high]: [[f32; 2]; 2]) -> image::RgbaImage {
    let (picture, per_point) = (h.picture(), h.ctx.pixels_per_point());
    let area = egui::Rect::from_two_pos(pos2(low[0], low[1]), pos2(high[0], high[1]));
    let [x, y, width, height] = [area.left(), area.top(), area.width(), area.height()].map(|v| (v * per_point) as u32);
    image::imageops::crop_imm(&picture, x, y, width.max(1), height.max(1)).to_image()
}

/// Moves the pointer by `by` points from `hand`, with its button as it is, and gives its new place.
fn move_by(h: &mut Harness, hand: egui::Pos2, by: f32) -> egui::Pos2 {
    let hand = hand + egui::vec2(by, 0.0);
    h.frame_with(vec![egui::Event::PointerMoved(hand)]);
    h.frames(2);
    hand
}

/// Presses on the Hatch window's Scale field, to drag it from the point given.
fn press_scale(h: &mut Harness) -> egui::Pos2 {
    let hand = crate::scenario::rect_of("drawing:fill:scale").unwrap().center();
    h.frame_with(vec![egui::Event::PointerMoved(hand), primary(hand, true)]);
    hand
}

/// Lets the button go at `hand`, and waits for the sheet.
fn let_go(h: &mut Harness, hand: egui::Pos2) {
    h.frame_with(vec![primary(hand, false)]);
    h.frames_after_preview(4);
    h.settle();
}

/// A 40 by 20 rectangle at `place`, hatched and its sketch finished: the app, the sketch, the fill, the
/// fill's Browser row and a point of the screen on the fill.
fn hatched(place: Place) -> (Harness, u64, u64, String, [f32; 2]) {
    let mut h = sketching(place);
    h.app.ui.show_browser = true;
    h.app.run("sketch.rectangle.two_point", json!({"p0": [0, 0], "p1": [40, 20]})).unwrap();
    let sketch = h.app.session.active_sheet_sketch.as_ref().unwrap().sketch;
    assert!(crate::drawing_workspace::start(&mut h.app, "drawing.hatch"));
    h.frames_after_preview(4);
    let at = on_page(&mut h, 11.0, 7.0);
    h.run(&json!([{"click": at}, {"frames": 60}, {"key": "Escape"}, {"frames": 60}])).unwrap();
    let [(fill, _, _)] = fills(&h)[..] else { panic!("{place:?}: not one fill") };
    let sheet = h.app.session.drawing("test").unwrap().sheets[0].id;
    h.frames_after_preview(4);
    let row = format!("drawing:browser:sheet:{}:fill:{}", ids::encode(sheet), ids::encode(fill));
    (h, sketch, fill, row, at)
}

/// The labels of the right-click menu that is open.
fn menu_rows(h: &Harness) -> Vec<String> {
    let menu = crate::context_menu::describe(&h.app);
    menu["items"].as_array().unwrap().iter().filter_map(|item| item["label"].as_str().map(str::to_owned)).collect()
}

/// The right-click menu that is open is a hatch's own: its three entries alone, as a list, at the pointer.
fn assert_hatch_menu(h: &Harness, why: &str) {
    assert_eq!(menu_rows(h), ["Edit Hatch", "Pick Another Shape", "Delete"], "{why}");
    let menu = crate::context_menu::describe(&h.app);
    assert_eq!(menu["radial"], json!([]), "{why}: no ring");
    let row = h.widget("Edit Hatch").expect("the menu's first row");
    let [right, down] = [0usize, 1].map(|i| row[i] - menu["at"][i].as_f64().unwrap());
    assert!((0.0..160.0).contains(&right) && (0.0..40.0).contains(&down), "{why}: the first row is {right} right of the pointer and {down} below it");
}

/// The export of a sheet whose hatched sketch isn't shown is refused in the interface's language, with the
/// sketch's name and nothing after it: the hatch is not listed too.
#[test]
fn a_refused_export_of_a_turned_away_hatch_is_all_in_the_interface_language() {
    let (mut h, sketch, ..) = hatched(Place::View("1:1", 0.0));
    let record = h.app.session.drawing("test").unwrap().sheet_sketch(sketch).unwrap().clone();
    edit_view(&mut h, record.owner.view().unwrap(), "drawing:edit:orientation:top");
    let refused = h.app.session.execute("drawing.export", &json!({"sheet": "Sheet 1"})).unwrap_err().to_string();
    let english = tr!("sketch_sheet.not_exported_one", sketch = &record.name);
    let _german = solidcraft_ui_text::scope("de");
    let german = tr!("sketch_sheet.not_exported_one", sketch = &record.name);
    assert_ne!(german, english);
    assert_eq!(crate::i18n::tr_engine_error(&refused), german);
}

/// A placed fill is picked where it is painted. In its window each change of its paint is one undo step at once,
/// and looking changes nothing. The window follows an undo. The short menu of a right-click on it or on its
/// Browser row edits and deletes it, and Delete leaves its sketch. Beside it the sheet's menu is as it was,
/// and with its view selected too the short menu deletes both.
#[test]
fn a_placed_fill_is_picked_edited_and_deleted() {
    use solidcraft_engine::Sel;
    for place in PLACES {
        let (mut h, sketch, fill, row, at) = hatched(place);
        let steps = h.app.session.undo.len();

        h.run(&json!([{"click": at}, {"frames": 60}])).unwrap();
        assert!(
            matches!(h.app.session.selection.as_slice(), [Sel::Drawing { object, .. }] if *object == fill),
            "{place:?}: {:?}",
            h.app.session.selection
        );
        assert_eq!(crate::drawing_workspace::fill_shown(&h.app), Some(fill), "{place:?}: its card");
        assert!(h.app.session.active_sheet_sketch.is_none(), "{place:?}: a click opens the card alone");
        let edit = |h: &mut Harness| {
            h.run(&json!([{"click": at, "button": "right"}, {"frames": 3}])).unwrap();
            assert_hatch_menu(h, &format!("{place:?}: the sheet"));
            crate::context_menu::pick(&mut h.app, "Edit Hatch").unwrap();
            h.frames(4);
        };
        let close = json!([{"click": {"handle": "dialog:close"}}, {"frames": 4}]);
        h.run(&close).unwrap();
        assert_eq!(h.app.session.undo.len(), steps, "{place:?}: looking changes nothing");

        // A width counts when the field is left, by Enter or by a press anywhere else, and Esc drops it.
        edit(&mut h);
        type_width(&mut h, "0,5");
        assert_eq!((pen(&h), h.app.session.undo.len()), (Some(0.25), steps), "{place:?}: still typing");
        h.run(&json!([{"key": "Enter"}, {"frames": 4}])).unwrap();
        assert_eq!((pen(&h), h.app.session.undo.len()), (Some(0.5), steps + 1), "{place:?}: Enter");
        type_width(&mut h, "0.7");
        h.run(&close).unwrap();
        assert_eq!((pen(&h), h.app.session.undo.len()), (Some(0.7), steps + 2), "{place:?}: the close button");
        edit(&mut h);
        type_width(&mut h, "0.9");
        h.run(&json!([{"key": "Escape"}, {"frames": 4}])).unwrap();
        assert_eq!((pen(&h), h.app.session.undo.len()), (Some(0.7), steps + 2), "{place:?}: Esc");
        assert_eq!(crate::drawing_workspace::fill_shown(&h.app), None, "{place:?}: Esc closes the window too");
        // A width that no line has becomes the nearest one that a line can have, and what is no width is dropped.
        edit(&mut h);
        for (typed, width, more) in [("-1", 0.01, 3), ("10,5", 10.0, 4), ("thick", 10.0, 4)] {
            type_width(&mut h, typed);
            h.run(&json!([{"key": "Enter"}, {"frames": 4}])).unwrap();
            assert_eq!((pen(&h), h.app.session.undo.len()), (Some(width), steps + more), "{place:?}: {typed}");
        }

        // A tile counts at its click. Solid has no lines, and the width waits for the next pattern.
        h.run(&json!([tile("basic", "solid"), {"frames": 4}])).unwrap();
        assert_eq!((pen(&h), h.app.session.undo.len()), (None, steps + 5), "{place:?}: Solid");
        assert_eq!(lit_tiles(&h), ["Solid"], "{place:?}");
        h.run(&json!([tile("basic", "cross_hatch"), {"frames": 4}, tile("basic", "cross_hatch"), {"frames": 4}])).unwrap();
        assert_eq!((pen(&h), h.app.session.undo.len()), (Some(10.0), steps + 6), "{place:?}: Crossed, once");
        assert!(h.widget("Line 10.00 mm").is_some(), "{place:?}: the width shown");
        for _ in 0..6 {
            h.app.run("edit.undo", json!({})).unwrap();
        }
        h.frames_after_preview(4);
        assert_eq!((pen(&h), h.app.session.undo.len()), (Some(0.25), steps), "{place:?}");
        assert!(h.widget("Line 0.25 mm").is_some(), "{place:?}: the window follows an undo");
        h.run(&close).unwrap();
        assert_eq!((pen(&h), h.app.session.undo.len()), (Some(0.25), steps), "{place:?}: and keeps it");
        h.app.run("sketch.finish", json!({})).unwrap();
        h.frames_after_preview(4);

        let beside = on_page(&mut h, 60.0, 25.0);
        h.run(&json!([{"click": beside, "button": "right"}, {"frames": 3}])).unwrap();
        let rows = menu_rows(&h);
        assert!(["Base View", "Hatch", "Undo"].iter().all(|label| rows.iter().any(|row| row == label)), "{place:?}: beside it: {rows:?}");
        crate::context_menu::close(&mut h.app);

        let drawing = h.app.session.drawing("test").unwrap();
        if let Some(view) = drawing.sheet_sketch(sketch).unwrap().owner.view() {
            let both = [view, fill].map(|object| Sel::Drawing { drawing: drawing.id, object });
            h.app.run("select.set", json!({"items": both})).unwrap();
            h.run(&json!([{"frames": 3}, {"click": at, "button": "right"}, {"frames": 3}])).unwrap();
            assert_eq!(menu_rows(&h), ["Delete"], "{place:?}: with its view");
            assert_eq!(h.app.session.selection, both, "{place:?}: the right-click keeps both");
            crate::context_menu::close(&mut h.app);
            h.app.run("select.set", json!({"items": []})).unwrap();
        }

        h.run(&json!([{"click": {"handle": row}, "button": "right"}, {"frames": 3}])).unwrap();
        assert_hatch_menu(&h, &format!("{place:?}: the row"));
        crate::context_menu::pick(&mut h.app, "Delete").unwrap();
        h.frames(4);
        assert!(fills(&h).is_empty() && h.app.session.drawing("test").unwrap().sheet_sketch(sketch).is_some(), "{place:?}: Delete");
        h.app.run("edit.undo", json!({})).unwrap();
        assert_eq!(fills(&h).len(), 1, "{place:?}: Undo");
    }
}

/// With the fill's sketch open, a right-click on the fill or on its Browser row offers Edit Hatch and
/// Delete, and none of the sketch's own rows. A line of the sketch and a tool in hand still come first. Delete
/// ends the sketch, its work kept, as every command does that deletes an object of the drawing, and takes the
/// fill alone, in one undo step. So does the Hatch button. Edit Hatch opens the fill's card, and the sketch
/// stays open.
#[test]
fn a_fill_takes_a_right_click_while_its_sketch_is_open() {
    for place in PLACES {
        let (mut h, sketch, fill, row, _) = hatched(place);
        let is_open = |h: &Harness| h.app.session.active_sheet_sketch.as_ref().is_some_and(|open| open.sketch == sketch);
        let open = |h: &mut Harness| {
            h.app.run("drawing.sketch.edit", json!({"sketch": ids::encode(sketch)})).unwrap();
            h.frames_after_preview(4);
            assert!(is_open(h), "{place:?}");
        };
        let on_fill = [("the sheet", at([11.0, 7.0])), ("the row", json!({"handle": row}))];
        let right_click = |h: &mut Harness, target: &Value| h.run(&json!([{"click": target, "button": "right"}, {"frames": 30}])).unwrap();
        open(&mut h);

        // In the fill and a hair from the rectangle's edge, which is what is pointed at.
        right_click(&mut h, &at([13.0, 0.3]));
        let rows = menu_rows(&h);
        assert!(!rows.iter().any(|row| row == "Edit Hatch") && rows.iter().any(|row| row == "Finish Sketch"), "{place:?}: a line: {rows:?}");
        crate::context_menu::close(&mut h.app);

        h.run(&json!([{"start": "sketch.line"}, {"frames": 3}])).unwrap();
        right_click(&mut h, &on_fill[0].1);
        assert!(h.app.viewport.context_menu.is_none() && h.app.tool.is_none() && is_open(&h), "{place:?}: a right-click puts the tool away");

        for (from, target) in &on_fill {
            let steps = h.app.session.undo.len();
            right_click(&mut h, target);
            assert_hatch_menu(&h, &format!("{place:?} {from}"));
            assert!(is_open(&h) && h.app.session.undo.len() == steps, "{place:?} {from}: the menu alone changes nothing");
            crate::context_menu::pick(&mut h.app, "Delete").unwrap();
            h.frames_after_preview(4);
            assert!(fills(&h).is_empty(), "{place:?} {from}: Delete takes the fill");
            assert!(h.app.session.active_sheet_sketch.is_none(), "{place:?} {from}: Delete ends the sketch");
            let kept = h.app.session.drawing("test").unwrap().sheet_sketch(sketch).unwrap().sketch.curves.len();
            assert_eq!((h.app.session.undo.len(), kept), (steps + 1, 4), "{place:?} {from}: the shape stays");
            h.app.run("edit.undo", json!({})).unwrap();
            h.frames_after_preview(4);
            assert_eq!(fills(&h).len(), 1, "{place:?} {from}: Undo");
            open(&mut h);
        }

        // A line drawn below the plate, then `then`: how many undo steps it takes, and the curves kept.
        let draws = |h: &mut Harness, below: f64, then: &dyn Fn(&mut Harness)| {
            let steps = h.app.session.undo.len();
            h.app.run("sketch.line", json!({"points": [[10.0, below], [30.0, below]]})).unwrap();
            h.frames(3);
            then(h);
            h.frames_after_preview(4);
            (h.app.session.undo.len() - steps, h.app.session.drawing("test").unwrap().sheet_sketch(sketch).unwrap().sketch.curves.len())
        };
        let button = draws(&mut h, -30.0, &|h| assert!(crate::drawing_workspace::start(&mut h.app, "drawing.hatch")));
        assert_eq!(button, (1, 5), "{place:?}: the button keeps the line");
        assert!(h.app.session.active_sheet_sketch.is_none(), "{place:?}: the button ends the sketch");
        h.run(&json!([{"key": "Escape"}, {"frames": 4}])).unwrap();
        open(&mut h);
        for (more, (from, target)) in on_fill.iter().enumerate() {
            let edit = |h: &mut Harness| {
                right_click(h, target);
                crate::context_menu::pick(&mut h.app, "Edit Hatch").unwrap();
            };
            assert_eq!(draws(&mut h, -33.0 - 3.0 * more as f64, &edit), (1, 6 + more), "{place:?} {from}: the line is one step");
            assert_eq!(crate::drawing_workspace::fill_shown(&h.app), Some(fill), "{place:?} {from}: the fill's card");
            assert!(is_open(&h), "{place:?} {from}: the sketch stays open");
            h.run(&json!([{"key": "Escape"}, {"frames": 4}])).unwrap();
            assert!(is_open(&h) && crate::drawing_workspace::fill_shown(&h.app).is_none(), "{place:?} {from}: Esc closes the window alone");
        }
    }
}

/// Whether the open sketch took the click on its line: lines, or their middles, and nothing else are selected.
/// At 1:2 a 20 mm line is so short on the sheet that its middle is in reach wherever it is clicked.
fn curves_picked(h: &Harness) -> bool {
    use solidcraft_engine::Sel;
    let picked = &h.app.session.selection;
    !picked.is_empty() && picked.iter().all(|sel| matches!(sel, Sel::SketchCurve { .. } | Sel::SketchMidpoint { .. }))
}

/// Whether sketch `sketch` is the one open on the sheet.
fn sketch_open(h: &Harness, sketch: u64) -> bool {
    h.app.session.active_sheet_sketch.as_ref().is_some_and(|open| open.sketch == sketch)
}

/// Picks Edit Hatch from the right-click menu of `target`.
fn edit_hatch(h: &mut Harness, target: &Value) {
    h.run(&json!([{"click": target, "button": "right"}, {"frames": 3}])).unwrap();
    crate::context_menu::pick(&mut h.app, "Edit Hatch").unwrap();
    h.frames_after_preview(4);
}

/// Edit Hatch, from the menu on the sheet or on the Browser row, and a double-click on either, open the hatch's
/// sketch with the hatch's window. Neither is an undo step. The window's close button and Esc close the window
/// alone.
#[test]
fn edit_hatch_opens_the_sketch_and_the_card_together() {
    use crate::drawing_workspace::fill_shown;
    for place in PLACES {
        let (mut h, sketch, fill, row, at) = hatched(place);
        let steps = h.app.session.undo.len();
        let row = json!({"handle": row});
        let (button, esc) = (json!({"click": {"handle": "dialog:close"}}), json!({"key": "Escape"}));
        for (way, close) in [&button, &esc, &button, &esc].into_iter().enumerate() {
            match way {
                0 => edit_hatch(&mut h, &json!(at)),
                1 => edit_hatch(&mut h, &row),
                2 => h.run(&json!([{"click": at, "double": true}, {"frames": 30}])).unwrap(),
                _ => h.run(&json!([{"click": &row, "double": true}, {"frames": 30}])).unwrap(),
            }
            h.frames_after_preview(4);
            assert!(sketch_open(&h, sketch), "{place:?} {way}: the sketch");
            assert_eq!((fill_shown(&h.app), h.app.session.undo.len()), (Some(fill), steps), "{place:?} {way}: the card, and no step");
            h.run(&json!([close, {"frames": 4}])).unwrap();
            assert_eq!(fill_shown(&h.app), None, "{place:?} {way}: {close} closes the card");
            assert!(sketch_open(&h, sketch) && h.app.session.undo.len() == steps, "{place:?} {way}: {close} leaves the sketch");
            h.app.run("sketch.finish", json!({})).unwrap();
            h.frames_after_preview(4);
        }
    }
}

/// The hatch's card stands beside the Sketch panel and covers none of it, in a small window too.
#[test]
fn the_hatch_card_stands_beside_the_sketch_panel() {
    for (width, height) in [(1280.0_f32, 720.0_f32), (1000.0, 600.0)] {
        let (mut h, sketch, _, row, _) = hatched(Place::Sheet);
        h.call("ui.resize", json!({"width": width, "height": height}));
        h.frames(4);
        edit_hatch(&mut h, &json!({"handle": row}));
        assert!(sketch_open(&h, sketch), "{width}");
        let card = crate::scenario::rect_of("dialog:card").expect("the hatch's card");
        let panel = h.app.viewport.palette_rect.expect("the Sketch panel");
        assert!(!card.intersects(panel), "{width}: the card {card:?} and the Sketch panel {panel:?}");
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
        assert!(window.contains_rect(card), "{width}: the card {card:?} is whole in the window");
    }
}

/// Finish Sketch keeps what was changed in the hatch's window and in the sketch, also a width that is still being
/// typed at the press on it. Cancel Sketch puts both back in one undo step, with the window still open and showing
/// the old line width, and Undo after it brings both changes back with the sketch open.
#[test]
fn cancel_sketch_puts_its_hatch_back_and_finish_keeps_it() {
    use solidcraft_engine::doc::drawing::FillPaint;
    for place in PLACES {
        for (exit, button) in [("sketch.cancel", "sketch_palette:cancel"), ("sketch.finish", "sketch_palette:finish")] {
            let (mut h, sketch, fill, row, _) = hatched(place);
            let row = json!({"handle": row});
            let now = |h: &Harness| {
                let drawing = h.app.session.drawing("test").unwrap();
                let FillPaint::Hatch { pen_width_mm, .. } = drawing.sheet_fill(fill).unwrap().paint else { panic!("{place:?}: not a pattern") };
                (pen_width_mm, drawing.sheet_sketch(sketch).unwrap().sketch.curves.len())
            };
            let steps = h.app.session.undo.len();
            edit_hatch(&mut h, &row);
            h.app.run("sketch.line", json!({"points": [[10.0, -30.0], [30.0, -30.0]]})).unwrap();
            h.frames(3);
            type_width(&mut h, "0.5");
            assert_eq!((now(&h), h.app.session.undo.len()), ((0.25, 5), steps + 1), "{place:?}: still typing");

            h.run(&json!([{"click": {"handle": button}}, {"frames": 4}])).unwrap();
            h.frames_after_preview(4);
            assert!(!sketch_open(&h, sketch), "{place:?} {exit}");
            if exit == "sketch.finish" {
                assert_eq!((now(&h), h.app.session.undo.len()), ((0.5, 5), steps + 2), "{place:?}: Finish keeps everything");
                continue;
            }
            assert_eq!((now(&h), h.app.session.undo.len()), ((0.25, 4), steps + 3), "{place:?}: Cancel puts both back in one step");
            assert_eq!(crate::drawing_workspace::fill_shown(&h.app), Some(fill), "{place:?}: the window stays");
            assert!(h.widget("Line 0.25 mm").is_some(), "{place:?}: the window shows the old width");
            h.app.run("edit.undo", json!({})).unwrap();
            h.frames_after_preview(4);
            assert!(sketch_open(&h, sketch) && now(&h) == (0.5, 5), "{place:?}: Undo after Cancel: {:?}", now(&h));
        }
    }
}

/// With a hatch's card open beside the sketch, a click on another hatch of the sketch shows that one, and a width
/// still being typed is the first one's. A click on a line picks the line and leaves the card. With no card open
/// a click on a hatch opens none.
#[test]
fn a_click_on_another_hatch_shows_it_in_the_card_beside_the_sketch() {
    use crate::drawing_workspace::fill_shown;
    for place in PLACES {
        let (mut h, sketch, [one, two], points) = two_of_three_hatched(place);
        let on = [at([11.0, 7.0]), at([71.0, 7.0])];
        let click = |h: &mut Harness, target: &Value| h.run(&json!([{"click": target}, {"frames": 60}])).unwrap();
        edit_hatch(&mut h, &json!(points[0]));
        assert_eq!(fill_shown(&h.app), Some(one), "{place:?}");
        for (target, shown) in [(&on[1], two), (&on[0], one)] {
            click(&mut h, target);
            assert_eq!(fill_shown(&h.app), Some(shown), "{place:?}: {target}");
            assert!(sketch_open(&h, sketch), "{place:?}: {target}: the sketch stays open");
        }
        let widths = |h: &Harness| {
            [one, two].map(|id| match h.app.session.drawing("test").unwrap().sheet_fill(id).unwrap().paint {
                solidcraft_engine::doc::drawing::FillPaint::Hatch { pen_width_mm, .. } => pen_width_mm,
                solidcraft_engine::doc::drawing::FillPaint::Solid => 0.0,
            })
        };
        type_width(&mut h, "0.5");
        click(&mut h, &on[1]);
        assert_eq!((fill_shown(&h.app), widths(&h)), (Some(two), [0.5, 0.25]), "{place:?}: the width typed is the first one's");
        assert!(h.widget("Line 0.25 mm").is_some(), "{place:?}: the second one's own width shows");
        click(&mut h, &on[0]);
        click(&mut h, &at([64.0, 0.0]));
        assert!(curves_picked(&h), "{place:?}: {:?}", h.app.session.selection);
        assert_eq!(fill_shown(&h.app), Some(one), "{place:?}: the card stays with a line picked");
        h.run(&json!([{"key": "Escape"}, {"frames": 4}])).unwrap();
        assert!(fill_shown(&h.app).is_none() && sketch_open(&h, sketch), "{place:?}: Esc closes the card alone");
        click(&mut h, &on[1]);
        assert_eq!(fill_shown(&h.app), None, "{place:?}: no card was open");
    }
}

/// A hatch whose view shows another side has a sketch that can't be opened: Edit Hatch opens its card alone, and
/// the status line says why the sketch stayed closed.
#[test]
fn edit_hatch_opens_the_card_alone_when_its_sketch_cant_be_opened() {
    let (mut h, sketch, fill, row, _) = hatched(Place::View("1:1", 0.0));
    let view = h.app.session.drawing("test").unwrap().sheet_sketch(sketch).unwrap().owner.view().unwrap();
    edit_view(&mut h, view, "drawing:edit:orientation:top");
    h.app.status = None;
    edit_hatch(&mut h, &json!({"handle": row}));
    assert_eq!(crate::drawing_workspace::fill_shown(&h.app), Some(fill));
    assert!(h.app.session.active_sheet_sketch.is_none());
    assert_eq!(h.app.status.as_ref().map(|status| status.0.as_str()), Some(tr!("sketch_sheet.turned_away")));
}

/// Edit Hatch on a hatch of another sketch finishes the open one, with what was drawn in it kept, and opens the
/// hatch's own sketch with its card.
#[test]
fn edit_hatch_on_another_sketchs_hatch_changes_the_open_sketch() {
    for place in PLACES {
        let (mut h, sketch, fill, row, _) = hatched(place);
        let drawing = h.app.session.drawing("test").unwrap();
        let owner = match drawing.sheet_sketch(sketch).unwrap().owner {
            solidcraft_engine::doc::drawing::Owner::Sheet(id) | solidcraft_engine::doc::drawing::Owner::View(id) => ids::encode(id),
        };
        h.app.run("drawing.sketch.create", json!({"owner": owner})).unwrap();
        h.app.run("sketch.line", json!({"points": [[10.0, -30.0], [30.0, -30.0]]})).unwrap();
        h.frames_after_preview(4);
        let other = h.app.session.active_sheet_sketch.as_ref().unwrap().sketch;
        let steps = h.app.session.undo.len();
        edit_hatch(&mut h, &json!({"handle": row}));
        assert!(sketch_open(&h, sketch), "{place:?}: the hatch's own sketch");
        assert_eq!((crate::drawing_workspace::fill_shown(&h.app), h.app.session.undo.len()), (Some(fill), steps), "{place:?}");
        let kept = h.app.session.drawing("test").unwrap().sheet_sketch(other).map(|record| record.sketch.curves.len());
        assert_eq!(kept, Some(1), "{place:?}: the line drawn is kept");
    }
}

/// Pick Another Shape, from a hatch's menu, works with the sketch open: the clicks are the hatch's while a shape is
/// picked, and the sketch's again afterwards. Esc and a right-click end the picking alone.
#[test]
fn a_hatch_takes_another_shape_with_its_sketch_open() {
    for place in PLACES {
        let (mut h, sketch, [one, _], points) = two_of_three_hatched(place);
        let shape = |h: &Harness| h.app.session.drawing("test").unwrap().sheet_fill(one).unwrap().boundary.clone();
        let (was, steps) = (shape(&h), h.app.session.undo.len());
        let press = |h: &mut Harness| {
            pick_shape(h, &at([11.0, 7.0]));
            assert!(h.widget(tr!("ui.drawing_fill_tool.pick_shape")).is_some(), "{place:?}: picking");
        };
        edit_hatch(&mut h, &json!(points[0]));
        for ends in [json!([{"key": "Escape"}, {"frames": 4}]), json!([{"click": at([41.0, 7.0]), "button": "right"}, {"frames": 4}])] {
            press(&mut h);
            h.run(&ends).unwrap();
            assert!(h.widget(tr!("ui.drawing_fill_tool.pick_shape")).is_none(), "{place:?}: {ends}");
            assert_eq!(crate::drawing_workspace::fill_shown(&h.app), Some(one), "{place:?}: {ends}: the window stays");
            assert!(h.app.viewport.context_menu.is_none(), "{place:?}: {ends}: no menu");
            assert!(sketch_open(&h, sketch) && shape(&h) == was, "{place:?}: {ends}");
        }
        press(&mut h);
        h.run(&json!([{"click": at([41.0, 7.0])}, {"frames": 60}])).unwrap();
        assert!(shape(&h) != was, "{place:?}: the shape clicked");
        assert_eq!(h.app.session.undo.len(), steps + 1, "{place:?}: one step");
        assert!(sketch_open(&h, sketch) && h.app.session.selection.is_empty(), "{place:?}: the sketch took no click");
        h.run(&json!([{"click": at([34.0, 0.0])}, {"frames": 60}])).unwrap();
        assert!(curves_picked(&h), "{place:?}: the sketch's clicks again: {:?}", h.app.session.selection);
    }
}

/// Picks Pick Another Shape from the right-click menu of `target`.
fn pick_shape(h: &mut Harness, target: &Value) {
    h.run(&json!([{"click": target, "button": "right"}, {"frames": 3}])).unwrap();
    crate::context_menu::pick(&mut h.app, "Pick Another Shape").unwrap();
    h.frames_after_preview(4);
}

/// Three 20 by 20 squares in a row at `place`, the first and the last hatched and their sketch finished: the app,
/// the sketch, the two fills and a point of the screen on each square.
fn two_of_three_hatched(place: Place) -> (Harness, u64, [u64; 2], [[f32; 2]; 3]) {
    let mut h = sketching(place);
    for x in [0, 30, 60] {
        h.app.run("sketch.rectangle.two_point", json!({"p0": [x, 0], "p1": [x + 20, 20]})).unwrap();
    }
    let sketch = h.app.session.active_sheet_sketch.as_ref().unwrap().sketch;
    assert!(crate::drawing_workspace::start(&mut h.app, "drawing.hatch"));
    h.frames_after_preview(4);
    let points = [11.0, 41.0, 71.0].map(|x| on_page(&mut h, x, 7.0));
    h.run(&json!([{"click": points[0]}, {"frames": 60}])).unwrap();
    let one = fills(&h)[0].0;
    h.run(&json!([{"click": points[2]}, {"frames": 60}, {"key": "Escape"}, {"frames": 60}])).unwrap();
    let was = fills(&h);
    assert_eq!(was.len(), 2, "{place:?}");
    let two = was.iter().find(|fill| fill.0 != one).unwrap().0;
    (h, sketch, [one, two], points)
}

/// Pick Another Shape in a fill's menu opens its window and gives the fill the closed shape clicked next, of its
/// own sketch, in one undo step and with its paint kept. Esc and a right-click keep the shape and the window. A
/// shape another fill has is refused. A fill that lost its shape has the same as a button in its window.
#[test]
fn a_fill_takes_another_shape_of_its_sketch() {
    for place in PLACES {
        let (mut h, sketch, [one, two], [first, second, third]) = two_of_three_hatched(place);
        let beside = on_page(&mut h, 25.0, 7.0);
        let was = fills(&h);
        // As they were made: the drawing keeps them in the order of their random ids.
        let shapes = |h: &Harness| [one, two].map(|id| h.app.session.drawing("test").unwrap().sheet_fill(id).unwrap().boundary.clone());
        let before = shapes(&h);
        let steps = h.app.session.undo.len();
        let button = tr!("ui.drawing_fill_tool.change_shape");
        // The window opens the sketch too, which this test does without.
        let press = |h: &mut Harness| {
            crate::drawing_workspace::fill::pick_another_shape(&mut h.app, one);
            h.app.run("sketch.finish", json!({})).unwrap();
            h.frames_after_preview(4);
        };
        let picking = |h: &Harness| crate::drawing_workspace::placing_fill(&h.app);

        for keeps in [json!([{"key": "Escape"}, {"frames": 3}]), json!([{"click": second, "button": "right"}, {"frames": 3}])] {
            press(&mut h);
            assert!(picking(&h) && h.widget(tr!("ui.drawing_fill_tool.pick_shape")).is_some(), "{place:?}");
            h.run(&keeps).unwrap();
            assert!(!picking(&h) && crate::drawing_workspace::fill_shown(&h.app) == Some(one), "{place:?}: {keeps}: the window stays");
            assert!(h.widget(button).is_none(), "{place:?}: no button while it has its shape");
        }
        press(&mut h);
        for (at, why) in [(beside, tr!("ui.drawing_fill_tool.no_shape")), (third, tr!("ui.drawing_fill_tool.taken"))] {
            h.run(&json!([{"click": at}, {"frames": 60}])).unwrap();
            let said = h.app.status.as_ref().map(|(text, ..)| text.clone()).unwrap_or_default();
            assert_eq!((said.as_str(), picking(&h)), (why, true), "{place:?}");
        }
        assert_eq!((shapes(&h), h.app.session.undo.len()), (before.clone(), steps), "{place:?}: nothing changed yet");

        h.run(&json!([{"click": second}, {"frames": 60}])).unwrap();
        let now = shapes(&h);
        assert_eq!((fills(&h), h.app.session.undo.len()), (was.clone(), steps + 1), "{place:?}: the same fill and paint, one step");
        assert!(!before.contains(&now[0]) && now[1] == before[1] && !picking(&h), "{place:?}");

        h.app.run("drawing.sketch.edit", json!({"sketch": ids::encode(sketch)})).unwrap();
        h.app.run("sketch.delete", json!({"entities": [now[0].outer[0]]})).unwrap();
        h.app.run("sketch.finish", json!({})).unwrap();
        h.frames_after_preview(4);
        h.run(&json!([{"click": second}, {"frames": 60}])).unwrap();
        assert!(h.widget(tr!("ui.drawing_fill_tool.lost")).is_some(), "{place:?}: the window says the shape is gone");
        h.run(&json!([{"widget": button}, {"frames": 3}])).unwrap();
        assert!(picking(&h), "{place:?}: the button picks another");
        h.run(&json!([{"click": first}, {"frames": 60}])).unwrap();
        assert_eq!(shapes(&h), before, "{place:?}: mended with the first shape");
        assert!(h.widget(tr!("ui.drawing_fill_tool.lost")).is_none(), "{place:?}");
    }
}

/// The Hatch window says when the sheet has no sketch to fill.
#[test]
fn the_hatch_card_says_what_it_needs() {
    let mut h = sketching(Place::Sheet);
    h.app.run("sketch.cancel", json!({})).unwrap();
    assert!(crate::drawing_workspace::start(&mut h.app, "drawing.hatch"));
    h.frames_after_preview(4);
    let none = tr!("ui.drawing_fill_tool.no_sketch", command = tr!("cmd.drawing.sheet_sketch"));
    assert!(h.widget(&none).is_some(), "{none}");
}

/// The window lists the built-in patterns, and the drawing's own under a heading of their own once it has some.
/// A saved copy of a built-in is that built-in and isn't listed twice, and one tile is lit. The search leaves the
/// patterns with that name. "From file" adds a file's patterns: a pattern alone in its file is the hatch's at
/// once, and of several none is. A pattern goes by its own right-click menu, unless a hatch uses it.
#[test]
fn the_hatch_window_lists_the_patterns_and_takes_more_from_a_file() {
    use solidcraft_engine::doc::drawing::FillPaint;
    let (mut h, _, fill, row, _) = hatched(Place::Sheet);
    edit_hatch(&mut h, &json!({"handle": row}));
    let shown = |handle: &str| crate::scenario::handle_at(&format!("drawing:fill:pattern:{handle}")).is_some();
    assert!(shown("basic") && shown("basic:tile:solid") && shown("basic:tile:lines_45") && shown("basic:tile:cross_hatch"));
    assert!(!shown("drawing"), "Lines in the drawing is Lines, not a pattern of its own");
    assert_eq!(lit_tiles(&h), ["Lines"]);

    let from_file = |h: &mut Harness, name: &str, text: &str| {
        std::fs::write(h.dir.join(name), text).unwrap();
        h.run(&json!([{"choose_file": name}, {"click": {"handle": "drawing:fill:pattern:basic:add"}}, {"frames": 6}])).unwrap();
    };
    let own = |h: &Harness| -> Vec<(String, String)> {
        let drawing = h.app.session.drawing("test").unwrap();
        drawing.patterns.iter().map(|saved| (saved.pattern.name.clone(), ids::encode(saved.id))).filter(|(name, _)| name != "LINES_45").collect()
    };
    let uses = |h: &Harness| match h.app.session.drawing("test").unwrap().sheet_fill(fill).unwrap().paint {
        FillPaint::Hatch { pattern, .. } => ids::encode(pattern),
        FillPaint::Solid => String::new(),
    };
    from_file(&mut h, "steel.pat", "*STEEL, Example\n45, 0,0, 0,3\n45, 1,0, 0,3\n");
    let steel = own(&h);
    assert_eq!((steel.len(), uses(&h)), (1, steel[0].1.clone()), "one pattern: taken at once");
    from_file(&mut h, "two.pat", "*RUBBER, Example\n45, 0,0, 0,3, 3,-1\n*GRID, Example\n0, 0,0, 0,5\n90, 0,0, 0,5\n");
    assert_eq!((own(&h).len(), uses(&h)), (3, steel[0].1.clone()), "several patterns: the hatch keeps its own");
    assert_eq!(lit_tiles(&h), ["STEEL"]);
    assert!(shown("drawing") && own(&h).iter().all(|(_, id)| shown(&format!("drawing:tile:{id}"))), "listed");
    let before = own(&h);
    from_file(&mut h, "bad.pat", "no pattern\n");
    assert!(own(&h) == before && h.app.status.as_ref().is_some_and(|status| status.2), "a file without a pattern says so");

    h.run(&json!([{"click": {"handle": "drawing:fill:pattern:search"}}, {"text": "rub"}, {"frames": 4}])).unwrap();
    let left = before.iter().filter(|(_, id)| shown(&format!("drawing:tile:{id}"))).map(|(name, _)| name.as_str()).collect::<Vec<_>>();
    assert_eq!(left, ["RUBBER"]);
    assert!(!shown("basic"), "a heading with nothing found goes");
    h.run(&json!([{"key": "A", "cmd": true}, {"key": "Backspace"}, {"frames": 4}])).unwrap();

    let delete = |h: &mut Harness, name: &str| {
        let id = before.iter().find(|(own, _)| own == name).unwrap().1.clone();
        let tile = json!({"handle": format!("drawing:fill:pattern:drawing:tile:{id}")});
        h.run(&json!([{"click": tile, "button": "right"}, {"frames": 4}, {"click": {"handle": "menu:delete"}}, {"frames": 6}])).unwrap();
    };
    delete(&mut h, "STEEL");
    let said = h.app.status.as_ref().map(|status| status.0.clone()).unwrap_or_default();
    assert_eq!((own(&h).len(), said.as_str()), (3, tr!("ui.drawing_fill_tool.pattern_in_use")), "in use");
    delete(&mut h, "GRID");
    assert_eq!(own(&h).iter().map(|(name, _)| name.as_str()).filter(|name| *name == "GRID").count(), 0, "gone");
    assert_eq!((own(&h).len(), fills(&h).len()), (2, 1), "and nothing else");
}

/// Del with a pattern's tile in hand is the pattern's, never the selected hatch's: a pattern that no hatch uses
/// goes, and one in use stays and says so. After a pattern is gone the list keeps the keyboard, so one more Del
/// isn't the hatch's either.
#[test]
fn del_on_a_patterns_tile_never_deletes_the_hatch() {
    let (mut h, _, fill, row, _) = hatched(Place::Sheet);
    edit_hatch(&mut h, &json!({"handle": row}));
    std::fs::write(h.dir.join("two.pat"), "*RUBBER, Example\n45, 0,0, 0,3, 3,-1\n*GRID, Example\n0, 0,0, 0,5\n90, 0,0, 0,5\n").unwrap();
    h.run(&json!([{"choose_file": "two.pat"}, {"click": {"handle": "drawing:fill:pattern:basic:add"}}, {"frames": 6}])).unwrap();
    let own = |h: &Harness| -> Vec<String> {
        let drawing = h.app.session.drawing("test").unwrap();
        let own = drawing.patterns.iter().filter(|saved| !["LINES_45", "CROSS_HATCH"].contains(&saved.pattern.name.as_str()));
        own.map(|saved| ids::encode(saved.id)).collect()
    };
    let before = own(&h);
    let [first, second] = &before[..] else { panic!("the file's two patterns") };
    // A click gives the hatch the pattern, so this one is in use.
    h.run(&json!([tile("drawing", first), {"frames": 4}, {"key": "Delete"}, {"frames": 4}])).unwrap();
    let said = h.app.status.as_ref().map(|status| status.0.clone()).unwrap_or_default();
    assert_eq!(said, tr!("ui.drawing_fill_tool.pattern_in_use"));
    assert_eq!((own(&h).len(), fills(&h).len()), (2, 1), "in use: both stay");
    h.run(&json!([{"key": "ArrowRight"}, {"frames": 2}, {"key": "Delete"}, {"frames": 4}])).unwrap();
    assert_eq!(own(&h), std::slice::from_ref(first), "the pattern beside it goes: {second}");
    assert_eq!(fills(&h).iter().map(|made| made.0).collect::<Vec<_>>(), [fill], "the hatch stays");
    assert_eq!(crate::drawing_workspace::fill_shown(&h.app), Some(fill), "with its window");
    // The keyboard is on the pattern before it now, which is in use.
    let painted = fills(&h);
    h.run(&json!([{"key": "Delete"}, {"frames": 4}])).unwrap();
    assert_eq!((own(&h).len(), fills(&h)), (1, painted), "one more Del takes nothing");
    // The last one goes by its right-click menu. The first basic pattern takes the keyboard and nothing else.
    let last = tile("drawing", first)["click"].clone();
    h.run(&json!([tile("basic", "cross_hatch"), {"frames": 4}, {"click": last, "button": "right"}, {"frames": 4}])).unwrap();
    let painted = fills(&h);
    h.run(&json!([{"click": {"handle": "menu:delete"}}, {"frames": 6}])).unwrap();
    assert!(own(&h).is_empty(), "no pattern of the drawing's own is left");
    h.run(&json!([{"key": "Delete"}, {"frames": 4}])).unwrap();
    assert_eq!(fills(&h), painted, "the hatch stays, with its paint");
    assert_eq!(lit_tiles(&h), ["Crossed"]);
}

/// The Undo and Redo keys reach the drawing while a control that takes no text has the keyboard, as a pattern's tile
/// does after a click. A field being typed in keeps them for its own text.
#[test]
fn undo_keys_reach_the_drawing_from_a_tile_and_not_from_a_field() {
    let (mut h, _, _, row, _) = hatched(Place::Sheet);
    edit_hatch(&mut h, &json!({"handle": row}));
    let undo = json!([{"key": "Z", "cmd": true}, {"frames": 4}]);
    let (lines, steps) = (fills(&h), h.app.session.undo.len());
    h.run(&json!([tile("basic", "cross_hatch"), {"frames": 4}])).unwrap();
    let crossed = fills(&h);
    assert!(crossed != lines && h.app.session.undo.len() == steps + 1, "the tile paints the hatch in one step");
    assert!(h.ctx.egui_wants_keyboard_input() && !h.ctx.text_edit_focused(), "and has the keyboard");
    h.run(&undo).unwrap();
    assert_eq!((fills(&h), h.app.session.undo.len()), (lines, steps), "Ctrl+Z takes the pattern back");
    h.run(&json!([{"key": "Y", "cmd": true}, {"frames": 4}])).unwrap();
    assert_eq!((&fills(&h), h.app.session.undo.len()), (&crossed, steps + 1), "Ctrl+Y brings it again");

    h.run(&json!([{"click": {"handle": "drawing:fill:pattern:search"}}, {"text": "li"}, {"frames": 4}])).unwrap();
    h.run(&undo).unwrap();
    assert_eq!((&fills(&h), h.app.session.undo.len()), (&crossed, steps + 1), "in the search field it is the text's");
    type_width(&mut h, "0.5");
    h.run(&undo).unwrap();
    assert_eq!((&fills(&h), h.app.session.undo.len(), h.app.session.redo.len()), (&crossed, steps + 1, 0), "in a width being typed too");
    assert_eq!(lit_tiles(&h), ["Crossed"]);
}

/// With a spline half drawn on the sheet, the Undo key gives back its last point also while a button has the keyboard.
#[test]
fn an_undo_key_gives_back_a_spline_point_while_a_button_has_the_keyboard() {
    let mut h = sketching(Place::Sheet);
    let steps = h.app.session.undo.len();
    let points = [[10.0, 10.0], [30.0, 25.0]].map(|point| on_screen(&mut h, point)).map(|at| json!({"click": [at.x, at.y]}));
    h.run(&json!([{"start": "sketch.spline.fit_point"}, {"frames": 2}, &points[0], &points[1], {"frames": 2}])).unwrap();
    let placed = |h: &Harness| h.app.tool.as_ref().map(|tool| tool.pts.len());
    assert_eq!(placed(&h), Some(2));
    h.ctx.memory_mut(|memory| memory.request_focus(egui::Id::new("a button")));
    h.run(&json!([{"key": "Z", "cmd": true}])).unwrap();
    assert_eq!((placed(&h), h.app.session.undo.len()), (Some(1), steps), "one point back, and no step of the drawing");
}

/// A pattern file that is chosen late goes to the drawing it was asked for, or nowhere, and its one pattern to the
/// hatch whose window asked, not to the one shown by then.
#[test]
fn a_pattern_file_chosen_late_paints_only_the_hatch_it_was_asked_for() {
    use std::{cell::RefCell, rc::Rc, task::Poll};
    for other_drawing in [false, true] {
        let (mut h, _, [one, two], points) = two_of_three_hatched(Place::Sheet);
        edit_hatch(&mut h, &json!(points[0]));
        let drawing = h.app.session.open_drawing.unwrap();
        let file = h.dir.join("steel.pat");
        std::fs::write(&file, "*STEEL, Example\n45, 0,0, 0,3\n").unwrap();
        let chosen: Rc<RefCell<Option<String>>> = Rc::default();
        let answer = chosen.clone();
        h.app.services.pick_file = Some(Box::new(move |_, _| {
            let answer = answer.clone();
            Box::pin(std::future::poll_fn(move |_| answer.borrow_mut().take().map_or(Poll::Pending, |path| Poll::Ready(Some(path)))))
        }));
        h.run(&json!([{"click": {"handle": "drawing:fill:pattern:basic:add"}}])).unwrap();
        h.frames(2);
        assert!(h.app.file_picker_busy(), "the file is still to be chosen");
        let was = fills(&h);
        if other_drawing {
            h.app.session.execute("drawing.create", &json!({})).unwrap();
            assert_ne!(h.app.session.open_drawing, Some(drawing));
        } else {
            h.app.session.selection = vec![Sel::Drawing { drawing, object: two }];
            h.frames(3);
            assert_eq!(crate::drawing_workspace::fill_shown(&h.app), Some(two), "another hatch's window by now, not {one}'s");
        }
        *chosen.borrow_mut() = Some(file.to_string_lossy().into_owned());
        h.frames(4);
        assert!(!h.app.file_picker_busy(), "chosen");
        let steel = |h: &Harness| h.app.session.drawing("test").unwrap().patterns.iter().any(|saved| saved.pattern.name == "STEEL");
        if other_drawing {
            assert!(!steel(&h), "the other drawing doesn't take it");
            h.app.session.execute("drawing.open", &json!({"drawing": ids::encode(drawing)})).unwrap();
        }
        assert_eq!(steel(&h), !other_drawing, "the drawing has the pattern unless it was left");
        assert_eq!(fills(&h), was, "and each hatch its own paint");
    }
}

/// Scale and Angle are typed beside the line width, each one undo step. The hatch keeps the number typed, the
/// angle its sign, and one beyond a whole turn loses the turns once the field is left. Lines that touch are said
/// to, until the pen is thinner. A scale with too many lines is refused in plain words and leaves the hatch.
#[test]
fn a_hatchs_scale_and_angle_are_typed_in_its_window() {
    for place in PLACES {
        let (mut h, .., at) = hatched(place);
        h.run(&json!([{"click": at}, {"frames": 60}])).unwrap();
        let steps = h.app.session.undo.len();
        let enter = |h: &mut Harness| {
            h.run(&json!([{"key": "Enter"}, {"frames": 3}])).unwrap();
            h.frames_after_preview(4);
        };
        type_in(&mut h, "scale", "0.0625");
        assert_eq!((scale_and_angle(&h), h.app.session.undo.len()), ((1.0, 0.0), steps), "{place:?}: still typing");
        enter(&mut h);
        assert_eq!((scale_and_angle(&h), h.app.session.undo.len()), ((0.0625, 0.0), steps + 1), "{place:?}");
        assert!(h.widget("Scale 0.0625").is_some(), "{place:?}: the whole number");
        for (typed, kept) in [("-45", -45.0), ("400", 40.0), ("-360", -360.0)] {
            type_in(&mut h, "angle", typed);
            enter(&mut h);
            assert_eq!(scale_and_angle(&h), (0.0625, kept), "{place:?}: {typed}");
        }
        assert_eq!(h.app.session.undo.len(), steps + 4, "{place:?}");

        let touch = tr!("ui.drawing_fill_tool.lines_touch");
        assert!(h.widget(touch).is_some(), "{place:?}: 0.0625 mm apart with a pen of 0.25");
        type_width(&mut h, "0.05");
        enter(&mut h);
        assert!(h.widget(touch).is_none(), "{place:?}: a thinner pen");

        type_in(&mut h, "scale", "0.001");
        enter(&mut h);
        assert_eq!((scale_and_angle(&h), h.app.session.undo.len()), ((0.0625, -360.0), steps + 5), "{place:?}: refused");
        assert_eq!(status(&h), tr!("ui.drawing_fill_tool.too_many_lines"), "{place:?}");
        assert!(h.widget("Scale 0.0625").is_some(), "{place:?}: the window shows what the hatch has");
        type_in(&mut h, "scale", "3");
        h.run(&json!([{"key": "Escape"}, {"frames": 4}])).unwrap();
        assert_eq!((scale_and_angle(&h), h.app.session.undo.len()), ((0.0625, -360.0), steps + 5), "{place:?}: Esc drops it");
    }
}

/// While Scale is dragged the hatch on the sheet follows and the drawing stays as it is; letting go is one undo
/// step. Dragged to too many lines, the last hatch that could be drawn stays on the sheet with the window's words,
/// and letting go there keeps the old hatch.
#[test]
fn a_hatch_follows_a_drag_of_its_scale_in_one_undo_step() {
    for place in [Place::Sheet, Place::View("1:2", 17.5)] {
        let (mut h, .., at) = hatched(place);
        h.run(&json!([{"click": at}, {"frames": 60}])).unwrap();
        let steps = h.app.session.undo.len();
        let inside = [on_page(&mut h, 8.0, 6.0), on_page(&mut h, 32.0, 14.0)];
        let shown = |h: &Harness| picture_between(h, inside);
        let resting = shown(&h);
        let mut hand = press_scale(&mut h);
        for _ in 0..4 {
            hand = move_by(&mut h, hand, 30.0);
        }
        assert_eq!((scale_and_angle(&h), h.app.session.undo.len()), ((1.0, 0.0), steps), "{place:?}: still dragged");
        assert!(shown(&h) != resting, "{place:?}: the sheet follows");
        let_go(&mut h, hand);
        let (scale, _) = scale_and_angle(&h);
        assert!((2.0..4.0).contains(&scale), "{place:?}: {scale}");
        assert_eq!(h.app.session.undo.len(), steps + 1, "{place:?}: one step");

        let mut hand = press_scale(&mut h);
        for _ in 0..2 {
            hand = move_by(&mut h, hand, -50.0);
        }
        let last = shown(&h);
        let hand = move_by(&mut h, hand, -3000.0);
        assert!(h.widget(tr!("ui.drawing_fill_tool.too_many_lines")).is_some(), "{place:?}: the window says why");
        assert!(shown(&h) == last, "{place:?}: the last one that could be drawn");
        let_go(&mut h, hand);
        assert_eq!((scale_and_angle(&h).0, h.app.session.undo.len()), (scale, steps + 1), "{place:?}: the old hatch");
        assert_eq!(status(&h), tr!("ui.drawing_fill_tool.too_many_lines"), "{place:?}");
    }
}

/// Esc in the middle of a drag brings the old hatch back at once, without an undo step. The button is still down:
/// moving on and letting go change nothing more.
#[test]
fn esc_in_a_drag_of_a_hatchs_scale_brings_the_old_one_back() {
    let (mut h, _, fill, _, at) = hatched(Place::Sheet);
    h.run(&json!([{"click": at}, {"frames": 60}])).unwrap();
    let inside = [on_page(&mut h, 8.0, 6.0), on_page(&mut h, 32.0, 14.0)];
    let (resting, steps) = (picture_between(&h, inside), h.app.session.undo.len());
    let hand = press_scale(&mut h);
    let hand = move_by(&mut h, hand, 90.0);
    assert!(picture_between(&h, inside) != resting, "the sheet follows");
    h.run(&json!([{"key": "Escape"}, {"frames": 3}])).unwrap();
    assert_eq!((scale_and_angle(&h), h.app.session.undo.len()), ((1.0, 0.0), steps), "at Esc");
    let hand = move_by(&mut h, hand, 60.0);
    assert_eq!((scale_and_angle(&h), h.app.session.undo.len()), ((1.0, 0.0), steps), "moved on");
    let_go(&mut h, hand);
    assert_eq!((scale_and_angle(&h), h.app.session.undo.len()), ((1.0, 0.0), steps), "let go");
    let drawing = h.app.session.drawing("test").unwrap().id;
    h.app.session.selection = vec![solidcraft_engine::Sel::Drawing { drawing, object: fill }];
    h.frames(6);
    assert!(h.widget(&format!("{} 1", tr!("ui.drawing_fill_tool.scale"))).is_some(), "its window shows the old scale");
    assert!(picture_between(&h, inside) == resting, "the old hatch is on the sheet");
}

/// The drawing shown in two views side by side, of two sheets or twice of the same one. A drag in the Hatch window
/// changes the hatch where it is and no other sheet, and the window's words stay from frame to frame, in a drag
/// and at rest.
#[test]
fn another_view_beside_it_leaves_a_drag_of_a_hatch_alone() {
    for same in [false, true] {
        let (mut h, _, fill, ..) = hatched(Place::Sheet);
        h.call("ui.resize", json!({"width": 1600, "height": 1000}));
        h.app.preferences.design_sub_tab_sheets = true;
        let drawing = h.app.session.drawing("test").unwrap();
        let (drawing, sheet, size) = (drawing.id, drawing.sheets[0].id, drawing.sheets[0].sheet.size_mm().unwrap());
        let other = if same {
            sheet
        } else {
            let added = h.app.run("drawing.sheet.add", json!({"name": "Detail"})).unwrap();
            ids::decode(added["sheet"].as_str().unwrap()).unwrap()
        };
        let first = crate::sheet_views::open_in(&mut h.app, drawing, sheet, false).unwrap();
        let second = crate::sheet_views::open_in(&mut h.app, drawing, other, true).unwrap();
        assert!(first != second && crate::documents::view_activate(&mut h.app, first));
        assert!(crate::documents::change_views(&mut h.app, |views| views.show_beside(second, solidcraft_views::Edge::Right)));
        h.frames_after_preview(4);
        h.settle();
        h.app.session.selection = vec![solidcraft_engine::Sel::Drawing { drawing, object: fill }];
        h.frames(6);
        assert_eq!(crate::drawing_workspace::fill_shown(&h.app), Some(fill), "same {same}: the window is open");

        let [here, beside] = [first, second].map(|view| {
            let paper = crate::scenario::rect_of(&format!("sheet:paper:{view}")).expect("both views are drawn");
            [(8.0, 6.0), (32.0, 14.0)]
                .map(|(x, y)| [paper.left() + paper.width() * x / size.x as f32, paper.bottom() - paper.height() * y / size.y as f32])
        });
        let resting = [here, beside].map(|area| picture_between(&h, area));
        let mut hand = press_scale(&mut h);
        for _ in 0..4 {
            hand = move_by(&mut h, hand, 30.0);
        }
        assert!(picture_between(&h, here) != resting[0], "same {same}: the hatch follows");
        assert_eq!(picture_between(&h, beside) != resting[1], same, "same {same}: only a view of this sheet does");
        // Let go: the old hatch isn't shown again on the way to the new one.
        h.frame_with(vec![primary(hand, false)]);
        for frame in 0..6 {
            h.frames(1);
            assert!(picture_between(&h, here) != resting[0], "same {same}, frame {frame}: after the drag");
        }
        h.frames_after_preview(4);
        h.settle();
        let kept = scale_and_angle(&h);
        assert!(kept.0 > 1.0, "same {same}: {kept:?}");

        let hand = press_scale(&mut h);
        let hand = move_by(&mut h, hand, -3000.0);
        for frame in 0..4 {
            h.frames(1);
            assert!(h.widget(tr!("ui.drawing_fill_tool.too_many_lines")).is_some(), "same {same}, frame {frame}: in the drag");
        }
        let_go(&mut h, hand);
        assert_eq!(scale_and_angle(&h), kept, "same {same}: refused");

        let paint = json!({"kind": "builtin_hatch", "pattern": "lines_45", "pen_width_mm": 0.25, "scale": 1000, "angle_deg": 90});
        h.app.run("drawing.fill.edit", json!({"fill": ids::encode(fill), "paint": paint})).unwrap();
        h.frames_after_preview(4);
        h.settle();
        for frame in 0..4 {
            h.frames(1);
            assert!(h.widget(tr!("ui.drawing_fill_tool.no_lines")).is_some(), "same {same}, frame {frame}: at rest");
        }
    }
}

/// A hatch that has too many lines once its view is larger shows a box with the words in its place on the sheet.
/// It can still be picked there, its window says the same, and an export is refused in the interface's language.
/// Undo takes the box away.
#[test]
fn a_hatch_that_cant_be_drawn_shows_a_box_that_says_why() {
    let (mut h, sketch, fill, ..) = hatched(Place::View("1:2", 0.0));
    let paint = json!({"kind": "builtin_hatch", "pattern": "lines_45", "pen_width_mm": 0.25, "scale": 0.003});
    h.app.run("drawing.fill.edit", json!({"fill": ids::encode(fill), "paint": paint})).unwrap();
    let view = h.app.session.drawing("test").unwrap().sheet_sketch(sketch).unwrap().owner.view().unwrap();
    let words = format!("sheet:fill:{}:state", ids::encode(fill));
    let settle = |h: &mut Harness| {
        h.frames_after_preview(4);
        h.settle();
        h.frames(2);
    };
    settle(&mut h);
    assert!(crate::scenario::rect_of(&words).is_none(), "drawn at 1:2");
    h.app.run("drawing.view.edit", json!({"view": ids::encode(view), "set": {"scale": "1:1"}})).unwrap();
    settle(&mut h);
    assert!(crate::scenario::rect_of(&words).is_some(), "the box and its words");
    let at = on_page(&mut h, 11.0, 7.0);
    h.run(&json!([{"click": at}, {"frames": 60}])).unwrap();
    assert_eq!(crate::drawing_workspace::fill_shown(&h.app), Some(fill), "it can be picked");
    assert!(h.widget(tr!("ui.drawing_fill_tool.too_many_lines")).is_some(), "its window says why");

    let refused = h.app.session.execute("drawing.export", &json!({"sheet": "Sheet 1"})).unwrap_err().to_string();
    {
        let _german = solidcraft_ui_text::scope("de");
        let german = crate::i18n::tr_engine_error(&refused);
        let start = tr!("ui.drawing_fill_tool.not_exported_one", place = "Sheet 1, ");
        assert!(german.starts_with(start.split("Sheet 1, ").next().unwrap()) && german.contains("Sheet 1, "), "{german}");
        assert!(!german.contains("drawn"), "{german}");
    }
    h.app.run("edit.undo", json!({})).unwrap();
    settle(&mut h);
    assert!(crate::scenario::rect_of(&words).is_none(), "drawn again");
}

/// The three fields and the bin stand beside each other in the window's bottom row and never overlap, in every
/// language and with long numbers. A new hatch, with the drawing's thin line, has room for the three whole names.
#[test]
fn the_hatch_windows_fields_and_bin_never_overlap() {
    let (mut h, _, fill, _, at) = hatched(Place::Sheet);
    h.run(&json!([{"click": at}, {"frames": 60}])).unwrap();
    assert_eq!((pen(&h), scale_and_angle(&h)), (Some(0.25), (1.0, 0.0)), "a new hatch");
    let mut cut = Vec::new();
    for (width, scale, angle) in [(0.25, 1.0, 0.0), (0.125, 0.0625, -45.0), (0.125, 0.123456789, -359.99)] {
        let paint = json!({"kind": "builtin_hatch", "pattern": "lines_45", "pen_width_mm": width, "scale": scale, "angle_deg": angle});
        h.app.run("drawing.fill.edit", json!({"fill": ids::encode(fill), "paint": paint})).unwrap();
        for language in ["en", "ar", "he", "ja", "vi", "zh", "de", "ko", "hi"] {
            let _language = solidcraft_ui_text::scope(language);
            h.frames(3);
            let rects = ["pen", "scale", "angle", "delete"].map(|key| crate::scenario::rect_of(&format!("drawing:fill:{key}")).unwrap());
            for (one, next) in rects.iter().zip(&rects[1..]) {
                assert!(one.right() <= next.left() && one.width() > 20.0, "{language} at {scale}, {angle}: {rects:?}");
            }
            if (scale, angle) == (1.0, 0.0) {
                let [line, scale, angle] = [tr!("ui.drawing_fill_tool.pen"), tr!("ui.drawing_fill_tool.scale"), tr!("ui.drawing_fill_tool.angle")];
                // A decimal comma or point, as the language writes it.
                let whole = [vec![format!("{line} 0.25 mm"), format!("{line} 0,25 mm")], vec![format!("{scale} 1")], vec![format!("{angle} 0°")]];
                if !whole.iter().all(|shown| shown.iter().any(|text| h.widget(text).is_some())) {
                    cut.push((language, rects.map(|rect| rect.width())));
                }
            }
        }
    }
    assert!(cut.is_empty(), "a name is cut in a new hatch's window: {cut:?}");
}

/// Esc while a width is typed for the hatches to come puts the tool away, and the width with it.
#[test]
fn esc_while_filling_drops_the_width_being_typed() {
    let mut h = sketching(Place::Sheet);
    h.app.run("sketch.rectangle.two_point", json!({"p0": [0, 0], "p1": [40, 20]})).unwrap();
    assert!(crate::drawing_workspace::start(&mut h.app, "drawing.hatch"));
    h.frames_after_preview(4);
    type_width(&mut h, "0.5");
    h.run(&json!([{"key": "Escape"}, {"frames": 4}])).unwrap();
    assert!(!crate::drawing_workspace::placing_fill(&h.app), "one Esc closes the window");
    assert!(crate::drawing_workspace::start(&mut h.app, "drawing.hatch"));
    h.frames_after_preview(4);
    assert!(h.widget("Line 0.25 mm").is_some(), "the drawing's own thin line again");
}

/// On a large sheet a whole click can fall in one frame: a width typed for one hatch is still that one's when the
/// click picks another.
#[test]
fn a_click_within_one_frame_keeps_the_width_typed_for_its_hatch() {
    use solidcraft_engine::doc::drawing::FillPaint;
    for place in PLACES {
        let (mut h, _, [one, two], points) = two_of_three_hatched(place);
        edit_hatch(&mut h, &json!(points[0]));
        type_width(&mut h, "0.5");
        let other = on_screen(&mut h, [71.0, 7.0]);
        tap(&mut h, other);
        h.frames(60);
        assert_eq!(crate::drawing_workspace::fill_shown(&h.app), Some(two), "{place:?}");
        let drawing = h.app.session.drawing("test").unwrap();
        let width = |id: u64| match drawing.sheet_fill(id).unwrap().paint {
            FillPaint::Hatch { pen_width_mm, .. } => pen_width_mm,
            FillPaint::Solid => 0.0,
        };
        assert_eq!([one, two].map(width), [0.5, 0.25], "{place:?}");
    }
}

/// A pattern file that names no unit is read in the drawing's own: the same file is 25.4 times as large in a
/// drawing in inches.
#[test]
fn a_pattern_file_without_a_unit_is_read_in_the_drawings_own() {
    for (unit, apart) in [("mm", 3.0), ("in", 76.2)] {
        let (mut h, _, _, row, _) = hatched(Place::Sheet);
        h.app.run("drawing.set", json!({"units": unit})).unwrap();
        edit_hatch(&mut h, &json!({"handle": row}));
        std::fs::write(h.dir.join("steel.pat"), "*STEEL, Example\n45, 0,0, 0,3\n").unwrap();
        h.run(&json!([{"choose_file": "steel.pat"}, {"click": {"handle": "drawing:fill:pattern:basic:add"}}, {"frames": 6}])).unwrap();
        let drawing = h.app.session.drawing("test").unwrap();
        let steel = drawing.patterns.iter().find(|saved| saved.pattern.name == "STEEL").expect("the file's pattern");
        assert!((steel.pattern.families[0].delta_y - apart).abs() < 1e-9, "{unit}: {}", steel.pattern.families[0].delta_y);
    }
}

/// The bin at the window's bottom deletes the hatch and leaves its sketch and its pattern, and the window closes.
#[test]
fn the_hatch_windows_bin_deletes_the_hatch() {
    for place in PLACES {
        let (mut h, sketch, _, row, _) = hatched(place);
        let steps = h.app.session.undo.len();
        edit_hatch(&mut h, &json!({"handle": row}));
        h.run(&json!([{"click": {"handle": "drawing:fill:delete"}}, {"frames": 4}])).unwrap();
        let drawing = h.app.session.drawing("test").unwrap();
        assert!(drawing.fills.is_empty() && drawing.patterns.len() == 1, "{place:?}");
        assert_eq!(drawing.sheet_sketch(sketch).unwrap().sketch.curves.len(), 4, "{place:?}: the shape stays");
        assert_eq!((crate::drawing_workspace::fill_shown(&h.app), h.app.session.undo.len()), (None, steps + 1), "{place:?}");
    }
}

/// A shape with too many holes to hatch says so in the window's words, at the click and at a pattern picked for a
/// solid fill, and takes a solid fill.
#[test]
fn a_shape_with_too_many_holes_to_hatch_takes_a_solid_fill() {
    use solidcraft_engine::doc::drawing::FillPaint;
    let mut h = sketching(Place::Sheet);
    h.app.run("sketch.rectangle.two_point", json!({"p0": [10, 10], "p1": [130, 130]})).unwrap();
    for n in 0..100 {
        let center = [16.0 + 12.0 * f64::from(n % 10), 16.0 + 12.0 * f64::from(n / 10)];
        h.app.run("sketch.circle.center", json!({"center": center, "radius": 3})).unwrap();
    }
    assert!(crate::drawing_workspace::start(&mut h.app, "drawing.hatch"));
    h.frames_after_preview(4);
    let said = |h: &Harness| h.app.status.as_ref().map(|(text, ..)| text.clone()).unwrap_or_default();
    let at = on_page(&mut h, 22.0, 22.0);
    h.run(&json!([{"click": at}, {"frames": 60}])).unwrap();
    assert!(fills(&h).is_empty());
    assert_eq!(said(&h), tr!("ui.drawing_fill_tool.too_many_holes"));
    h.run(&json!([tile("basic", "solid"), {"frames": 3}, {"click": at}, {"frames": 60}, {"key": "Escape"}, {"frames": 60}])).unwrap();
    assert!(matches!(fills(&h)[..], [(_, _, FillPaint::Solid)]), "{:?}", fills(&h));

    // Its own window refuses the pattern the same way, and stays open with Solid lit.
    h.app.status = None;
    h.run(&json!([{"click": at}, {"frames": 60}, tile("basic", "lines_45")])).unwrap();
    h.frames_after_preview(4);
    assert!(crate::drawing_workspace::fill_shown(&h.app).is_some());
    assert_eq!(said(&h), tr!("ui.drawing_fill_tool.too_many_holes"));
    assert!(matches!(fills(&h)[..], [(_, _, FillPaint::Solid)]), "{:?}", fills(&h));
}

/// The Sheet Sketch button on a sheet with a view waits for a click: on the view, lit under the
/// pointer, the sketch is the view's; beside it, or over it with Ctrl held, the sheet's. Esc and the
/// right button put the tool away with nothing made. A selected view, or a sheet with no views,
/// needs no click.
#[test]
fn the_sheet_sketch_button_asks_what_to_sketch_on() {
    use solidcraft_engine::doc::drawing::Owner;
    let mut h = Harness::new();
    h.app.preferences.workspace_follows_view = false;
    h.app.home.open = false;
    h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
    crate::workspace::enter(&mut h.app, "drawing").unwrap();
    h.app.run("drawing.create", json!({})).unwrap();
    h.frames(4);
    let sheet = h.app.session.drawing("test").unwrap().sheets[0].id;
    let owner = |h: &Harness| h.app.session.active_sheet_sketch.as_ref().map(|open| open.owner);
    let waits = |h: &Harness| crate::drawing_workspace::placing_sheet_sketch(&h.app);
    let press = |h: &mut Harness| {
        h.app.ui.tab = "DRAWING LAYOUT".into();
        h.app.start("drawing.sheet_sketch");
        h.frames(4);
    };
    let finish = |h: &mut Harness| {
        h.app.run("sketch.cancel", json!({})).unwrap();
        h.app.run("select.clear", json!({})).unwrap();
        h.frames_after_preview(4);
    };
    press(&mut h);
    assert_eq!((waits(&h), owner(&h)), (false, Some(Owner::Sheet(sheet))), "a sheet with no views is all there is");
    finish(&mut h);

    let made = h.app.run("drawing.view.base", json!({"sheet": "Sheet 1", "scale": "1:1", "position_mm": [150, 150]})).unwrap();
    let view = ids::decode(made["view"].as_str().unwrap()).unwrap();
    h.app.run("select.clear", json!({})).unwrap();
    h.settle();
    let paper = crate::scenario::rect_of("sheet:paper").unwrap();
    let size = solidcraft_engine::drawing_scene::extract(&mut h.app.session, sheet).unwrap().scene.size_mm;
    let at = |x: f64, y: f64| [paper.left() + paper.width() * (x / size.x) as f32, paper.bottom() - paper.height() * (y / size.y) as f32];
    let (on_view, beside) = (at(155.0, 150.5), at(150.0, 220.0));

    for (what, click, expected) in [
        ("on the view", json!({"click": on_view}), Owner::View(view)),
        ("beside it", json!({"click": beside}), Owner::Sheet(sheet)),
        ("over it with Ctrl", json!({"click": on_view, "ctrl": true}), Owner::Sheet(sheet)),
    ] {
        press(&mut h);
        assert_eq!((waits(&h), owner(&h)), (true, None), "{what}: the tool waits");
        h.run(&json!([click, {"frames": 4}])).unwrap();
        assert_eq!((waits(&h), owner(&h)), (false, Some(expected)), "{what}");
        assert!(crate::sketch_view::tool_solved(&h.app).is_some_and(|solved| solved.sketch.curves.is_empty()), "{what}: the click draws nothing");
        finish(&mut h);
    }

    let record = h.app.session.drawing("test").unwrap().clone();
    for leave in [json!({"key": "Escape"}), json!({"click": on_view, "button": "right"})] {
        press(&mut h);
        h.run(&json!([{"move": on_view}, {"frames": 2}, leave, {"frames": 4}])).unwrap();
        assert_eq!((waits(&h), owner(&h)), (false, None), "{leave}");
        assert_eq!(h.app.session.drawing("test").unwrap(), &record, "{leave}: nothing is made");
    }

    let drawing = record.id;
    h.app.run("select.set", json!({"items": [solidcraft_engine::Sel::Drawing { drawing, object: view }]})).unwrap();
    h.frames(2);
    press(&mut h);
    assert_eq!((waits(&h), owner(&h)), (false, Some(Owner::View(view))), "a selected view is the answer");
}

/// A sketch opened on a view that isn't drawn yet takes no click, and shows by itself, with the tool still
/// in hand, once the view is there.
#[test]
fn a_sketch_on_a_view_not_drawn_yet_waits_for_it() {
    let mut h = sketching(Place::Sheet);
    h.app.run("sketch.cancel", json!({})).unwrap();
    h.frames_after_preview(4);
    let made = h.app.run("drawing.view.base", json!({"sheet": "Sheet 1", "scale": "1:1", "position_mm": [150, 150]})).unwrap();
    h.app.run("drawing.sketch.create", json!({"owner": made["view"]})).unwrap();
    h.app.start("sketch.line");
    // The view's lines are asked for in this frame, so they can't be there yet.
    let middle = crate::scenario::rect_of("sheet:paper").unwrap().center();
    let button = |pressed| egui::Event::PointerButton { pos: middle, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    h.frame_with(vec![egui::Event::PointerMoved(middle), button(true), button(false)]);
    assert!(crate::drawing_sheet_page::sketch_camera(&h.app).is_none(), "the view isn't drawn yet");
    h.settle();
    assert!(crate::drawing_sheet_page::sketch_camera(&h.app).is_some(), "the sketch shows by itself");
    assert!(lines(&h).is_empty() && h.app.tool.is_some());
    h.run(&json!([{"click": at([0.0, 15.0])}, {"click": at([20.0, 15.0])}, {"key": "Escape"}, {"frames": 3}])).unwrap();
    let drawn = lines(&h);
    assert!(drawn.len() == 1 && close(drawn[0][0], [0.0, 15.0], 1e-6) && close(drawn[0][1], [20.0, 15.0], 1e-6), "{drawn:?}");
}

/// The view the open sketch is on.
fn sketched_view(h: &Harness) -> u64 {
    h.app.session.active_sheet_sketch.as_ref().and_then(|open| open.owner.view()).unwrap()
}

/// Turns the open sketch's view a quarter: until a worker has drawn it again, the page shows it as it was.
fn turn_view(h: &mut Harness, degrees: f64) {
    use solidcraft_engine::doc::drawing_view::ViewDirection;
    use solidcraft_engine::geom::drawing_view::NamedView;
    let view = sketched_view(h);
    h.app.run("drawing.view.edit", json!({"view": ids::encode(view), "set": {"view": ViewDirection::rotated(NamedView::Front, degrees)}})).unwrap();
}

fn on_screen(h: &mut Harness, point: [f64; 2]) -> egui::Pos2 {
    let [x, y] = h.at(&at(point)).unwrap();
    pos2(x as f32, y as f32)
}

fn primary(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }
}

/// A whole click in one frame.
fn tap(h: &mut Harness, pos: egui::Pos2) {
    h.frame_with(vec![egui::Event::PointerMoved(pos), primary(pos, true), primary(pos, false)]);
}

/// While a view is out of date its sketch takes no click: the view is about to be drawn elsewhere. The line
/// half drawn stays in hand and goes on once the view is there, and Undo and Escape work all the time.
#[test]
fn a_sketch_takes_no_click_until_its_view_is_drawn_again() {
    let mut h = sketching(Place::View("1:1", 0.0));
    h.app.start("sketch.line");
    h.frames(2);
    let [first, beside] = [[0.0, 15.0], [12.0, 24.0]].map(|point| on_screen(&mut h, point));
    turn_view(&mut h, 90.0);
    tap(&mut h, beside);
    h.settle();
    assert!(lines(&h).is_empty() && h.app.tool.is_some(), "a click before the first point is left alone");

    turn_view(&mut h, 0.0);
    h.settle();
    tap(&mut h, first);
    h.frames(2);
    turn_view(&mut h, 90.0);
    tap(&mut h, beside);
    h.settle();
    assert!(lines(&h).is_empty() && h.app.tool.is_some(), "{:?}", lines(&h));
    h.run(&json!([{"click": at([20.0, 15.0])}, {"key": "Escape"}, {"frames": 3}])).unwrap();
    let drawn = lines(&h);
    assert!(drawn.len() == 1 && close(drawn[0][0], [0.0, 15.0], 1e-6) && close(drawn[0][1], [20.0, 15.0], 1e-6), "{drawn:?}");

    h.app.start("sketch.line");
    h.frames(2);
    turn_view(&mut h, 0.0);
    let escape = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
    h.frame_with(vec![escape]);
    assert!(h.app.tool.is_none(), "Escape puts the tool down while the view waits");
    // The turn, then the line.
    h.app.run("edit.undo", json!({})).unwrap();
    h.app.run("edit.undo", json!({})).unwrap();
    assert!(lines(&h).is_empty(), "Undo works while the view waits");
}

/// A length typed while the view waits draws the line at once, the way the preview shows it: that needs no
/// place under the pointer.
#[test]
fn a_typed_length_draws_its_line_while_the_view_waits() {
    let mut h = sketching(Place::View("1:1", 0.0));
    let view = sketched_view(&h);
    h.app.start("sketch.line");
    h.run(&json!([{"click": at([0.0, 15.0])}, {"move": at([0.0, 30.0])}, {"frames": 3}])).unwrap();
    turn_view(&mut h, 90.0);
    let (worker, drawing) = crate::drawing_jobs::unanswered(view);
    h.app.drawing_job = Some(drawing);
    h.frames(2);
    h.frame_with(vec![egui::Event::Text("12".to_owned())]);
    let enter = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
    h.frame_with(vec![enter]);
    h.frames(2);
    let typed = |h: &Harness| {
        let drawn = lines(h);
        assert!(drawn.len() == 1 && close(drawn[0][0], [0.0, 15.0], 1e-6) && close(drawn[0][1], [0.0, 27.0], 1e-6), "{drawn:?}");
    };
    typed(&h);
    assert!(!crate::drawing_jobs::idle(&h.app) && h.app.tool.is_some(), "the view still waits, with the tool in hand");
    drop(worker);
    h.settle();
    typed(&h);
}

/// A button pressed while the view is out of date never becomes a click, even when the view is drawn before
/// the button is let go.
#[test]
fn a_press_made_while_a_view_waits_is_never_a_click() {
    let mut h = sketching(Place::View("1:1", 0.0));
    h.app.start("sketch.line");
    h.frames(2);
    let pressed = on_screen(&mut h, [12.0, 24.0]);
    turn_view(&mut h, 90.0);
    h.frame_with(vec![egui::Event::PointerMoved(pressed), primary(pressed, true)]);
    h.settle();
    release(&mut h, pressed);
    h.run(&json!([{"click": at([0.0, 15.0])}, {"click": at([20.0, 15.0])}, {"key": "Escape"}, {"frames": 3}])).unwrap();
    let drawn = lines(&h);
    assert!(drawn.len() == 1 && close(drawn[0][0], [0.0, 15.0], 1e-6) && close(drawn[0][1], [20.0, 15.0], 1e-6), "{drawn:?}");
}

/// A drag held when its view goes out of date ends as it does on a view nothing waits for: the same lines
/// and the same steps to undo, with nothing left in hand.
#[test]
fn a_drag_held_when_its_view_changes_ends_as_it_did() {
    let after = |waits: bool| {
        let mut h = sketching(Place::View("1:1", 0.0));
        h.app.run("sketch.line", json!({"points": [[10, 10], [30, 25]]})).unwrap();
        h.settle();
        press_and_move(&mut h, [30.0, 25.0], [40.0, 12.0]);
        assert!(crate::viewport::sketch_dragging(&h.app), "the point is held");
        let to = on_screen(&mut h, [40.0, 12.0]);
        turn_view(&mut h, 90.0);
        // A view whose worker stopped isn't waited for, so the sketch has the pointer as on a drawn view.
        h.app.drawing_workspace.page.gave_up = (!waits).then(|| sketched_view(&h));
        h.frame_with(vec![primary(to, false)]);
        let let_go = !crate::viewport::sketch_dragging(&h.app) && h.app.session.sheet_sketch_drag().is_none();
        h.settle();
        (let_go, lines(&h), h.app.session.undo.len())
    };
    let (waiting, before) = (after(true), after(false));
    assert!(waiting.0, "the release ends the drag");
    assert_eq!(waiting, before);
}

/// Drawing in a sketch never makes its own view wait, so lines can be drawn as fast as they are clicked. The
/// view of another configuration has a note that shows a field: each edit has its job read the note again,
/// with the view's lines as they were.
#[test]
fn lines_drawn_one_after_the_other_wait_for_nothing() {
    for configured in [false, true] {
        let mut h = sketching_after(Place::View("1:1", 0.0), |h| {
            h.app.run("parameters.add", json!({"name": "L", "expression": "100 mm"})).unwrap();
            h.app.run("config.configure", json!({"params": ["L"]})).unwrap();
            h.app.run("config.row", json!({"name": "Long", "values": {"L": "120 mm"}})).unwrap();
        });
        let view = sketched_view(&h);
        if configured {
            let field = json!([{"field": {"source": "sheet", "key": "number"}}]);
            h.app.run("sketch.finish", json!({})).unwrap();
            h.app.run("drawing.view.edit", json!({"view": ids::encode(view), "set": {"configuration": "Long"}})).unwrap();
            h.app.run("drawing.note.add", json!({"anchor": {"view": ids::encode(view)}, "at": [0, -30], "content": field})).unwrap();
            h.settle();
            h.app.run("drawing.sketch.create", json!({"owner": ids::encode(view)})).unwrap();
            h.settle();
        }
        let points = [[0.0, 15.0], [20.0, 15.0]].map(|point| on_screen(&mut h, point));
        h.app.run("sketch.line", json!({"points": [[0, 30], [20, 30]], "infer": false})).unwrap();
        h.frame();
        let sheet = h.app.session.drawing("test").unwrap().sheets[0].id;
        let page = solidcraft_engine::drawing_scene::extract(&mut h.app.session, sheet).unwrap();
        assert_eq!(page.stale.contains(&view), configured, "the note is read again by the view's job");
        assert!(page.changing.is_empty(), "configured {configured}: {:?}", page.changing);
        h.app.start("sketch.line");
        for point in points {
            tap(&mut h, point);
        }
        h.run(&json!([{"key": "Escape"}, {"frames": 3}])).unwrap();
        let drawn = lines(&h);
        assert!(
            drawn.len() == 2 && close(drawn[1][0], [0.0, 15.0], 1e-6) && close(drawn[1][1], [20.0, 15.0], 1e-6),
            "configured {configured}: {drawn:?}"
        );
    }
}

/// A view whose worker stops without its lines doesn't hold its sketch up while it is asked for again and
/// again. Once its lines have come, the next change is waited for as before.
#[test]
fn a_view_that_never_comes_does_not_block_its_sketch() {
    let mut h = sketching(Place::View("1:1", 0.0));
    let view = sketched_view(&h);
    h.app.start("sketch.line");
    h.frames(2);
    let first = on_screen(&mut h, [0.0, 15.0]);
    turn_view(&mut h, 90.0);
    let (worker, drawing) = crate::drawing_jobs::unanswered(view);
    drop(worker);
    h.app.drawing_job = Some(drawing);
    tap(&mut h, first);
    h.settle();
    assert_eq!(h.app.drawing_workspace.page.gave_up, None, "its lines came after all");
    h.run(&json!([{"click": at([20.0, 15.0])}, {"key": "Escape"}, {"frames": 3}])).unwrap();
    let drawn = lines(&h);
    assert!(drawn.len() == 1 && close(drawn[0][0], [0.0, 15.0], 1e-6) && close(drawn[0][1], [20.0, 15.0], 1e-6), "{drawn:?}");
}

/// The Sketch options panel on a sheet says what its sizes are, and leaves out what only a sketch of
/// the model has.
#[test]
fn the_options_panel_on_a_sheet_says_what_its_sizes_are() {
    let model = ["Look At", "Slice"];
    for (place, note) in [
        (Place::Sheet, "Dimensions here are the sizes printed on paper."),
        (PLACES[2], "Dimensions here are the model’s real sizes, drawn at the view’s scale."),
    ] {
        let mut h = sketching(place);
        h.frames(3);
        assert!(h.widget(note).is_some(), "{place:?}: {}", h.call("ui.inspect", json!({})));
        assert!(model.iter().all(|label| h.widget(label).is_none()), "{place:?}");
    }
    let mut h = Harness::new();
    h.app.run("sketch.create", json!({"plane": "XY"})).unwrap();
    h.frames(6);
    assert!(model.iter().all(|label| h.widget(label).is_some()), "{}", h.call("ui.inspect", json!({})));
}

/// Move's window on a sheet has the handles it has in the model: dragging one shows where the line
/// will go, and OK moves it there in one undo step.
#[test]
fn move_on_a_sheet_has_its_handles_and_shows_the_result() {
    for place in PLACES {
        let mut h = sketching(place);
        h.app.run("sketch.line", json!({"points": [[10, 10], [40, 10]], "infer": false})).unwrap();
        h.frames(3);
        let steps = h.app.session.undo.len();
        h.run(&json!([{"start": "sketch.move"}, {"click": at([18.0, 10.0])}, {"frames": 3}])).unwrap();
        let [x, y] = h.at(&json!({"handle": "move_y"})).unwrap_or_else(|err| panic!("{place:?}: no Move handles: {err}"));
        h.run(&json!([{"drag": [[x, y], [x, y - 60.0]], "steps": 6}, {"frames": 3}])).unwrap();
        h.frames_after_preview(4);
        let shown = h.app.preview.sketches.first().unwrap_or_else(|| panic!("{place:?}: no preview: {:?}", h.app.preview.error));
        let [curve] = shown.curves[..] else { panic!("{place:?}: {:?}", shown.curves) };
        let pts = shown.sketch.sketch.polyline(curve);
        let (from, to) = (pts.first().unwrap(), pts.last().unwrap());
        assert!(from.y > 11.0 && (from.y - to.y).abs() < 1e-9 && (from.x - 10.0).abs() < 1e-6, "{place:?}: {from:?} {to:?}");
        assert!(close(lines(&h)[0][0], [10.0, 10.0], 1e-9), "{place:?}: a drag changes nothing before OK");
        let expected = [from.x, from.y];
        h.run(&json!([{"key": "Enter"}, {"frames": 3}])).unwrap();
        h.settle();
        assert!(h.app.dialog.is_none(), "{place:?}: {:?}", h.app.status);
        assert!(close(lines(&h)[0][0], expected, 1e-6), "{place:?}: {:?}, not {expected:?}", lines(&h));
        assert_eq!(h.app.session.undo.len(), steps + 1, "{place:?}");
    }
}

/// A preview of a sheet's sketch holds only what changes in it, and one that can't be made says why.
#[test]
fn a_sheet_preview_holds_only_the_sketch() {
    let mut h = sketching(Place::Sheet);
    h.app.run("sketch.line", json!({"points": [[10, 10], [40, 10]], "ids": ["low"], "infer": false})).unwrap();
    let colors = crate::preview::colors(&h.app);
    let moved = ("sketch.move".to_string(), json!({"entities": ["low"], "translate": [0, 5]}));
    let built = crate::preview::compute(&h.app.session, &[moved], colors).unwrap();
    assert_eq!(built.sketches.len(), 1);
    assert!(built.interaction.is_none() && built.replaced.is_empty());
    let missing = ("sketch.move".to_string(), json!({"entities": ["nope"], "translate": [0, 5]}));
    assert!(crate::preview::compute(&h.app.session, &[missing], colors).is_err());
}
