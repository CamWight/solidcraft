use serde_json::json;

use super::*;
use crate::display_units::DecimalMarker;
use crate::drawing::chamfer_note::Size;
use crate::drawing::hole_callout::{DEFAULT_DECIMALS, Extent, Form};
use crate::drawing::length_format::LengthFormat;

fn style() -> TextStyle {
    TextStyle {
        units: "mm".into(),
        decimals: DEFAULT_DECIMALS,
        format: LengthFormat::Decimal,
        language: "en".into(),
        count: CountPlace::Before,
        marker: DecimalMarker::Point,
        through: "THRU".into(),
    }
}

fn chamfer() -> Callout {
    Callout::new(Source::Chamfer(ChamferRef { feature: 4, edge: "F1:+x|F1:+z".into() }))
}

fn measured(count: usize) -> Measured {
    Measured::Chamfer(ChamferNote { count, size: Size::Equal { distance: 2.0 } })
}

fn typed(text: &str) -> Option<RichContent> {
    Some(read_text(text).unwrap().into())
}

/// What `callout` says, without its styles.
fn says(callout: &Callout, measured: &Measured, style: TextStyle) -> Result<String> {
    callout.text(measured, style, Vec::new(), LeaderText::Beside).map(|text| text.text())
}

/// A callout of a hole with `text` typed for it.
fn hole(text: &str) -> Callout {
    Callout { text: typed(text), decimals: Some(1), ..Callout::new(Source::Hole(HoleRef { feature: 7, point: None })) }
}

/// `count` holes of 6.75, 15 deep: an M8 thread 10 deep in them when `tapped`, a counterbore on them when `bored`.
fn drilled(count: usize, tapped: bool, bored: bool) -> Measured {
    let hole = HoleCallout {
        count,
        unlike: 0,
        diameter: 6.75,
        thread: tapped.then(|| "M8".into()),
        thread_class: None,
        hand: None,
        thread_depth: tapped.then_some(10.0),
        extent: Extent::Blind { depth: 15.0 },
        form: if bored { Form::Counterbore { diameter: 11.0, depth: 4.0 } } else { Form::Simple },
        start: [0.0; 3],
        start_face: String::new(),
        direction: [0.0, 0.0, -1.0],
    };
    Measured::Hole(Box::new(hole), None)
}

/// A callout saves what it reads and only what it sets; an unknown key or kind is refused, not dropped.
#[test]
fn a_callout_saves_only_what_it_sets() {
    let hole = Callout::new(Source::Hole(HoleRef { feature: 7, point: Some("p1".into()) }));
    let saved = json!({"of": {"hole": {"feature": 7, "point": "p1"}}});
    assert_eq!(serde_json::to_value(&hole).unwrap(), saved);
    assert_eq!(serde_json::from_value::<Callout>(saved).unwrap(), hole);
    let set = Callout { text: typed("{callout} TYP"), decimals: Some(1), ..chamfer() };
    // A field is saved with its format, also one that sets nothing; written without it, it reads the same.
    let with = |field: serde_json::Value| {
        let parts = json!([{"field": field}, {"text": " TYP"}]);
        json!({"of": {"chamfer": {"feature": 4, "edge": "F1:+x|F1:+z"}}, "text": parts, "decimals": 1})
    };
    let saved = with(json!({"source": "callout", "key": "all", "format": {"unit": null, "decimals": null}}));
    assert_eq!(serde_json::to_value(&set).unwrap(), saved);
    for form in [saved, with(json!({"source": "callout", "key": "all"}))] {
        assert_eq!(serde_json::from_value::<Callout>(form).unwrap(), set);
    }
    for bad in [json!({"of": {"slot": {"feature": 7}}}), json!({"of": {"hole": {"feature": 7}}, "place": 1}), json!({"text": "a"})] {
        assert!(serde_json::from_value::<Callout>(bad.clone()).is_err(), "{bad}");
    }
}

