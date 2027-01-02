//! Another leader of a note may save where along its edge it was let go of (#27222), as its first one can:
//! `{"edge_at": {"edge": …, "along": 0.25}}` among its `branches`. Dragging one of a callout's other arrows writes it, and
//! `drawing.note.edit` with `branches.at_edge: picked`. Older drawings have none, so nothing in them is rewritten. The
//! last release can't read such a branch, so it warns about the newer format number, sets the note that has one aside and
//! keeps it through a save, and opens the rest.
