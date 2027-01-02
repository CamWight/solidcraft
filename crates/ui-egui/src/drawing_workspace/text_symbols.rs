//! The symbols a drawing's text palette puts in at the caret: a note's, and a dimension's text.
//! One list, so each text offers the same symbols under the same names.

/// Each symbol with what it is called (its text key). Only glyphs the paper's lettering draws: the
/// text's own font where it has them, and the bundled drawing symbols for a ⌀ ↧ ⌴ ⌵ it lacks, as the
/// built-in font does.
pub(crate) const SYMBOLS: &[(&str, &str)] = &[
    ("⌀", "ui.diameter"),
    ("R", "ui.radius"),
    ("SR", "ui.drawing_text_symbols.spherical_radius"),
    ("S⌀", "ui.drawing_text_symbols.spherical_diameter"),
    ("□", "ui.drawing_text_symbols.square"),
    ("°", "ui.drawing_text_symbols.degrees"),
    ("±", "ui.drawing_text_symbols.plus_minus"),
    ("×", "ui.drawing_text_symbols.times"),
    ("↧", "ui.depth"),
    ("⌴", "ui.counterbore"),
    ("⌵", "ui.countersink"),
    ("THRU", "ui.drawing_text_symbols.through"),
    ("EQS", "ui.drawing_text_symbols.equally_spaced"),
];

#[cfg(test)]
#[path = "text_symbols_tests.rs"]
mod tests;
