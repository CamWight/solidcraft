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

/// A 100 x 60 x 20 mm block with a ⌀6 hole through it at (20, 30), named `H`, and a ⌀8 one 10 deep at (60, 30),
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
    assert_eq!(reply["text"], "⌀6.00 THRU", "{reply}");
    assert_eq!(reply["status"], "ok", "{reply}");
    assert_eq!(reply["record"]["callout"], json!({"of": {"hole": {"feature": feature(&s, "H")}}}), "{reply}");
    assert_eq!(
        reply["callout"],
        json!({"kind": "hole", "feature": feature(&s, "H"), "count": 1, "follows_model": true,
        "pieces": [{"key": "size", "text": "⌀6.00"}, {"key": "depth", "text": "THRU"}]}),
        "{reply}"
    );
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
    assert_eq!(inspect(&mut s, &note)["text"], "⌀7.00 ↧ 5.00");
    in_the_model(&mut s, "timeline.suppress", json!({"feature": "H", "suppressed": true}));
    let off = inspect(&mut s, &note);
    assert_eq!((&off["status"], &off["text"]), (&json!("suppressed"), &json!("⌀7.00 ↧ 5.00")), "{off}");
    in_the_model(&mut s, "timeline.suppress", json!({"feature": "H", "suppressed": false}));
    in_the_model(&mut s, "timeline.delete", json!({"feature": "H"}));
    // `↧` may need a font to fall back to, which a layout never waits for.
    sheet_now(&s);
    let lost = inspect(&mut s, &note);
    assert_eq!(lost["status"], "lost", "{lost}");
    assert_eq!(lost["text"], "⌀7.00 ↧ 5.00", "the text it last had, not the one it was placed with: {lost}");
    assert!(lost["why"].as_str().unwrap().contains("is gone"), "{lost}");
    assert_eq!(lost["layout"]["leaders"], json!([]), "nothing to point at: {lost}");
    let drawing = s.open_drawing.unwrap();
    let mut opened = reopened(&mut s, drawing, "callout.solidcraft");
    assert_eq!(inspect(&mut opened, &note)["text"], "⌀7.00 ↧ 5.00", "the file keeps it");
}

/// While a callout's hole isn't found the sheet keeps its last text, so a changed text is refused, saying why, and
/// nothing is saved. The same text again, and its decimals, are still taken.
#[test]
fn a_callout_whose_hole_is_not_found_refuses_a_changed_text() {
    let (mut s, view) = block();
    let note = add(&mut s, &view, json!({}))["note"].clone();
    let text = |after: &str| json!([{"field": {"source": "callout", "key": "size"}}, {"text": after}]);
    assert_eq!(edit(&mut s, &note, json!({"text": text(" REAM")}))["text"], "⌀6.00 REAM");
    for (why, cmd, p) in
        [("suppressed", "timeline.suppress", json!({"feature": "H", "suppressed": true})), ("is gone", "timeline.delete", json!({"feature": "H"}))]
    {
        in_the_model(&mut s, cmd, p);
        let before = inspect(&mut s, &note)["record"].clone();
        let said = refused(&mut s, EDIT, json!({"note": note, "set": {"callout": {"text": text(" TYP")}}}));
        assert!(said.contains(why), "{said}");
        assert_eq!(edit(&mut s, &note, json!({"text": text(" REAM")}))["record"], before, "{why}");
    }
    assert_eq!(edit(&mut s, &note, json!({"decimals": 1}))["record"]["callout"]["decimals"], 1);
}

