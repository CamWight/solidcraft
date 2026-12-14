//! The Drawing page (#32424): what new drawings start from, and how drawings show on screen. Every
//! drawing setting has its one home here; the templates, sheet and line colours, the Sheets section
//! and the calibration were on the Design page.
use super::*;

pub(super) fn show(app: &mut SolveApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    // As wide as the longest label, the assembly template's.
    let label_width = t.space_24 * 7.0 + t.space_2;
    ui_kit::settings_page(ui, |ui| {
        ui_kit::settings_heading(ui, tr!(app, "ui.drawing"), tr!(app, "prefs.drawing_note"));
        ui_kit::settings_section(ui, "drawing_settings", tr!(app, "prefs.drawing.settings"), |ui| {
            ui_kit::settings_form(ui, label_width, |ui| {
                ui_kit::row(ui, tr!(app, "ui.drawing_settings.projection"), |ui| projection(app, ui));
            });
        });
        ui_kit::settings_section(ui, "templates", tr!(app, "prefs.drawing.templates"), |ui| {
            ui_kit::settings_form(ui, label_width, |ui| templates(app, ui));
        });
        ui_kit::settings_section(ui, "on_screen", tr!(app, "prefs.drawing.on_screen"), |ui| {
            ui_kit::settings_form(ui, label_width, |ui| {
                let label = tr!(app, "ui.sheet_page.colour").to_owned();
                ui_kit::row(ui, &label, |ui| crate::drawing_sheet_page::colour_choice(app, ui));
                crate::drawing_sheet_page::line_colour_rows(app, ui);
                let label = tr!(app, "ui.drawing_sheets.visibility").to_string();
                ui_kit::row(ui, &label, |ui| crate::drawing_workspace::sheets_visibility_choice(app, ui));
                setting::drawing_calibration(app, ui);
            });
            crate::drawing_sheet_page::calibration_bar(app, ui);
            ui_kit::text(ui, tr!(app, "ui.sheet_page.calibration_note"), ui_kit::Text::Hint("drawing_calibration"));
        });
    });
}

/// First or third angle for new drawings.
fn projection(app: &mut SolveApp, ui: &mut egui::Ui) {
    let projections = [Projection::First, Projection::Third];
    let labels = [tr!(app, "ui.first_angle"), tr!(app, "ui.third_angle")];
    let mut selected = projections.iter().position(|p| *p == app.preferences.default_projection).unwrap_or(1);
    let targets = ["prefs:default_projection:first", "prefs:default_projection:third"];
    ui_kit::segmented(ui, &mut selected, &labels, ui_kit::Segments { intrinsic: true, targets: &targets, ..Default::default() });
    if let Some(projection) = projections.get(selected) {
        app.preferences.default_projection = *projection;
    }
}

/// The templates new drawings of a part and of an assembly start from. Each kind's built-ins, by
/// size: the kind is the row's, so each shows its paper's title. A template file chosen (#22120) is
/// the list's first entry, by its file name; Choose File… picks one.
fn templates(app: &mut SolveApp, ui: &mut egui::Ui) {
    let can_browse = app.services.pick_open.is_some();
    let mut browse = None;
    let p = &mut app.preferences;
    for (label, id, chosen, assembly) in [
        ("ui.template_for_new_part_drawings", "part_drawing_template", &mut p.part_drawing_template, false),
        ("ui.template_for_new_assembly_drawings", "assembly_drawing_template", &mut p.assembly_drawing_template, true),
    ] {
        let file = super::is_template_file(chosen).then(|| chosen.clone());
        let mut names: Vec<String> = super::templates_for(assembly).into_iter().map(str::to_string).collect();
        let mut titles: Vec<String> = names.iter().filter_map(|name| template::title(name)).collect();
        if let Some(file) = &file {
            let shown = std::path::Path::new(file).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| file.clone());
            names.insert(0, file.clone());
            titles.insert(0, tr!("ui.template_file_entry", name = &shown));
        }
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        // Choose File… at the right, as the folder rows' Browse; the dropdown fills the rest.
        ui_kit::row(ui, solidcraft_ui_text::tr_by_id(label), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if can_browse {
                    let response = ui_kit::button(ui, tr!("ui.template_file_choose"), ui_kit::Button::Normal);
                    crate::scenario::publish_target(&format!("prefs:pref_{id}:choose_file"), response.rect);
                    if response.clicked() {
                        browse = Some(assembly);
                    }
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let mut selected = names.iter().position(|name| name == chosen).unwrap_or(0);
                    let response = ui_kit::dropdown(ui, &format!("pref_{id}"), &mut selected, &titles);
                    crate::scenario::publish_target(&format!("prefs:{id}"), response.rect);
                    if let Some(file) = &file {
                        response.on_hover_text(file.as_str());
                    }
                    if let Some(name) = names.get(selected) {
                        chosen.clone_from(name);
                    }
                });
            });
        });
    }
    if let Some(assembly) = browse {
        app.pick_open_for(&[solidcraft_engine::io::TEMPLATE_EXT, solidcraft_engine::io::DRAWING_EXT, "json"], move |app, path| {
            // Preferences closed (Cancel or OK) while the dialog was open: its answer belongs to
            // nothing any more.
            if !app.prefs_window.shell.open {
                return;
            }
            let Some(path) = path.filter(|path| super::is_template_file(path)) else { return };
            let p = &mut app.preferences;
            *(if assembly { &mut p.assembly_drawing_template } else { &mut p.part_drawing_template }) = path;
        });
    }
}
