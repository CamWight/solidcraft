//! The drawing's Export panel (Drawing Review › Output › Export). The file worker writes the sheet
//! shown, a PDF of every sheet, or separate SVG or PNG files for the sheets selected here. A PDF or
//! SVG has every line black, or each kind of line in its colour; the selected sheets get the same
//! choice as one file does. Its Print prints the PDF these choices make ([`super::print`]).

use std::collections::HashSet;
use std::path::Path;

use serde_json::{Value, json};
use solidcraft_engine::doc::ids;
use solidcraft_engine::schema::drawing_export::LineColours;
use solidcraft_theme::Tokens;

use crate::SolveApp;
use crate::drawing_sheet_page::active_sheet;
use crate::ui_kit::{self, Action, BackingTooltipExt, Button};

/// The formats offered, first the default: (label id, `format`, extension).
const FORMATS: [(&str, &str, &str); 4] = [
    ("ui.drawing_export.pdf", "pdf", "pdf"),
    ("ui.drawing_export.svg", "svg", "svg"),
    ("ui.drawing_export.png", "png", "png"),
    ("ui.drawing_export.dxf", "dxf", "dxf"),
];
pub(super) const DXF_FORMAT: usize = 3;

/// The papers a picture is written on, first the default: (label id, `paper`). [`papers`] says which a format has.
static PAPERS: [(&str, &str); 4] = [
    ("ui.sheet_page.colour.white", "white"),
    ("ui.sheet_page.colour.blueprint", "blueprint"),
    ("ui.sheet_page.colour.prussian_blue", "prussian_blue"),
    ("ui.drawing_export.paper_transparent", TRANSPARENT),
];

/// No paper behind a PNG, which the command takes as its `colour`.
const TRANSPARENT: &str = "transparent";

/// How a PNG on white paper is colored, first the default: (label id, `colour`).
const COLOURS: [(&str, &str); 3] =
    [("ui.drawing_export.colour_grey", "grey"), ("ui.drawing_export.colour_black_white", "black_white"), ("ui.drawing_export.colour_rgb", "rgb")];

/// The panel's choices, kept while it is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExportForm {
    /// Index into [`FORMATS`].
    pub(crate) format: usize,
    /// A PDF of every sheet rather than the sheet shown.
    pub(crate) all_sheets: bool,
    /// A PDF or SVG with each kind of line in its colour (yours where you chose one), not all black.
    pub(crate) line_kinds: bool,
    /// A PDF whose text is glyph outlines, not real text.
    pub(crate) text_outlines: bool,
    /// Index into [`PAPERS`], for an SVG or a PNG. One the format doesn't have is white there.
    pub(crate) paper: usize,
    /// Index into [`COLOURS`], for a PNG on white paper.
    pub(crate) colour: usize,
    /// The version stamp, when chosen; none uses the format's default.
    pub(crate) stamp: Option<bool>,
    /// Explicit SVG or PNG selection, or the sheet shown when absent.
    selected: Option<HashSet<u64>>,
}

impl ExportForm {
    /// The `format` chosen, as the command names it.
    fn format_id(&self) -> &'static str {
        FORMATS[self.format.min(FORMATS.len() - 1)].1
    }

    /// Whether the export is stamped: the choice, or the format's default. Never for DXF.
    pub(crate) fn stamped(&self) -> bool {
        let format = self.format_id();
        format != "dxf" && self.stamp.unwrap_or(format == "pdf")
    }

    /// The paper `format` is written on, by its place in [`papers`].
    fn paper_at(&self, format: &str) -> usize {
        if self.paper < papers(format).len() { self.paper } else { 0 }
    }

    /// The paper `format` is written on: a PDF and a DXF have no other than white.
    fn paper(&self, format: &str) -> &'static str {
        papers(format).get(self.paper).map_or(PAPERS[0].1, |paper| paper.1)
    }

    /// The color choice `format` has here: a PNG's on white paper. One on blue or no paper is always in full color.
    fn colour(&self, format: &str) -> Option<&'static str> {
        (format == "png" && self.paper(format) == PAPERS[0].1).then(|| COLOURS[self.colour.min(COLOURS.len() - 1)].1)
    }

    /// Whether the file can show each kind of line in its color: on white paper, a PDF, an SVG and a PNG in full
    /// color, and a PNG on no paper. A blue paper has one ink, and a DXF colors its lines by layer.
    fn shows_line_colours(&self, format: &str) -> bool {
        match format {
            "png" => self.colour(format) == Some("rgb") || self.paper(format) == TRANSPARENT,
            _ => format != "dxf" && self.paper(format) == PAPERS[0].1,
        }
    }
}

/// The papers of [`PAPERS`] that `format` is written on. An SVG on white has nothing behind its lines anyway.
fn papers(format: &str) -> &'static [(&'static str, &'static str)] {
    match format {
        "png" => &PAPERS,
        "svg" => &PAPERS[..3],
        _ => &PAPERS[..1],
    }
}

