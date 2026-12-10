use super::*;
use solidcraft_doc::physical_material::{Basis, Elasticity, PropertyData};

/// A MatML document written for these tests from the schema's element names: one `Material` per
/// item of `materials`, and the `Metadata` every test shares.
fn doc(materials: &[&str]) -> String {
    let materials: String = materials.iter().map(|m| format!("<Material><BulkDetails>{m}</BulkDetails></Material>")).collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<MatML_Doc>{materials}
 <Metadata>
  <DataSourceDetails id="ds-1" type="handbook"><Name>Handbook of test values</Name></DataSourceDetails>
  <ParameterDetails id="pa-t"><Name>Temperature</Name><Units><Unit><Name>&#176;C</Name></Unit></Units></ParameterDetails>
  <ParameterDetails id="pa-rate"><Name>Strain rate</Name><Units><Unit power="-1.0"><Name>s</Name></Unit></Units></ParameterDetails>
  <PropertyDetails id="pd-rho"><Name>Density</Name><Units><Unit><Name>g</Name></Unit><Unit power="-3"><Name>cm</Name></Unit></Units></PropertyDetails>
  <PropertyDetails id="pd-e"><Name>Modulus of Elasticity</Name><Units><Unit><Name>GPa</Name></Unit></Units></PropertyDetails>
  <PropertyDetails id="pd-nu"><Name>Poisson&apos;s Ratio</Name><Unitless/></PropertyDetails>
  <PropertyDetails id="pd-k"><Name>Thermal Conductivity</Name><Units><Unit><Name>W</Name></Unit><Unit power="-1"><Name>m</Name></Unit><Unit power="-1"><Name>K</Name></Unit></Units></PropertyDetails>
  <PropertyDetails id="pd-uts"><Name>Tensile Strength, Ultimate</Name><Units><Unit><Name>MPa</Name></Unit></Units></PropertyDetails>
  <PropertyDetails id="pd-ys"><Name>Yield Strength</Name><Units><Unit><Name>MPa</Name></Unit></Units></PropertyDetails>
  <PropertyDetails id="pd-x"><Name>Magic Number</Name><Unitless/></PropertyDetails>
  <PropertyDetails id="pd-scaled"><Name>Shear Strength</Name><Units factor="1000"><Unit><Name>Pa</Name></Unit></Units></PropertyDetails>
 </Metadata>
</MatML_Doc>"#
    )
}

fn property<'a>(card: &'a MaterialCard, kind: &str) -> &'a solidcraft_doc::physical_material::Property {
    card.properties.iter().find(|p| p.data.kind() == kind).unwrap_or_else(|| panic!("no {kind} in {card:?}"))
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

