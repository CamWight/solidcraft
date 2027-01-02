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

/// The last row's ground fills the pinned footer it is drawn in, one row high or two, with the row in the middle of it.
/// The text's ground ends with its text.
#[test]
fn the_last_rows_ground_fills_its_pinned_footer() {
    let t = solidcraft_theme::Tokens::get();
    for rows in [1, 2] {
        let ctx = context();
        let mut places = None;
        let full = raw_frame(&ctx, egui::RawInput::default(), |ui| {
            scope(ui, |ui| {
                let words = |ui: &mut egui::Ui| ui.vertical(|ui| text_ground(ui, t.space_12, |ui| ui.label("words"))).response.rect;
                let row = |ui: &mut egui::Ui| {
                    footer_ground(ui, rows, |ui| {
                        let button = |ui: &mut egui::Ui| ui.allocate_exact_size(egui::vec2(40.0, t.control_height), egui::Sense::hover());
                        ui.vertical(|ui| (0..rows).for_each(|_| drop(button(ui)))).response.rect
                    })
                };
                let (text, band) = crate::Panel::pinned_footer(ui, "last_row", rows, &mut (), |ui, _| words(ui), |ui, _| row(ui));
                places = Some((text, band.inner, band.response.rect));
            });
        });
        let (text, row, band) = places.expect("drawn");
        let mut grounds = Vec::new();
        for shape in &full.shapes {
            each_shape(&shape.shape, &mut |shape| {
                if let egui::Shape::Rect(rect) = shape {
                    grounds.push((rect.fill, rect.rect));
                }
            });
        }
        let ground = |fill: egui::Color32| grounds.iter().find(|(of, _)| *of == fill).expect("its ground").1;
        assert!((ground(t.input_fill()).bottom() - text.bottom()).abs() < 0.5, "{rows}: {grounds:?} {text:?}");
        let last = ground(t.dialog_footer);
        assert!((last.min - band.min).length() < 0.5 && (last.max - band.max).length() < 0.5, "{rows}: {last:?} in {band:?}");
        let (above, below) = (row.top() - last.top(), last.bottom() - row.bottom());
        assert!(above >= t.space_12 && (above - below).abs() < 0.5, "{rows}: {above} above, {below} below");
    }
}

/// Tab goes through a panel's rows before the buttons pinned under them, which stand at its foot all the same.
#[test]
fn tab_goes_through_the_rows_before_the_pinned_buttons() {
    let ctx = context();
    let mut reached = Vec::new();
    for frame in 0..8 {
        let key = |pressed| egui::Event::Key { key: egui::Key::Tab, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 300.0))),
            focused: true,
            // Every other frame, as a key is pressed: the keyboard moves as the next widget is drawn.
            events: if frame % 2 == 0 { Vec::new() } else { vec![key(true), key(false)] },
            ..Default::default()
        };
        let mut drawn = Vec::new();
        raw_frame(&ctx, input, |ui| {
            scope(ui, |ui| {
                let buttons = |ui: &mut egui::Ui, drawn: &mut Vec<(&str, egui::Response)>, names: [&'static str; 2]| {
                    ui.horizontal(|ui| drawn.extend(names.map(|name| (name, ui.button(name)))));
                };
                let (_, band) = crate::Panel::pinned_footer(
                    ui,
                    "tabbed",
                    1,
                    &mut drawn,
                    |ui, drawn| buttons(ui, drawn, ["first", "second"]),
                    |ui, drawn| buttons(ui, drawn, ["cancel", "ok"]),
                );
                let inside = |(_, button): &(&str, egui::Response)| band.response.rect.contains_rect(button.rect);
                assert!(drawn[2..].iter().all(inside) && !drawn[..2].iter().any(inside), "{drawn:?} in {band:?}");
            });
        });
        let focused = ctx.memory(|memory| memory.focused());
        reached.extend(drawn.iter().find(|(_, button)| Some(button.id) == focused).map(|(name, _)| *name));
    }
    reached.dedup();
    assert_eq!(reached, ["first", "second", "cancel", "ok"]);
}
