use cad_geom::random_shapes::Rng;
use solidcraft_engine::doc::drawing::callout::read_text;
use solidcraft_engine::geom::cell::HAlign;

use super::super::note_format::Toggle;
use super::*;

/// Four ⌀7 holes through the part, their diameter with a tolerance.
fn four() -> Vec<(Piece, String)> {
    [(Piece::Quantity, "4×"), (Piece::Size, "⌀7"), (Piece::Tolerance, "+0.1/0"), (Piece::Depth, "THRU")].map(|(one, said)| (one, said.into())).into()
}

/// One ⌀9 hole 12 deep with a counterbore.
fn bored() -> Vec<(Piece, String)> {
    [(Piece::Size, "⌀9"), (Piece::Depth, "↧ 12"), (Piece::Top, "⌴ ⌀15 ↧ 5")].map(|(one, said)| (one, said.into())).into()
}

/// A placed callout saved with `text`, as a command takes it in one string.
fn placed(kind: CalloutKind, text: Option<&str>, pieces: Vec<(Piece, String)>) -> CalloutText {
    let mut shown = CalloutText::new(kind);
    shown.record(text.map(|text| RichContent::plain(&read_text(text).unwrap())), "LAST".into());
    shown.read(pieces);
    shown
}

/// An M6 thread 10 deep in a ⌀5 hole 14 deep, with a countersink.
fn threaded() -> Vec<(Piece, String)> {
    let says =
        [(Piece::Size, "M6 x 1"), (Piece::DrillDiameter, "⌀5"), (Piece::Depth, "↧ 10"), (Piece::Drill, "⌀5 ↧ 14"), (Piece::Top, "⌵ ⌀12 X 90°")];
    says.map(|(one, said)| (one, said.into())).into()
}

fn typed(text: &str) -> Option<RichContent> {
    Some(RichContent::plain(&read_text(text).unwrap()))
}

/// Types `text` with the caret at `at`.
fn type_at(shown: &mut CalloutText, at: usize, text: &str) {
    shown.styled.selection = at..at;
    shown.styled.insert(text);
}

/// Nothing typed: the model's text in pieces, and no text of the callout's own. Typed before, between and after
/// them, the pieces stay in the order they are in; taken out again, it is the model's alone.
#[test]
fn a_new_callout_is_the_models_until_something_is_typed() {
    let mut shown = CalloutText::new(CalloutKind::Hole);
    assert_eq!((shown.styled.text.as_str(), shown.content(), shown.is_ready()), ("", None, true));
    shown.read(four());
    assert_eq!((shown.styled.text.as_str(), shown.content(), shown.is_edited()), ("4× ⌀7 THRU", None, false));
    type_at(&mut shown, 10, " TYP");
    type_at(&mut shown, 5, " H7");
    type_at(&mut shown, 0, "DRILL ");
    assert_eq!(shown.styled.text, "DRILL 4× ⌀7 H7 THRU TYP");
    assert_eq!(shown.content(), typed("DRILL {quantity} {size} H7 {depth} TYP"));
    assert_eq!(shown.change(), Some(shown.content()));
    for _ in 0..3 {
        assert!(shown.styled.undo(false));
    }
    assert_eq!((shown.content(), shown.change()), (None, None), "undone, it is the model's alone");
    // A style alone is a text of its own.
    shown.styled.selection = 3..5;
    shown.styled.toggle(Toggle::Bold);
    assert!(shown.change().flatten().is_some_and(|text| !text.is_unstyled()));
}

/// A piece deleted and put back where it was says what it said, and the text is the model's alone again. Put elsewhere,
/// it is in that place.
#[test]
fn a_piece_is_deleted_and_put_back() {
    let mut shown = placed(CalloutKind::Hole, None, four());
    shown.styled.selection = 3..5;
    shown.styled.insert("");
    assert_eq!(shown.styled.text, "4×  THRU");
    assert_eq!(shown.content(), typed("{quantity}  {depth}"));
    shown.styled.insert_field(Piece::Size.part());
    assert_eq!((shown.styled.text.as_str(), shown.change()), ("4× ⌀7 THRU", None));
    type_at(&mut shown, 10, " ");
    shown.styled.insert_field(Piece::Tolerance.part());
    assert_eq!(shown.content(), typed("{quantity} {size} {depth} {tolerance}"));
}