/// A material becomes one card: its name (entities resolved), a family from a plural class, other
/// designations, values in SI from their `Unit` lists, an elasticity from the modulus and ratio,
/// the value at 20 °C from a table, a basis from a qualifier, and each value's own source.
#[test]
fn a_material_becomes_a_card() {
    let text = doc(&[r#"<Name>Test steel &amp; co</Name><Class><Name>Metals</Name></Class><Specification>UNS T00001</Specification>
        <PropertyData property="pd-rho" source="ds-1"><Data format="float">7.85</Data></PropertyData>
        <PropertyData property="pd-e" source="ds-1"><Data format="float">200</Data><Qualifier>Typical</Qualifier></PropertyData>
        <PropertyData property="pd-nu" source="ds-1"><Data format="float">0.3</Data><Qualifier>Typical</Qualifier></PropertyData>
        <PropertyData property="pd-k" source="ds-1"><Data format="float">60, 55, 50</Data><ParameterValue parameter="pa-t" format="float"><Data>0,20,100</Data></ParameterValue></PropertyData>
        <PropertyData property="pd-uts"><Data format="integer">400</Data><Qualifier>Minimum</Qualifier></PropertyData>"#]);
    let imported = read_matml(&text, "steels.xml").unwrap();
    let [card] = imported.cards.as_slice() else { panic!("one card: {imported:#?}") };
    assert_eq!((card.designation.as_str(), card.family), ("Test steel & co", Family::Metal));
    assert_eq!(card.designations, ["UNS T00001"]);
    assert!(matches!(property(card, "density").data, PropertyData::Density { kg_m3 } if close(kg_m3, 7850.0)));
    let elasticity = property(card, "elasticity");
    assert!(matches!(&elasticity.data,
        PropertyData::Elasticity { model: Elasticity::Isotropic { young_modulus_pa, poisson_ratio } } if close(*young_modulus_pa, 200e9) && close(*poisson_ratio, 0.3)));
    assert_eq!(elasticity.basis, Some(Basis::Typical));
    let k = property(card, "thermal_conductivity");
    assert!(matches!(k.data, PropertyData::ThermalConductivity { w_m_k, .. } if w_m_k == [55.0; 3]), "{k:?}");
    assert!(k.conditions.temperature_k.is_some_and(|t| close(t, 293.15)));
    let uts = property(card, "tensile_strength");
    assert!(matches!(uts.data, PropertyData::TensileStrength { pa } if close(pa, 400e6)));
    assert_eq!((uts.basis, uts.source_id.as_str()), (Some(Basis::Minimum), FILE_SOURCE));
    let titles: Vec<(&str, &str)> = card.sources.iter().map(|s| (s.id.as_str(), s.title.as_str())).collect();
    assert_eq!(titles, [(FILE_SOURCE, "steels.xml"), ("ds-1", "Handbook of test values")]);
    let named: Vec<(&str, &str)> = imported.skipped.iter().map(|s| (s.what.as_str(), s.why.as_str())).collect();
    assert_eq!(named, [("Thermal Conductivity", "a table of 3 values over temperature: the value at 20 °C is kept")]);
}

/// Every value a card can't hold is named with why: an unknown property, text where numbers belong,
/// a unit factor, a missing id, lists that don't pair, a table with no 20 °C, a second value of one
/// kind, a qualifier that isn't a basis (the value stays), an uncertainty (the value stays) and a
/// parameter other than temperature (kept as the value's state).
#[test]
fn what_a_material_cant_give_is_named() {
    let text = doc(&[r#"<Name>Odd polymer</Name><Class><Name>polymer</Name></Class>
        <PropertyData property="pd-x"><Data format="float">1</Data></PropertyData>
        <PropertyData property="pd-ys"><Data format="string">about 50</Data></PropertyData>
        <PropertyData property="pd-scaled"><Data format="float">5</Data></PropertyData>
        <PropertyData property="pd-gone"><Data format="float">5</Data></PropertyData>
        <PropertyData property="pd-rho" source="ds-gone"><Data format="float">1.1</Data></PropertyData>
        <PropertyData property="pd-k"><Data format="float">0.2,0.3</Data><ParameterValue parameter="pa-t" format="float"><Data>20</Data></ParameterValue></PropertyData>
        <PropertyData property="pd-e"><Data format="float">2,3</Data><ParameterValue parameter="pa-t" format="float"><Data>-40,80</Data></ParameterValue></PropertyData>
        <PropertyData property="pd-uts"><Data format="float">50</Data><Qualifier>Estimated</Qualifier><Uncertainty><Value format="float">2</Value><Unitless/></Uncertainty></PropertyData>
        <PropertyData property="pd-uts"><Data format="float">60</Data></PropertyData>
        <PropertyData property="pd-ys" delimiter=";"><Data format="float">40;45</Data><ParameterValue parameter="pa-rate" format="float"><Data>0.01;1</Data></ParameterValue></PropertyData>
        <PropertyData property="pd-rho"><Data format="float">1.2</Data><ParameterValue parameter="pa-rate" format="float"><Data>0.001</Data></ParameterValue></PropertyData>"#]);
    let imported = read_matml(&text, "").unwrap();
    let named: Vec<&str> = imported.skipped.iter().map(|s| s.what.as_str()).collect();
    assert_eq!(
        named,
        [
            "Magic Number",
            "Yield Strength",
            "Shear Strength",
            "property pd-gone",
            "Density",
            "Thermal Conductivity",
            "Modulus of Elasticity",
            "Estimated",
            "Tensile Strength, Ultimate",
            "tensile_strength",
            "Yield Strength",
        ],
        "{:#?}",
        imported.skipped
    );
    let [card] = imported.cards.as_slice() else { panic!("one card: {imported:#?}") };
    let uts = property(card, "tensile_strength");
    assert!(matches!(uts.data, PropertyData::TensileStrength { pa } if close(pa, 50e6)), "the first value is kept: {uts:?}");
    assert_eq!((uts.basis, card.sources[0].title.as_str()), (None, "MatML file"));
    assert_eq!(property(card, "density").conditions.state.as_deref(), Some("Strain rate 0.001 1/s"));
}

/// A material with no name, or with no class that is a family, makes no card and says why; a
/// family is never guessed from a class such as `Steel`.
#[test]
fn a_material_without_a_name_or_family_makes_no_card() {
    let text = doc(&[
        "<Class><Name>Metal</Name></Class>",
        "<Name>A36</Name><Class><Name>Steel</Name></Class>",
        "<Name>Pine</Name><Subclass><Name>Wood</Name></Subclass>",
    ]);
    let imported = read_matml(&text, "x").unwrap();
    let rows: Vec<(&str, &str)> = imported.skipped.iter().map(|s| (s.at.as_str(), s.why.as_str())).collect();
    assert_eq!(rows, [("material 1", "no Name"), ("material 2", "its Class names no family: wood, polymer, glass, metal or other")]);
    assert_eq!(imported.cards.iter().map(|c| (c.designation.as_str(), c.family)).collect::<Vec<_>>(), [("Pine", Family::Wood)]);
}

/// A file that isn't XML, isn't MatML, is too large, nests too deeply or uses an entity XML doesn't
/// define is refused as a whole.
#[test]
fn a_file_that_isnt_matml_is_refused() {
    assert!(matches!(read_matml("<MatML_Doc><Material>", "x"), Err(ImportError::NotXml(_))));
    assert!(matches!(read_matml("name,family\n", "x"), Err(ImportError::NotMatml)));
    assert_eq!(read_matml("<Other/>", "x"), Err(ImportError::NotMatml));
    assert!(matches!(
        read_matml("<MatML_Doc><Material><BulkDetails><Name>&bogus;</Name></BulkDetails></Material></MatML_Doc>", "x"),
        Err(ImportError::NotXml(_))
    ));
    let deep = format!("<MatML_Doc>{}{}</MatML_Doc>", "<a>".repeat(MAX_DEPTH + 1), "</a>".repeat(MAX_DEPTH + 1));
    assert!(matches!(read_matml(&deep, "x"), Err(ImportError::NotXml(_))));
    assert_eq!(read_matml(&" ".repeat(MAX_TEXT + 1), "x"), Err(ImportError::TooLarge));
}

/// Random edits of a valid document never panic, and every card they give passes the card's checks.
#[test]
fn fuzz_hostile_matml_never_panics() {
    let base = doc(&[r#"<Name>F</Name><Class><Name>metal</Name></Class>
        <PropertyData property="pd-k" source="ds-1"><Data format="float">60,55</Data><ParameterValue parameter="pa-t" format="float"><Data>20,100</Data></ParameterValue><Qualifier>typical,minimum</Qualifier></PropertyData>
        <PropertyData property="pd-rho"><Data format="float">7.85</Data></PropertyData>"#]);
    let pieces = ["<", ">", "/", ",", ";", "\"", "&amp;", "&#x0;", "-", "e9", "NaN", "power=\"-99\"", "<Unit>", "</Data>", "0", " "];
    let mut seed: u64 = 0x5851_f42d_4c95_7f2d;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..3_000 {
        let mut text = base.clone();
        for _ in 0..(1 + rnd() % 4) {
            let at = (rnd() % text.len() as u64) as usize;
            let piece = pieces[(rnd() % pieces.len() as u64) as usize];
            if text.is_char_boundary(at) {
                text.insert_str(at, piece);
            }
        }
        if let Ok(imported) = read_matml(&text, "f.xml") {
            for card in imported.cards {
                assert!(card.validate().is_ok(), "{text}\ngave {card:?}");
            }
        }
    }
}
