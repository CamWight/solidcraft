use serde_json::json;
use solidcraft_doc::ids;

use super::*;
use crate::drawing_scene::tests::{in_the_model, reopened};
use crate::schema::tests::conforms;

const EDIT: &str = "drawing.note.edit";
const INSPECT: &str = "drawing.note.inspect";

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    let reply = s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"));
    let schema = output_schema_for::<NoteResult>();
    assert!(conforms(schema.as_value(), schema.as_value(), &reply) || !matches!(id, HOLE | CHAMFER | INSPECT), "{id}: {reply}");
    reply
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    s.execute(id, &p).err().map(|e| e.to_string()).unwrap_or_else(|| panic!("accepted: {p}"))
}

/// A 100 x 60 x 20 mm block with a Ø6 hole through it at (20, 30), named `H`, and a Ø8 one 10 deep at (60, 30),
/// `B`, its top front edge (y = 0) chamfered by 2, `C`; and a drawing of it, open, with a top view at 1:1 whose
/// centre is at (200, 150) on its sheet, so the hole `H` is at (170, 150). The session and the view.
fn block() -> (Session, String) {
    let mut s = Session::default();
    run(&mut s, "solid.box", json!({"length": 100, "width": 60, "height": 20, "name": "Block"}));
    run(&mut s, "solid.hole", json!({"position": [20, 30, 20], "diameter": 6, "name": "H"}));
    run(&mut s, "solid.hole", json!({"position": [60, 30, 20], "diameter": 8, "depth": 10, "name": "B"}));
    run(&mut s, "solid.chamfer", json!({"edges": [[50, 0, 20]], "distance": 2, "name": "C"}));
    run(&mut s, "drawing.create", json!({}));
    let sheet = ids::encode(s.drawing("test").unwrap().sheets[0].id);
    let p = json!({"sheet": sheet, "view": "top", "scale": "1:1", "position_mm": [200, 150]});
    let view = run(&mut s, "drawing.view.base", p)["view"].as_str().unwrap().to_string();
    (s, view)
}

/// The rim of `H` in the top face, picked away from where its circle starts.
const RIM: [f64; 3] = [20.0, 33.0, 20.0];
/// The rim of `B`.
const OTHER: [f64; 3] = [60.0, 34.0, 20.0];

fn add(s: &mut Session, view: &str, extra: Value) -> Value {
    let mut p = json!({"view": view, "edge": {"point": RIM}, "at": [-70, 40]});
    p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    run(s, HOLE, p)
}

fn feature(s: &Session, name: &str) -> u64 {
    s.doc.find_feature(name).unwrap().id
}

fn inspect(s: &mut Session, note: &Value) -> Value {
    run(s, INSPECT, json!({"note": note}))
}

fn edit(s: &mut Session, note: &Value, callout: Value) -> Value {
    run(s, EDIT, json!({"note": note, "set": {"callout": callout}}));
    inspect(s, note)
}

/// Sheet 1 of the drawing open, drawn at once, as an export draws it: it waits for a font a text needs.
fn sheet_now(s: &Session) -> crate::drawing_scene::SheetScene {
    let d = s.drawing("test").unwrap();
    crate::drawing_scene::build(s, d, d.sheets[0].id).unwrap()
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("{v}"))
}

/// Picked in the view, the hole's callout says what the model says of it, saves the hole and no number, and its
/// leader aims at the hole's centre and stops on its rim. One undo step.
#[test]
fn a_callout_reads_the_hole_picked_and_its_leader_stops_on_the_rim() {
    let (mut s, view) = block();
    let before = s.drawing("test").unwrap().to_json().unwrap();
    let reply = add(&mut s, &view, json!({}));
    assert_eq!(reply["text"], "Ø6.00 THRU", "{reply}");
    assert_eq!(reply["status"], "ok", "{reply}");
    assert_eq!(reply["record"]["callout"], json!({"of": {"hole": {"feature": feature(&s, "H")}}}), "{reply}");
    assert_eq!(reply["callout"], json!({"kind": "hole", "feature": feature(&s, "H"), "count": 1, "follows_model": true}), "{reply}");
    let arrow = &reply["layout"]["arrows"][0];
    let centre = [0, 1].map(|i| number(&arrow["tip"][i]) + 3.0 * number(&arrow["points"][i]));
    assert!((centre[0] - 170.0).abs() < 1e-6 && (centre[1] - 150.0).abs() < 1e-6, "on the rim, towards the centre: {arrow}");
    // The sheet has the tip there too, for its grip.
    let sheet = sheet_now(&s);
    let [[tip, _]] = sheet.notes[0].leaders_mm[..] else { panic!("one leader: {:?}", sheet.notes) };
    assert!((tip.x - number(&arrow["tip"][0])).abs() < 1e-9 && (tip.y - number(&arrow["tip"][1])).abs() < 1e-9, "{tip:?}");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.drawing("test").unwrap().to_json().unwrap(), before, "one undo step");
}

