//! A revision table's editor, in its own window ([`super::table_window`]) (#18983): the drawing's
//! revision rows in the kit's grid, each gesture run at once as one undo step. A committed cell, a
//! paste or a fill is one `drawing.revision.edit` for each row it touches, and a paste below the last
//! row adds rows with their texts (`drawing.revision.add`); [`SolveApp::run_as_one`] makes them one
//! step. The rows stand as the table on the sheet has them, and the button at the bottom right turns both round
//! (`drawing.set`). The add-row control adds the next
//! revision and opens its Description, and a row's Remove runs `drawing.revision.delete`, after a question for a row
//! that was issued. Its Issue runs `drawing.revise`
//! (#38702): the drawing keeps a copy of the row as it reads then, and the row says that it is issued, or that
//! it has changed since. What the drawing refuses is said on the status line in its own words.
use std::borrow::Cow;

use serde_json::{Map, Value, json};
use solidcraft_engine::{
    doc::{drawing::table::Kind, ids},
    geom::{
        revision::{Field, RevisionRecord, RevisionRow},
        table::Heading,
    },
};

use crate::{
    SolveApp,
    ui_kit::{self, CellKind, Edit, GridColumn, GridSource, RowRef},
};

/// The grid's id: its state, and its cells' handles (`grid:drawing_revision_rows:{row}:{column}`).
const GRID: &str = "drawing_revision_rows";
/// Row controls at the edges, texts in the middle: Show first, the five texts ([`Field::ALL`]),
/// the row's status, then its Remove last. The window widens to show them all ([`super::table_window`]).
const SHOWN: usize = 0;
const TEXTS: usize = 1;
const ISSUED: usize = TEXTS + Field::ALL.len();
/// Description's column, where a new row is typed in first.
const DESCRIPTION: usize = TEXTS + 1;
const ACTIONS: usize = ISSUED + 1;

/// The widest a text column other than Description grows to show its longest text, in points.
const TEXT_WIDEST: f32 = 220.0;

/// Description's narrowest and widest floor, in card widths (`form_card_width`): an empty table
/// still has room to type one, and a long one shows in full up to the widest, then elides.
/// Description is the one text column that takes the width the others leave.
const DESCRIPTION_CARDS: (f32, f32) = (1.0, 2.0);

/// The text field shown in grid column `col`, if it is one.
fn field(col: usize) -> Option<Field> {
    col.checked_sub(TEXTS).and_then(|i| Field::ALL.get(i)).copied()
}

/// What became of a row: whether the drawing keeps an issued copy of it, and whether it still reads as that does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    /// Never issued: it can be.
    Draft,
    Issued,
    /// Issued, and edited since: the copy reads otherwise. Hiding a row changes nothing it says.
    Changed,
}

fn standing(record: &RevisionRecord, row: &RevisionRow) -> Standing {
    match copy_of(record, row.id) {
        None => Standing::Draft,
        Some(copy) if Field::ALL.iter().all(|field| copy.field(field.key()) == row.field(field.key())) => Standing::Issued,
        Some(_) => Standing::Changed,
    }
}

/// The issued copy of row `id`.
fn copy_of(record: &RevisionRecord, id: u64) -> Option<&RevisionRow> {
    record.issued().iter().find(|copy| copy.id == id)
}

/// How an issued copy reads, for the hint on a row that changed since: its texts in their order.
fn reads(copy: &RevisionRow) -> String {
    let texts: Vec<&str> = Field::ALL.iter().filter_map(|field| copy.field(field.key())).filter(|text| !text.is_empty()).collect();
    texts.join(" · ")
}

/// A text's heading in the window: `printed`, what the table prints, unless that is the one every new table starts
/// with, which the window says in its own words.
fn heading(field: Field, printed: &str) -> String {
    let starts_with = Kind::Revision.default_table().columns.iter().any(|column| column.name == field.key() && column.heading == printed);
    if !starts_with {
        return printed.to_owned();
    }
    let word = match field {
        Field::Revision => tr!("ui.drawing_revision_table.rev"),
        Field::Description => tr!("revision.description"),
        Field::Designer => tr!("ui.drawing_revision_table.drawn_by"),
        Field::Checker => tr!("ui.drawing_revision_table.checked_by"),
        Field::Date => tr!("revision.date"),
    };
    word.to_owned()
}

