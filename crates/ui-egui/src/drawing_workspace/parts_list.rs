//! Parts List: placing a parts list on a sheet (`drawing.table.add`) and the tool card that edits
//! a placed one (`drawing.table.edit`). The card keeps what is typed in a draft, which the table's
//! own rule ([`Table::validate`]) checks whenever it changes; Apply and OK send what differs in one
//! edit, so each is one undo step. Columns added, removed, moved, headed or aligned with the Edit column
//! row are part of the draft too.
use serde_json::{Map, Value, json};
use solidcraft_engine::{
    doc::{
        drawing::{
            Sheet,
            table::{Corner, Kind, MassFormat, MassUnit, PARTS_LIST_FIELDS, Place, column_for_property, parts_list_field, shows_mass, with_columns},
        },
        ids,
    },
    geom::{
        Aabb2,
        cell::Part,
        table::{BALLOONED, Column, Heading, Table},
    },
};
use solidcraft_kernel::api::record::Vec2;
use solidcraft_kernel::points::point_distance;
use solidcraft_theme::Tokens;

use super::{Tool, close_panel, note::ALIGNS};
use crate::{
    SolveApp,
    drawing_parts_list_tool_panel::{self, ColumnEdit, ColumnFields, ColumnRows, ListFields, MassFields},
    drawing_sheet_page::OnScreen,
    ui_kit,
};

/// The panel's fields for one list, as typed.
pub(super) struct Draft {
    table: u64,
    /// The list as saved when the fields were filled: a change made elsewhere, such as an undo,
    /// fills them again.
    saved: Table,
    /// How the saved list shows a mass: like `saved`, a change made elsewhere fills the fields again.
    saved_mass: MassFormat,
    /// The mass unit's place in [`MassUnit::ALL`].
    mass_unit: usize,
    mass_decimals: usize,
    /// 0: the heading at the top; 1: at the bottom.
    heading: usize,
    row_height: String,
    /// The columns the list gets, in their order: the saved ones as changed here, without those
    /// removed, and the new ones.
    columns: Vec<ColumnDraft>,
    editing: Editing,
    /// The definition the fields make, or why they make none.
    checked: Result<Table, String>,
}

#[derive(Clone, PartialEq)]
struct ColumnDraft {
    /// Its name, heading, alignment and content; `shown` and `width` stand in for the rest.
    column: Column,
    shown: bool,
    width: String,
}

impl ColumnDraft {
    fn of(column: &Column) -> Self {
        ColumnDraft { column: column.clone(), shown: column.printed, width: column.width_mm.map_or_else(String::new, |w| w.to_string()) }
    }

    /// Whether the card lists it: the column only the editor reads ([`BALLOONED`]) stays as it is.
    fn listed(&self) -> bool {
        self.column.name != BALLOONED
    }

    /// What the card calls it: its heading, or its name when that is blank.
    fn label(column: &Column) -> &str {
        if column.heading.trim().is_empty() { &column.name } else { &column.heading }
    }
}

/// What the card's Edit column row is on.
#[derive(Default)]
enum Editing {
    #[default]
    Nothing,
    /// The column of this name.
    Column(String),
    New(NewColumn),
}

/// The column about to be added.
struct NewColumn {
    /// The fields it can show, read once, when New column is chosen.
    offered: Vec<Offer>,
    /// 0: none chosen yet; else the place in `offered`, from 1.
    property: usize,
    heading: String,
}

/// A field of a list's rows that a new column can show.
struct Offer {
    key: String,
    /// What the card calls it, and the heading a column of it starts with.
    label: String,
    heading: String,
}

/// The fields a new column can show: a list's own first, then the properties its parts have
/// (`fields`), without those one of `columns` already shows.
fn offers(columns: &[ColumnDraft], fields: Vec<String>) -> Vec<Offer> {
    let shown = |key: &str| columns.iter().any(|c| matches!(c.column.content.0.as_slice(), [Part::Field { key: field, .. }] if field == key));
    let own = PARTS_LIST_FIELDS.iter().map(|(key, heading, _)| Offer { key: (*key).into(), label: (*heading).into(), heading: (*heading).into() });
    let properties = fields.into_iter().filter(|key| parts_list_field(key).is_none()).map(|key| {
        // As a list's own headings read: "weld_process" is headed "WELD PROCESS".
        Offer { label: key.clone(), heading: key.replace('_', " ").to_uppercase(), key }
    });
    own.chain(properties).filter(|offer| !shown(&offer.key)).collect()
}

