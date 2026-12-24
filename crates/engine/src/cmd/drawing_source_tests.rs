use serde_json::Value;
use solidcraft_derive::json;

use crate::Session;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    s.execute(id, &p).map(|v| panic!("{id} {p} gave {v}")).unwrap_or_else(|e: crate::EngineError| e.to_string())
}

/// Two placements of a component Bracket, beside the design's own box, and a drawing open.
fn placed() -> Session {
    let mut s = Session::default();
    run(&mut s, "solid.box", json!({"length": 40, "width": 20, "height": 3, "body_name": "Plate"}));
    run(&mut s, "component.create", json!({"name": "Bracket"}));
    run(&mut s, "solid.box", json!({"length": 5, "width": 5, "height": 5, "body_name": "Lug", "operation": "new"}));
    run(&mut s, "occurrence.copy", json!({"component": "Bracket", "translate": [0, 50, 0]}));
    run(&mut s, "drawing.create", json!({}));
    s
}

fn bracket(s: &Session) -> &solidcraft_doc::Component {
    &s.doc.components[0]
}

fn placements(s: &Session) -> Vec<String> {
    s.doc.occurrences.iter().map(|o| o.name.clone()).collect()
}

/// The design's name and properties change with the drawing open, in one step of the drawing: its undo takes them
/// back with the cell typed in the same step, and its redo brings all of it again (#19012).
#[test]
fn a_designs_name_and_properties_change_from_its_drawing_in_one_step() {
    let mut s = placed();
    let was = s.doc.name.clone();
    let steps = s.undo.len();
    let reply =
        run(&mut s, "drawing.source.set", json!({"component": 0, "name": "  Mounting plate ", "values": {"part_number": "MP-1", "finish": "Black"}}));
    assert_eq!((reply["name"].as_str(), &reply["changed"]), (Some("Mounting plate"), &json!(["name", "finish", "part_number"])));
    assert_eq!(
        (s.doc.name.as_str(), s.doc.metadata.text("part_number"), s.doc.metadata.text("finish")),
        ("Mounting plate", Some("MP-1"), Some("Black"))
    );
    assert_eq!(s.undo.len(), steps + 1);
    run(&mut s, "drawing.source.set", json!({"component": 0, "name": "Mounting plate"}));
    assert_eq!(s.undo.len(), steps + 1, "the same name again is no step");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!((s.doc.name.as_str(), s.doc.metadata.text("part_number"), s.doc.metadata.text("finish")), (was.as_str(), None, None));
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(
        (s.doc.name.as_str(), s.doc.metadata.text("part_number"), s.doc.metadata.text("finish")),
        ("Mounting plate", Some("MP-1"), Some("Black"))
    );
}

/// A component's rename takes its placements' names with it, and the undo in the drawing gives all of them back.
#[test]
fn a_component_renamed_from_a_drawing_takes_its_placements_there_and_back() {
    let mut s = placed();
    let (was, bodies) = (placements(&s), s.model.state().bodies.len());
    assert_eq!(was.iter().filter(|name| name.starts_with("Bracket:")).count(), 2, "{was:?}");
    run(&mut s, "drawing.source.set", json!({"component": "Bracket", "name": "Clamp", "values": {"finish": "Zinc"}}));
    assert_eq!((bracket(&s).name.as_str(), bracket(&s).metadata.text("finish")), ("Clamp", Some("Zinc")));
    assert_eq!(placements(&s).iter().filter(|name| name.starts_with("Clamp:")).count(), 2, "{:?}", placements(&s));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!((bracket(&s).name.as_str(), bracket(&s).metadata.text("finish"), placements(&s)), ("Bracket", None, was));
    run(&mut s, "edit.redo", json!({}));
    assert_eq!((bracket(&s).name.as_str(), s.model.state().bodies.len()), ("Clamp", bodies));
}

/// Only what the drawing's step changed goes back with it: a property the model's own step set since stays, and so
/// does the drawing's change when the model's step is undone.
#[test]
fn an_undo_in_the_drawing_leaves_what_the_model_changed_since() {
    let mut s = placed();
    let was = s.doc.name.clone();
    run(&mut s, "drawing.source.set", json!({"component": 0, "name": "Mounting plate", "values": {"finish": "Black"}}));
    let drawing = solidcraft_doc::ids::encode(s.drawing("test").unwrap().id);
    run(&mut s, "drawing.close", json!({}));
    run(&mut s, "document.metadata.set", json!({"values": {"project": "Rover"}}));
    run(&mut s, "drawing.open", json!({"drawing": drawing}));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!((s.doc.name.as_str(), s.doc.metadata.text("finish"), s.doc.metadata.text("project")), (was.as_str(), None, Some("Rover")));
}

/// What isn't a name or a text property is refused in words, all or nothing.
#[test]
fn what_a_sheet_shows_takes_names_and_text_only() {
    let mut s = placed();
    let before = s.doc.clone();
    for (p, says) in [
        (json!({"component": 0}), "give `name`"),
        (json!({"component": 0, "name": "  "}), "1…128"),
        (json!({"component": 0, "name": "x".repeat(129)}), "1…128"),
        (json!({"component": 0, "name": "Plate", "values": {"com.acme.shop": {"id": 1}}}), "text properties"),
        (json!({"component": 0, "name": "Plate", "values": {"finish": 7}}), "text properties"),
        (json!({"component": "Nothing", "name": "Plate"}), "component"),
    ] {
        let why = refused(&mut s, "drawing.source.set", p.clone());
        assert!(why.contains(says), "{p}: {why}");
        assert_eq!(*s.doc, *before, "{p}");
    }
    run(&mut s, "drawing.source.set", json!({"component": 0, "name": "x".repeat(128)}));
    run(&mut s, "drawing.close", json!({}));
    assert!(refused(&mut s, "drawing.source.set", json!({"component": 0, "name": "Plate"})).contains("drawing"));
}