/// What an empty text of `field` says instead: the names ask for one.
fn placeholder(field: Field) -> &'static str {
    match field {
        Field::Designer | Field::Checker => tr!("ui.drawing_revision_table.add_name"),
        _ => "",
    }
}

/// The rows a revision table lists, for the grid, from the table's top: hidden ones too, since Show is how a row is
/// hidden or shown again.
struct Rows<'a> {
    record: &'a RevisionRecord,
    rows: Vec<&'a RevisionRow>,
    /// Each text's heading ([`heading`]).
    headings: [String; Field::ALL.len()],
    /// Each text column's width: its heading or its longest text. Description's is its narrowest;
    /// it takes the rest of the window.
    floors: [f32; Field::ALL.len()],
    /// Show's width, its heading's, and Status's: its longest label, or the label and button of a row not issued.
    show_floor: f32,
    status_floor: f32,
    /// Whether the newest revision is on top, and whether the button that turns the rows round was pressed this frame.
    newest_on_top: bool,
    turned: bool,
    /// The cell the keyboard is in, for the space bar.
    keyboard: Option<(usize, usize)>,
    /// The row whose Remove was pressed this frame, and the one whose Issue was.
    removed: Option<u64>,
    issue: Option<u64>,
    /// A row's date picked or typed in its calendar this frame.
    dated: Option<(u64, String)>,
}

