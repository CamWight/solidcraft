use std::collections::BTreeSet;
use std::sync::Arc;

use cad_values::Vec3;
use serde_json::{Value, json};
use solidcraft_geom::cell::{Content, Part};
use solidcraft_geom::drawing_sheet::{self, Orientation, PaperSize};
use solidcraft_geom::drawing_view::NamedView;

use super::*;
use crate::drawing::Source;
use crate::drawing::dimension::{DimensionKind, ModelEdge, TextPlace};
use crate::drawing::note::{Anchor, Branch};
use crate::drawing::symbol::{Piece, Symbol};
use crate::drawing::view::{View, ViewKind, ViewPlace};
use crate::drawing_view::{ViewDirection, ViewOverrides};
use crate::format::DRAWING;
use crate::ids::IdSource;

fn edge(name: &str) -> ModelEdge {
    ModelEdge { body: "Plate".into(), origin_feature: 4, name: name.into(), path: Vec::new() }
}

/// A drawing with one of each annotation that has places: a note with a branch, a balloon, a datum
/// feature, a centre mark, a centre line, a pitch circle, a dimension and a placed symbol, on a view at 1:1.
/// Their ids, in that order.
fn annotated() -> (Drawing, [u64; 8]) {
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
    let mut on = [0; 8];
    for id in &mut on {
        *id = d.allocate_id(&mut ids).unwrap();
    }
    let [note, balloon, datum, mark, line, circle, dimension, placement] = on;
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
        // A balloon points at a part placed as a component.
        edge: ModelEdge { path: vec![7], ..edge("F1:side|F2:top") },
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
    d.add_dimensions([Arc::new(Dimension {
        id: dimension,
        view,
        kind: DimensionKind::Radial { edge: edge("F1:side|F2:top"), diameter: true, linear: None },
        offset_mm: 10.0,
        text: TextPlace::Centred,
        decimals: 2,
        override_text: None,
        text_height: None,
        text_direction: None,
        length_format: None,
        tolerance: None,
        role: Default::default(),
        last_good: None,
        from_model: None,
        first_end: None,
        second_end: None,
        extension_from_point: false,
        inspection: None,
        set_look: Default::default(),
    })]);
    let symbol = d.allocate_id(&mut ids).unwrap();
    let path = vec![cad_values::Seg2::Line { a: cad_values::Vec2::ZERO, b: cad_values::Vec2::new(8.0, 0.0) }];
    let stroke = Piece::Stroke { path, closed: false, line: solidcraft_geom::paper::line::LineKind::Visible };
    d.symbols.add([Arc::new(Symbol { id: symbol, name: "Finish".into(), pieces: vec![stroke] })]);
    d.placed_symbols.add([Arc::new(PlacedSymbol {
        id: placement,
        symbol,
        anchor: Anchor::Edge { view, edge: edge("F1:side|F2:top"), along: None },
        at: [40.0, 0.0],
        scale: 1.0,
        angle: 0.0,
        answers: BTreeMap::new(),
    })]);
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

/// Every kind's places are saved and read back, the same bytes again; a drawing with none has no field; one not
/// seen again keeps what its file has; and nothing in the field is an id, which would keep the last release
/// from deleting the annotation.
#[test]
fn places_are_saved_and_read_back() {
    let (d, on) = annotated();
    let plain = d.to_json().unwrap();
    assert!(!plain.contains("last_places"));
    assert_eq!(on.map(|object| d.ends_named(object).len()), [2, 1, 1, 1, 1, 1, 1, 1]);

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

    let mut doc = Document::default();
    doc.put_drawing(Arc::new(read.clone()));
    let shared = doc.clone();
    let of_one = all_placed(&d, &on[..1], 56.0);
    doc.keep_last_places(&of_one);
    assert!(Arc::ptr_eq(&doc.drawings[0], &shared.drawings[0]), "the same again: still shared");
    let none = on.iter().map(|&object| ((d.id, object), Vec::new())).chain([((d.id + 1, on[0]), Vec::new())]).collect();
    doc.keep_last_places(&none);
    assert!(Arc::ptr_eq(&doc.drawings[0], &shared.drawings[0]), "none seen: the file's stay");
}

/// A place is kept as finely as its view shows it, by tens, and never coarser than a thousandth of a millimetre of
/// the model: a building at 1:100 has a number read between its places too.
#[test]
fn a_place_is_kept_as_finely_as_paper_shows_it() {
    for (scale, parts) in [(1.0, 1e3), (0.5, 1e3), (2.0, 1e4), (0.01, 1e3), (1e-5, 1e3), (1e9, 1e6), (f64::NAN, 1e3)] {
        assert_eq!(parts_of_mm(scale), parts, "{scale}");
    }
    let (d, on) = annotated();
    let at = |x: f64| keeping(&d, &all_placed(&d, &on, x)).to_json().unwrap();
    let saved: Value = serde_json::from_str(&at(12.345_678)).unwrap();
    assert_eq!(saved["last_places"][format!("on-{}", ids::encode(on[6]))][0]["points"], json!([[12.346, 0.0, 10.0]]));
    assert_eq!(at(-1e-9), at(0.0), "a zero has no sign");
}

/// A model built again differs in its last digits: the file keeps the place it has, also where the new one
/// would round the other way, and never drifts from it. A place really moved is saved.
#[test]
fn a_place_that_says_the_same_leaves_the_file_as_it_was() {
    let (d, on) = annotated();
    let first = keeping(&d, &all_placed(&d, &on, 12.345_499));
    let saved = first.to_json().unwrap();
    assert!(saved.contains("12.345,"));
    let mut again = first;
    for x in [12.345_501, 12.345_498, 12.345_502] {
        again = keeping(&again, &all_placed(&d, &on, x));
        assert_eq!(again.to_json().unwrap(), saved, "{x}");
    }
    let moved = keeping(&again, &all_placed(&d, &on, 12.348)).to_json().unwrap();
    assert!(moved != saved && moved.contains("12.348,"));
    let of = d.ends_named(on[6]).remove(0);
    let read = |value: f64| LastPlace::new(of.clone(), &LastSeen::at([Vec3::new(12.345, 0.0, 10.0)], [value]));
    let value = |d: &Drawing| d.last_places.get(on[6], &of).unwrap().values.clone();
    let longer = keeping(&again, &BTreeMap::from([((d.id, on[6]), vec![read(4.000_001)])]));
    assert_eq!((value(&again), value(&longer)), (vec![4.0], vec![4.000_001]), "a number that changed is saved, wherever it is");
}

/// A lost end is drawn from the place its file keeps, however often it is drawn before the save: also from a
/// little over a step beside the place the file has, which rounding brings back to a whole step.
#[test]
fn a_lost_end_is_drawn_from_the_place_its_file_keeps() {
    let (d, on) = annotated();
    let d = keeping(&d, &all_placed(&d, &on, 12.345));
    for x in [12.345_2, 12.345_95, 12.346_05, 12.347_3] {
        let seen = all_placed(&d, &on, x);
        let file = keeping(&d, &seen);
        for ((_, object), places) in &seen {
            for place in places {
                let drawn = d.as_kept(*object, &place.of, &place.at());
                assert_eq!(Some(&drawn), file.last_places.get(*object, &place.of).map(LastPlace::at).as_ref(), "{x}");
                assert_eq!(d.as_kept(*object, &place.of, &drawn), drawn, "{x}: drawn again");
            }
        }
    }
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
        bad("values", json!([MAX_REAL * 2.0])),
        bad("points", json!([[-MAX_REAL * 2.0, 0.0, 0.0]])),
    ] {
        let says = wrong.to_string();
        assert_eq!(with(wrong), on.len() - 1, "{}", &says[..says.len().min(80)]);
    }
    let whole = |places: Value| {
        let mut whole = file.clone();
        whole["last_places"] = places;
        Drawing::from_json(&whole.to_string()).unwrap().last_places.objects().count()
    };
    assert_eq!(whole(json!("none")), 0);
    let mut unknown = file["last_places"].clone();
    unknown[format!("on-{}", ids::encode(1))] = json!([good]);
    unknown["not a key"] = json!([good]);
    assert_eq!(whole(unknown.clone()), on.len(), "one for nothing in the drawing goes");
    for id in 0..=MAX_OBJECTS as u64 {
        unknown[format!("on-{}", ids::encode(id))] = json!([]);
    }
    assert_eq!(whole(unknown), 0, "far too many: none is read");
}

