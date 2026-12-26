//! How a dimension looks beside its number (#36966): the frame that marks it for inspection, and the choices of
//! an ordinate set. Rows of its panel ([`super::panels::dimension_editor`]) that show what the dimension has;
//! what is changed goes to `drawing.dimension.edit` with the panel's other changes.

use serde_json::{Map, Value, json};
use solidcraft_engine::doc::drawing::dimension::{Dimension, DimensionKind, Inspection, LeaderBends, MAX_INSPECTION_CHARS, SetLook};

use crate::ui_kit;

/// The ways an ordinate set's leaders bend, in the order their row offers them.
const BENDS: [LeaderBends; 3] = [LeaderBends::Automatic, LeaderBends::Always, LeaderBends::Never];

/// What the rows hold, as ticked, typed and picked.
#[derive(Clone, PartialEq)]
pub(super) struct Fields {
    inspected: bool,
    /// The frame's text before the number, and the one after it; empty for none.
    label: String,
    rate: String,
    /// An ordinate set's choices.
    set: SetLook,
}

/// A dimension's rows: what it has now, and which it shows.
pub(super) struct Look {
    pub(super) saved: Fields,
    ordinate: bool,
}

impl Look {
    pub(super) fn of(item: &Dimension) -> Self {
        let text = |of: fn(&Inspection) -> &Option<String>| item.inspection.as_ref().and_then(|frame| of(frame).clone()).unwrap_or_default();
        let saved =
            Fields { inspected: item.inspection.is_some(), label: text(|frame| &frame.label), rate: text(|frame| &frame.rate), set: item.set_look };
        Look { saved, ordinate: matches!(item.kind, DimensionKind::Ordinate { .. }) }
    }

    pub(super) fn rows(&self, ui: &mut egui::Ui, fields: &mut Fields) {
        ui_kit::checkbox(ui, tr!("ui.drawing_panel.inspection"), &mut fields.inspected);
        if fields.inspected {
            ui_kit::text_row(ui, tr!("ui.drawing_panel.inspection_label"), &mut fields.label, "A1");
            ui_kit::text_row(ui, tr!("ui.drawing_panel.inspection_rate"), &mut fields.rate, "100%");
        }
        if !self.ordinate {
            return;
        }
        ui_kit::section_heading(ui, tr!("ui.drawing_panel.set_look"));
        let look = &mut fields.set;
        ui_kit::checkbox(ui, tr!("ui.drawing_panel.set_unsigned"), &mut look.unsigned);
        ui_kit::checkbox(ui, tr!("ui.drawing_panel.set_reversed"), &mut look.reversed);
        let mut origin = !look.origin_hidden;
        ui_kit::checkbox(ui, tr!("ui.drawing_panel.set_origin"), &mut origin);
        look.origin_hidden = !origin;
        // The arrow stands on the origin's leader.
        ui.add_enabled_ui(origin, |ui| ui_kit::checkbox(ui, tr!("ui.drawing_panel.set_arrow"), &mut look.arrow));
        ui_kit::checkbox(ui, tr!("ui.drawing_panel.set_running_line"), &mut look.running_line);
        let mut bends = BENDS.iter().position(|each| *each == look.bends).unwrap_or(0);
        let ways = [tr!("ui.drawing_panel.bends_automatic"), tr!("ui.drawing_panel.bends_always"), tr!("ui.drawing_panel.bends_never")];
        ui_kit::choice_row(ui, tr!("ui.drawing_panel.set_bends"), "drawing:dimension:bends", &mut bends, &ways);
        look.bends = BENDS.get(bends).copied().unwrap_or_default();
    }

    /// What `fields` change, into the panel's `set` for `drawing.dimension.edit`.
    pub(super) fn changes(&self, fields: &Fields, set: &mut Map<String, Value>) {
        let (frame, was) = (fields.inspection(), self.saved.inspection());
        if frame != was {
            set.insert("inspection".into(), json!(frame));
        }
        let (look, was) = (fields.set, self.saved.set);
        let changed: Map<String, Value> = [
            ("unsigned", look.unsigned != was.unsigned, json!(look.unsigned)),
            ("reversed", look.reversed != was.reversed, json!(look.reversed)),
            ("arrow", look.arrow != was.arrow, json!(look.arrow)),
            ("running_line", look.running_line != was.running_line, json!(look.running_line)),
            ("bends", look.bends != was.bends, json!(look.bends)),
            ("origin_hidden", look.origin_hidden != was.origin_hidden, json!(look.origin_hidden)),
        ]
        .into_iter()
        .filter(|(_, changed, _)| *changed)
        .map(|(key, _, value)| (key.to_owned(), value))
        .collect();
        if !changed.is_empty() {
            set.insert("set_look".into(), Value::Object(changed));
        }
    }
}

impl Fields {
    /// Whether they can be sent: neither text is longer than a frame takes.
    pub(super) fn valid(&self) -> bool {
        !self.inspected || [&self.label, &self.rate].iter().all(|text| text.trim().chars().count() <= MAX_INSPECTION_CHARS)
    }

    /// The frame they ask for, an empty text left out.
    fn inspection(&self) -> Option<Inspection> {
        let typed = |text: &str| Some(text.trim()).filter(|text| !text.is_empty()).map(str::to_owned);
        self.inspected.then(|| Inspection { label: typed(&self.label), rate: typed(&self.rate) })
    }
}
