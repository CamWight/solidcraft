//! The Title Block window (#19010, #19012): a picture of the sheet's title block, where a click on a
//! text cell selects it, and below it the selected cell's text, where its value comes from and what
//! clearing it brings back. A cell that reads one drawing property alone edits that property, which
//! every sheet of the drawing shows; any other cell edits the text typed over it.
//! A double-click on the block where no text can be typed in place (the projection symbol, a logo,
//! a value on several lines, the lines between cells) opens it, and so does the block's row in the
//! Drawing Browser. A single-line text cell is still typed over where it is
//! ([`super::edit_title_cell`]), by the same rule ([`typed_over`]).
//!
//! OK and Apply run `drawing.properties.set` and `drawing.sheet.set` for the fields edited, in one
//! undo step; Cancel, the close button and Esc change nothing. The cells' values are read when the
//! window opens, after Apply and when the drawing changes under it (an undo): reading them can weigh
//! the model (a cell that shows its mass). A field not edited then shows the drawing as it now is.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use solidcraft_engine::doc::Document;
use solidcraft_engine::doc::drawing::Drawing;
use solidcraft_engine::doc::ids::encode;
use solidcraft_engine::doc::metadata::{Owner, keys};
use solidcraft_engine::geom::cell::{Content, Part, Source};
use solidcraft_engine::geom::title_block::{CellKind, TitleBlock};
use solidcraft_kernel::api::record::Vec2;
use solidcraft_ui_text::Msg;

use crate::{SolveApp, ui_kit};

/// A text cell as the window edits it.
struct Cell {
    name: String,
    /// What the block calls it (its label, else its name), as the in-place box is headed.
    label: String,
    /// The value it reads with no text typed over it: its field's hint.
    own: String,
    /// The text typed over it, as edited; empty for none.
    typed: String,
    /// The text typed over it as the window read it: `typed` differs once it is edited.
    read: String,
    /// Where its value comes from ([`sources`]).
    sources: Vec<Msg>,
    /// The drawing property it reads alone, which it edits ([`Draft::properties`]).
    property: Option<&'static str>,
    /// Where it lies on the paper: min x, min y, max x, max y in millimetres.
    rect: Option<[f64; 4]>,
}

/// A drawing property the block's cells read, as the window edits it.
struct Property {
    key: &'static str,
    label: &'static str,
    value: String,
    /// Its value as the window read it: `value` differs once it is edited.
    read: String,
}

/// The open window: its sheet, what it edits, and where it opened. Every app window draws the
/// drawing's cards, so like the Add Sheet card it paints only in the one it opened in.
pub(crate) struct Draft {
    document: u64,
    drawing: u64,
    sheet: u64,
    window: solidcraft_views::WindowId,
    properties: Vec<Property>,
    cells: Vec<Cell>,
    /// The block's outline on the paper, as `Cell::rect` is.
    outline: [f64; 4],
    /// The cell the editor edits, by its place in `cells`.
    selected: usize,
    /// Whether the editor takes the keyboard on the next frame (opened, or a cell picked).
    focus: bool,
    /// The design the fields were read from: another one (an undo, a redo) reads them again.
    doc: Arc<Document>,
    /// Why the last OK or Apply was refused.
    error: Option<String>,
}

/// What text typed over a cell that reads `own` leaves on it: none for no text, or for the cell's
/// own value typed back (the cell then shows that value again), else the text, trimmed. One rule
/// for this window and the in-place box.
pub(crate) fn typed_over<'t>(own: &str, typed: &'t str) -> Option<&'t str> {
    let typed = typed.trim();
    (!typed.is_empty() && typed != own).then_some(typed)
}

/// The text cells of sheet `sheet` of the open drawing as `drawing.inspect` lists them:
/// `{name, text, value?}`, `value` being the cell's own value when text is typed over it. One reader
/// for this window and the in-place box.
pub(crate) fn shown_cells(app: &mut SolveApp, sheet: u64) -> Result<Vec<Value>, String> {
    let read = app.run("drawing.inspect", json!({}))?;
    let id = encode(sheet);
    let listed = read["sheets"].as_array().and_then(|sheets| sheets.iter().find(|s| s["id"].as_str() == Some(id.as_str())));
    Ok(listed.and_then(|sheet| sheet["title_block_cells"].as_array().cloned()).unwrap_or_default())
}

