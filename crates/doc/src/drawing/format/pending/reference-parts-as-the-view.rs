//! A view can draw its reference parts in the view's own style, dashed, as its other parts, or not at all, and
//! reach a set distance past its model to show them (#38701): `"reference_parts": [{"view", "style"?:
//! "same_as_view", "look"?: "dashed"|"thin"|"like_other_parts"|"hidden", "margin_mm"?: a number or "all"}]` at a
//! drawing's top level, with a record for each view that sets one of the three. A style by its name is saved with
//! the view's settings, as before, and so is a view's percentage, which stands in place of a margin. Older
//! drawings have no list and open unchanged. The last release (v0.74.0) doesn't know the list: it warns about the
//! newer format, keeps the list through a save, draws those parts with thin visible lines and ends the view at its
//! model.
