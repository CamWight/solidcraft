//! A dimension that is lost when its drawing is saved keeps what it read and where, the last time
//! everything it measures was found (#36966): `"last_seen": {"points": [[0.0, 0.0, 0.0], ...], "values":
//! [80.0]}`, the points it measured in the design's frame and its numbers (model millimetres, or
//! radians for an angle), so the sheet draws it there, struck out, after it is opened again. Only a
//! lost dimension saves it: a drawing with nothing lost saves as it did, byte for byte, and one found
//! again saves none from then on. An older drawing has none, so a dimension already lost in it has
//! only its last number, and nothing in it is rewritten. The last release (v0.69.0) doesn't know the
//! field: it warns about the newer drawing format number, opens the rest of the drawing, and sets
//! aside each lost dimension that has it, which it drew nothing for, keeping it through a save
//! (`crates/doc/src/newer_file.rs`, `drawing/newer.rs`).