/// Where `content`'s value comes from, as the window says it: each source once, in the order its
/// fields come; text with no field is typed text only.
pub(crate) fn sources(content: &Content) -> Vec<Msg> {
    let mut out = Vec::new();
    for part in &content.0 {
        let Part::Field { source, key, .. } = part else { continue };
        let id = match source {
            Source::Component => msg!("ui.drawing_title_block.from_model"),
            Source::Drawing if property(key).is_some() => msg!("ui.drawing_title_block.from_properties"),
            Source::Drawing => msg!("ui.drawing_title_block.from_drawing"),
            Source::Sheet => msg!("ui.drawing_title_block.from_sheet"),
            Source::Revision => msg!("ui.drawing_title_block.from_revision"),
            Source::Prompt => msg!("ui.drawing_title_block.from_prompt"),
            Source::Row => continue,
        };
        if !out.contains(&id) {
            out.push(id);
        }
    }
    if out.is_empty() {
        out.push(msg!("ui.drawing_title_block.typed_only"));
    }
    out
}

/// The drawing property a `drawing` field reads, by its key: its number is its part number, and
/// `properties.<key>` the property itself. None for its name and language, which aren't properties.
fn property(field: &str) -> Option<&str> {
    match field {
        "number" => Some("part_number"),
        "organization" | "author" | "project" => Some(field),
        _ => field.strip_prefix("properties."),
    }
}

/// Whether a cell that reads one drawing property alone edits that property (every sheet that
/// shows it changes), or text typed over the cell, as any other cell's does. The one switch for it.
const A_PROPERTY_CELL_EDITS_THE_PROPERTY: bool = true;

/// The drawing property `content` reads when that property is all it reads: one `drawing` field
/// and no text round it. None when such a cell edits text typed over it
/// ([`A_PROPERTY_CELL_EDITS_THE_PROPERTY`]).
fn only_property(content: &Content) -> Option<&str> {
    if !A_PROPERTY_CELL_EDITS_THE_PROPERTY {
        return None;
    }
    match content.0.as_slice() {
        [Part::Field { source: Source::Drawing, key, .. }] => property(key),
        _ => None,
    }
}

/// The design properties `block`'s cells read from the drawing, in the design properties' order.
pub(crate) fn properties(block: &TitleBlock) -> Vec<&'static str> {
    let read: Vec<&str> = block
        .cells
        .iter()
        .filter_map(|cell| if let CellKind::Text(text) = &cell.kind { Some(&text.content.0) } else { None })
        .flatten()
        .filter_map(|part| match part {
            Part::Field { source: Source::Drawing, key, .. } => property(key),
            _ => None,
        })
        .collect();
    keys(Owner::Design).map(|key| key.name).filter(|name| read.contains(name)).collect()
}

