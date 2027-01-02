//! Apply Drawing Template and Save as Drawing Template (#19035), on the Browser's drawing row.
//! Apply opens a window that lists this design's kind of built-ins and a template file, and shows
//! what a dry run of the one picked says before anything changes; its Apply is one undo step. Save
//! asks for a `.scdwgt` file with the save picker, as the engine always writes one. The window's Import
//! SVG… makes a template from another program's sheet format (#38701): it reads the file picked, asks
//! where to save the template, picks that and says what the file held and what was left out. The menu
//! items and `ui.start` of either command open them; `engine.execute` never does.

use std::borrow::Cow;

use serde_json::{Value, json};
use solidcraft_engine::doc::drawing::{Drawing, Sheet, template};
use solidcraft_engine::doc::ids;
use solidcraft_engine::geom::drawing_sheet::PaperSize;
use solidcraft_engine::io::{DRAWING_EXT, TEMPLATE_EXT};
use solidcraft_theme::Tokens;

use crate::SolveApp;
use crate::ui_kit::{self, BackingTooltipExt as _};

/// The command Apply runs, and the id the menu and `ui.start` open its window by.
pub(super) const APPLY: &str = "drawing.template.apply";
/// The command Save runs, and the id the menu and `ui.start` start it by.
pub(super) const SAVE: &str = "drawing.template.save";

/// The command Import SVG… runs.
const IMPORT: &str = "drawing.template.import";

/// The Apply window while it is open.
pub(super) struct ApplyTemplate {
    /// The design tab and the drawing it was opened on: it closes when either is no longer open.
    owner: (u64, u64),
    /// This design's kind of built-ins, as Preferences lists them: (name, title).
    built_ins: Vec<(&'static str, String)>,
    /// The template picked: a built-in's name or a template file's path.
    chosen: Option<String>,
    /// The dry run of a template: its name or path, the revision it was asked at, and the reply or
    /// the engine's refusal. Asked again when the choice or the revision changes, or a file is picked
    /// again.
    answer: Option<(String, u64, Result<Value, String>)>,
    /// What the last import answered, or why it was refused, until another template is picked.
    imported: Option<Result<Value, String>>,
}

/// What the window's body asked for this frame.
#[derive(Default)]
struct Asked {
    /// The built-in clicked.
    built_in: Option<&'static str>,
    file: bool,
    import: bool,
}

fn tr(id: &str) -> &str {
    solidcraft_ui_text::tr(id)
}

impl ApplyTemplate {
    /// The window for the drawing open now; none without one.
    pub(super) fn open(app: &SolveApp) -> Option<Self> {
        let drawing = app.session.drawing(APPLY).ok().filter(|_| super::active(app))?;
        let built_ins = crate::prefs::templates_for(template::is_assembly(&app.session.doc))
            .into_iter()
            .filter_map(|name| Some((name, template::title(name)?)))
            .collect();
        Some(Self { owner: (app.session.uid, drawing.id), built_ins, chosen: None, answer: None, imported: None })
    }

    /// Runs the dry run of the choice when it has no answer at this revision. Never while a picker
    /// is open, since the engine refuses commands then.
    fn ask(&mut self, app: &mut SolveApp) {
        let Some(template) = self.chosen.clone() else { return };
        let revision = app.session.revision;
        if self.answer(revision).is_some() || app.file_picker_busy() {
            return;
        }
        let reply = app.run(APPLY, json!({"template": template, "dry_run": true}));
        self.answer = Some((template, revision, reply));
    }

    /// The dry run's answer for the choice at `revision`, if it was asked.
    fn answer(&self, revision: u64) -> Option<&Result<Value, String>> {
        let (template, at, reply) = self.answer.as_ref()?;
        (self.chosen.as_ref() == Some(template) && *at == revision).then_some(reply)
    }

