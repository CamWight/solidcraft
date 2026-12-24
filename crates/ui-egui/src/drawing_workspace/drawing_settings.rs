//! The Drawing Settings window (#19048): the open drawing's projection, line group, dimension offset, text
//! height, decimals and line spacing (#36966), font, language and updates. Each row runs its command with
//! one key as soon as it is picked, or a length typed and left, so each change is one drawing undo step:
//! `drawing.set`, and the offset's and the line spacing's [`SPACING`]. The window reads the drawing every frame, so an undo or redo shows at once.
//! File › Drawing Settings…, the Browser's drawing row and `ui.start` of `drawing.set` open it;
//! `engine.execute` of `drawing.set` never does.

use serde_json::{Value, json};
use solidcraft_engine::doc::drawing::dimension::MAX_DECIMALS;
use solidcraft_engine::doc::drawing::{Drawing, Updates};
use solidcraft_engine::drawing_dimension_paper::{check_line_spacing, stack_mm_for};
use solidcraft_engine::geom::{cell::Projection, paper::line::LineGroup};

use super::panels::{offset_mm, saved_field, shown_offset};
use crate::SolveApp;
use crate::ui_kit;

/// The command every row but the dimension offset and line spacing runs, and the id the menus and `ui.start` open the
/// window by.
pub(crate) const COMMAND: &str = "drawing.set";

/// The command the dimension offset and the line spacing run.
const SPACING: &str = "drawing.dimension_spacing.set";

/// What a row asks for: a command, and the one key and value it takes.
type Change = (&'static str, &'static str, Value);

/// The built-in font's entry in the font list, for automation.
const FONT_BUILT_IN: &str = "drawing:drawing_settings:font:built_in";

/// The window while it is open; the settings themselves live in the drawing.
pub(crate) struct Settings {
    /// The design tab and the drawing it was opened on: it closes when either is no longer open.
    pub(super) owner: (u64, u64),
    /// What is typed in the font list's search field.
    font_filter: String,
    /// The engine's note on why the drawing's text is set in the built-in font, with the font it
    /// was made for: made again only when the drawing's font changes (a pick, an undo, a redo).
    font_note: Option<(String, Note)>,
}

/// A font's note, or the lookup still making it. The lookup reads the font folders: cold, a few
/// hundred milliseconds for a font that isn't installed, so it runs on a worker, not in a frame.
enum Note {
    Ready(Option<String>),
    #[cfg(not(target_arch = "wasm32"))]
    Looking(crate::starting::Worker<Option<String>>),
}

impl Note {
    /// Start the lookup for `font`; made at once where no thread can run it (and on the web, which
    /// has no threads or font folders).
    fn look_up(ctx: &egui::Context, font: &str) -> Self {
        let make = |font: &str| solidcraft_engine::sketch::paper_font_note(&solidcraft_engine::sketch::font_dirs(), font);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let owned = font.to_owned();
            if let Ok(worker) = crate::starting::Worker::spawn("font note", ctx.clone(), move || make(&owned)) {
                return Note::Looking(worker);
            }
        }
        let _ = ctx;
        Note::Ready(make(font))
    }

    /// The note once it is made; none while the lookup runs. Never waits.
    fn poll(&mut self) -> Option<String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Note::Looking(worker) = self {
            *self = match worker.poll() {
                crate::starting::Poll::Running => return None,
                crate::starting::Poll::Done(note) => Note::Ready(note),
                crate::starting::Poll::Failed => Note::Ready(None),
            };
        }
        match self {
            Note::Ready(note) => note.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            Note::Looking(_) => None,
        }
    }

    fn looking(&self) -> bool {
        match self {
            Note::Ready(_) => false,
            #[cfg(not(target_arch = "wasm32"))]
            Note::Looking(_) => true,
        }
    }
}

impl Settings {
    /// The note on `font`, looked up once per font.
    fn note(&mut self, ctx: &egui::Context, font: &str) -> Option<String> {
        if self.font_note.as_ref().is_none_or(|(made_for, _)| made_for != font) {
            self.font_note = Some((font.to_string(), Note::look_up(ctx, font)));
        }
        self.font_note.as_mut().and_then(|(_, note)| note.poll())
    }
}

/// Whether the open window is still looking up its font's note: background work that
/// `Harness::settle` waits for, as it waits for a file loading.
pub(crate) fn looking(app: &SolveApp) -> bool {
    app.drawing_workspace.drawing_settings.as_ref().and_then(|settings| settings.font_note.as_ref()).is_some_and(|(_, note)| note.looking())
}

