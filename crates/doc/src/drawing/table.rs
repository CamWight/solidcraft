//! A drawing's saved tables (#3874): a parts list or a revision table on one of its sheets. The
//! record says what the table lists, how it reads ([`Table`]) and where it sits; its rows are never
//! saved, so it reads the design and the revision record as they are when it is drawn.
//!
//! - **A parts list** lists one bill of materials view of a component of the drawing's design,
//!   with the options [`crate::bom::ItemNumbers`] saves. Its source is checked against the
//!   drawing's sources; a component deleted since is for what draws it to report.
//!   [`PartsList::rows`] gives a list's rows as a table reads them.
//! - **Where it sits** is a corner of the sheet's drawing space with an offset, so a change of
//!   paper takes it along and moves nothing else, or a free place on paper.
//!
//! The rules, beside the record's: a table is on one of the drawing's sheets; its definition keeps
//! [`Table::validate`]; its place is on paper ([`is_paper_coordinate`]); at most [`MAX_TABLES`],
//! listed by id.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use solidcraft_geom::cell::{Content, Format, HAlign, Part, Source};
use solidcraft_geom::drawing_view::is_paper_coordinate;
use solidcraft_geom::paper::MAX_SIDE_MM;
use solidcraft_geom::table::{self, BALLOONED, Column, Filter, Heading, Table};

use super::by_id::Record;
use super::{Drawing, SheetComponent, require};
use crate::assembly::BomType;
use crate::bom::{self, Bom, Group, Mass, Quantity, Request, View};
use crate::display_units::{NumberFormat, format_number, length_number_in, unit_scale};
use crate::{DocError, Result, ids};

/// The most tables a drawing may have.
pub const MAX_TABLES: usize = 1_000;
/// The most decimals a mass may show.
pub const MAX_MASS_DECIMALS: u8 = 6;
/// The field a row keeps its mass in, and the heading its column starts with.
const MASS: (&str, &str) = ("mass", "MASS");

/// A table on a sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetTable {
    #[serde(with = "crate::ids")]
    pub id: u64,
    /// The sheet it is on.
    #[serde(with = "crate::ids")]
    pub sheet: u64,
    pub kind: Kind,
    pub table: Table,
    pub place: Place,
}

impl SheetTable {
    /// Its definition as the sheet draws it: as saved, but for a parts list that names its mass unit, whose
    /// MASS heading reads `MASS (kg)`. It is worked out here and never saved, so it always says the unit the
    /// cells are in. Only the heading the column started with changes: one the user typed stays.
    pub fn drawn(&self) -> Cow<'_, Table> {
        let Kind::PartsList(PartsList { mass, mass_unit_in_heading: true, .. }) = &self.kind else { return Cow::Borrowed(&self.table) };
        let (field, heading) = MASS;
        let starts_as_mass = |column: &Column| {
            column.heading == heading && matches!(column.content.0.as_slice(), [Part::Field { source: Source::Row, key, .. }] if key == field)
        };
        let mut table = Cow::Borrowed(&self.table);
        if self.table.columns.iter().any(starts_as_mass) {
            for column in table.to_mut().columns.iter_mut().filter(|column| starts_as_mass(column)) {
                column.heading = format!("{heading} ({})", mass.unit.symbol());
            }
        }
        table
    }
}

/// Whether one of `columns` shows a row's mass, which is what makes a parts list weigh its parts.
pub fn shows_mass<'a>(columns: impl IntoIterator<Item = &'a Column>) -> bool {
    columns.into_iter().flat_map(|column| &column.content.0).any(|part| matches!(part, Part::Field { key, .. } if key == MASS.0))
}

/// What a table lists.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Kind {
    PartsList(PartsList),
    /// The drawing's revision rows ([`Drawing::revisions`]).
    Revision,
}