/// A piece pressed stands a space from what is before it, unless that is a space, an opening bracket, a slash or
/// nothing. One Backspace takes the piece and leaves the space, which the next piece uses; one undo takes both.
#[test]
fn a_pressed_piece_keeps_a_space_from_the_text_before_it() {
    let press = |shown: &mut CalloutText, pieces: &[Piece]| pieces.iter().for_each(|piece| shown.styled.insert_field_apart(piece.part()));
    let mut shown = placed(CalloutKind::Hole, Some(""), threaded());
    press(&mut shown, &[Piece::Size, Piece::DrillDiameter, Piece::Depth, Piece::Top]);
    assert_eq!(shown.styled.text, "M6 x 1 ⌀5 ↧ 10 ⌵ ⌀12 X 90°");
    assert_eq!(shown.content(), typed("{size} {drill_diameter} {depth} {top}"));

    let caret = shown.styled.selection.end;
    let without_last: String = shown.styled.text.chars().take(caret - 1).collect();
    shown.styled.typed(&without_last, caret - 1);
    assert_eq!((shown.styled.text.as_str(), shown.styled.selection.clone()), ("M6 x 1 ⌀5 ↧ 10 ", 15..15), "the space stays");
    press(&mut shown, &[Piece::Top]);
    assert_eq!(shown.content(), typed("{size} {drill_diameter} {depth} {top}"), "and is not doubled");
    let steps = shown.styled.steps();
    type_at(&mut shown, 26, "\n");
    press(&mut shown, &[Piece::Drill]);
    assert_eq!(shown.content(), typed("{size} {drill_diameter} {depth} {top}\n{drill}"), "none at the start of a line");
    while shown.styled.steps() != steps {
        assert!(shown.styled.undo(false));
    }

    for (before, after) in
        [("(", "(⌀5"), ("[", "[⌀5"), ("6H/", "6H/⌀5"), ("（", "（⌀5"), ("\u{a0}", "\u{a0}⌀5"), (")", ") ⌀5"), ("DRILL", "DRILL ⌀5")]
    {
        let mut shown = placed(CalloutKind::Hole, Some(before), threaded());
        shown.styled.selection = before.chars().count()..before.chars().count();
        press(&mut shown, &[Piece::DrillDiameter]);
        assert_eq!(shown.styled.text, after);
        assert!(shown.styled.undo(false));
        assert_eq!(shown.styled.text, before, "one step");
    }
}

/// Every saved text is shown and kept as it was saved: the whole of the model's as one piece, braces as letters, and a
/// piece the hole hasn't got by its name in brackets.
#[test]
fn a_saved_text_is_kept_as_it_was_saved() {
    use CalloutKind::{Chamfer, Hole};
    for (kind, saved, box_text) in [
        (Hole, None, "4× ⌀7 THRU"),
        (Hole, Some("{without_quantity}"), "⌀7 THRU"),
        (Hole, Some("{callout} TYP"), "4× ⌀7 THRU TYP"),
        (Hole, Some("{{callout}} {size}"), "{callout} ⌀7"),
        (Hole, Some("{size} {drill}"), "⌀7 (Drill)"),
        (Hole, Some("REAM"), "REAM"),
        (Chamfer, None, "⌀7"),
        (Chamfer, Some("{callout}"), "4× (⌀7)"),
    ] {
        let shown = placed(kind, saved, if kind == Hole { four() } else { four().into_iter().take(2).collect() });
        assert_eq!(shown.styled.text, box_text, "{saved:?}");
        assert_eq!((shown.content(), shown.change()), (saved.and_then(typed), None), "{saved:?}: opened, nothing changes");
        assert_eq!(shown.is_typed_over(), saved == Some("REAM"), "{saved:?}");
    }
}