/// The typed text goes round the model's; without the token it is the whole text and no longer follows the
/// model. The decimals are the callout's own.
#[test]
fn a_typed_text_goes_round_what_the_model_says() {
    let said = |callout: &Callout, count: usize| says(callout, &measured(count), style()).unwrap();
    let mut callout = chamfer();
    assert_eq!(said(&callout, 4), "2.00 × 45°");
    callout.text = typed("{callout}");
    callout.decimals = Some(0);
    assert_eq!(said(&callout, 4), "4 × (2 × 45°)");
    assert_eq!(said(&callout, 1), "2 × 45°");
    callout.text = typed("{{A}} {without_quantity} TYP");
    assert!(callout.follows_model());
    assert_eq!(said(&callout, 4), "{A} 2 × 45° TYP");
    callout.text = typed("BREAK EDGES");
    assert!(!callout.follows_model());
    assert_eq!(said(&callout, 1), "BREAK EDGES");
}

/// Each piece follows the model by itself: the words between them stay, and the numbers change with the hole.
#[test]
fn a_piece_shows_its_part_of_what_the_model_says() {
    let said = |text: &str, measured: &Measured| says(&hole(text), measured, style()).unwrap();
    let all = drilled(4, true, true);
    assert_eq!(said("{callout}", &all), "4× M8 ↧ 10.0\n⌀6.8 ↧ 15.0\n⌴ ⌀11.0 ↧ 4.0");
    assert_eq!(said("{without_quantity}", &all), "M8 ↧ 10.0\n⌀6.8 ↧ 15.0\n⌴ ⌀11.0 ↧ 4.0");
    assert_eq!(said("{size} FINE {depth}\nDRILL {drill}\n{top}", &all), "M8 FINE ↧ 10.0\nDRILL ⌀6.8 ↧ 15.0\n⌴ ⌀11.0 ↧ 4.0");
    assert_eq!(said("{size} H7 {depth}", &drilled(1, false, false)), "⌀6.8 H7 ↧ 15.0");
    // Typed round a piece, the brackets are the user's and the number stays the model's.
    assert_eq!(said("({quantity}) {size}", &all), "(4×) M8");
    assert_eq!(said("({quantity}) {size}", &drilled(6, true, true)), "(6×) M8");
    let keys: Vec<_> = hole("a").pieces(&all, style()).unwrap().into_iter().map(|(piece, _)| piece.key()).collect();
    assert_eq!(keys, ["quantity", "size", "drill_diameter", "depth", "drill", "top"]);
}

/// A thread's drill diameter is a piece by itself, in no text that doesn't ask for it. A text typed round the size and
/// the drill diameter still says the size, once, when the hole loses its thread.
#[test]
fn a_threads_drill_diameter_is_a_piece_of_its_own() {
    let said = |text: &str, measured: &Measured| says(&hole(text), measured, style()).unwrap();
    let (tapped, plain) = (drilled(1, true, false), drilled(1, false, false));
    assert_eq!(said("{size} ({drill_diameter}) {depth}", &tapped), "M8 (⌀6.8) ↧ 10.0");
    assert_eq!(said("{size} ({drill_diameter}) {depth}", &plain), "⌀6.8 ↧ 15.0");
    assert_eq!(said("{callout}", &tapped), "M8 ↧ 10.0\n⌀6.8 ↧ 15.0");
    let saved = serde_json::to_value(hole("{drill_diameter}").text).unwrap();
    assert_eq!(saved, json!([{"field": {"source": "callout", "key": "drill_diameter", "format": {"unit": null, "decimals": null}}}]));
    let of_chamfer = Callout { text: typed("{size} {drill_diameter}"), ..chamfer() };
    assert!(of_chamfer.validate().is_err(), "a chamfer has none");
}