/// The bill of materials view a parts list lists, in the words [`crate::bom::ItemNumbers`] saves.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartsList {
    /// The component listed (0: the design). Absent in a template, until its design is chosen.
    #[serde(default = "unbound", skip_serializing_if = "is_unbound")]
    pub of: SheetComponent,
    #[serde(default, rename = "levels")]
    pub view: View,
    #[serde(default, rename = "group_by")]
    pub group: Group,
    #[serde(default, rename = "group_children", skip_serializing_if = "std::ops::Not::not")]
    pub fold: bool,
    #[serde(default, rename = "show_purchased_contents", skip_serializing_if = "std::ops::Not::not")]
    pub purchased_contents: bool,
    #[serde(default)]
    pub mass: MassFormat,
    /// The MASS heading names the unit ([`SheetTable::drawn`]). A new list does; a drawing saved without it
    /// keeps the heading it has, so what it prints doesn't change.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mass_unit_in_heading: bool,
    /// One more row for each kind of press-in hardware (a self-clinching nut, stud or standoff) in
    /// the parts listed (#20112). A drawing saved without it lists none, as it always did.
    #[serde(default, rename = "press_in_hardware", skip_serializing_if = "std::ops::Not::not")]
    pub hardware: bool,
}

fn unbound() -> SheetComponent {
    SheetComponent::UNBOUND
}

fn is_unbound(of: &SheetComponent) -> bool {
    *of == SheetComponent::UNBOUND
}

/// How a parts list shows a mass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MassFormat {
    pub unit: MassUnit,
    pub decimals: u8,
}

