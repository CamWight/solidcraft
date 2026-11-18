//! The Revision Tag tool (#19033). Each click on the sheet places a tag for the drawing's newest
//! revision where it was clicked, until Esc or Finish. A double-click on a tag, or its Browser
//! row, opens the same panel to change its size or text. Every change is one
//! `drawing.revision.tag.*` command; the record checks what is typed.
use serde_json::{Map, Value, json};
use solidcore_record::Vec2;
use solidcraft_engine::doc::ids;
use solidcraft_theme::Tokens;

use super::close_panel;
use crate::{
    SolveApp,
    ui_kit::{self, Button},
};

/// The panel's fields as typed, for the tag they were filled from (none while placing).
#[derive(Default)]
pub(super) struct Draft {
    tag: Option<u64>,
    size: String,
    text: String,
}

fn tr(key: &'static str) -> &'static str {
    solidcraft_ui_text::tr(key)
}

/// A typed size as the command takes it: a number when it reads as one, else the text, which the
/// record refuses with its own words.
fn size_value(typed: &str) -> Value {
    typed.parse::<f64>().ok().filter(|size| size.is_finite()).map_or_else(|| Value::String(typed.into()), Value::from)
}

fn field(ui: &mut egui::Ui, label: &str, name: &str, value: &mut String, hint: &str) {
    let response = ui_kit::row(ui, label, |ui| ui_kit::text_field_reserving(ui, value, hint, 0.0).1);
    crate::scenario::publish_rect(&format!("drawing:revision_tag:{name}"), response.rect);
}

pub(super) fn panel(app: &mut SolveApp, ui: &mut egui::Ui, selected: Option<u64>) {
    let Ok(drawing) = app.session.drawing("drawing.inspect").cloned() else { return };
    let tag = selected.and_then(|id| drawing.revisions.tags().iter().find(|tag| tag.id == id).cloned());
    if selected.is_some() && tag.is_none() {
        close_panel(app);
        return;
    }
    if app.drawing_workspace.revision_tag.as_ref().is_none_or(|draft| draft.tag != selected) {
        let draft = tag.as_ref().map(|tag| Draft { tag: selected, size: tag.size_mm.to_string(), text: tag.text.clone().unwrap_or_default() });
        app.drawing_workspace.revision_tag = Some(draft.unwrap_or_default());
    }
    let revision = |row: u64| drawing.revisions.rows().iter().find(|r| r.id == row).map_or("", |r| r.revision.as_str());
    let newest = drawing.revisions.newest(None);
    let note = match (&tag, newest) {
        (Some(tag), _) => match &tag.lost {
            Some(lost) => solidcraft_ui_text::format("ui.drawing_revision_tag.lost", &[("revision", lost)]),
            None => solidcraft_ui_text::format("ui.drawing_revision_tag.shows", &[("revision", revision(tag.row))]),
        },
        (None, Some(row)) => solidcraft_ui_text::format("ui.drawing_revision_tag.place", &[("revision", &row.revision)]),
        (None, None) => tr("ui.drawing_revision_tag.no_revision").to_string(),
    };
    let fields = tag.is_some() || newest.is_some();
    let (close, save) = super::inset(ui, |ui| {
        ui_kit::text(ui, &note, ui_kit::Text::Note("drawing_revision_tag_note"));
        if fields && let Some(draft) = app.drawing_workspace.revision_tag.as_mut() {
            field(ui, tr("ui.drawing_panel.size"), "size", &mut draft.size, tr("ui.drawing_panel.default"));
            field(ui, tr("ui.drawing_panel.text"), "text", &mut draft.text, "");
            ui_kit::text(ui, tr("ui.drawing_revision_tag.text_hint"), ui_kit::Text::Note("drawing_revision_tag_text_hint"));
        }
        if tag.is_none() {
            return (super::panels::finish_placement(ui), false);
        }
        ui.separator();
        ui.horizontal(|ui| {
            (ui_kit::button(ui, tr("ui.cancel"), Button::Normal).clicked(), ui_kit::button(ui, tr("ui.heading_ok"), Button::Normal).clicked())
        })
        .inner
    });
    if close {
        close_panel(app);
        return;
    }
    let (Some(tag), Some(draft), true) = (tag, app.drawing_workspace.revision_tag.as_ref(), save) else { return };
    // Only what changed: an empty size keeps the tag's; an empty text shows the revision again.
    let mut set = Map::new();
    let size = draft.size.trim();
    if !size.is_empty() && size != tag.size_mm.to_string() {
        set.insert("size_mm".into(), size_value(size));
    }
    let text = Some(draft.text.clone()).filter(|text| !text.is_empty());
    if text != tag.text {
        set.insert("text".into(), text.map_or(Value::Null, Value::String));
    }
    if set.is_empty() {
        close_panel(app);
        return;
    }
    match app.run("drawing.revision.tag.edit", json!({"tag": ids::encode(tag.id), "set": set})) {
        Ok(_) => {
            close_panel(app);
        }
        Err(error) => app.set_status(error, true),
    }
}

/// While placing: a crosshair at the pointer with what the tag will show, and a click places it.
pub(crate) fn on_sheet(app: &mut SolveApp, painter: &egui::Painter, screen: egui::Pos2, point: Vec2, sheet: u64, clicked: bool) {
    let Some(row) = app.session.drawing("drawing.inspect").ok().and_then(|drawing| drawing.revisions.newest(None).cloned()) else { return };
    let draft = app.drawing_workspace.revision_tag.as_ref();
    let size = draft.map(|draft| draft.size.trim()).filter(|size| !size.is_empty()).map(size_value);
    let text = draft.map(|draft| draft.text.clone()).filter(|text| !text.is_empty());
    let t = Tokens::get();
    let arm = t.space_6;
    for axis in [egui::vec2(arm, 0.0), egui::vec2(0.0, arm)] {
        painter.line_segment([screen - axis, screen + axis], egui::Stroke::new(1.0, t.accent));
    }
    let shown = text.as_deref().unwrap_or(&row.revision);
    painter.text(screen + egui::vec2(arm, -arm), egui::Align2::LEFT_BOTTOM, shown, egui::FontId::proportional(t.font_small), t.accent);
    if !clicked {
        return;
    }
    let mut params = json!({"row": ids::encode(row.id), "sheet": ids::encode(sheet), "at": [point.x, point.y]});
    if let Some(size) = size {
        params["size_mm"] = size;
    }
    if let Some(text) = text {
        params["text"] = text.into();
    }
    if let Err(error) = app.run("drawing.revision.tag.add", params) {
        app.set_status(error, true);
    }
}
