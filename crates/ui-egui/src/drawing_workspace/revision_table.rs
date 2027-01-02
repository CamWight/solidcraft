//! A revision table's editor, in its own window ([`super::table_window`]) (#18983): the drawing's
//! revision rows in the kit's grid, each gesture run at once as one undo step. A committed cell, a
//! paste or a fill is one `drawing.revision.edit` for each row it touches, and a paste below the last
//! row adds rows with their texts (`drawing.revision.add`); [`SolveApp::run_as_one`] makes them one
//! step. The add-row control adds the next revision, and a row's Remove runs
//! `drawing.revision.delete`, after a question for a row that was issued. Its Issue runs `drawing.revise`
//! (#38702): the drawing keeps a copy of the row as it reads then, and the row says that it is issued, or that
//! it has changed since. What the drawing refuses is said on the status line in its own words.
use std::borrow::Cow;

use serde_json::{Map, Value, json};
use solidcraft_engine::{
    doc::{drawing::table::Kind, ids},
    geom::{
        cell::PaperText,
        date::{self, DateFormat},
        revision::{Field, RevisionRecord, RevisionRow},
    },
};

use crate::{
    SolveApp, revision_dialog,
    ui_kit::{self, CellKind, Edit, GridColumn, GridSource, RowRef},
};

/// The grid's id: its state, and its cells' handles (`grid:drawing_revision_rows:{row}:{column}`).
const GRID: &str = "drawing_revision_rows";
/// Row controls at the edges, texts in the middle: Shown first, the five texts ([`Field::ALL`]),
/// whether it is issued, then the row's Remove last. The window widens to show them all ([`super::table_window`]).
const SHOWN: usize = 0;
const TEXTS: usize = 1;
const ISSUED: usize = TEXTS + Field::ALL.len();
const ACTIONS: usize = ISSUED + 1;

/// `drawing.revision.edit`'s warning for an issued row. The window doesn't repeat it: the row says that it changed since
/// issue, in the app's language, and its tip shows the copy.
const COPY_KEPT: &str = "its issued copy keeps what it read";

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

/// A text's heading in the window: `printed`, as the table prints it in a drawing in `language`, unless that is the
/// one every new table starts with, which the window says in its own words.
fn heading(field: Field, printed: &PaperText, language: &str) -> String {
    let starts_with = Kind::Revision.default_table().columns.iter().any(|column| column.name == field.key() && column.heading == *printed);
    if !starts_with {
        return solidcraft_engine::paper_words::resolve(language, printed).into_owned();
    }
    let word = match field {
        Field::Revision => tr!("ui.drawing_revision_table.rev"),
        Field::Description => tr!("revision.description"),
        Field::Designer => tr!("revision.drawn"),
        Field::Checker => tr!("revision.checked"),
        Field::Date => tr!("revision.date"),
    };
    word.to_owned()
}

/// The rows a revision table lists, for the grid: hidden ones too, since Shown is how a row is
/// hidden or shown again.
struct Rows<'a> {
    record: &'a RevisionRecord,
    rows: Vec<&'a RevisionRow>,
    /// Each text's heading ([`heading`]).
    headings: [String; Field::ALL.len()],
    /// Each text column's width: its heading or its longest text. Description's is its narrowest;
    /// it takes the rest of the window.
    floors: [f32; Field::ALL.len()],
    /// Issued's width: its longest words or its button.
    issued_floor: f32,
    /// The grid's width on screen, and the row with the keyboard's cell: a row shows its Remove while the pointer is
    /// on it or the keyboard in it.
    across: egui::Rangef,
    keyboard: Option<(usize, usize)>,
    /// The row whose Remove was pressed this frame, and the one whose Issue was.
    removed: Option<u64>,
    issue: Option<u64>,
    /// A row's date picked or typed in its calendar this frame.
    dated: Option<(u64, String)>,
    /// How the drawing shows a day (#22084): the grid shows its dates as the sheet prints them.
    dates: DateFormat,
}

