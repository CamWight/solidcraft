//! What every note worked out from a model feature shares (#7605 hole callouts, #13028 chamfer
//! notes): how the feature id it names is read ([`feature`]). One rule for both, so a sheet's hole
//! callouts and chamfer notes lose their features alike.

use crate::{DocError, Document, Feature, Result};

/// The feature `id` names, for a note of a `kind` feature (`Hole`). `Ok(Err(reason))`: the note is
/// lost, since the id is one the design gave once and names nothing now. An id the design never
/// gave, or one of an item that is not a feature (a component, a folder, …), is an error.
pub fn feature<'d>(doc: &'d Document, id: u64, kind: &str) -> Result<std::result::Result<&'d Feature, String>> {
    if let Some(f) = doc.feature(id) {
        return Ok(Ok(f));
    }
    if let Some(other) = other_item(doc, id) {
        return Err(DocError::Invalid(format!("{id} is {other}, not a {kind} feature")));
    }
    // An id the design gave once belonged to something that has since been removed.
    if id >= 1 && id < doc.next_id {
        return Ok(Err(format!("feature {id} is gone")));
    }
    Err(DocError::Unknown(format!("feature {id}")))
}

/// What the id `id`, which names no feature, names instead, if anything: a component or an
/// occurrence, or any item [`Document::next_item_id`] gives ids to.
fn other_item(doc: &Document, id: u64) -> Option<&'static str> {
    let a = &doc.assembly;
    // The kinds that hold an `ObjectId` are asked for the same number (#1017, stage 2).
    let object = crate::ids::ObjectId::numbered(id);
    [
        ("a component", doc.components.iter().any(|c| c.id == id)),
        ("an occurrence", doc.occurrences.iter().any(|o| o.id == id)),
        ("a browser folder", doc.browser_groups.iter().any(|g| g.id == object)),
        ("a timeline folder", doc.timeline_groups.iter().any(|g| g.id == object)),
        ("a canvas", doc.canvases.iter().any(|c| c.id == object)),
        ("a point cloud", doc.point_clouds.iter().any(|c| c.id == object)),
        ("a note", doc.notes.iter().any(|n| n.id == object)),
        ("a joint", a.joints.iter().any(|j| j.id == id)),
        ("a contact set", a.contact_sets.iter().any(|c| c.id == id)),
        ("a motion study", a.studies.iter().any(|s| s.id == id)),
        ("an exploded view", a.exploded.iter().any(|v| v.id == id)),
        ("a rigid group", a.rigid_groups.iter().any(|g| g.id == id)),
        ("a configuration row", doc.configs.rows.iter().any(|r| r.id == id)),
    ]
    .into_iter()
    .find_map(|(kind, is)| is.then_some(kind))
}
