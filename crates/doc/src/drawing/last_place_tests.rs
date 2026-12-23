use std::collections::BTreeSet;
use std::sync::Arc;

use cad_values::Vec3;
use serde_json::{Value, json};
use solidcraft_geom::drawing_sheet::{self, Orientation, PaperSize};
use solidcraft_geom::drawing_view::NamedView;

use super::*;
use crate::drawing::Source;
use crate::drawing::dimension::ModelEdge;
use crate::drawing::fields::{Content, Part};
use crate::drawing::note::{Anchor, Branch};
use crate::drawing::view::{View, ViewKind, ViewPlace};
use crate::drawing_view::{ViewDirection, ViewOverrides};
use crate::ids::IdSource;

fn edge(name: &str) -> ModelEdge {
    ModelEdge { body: "Plate".into(), origin_feature: 4, name: name.into(), path: Vec::new() }
}

/// A drawing with one of each annotation that has places: a note with a branch, a balloon, a datum
/// feature, a centre mark, a centre line and a pitch circle. Their ids, in that order.
fn annotated() -> (Drawing, [u64; 6]) {
    let mut ids = IdSource::seeded(36_966);
    let a3 = drawing_sheet::Sheet::standard(PaperSize::A3, Orientation::Landscape);
    let mut d = Drawing::new("Plate", "en", "Sheet 1", a3, None, &BTreeSet::new(), &mut ids).unwrap();
    let source = d.allocate_id(&mut ids).unwrap();
    d.sources.push(Source { id: source, path: None });
    let view = d.allocate_id(&mut ids).unwrap();
    d.add_views([Arc::new(View {
        id: view,
        sheet: d.sheets[0].id,
        kind: ViewKind::Base { source, view: ViewDirection::Named(NamedView::Front) },
        place: ViewPlace::At([150.0, 150.0]),
        settings: ViewOverrides { scale: Some("1:1".parse().unwrap()), ..ViewOverrides::default() },
        reference_shown_percent: 0.0,
        centre_marks: None,
        breaks: None,
        label: None,
        rotation: 0.0,
        name: String::new(),
    })]);
    let mut on = [0; 6];
    for id in &mut on {
        *id = d.allocate_id(&mut ids).unwrap();
    }
    let [note, balloon, datum, mark, line, circle] = on;
    d.notes.add([Arc::new(Note {
        id: note,
        anchor: Anchor::Edge { view, edge: edge("F1:side|F2:top"), along: None },
        at: [0.0, 0.0],
        content: Content(vec![Part::Text("Ream".into())]),
        cap_mm: None,
        wrap_mm: None,
        align: None,
        branches: vec![Branch::Edge(edge("F3:side|F2:top"))],
        hardware: None,
        format: false,
    })]);
    d.balloons.add([Arc::new(Balloon {
        id: balloon,
        view,
        edge: edge("F1:side|F2:top"),
        at: [30.0, 30.0],
        parts_list: None,
        along: None,
        tip: None,
    })]);
    let controls = Controls::Edge { edge: edge("F1:side|F2:top"), along: None };
    d.datum_features.add([Arc::new(crate::drawing::gdt::DatumFeature { id: datum, view, controls, at: [0.0, -20.0], letters: "A".into() })]);
    d.add_centre_marks([Arc::new(CentreMark {
        id: mark,
        view,
        edge: edge("F1:side|F2:top"),
        overshoot_mm: 2.0,
        end_overshoot_mm: None,
        along: None,
    })]);
    let runs = LineEnds::Between { a: edge("F1:side|F2:top"), b: edge("F3:side|F2:top") };
    d.centre_lines.add([Arc::new(CentreLine { id: line, view, runs, overshoot_mm: 2.0, end_overshoot_mm: None })]);
    let holes = ["F1:side|F2:top", "F3:side|F2:top", "F5:side|F2:top"].map(edge).to_vec();
    d.centre_circles.add([Arc::new(CentreCircle { id: circle, view, holes, overshoot_mm: 2.0 })]);
    d.validate().unwrap();
    (d, on)
}