/// What a typed text leaves out of the size, the depth and the counterbore is named. The count, that a hole goes through,
/// a thread's drill and a tolerance are not asked for, nor anything of a text that shows the whole or nothing of the model.
#[test]
fn what_a_typed_text_leaves_out_is_named() {
    let through = |measured: Measured| match measured {
        Measured::Hole(hole, tolerance) => Measured::Hole(Box::new(HoleCallout { extent: Extent::Through, thread_depth: None, ..*hole }), tolerance),
        chamfer => chamfer,
    };
    let toleranced = |measured: Measured| match measured {
        Measured::Hole(hole, _) => Measured::Hole(hole, Some(DimensionTolerance::Fit { fit: "H7".into() })),
        chamfer => chamfer,
    };
    let (plain, bored, tapped) = (drilled(1, false, false), drilled(4, false, true), drilled(4, true, true));
    for (text, measured, left) in [
        ("{size} TYP", through(plain.clone()), vec![]),
        ("{size} TYP", plain.clone(), vec![Piece::Depth]),
        ("{size} {depth}", toleranced(plain.clone()), vec![]),
        ("{size} {depth}", bored.clone(), vec![Piece::Top]),
        ("{quantity} {size} {depth}\n{top}", bored.clone(), vec![]),
        ("{quantity} REAM", bored.clone(), vec![Piece::Size, Piece::Depth, Piece::Top]),
        ("{size} {depth} {top}", tapped.clone(), vec![]),
        ("{drill_diameter} {depth} {top}", tapped.clone(), vec![Piece::Size]),
        ("{callout} TYP", tapped.clone(), vec![]),
        ("{without_quantity} TYP", bored, vec![]),
        ("REAM", tapped, vec![]),
    ] {
        let callout = hole(text);
        let pieces = callout.pieces(&measured, style()).unwrap();
        assert_eq!(left_out(callout.text.as_ref().unwrap(), &pieces), left, "{text}");
    }
    let edges = Callout { text: typed("{quantity} TYP"), ..chamfer() };
    assert_eq!(left_out(edges.text.as_ref().unwrap(), &edges.pieces(&measured(4), style()).unwrap()), [Piece::Size]);
}

/// The tolerance is a piece by itself, in the drawing's unit: the whole text never has it, so a callout with nothing
/// typed says what it always has.
#[test]
fn a_tolerance_shows_only_where_it_is_asked_for() {
    let with = |tolerance| {
        let Measured::Hole(hole, _) = drilled(1, false, false) else { panic!("a hole") };
        Measured::Hole(hole, Some(tolerance))
    };
    let said = |text: &str, tolerance, units: &str| says(&hole(text), &with(tolerance), TextStyle { units: units.into(), ..style() }).unwrap();
    let even = DimensionTolerance::PlusMinus { plus: 0.05, minus: 0.05 };
    assert_eq!(said("{callout}", even.clone(), "mm"), "⌀6.8 ↧ 15.0");
    assert_eq!(said("{size} {tolerance} {depth}", even.clone(), "mm"), "⌀6.8 ±0.05 ↧ 15.0");
    assert_eq!(said("{tolerance}", DimensionTolerance::PlusMinus { plus: 0.254, minus: 0.0 }, "in"), "+0.01/0");
    assert_eq!(said("{size} {tolerance}", DimensionTolerance::Fit { fit: "H7".into() }, "mm"), "⌀6.8 H7");
    assert_eq!(said("{tolerance}", DimensionTolerance::Limits { upper: 6.8, lower: 6.7 }, "mm"), "(6.8/6.7)");
    assert_eq!(says(&hole("{size} {tolerance} {depth}"), &drilled(1, false, false), style()).unwrap(), "⌀6.8 ↧ 15.0", "none in the model");
}

