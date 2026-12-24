//! `drawing.source.set` (#19012): the name and the text properties of what a sheet shows, changed while the
//! drawing is open: the design's own, or those of one of its components. The Title Block window sends it when a
//! value a cell reads is changed at its source.
//!
//! The change is a step of the open drawing, so one undo there takes back the cell and the name together, as a
//! parts list's item numbers go back ([`crate::Snapshot::words`]). An undo puts back only what the step changed.
//! The design's other steps, made before or since, are the model's as always.

use std::sync::Arc;

use serde_json::{Map, Value};
use solidcraft_doc::metadata::{MAX_KEYS, Metadata, Owner, keys};
use solidcraft_doc::{Document, ModelState};

use super::CommandSpec;
use crate::params::bad;
use crate::schema::drawing::{SourceSetParams, SourceSetResult};
use crate::schema::{TypedContract, output_schema_for};
use crate::{Result, Session};

const SET: &str = "drawing.source.set";
const SET_CONTRACT: TypedContract<SourceSetParams> = TypedContract::new();

pub static COMMANDS: &[CommandSpec] = &[CommandSpec::new(SET, "Change What the Sheet Shows", crate::checked!("drawing.source.set", set))
    .icon("rename")
    .in_drawing()
    .contract(&SET_CONTRACT)
    .output(output_schema_for::<SourceSetResult>)
    .params(
        "component: id or name (0 or \"root\": the design itself); name?: its new name, 1 to 128 characters, trimmed; values?: {key: text}, its \
         text properties by SolidCraft's keys (\"\" or null removes one). Refused for a component a linked design keeps → component, name, \
         metadata, changed: [name and keys]. One undo step of the open drawing, which its undo takes back",
    )];

/// A name or a property of the design that a drawing's step changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesignWord {
    /// The component it is of; 0: the design.
    pub component: u64,
    /// The property's key; none: the name.
    pub key: Option<String>,
}

fn owner(component: u64) -> Owner {
    if component == 0 { Owner::Design } else { Owner::Component }
}

fn metadata(doc: &Document, component: u64) -> Option<&Metadata> {
    if component == 0 { Some(&doc.metadata) } else { doc.components.iter().find(|c| c.id == component).map(|c| &c.metadata) }
}

fn metadata_mut(doc: &mut Document, component: u64) -> Option<&mut Metadata> {
    if component == 0 { Some(&mut doc.metadata) } else { doc.components.iter_mut().find(|c| c.id == component).map(|c| &mut c.metadata) }
}

fn name(doc: &Document, component: u64) -> Option<&str> {
    if component == 0 { Some(&doc.name) } else { doc.components.iter().find(|c| c.id == component).map(|c| c.name.as_str()) }
}

impl DesignWord {
    /// `doc` with this word as `from` has it: what an undo or a redo of its step puts back. One of a component that
    /// is in neither any more stays.
    pub(crate) fn put_back(&self, doc: &mut Document, from: &Document, st: &ModelState) {
        let Some(key) = &self.key else {
            if let Some(then) = name(from, self.component).filter(|then| name(doc, self.component).is_some_and(|now| now != *then)) {
                super::component::rename_in(doc, st, self.component, then);
            }
            return;
        };
        let Some(then) = metadata(from, self.component).map(|then| then.get(key).cloned()) else { return };
        let Some(now) = metadata_mut(doc, self.component) else { return };
        match then {
            // It was there, so its rule takes it.
            Some(value) => {
                let _ = now.set(owner(self.component), key, value);
            }
            None => {
                now.remove(key);
            }
        }
    }
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let id = super::bom::component_id(s, p, SET)?;
    if let Some(why) = super::component_link::kept_component_refusal(s, id) {
        return Err(bad(SET, why));
    }
    let to = p.get("name").filter(|name| !name.is_null()).map(|name| super::component::checked_name(name.as_str(), SET)).transpose()?;
    let none = Map::new();
    let values = match p.get("values") {
        None | Some(Value::Null) => &none,
        Some(Value::Object(values)) if values.len() <= MAX_KEYS => values,
        Some(_) => return Err(bad(SET, format!("`values` is {{key: text, …}}, at most {MAX_KEYS} keys"))),
    };
    if to.is_none() && values.is_empty() {
        return Err(bad(SET, "give `name`, `values` or both"));
    }
    let mut next = metadata(&s.doc, id).ok_or_else(|| bad(SET, format!("no component `{id}`")))?.clone();
    let mut changed: Vec<String> = Vec::new();
    for (key, value) in values {
        if !keys(owner(id)).any(|known| known.name == key) || !(value.is_string() || value.is_null()) {
            return Err(bad(SET, format!("`values.{key}`: only SolidCraft's own text properties are changed here")));
        }
        if next.set(owner(id), key, value.clone()).map_err(|e| bad(SET, e.to_string()))? {
            changed.push(key.clone());
        }
    }
    super::metadata::built_part_number(SET, &s.doc, owner(id), &mut next, &mut changed)?;
    let renamed = to.filter(|to| name(&s.doc, id) != Some(*to)).map(str::to_owned);
    let words = renamed.iter().map(|_| None).chain(changed.iter().cloned().map(Some));
    s.design_words.extend(words.map(|key| DesignWord { component: id, key }));
    if renamed.is_some() || !changed.is_empty() {
        let st: Arc<ModelState> = s.model.state();
        let doc = s.doc_mut();
        if let Some(to) = &renamed {
            super::component::rename_in(doc, &st, id, to);
        }
        if let Some(now) = metadata_mut(doc, id) {
            *now = next;
        }
    }
    if renamed.is_some() {
        changed.insert(0, "name".into());
    }
    let metadata = metadata(&s.doc, id).map(|m| m.0.clone()).unwrap_or_default();
    super::component::reply(SourceSetResult { component: id, name: name(&s.doc, id).unwrap_or_default().to_owned(), metadata, changed })
}

#[cfg(test)]
#[path = "drawing_source_tests.rs"]
mod tests;
