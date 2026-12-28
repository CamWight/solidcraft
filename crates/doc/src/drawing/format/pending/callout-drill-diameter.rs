//! A hole callout's typed text (`model-callouts.rs`) can show the diameter drilled for a thread by itself:
//! `{"field": {"source": "callout", "key": "drill_diameter"}}`. `drawing.hole_callout.add` and `drawing.note.edit` write it.
//! Older drawings have none, so nothing in them is rewritten. The last release can't read a callout at all: it warns about
//! the newer format number, sets the note aside, keeps it through a save, and opens the rest.