/// What a window that edits a placed callout shows before anything is saved: each piece's words with the decimals it
/// has, and the text's box as it will be. Asking changes nothing.
#[test]
fn a_placed_callout_is_read_as_it_would_be_changed_to() {
    use solidcraft_doc::drawing::callout::Piece;
    use solidcraft_doc::drawing::rich_content::RichContent;
    use solidcraft_geom::cell::{Content, HAlign, Part};
    let (mut s, view) = block();
    let note = add(&mut s, &view, json!({}))["note"].clone();
    let id = ids::decode(note.as_str().unwrap()).unwrap();
    let before = s.drawing("test").unwrap().to_json().unwrap();
    let said = |s: &Session, decimals| crate::drawing_callout::placed_pieces(s, id, decimals).unwrap();
    let pieces = |size: &str| vec![(Piece::Size, size.to_owned()), (Piece::Depth, "THRU".to_owned())];
    assert_eq!(said(&s, None), pieces("⌀6.00"));
    assert_eq!(said(&s, Some(0)), pieces("⌀6"));
    assert_eq!(said(&s, Some(3)), pieces("⌀6.000"));
    // A longer text's box is wider, so its place goes further to stay where its left side is.
    sheet_now(&s);
    let typed = Content(vec![Piece::Size.part(), Part::Text(" REAM AFTER WELDING".into())]);
    let place = |text: Option<RichContent>| {
        let changed = crate::cmd::NoteDrag::changed(&s, id, |note| note.callout.as_mut().unwrap().text = text);
        changed.unwrap().place_aligned(HAlign::Right).unwrap()
    };
    let (as_it_is, longer) = (place(None), place(Some(RichContent::plain(&typed))));
    assert!(longer[0] > as_it_is[0] + 5.0 && as_it_is[0] > -70.0, "measured with the words it will have: {as_it_is:?} {longer:?}");
    assert_eq!(s.drawing("test").unwrap().to_json().unwrap(), before, "nothing is saved");
    let plain = run(&mut s, "drawing.note.add", json!({"anchor": {"view": view}, "at": [0, 0], "content": "A"}))["note"].clone();
    let plain = ids::decode(plain.as_str().unwrap()).unwrap();
    assert_eq!(crate::drawing_callout::placed_pieces(&s, plain, None).unwrap(), [], "a plain note has none");
    assert!(crate::drawing_callout::placed_pieces(&s, id ^ 1, None).is_err(), "no such note");
}

/// A callout's text on its leader's line, placed so and edited to it and back: its first line above the leader's line,
/// the rest under it, the box round both. The default stays beside the leader, and saves nothing more.
#[test]
fn a_callouts_text_stands_on_its_leaders_line() {
    let (mut s, view) = block();
    let beside = add(&mut s, &view, json!({"text": "{size}\nTYP"}));
    assert_eq!(beside["record"].get("leader_text"), None, "{beside}");
    let on = add(&mut s, &view, json!({"text": "{size}\nTYP", "leader_text": "on_line"}));
    assert_eq!(on["record"]["leader_text"], "on_line", "{on}");
    // Its line is level with its place: 40 above the view's centre, at (200, 150).
    let leader = on["layout"]["leaders"][0].as_array().unwrap().clone();
    let y = |p: &Value| number(&p[1]);
    assert!(leader.len() == 3 && (y(&leader[1]) - 190.0).abs() < 1e-9 && (y(&leader[2]) - 190.0).abs() < 1e-9, "{on}");
    let corners = on["layout"]["text_box"].as_array().unwrap().clone();
    assert!(y(&corners[0]) < 186.0 && y(&corners[2]) > 194.0, "above the line and under it: {on}");
    // The hole is to the right of the text, so the line runs left over the longest row, to the text box's left side.
    assert!((number(&leader[2][0]) - number(&corners[0][0])).abs() < 1e-6, "as long as the longest row: {on}");
    let undo = s.undo.len();
    let edit = |s: &mut Session, word: &str| run(s, EDIT, json!({"note": on["note"], "set": {"leader_text": word}}))["changed"].clone();
    assert_eq!((edit(&mut s, "on_line"), s.undo.len()), (json!([]), undo), "as it is: nothing to do");
    assert_eq!((edit(&mut s, "beside"), s.undo.len()), (json!(["leader_text"]), undo + 1));
    assert_eq!(inspect(&mut s, &on["note"])["layout"], beside["layout"]);
    assert_eq!(edit(&mut s, "on_line"), json!(["leader_text"]));
    assert_eq!(inspect(&mut s, &on["note"])["layout"], on["layout"]);
    for hostile in [json!("under"), json!(null), json!(1)] {
        refused(&mut s, EDIT, json!({"note": on["note"], "set": {"leader_text": hostile}}));
    }
}

