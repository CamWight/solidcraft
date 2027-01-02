//! The note editor's format bar, row by row of the behaviour spec (#27221): each action on the
//! selection, on the next letters, and on the paragraphs it touches.

use super::*;
use solidcraft_engine::geom::cell::Source;
use solidcraft_engine::sketch::{Paragraph, Run};

fn plain(text: &str) -> Styled {
    let paragraphs = text
        .split('\n')
        .map(|line| Paragraph {
            runs: if line.is_empty() { Vec::new() } else { vec![Run { content: Part::Text(line.into()), style: RunStyle::default() }] },
            align: None,
            list: List::None,
            indent: 0,
            line_spacing: 1.0,
        })
        .collect();
    Styled::of(Rich { paragraphs })
}

/// The runs of paragraph `p` as (text, bold).
fn bold_runs(styled: &Styled, p: usize) -> Vec<(String, bool)> {
    styled.rich.paragraphs[p].runs.iter().map(|run| (field_name(&run.content), run.style.bold)).collect()
}

/// The Angle row reads what is typed as a view's turn is read, empty for level, and goes with the note while it isn't
/// changed here.
#[test]
fn an_angle_typed_here_stays_and_any_other_goes_with_the_note() {
    let typed = |typed: &str| Angle { typed: typed.into(), refused: false };
    for (text, degrees) in [("", Some(0.0)), (" ", Some(0.0)), ("-30,5", Some(329.5)), ("90°", Some(90.0)), ("steep", None), ("-", None)] {
        assert_eq!(typed(text).degrees(), degrees, "{text:?}");
    }
    let mut angle = Angle::default();
    angle.follow(None, 329.5);
    assert_eq!(angle, typed("329.5°"));
    angle.follow(Some(329.5), 0.0);
    assert_eq!(angle, typed(""), "level shows nothing");
    for text in ["45", "steep"] {
        let mut angle = typed(text);
        angle.follow(Some(0.0), 90.0);
        assert_eq!(angle, typed(text));
    }
}

/// A1: a style goes on the selected letters only; set again on all of them, it comes off and the
/// runs join back into one.
#[test]
fn a_style_goes_on_the_selection_only_and_comes_off_again() {
    let mut s = plain("Deburr all edges");
    s.selection = 7..10;
    s.toggle(Toggle::Bold);
    assert_eq!(bold_runs(&s, 0), [("Deburr ".into(), false), ("all".into(), true), (" edges".into(), false)]);
    assert!(s.is_on(Toggle::Bold));
    s.toggle(Toggle::Bold);
    assert_eq!(bold_runs(&s, 0), [("Deburr all edges".into(), false)]);
    for toggle in [Toggle::Italic, Toggle::Underline, Toggle::Strike] {
        s.toggle(toggle);
        assert!(s.is_on(toggle), "{toggle:?}");
        s.toggle(toggle);
        assert!(!s.is_on(toggle), "{toggle:?}");
    }
    assert_eq!(s.text, "Deburr all edges", "styles never change the letters");
}

/// A2: with nothing selected, a style chosen is what the next letters typed take.
#[test]
fn with_nothing_selected_a_style_is_the_next_letters() {
    let mut s = plain("Deburr");
    s.selection = 6..6;
    s.toggle(Toggle::Bold);
    assert!(s.is_on(Toggle::Bold), "the bar shows the style chosen");
    assert_eq!(bold_runs(&s, 0), [("Deburr".into(), false)], "nothing typed yet, nothing changed");
    s.typed("Deburr ALL", 10);
    assert_eq!(bold_runs(&s, 0), [("Deburr".into(), false), (" ALL".into(), true)]);
}

/// A3: a text height per selection, from the presets or typed; a selection that shares one shows it.
#[test]
fn a_selection_takes_a_text_height_and_shows_the_one_it_shares() {
    let mut s = plain("M8 THRU");
    s.selection = 0..2;
    assert_eq!(s.size(), Some(None), "the drawing's own height");
    s.set_size(Some(5.0));
    assert_eq!(s.size(), Some(Some(5.0)));
    assert_eq!(s.rich.paragraphs[0].runs[0].style.size_mm, Some(5.0));
    assert_eq!(s.rich.paragraphs[0].runs[1].style.size_mm, None, "the rest keeps its own");
    assert!(SIZES_MM.contains(&5.0) && SIZES_MM.contains(&7.0) && SIZES_MM.contains(&3.5));
}