impl Draft {
    /// The window's fields for sheet `sheet` of the open drawing, as it is now: none without the
    /// sheet or its title block.
    fn read(app: &mut SolveApp, sheet: u64) -> Option<Draft> {
        let drawing = app.session.drawing("drawing.inspect").ok()?.clone();
        let block = drawing.sheets.iter().find(|record| record.id == sheet)?.title_block.clone()?;
        let shown = shown_cells(app, sheet).ok()?;
        let placed = drawing.sheets.iter().find(|record| record.id == sheet)?.title_block_layout().ok().flatten();
        let read = properties(&block);
        // A cell that shows a logo has no text, and `drawing.inspect` leaves it out.
        let cells = block
            .cells
            .iter()
            .enumerate()
            .filter_map(|(i, cell)| {
                let CellKind::Text(text) = &cell.kind else { return None };
                let listed = shown.iter().find(|listed| listed["name"].as_str() == Some(cell.name.as_str()))?;
                let typed = listed["value"].is_string().then(|| listed["text"].as_str()).flatten().unwrap_or_default();
                Some(Cell {
                    name: cell.name.clone(),
                    label: cell.label.as_ref().map_or_else(|| cell.name.clone(), |label| label.text.clone()),
                    own: listed["value"].as_str().or(listed["text"].as_str()).unwrap_or_default().to_owned(),
                    typed: typed.to_owned(),
                    read: typed.to_owned(),
                    sources: sources(&text.content),
                    property: only_property(&text.content).and_then(|key| read.iter().copied().find(|p| *p == key)),
                    rect: placed.as_ref().and_then(|placed| placed.cells.get(i)).map(|placed| {
                        let r = placed.rect;
                        [r.min.x, r.min.y, r.max.x, r.max.y]
                    }),
                })
            })
            .collect();
        let outline = placed.as_ref().map_or([0.0, 0.0, 1.0, 1.0], |placed| {
            let r = placed.outline;
            [r.min.x, r.min.y, r.max.x, r.max.y]
        });
        let labels: Vec<_> = keys(Owner::Design).map(|key| (key.name, key.label)).collect();
        let properties = properties(&block)
            .into_iter()
            .filter_map(|key| {
                let label = labels.iter().find(|(name, _)| *name == key)?.1;
                let value = drawing.properties.text(key).unwrap_or_default().to_owned();
                Some(Property { key, label, read: value.clone(), value })
            })
            .collect();
        Some(Draft {
            document: app.session.uid,
            drawing: drawing.id,
            sheet,
            window: app.view_windows.current_window(),
            properties,
            cells,
            outline,
            selected: 0,
            focus: true,
            // Read after the cells: reading them must not count as a change of the design.
            doc: app.session.doc.clone(),
            error: None,
        })
    }

    /// The window's fields read again from the drawing as it now is, the edited ones kept as they
    /// were edited: None without the sheet or its title block.
    fn reread(self, app: &mut SolveApp) -> Option<Draft> {
        let mut fresh = Draft::read(app, self.sheet)?;
        let picked = self.cells.get(self.selected).map(|cell| cell.name.clone());
        for edited in self.properties.into_iter().filter(|property| property.value != property.read) {
            if let Some(property) = fresh.properties.iter_mut().find(|property| property.key == edited.key) {
                property.value = edited.value;
            }
        }
        for edited in self.cells.into_iter().filter(|cell| cell.typed != cell.read) {
            if let Some(cell) = fresh.cells.iter_mut().find(|cell| cell.name == edited.name) {
                cell.typed = edited.typed;
            }
        }
        fresh.window = self.window;
        fresh.error = self.error;
        // The same cell stays picked, by its name, when it is still there.
        fresh.selected = fresh.cells.iter().position(|cell| Some(&cell.name) == picked.as_ref()).unwrap_or(0);
        fresh.focus = false;
        Some(fresh)
    }

    /// The commands that make the drawing what the edited fields say, set against the drawing as it
    /// is now: its changed properties, then the changed text over its cells. A field not edited
    /// sends nothing, so a value the window read stays as it is stored. None when nothing changed.
    fn steps(&self, drawing: &Drawing) -> Vec<(&'static str, Value)> {
        let mut steps = Vec::new();
        let values: Map<String, Value> = self
            .properties
            .iter()
            .filter(|property| property.value != property.read)
            .filter(|property| property.value != drawing.properties.text(property.key).unwrap_or_default())
            .map(|property| (property.key.to_owned(), json!(property.value)))
            .collect();
        if !values.is_empty() {
            steps.push(("drawing.properties.set", json!({"values": values})));
        }
        let Some(sheet) = drawing.sheets.iter().find(|record| record.id == self.sheet) else { return steps };
        let texts: Map<String, Value> = self
            .cells
            .iter()
            .filter(|cell| cell.typed != cell.read)
            .filter_map(|cell| {
                let wanted = typed_over(&cell.own, &cell.typed);
                (wanted != sheet.title_block_overrides.get(&cell.name).map(String::as_str))
                    .then(|| (cell.name.clone(), wanted.map_or(Value::Null, |text| json!(text))))
            })
            .collect();
        if !texts.is_empty() {
            steps.push(("drawing.sheet.set", json!({"sheet": encode(self.sheet), "title_block_overrides": texts})));
        }
        steps
    }
}