impl Draft {
    fn of(table: u64, saved: &Table, mass: MassFormat) -> Self {
        Draft {
            table,
            saved: saved.clone(),
            saved_mass: mass,
            mass_unit: MassUnit::ALL.iter().position(|unit| *unit == mass.unit).unwrap_or_default(),
            mass_decimals: usize::from(mass.decimals),
            heading: usize::from(saved.heading == Heading::Bottom),
            row_height: saved.row_height_mm.to_string(),
            columns: saved.columns.iter().map(ColumnDraft::of).collect(),
            editing: Editing::Nothing,
            checked: Ok(saved.clone()),
        }
    }

    /// The saved list with these fields, when the table's rules allow it. A column removed takes the
    /// cells typed over by hand and the text filters that name it along.
    fn definition(&self) -> Result<Table, String> {
        let column = |field: &ColumnDraft| -> Result<Column, String> {
            if !field.listed() {
                return Ok(field.column.clone());
            }
            let width_mm = if field.width.trim().is_empty() { None } else { Some(millimetres(&field.width)?) };
            Ok(Column { printed: field.shown, width_mm, ..field.column.clone() })
        };
        let mut table = with_columns(&self.saved, self.columns.iter().map(column).collect::<Result<_, _>>()?);
        table.heading = if self.heading == 1 { Heading::Bottom } else { Heading::Top };
        table.row_height_mm = millimetres(&self.row_height)?;
        table.validate().map_err(|e| e.to_string())?;
        Ok(table)
    }

    /// How the fields show a mass.
    fn mass(&self) -> MassFormat {
        MassFormat {
            unit: MassUnit::ALL.get(self.mass_unit).copied().unwrap_or(self.saved_mass.unit),
            decimals: u8::try_from(self.mass_decimals).unwrap_or(self.saved_mass.decimals),
        }
    }

    /// What is typed, to tell a change: a few short strings, so a copy each frame costs little.
    fn typed(&self) -> (usize, String, Vec<ColumnDraft>) {
        (self.heading, self.row_height.clone(), self.columns.clone())
    }

    /// What `drawing.table.edit` is given to make the saved list into `table`: the fields that differ.
    fn changes(&self, table: &Table) -> Map<String, Value> {
        let mut set = Map::new();
        if table.heading != self.saved.heading {
            set.insert("heading".into(), json!(table.heading));
        }
        if table.row_height_mm != self.saved.row_height_mm {
            set.insert("row_height_mm".into(), json!(table.row_height_mm));
        }
        if table.columns != self.saved.columns {
            set.insert("columns".into(), json!(table.columns));
        }
        if table.overrides != self.saved.overrides {
            set.insert("overrides".into(), json!(table.overrides));
        }
        if table.filter != self.saved.filter {
            set.insert("filter".into(), json!(table.filter));
        }
        if self.mass() != self.saved_mass {
            set.insert("list".into(), json!({"mass": self.mass()}));
        }
        set
    }