impl Default for MassFormat {
    fn default() -> Self {
        MassFormat { unit: MassUnit::Kg, decimals: 2 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MassUnit {
    G,
    Kg,
    Lb,
}

impl MassUnit {
    /// Every unit, in the order a list of them reads.
    pub const ALL: &'static [MassUnit] = &[MassUnit::G, MassUnit::Kg, MassUnit::Lb];

    /// Its symbol, the same in every language.
    pub fn symbol(self) -> &'static str {
        match self {
            MassUnit::G => "g",
            MassUnit::Kg => "kg",
            MassUnit::Lb => "lb",
        }
    }
}

/// Where a table sits.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Place {
    /// The table's `corner` at that corner of the sheet's drawing space, moved by `offset_mm`.
    Anchor {
        corner: Corner,
        #[serde(default)]
        offset_mm: [f64; 2],
    },
    /// Its outline's top left, in millimetres from the sheet's lower-left corner.
    At([f64; 2]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl PartsList {
    /// The list as the bill of materials asks for it, unweighed.
    pub fn request(&self) -> Request {
        Request {
            source: self.of.component,
            view: self.view,
            group: self.group,
            fold: self.fold,
            mass: false,
            purchased_contents: self.purchased_contents,
            suppressed_parts: false,
        }
    }

    /// Each row of `list` as a table reads it, each followed by the rows listed under it, with its
    /// values formatted. A length is shown in `units`. A value the row doesn't have is left out, so the
    /// cell shows [`solidcraft_geom::cell::MISSING`]: a mass not weighed or not known, or a quantity that doesn't add up.
    pub fn rows(&self, list: &Bom, units: &str) -> Vec<table::Row> {
        self.rows_with(list, units, NumberFormat::default(), &[])
    }

    /// [`PartsList::rows`], then, when the list shows press-in hardware, a row for each of
    /// `hardware` (what [`bom::Tree::press_in_hardware`] counts in the parts listed): a purchased
    /// part named by its kind and thread, with the catalogue part id as its part number. A mass and a length
    /// are written in the drawing's `number` format, but keep their trailing zeros: the decimals the list
    /// asks for always show.
    pub fn rows_with(&self, list: &Bom, units: &str, number: NumberFormat, hardware: &[bom::HardwareCount]) -> Vec<table::Row> {
        let number = NumberFormat { trailing_zeros: true, ..number };
        let row = |(item, row): (Vec<u32>, &bom::Row)| {
            // Free properties first, so that none takes the place of a value below.
            let mut fields = row.properties.clone();
            // These two are left out when the row has none, so a property of the name must not stay.
            fields.remove("quantity");
            fields.remove("mass");
            let values = [
                ("item", bom::item_text(&item)),
                ("part_number", row.part_number.clone()),
                ("name", row.names.join("; ")),
                ("description", row.description.clone()),
                ("revision", row.revision.clone()),
                ("material", row.materials.join("; ")),
                ("count", row.count.to_string()),
            ];
            fields.extend(values.map(|(key, value)| (key.to_string(), value)));
            // A column named `finish` (a list starts without one; the editor adds it) shows the part's
            // finish; without one the free property of that name (already in `fields`) shows, as it always did.
            if !row.finish.is_empty() {
                fields.insert("finish".to_string(), row.finish.clone());
            }
            // In one of the row it is listed under, as a list reads; `count` has them all.
            let quantity = match row.each_quantity.unwrap_or(row.quantity) {
                Quantity::Count => Some(row.each.to_string()),
                Quantity::Pieces(n) => Some(n.to_string()),
                Quantity::Length(mm) => Some(format!("{} {}", length_number_in(mm, units, 2, number), unit_scale(units).1)),
                Quantity::Unknown(_) => None,
            };
            let values = [("quantity", quantity), ("mass", self.mass.text(row.mass, number))];
            fields.extend(values.into_iter().filter_map(|(key, value)| Some((key.to_string(), value?))));
            let kind = if row.assembly { table::RowKind::Assembly } else { table::RowKind::Part };
            table::Row { key: row.key.text(), kind, purchased: row.bom_type == BomType::Purchased, fields }
        };
        let mut rows: Vec<table::Row> = list.rows_deep().into_iter().map(row).collect();
        if self.hardware {
            rows.extend(hardware.iter().map(hardware_row));
        }
        rows
    }
}

/// The row of one kind of press-in hardware: its key is stable (`hardware:nut.m5`, a length after a
/// colon in millimetres), so a row's overrides stay with it.
fn hardware_row(h: &bom::HardwareCount) -> table::Row {
    use crate::hardware_catalog::HardwareKind;
    let shown = match h.kind {
        HardwareKind::Nut => "Self-clinching nut",
        HardwareKind::FlushNut => "Flush nut",
        HardwareKind::Stud => "Stud",
        HardwareKind::Standoff => "Standoff",
    };
    let length = h.length.filter(|_| h.kind.has_length());
    let description = match length {
        // The catalogue size is part of the metric designation (M4 × 10 mm), so it reads as the
        // nominal millimetres whatever the drawing's units, with no trailing zeros.
        Some(mm) => format!("{} \u{d7} {} mm", h.thread, (mm * 1000.0).round() / 1000.0),
        None => h.thread.clone(),
    };
    let key = match length {
        // To the micrometre, written the shortest way: 10 mm is `10`.
        Some(mm) => format!("hardware:{}:{}", h.part, (mm * 1000.0).round() / 1000.0),
        None => format!("hardware:{}", h.part),
    };
    let count = h.count.to_string();
    let fields = [
        ("name", format!("{shown} {}", h.thread)),
        ("description", description),
        ("part_number", h.part.clone()),
        ("quantity", count.clone()),
        ("count", count),
    ];
    table::Row { key, kind: table::RowKind::Part, purchased: true, fields: fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect() }
}

impl MassFormat {
    /// A mass as this format shows it, written in `number`, without its unit: a new list's heading says that.
    fn text(self, mass: Mass, number: NumberFormat) -> Option<String> {
        let Mass::Grams(grams) = mass else { return None };
        let in_grams = match self.unit {
            MassUnit::G => 1.0,
            MassUnit::Kg => 1000.0,
            MassUnit::Lb => 453.592_37,
        };
        format_number(grams / in_grams, self.decimals, &number).ok().map(|shown| shown.text)
    }
}

impl Kind {
    /// The definition a new table of this kind starts with: headings on top, rows of 7 mm; a parts
    /// list's columns as wide as their text, a revision table's at set widths. A parts list's last column says how many balloons point at each
    /// row, for its editor alone: it isn't printed.
    pub fn default_table(&self) -> Table {
        let columns = match self {
            Kind::PartsList(_) => {
                let fields = PARTS_LIST_FIELDS.iter().take(DEFAULT_FIELDS).map(|&(key, heading, align)| column(key, heading, align));
                fields.chain([Column { printed: false, ..column(BALLOONED, "BALLOONED", HAlign::Centre) }]).collect()
            }
            // Set widths, 196 mm in all, so the table keeps its size as rows are added: room for a
            // sentence of description, the names and dates centred under their headings.
            Kind::Revision => vec![
                sized(column("revision", "REV", HAlign::Centre), 12.0),
                sized(column("description", "DESCRIPTION", HAlign::Left), 100.0),
                sized(column("designer", "DRAWN", HAlign::Centre), 28.0),
                sized(column("checker", "CHECKED", HAlign::Centre), 28.0),
                sized(column("date", "DATE", HAlign::Centre), 28.0),
            ],
        };
        Table {
            columns,
            heading: Heading::Top,
            row_height_mm: 7.0,
            cap_mm: 3.5,
            outline_line_mm: 0.7,
            cell_line_mm: 0.35,
            filter: Filter::default(),
            overrides: Vec::new(),
        }
    }

    /// Where a new table of this kind goes: a parts list at the top right, a revision table at the
    /// bottom left.
    pub fn default_place(&self) -> Place {
        let corner = match self {
            Kind::PartsList(_) => Corner::TopRight,
            Kind::Revision => Corner::BottomLeft,
        };
        Place::Anchor { corner, offset_mm: [0.0, 0.0] }
    }
}

fn sized(column: Column, width_mm: f64) -> Column {
    Column { width_mm: Some(width_mm), ..column }
}

fn column(key: &str, heading: &str, align: HAlign) -> Column {
    let content = Content(vec![Part::Field { source: Source::Row, key: key.into(), format: Format::default() }]);
    Column { name: key.into(), heading: heading.into(), content, width_mm: None, align, printed: true }
}

/// The fields every parts list row has (see [`PartsList::rows`]), each with the heading and
/// alignment a column of it starts with. A new list shows the first `DEFAULT_FIELDS`.
pub const PARTS_LIST_FIELDS: &[(&str, &str, HAlign)] = &[
    ("item", "ITEM", HAlign::Centre),
    ("quantity", "QTY", HAlign::Centre),
    ("name", "NAME", HAlign::Left),
    ("description", "DESCRIPTION", HAlign::Left),
    ("material", "MATERIAL", HAlign::Left),
    (MASS.0, MASS.1, HAlign::Right),
    ("part_number", "PART NUMBER", HAlign::Left),
    ("revision", "REV", HAlign::Centre),
    ("finish", "FINISH", HAlign::Left),
];
const DEFAULT_FIELDS: usize = 6;

/// A new column for the built-in parts list field `key`, named after it; `None` for a key that
/// isn't one of [`PARTS_LIST_FIELDS`].
pub fn parts_list_field(key: &str) -> Option<Column> {
    PARTS_LIST_FIELDS.iter().find(|field| field.0 == key).map(|&(key, heading, align)| column(key, heading, align))
}

/// A new column showing the row's free property `key` under `heading`, left-aligned and as wide as
/// its text. Its name comes from the heading in snake case and is none of `taken` (nor
/// [`BALLOONED`]): `_2`, `_3` on a clash, `column_N` when the heading has no ASCII letter or digit,
/// `column_` before a leading digit, at most 64 bytes.
pub fn column_for_property(key: &str, heading: &str, taken: &[&str]) -> Column {
    // Short enough that "_" and a 7-digit number still fit in a name's 64 bytes.
    const BASE_BYTES: usize = 56;
    let mut base = String::new();
    for word in heading.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()) {
        if base.len() + 1 + word.len() > BASE_BYTES {
            break;
        }
        if !base.is_empty() {
            base.push('_');
        }
        base.push_str(&word.to_ascii_lowercase());
    }
    if base.is_empty() && heading.bytes().any(|b| b.is_ascii_alphanumeric()) {
        // One word longer than the limit: its first bytes (all ASCII, so any cut is a char boundary).
        let word = heading.split(|c: char| !c.is_ascii_alphanumeric()).find(|w| !w.is_empty()).unwrap_or_default();
        base = word.get(..BASE_BYTES).unwrap_or(word).to_ascii_lowercase();
    }
    if base.starts_with(|c: char| c.is_ascii_digit()) {
        let prefixed = format!("column_{base}");
        base = prefixed.get(..BASE_BYTES).unwrap_or(&prefixed).trim_end_matches('_').to_string();
    }
    let free = |name: &String| name != BALLOONED && !taken.contains(&name.as_str());
    // One of `taken.len() + 2` candidates is free: the loop is bounded by the caller's list.
    let name = if base.is_empty() {
        (1..=taken.len() + 2).map(|n| format!("column_{n}")).find(free)
    } else {
        std::iter::once(base.clone()).chain((2..=taken.len() + 2).map(|n| format!("{base}_{n}"))).find(free)
    }
    .unwrap_or_default();
    let content = Content(vec![Part::Field { source: Source::Row, key: key.into(), format: Format::default() }]);
    Column { name, heading: heading.into(), content, width_mm: None, align: HAlign::Left, printed: true }
}

/// `table` with `columns` in place of its own, and without the overrides and text filters that name a
/// column gone, so taking a column out leaves a table [`Table::validate`] accepts.
pub fn with_columns(table: &Table, columns: Vec<Column>) -> Table {
    let mut table = Table { columns, ..table.clone() };
    let kept = |name: &String| table.columns.iter().any(|column| column.name == *name);
    table.overrides.retain(|o| kept(&o.column));
    table.filter.text.retain(|f| kept(&f.column));
    table
}

impl Record for SheetTable {
    fn id(&self) -> u64 {
        self.id
    }
}

impl Drawing {
    /// The tables' rules (the module's notes).
    pub(super) fn check_tables(&self) -> Result<()> {
        self.tables.check(MAX_TABLES, "table", |t| self.check_table(t))
    }

    fn check_table(&self, t: &SheetTable) -> Result<()> {
        require(self.sheets.iter().any(|s| s.id == t.sheet), || format!("it is on sheet {}, which the drawing doesn't have", ids::encode(t.sheet)))?;
        t.table.validate().map_err(|e| DocError::Invalid(e.to_string()))?;
        if let Kind::PartsList(list) = &t.kind {
            let named = || format!("it lists source {}, which the drawing doesn't have", ids::encode(list.of.source));
            let unbound = self.sources.is_empty() && list.of == SheetComponent::UNBOUND;
            require(unbound || self.sources.iter().any(|s| s.id == list.of.source), named)?;
            require(list.mass.decimals <= MAX_MASS_DECIMALS, || format!("a mass shows at most {MAX_MASS_DECIMALS} decimals"))?;
        } else {
            require(t.table.filter.ballooned.is_none(), || "only a parts list has rows a balloon reads".to_string())?;
        }
        let [x, y] = match t.place {
            Place::Anchor { offset_mm, .. } => offset_mm,
            Place::At(at) => at,
        };
        require(is_paper_coordinate(x) && is_paper_coordinate(y), || format!("its place is at most {MAX_SIDE_MM} mm on paper"))
    }
}

#[cfg(test)]
#[path = "table_tests.rs"]
mod tests;