/// Whether the window can open: in Drawing, with a drawing open.
pub(crate) fn available(app: &SolveApp) -> bool {
    super::active(app) && app.session.drawing(COMMAND).is_ok()
}

/// The window for the drawing open now; none without one.
pub(super) fn open(app: &SolveApp) -> Option<Settings> {
    let drawing = app.session.drawing(COMMAND).ok().filter(|_| super::active(app))?;
    Some(Settings { owner: (app.session.uid, drawing.id), font_filter: String::new(), font_note: None })
}

/// Draw the window when it is open, and run the change a row asked for. Called once per frame.
pub(super) fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut settings) = app.drawing_workspace.drawing_settings.take() else { return };
    let Ok(drawing) = app.session.drawing(COMMAND).cloned() else { return };
    if !super::active(app) || settings.owner != (app.session.uid, drawing.id) {
        return;
    }
    let note = settings.note(ctx, &drawing.font);
    let mut changes = Vec::new();
    let closed = ui_kit::Window::new(egui::Id::unique("sc_drawing_settings"), "settings", tr!("cmd.drawing_set")).show_body(ctx, |ui| {
        changes = rows(app, ui, &drawing, &mut settings.font_filter, note.as_deref());
    });
    for change in changes {
        apply(app, &mut settings, change);
    }
    if !closed {
        app.drawing_workspace.drawing_settings = Some(settings);
    }
}

/// Run a row's command with its one key: one undo step. `drawing.set`'s reply carries the font's note,
/// so a font pick needs no second look at the font folders. A refusal goes to the status line, as a
/// sheet's does.
fn apply(app: &mut SolveApp, settings: &mut Settings, (command, key, value): Change) {
    let mut params = json!({});
    params[key] = value;
    match app.run(command, params) {
        Ok(reply) => {
            if let Some(font) = reply["font"].as_str() {
                settings.font_note = Some((font.to_string(), Note::Ready(reply["font_note"].as_str().map(str::to_string))));
            }
        }
        Err(error) => app.set_status(error, true),
    }
}

/// The window's rows, and the changes they ask for: more than one when a click on another row leaves
/// a typed length.
fn rows(app: &mut SolveApp, ui: &mut egui::Ui, drawing: &Drawing, font_filter: &mut String, note: Option<&str>) -> Vec<Change> {
    let mut changes = Vec::new();
    let projections = [(Projection::First, "ui.first_angle", "first"), (Projection::Third, "ui.third_angle", "third")];
    if let Some(projection) = segments(ui, tr!("ui.drawing_settings.projection"), "projection", drawing.projection, &projections) {
        changes.push((COMMAND, "projection", json!(projection)));
    }

    let label = tr!("ui.drawing_settings.line_group");
    let saved = serde_json::to_value(drawing.line_group).ok();
    let selected = LineGroup::NAMES.iter().position(|name| saved.as_ref().and_then(Value::as_str) == Some(*name));
    let current = selected.and_then(|index| LineGroup::NAMES.get(index)).map(|name| format!("{name} mm")).unwrap_or_default();
    let options = || LineGroup::NAMES.iter().map(|name| (name.to_string(), format!("{name} mm"))).collect::<Vec<_>>();
    if let Some(index) = pick(ui, label, "drawing_settings_line_group", &current, options, selected)
        && let Some(name) = LineGroup::NAMES.get(index)
    {
        changes.push((COMMAND, "line_group", json!(name)));
    }
    help(ui, label, "ui.drawing_settings.line_group_help");

    if let Some(offset) = offset_row(app, ui, drawing) {
        changes.push((SPACING, "offset_mm", json!(offset)));
    }
    changes.extend(dimension_text_rows(app, ui, drawing));

    if let Some(font) = font_row(ui, drawing, font_filter, note) {
        changes.push((COMMAND, "font", json!(font)));
    }

    let label = tr!("ui.drawing_settings.language");
    let tag = drawing.language.as_str();
    let locales = crate::i18n::LOCALES;
    let selected = locales.iter().position(|locale| locale.id == tag);
    // A language outside the catalogs shows its own tag: `Locale::for_language` would say English.
    let current = selected.and_then(|index| locales.get(index)).map_or_else(|| tag.to_string(), |locale| locale.display_name().into_owned());
    let options = || locales.iter().map(|locale| (locale.id.to_string(), locale.display_name().into_owned())).collect::<Vec<_>>();
    if let Some(index) = pick(ui, label, "drawing_settings_language", &current, options, selected)
        && let Some(locale) = locales.get(index)
    {
        changes.push((COMMAND, "language", json!(locale.id)));
    }
    help(ui, label, "ui.drawing_settings.language_help");

    let label = tr!("ui.drawing_settings.updates");
    let updates = [(Updates::Automatic, "ui.drawing_panel.auto", "automatic"), (Updates::Deferred, "ui.drawing_settings.deferred", "deferred")];
    if let Some(updates) = segments(ui, label, "updates", drawing.updates, &updates) {
        changes.push((COMMAND, "updates", json!(updates)));
    }
    if drawing.updates == Updates::Deferred {
        help(ui, label, "ui.drawing_settings.deferred_help");
    }

    ui.separator();
    ui_kit::text(ui, tr!("ui.drawing_settings.drawing_immediate"), ui_kit::Text::Note("drawing_settings_immediate"));
    changes
}