/// Open the window on sheet `sheet` of the open drawing, when it has a title block (true: opened).
/// As every editor of the sheet's objects does, an open sketch finishes first and the right panel
/// closes.
pub(crate) fn open(app: &mut SolveApp, sheet: u64) -> bool {
    let has_block = app.session.drawing("drawing.inspect").is_ok_and(|d| d.sheets.iter().any(|s| s.id == sheet && s.title_block.is_some()));
    let entry = json!({"sheet": encode(sheet), "title_block_overrides": {}});
    if !has_block || !super::prepare_editor_with(app, "drawing.sheet.set", &entry) {
        return false;
    }
    let Some(draft) = Draft::read(app, sheet) else { return false };
    super::close_panel(app);
    app.drawing_workspace.title_block = Some(draft);
    true
}

/// A double-click at `point` on the paper of sheet `sheet` that the in-place box didn't take: the
/// window opens when `point` is on the sheet's title block.
pub(crate) fn open_on(app: &mut SolveApp, sheet: u64, point: Vec2) -> bool {
    let on_block = app.session.drawing("drawing.inspect").is_ok_and(|d| {
        d.sheets.iter().find(|s| s.id == sheet).and_then(|s| s.title_block_outline().ok().flatten()).is_some_and(|outline| outline.contains(point))
    });
    on_block && open(app, sheet)
}

impl Cell {
    /// Whether the window says the cell is overridden: text typed over it that it keeps, even when
    /// the value it reads without that text is empty.
    fn overridden(&self) -> bool {
        typed_over(&self.own, &self.typed).is_some()
    }
}

/// The open window's field labelled `label` as it reads now, and whether it says its cell is
/// overridden (for the tests).
#[cfg(test)]
pub(crate) fn field(app: &SolveApp, label: &str) -> Option<(String, bool)> {
    let draft = app.drawing_workspace.title_block.as_ref()?;
    let cell = draft.cells.iter().find(|cell| cell.label == label)?;
    Some(match draft.property_of(cell) {
        Some(property) => (property.value.clone(), false),
        None => (cell.typed.clone(), cell.overridden()),
    })
}

/// The label of the cell the open window's editor edits (for the tests).
#[cfg(test)]
pub(crate) fn selected(app: &SolveApp) -> Option<String> {
    let draft = app.drawing_workspace.title_block.as_ref()?;
    draft.cells.get(draft.selected).map(|cell| cell.label.clone())
}

/// Whether the window is open.
#[cfg(test)]
pub(crate) fn is_open(app: &SolveApp) -> bool {
    app.drawing_workspace.title_block.is_some()
}