/// A place at `x` for each end of each annotation of `on`.
fn all_placed(d: &Drawing, on: &[u64], x: f64) -> BTreeMap<(u64, u64), Vec<LastPlace>> {
    let at = LastSeen::at([Vec3::new(x, 0.0, 10.0)], [4.0]);
    on.iter().map(|&object| ((d.id, object), d.ends_named(object).into_iter().map(|of| LastPlace::new(of, &at)).collect())).collect()
}

/// `d` in a design of its own with `places` kept.
fn keeping(d: &Drawing, places: &BTreeMap<(u64, u64), Vec<LastPlace>>) -> Drawing {
    let mut doc = Document::default();
    doc.put_drawing(Arc::new(d.clone()));
    doc.keep_last_places(places);
    (**doc.drawing(d.id).unwrap()).clone()
}

fn strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(list) => list.iter().for_each(|one| strings(one, out)),
        Value::Object(map) => map.iter().for_each(|(key, one)| {
            out.push(key.clone());
            strings(one, out);
        }),
        _ => {}
    }
}

/// Every kind's places are saved and read back, the same bytes again; a drawing with none has no field; and
/// nothing in the field is an id, which would keep the last release from deleting the annotation.
#[test]
fn places_are_saved_and_read_back() {
    let (d, on) = annotated();
    let plain = d.to_json().unwrap();
    assert!(!plain.contains("last_places"));
    assert_eq!(on.map(|object| d.ends_named(object).len()), [2, 1, 1, 1, 1, 1]);

    let kept = keeping(&d, &all_placed(&d, &on, 56.0));
    let json = kept.to_json().unwrap();
    let read = Drawing::from_json(&json).unwrap();
    assert_eq!(read.last_places, kept.last_places);
    assert_eq!(read.to_json().unwrap(), json);
    for object in on {
        for of in d.ends_named(object) {
            assert_eq!(read.last_places.get(object, &of).unwrap().at().points, [[56.0, 0.0, 10.0]]);
        }
    }
    let mut held = Vec::new();
    strings(&serde_json::from_str::<Value>(&json).unwrap()["last_places"], &mut held);
    assert!(held.len() > on.len() && held.iter().all(|text| ids::decode(text).is_none()), "{held:?}");

    let none: BTreeMap<_, _> = on.iter().map(|&object| ((d.id, object), Vec::new())).collect();
    assert_eq!(keeping(&read, &none).to_json().unwrap(), plain, "found again, nothing is left of it");
}

/// A name is a file's: the same in every build. It changes with the reference and with nothing else.
#[test]
fn an_ends_name_never_changes() {
    assert_eq!(named(&"edge"), "c4a335446487eb2e");
    let (mut d, [note, ..]) = annotated();
    let was = d.ends_named(note);
    let mut moved = d.notes.by_id(note).unwrap().clone();
    moved.at = [5.0, 5.0];
    moved.branches[0] = Branch::Edge(edge("F9:side|F2:top"));
    d.notes.clear();
    d.notes.add([Arc::new(moved)]);
    let now = d.ends_named(note);
    assert_eq!((&now[0], now[1] == was[1]), (&was[0], false));
}

/// A deleted annotation's places, and those of an end put onto something else, go from the file, and from
/// one another program left them in.
#[test]
fn places_of_nothing_are_dropped() {
    let (d, on) = annotated();
    let [note, balloon, ..] = on;
    let mut kept = keeping(&d, &all_placed(&d, &on, 56.0));
    let mut moved = kept.notes.by_id(note).unwrap().clone();
    moved.branches[0] = Branch::Edge(edge("F9:side|F2:top"));
    kept.notes.clear();
    kept.notes.add([Arc::new(moved)]);
    kept.balloons.clear();
    assert!(kept.has_stray_places());
    let by_file = Drawing::from_json(&kept.to_json().unwrap()).unwrap();
    let by_save = keeping(&kept, &BTreeMap::new());
    for d in [by_file, by_save] {
        assert!(!d.has_stray_places());
        assert!(d.last_places.objects().all(|object| object != balloon));
        let left: Vec<bool> = d.ends_named(note).iter().map(|of| d.last_places.get(note, of).is_some()).collect();
        assert_eq!(left, [true, false]);
        assert_eq!(d.last_places.objects().count(), on.len() - 1);
    }
}

