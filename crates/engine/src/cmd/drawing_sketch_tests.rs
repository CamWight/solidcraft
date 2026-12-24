//! The sketch of a section's cutting line (#36887). The other sketches of a drawing are tested with the
//! drawing's own commands (`drawing_tests.rs`).
use super::*;
use crate::drawing_scene::tests::{reopened, with_the_model};
use solidcraft_derive::json;
use solidcraft_doc::drawing::cutting_line::{ArrowSide, SectionKind};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    s.execute(id, &p).err().map(|e| e.to_string()).unwrap_or_else(|| panic!("{id} accepted {p}"))
}

/// A parameter `Len` of 80 mm; a box `Box`, `Len` x 40 x 30 mm from the origin, with a 10 mm hole through
/// it along Y, 30 mm short of its right end and 15 mm up; and its drawing, open, with a front view at 1:2. The
/// view's plane has the model's x and z. The session, the drawing, the view and the hole's feature.
fn drilled_box() -> (Session, u64, u64, Value) {
    let mut s = Session::default();
    run(&mut s, "parameters.add", json!({"name": "Len", "expression": "80 mm"}));
    run(&mut s, "solid.box", json!({"length": "Len", "width": 40, "height": 30, "body_name": "Box"}));
    let hole =
        json!({"radius": 5, "height": 42, "base": ["Len - 30 mm", -1, 15], "axis": "Y", "operation": "cut", "targets": ["Box"], "name": "Hole"});
    let hole = run(&mut s, "solid.cylinder", hole)["feature"].clone();
    let sheet = run(&mut s, "drawing.create", json!({}))["sheets"][0]["id"].clone();
    let view = run(&mut s, "drawing.view.base", json!({"sheet": sheet, "view": "front", "scale": "1:2", "position_mm": [200, 150]}))["view"].clone();
    let drawing = s.open_drawing.unwrap();
    (s, drawing, ids::decode(view.as_str().unwrap()).unwrap(), hole)
}

/// A full section of `view` along `points`, tied by `ties`.
fn section(s: &mut Session, view: u64, points: Value, ties: Value) -> u64 {
    let line = json!({"kind": "full", "points": points, "arrows": "right"});
    let made = run(s, "drawing.view.section", json!({"parent": ids::encode(view), "line": line, "ties": ties, "place": {"at": [320, 150]}}));
    ids::decode(made["view"].as_str().unwrap()).unwrap()
}

/// [`drilled_box`] cut upright through the hole, below its centre and tied to be there.
fn tied_section() -> (Session, u64, u64, u64, Value) {
    let (mut s, drawing, view, hole) = drilled_box();
    let ties = json!([{"point": 0, "edge": {"point": [55, 0, 15]}, "near": [50, 15], "hold": "upright"}]);
    let section = section(&mut s, view, json!([[50, -10], [50, 40]]), ties);
    (s, drawing, view, section, hole)
}

fn drawn(s: &Session, drawing: u64) -> &Drawing {
    s.doc.drawing(drawing).unwrap()
}

/// The points of section `section`'s cutting line, to a micrometre.
fn line_of(s: &Session, drawing: u64, section: u64) -> Vec<[f64; 2]> {
    let (_, line) = drawn(s, drawing).cutting_line(section).unwrap();
    line.points().iter().map(|p| [p.x, p.y].map(|v| (v * 1000.0).round() / 1000.0 + 0.0)).collect()
}

/// Opens the sketch of `section`'s line; the ids of its plain lines.
fn open_line(s: &mut Session, section: u64) -> Vec<String> {
    run(s, "drawing.sketch.create", json!({"owner": ids::encode(section), "cutting_line": true}));
    let entry = s.active_sheet_sketch.clone().unwrap();
    let sketch = &drawn(s, entry.drawing).sheet_sketch(entry.sketch).unwrap().sketch;
    sketch.curves.iter().filter(|c| !c.construction && c.link.is_none()).map(|c| c.id.clone()).collect()
}

