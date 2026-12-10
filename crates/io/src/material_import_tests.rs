use super::*;

fn value<'a>(card: &'a MaterialCard, kind: &str) -> &'a Property {
    card.properties.iter().find(|p| p.data.kind() == kind).unwrap_or_else(|| panic!("no {kind} in {card:?}"))
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

/// A row becomes one card: its units go to SI, the temperature to kelvin, the basis beside a value
/// to that value, and a value with a basis makes the card schema 2.
#[test]
fn a_row_becomes_a_card_with_its_values_in_si() {
    let text = "Designation,Family,Source,Density [g/cm3],Tensile strength [MPa],Tensile strength basis,Young modulus [GPa],Poisson ratio,\
                Thermal expansion [µm/(m·K)],Elongation break [%],Hardness Shore A,Temperature [°C],Designations\r\n\
                PA12,polymer,Maker sheet 2024,1.01,48,Typical,1.7,0.4,110,20,,23,PA 12; Nylon 12\r\n";
    let imported = read_csv(text).unwrap();
    assert_eq!(imported.skipped, Vec::new());
    let [card] = imported.cards.as_slice() else { panic!("one card: {imported:?}") };
    assert_eq!((card.designation.as_str(), card.family, card.schema_version), ("PA12", Family::Polymer, 2));
    assert_eq!(card.designations, ["PA 12", "Nylon 12"]);
    assert_eq!(card.sources[0].kind, SourceKind::UserSupplied, "the file's own values");
    assert!(matches!(value(card, "density").data, PropertyData::Density { kg_m3 } if close(kg_m3, 1010.0)));
    let strength = value(card, "tensile_strength");
    assert!(matches!(strength.data, PropertyData::TensileStrength { pa } if close(pa, 48e6)));
    assert_eq!(strength.basis, Some(Basis::Typical));
    assert!(matches!(&value(card, "elasticity").data,
        PropertyData::Elasticity { model: Elasticity::Isotropic { young_modulus_pa, poisson_ratio } } if close(*young_modulus_pa, 1.7e9) && close(*poisson_ratio, 0.4)));
    assert!(
        matches!(value(card, "thermal_expansion").data, PropertyData::ThermalExpansion { per_k, axes: MaterialAxes::Material123 } if per_k.iter().all(|k| close(*k, 110e-6)))
    );
    assert!(matches!(value(card, "elongation_break").data, PropertyData::ElongationBreak { ratio } if close(ratio, 0.2)));
    assert!(card.properties.iter().all(|p| p.conditions.temperature_k.is_some_and(|t| close(t, 296.15))), "every value at the row's temperature");
    assert_eq!(value(card, "density").basis, None, "no basis column: none is made up");
}

/// Inch-pound units convert by their exact definitions.
#[test]
fn inch_pound_units_convert_exactly() {
    let text = "designation,family,source,density [lb/in3],yield_strength [ksi],tensile_strength [psi],temperature [K]\n\
                6061-T6,metal,Handbook,0.0975,40,45000,293.15\n";
    let imported = read_csv(text).unwrap();
    let card = &imported.cards[0];
    assert!(
        matches!(value(card, "density").data, PropertyData::Density { kg_m3 } if close(kg_m3, 0.0975 * 0.453_592_37 / (0.0254 * 0.0254 * 0.0254)))
    );
    assert!(
        matches!(value(card, "yield_strength").data, PropertyData::YieldStrength { pa } if close(pa, 40.0 * 4.448_221_615_260_5e3 / 0.0254 / 0.0254))
    );
    assert!(
        matches!(value(card, "tensile_strength").data, PropertyData::TensileStrength { pa } if close(pa, 45_000.0 * 4.448_221_615_260_5 / 0.0254 / 0.0254))
    );
}

/// A dimensional column without its unit, with a unit the reader doesn't convert, or a plain
/// number given a unit, is skipped and named: its values are never guessed into a card.
#[test]
fn a_column_without_a_unit_it_knows_is_skipped_and_named() {
    let text = "designation,family,source,density,tensile_strength [bar],poisson_ratio [-],yield_strength [MPa]\nX,metal,S,7850,5000,0.3,250\n";
    let imported = read_csv(text).unwrap();
    let skipped: Vec<&str> = imported.skipped.iter().map(|s| s.what.as_str()).collect();
    assert_eq!(skipped, ["density", "tensile_strength [bar]", "poisson_ratio [-]"]);
    assert!(imported.skipped.iter().all(|s| s.at == "header"));
    let kinds: Vec<&str> = imported.cards[0].properties.iter().map(|p| p.data.kind()).collect();
    assert_eq!(kinds, ["yield_strength"], "only the column with a unit it knows");
}

