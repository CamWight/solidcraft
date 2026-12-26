//! `drawing.annotations.repair` (#36966).

use serde_json::{Value, json};
use solidcraft_doc::ids;
use solidcraft_geom::{Seg2Geom, Vec2Geom};

use super::*;
use crate::drawing_scene::tests::{annotated_hole, delete_hole, front_and_top, in_the_model, settled};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// The open drawing as its record.
fn record(s: &Session) -> String {
    s.drawing("test").unwrap().to_json().unwrap()
}

/// The one view of the open drawing that has annotations, and what a repair of it answers.
fn repaired(s: &mut Session, view: u64, dry_run: bool) -> Value {
    run(s, REPAIR, json!({"views": [ids::encode(view)], "dry_run": dry_run}))
}

/// A hole through the block's front at `x`, `radius` round, as a new feature.
fn drill(s: &mut Session, x: f64, radius: f64) {
    let cut = json!({"radius": radius, "height": 52, "base": [x, -1, 10], "axis": "Y", "operation": "cut", "targets": ["Block"], "name": "Again"});
    in_the_model(s, "solid.cylinder", cut);
}

fn counts(reply: &Value) -> [u64; 3] {
    ["back", "needs_you", "cant"].map(|key| reply[key].as_u64().unwrap())
}

/// A hole deleted and cut again in the same place takes back everything that was on it, each drawn as it was: a
/// diameter, a note's leader, a datum feature, a frame, a centre mark and a placed symbol. A dry run says so and
/// changes nothing; the repair is one undo step; asked again, nothing is lost and there is no step.
#[test]
fn a_hole_made_again_takes_back_all_that_was_on_it() {
    let (mut s, sheet, drawing, on) = annotated_hole();
    let dimension = s.drawing("test").unwrap().dimensions[0].id;
    let all: Vec<u64> = std::iter::once(dimension).chain(on).collect();
    let view = s.drawing("test").unwrap().dimensions[0].view;
    let drawn = |s: &mut Session| {
        let scene = settled(s, sheet).scene;
        all.iter().map(|id| serde_json::to_value(scene.groups.iter().filter(|g| g.object == *id).collect::<Vec<_>>()).unwrap()).collect::<Vec<_>>()
    };
    let was = drawn(&mut s);
    delete_hole(&mut s, &drawing);
    drill(&mut s, 50.0, 6.0);
    let lost = drawn(&mut s);
    assert!(was.iter().zip(&lost).all(|(was, lost)| was != lost), "each is drawn as lost, though the hole is there again");

    let (before, steps) = (record(&s), s.undo.len());
    let dry = repaired(&mut s, view, true);
    assert_eq!((counts(&dry), &dry["dry_run"]), ([6, 0, 0], &json!(true)), "{dry}");
    assert_eq!((record(&s), s.undo.len()), (before.clone(), steps), "a dry run changes nothing");
    let named: std::collections::BTreeSet<u64> =
        dry["items"].as_array().unwrap().iter().map(|i| ids::decode(i["object"].as_str().unwrap()).unwrap()).collect();
    assert_eq!(named, all.iter().copied().collect(), "{dry}");
    assert!(drawn(&mut s) == lost, "nor what is drawn");

    let back = repaired(&mut s, view, false);
    assert_eq!((&back["items"], s.undo.len()), (&dry["items"], steps + 1), "what the dry run said, in one step");
    for ((id, was), now) in all.iter().zip(&was).zip(drawn(&mut s)) {
        assert!(*was == now, "{id} is drawn as it was: {was} {now}");
    }
    let again = repaired(&mut s, view, false);
    assert_eq!((again["items"].as_array().map(Vec::len), s.undo.len()), (Some(0), steps + 1), "{again}");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(record(&s), before, "one undo takes it all back");
}

/// A hole cut again 1 mm over, or 0.1 mm larger, isn't what any of them was on: nothing is put on it and
/// nothing changes. The diameter says of the larger one that it would read another number there.
#[test]
fn a_hole_made_again_elsewhere_or_another_size_takes_nothing() {
    for (x, radius) in [(51.0, 6.0), (50.0, 6.1)] {
        let (mut s, sheet, drawing, _) = annotated_hole();
        let view = s.drawing("test").unwrap().dimensions[0].view;
        settled(&mut s, sheet);
        delete_hole(&mut s, &drawing);
        drill(&mut s, x, radius);
        let (before, steps) = (record(&s), s.undo.len());
        let reply = repaired(&mut s, view, false);
        assert_eq!(counts(&reply), [0, 6, 0], "{x} {radius}: {reply}");
        for item in reply["items"].as_array().unwrap() {
            let reason = if radius > 6.0 && item["kind"] == json!("dimension") { "changed" } else { "nothing" };
            assert_eq!((&item["found"], &item["reason"]), (&json!(0), &json!(reason)), "{x} {radius}: {item}");
        }
        assert_eq!((record(&s), s.undo.len()), (before, steps), "{x} {radius}: nothing changed");
    }
}

