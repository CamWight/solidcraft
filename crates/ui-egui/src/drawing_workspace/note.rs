//! Placement and editing of sheet notes: their styled text with the format bar ([`super::note_format`]).
use cad_values::Vec2;
use serde_json::json;
use solidcraft_engine::{
    doc::{
        drawing::{note::Note, rich_content::RichContent},
        ids,
    },
    geom::cell::{HAlign, MAX_TEXT_BYTES, Part},
    sketch::Rich,
};
use solidcraft_theme::Tokens;
use std::sync::Arc;

use super::close_panel;
use super::note_format::{self, Styled};
use crate::{
    SolveApp,
    ui_kit::{self, Button},
};

/// The choices of the alignment control, in the order it lists them: where the note's text stands from
/// its place, with the word the commands take for each.
const ALIGNS: [(HAlign, &str, &str, &str); 3] = [
    (HAlign::Left, "left", "ui.drawing_note.align_left", "drawing:note:align:left"),
    (HAlign::Centre, "centre", "ui.drawing_note.align_centre", "drawing:note:align:centre"),
    (HAlign::Right, "right", "ui.drawing_note.align_right", "drawing:note:align:right"),
];

/// The word `drawing.note.add` and `.edit` take for `align`.
fn word(align: HAlign) -> &'static str {
    ALIGNS.iter().find(|(one, ..)| *one == align).map_or("centre", |(_, word, ..)| word)
}

#[derive(Default)]
pub(super) struct Draft {
    /// The note's text as edited: its rich text, the box's text and selection, the next letters' style.
    styled: Styled,
    /// Which end of the text sits at its place: left for a note about to be placed, as the command
    /// has it, and the note's own when one is edited. None for an edited note saved before alignments,
    /// which stays as it is unless the choice is touched (the control has its own entry for it).
    align: Option<HAlign>,
    /// The note being edited was saved before alignments: the control has a fourth entry for its layout
    /// (the block centred, its lines starting at the block's left edge), selected while `align` is None.
    legacy: bool,
    /// The note being edited has linked fields: each is edited as one piece, kept live.
    fields: bool,
    /// Last record displayed, so only locally edited fields are written when the card closes.
    saved: Option<Arc<Note>>,
    /// The preview last drawn: for this text, with the pointer here, on this sheet, aligned so. Drawn
    /// again only when one of them changes.
    shown: Option<(Rich<Part>, Vec2, u64, Option<HAlign>, Option<crate::drawing_sheet_page::Marks>)>,
}

/// How finely a preview's letters are flattened, on paper.
pub(crate) const PREVIEW_TOLERANCE_MM: f64 = 0.01;

fn ready(styled: &Styled) -> bool {
    !styled.text.trim().is_empty() && styled.text.len() <= MAX_TEXT_BYTES
}

/// Whether `note`'s text has a linked field.
fn has_fields(note: &Note) -> bool {
    note.content.joined().0.iter().any(|part| matches!(part, Part::Field { .. }))
}

/// The content `drawing.note.add` and `.edit` take for `rich`: plain parts when it has no style or
/// paragraph setting, else its paragraphs and runs.
fn content(rich: &Rich<Part>) -> serde_json::Value {
    serde_json::to_value(RichContent::new(rich.clone())).unwrap_or_default()
}

impl Draft {
    /// An untouched control follows each new record. A local edit stays until OK or Cancel.
    fn read(&mut self, note: &Arc<Note>) {
        if self.saved.as_ref().is_some_and(|last| Arc::ptr_eq(last, note)) {
            return;
        }
        let last = self.saved.as_deref().filter(|last| last.id == note.id);
        if last.is_none_or(|last| self.align == last.align) {
            self.align = note.align;
        }
        self.legacy = note.align.is_none();
        if last.is_none_or(|last| last.content != note.content) {
            self.fields = has_fields(note);
            // Text not edited here follows the record; an edit stays until OK or Cancel.
            if last.is_none_or(|previous| previous.content.rich() == &self.styled.rich) {
                self.styled = Styled::of(note.content.rich().clone());
            }
        }
        self.saved = Some(Arc::clone(note));
    }
}

