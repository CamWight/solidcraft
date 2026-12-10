//! Material cards read from a spreadsheet (CSV) file or a MatML file ([`read_matml`]) (#12982). Every card goes through the card's
//! own admission and checks ([`ValidatedCard`]); anything the reader doesn't take in is a [`Skip`]
//! that names where and why, never dropped silently. No value is guessed: a column without its unit,
//! a unit the reader doesn't know or a value that isn't a finite number is skipped, not converted.
//!
//! The CSV layout: a header row, then one card per row. Columns match whatever their case and spacing:
//! - `designation` and `family` (wood, polymer, glass, metal, other) are required;
//! - `description`, `designations` and `similar_to` (both separated by `;`);
//! - `source` (the source's title, required when the row has a value), `source_kind` (default
//!   `user_supplied`: the file's own values), `license`, `reference`;
//! - `temperature [K]` or `[°C]` and `state`: the conditions of every value in the row;
//! - one column per value, its unit in brackets: `density [kg/m3]`, `tensile_strength [MPa]`, ...;
//! - a `<value> basis` column beside a value: minimum, typical, nominal, characteristic, a_basis,
//!   b_basis or maximum.

use std::collections::BTreeMap;

use serde_json::Value;
use solidcraft_doc::csv;
use solidcraft_doc::physical_material::{
    Basis, Conditions, Elasticity, Family, HardnessScale, MaterialAxes, MaterialCard, Property, PropertyData, Source, SourceKind, ValidatedCard,
};

/// The largest file read: a maker's pack is tens to hundreds of cards.
const MAX_TEXT: usize = 32 * 1024 * 1024;
/// The most cards one file gives.
const MAX_ROWS: usize = 10_000;
/// The most columns a header has.
const MAX_COLUMNS: usize = 200;
/// The id of a card's one source.
const SOURCE_ID: &str = "S1";
/// Inch-pound units by their definitions (1959 international yard and pound): kilograms in a
/// pound, metres in an inch, newtons in a pound-force.
const LB_KG: f64 = 0.453_592_37;
const IN_M: f64 = 0.0254;
const LBF_N: f64 = LB_KG * 9.806_65;

/// What a file gave: its cards, and everything it held that they don't.
#[derive(Debug, Default, PartialEq)]
pub struct Imported {
    pub cards: Vec<MaterialCard>,
    pub skipped: Vec<Skip>,
}

/// Something the reader didn't take in: where (`header`, `row 3`), what (a column, or the whole
/// row) and why.
#[derive(Debug, PartialEq)]
pub struct Skip {
    pub at: String,
    pub what: String,
    pub why: String,
}

/// Why a whole file can't be read.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum ImportError {
    #[error("the file is larger than {} MiB", MAX_TEXT / 1024 / 1024)]
    TooLarge,
    #[error("the file has no header row")]
    NoHeader,
    #[error("the header has no {0} column")]
    MissingColumn(&'static str),
    #[error("the header has more than {max} columns", max = MAX_COLUMNS)]
    TooManyColumns,
    #[error("the file has more than {max} rows", max = MAX_ROWS)]
    TooManyRows,
    #[error("line {0}: a quote is left open or stands inside a value")]
    BadQuote(usize),
    #[error("the file's XML {0}")]
    NotXml(String),
    #[error("the file has no MatML_Doc element")]
    NotMatml,
}

/// What a value column measures, so the units it may carry.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Measure {
    Stress,
    Density,
    Conductivity,
    Expansion,
    SpecificHeat,
    Temperature,
    /// `%`, or `ratio` for the plain number.
    Percent,
    /// A plain number, with no unit in its header.
    Number,
}