/// With nothing selected a height is the whole text's: letters with one of their own lose it, the next letters have it
/// too, and one undo takes it all back. A selection's own is still only the selection's.
#[test]
fn with_nothing_selected_a_height_is_the_whole_texts() {
    let mut s = plain("M8 THRU");
    s.selection = 0..2;
    s.set_size(Some(7.0));
    s.selection = 7..7;
    assert_eq!(s.size(), None, "two heights: mixed");
    s.set_size(Some(5.0));
    assert_eq!((s.cap_mm, s.size()), (Some(5.0), Some(Some(5.0))));
    assert!(s.rich.is_unstyled(), "no letter has another: {:?}", s.rich);
    s.typed("M8 THRU X", 9);
    assert!(s.rich.is_unstyled() && s.size() == Some(Some(5.0)));
    s.selection = 0..2;
    s.set_size(Some(2.5));
    assert_eq!((s.cap_mm, s.size()), (Some(5.0), Some(Some(2.5))));
    s.set_size(None);
    assert_eq!(s.size(), Some(Some(5.0)), "back to the note's own");
    for _ in 0..4 {
        assert!(s.undo(false));
    }
    assert_eq!((s.cap_mm, s.rich.paragraphs[0].runs[0].style.size_mm), (None, Some(7.0)), "taken back in one");
    assert!(s.undo(true) && s.cap_mm == Some(5.0), "and done again");
    s.selection = 0..0;
    s.set_size(None);
    assert_eq!((s.cap_mm, s.size()), (None, Some(None)), "the drawing's own");
    let steps = s.steps();
    s.set_size(None);
    assert_eq!(s.steps(), steps, "the same again is nothing done");
    // The box shows letters against the note's own height: all of them large is no larger in the box.
    let large = RunStyle { size_mm: Some(20.0), ..RunStyle::default() };
    assert_eq!(format(&large, None, 12.0, 20.0).font_id.size, 12.0);
    assert_eq!(format(&large, None, 12.0, 10.0).font_id.size, 24.0);
}

/// A4: a colour per selection, and Default takes it away again (nothing saved for it).
#[test]
fn a_selection_takes_a_colour_and_default_takes_it_away() {
    let mut s = plain("CAUTION hot");
    s.selection = 0..7;
    s.set_colour(Some(Rgb([200, 0, 0])));
    assert_eq!(s.colour(), Some(Some(Rgb([200, 0, 0]))));
    s.set_colour(None);
    assert_eq!(s.colour(), Some(None));
    assert_eq!(s.rich.paragraphs[0].runs.len(), 1, "back to one plain run");
}

/// A5: raised and lowered are one choice: raising a lowered selection raises it.
#[test]
fn raised_and_lowered_take_each_others_place() {
    let mut s = plain("x2");
    s.selection = 1..2;
    s.toggle(Toggle::Sub);
    assert!(s.is_on(Toggle::Sub) && !s.is_on(Toggle::Super));
    s.toggle(Toggle::Super);
    assert!(s.is_on(Toggle::Super) && !s.is_on(Toggle::Sub));
    assert_eq!(s.rich.paragraphs[0].runs[1].style.baseline, Baseline::Super);
}

/// A6: across mixed styles a button is off and the height and colour read as mixed.
#[test]
fn a_mixed_selection_shows_off_and_mixed() {
    let mut s = plain("one two");
    s.selection = 0..3;
    s.toggle(Toggle::Bold);
    s.set_size(Some(7.0));
    s.set_colour(Some(Rgb([0, 0, 255])));
    s.selection = 0..7;
    assert!(!s.is_on(Toggle::Bold));
    assert_eq!(s.size(), None);
    assert_eq!(s.colour(), None);
    // Bold on a mixed selection turns all of it on.
    s.toggle(Toggle::Bold);
    assert!(s.is_on(Toggle::Bold));
}

