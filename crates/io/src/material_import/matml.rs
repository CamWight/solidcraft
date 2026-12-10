//! Material cards from a MatML file: the XML schema "matml schema version 3.1" in the OASIS
//! Materials TC's public review draft 01 (2006). Each `Material`'s `BulkDetails` makes one card:
//! - `Name` is the designation, `Specification`s are other designations, `Notes` the description;
//! - the first `Class` or `Subclass` name that is a family (wood, polymer, glass, metal, other, or
//!   its plural) is the family; a material with none makes no card, since a family is never guessed;
//! - each `PropertyData` names its `PropertyDetails` (name and units) and `DataSourceDetails` in
//!   `Metadata` by id. Property names match the card's own (`Tensile strength`) or a common
//!   synonym (`Modulus of elasticity`, `Poisson's ratio`); units are built from the `Unit` list.
//!
//! MatML writes a table over temperature as one list of values paired with a `ParameterValue` list.
//! The card holds one value per property, so a table keeps the value at 20 °C (within 1 K), with
//! that temperature, and names the rest in the skips. Another parameter's value is kept as text in
//! the value's state. A value with no source names the file as its source.

use std::collections::BTreeMap;

use super::{ImportError, Imported, MAX_ROWS, MAX_TEXT, Measure, Reading, Skip, VALUES, admitted, enum_text, number, properties, to_si};
use crate::xml_tree::{self, Node};
use solidcraft_doc::physical_material::{Conditions, Family, MaterialCard, Source, SourceKind};

/// The most elements a file has, and how deeply they may nest.
const MAX_ELEMENTS: usize = 1 << 20;
const MAX_DEPTH: usize = 64;
/// The most values in one property's list.
const MAX_LIST: usize = 1000;
/// The temperature a table's value is taken at (20 °C), and how near a listed temperature must be.
const ROOM_K: f64 = 293.15;
const ROOM_TOLERANCE_K: f64 = 1.0;
/// The source id of values that name no source: the file itself. An XML id can't hold brackets,
/// so it never meets a file's own id.
const FILE_SOURCE: &str = "(file)";

/// Common names for the card's values, as words joined by `_` (see [`words`]).
const SYNONYMS: [(&str, &str); 19] = [
    ("mass_density", "density"),
    ("modulus_of_elasticity", "young_modulus"),
    ("youngs_modulus", "young_modulus"),
    ("elastic_modulus", "young_modulus"),
    ("poissons_ratio", "poisson_ratio"),
    ("ultimate_tensile_strength", "tensile_strength"),
    ("tensile_strength_ultimate", "tensile_strength"),
    ("tensile_strength_yield", "yield_strength"),
    ("thermal_expansion_coefficient", "thermal_expansion"),
    ("coefficient_of_thermal_expansion", "thermal_expansion"),
    ("specific_heat_capacity", "specific_heat"),
    ("elongation_at_break", "elongation_break"),
    ("heat_deflection_temperature", "heat_deflection"),
    ("brinell_hardness", "hardness_brinell"),
    ("vickers_hardness", "hardness_vickers"),
    ("rockwell_b_hardness", "hardness_rockwell_b"),
    ("rockwell_c_hardness", "hardness_rockwell_c"),
    ("shore_a_hardness", "hardness_shore_a"),
    ("shore_d_hardness", "hardness_shore_d"),
];

/// Reads `text` as a MatML document: its cards, and what it holds that they don't. `file_name`
/// titles the source of values that name none.
pub fn read_matml(text: &str, file_name: &str) -> Result<Imported, ImportError> {
    if text.len() > MAX_TEXT {
        return Err(ImportError::TooLarge);
    }
    let document = xml_tree::parse(text, MAX_ELEMENTS, MAX_DEPTH).map_err(|e| ImportError::NotXml(e.to_string()))?;
    let doc = document.child("MatML_Doc").ok_or(ImportError::NotMatml)?;
    let metadata = Metadata::of(doc.child("Metadata"));
    let file_title = if file_name.trim().is_empty() { "MatML file" } else { file_name.trim() };
    let mut imported = Imported::default();
    for (i, material) in doc.children("Material").enumerate() {
        if i >= MAX_ROWS {
            return Err(ImportError::TooManyRows);
        }
        let at = format!("material {}", i + 1);
        match card(material, &metadata, file_title, &at, &mut imported.skipped) {
            Ok(card) => imported.cards.push(card),
            Err(why) => imported.skipped.push(Skip { at, what: "the material".into(), why }),
        }
    }
    Ok(imported)
}

/// The `Metadata` entries by their id (an XML id is unique in the file), each with its kind.
struct Metadata<'a>(BTreeMap<&'a str, &'a Node>);

impl<'a> Metadata<'a> {
    fn of(metadata: Option<&'a Node>) -> Self {
        let entries = metadata.map(|m| m.children.iter()).into_iter().flatten();
        Self(entries.filter_map(|n| Some((n.attr("id")?, n))).collect())
    }

    /// The entry with this id, if it is of the kind asked for.
    fn get(&self, id: &str, kind: &str) -> Option<&'a Node> {
        self.0.get(id).copied().filter(|n| n.name == kind)
    }
}

