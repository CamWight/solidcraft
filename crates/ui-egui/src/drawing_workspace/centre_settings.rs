//! Drawing Settings' two folding parts for centre marks and lines (#38701): the automatic marks the
//! drawing's views start with and follow (`drawing.auto_center_mark.defaults`), and how its centre
//! marks and lines are drawn (`drawing.center_style.set`). As in the rest of that window, a row reads
//! the drawing and asks for one [`Change`] at a time, so each change is one undo step.

use serde_json::{Value, json};
use solidcraft_engine::doc::drawing::{Drawing, auto_marks::AutoCentres, centre_circle::DEFAULT_PITCH_TEXT, centre_mark::CentreBreaks};

use super::drawing_settings::{Change, help, segments};
use super::panels::saved_field;
use crate::SolveApp;
use crate::ui_kit;

const DEFAULTS: &str = "drawing.auto_center_mark.defaults";
const STYLE: &str = "drawing.center_style.set";

/// The two parts, folded until opened, and the changes their rows ask for: more than one when a click
/// on another row leaves a field typed in.
pub(super) fn rows(app: &mut SolveApp, ui: &mut egui::Ui, drawing: &Drawing) -> Vec<Change> {
    let mut changes = Vec::new();
    ui_kit::section(ui, "drawing_settings_auto_marks", tr!("ui.drawing_panel.auto_marks"), false, |ui| {
        auto_rows(app, ui, drawing, &mut changes);
    });
    ui_kit::section(ui, "drawing_settings_centre_lines", tr!("ui.drawing_settings.centre_lines"), false, |ui| {
        style_rows(app, ui, drawing, &mut changes);
    });
    changes
}

/// Whether new views start with automatic marks, and the kinds every view without its own follows.
fn auto_rows(app: &mut SolveApp, ui: &mut egui::Ui, drawing: &Drawing, changes: &mut Vec<Change>) {
    let AutoCentres { new_views, kinds } = drawing.auto_centres();
    if let Some(on) = tick(ui, tr!("ui.drawing_settings.new_views"), new_views) {
        changes.push((DEFAULTS, "new_views", json!(on)));
    }
    let ticks = [
        ("holes", tr!("ui.drawing_panel.auto_holes"), kinds.holes),
        ("rounds", tr!("ui.drawing_panel.auto_rounds"), kinds.rounds),
        ("axes", tr!("ui.drawing_panel.auto_axes"), kinds.axes),
        ("bolt_circles", tr!("ui.drawing_panel.auto_bolt_circles"), kinds.bolt_circles),
        ("patterns", tr!("ui.drawing_panel.auto_patterns"), kinds.patterns),
    ];
    for (key, label, now) in ticks {
        if let Some(on) = tick(ui, label, now) {
            changes.push((DEFAULTS, "kinds", json!({key: on})));
        }
    }
    // The command takes 0 as no largest radius, which shows as an empty field.
    let limits = [
        ("min_radius_mm", tr!("ui.drawing_panel.auto_min_radius"), Some(kinds.min_radius_mm), None, "mm"),
        ("max_radius_mm", tr!("ui.drawing_panel.auto_max_radius"), kinds.max_radius_mm, Some(0.0), "mm"),
        ("min_arc_deg", tr!("ui.drawing_panel.auto_min_arc"), Some(kinds.min_arc_deg), None, "\u{b0}"),
    ];
    for (key, label, now, empty, unit) in limits {
        if let Some(value) = number_row(app, ui, drawing, (key, label), now, empty, unit) {
            changes.push((DEFAULTS, "kinds", json!({key: value})));
        }
    }
    ui_kit::text(ui, tr!("ui.drawing_settings.kinds_help"), ui_kit::Text::Note("ui.drawing_settings.kinds_help"));
}

/// How the drawing's centre marks and lines are drawn, and the text of its new pitch circles.
fn style_rows(app: &mut SolveApp, ui: &mut egui::Ui, drawing: &Drawing, changes: &mut Vec<Change>) {
    let style = drawing.centre_style();
    let gap = tr!("ui.drawing_settings.centre_gap");
    let lengths = [
        ("extension_mm", tr!("ui.drawing_settings.centre_extension"), style.extension_mm),
        ("mark_mm", tr!("ui.drawing_settings.centre_mark"), style.mark_mm),
        ("gap_mm", gap, style.gap_mm),
        ("break_mm", tr!("ui.drawing_settings.centre_break"), style.break_mm),
    ];
    for (key, label, now) in lengths {
        if let Some(value) = number_row(app, ui, drawing, (key, label), Some(now), None, "mm") {
            changes.push((STYLE, key, json!(value)));
        }
        if key == "gap_mm" {
            help(ui, gap, "ui.drawing_settings.centre_gap_help");
        }
    }
    let choices = [
        (CentreBreaks::TextAndLines, "ui.drawing_settings.centre_breaks_all", "text_and_lines"),
        (CentreBreaks::Text, "ui.drawing_settings.centre_breaks_text", "text"),
    ];
    if let Some(breaks) = segments(ui, tr!("ui.drawing_settings.centre_breaks"), "centre_breaks", style.breaks, &choices) {
        changes.push((STYLE, "breaks", json!(breaks)));
    }
    if let Some(on) = tick(ui, tr!("ui.drawing_settings.centre_break_at_text"), style.break_at_text) {
        changes.push((STYLE, "break_at_text", json!(on)));
    }

    let label = tr!("ui.drawing_settings.pitch_text");
    let id = ui.make_persistent_id(("drawing_settings_pitch_text", app.session.uid, drawing.id));
    let (typed, response) = ui_kit::row(ui, label, |ui| saved_field(ui, id, drawing.pitch_text().to_owned(), DEFAULT_PITCH_TEXT, 0.0));
    crate::scenario::publish_target("drawing:drawing_settings:pitch_text", response.rect);
    if let Some(text) = typed {
        changes.push((STYLE, "pitch_text", if text.trim().is_empty() { Value::Null } else { json!(text) }));
    }
    help(ui, label, "ui.drawing_settings.pitch_text_help");
}