    /// Where the column named `name` stands.
    fn place_of(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.column.name == name)
    }

    /// The places of the listed columns before and after the one at `at`.
    fn beside(&self, at: usize) -> [Option<usize>; 2] {
        let listed = |i: &usize| self.columns.get(*i).is_some_and(ColumnDraft::listed);
        [(0..at).rev().find(listed), (at + 1..self.columns.len()).find(listed)]
    }

    /// Where the Edit column row is among its options: 0 for none, then the listed columns, then a new one.
    fn edited(&self) -> usize {
        let mut listed = self.columns.iter().filter(|c| c.listed());
        match &self.editing {
            Editing::Nothing => 0,
            Editing::Column(name) => listed.position(|c| c.column.name == *name).map_or(0, |at| at + 1),
            Editing::New(_) => listed.count() + 1,
        }
    }

    /// Puts the Edit column row on its option `on`. `fields` reads the names of the fields the
    /// list's rows have, only for a new column.
    fn edit(&mut self, on: usize, fields: impl FnOnce() -> Vec<String>) {
        let mut listed = self.columns.iter().filter(|c| c.listed());
        self.editing = match on.checked_sub(1) {
            None => Editing::Nothing,
            Some(at) => match listed.nth(at) {
                Some(column) => Editing::Column(column.column.name.clone()),
                None => Editing::New(NewColumn { offered: offers(&self.columns, fields()), property: 0, heading: String::new() }),
            },
        };
    }

    /// Adds the new column after the listed ones, printed and as wide as its text, and edits it.
    fn add(&mut self) {
        let Editing::New(new) = &self.editing else { return };
        let Some(offer) = new.property.checked_sub(1).and_then(|at| new.offered.get(at)) else { return };
        // A list's own field put back keeps its name. A property's name is none the saved list has either,
        // so it never picks up what was typed over the cells of a column removed.
        let own = parts_list_field(&offer.key).filter(|column| self.place_of(&column.name).is_none());
        let mut column = own.unwrap_or_else(|| {
            let taken: Vec<&str> = self.columns.iter().map(|c| &c.column).chain(&self.saved.columns).map(|c| c.name.as_str()).collect();
            column_for_property(&offer.key, &new.heading, &taken)
        });
        column.heading = new.heading.trim().to_owned();
        let at = self.columns.iter().rposition(ColumnDraft::listed).map_or(0, |last| last + 1);
        self.editing = Editing::Column(column.name.clone());
        self.columns.insert(at, ColumnDraft::of(&column));
    }
}

/// A typed length in millimetres ("9" or "9 mm"): a finite number only. The revision tag's card
/// reads its size with it too.
pub(super) fn millimetres(text: &str) -> Result<f64, String> {
    let text = text.trim();
    let number = text.strip_suffix("mm").unwrap_or(text).trim();
    number.parse::<f64>().ok().filter(|value| value.is_finite()).ok_or_else(|| tr!("ui.drawing_parts_list.number").to_owned())
}

