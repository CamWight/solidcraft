//! The Drawing page (#32424): what new drawings start from, and how drawings show on screen. Every
//! drawing setting has its one home here; the templates, sheet and line colours, the Sheets section
//! and the calibration were on the Design page, the font, line group, language and updates were in
//! the Drawing Settings window, the length format and tangent edges were in Sheet Settings, and the
//! units, text height, revision numbering and view-letter reuse were set only by `drawing.set` and
//! templates.
//!
//! While a drawing is open in Drawing, the settings a drawing carries get a This drawing column
//! beside New drawings. A change there runs `drawing.set` with that one setting at once, one drawing
//! undo step; OK and Cancel keep or put back only the preferences. The column reads the drawing every
//! frame, so an undo or redo shows at once. `ui.start` of `drawing.set` opens Preferences here.
//!
//! The centre style's rows (#32487's `drawing.center_style.set`) follow in their own group, built
//! the same way: one command a change, one undo step. Their lengths are typed, as a number, a
//! parameter or a formula, and run on Enter or on leaving the field; Esc puts the length back.
use super::*;
use crate::ui_kit::BackingTooltipExt as _;
use solidcraft_engine::doc::Document;
use solidcraft_engine::doc::drawing::centre_mark::{CentreBreaks, CentreStyle, CentreStyleParts};
use solidcraft_engine::doc::drawing::length_format::{DENOMINATORS, LengthFormat};
use solidcraft_engine::doc::drawing::{Drawing, Units, Updates};
use solidcraft_engine::doc::drawing_view::TangentEdges;
use solidcraft_engine::geom::paper::line::LineGroup;
use solidcraft_engine::geom::revision::Numbering;

/// The command the This drawing column runs, one setting at a time.
const SET: &str = "drawing.set";

/// The command the This drawing column runs for the centre style, one part at a time.
const STYLE: &str = "drawing.center_style.set";

/// The units entry that gives each view its design's unit, as `drawing.set` names it.
const FOLLOW_MODEL: &str = "follow_model";

/// The text heights the lists offer, in millimetres: ISO 3098's series. A drawing set to another
/// height (`drawing.set` takes 1 to 50 mm) shows it as it is.
const TEXT_HEIGHTS: &[f64] = &[1.8, 2.5, 3.5, 5.0, 7.0, 10.0, 14.0, 20.0];

/// The New drawings font list's entry for the interface font, the preference left unset: it starts
/// with a control character, so it is never a family's name.
const INTERFACE_FONT: &str = "\u{1}interface";

/// The projections, each with its label's message id and its handle's last part.
const PROJECTIONS: [(Projection, &str, &str); 2] = [(Projection::First, "ui.first_angle", "first"), (Projection::Third, "ui.third_angle", "third")];

/// The tangent edges choices, each with its label's message id and its handle's last part, which is
/// also its `drawing.set` name.
const TANGENT_EDGES: [(TangentEdges, &str, &str); 2] =
    [(TangentEdges::Hide, "ui.drawing_panel.hide", "hide"), (TangentEdges::Show, "ui.drawing_panel.show", "show")];

/// The numbers revisions may count from, each with its text's message id and its handle key. The
/// revision record takes no other start.
const REVISION_STARTS: [(u8, &str, &str); 2] = [(0, "ui.drawing_settings.revision_from_0", "0"), (1, "ui.drawing_settings.revision_from_1", "1")];

/// Whether a deleted view's letter is given again, each with its text's message id and its handle key.
const VIEW_LETTERS: [(bool, &str, &str); 2] =
    [(true, "ui.drawing_settings.view_letters_reuse", "reuse"), (false, "ui.drawing_settings.view_letters_never", "never")];

/// What of a dimension breaks a centre mark or line, each with its text's message id and its
/// handle's last part, which is also its `drawing.center_style.set` name.
const BREAKS: [(CentreBreaks, &str, &str); 2] = [
    (CentreBreaks::TextAndLines, "ui.drawing_settings.breaks_text_and_lines", "text_and_lines"),
    (CentreBreaks::Text, "ui.drawing_settings.breaks_text", "text"),
];

/// Whether other annotations' text breaks centre marks and lines too, each with its text's message
/// id and its handle's last part.
const BREAK_AT_TEXT: [(bool, &str, &str); 2] =
    [(false, "ui.drawing_settings.break_at_text_off", "off"), (true, "ui.drawing_settings.break_at_text_on", "on")];

