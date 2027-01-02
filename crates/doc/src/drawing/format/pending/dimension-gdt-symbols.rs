//! A dimension's text (`override_text`) may hold a GD&T symbol beside `{value}` (#32090), by the
//! name its feature control frame is saved under: `{straightness}`, `{flatness}`, `{roundness}`,
//! `{cylindricity}`, `{line_profile}`, `{surface_profile}`, `{parallelism}`, `{perpendicularity}`,
//! `{angularity}`, `{position}`, `{concentricity}`, `{symmetry}`, `{circular_runout}` or
//! `{total_runout}`. The sheet draws it with the frame's own strokes, at the text's height. Only a
//! text that holds one changes; an older drawing's text can't hold one (its braces were doubled
//! when templates came in, and any other name was refused), so nothing in it is rewritten. The
//! last release does not know the names. It is then saved as `"text_template"`
//! instead of `"override_text"`, a key the last release does not know either: it opens the drawing with
//! a warning about the newer format, sets each dimension that has it aside (not drawn, not editable)
//! with anything attached to it, keeps them through a save, and opens the rest.