/// A line drawn level with a hole's centre, or straight below it, follows the hole when a parameter
/// moves it, in the model change's own undo step, and goes back with it. The section stays where it is.
#[test]
fn a_tied_line_follows_a_parameter_in_the_models_own_step() {
    let (mut s, d, _, cut, _) = tied_section();
    assert_eq!(line_of(&s, d, cut), [[50.0, -10.0], [50.0, 40.0]]);
    let record = drawn(&s, d).cut_sketch(cut).expect("the line is tied").clone();
    assert_eq!((record.cuts, record.sketch.links.len()), (Some(cut), 1));
    assert!(!drawn(&s, d).has_object(record.id), "it is no object of the sheet's");
    let place = drawn(&s, d).view_centre(cut).unwrap();
    with_the_model(&mut s, |s| {
        let steps = s.undo.len();
        run(s, "parameters.change", json!({"name": "Len", "expression": "90 mm"}));
        assert_eq!(s.undo.len(), steps + 1, "in the model change's own step");
        assert_eq!(line_of(s, d, cut), [[60.0, -10.0], [60.0, 40.0]], "with the hole");
        run(s, "edit.undo", json!({}));
        assert_eq!(line_of(s, d, cut), [[50.0, -10.0], [50.0, 40.0]], "and back with it");
        run(s, "edit.redo", json!({}));
        assert_eq!(line_of(s, d, cut), [[60.0, -10.0], [60.0, 40.0]]);
    });
    assert_eq!(drawn(&s, d).view_centre(cut).unwrap(), place);
}

/// A line drawn on nothing has no sketch, and neither has one whose tie can't be made (the edge has no such
/// place) nor a half line; a line without one never moves with the part. A tie to a point the line hasn't is refused.
#[test]
fn a_line_drawn_on_nothing_is_tied_to_nothing() {
    let (mut s, d, view, _) = drilled_box();
    let steps = s.undo.len();
    let free = section(&mut s, view, json!([[50, -10], [50, 40]]), json!([]));
    let off = json!([{"point": 0, "edge": {"point": [55, 0, 15]}, "near": [44, 15]}]);
    let off = section(&mut s, view, json!([[44, -10], [44, 40]]), off);
    assert_eq!(s.undo.len(), steps + 2);
    let ties = json!([{"point": 0, "edge": {"point": [55, 0, 15]}, "near": [50, 15]}]);
    let half = json!({"kind": "half", "points": [[50, 15], [50, 40], [20, 40]], "arrows": "right"});
    let _ = s.execute("drawing.view.section", &json!({"parent": ids::encode(view), "line": half, "ties": ties}));
    assert!(drawn(&s, d).sketches.is_empty(), "{:?}", drawn(&s, d).sketches);
    let line = json!({"kind": "full", "points": [[50, -10], [50, 40]], "arrows": "right"});
    let far = json!([{"point": 2, "edge": {"point": [55, 0, 15]}, "near": [50, 15]}]);
    let e = refused(&mut s, "drawing.view.section", json!({"parent": ids::encode(view), "line": line, "ties": far}));
    assert!(e.contains("no point 2"), "{e}");
    with_the_model(&mut s, |s| {
        run(s, "parameters.change", json!({"name": "Len", "expression": "90 mm"}));
    });
    assert_eq!(line_of(&s, d, free), [[50.0, -10.0], [50.0, 40.0]]);
    assert_eq!(line_of(&s, d, off), [[44.0, -10.0], [44.0, 40.0]]);
}