/// The page's own state while Preferences is open.
#[derive(Default)]
pub(crate) struct State {
    /// What is typed in each column's font list search field.
    new_font_filter: String,
    this_font_filter: String,
    /// The engine's note on why the open drawing's text is set in the built-in font, with the font
    /// it was made for: made again only when the drawing's font changes (a pick, an undo, a redo).
    font_note: Option<(String, Note)>,
    /// Each length being typed, by its field's handle, with the text so far and the frame it was
    /// last drawn in: from the moment the field takes the keys until Enter, Esc or leaving it. Kept
    /// per field, so a click from one field into another still gives the first one's length.
    typing: std::collections::BTreeMap<String, (String, u64)>,
    /// Why the last value given in a row (by its field's handle) was refused: shown under the row
    /// until a value is given again.
    refused: Option<(String, String)>,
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

impl State {
    /// The note on `font`, looked up once per font.
    fn note(&mut self, ctx: &egui::Context, font: &str) -> Option<String> {
        if self.font_note.as_ref().is_none_or(|(made_for, _)| made_for != font) {
            self.font_note = Some((font.to_string(), Note::look_up(ctx, font)));
        }
        self.font_note.as_mut().and_then(|(_, note)| note.poll())
    }
}

/// Whether the open page is still looking up the drawing's font note: background work that
/// `Harness::settle` waits for, as it waits for a file loading.
pub(crate) fn looking(app: &SolveApp) -> bool {
    app.prefs_window.shell.open && app.prefs_window.drawing.font_note.as_ref().is_some_and(|(_, note)| note.looking())
}

pub(super) fn show(app: &mut SolveApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    // As wide as the longest label, the assembly template's.
    let label_width = t.space_24 * 7.0 + t.space_2;
    ui_kit::settings_page(ui, |ui| {
        ui_kit::settings_heading(ui, tr!(app, "ui.drawing"), tr!(app, "prefs.drawing_note"));
        ui_kit::settings_section(ui, "drawing_settings", tr!(app, "prefs.drawing.settings"), |ui| {
            drawing_settings(app, ui, label_width, Setting::ALL);
        });
        ui_kit::settings_section(ui, "centre_style", tr!(app, "prefs.drawing.centre_style"), |ui| {
            if drawing_settings(app, ui, label_width, Setting::CENTRE) {
                ui_kit::text(ui, solidcraft_ui_text::tr_by_id("ui.drawing_settings.drawing_immediate"), ui_kit::Text::Note("drawing_immediate"));
            }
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

/// A setting a drawing carries: a preference for new drawings, and the open drawing's own.
#[derive(Clone, Copy)]
enum Setting {
    Projection,
    LineGroup,
    Font,
    Language,
    Updates,
    Units,
    TextHeight,
    LengthFormat,
    TangentEdges,
    RevisionNumbering,
    ViewLetters,
    CentreExtension,
    CentreGap,
    CentreMark,
    CentreBreak,
    CentreBreaks,
    CentreBreakAtText,
}

impl Setting {
    /// In the page's order: the rows the Drawing Settings window had first, then the others.
    const ALL: &'static [Setting] = &[
        Self::Projection,
        Self::LineGroup,
        Self::Font,
        Self::Language,
        Self::Updates,
        Self::Units,
        Self::TextHeight,
        Self::LengthFormat,
        Self::TangentEdges,
        Self::RevisionNumbering,
        Self::ViewLetters,
    ];

    /// The centre style's parts, in the page's order: a group of their own, set through
    /// `drawing.center_style.set`.
    const CENTRE: &'static [Setting] =
        &[Self::CentreExtension, Self::CentreGap, Self::CentreMark, Self::CentreBreak, Self::CentreBreaks, Self::CentreBreakAtText];

    /// The command a This drawing change runs.
    fn command(self) -> &'static str {
        match self {
            Self::CentreExtension | Self::CentreGap | Self::CentreMark | Self::CentreBreak | Self::CentreBreaks | Self::CentreBreakAtText => STYLE,
            _ => SET,
        }
    }

    /// Its handles: the New drawings cell's and the This drawing cell's.
    fn handles(self) -> (String, String) {
        (format!("prefs:drawing_{}", self.key()), format!("prefs:this_drawing:{}", self.key()))
    }

    /// Its part of new drawings' centre style `parts`, for a centre style length.
    fn centre_part(self, parts: &mut CentreStyleParts) -> Option<&mut Option<f64>> {
        match self {
            Self::CentreExtension => Some(&mut parts.extension_mm),
            Self::CentreGap => Some(&mut parts.gap_mm),
            Self::CentreMark => Some(&mut parts.mark_mm),
            Self::CentreBreak => Some(&mut parts.break_mm),
            _ => None,
        }
    }

    /// Its length in `style`, for a centre style length.
    fn centre_length(self, style: &CentreStyle) -> Option<f64> {
        match self {
            Self::CentreExtension => Some(style.extension_mm),
            Self::CentreGap => Some(style.gap_mm),
            Self::CentreMark => Some(style.mark_mm),
            Self::CentreBreak => Some(style.break_mm),
            _ => None,
        }
    }

    /// Its command's key, `drawing.set`'s or `drawing.center_style.set`'s, which also names its
    /// handles.
    fn key(self) -> &'static str {
        match self {
            Self::Projection => "projection",
            Self::LineGroup => "line_group",
            Self::Font => "font",
            Self::Language => "language",
            Self::Updates => "updates",
            Self::Units => "units",
            Self::TextHeight => "text_height",
            Self::LengthFormat => "length_format",
            Self::TangentEdges => "tangent_edges",
            Self::RevisionNumbering => "revision_numbering",
            Self::ViewLetters => "view_letters_reuse",
            Self::CentreExtension => "extension_mm",
            Self::CentreGap => "gap_mm",
            Self::CentreMark => "mark_mm",
            Self::CentreBreak => "break_mm",
            Self::CentreBreaks => "breaks",
            Self::CentreBreakAtText => "break_at_text",
        }
    }

    /// Its row's label's message id.
    fn label_id(self) -> &'static str {
        match self {
            Self::Projection => "ui.drawing_settings.projection",
            Self::LineGroup => "ui.drawing_settings.line_group",
            Self::Font => "ui.drawing_settings.font",
            Self::Language => "ui.drawing_settings.language",
            Self::Updates => "ui.drawing_settings.updates",
            Self::Units => "ui.drawing_settings.units",
            Self::TextHeight => "ui.drawing_settings.text_height",
            Self::LengthFormat => "ui.drawing_panel.length_format",
            Self::TangentEdges => "ui.drawing_panel.tangent",
            Self::RevisionNumbering => "ui.drawing_settings.revision_numbering",
            Self::ViewLetters => "ui.drawing_settings.view_letters",
            Self::CentreExtension => "ui.drawing_settings.centre_extension",
            Self::CentreGap => "ui.drawing_settings.centre_gap",
            Self::CentreMark => "ui.drawing_settings.centre_mark",
            Self::CentreBreak => "ui.drawing_settings.centre_break",
            Self::CentreBreaks => "ui.drawing_settings.centre_breaks",
            Self::CentreBreakAtText => "ui.drawing_settings.centre_break_at_text",
        }
    }

    /// Its row's label.
    fn text(self) -> &'static str {
        solidcraft_ui_text::tr_by_id(self.label_id())
    }
}

/// The drawing the This drawing column changes, and the engine's own reason `drawing.set` or
/// `drawing.center_style.set` can't run now (a sheet sketch open), if it can't.
struct Open {
    drawing: std::sync::Arc<Drawing>,
    refused: Option<String>,
    style_refused: Option<String>,
}

impl Open {
    /// Why the command `setting` runs can't run now.
    fn refused(&self, setting: Setting) -> Option<&String> {
        if setting.command() == STYLE { self.style_refused.as_ref() } else { self.refused.as_ref() }
    }
}

/// The drawing open in Drawing now; none outside Drawing or without one.
fn open_drawing(app: &SolveApp) -> Option<Open> {
    if !crate::drawing_workspace::active(app) {
        return None;
    }
    let drawing = app.session.drawing(SET).ok()?.clone();
    let refused =
        |id: &str| solidcraft_engine::find_command(id).and_then(|spec| spec.allowed(&app.session).err()).map(|why| crate::i18n::tr_diagnostic(&why));
    Some(Open { drawing, refused: refused(SET), style_refused: refused(STYLE) })
}

/// `settings`, of those a drawing carries, in the New drawings column, and in This drawing beside it
/// while a drawing is open. Too narrow for two columns of dropdowns, This drawing's rows follow under
/// their own heading instead. A This drawing change runs once the form is drawn. Whether it showed
/// This drawing.
fn drawing_settings(app: &mut SolveApp, ui: &mut egui::Ui, label_width: f32, settings: &[Setting]) -> bool {
    let t = Tokens::get();
    let open = open_drawing(app);
    let new_head = solidcraft_ui_text::tr_by_id("prefs.drawing.new_drawings");
    let this_head = open.as_ref().map(|open| tr!("prefs.drawing.this_drawing", name = &open.drawing.name));
    let note = match &open {
        Some(open) => app.prefs_window.drawing.note(ui.ctx(), &open.drawing.font).map(|note| crate::i18n::tr_diagnostic(&note)),
        None => None,
    };
    let deferred =
        app.preferences.drawing_updates == Some(Updates::Deferred) || open.as_ref().is_some_and(|open| open.drawing.updates == Updates::Deferred);
    // Each cell at least as wide as a dropdown that shows a font's name.
    let side_by_side = ui.available_width() >= label_width + t.space_16 + 2.0 * t.space_24 * 7.0;
    let both = open.as_ref().zip(this_head.as_deref()).filter(|_| side_by_side);
    let (p, state, doc) = (&mut app.preferences, &mut app.prefs_window.drawing, &app.session.doc);
    // A field left for another control gives its length in the frame the control is clicked: both run.
    let mut changes = Vec::new();
    ui_kit::settings_form(ui, label_width, |ui| {
        if let Some((_, head)) = both {
            heads(ui, new_head, head);
        }
        for &setting in settings {
            ui_kit::row(ui, setting.text(), |ui| match both {
                Some((open, head)) => ui.columns(2, |cells| {
                    if let [new, this] = cells {
                        new_cell(new, p, state, doc, setting, new_head);
                        if let Some(asked) = this_cell(this, state, doc, setting, open, head) {
                            changes.push((setting, asked));
                        }
                    }
                }),
                None => new_cell(ui, p, state, doc, setting, new_head),
            });
            help_under(ui, setting, deferred);
            refused_under(ui, setting, state, true, both.is_some());
            if both.is_some() {
                font_note_under(ui, setting, note.as_deref());
            }
        }
        if let (Some(open), Some(head), None) = (&open, &this_head, both) {
            ui_kit::text(ui, head, ui_kit::Text::Heading("drawing_this_drawing"));
            for &setting in settings {
                ui_kit::row(ui, setting.text(), |ui| {
                    if let Some(asked) = this_cell(ui, state, doc, setting, open, head) {
                        changes.push((setting, asked));
                    }
                });
                refused_under(ui, setting, state, false, true);
                font_note_under(ui, setting, note.as_deref());
            }
        }
    });
    for (setting, params) in changes {
        apply(app, setting, params);
    }
    open.is_some()
}

/// The columns' heads over the first row: New drawings, and This drawing with the drawing's name.
fn heads(ui: &mut egui::Ui, new: &str, this: &str) {
    ui_kit::below_row_control(ui, "", ui.available_width(), |ui| {
        ui.columns(2, |cells| {
            if let [left, right] = cells {
                ui_kit::text(left, new, ui_kit::Text::Note("drawing_new_drawings"));
                ui_kit::text(right, this, ui_kit::Text::Note("drawing_this_drawing"));
            }
        });
    });
}

/// The New drawings cell of `setting`: a preference, kept or put back with the others by OK and
/// Cancel. Its handles are `prefs:drawing_{key}` (the projection's `prefs:default_projection`).
fn new_cell(ui: &mut egui::Ui, p: &mut Prefs, state: &mut State, doc: &Document, setting: Setting, head: &str) {
    let name = format!("{} ({head})", setting.text());
    let (id, (handle, _)) = (format!("pref_drawing_{}", setting.key()), setting.handles());
    let template = solidcraft_ui_text::tr_by_id("prefs.drawing.from_template");
    ui_kit::named_control(ui, &name, |ui| match setting {
        Setting::Projection => {
            if let Some(projection) = segments(ui, "prefs:default_projection", p.default_projection, &PROJECTIONS) {
                p.default_projection = projection;
            }
        }
        Setting::LineGroup => {
            let shown = p.drawing_line_group.map_or_else(|| template.to_string(), line_group_text);
            if let Some(group) = choose(ui, &id, &handle, &shown, &p.drawing_line_group, || or_template(line_group_choices())) {
                p.drawing_line_group = group;
            }
        }
        Setting::Font => {
            let current = p.drawing_font.as_deref().unwrap_or(INTERFACE_FONT);
            let interface = solidcraft_ui_text::tr_label("Interface font");
            if let Some(font) = font_choice(ui, &id, &name, &handle, current, &mut state.new_font_filter, Some(interface)) {
                p.drawing_font = (font != INTERFACE_FONT).then_some(font);
            }
        }
        Setting::Language => {
            let shown = p.drawing_language.as_deref().map_or_else(|| template.to_string(), language_text);
            if let Some(language) = choose(ui, &id, &handle, &shown, &p.drawing_language, || or_template(language_choices())) {
                p.drawing_language = language;
            }
        }
        Setting::Updates => {
            let shown = p.drawing_updates.map_or(template, updates_text);
            if let Some(updates) = choose(ui, &id, &handle, shown, &p.drawing_updates, || or_template(updates_choices())) {
                p.drawing_updates = updates;
            }
        }
        Setting::Units => {
            let shown = p.drawing_units.as_deref().map_or_else(|| template.to_string(), units_text);
            if let Some(units) = choose(ui, &id, &handle, &shown, &p.drawing_units, || or_template(units_choices())) {
                p.drawing_units = units;
            }
        }
        Setting::TextHeight => {
            let shown = p.drawing_text_height.map_or_else(|| template.to_string(), mm_text);
            if let Some(height) = choose(ui, &id, &handle, &shown, &p.drawing_text_height, || or_template(text_height_choices())) {
                p.drawing_text_height = height;
            }
        }
        Setting::LengthFormat => {
            let shown = p.drawing_length_format.map_or_else(|| template.to_string(), length_format_text);
            if let Some(format) = choose(ui, &id, &handle, &shown, &p.drawing_length_format, || or_template(length_format_choices())) {
                p.drawing_length_format = format;
            }
        }
        Setting::TangentEdges => {
            let shown = p.drawing_tangent_edges.map_or(template, tangent_edges_text);
            if let Some(edges) = choose(ui, &id, &handle, shown, &p.drawing_tangent_edges, || or_template(tangent_edges_choices())) {
                p.drawing_tangent_edges = edges;
            }
        }
        Setting::RevisionNumbering => {
            let shown = p.drawing_revision_numbering.map_or_else(|| template.to_string(), revision_numbering_text);
            if let Some(numbering) = choose(ui, &id, &handle, &shown, &p.drawing_revision_numbering, || or_template(revision_numbering_choices())) {
                p.drawing_revision_numbering = numbering;
            }
        }
        Setting::ViewLetters => {
            let shown = p.drawing_view_letters_reuse.map_or(template, view_letters_text);
            if let Some(reuse) = choose(ui, &id, &handle, shown, &p.drawing_view_letters_reuse, || or_template(view_letters_choices())) {
                p.drawing_view_letters_reuse = reuse;
            }
        }
        // An empty field is the template's length.
        Setting::CentreExtension | Setting::CentreGap | Setting::CentreMark | Setting::CentreBreak => {
            if let Some(part) = setting.centre_part(&mut p.drawing_centre_style)
                && let Some(mm) = length_field(ui, state, doc, &handle, setting.text(), *part, Some(template))
            {
                *part = mm;
            }
        }
        Setting::CentreBreaks => {
            let current = p.drawing_centre_style.breaks;
            let shown = current.map_or(template, |breaks| listed_text(&BREAKS, breaks));
            if let Some(breaks) = choose(ui, &id, &handle, shown, &current, || or_template(listed(&BREAKS))) {
                p.drawing_centre_style.breaks = breaks;
            }
        }
        Setting::CentreBreakAtText => {
            let current = p.drawing_centre_style.break_at_text;
            let shown = current.map_or(template, |on| listed_text(&BREAK_AT_TEXT, on));
            if let Some(on) = choose(ui, &id, &handle, shown, &current, || or_template(listed(&BREAK_AT_TEXT))) {
                p.drawing_centre_style.break_at_text = on;
            }
        }
    });
}

/// The This drawing cell of `setting`: the change it asks for, as its command's params (its key,
/// and for a length format the fraction with it). Off, saying why, while the engine refuses that
/// command. Its handles are `prefs:this_drawing:{key}`.
fn this_cell(ui: &mut egui::Ui, state: &mut State, doc: &Document, setting: Setting, open: &Open, head: &str) -> Option<Value> {
    let d = &open.drawing;
    let key = setting.key();
    let name = format!("{} ({head})", setting.text());
    let (id, (_, handle)) = (format!("this_drawing_{key}"), setting.handles());
    let refused = open.refused(setting);
    let cell = ui.add_enabled_ui(refused.is_none(), |ui| {
        ui_kit::named_control(ui, &name, |ui| match setting {
            Setting::Projection => segments(ui, &handle, d.projection, &PROJECTIONS).map(|projection| json!({key: projection})),
            Setting::LineGroup => {
                choose(ui, &id, &handle, &line_group_text(d.line_group), &d.line_group, line_group_choices).map(|group| json!({key: group}))
            }
            Setting::Font => font_choice(ui, &id, &name, &handle, &d.font, &mut state.this_font_filter, None).map(|font| json!({key: font})),
            Setting::Language => choose(ui, &id, &handle, &language_text(&d.language), &d.language, language_choices).map(|tag| json!({key: tag})),
            Setting::Updates => choose(ui, &id, &handle, updates_text(d.updates), &d.updates, updates_choices).map(|updates| json!({key: updates})),
            Setting::Units => {
                let units = units_key(&d.units);
                choose(ui, &id, &handle, &units_text(&units), &units, units_choices).map(|units| json!({key: units}))
            }
            Setting::TextHeight => {
                choose(ui, &id, &handle, &mm_text(d.text_height), &d.text_height, text_height_choices).map(|height| json!({key: height}))
            }
            Setting::LengthFormat => {
                choose(ui, &id, &handle, &length_format_text(d.length_format), &d.length_format, length_format_choices).map(length_format_params)
            }
            // A drawing that hasn't chosen draws them as hidden, so Hide shows as picked.
            Setting::TangentEdges => segments(ui, &handle, d.tangent_edges.unwrap_or_default(), &TANGENT_EDGES).map(|edges| json!({key: edges})),
            Setting::RevisionNumbering => {
                let numbering = d.revisions.numbering;
                choose(ui, &id, &handle, &revision_numbering_text(numbering), &numbering, revision_numbering_choices)
                    .map(|numbering| json!({key: numbering}))
            }
            Setting::ViewLetters => {
                let reuse = d.view_letters.reuse;
                choose(ui, &id, &handle, view_letters_text(reuse), &reuse, view_letters_choices).map(|reuse| json!({key: reuse}))
            }
            Setting::CentreExtension | Setting::CentreGap | Setting::CentreMark | Setting::CentreBreak => {
                let current = setting.centre_length(&d.centre_style()).unwrap_or_default();
                length_field(ui, state, doc, &handle, setting.text(), Some(current), None).flatten().map(|mm| json!({key: mm}))
            }
            Setting::CentreBreaks => segments(ui, &handle, d.centre_style().breaks, &BREAKS).map(|breaks| json!({key: breaks})),
            Setting::CentreBreakAtText => segments(ui, &handle, d.centre_style().break_at_text, &BREAK_AT_TEXT).map(|on| json!({key: on})),
        })
    });
    if let Some(why) = refused {
        cell.response.backing_on_disabled_hover_text(why.as_str());
    }
    cell.inner
}

/// Run `setting`'s command with its `params`: one drawing undo step. A `drawing.set` reply carries
/// the font's note, so a font pick needs no second look at the font folders. A refusal goes to the
/// status line and under the row.
fn apply(app: &mut SolveApp, setting: Setting, params: Value) {
    match app.run(setting.command(), params) {
        Ok(reply) => {
            if let Some(font) = reply["font"].as_str() {
                app.prefs_window.drawing.font_note = Some((font.to_string(), Note::Ready(reply["font_note"].as_str().map(str::to_string))));
            }
        }
        Err(error) => {
            app.prefs_window.drawing.refused = Some((setting.handles().1, error.clone()));
            app.set_status(error, true);
        }
    }
}

/// A length on paper typed into the field `handle`, `current` shown until it is typed in: a number
/// in millimetres, a parameter of the design or a formula (`=pitch / 2`), worked out once
/// ([`crate::length_input::paper_mm`]). Enter or leaving the field gives the length typed; Esc puts
/// `current` back and leaves Preferences open. The length it has already gives nothing, and text
/// that is no length gives nothing and says why under the row. `label` names the row. With
/// `unset`, the hint an empty field shows, an emptied field gives no length (`Some(None)`).
fn length_field(
    ui: &mut egui::Ui,
    state: &mut State,
    doc: &Document,
    handle: &str,
    label: &str,
    current: Option<f64>,
    unset: Option<&str>,
) -> Option<Option<f64>> {
    let shown = current.map(mm_text).unwrap_or_default();
    // Text left typing when the page last went (Preferences closed) is not given later.
    let frame = ui.ctx().cumulative_frame_nr();
    if state.typing.get(handle).is_some_and(|(_, seen)| seen + 1 < frame) {
        state.typing.remove(handle);
    }
    let typing = state.typing.get(handle).map(|(text, _)| text.clone());
    let mut text = typing.clone().unwrap_or_else(|| shown.clone());
    let flagged = state.refused.as_ref().is_some_and(|(field, _)| field == handle);
    let (enter, response) = ui_kit::checked_field(ui, &mut text, unset.unwrap_or_default(), flagged);
    crate::scenario::publish_target(handle, response.rect);
    if typing.is_none() && !response.has_focus() {
        return None;
    }
    // Esc and Enter are the field's own: neither closes Preferences.
    if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        state.typing.remove(handle);
        response.surrender_focus();
        return None;
    }
    if response.has_focus() && !enter {
        state.typing.insert(handle.to_string(), (text, frame));
        return None;
    }
    if enter {
        ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    }
    state.typing.remove(handle);
    if text.trim() == shown {
        return None;
    }
    let given = match (text.trim().is_empty(), unset) {
        (true, Some(_)) => Ok(None),
        _ => crate::length_input::paper_mm(doc, &text, label).map(Some),
    };
    match given {
        Ok(mm) => {
            if flagged {
                state.refused = None;
            }
            (mm != current).then_some(mm)
        }
        Err(why) => {
            state.refused = Some((handle.to_string(), why));
            None
        }
    }
}

