//! A dimension's text (`override_text`) may name a field of its sheet as `{source.key}` beside
//! `{value}` and `{qty}` (#32090): the drawing's, its sheet's, its component's or its newest
//! revision's, read as a note on that sheet reads it (`{sheet.number}`, `{drawing.number}`,
//! `{component.material}`), so the text follows them. Only a text that names one changes; an older
//! drawing's text can't name one (its braces were doubled when templates came in), so nothing in it
//! is rewritten. The last release does not know the names. It is then saved as `"text_template"`
//! instead of `"override_text"`, a key the last release does not know either: it opens the drawing with
//! a warning about the newer format, sets each dimension that has it aside (not drawn, not editable)
//! with anything attached to it, keeps them through a save, and opens the rest. From this build on, a dimension whose text
//! names something only a newer build knows is set aside on its own, kept through a save, and the
//! rest of the drawing opens.