/// With its hole gone the line and its section stay as they were. The page is told, for its warning
/// colour; what is printed and exported is the same as if nothing were lost; and Check Drawing lists the section.
#[test]
fn a_lost_hole_keeps_the_line_and_only_the_screen_and_the_check_say_so() {
    let (mut s, d, _, cut, hole) = tied_section();
    with_the_model(&mut s, |s| {
        run(s, "timeline.delete", json!({"feature": hole}));
    });
    assert_eq!(line_of(&s, d, cut), [[50.0, -10.0], [50.0, 40.0]]);
    let record = drawn(&s, d).cut_sketch(cut).unwrap().clone();
    assert!(cut_sketch::is_lost(&record.sketch));

    let lost = drawn(&s, d).clone();
    let sheet = lost.sheets[0].id;
    let mut well = lost.clone();
    let slot = well.sketches.iter_mut().find(|one| one.id == record.id).unwrap();
    let links: Vec<String> = record.sketch.links.iter().map(|link| link.id.clone()).collect();
    links.iter().for_each(|link| Arc::make_mut(slot).sketch.set_link_lost(link, false));
    let (lost, well) = (crate::drawing_scene::build(&s, &lost, sheet).unwrap(), crate::drawing_scene::build(&s, &well, sheet).unwrap());
    let told = |built: &crate::drawing_scene::SheetScene| built.cuts.iter().find(|one| one.view == cut).unwrap().lost;
    assert!(told(&lost) && !told(&well));
    assert_eq!(lost.scene, well.scene, "on paper it is the line it was");
    assert!(lost.scene.groups.iter().all(|group| group.object != record.id), "its sketch is never on paper");

    let checked = run(&mut s, "drawing.check", json!({}));
    let named = |f: &&Value| f["kind"] == "lost" && f["object"] == json!({"kind": "view", "id": ids::encode(cut)});
    assert_eq!(checked["findings"].as_array().unwrap().iter().filter(named).count(), 1, "{checked}");
}

/// The hole a line is tied to is gone, and the line has a dimension with a formula too: the dimension still holds, and
/// moves the line's end with its parameter, while the tie leaves the line where the hole last was. The hole back by
/// an undo, the line follows it again.
#[test]
fn a_dimension_holds_a_line_whose_hole_is_gone() {
    let (mut s, d, _, cut, hole) = tied_section();
    let lines = open_line(&mut s, cut);
    run(&mut s, "sketch.dimension", json!({"entities": [lines[0]], "value": "Len * 0.625"}));
    run(&mut s, "sketch.finish", json!({}));
    let shape = |s: &Session| {
        let points = line_of(s, d, cut);
        assert_eq!(points[0][0], points[1][0], "upright still: {points:?}");
        (points[0][0], ((points[1][1] - points[0][1]).abs() * 100.0).round() / 100.0)
    };
    assert_eq!(shape(&s), (50.0, 50.0));
    let lost = |s: &Session| cut_sketch::is_lost(&drawn(s, d).cut_sketch(cut).unwrap().sketch);
    with_the_model(&mut s, |s| {
        run(s, "timeline.delete", json!({"feature": hole}));
    });
    assert!(lost(&s) && shape(&s) == (50.0, 50.0));
    with_the_model(&mut s, |s| {
        run(s, "parameters.change", json!({"name": "Len", "expression": "96 mm"}));
    });
    assert!(lost(&s) && shape(&s) == (50.0, 60.0), "{:?}", line_of(&s, d, cut));
    with_the_model(&mut s, |s| {
        run(s, "edit.undo", json!({}));
        run(s, "edit.undo", json!({}));
        run(s, "parameters.change", json!({"name": "Len", "expression": "96 mm"}));
    });
    assert!(!lost(&s) && shape(&s) == (66.0, 60.0), "{:?}", line_of(&s, d, cut));
}

/// The part changes while a tied line's sketch is open, and the sketch is cancelled halfway: what was drawn in it goes,
/// and the line is where the part has the hole now, not where the sketch was opened.
#[test]
fn a_cancelled_sketch_leaves_the_line_on_the_part_as_it_is_now() {
    let (mut s, d, _, cut, _) = tied_section();
    let sketch = drawn(&s, d).cut_sketch(cut).unwrap().id;
    open_line(&mut s, cut);
    run(&mut s, "sketch.line", json!({"points": [[0, 0], [5, 0]], "ids": ["stray"]}));
    // A model command may end the edit, and is refused with why while the lines make no cutting line.
    let changed = s.execute("parameters.change", &json!({"name": "Len", "expression": "100 mm"})).is_ok();
    if s.active_sheet_sketch.is_some() {
        run(&mut s, "sketch.cancel", json!({}));
    }
    let record = drawn(&s, d).cut_sketch(cut).expect("it keeps its sketch");
    assert!(record.id == sketch && record.sketch.curve_index("stray").is_none());
    if !changed {
        with_the_model(&mut s, |s| {
            run(s, "parameters.change", json!({"name": "Len", "expression": "100 mm"}));
        });
    }
    assert!(line_of(&s, d, cut).iter().all(|p| p[0] == 70.0), "{:?}", line_of(&s, d, cut));
}