/// An unknown column, a value that isn't a finite number and a basis word it doesn't know are each
/// named in the skips; the rest of the row still makes its card.
#[test]
fn what_a_row_cant_give_is_named_not_dropped() {
    let text = "designation,family,source,notes,density [kg/m3],tensile_strength [MPa],tensile_strength basis,yield_strength [MPa]\n\
                A,metal,S,shiny,NaN,inf,about,1e400\n\
                B,metal,S,,7850,400,minimum,\n";
    let imported = read_csv(text).unwrap();
    let named: Vec<(&str, &str)> = imported.skipped.iter().map(|s| (s.at.as_str(), s.what.as_str())).collect();
    assert_eq!(named, [("header", "notes"), ("row 2", "NaN"), ("row 2", "inf"), ("row 2", "about"), ("row 2", "1e400")]);
    assert_eq!(imported.cards.len(), 2, "A keeps its card, with no values");
    assert!(imported.cards[0].properties.is_empty());
    assert_eq!(value(&imported.cards[1], "tensile_strength").basis, Some(Basis::Minimum));
}

/// A row with no designation, a family the card doesn't have, values without a source, or a value
/// the card's own checks refuse gives no card, and says why.
#[test]
fn a_row_the_card_refuses_gives_no_card() {
    let text = "designation,family,source,density [kg/m3],poisson_ratio,young_modulus [GPa]\n\
                ,metal,S,7850,,\n\
                Steel,steel,S,7850,,\n\
                Bare,metal,,7850,,\n\
                Odd,metal,S,-5,,\n\
                Wobbly,metal,S,,0.7,200\n\
                Ok,metal,S,7850,0.3,200\n";
    let imported = read_csv(text).unwrap();
    let rows: Vec<&str> = imported.skipped.iter().map(|s| s.at.as_str()).collect();
    assert_eq!(rows, ["row 2", "row 3", "row 4", "row 5", "row 6"], "{:#?}", imported.skipped);
    assert!(
        imported.skipped[0].why.contains("designation") && imported.skipped[1].why.contains("family") && imported.skipped[2].why.contains("source")
    );
    assert_eq!(imported.cards.iter().map(|c| c.designation.as_str()).collect::<Vec<_>>(), ["Ok"]);
}

/// A modulus alone or a Poisson's ratio alone makes no elasticity: both are named, and a modulus
/// on its own belongs in tensile_modulus.
#[test]
fn an_elasticity_needs_both_its_values() {
    let text = "designation,family,source,young_modulus [GPa],tensile_modulus [GPa]\nA,metal,S,200,\nB,metal,S,,200\n";
    let imported = read_csv(text).unwrap();
    assert_eq!(imported.skipped.len(), 1);
    assert!(imported.skipped[0].why.contains("tensile_modulus"), "{:?}", imported.skipped);
    assert!(matches!(value(&imported.cards[1], "tensile_modulus").data, PropertyData::TensileModulus { pa } if close(pa, 200e9)));
}

/// A whole file is refused only when it can't be read at all: too large, no header, no designation
/// or family column, a header past the column cap, or a quote left open in the header.
#[test]
fn a_file_that_cant_be_read_is_refused() {
    assert_eq!(read_csv(""), Err(ImportError::NoHeader));
    assert_eq!(read_csv("\n\n  \n"), Err(ImportError::NoHeader));
    assert_eq!(read_csv("designation,source\nX,S\n"), Err(ImportError::MissingColumn("family")));
    assert_eq!(read_csv("\"designation,family\n"), Err(ImportError::BadQuote(1)));
    let wide = format!("designation,family,{}\n", vec!["x"; MAX_COLUMNS].join(","));
    assert_eq!(read_csv(&wide), Err(ImportError::TooManyColumns));
    assert_eq!(read_csv(&"a".repeat(MAX_TEXT + 1)), Err(ImportError::TooLarge));
    let many = format!("designation,family\n{}", "X,metal\n".repeat(MAX_ROWS + 1));
    assert_eq!(read_csv(&many), Err(ImportError::TooManyRows));
}

/// Random text from an alphabet heavy in what CSV and the header care about never panics, and
/// every card it gives passes the card's own checks.
#[test]
fn fuzz_hostile_csv_never_panics() {
    let alphabet: Vec<char> = "designation,family,source,density [kg/m3],\"\n\r;metalpolymer 0123456789.-eE[]°%".chars().collect();
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let header = "designation,family,source,density [kg/m3],yield_strength [MPa],yield_strength basis,temperature [°C]\n";
    for round in 0..5_000 {
        let n = (rnd() % 160) as usize;
        let body: String = (0..n).filter_map(|_| alphabet.get((rnd() % alphabet.len() as u64) as usize)).collect();
        let text = if round % 2 == 0 { format!("{header}{body}") } else { body };
        if let Ok(imported) = read_csv(&text) {
            for card in imported.cards {
                assert!(card.validate().is_ok(), "{text:?} gave {card:?}");
            }
        }
    }
}