/// Under `setting`'s row, why the last value given in its New drawings cell (`new`) or its This
/// drawing cell (`this`) was refused.
fn refused_under(ui: &mut egui::Ui, setting: Setting, state: &State, new: bool, this: bool) {
    let Some((handle, why)) = &state.refused else { return };
    let (new_handle, this_handle) = setting.handles();
    if (new && *handle == new_handle) || (this && *handle == this_handle) {
        ui_kit::below_row_control(ui, setting.text(), ui.available_width(), |ui| {
            ui_kit::text(ui, why, ui_kit::Text::Error("drawing_refused"));
        });
    }
}

/// Segments over `choices` (value, message id, handle suffix): the value clicked, when it isn't
/// `current` already. Each segment's handle is `{handle}:{suffix}`.
fn segments<T: Copy + PartialEq>(ui: &mut egui::Ui, handle: &str, current: T, choices: &[(T, &str, &str)]) -> Option<T> {
    let mut selected = choices.iter().position(|(value, _, _)| *value == current).unwrap_or(choices.len());
    let labels: Vec<&str> = choices.iter().map(|(_, id, _)| solidcraft_ui_text::tr_by_id(id)).collect();
    let targets: Vec<String> = choices.iter().map(|(_, _, suffix)| format!("{handle}:{suffix}")).collect();
    let targets: Vec<&str> = targets.iter().map(String::as_str).collect();
    let clicked = ui_kit::segmented(ui, &mut selected, &labels, ui_kit::Segments { intrinsic: true, targets: &targets, ..Default::default() });
    choices.get(selected).map(|(value, _, _)| *value).filter(|value| clicked && *value != current)
}