fn tr(id: &'static str) -> &'static str {
    solidcraft_ui_text::tr_by_id(id)
}

/// The `drawing.export` parameters for `form` on the sheet `sheet`, without the path.
fn params(form: &ExportForm, sheet: Option<u64>) -> Value {
    let format = form.format_id();
    let mut params = match (format, form.all_sheets, sheet) {
        // A PDF naming no sheet holds every sheet, in the drawing's order.
        ("pdf", true, _) | (_, _, None) => json!({"format": format}),
        (_, _, Some(sheet)) => json!({"format": format, "sheet": ids::encode(sheet)}),
    };
    // Each default stays the command's own: only another choice is sent.
    let paper = form.paper(format);
    if paper == TRANSPARENT {
        params["colour"] = json!(paper);
    } else if paper != PAPERS[0].1 {
        params["paper"] = json!(paper);
    }
    if let Some(colour) = form.colour(format).filter(|colour| *colour != COLOURS[0].1) {
        params["colour"] = json!(colour);
    }
    if form.line_kinds && form.shows_line_colours(format) {
        params["lines"] = json!("kinds");
    }
    if format == "pdf" && form.text_outlines {
        params["text"] = json!("outlines");
    }
    // Leave the format's own default to the command unless the user chose one.
    if format != "dxf" && form.stamp.is_some() {
        params["stamp"] = json!(form.stamped());
    }
    params
}

/// `params` for `drawing.export` with the line colours you chose, when the file draws each kind of
/// line in its colour and you chose any: yours, and SolidCraft's for the rest. A black file has none.
pub(crate) fn add_line_colours(app: &SolveApp, params: &mut Value) {
    let chosen = crate::drawing_sheet_page::chosen_line_colours(&app.preferences);
    if params["lines"] == "kinds" && chosen != LineColours::default() {
        params["line_colours"] = json!(chosen);
    }
}

/// The name an export starts from. A saved design with one drawing gives its file's name, so a
/// design saved as a copy of another offers its own name, not the drawing name it was copied with.
/// Otherwise the drawing's name, or the design's when the drawing has none.
fn export_name(app: &SolveApp, drawing: Option<&solidcraft_engine::doc::drawing::Drawing>) -> String {
    let file = app.session.path.as_deref().and_then(|path| Path::new(path).file_stem()).map(|stem| stem.to_string_lossy().into_owned());
    match file.filter(|stem| !stem.is_empty() && app.session.doc.drawings.len() == 1) {
        Some(stem) => stem,
        None => drawing.map(|d| d.name.clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| app.session.doc.name.clone()),
    }
}

/// The choices the panel opens with: what was last exported in this session, on any sheet, or the
/// defaults. The sheets chosen for SVG or PNG belong to one drawing, so they start again.
pub(super) fn opening_form(app: &SolveApp) -> ExportForm {
    app.drawing_workspace.export_last.clone().map(|last| ExportForm { selected: None, ..last }).unwrap_or_default()
}

/// The file name offered: the design's ([`export_name`]), and the sheet's when only one sheet is written.
fn file_name(app: &SolveApp, form: &ExportForm, sheet: Option<u64>) -> String {
    let (_, _, extension) = FORMATS[form.format.min(FORMATS.len() - 1)];
    let drawing = app.session.drawing("drawing.inspect").ok();
    let name = export_name(app, drawing.map(|d| d.as_ref()));
    let one = !(form.format_id() == "pdf" && form.all_sheets);
    let sheet_name = drawing.zip(sheet).and_then(|(d, id)| d.sheets.iter().find(|s| s.id == id).map(|s| s.name.clone()));
    match sheet_name {
        Some(sheet) if one && drawing.is_some_and(|d| d.sheets.len() > 1) => {
            format!("{name} - {sheet}.{extension}")
        }
        _ => format!("{name}.{extension}"),
    }
}

/// How many different objects `objects` holds: the one counting rule for what lies outside a sheet.
/// A view listed twice (outside its drawing space, and its centre marks off the paper) is one object.
pub(crate) fn distinct<T: std::hash::Hash + Eq>(objects: impl Iterator<Item = T>) -> usize {
    objects.collect::<std::collections::HashSet<_>>().len()
}

/// How many objects `outside` names, each once ([`distinct`]): the `outside_sheet` of a
/// `drawing.export` or `drawing.print` reply. None for a reply without the list, as another export's.
pub(crate) fn outside_count(outside: &Value) -> usize {
    distinct(outside.as_array().into_iter().flatten().map(|finding| finding["object"].to_string()))
}

/// The status once an export is written to `path`, with `reply` what the command answered: where it
/// is, and how many objects lie outside the sheet when any do. The file is written either way.
pub(crate) fn saved_status(path: &str, reply: &Value) -> String {
    match outside_count(&reply["outside_sheet"]) {
        0 => tr!("ui.saved_to", path = path),
        1 => tr!("ui.drawing_export.saved_outside_one", path = path),
        count => tr!("ui.drawing_export.saved_outside_other", path = path, count = &count.to_string()),
    }
}

/// Ask where to write it, then write it in the background.
pub(crate) fn export(app: &mut SolveApp, form: ExportForm) {
    let sheet = active_sheet(app);
    let (_, _, extension) = FORMATS[form.format.min(FORMATS.len() - 1)];
    let name = file_name(app, &form, sheet);
    let mut params = params(&form, sheet);
    add_line_colours(app, &mut params);
    app.pick_save(&name, &[extension], move |app, path| {
        let Some(path) = path else { return };
        let mut request = crate::file_load::Request::new(&path, crate::file_load::Kind::ExportSheet);
        request.options = params.as_object().cloned().unwrap_or_default();
        request.options.insert("path".into(), json!(path));
        if let Err(error) = crate::file_load::begin_request(app, request) {
            app.set_status(error, true);
        }
    });
}

/// A readable, bounded part of a filename. The sheet number makes the names distinct even when
/// two names become the same on a case-insensitive filesystem or after replacing characters.
fn batch_name_part(name: &str) -> String {
    let mut part = String::new();
    for ch in name.chars() {
        let ch = if ch.is_control() || "<>:\"/\\|?*".contains(ch) { '_' } else { ch };
        if part.len() + ch.len_utf8() > 72 {
            break;
        }
        part.push(ch);
    }
    part.trim_matches(|ch: char| ch == '.' || ch.is_whitespace()).to_owned()
}

fn batch_file_name(drawing: &str, sheet: &str, number: usize, extension: &str) -> String {
    let mut name = format!("{number:02}");
    for part in [batch_name_part(drawing), batch_name_part(sheet)] {
        if !part.is_empty() {
            name.push_str(" - ");
            name.push_str(&part);
        }
    }
    name.push('.');
    name.push_str(extension);
    name
}

/// The selected sheets, one file each, with `lines` the line choices one file's export would take (`lines` and
/// `line_colours`, from [`params`] and [`add_line_colours`]).
fn export_selected(
    app: &mut SolveApp,
    selected: &HashSet<u64>,
    format: &'static str,
    extension: &'static str,
    stamp: Option<bool>,
    lines: serde_json::Map<String, Value>,
) {
    let Ok(drawing) = app.session.drawing("drawing.export") else {
        return;
    };
    let (drawing_id, session) = (drawing.id, app.session.uid);
    let name = &export_name(app, Some(drawing.as_ref()));
    let files: Vec<_> = drawing
        .sheets
        .iter()
        .enumerate()
        .filter(|(_, sheet)| selected.contains(&sheet.id))
        .map(|(index, sheet)| (sheet.id, batch_file_name(name, &sheet.name, index + 1, extension)))
        .collect();
    if files.is_empty() {
        return;
    }
    app.pick_folder("", move |app, folder| {
        let Some(folder) = folder else { return };
        if app.session.uid != session || !app.session.drawing("drawing.export").is_ok_and(|drawing| drawing.id == drawing_id) {
            app.set_status(tr!("drawing_export.batch_changed"), true);
            return;
        }
        let files = files.into_iter().map(|(id, name)| (id, Path::new(&folder).join(name).to_string_lossy().into_owned())).collect();
        let request = crate::file_load::Request::sheet_batch(&folder, drawing_id, format, files, stamp, lines);
        if let Err(error) = crate::file_load::begin_request(app, request) {
            app.set_status(error, true);
        } else if app.drawing_workspace.options == Some(super::Tool::Export) {
            super::close_panel(app);
        }
    });
}

/// A row of two choices side by side; `on` is the second one. Each half's handle is
/// `drawing:export:{key}:{half}`, with `halves` (words, half). Where the words don't fit, the kit
/// draws a dropdown of the same two.
fn switch(ui: &mut egui::Ui, label: &str, key: &str, on: &mut bool, halves: [(&str, &str); 2]) {
    let mut chosen = usize::from(*on);
    let targets = halves.map(|(_, half)| format!("drawing:export:{key}:{half}"));
    let targets = targets.each_ref().map(String::as_str);
    ui_kit::row(ui, label, |ui| {
        ui_kit::segmented(ui, &mut chosen, &halves.map(|(words, _)| words), ui_kit::Segments { targets: &targets, ..Default::default() })
    });
    *on = chosen == 1;
}

/// This sheet or chosen ones, for a format with one file a sheet, and the list to choose them from.
fn sheet_choices(app: &SolveApp, ui: &mut egui::Ui, form: &mut ExportForm) {
    let mut several = form.selected.is_some();
    let halves = [(tr!("ui.drawing_export.this_sheet"), "this"), (tr!("ui.drawing_export.selected_sheets"), "selected")];
    switch(ui, tr!("ui.drawing_export.sheets"), "sheets", &mut several, halves);
    if !several {
        form.selected = None;
        return;
    }
    let Ok(drawing) = app.session.drawing("drawing.inspect") else {
        return;
    };
    let selected = form.selected.get_or_insert_with(|| active_sheet(app).into_iter().collect());
    // Only the checkboxes scroll, so the footer stays within view on a long drawing.
    let tokens = Tokens::get();
    let font = egui::FontId::proportional(tokens.font_label);
    let row_height = ui.spacing().interact_size.y.max(tokens.space_14).max(ui.fonts_mut(|fonts| fonts.row_height(&font)));
    egui::ScrollArea::vertical().id_salt("drawing:export:sheet-list").max_height(5.0 * tokens.space_24).show_rows(
        ui,
        row_height,
        drawing.sheets.len(),
        |ui, rows| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            for index in rows {
                let sheet = &drawing.sheets[index];
                let label = format!("{:02} - {}", index + 1, sheet.name);
                let mut checked = selected.contains(&sheet.id);
                let available = ui.available_width();
                let response = ui.push_id(sheet.id, |ui| ui_kit::checkbox(ui, &label, &mut checked)).inner;
                if ui.is_rect_visible(response.rect) {
                    crate::scenario::publish_handle(&format!("drawing:export:sheet:{}", ids::encode(sheet.id)), response.rect.center());
                }
                if response.changed() {
                    if checked {
                        selected.insert(sheet.id);
                    } else {
                        selected.remove(&sheet.id);
                    }
                }
                if response.rect.width() >= available {
                    response.backing_on_hover_text(label);
                }
            }
        },
    );
    let note = "ui.drawing_export.selected_note";
    ui_kit::text(ui, tr!("ui.drawing_export.selected_note"), ui_kit::Text::Note(note));
}