/// The sketch of a line that had none: a dimension with a formula and Finish is one undo step, which takes back
/// the line and the sketch together. The section keeps its line until Finish. The formula then moves
/// the line with its parameter, tied to no edge.
#[test]
fn a_finished_sketch_cuts_again_in_one_undo_step() {
    let (mut s, d, view, _) = drilled_box();
    let cut = section(&mut s, view, json!([[50, -10], [50, 40]]), json!([]));
    let (before, steps) = (drawn(&s, d).clone(), s.undo.len());
    let lines = open_line(&mut s, cut);
    assert_eq!(lines.len(), 1);
    run(&mut s, "sketch.dimension", json!({"entities": [lines[0]], "value": "Len * 0.75"}));
    run(&mut s, "sketch.constraint.vertical", json!({"line": lines[0]}));
    assert_eq!(line_of(&s, d, cut), [[50.0, -10.0], [50.0, 40.0]], "the section keeps its line");
    run(&mut s, "sketch.finish", json!({}));
    let long = |s: &Session| {
        let points = line_of(s, d, cut);
        (points[1][1] - points[0][1]).abs()
    };
    assert!((long(&s) - 60.0).abs() < 1e-3, "{:?}", line_of(&s, d, cut));
    assert!(s.active_sheet_sketch.is_none());
    assert_eq!(s.undo.len(), steps + 1, "one undo step");
    assert_eq!(s.undo.last().unwrap().label, "Edit Section Line");
    let after = drawn(&s, d).clone();
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(*drawn(&s, d), before);
    assert!(s.active_sheet_sketch.is_none(), "undone, no sketch is open");
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(*drawn(&s, d), after);
    with_the_model(&mut s, |s| {
        run(s, "parameters.change", json!({"name": "Len", "expression": "100 mm"}));
    });
    assert!((long(&s) - 75.0).abs() < 1e-3, "{:?}", line_of(&s, d, cut));

    // Opened again, it is the same sketch, and an edit of it is one step too.
    let sketch = drawn(&s, d).cut_sketch(cut).unwrap().id;
    let steps = s.undo.len();
    open_line(&mut s, cut);
    assert_eq!(s.active_sheet_sketch.as_ref().unwrap().sketch, sketch);
    run(&mut s, "sketch.line", json!({"points": [[0, 0], [5, 9]], "construction": true}));
    run(&mut s, "sketch.point", json!({"point": [5, 5]}));
    run(&mut s, "sketch.finish", json!({}));
    assert_eq!(s.undo.len(), steps + 1);
    assert!((long(&s) - 75.0).abs() < 1e-3, "helpers are no part of the line");
}

/// Finish on lines that make no cutting line says why, and the sketch stays open with them; another
/// command that would end the sketch is refused with the same words. Cancel leaves the section as it was. A
/// sketch opened and left as it was leaves nothing behind.
#[test]
fn lines_that_make_no_cutting_line_keep_the_sketch_open() {
    let (mut s, d, view, _) = drilled_box();
    let cut = section(&mut s, view, json!([[50, -10], [50, 40]]), json!([]));
    let (before, steps) = (drawn(&s, d).clone(), s.undo.len());
    open_line(&mut s, cut);
    run(&mut s, "sketch.finish", json!({}));
    assert_eq!((drawn(&s, d), s.undo.len()), (&before, steps), "nothing changed, nothing made");

    let lines = open_line(&mut s, cut);
    let stray = run(&mut s, "sketch.line", json!({"points": [[0, 0], [5, 0]], "ids": ["stray"]}));
    let (doc, open) = (s.doc.clone(), s.active_sheet_sketch.clone());
    let another = json!({"parent": ids::encode(view), "line": {"kind": "full", "points": [[20, -10], [20, 40]], "arrows": "right"}});
    for (command, params) in [("sketch.finish", json!({})), ("drawing.view.section", another)] {
        let e = refused(&mut s, command, params);
        assert!(e.contains("join end to end"), "{command}: {e} ({stray})");
        assert!(Arc::ptr_eq(&s.doc, &doc) && s.active_sheet_sketch == open, "{command}: still open");
    }
    run(&mut s, "sketch.delete", json!({"entities": lines}));
    run(&mut s, "sketch.delete", json!({"entities": ["stray"]}));
    let e = refused(&mut s, "sketch.finish", json!({}));
    assert!(e.contains("no line to cut along"), "{e}");
    run(&mut s, "sketch.cancel", json!({}));
    assert_eq!(*drawn(&s, d), before);
    let e = refused(&mut s, "drawing.sketch.create", json!({"owner": ids::encode(view), "cutting_line": true}));
    assert!(e.contains("only a section view"), "{e}");
}

