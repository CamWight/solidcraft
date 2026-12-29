//! A view's sketch may name the plane its coordinates are in (`plane`, as a view's `basis`), when its view
//! was turned to a new direction after the sketch was drawn. An older drawing's sketches have none: they
//! lie on their view's own plane. The last release warns about the newer format number, opens the rest of
//! the drawing and keeps such a sketch as it was, without drawing it.