/// The same tolerance on the same size has the same characters in a dimension and in a callout on one sheet, in
/// millimetres and in inches: never `±0` for one that is small.
#[test]
fn a_tolerance_reads_as_a_dimensions_does() {
    use crate::drawing::dimension::{LabelKind, tolerance_reads};
    let cases = [
        (DimensionTolerance::PlusMinus { plus: 0.05, minus: 0.05 }, "±0.05", "±0.001969"),
        (DimensionTolerance::PlusMinus { plus: 0.001, minus: 0.001 }, "±0.001", "±0.000039"),
        (DimensionTolerance::PlusMinus { plus: 0.1, minus: 0.0 }, "+0.1/0", "+0.003937/0"),
        (DimensionTolerance::PlusMinus { plus: 0.254, minus: 0.0254 }, "+0.2540/−0.0254", "+0.010/−0.001"),
        (DimensionTolerance::Fit { fit: "H7".into() }, "H7", "H7"),
        (DimensionTolerance::Limits { upper: 6.8, lower: 6.75 }, "(6.80/6.75)", "(0.267717/0.265748)"),
    ];
    for (tolerance, mm, inches) in cases {
        for (units, reads) in [("mm", mm), ("in", inches)] {
            let Measured::Hole(bore, _) = drilled(1, false, false) else { panic!("a hole") };
            let of = Measured::Hole(bore, Some(tolerance.clone()));
            let callout = says(&hole("{tolerance}"), &of, TextStyle { units: units.into(), ..style() }).unwrap();
            assert_eq!(callout, reads, "{tolerance:?} in {units}");
            let dimension = tolerance_reads(LabelKind::Diameter, 6.75, &tolerance, units, 1, LengthFormat::Decimal);
            assert_eq!(callout.trim_matches(['(', ')']), dimension, "{tolerance:?} in {units}");
        }
    }
}

/// A size that takes more decimals than it was asked for, to show a digit at all, gives as many to the deviations
/// beside it, in a callout as in a dimension (#43636). Limits stand by themselves and keep their own.
#[test]
fn a_small_sizes_tolerance_has_the_sizes_decimals() {
    use crate::drawing::dimension::{LabelKind, tolerance_reads};
    let cases = [
        (DimensionTolerance::PlusMinus { plus: 10.0, minus: 10.0 }, "⌀0.007 ±0.010"),
        (DimensionTolerance::PlusMinus { plus: 100.0, minus: 0.0 }, "⌀0.007 +0.100/0"),
        (DimensionTolerance::Limits { upper: 100.0, lower: 10.0 }, "⌀0.007 (0.10/0.01)"),
    ];
    for (tolerance, reads) in cases {
        let Measured::Hole(bore, _) = drilled(1, false, false) else { panic!("a hole") };
        let of = Measured::Hole(bore, Some(tolerance.clone()));
        let callout = says(&hole("{size} {tolerance}"), &of, TextStyle { units: "m".into(), ..style() }).unwrap();
        assert_eq!(callout, reads, "{tolerance:?}");
        let dimension = tolerance_reads(LabelKind::Diameter, 6.75, &tolerance, "m", 1, LengthFormat::Decimal);
        let beside = callout.split_once(' ').unwrap().1;
        assert_eq!(beside.trim_matches(['(', ')']), dimension, "{tolerance:?}");
    }
}

