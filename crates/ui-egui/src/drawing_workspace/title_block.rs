//! The title block editor: a double-click on a sheet's title block (or its Browser row) lists each
//! text cell with the value it reads, where that value comes from, and the text typed over it. Each
//! edit runs one command at once (#19010): typed-over text through `drawing.sheet.set`, a drawing
//! property a cell reads through `drawing.properties.set`.
use std::borrow::Cow;
use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use solidcraft_engine::doc::{bom::Tree, ids};
use solidcraft_engine::geom::cell::{Part, Source};

use crate::{SolveApp, ui_kit};

const CELL: usize = 0;
const VALUE: usize = 1;
const FROM: usize = 2;
const TYPED: usize = 3;

/// One text cell of the block, as the editor lists it.
pub(super) struct Row {
    pub(super) name: String,
    pub(super) label: String,
    pub(super) value: String,
    pub(super) from: String,
    pub(super) typed: String,
    /// The drawing property the cell reads alone, which its Value edits; none when it reads anything else.
    pub(super) property: Option<String>,
}

/// The rows of one sheet's block, read once per change of the drawing, the design or the sheet.
pub(super) struct Rows {
    key: (Option<u64>, u64, u64),
    pub(super) rows: Vec<Row>,
    /// How many times the rows were read while the editor stayed open: a test's counter.
    pub(super) reads: u32,
}

/// The drawing property `content` reads when it is one drawing field alone: the key
/// `drawing.properties.set` takes. The drawing's name is not a property.
fn property(content: &[Part]) -> Option<String> {
    let [Part::Field { source: Source::Drawing, key, .. }] = content else { return None };
    match key.as_str() {
        "number" => Some("part_number".into()),
        "organization" | "author" | "project" => Some(key.clone()),
        _ => key.strip_prefix("properties.").filter(|name| !name.is_empty()).map(str::to_string),
    }
}

/// Where `content`'s value comes from, in the editor's words: each source once, in its order.
fn from(content: &[Part]) -> String {
    let mut said: Vec<&'static str> = Vec::new();
    for part in content {
        let id = match part {
            Part::Field { source: Source::Component, .. } => "ui.title_block_editor.from_model",
            Part::Field { source: Source::Drawing, .. } => "ui.title_block_editor.from_drawing",
            Part::Field { source: Source::Revision, .. } => "ui.title_block_editor.from_revision",
            Part::Field { source: Source::Sheet, .. } => "ui.title_block_editor.from_sheet",
            Part::Field { .. } | Part::Text(_) => "ui.title_block_editor.from_text",
        };
        if !said.contains(&id) {
            said.push(id);
        }
    }
    said.iter().map(|id| solidcraft_ui_text::tr(id)).collect::<Vec<_>>().join(", ")
}

/// Sheet `sheet`'s rows, read again only when the drawing, the design or the sheet changed.
fn rows(app: &mut SolveApp, sheet: u64) -> Option<()> {
    let key = (app.session.open_drawing, sheet, app.session.revision);
    let reads = app.drawing_workspace.title_block.as_ref().map_or(0, |rows| rows.reads);
    if app.drawing_workspace.title_block.as_ref().is_none_or(|rows| rows.key != key) {
        let s = &app.session;
        let drawing = s.drawing("drawing.inspect").ok()?;
        let at = drawing.sheets.iter().position(|record| record.id == sheet)?;
        let record = drawing.sheets.get(at)?;
        let block = record.title_block.as_ref()?;
        let state = s.model.state();
        let mut tree = Tree::new(&s.doc, &state);
        let mut rows = Vec::new();
        solidcraft_engine::title_block_text::shown_with(s, &mut tree, drawing, at, |cell, content, _| {
            let label = block.cells.iter().find(|c| c.name == cell.name).and_then(|c| c.label.as_ref()).map(|l| l.text.clone());
            rows.push(Row {
                label: label.unwrap_or_else(|| cell.name.clone()),
                value: cell.replaced.clone().unwrap_or_else(|| cell.text.clone()),
                from: from(&content.0),
                typed: record.title_block_overrides.get(&cell.name).cloned().unwrap_or_default(),
                property: property(&content.0),
                name: cell.name,
            });
        });
        app.drawing_workspace.title_block = Some(Rows { key, rows, reads: reads + 1 });
    }
    Some(())
}

