//! The Drawing page (#32424): what new drawings start from, and how drawings show on screen.
use super::*;

pub(super) fn show(app: &mut SolveApp, ui: &mut egui::Ui) {
    ui_kit::settings_page(ui, |ui| {
        ui_kit::settings_heading(ui, tr!(app, "ui.drawing"), tr!(app, "prefs.drawing_note"));
    });
}