    /// The template Apply runs: the choice, once its dry run says something changes.
    fn ready(&self, revision: u64) -> Option<String> {
        let Some(Ok(reply)) = self.answer(revision) else { return None };
        let changes = reply["changed"].as_array().is_some_and(|changed| !changed.is_empty());
        self.chosen.clone().filter(|_| changes)
    }

    /// The template file picked, if the choice is one.
    fn file(&self) -> Option<&str> {
        self.chosen.as_deref().filter(|chosen| self.built_ins.iter().all(|(name, _)| name != chosen))
    }
}

/// Draw the Apply window when it is open, and run what it asks for. Called once per frame.
pub(super) fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut form) = app.drawing_workspace.apply_template.take() else { return };
    let Ok(drawing) = app.session.drawing(APPLY).cloned() else { return };
    if !super::active(app) || form.owner != (app.session.uid, drawing.id) {
        return;
    }
    form.ask(app);
    let revision = app.session.revision;
    let ready = form.ready(revision);
    let picker = app.services.pick_open.is_some() && !app.file_picker_busy();
    let mut asked = Asked::default();
    let (closed, action) = ui_kit::Window::new(egui::Id::unique("sc_drawing_apply_template"), "import", tr("cmd.drawing_template_apply"))
        .actions(tr("ui.apply"), tr("ui.cancel"), None)
        .show(ctx, ready.is_some(), |ui| asked = body(ui, &form, &drawing, revision, picker));
    if closed || action == ui_kit::Action::Cancel {
        return;
    }
    if action == ui_kit::Action::Ok
        && let Some(chosen) = ready
    {
        match app.run(APPLY, json!({"template": chosen})) {
            Ok(reply) => {
                // Sheet Settings then warns about the views left outside, as after a paper change.
                if let Some(sheet) = crate::drawing_sheet_page::active_sheet(app) {
                    super::panels::note_outside(app, sheet, &reply);
                }
                return;
            }
            Err(error) => super::say_refused(app, APPLY, &error),
        }
    }
    if let Some(name) = asked.built_in {
        form.chosen = Some(name.to_string());
        form.imported = None;
    }
    if asked.import {
        import_svg(app, form.owner);
    }
    if asked.file {
        let owner = form.owner;
        pick_template_file(app, move |app, path| {
            if let Some(form) = app.drawing_workspace.apply_template.as_mut().filter(|form| form.owner == owner) {
                // A file picked is read again, even at the same path: it may have been put right since.
                // A built-in can't change, so it keeps its answer.
                form.chosen = Some(path);
                form.answer = None;
                form.imported = None;
            }
        });
    }
    app.drawing_workspace.apply_template = Some(form);
}

/// Import SVG…: asks for the file, reads it, then asks where to save the template it makes and picks
/// that. A file that can't be read says why in the window and asks for no name. A cancel at either
/// picker changes nothing.
fn import_svg(app: &mut SolveApp, owner: (u64, u64)) {
    app.pick_open_for(&["svg"], move |app, file| {
        let Some(file) = file.filter(|_| window_of(app, owner).is_some()) else { return };
        if let Err(why) = app.run(IMPORT, json!({"file": file, "dry_run": true})) {
            return note_import(app, owner, Err(why));
        }
        let stem = std::path::Path::new(&file).file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        app.pick_save(&format!("{stem}.{TEMPLATE_EXT}"), &[TEMPLATE_EXT], move |app, path| {
            let Some(path) = path.filter(|_| window_of(app, owner).is_some()) else { return };
            let reply = app.run(IMPORT, json!({"file": file, "path": path}));
            note_import(app, owner, reply);
        });
    });
}

/// The open Apply window, when it is still the one of design tab and drawing `owner`.
fn window_of(app: &mut SolveApp, owner: (u64, u64)) -> Option<&mut ApplyTemplate> {
    app.drawing_workspace.apply_template.as_mut().filter(|form| form.owner == owner)
}

