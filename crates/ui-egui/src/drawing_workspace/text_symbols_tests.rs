use super::SYMBOLS;

/// The paper's lettering draws each symbol with no font installed: the built-in font, or the bundled
/// drawing symbols, so a symbol never shows as an empty box.
#[test]
fn each_symbol_is_drawn_with_no_font_installed() {
    use solidcraft_engine::sketch::{TextStyle, paper_text_in};
    for (glyph, _) in SYMBOLS {
        let set = paper_text_in(&[], glyph, None, "en", cad_values::Vec2::ZERO, 5.0, 0.0, &TextStyle::default());
        let (runs, _) = set.unwrap_or_else(|why| panic!("{glyph}: {why}")).unwrap_or_else(|| panic!("{glyph} sets nothing"));
        assert_eq!(runs.iter().map(|run| run.text.as_str()).collect::<String>(), *glyph);
    }
}

/// Each symbol is offered once, and each has a name of its own that the app's text says in English.
#[test]
fn each_symbol_is_offered_once_with_a_name_of_its_own() {
    crate::i18n::install();
    for (at, (glyph, name)) in SYMBOLS.iter().enumerate() {
        assert!(SYMBOLS[..at].iter().all(|(g, n)| g != glyph && n != name), "{glyph} {name}");
        let said = solidcraft_ui_text::tr_by_id(name);
        assert!(!said.is_empty() && said != *name, "{name} has no text: {said:?}");
    }
}