impl GridSource for Rows<'_> {
    fn columns(&self) -> Vec<GridColumn> {
        let mut columns = vec![GridColumn::new("shown", tr!("ui.drawing_revision_table.shown"), 0.6, CellKind::Check)];
        // The other texts are fixed at their content (weight 0: the larger of the heading and the
        // floor). Description is the one flexible column, so it takes all the width they leave.
        columns.extend(Field::ALL.iter().zip(&self.headings).zip(self.floors).map(|((field, heading), floor)| {
            match field {
                Field::Description => GridColumn::new(field.key(), heading, 1.0, CellKind::Text).flex().min_content_width(floor).edit_on_click(),
                // A date is text, typed (F2 or typing), pasted and filled as before; a click opens its
                // calendar ([`GridSource::draw`]) instead of the editor.
                Field::Date => GridColumn::new(field.key(), heading, 0.0, CellKind::Text).min_content_width(floor),
                _ => GridColumn::new(field.key(), heading, 0.0, CellKind::Text).min_content_width(floor).edit_on_click(),
            }
        }));
        columns.push(GridColumn::new("issued", tr!("ui.drawing_revision_table.issued"), 0.0, CellKind::Custom).min_content_width(self.issued_floor));
        columns.push(GridColumn::new("actions", "", 0.0, CellKind::Custom).min_content_width(ui_kit::table_row_height() * 1.2));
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
            Some(Field::Date) => date::shown(&r.date, self.dates),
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
        Some(Cow::Borrowed(tr!("ui.drawing_revision_table.add_row")))
    }

    fn draw(&mut self, ui: &mut egui::Ui, row: usize, col: usize) -> Option<egui::Response> {
        let r = *self.rows.get(row)?;
        if field(col) == Some(Field::Date) {
            let text = date::shown(&r.date, self.dates);
            let selected = revision_dialog::selected(self.dates, &text);
            let today = revision_dialog::to_calendar(revision_dialog::today());
            let key = format!("revision_date:{}", ids::encode(r.id));
            let (response, picked) = ui_kit::calendar::cell(ui, &text, &key, selected, today);
            // Only the row picked in: the other rows' cells, drawn after it, leave it be.
            let entered = picked.and_then(|picked| match picked {
                ui_kit::calendar::Picked::Day(day) => revision_dialog::from_calendar(day).map(|day| revision_dialog::written(self.dates, day)),
                ui_kit::calendar::Picked::Typed(text) => Some(text),
            });
            if let Some(text) = entered {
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
                        let issue = ui_kit::button(ui, tr!("ui.drawing_revision_table.issue"), ui_kit::Button::Small);
                        crate::scenario::publish_target(&format!("drawing:revision:issue:{id}"), issue.rect);
                        if issue.clicked() || pressed(ui) {
                            self.issue = Some(r.id);
                        }
                        issue.on_hover_text(tr!("ui.drawing_revision_table.issue_hint"))
                    }
                    Standing::Issued => ui_kit::cell_status(ui, tr!("ui.drawing_revision_table.issued"), ui_kit::CheckStatus::Ok),
                    Standing::Changed => {
                        let was = copy_of(self.record, r.id).map(reads).unwrap_or_default();
                        let says = crate::tr!("ui.drawing_revision_table.issued_as", was = &was);
                        ui_kit::cell_status(ui, tr!("ui.drawing_revision_table.changed"), ui_kit::CheckStatus::Warning).on_hover_text(says)
                    }
                };
                Some(shown)
            }
            ACTIONS => {
                let on_row = egui::Rect::from_x_y_ranges(self.across, ui.max_rect().y_range());
                let shows = ui.ctx().rect_contains_pointer(ui.layer_id(), on_row)
                    || self.keyboard.is_some_and(|(at, _)| at == row)
                    || ui.input(egui::InputState::has_touch_screen);
                // Out of sight it still takes its place and its press: a click there is on its row, which shows it.
                let remove = ui
                    .scope(|ui| {
                        ui.set_opacity(if shows { 1.0 } else { 0.0 });
                        ui_kit::bin_button(ui, tr!("ui.drawing_revision_table.remove"))
                    })
                    .inner;
                crate::scenario::publish_handle(&format!("drawing:revision:remove:{}", ids::encode(r.id)), remove.rect.center());
                if shows {
                    crate::scenario::publish_rect(&format!("drawing:revision:remove_shown:{}", ids::encode(r.id)), remove.rect);
                }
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

/// Whether a cell of the revision grid is being edited, as the kit's grid records it.
pub(super) fn editing(ctx: &egui::Context) -> bool {
    ui_kit::Grid::editing(ctx, ui_kit::Grid::state_of(GRID)).is_some()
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
        let headings = Field::ALL.map(|field| {
            let column = columns.iter().find(|column| column.name == field.key());
            column.map_or_else(|| field.key().to_owned(), |column| heading(field, &column.heading, &drawing.language))
        });
        Some((drawing.revisions.clone(), placed.map(|placed| placed.sheet).or(shown), headings, drawing.dates))
    });
    // The window shows a table an undo took away as gone ([`super::table_window::show`]).
    let Some((record, sheet, headings, dates)) = found else { return 0.0 };
    // A record kept per sheet lists each sheet's own rows.
    let scope = if record.per_sheet { sheet } else { None };
    let rows: Vec<&RevisionRow> = record.rows().iter().filter(|r| r.sheet == scope).collect();
    // Every word of the grid is in the window's language already. Read as an English label again, German's "Datum",
    // its date, is GD&T's datum, "Bezug".
    let labels = solidcraft_ui_text::resolved_labels();
    // Each text column shows its heading and its longest text in full, so nothing is cut off; one
    // very long text stops at its widest and elides, so it can't push the other columns away.
    let card = solidcraft_theme::Tokens::get().form_card_width;
    let floors: [f32; Field::ALL.len()] = std::array::from_fn(|i| {
        let heading = headings.get(i).map_or(0.0, |heading| ui_kit::ContentWidth::label(ui, heading));
        let field = Field::ALL.get(i).copied();
        let key = field.map_or("", Field::key);
        let shown = |text: &str| match field {
            Some(Field::Date) => ui_kit::ContentWidth::quiet_cell_text(ui, &date::shown(text, dates)),
            _ => ui_kit::ContentWidth::quiet_cell_text(ui, text),
        };
        let text = rows.iter().filter_map(|r| r.field(key)).map(shown).fold(0.0, f32::max);
        match field {
            Some(Field::Description) => heading.max(text.clamp(card * DESCRIPTION_CARDS.0, card * DESCRIPTION_CARDS.1)),
            _ => heading.max(text.min(TEXT_WIDEST)),
        }
    });
    let words = [tr!("ui.drawing_revision_table.issued"), tr!("ui.drawing_revision_table.changed")];
    let issued_floor = words.map(|words| ui_kit::cell_status_width(ui, words)).into_iter().fold(0.0, f32::max);
    let issued_floor = issued_floor.max(ui_kit::ContentWidth::button(ui, tr!("ui.drawing_revision_table.issue")));
    let state = ui_kit::Grid::state_of(GRID);
    let keys_here = ui_kit::grid_has_keyboard(ui.ctx()) || editing(ui.ctx());
    // One cell alone: a range of cells holds no button to press.
    let one_cell = |(top, bottom, left, right): (usize, usize, usize, usize)| (top == bottom && left == right).then_some((top, left));
    let keyboard = ui_kit::Grid::selection(ui.ctx(), state).filter(|_| keys_here).and_then(one_cell);
    let across = ui.max_rect().x_range();
    let mut rows = Rows { record: &record, rows, headings, floors, issued_floor, across, keyboard, removed: None, issue: None, dated: None, dates };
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
    let edited = app.run_as_one_with_replies(&steps).map(|replies| say_warnings(app, dates, &steps, &replies));
    if let Err(error) = &edited {
        ui_kit::Grid::refuse(ui.ctx(), ui_kit::Grid::state_of(GRID), error);
    }
    // A revision record kept per sheet isn't a drawing's yet (`Drawing::check`), so a new row needs no sheet.
    // A refusal keeps the command that refused it, for the status line to name the tool.
    let edited = edited.map_err(|error| (steps.first().map_or("drawing.revision.edit", |(command, _)| *command), error));
    let ran = edited.and_then(|()| {
        if out.add_row {
            app.run("drawing.revision.add", json!({"set": revision_dialog::new_row(app, None)}))
                .map(|_| ())
                .map_err(|error| ("drawing.revision.add", error))
        } else if let Some((row, date)) = dated {
            let edit = [("drawing.revision.edit", json!({"row": ids::encode(row), "set": {"date": date}}))];
            app.run_as_one_with_replies(&edit)
                .map(|replies| say_warnings(app, dates, &edit, &replies))
                .map_err(|error| ("drawing.revision.edit", error))
        } else if let Some(row) = issue {
            app.run("drawing.revise", json!({"row": ids::encode(row)})).map(|_| ()).map_err(|error| ("drawing.revise", error))
        } else if let Some(row) = removed {
            app.run("drawing.revision.delete", json!({"row": ids::encode(row)})).map(|_| ()).map_err(|error| ("drawing.revision.delete", error))
        } else {
            Ok(())
        }
    });
    if let Err((command, error)) = ran {
        super::say_refused(app, command, &error);
    } else if let Some(why) = out.refused {
        // A cell the record's rule refused before anything was sent.
        app.set_status(why, true);
    } else if let Some(notice) = out.notice {
        app.set_status(notice, false);
    }
    overflow
}

/// Says on the status line what the rows' `edits` that have run warn of in their `replies`, each thing once. A date that
/// isn't one day in the drawing's format is kept as typed (#22084), which is said in the app's language in place of the
/// engine's own words. What the rows show themselves ([`COPY_KEPT`]) is left out.
fn say_warnings(app: &mut SolveApp, dates: DateFormat, edits: &[(&str, Value)], replies: &[Value]) {
    let kept = edits.iter().filter_map(|(_, params)| revision_dialog::kept_as_typed(dates, params["set"]["date"].as_str()?));
    let given = replies.iter().filter_map(|reply| reply["warnings"].as_array()).flatten().filter_map(Value::as_str);
    let others = given.filter(|warning| !warning.starts_with("`date`:") && *warning != COPY_KEPT).map(crate::i18n::tr_diagnostic);
    let mut warnings: Vec<String> = Vec::new();
    for warning in kept.chain(others) {
        if !warnings.contains(&warning) {
            warnings.push(warning);
        }
    }
    if !warnings.is_empty() {
        // A date reads as it was typed here: each text is translated already.
        app.set_localized_status(warnings.join("; "), false);
    }
}
