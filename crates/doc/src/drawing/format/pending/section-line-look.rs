//! A section view's label can save how its cutting line looks on the parent view (#36886):
//! `"line_letters": [[x, y], [x, y]]`, how far the letters at the line's first and last end are moved
//! from their usual place, and `"arrow_length_mm"`, how far its arrows run from the line, 3 to 50 mm,
//! all in paper millimetres. Each is saved only when set. An older drawing has neither, so its letters
//! and arrows are where they were and nothing in it is rewritten. The last release (v0.69.0) doesn't
//! know the keys: it warns about the newer format, sets aside only the section views that save one
//! and what is on them, keeps them through a save, and opens the rest.
