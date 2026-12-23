//! A drawing saves where the ends of its annotations were last found (#36966): `"last_places":
//! {"on-<annotation id>": [{"of": "3f0c9a5be1d27788", "points": [[56.0, 0.0, 10.0]], "values": [80.0]}]}`,
//! for a dimension, a note, a balloon, a frame, a datum feature, a centre mark, a centre line or a pitch
//! circle: each place in the design's frame, to 0.001 mm of the model and on paper, with the radii there or what the
//! dimension read there (`values`, in millimetres, or radians for an angle), and a digest of the reference
//! it was found for. The sheet draws one that is lost there after the drawing is opened again. Every
//! annotation a sheet has drawn saves its places, lost or not, and one not drawn since keeps those its file
//! has: a save reads nothing of the model for them. A place that says what the file's does leaves the file's
//! as it is, so a drawing with no change saves the same bytes. An entry for no annotation, or with a number or
//! a count no drawing has, is passed over and the drawing opens. An older drawing has none, so an annotation
//! already lost in it has a cross beside its text and no leader, and a dimension its last number alone; nothing
//! in it is rewritten. The last release (v0.69.2) doesn't know the field: it warns about the newer drawing
//! format number, opens the drawing, draws a lost annotation as it always did, and keeps the field as it was
//! saved through a save (`crates/doc/src/newer_file.rs`, `drawing/newer.rs`). It refuses to delete an object
//! whose id such a field holds, so the keys here start with `on-` and are no ids; a place it leaves behind for
//! an annotation deleted or put onto something else there is dropped when the drawing is next opened here.