/// Keeps what an import answered for the window to show, and picks the template it wrote.
fn note_import(app: &mut SolveApp, owner: (u64, u64), reply: Result<Value, String>) {
    let Some(form) = window_of(app, owner) else { return };
    if let Some(path) = reply.as_ref().ok().and_then(|reply| reply["path"].as_str()) {
        form.chosen = Some(path.to_owned());
        form.answer = None;
    }
    form.imported = Some(reply);
}

/// What an import made of the file, a line each: the sheet and how much is on it, the texts that fill
/// in, the fields that keep their text, and what was left out. `reply` is `drawing.template.import`'s.
fn import_lines(reply: &Value) -> Vec<String> {
    let count = |key: &str| reply[key].as_u64().unwrap_or_default().to_string();
    let standard = serde_json::from_value::<PaperSize>(reply["sheet"]["standard"].clone()).ok();
    let side = |at: usize| reply["sheet"]["size_mm"][at].as_f64().unwrap_or_default();
    let paper = standard.map_or_else(|| format!("{:.0} × {:.0} mm", side(0), side(1)), super::panels::size_caption);
    let (curves, texts) = (count("curves"), count("texts"));
    let made = [("paper", paper.as_str()), ("curves", curves.as_str()), ("texts", texts.as_str())];
    let mut lines = vec![solidcraft_ui_text::format("ui.drawing_template.imported", &made)];
    let fields = reply["fields"].as_array().map(Vec::as_slice).unwrap_or_default();
    for (id, fills) in [("ui.drawing_template.fills_in", true), ("ui.drawing_template.keeps_text", false)] {
        let named = fields.iter().filter(|field| (field["cell"].is_string() || field["property"].is_string()) == fills);
        let names: Vec<&str> = named.filter_map(|field| field["name"].as_str()).collect();
        if !names.is_empty() {
            lines.push(solidcraft_ui_text::format(id, &[("names", &names.join(", "))]));
        }
    }
    // The command's kinds, told apart as far as someone can act on them.
    let kinds: [(&str, fn(&str) -> bool); 5] = [
        ("ui.drawing_template.skipped_turned", |kind| kind == "turned text"),
        ("ui.drawing_template.skipped_runs", |kind| kind == "text after its first run"),
        ("ui.drawing_template.skipped_points", |kind| kind == "point"),
        ("ui.drawing_template.skipped_curves", |kind| kind == "curve"),
        ("ui.drawing_template.skipped_text", |_| true),
    ];
    let mut counts = [0u64; 5];
    for skipped in reply["skipped"].as_array().into_iter().flatten() {
        let kind = skipped["kind"].as_str().unwrap_or_default();
        if let Some(count) = kinds.iter().position(|(_, is)| is(kind)).and_then(|at| counts.get_mut(at)) {
            *count = count.saturating_add(skipped["count"].as_u64().unwrap_or_default());
        }
    }
    let left: Vec<String> =
        kinds.iter().zip(counts).filter(|(_, count)| *count > 0).map(|((id, _), count)| format!("{} ({count})", tr(id))).collect();
    if !left.is_empty() {
        lines.push(solidcraft_ui_text::format("ui.drawing_template.left_out", &[("items", &left.join(", "))]));
    }
    lines
}