impl GridSource for Rows<'_> {
    fn columns(&self) -> Vec<GridColumn> {
        let show = GridColumn::new("shown", tr!("ui.drawing_revision_table.show"), 0.0, CellKind::Check);
        let mut columns = vec![show.min_content_width(self.show_floor).centred()];
        // The other texts are fixed at their content (weight 0: the larger of the heading and the
        // floor). Description is the one flexible column, so it takes all the width they leave.
        columns.extend(Field::ALL.iter().zip(&self.headings).zip(self.floors).map(|((field, heading), floor)| {
            match field {
                Field::Description => GridColumn::new(field.key(), heading, 1.0, CellKind::Text).flex().min_content_width(floor).edit_on_click(),
                // A date is text, typed (F2 or typing), pasted and filled as before; a click opens its
                // calendar ([`GridSource::draw`]) instead of the editor.
                Field::Date => GridColumn::new(field.key(), heading, 0.0, CellKind::Text).min_content_width(floor),
                Field::Revision => {
                    GridColumn::new(field.key(), heading, 0.0, CellKind::Text).min_content_width(floor).edit_on_click().centred().strong()
                }
                Field::Designer | Field::Checker => {
                    let names = GridColumn::new(field.key(), heading, 0.0, CellKind::Text).min_content_width(floor);
                    names.edit_on_click().placeholder(placeholder(*field))
                }
            }
        }));
        columns.push(GridColumn::new("issued", tr!("ui.drawing_revision_table.status"), 0.0, CellKind::Custom).min_content_width(self.status_floor));
        // As wide as its bin, so the room beside it is the same as beside the tick boxes.
        columns.push(GridColumn::new("actions", "", 0.0, CellKind::Custom).icon_only());
        columns
    }

    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn row_key(&self, row: usize) -> Cow<'_, str> {
        Cow::Owned(self.rows.get(row).map(|r| ids::encode(r.id)).unwrap_or_default())
    }

    fn text(&self, row: usize, col: usize) -> Cow<'_, str> {
        let Some(r) = self.rows.get(row) else { return Cow::Borrowed("") };
        match field(col) {
            Some(field) => Cow::Borrowed(r.field(field.key()).unwrap_or_default()),
            None if col == SHOWN => Cow::Borrowed(if r.hidden { "false" } else { "true" }),
            None => Cow::Borrowed(""),
        }
    }

    /// A text is checked by the record's own rule (a revision is one line) before it is sent.
    fn set_cell(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let (Some(r), Some(field)) = (self.rows.get(row), field(col)) else { return Ok(()) };
        self.record.clone().set(r.id, field, text).map_err(|e| e.to_string())
    }

    fn add_row(&self) -> Option<Cow<'_, str>> {
        Some(Cow::Borrowed(tr!("ui.drawing_revision_table.add_revision")))
    }

    /// The order the rows are in, as a button that turns them round.
    fn add_row_end(&mut self, ui: &mut egui::Ui) {
        let order = if self.newest_on_top { tr!("ui.drawing_revision_table.newest_top") } else { tr!("ui.drawing_revision_table.newest_bottom") };
        let button = ui_kit::compact_icon_label_button(ui, order, "row_order", true);
        crate::scenario::publish_target("drawing:revision:order", button.rect);
        self.turned = button.clicked();
        button.on_hover_text(tr!("ui.drawing_revision_table.order_hint"));
    }

    fn draw(&mut self, ui: &mut egui::Ui, row: usize, col: usize) -> Option<egui::Response> {
        let r = *self.rows.get(row)?;
        if field(col) == Some(Field::Date) {
            let locale = solidcraft_ui_text::system_locale();
            let text = r.field(Field::Date.key()).unwrap_or_default();
            let selected = crate::revision_dialog::date_from(locale.as_deref(), text).map(crate::revision_dialog::Date::day);
            let today = crate::revision_dialog::Date::today().day();
            let key = format!("revision_date:{}", ids::encode(r.id));
            let (response, picked) = ui_kit::calendar::cell(ui, text, &key, selected, today);
            // Only the row picked in: the other rows' cells, drawn after it, leave it be.
            if let Some(picked) = picked {
                let text = match picked {
                    ui_kit::calendar::Picked::Day(day) => {
                        let date = crate::revision_dialog::Date { year: day.year, month: day.month, day: day.day };
                        crate::revision_dialog::date_for(locale.as_deref(), date)
                    }
                    ui_kit::calendar::Picked::Typed(text) => text,
                };
                self.dated = Some((r.id, text));
            }
            return Some(response);
        }
        // The space bar presses the button the keyboard's cell holds.
        let pressed = |ui: &egui::Ui| self.keyboard == Some((row, col)) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space));
        match col {
            ISSUED => {
                let id = ids::encode(r.id);
                let shown = match standing(self.record, r) {
                    Standing::Draft => {
                        ui_kit::settings_state_badge(ui, tr!("ui.drawing_revision_table.not_issued"), ui_kit::SettingsBadgeTone::Warning);
                        let issue = ui_kit::button(ui, tr!("ui.drawing_revision_table.issue"), ui_kit::Button::Small);
                        crate::scenario::publish_target(&format!("drawing:revision:issue:{id}"), issue.rect);
                        if issue.clicked() || pressed(ui) {
                            self.issue = Some(r.id);
                        }
                        issue.on_hover_text(tr!("ui.drawing_revision_table.issue_hint"))
                    }
                    Standing::Issued => ui_kit::settings_state_badge(ui, tr!("ui.drawing_revision_table.issued"), ui_kit::SettingsBadgeTone::Success),
                    Standing::Changed => {
                        let was = copy_of(self.record, r.id).map(reads).unwrap_or_default();
                        let says = crate::tr!("ui.drawing_revision_table.issued_as", was = &was);
                        let changed = tr!("ui.drawing_revision_table.changed");
                        ui_kit::settings_state_badge(ui, changed, ui_kit::SettingsBadgeTone::Warning).on_hover_text(says)
                    }
                };
                Some(shown)
            }
            ACTIONS => {
                let remove = ui_kit::bin_button(ui, tr!("ui.drawing_revision_table.remove"));
                crate::scenario::publish_target(&format!("drawing:revision:remove:{}", ids::encode(r.id)), remove.rect);
                if remove.clicked() || pressed(ui) {
                    self.removed = Some(r.id);
                }
                Some(remove)
            }
            _ => None,
        }
    }
}

/// The commands that make a gesture's `edits`: per row, in the order the gesture first touched it,
/// one edit of all its changed fields, or one add with its texts for a new row.
fn steps(rows: &[&RevisionRow], edits: &[Edit]) -> Vec<(&'static str, Value)> {
    let mut touched: Vec<(RowRef, Map<String, Value>)> = Vec::new();
    for edit in edits {
        let value = match field(edit.col()) {
            Some(field) => (field.key(), json!(edit.text())),
            None if edit.col() == SHOWN => ("hidden", json!(edit.text() != "true")),
            None => continue,
        };
        match touched.iter_mut().find(|(row, _)| *row == *edit.row()) {
            Some((_, set)) => {
                set.insert(value.0.into(), value.1);
            }
            None => touched.push((edit.row().clone(), Map::from_iter([(value.0.into(), value.1)]))),
        }
    }
    touched
        .into_iter()
        .filter_map(|(row, set)| match row {
            RowRef::Existing(key) => {
                let id = ids::decode(&key).filter(|id| rows.iter().any(|r| r.id == *id))?;
                Some(("drawing.revision.edit", json!({"row": ids::encode(id), "set": set})))
            }
            RowRef::New(_) => Some(("drawing.revision.add", json!({"set": set}))),
        })
        .collect()
}