/// A hole reads the same in a dimension and in a callout on one sheet when the drawing writes fractions of an inch: its
/// size, its depths and a chamfer's. In another unit both are decimals. A hole that would round to 0 is a decimal.
#[test]
fn a_callout_writes_the_fractions_a_dimension_does() {
    use crate::drawing::dimension::{LabelKind, reading_label_in, tolerance_reads};
    let bored = |diameter: f64| {
        let Measured::Hole(hole, _) = drilled(1, false, true) else { panic!("a hole") };
        Measured::Hole(Box::new(HoleCallout { diameter, extent: Extent::Blind { depth: 12.7 }, ..*hole }), None)
    };
    for (units, denominator, diameter, reads) in
        [("in", 16, 6.0, "⌀1/4"), ("in", 64, 6.0, "⌀15/64"), ("in", 16, 34.925, "⌀1 3/8"), ("in", 16, 50.8, "⌀2"), ("mm", 16, 6.0, "⌀6.0")]
    {
        let format = LengthFormat::FractionalInch { denominator };
        let style = TextStyle { units: units.into(), format, ..style() };
        assert_eq!(says(&hole("{size}"), &bored(diameter), style).unwrap(), reads, "{diameter} in {units}");
        assert_eq!(reading_label_in(LabelKind::Diameter, diameter, units, 1, format), reads, "{diameter} in {units}");
    }
    let style = TextStyle { units: "in".into(), format: LengthFormat::FractionalInch { denominator: 16 }, ..style() };
    assert_eq!(says(&hole("{depth}"), &bored(6.0), style.clone()).unwrap(), "↧ 1/2");
    assert_eq!(
        says(&chamfer(), &Measured::Chamfer(ChamferNote { count: 1, size: Size::Equal { distance: 3.175 } }), style.clone()).unwrap(),
        "1/8 × 45°"
    );
    assert_eq!(says(&hole("{size}"), &bored(0.5), style.clone()).unwrap(), "⌀0.0197", "never 0");
    // A tolerance stays a decimal beside a fraction, in both.
    for (tolerance, reads) in [
        (DimensionTolerance::PlusMinus { plus: 0.05, minus: 0.05 }, "±0.001969"),
        (DimensionTolerance::PlusMinus { plus: 0.1, minus: 0.0 }, "+0.003937/0"),
        (DimensionTolerance::Fit { fit: "H7".into() }, "H7"),
    ] {
        let Measured::Hole(bore, _) = bored(6.0) else { panic!("a hole") };
        let callout = says(&hole("{size} {tolerance}"), &Measured::Hole(bore, Some(tolerance.clone())), style.clone()).unwrap();
        assert_eq!(callout, format!("⌀1/4 {reads}"));
        let number = reading_label_in(LabelKind::Diameter, 6.0, "in", 1, style.format);
        assert_eq!(callout, format!("{number} {}", tolerance_reads(LabelKind::Diameter, 6.0, &tolerance, "in", 1, style.format)));
    }
}

/// Without decimals of its own a callout has those it is written with, the drawing's.
#[test]
fn a_callout_without_decimals_takes_the_drawings() {
    let own = hole("{size}");
    let plain = Callout { decimals: None, ..own.clone() };
    for (decimals, reads) in [(0, "⌀7"), (2, "⌀6.75"), (3, "⌀6.750")] {
        let style = TextStyle { decimals, ..style() };
        assert_eq!(says(&plain, &drilled(1, false, false), style.clone()).unwrap(), reads);
        assert_eq!(says(&own, &drilled(1, false, false), style).unwrap(), "⌀6.8");
    }
}

/// A piece the hole doesn't have leaves no gap, no empty brackets and no empty line; what the user typed stays,
/// empty lines and brackets of their own too. A text of nothing but such pieces is refused.
#[test]
fn a_piece_the_hole_doesnt_have_closes_up() {
    let plain = drilled(1, false, false);
    for (text, reads) in [
        ("{quantity} {size}", "⌀6.8"),
        ("({quantity}) {size}", "⌀6.8"),
        ("{size} ({quantity})", "⌀6.8"),
        ("{size} {quantity} TYP", "⌀6.8 TYP"),
        ("{size}\n{drill}\n{top}\nREAM", "⌀6.8\nREAM"),
        ("{size}\n({quantity})", "⌀6.8"),
        ("{size}\n\n() TYP {top}", "⌀6.8\n\n() TYP"),
        ("{quantity}{size}", "⌀6.8"),
        ("{size} ({tolerance} {drill})", "⌀6.8"),
        ("({quantity} {tolerance} {drill}) {size}", "⌀6.8"),
        ("{size} (({quantity}{tolerance}) {drill}) TYP", "⌀6.8 TYP"),
        ("{size} ( {tolerance} )", "⌀6.8"),
        ("{size} ({tolerance} REAM {drill})", "⌀6.8 (REAM)"),
    ] {
        assert_eq!(says(&hole(text), &plain, style()).unwrap(), reads, "{text:?}");
    }
    assert!(says(&hole("{quantity} {top}"), &plain, style()).is_err());
    // On its leader's line, what is under the line stays under it with nothing left above.
    for (text, reads) in [("{quantity}\nTYP", "\nTYP"), ("{size}\n{top}\nTYP", "⌀6.8\nTYP"), ("{top}\n{drill}\nTYP", "\nTYP")] {
        let said = hole(text).text(&plain, style(), Vec::new(), LeaderText::OnLine).unwrap();
        assert_eq!(said.text(), reads, "{text:?}");
    }
    assert!(hole("{quantity}\n{top}").text(&plain, style(), Vec::new(), LeaderText::OnLine).is_err());
}