/// It follows the model, and says why when its hole is gone, keeping the text it last had, in the file too.
#[test]
fn a_callout_follows_its_hole_and_stays_when_the_hole_goes() {
    let (mut s, view) = block();
    let note = add(&mut s, &view, json!({}))["note"].clone();
    let hole = feature(&s, "H");
    let wider = json!({"feature": hole, "command": "solid.hole", "params": {"position": [20, 30, 20], "diameter": 7, "depth": 5}});
    in_the_model(&mut s, "timeline.redefine", wider);
    assert_eq!(inspect(&mut s, &note)["text"], "Ø7.00 ↧ 5.00");
    in_the_model(&mut s, "timeline.suppress", json!({"feature": "H", "suppressed": true}));
    let off = inspect(&mut s, &note);
    assert_eq!((&off["status"], &off["text"]), (&json!("suppressed"), &json!("Ø7.00 ↧ 5.00")), "{off}");
    in_the_model(&mut s, "timeline.suppress", json!({"feature": "H", "suppressed": false}));
    in_the_model(&mut s, "timeline.delete", json!({"feature": "H"}));
    // `↧` may need a font to fall back to, which a layout never waits for.
    sheet_now(&s);
    let lost = inspect(&mut s, &note);
    assert_eq!(lost["status"], "lost", "{lost}");
    assert_eq!(lost["text"], "Ø7.00 ↧ 5.00", "the text it last had, not the one it was placed with: {lost}");
    assert!(lost["why"].as_str().unwrap().contains("is gone"), "{lost}");
    assert_eq!(lost["layout"]["leaders"], json!([]), "nothing to point at: {lost}");
    let drawing = s.open_drawing.unwrap();
    let mut opened = reopened(&mut s, drawing, "callout.solidcraft");
    assert_eq!(inspect(&mut opened, &note)["text"], "Ø7.00 ↧ 5.00", "the file keeps it");
}

/// Every option is edited in place: the typed text, the decimals, the count, the hole, and where the leader ends.
#[test]
fn a_callouts_options_are_edited() {
    let (mut s, view) = block();
    let note = add(&mut s, &view, json!({}))["note"].clone();
    assert_eq!(edit(&mut s, &note, json!({"text": "{callout} TYP", "decimals": 0}))["text"], "Ø6 THRU TYP");
    let typed = edit(&mut s, &note, json!({"text": "REAM"}));
    assert_eq!((&typed["text"], &typed["callout"]["follows_model"]), (&json!("REAM"), &json!(false)), "{typed}");
    assert!(typed["warnings"][0].as_str().unwrap().contains("doesn't follow the model"), "{typed}");
    assert_eq!(edit(&mut s, &note, json!({"text": null, "decimals": null, "count": "after"}))["text"], "Ø6.00 THRU");
    // Pinned where it was picked, then aimed at the centre again. A picked place is kept along the edge's drawn
    // line, whose short straight pieces run 0.009 mm inside this circle.
    let pinned = edit(&mut s, &note, json!({"edge": {"point": RIM}, "at_edge": "picked"}));
    let tip = &pinned["layout"]["arrows"][0]["tip"];
    assert!((number(&tip[0]) - 170.0).abs() < 0.02 && (number(&tip[1]) - 153.0).abs() < 0.02, "{pinned}");
    assert!(pinned["record"]["anchor"]["edge"].get("along").is_some(), "{pinned}");
    assert!(edit(&mut s, &note, json!({"at_edge": "middle"}))["record"]["anchor"]["edge"].get("along").is_none());
    let moved = edit(&mut s, &note, json!({"edge": {"point": OTHER}}));
    assert_eq!(moved["text"], "Ø8.00 ↧ 10.00", "it reads the hole it was moved to: {moved}");
    let steps = s.undo.len();
    let same = run(&mut s, EDIT, json!({"note": note, "set": {"callout": {"count": "after"}}}));
    assert_eq!((&same["changed"], s.undo.len()), (&json!([]), steps), "no change is no undo step");
    for (set, why) in [
        (json!({"content": "Ø9"}), "callout.text"),
        (json!({"callout": {"at_edge": "picked"}}), "needs `edge`"),
        (json!({"callout": {"text": "{value}"}}), "text"),
        (json!({"callout": {"edge": {"point": [50, 60, 20]}}}), "no Hole feature"),
        (json!({"branches": {"add": [{"edge": {"point": RIM}}]}}), "same feature"),
    ] {
        let said = refused(&mut s, EDIT, json!({"note": note, "set": set}));
        assert!(said.contains(why), "{set}: {said}");
    }
    let plain = run(&mut s, "drawing.note.add", json!({"anchor": {"view": view}, "at": [0, 0], "content": "A"}))["note"].clone();
    assert!(refused(&mut s, EDIT, json!({"note": plain, "set": {"callout": {"decimals": 1}}})).contains("this note is none"));
    run(&mut s, "drawing.note.delete", json!({"note": note}));
    assert!(refused(&mut s, INSPECT, json!({"note": note})).contains("no note"));
}

