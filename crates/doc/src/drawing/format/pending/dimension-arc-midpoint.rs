//! A drawing's named midpoint can now be the middle of an open arc (#32542): the same record as a
//! straight edge's (`dimension-midpoint.rs`), with the arc's name. Older drawings have none and open
//! unchanged; nothing in them is rewritten. The last release (v0.79.0) knows the midpoint of a straight
//! edge alone. It warns about the newer drawing format number and opens the whole drawing, the record
//! too: it says that the edge isn't straight, measures nothing there, and saves the record as it was.