pub(super) fn editor(app: &mut SolveApp, ui: &mut egui::Ui, selected: Option<u64>) {
    if let Some(id) = selected {
        let saved = app.session.drawing("drawing.inspect").ok().and_then(|drawing| drawing.notes.get(drawing.notes.index_of(id)?));
        if let Some(note) = saved {
            app.drawing_workspace.note.get_or_insert_with(Draft::default).read(note);
        }
    } else {
        app.drawing_workspace.note.get_or_insert_with(|| Draft { align: Some(HAlign::Left), ..Draft::default() });
    }
    let (cancel, save) = super::inset(ui, |ui| {
        let mut valid = false;
        if let Some(draft) = app.drawing_workspace.note.as_mut() {
            if draft.fields {
                ui_kit::text(ui, tr!("ui.drawing_note.fields"), ui_kit::Text::Note("drawing_note_fields"));
            }
            let height = draft.saved.as_ref().and_then(|note| note.cap_mm).unwrap_or(note_format::BOX_TEXT_MM);
            let id = ui.scope_id().with("note_text");
            let done = draft.styled.steps();
            note_format::bar(ui, &mut draft.styled, height);
            // A click on the bar goes on with the text: the next letters are typed in it. The box gives up the
            // keyboard as it is drawn in a frame with a click elsewhere, so it is asked for once it is drawn.
            let goes_on = draft.styled.steps() != done && ui.input(|input| input.pointer.any_click());
            if goes_on {
                note_format::put_caret(ui, id, &draft.styled);
            }
            let field = note_format::text_box(ui, id, &mut draft.styled);
            if goes_on {
                field.request_focus();
            }
            crate::scenario::publish_rect("drawing:note:text", field.rect);
            valid = ready(&draft.styled);
            let mut labels = ALIGNS.map(|(_, _, key, _)| solidcraft_ui_text::tr_by_id(key)).to_vec();
            let mut targets = ALIGNS.map(|(.., target)| target).to_vec();
            if draft.legacy {
                labels.push(tr!("ui.drawing_note.align_saved"));
                targets.push("drawing:note:align:saved");
            }
            // The entry for the layout a note was saved with is selected until another is chosen; choosing
            // Centre then is per-line centring, a different layout.
            let saved = ALIGNS.len();
            let shown = draft.align.and_then(|shown| ALIGNS.iter().position(|(align, ..)| *align == shown)).unwrap_or(saved);
            let mut index = shown;
            ui_kit::row(ui, tr!("ui.drawing_note.align"), |ui| {
                ui_kit::segmented(ui, &mut index, &labels, ui_kit::Segments { targets: &targets, ..Default::default() })
            });
            if index != shown {
                draft.align = ALIGNS.get(index).map(|(align, ..)| *align);
            }
            if selected.is_none() {
                ui_kit::text(ui, tr!("ui.drawing_note.place"), ui_kit::Text::Note("drawing_note_place"));
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            let cancel = ui_kit::button(ui, tr!("ui.cancel"), Button::Normal).clicked();
            let save = selected.is_some() && ui.add_enabled_ui(valid, |ui| ui_kit::button(ui, tr!("ui.heading_ok"), Button::Normal)).inner.clicked();
            (cancel, save)
        })
        .inner
    });
    if cancel {
        close_panel(app);
    } else if save
        && let Some(id) = selected
        && let Some(draft) = app.drawing_workspace.note.as_ref()
    {
        let Some(saved) = draft.saved.as_deref() else { return };
        // Only what this card edits: the width its lines wrap to is set on the sheet, by the dots at its
        // corners, while the card is open too.
        let mut set = json!({});
        if saved.content.rich() != &draft.styled.rich {
            set["content"] = content(&draft.styled.rich);
        }
        if let Some(align) = draft.align.filter(|align| Some(*align) != saved.align) {
            set["align"] = json!(word(align));
        }
        let params = json!({"note": ids::encode(id), "set": set});
        match app.run("drawing.note.edit", params) {
            Ok(_) => {
                close_panel(app);
            }
            Err(error) => app.set_status(error, true),
        }
    }
}

pub(crate) fn on_sheet(app: &mut SolveApp, painter: &egui::Painter, at: crate::drawing_sheet_page::OnScreen, point: Vec2, sheet: u64, clicked: bool) {
    if !app.drawing_workspace.note.as_ref().is_some_and(|draft| ready(&draft.styled)) {
        return;
    }
    let Some(mut draft) = app.drawing_workspace.note.take() else { return };
    let params = json!({"anchor":{"sheet":ids::encode(sheet)}, "at":[point.x, point.y], "content":content(&draft.styled.rich), "align": draft.align.map(word)});
    // The note as the sheet will draw it once placed: its own group, in the drawing's lettering, at
    // its paper size, in the accent colour as every preview on the sheet is.
    let fresh = draft
        .shown
        .as_ref()
        .is_some_and(|(rich, at, on, align, _)| *rich == draft.styled.rich && *at == point && *on == sheet && *align == draft.align);
    if !fresh {
        let marks = solidcraft_engine::drawing_scene::note_preview_scene(&app.session, &params)
            .ok()
            .map(|scene| crate::drawing_sheet_page::Marks::of(&scene, 0, PREVIEW_TOLERANCE_MM));
        draft.shown = Some((draft.styled.rich.clone(), point, sheet, draft.align, marks));
    }
    if let Some((.., Some(marks))) = &draft.shown {
        at.paint_preview(painter, marks, Vec2::ZERO, Tokens::get().accent);
    }
    app.drawing_workspace.note = Some(draft);
    if clicked {
        match app.run("drawing.note.add", params) {
            Ok(made) => {
                close_panel(app);
                // Selected, so its frame and the dots that set its width show at once.
                let placed = made["note"].as_str().and_then(ids::decode).zip(app.session.open_drawing);
                if let Some((object, drawing)) = placed {
                    crate::viewport::select(app, Some(solidcraft_engine::Sel::Drawing { drawing, object }), false, false);
                }
            }
            Err(error) => app.set_status(error, true),
        }
    }
}