/// What wasn't edited follows the callout; what was stays, and its pieces say what they say now.
#[test]
fn only_an_unedited_text_follows_the_callout() {
    let mut shown = placed(CalloutKind::Hole, None, four());
    shown.read(bored());
    assert_eq!(shown.styled.text, "⌀9 ↧ 12\n⌴ ⌀15 ↧ 5");
    shown.record(typed("{size} TYP"), String::new());
    assert_eq!((shown.styled.text.as_str(), shown.change()), ("⌀9 TYP", None));
    type_at(&mut shown, 6, " B");
    shown.record(None, String::new());
    shown.read(four());
    assert_eq!((shown.styled.text.as_str(), shown.change()), ("⌀7 TYP B", Some(typed("{size} TYP B"))));
    assert_eq!(shown.styled.selection, 8..8, "the caret is where it was");
}

/// A text typed for a single hole keeps the count it doesn't show, in its style, so it counts the holes once they are
/// several. A text without it, one with nothing of the model's and a chamfer's get none.
#[test]
fn a_single_holes_text_keeps_its_count() {
    let mut shown = placed(CalloutKind::Hole, None, bored());
    assert_eq!((shown.styled.text.as_str(), shown.change()), ("⌀9 ↧ 12\n⌴ ⌀15 ↧ 5", None));
    type_at(&mut shown, 7, " TYP");
    let kept = typed("{quantity} {size} {depth} TYP\n{top}");
    assert_eq!((shown.styled.text.as_str(), shown.content()), ("⌀9 ↧ 12 TYP\n⌴ ⌀15 ↧ 5", kept.clone()));
    // Saved and opened again it looks the same and there is nothing to save, one hole or four.
    let again = |pieces| {
        let mut again = CalloutText::new(CalloutKind::Hole);
        again.record(kept.clone(), "LAST".into());
        again.read(pieces);
        (again.styled.text.clone(), again.change())
    };
    assert_eq!(again(bored()), ("⌀9 ↧ 12 TYP\n⌴ ⌀15 ↧ 5".to_owned(), None));
    assert_eq!(again(four()), ("4× ⌀7 THRU TYP\n(Counterbore)".to_owned(), None));
    assert_eq!(again(Vec::new()).1, None, "not found: as it was saved");
    // The hole becomes four while the text is edited here.
    shown.read(four());
    assert_eq!((shown.styled.text.as_str(), shown.content()), ("4× ⌀7 THRU TYP\n(Counterbore)", kept.clone()));
    // Its style is kept with it.
    let mut bold = placed(CalloutKind::Hole, Some("{quantity} {size}"), four());
    bold.styled.selection = 0..2;
    bold.styled.toggle(Toggle::Bold);
    let saved = bold.content();
    let mut one = CalloutText::new(CalloutKind::Hole);
    one.record(saved.clone(), String::new());
    one.read(bored());
    assert_eq!((one.styled.text.as_str(), one.change()), ("⌀9", None));
    type_at(&mut one, 2, " TYP");
    one.read(four());
    assert_eq!(one.styled.text, "4× ⌀7 TYP");
    assert!(one.styled.rich.paragraphs[0].runs[0].style.bold);
    for (kind, own, end) in
        [(CalloutKind::Hole, Some("{size}"), "{size} X"), (CalloutKind::Hole, Some("REAM"), "REAM X"), (CalloutKind::Chamfer, None, "{size} X")]
    {
        let mut shown = placed(kind, own, if kind == CalloutKind::Hole { bored() } else { bored().into_iter().take(1).collect() });
        let at = shown.styled.text.chars().count();
        type_at(&mut shown, at, " X");
        assert_eq!(shown.content(), typed(end), "{own:?}");
    }
    let mut over = placed(CalloutKind::Hole, None, bored());
    over.styled.selection = 0..over.styled.text.chars().count();
    over.styled.insert("REAM");
    assert_eq!(over.content(), typed("REAM"));
}