/// Runs of `(text or piece, bold)` as one line of a callout's text.
fn styled(runs: &[(&str, bool)]) -> RichContent {
    use solidcraft_sketch::{Run, RunStyle};
    let mut rich = RichContent::from(Content(Vec::new())).rich().clone();
    for (text, bold) in runs {
        let style = RunStyle { bold: *bold, ..RunStyle::default() };
        rich.paragraphs[0].runs.extend(read_text(text).unwrap().0.into_iter().map(|content| Run { content, style }));
    }
    RichContent::new(rich)
}

/// Each piece keeps the style it is given while its number follows the model; a style is saved and read back, and what
/// closes up round a missing piece takes only what a plain text would.
#[test]
fn a_piece_keeps_its_style_as_the_hole_changes() {
    let runs = |callout: &Callout, count: usize| {
        let said = callout.text(&drilled(count, false, false), style(), Vec::new(), LeaderText::Beside).unwrap();
        said.paragraphs.iter().flat_map(|p| &p.runs).map(|run| (run.content.clone(), run.style.bold)).collect::<Vec<_>>()
    };
    let own = |text| Callout { text: Some(text), ..hole("a") };
    let bold = own(styled(&[("{quantity}", true), (" ", false), ("{size}", false), (" REAM", true)]));
    let words = |all: &[(&str, bool)]| all.iter().map(|(text, bold)| ((*text).to_owned(), *bold)).collect::<Vec<_>>();
    assert_eq!(runs(&bold, 4), words(&[("4×", true), (" ", false), ("⌀6.8", false), (" REAM", true)]));
    assert_eq!(runs(&bold, 6)[0], ("6×".into(), true), "the number changed, its style didn't");
    assert_eq!(runs(&bold, 1), words(&[("⌀6.8", false), (" REAM", true)]), "one hole has no quantity");
    let bracketed = own(styled(&[("(", true), ("{quantity}", false), (")", true), (" ", true), ("{size}", false)]));
    assert_eq!(runs(&bracketed, 1), words(&[("⌀6.8", false)]), "brackets of another style go too");
    let saved = serde_json::to_value(&bold).unwrap();
    assert_eq!(serde_json::from_value::<Callout>(saved).unwrap(), bold);
    assert!(bold.validate().is_ok() && bold.follows_model());
}

/// Styles change no word: any text in any mix of them closes up as the plain one does, and says no gap.
#[test]
fn styles_change_no_word_of_a_callout() {
    let pieces = ["{quantity}", "{size}", "{tolerance}", "{top}", "(", ")", " ", "a", "\n"];
    let mut seed = 0x2722_1009_u64;
    let mut next = |most: usize| {
        // xorshift: the same texts on every run.
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % most as u64).unwrap()
    };
    let mut shown = 0;
    for _ in 0..5000 {
        let text: Vec<&str> = (0..1 + next(9)).map(|_| pieces[next(pieces.len())]).collect();
        let plain = Callout { text: typed(&text.concat()), ..hole("a") };
        let mut rich = plain.text.as_ref().unwrap().rich().clone();
        for run in rich.paragraphs.iter_mut().flat_map(|p| &mut p.runs) {
            run.style.bold = next(2) == 0;
        }
        let mixed = Callout { text: Some(RichContent::new(rich)), ..plain.clone() };
        let said = says(&plain, &drilled(1, false, false), style()).ok();
        assert_eq!(says(&mixed, &drilled(1, false, false), style()).ok(), said, "{text:?}");
        assert!(!said.as_ref().is_some_and(|said| said.contains(GAP)), "{text:?} shows {said:?}");
        shown += usize::from(said.is_some());
    }
    assert!(shown > 1000, "{shown} shown");
}