/// The window's body: the built-ins, the file and import buttons, what an import made and the dry
/// run's answer; and what was clicked. Each built-in's handle is `drawing:template:<name>`, the
/// buttons' `drawing:template:file` and `drawing:template:import`.
fn body(ui: &mut egui::Ui, form: &ApplyTemplate, drawing: &Drawing, revision: u64, picker: bool) -> Asked {
    ui_kit::section_heading(ui, tr("ui.drawing_template.built_in"));
    let mut asked = Asked::default();
    for (name, title) in &form.built_ins {
        let row = ui_kit::list_picker(ui, name, title, form.chosen.as_deref() == Some(*name));
        crate::scenario::publish_target(&format!("drawing:template:{name}"), row.rect);
        if row.clicked() {
            asked.built_in = Some(*name);
        }
    }
    ui.add_space(Tokens::get().space_8);
    ui.horizontal_wrapped(|ui| {
        for (id, handle, clicked) in [
            ("ui.drawing_template.file", "drawing:template:file", &mut asked.file),
            ("ui.drawing_template.import", "drawing:template:import", &mut asked.import),
        ] {
            let button =
                ui_kit::button(ui, tr(id), ui_kit::Button::Enabled(picker)).backing_on_disabled_hover_text(tr!("ui.drawing_first.unavailable"));
            crate::scenario::publish_target(handle, button.rect);
            *clicked = button.clicked();
        }
    });
    if let Some(path) = form.file() {
        let name = std::path::Path::new(path).file_name().and_then(std::ffi::OsStr::to_str).unwrap_or(path);
        ui_kit::text(ui, name, ui_kit::Text::Note("drawing_template_file"));
    }
    match &form.imported {
        Some(Ok(reply)) => {
            for line in import_lines(reply) {
                ui_kit::text(ui, &line, ui_kit::Text::Report("drawing_template_imported", false));
            }
        }
        Some(Err(why)) => {
            ui_kit::text(ui, &crate::i18n::tr_diagnostic(why), ui_kit::Text::Error("drawing_template_import_error"));
        }
        None => {}
    }
    if let Some(reply) = form.answer(revision) {
        ui.separator();
        answer(ui, drawing, reply);
    }
    asked
}

/// What the dry run says: the engine's refusal, or each sheet that changes with the typed text it
/// drops, and the views the new sheets leave outside their drawing area.
fn answer(ui: &mut egui::Ui, drawing: &Drawing, reply: &Result<Value, String>) {
    let reply = match reply {
        Ok(reply) => reply,
        Err(error) => {
            ui_kit::text(ui, &crate::i18n::tr_diagnostic(error), ui_kit::Text::Error("drawing_template_error"));
            return;
        }
    };
    let changed = reply["changed"].as_array().map(Vec::as_slice).unwrap_or_default();
    if changed.is_empty() {
        ui_kit::text(ui, tr("ui.drawing_template.unchanged"), ui_kit::Text::Note("drawing_template_unchanged"));
    }
    for change in changed {
        let id = change["sheet"].as_str().and_then(ids::decode);
        let Some(sheet) = drawing.sheets.iter().find(|sheet| Some(sheet.id) == id) else { continue };
        let line = solidcraft_ui_text::format("ui.drawing_template.changes", &[("sheet", &crate::i18n::tr_sheet_name(&sheet.name))]);
        ui_kit::text(ui, &line, ui_kit::Text::Report("drawing_template_changes", false));
        let lost: Vec<Cow<str>> = change["lost"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|cell| cell_label(&drawing.language, sheet, cell))
            .collect();
        if !lost.is_empty() {
            let line = solidcraft_ui_text::format("ui.drawing_template.lost", &[("cells", &lost.join(", "))]);
            ui_kit::text(ui, &line, ui_kit::Text::Report("drawing_template_lost", false));
        }
    }
    let outside = reply["outside"].as_array().map_or(0, Vec::len);
    if outside > 0 {
        super::panels::outside_box(ui, outside, |ui| {
            ui.label(tr("ui.drawing_template.stay"));
        });
    }
}

/// A title block cell by its label on `sheet`, in the drawing's `language` as the sheet prints it,
/// else by its name.
fn cell_label<'a>(language: &str, sheet: &'a Sheet, name: &'a str) -> Cow<'a, str> {
    let cell = sheet.title_block.as_ref().and_then(|block| block.cells.iter().find(|cell| cell.name == name));
    cell.and_then(|cell| cell.label.as_ref()).map_or(Cow::Borrowed(name), |label| solidcraft_engine::paper_words::resolve(language, &label.text))
}

