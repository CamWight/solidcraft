//! A dimension's own text height and length format, and which of its two angles it reads (#36966): rows of its
//! panel ([`super::panels::dimension_editor`]). Each shows what the dimension has, or that it follows its
//! drawing, and what is chosen goes to `drawing.dimension.edit` with the panel's other changes.

use serde_json::{Map, Value, json};
use solidcraft_engine::doc::display_units::unit_scale;
use solidcraft_engine::doc::drawing::Drawing;
use solidcraft_engine::doc::drawing::dimension::{Dimension, DimensionKind};
use solidcraft_engine::doc::drawing::length_format::{DEFAULT_DENOMINATOR, DENOMINATORS, LengthFormat};

use super::panels::{offset_mm, shown_offset};
use crate::ui_kit;

/// What the rows hold, as typed and picked.
#[derive(Clone, PartialEq)]
pub(super) struct Fields {
    /// Its own text height; empty while it follows its drawing's.
    text_height: String,
    /// 0 as its drawing writes a length, 1 decimal, 2 fractional inches.
    format: usize,
    /// The fraction's place in [`DENOMINATORS`].
    fraction: usize,
    /// 0 the smaller angle between its lines, 1 the larger.
    larger: usize,
}

/// A dimension's rows: what it has now, and which it shows.
pub(super) struct Own {
    pub(super) saved: Fields,
    /// Its length can be a fraction: a length on a drawing in inches, or one that already has a format of its own.
    takes_format: bool,
    angle: bool,
    /// Its drawing's text height, which an empty field shows.
    drawings_height: String,
}

impl Own {
    pub(super) fn of(drawing: &Drawing, item: &Dimension, units: &str) -> Self {
        let denominator = |format: LengthFormat| match format {
            LengthFormat::FractionalInch { denominator } => Some(denominator),
            LengthFormat::Decimal => None,
        };
        let format = match item.length_format {
            None => 0,
            Some(LengthFormat::Decimal) => 1,
            Some(LengthFormat::FractionalInch { .. }) => 2,
        };
        let fraction = item.length_format.and_then(denominator).or_else(|| denominator(drawing.length_format)).unwrap_or(DEFAULT_DENOMINATOR);
        let larger = match item.kind {
            DimensionKind::Angle { other_side, .. } | DimensionKind::CentreAngle { other_side, .. } => Some(usize::from(other_side)),
            _ => None,
        };
        Own {
            saved: Fields {
                text_height: item.text_height.map(shown_offset).unwrap_or_default(),
                format,
                fraction: DENOMINATORS.iter().position(|each| *each == fraction).unwrap_or(0),
                larger: larger.unwrap_or(0),
            },
            takes_format: format != 0 || (!item.kind.is_angle() && unit_scale(units).0 == unit_scale("in").0),
            angle: larger.is_some(),
            drawings_height: format!("{} mm", shown_offset(drawing.text_height)),
        }
    }

    pub(super) fn rows(&self, ui: &mut egui::Ui, fields: &mut Fields) {
        if self.angle {
            let sides = [tr!("ui.drawing_panel.angle_smaller"), tr!("ui.drawing_panel.angle_larger")];
            ui_kit::choice_row(ui, tr!("ui.drawing_panel.angle_side"), "drawing:dimension:angle_side", &mut fields.larger, &sides);
        }
        ui_kit::text_row(ui, tr!("ui.drawing_settings.text_height"), &mut fields.text_height, &self.drawings_height);
        if !self.takes_format {
            return;
        }
        let formats = [tr!("ui.drawing_panel.text_way_drawing"), tr!("ui.drawing_panel.length_decimal"), tr!("ui.drawing_panel.length_fraction")];
        ui_kit::choice_row(ui, tr!("ui.drawing_panel.length_format"), "drawing:dimension:length_format", &mut fields.format, &formats);
        if fields.format == 2 {
            let labels: Vec<String> = DENOMINATORS.iter().map(|each| format!("1/{each}")).collect();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            ui_kit::choice_row(ui, tr!("ui.drawing_panel.fraction_round"), "drawing:dimension:fraction", &mut fields.fraction, &labels);
        }
    }

    /// What `fields` change, into the panel's `set` for `drawing.dimension.edit`.
    pub(super) fn changes(&self, fields: &Fields, set: &mut Map<String, Value>) {
        let saved = &self.saved;
        if fields.larger != saved.larger {
            set.insert("other_side".into(), json!(fields.larger == 1));
        }
        if fields.text_height != saved.text_height {
            set.insert("text_height".into(), height(&fields.text_height).map_or(Value::Null, |mm| json!(mm)));
        }
        if fields.format != saved.format || (fields.format == 2 && fields.fraction != saved.fraction) {
            let format = [None, Some("decimal"), Some("fractional_inch")].get(fields.format).copied().flatten();
            set.insert("length_format".into(), json!(format));
            if fields.format == 2 {
                set.insert("fraction_denominator".into(), json!(DENOMINATORS.get(fields.fraction)));
            }
        }
    }
}

impl Fields {
    /// Whether they can be sent: the text height is empty or a number.
    pub(super) fn valid(&self) -> bool {
        self.text_height.trim().is_empty() || height(&self.text_height).is_some()
    }
}

/// A typed height in millimetres; none for an empty field, which follows the drawing.
fn height(typed: &str) -> Option<f64> {
    if typed.trim().is_empty() { None } else { offset_mm(typed) }
}