/// A dropdown showing `shown`; its list, `choices` (value, handle key, text), is built only while it
/// is open. The value picked, when it isn't `current` already. The dropdown's handle is `handle`,
/// each entry's `dialog:list:{id}:{key}`.
fn choose<T: PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    handle: &str,
    shown: &str,
    current: &T,
    choices: impl FnOnce() -> Vec<(T, String, String)>,
) -> Option<T> {
    let mut picked = None;
    let response = ui_kit::dropdown_menu(ui, id, shown, |ui| {
        for (value, key, text) in choices() {
            let selected = value == *current;
            if ui_kit::list_picker(ui, &format!("{id}:{key}"), &text, selected).clicked() {
                picked = (!selected).then_some(value);
                ui.close();
            }
        }
    });
    crate::scenario::publish_target(handle, response.rect);
    picked
}

/// A font list: the interface font first when `interface` names it (the preference left unset),
/// then the built-in font, then the installed families (listed once in the background, none on the
/// web), never a font file, since drawings name fonts by family. The value picked, when it isn't
/// `current` already. `name` is the list's accessible name; its handle is `handle`, and its first
/// entries' `{handle}:interface` and `{handle}:built_in`.
fn font_choice(ui: &mut egui::Ui, id: &str, name: &str, handle: &str, current: &str, filter: &mut String, interface: Option<&str>) -> Option<String> {
    let builtin = tr!("sketch_text.builtin_font", family = solidcraft_engine::sketch::DEFAULT_FONT_FAMILY);
    let shown = match interface {
        Some(text) if current == INTERFACE_FONT => text.to_string(),
        _ if current.trim().is_empty() => builtin.clone(),
        _ => current.to_string(),
    };
    let (interface_handle, builtin_handle) = (format!("{handle}:interface"), format!("{handle}:built_in"));
    let families = crate::sketch_text::families(ui.ctx());
    let mut options = Vec::new();
    if let Some(text) = interface {
        options.push(ui_kit::SearchOption { value: INTERFACE_FONT, label: text, handle: Some(interface_handle.as_str()) });
    }
    options.push(ui_kit::SearchOption { value: "", label: &builtin, handle: Some(builtin_handle.as_str()) });
    if let Some(list) = &families {
        options.extend(list.iter().map(|family| ui_kit::SearchOption { value: family, label: family, handle: None }));
    }
    let loading = families.is_none().then(|| tr!("sketch_text.loading_fonts"));
    let chosen = ui_kit::searchable_dropdown(ui, id, &shown, filter, &options, None, loading);
    if let Some(rect) = crate::scenario::rect_of(&format!("dialog:widget:{name}")) {
        crate::scenario::publish_target(handle, rect);
    }
    let chosen = chosen.filter(|font| font != current)?;
    filter.clear();
    Some(chosen)
}