/// B1: with every paragraph touched an alignment is the note's own, and none of its paragraphs keeps another;
/// with only some, it is theirs. What is lit is what the paragraphs touched have, or nothing when they differ.
#[test]
fn an_alignment_is_the_notes_own_unless_only_some_paragraphs_are_touched() {
    let mut s = plain("one\ntwo\nthree");
    s.align = Some(HAlign::Left);
    let own = |s: &Styled| s.rich.paragraphs.iter().map(|p| p.align).collect::<Vec<_>>();
    s.selection = 5..5; // in "two"
    assert_eq!(s.alignment(), Some(TextAlign::Left), "the note's, where a paragraph has none");
    s.set_align(HAlign::Right);
    assert_eq!((s.align, own(&s)), (Some(HAlign::Left), vec![None, Some(TextAlign::Right), None]), "that paragraph only");
    assert_eq!(s.alignment(), Some(TextAlign::Right));
    s.selection = 0..13;
    assert_eq!(s.alignment(), None, "they differ: none is lit");
    s.set_align(HAlign::Centre);
    assert_eq!((s.align, own(&s)), (Some(HAlign::Centre), vec![None; 3]), "the whole note");
    assert_eq!(s.alignment(), Some(TextAlign::Center));
    // Pressing the one that is lit does nothing, so there is nothing to undo for it.
    let steps = s.steps();
    s.set_align(HAlign::Centre);
    assert_eq!(s.steps(), steps);
    // An undo in the text takes an alignment back as it does a style.
    assert!(s.undo(false));
    assert_eq!((s.align, own(&s)), (Some(HAlign::Left), vec![None, Some(TextAlign::Right), None]));
    assert!(s.undo(true));
    assert_eq!(s.align, Some(HAlign::Centre));
}

/// A note saved before alignments has none lit and keeps it that way until one is chosen; one with no text
/// yet takes an alignment and a list for the letters to come.
#[test]
fn a_note_with_no_alignment_or_no_text_yet_takes_one() {
    let mut s = plain("DEBURR");
    assert_eq!((s.align, s.alignment()), (None, None));
    s.set_align(HAlign::Centre);
    assert_eq!(s.align, Some(HAlign::Centre));
    assert!(s.undo(false));
    assert_eq!(s.align, None);

    let mut s = Styled { align: Some(HAlign::Left), ..Styled::default() };
    assert_eq!(s.alignment(), Some(TextAlign::Left));
    s.set_align(HAlign::Right);
    s.set_list(List::Bullet);
    s.typed("one", 3);
    assert_eq!((s.align, s.paragraph(|p| p.list)), (Some(HAlign::Right), Some(List::Bullet)));
}

/// B2, B3, B4: spacing, list and indent go to each paragraph the selection touches, and to no other.
#[test]
fn paragraph_settings_go_to_the_paragraphs_touched() {
    let mut s = plain("one\ntwo\nthree");
    s.selection = 2..5; // "e\nt": the first two paragraphs
    s.set_spacing(1.5);
    s.set_list(List::Letter);
    s.indent(1);
    s.indent(1);
    s.indent(-1);
    for p in &s.rich.paragraphs[..2] {
        assert_eq!((p.line_spacing, p.list, p.indent), (1.5, List::Letter, 1));
    }
    let third = &s.rich.paragraphs[2];
    assert_eq!((third.line_spacing, third.list, third.indent), (1.0, List::None, 0));
    assert_eq!(s.paragraph(|p| p.list), Some(List::Letter));
    s.selection = 0..13;
    assert_eq!(s.paragraph(|p| p.list), None, "lists differ across the selection");
}

/// B4: an indent stays within 0 and the most there is.
#[test]
fn an_indent_stays_within_its_steps() {
    let mut s = plain("item");
    s.indent(-1);
    assert_eq!(s.rich.paragraphs[0].indent, 0);
    for _ in 0..20 {
        s.indent(1);
    }
    assert_eq!(s.rich.paragraphs[0].indent, MAX_INDENT);
}

/// B3: a list item taken away renumbers the rest; a line break in a list item makes another item.
#[test]
fn a_new_line_in_a_list_is_another_item() {
    let mut s = plain("first");
    s.set_list(List::Number);
    s.typed("first\nsecond", 12);
    assert_eq!(s.rich.paragraphs.len(), 2);
    assert!(s.rich.paragraphs.iter().all(|p| p.list == List::Number), "the new item keeps the list");
}