/// Drawn anew as a stepped line in the sketch, the section is an offset one.
#[test]
fn a_sketch_drawn_anew_makes_another_kind_of_line() {
    let (mut s, d, view, _) = drilled_box();
    let cut = section(&mut s, view, json!([[-10, 5], [90, 5]]), json!([]));
    let lines = open_line(&mut s, cut);
    run(&mut s, "sketch.delete", json!({"entities": lines}));
    run(&mut s, "sketch.line", json!({"points": [[-10, 5], [40, 5], [40, 15], [90, 15]]}));
    run(&mut s, "sketch.finish", json!({}));
    let (_, line) = drawn(&s, d).cutting_line(cut).unwrap();
    assert_eq!((line.kind(), line_of(&s, d, cut)), (SectionKind::Offset, vec![[-10.0, 5.0], [40.0, 5.0], [40.0, 15.0], [90.0, 15.0]]));
}

/// On the sheet a tied line goes only where its sketch lets it: slid away from the hole it is refused, in
/// words, and nothing changes; made longer it is taken, with its sketch.
#[test]
fn a_drag_the_sketch_doesnt_allow_is_refused() {
    let (mut s, d, _, cut, _) = tied_section();
    let doc = s.doc.clone();
    let to = |points: Value| json!({"view": ids::encode(cut), "set": {"line": {"kind": "full", "points": points, "arrows": "right"}}});
    let e = refused(&mut s, "drawing.view.edit", to(json!([[44, -10], [44, 40]])));
    assert!(e.contains(HELD), "{e}");
    assert!(Arc::ptr_eq(&s.doc, &doc));
    run(&mut s, "drawing.view.edit", to(json!([[50, -10], [50, 60]])));
    with_the_model(&mut s, |s| {
        run(s, "parameters.change", json!({"name": "Len", "expression": "90 mm"}));
    });
    assert_eq!(line_of(&s, d, cut), [[60.0, -10.0], [60.0, 60.0]], "longer, and still tied");
    // Its arrows turned round, its sketch still draws it.
    let line = json!({"kind": "full", "points": [[60, -10], [60, 60]], "arrows": "left"});
    run(&mut s, "drawing.view.edit", json!({"view": ids::encode(cut), "set": {"line": line}}));
    assert_eq!(out_of_step(drawn(&s, d)).count(), 0);
}

/// A step put into a tied line keeps the tie of its end and says how many dimensions went with the line it
/// split. The stepped line still follows, held upright.
#[test]
fn a_step_keeps_the_ties_that_fit_and_says_how_many_went() {
    let (mut s, d, _, cut, _) = tied_section();
    let lines = open_line(&mut s, cut);
    run(&mut s, "sketch.dimension", json!({"entities": [lines[0]], "value": "50 mm"}));
    run(&mut s, "sketch.finish", json!({}));
    let steps = s.undo.len();
    let line = json!({"kind": "offset", "points": [[50, -10], [50, 10], [60, 10], [60, 20], [50, 20], [50, 40]], "arrows": "right"});
    let reply = run(&mut s, "drawing.view.edit", json!({"view": ids::encode(cut), "set": {"line": line}}));
    let notes = &reply["view_sketch_notes"];
    assert_eq!((&notes[0]["kind"], &notes[0]["count"]), (&json!("ties_removed"), &json!(1)), "{reply}");
    assert_eq!(s.undo.len(), steps + 1);
    with_the_model(&mut s, |s| {
        run(s, "parameters.change", json!({"name": "Len", "expression": "90 mm"}));
    });
    let moved = line_of(&s, d, cut);
    assert_eq!(moved.len(), 6);
    assert_eq!((moved[0][0], moved[1][0]), (60.0, 60.0), "its first leg stays upright below the hole: {moved:?}");
}