/// A tick box showing `now`: what a click makes it.
fn tick(ui: &mut egui::Ui, label: &str, now: bool) -> Option<bool> {
    let mut on = now;
    ui_kit::checkbox(ui, label, &mut on);
    (on != now).then_some(on)
}

/// A field for a number in `unit`, saved on Enter or on leaving it: the number typed when it isn't
/// `now` already, none (`now`) showing an empty field, which reads as `empty`. What isn't a number is
/// refused here; how large it may be is the command's. Its handle is `drawing:drawing_settings:{key}`.
fn number_row(
    app: &mut SolveApp,
    ui: &mut egui::Ui,
    drawing: &Drawing,
    (key, label): (&str, &str),
    now: Option<f64>,
    empty: Option<f64>,
    unit: &str,
) -> Option<f64> {
    let space = if unit == "mm" { " " } else { "" };
    let saved = now.map(|now| format!("{now}{space}{unit}")).unwrap_or_default();
    let id = ui.make_persistent_id(("drawing_settings_centre", key, app.session.uid, drawing.id));
    let (typed, response) = ui_kit::row(ui, label, |ui| saved_field(ui, id, saved, "", 0.0));
    crate::scenario::publish_target(&format!("drawing:drawing_settings:{key}"), response.rect);
    let value = read(&typed?, unit, empty);
    if value.is_none() {
        app.set_status(tr!("ui.drawing_settings.number_unread"), true);
    }
    value.filter(|value| Some(*value) != now.or(empty))
}

/// A number typed with or without its `unit`; nothing typed is `empty`.
fn read(typed: &str, unit: &str, empty: Option<f64>) -> Option<f64> {
    match typed.trim() {
        "" => empty,
        typed => ui_kit::parse_number(typed.strip_suffix(unit).unwrap_or(typed)),
    }
}

/// What each number field here reads `typed` as, for `typed_number_tests`.
#[cfg(test)]
pub(super) fn typed_numbers(typed: &str) -> Vec<(&'static str, Option<f64>)> {
    vec![("length", read(typed, "mm", None))]
}

#[cfg(test)]
mod tests {
    use cad_geom::random_shapes::Rng;

    use super::read;

    #[test]
    fn a_number_reads_with_a_comma_and_its_unit_and_nothing_typed_is_the_empty_value() {
        for typed in ["2.5", "2,5", " 2,5 mm ", "2.5mm", "5/2"] {
            assert_eq!(read(typed, "mm", None), Some(2.5), "{typed}");
        }
        assert_eq!(read("90\u{b0}", "\u{b0}", None), Some(90.0));
        assert_eq!((read(" ", "mm", Some(0.0)), read("", "mm", None)), (Some(0.0), None));
        for typed in ["mm", "2 in", "two", "NaN", "inf", "1e999", "2mmmm"] {
            assert_eq!(read(typed, "mm", Some(0.0)), None, "{typed}");
        }
    }

    /// Fuzz, from a fixed seed: whatever is typed, near a number or any letters at all, is read as a finite number or
    /// refused, never a panic.
    #[test]
    fn any_text_reads_as_a_finite_number_or_not_at_all() {
        let near: Vec<char> = "0123456789.,/ m\u{b0}\u{2212}eE-".chars().collect();
        let mut rng = Rng::new(27222);
        let mut numbers = 0;
        for case in 0..4000 {
            let any = rng.chance(0.5);
            let letter = |rng: &mut Rng| {
                if any { u32::try_from(rng.below(0x11_0000)).ok().and_then(char::from_u32).filter(|c| !c.is_control()) } else { rng.pick(&near) }
            };
            let typed: String = (0..rng.below(13)).filter_map(|_| letter(&mut rng)).collect();
            for unit in ["mm", "\u{b0}"] {
                let value = read(&typed, unit, None);
                assert!(value.is_none_or(f64::is_finite), "case {case}: {typed:?} with {unit}");
                numbers += usize::from(value.is_some());
            }
        }
        assert!(numbers > 50, "only {numbers} texts were numbers");
    }
}
