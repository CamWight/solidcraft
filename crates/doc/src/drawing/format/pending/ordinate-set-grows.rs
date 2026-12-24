//! An ordinate dimension set on a view that was turned round, as a flipped section is, saves the way its
//! numbers grow (#36886): `"grows": [x, y]`, a direction on the view's plane, so that each number keeps its
//! sign. It is saved only on such a set, and not once the view is turned back. An older drawing has none, so
//! its sets read as they did and nothing in it is rewritten. The last release (v0.69.0) doesn't know the key:
//! it warns about the newer format, sets aside only the sets that save it, keeps them through a save, and
//! opens the rest.
