//! A dimension can save that it is inspected, and an ordinate set how it looks (#36966).
//! `"inspection": {}` puts its number in a frame with round ends, a chain's or a set's each number in its
//! own, with `"label": "A1"` before the number and `"rate": "100%"` after it when they are given.
//! `"set_look": {"unsigned": true, "reversed": true, "arrow": true, "running_line": true, "bends":
//! "always", "origin_hidden": true}` holds an ordinate set's choices, each saved only when it isn't what
//! every set has looked like. An older drawing has neither, so it reads and draws its dimensions as
//! before, and nothing in it is rewritten. The last release (v0.69.0) doesn't know either: it warns about
//! the newer drawing format number, opens the drawing, leaves out the dimensions that have one, says so,
//! and keeps them as they were saved through a save (`crates/doc/src/newer_file.rs`, `drawing/newer.rs`).
