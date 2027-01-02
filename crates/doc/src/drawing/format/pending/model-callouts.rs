//! A note can read a hole or a chamfer of the model (#36468): `"callout": {"of": {"hole": {"feature",
//! "point"?}} | {"chamfer": {"feature", "edge"}}, "text"?, "decimals"?}` on a drawing's note, saved only
//! for a callout, with the text it last had in `content` as every note has. `text` is written
//! as `content` is, its styles too, where what the model says is `{"field": {"source": "callout", "key"}}`, its key `all`,
//! `without_quantity`, `quantity`, `size`, `tolerance`, `depth`, `drill` or `top`; a note's fields can stand in it too. Older drawings have none and
//! open unchanged. The last release (v0.69.0) doesn't know the key: it warns about the newer format, sets aside
//! only those notes, keeps them through a save, and opens the rest.