/// C4: a field is one piece in the box: its name taken in part takes the field, and it stays live.
#[test]
fn a_field_is_edited_as_one_piece() {
    let field = Part::Field { source: Source::Sheet, key: "number".into(), format: Default::default() };
    let rich = Rich {
        paragraphs: vec![Paragraph {
            runs: vec![
                Run { content: Part::Text("Sheet ".into()), style: RunStyle::default() },
                Run { content: field.clone(), style: RunStyle::default() },
            ],
            align: None,
            list: List::None,
            indent: 0,
            line_spacing: 1.0,
        }],
    };
    let mut s = Styled::of(rich);
    assert_eq!(s.text, "Sheet (number)");
    s.selection = 8..9;
    s.toggle(Toggle::Bold);
    assert_eq!(s.rich.paragraphs[0].runs[1], Run { content: field, style: RunStyle { bold: true, ..RunStyle::default() } }, "the whole field");
    // One letter of its name deleted: the whole field goes.
    s.typed("Sheet (numbr)", 11);
    assert_eq!(s.text, "Sheet ");
}

/// C4: a field from the bar goes in at the caret whole, as a live field, styled as the text before it.
#[test]
fn a_field_goes_in_at_the_caret_whole() {
    let mut s = plain("Sheet  of 3");
    s.selection = 0..5;
    s.toggle(Toggle::Bold);
    s.selection = 6..6;
    s.insert_field(Part::Field { source: Source::Sheet, key: "number".into(), format: Default::default() });
    assert_eq!(s.text, "Sheet (number) of 3");
    assert_eq!(s.selection, 14..14, "the caret after it");
    let runs = &s.rich.paragraphs[0].runs;
    let field = runs.iter().find(|run| matches!(run.content, Part::Field { .. })).expect("a field");
    assert_eq!(field.content, Part::Field { source: Source::Sheet, key: "number".into(), format: Default::default() });
    assert!(!field.style.bold, "styled as the space before it");
    for (source, name, keys) in FIELDS {
        for key in keys {
            assert!(solidcraft_engine::doc::drawing::fields::has_key(source, key), "{name}.{key}");
        }
    }
}

/// Every row of the Symbols and Fields menus stands for its own symbol or field, a group's row for
/// none, and no two rows share an id.
#[test]
fn every_menu_row_stands_for_its_own_symbol_or_field() {
    let symbols: Vec<_> = symbol_items().iter().map(|item| symbol_of(&item.id)).collect();
    let want: Vec<_> = super::super::text_symbols::SYMBOLS.iter().map(|(symbol, _)| Some(*symbol)).collect();
    assert_eq!(symbols, want);
    let groups = field_items();
    assert_eq!(groups.len(), FIELDS.len());
    let mut ids = std::collections::BTreeSet::new();
    for (group, (source, name, keys)) in groups.iter().zip(FIELDS) {
        assert_eq!(field_of(&group.id), None, "{name}: the group's own row");
        let fields: Vec<_> = group.children.iter().map(|item| field_of(&item.id)).collect();
        let want: Vec<_> = keys.iter().map(|key| Some(Part::Field { source, key: (*key).into(), format: Default::default() })).collect();
        assert_eq!(fields, want, "{name}");
        assert!(group.children.iter().all(|item| ids.insert(item.id.clone())), "{name}: an id twice");
    }
    for wrong in ["", "note_field:sheet:nothing", "note_field:nothing:number", "note_symbol:9999", "note_symbol:x"] {
        assert_eq!((symbol_of(wrong), field_of(wrong)), (None, None), "{wrong}");
    }
}

/// C5: a symbol from the palette goes in at the caret, or in place of the selection.
#[test]
fn a_symbol_goes_in_at_the_caret() {
    let mut s = plain("6.6 THRU");
    s.selection = 0..0;
    s.insert("⌀");
    assert_eq!((s.text.as_str(), s.selection.clone()), ("⌀6.6 THRU", 1..1));
    s.selection = 5..9;
    s.insert("↧ 12");
    assert_eq!(s.text, "⌀6.6 ↧ 12");
    assert!(super::super::text_symbols::SYMBOLS.iter().any(|(symbol, _)| *symbol == "⌀"));
}