/// A dim line under the row labelled `label`.
fn note_under(ui: &mut egui::Ui, label: &str, text: &str, key: &str) {
    ui_kit::below_row_control(ui, label, ui.available_width(), |ui| {
        ui_kit::text(ui, text, ui_kit::Text::Note(key));
    });
}

/// The help under `setting`'s row; Deferred's only while one of its columns is deferred.
fn help_under(ui: &mut egui::Ui, setting: Setting, deferred: bool) {
    let help = match setting {
        Setting::LineGroup => "ui.drawing_settings.line_group_help",
        Setting::Language => "ui.drawing_settings.language_help",
        Setting::Updates if deferred => "ui.drawing_settings.deferred_help",
        Setting::Units => "ui.drawing_settings.units_help",
        Setting::TextHeight => "ui.drawing_settings.text_height_help",
        Setting::LengthFormat => "ui.drawing_settings.length_format_help",
        Setting::TangentEdges => "ui.drawing_settings.tangent_edges_help",
        Setting::RevisionNumbering => "ui.drawing_settings.revision_numbering_help",
        Setting::CentreExtension => "ui.drawing_settings.centre_lengths_help",
        Setting::CentreBreakAtText => "ui.drawing_settings.centre_break_at_text_help",
        _ => return,
    };
    note_under(ui, setting.text(), solidcraft_ui_text::tr_by_id(help), help);
}