/// A row of segments over `choices` (value, message id, handle suffix): the value picked, when it
/// isn't the drawing's already. Each segment's handle is `drawing:drawing_settings:{key}:{suffix}`.
fn segments<T: Copy + PartialEq>(ui: &mut egui::Ui, label: &str, key: &str, current: T, choices: &[(T, &str, &str)]) -> Option<T> {
    let mut selected = choices.iter().position(|(value, _, _)| *value == current).unwrap_or(choices.len());
    let labels: Vec<&str> = choices.iter().map(|(_, id, _)| solidcraft_ui_text::tr_by_id(id)).collect();
    let targets: Vec<String> = choices.iter().map(|(_, _, suffix)| format!("drawing:drawing_settings:{key}:{suffix}")).collect();
    let targets: Vec<&str> = targets.iter().map(String::as_str).collect();
    let clicked = ui_kit::row(ui, label, |ui| {
        ui_kit::segmented(ui, &mut selected, &labels, ui_kit::Segments { workspace_accent: true, targets: &targets, ..Default::default() })
    });
    choices.get(selected).map(|(value, _, _)| *value).filter(|value| clicked && *value != current)
}

/// A dropdown row showing `current`; its list, `(key, text)` per entry, is built only while it is
/// open. The index picked, when it isn't `selected` already. Each entry's handle is
/// `dialog:list:{id}:{key}`.
fn pick(
    ui: &mut egui::Ui,
    label: &str,
    id: &str,
    current: &str,
    options: impl FnOnce() -> Vec<(String, String)>,
    selected: Option<usize>,
) -> Option<usize> {
    let mut picked = None;
    ui_kit::row(ui, label, |ui| {
        ui_kit::dropdown_menu(ui, id, current, |ui| {
            for (index, (key, text)) in options().iter().enumerate() {
                if ui_kit::list_picker(ui, &format!("{id}:{key}"), text, selected == Some(index)).clicked() {
                    picked = Some(index);
                    ui.close();
                }
            }
        });
    });
    picked.filter(|index| Some(*index) != selected)
}

/// How far new dimensions sit from the part, in millimetres on paper. The offset typed, when it isn't
/// the drawing's already. What isn't a number is refused here; how large it may be is the command's.
fn offset_row(app: &mut SolveApp, ui: &mut egui::Ui, drawing: &Drawing) -> Option<f64> {
    let label = tr!("ui.drawing_settings.dimension_offset");
    let current = drawing.dimension_spacing().offset_mm;
    let typed = mm_field(app, ui, drawing, label, "dimension_offset", shown_offset(current), "");
    help(ui, label, "ui.drawing_settings.dimension_offset_help");
    typed_mm(app, &typed?).filter(|offset| *offset != current)
}