/// Saved and opened again, the line, its sketch and the tie are there. A copy of the section has a sketch
/// of its own, and the section takes its sketch with it when it is deleted.
#[test]
fn the_sketch_is_saved_copied_and_deleted_with_its_section() {
    let (mut s, d, _, cut, _) = tied_section();
    let mut opened = reopened(&mut s, d, "tied.solidcraft");
    assert_eq!(drawn(&opened, d).cut_sketch(cut), drawn(&s, d).cut_sketch(cut));
    with_the_model(&mut opened, |s| {
        run(s, "parameters.change", json!({"name": "Len", "expression": "90 mm"}));
    });
    assert_eq!(line_of(&opened, d, cut), [[60.0, -10.0], [60.0, 40.0]]);

    let other = run(&mut s, "drawing.sheet.add", json!({"name": "Other"}))["sheet"].clone();
    let copy = run(&mut s, "drawing.view.copy_to_sheet", json!({"view": ids::encode(cut), "sheet": other}))["view"].clone();
    let copy = ids::decode(copy.as_str().unwrap()).unwrap();
    let (first, second) = (drawn(&s, d).cut_sketch(cut).unwrap().clone(), drawn(&s, d).cut_sketch(copy).unwrap().clone());
    assert!(first.id != second.id && first.sketch == second.sketch);
    let item = json!({"items": [{"type": "drawing", "drawing": ids::encode(d), "object": ids::encode(cut)}]});
    run(&mut s, "selection.delete", item);
    assert!(drawn(&s, d).sheet_sketch(first.id).is_none() && drawn(&s, d).sheet_sketch(second.id).is_some());

    // The sketch alone taken away: the line stays, and no longer follows.
    run(&mut s, "drawing.view.edit", json!({"view": ids::encode(copy), "set": {"line_sketch": false}}));
    assert!(drawn(&s, d).cut_sketch(copy).is_none());
    assert_eq!(line_of(&s, d, copy), [[50.0, -10.0], [50.0, 40.0]]);
    let e = refused(&mut s, "drawing.view.edit", json!({"view": ids::encode(copy), "set": {"line_sketch": false}}));
    assert!(e.contains("no cutting line held by a sketch"), "{e}");
}

/// A line moved where its sketch doesn't have it, as an older release leaves it, stays there when the part
/// changes, and Check Drawing says so. Its sketch opened and finished, the line is where the sketch has it.
#[test]
fn a_line_apart_from_its_sketch_stays_and_is_listed() {
    let (mut s, d, _, cut, _) = tied_section();
    let mut apart = drawn(&s, d).clone();
    let line = |x: f64| {
        CuttingLine::new(SectionKind::Full, vec![cad_values::Vec2::new(x, -10.0), cad_values::Vec2::new(x, 40.0)], ArrowSide::Right).unwrap()
    };
    apart.set_cutting_line(cut, line(30.0));
    s.doc_mut().put_drawing(Arc::new(apart));
    with_the_model(&mut s, |s| {
        run(s, "parameters.change", json!({"name": "Len", "expression": "90 mm"}));
    });
    assert_eq!(line_of(&s, d, cut), [[30.0, -10.0], [30.0, 40.0]]);
    let listed = |s: &mut Session| {
        let checked = run(s, "drawing.check", json!({}));
        let findings = checked["findings"].as_array().unwrap().clone();
        findings.iter().filter(|f| f["why"].as_str().is_some_and(|why| why.contains("isn't where its sketch has it"))).count()
    };
    assert_eq!(listed(&mut s), 1);
    open_line(&mut s, cut);
    run(&mut s, "sketch.finish", json!({}));
    assert_eq!(line_of(&s, d, cut), [[60.0, -10.0], [60.0, 40.0]]);
    assert_eq!(listed(&mut s), 0);
}