/// The cell of the revision grid being edited, if any, as the kit's grid records it.
pub(super) fn typing(ctx: &egui::Context) -> Option<super::table_window::Typing> {
    ui_kit::Grid::editing(ctx, ui_kit::Grid::state_of(GRID))
}

/// Forgets the grid's cell and range, for a window that has just opened.
pub(super) fn forget(ctx: &egui::Context) {
    ui_kit::Grid::forget(ctx, ui_kit::Grid::state_of(GRID));
}

/// What `drawing.revision.edit` takes to put the text being typed in a cell in its row of `drawing`. None when the row has that text
/// already, or is gone.
pub(super) fn typed_edit(app: &SolveApp, drawing: u64, (key, col, text): &super::table_window::Typing) -> Option<Value> {
    let field = field(*col)?.key();
    let drawing = app.session.doc.drawing(drawing)?;
    let row = drawing.revisions.rows().iter().find(|row| ids::encode(row.id) == *key)?;
    (row.field(field) != Some(text.as_str())).then(|| json!({"row": key, "set": {field: text}}))
}

/// The body for the drawing's revisions, as revision table `table` lists them, or as a new table would (none): its
/// rows, then what the gesture made of them, run. `ask` takes the issued row whose Remove was pressed, for the window
/// to ask about first. Returns how much wider its columns are than the room it had, for the window to grow by.
pub(super) fn editor(app: &mut SolveApp, ui: &mut egui::Ui, table: Option<u64>, ask: &mut Option<u64>) -> f32 {
    let shown = super::active_sheet(app);
    let found = app.session.drawing("drawing.inspect").ok().and_then(|drawing| {
        let placed = match table {
            Some(table) => Some(drawing.tables.by_id(table).filter(|placed| matches!(placed.kind, Kind::Revision))?),
            None => None,
        };
        let new = Kind::Revision.default_table();
        let columns = placed.map_or(&new.columns, |placed| &placed.table.columns);
        let printed = |field: Field| columns.iter().find(|c| c.name == field.key()).map_or(field.key(), |c| c.heading.as_str());
        let headings = Field::ALL.map(|field| heading(field, printed(field)));
        let newest_on_top = drawing.newest_revision_on_top(placed.map_or(Heading::Top, |placed| placed.table.heading));
        Some((drawing.revisions.clone(), placed.map(|placed| placed.sheet).or(shown), headings, newest_on_top))
    });
    // The window shows a table an undo took away as gone ([`super::table_window::show`]).
    let Some((record, sheet, headings, newest_on_top)) = found else { return 0.0 };
    // A record kept per sheet lists each sheet's own rows.
    let scope = if record.per_sheet { sheet } else { None };
    let mut rows: Vec<&RevisionRow> = record.rows().iter().filter(|r| r.sheet == scope).collect();
    if newest_on_top {
        rows.reverse();
    }
    // Every word of the grid is in the window's language already. Read as an English label again, German's "Datum",
    // its date, is GD&T's datum, "Bezug".
    let labels = solidcraft_ui_text::resolved_labels();
    // Each text column shows its heading and its longest text in full, so nothing is cut off; one
    // very long text stops at its widest and elides, so it can't push the other columns away.
    let card = solidcraft_theme::Tokens::get().form_card_width;
    let floors: [f32; Field::ALL.len()] = std::array::from_fn(|i| {
        let heading = headings.get(i).map_or(0.0, |heading| ui_kit::ContentWidth::quiet_cell_text(ui, heading, true));
        let field = Field::ALL.get(i).copied();
        let key = field.map_or("", Field::key);
        let strong = field == Some(Field::Revision);
        let texts = rows.iter().filter_map(|r| r.field(key)).chain(field.map(placeholder));
        let text = texts.map(|text| ui_kit::ContentWidth::quiet_cell_text(ui, text, strong)).fold(0.0, f32::max);
        match field {
            Some(Field::Description) => heading.max(text.clamp(card * DESCRIPTION_CARDS.0, card * DESCRIPTION_CARDS.1)),
            _ => heading.max(text.min(TEXT_WIDEST)),
        }
    });
    let show_floor = ui_kit::ContentWidth::name(ui, tr!("ui.drawing_revision_table.show"));
    let button = ui.spacing().item_spacing.x + ui_kit::ContentWidth::button(ui, tr!("ui.drawing_revision_table.issue"));
    let labels_and_buttons = [
        (tr!("ui.drawing_revision_table.not_issued"), button),
        (tr!("ui.drawing_revision_table.issued"), 0.0),
        (tr!("ui.drawing_revision_table.changed"), 0.0),
    ];
    let status_floor = labels_and_buttons
        .map(|(label, button)| ui_kit::settings_state_badge_width(ui, label) + button)
        .into_iter()
        .fold(ui_kit::ContentWidth::name(ui, tr!("ui.drawing_revision_table.status")), f32::max);
    let state = ui_kit::Grid::state_of(GRID);
    let keys_here = ui_kit::grid_has_keyboard(ui.ctx()) || typing(ui.ctx()).is_some();
    // One cell alone: a range of cells holds no button to press.
    let one_cell = |(top, bottom, left, right): (usize, usize, usize, usize)| (top == bottom && left == right).then_some((top, left));
    let keyboard = ui_kit::Grid::selection(ui.ctx(), state).filter(|_| keys_here).and_then(one_cell);
    let mut rows = Rows {
        record: &record,
        rows,
        headings,
        floors,
        show_floor,
        status_floor,
        newest_on_top,
        turned: false,
        keyboard,
        removed: None,
        issue: None,
        dated: None,
    };
    let out = ui_kit::Grid::new(GRID).quiet().empty(tr!("ui.drawing_revision_table.empty")).show(ui, &mut rows);
    drop(labels);
    let overflow = out.overflow;
    let steps = steps(&rows.rows, &out.edits);
    let issue = rows.issue;
    // The copy an issued row leaves behind is all there is of it: its Remove asks first.
    let removed = rows.removed.filter(|id| {
        let issued = record.is_issued(*id);
        if issued {
            *ask = Some(*id);
            // The question has the keys now, not the cells under it.
            ui.ctx().memory_mut(|memory| memory.focused().into_iter().for_each(|id| memory.surrender_focus(id)));
        }
        !issued
    });
    let dated = rows.dated.take();
    // A cell left open by a click on Add row or a row's Remove commits in that same frame: its edit
    // runs first, as its own undo step, then the click's command.
    let edited = match &steps[..] {
        [] => Ok(()),
        // One row. The answer's warning, that an issued copy keeps what it read, is what the row says itself: it
        // reads "Changed since issue", and its tip shows the copy.
        [(command, params)] => app.run(command, params.clone()).map(drop),
        _ => app.run_as_one(&steps),
    };
    if let Err(error) = &edited {
        ui_kit::Grid::refuse(ui.ctx(), ui_kit::Grid::state_of(GRID), error);
    }
    // A revision record kept per sheet isn't a drawing's yet (`Drawing::check`), so a new row needs no sheet.
    let ran = edited.and_then(|()| {
        if out.add_row {
            app.run("drawing.revision.add", json!({"set": crate::revision_dialog::new_row(app, None)})).map(|added| {
                // The new row can be far from the button that made it: show it, ready to be described.
                if let Some(row) = added["row"].as_str() {
                    let at = if newest_on_top { 0 } else { rows.rows.len() };
                    ui_kit::Grid::edit(ui.ctx(), state, row, at, DESCRIPTION, String::new());
                }
            })
        } else if rows.turned {
            let newest_first = app.session.drawing("drawing.inspect").is_ok_and(|drawing| drawing.revisions_newest_first);
            app.run("drawing.set", json!({"revisions_newest_first": !newest_first})).map(drop)
        } else if let Some((row, date)) = dated {
            app.run("drawing.revision.edit", json!({"row": ids::encode(row), "set": {"date": date}})).map(drop)
        } else if let Some(row) = issue {
            app.run("drawing.revise", json!({"row": ids::encode(row)})).map(|_| ())
        } else if let Some(row) = removed {
            app.run("drawing.revision.delete", json!({"row": ids::encode(row)})).map(|_| ())
        } else {
            Ok(())
        }
    });
    if let Err(error) = ran {
        app.set_status(error, true);
    } else if let Some(why) = out.refused {
        // A cell the record's rule refused before anything was sent.
        app.set_status(why, true);
    } else if let Some(notice) = out.notice {
        app.set_status(notice, false);
    }
    overflow
}