/// A hole that isn't found leaves the words the callout had in one piece, and nothing to save.
#[test]
fn a_lost_hole_keeps_the_words_it_had() {
    let mut shown = placed(CalloutKind::Hole, None, Vec::new());
    assert_eq!((shown.styled.text.as_str(), shown.change()), ("LAST", None));
    assert!(shown.buttons().iter().all(|(.., on)| !on), "nothing to insert");
    shown.read(four());
    assert_eq!((shown.styled.text.as_str(), shown.change()), ("4× ⌀7 THRU", None), "found again");
    let own = placed(CalloutKind::Hole, Some("{size} TYP"), Vec::new());
    assert_eq!((own.styled.text.as_str(), own.change()), ("(Diameter) TYP", None));
}

/// An emptied text, and one too long for a callout, can't be saved.
#[test]
fn a_callout_says_something_and_not_too_much() {
    let mut shown = placed(CalloutKind::Hole, None, four());
    shown.styled.selection = 0..10;
    shown.styled.insert("");
    assert!(!shown.is_ready() && !shown.is_typed_over(), "blank is no text typed over the model's");
    shown.styled.insert(&"A".repeat(MAX_TEXT_BYTES));
    assert!(shown.is_ready() && shown.is_typed_over());
    shown.styled.insert("A");
    assert!(!shown.is_ready() && !shown.is_blank(), "too long is not the same as nothing typed");
}

/// The next callout starts with no text and the same alignment.
#[test]
fn the_next_callout_keeps_the_alignment_only() {
    let mut shown = placed(CalloutKind::Hole, Some("REAM"), four());
    shown.styled.set_align(HAlign::Right);
    type_at(&mut shown, 4, " TYP");
    shown.clear();
    assert_eq!((shown.styled.text.as_str(), shown.styled.align, shown.content()), ("", Some(HAlign::Right), None));
    shown.read(four());
    assert_eq!((shown.styled.text.as_str(), shown.content()), ("4× ⌀7 THRU", None));
}

/// The text says a tolerance when it has the piece and the hole has one: neither alone is enough.
#[test]
fn a_text_says_a_tolerance_the_hole_has() {
    for (text, pieces, says) in [
        (None, four(), false),
        (Some("{size} {tolerance}"), four(), true),
        (Some("{size}"), four(), false),
        (Some("{size} {tolerance}"), bored(), false),
    ] {
        assert_eq!(placed(CalloutKind::Hole, text, pieces).has_tolerance(), says, "{text:?}");
    }
}

/// The buttons: what every hole may have, grey where this one hasn't, then what only this one has. A chamfer has two.
#[test]
fn a_button_for_each_piece() {
    let names = |kind, pieces| placed(kind, None, pieces).buttons().into_iter().map(|(_, name, on)| (name, on)).collect::<Vec<_>>();
    let plain = [("Quantity", true), ("Diameter", true), ("Depth", true), ("Tolerance", true)];
    assert_eq!(names(CalloutKind::Hole, four()), plain);
    let counterbore = [("Quantity", false), ("Diameter", true), ("Depth", true), ("Tolerance", false), ("Counterbore", true)];
    assert_eq!(names(CalloutKind::Hole, bored()), counterbore);
    let sunk =
        [("Quantity", false), ("Thread", true), ("Diameter", true), ("Depth", true), ("Tolerance", false), ("Drill", true), ("Countersink", true)];
    assert_eq!(names(CalloutKind::Hole, threaded()), sunk);
    assert_eq!(names(CalloutKind::Chamfer, vec![(Piece::Size, "2 × 45°".into())]), [("Quantity", false), ("Size", true)]);
}

/// On a threaded hole Thread puts in the thread and Diameter what is drilled for it, which the text it starts with doesn't
/// have. When the hole loses its thread the text says its diameter in the thread's place, and says it once.
#[test]
fn a_threaded_hole_has_a_thread_and_a_diameter() {
    let mut shown = placed(CalloutKind::Hole, None, threaded());
    assert_eq!(shown.styled.text, "M6 x 1 ↧ 10\n⌀5 ↧ 14\n⌵ ⌀12 X 90°");
    let mut own = placed(CalloutKind::Hole, Some("{size}"), threaded());
    type_at(&mut own, 6, " (");
    own.styled.insert_field(Piece::DrillDiameter.part());
    own.styled.insert(")");
    assert_eq!((own.styled.text.as_str(), own.content()), ("M6 x 1 (⌀5)", typed("{size} ({drill_diameter})")));
    own.read(bored());
    assert_eq!(own.styled.text, "⌀9 ((Diameter))", "in brackets: the callout leaves it out");
    shown.read(bored());
    assert_eq!(shown.styled.text, "⌀9 ↧ 12\n⌴ ⌀15 ↧ 5");
}