/// Undo in the editor gives back what was there, not its letters: a deleted field is the field again, a
/// deleted word has its style, and a style, a list and a field put in are each taken back. Redo does them
/// again, until something else is done.
#[test]
fn undo_in_the_editor_gives_back_fields_and_styles() {
    let mut s = plain("Sheet ");
    s.selection = 6..6;
    s.insert_field(Part::Field { source: Source::Sheet, key: "number".into(), format: Default::default() });
    s.selection = 0..5;
    s.toggle(Toggle::Bold);
    s.set_list(List::Number);
    let whole = s.rich.clone();
    // The whole text deleted, as the box says it: no letters left.
    s.selection = 0..s.text.chars().count();
    s.typed("", 0);
    assert!(s.text.is_empty());
    assert!(s.undo(false));
    assert_eq!(s.rich, whole, "the field and the bold word are back");
    assert_eq!(s.text, "Sheet (number)");
    assert!(s.undo(false) && s.rich.paragraphs[0].list == List::None, "the list");
    assert!(s.undo(false) && !s.rich.paragraphs[0].runs[0].style.bold, "the bold");
    assert!(s.undo(false) && s.text == "Sheet ", "the field put in");
    assert!(!s.undo(false), "nothing more");
    for _ in 0..3 {
        assert!(s.undo(true));
    }
    assert_eq!(s.rich, whole, "done again");
    s.selection = 0..5;
    s.toggle(Toggle::Italic);
    assert!(!s.undo(true), "something else done: nothing to do again");
}

/// Letters typed one after another are undone a word at a time, and a caret moved between them ends the word.
#[test]
fn typing_is_undone_a_word_at_a_time() {
    let mut s = plain("");
    for (i, _) in "ab cd".char_indices() {
        s.typed(&"ab cd"[..=i], i + 1);
        s.selection = i + 1..i + 1;
    }
    assert!(s.undo(false));
    assert_eq!(s.text, "ab ");
    assert!(s.undo(false));
    assert_eq!(s.text, "");
    assert!(!s.undo(false));
}

/// A selection of only a line's end has the style there, not a mixed one.
#[test]
fn a_selected_line_end_has_the_style_there() {
    let mut s = plain("ab\ncd");
    s.selection = 0..2;
    s.set_size(Some(5.0));
    s.selection = 2..3;
    assert_eq!(s.size(), Some(Some(5.0)));
}

fn piece(key: &str) -> Part {
    Part::Field { source: Source::Callout, key: key.into(), format: Default::default() }
}

/// A callout's pieces: the box shows the words each one reads, an edit still takes a piece whole, and other words
/// leave the text, the caret and what an undo goes back to on the same letters.
#[test]
fn a_piece_shows_its_words_and_other_words_keep_the_caret() {
    let mut s = plain("DRILL ");
    s.align = Some(HAlign::Right);
    let words = |size: &str| vec![(piece("size"), size.to_owned()), (piece("depth"), "THRU".to_owned())];
    let mut rich = s.rich.clone();
    rich.paragraphs[0].runs.push(Run { content: piece("size"), style: RunStyle::default() });
    s.show(rich, words("⌀7"));
    assert_eq!((s.text.as_str(), s.selection.clone(), s.align), ("DRILL ⌀7", 8..8, Some(HAlign::Right)));
    assert!(!s.undo(false), "nothing was done yet");
    s.insert(" X");
    assert_eq!((s.text.as_str(), s.selection.clone()), ("DRILL ⌀7 X", 10..10));
    s.set_words(words("⌀12.50"));
    assert_eq!((s.text.as_str(), s.selection.clone()), ("DRILL ⌀12.50 X", 14..14), "after the X still");
    assert!(s.undo(false));
    assert_eq!((s.text.as_str(), s.selection.clone()), ("DRILL ⌀12.50", 12..12), "the undo's caret after the piece still");
    // A letter of a piece deleted takes the piece, never half a size.
    s.typed("DRILL ⌀12.5", 11);
    assert_eq!(s.text, "DRILL ");
    s.insert_field(piece("depth"));
    assert_eq!(s.text, "DRILL THRU");
    s.insert_field(piece("drill"));
    assert_eq!(s.text, "DRILL THRU(drill)", "a piece with no words goes by its key");
}

