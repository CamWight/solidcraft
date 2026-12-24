//! A section view's cutting line can have a sketch that holds it (#36887): a sketch of the view the
//! section cuts, saved with `"cuts": <the section view's id>`. The section still saves its `line`, worked
//! out from the sketch, and the line is what is cut, drawn and exported. An older drawing has no such sketch and
//! nothing in it is rewritten: its lines stay where they are until someone edits them as sketches. The
//! last release (v0.70.0) doesn't know the key: it warns about the newer format, sets aside that sketch
//! alone, shows the section from its line, lets the section be edited but not deleted, and keeps the sketch
//! through a save. A line moved there no longer agrees with its sketch: opened again here it stays where it was put
//! until the sketch is finished, and Check Drawing says so.
