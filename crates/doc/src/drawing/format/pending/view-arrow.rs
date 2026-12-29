//! A view's label can draw its viewing arrow on its parent (`arrow: true`, an auxiliary view's,
//! #13044), pointing the way the view looks, with its letter, moved from its place beside the parent
//! by `arrow_offset` ([x, y] paper mm). Each is written only when set; a new auxiliary view's label
//! has the arrow. An older drawing has neither and reads as it did: no arrow. The last release warns
//! about the newer format number, opens what it can read and keeps the rest.
