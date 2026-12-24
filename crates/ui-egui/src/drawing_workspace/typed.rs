//! What is typed in a drawing's fields, read as a number or a scale. Every number field of the drawing
//! panels reads its text here or by [`ui_kit::parse_number`], so each takes a decimal comma and a
//! fraction as the rest of the program does.

use std::borrow::Cow;

use solidcraft_engine::geom::drawing_view::Scale;

use crate::ui_kit;

/// A number with or without its `unit` after it, once: "2.5", "2,5 mm", "1/2 in".
pub(super) fn number(text: &str, unit: &str) -> Option<f64> {
    let text = text.trim();
    ui_kit::parse_number(text.strip_suffix(unit).unwrap_or(text))
}

/// A view's or a sheet's scale ("1:2", "3", "1/4"), either side with a decimal point or a decimal comma.
pub(super) fn scale(text: &str) -> Option<Scale> {
    let sides = |mark: char| text.split_once(mark).map(|(paper, model)| format!("{}{mark}{}", with_point(paper), with_point(model)));
    sides(':').or_else(|| sides('/')).unwrap_or_else(|| with_point(text).into_owned()).parse().ok()
}

fn with_point(text: &str) -> Cow<'_, str> {
    ui_kit::with_decimal_point(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_read_with_a_comma_a_point_or_as_a_fraction_and_its_unit_once() {
        for typed in ["2.5", "2,5", " 2,5 mm ", "2.5mm", "5/2", "2 1/2 mm"] {
            assert_eq!(number(typed, "mm"), Some(2.5), "{typed}");
            assert_eq!(super::super::parts_list::millimetres(typed), Ok(2.5), "{typed}");
        }
        assert_eq!(number("\u{2212}0,5\u{b0}", "\u{b0}"), Some(-0.5));
        for typed in ["", "mm", "2mmmm", "2 in", "1.234,5", "1,234,5", "NaN", "inf", "1e999", "ten"] {
            assert_eq!(number(typed, "mm"), None, "{typed}");
        }
    }

    #[test]
    fn a_scale_is_read_with_a_comma_or_a_point_on_either_side() {
        for (comma, point) in [("1:2,5", "1:2.5"), ("2,5:1", "2.5:1"), (" 1,5 : 2,5 ", "1.5:2.5"), ("0,1", "0.1"), ("2,5", "2.5"), ("1/2,5", "1/2.5")]
        {
            assert_eq!(scale(comma), Some(point.parse().unwrap()), "{comma}");
            assert_eq!(scale(point), Some(point.parse().unwrap()), "{point}");
        }
        for typed in ["", "1:", "1:2,5,1", "1:1.234,5", "1,2,3", "1 1/2", "0", "-2", "1:2:3", "big"] {
            assert_eq!(scale(typed), None, "{typed}");
        }
    }

    proptest::proptest! {
        /// Whatever is typed, reading it never panics, and what is read as a scale reads the same with
        /// each side's point written as a comma.
        #[test]
        fn any_text_is_read_or_refused(text in "[0-9.,:/ m\u{2212}-]{0,14}") {
            let read = scale(&text);
            let _ = number(&text, "mm");
            if !text.contains(',') {
                proptest::prop_assert_eq!(scale(&text.replace('.', ",")), read);
            }
        }
    }

    /// No drawing panel parses a number or a scale by itself: a field that did would refuse the
    /// decimal comma the others take.
    #[test]
    fn every_drawing_field_reads_its_number_here() {
        /// The code of `source` that parses a number, less its tests.
        fn own_parsers(source: &str) -> Vec<&str> {
            let code = source.split("#[cfg(test)]\nmod tests {").next().unwrap_or_default();
            let marks = ["parse::<f64>", "parse::<f32>", "parse::<Scale>", ".parse()", "f64::from_str", "Scale::from_str"];
            code.lines().map(str::trim).filter(|line| !line.starts_with("//") && marks.iter().any(|mark| line.contains(mark))).collect()
        }
        assert_eq!(own_parsers("let a = text.parse::<f64>();\nlet b: f64 = text.parse().ok()?;\n// c.parse()\n").len(), 2);
        assert!(own_parsers("fn a() {}\n#[cfg(test)]\nmod tests {\n    let a = text.parse::<f64>();\n}\n").is_empty());

        fn read(dir: &std::path::Path, all: bool, seen: &mut usize, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                let name = path.file_name().unwrap().to_str().unwrap().to_owned();
                if !all && !name.starts_with("drawing_") {
                    continue;
                }
                if path.is_dir() {
                    read(&path, true, seen, found);
                } else if name.ends_with(".rs") && !name.ends_with("_tests.rs") && name != "typed.rs" {
                    *seen += 1;
                    let source = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
                    found.extend(own_parsers(&source).into_iter().map(|line| format!("{name}: {line}")));
                }
            }
        }
        let (mut seen, mut found) = (0, Vec::new());
        read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), false, &mut seen, &mut found);
        assert!(seen > 30, "the drawing's files are found: {seen}");
        assert!(found.is_empty(), "read these with drawing_workspace::typed or ui_kit::parse_number: {found:#?}");
    }
}