/// The value columns: their name in the header, what they measure, and the property they make.
/// `young_modulus` and `poisson_ratio` make one elasticity together; `heat_deflection_load` is
/// the test stress of `heat_deflection`.
const VALUES: [(&str, Measure); 23] = [
    ("density", Measure::Density),
    ("young_modulus", Measure::Stress),
    ("poisson_ratio", Measure::Number),
    ("tensile_modulus", Measure::Stress),
    ("tensile_strength", Measure::Stress),
    ("compressive_strength", Measure::Stress),
    ("yield_strength", Measure::Stress),
    ("shear_strength", Measure::Stress),
    ("proof_stress", Measure::Stress),
    ("flexural_strength", Measure::Stress),
    ("flexural_modulus", Measure::Stress),
    ("thermal_conductivity", Measure::Conductivity),
    ("thermal_expansion", Measure::Expansion),
    ("specific_heat", Measure::SpecificHeat),
    ("elongation_break", Measure::Percent),
    ("hardness_brinell", Measure::Number),
    ("hardness_vickers", Measure::Number),
    ("hardness_rockwell_b", Measure::Number),
    ("hardness_rockwell_c", Measure::Number),
    ("hardness_shore_a", Measure::Number),
    ("hardness_shore_d", Measure::Number),
    ("heat_deflection", Measure::Temperature),
    ("heat_deflection_load", Measure::Stress),
];

/// The card's own text columns.
const TEXTS: [&str; 9] = ["designation", "family", "description", "designations", "similar_to", "source", "source_kind", "license", "reference"];