/// One that is still lost doesn't hold up the others, nor its own leaders that are found: with the hole back
/// and the block's bottom edge rounded off, the note's leader to the hole is on it again, the one to the edge
/// still lost, and the rest are back.
#[test]
fn what_is_still_lost_holds_nothing_else_up() {
    let (mut s, sheet, drawing, on) = annotated_hole();
    let view = s.drawing("test").unwrap().dimensions[0].view;
    settled(&mut s, sheet);
    delete_hole(&mut s, &drawing);
    in_the_model(&mut s, "solid.fillet", json!({"edges": [[50, 0, 0]], "radius": 2, "body": "Block"}));
    drill(&mut s, 50.0, 6.0);
    let steps = s.undo.len();
    let reply = repaired(&mut s, view, false);
    assert_eq!((counts(&reply), s.undo.len()), ([5, 1, 0], steps + 1), "{reply}");
    let note = reply["items"].as_array().unwrap().iter().find(|item| item["object"] == json!(ids::encode(on[0]))).unwrap();
    assert_eq!((&note["lost"], &note["found"], &note["reason"]), (&json!(2), &json!(1), &json!("nothing")), "{note}");
    let left = settled(&mut s, sheet).lost_ends;
    assert_eq!(left.iter().map(|end| (end.object, end.end)).collect::<Vec<_>>(), [(on[0], 2)], "only the note's second leader");
}

/// Two bodies in one place with the same edge there: neither is chosen. With one of them hidden in the view, the
/// other is the only one it shows, and the dimension goes onto that.
#[test]
fn of_two_things_in_one_place_neither_is_chosen() {
    let (mut s, sheet, [front, _]) = front_and_top();
    let kind = json!({"length": {"edge": [50, 0, 20]}});
    run(&mut s, "drawing.dimension.add", json!({"view": ids::encode(front), "kind": kind}));
    settled(&mut s, sheet);
    let text = |s: &mut Session| settled(s, sheet).dimensions[0].clone();
    let was = text(&mut s);
    let block = s.doc.features[0].id.to_string();
    for name in ["First", "Second"] {
        in_the_model(&mut s, "solid.box", json!({"length": 100, "width": 50, "height": 20, "operation": "new", "body_name": name}));
    }
    in_the_model(&mut s, "timeline.delete", json!({"feature": block}));
    let (before, steps) = (record(&s), s.undo.len());
    let reply = repaired(&mut s, front, false);
    assert_eq!((counts(&reply), &reply["items"][0]["reason"]), ([0, 1, 0], &json!("several")), "{reply}");
    assert_eq!((record(&s), s.undo.len()), (before, steps), "nothing changed");

    run(&mut s, "drawing.view.edit", json!({"view": ids::encode(front), "set": {"hide_bodies": [{"body": "Second"}]}}));
    let reply = repaired(&mut s, front, false);
    assert_eq!(counts(&reply), [1, 0, 0], "{reply}");
    let d = s.drawing("test").unwrap();
    assert!(d.dimensions[0].kind.references().iter().all(|on| on.body() == "First"), "{:?}", d.dimensions[0].kind);
    assert_eq!(text(&mut s), was, "it reads as it did");
}

/// An edge rounded off is gone though another part has one in its place: what was on it isn't moved to that part
/// while its own body is there.
#[test]
fn another_parts_edge_in_the_same_place_isnt_taken() {
    let (mut s, sheet, [front, _]) = front_and_top();
    let view = ids::encode(front);
    run(&mut s, "drawing.dimension.add", json!({"view": view, "kind": {"length": {"edge": [50, 0, 20]}}}));
    let edge = json!({"edge": {"view": view, "edge": [50, 0, 20]}});
    run(&mut s, "drawing.note.add", json!({"anchor": edge, "at": [60, 40], "content": "Deburr"}));
    settled(&mut s, sheet);
    let lid = json!({"length": 100, "width": 50, "height": 10, "corner": [0, 0, 20], "operation": "new", "body_name": "Lid"});
    in_the_model(&mut s, "solid.box", lid);
    in_the_model(&mut s, "solid.fillet", json!({"edges": [[50, 0, 20]], "radius": 2, "body": "Block"}));
    let (before, steps) = (record(&s), s.undo.len());
    let reply = repaired(&mut s, front, false);
    assert_eq!(counts(&reply), [0, 2, 0], "{reply}");
    for item in reply["items"].as_array().unwrap() {
        assert_eq!(item["reason"], json!("nothing"), "{item}");
    }
    assert_eq!((record(&s), s.undo.len()), (before, steps), "nothing changed");
}

