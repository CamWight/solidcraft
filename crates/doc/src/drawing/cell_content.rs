//! What is typed over a title block's cells (#19010): plain text, or content with styles or fields
//! of its own ([`RichContent`]).
//!
//! - **Plain text** stays where it was, in [`Sheet::title_block_overrides`], and saves the same
//!   bytes as before.
//! - **Styled or linked content** is in [`Sheet::title_block_content`]. A cell is in one of the two,
//!   never both: [`Sheet::type_over`] is the way to change one.
//! - **Saved beside the sheets**, in a field of its own at the top of the drawing's record
//!   ([`FIELD`]), as logos are. A sheet's record is read whole or not at all, so a release that
//!   can't read a styled cell would leave out the drawing if the sheet held it; beside, that release
//!   opens everything, shows the block's own value in the cell, and writes the content back. If it
//!   types over that cell, its text is the newer edit and wins when this version reads the file.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use solidcraft_geom::cell::Part;

use super::rich_content::RichContent;
use super::{Drawing, Sheet, fields};
use crate::{DocError, Result};

/// The field of a drawing's record that keeps its sheets' styled cells, and of a sheet in memory.
pub(super) const FIELD: &str = "title_block_content";

/// What is typed over a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Typed<'a> {
    /// Plain text.
    Text(&'a str),
    /// Content with a style or a field.
    Content(&'a RichContent),
}

impl Sheet {
    /// What is typed over cell `name`; none when it shows its block's own content.
    pub fn typed(&self, name: &str) -> Option<Typed<'_>> {
        let text = self.title_block_overrides.get(name).map(|text| Typed::Text(text));
        text.or_else(|| self.title_block_content.get(name).map(Typed::Content))
    }

    /// Types `content` over cell `name`, in place of what was; `None` gives the cell its block's own
    /// content back. Content that is only text, with no style, is kept as that text.
    pub fn type_over(&mut self, name: &str, content: Option<RichContent>) {
        self.title_block_overrides.remove(name);
        self.title_block_content.remove(name);
        let Some(content) = content else { return };
        match plain_text(&content) {
            Some(text) => drop(self.title_block_overrides.insert(name.into(), text)),
            None => drop(self.title_block_content.insert(name.into(), content)),
        }
    }

    /// The rules of its styled cells: each a text cell of its block that has no plain text typed over
    /// it too, its content by the rich text's rules and a cell's own, and each field one its source has.
    pub(super) fn check_content(&self) -> Result<()> {
        for (name, content) in &self.title_block_content {
            let refused = |why: String| Err(DocError::Invalid(format!("cell `{name}`: {why}")));
            if !fields::overridable(self.title_block.as_ref(), name) {
                return Err(DocError::Invalid(format!("its title block has no text cell `{name}` to override")));
            }
            if self.title_block_overrides.contains_key(name) {
                return refused("it has text and styled content typed over it".into());
            }
            if let Err(why) = content.check() {
                return refused(why);
            }
            let parts = content.joined();
            if let Err(why) = parts.validate() {
                return refused(why.to_string());
            }
            if let Some(why) = fields::unknown_field(&parts) {
                return refused(why);
            }
        }
        Ok(())
    }
}

/// The text `content` is, when it is only text and has no style.
fn plain_text(content: &RichContent) -> Option<String> {
    if !content.is_unstyled() {
        return None;
    }
    content.parts().0.into_iter().map(|part| if let Part::Text(text) = part { Some(text) } else { None }).collect()
}

/// One styled cell as a file keeps it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedCell {
    #[serde(with = "crate::ids")]
    pub sheet: u64,
    cell: String,
    content: RichContent,
}

/// Moves the styled cells of a drawing's record out of its sheets, to [`FIELD`] at its top.
pub(super) fn set_aside(record: &mut Value) {
    let Some(top) = record.as_object_mut() else { return };
    let mut saved = Vec::new();
    for sheet in top.get_mut("sheets").and_then(Value::as_array_mut).into_iter().flatten() {
        let id = sheet.get("id").cloned().unwrap_or(Value::Null);
        let cells = sheet.as_object_mut().and_then(|sheet| sheet.remove(FIELD));
        if let Some(Value::Object(cells)) = cells {
            saved.extend(cells.into_iter().map(|(cell, content)| json!({"sheet": id, "cell": cell, "content": content})));
        }
    }
    if !saved.is_empty() {
        top.insert(FIELD.into(), Value::Array(saved));
    }
}

/// Puts a record's styled cells back on `drawing`'s sheets. One whose sheet or cell is gone, or that
/// has plain text typed over it, is left out: an older release changed the drawing around it.
fn put_back(drawing: &mut Drawing, cells: Vec<SavedCell>) {
    for SavedCell { sheet, cell, content } in cells {
        let Some(sheet) = drawing.sheets.iter_mut().find(|one| one.id == sheet) else { continue };
        if fields::overridable(sheet.title_block.as_ref(), &cell) && !sheet.title_block_overrides.contains_key(&cell) {
            Arc::make_mut(sheet).title_block_content.insert(cell, content);
        }
    }
}

/// Takes the styled cells out of a record that is read as a [`Value`]: [`Taken::put_back`] gives them
/// to the drawing read from the rest.
pub(super) fn take(record: &mut Value) -> Result<Taken> {
    let cells = record.as_object_mut().and_then(|top| top.remove(FIELD));
    Ok(Taken(cells.map(serde_json::from_value).transpose().map_err(super::damaged)?.unwrap_or_default()))
}

/// Styled cells read from a file, not yet on their sheets.
pub(super) struct Taken(Vec<SavedCell>);

impl Taken {
    /// [`take`] for a record read as it streams.
    pub(super) fn from_raw(cells: Option<&RawValue>) -> Result<Taken> {
        Ok(Taken(cells.map(|raw| serde_json::from_str(raw.get())).transpose().map_err(super::damaged)?.unwrap_or_default()))
    }

    pub(super) fn put_back(self, drawing: &mut Drawing) {
        put_back(drawing, self.0);
    }
}

/// No styled cells, so a sheet saves none.
pub(super) fn none(cells: &BTreeMap<String, RichContent>) -> bool {
    cells.is_empty()
}

#[cfg(test)]
#[path = "cell_content_tests.rs"]
mod tests;
