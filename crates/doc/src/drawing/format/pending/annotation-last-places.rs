//! A drawing saves where the ends of its lost annotations were last found (#36966): `"last_places":
//! {"on-<annotation id>": [{"of": "3f0c9a5be1d27788", "points": [[56.0, 0.0, 10.0]]}]}`, for a note, a
//! balloon, a frame, a datum feature, a centre mark, a centre line or a pitch circle, each place in the
//! design's frame with the radii there (`values`) and a digest of the reference it was found for, so the
//! sheet draws a lost one there after it is opened again. Only a lost one saves any: a drawing with
//! nothing lost saves as it did, byte for byte. An older drawing has none, so an annotation already lost
//! in it has a cross beside its text and no leader, and nothing in it is rewritten. The last release
//! (v0.69.2) doesn't know the field: it warns about the newer drawing format number, opens the drawing,
//! draws a lost annotation as it always did, and keeps the field as it was saved through a save
//! (`crates/doc/src/newer_file.rs`, `drawing/newer.rs`). It refuses to delete an object whose id such a
//! field holds, so the keys here start with `on-` and are no ids; a place it leaves behind for an
//! annotation deleted or put onto something else there is dropped when the drawing is next opened here.