/// The Parts List tool's own card ([`drawing_parts_list_tool_panel`]). While placing, it says how
/// to place a list, and Finish puts the tool down. For list `selected` it shows the list's fields:
/// Apply and OK send what differs in one edit, so each is one undo step, and OK closes the card;
/// Cancel and Esc close it and leave the list as it is.
pub(super) fn card(app: &mut SolveApp, ctx: &egui::Context, selected: Option<u64>) {
    let title = Tool::PartsList(selected).title();
    let saved = selected.and_then(|id| {
        let drawing = app.session.drawing("drawing.inspect").ok()?;
        let table = drawing.tables.by_id(id)?;
        let Kind::PartsList(list) = &table.kind else { return None };
        Some((id, table.table.clone(), list.mass, list.hardware))
    });
    let Some((id, saved, mass, hardware)) = saved else {
        // Placing, or an undo took the list away: nothing to edit, and the fields typed for it are
        // forgotten, so a redo that brings it back shows it as saved.
        app.drawing_workspace.parts_list = None;
        // Finish, Escape or the close button: each list was made at its click.
        if drawing_parts_list_tool_panel::placing(app, ctx, title, selected.is_none()).is_some() {
            close_panel(app);
        }
        return;
    };
    let unchanged = |d: &Draft| d.table == id && d.saved == saved && d.saved_mass == mass;
    let mut draft = match app.drawing_workspace.parts_list.take() {
        Some(draft) if unchanged(&draft) => draft,
        // Applied, or changed elsewhere: the column being edited stays the one.
        Some(Draft { table, editing: editing @ Editing::Column(_), .. }) if table == id => Draft { editing, ..Draft::of(id, &saved, mass) },
        _ => Draft::of(id, &saved, mass),
    };
    let typed = draft.typed();
    let model = app.session.doc.name.clone();
    // The box changes the list at once, as it did before the card had fields (PR 20112): its own
    // undo step, outside Cancel, Apply and OK.
    let mut ticked = hardware;
    let mut renumber = false;
    let was_on = draft.edited();
    let mut on = was_on;
    let weighed = shows_mass(draft.columns.iter().map(|c| &c.column));
    // The column being edited, as this frame shows it: its place, heading and alignment.
    let edited = if let Editing::Column(name) = &draft.editing { draft.place_of(name) } else { None };
    let beside = edited.map_or([None, None], |at| draft.beside(at));
    let edited_column = edited.and_then(|at| draft.columns.get(at)).map(|c| &c.column);
    let mut column_heading = edited_column.map_or_else(String::new, |column| column.heading.clone());
    let mut align = edited_column.and_then(|column| ALIGNS.iter().position(|(align, ..)| *align == column.align)).unwrap_or_default();
    let aligns = ALIGNS.map(|(_, _, key, _)| solidcraft_ui_text::tr_by_id(key));
    let [mut up, mut down, mut remove, mut add] = [false; 4];
    let was_property = if let Editing::New(new) = &draft.editing { new.property } else { 0 };
    let mut options = vec![tr!("Choose…")];
    let mut columns = Vec::new();
    for ColumnDraft { column, shown, width } in draft.columns.iter_mut().filter(|c| c.listed()) {
        let column: &Column = column;
        options.push(ColumnDraft::label(column));
        columns.push(ColumnFields { name: &column.name, heading: ColumnDraft::label(column), shown, width });
    }
    options.push(tr!("ui.drawing_parts_list.new_column"));
    let mut properties = vec![tr!("Choose…")];
    let rows = match &mut draft.editing {
        Editing::New(NewColumn { offered, property, heading }) => {
            properties.extend(offered.iter().map(|offer| offer.label.as_str()));
            ColumnRows::New { properties: &properties, property, heading, add: &mut add }
        }
        Editing::Column(_) if edited.is_some() => ColumnRows::Column {
            heading: &mut column_heading,
            aligns: &aligns,
            align: &mut align,
            can_move: beside.map(|column| column.is_some()),
            up: &mut up,
            down: &mut down,
            remove: &mut remove,
        },
        _ => ColumnRows::Nothing,
    };
    let list = ListFields {
        model: &model,
        heading: &mut draft.heading,
        row_height: &mut draft.row_height,
        columns,
        edit: ColumnEdit { options, on: &mut on, rows },
        mass: weighed.then_some(MassFields { unit: &mut draft.mass_unit, decimals: &mut draft.mass_decimals }),
        hardware: &mut ticked,
        renumber: &mut renumber,
        refused: draft.checked.as_ref().err().map(String::as_str),
    };
    let answer = drawing_parts_list_tool_panel::editing(app, ctx, title, list);
    if on != was_on {
        draft.edit(on, || solidcraft_engine::cmd::drawing_table_field_names(&app.session, id));
    } else if add {
        draft.add();
    } else if let Some(at) = edited {
        if let Some(ColumnDraft { column, .. }) = draft.columns.get_mut(at) {
            column.heading = column_heading;
            column.align = ALIGNS.get(align).map_or(column.align, |(align, ..)| *align);
        }
        let [before, after] = beside;
        if let Some(to) = before.filter(|_| up).or(after.filter(|_| down)) {
            draft.columns.swap(at, to);
        } else if remove {
            draft.columns.remove(at);
            draft.editing = Editing::Nothing;
        }
    } else if let Editing::New(new) = &mut draft.editing
        && new.property != was_property
    {
        // The heading starts as the field's own; it can be typed over before the column is added.
        new.heading = new.property.checked_sub(1).and_then(|at| new.offered.get(at)).map_or_else(String::new, |offer| offer.heading.clone());
    }
    if draft.typed() != typed {
        draft.checked = draft.definition();
    }
    if ticked != hardware
        && let Err(error) = app.run("drawing.table.edit", json!({"table": ids::encode(id), "set": {"list": {"press_in_hardware": ticked}}}))
    {
        app.set_status(error, true);
    }
    // Renumber runs the command the list's own menu runs, with the same table: its own undo step, outside
    // Cancel, Apply and OK. A refusal goes to the status line, as for any command run.
    if renumber {
        let _ = app.run("drawing.parts_list.renumber", json!({"table": ids::encode(id)}));
    }
    match answer {
        Some(ui_kit::Action::Cancel) => {
            close_panel(app);
        }
        Some(action @ (ui_kit::Action::Ok | ui_kit::Action::Apply)) => {
            let set = draft.checked.as_ref().map(|table| draft.changes(table)).unwrap_or_default();
            app.drawing_workspace.parts_list = Some(draft);
            if !set.is_empty()
                && let Err(error) = app.run("drawing.table.edit", json!({"table": ids::encode(id), "set": set}))
            {
                // The card stays open with what was typed, and the status says why.
                app.set_status(error, true);
            } else if action == ui_kit::Action::Ok {
                close_panel(app);
            }
        }
        _ => app.drawing_workspace.parts_list = Some(draft),
    }
}