struct Grid<'r>(&'r [Row]);

impl ui_kit::GridSource for Grid<'_> {
    fn columns(&self) -> Vec<ui_kit::GridColumn> {
        use ui_kit::{CellKind, GridColumn};
        let tr = solidcraft_ui_text::tr;
        vec![
            GridColumn::new("cell", tr("ui.title_block_editor.cell"), 1.0, CellKind::ReadOnly).flex(),
            GridColumn::new("value", tr("ui.title_block_editor.value"), 1.3, CellKind::Text).flex().edit_on_click(),
            GridColumn::new("from", tr("ui.title_block_editor.from"), 1.0, CellKind::ReadOnly).flex(),
            GridColumn::new("typed", tr("ui.title_block_editor.typed_over"), 1.3, CellKind::Text).flex().edit_on_click(),
        ]
    }

    fn row_count(&self) -> usize {
        self.0.len()
    }

    fn row_key(&self, row: usize) -> Cow<'_, str> {
        self.0.get(row).map_or(Cow::Borrowed(""), |r| Cow::Borrowed(r.name.as_str()))
    }

    fn text(&self, row: usize, col: usize) -> Cow<'_, str> {
        let Some(r) = self.0.get(row) else { return Cow::Borrowed("") };
        Cow::Borrowed(match col {
            CELL => &r.label,
            VALUE => &r.value,
            FROM => &r.from,
            TYPED => &r.typed,
            _ => "",
        })
    }

    /// A Value comes from the model, the revision table or the sheet unless the cell reads one
    /// drawing property: From says where to change it.
    fn kind(&self, row: usize, col: usize) -> Option<ui_kit::CellKind> {
        (col == VALUE && self.0.get(row).is_none_or(|r| r.property.is_none())).then_some(ui_kit::CellKind::ReadOnly)
    }
}

/// The editor for sheet `sheet`'s title block, in the Drawing inspector.
pub(super) fn editor(app: &mut SolveApp, ui: &mut egui::Ui, sheet: u64) {
    if rows(app, sheet).is_none() {
        let id = "ui.title_block_editor.no_block";
        ui_kit::text(ui, solidcraft_ui_text::tr(id), ui_kit::Text::Note(id));
        return;
    }
    let Some(read) = app.drawing_workspace.title_block.take() else { return };
    let out = ui_kit::Grid::new("sc_title_block_cells").show(ui, &mut Grid(&read.rows));
    // One gesture's edits: the typed-over text in one command, the drawing properties in another.
    let mut typed = Map::new();
    let mut properties = BTreeMap::new();
    for edit in &out.edits {
        let ui_kit::RowRef::Existing(name) = edit.row() else { continue };
        let Some(row) = read.rows.iter().find(|row| row.name == *name) else { continue };
        // Empty text drops what was typed or set, so the cell reads its value again.
        let value = if edit.text().is_empty() { Value::Null } else { json!(edit.text()) };
        match (edit.col(), &row.property) {
            (TYPED, _) => {
                typed.insert(row.name.clone(), value);
            }
            (VALUE, Some(property)) => {
                properties.insert(property.clone(), value);
            }
            _ => {}
        }
    }
    app.drawing_workspace.title_block = Some(read);
    let mut failed = out.refused;
    if !typed.is_empty() {
        let p = json!({"sheet": ids::encode(sheet), "title_block_overrides": typed});
        failed = app.run("drawing.sheet.set", p).err().or(failed);
    }
    if !properties.is_empty() {
        failed = app.run("drawing.properties.set", json!({"values": properties})).err().or(failed);
    }
    if let Some(why) = failed {
        app.set_status(why, true);
    }
}