/// Six holes of one feature read with their count, and each picked one has its own leader.
#[test]
fn one_callout_points_at_several_holes_of_its_feature() {
    let mut s = Session::default();
    run(&mut s, "solid.box", json!({"length": 100, "width": 60, "height": 20}));
    run(&mut s, "sketch.create", json!({"plane": {"origin": [0, 0, 20], "x_dir": [1, 0, 0], "y_dir": [0, 1, 0]}, "name": "Pts"}));
    for (id, x) in [("a", 20), ("b", 50), ("c", 80)] {
        run(&mut s, "sketch.point", json!({"point": [x, 30], "id": id}));
    }
    run(&mut s, "sketch.finish", json!({}));
    run(&mut s, "solid.hole", json!({"sketch": "Pts", "points": ["a", "b", "c"], "diameter": 6, "name": "Row"}));
    run(&mut s, "drawing.create", json!({}));
    let sheet = ids::encode(s.drawing("test").unwrap().sheets[0].id);
    let view = run(&mut s, "drawing.view.base", json!({"sheet": sheet, "view": "top", "scale": "1:1", "position_mm": [200, 150]}))["view"].clone();
    let p = json!({"view": view, "edge": {"point": [50, 33, 20]}, "at": [0, 60], "edges": [{"point": [20, 33, 20]}, {"point": [80, 33, 20]}]});
    let reply = run(&mut s, HOLE, p);
    assert_eq!(reply["text"], "3× Ø6.00 THRU", "{reply}");
    assert_eq!(reply["record"]["callout"]["of"], json!({"hole": {"feature": feature(&s, "Row"), "point": "b"}}), "the hole picked: {reply}");
    assert_eq!(reply["layout"]["leaders"].as_array().unwrap().len(), 3, "{reply}");
}

/// A chamfer's note is the same tool's: its size, its count only when asked for, and following the model.
#[test]
fn a_chamfer_note_reads_the_chamfer_picked() {
    let (mut s, view) = block();
    let p = json!({"view": view, "edge": {"point": [50, 2, 20]}, "at": [0, -60]});
    let reply = run(&mut s, CHAMFER, p);
    assert_eq!((&reply["text"], &reply["status"]), (&json!("2.00 × 45°"), &json!("ok")), "{reply}");
    assert_eq!(reply["callout"]["kind"], "chamfer", "{reply}");
    let note = reply["note"].clone();
    let chamfer = feature(&s, "C");
    in_the_model(
        &mut s,
        "timeline.redefine",
        json!({"feature": chamfer, "command": "solid.chamfer", "params": {"edges": [[50, 0, 20]], "distance": 3}}),
    );
    assert_eq!(inspect(&mut s, &note)["text"], "3.00 × 45°");
    // Each tool takes its own edges. The chamfer's is at y = 3 now.
    let said = refused(&mut s, HOLE, json!({"view": view, "edge": {"point": [50, 3, 20]}, "at": [0, -60]}));
    assert!(said.contains("no Hole feature"), "{said}");
    let said = refused(&mut s, CHAMFER, json!({"view": view, "edge": {"point": RIM}, "at": [0, 0]}));
    assert!(said.contains("no Chamfer feature"), "{said}");
}

/// Where the leader of the note in `reply` ends on the sheet.
fn tip(reply: &Value) -> [f64; 2] {
    let tip = &reply["layout"]["arrows"][0]["tip"];
    [number(&tip[0]), number(&tip[1])]
}

fn at(place: [f64; 2], wanted: [f64; 2]) -> bool {
    place.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.01)
}

/// The middles of the chamfer's two long edges in the block's top view: the outer one at y = 0, the inner at y = 2.
const OUTER: [f64; 2] = [200.0, 120.0];
const INNER: [f64; 2] = [200.0, 122.0];