/// A callout with nothing typed says the same put together of its pieces, for every hole and chamfer: opening its text
/// to edit it changes nothing on the sheet.
#[test]
fn a_whole_text_in_its_pieces_says_the_same() {
    let yes_no = [false, true];
    let holes = [1, 4].into_iter().flat_map(|n| yes_no.map(|tapped| yes_no.map(|bored| drilled(n, tapped, bored)))).flatten();
    let holes = holes.map(|of| (hole("a"), of));
    let chamfers = [1, 4].map(|n| (chamfer(), measured(n)));
    let (mut seen, mut long) = (0, 0);
    for (callout, of) in holes.chain(chamfers) {
        let pieces = callout.pieces(&of, style()).unwrap();
        for whole in [Piece::All, Piece::WithoutQuantity] {
            let with = |content: Content| says(&Callout { text: Some(content.into()), ..callout.clone() }, &of, style()).unwrap();
            let parts = in_pieces(callout.of.kind(), whole, &pieces);
            assert!(parts.0.iter().all(|part| !matches!(Piece::of(part), Some(Piece::All | Piece::WithoutQuantity))), "{parts:?}");
            long += usize::from(parts.0.len() > 5);
            assert_eq!(with(parts), with(Content(vec![whole.part()])), "{of:?}");
            seen += 1;
        }
    }
    assert!(seen == 20 && long > 0, "{seen} seen, {long} long");
    assert!(in_pieces(CalloutKind::Hole, Piece::All, &[]).0.is_empty());
}

/// A name in braces is the piece's field, and two braces are one typed; a key or a source that is no piece can be read
/// from a file only to be refused.
#[test]
fn a_name_in_braces_is_its_piece() {
    for ((piece, _), token) in PIECES.iter().zip(TOKENS) {
        assert_eq!(read_text(&format!("{{{token}}}")).unwrap().0, [piece.part()]);
    }
    assert_eq!(read_text("{{A}} {size} }}").unwrap().0, [Part::Text("{A} ".into()), Piece::Size.part(), Part::Text(" }".into())]);
    let field = |source, key: &str| Part::Field { source, key: key.into(), format: Format::default() };
    let decimals = Format { decimals: Some(1), ..Format::default() };
    for part in [
        field(FieldSource::Callout, "volume"),
        field(FieldSource::Row, "quantity"),
        field(FieldSource::Prompt, "finish"),
        Part::Field { source: FieldSource::Callout, key: "size".into(), format: decimals },
    ] {
        assert!(Callout { text: Some(Content(vec![part.clone()]).into()), ..chamfer() }.validate().is_err(), "{part:?}");
    }
}