/// Whether `form` offers a file for each of several sheets: an SVG or a PNG of a drawing with more
/// than one, where a folder can be chosen.
fn offers_selected(app: &SolveApp, form: &ExportForm) -> bool {
    let sheets = app.session.drawing("drawing.inspect").map_or(0, |d| d.sheets.len());
    let has_folder = !cfg!(target_arch = "wasm32") && app.services.pick_folder.is_some();
    has_folder && sheets > 1 && matches!(form.format_id(), "svg" | "png")
}

/// Whether there is a sheet to export: with sheets to choose, at least one of them chosen.
fn can_export(app: &SolveApp, form: &ExportForm) -> bool {
    let Some(selected) = form.selected.as_ref().filter(|_| offers_selected(app, form)) else {
        return true;
    };
    app.session.drawing("drawing.inspect").is_ok_and(|drawing| drawing.sheets.iter().any(|sheet| selected.contains(&sheet.id)))
}

/// The panel's Cancel, Print and Export, kept in view beside its rows. The button pressed (Print is
/// [`Action::Apply`], Export [`Action::Ok`]), and the height they take under the rows.
pub(super) fn buttons(app: &SolveApp, ui: &mut egui::Ui) -> (Option<Action>, f32) {
    // As the rows were last left; before the first frame, as they will open.
    let form = app.drawing_workspace.export.clone().unwrap_or_else(|| opening_form(app));
    let export = if can_export(app, &form) { Button::Primary } else { Button::Enabled(false) };
    // Print makes a PDF, whatever the file chosen here.
    let print = Button::Enabled(form.format_id() == "pdf");
    let row = [
        (tr!("ui.drawing_export.export"), "go", export, Action::Ok),
        (tr!("ui.drawing_print.menu"), "print", print, Action::Apply),
        (tr!("ui.cancel"), "cancel", Button::Normal, Action::Cancel),
    ];
    let gap = Tokens::get().space_4;
    let width: f32 = row.iter().map(|(words, ..)| ui_kit::ContentWidth::button(ui, words) + gap).sum::<f32>() - gap;
    let one_row = width <= ui.available_width() - 2.0 * Tokens::get().space_12;
    let draw = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::splat(gap);
        let mut pressed = None;
        for (words, handle, look, action) in row {
            let button = ui_kit::button(ui, words, look);
            crate::scenario::publish_target(&format!("drawing:export:{handle}"), button.rect);
            if button.clicked() {
                pressed = Some(action);
            }
            if action == Action::Apply {
                button.backing_on_disabled_hover_text(tr!("ui.drawing_export.print_pdf_only"));
            }
        }
        pressed
    };
    super::panels::pinned(ui, "drawing_export_buttons", if one_row { 1 } else { row.len() }, |ui| {
        super::inset(ui, |ui| {
            // One under the other where the words are too long for one row.
            if one_row {
                let layout = egui::Layout::right_to_left(egui::Align::Center);
                ui.horizontal(|ui| ui.with_layout(layout, draw).inner).inner
            } else {
                ui.with_layout(egui::Layout::top_down(egui::Align::Max), draw).inner
            }
        })
    })
}

/// The `drawing.print` parameters for `form`, a PDF's, on the sheet `sheet`: its sheets, text, lines
/// and stamp, as the export of the same choices takes them.
fn print_options(app: &SolveApp, form: &ExportForm, sheet: Option<u64>) -> serde_json::Map<String, Value> {
    let mut params = params(form, sheet);
    add_line_colours(app, &mut params);
    let mut options = params.as_object().cloned().unwrap_or_default();
    options.remove("format");
    options
}

/// The panel's rows. `pressed`: its button pressed this frame ([`buttons`]). True when it closes.
pub(super) fn panel(app: &mut SolveApp, ui: &mut egui::Ui, pressed: Option<Action>) -> bool {
    let mut form = app.drawing_workspace.export.take().unwrap_or_else(|| opening_form(app));
    super::inset(ui, |ui| rows(app, ui, &mut form));
    let closes = match pressed {
        Some(Action::Ok) => {
            app.drawing_workspace.export_last = Some(form.clone());
            !start_export(app, &form)
        }
        Some(Action::Apply) => {
            app.drawing_workspace.export_last = Some(form.clone());
            let options = print_options(app, &form, active_sheet(app));
            super::print::start(app, options);
            true
        }
        Some(Action::Cancel) => true,
        Some(Action::None) | None => false,
    };
    if !closes {
        app.drawing_workspace.export = Some(form);
    }
    closes
}

/// Starts the export `form` describes. Whether the panel stays open: it does while the folder for
/// the selected sheets is chosen, so Cancel there returns to the choice.
fn start_export(app: &mut SolveApp, form: &ExportForm) -> bool {
    let Some(selected) = form.selected.as_ref().filter(|_| offers_selected(app, form)) else {
        export(app, form.clone());
        return false;
    };
    let (_, format, extension) = FORMATS[form.format.min(FORMATS.len() - 1)];
    // The same line choices as one file: the rule is `params` and `add_line_colours`, not a copy.
    let mut one = params(form, None);
    add_line_colours(app, &mut one);
    let lines = one
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, _)| matches!(key.as_str(), "lines" | "line_colours" | "paper" | "colour"))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    export_selected(app, selected, format, extension, form.stamp, lines);
    true
}