/// What the text leaves out is said as it is typed, and is gone when its piece is put back. The model's own text, one with
/// nothing of the model's and a thread's drill have nothing to say.
#[test]
fn a_text_says_what_it_leaves_out() {
    let left = |text, pieces| placed(CalloutKind::Hole, text, pieces).left_out();
    assert_eq!(left(None, bored()), Vec::<&str>::new());
    assert_eq!(left(Some("REAM"), bored()), Vec::<&str>::new());
    assert_eq!(left(Some("{size} {depth}"), bored()), ["The hole has a counterbore that this text doesn't show."]);
    assert_eq!(left(Some("{size} {depth}"), threaded()), ["The hole has a countersink that this text doesn't show."]);
    let two = ["The hole has a thread that this text doesn't show.", "The hole has a depth that this text doesn't show."];
    assert_eq!(left(Some("{drill_diameter} {top}"), threaded()), two);
    assert_eq!(left(Some("{quantity} TYP"), four()), ["The hole has a diameter that this text doesn't show."]);
    let mut shown = placed(CalloutKind::Hole, None, bored());
    shown.styled.selection = 0..2;
    shown.styled.insert("");
    assert_eq!(shown.left_out().len(), 1, "{}", shown.styled.text);
    shown.styled.insert_field(Piece::Size.part());
    assert!(shown.left_out().is_empty(), "{}", shown.styled.text);
}

/// Why Tolerance is grey: the model has none for the hole, or for all of them, or it is a thread, whose class is in its
/// name. It has no reason while it can be pressed or there is no hole.
#[test]
fn a_grey_tolerance_says_why() {
    let why = |pieces| placed(CalloutKind::Hole, None, pieces).no_tolerance();
    assert_eq!(why(bored()).as_deref(), Some("The model gives this hole no tolerance. Type it in the text."));
    let several = four().into_iter().filter(|(piece, _)| *piece != Piece::Tolerance).collect();
    assert_eq!(why(several).as_deref(), Some("The model gives these 4 holes no tolerance. Type it in the text."));
    assert_eq!(why(threaded()).as_deref(), Some("A thread has no separate tolerance. Its class, such as 6H, is part of the thread."));
    assert_eq!((why(four()), why(Vec::new())), (None, None));
}

/// Fuzz, from a fixed seed: whatever is typed over any stretch of the box, no piece is ever cut in two or invented, and
/// the text sent says what the box shows.
#[test]
fn typing_never_breaks_a_piece() {
    let mut rng = Rng::new(27221);
    for case in 0..1000 {
        let mut shown = placed(CalloutKind::Hole, None, four());
        let mut edits = Vec::new();
        for _ in 0..=rng.below(7) {
            let (start, length) = (rng.below(14), rng.below(6));
            let text: String = (0..rng.below(5)).filter_map(|_| (' '..='~').nth(rng.below(95))).collect();
            let end = shown.styled.text.chars().count();
            shown.styled.selection = start.min(end)..(start + length).min(end);
            shown.styled.insert(&text);
            edits.push((start, length, text));
            let words = shown.words();
            let parts = RichContent::new(shown.styled.rich.clone()).joined().0;
            let said: String = parts
                .iter()
                .map(|part| match part {
                    Part::Text(text) => text.clone(),
                    field => words.iter().find(|(of, _)| of == field).map(|(_, said)| said.clone()).unwrap_or_default(),
                })
                .collect();
            assert_eq!(said, shown.styled.text, "case {case}: {edits:?}");
            assert!(parts.iter().filter(|part| Piece::of(part).is_some()).count() <= 3, "case {case}: {edits:?}");
        }
    }
}
