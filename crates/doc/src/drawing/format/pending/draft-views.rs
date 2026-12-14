//! A view can be a draft view (`"kind": "draft"`, #5425): a view with no model and no source, for
//! the sketches it owns, drawn on the paper's own axes at its scale. It saves its scale and its place
//! and none of a view's model settings. An older drawing has none. The last release warns about the
//! newer format number, opens the rest of the drawing and sets aside, then writes back, a draft view
//! and what is on it.