/// How the drawing's dimensions read: their text height, the decimals a new one starts with and how far
/// apart a baseline set's lines stand. How small or large each may be is its command's to say.
fn dimension_text_rows(app: &mut SolveApp, ui: &mut egui::Ui, drawing: &Drawing) -> Vec<Change> {
    let mut changes = Vec::new();
    let label = tr!("ui.drawing_settings.text_height");
    let typed = mm_field(app, ui, drawing, label, "text_height", shown_offset(drawing.text_height), "");
    help(ui, label, "ui.drawing_settings.text_height_help");
    if let Some(height) = typed.and_then(|typed| typed_mm(app, &typed)).filter(|height| *height != drawing.text_height) {
        changes.push((COMMAND, "text_height", json!(height)));
    }

    let label = tr!("ui.drawing_panel.decimals");
    let decimals = usize::from(drawing.decimals());
    let options = || (0..=MAX_DECIMALS).map(|n| (n.to_string(), n.to_string())).collect::<Vec<_>>();
    if let Some(index) = pick(ui, label, "drawing_settings_decimals", &decimals.to_string(), options, Some(decimals)) {
        changes.push((COMMAND, "decimals", json!(index)));
    }
    help(ui, label, "ui.drawing_settings.decimals_help");

    // Empty while it follows the text height, which the hint shows; emptied, it follows it again.
    let label = tr!("ui.drawing_settings.line_spacing");
    let current = drawing.dimension_spacing().line_mm;
    let follows = tr!("ui.drawing_settings.line_spacing_auto", spacing = &shown_offset(stack_mm_for(drawing.text_height)));
    let typed = mm_field(app, ui, drawing, label, "line_spacing", current.map(shown_offset).unwrap_or_default(), &follows);
    help(ui, label, "ui.drawing_settings.line_spacing_help");
    let line_mm = typed.and_then(|typed| if typed.trim().is_empty() { Some(None) } else { typed_mm(app, &typed).map(Some) });
    if let Some(line_mm) = line_mm.filter(|line_mm| *line_mm != current) {
        // Said here in the window's language; the command refuses it by the same rule.
        if let Some(Err(smallest)) = line_mm.map(|mm| check_line_spacing(mm, drawing.text_height)) {
            app.set_status(tr!("ui.drawing_settings.line_spacing_small", smallest = &shown_offset(smallest)), true);
        } else {
            changes.push((SPACING, "line_mm", json!(line_mm)));
        }
    }
    changes
}

/// A row for a length on paper, showing `saved`, or `hint` while that is empty: what was typed when the
/// field is left ([`saved_field`]). Its handle is `drawing:drawing_settings:{key}`.
fn mm_field(app: &SolveApp, ui: &mut egui::Ui, drawing: &Drawing, label: &str, key: &str, saved: String, hint: &str) -> Option<String> {
    let id = ui.make_persistent_id(("drawing_settings", key, app.session.uid, drawing.id));
    let (typed, response) = ui_kit::row(ui, label, |ui| saved_field(ui, id, saved, hint, 0.0));
    crate::scenario::publish_target(&format!("drawing:drawing_settings:{key}"), response.rect);
    typed
}

/// The millimetres `typed` says; what isn't a number is refused in the status line.
fn typed_mm(app: &mut SolveApp, typed: &str) -> Option<f64> {
    let mm = offset_mm(typed);
    if mm.is_none() {
        app.set_status(tr!("ui.drawing_settings.dimension_offset_number"), true);
    }
    mm
}

/// The font row: the built-in font first, then the installed families (listed once in the
/// background, none on the web), never a font file, since drawings name fonts by family. Under it,
/// why the drawing's text is set in the built-in font, when it is. The family picked, when it
/// isn't the drawing's already.
fn font_row(ui: &mut egui::Ui, drawing: &Drawing, filter: &mut String, note: Option<&str>) -> Option<String> {
    let label = tr!("ui.drawing_settings.font");
    let builtin = tr!("sketch_text.builtin_font", family = solidcraft_engine::sketch::DEFAULT_FONT_FAMILY);
    let current = if drawing.font.trim().is_empty() { builtin.clone() } else { drawing.font.clone() };
    let families = crate::sketch_text::families(ui.ctx());
    let mut options = vec![ui_kit::SearchOption { value: "", label: &builtin, handle: Some(FONT_BUILT_IN) }];
    if let Some(list) = &families {
        options.extend(list.iter().map(|family| ui_kit::SearchOption { value: family, label: family, handle: None }));
    }
    let loading = families.is_none().then(|| tr!("sketch_text.loading_fonts"));
    let chosen = ui_kit::row(ui, label, |ui| ui_kit::searchable_dropdown(ui, "drawing_settings_font", &current, filter, &options, None, loading));
    if let Some(note) = note {
        let note = crate::i18n::tr_diagnostic(note);
        ui_kit::below_row_control(ui, label, ui.available_width(), |ui| {
            ui_kit::text(ui, &note, ui_kit::Text::Note("drawing_settings_font_note"));
        });
    }
    let chosen = chosen.filter(|font| *font != drawing.font)?;
    filter.clear();
    Some(chosen)
}

/// A dim help line under the row labelled `label`.
fn help(ui: &mut egui::Ui, label: &str, id: &'static str) {
    ui_kit::below_row_control(ui, label, ui.available_width(), |ui| {
        ui_kit::text(ui, solidcraft_ui_text::tr_by_id(id), ui_kit::Text::Note(id));
    });
}