/// In a drawing a newer SolidCraft saved, a number out of range there keeps it from opening no more than here, and
/// an annotation this version can't read is set aside with its place: a save puts both back as they were.
#[test]
fn an_annotation_set_aside_keeps_its_place() {
    let (d, on) = annotated();
    let kept = keeping(&d, &all_placed(&d, &on, 56.0));
    let mut future: Value = serde_json::from_str(&kept.to_json().unwrap()).unwrap();
    future["format"] = json!(DRAWING.format_string(DRAWING.current() + 1));
    let key = |object: u64| format!("on-{}", ids::encode(object));
    let mut broken = future.clone();
    broken["last_places"][&key(on[1])][0]["values"] = json!([MAX_REAL * 2.0]);
    assert_eq!(Drawing::from_json(&broken.to_string()).unwrap().last_places.objects().count(), on.len() - 1);

    future["dimensions"][0]["role"] = json!("future_role");
    let opened = Drawing::from_json(&future.to_string()).unwrap();
    assert!(opened.dimension(on[6]).is_none() && opened.last_places.objects().all(|object| object != on[6]));
    let saved = |d: &Drawing| serde_json::from_str::<Value>(&d.to_json().unwrap()).unwrap()["last_places"].clone();
    assert_eq!(saved(&opened), future["last_places"]);

    let moved = keeping(&opened, &all_placed(&d, &on[..1], 70.0));
    let (now, was) = (saved(&moved), &future["last_places"]);
    assert_eq!((&now[key(on[6])], now[key(on[0])] == was[key(on[0])]), (&was[key(on[6])], false), "beside one that moved");
    let mut bare = opened.clone();
    bare.last_places = Arc::default();
    assert_eq!(saved(&bare), json!({key(on[6]): was[key(on[6])]}), "and alone");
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

/// Fuzz (#36966): whatever places are kept, a save and a read give them back to what paper shows, a second
/// save, a hair off or not, gives the same bytes, and only those a drawing may hold are in it.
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
                let kept = read.last_places.get(*object, &place.of);
                assert_eq!(kept.is_some(), whole, "case {case}");
                let Some(kept) = kept else { continue };
                assert!((kept.points.len(), &kept.values) == (place.points.len(), &place.values), "case {case}");
                let apart = kept.points.iter().flatten().zip(place.points.iter().flatten()).map(|(a, b)| (a - b).abs());
                assert!(apart.fold(0.0, f64::max) <= 0.5 / parts_of_mm(1.0) + 1e-9, "case {case}: {kept:?} for {place:?}");
            }
        }
        for place in places.values_mut().flatten() {
            place.points.iter_mut().flatten().for_each(|c| *c += 1e-8);
        }
        assert_eq!(keeping(&read, &places).to_json().unwrap(), json, "case {case}: a hair off");
    }
    assert!((200..3_000).contains(&refused), "{refused}");
}
