//! A drawing can save how its dimensions read (#36966): `"decimals": 3`, the decimals a new dimension's
//! number starts with, and `"dimension_spacing": {"offset_mm": 10, "line_mm": 12}`, how far apart a
//! baseline set's dimension lines stand on paper. Each is saved only when it is set: `decimals` when it
//! isn't 2, what every new dimension has always taken, and `line_mm` when the lines don't follow the
//! text height (7 mm at 3.5 mm text), as they always have. An older drawing has neither, so it places
//! and draws its dimensions as before, and nothing in it is rewritten. The last release (v0.69.0) doesn't
//! know `decimals` or a dimension spacing: it warns about the newer drawing format number, opens the
//! drawing, starts new dimensions at 2 decimals, stands a set's lines apart by its text height, and keeps
//! both as they were saved through a save (`crates/doc/src/newer_file.rs`, `drawing/newer.rs`).
