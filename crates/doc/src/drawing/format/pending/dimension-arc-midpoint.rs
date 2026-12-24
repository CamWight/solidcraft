//! A drawing's named midpoint can now be the middle of an open arc (#32542): the same record as a
//! straight edge's (`dimension-midpoint.rs`), with the arc's name. Older drawings have none and open
//! unchanged; nothing in them is rewritten. The last release (v0.69.0) doesn't know the `midpoint`
//! value: it warns about the newer drawing format number, opens the rest of the drawing, and sets
//! aside each record with a midpoint, keeping it as it was saved through a save. A test build that
//! knows a straight edge's midpoint alone warns too, as it doesn't have this change, and opens the
//! record: it says that the edge isn't straight, measures nothing there, and saves the record as it was.