/// A callout's text can name a field of its sheet as a note's can, between the pieces of its hole: each gets the words
/// read for it, in its own style.
#[test]
fn a_callouts_text_can_have_its_sheets_fields() {
    let field = |source, key: &str| Part::Field { source, key: key.into(), format: Format::default() };
    let parts = vec![
        field(FieldSource::Component, "material"),
        Part::Text(" ".into()),
        Piece::Size.part(),
        Part::Text(" ".into()),
        field(FieldSource::Sheet, "number"),
    ];
    let mut callout = Callout { text: Some(Content(parts.clone()).into()), ..hole("a") };
    assert!(callout.validate().is_ok());
    assert_eq!(callout.sheet_fields(), [Content(vec![parts[0].clone()]), Content(vec![parts[4].clone()])]);
    let said = |callout: &Callout| callout.text(&drilled(1, false, false), style(), vec!["Steel".into(), "2".into()], LeaderText::Beside).unwrap();
    assert_eq!(said(&callout).text(), "Steel ⌀6.8 2");
    let mut rich = callout.text.take().unwrap().rich().clone();
    rich.paragraphs[0].runs[4].style.bold = true;
    callout.text = Some(RichContent::new(rich));
    let runs: Vec<_> = said(&callout).paragraphs[0].runs.iter().map(|run| (run.content.clone(), run.style.bold)).collect();
    assert_eq!(runs.last(), Some(&("2".to_string(), true)), "{runs:?}");
    // The model has no part in it, so it doesn't follow the model.
    let sheet = Callout { text: Some(Content(vec![parts[4].clone()]).into()), ..hole("a") };
    assert!(sheet.validate().is_ok() && !sheet.follows_model());
}

/// Only a callout's own text can have one of its pieces: a note, a symbol, a table or a title block has no hole.
#[test]
fn a_callouts_piece_is_no_field_of_anything_else() {
    let content = Content(vec![Piece::Size.part()]);
    assert!(super::super::fields::unknown_field(&content).is_some());
}

#[test]
fn a_bad_callout_is_refused() {
    assert!(chamfer().validate().is_ok());
    for text in ["{value}", "{callout", "a}"] {
        assert!(read_text(text).is_err(), "{text:?}");
    }
    for text in ["", "  ", "tab\there", "\u{1}", "{depth}", "{size} {tolerance}", "{size} {drill}", "{top}", &"x".repeat(MAX_TEXT_BYTES + 1)] {
        assert!(Callout { text: typed(text), ..chamfer() }.validate().is_err(), "{text:?}");
    }
    assert!(Callout { text: typed("two\nlines"), ..chamfer() }.validate().is_ok());
    assert!(Callout { decimals: Some(MAX_DECIMALS + 1), ..chamfer() }.validate().is_err());
    assert!(Callout { of: Source::Chamfer(ChamferRef { feature: 4, edge: String::new() }), ..chamfer() }.validate().is_err());
}

/// Any typed text is refused or shown, never both or a panic: one that is accepted shows the model's text once for
/// each token.
#[test]
fn any_typed_text_is_refused_or_shown() {
    let pieces = ["{callout}", "{size}", "({quantity})", "{", "}", "{{", "}}", "callout", "a", "⌀", "\n", " ", "{value}", "\u{0}"];
    let mut seed = 0x3646_8002_u64;
    let mut next = |most: usize| {
        // xorshift: the same texts on every run.
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % most as u64).unwrap()
    };
    let (mut shown, mut refused) = (0, 0);
    for _ in 0..5000 {
        let text: String = (0..next(7)).map(|_| pieces[next(pieces.len())]).collect();
        let callout = Callout { text: read_text(&text).ok().map(RichContent::from), ..chamfer() };
        let Some(content) = callout.text.as_ref().filter(|_| callout.validate().is_ok()) else {
            refused += 1;
            continue;
        };
        shown += 1;
        let content = content.parts();
        let Ok(said) = says(&callout, &measured(1), style()) else {
            assert!(!text.contains("{callout}") && !text.contains("{size}"), "{text:?} says something");
            continue;
        };
        assert!(!said.contains(GAP), "{text:?} shows {said:?}");
        let tokens = said.matches("2.00 × 45°").count();
        let sizes = content.0.iter().filter(|part| matches!(Piece::of(part), Some(Piece::All | Piece::Size))).count();
        assert_eq!(tokens, sizes, "{text:?} shows {said:?}");
    }
    assert!(shown > 500 && refused > 500, "{shown} shown, {refused} refused");
}