/// A piece reads green and any other field blue, unless its run has a colour of its own.
#[test]
fn a_piece_is_green_and_another_field_blue() {
    let t = Tokens::get();
    let plain = RunStyle::default();
    let shown = |field| {
        let format = format(&plain, field, 12.0, BOX_TEXT_MM);
        (format.color, format.background)
    };
    assert_eq!(shown(Some(Source::Callout)), (t.form_success, t.form_success_fill));
    assert_eq!(shown(Some(Source::Sheet)), (t.accent, t.accent_soft));
    assert_eq!(shown(None), (t.form_ink, egui::Color32::TRANSPARENT));
    let red = RunStyle { colour: Some(Rgb([255, 0, 0])), ..plain };
    assert_eq!(format(&red, Some(Source::Callout), 12.0, BOX_TEXT_MM).color, egui::Color32::from_rgb(255, 0, 0));
}

/// Any names in place of any others: a place in the text stays on its letter or its side of a field, and every place
/// is one the box has.
#[test]
fn a_place_is_carried_to_the_same_letter_by_any_names() {
    let names = ["⌀7", "a much longer name", "x", "(depth)", "two\nlines"];
    let run = |content| Run { content, style: RunStyle::default() };
    let line = |runs| Paragraph { runs, align: None, list: List::None, indent: 0, line_spacing: 1.0 };
    let rich = Rich {
        paragraphs: vec![
            line(vec![run(piece("size")), run(Part::Text(" mid ".into())), run(piece("depth")), run(piece("top"))]),
            line(vec![run(Part::Text("end".into()))]),
        ],
    };
    for (a, b) in names.iter().flat_map(|a| names.iter().map(move |b| (*a, *b))) {
        let (was, is) = (rich_editor::spans(&rich, &|part| said(part, a)), rich_editor::spans(&rich, &|part| said(part, b)));
        let (from, to) = (rich_editor::shown(&rich, &|part| said(part, a)), rich_editor::shown(&rich, &|part| said(part, b)));
        let (from, to): (Vec<char>, Vec<char>) = (from.chars().collect(), to.chars().collect());
        let mut last = 0;
        for at in 0..=from.len() {
            let now = rich_editor::carried(at, &was, &is);
            assert!(now >= last && now <= to.len(), "{a:?} to {b:?}: {at} goes to {now}");
            last = now;
        }
        assert_eq!(rich_editor::carried(from.len(), &was, &is), to.len());
        assert_eq!(rich_editor::carried(0, &was, &is), 0);
        // Before the m of "mid", whatever stands before it.
        let m = |chars: &[char]| chars.windows(3).position(|w| w == ['m', 'i', 'd']);
        assert_eq!(m(&from).map(|at| rich_editor::carried(at, &was, &is)), m(&to));
    }
}

fn said(part: &Part, field: &str) -> String {
    match part {
        Part::Field { .. } => field.to_owned(),
        Part::Text(text) => text.clone(),
    }
}

/// The row under a leader's line opens with the caret in it, out of the list above the line; left empty it isn't
/// saved, and typed in it is. A text beside its leader keeps its empty rows.
#[test]
fn a_row_under_the_line_is_saved_once_something_is_in_it() {
    for list in [List::None, List::Number] {
        let mut styled = plain("4X THRU");
        styled.leader_text = Some(LeaderText::OnLine);
        styled.selection = 0..styled.text.chars().count();
        if list != List::None {
            styled.set_list(list);
        }
        let before = styled.rich.clone();
        styled.go_under();
        assert_eq!((styled.rich.paragraphs.len(), styled.selection.clone()), (2, 8..8), "{list:?}");
        assert_eq!(styled.rich.paragraphs[1].list, List::None);
        assert_eq!(styled.said(), before, "nothing in it yet");
        assert_eq!(above_the_line(&styled.rich), 1);
        styled.insert("TYP");
        assert_eq!((styled.said().paragraphs.len(), styled.text.as_str()), (2, "4X THRU\nTYP"));
        styled.leader_text = Some(LeaderText::Beside);
        assert_eq!(styled.said(), styled.rich);
    }
    let mut empty = Styled { leader_text: Some(LeaderText::OnLine), ..Styled::default() };
    empty.go_under();
    empty.insert("TYP");
    assert_eq!(empty.text, "\nTYP", "nothing above the line");
    let mut beside = plain("A\n");
    beside.leader_text = Some(LeaderText::Beside);
    assert_eq!(beside.said().paragraphs.len(), 2);
}