/// Asks for a template file, then runs `then` with its path: only when one was picked and the same
/// design is still open in Drawing, so a cancel or a tab switch while the picker was open does
/// nothing. The first-sheet card's template button and the Apply window's file button use it.
/// Templates are `.scdwgt` files; a `.scdwg` drawing and older `.json` templates still open.
pub(super) fn pick_template_file(app: &mut SolveApp, then: impl FnOnce(&mut SolveApp, String) + 'static) {
    let uid = app.session.uid;
    app.pick_open_for(&[TEMPLATE_EXT, DRAWING_EXT, "json"], move |app, path| {
        if super::active(app)
            && app.session.uid == uid
            && let Some(path) = path
        {
            then(app, path);
        }
    });
}

/// Save as Drawing Template: the save picker, named after the drawing, then `drawing.template.save`
/// to the file picked while the same drawing is still open.
pub(super) fn save(app: &mut SolveApp) {
    let Ok(drawing) = app.session.drawing(SAVE) else { return };
    let owner = (app.session.uid, drawing.id);
    let name = format!("{} template.{TEMPLATE_EXT}", drawing.name);
    app.pick_save(&name, &[TEMPLATE_EXT], move |app, path| {
        let Some(path) = path else { return };
        if !super::active(app) || app.session.open_drawing.map(|id| (app.session.uid, id)) != Some(owner) {
            return;
        }
        match app.run(SAVE, json!({"path": path})) {
            // A `.json` or `.scdwg` name went beside it as `.scdwgt`, and `run` already said so.
            Ok(reply) if reply.get("renamed_from").is_some_and(|from| !from.is_null()) => {}
            Ok(reply) => {
                let written = reply["path"].as_str().unwrap_or(&path);
                app.set_status(solidcraft_ui_text::format("ui.drawing_template.saved", &[("path", written)]), false);
            }
            Err(error) => super::say_refused(app, SAVE, &error),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each thing an import reports has its line, and what isn't there has none.
    #[test]
    fn an_import_says_what_it_made_and_what_it_left_out() {
        let reply = json!({
            "sheet": {"size_mm": [297.0, 210.0], "standard": "a4", "orientation": "landscape"},
            "curves": 7,
            "texts": 5,
            "fields": [
                {"name": "title", "text": "Bracket", "cell": "title"},
                {"name": "Project", "text": "J-17", "property": "project"},
                {"name": "Customer", "text": "ANY"},
            ],
            "skipped": [{"kind": "turned text", "count": 2}, {"kind": "empty text", "count": 1}, {"kind": "text over 4096 bytes", "count": 3}],
        });
        assert_eq!(
            import_lines(&reply),
            [
                "Template made: A4 · 297 × 210 mm. Lines: 7. Texts: 5.",
                "Filled in from the drawing: title, Project",
                "Kept as plain text: Customer",
                "Left out: turned text (2), text that is empty or can't be printed (4)",
            ]
        );
        let plain = json!({"sheet": {"size_mm": [500.0, 250.0], "orientation": "landscape"}, "curves": 1, "texts": 0, "fields": []});
        assert_eq!(import_lines(&plain), ["Template made: 500 × 250 mm. Lines: 1. Texts: 0."]);
    }

    /// No reply, however broken, panics or says less than its first line.
    #[test]
    fn any_import_reply_gives_its_lines() {
        let values =
            [json!(null), json!(-1), json!(u64::MAX), json!("turned text"), json!([]), json!([[], {}, 3]), json!([{"kind": 4, "count": u64::MAX}])];
        let skipped = json!([{"kind": "curve", "count": u64::MAX}, {"kind": "curve", "count": u64::MAX}, {"kind": "new kind", "count": 1}]);
        for a in &values {
            assert!(!import_lines(a).is_empty());
            for b in values.iter().chain([&skipped]) {
                let reply = json!({"sheet": {"size_mm": a, "standard": b}, "curves": b, "texts": a, "fields": b, "skipped": b});
                assert!(!import_lines(&reply).is_empty(), "{reply}");
            }
        }
    }
}