/// The placing tool at paper point `point` of `sheet`: a mark where the list's corner goes, on a
/// corner of the sheet's drawing space when the point is within `band` millimetres of one. A click
/// places the list there, anchored to that corner or free, and opens its panel.
pub(crate) fn on_sheet(app: &mut SolveApp, painter: &egui::Painter, at: OnScreen, sheet: &Sheet, point: Vec2, band: f64, clicked: bool) {
    // The space anchored lists sit in: the drawing border's inside, or the paper without one.
    let snapped = sheet.drawing_space().ok().and_then(|space| snap(space, point, band));
    let (corner, mark) = snapped.unwrap_or((Corner::TopLeft, point));
    paint_mark(painter, at.screen(mark), corner, snapped.is_some());
    if !clicked {
        return;
    }
    let place = match snapped {
        Some((corner, _)) => Place::Anchor { corner, offset_mm: [0.0, 0.0] },
        None => Place::At([point.x, point.y]),
    };
    match app.run("drawing.table.add", json!({"sheet": ids::encode(sheet.id), "kind": "parts_list", "set": {"place": place}})) {
        Ok(reply) => match reply["table"].as_str().and_then(ids::decode) {
            Some(id) => super::edit_object(app, "parts_list", id),
            None => {
                close_panel(app);
            }
        },
        Err(error) => app.set_status(error, true),
    }
}

/// The corner of `space` nearest `point`, if it is within `band`. The distance is the kernel's
/// ([`point_distance`] in the sheet's plane); a point it refuses is near no corner.
fn snap(space: Aabb2, point: Vec2, band: f64) -> Option<(Corner, Vec2)> {
    [
        (Corner::TopLeft, Vec2::new(space.min.x, space.max.y)),
        (Corner::TopRight, space.max),
        (Corner::BottomLeft, space.min),
        (Corner::BottomRight, Vec2::new(space.max.x, space.min.y)),
    ]
    .into_iter()
    .filter_map(|(corner, at)| Some((corner, at, point_distance([at.x, at.y, 0.0], [point.x, point.y, 0.0]).ok()?.value)))
    .filter(|(_, _, distance)| *distance <= band)
    .min_by(|a, b| a.2.total_cmp(&b.2))
    .map(|(corner, at, _)| (corner, at))
}

/// Two short lines from `at` along the edges a list grows along from its `corner`; thicker, with a
/// dot, when the corner snapped.
fn paint_mark(painter: &egui::Painter, at: egui::Pos2, corner: Corner, snapped: bool) {
    let t = Tokens::get();
    // Screen y grows down: a list anchored at a top corner grows down the screen.
    let (right, down) = match corner {
        Corner::TopLeft => (1.0, 1.0),
        Corner::TopRight => (-1.0, 1.0),
        Corner::BottomLeft => (1.0, -1.0),
        Corner::BottomRight => (-1.0, -1.0),
    };
    let stroke = egui::Stroke::new(if snapped { t.space_2 } else { 1.0 }, t.accent);
    painter.line_segment([at, at + egui::vec2(right * t.space_16, 0.0)], stroke);
    painter.line_segment([at, at + egui::vec2(0.0, down * t.space_16)], stroke);
    if snapped {
        painter.circle_filled(at, t.space_4, t.accent);
    }
}