/// An entry no drawing may hold is passed over, and the drawing opens with the others.
#[test]
fn a_bad_place_never_keeps_a_drawing_from_opening() {
    let (d, on) = annotated();
    let kept = keeping(&d, &all_placed(&d, &on, 56.0));
    let file: Value = serde_json::from_str(&kept.to_json().unwrap()).unwrap();
    let key = format!("on-{}", ids::encode(on[1]));
    let good = file["last_places"][&key][0].clone();
    let with = |of: Value| {
        let mut file = file.clone();
        file["last_places"][&key] = of;
        Drawing::from_json(&file.to_string()).unwrap_or_else(|e| panic!("{e}")).last_places.objects().count()
    };
    assert_eq!(with(json!([good])), on.len());
    let bad = |field: &str, value: Value| {
        let mut one = good.clone();
        one[field] = value;
        json!([one])
    };
    for wrong in [
        json!([]),
        json!(7),
        json!([null]),
        bad("of", json!("short")),
        bad("points", json!([])),
        bad("points", json!([[1.0, 2.0]])),
        bad("points", json!(vec![[0.0, 0.0, 0.0]; MAX_AT + 1])),
        bad("values", json!("four")),
    ] {
        let says = wrong.to_string();
        assert_eq!(with(wrong), on.len() - 1, "{}", &says[..says.len().min(80)]);
    }
    let mut whole = file.clone();
    whole["last_places"] = json!("none");
    assert!(Drawing::from_json(&whole.to_string()).unwrap().last_places.is_empty());
}

/// A body renamed takes its annotations' places with it.
#[test]
fn a_renamed_body_keeps_its_places() {
    let (d, on) = annotated();
    let kept = keeping(&d, &all_placed(&d, &on, 56.0));
    let renamed = crate::drawing::with_bodies_renamed(&kept, &[("Plate", "Base")]).unwrap();
    assert!(!renamed.has_stray_places());
    assert_eq!(renamed.last_places.objects().count(), on.len());
    assert_ne!(renamed.ends_named(on[0]), kept.ends_named(on[0]));
    let back = crate::drawing::with_bodies_renamed(&renamed, &[("Base", "Plate")]).unwrap();
    assert_eq!(back.to_json().unwrap(), kept.to_json().unwrap());
}

/// Fuzz (#36966): whatever places are kept, in whatever order, a save and a read give them back, a second
/// save gives the same bytes, and only those a drawing may hold are in it.
#[test]
fn any_places_are_read_back_as_they_were_saved() {
    let (d, on) = annotated();
    let mut seed = 0x3696_6003_u64;
    let mut random = move |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    let known = |value: &f64| value.abs() <= MAX_REAL;
    let mut refused = 0;
    for case in 0..500 {
        let mut places = BTreeMap::new();
        for &object in &on {
            let mut of_one = Vec::new();
            for of in d.ends_named(object) {
                let mut number = || match random(40) {
                    0 => f64::NAN,
                    1 => f64::INFINITY,
                    2 => -1e300,
                    3 => -0.0,
                    _ => (random(2_000_000_000) as f64 - 1e9) / 7919.0,
                };
                let points: Vec<[f64; 3]> = (0..case % 4).map(|_| [number(), number(), number()]).collect();
                let values: Vec<f64> = (0..case % 3).map(|_| number()).collect();
                refused += usize::from(points.is_empty() || !points.iter().flatten().chain(&values).all(known));
                of_one.push(LastPlace { of, points, values });
            }
            places.insert((d.id, object), of_one);
        }
        let kept = keeping(&d, &places);
        let json = kept.to_json().unwrap();
        let read = Drawing::from_json(&json).unwrap();
        assert_eq!(read.last_places, kept.last_places, "case {case}");
        assert_eq!(read.to_json().unwrap(), json, "case {case}");
        for ((_, object), of_one) in &places {
            for place in of_one {
                let whole = !place.points.is_empty() && place.points.iter().flatten().chain(&place.values).all(known);
                assert_eq!(read.last_places.get(*object, &place.of), whole.then_some(place), "case {case}");
            }
        }
    }
    assert!((200..3_000).contains(&refused), "{refused}");
}
