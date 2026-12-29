use serde_json::json;

use super::*;
use crate::drawing::chamfer_note::Size;

fn style() -> TextStyle {
    TextStyle { units: "mm".into(), decimals: DEFAULT_DECIMALS, language: "en".into(), count: CountPlace::Before }
}

fn chamfer() -> Callout {
    Callout::new(Source::Chamfer(ChamferRef { feature: 4, edge: "F1:+x|F1:+z".into() }))
}

fn measured(count: usize) -> Measured {
    Measured::Chamfer(ChamferNote { count, size: Size::Equal { distance: 2.0 } })
}

/// A callout saves what it reads and only what it sets; an unknown key or kind is refused, not dropped.
#[test]
fn a_callout_saves_only_what_it_sets() {
    let hole = Callout::new(Source::Hole(HoleRef { feature: 7, point: Some("p1".into()) }));
    let saved = json!({"of": {"hole": {"feature": 7, "point": "p1"}}});
    assert_eq!(serde_json::to_value(&hole).unwrap(), saved);
    assert_eq!(serde_json::from_value::<Callout>(saved).unwrap(), hole);
    let set = Callout { text: Some("{callout} TYP".into()), decimals: Some(1), ..chamfer() };
    let saved = json!({"of": {"chamfer": {"feature": 4, "edge": "F1:+x|F1:+z"}}, "text": "{callout} TYP", "decimals": 1, "count": "none"});
    assert_eq!(serde_json::to_value(&set).unwrap(), saved);
    assert_eq!(serde_json::from_value::<Callout>(saved).unwrap(), set);
    for bad in [json!({"of": {"slot": {"feature": 7}}}), json!({"of": {"hole": {"feature": 7}}, "place": 1}), json!({"text": "a"})] {
        assert!(serde_json::from_value::<Callout>(bad.clone()).is_err(), "{bad}");
    }
}

/// The typed text goes round the model's; without the token it is the whole text and no longer follows the
/// model. The decimals and the count are the callout's own.
#[test]
fn a_typed_text_goes_round_what_the_model_says() {
    let said = |callout: &Callout, count: usize| callout.text(&measured(count), style()).unwrap();
    let mut callout = chamfer();
    assert_eq!(said(&callout, 4), "2.00 × 45°");
    callout.count = CountPlace::Before;
    callout.decimals = Some(0);
    assert_eq!(said(&callout, 4), "4 × (2 × 45°)");
    assert_eq!(said(&callout, 1), "2 × 45°");
    callout.text = Some("{{A}} {callout} TYP".into());
    assert!(callout.follows_model());
    assert_eq!(said(&callout, 1), "{A} 2 × 45° TYP");
    callout.text = Some("BREAK EDGES".into());
    assert!(!callout.follows_model());
    assert_eq!(said(&callout, 1), "BREAK EDGES");
}

#[test]
fn a_bad_callout_is_refused() {
    assert!(chamfer().validate().is_ok());
    for text in ["", "  ", "{value}", "{callout", "a}", "tab\there", &"x".repeat(MAX_TEXT_BYTES + 1)] {
        assert!(Callout { text: Some(text.into()), ..chamfer() }.validate().is_err(), "{text:?}");
    }
    assert!(Callout { text: Some("two\nlines".into()), ..chamfer() }.validate().is_ok());
    assert!(Callout { decimals: Some(MAX_DECIMALS + 1), ..chamfer() }.validate().is_err());
    assert!(Callout { of: Source::Chamfer(ChamferRef { feature: 4, edge: String::new() }), ..chamfer() }.validate().is_err());
}

/// Any typed text is refused or shown, never both or a panic: one that is accepted shows the model's text once for
/// each token.
#[test]
fn any_typed_text_is_refused_or_shown() {
    let pieces = ["{callout}", "{", "}", "{{", "}}", "callout", "a", "Ø", "\n", " ", "{value}", "\u{0}"];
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
        let callout = Callout { text: Some(text.clone()), ..chamfer() };
        if callout.validate().is_err() {
            refused += 1;
            continue;
        }
        shown += 1;
        let said = callout.text(&measured(1), style()).unwrap();
        let tokens = said.matches("2.00 × 45°").count();
        assert_eq!(tokens > 0, callout.follows_model(), "{text:?} shows {said:?}");
    }
    assert!(shown > 500 && refused > 500, "{shown} shown, {refused} refused");
}
