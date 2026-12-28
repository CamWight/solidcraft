use crate::test_support::*;
use crate::*;

/// One frame with a lit button, an unlit one, one with an arrow and an arrow alone. Gives their places.
fn frame(ctx: &egui::Context) -> ([egui::Response; 4], egui::FullOutput) {
    let mut shown = None;
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0))),
        focused: true,
        ..Default::default()
    };
    let full = raw_frame(ctx, input, |ui| {
        scope(ui, |ui| {
            ui.horizontal(|ui| {
                shown = Some([
                    FormatButton::new(FormatMark::Bold("B"), "Bold").on(true).show(ui),
                    FormatButton::new(FormatMark::Struck("S"), "Strikethrough").on(false).show(ui),
                    FormatButton::new(FormatMark::Plain("Symbol"), "Symbol").arrow().show(ui),
                    FormatButton::new(FormatMark::More, "List style").show(ui),
                ]);
            });
        });
    });
    (shown.expect("drawn"), full)
}

/// A button is lit only while its style is on, all of them are one height, and one with a word and an arrow is as wide
/// as both need: the word never runs under the arrow.
#[test]
fn a_format_button_is_lit_while_on_and_wide_enough_for_its_word_and_arrow() {
    let ctx = context();
    let t = solidcraft_theme::Tokens::get();
    frame(&ctx);
    let ([lit, unlit, word, more], full) = frame(&ctx);
    let mut lights = Vec::new();
    for shape in &full.shapes {
        each_shape(&shape.shape, &mut |shape| {
            if let egui::Shape::Rect(rect) = shape
                && rect.fill == t.selected_bg
            {
                lights.push(rect.rect);
            }
        });
    }
    assert_eq!(lights, [lit.rect], "the one that is on");
    for other in [&unlit, &word, &more] {
        assert_eq!(other.rect.height(), lit.rect.height());
    }
    let text = text_shapes(&full).find(|shape| shape.galley.text() == "Symbol").expect("its word");
    let end = text.pos.x + text.galley.size().x;
    assert!(text.pos.x >= word.rect.left() && end <= word.rect.right() - t.space_12, "{end} in {:?}", word.rect);
    assert!(more.rect.width() < lit.rect.width(), "an arrow alone is narrower");
}

/// A button that can't be pressed is dim in every mark, a lit one too: its letters and the line through them.
#[test]
fn a_disabled_format_buttons_letters_are_dim() {
    let ctx = context();
    let t = solidcraft_theme::Tokens::get();
    for (enabled, on, ink) in [(true, false, t.form_ink), (true, true, t.selected_ink), (false, false, t.form_dim), (false, true, t.form_dim)] {
        let full = raw_frame(&ctx, egui::RawInput::default(), |ui| {
            scope(ui, |ui| {
                ui.add_enabled_ui(enabled, |ui| FormatButton::new(FormatMark::Struck("S"), "Strikethrough").on(on).show(ui));
            });
        });
        let letter = text_shapes(&full).find(|shape| shape.galley.text() == "S").expect("its letter");
        let format = &letter.galley.job.sections[0].format;
        assert_eq!((format.color, format.strikethrough.color), (ink, ink), "enabled {enabled}, on {on}");
    }
}

/// The last row's ground ends where its window ends, over the margin under the row, and the row is in the middle of it.
/// The text's ground ends with its text.
#[test]
fn the_last_rows_ground_goes_to_the_windows_end() {
    let ctx = context();
    let t = solidcraft_theme::Tokens::get();
    let margin = t.space_12;
    let mut places = None;
    let full = raw_frame(&ctx, egui::RawInput::default(), |ui| {
        scope(ui, |ui| {
            let shown = ui.vertical(|ui| {
                let text = ui.vertical(|ui| text_ground(ui, margin, |ui| ui.label("words"))).response.rect;
                let row = footer_ground(ui, margin, |ui| ui.label("OK")).rect;
                ui.add_space(margin);
                (text, row)
            });
            places = Some((shown.inner, shown.response.rect));
        });
    });
    let ((text, row), window) = places.expect("drawn");
    let mut grounds = Vec::new();
    for shape in &full.shapes {
        each_shape(&shape.shape, &mut |shape| {
            if let egui::Shape::Rect(rect) = shape
                && (rect.fill == t.input_fill() || rect.fill == t.dialog_footer)
            {
                grounds.push(rect.rect);
            }
        });
    }
    assert_eq!(grounds.len(), 2, "{grounds:?}");
    assert!((grounds[0].bottom() - text.bottom()).abs() < 0.5, "{grounds:?} {text:?}");
    assert!((grounds[1].bottom() - window.bottom()).abs() < 0.5, "{grounds:?} {window:?}");
    let (above, below) = (row.top() - grounds[1].top(), grounds[1].bottom() - row.bottom());
    assert!(above > margin && (above - below).abs() < 0.5, "{above} above, {below} below");
}