/// One lost with nowhere known that it was has an end at the cross drawn beside it all the same: what a grip there
/// puts back by hand. A centre mark has none.
#[test]
fn what_has_no_known_place_still_has_an_end_to_drag() {
    let (mut s, sheet, drawing, [note, datum, frame, _, symbol]) = annotated_hole();
    s.dimension_values = Default::default();
    delete_hole(&mut s, &drawing);
    let shown = settled(&mut s, sheet);
    let mut ends: Vec<_> = shown.lost_ends.iter().map(|end| (end.object, end.end)).collect();
    let mut want = vec![(note, 1), (datum, 0), (frame, 0), (symbol, 0)];
    ends.sort();
    want.sort();
    assert_eq!(ends, want);
    for end in &shown.lost_ends {
        let drawn = shown.scene.groups.iter().filter(|g| g.object == end.object && g.kind == solidcraft_geom::paper::ObjectKind::Lost);
        let crossed = drawn.flat_map(|g| &g.items).any(|item| {
            matches!(item, solidcraft_geom::paper::Item::Stroke { path, .. }
                if path.first().zip(path.last()).is_some_and(|(a, b)| ((a.start() + b.end()) * 0.5).dist(end.at_mm) < 1e-9))
        });
        assert!(crossed, "a cross is drawn at {end:?}");
    }
    let view = s.drawing("test").unwrap().dimensions[0].view;
    let reply = repaired(&mut s, view, true);
    assert_eq!(counts(&reply), [0, 6, 0], "{reply}");
}

/// A dimension that would read another number is left lost, though its hole is back where it was: its other end
/// has moved since, and nobody has seen the new number.
#[test]
fn a_dimension_that_would_read_another_number_stays_lost() {
    let (mut s, sheet, drawing, _) = annotated_hole();
    let view = s.drawing("test").unwrap().dimensions[0].view;
    let hole = json!({"centre": [56, 0, 10]});
    let across = json!({"linear": {"a": hole, "b": [100, 0, 0], "direction": "horizontal"}});
    let across = run(&mut s, "drawing.dimension.add", json!({"view": ids::encode(view), "kind": across}))["dimension"].clone();
    settled(&mut s, sheet);
    delete_hole(&mut s, &drawing);
    drill(&mut s, 50.0, 6.0);
    let block = s.doc.features[0].id.to_string();
    in_the_model(&mut s, "timeline.edit", json!({"feature": block, "set": {"length": 110}}));
    let reply = repaired(&mut s, view, false);
    let item = reply["items"].as_array().unwrap().iter().find(|item| item["object"] == across).unwrap();
    assert_eq!((&item["outcome"], &item["found"], &item["reason"]), (&json!("needs_you"), &json!(0), &json!("changed")), "{item}");
    let read = run(&mut s, "drawing.dimension.inspect", json!({"dimension": across}));
    assert_eq!(read["status"], json!("lost"), "{read}");
}

/// It refuses a call that names no view, one that isn't there, or too much; and against a design that isn't
/// built to its end, where things are only not made yet.
#[test]
fn a_repair_refuses_what_it_cant_look_at() {
    let (mut s, sheet, drawing, _) = annotated_hole();
    let view = ids::encode(s.drawing("test").unwrap().dimensions[0].view);
    settled(&mut s, sheet);
    let before = record(&s);
    for params in [json!({}), json!({"views": []}), json!({"views": ["0000000000000"]}), json!({"views": [3]}), json!({"views": [view], "all": true})]
    {
        assert!(s.execute(REPAIR, &params).is_err(), "{params}");
    }
    run(&mut s, "drawing.close", json!({}));
    let marker = s.doc.features.len() - 1;
    run(&mut s, "timeline.rollback", json!({"position": marker}));
    run(&mut s, "drawing.open", json!({"drawing": drawing}));
    let why = s.execute(REPAIR, &json!({"views": [view], "dry_run": true})).unwrap_err().to_string();
    assert!(why.contains("isn't built to its end"), "{why}");
    assert_eq!(record(&s), before);
}
