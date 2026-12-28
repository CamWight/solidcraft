//! A note may save `"leader_text": "on_line"` (#27221): its leader then goes on as a line as long as its text's
//! longest row, with the text's first line above it and the rest under it. `drawing.note.add`, `drawing.note.edit`,
//! `drawing.hole_callout.add` and `drawing.chamfer_note.add` write it. Older drawings have no key: their leaders end
//! beside the text, as they did, and print the same, so nothing in them is rewritten. The last release can't read the
//! key, so it warns about the newer format number, sets the note that uses it aside and keeps it through a save, and
//! opens the rest.