/// The open window, if any. Its design switched away, its drawing closed, or its sheet or title
/// block gone (an undo) closes it.
pub(crate) fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut draft) = app.drawing_workspace.title_block.take() else { return };
    if draft.window != app.view_windows.current_window() {
        app.drawing_workspace.title_block = Some(draft);
        return;
    }
    let drawing = app.session.doc.drawing(draft.drawing).cloned();
    let here = draft.document == app.session.uid
        && super::active(app)
        && app.session.open_drawing == Some(draft.drawing)
        && drawing.as_ref().is_some_and(|d| d.sheets.iter().any(|s| s.id == draft.sheet && s.title_block.is_some()));
    let Some(mut drawing) = drawing.filter(|_| here) else { return };
    if !Arc::ptr_eq(&draft.doc, &app.session.doc) {
        // The design changed under the window (an undo, a redo, a box typed in place).
        let Some(fresh) = draft.reread(app) else { return };
        draft = fresh;
        let Some(now) = app.session.doc.drawing(draft.drawing).cloned() else { return };
        drawing = now;
    }
    let changed = !draft.steps(&drawing).is_empty();
    let (closed, action) =
        ui_kit::Window::new(egui::Id::unique(("sc_drawing_title_block", draft.sheet)), "drawing_edit_table", tr!("ui.drawing_title_block.title"))
            .fields()
            .actions(tr!("ui.heading_ok"), tr!("ui.cancel"), Some(tr!("ui.apply")))
            .apply_enabled(changed)
            .show(ctx, true, |ui| body(ui, &mut draft));
    if closed || action == ui_kit::Action::Cancel {
        return;
    }
    if matches!(action, ui_kit::Action::Ok | ui_kit::Action::Apply) {
        match app.run_as_one(&draft.steps(&drawing)) {
            Ok(()) if action == ui_kit::Action::Ok => return,
            // Apply keeps the window, its fields read again from the drawing as it now is.
            Ok(()) => draft = Draft::read(app, draft.sheet).unwrap_or(draft),
            Err(error) => draft.error = Some(error),
        }
    }
    app.drawing_workspace.title_block = Some(draft);
}

/// How the window draws the block's picture: kept together so its look is easy to change.
mod look {
    /// The picture's most height, in points; it is as wide as the window when that fits.
    pub const PICTURE_HEIGHT: f32 = 220.0;
    /// The cell labels' and values' sizes, in points.
    pub const LABEL_SIZE: f32 = 9.0;
    pub const VALUE_SIZE: f32 = 12.0;
    /// How strongly the accent fills a picked and a hovered cell.
    pub const PICKED_FILL: f32 = 0.18;
    pub const HOVER_FILL: f32 = 0.08;
    /// The lines between cells, and round the picked one.
    pub const LINE: f32 = 0.7;
    pub const PICKED_LINE: f32 = 2.0;
}

impl Draft {
    /// The property `cell` edits, when it reads one alone.
    fn property_of(&self, cell: &Cell) -> Option<&Property> {
        cell.property.and_then(|key| self.properties.iter().find(|property| property.key == key))
    }

    /// What `cell` shows now, as edited: its property's value, else the text typed over it, else the
    /// value it reads; and whether that is the value it reads (shown as linked).
    fn shown(&self, cell: &Cell) -> (String, bool) {
        match self.property_of(cell) {
            Some(property) => (property.value.clone(), true),
            None => match typed_over(&cell.own, &cell.typed) {
                Some(typed) => (typed.to_owned(), false),
                None => (cell.own.clone(), !cell.sources.contains(&msg!("ui.drawing_title_block.typed_only"))),
            },
        }
    }
}

/// The window's body: the block's picture, where a click picks a cell, then the picked cell's text.
fn body(ui: &mut egui::Ui, draft: &mut Draft) {
    picture(ui, draft);
    ui_kit::text(ui, tr!("ui.drawing_title_block.pick_cell"), ui_kit::Text::Note("drawing_title_block_pick_cell"));
    editor(ui, draft);
    if let Some(error) = &draft.error {
        ui_kit::text(ui, error, ui_kit::Text::Report("error", true));
    }
}

