//! What a callout of a hole or a chamfer (#36468, [`solidcraft_doc::drawing::callout`]) says on its sheet
//! now, for the sheet, for `drawing.note.inspect` and for the commands that place and edit one: in the
//! drawing's unit and language ([`crate::drawing_hardware_callout::style`]), read with its note on the
//! model of its view.

use solidcraft_doc::drawing::Drawing;
use solidcraft_doc::drawing::callout::{CalloutKind, Reading};
use solidcraft_doc::drawing::note::{Note, Resolved};

use crate::Session;

/// What callout `note` of `d` says, its note read as `r`: none for any other note and for one whose hole
/// or chamfer isn't found, which keeps its last text ([`last`]); or why what is found can't be written.
pub(crate) fn says(s: &Session, d: &Drawing, note: &Note, r: &Resolved) -> Option<Result<String, String>> {
    let (Some(callout), Some(Reading::Found(measured))) = (&note.callout, &r.callout) else { return None };
    Some(callout.text(measured, crate::drawing_hardware_callout::style(s, d)).map_err(|why| why.to_string()))
}

/// The text callout `note` of `d` last had this session; none for any other note, or for one not read
/// yet, whose own content is the text its file kept.
pub(crate) fn last<'a>(s: &'a Session, d: &Drawing, note: &Note) -> Option<&'a str> {
    note.callout.as_ref()?;
    s.dimension_values.text(d.id, note.id)
}

/// The command that adds a callout of kind.
pub fn add_command(kind: CalloutKind) -> &'static str {
    match kind {
        CalloutKind::Hole => "drawing.hole_callout.add",
        CalloutKind::Chamfer => "drawing.chamfer_note.add",
    }
}