fn trimmed(node: &Node) -> Option<&str> {
    Some(node.text.trim()).filter(|t| !t.is_empty())
}

fn card(material: &Node, metadata: &Metadata, file_title: &str, at: &str, skipped: &mut Vec<Skip>) -> Result<MaterialCard, String> {
    let bulk = material.child("BulkDetails").ok_or("no BulkDetails")?;
    let designation = bulk.child("Name").and_then(trimmed).ok_or("no Name")?.to_string();
    let family = bulk
        .children("Class")
        .chain(bulk.children("Subclass"))
        .filter_map(|class| class.child("Name").and_then(trimmed))
        .find_map(family_of)
        .ok_or("its Class names no family: wood, polymer, glass, metal or other")?;
    let mut readings: BTreeMap<&'static str, Reading> = BTreeMap::new();
    let mut sources: BTreeMap<String, Source> = BTreeMap::new();
    for data in bulk.children("PropertyData") {
        match reading(data, metadata, file_title, at, skipped) {
            Ok((name, _, _)) if readings.contains_key(name) => {
                skipped.push(Skip {
                    at: at.into(),
                    what: name.into(),
                    why: "a second value: the first is kept (temperature tables come later)".into(),
                });
            }
            Ok((name, reading, source)) => {
                sources.entry(source.id.clone()).or_insert(source);
                readings.insert(name, reading);
            }
            Err((what, why)) => skipped.push(Skip { at: at.into(), what, why }),
        }
    }
    let properties = properties(readings, at, skipped);
    admitted(MaterialCard {
        schema_version: 1,
        designation,
        family,
        description: bulk.child("Notes").and_then(trimmed).map(str::to_string),
        designations: bulk.children("Specification").filter_map(trimmed).map(str::to_string).collect(),
        similar_to: Vec::new(),
        sources: sources.into_values().filter(|s| properties.iter().any(|p| p.source_id == s.id)).collect(),
        properties,
    })
}

/// A family from a class name: the family's own name or its plural (`Metals`).
fn family_of(name: &str) -> Option<Family> {
    enum_text(name).or_else(|| name.strip_suffix(['s', 'S']).and_then(enum_text))
}

/// A name as lower-case words joined by `_`, with apostrophes dropped: `Poisson's Ratio` is
/// `poissons_ratio`, `Tensile strength, ultimate` is `tensile_strength_ultimate`.
fn words(name: &str) -> String {
    let name = name.to_lowercase().replace(['\'', '\u{2019}'], "");
    name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("_")
}

/// The card value a property name means, and what it measures.
fn value_of(name: &str) -> Option<(&'static str, Measure)> {
    let key = words(name);
    let key = SYNONYMS.iter().find(|(synonym, _)| *synonym == key).map_or(key.as_str(), |(_, value)| value);
    VALUES.iter().find(|(value, _)| *value == key).copied()
}

/// The unit of a `PropertyDetails` or `ParameterDetails` as text the unit table reads: `Unit`s
/// multiply, a negative power divides (`W`, `m` to -1, `K` to -1 is `W/m.K`). `None` when unitless.
fn unit_of(details: &Node) -> Result<Option<String>, String> {
    let Some(units) = details.child("Units") else { return Ok(None) };
    if units.attr("factor").is_some_and(|f| f.trim().parse::<f64>() != Ok(1.0)) {
        return Err("its Units carry a factor this reader doesn't apply".into());
    }
    let (mut over, mut under) = (Vec::new(), Vec::new());
    for unit in units.children("Unit") {
        let name = unit.child("Name").and_then(trimmed).ok_or("a Unit without a Name")?;
        let power = match unit.attr("power") {
            None => 1,
            // The schema's power is a decimal, so `-1.0` is a whole number too.
            Some(p) => {
                let whole = p.trim().parse::<f64>().ok().filter(|p| p.fract() == 0.0 && p.abs() <= 9.0);
                whole.ok_or("a unit power that isn't a whole number from -9 to 9")? as i32
            }
        };
        let part = |n: i32| if n == 1 { name.to_string() } else { format!("{name}{n}") };
        match power {
            1.. => over.push(part(power)),
            ..0 => under.push(part(-power)),
            0 => {}
        }
    }
    let over = if over.is_empty() { "1".to_string() } else { over.join(".") };
    Ok(Some(if under.is_empty() { over } else { format!("{over}/{}", under.join(".")) }))
}

/// What a `PropertyData` names and why it isn't kept.
type Refusal = (String, String);