/// Whichever edge of a chamfer is picked, its leader ends on the one nearest the text, so it never runs across the
/// chamfer; the text moved to the other side takes it along, in the same undo step.
#[test]
fn a_chamfer_notes_leader_ends_on_the_edge_nearest_its_text() {
    let (mut s, view) = block();
    for picked in [[50, 2, 20], [50, 0, 18]] {
        for (text, wanted) in [([0.0, -60.0], OUTER), ([0.0, 40.0], INNER)] {
            let p = json!({"view": view, "edge": {"point": picked}, "at": text});
            let shown = crate::drawing_callout::Draft::new(&s, CalloutKind::Chamfer, &json!({"view": view, "edge": {"point": picked}, "at": [0, 0]}));
            let shown = shown.unwrap().scene(&s, text).unwrap();
            let reply = run(&mut s, CHAMFER, p);
            assert!(at(tip(&reply), wanted), "picked {picked:?}, text at {text:?}: {reply}");
            let id = ids::decode(reply["note"].as_str().unwrap()).unwrap();
            let sheet = sheet_now(&s);
            let drawn = sheet.scene.groups.iter().find(|group| group.object == id).unwrap();
            assert_eq!(drawn.items, shown.groups[0].items, "the preview at {text:?}");
            run(&mut s, "edit.undo", json!({}));
        }
    }
    let note = run(&mut s, CHAMFER, json!({"view": view, "edge": {"point": [50, 2, 20]}, "at": [0, -60]}))["note"].clone();
    run(&mut s, EDIT, json!({"note": note, "set": {"at": [0, 40]}}));
    assert!(at(tip(&inspect(&mut s, &note)), INNER));
    run(&mut s, "edit.undo", json!({}));
    assert!(at(tip(&inspect(&mut s, &note)), OUTER), "the text and its leader go back in one step");
    run(&mut s, "drawing.object.move", json!({"objects": [note], "by_mm": [0, 100]}));
    assert!(at(tip(&inspect(&mut s, &note)), INNER));
    // Past the chamfer's end, its short edge there is the nearest.
    run(&mut s, EDIT, json!({"note": note, "set": {"at": [90, -29]}}));
    assert!(at(tip(&inspect(&mut s, &note)), [250.0, 121.0]));
}

/// A place picked or dragged on a chamfer's edge stays the leader's end, wherever the text goes; put back to the
/// default, the leader ends on the nearest edge again.
#[test]
fn a_place_picked_on_a_chamfer_stays_its_leaders_end() {
    let (mut s, view) = block();
    let p = json!({"view": view, "edge": {"point": [30, 2, 20]}, "at": [0, -60], "at_edge": "picked"});
    let reply = run(&mut s, CHAMFER, p);
    let picked = [180.0, 122.0];
    assert!(at(tip(&reply), picked), "{reply}");
    let note = reply["note"].clone();
    run(&mut s, EDIT, json!({"note": note, "set": {"at": [10, -70]}}));
    assert!(at(tip(&inspect(&mut s, &note)), picked));
    run(&mut s, "drawing.object.move", json!({"objects": [note], "by_mm": [0, 5]}));
    assert!(at(tip(&inspect(&mut s, &note)), picked));
    assert!(at(tip(&edit(&mut s, &note, json!({"at_edge": "middle"}))), OUTER));
}

/// A chamfer note saved with its leader on the farther edge opens, is drawn and has its text edited as it was
/// saved: only moving it chooses the edge again. A hole's leader never moves to another edge.
#[test]
fn a_saved_chamfer_note_keeps_its_leaders_place() {
    let (mut s, view) = block();
    let note = run(&mut s, CHAMFER, json!({"view": view, "edge": {"point": [50, 2, 20]}, "at": [0, 40]}))["note"].clone();
    let id = ids::decode(note.as_str().unwrap()).unwrap();
    s.edit_drawing(EDIT, |d| {
        let at = d.notes.index_of(id).unwrap();
        Arc::make_mut(&mut d.notes[at]).at = [0.0, -60.0];
        Ok(())
    })
    .unwrap();
    let drawing = s.drawing("test").unwrap().id;
    let mut s = reopened(&mut s, drawing, "chamfer.solidcraft");
    assert!(at(tip(&inspect(&mut s, &note)), INNER));
    assert!(at(tip(&edit(&mut s, &note, json!({"text": "{callout} TYP"}))), INNER));
    run(&mut s, EDIT, json!({"note": note, "set": {"at": [0, -61]}}));
    assert!(at(tip(&inspect(&mut s, &note)), OUTER));
    let hole = add(&mut s, &view, json!({"at": [-30, 60]}));
    let saved = hole["record"]["anchor"].clone();
    run(&mut s, EDIT, json!({"note": hole["note"], "set": {"at": [-30, -60]}}));
    assert_eq!(inspect(&mut s, &hole["note"])["record"]["anchor"], saved);
}