/// The block as it lies on the paper, each text cell with its label and what it shows: a click on
/// a cell picks it. The picked cell, and the one under the pointer, take the theme's accent. Each
/// cell is published as `title_block:cell:<label>`.
fn picture(ui: &mut egui::Ui, draft: &mut Draft) {
    let t = solidcraft_theme::Tokens::get();
    let [x0, y0, x1, y1] = draft.outline.map(|v| v as f32);
    let (w, h) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
    let scale = (ui.available_width() / w).min(look::PICTURE_HEIGHT / h);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(w * scale, h * scale), egui::Sense::click());
    let painter = ui.painter_at(rect);
    // Paper and ink as the sheet draws them, whatever the theme.
    let (paper, ink, label_ink) = (egui::Color32::WHITE, egui::Color32::from_gray(30), egui::Color32::from_gray(110));
    painter.rect_filled(rect, f32::from(t.radius_sm), paper);
    let on_screen = |r: [f64; 4]| {
        let [a, b, c, d] = r.map(|v| v as f32);
        egui::Rect::from_min_max(
            egui::pos2(rect.left() + (a - x0) * scale, rect.bottom() - (d - y0) * scale),
            egui::pos2(rect.left() + (c - x0) * scale, rect.bottom() - (b - y0) * scale),
        )
    };
    let hover = response.hover_pos();
    let mut picked = None;
    for (i, cell) in draft.cells.iter().enumerate() {
        let Some(r) = cell.rect else { continue };
        let area = on_screen(r);
        let selected = draft.selected == i;
        if selected {
            painter.rect_filled(area, 0.0, t.accent.gamma_multiply(look::PICKED_FILL));
        } else if hover.is_some_and(|p| area.contains(p)) {
            painter.rect_filled(area, 0.0, t.accent.gamma_multiply(look::HOVER_FILL));
        }
        let stroke = if selected { egui::Stroke::new(look::PICKED_LINE, t.accent) } else { egui::Stroke::new(look::LINE, ink) };
        painter.rect_stroke(area, 0.0, stroke, egui::StrokeKind::Inside);
        let clip = painter.with_clip_rect(area.shrink(2.0));
        clip.text(
            area.left_top() + egui::vec2(3.0, 2.0),
            egui::Align2::LEFT_TOP,
            &cell.label,
            egui::FontId::proportional(look::LABEL_SIZE),
            label_ink,
        );
        let (shown, linked) = draft.shown(cell);
        let first = shown.lines().next().unwrap_or_default().to_owned();
        let colour = if linked { t.sketch_accent } else { ink };
        clip.text(area.left_bottom() + egui::vec2(3.0, -3.0), egui::Align2::LEFT_BOTTOM, first, egui::FontId::proportional(look::VALUE_SIZE), colour);
        crate::scenario::publish_rect(&format!("title_block:cell:{}", cell.label), area);
        if response.clicked() && response.interact_pointer_pos().is_some_and(|p| area.contains(p)) {
            picked = Some(i);
        }
    }
    painter.rect_stroke(rect, f32::from(t.radius_sm), egui::Stroke::new(1.5, ink), egui::StrokeKind::Inside);
    if let Some(i) = picked {
        draft.selected = i;
        draft.focus = true;
    }
}

/// The picked cell's text, headed by its label: its property's value when it reads one alone, else
/// the text typed over it, with where its value comes from and what clearing the text brings back.
fn editor(ui: &mut egui::Ui, draft: &mut Draft) {
    let Some(i) = Some(draft.selected).filter(|i| *i < draft.cells.len()) else { return };
    let (label, name) = (draft.cells[i].label.clone(), draft.cells[i].name.clone());
    let id = egui::Id::unique(("sc_drawing_title_block_cell", name));
    let response = match draft.cells[i].property.and_then(|key| draft.properties.iter().position(|property| property.key == key)) {
        Some(p) => {
            let property = &mut draft.properties[p];
            let response = ui_kit::multiline_text_field(ui, &label, id, &mut property.value);
            let named = solidcraft_ui_text::tr_by_id(property.label);
            ui_kit::caption(ui, &label, &tr!("ui.drawing_title_block.drawing_property", property = named));
            response
        }
        None => {
            let cell = &mut draft.cells[i];
            let response = ui_kit::multiline_text_field(ui, &label, id, &mut cell.typed);
            let from: Vec<&str> = cell.sources.iter().copied().map(solidcraft_ui_text::tr).collect();
            ui_kit::caption(ui, &label, &from.join(" · "));
            // D26's state word, with what clearing the text brings back.
            if cell.overridden() {
                ui_kit::caption(ui, &label, &tr!("ui.drawing_title_block.overridden", value = &cell.own));
            }
            response
        }
    };
    if std::mem::take(&mut draft.focus) {
        response.request_focus();
    }
}