/// Under the Font row, why the open drawing's text is set in the built-in font, when it is.
fn font_note_under(ui: &mut egui::Ui, setting: Setting, note: Option<&str>) {
    if let (Setting::Font, Some(note)) = (setting, note) {
        note_under(ui, setting.text(), note, "drawing_font_note");
    }
}

/// ISO 128's line groups: each with its name, which is its handle key, and its text.
fn line_group_choices() -> Vec<(LineGroup, String, String)> {
    LineGroup::NAMES.iter().filter_map(|name| Some((serde_json::from_value(json!(name)).ok()?, name.to_string(), format!("{name} mm")))).collect()
}

fn line_group_text(group: LineGroup) -> String {
    serde_json::to_value(group).ok().and_then(|name| name.as_str().map(|name| format!("{name} mm"))).unwrap_or_default()
}

/// The interface's catalogs as drawing languages: each tag, its handle key, and its own name.
fn language_choices() -> Vec<(String, String, String)> {
    crate::i18n::LOCALES.iter().map(|locale| (locale.id.to_string(), locale.id.to_string(), locale.display_name().into_owned())).collect()
}

/// A language by its catalog's own name; a tag outside the catalogs as itself (`Locale::for_language`
/// would say English).
fn language_text(tag: &str) -> String {
    crate::i18n::LOCALES.iter().find(|locale| locale.id == tag).map_or_else(|| tag.to_string(), |locale| locale.display_name().into_owned())
}