fn rows(app: &SolveApp, ui: &mut egui::Ui, form: &mut ExportForm) {
    let labels = FORMATS.map(|(label, _, _)| tr(label));
    let r = ui_kit::choice_row(ui, tr!("ui.drawing_export.format"), "drawing:export:format", &mut form.format, &labels);
    crate::scenario::publish_handle("drawing:export:format", r.rect.center());
    let format = form.format_id();
    if format == "pdf" {
        let halves = [(tr!("ui.drawing_export.this_sheet"), "this"), (tr!("ui.drawing_export.all_sheets"), "all")];
        switch(ui, tr!("ui.drawing_export.sheets"), "sheets", &mut form.all_sheets, halves);
        let halves = [(tr!("ui.drawing_export.text_real"), "real"), (tr!("ui.drawing_export.text_outlines"), "outlines")];
        switch(ui, tr!("ui.drawing_export.text"), "text", &mut form.text_outlines, halves);
    } else if offers_selected(app, form) {
        sheet_choices(app, ui, form);
    } else {
        let note = if format == "dxf" { "ui.drawing_export.dxf_note" } else { "ui.drawing_export.one_sheet" };
        ui_kit::text(ui, tr(note), ui_kit::Text::Note(note));
    }
    let papers = papers(format);
    if papers.len() > 1 {
        let options: Vec<&str> = papers.iter().map(|paper| tr(paper.0)).collect();
        let mut paper = form.paper_at(format);
        let r = ui_kit::choice_row(ui, tr!("ui.drawing_panel.paper"), "drawing:export:paper", &mut paper, &options);
        // Unchanged, a PNG keeps its own while another format is looked at.
        if paper != form.paper_at(format) {
            form.paper = paper;
        }
        crate::scenario::publish_handle("drawing:export:paper", r.rect.center());
    }
    if form.colour(format).is_some() {
        let options = COLOURS.map(|(label, _)| tr(label));
        let r = ui_kit::choice_row(ui, tr!("ui.drawing_export.colour"), "drawing:export:colour", &mut form.colour, &options);
        crate::scenario::publish_handle("drawing:export:colour", r.rect.center());
    }
    if form.shows_line_colours(format) {
        let label = tr!("ui.drawing_export.lines");
        let halves = [(tr!("ui.drawing_export.lines_black"), "black"), (tr!("ui.drawing_export.lines_kinds"), "kinds")];
        switch(ui, label, "lines", &mut form.line_kinds, halves);
        super::drawing_settings::help(ui, label, "ui.drawing_export.lines_note");
    }
    if format != "dxf" {
        let label = tr!("ui.drawing_export.stamp");
        let mut stamped = form.stamped();
        let halves = [(tr!("ui.drawing_export.stamp_off"), "off"), (tr!("ui.drawing_export.stamp_on"), "on")];
        switch(ui, label, "stamp", &mut stamped, halves);
        // Unchanged, each format keeps its own default.
        if stamped != form.stamped() {
            form.stamp = Some(stamped);
        }
        super::drawing_settings::help(ui, label, "ui.drawing_export.stamp_note");
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::scenario::Harness;

    /// Puts a table of each of `kinds` off the paper of the sheet shown: how many objects
    /// `drawing.check` then lists as outside their sheet, each once.
    pub(crate) fn tables_put_off_the_paper(app: &mut SolveApp, kinds: &[&str]) -> usize {
        let sheet = app.session.drawing("test").unwrap().sheets[0].id;
        for kind in kinds {
            app.run("drawing.table.add", json!({"sheet": ids::encode(sheet), "kind": kind, "set": {"place": {"at": [-500, 100]}}})).unwrap();
        }
        let checked = app.run("drawing.check", json!({})).unwrap();
        let outside = checked["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "outside_sheet");
        let objects: std::collections::HashSet<String> = outside.map(|f| f["object"].to_string()).collect();
        assert_eq!(objects.len(), kinds.len(), "{checked}");
        objects.len()
    }

    /// Picks `option` in the row of two choices `row`: beside the other one, or in the dropdown the kit
    /// draws where their words don't fit.
    fn choose_half(h: &mut Harness, row: &str, option: &str) {
        let half = format!("dialog:{row}:{option}");
        if crate::scenario::handle_at(&half).is_none() {
            h.step(&json!({"click": {"handle": format!("dialog:{row}")}})).unwrap();
            h.frames(2);
        }
        h.step(&json!({"click": {"handle": half}})).unwrap();
        h.frames(4);
    }

    /// Opens the Export window from the ribbon.
    #[cfg(not(target_arch = "wasm32"))]
    fn open_export(h: &mut Harness) {
        h.step(&json!({"click": {"handle": "button:drawing.export"}})).unwrap();
        h.frames(4);
    }

    fn wait_for_export(h: &mut Harness) {
        let began = std::time::Instant::now();
        loop {
            h.frames(1);
            if h.app.file_load.idle() && !h.app.file_picker_busy() {
                break;
            }
            assert!(began.elapsed().as_secs() < 30, "export did not finish");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn file_and_start_page_export_the_open_drawing() {
        let mut h = Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length":40,"width":20,"height":3})).unwrap();
        super::super::enter(&mut h.app, true).unwrap();
        h.frames(4);
        h.app.run("drawing.create", json!({})).unwrap();
        h.frames(4);

        for (from_start, format, extension) in [(false, 0, "pdf"), (true, 1, "svg")] {
            if from_start {
                h.app.home.show(0);
            } else {
                h.step(&json!({"click":{"handle":"appbar:file"}})).unwrap();
            }
            h.frames(3);
            let handle = if from_start {
                h.step(&json!({"click":{"handle":"home:export"}})).unwrap();
                h.frames(3);
                assert!(crate::scenario::rect_of("home:export:json").is_some());
                "home:export:drawing"
            } else {
                assert!(h.widget("Export").is_some());
                "menu:Export Drawing…"
            };
            h.step(&json!({"click":{"handle":handle}})).unwrap();
            h.frames(3);
            assert!(!h.app.home.open);
            assert_eq!(h.app.drawing_workspace.options, Some(super::super::Tool::Export));
            h.app.drawing_workspace.export = Some(ExportForm { format, ..Default::default() });
            h.frames(2);
            let path = h.dir.join(format!("sheet.{extension}"));
            let chosen = path.to_string_lossy().into_owned();
            h.app.services.pick_save = Some(Box::new(move |name, extensions| {
                assert!(name.ends_with(extension), "{name}");
                assert_eq!(extensions, &[extension]);
                Box::pin(std::future::ready(Some(chosen.clone())))
            }));
            h.step(&json!({"click":{"handle":"drawing:export:go"}})).unwrap();
            wait_for_export(&mut h);
            let bytes = std::fs::read(path).unwrap();
            if from_start {
                assert!(String::from_utf8_lossy(&bytes).contains("<svg"));
            } else {
                assert!(bytes.starts_with(b"%PDF-"));
            }
        }

        h.step(&json!({"click":{"handle":"appbar:file"}})).unwrap();
        h.step(&json!({"click":{"handle":"menu:Export"}})).unwrap();
        h.step(&json!({"click":{"handle":"menu:CAD & 2D"}})).unwrap();
        h.step(&json!({"click":{"handle":"menu:Current View as DXF…"}})).unwrap();
        assert_eq!(h.app.drawing_workspace.options, Some(super::super::Tool::Export));
        assert_eq!(params(h.app.drawing_workspace.export.as_ref().unwrap(), active_sheet(&h.app))["format"], "dxf");
    }

    /// Drawing Review › Output › Export opens its panel; PDF is the first format, and with All
    /// sheets the file is one PDF page per sheet. The file name offered is the drawing's.
    #[test]
    fn the_ribbons_export_writes_a_pdf_of_every_sheet() {
        let mut h = Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length":40,"width":20,"height":3})).unwrap();
        super::super::enter(&mut h.app, true).unwrap();
        h.frames(4);
        h.app.run("drawing.create", json!({})).unwrap();
        h.app.run("drawing.sheet.add", json!({})).unwrap();
        h.frames(4);
        h.app.ui.tab = "DRAWING REVIEW".into();
        h.frames(4);
        h.step(&json!({"click":{"handle":"button:drawing.export"}})).unwrap();
        h.frames(4);
        assert_eq!(h.app.drawing_workspace.options, Some(super::super::Tool::Export));
        h.app.drawing_workspace.export = Some(ExportForm { format: 0, all_sheets: true, ..Default::default() });
        h.frames(2);
        let dir = h.dir.clone();
        h.app.services.pick_save = Some(Box::new(move |name, extensions| {
            assert!(name.ends_with(".pdf"), "{name}");
            assert_eq!(extensions, &["pdf"]);
            Box::pin(std::future::ready(Some(dir.join("drawing.pdf").to_string_lossy().into_owned())))
        }));
        h.step(&json!({"click":{"handle":"drawing:export:go"}})).unwrap();
        wait_for_export(&mut h);
        let bytes = std::fs::read(h.dir.join("drawing.pdf")).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"%PDF-") && text.contains("/Count 2"), "two pages");
        assert!(h.app.drawing_workspace.options.is_none(), "the panel closes");
        let path = h.dir.join("drawing.pdf").to_string_lossy().into_owned();
        let said = h.app.status.as_ref().map(|s| s.0.clone()).unwrap_or_default();
        assert_eq!(said, tr!("ui.saved_to", path = &path), "nothing off the sheet: the status as it was");
    }

    /// A design saved as a copy of another keeps the drawing name it was copied with: the export
    /// offers the design's own file name. The next export opens with the choices of the last.
    #[test]
    fn export_offers_the_designs_file_name_and_remembers_the_last_choices() {
        let mut h = Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length":40,"width":20,"height":3})).unwrap();
        super::super::enter(&mut h.app, true).unwrap();
        h.frames(4);
        h.app.run("drawing.create", json!({})).unwrap();
        h.app.run("drawing.sheet.add", json!({})).unwrap();
        h.app.run("drawing.set", json!({"name": "Bracket-0001"})).unwrap();
        h.app.session.path = Some(h.dir.join("Bracket-0002.sc").to_string_lossy().into_owned());
        h.frames(4);
        h.app.ui.tab = "DRAWING REVIEW".into();
        h.frames(4);
        h.step(&json!({"click":{"handle":"button:drawing.export"}})).unwrap();
        h.frames(4);
        assert_eq!(h.app.drawing_workspace.export.clone().unwrap_or_default(), ExportForm::default(), "the first export opens with the defaults");
        h.app.drawing_workspace.export = Some(ExportForm { all_sheets: true, stamp: Some(false), ..Default::default() });
        h.frames(2);
        let offered = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let (seen, dir) = (offered.clone(), h.dir.clone());
        h.app.services.pick_save = Some(Box::new(move |name, _| {
            *seen.lock().unwrap() = name.to_string();
            Box::pin(std::future::ready(Some(dir.join("out.pdf").to_string_lossy().into_owned())))
        }));
        h.step(&json!({"click":{"handle":"drawing:export:go"}})).unwrap();
        wait_for_export(&mut h);
        assert_eq!(*offered.lock().unwrap(), "Bracket-0002.pdf", "the file's name, not the drawing's");

        h.step(&json!({"click":{"handle":"button:drawing.export"}})).unwrap();
        h.frames(4);
        let form = h.app.drawing_workspace.export.clone().unwrap();
        assert!(form.all_sheets && !form.stamped(), "opens with every sheet and no stamp, as last time: {form:?}");

        // An unsaved design, or one holding more than one drawing, offers the drawing's name.
        h.app.session.path = None;
        assert_eq!(file_name(&h.app, &form, active_sheet(&h.app)), "Bracket-0001.pdf");
    }

    /// With two tables off the paper the file is still written, and the status line says how many
    /// objects lie outside the sheet.
    #[test]
    fn an_export_says_how_many_objects_lie_outside_the_sheet() {
        let mut h = Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length":40,"width":20,"height":3})).unwrap();
        super::super::enter(&mut h.app, true).unwrap();
        h.frames(4);
        h.app.run("drawing.create", json!({})).unwrap();
        h.frames(4);
        let count = tables_put_off_the_paper(&mut h.app, &["parts_list", "revision"]);
        h.app.ui.tab = "DRAWING REVIEW".into();
        h.frames(4);
        h.step(&json!({"click":{"handle":"button:drawing.export"}})).unwrap();
        h.frames(4);
        let path = h.dir.join("outside.pdf").to_string_lossy().into_owned();
        let chosen = path.clone();
        h.app.services.pick_save = Some(Box::new(move |_, _| Box::pin(std::future::ready(Some(chosen.clone())))));
        h.step(&json!({"click":{"handle":"drawing:export:go"}})).unwrap();
        wait_for_export(&mut h);
        assert!(std::fs::read(&path).unwrap().starts_with(b"%PDF-"), "the file is still written");
        let key = if count == 1 { "ui.drawing_export.saved_outside_one" } else { "ui.drawing_export.saved_outside_other" };
        let said = h.app.status.as_ref().map(|s| s.0.clone()).unwrap_or_default();
        assert_eq!(said, solidcraft_ui_text::format(key, &[("path", &path), ("count", &count.to_string())]));
        assert!(said.contains(&path) && said.contains(&count.to_string()), "{said}");
    }

    /// An object listed twice is counted once, and a reply without the list counts none.
    #[test]
    fn objects_outside_the_sheet_are_counted_once_each() {
        let view = json!({"kind": "outside_sheet", "sheet": "s", "object": {"kind": "view", "id": "a"}, "why": "outside its drawing space"});
        let marks = json!({"kind": "outside_sheet", "sheet": "s", "object": {"kind": "view", "id": "a"}, "why": "its centre marks"});
        let dimension = json!({"kind": "outside_sheet", "sheet": "s", "object": {"kind": "dimension", "id": "b"}, "why": "off the paper"});
        let reply = json!({"path": "sheet.pdf", "outside_sheet": [view, marks, dimension]});
        assert_eq!(outside_count(&reply["outside_sheet"]), 2);
        assert_eq!(outside_count(&json!({"path": "view.dxf"})["outside_sheet"]), 0, "a reply without the list");
        assert_eq!(outside_count(&json!([])), 0);
    }

    /// The line colours you chose (Preferences › Design › Drawings) go to an export by kind of line,
    /// only the kinds you chose; none chosen, or a black file, leaves the parameters as they were (#18991).
    #[test]
    fn your_line_colours_go_into_the_export() {
        let mut h = Harness::new();
        let mut p = params(&ExportForm { format: 1, line_kinds: true, ..Default::default() }, Some(7));
        let before = p.clone();
        add_line_colours(&h.app, &mut p);
        assert_eq!(p, before, "none chosen");
        h.call("ui.prefs", json!({"drawing_dimension_text_colour": [0x12, 0x34, 0x56]}));
        let mut black = params(&ExportForm { format: 1, ..Default::default() }, Some(7));
        let unchanged = black.clone();
        add_line_colours(&h.app, &mut black);
        assert_eq!(black, unchanged, "a black file takes no colours");
        add_line_colours(&h.app, &mut p);
        assert_eq!(p["line_colours"], json!({"text": [0x12, 0x34, 0x56]}));
        let bad = h.call("ui.prefs", json!({"drawing_hidden_line_colour": [256, 0, 0]}));
        assert!(bad["error"].as_str().is_some_and(|e| e.contains("drawing_hidden_line_colour")), "{bad}");
    }

    /// The parameters each choice gives `drawing.export`.
    #[test]
    fn each_choice_names_its_sheets_and_format() {
        let sheet = Some(7);
        let id = ids::encode(7);
        assert_eq!(params(&ExportForm { all_sheets: true, ..Default::default() }, sheet), json!({"format": "pdf"}));
        assert_eq!(params(&ExportForm::default(), sheet), json!({"format": "pdf", "sheet": id}));
        assert_eq!(
            params(&ExportForm { format: 1, all_sheets: true, ..Default::default() }, sheet),
            json!({"format": "svg", "sheet": id}),
            "svg is one sheet"
        );
        assert_eq!(params(&ExportForm { format: 2, ..Default::default() }, sheet), json!({"format": "png", "sheet": id}));
        assert_eq!(
            params(&ExportForm { format: 3, all_sheets: true, ..Default::default() }, sheet),
            json!({"format": "dxf", "sheet": id}),
            "dxf is one sheet"
        );
        let outlines = ExportForm { all_sheets: true, text_outlines: true, ..Default::default() };
        assert_eq!(params(&outlines, sheet), json!({"format": "pdf", "text": "outlines"}), "the old outline text, asked for");
        assert_eq!(params(&ExportForm { format: 1, ..outlines }, sheet), json!({"format": "svg", "sheet": id}), "text is for pdf");
        // Lines by kind for the files that show the lines' colours; the PNG and DXF pass it over.
        // Not chosen, the command's own default draws every line black.
        let kinds = |format| params(&ExportForm { format, all_sheets: true, line_kinds: true, ..Default::default() }, sheet);
        assert_eq!(kinds(0), json!({"format": "pdf", "lines": "kinds"}));
        assert_eq!(kinds(1), json!({"format": "svg", "sheet": id, "lines": "kinds"}));
        assert_eq!((kinds(2), kinds(3)), (json!({"format": "png", "sheet": id}), json!({"format": "dxf", "sheet": id})));
        // Preserve the main panel's provenance defaults and explicit choices.
        assert!(ExportForm::default().stamped());
        assert!(!ExportForm { format: 1, ..Default::default() }.stamped());
        assert!(!ExportForm { format: 3, stamp: Some(true), ..Default::default() }.stamped());
        assert_eq!(params(&ExportForm { stamp: Some(false), ..Default::default() }, sheet), json!({"format": "pdf", "sheet": id, "stamp": false}));
        assert_eq!(
            params(&ExportForm { format: 1, stamp: Some(true), ..Default::default() }, sheet),
            json!({"format": "svg", "sheet": id, "stamp": true})
        );
        assert_eq!(params(&ExportForm { format: 3, stamp: Some(true), ..Default::default() }, sheet), json!({"format": "dxf", "sheet": id}));
    }

    /// The paper goes to an SVG and a PNG, the color to a PNG on white paper, and lines by kind only
    /// where the file shows them, so no choice the command refuses is ever sent (#38701).
    #[test]
    fn paper_and_color_go_only_to_the_files_that_take_them() {
        let sent = |format, paper, colour| {
            let mut sent = params(&ExportForm { format, paper, colour, line_kinds: true, ..Default::default() }, None);
            sent.as_object_mut().unwrap().remove("format");
            sent
        };
        for paper in 0..PAPERS.len() {
            for colour in 0..COLOURS.len() {
                assert_eq!(sent(0, paper, colour), json!({"lines": "kinds"}), "a PDF is on white paper");
                assert_eq!(sent(DXF_FORMAT, paper, colour), json!({}), "a DXF has neither");
            }
        }
        assert_eq!(sent(1, 0, 2), json!({"lines": "kinds"}), "an SVG has no color choice");
        assert_eq!(sent(1, 3, 0), json!({"lines": "kinds"}), "nor transparent paper: on white it has none already");
        assert_eq!(sent(1, 2, 0), json!({"paper": "prussian_blue"}), "blue paper has one ink");
        assert_eq!(sent(2, 0, 0), json!({}), "a gray PNG, as before");
        assert_eq!(sent(2, 0, 1), json!({"colour": "black_white"}), "its lines have no colors");
        assert_eq!(sent(2, 0, 2), json!({"colour": "rgb", "lines": "kinds"}));
        for colour in 0..COLOURS.len() {
            assert_eq!(sent(2, 3, colour), json!({"colour": "transparent", "lines": "kinds"}), "transparent paper is always in full color");
            assert_eq!(sent(2, 1, colour), json!({"paper": "blueprint"}), "so is blue paper, with one ink");
        }
    }

    /// The Export window's Paper and Color reach the files (#38701), and Line colors shows for full color only: a PNG
    /// of one sheet with transparent paper, then PNGs of the selected sheets on blueprint paper, where Color goes away.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_export_window_sets_a_pictures_paper_and_color() {
        // A PNG's bits a channel and its color type: 0 gray, 2 color, 6 color with transparency.
        let kind = |path: &Path| {
            let bytes = std::fs::read(path).unwrap();
            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
            (bytes[24], bytes[25])
        };
        let choose = |h: &mut Harness, row: &str, label: &str| {
            h.step(&json!({"click": {"handle": format!("drawing:export:{row}")}})).unwrap();
            h.step(&json!({"widget": label})).unwrap();
            h.frames(4);
        };
        let shown = |row: &str| ["", ":black"].iter().any(|half| crate::scenario::handle_at(&format!("drawing:export:{row}{half}")).is_some());
        let mut h = Harness::new();
        synthetic_drawing(&mut h, 2);
        h.app.session.execute("file.save_as", &json!({"path": h.dir.join("Synthetic.sc").to_string_lossy()})).unwrap();
        let one = h.dir.join("one.png");
        let chosen = one.to_string_lossy().into_owned();
        h.app.services.pick_save = Some(Box::new(move |_, _| Box::pin(std::future::ready(Some(chosen.clone())))));
        let output = h.dir.join("Selected pictures");
        std::fs::create_dir(&output).unwrap();
        let folder = output.clone();
        h.app.services.pick_folder = Some(Box::new(move |_| Box::pin(std::future::ready(Some(folder.to_string_lossy().into_owned())))));

        h.step(&json!({"click": {"handle": "button:drawing.export"}})).unwrap();
        h.frames(4);
        assert!(!shown("paper") && !shown("colour"), "a PDF is on white paper");
        choose(&mut h, "format", "PNG (picture)");
        assert!(shown("paper") && shown("colour") && !shown("lines"), "a gray picture's lines have no colors");
        choose(&mut h, "colour", "Black and white");
        assert!(!shown("lines"), "nor have a black and white one's");
        choose(&mut h, "colour", "Full color");
        assert!(shown("lines"), "a color picture's lines have");
        choose_half(&mut h, "Line colors", "Colored");
        choose(&mut h, "colour", "Grayscale");
        let form = h.app.drawing_workspace.export.clone().unwrap();
        assert!(!shown("lines") && params(&form, None) == json!({"format": "png"}), "colored lines have no effect in gray");
        // Transparent is a paper, a PNG's only.
        choose(&mut h, "paper", "Transparent");
        assert!(!shown("colour") && shown("lines"), "transparent paper is in full color");
        choose(&mut h, "format", "SVG (vector)");
        h.step(&json!({"click": {"handle": "drawing:export:paper"}})).unwrap();
        assert!(h.widget("Transparent").is_none() && h.widget("Blueprint").is_some(), "an SVG's papers are as they were");
        h.step(&json!({"widget": "White"})).unwrap();
        h.frames(4);
        choose(&mut h, "format", "PNG (picture)");
        assert!(!shown("colour"), "the PNG's paper is kept");
        h.step(&json!({"click": {"handle": "drawing:export:go"}})).unwrap();
        wait_for_export(&mut h);
        assert_eq!(kind(&one), (8, 6), "color with transparency");

        h.step(&json!({"click": {"handle": "button:drawing.export"}})).unwrap();
        h.frames(4);
        choose_half(&mut h, "Sheets", "Selected");
        choose(&mut h, "paper", "Blueprint");
        assert!(!shown("colour") && !shown("lines"), "blue paper is in full color, with one ink");
        h.step(&json!({"click": {"handle": "drawing:export:go"}})).unwrap();
        wait_for_export(&mut h);
        // The list starts with the sheet shown ticked: the last one added.
        let written = output.join(batch_file_name("Synthetic", "Sheet 2", 2, "png"));
        assert_eq!(kind(&written), (8, 2), "blueprint paper");
    }

    #[test]
    fn selected_sheet_names_are_distinct_safe_components() {
        assert_eq!(batch_file_name("../part", "A/B", 1, "svg"), "01 - _part - A_B.svg");
        assert_eq!(batch_file_name("part", "A\\B", 2, "svg"), "02 - part - A_B.svg");
        assert_eq!(batch_file_name(" ... ", ".", 3, "png"), "03.png");
        let bounded = batch_file_name(&"é".repeat(100), &"構".repeat(100), 10, "png");
        assert!(bounded.len() < 180 && bounded.ends_with(".png"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn synthetic_drawing(h: &mut Harness, count: usize) -> Vec<u64> {
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length":40,"width":20,"height":3})).unwrap();
        super::super::enter(&mut h.app, true).unwrap();
        h.frames(4);
        h.app.run("drawing.create", json!({"name": "Synthetic drawing"})).unwrap();
        for index in 1..count {
            let size = if index == 1 { "a4" } else { "a5" };
            h.app.run("drawing.sheet.add", json!({"name": format!("Sheet {}", index + 1), "size": {"standard": size}})).unwrap();
        }
        h.frames(4);
        let ids: Vec<_> = h.app.session.drawing("test").unwrap().sheets.iter().map(|sheet| sheet.id).collect();
        crate::drawing_sheet_page::select_sheet(&mut h.app, ids[0]);
        h.app.ui.tab = "DRAWING REVIEW".into();
        h.frames(4);
        ids
    }

    /// The Export window on SVG files of selected sheets, which it offers only where a folder can be chosen.
    #[cfg(not(target_arch = "wasm32"))]
    fn open_selected_svg(h: &mut Harness) {
        if h.app.services.pick_folder.is_none() {
            h.app.services.pick_folder = Some(Box::new(|_| Box::pin(std::future::ready(None))));
        }
        open_export(h);
        h.step(&json!({"click": {"handle": "drawing:export:format"}})).unwrap();
        h.step(&json!({"widget": "SVG (vector)"})).unwrap();
        h.frames(4);
        choose_half(h, "Sheets", "Selected");
    }

    /// The parameters of each `drawing.print` run from here on, and the PDFs handed to the viewer.
    #[cfg(not(target_arch = "wasm32"))]
    fn watch_prints(h: &mut Harness) -> std::sync::Arc<std::sync::Mutex<(Vec<Value>, Vec<Vec<u8>>)>> {
        let seen = std::sync::Arc::new(std::sync::Mutex::new((Vec::new(), Vec::new())));
        let (asked, opened) = (seen.clone(), seen.clone());
        h.app.session.set_command_check(Some(std::sync::Arc::new(move |id, params, _| {
            if id == "drawing.print" {
                asked.lock().unwrap().0.push(params.clone());
            }
            Ok(())
        })));
        h.app.services.open_path = Some(Box::new(move |path| {
            opened.lock().unwrap().1.push(std::fs::read(path).unwrap());
            let _ = std::fs::remove_file(path);
            let _ = std::fs::remove_dir(Path::new(path).parent().unwrap());
            Ok(())
        }));
        seen
    }

    /// Print in the Export window prints what is chosen there: the sheet shown, also when it is left
    /// out of printing, or every sheet that isn't; the text; the line colors, yours too; and the
    /// stamp. The window closes and remembers the choices, as after an export (#38701).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn print_in_the_export_window_prints_its_choices() {
        let mut h = Harness::new();
        let ids = synthetic_drawing(&mut h, 3);
        // The sheet shown is the last one added.
        let shown = ids[2];
        assert_eq!(active_sheet(&h.app), Some(shown));
        h.app.run("drawing.sheet.set", json!({"sheet": ids::encode(shown), "excluded": {"print": true}})).unwrap();
        h.call("ui.prefs", json!({"drawing_dimension_text_colour": [0x12, 0x34, 0x56]}));
        let seen = watch_prints(&mut h);
        let print = |h: &mut Harness| {
            h.step(&json!({"click": {"handle": "drawing:export:print"}})).unwrap();
            wait_for_export(h);
            let mut params = seen.lock().unwrap().0.last().cloned().unwrap();
            assert!(params.as_object_mut().unwrap().remove("path").is_some_and(|path| path.as_str().unwrap().ends_with(".pdf")));
            assert!(h.app.drawing_workspace.options.is_none(), "the window closes");
            let pdf = String::from_utf8_lossy(seen.lock().unwrap().1.last().unwrap()).into_owned();
            assert!(pdf.contains("/PrintScaling /None"), "at actual size");
            (params, pdf)
        };

        open_export(&mut h);
        let (params, pdf) = print(&mut h);
        assert_eq!(params, json!({"sheet": ids::encode(shown)}), "as it opens: the sheet shown, and the command's own defaults");
        assert!(pdf.contains("/Count 1") && pdf.contains("PROVENANCE"), "one page, stamped");

        open_export(&mut h);
        for (row, option) in [("Sheets", "All sheets"), ("Text", "Outlines"), ("Line colors", "Colored"), ("Version stamp", "Off")] {
            choose_half(&mut h, row, option);
        }
        let (params, pdf) = print(&mut h);
        let chosen = json!({"text": "outlines", "lines": "kinds", "line_colours": {"text": [0x12, 0x34, 0x56]}, "stamp": false});
        assert_eq!(params, chosen);
        assert!(pdf.contains("/Count 2"), "the two sheets not left out of printing");
        assert!(!pdf.contains("PROVENANCE") && !pdf.contains("/ToUnicode"), "no stamp, and no text but outlines");

        open_export(&mut h);
        let form = h.app.drawing_workspace.export.clone().unwrap();
        assert!(form.all_sheets && form.text_outlines && form.line_kinds && !form.stamped(), "opens with the last choices: {form:?}");
    }

    /// Print makes a PDF, so it is off with another format chosen, and pressing it does nothing.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn print_is_off_unless_the_format_is_pdf() {
        let mut h = Harness::new();
        synthetic_drawing(&mut h, 1);
        let seen = watch_prints(&mut h);
        open_export(&mut h);
        for (format, (_, name, _)) in FORMATS.into_iter().enumerate().skip(1) {
            h.app.drawing_workspace.export = Some(ExportForm { format, ..Default::default() });
            h.frames(4);
            h.step(&json!({"click": {"handle": "drawing:export:print"}})).unwrap();
            wait_for_export(&mut h);
            assert_eq!(h.app.drawing_workspace.options, Some(super::super::Tool::Export), "{name}: the window stays");
        }
        assert!(seen.lock().unwrap().0.is_empty(), "nothing is printed");
    }

    /// Cancel, Print and Export stay in view and apart in a small window with a long list of sheets,
    /// under the rows or over them as the person keeps dialog buttons, and one under the other where
    /// a narrow panel can't hold the German words in a row.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_export_windows_buttons_stay_in_view() {
        let mut h = Harness::new();
        synthetic_drawing(&mut h, 40);
        h.call("ui.resize", json!({"width": 960, "height": 600}));
        open_selected_svg(&mut h);
        let rect = |handle: &str| crate::scenario::rect_of(handle).unwrap_or_else(|| panic!("{handle}"));
        let buttons = || ["drawing:export:cancel", "drawing:export:print", "drawing:export:go"].map(rect);
        for (language, width, stacked) in [("en", 320.0, false), ("de", 240.0, true)] {
            h.app.preferences.language = language.into();
            crate::test_support::drawing_panel_width(&mut h, width);
            for place in ["bottom", "top"] {
                h.call("ui.prefs", json!({"dialog_buttons": place}));
                h.frames(8);
                let case = format!("{language}, {place}");
                let (body, shown) = (rect("drawing:panel:body"), buttons());
                for button in shown {
                    assert!(h.ctx.content_rect().contains_rect(button), "{case}: {button:?}");
                    assert!(body.x_range().contains(button.left()) && body.x_range().contains(button.right()), "{case}: {button:?} in {body:?}");
                    let clear = if place == "top" { button.bottom() <= body.top() } else { button.top() >= body.bottom() };
                    assert!(clear, "{case}: {button:?} is clear of the rows {body:?}");
                }
                assert!(!shown[0].intersects(shown[1]) && !shown[1].intersects(shown[2]), "{case}: {shown:?}");
                assert_eq!(shown[0].top() > shown[2].bottom(), stacked, "{case}: {shown:?}");
                if !stacked {
                    assert!(shown[0].right() < shown[1].left() && shown[1].right() < shown[2].left(), "{case}: Export last: {shown:?}");
                }
            }
        }
    }

    /// In a narrow German panel two choices too long to sit side by side are a dropdown. The row
    /// keeps its value when it turns into one and back, and the keyboard alone changes it.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_row_too_narrow_for_its_two_choices_keeps_its_value_and_its_keys() {
        let mut h = Harness::new();
        synthetic_drawing(&mut h, 2);
        open_selected_svg(&mut h);
        crate::test_support::drawing_panel_width(&mut h, 320.0);
        let selected = |h: &Harness| h.app.drawing_workspace.export.as_ref().unwrap().selected.is_some();
        assert!(
            selected(&h) && crate::scenario::handle_at("drawing:export:sheets:selected").is_some(),
            "side by side at the usual width, in English"
        );

        let _language = solidcraft_ui_text::scope("de");
        h.app.preferences.language = "de".into();
        crate::test_support::drawing_panel_width(&mut h, 240.0);
        assert!(crate::scenario::handle_at("drawing:export:sheets:selected").is_none(), "a dropdown in a narrow one");
        assert!(selected(&h), "the same choice");

        let row = format!("dialog:{}", tr!("ui.drawing_export.sheets"));
        // Tab until the widget drawn at `handle` has the keyboard. The sheet under the panel takes the keyboard too and
        // reaches behind every row, so only a widget of a row's height counts.
        let tab_to = |h: &mut Harness, handle: &str| {
            for _ in 0..200 {
                let focused = h.ctx.memory(|memory| memory.focused()).and_then(|id| h.ctx.read_response(id)).map(|response| response.rect);
                let at = crate::scenario::handle_at(handle).unwrap_or_else(|| panic!("{handle} isn't shown; the keyboard is at {focused:?}"));
                if focused.is_some_and(|rect| rect.contains(at) && rect.height() < 2.0 * Tokens::get().control_height) {
                    return;
                }
                h.step(&json!({"key": "Tab"})).unwrap();
                h.frames(1);
            }
            panic!("Tab never reaches {handle}");
        };
        tab_to(&mut h, &row);
        h.step(&json!({"key": "Enter"})).unwrap();
        h.frames(2);
        tab_to(&mut h, &format!("{row}:{}", tr!("ui.drawing_export.this_sheet")));
        h.step(&json!({"key": "Enter"})).unwrap();
        h.frames(4);
        assert!(!selected(&h), "chosen by keyboard");

        crate::test_support::drawing_panel_width(&mut h, 560.0);
        assert!(crate::scenario::handle_at("drawing:export:sheets:this").is_some(), "side by side again");
        assert!(!selected(&h), "still the same choice");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn selected_exports_keep_the_provenance_choice_through_the_folder_picker() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        for (format, extension) in [(1, "svg"), (2, "png")] {
            for stamp in [false, true] {
                let mut h = Harness::new();
                let ids = synthetic_drawing(&mut h, 3);
                let selected = HashSet::from([ids[1], ids[2]]);
                h.app.session.execute("file.save_as", &json!({"path": h.dir.join("Synthetic.sc").to_string_lossy()})).unwrap();
                let output = h.dir.join("Selected stamps");
                std::fs::create_dir(&output).unwrap();
                let folder = output.clone();
                let picks = Arc::new(AtomicUsize::new(0));
                let picked = picks.clone();
                h.app.services.pick_folder = Some(Box::new(move |_| {
                    let result = (picked.fetch_add(1, Ordering::SeqCst) != 0).then(|| folder.to_string_lossy().into_owned());
                    Box::pin(std::future::ready(result))
                }));
                let calls = Arc::new(AtomicUsize::new(0));
                let seen = calls.clone();
                // Lines by kind go to each SVG as to one file; a PNG passes them over.
                let lines = if extension == "svg" { json!("kinds") } else { Value::Null };
                h.app.session.set_command_check(Some(Arc::new(move |id, params, _| {
                    if id == "drawing.export" {
                        if params["stamp"] != json!(stamp) {
                            return Err("the selected-sheet batch lost its provenance choice".into());
                        }
                        if params["lines"] != lines {
                            return Err("the selected-sheet batch lost its line choice".into());
                        }
                        seen.fetch_add(1, Ordering::SeqCst);
                    }
                    Ok(())
                })));
                open_selected_svg(&mut h);
                let form = h.app.drawing_workspace.export.as_mut().unwrap();
                form.format = format;
                form.selected = Some(selected.clone());
                form.stamp = Some(stamp);
                form.line_kinds = true;
                h.frames(4);
                h.step(&json!({"click": {"handle": "drawing:export:go"}})).unwrap();
                wait_for_export(&mut h);
                let form = h.app.drawing_workspace.export.as_ref().unwrap();
                assert_eq!((form.stamp, form.selected.as_ref()), (Some(stamp), Some(&selected)), "Cancel keeps both choices");
                assert_eq!(calls.load(Ordering::SeqCst), 0);
                assert_eq!(std::fs::read_dir(&output).unwrap().count(), 0);

                h.step(&json!({"click": {"handle": "drawing:export:go"}})).unwrap();
                wait_for_export(&mut h);
                assert_eq!(picks.load(Ordering::SeqCst), 2);
                assert_eq!(calls.load(Ordering::SeqCst), 2, "each selected sheet receives the explicit choice");
                assert_eq!(std::fs::read_dir(&output).unwrap().count(), 2);
                for number in [2, 3] {
                    // Saved as Synthetic.sc with one drawing: the files take the design's name.
                    let path = output.join(batch_file_name("Synthetic", &format!("Sheet {number}"), number, extension));
                    let bytes = std::fs::read(path).unwrap();
                    if extension == "svg" {
                        assert_eq!(String::from_utf8(bytes).unwrap().contains("data-kind=\"provenance\""), stamp);
                    } else {
                        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
                    }
                }
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_export_panel_writes_only_the_checked_sheets_to_the_chosen_folder() {
        let mut h = Harness::new();
        let ids = synthetic_drawing(&mut h, 12);
        let sources = [ids[1], ids[2]];
        let expected = sources.map(|sheet| h.app.run("drawing.export", json!({"sheet": super::ids::encode(sheet)})).unwrap()["svg"].clone());
        let output = h.dir.join("Selected exports");
        std::fs::create_dir(&output).unwrap();
        let folder = output.clone();
        h.app.services.pick_folder = Some(Box::new(move |_| Box::pin(std::future::ready(Some(folder.to_string_lossy().into_owned())))));
        h.app.services.pick_save = Some(Box::new(|_, _| panic!("selected sheets should choose one folder")));
        h.app.ui.show_browser = true;
        h.call("ui.resize", json!({"width": 1024, "height": 640}));
        h.step(&json!({"click": {"handle": format!("drawing:sheets:sheet:{}", super::ids::encode(ids[0]))}})).unwrap();
        h.frames(4);
        assert_eq!(active_sheet(&h.app), Some(ids[0]));
        h.step(&json!({"click": {"handle": "tab:DRAWING REVIEW"}})).unwrap();
        open_selected_svg(&mut h);
        h.frames(12);
        assert_eq!(h.app.drawing_workspace.export.as_ref().unwrap().selected, Some(HashSet::from([ids[0]])));
        let check = |h: &mut Harness, id| {
            h.step(&json!({"click": {"handle": format!("drawing:export:sheet:{}", super::ids::encode(id))}})).unwrap();
            h.frames(4);
        };
        check(&mut h, ids[0]);
        assert_eq!(h.app.drawing_workspace.export.as_ref().unwrap().selected, Some(HashSet::new()));
        h.step(&json!({"click": {"handle": "drawing:export:go"}})).unwrap();
        assert_eq!(h.app.drawing_workspace.options, Some(super::super::Tool::Export), "an empty selection disables Export");
        check(&mut h, ids[1]);
        check(&mut h, ids[2]);
        assert_eq!(h.app.drawing_workspace.export.as_ref().unwrap().selected, Some(HashSet::from(sources)));
        let cancel = crate::scenario::handle_at("drawing:export:cancel").unwrap();
        let export = crate::scenario::handle_at("drawing:export:go").unwrap();
        assert!(h.ctx.content_rect().contains(cancel) && h.ctx.content_rect().contains(export));
        h.step(&json!({"click": {"handle": "drawing:export:go"}})).unwrap();
        wait_for_export(&mut h);
        assert_eq!(std::fs::read_dir(&output).unwrap().count(), 2);
        for (offset, expected) in expected.into_iter().enumerate() {
            let number = offset + 2;
            let path = output.join(format!("{number:02} - Synthetic drawing - Sheet {number}.svg"));
            assert_eq!(std::fs::read(path).unwrap(), expected.as_str().unwrap().as_bytes());
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn cancelling_the_folder_picker_writes_nothing() {
        let mut h = Harness::new();
        synthetic_drawing(&mut h, 2);
        h.app.services.pick_folder = Some(Box::new(|_| Box::pin(std::future::ready(None))));
        open_selected_svg(&mut h);
        h.step(&json!({"click": {"handle": "drawing:export:go"}})).unwrap();
        wait_for_export(&mut h);
        assert_eq!(h.app.drawing_workspace.options, Some(super::super::Tool::Export));
        assert!(h.app.drawing_workspace.export.as_ref().unwrap().selected.as_ref().is_some_and(|sheets| sheets.len() == 1));
        assert!(std::fs::read_dir(&h.dir).unwrap().all(|entry| { entry.unwrap().path().extension().is_none_or(|ext| ext != "svg") }));
    }
}