/// The preview is the callout as it will be placed, wherever the pointer takes it, and adds nothing.
#[test]
fn the_preview_is_the_callout_and_adds_nothing() {
    let (mut s, view) = block();
    let before = s.drawing("test").unwrap().to_json().unwrap();
    let p = json!({"view": view, "edge": {"point": RIM}, "at": [-70, 40]});
    let mut draft = crate::drawing_callout::Draft::new(&s, CalloutKind::Hole, &p).unwrap();
    let shown = [[-70.0, 40.0], [60.0, -30.0]].map(|at| draft.scene(&s, at).unwrap());
    assert_eq!(s.drawing("test").unwrap().to_json().unwrap(), before);
    assert_eq!((draft.text(), draft.warnings()), ("Ø6.00 THRU", &[][..]));
    let typed = json!({"view": view, "edge": {"point": RIM}, "at": [-70, 40], "text": "REAM"});
    let typed = crate::drawing_callout::Draft::new(&s, CalloutKind::Hole, &typed).unwrap();
    assert!(typed.warnings()[0].contains("doesn't follow the model"), "{:?}", typed.warnings());
    // Each place as an add there draws it.
    for (at, shown) in [[-70.0, 40.0], [60.0, -30.0]].into_iter().zip(shown) {
        let placed = add(&mut s, &view, json!({"at": at}));
        let d = s.drawing("test").unwrap().clone();
        let scene = crate::drawing_scene::build(&s, &d, d.sheets[0].id).unwrap();
        let id = ids::decode(placed["note"].as_str().unwrap()).unwrap();
        let drawn = scene.scene.groups.iter().find(|group| group.object == id).unwrap();
        assert_eq!(drawn.items, shown.groups[0].items, "at {at:?}");
        run(&mut s, "edit.undo", json!({}));
    }
}

/// Let go of anywhere, a leader's end lands on the edge where the view draws it nearest: here on the rim, a quarter
/// turn on from where it was picked.
#[test]
fn a_leader_let_go_of_lands_on_the_edge_as_the_view_draws_it() {
    let (mut s, view) = block();
    let note = add(&mut s, &view, json!({}))["note"].clone();
    let id = ids::decode(&view).unwrap();
    let name = |s: &Session, point: [f64; 3]| {
        let pick = solidcraft_doc::drawing::dimension::EdgePick::Point(cad_values::Vec3::new(point[0], point[1], point[2]));
        let edge = s.doc.edge_reference(&s.model, &pick, &[]).unwrap();
        s.doc.edge_pick(&s.model, &edge).unwrap()
    };
    let solidcraft_doc::drawing::dimension::EdgePick::Index { body, index } = name(&s, RIM) else { panic!("an index") };
    // The hole is drawn at (170, 150), 3 mm in radius.
    let at = crate::drawing_callout::place_on_edge(&s, id, &body, index, &[], cad_values::Vec2::new(180.0, 150.0)).unwrap();
    assert!((at.x - 23.0).abs() < 0.01 && (at.y - 30.0).abs() < 0.3 && (at.z - 20.0).abs() < 1e-9, "{at:?}");
    let pinned = edit(&mut s, &note, json!({"edge": {"point": [at.x, at.y, at.z]}, "at_edge": "picked"}));
    let tip = &pinned["layout"]["arrows"][0]["tip"];
    assert!((number(&tip[0]) - 173.0).abs() < 0.01, "{pinned}");
    assert_eq!(crate::drawing_callout::place_on_edge(&s, id, "Gone", index, &[], cad_values::Vec2::ZERO), None);
}

/// Hostile values in each place: refused or placed, never a panic.
#[test]
fn hostile_callouts_never_panic() {
    let (mut s, view) = block();
    for value in crate::tests::hostile_values() {
        for key in ["view", "edge", "at", "text", "decimals", "count", "cap_mm", "wrap_mm", "align", "at_edge", "edges"] {
            let mut p = json!({"view": view, "edge": {"point": RIM}, "at": [-70, 40]});
            p[key] = value.clone();
            for cmd in [HOLE, CHAMFER] {
                if let Err(crate::EngineError::Internal(_, msg)) = s.execute(cmd, &p) {
                    panic!("{cmd} {p}: {msg}");
                }
            }
        }
    }
}