fn updates_choices() -> Vec<(Updates, String, String)> {
    [Updates::Automatic, Updates::Deferred]
        .into_iter()
        .map(|updates| (updates, updates_key(updates).to_string(), updates_text(updates).to_string()))
        .collect()
}

fn updates_key(updates: Updates) -> &'static str {
    match updates {
        Updates::Automatic => "automatic",
        Updates::Deferred => "deferred",
    }
}

fn updates_text(updates: Updates) -> &'static str {
    solidcraft_ui_text::tr_by_id(match updates {
        Updates::Automatic => "ui.drawing_panel.auto",
        Updates::Deferred => "ui.drawing_settings.deferred",
    })
}

/// The units a drawing may be given in, as the lists offer them: Follow model, then the units of
/// new designs; each with its handle key, which is its `drawing.set` name, and its text.
fn units_choices() -> Vec<(String, String, String)> {
    std::iter::once(FOLLOW_MODEL).chain(UNITS.iter().copied()).map(|units| (units.to_string(), units.to_string(), units_text(units))).collect()
}

/// A drawing's units as `drawing.set` names them.
fn units_key(units: &Units) -> String {
    match units {
        Units::FollowModel => FOLLOW_MODEL.to_string(),
        Units::Fixed { unit } => unit.clone(),
    }
}

