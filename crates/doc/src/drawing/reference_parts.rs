//! How views draw their reference parts, where a release that can't read it finds it: a list of its
//! own at a drawing record's top level. Such a release sets the list aside, draws those parts as thin
//! lines, keeps the list through a save and opens every view.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::damaged;
use super::view::{MAX_VIEWS, View};
use crate::Result;
use crate::drawing_view::{ReferenceLook, ReferenceMargin, ReferenceStyle, ViewOverrides};

pub(super) const FIELD: &str = "reference_parts";

/// One view's record in the list.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReferenceParts {
    #[serde(with = "crate::ids")]
    pub view: u64,
    #[serde(default)]
    style: Option<ReferenceStyle>,
    #[serde(default)]
    look: Option<ReferenceLook>,
    #[serde(default)]
    margin_mm: Option<ReferenceMargin>,
}

/// Whether `view` has a record in the list: a style by its name is saved with the view's settings.
pub(super) fn is_listed(view: &View) -> bool {
    let ViewOverrides { reference_style, reference_look, reference_margin_mm, .. } = &view.settings;
    *reference_style == Some(ReferenceStyle::SameAsView) || reference_look.is_some() || reference_margin_mm.is_some()
}

/// Moves what a drawing record's views save of this to the list.
pub(super) fn set_aside(record: &mut Value) {
    let Some(top) = record.as_object_mut() else { return };
    let mut list = Vec::new();
    for view in top.get_mut("views").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) {
        let Some(settings) = view.get_mut("settings").and_then(Value::as_object_mut) else { continue };
        let mut one = Map::new();
        if settings.get("reference_style").and_then(Value::as_str) == Some(ReferenceStyle::SAME_AS_VIEW) {
            one.extend(settings.remove("reference_style").map(|style| ("style".into(), style)));
        }
        for (setting, field) in [("reference_look", "look"), ("reference_margin_mm", "margin_mm")] {
            one.extend(settings.remove(setting).map(|value| (field.into(), value)));
        }
        if one.is_empty() {
            continue;
        }
        if settings.is_empty() {
            view.remove("settings");
        }
        one.insert("view".into(), json!(view.get("id")));
        list.push(Value::Object(one));
    }
    if !list.is_empty() {
        top.insert(FIELD.into(), Value::Array(list));
    }
}

/// Takes the list out of a drawing record, for [`put_back`].
pub(super) fn take(record: &mut Value) -> Result<Vec<ReferenceParts>> {
    let list = record.as_object_mut().and_then(|top| top.remove(FIELD));
    list.map_or_else(|| Ok(Vec::new()), |list| serde_json::from_value(list).map_err(damaged))
}

/// Gives the views what the list says of them. A release that kept the list may have changed the
/// drawing around it: a record of a view that is gone is passed over, and so is the style of one that
/// has a style by its name since, or the margin of one that shows a percentage since.
pub(super) fn put_back(views: &mut [Arc<View>], list: Vec<ReferenceParts>) -> Result<()> {
    if list.len() > MAX_VIEWS {
        return Err(damaged(format!("{FIELD} must be a list of at most {MAX_VIEWS} records")));
    }
    let mut listed: BTreeMap<u64, ReferenceParts> = list.into_iter().map(|record| (record.view, record)).collect();
    if listed.is_empty() {
        return Ok(());
    }
    for view in views.iter_mut() {
        if let Some(ReferenceParts { style, look, margin_mm, .. }) = listed.remove(&view.id) {
            let view = Arc::make_mut(view);
            let own = &mut view.settings;
            own.reference_style = own.reference_style.or(style);
            own.reference_look = look;
            own.reference_margin_mm = margin_mm.filter(|_| view.reference_shown_percent <= 0.0);
        }
    }
    Ok(())
}