/// One `PropertyData` as a card value, with its source; or what it names and why it isn't kept.
fn reading(
    data: &Node,
    metadata: &Metadata,
    file_title: &str,
    at: &str,
    skipped: &mut Vec<Skip>,
) -> Result<(&'static str, Reading, Source), Refusal> {
    let id = data.attr("property").unwrap_or_default();
    let details = metadata
        .get(id, "PropertyDetails")
        .ok_or_else(|| (format!("property {id}"), "its PropertyDetails aren't in the file's Metadata".to_string()))?;
    let label = details.child("Name").and_then(trimmed).unwrap_or(id).to_string();
    let refuse = |why: String| (label.clone(), why);
    let (name, measure) = value_of(&label).ok_or_else(|| refuse("not a property this reader knows".into()))?;
    let unit = unit_of(details).map_err(refuse)?;
    let (factor, offset) = to_si(measure, unit.as_deref())
        .ok_or_else(|| refuse(format!("its unit {} is not one this reader converts", unit.as_deref().unwrap_or("(none)"))))?;
    let delimiter = data.attr("delimiter").filter(|d| !d.is_empty()).unwrap_or(",");
    let quote = data.attr("quote").unwrap_or_default();
    let list = |node: &Node| -> Vec<String> {
        node.text
            .split(delimiter)
            .map(|v| v.trim())
            .map(|v| if quote.is_empty() { v } else { v.trim_matches(|c| quote.contains(c)) })
            .map(str::to_string)
            .collect()
    };
    let values = data.child("Data").filter(|d| matches!(d.attr("format"), Some("float" | "integer" | "exponential"))).map(list);
    let values = values.ok_or_else(|| refuse("its Data are not numbers".into()))?;
    if values.len() > MAX_LIST {
        return Err(refuse(format!("a list of more than {MAX_LIST} values")));
    }
    let mut temperatures: Option<Vec<f64>> = None;
    let mut others = Vec::new();
    for parameter in data.children("ParameterValue") {
        let pid = parameter.attr("parameter").unwrap_or_default();
        let details = metadata.get(pid, "ParameterDetails").ok_or_else(|| refuse(format!("its parameter {pid} isn't in the file's Metadata")))?;
        let pname = details.child("Name").and_then(trimmed).unwrap_or(pid);
        let pvalues = parameter.child("Data").map(list).unwrap_or_default();
        if pvalues.len() != values.len() {
            return Err(refuse(format!("its {} values and {} {pname} values don't pair", values.len(), pvalues.len())));
        }
        let punit = unit_of(details).map_err(refuse)?;
        if words(pname) == "temperature" {
            let (f, o) = to_si(Measure::Temperature, punit.as_deref()).ok_or_else(|| refuse("a temperature needs its unit: K or °C".into()))?;
            let kelvin = pvalues.iter().map(|t| number(t).map(|t| t * f + o)).collect::<Option<Vec<_>>>();
            temperatures = Some(kelvin.ok_or_else(|| refuse("a temperature is not a finite number".into()))?);
        } else {
            others.push((pname, pvalues, punit));
        }
    }
    let index = match (values.len(), &temperatures) {
        (1, _) => 0,
        (n, Some(kelvin)) => {
            let at_room = kelvin.iter().position(|t| (t - ROOM_K).abs() <= ROOM_TOLERANCE_K);
            let index = at_room
                .ok_or_else(|| refuse(format!("a table of {n} values over temperature with none at 20 °C (temperature tables come later)")))?;
            let why = format!("a table of {n} values over temperature: the value at 20 °C is kept");
            skipped.push(Skip { at: at.into(), what: label.clone(), why });
            index
        }
        (n, None) => return Err(refuse(format!("{n} values with no temperature to tell them apart"))),
    };
    let value = values.get(index).and_then(|v| number(v)).ok_or_else(|| refuse("its value is not a finite number".into()))? * factor + offset;
    let state: Vec<String> = others
        .iter()
        .filter_map(|(pname, pvalues, punit)| {
            Some(format!("{pname} {}{}", pvalues.get(index)?, punit.as_deref().map_or(String::new(), |u| format!(" {u}"))))
        })
        .collect();
    let qualifier =
        data.children("Qualifier").next().map(list).and_then(|q| if q.len() == 1 { q.into_iter().next() } else { q.into_iter().nth(index) });
    let basis = qualifier.filter(|q| !q.is_empty()).and_then(|q| {
        let basis = enum_text(&q);
        if basis.is_none() {
            skipped.push(Skip { at: at.into(), what: q, why: format!("not a basis word: the {label} value is kept without a basis") });
        }
        basis
    });
    if data.child("Uncertainty").is_some() {
        skipped.push(Skip { at: at.into(), what: label.clone(), why: "its uncertainty is not kept".into() });
    }
    let source = match data.attr("source") {
        Some(sid) => {
            let details = metadata.get(sid, "DataSourceDetails").ok_or_else(|| refuse(format!("its source {sid} isn't in the file's Metadata")))?;
            let title = details.child("Name").and_then(trimmed).unwrap_or(sid);
            Source { id: sid.to_string(), title: title.to_string(), kind: SourceKind::UserSupplied, license: None, reference: None }
        }
        None => Source { id: FILE_SOURCE.into(), title: file_title.to_string(), kind: SourceKind::UserSupplied, license: None, reference: None },
    };
    let conditions = Conditions {
        temperature_k: temperatures.and_then(|t| t.get(index).copied()),
        state: Some(state.join("; ")).filter(|s| !s.is_empty()),
        ..Conditions::default()
    };
    Ok((name, Reading { value, source_id: source.id.clone(), conditions, basis }, source))
}

#[cfg(test)]
#[path = "matml_tests.rs"]
mod tests;