/// Units by `drawing.set`'s name: Follow model in words, a unit as it is written (`mm`).
fn units_text(units: &str) -> String {
    if units == FOLLOW_MODEL { solidcraft_ui_text::tr_by_id("ui.drawing_settings.follow_model").to_string() } else { units.to_string() }
}

/// The text heights of ISO 3098's series, each with its handle key (`3.5`) and its text.
fn text_height_choices() -> Vec<(f64, String, String)> {
    TEXT_HEIGHTS.iter().map(|&height| (height, height.to_string(), mm_text(height))).collect()
}

/// A length on paper as the lists and fields show it: `3.5 mm`.
fn mm_text(mm: f64) -> String {
    format!("{mm} mm")
}

/// The length formats the lists offer: Decimal, then fractional inches rounded to each fraction a
/// drawing takes; each with its handle key (`decimal`, `fractional_inch_16`) and its text.
fn length_format_choices() -> Vec<(LengthFormat, String, String)> {
    std::iter::once(LengthFormat::Decimal)
        .chain(DENOMINATORS.iter().map(|&denominator| LengthFormat::FractionalInch { denominator }))
        .map(|format| (format, length_format_key(format), length_format_text(format)))
        .collect()
}

fn length_format_key(format: LengthFormat) -> String {
    match format {
        LengthFormat::Decimal => "decimal".to_string(),
        LengthFormat::FractionalInch { denominator } => format!("fractional_inch_{denominator}"),
    }
}

/// Decimal, or fractional inches with the fraction they round to (`Fractional inches 1/16`).
fn length_format_text(format: LengthFormat) -> String {
    match format {
        LengthFormat::Decimal => solidcraft_ui_text::tr_by_id("ui.drawing_panel.length_decimal").to_string(),
        LengthFormat::FractionalInch { denominator } => {
            format!("{} 1/{denominator}", solidcraft_ui_text::tr_by_id("ui.drawing_panel.length_fraction"))
        }
    }
}

/// `format` as `drawing.set` and `drawing.create` take it: the format, with its fraction when it has
/// one, in one params object, so a pick is one call and one undo step.
pub(super) fn length_format_params(format: LengthFormat) -> Value {
    match format {
        LengthFormat::Decimal => json!({"length_format": "decimal"}),
        LengthFormat::FractionalInch { denominator } => json!({"length_format": "fractional_inch", "fraction_denominator": denominator}),
    }
}

/// Hide and Show, each with its handle key, which is its `drawing.set` name, and its text.
fn tangent_edges_choices() -> Vec<(TangentEdges, String, String)> {
    TANGENT_EDGES.iter().map(|&(edges, id, key)| (edges, key.to_string(), solidcraft_ui_text::tr_by_id(id).to_string())).collect()
}

fn tangent_edges_text(edges: TangentEdges) -> &'static str {
    TANGENT_EDGES.iter().find(|(value, _, _)| *value == edges).map_or("", |(_, id, _)| solidcraft_ui_text::tr_by_id(id))
}

/// From 0 and From 1, each with its handle key (`0`) and its text.
fn revision_numbering_choices() -> Vec<(Numbering, String, String)> {
    REVISION_STARTS.iter().map(|&(start, id, key)| (Numbering { start }, key.to_string(), solidcraft_ui_text::tr_by_id(id).to_string())).collect()
}

/// From 0 or From 1; a start the list doesn't have, which no drawing may hold, as its number.
fn revision_numbering_text(numbering: Numbering) -> String {
    REVISION_STARTS
        .iter()
        .find(|(start, _, _)| *start == numbering.start)
        .map_or_else(|| numbering.start.to_string(), |(_, id, _)| solidcraft_ui_text::tr_by_id(id).to_string())
}

/// Give a deleted view's letter again, and Never give a letter twice, each with its handle key.
fn view_letters_choices() -> Vec<(bool, String, String)> {
    listed(&VIEW_LETTERS)
}

fn view_letters_text(reuse: bool) -> &'static str {
    listed_text(&VIEW_LETTERS, reuse)
}

/// A fixed list's entries (value, text's message id, handle key) as a dropdown's choices.
fn listed<T: Copy>(entries: &[(T, &str, &str)]) -> Vec<(T, String, String)> {
    entries.iter().map(|&(value, id, key)| (value, key.to_string(), solidcraft_ui_text::tr_by_id(id).to_string())).collect()
}

/// The text of `value`'s entry in a fixed list.
fn listed_text<T: PartialEq>(entries: &[(T, &'static str, &str)], value: T) -> &'static str {
    entries.iter().find(|(entry, _, _)| *entry == value).map_or("", |(_, id, _)| solidcraft_ui_text::tr_by_id(id))
}

/// `choices` as a preference's: From the template (left unset) first, then each one set.
fn or_template<T>(choices: Vec<(T, String, String)>) -> Vec<(Option<T>, String, String)> {
    let template = (None, "template".to_string(), solidcraft_ui_text::tr_by_id("prefs.drawing.from_template").to_string());
    std::iter::once(template).chain(choices.into_iter().map(|(value, key, text)| (Some(value), key, text))).collect()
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