/// A unit as written, made comparable: lower case, no spaces or brackets, `·`, `*`, `×` and `-`
/// as `.`, micro as `u`, superscripts as digits and `°` as `deg`.
fn unit_key(unit: &str) -> String {
    unit.trim()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '(' | ')'))
        .map(|c| match c {
            '·' | '*' | '×' | '-' => ".".to_string(),
            'µ' | 'μ' => "u".to_string(),
            '²' => "2".to_string(),
            '³' => "3".to_string(),
            '°' => "deg".to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// The factor and offset that take a value in `unit` to SI (kelvin for a temperature), or `None`
/// for a unit this reader doesn't know.
fn to_si(measure: Measure, unit: Option<&str>) -> Option<(f64, f64)> {
    let key = unit.map(unit_key);
    let factor = |table: &[(&str, f64)]| key.as_deref().and_then(|k| table.iter().find(|(u, _)| *u == k)).map(|(_, f)| (*f, 0.0));
    match measure {
        Measure::Stress => factor(&[
            ("pa", 1.0),
            ("kpa", 1e3),
            ("mpa", 1e6),
            ("n/mm2", 1e6),
            ("gpa", 1e9),
            ("psi", LBF_N / (IN_M * IN_M)),
            ("ksi", 1e3 * LBF_N / (IN_M * IN_M)),
        ]),
        Measure::Density => {
            let ft_m = 12.0 * IN_M;
            factor(&[
                ("kg/m3", 1.0),
                ("g/cm3", 1e3),
                ("g/cc", 1e3),
                ("kg/dm3", 1e3),
                ("lb/in3", LB_KG / (IN_M * IN_M * IN_M)),
                ("lb/ft3", LB_KG / (ft_m * ft_m * ft_m)),
            ])
        }
        Measure::Conductivity => factor(&[("w/m.k", 1.0), ("w/mk", 1.0), ("w/m/k", 1.0), ("w/m.degc", 1.0)]),
        Measure::Expansion => factor(&[
            ("1/k", 1.0),
            ("/k", 1.0),
            ("1/degc", 1.0),
            ("um/m.k", 1e-6),
            ("um/m/k", 1e-6),
            ("um/m.degc", 1e-6),
            ("ppm/k", 1e-6),
            ("ppm/degc", 1e-6),
        ]),
        Measure::SpecificHeat => {
            factor(&[("j/kg.k", 1.0), ("j/kg/k", 1.0), ("j/kg.degc", 1.0), ("kj/kg.k", 1e3), ("kj/kg/k", 1e3), ("kj/kg.degc", 1e3)])
        }
        Measure::Temperature => match key.as_deref() {
            Some("k") => Some((1.0, 0.0)),
            Some("degc" | "c") => Some((1.0, 273.15)),
            _ => None,
        },
        Measure::Percent => match key.as_deref() {
            Some("%") => Some((0.01, 0.0)),
            Some("ratio") => Some((1.0, 0.0)),
            _ => None,
        },
        Measure::Number => key.is_none().then_some((1.0, 0.0)),
    }
}

/// What one header column holds.
#[derive(Clone, Copy, Debug)]
enum Column {
    Text(&'static str),
    Temperature((f64, f64)),
    State,
    Value {
        name: &'static str,
        si: (f64, f64),
    },
    Basis(&'static str),
    /// A column the reader leaves alone (already named in the skips).
    Ignored,
}

/// A header cell split into its name (`tensile_strength`) and the unit in its brackets.
fn name_and_unit(cell: &str) -> (String, Option<&str>) {
    let (name, unit) = match cell.split_once('[') {
        Some((name, rest)) => (name, rest.strip_suffix(']').or(Some(rest))),
        None => (cell, None),
    };
    let name = name.trim().to_lowercase().split(|c: char| c.is_whitespace() || c == '-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("_");
    (name, unit.map(str::trim).filter(|u| !u.is_empty()))
}

fn column(cell: &str, skipped: &mut Vec<Skip>) -> Column {
    let (name, unit) = name_and_unit(cell);
    let skip = |skipped: &mut Vec<Skip>, why: String| {
        skipped.push(Skip { at: "header".into(), what: cell.trim().to_string(), why });
        Column::Ignored
    };
    if let Some(text) = TEXTS.iter().find(|t| **t == name) {
        return Column::Text(text);
    }
    if name == "state" {
        return Column::State;
    }
    if name == "temperature" {
        return match to_si(Measure::Temperature, unit) {
            Some(si) => Column::Temperature(si),
            None => skip(skipped, "a temperature needs its unit in brackets: K or °C".into()),
        };
    }
    if let Some(value) = name.strip_suffix("_basis").and_then(|v| VALUES.iter().find(|(n, _)| *n == v)) {
        return Column::Basis(value.0);
    }
    let Some(&(value, measure)) = VALUES.iter().find(|(n, _)| *n == name) else {
        return skip(skipped, "not a column this reader knows".into());
    };
    match to_si(measure, unit) {
        Some(si) => Column::Value { name: value, si },
        None if measure == Measure::Number => skip(skipped, "a plain number takes no unit".into()),
        None => skip(
            skipped,
            format!("its unit {} is not one this reader converts", unit.map_or("is missing; put it in brackets".to_string(), |u| format!("[{u}]"))),
        ),
    }
}

/// Reads `text` as the CSV layout above: its cards, and what it holds that they don't.
pub fn read_csv(text: &str) -> Result<Imported, ImportError> {
    if text.len() > MAX_TEXT {
        return Err(ImportError::TooLarge);
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut records = csv::records(text).enumerate().filter(|(_, r)| !r.trim().is_empty());
    let (line, header) = records.next().ok_or(ImportError::NoHeader)?;
    let header = csv::fields(header).ok_or(ImportError::BadQuote(line + 1))?;
    if header.len() > MAX_COLUMNS {
        return Err(ImportError::TooManyColumns);
    }
    let mut imported = Imported::default();
    let mut columns: Vec<(Column, String)> = Vec::with_capacity(header.len());
    for cell in &header {
        let name = name_and_unit(cell).0;
        let mut column = column(cell, &mut imported.skipped);
        let read = |c: &Column| !matches!(c, Column::Ignored);
        if read(&column) && columns.iter().any(|(c, n)| *n == name && read(c)) {
            let why = "a second column of the same name: the first is read".into();
            imported.skipped.push(Skip { at: "header".into(), what: cell.trim().to_string(), why });
            column = Column::Ignored;
        }
        columns.push((column, name));
    }
    for required in ["designation", "family"] {
        if !columns.iter().any(|(c, _)| matches!(c, Column::Text(t) if *t == required)) {
            return Err(ImportError::MissingColumn(required));
        }
    }
    for (row, (line, record)) in records.enumerate() {
        if row >= MAX_ROWS {
            return Err(ImportError::TooManyRows);
        }
        let at = format!("row {}", line + 1);
        let Some(cells) = csv::fields(record) else {
            imported.skipped.push(Skip { at, what: "the row".into(), why: "a quote is left open or stands inside a value".into() });
            continue;
        };
        if cells.len() > columns.len() {
            let why = format!("it has {} values for {} columns: quote a value that has a comma in it", cells.len(), columns.len());
            imported.skipped.push(Skip { at, what: "the row".into(), why });
            continue;
        }
        match card(&columns, &cells, &at, &mut imported.skipped) {
            Ok(card) => imported.cards.push(card),
            Err(why) => imported.skipped.push(Skip { at, what: "the row".into(), why }),
        }
    }
    Ok(imported)
}

/// One row's card, or why it makes none. Cells a card can't take are skipped one by one.
fn card(columns: &[(Column, String)], cells: &[String], at: &str, skipped: &mut Vec<Skip>) -> Result<MaterialCard, String> {
    let mut texts: BTreeMap<&str, &str> = BTreeMap::new();
    let mut values: BTreeMap<&'static str, f64> = BTreeMap::new();
    let mut bases: BTreeMap<&'static str, Basis> = BTreeMap::new();
    let mut conditions = Conditions::default();
    for ((column, _), cell) in columns.iter().zip(cells) {
        let cell = cell.trim();
        if cell.is_empty() {
            continue;
        }
        let mut skip = |why: String| skipped.push(Skip { at: at.to_string(), what: cell.to_string(), why });
        match *column {
            Column::Text(name) => {
                texts.insert(name, cell);
            }
            Column::State => conditions.state = Some(cell.to_string()),
            Column::Temperature((factor, offset)) => match number(cell) {
                Some(t) => conditions.temperature_k = Some(t * factor + offset),
                None => skip("the temperature is not a finite number".into()),
            },
            Column::Value { name, si: (factor, offset) } => match number(cell) {
                Some(v) => {
                    values.insert(name, v * factor + offset);
                }
                None => skip(format!("{name} is not a finite number")),
            },
            Column::Basis(name) => match enum_text(cell) {
                Some(b) => {
                    bases.insert(name, b);
                }
                None => skip(format!("{name} basis is not one of minimum, typical, nominal, characteristic, a_basis, b_basis, maximum")),
            },
            Column::Ignored => {}
        }
    }
    let designation = texts.get("designation").ok_or("no designation")?.to_string();
    let family: Family = enum_text(texts.get("family").ok_or("no family")?).ok_or("family is not one of wood, polymer, glass, metal, other")?;
    for name in bases.keys().filter(|b| !values.contains_key(*b)) {
        skipped.push(Skip { at: at.to_string(), what: format!("{name} basis"), why: format!("a basis without its {name} value") });
    }
    let reading = |(name, value): (&'static str, f64)| {
        (name, Reading { value, source_id: SOURCE_ID.into(), conditions: conditions.clone(), basis: bases.get(name).copied() })
    };
    let properties = properties(values.into_iter().map(reading).collect(), at, skipped);
    let sources = match texts.get("source") {
        Some(title) => {
            let kind: SourceKind = match texts.get("source_kind") {
                Some(kind) => enum_text(kind).ok_or("source_kind is not one of user_supplied, measurement, public_reference, illustrative")?,
                None => SourceKind::UserSupplied,
            };
            let text = |key: &str| texts.get(key).map(|t| t.to_string());
            vec![Source { id: SOURCE_ID.into(), title: title.to_string(), kind, license: text("license"), reference: text("reference") }]
        }
        None if properties.is_empty() => Vec::new(),
        None => return Err("its values have no source: fill the source column".into()),
    };
    let list =
        |key: &str| texts.get(key).map_or_else(Vec::new, |t| t.split(';').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect());
    admitted(MaterialCard {
        schema_version: 1,
        designation,
        family,
        description: texts.get("description").map(|t| t.to_string()),
        designations: list("designations"),
        similar_to: list("similar_to"),
        sources,
        properties,
    })
}

/// The card at the oldest schema that holds it, once the card's own admission and checks pass: a
/// card that fails them is not made at all.
fn admitted(mut card: MaterialCard) -> Result<MaterialCard, String> {
    card.schema_version = card.needed_version();
    let value: Value = serde_json::to_value(&card).map_err(|e| e.to_string())?;
    ValidatedCard::from_value(&value).map_err(|e| e.to_string())?;
    Ok(card)
}

/// One value read from a file, in SI, with its source and what it holds under.
struct Reading {
    value: f64,
    source_id: String,
    conditions: Conditions,
    basis: Option<Basis>,
}

/// One card's values as its properties. A Young's modulus and a Poisson's ratio make one elasticity,
/// so the two must come from one source, under the same conditions and basis.
fn properties(mut readings: BTreeMap<&'static str, Reading>, at: &str, skipped: &mut Vec<Skip>) -> Vec<Property> {
    let mut skip = |what: &str, why: &str| skipped.push(Skip { at: at.to_string(), what: what.to_string(), why: why.to_string() });
    let load = readings.remove("heat_deflection_load").map(|r| r.value);
    if load.is_some() && !readings.contains_key("heat_deflection") {
        skip("heat_deflection_load", "a test load without its heat_deflection");
    }
    let mut properties = Vec::new();
    match (readings.remove("young_modulus"), readings.remove("poisson_ratio")) {
        (Some(e), Some(nu)) if (&e.source_id, &e.conditions, e.basis) == (&nu.source_id, &nu.conditions, nu.basis) => {
            let model = Elasticity::Isotropic { young_modulus_pa: e.value, poisson_ratio: nu.value };
            properties.push(Property { data: PropertyData::Elasticity { model }, source_id: e.source_id, conditions: e.conditions, basis: e.basis });
        }
        (Some(_), Some(_)) => skip("young_modulus, poisson_ratio", "an elasticity needs both from one source, under the same conditions and basis"),
        (Some(_), None) | (None, Some(_)) => {
            skip("young_modulus, poisson_ratio", "an elasticity needs both young_modulus and poisson_ratio; put a modulus alone in tensile_modulus")
        }
        (None, None) => {}
    }
    for (name, reading) in readings {
        let v = reading.value;
        let iso = [v, v, v];
        let data = match name {
            "density" => PropertyData::Density { kg_m3: v },
            "tensile_modulus" => PropertyData::TensileModulus { pa: v },
            "tensile_strength" => PropertyData::TensileStrength { pa: v },
            "compressive_strength" => PropertyData::CompressiveStrength { pa: v },
            "yield_strength" => PropertyData::YieldStrength { pa: v },
            "shear_strength" => PropertyData::ShearStrength { pa: v },
            "proof_stress" => PropertyData::ProofStress { pa: v },
            "flexural_strength" => PropertyData::FlexuralStrength { pa: v },
            "flexural_modulus" => PropertyData::FlexuralModulus { pa: v },
            "thermal_conductivity" => PropertyData::ThermalConductivity { w_m_k: iso, axes: MaterialAxes::Material123 },
            "thermal_expansion" => PropertyData::ThermalExpansion { per_k: iso, axes: MaterialAxes::Material123 },
            "specific_heat" => PropertyData::SpecificHeat { j_kg_k: v },
            "elongation_break" => PropertyData::ElongationBreak { ratio: v },
            "heat_deflection" => PropertyData::HeatDeflection { k: v, load_pa: load },
            hardness => {
                let scale = match hardness {
                    "hardness_brinell" => HardnessScale::Brinell,
                    "hardness_vickers" => HardnessScale::Vickers,
                    "hardness_rockwell_b" => HardnessScale::RockwellB,
                    "hardness_rockwell_c" => HardnessScale::RockwellC,
                    "hardness_shore_a" => HardnessScale::ShoreA,
                    "hardness_shore_d" => HardnessScale::ShoreD,
                    _ => continue,
                };
                PropertyData::Hardness { scale, value: v }
            }
        };
        properties.push(Property { data, source_id: reading.source_id, conditions: reading.conditions, basis: reading.basis });
    }
    properties
}

/// A finite number, as Rust reads one; `inf` and `NaN` aren't finite.
fn number(cell: &str) -> Option<f64> {
    cell.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// One of the card's enums from its saved name, matched whatever its case, with spaces and
/// hyphens read as `_` (`A-basis` is `a_basis`).
fn enum_text<T: serde::de::DeserializeOwned>(cell: &str) -> Option<T> {
    let id: String = cell.trim().to_lowercase().chars().map(|c| if c == ' ' || c == '-' { '_' } else { c }).collect();
    serde_json::from_value(Value::String(id)).ok()
}

mod matml;
pub use matml::read_matml;

#[cfg(test)]
#[path = "material_import_tests.rs"]
mod tests;