/// Every option is edited in place: the typed text, its pieces, the decimals, the hole, and where the leader ends.
#[test]
fn a_callouts_options_are_edited() {
    let (mut s, view) = block();
    let note = add(&mut s, &view, json!({}))["note"].clone();
    assert_eq!(edit(&mut s, &note, json!({"text": "{callout} TYP", "decimals": 0}))["text"], "⌀6 THRU TYP");
    let typed = edit(&mut s, &note, json!({"text": "REAM"}));
    assert_eq!((&typed["text"], &typed["callout"]["follows_model"]), (&json!("REAM"), &json!(false)), "{typed}");
    assert!(typed["warnings"][0].as_str().unwrap().contains("doesn't follow the model"), "{typed}");
    let pieces = edit(&mut s, &note, json!({"text": "{size} H7 {depth}"}));
    assert_eq!((&pieces["text"], &pieces["callout"]["follows_model"]), (&json!("⌀6 H7 THRU"), &json!(true)), "{pieces}");
    // The parts it is saved as are taken back as they are.
    let parts = pieces["record"]["callout"]["text"].clone();
    assert_eq!((&parts[0]["field"]["source"], &parts[0]["field"]["key"]), (&json!("callout"), &json!("size")), "{parts}");
    assert_eq!(edit(&mut s, &note, json!({"text": parts}))["record"], pieces["record"]);
    assert_eq!(edit(&mut s, &note, json!({"text": null, "decimals": null}))["text"], "⌀6.00 THRU");
    // Pinned where it was picked, then aimed at the centre again. A picked place is kept along the edge's drawn
    // line, whose short straight pieces run 0.009 mm inside this circle.
    let pinned = edit(&mut s, &note, json!({"edge": {"point": RIM}, "at_edge": "picked"}));
    let tip = &pinned["layout"]["arrows"][0]["tip"];
    assert!((number(&tip[0]) - 170.0).abs() < 0.02 && (number(&tip[1]) - 153.0).abs() < 0.02, "{pinned}");
    assert!(pinned["record"]["anchor"]["edge"].get("along").is_some(), "{pinned}");
    assert!(edit(&mut s, &note, json!({"at_edge": "middle"}))["record"]["anchor"]["edge"].get("along").is_none());
    let moved = edit(&mut s, &note, json!({"edge": {"point": OTHER}}));
    assert_eq!(moved["text"], "⌀8.00 ↧ 10.00", "it reads the hole it was moved to: {moved}");
    let steps = s.undo.len();
    let same = run(&mut s, EDIT, json!({"note": note, "set": {"callout": {"text": null}}}));
    assert_eq!((&same["changed"], s.undo.len()), (&json!([]), steps), "no change is no undo step");
    for (set, why) in [
        (json!({"content": "⌀9"}), "callout.text"),
        (json!({"callout": {"at_edge": "picked"}}), "needs `edge`"),
        (json!({"callout": {"text": "{value}"}}), "text"),
        (json!({"callout": {"text": [{"field": {"source": "prompt", "key": "finish"}}]}}), "pieces of what its hole"),
        (json!({"callout": {"text": [{"field": {"source": "drawing", "key": "weight"}}]}}), "no field `weight`"),
        (json!({"content": [{"field": {"source": "callout", "key": "size"}}]}), "callout"),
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

/// Added turned, a callout is the one added level and turned afterwards: kept as 0 up to 360 degrees, the same drawing
/// and the same leader's end, and previewed so. Both callouts take it.
#[test]
fn a_callout_is_added_turned_as_an_edit_turns_it() {
    let (mut s, view) = block();
    let drawn = |s: &Session, note: &Value| {
        let id = ids::decode(note.as_str().unwrap()).unwrap();
        sheet_now(s).scene.groups.into_iter().find(|group| group.object == id).unwrap().items
    };
    for (cmd, kind, edge) in [(HOLE, CalloutKind::Hole, RIM), (CHAMFER, CalloutKind::Chamfer, [50.0, 2.0, 20.0])] {
        for on in ["beside", "on_line"] {
            let mut p = json!({"view": view, "edge": {"point": edge}, "at": [-70, 40], "leader_text": on, "rotation": -270});
            let preview = crate::drawing_callout::Draft::new(&s, kind, &p).unwrap().scene(&s, [-70.0, 40.0]).unwrap();
            let steps = s.undo.len();
            let turned = run(&mut s, cmd, p.clone());
            assert_eq!((&turned["record"]["rotation"], s.undo.len()), (&json!(90.0), steps + 1), "{cmd}: {turned}");
            let shown = drawn(&s, &turned["note"]);
            assert_eq!(preview.groups[0].items, shown, "{cmd}, {on}: as previewed");
            p.as_object_mut().unwrap().remove("rotation");
            let level = run(&mut s, cmd, p.clone());
            assert_eq!(level["record"].get("rotation"), None, "{cmd}: level by itself: {level}");
            assert_ne!(drawn(&s, &level["note"]), shown, "{cmd}, {on}");
            run(&mut s, EDIT, json!({"note": level["note"], "set": {"rotation": 90}}));
            assert_eq!(drawn(&s, &level["note"]), shown, "{cmd}, {on}: as an edit turns it");
            p["rotation"] = json!("steep");
            assert!(refused(&mut s, cmd, p).contains("rotation"));
        }
    }
}

/// Styles stay on the pieces they were given: as the hole changes, once it is gone, and in the file.
#[test]
fn a_callouts_styles_stay_with_its_pieces() {
    let (mut s, view) = block();
    let note = add(&mut s, &view, json!({}))["note"].clone();
    // As a field is saved: with its format, which says nothing here.
    let piece = |key: &str| json!({"field": {"source": "callout", "key": key, "format": {"unit": null, "decimals": null}}});
    let text = json!([{"runs": [{"content": piece("size"), "style": {"bold": true}}, {"content": {"text": " REAM "}}, {"content": piece("depth")}]}]);
    let styled = edit(&mut s, &note, json!({"text": text}));
    assert_eq!((&styled["text"], &styled["record"]["callout"]["text"]), (&json!("⌀6.00 REAM THRU"), &text), "{styled}");
    let last = |size: &str, depth: &str| {
        let runs = json!([{"content": {"text": size}, "style": {"bold": true}}, {"content": {"text": " REAM "}}, {"content": {"text": depth}}]);
        json!([{"runs": runs}])
    };
    assert_eq!(styled["record"]["content"], last("⌀6.00", "THRU"), "{styled}");
    let wider = json!({"feature": feature(&s, "H"), "command": "solid.hole", "params": {"position": [20, 30, 20], "diameter": 7, "depth": 5}});
    in_the_model(&mut s, "timeline.redefine", wider);
    assert_eq!(inspect(&mut s, &note)["text"], "⌀7.00 REAM ↧ 5.00");
    in_the_model(&mut s, "timeline.delete", json!({"feature": "H"}));
    let drawing = s.open_drawing.unwrap();
    let mut opened = reopened(&mut s, drawing, "styled-callout.solidcraft");
    let lost = inspect(&mut opened, &note);
    assert_eq!((&lost["status"], &lost["text"]), (&json!("lost"), &json!("⌀7.00 REAM ↧ 5.00")), "{lost}");
    assert_eq!(lost["record"]["content"], last("⌀7.00", "↧ 5.00"), "the file keeps its styles too: {lost}");
    let said = refused(
        &mut opened,
        EDIT,
        json!({"note": note, "set": {"callout": {"text": [{"runs": [{"content": {"text": "A"}, "style": {"size_mm": 900}}]}]}}}),
    );
    assert!(said.contains("text height"), "{said}");
}

/// A field of the sheet in a callout's text follows the sheet, beside the pieces that follow the hole.
#[test]
fn a_callouts_sheet_field_follows_its_sheet() {
    let (mut s, view) = block();
    let field = |source: &str, key: &str| json!({"field": {"source": source, "key": key}});
    let text = json!([field("callout", "size"), {"text": " SHEET "}, field("sheet", "name")]);
    let note = add(&mut s, &view, json!({"text": text}));
    assert_eq!((&note["text"], &note["callout"]["follows_model"]), (&json!("⌀6.00 SHEET Sheet 1"), &json!(true)), "{note}");
    assert_eq!(note["fields"][0]["key"], "name", "{note}");
    let sheet = ids::encode(s.drawing("test").unwrap().sheets[0].id);
    run(&mut s, "drawing.sheet.set", json!({"sheet": sheet, "name": "Lid"}));
    assert_eq!(inspect(&mut s, &note["note"])["text"], "⌀6.00 SHEET Lid");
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
    assert_eq!(reply["text"], "3× ⌀6.00 THRU", "{reply}");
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

/// The preview is the callout as it will be placed, wherever the pointer takes it, and adds nothing.
#[test]
fn the_preview_is_the_callout_and_adds_nothing() {
    let (mut s, view) = block();
    let before = s.drawing("test").unwrap().to_json().unwrap();
    let p = json!({"view": view, "edge": {"point": RIM}, "at": [-70, 40]});
    let mut draft = crate::drawing_callout::Draft::new(&s, CalloutKind::Hole, &p).unwrap();
    let shown = [[-70.0, 40.0], [60.0, -30.0]].map(|at| draft.scene(&s, at).unwrap());
    assert_eq!(s.drawing("test").unwrap().to_json().unwrap(), before);
    assert_eq!((draft.text().text(), draft.warnings()), ("⌀6.00 THRU".to_owned(), &[][..]));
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

/// Each other leader let go of on a rim ends there, in its place among them, while one aimed at a hole stays aimed.
/// It keeps its place on the rim when the hole grows, and `at_edge: middle` aims them all at their holes again. One undo
/// step each.
#[test]
fn a_callouts_other_leaders_stay_where_they_are_let_go_of() {
    let mut s = Session::default();
    run(&mut s, "solid.box", json!({"length": 100, "width": 60, "height": 20}));
    run(&mut s, "sketch.create", json!({"plane": {"origin": [0, 0, 20], "x_dir": [1, 0, 0], "y_dir": [0, 1, 0]}, "name": "Pts"}));
    for (id, x) in [("a", 20), ("b", 50), ("c", 80)] {
        run(&mut s, "sketch.point", json!({"point": [x, 30], "id": id}));
    }
    run(&mut s, "sketch.finish", json!({}));
    run(&mut s, "solid.hole", json!({"sketch": "Pts", "points": ["a", "b", "c"], "diameter": 6, "name": "Row"}));
    run(&mut s, "solid.hole", json!({"position": [60, 50, 20], "diameter": 8, "name": "Other"}));
    run(&mut s, "drawing.create", json!({}));
    let sheet = ids::encode(s.drawing("test").unwrap().sheets[0].id);
    let view = run(&mut s, "drawing.view.base", json!({"sheet": sheet, "view": "top", "scale": "1:1", "position_mm": [200, 150]}))["view"].clone();
    let p = json!({"view": view, "edge": {"point": [20, 33, 20]}, "at": [0, 60], "edges": [{"point": [50, 33, 20]}, {"point": [80, 33, 20]}]});
    let note = run(&mut s, HOLE, p)["note"].clone();
    let edit = |s: &mut Session, set: Value| {
        run(s, EDIT, json!({"note": note, "set": set}));
        inspect(s, &note)
    };
    let tips = |reply: &Value| -> Vec<[f64; 2]> {
        reply["layout"]["arrows"].as_array().unwrap().iter().map(|arrow| [number(&arrow["tip"][0]), number(&arrow["tip"][1])]).collect()
    };
    let within = |a: [f64; 2], b: [f64; 2], by: f64| (a[0] - b[0]).abs() < by && (a[1] - b[1]).abs() < by;
    let near = |a: [f64; 2], b: [f64; 2]| within(a, b, 1e-6);
    // A place on a rim is kept along the short straight pieces it is drawn with: how far inside the rim they run.
    let inside = |s: &Session, radius: f64| -> f64 {
        let pick = solidcraft_doc::drawing::dimension::EdgePick::Point(cad_values::Vec3::new(50.0, 30.0 + radius, 20.0));
        let rim = s.doc.edge_reference(&s.model, &pick, &[]).unwrap();
        let along = (0..4000).filter_map(|i| s.doc.edge_along(&s.model, &rim, Some(f64::from(i) / 4000.0)).1);
        let deepest = along.map(|p| radius - ((p.x - 50.0) * (p.x - 50.0) + (p.y - 30.0) * (p.y - 30.0)).sqrt()).fold(0.0, f64::max);
        assert!(deepest > 1e-6 && deepest < 0.01 * radius, "{deepest} inside a rim of {radius}");
        // A hundredth more, for a piece whose middle falls between two of the places tried.
        1.01 * deepest
    };
    let small = inside(&s, 3.0);
    let aimed = tips(&inspect(&mut s, &note));
    let change =
        |branch: usize, point: [f64; 3]| json!({"branches": {"change": [{"branch": branch, "to": {"edge": {"point": point}}}], "at_edge": "picked"}});
    let steps = s.undo.len();

    // The holes are drawn at y = 150 and x = 170, 200 and 230, 3 mm in radius.
    let one = tips(&edit(&mut s, change(0, [47.0, 30.0, 20.0])));
    assert!(near(one[0], aimed[0]) && within(one[1], [197.0, 150.0], small) && near(one[2], aimed[2]), "{one:?}, aimed {aimed:?}");
    let two = edit(&mut s, change(1, [80.0, 27.0, 20.0]));
    let ends = tips(&two);
    assert!(near(ends[0], aimed[0]) && within(ends[1], [197.0, 150.0], small) && within(ends[2], [230.0, 147.0], small), "{ends:?}");
    assert_eq!((s.undo.len(), two["text"].as_str()), (steps + 2, Some("3× ⌀6.00 THRU")), "{two}");
    let before = s.drawing("test").unwrap().to_json().unwrap();
    let said = refused(&mut s, EDIT, json!({"note": note, "set": change(0, [60.0, 54.0, 20.0])}));
    assert!(said.contains("end on the same feature"), "{said}");
    assert_eq!(s.drawing("test").unwrap().to_json().unwrap(), before);

    in_the_model(&mut s, "timeline.edit", json!({"feature": "Row", "set": {"diameter": 10}}));
    let grown = tips(&inspect(&mut s, &note));
    // Off by what the old rim's pieces took from the place, grown with the hole, and by the new ones.
    let large = inside(&s, 5.0) + small * 5.0 / 3.0;
    assert!(within(grown[1], [195.0, 150.0], large) && within(grown[2], [230.0, 145.0], large), "{grown:?}");

    let steps = s.undo.len();
    let reset = edit(&mut s, json!({"callout": {"at_edge": "middle"}}));
    assert_eq!(s.undo.len(), steps + 1);
    assert!(!reset["record"].to_string().contains("along"), "{reset}");
}

/// A text typed for a hole that goes through and gets a thread and a depth later says so in its reply and in Check Drawing,
/// until it shows them. So does one that leaves a counterbore out. The model's own text has nothing to say.
#[test]
fn a_typed_text_warns_of_what_its_hole_got_since() {
    let (mut s, view) = block();
    let plain = add(&mut s, &view, json!({}))["note"].clone();
    let note = add(&mut s, &view, json!({"text": "{size} TYP"}))["note"].clone();
    let found = |s: &mut Session| -> Vec<(Value, Value)> {
        let reply = run(s, "drawing.check", json!({}));
        let all = reply["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "left_out");
        all.map(|f| (f["object"]["id"].clone(), f["why"].clone())).collect()
    };
    assert_eq!((inspect(&mut s, &note)["warnings"].clone(), found(&mut s)), (Value::Null, Vec::new()), "through, and it says its size");
    let hole = feature(&s, "H");
    let params = json!({"position": [20, 30, 20], "thread": "M6", "depth": 12, "thread_depth": 8});
    in_the_model(&mut s, "timeline.redefine", json!({"feature": hole, "command": "solid.hole", "params": params}));
    let depth = "the hole has a depth that its text doesn't show";
    let now = inspect(&mut s, &note);
    let text = now["text"].as_str().unwrap();
    assert!(text.starts_with("M6") && text.ends_with(" TYP"), "{now}");
    assert_eq!(now["warnings"], json!([depth]), "the drill under the thread isn't asked for: {now}");
    assert_eq!(found(&mut s), [(note.clone(), json!(depth))]);
    assert_eq!(inspect(&mut s, &plain)["warnings"], Value::Null);
    let shown = edit(&mut s, &note, json!({"text": "{size} ({drill_diameter}) {depth} TYP"}));
    assert!(shown["text"].as_str().unwrap().ends_with(" (⌀5.00) ↧ 8.00 TYP"), "{shown}");
    assert_eq!((shown["warnings"].clone(), found(&mut s)), (Value::Null, Vec::new()));

    let bored = json!({"position": [80, 30, 20], "type": "counterbore", "diameter": 6, "cb_diameter": 11, "cb_depth": 3});
    in_the_model(&mut s, "solid.hole", bored);
    let bored = json!({"view": view, "edge": {"point": [80, 35.5, 20]}, "at": [40, 60], "text": "{size} {depth}"});
    let bored = run(&mut s, HOLE, bored);
    let counterbore = "the hole has a counterbore that its text doesn't show";
    assert_eq!(bored["warnings"], json!([counterbore]), "{bored}");
    assert_eq!(found(&mut s), [(bored["note"].clone(), json!(counterbore))]);
}

/// `{tolerance}` is that of a diameter dimension on the hole in the model's own annotations, and follows it: a new
/// one is read although it makes no new model. The callout with nothing typed says what it always has.
#[test]
fn a_callout_shows_the_tolerance_of_the_models_own_annotation() {
    let (mut s, view) = block();
    let plain = add(&mut s, &view, json!({}))["note"].clone();
    let text = json!({"text": "{size} {tolerance}{depth}"});
    let own = add(&mut s, &view, json!({}))["note"].clone();
    assert_eq!(edit(&mut s, &own, json!({"text": "{size} {tolerance}"}))["text"], "⌀6.00", "nothing in the model yet");
    let other = run(&mut s, HOLE, json!({"view": view, "edge": {"point": OTHER}, "at": [70, 40]}))["note"].clone();
    edit(&mut s, &other, text);
    let before = inspect(&mut s, &other)["text"].clone();

    let plane = in_the_model(&mut s, "annotation.plane.add", json!({"on": {"view": "top"}}))["plane"].clone();
    let size = |edge: [f64; 3], tolerance: Value| json!({"sketch": plane, "entities": [{"edge": edge}], "type": "diameter", "text_at": [40, 40], "tolerance": tolerance});
    in_the_model(&mut s, "sketch.dimension", size(RIM, json!({"plus": 0.05, "minus": 0.05})));
    assert_eq!(inspect(&mut s, &own)["text"], "⌀6.00 ±0.05");
    assert_eq!(inspect(&mut s, &plain)["text"], "⌀6.00 THRU", "asked for nowhere, shown nowhere");
    assert_eq!(inspect(&mut s, &other)["text"], before, "another hole's");

    // The reply names no constraint: only a 3D sketch's does.
    let of = s.doc.annotations.planes[0].sketch.constraints.iter().find(|c| c.kind.is_dimension()).unwrap().id.clone();
    let set = |set: Value| {
        let mut p = json!({"sketch": plane, "dimension": of});
        p.as_object_mut().unwrap().extend(set.as_object().unwrap().clone());
        p
    };
    in_the_model(&mut s, "sketch.dimension_tolerance", set(json!({"tolerance": {"fit": "H7"}})));
    assert_eq!(inspect(&mut s, &own)["text"], "⌀6.00 H7", "the annotation's edit makes no new model, and is read");
    in_the_model(&mut s, "sketch.dimension_tolerance", set(json!({"count": 4})));
    assert_eq!(inspect(&mut s, &own)["text"], "⌀6.00", "a size of four holes is not this one's");
    in_the_model(&mut s, "sketch.dimension_tolerance", set(json!({"count": null})));
    in_the_model(&mut s, "sketch.dimension", size(RIM, json!({"plus": 0.2, "minus": 0})));
    assert_eq!(inspect(&mut s, &own)["text"], "⌀6.00", "two that differ: neither");
}

/// A callout without decimals of its own follows the drawing's drafting profile, 6 of its 8 at most; one with its own
/// keeps them.
#[test]
fn a_callouts_decimals_follow_the_drawings_profile() {
    let (mut s, view) = block();
    let plain = add(&mut s, &view, json!({}))["note"].clone();
    let own = add(&mut s, &view, json!({"decimals": 1}))["note"].clone();
    let mut profile = run(&mut s, "drawing.inspect", json!({}))["profile"].clone();
    assert_eq!(inspect(&mut s, &plain)["text"], "⌀6.00 THRU");
    for (decimals, says) in [(3, "⌀6.000 THRU"), (0, "⌀6 THRU"), (8, "⌀6.000000 THRU")] {
        profile["length_decimals"] = json!(decimals);
        run(&mut s, "drawing.set", json!({"profile": profile}));
        assert_eq!(inspect(&mut s, &plain)["text"], says);
        assert_eq!(inspect(&mut s, &own)["text"], "⌀6.0 THRU");
    }
}

/// In a drawing that writes fractions of an inch, a callout has them on its sheet as its dimensions do, and goes back to
/// decimals with it. What a script reads of the hole is the same, unless it asks for decimals.
#[test]
fn a_callout_follows_the_drawings_fractions() {
    let (mut s, view) = block();
    let note = add(&mut s, &view, json!({}))["note"].clone();
    run(&mut s, "drawing.set", json!({"units": "in", "length_format": "fractional_inch", "fraction_denominator": 16}));
    assert_eq!(inspect(&mut s, &note)["text"], "⌀1/4 THRU");
    let bore = feature(&s, "H");
    assert_eq!(run(&mut s, "drawing.hole_callout", json!({"feature": bore}))["text"], "⌀1/4 THRU");
    assert_eq!(run(&mut s, "drawing.hole_callout", json!({"feature": bore, "decimals": 4}))["text"], "⌀0.2362 THRU");
    run(&mut s, "drawing.set", json!({"length_format": "decimal"}));
    assert!(inspect(&mut s, &note)["text"].as_str().unwrap().starts_with("⌀0.2"));
}

/// Hostile values in each place: refused or placed, never a panic.
#[test]
fn hostile_callouts_never_panic() {
    let (mut s, view) = block();
    for value in crate::tests::hostile_values() {
        for key in ["view", "edge", "at", "text", "decimals", "cap_mm", "wrap_mm", "align", "at_edge", "edges"] {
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
