//! Placement and editing of sheet notes: their styled text with the format bar ([`super::note_format`]).
use cad_values::Vec2;
use serde_json::{Map, Value, json};
use solidcraft_engine::{
    doc::{
        ModelState,
        bom::Tree,
        drawing::{note::Note, rich_content::RichContent},
        ids,
    },
    geom::cell::{Content, HAlign, MAX_TEXT_BYTES, Part},
    sketch::Rich,
};
use solidcraft_theme::Tokens;
use std::sync::Arc;

use super::note_format::{self, Angle, Styled};
use super::{close_panel, drop_panel};
use crate::{
    SolveApp,
    ui_kit::{self, Action},
};

/// The word `drawing.note.add` and `.edit` take for `align`.
pub(super) fn word(align: HAlign) -> &'static str {
    match align {
        HAlign::Left => "left",
        HAlign::Centre => "centre",
        HAlign::Right => "right",
    }
}

#[derive(Default)]
pub(super) struct Draft {
    /// The note's text as edited: its rich text, the box's text and selection, the next letters' style, and the
    /// note's height and alignment: left for a note about to be placed, as the command has it.
    styled: Styled,
    angle: Angle,
    /// Last record displayed, so only locally edited fields are written when the card closes.
    saved: Option<Arc<Note>>,
    /// What its fields read, under the text.
    reads: Option<Reads>,
    /// The preview last drawn, for the note `drawing.note.add` would make with these parameters. Drawn again only when
    /// one of them changes.
    shown: Option<(serde_json::Value, Option<crate::drawing_sheet_page::Marks>)>,
}

/// What a note's fields read, kept until the fields, the sheet or the design they are read from change: reading a
/// component's mass weighs it.
struct Reads {
    fields: Vec<Part>,
    sheet: Option<usize>,
    revision: u64,
    model: Arc<ModelState>,
    /// The values as the line under the text lists them; empty when none has one.
    values: String,
}

impl Reads {
    /// `fields` read as sheet `sheet` of the open drawing reads them.
    fn new(app: &SolveApp, fields: Vec<Part>, sheet: Option<usize>) -> Reads {
        let model = app.session.model.state();
        let contents: Vec<Content> = fields.iter().map(|field| Content(vec![field.clone()])).collect();
        let read = sheet.zip(app.session.drawing("drawing.inspect").ok()).map(|(at, drawing)| {
            solidcraft_engine::title_block_text::read(&app.session, &mut Tree::new(&app.session.doc, &model), drawing, at, contents.iter())
        });
        let said: Vec<String> = read.unwrap_or_default().into_iter().filter(|value| !value.is_empty()).collect();
        Reads { fields, sheet, revision: app.session.revision, model, values: said.join(", ") }
    }

    fn is_for(&self, app: &SolveApp, fields: &[Part], sheet: Option<usize>) -> bool {
        self.fields == fields && self.sheet == sheet && self.revision == app.session.revision && Arc::ptr_eq(&self.model, &app.session.model.state())
    }
}

/// The values of `draft`'s fields read again if anything they come from changed.
fn read_fields(app: &SolveApp, draft: &mut Draft) {
    let fields = note_format::fields_of(&draft.styled.rich);
    if fields.is_empty() {
        draft.reads = None;
        return;
    }
    let sheet = app.session.drawing("drawing.inspect").ok().and_then(|drawing| match &draft.saved {
        Some(note) => drawing.sheet_of(&note.anchor),
        None => {
            let open = crate::drawing_sheet_page::active_sheet(app)?;
            drawing.sheets.iter().position(|sheet| sheet.id == open)
        }
    });
    if !draft.reads.as_ref().is_some_and(|reads| reads.is_for(app, &fields, sheet)) {
        draft.reads = Some(Reads::new(app, fields, sheet));
    }
}

/// How finely a preview's letters are flattened, on paper.
pub(crate) const PREVIEW_TOLERANCE_MM: f64 = 0.01;

fn ready(styled: &Styled) -> bool {
    !styled.text.trim().is_empty() && too_long(styled).is_none()
}

fn too_long(styled: &Styled) -> Option<String> {
    note_format::too_long(styled.text.len(), MAX_TEXT_BYTES)
}

/// The content `drawing.note.add` and `.edit` take for `rich`: plain parts when it has no style or
/// paragraph setting, else its paragraphs and runs.
fn content(rich: &Rich<Part>) -> serde_json::Value {
    serde_json::to_value(RichContent::new(rich.clone())).unwrap_or_default()
}

impl Draft {
    /// Why it can't be saved; none when it can.
    fn unready(&self) -> Option<String> {
        note_format::unready(self.styled.text.trim().is_empty(), too_long(&self.styled), &self.angle)
    }

    /// An untouched control follows each new record. A local edit stays until OK or Cancel.
    fn read(&mut self, note: &Arc<Note>) {
        if self.saved.as_ref().is_some_and(|last| Arc::ptr_eq(last, note)) {
            return;
        }
        let last = self.saved.as_deref().filter(|last| last.id == note.id);
        let align = if last.is_none_or(|last| self.styled.align == last.align) { note.align } else { self.styled.align };
        let cap_mm = if last.is_none_or(|last| self.styled.cap_mm == last.cap_mm) { note.cap_mm } else { self.styled.cap_mm };
        let leader = |note: &Note| note.has_leader().then_some(note.leader_text);
        let kept = note.has_leader() && last.is_some_and(|last| self.styled.leader_text != leader(last));
        let leader_text = if kept { self.styled.leader_text } else { leader(note) };
        self.angle.follow(last.map(|last| last.rotation), note.rotation);
        if last.is_none_or(|last| last.content != note.content) {
            // Text not edited here follows the record; an edit stays until OK or Cancel.
            if last.is_none_or(|previous| previous.content == RichContent::new(self.styled.said())) {
                self.styled = Styled::of(note.content.rich().clone());
            }
        }
        (self.styled.align, self.styled.cap_mm, self.styled.leader_text) = (align, cap_mm, leader_text);
        self.saved = Some(Arc::clone(note));
    }

    /// `drawing.note.edit`'s `set` for what was changed here; empty when nothing was. The width its lines wrap to is set on
    /// the sheet, by the dots at its corners, while the card is open too.
    fn changes(&self) -> Map<String, Value> {
        let mut set = Map::new();
        let Some(saved) = self.saved.as_deref() else { return set };
        let said = self.styled.said();
        // In the one form a record keeps its text in, so text just saved is no change.
        if saved.content != RichContent::new(said.clone()) {
            set.insert("content".into(), content(&said));
        }
        if saved.cap_mm != self.styled.cap_mm {
            set.insert("cap_mm".into(), json!(self.styled.cap_mm));
        }
        if let Some(leader_text) = self.styled.leader_text.filter(|on| *on != saved.leader_text) {
            set.insert("leader_text".into(), json!(leader_text));
        }
        if let Some(align) = self.styled.align.filter(|align| Some(*align) != saved.align) {
            set.insert("align".into(), json!(word(align)));
        }
        if let Some(degrees) = self.angle.degrees().filter(|degrees| *degrees != saved.rotation) {
            set.insert("rotation".into(), json!(degrees));
        }
        set
    }
}

/// The open window of placed note `id`, when something was changed in it.
fn changed(app: &SolveApp, id: u64) -> Option<&Draft> {
    let draft = app.drawing_workspace.note.as_ref().filter(|draft| draft.saved.as_ref().is_some_and(|saved| saved.id == id))?;
    (!draft.changes().is_empty() || draft.angle.degrees().is_none()).then_some(draft)
}

pub(super) fn is_changed(app: &SolveApp, id: u64) -> bool {
    changed(app, id).is_some()
}

/// Saves what was changed in note `id`'s window, in one undo step, and leaves the window as it is. False when it can't be
/// saved; the status line says why.
pub(super) fn save(app: &mut SolveApp, id: u64) -> bool {
    let there = app.session.drawing("drawing.inspect").is_ok_and(|drawing| drawing.notes.index_of(id).is_some());
    let Some(draft) = changed(app, id).filter(|_| there) else { return true };
    if let Some(why) = draft.unready() {
        app.set_status(why, true);
        return false;
    }
    let mut set = draft.changes();
    // The alignment says which end of the text stands at the note's place: the place goes to that end, so the text stays
    // where it is. A text with no box yet (its font not read) has no other end to go to.
    if let (true, Some(align)) = (set.contains_key("align"), draft.styled.align) {
        let drag = solidcraft_engine::cmd::NoteDrag::changed(&app.session, id, |note| {
            note.content = RichContent::new(draft.styled.said());
            note.cap_mm = draft.styled.cap_mm;
            note.leader_text = draft.styled.leader_text.unwrap_or_default();
            note.rotation = draft.angle.degrees().unwrap_or(note.rotation);
        });
        if let Ok(at) = drag.and_then(|drag| drag.place_aligned(align)) {
            set.insert("at".into(), json!(at));
        }
    }
    match app.run("drawing.note.edit", json!({"note": ids::encode(id), "set": set})) {
        Ok(_) => {
            // The window goes on from the note as it is saved now: kept again at once, nothing is left to save.
            open(app, Some(id));
            true
        }
        Err(error) => {
            super::say_plainly(app, "drawing.note.edit", &error);
            false
        }
    }
}

/// Note `id`'s window, just opened, takes the keyboard, the caret after its text. One shown because the note is
/// selected doesn't: Delete and Esc are the sheet's there.
pub(super) fn ready_to_type(app: &mut SolveApp, id: u64) {
    let Ok(drawing) = app.session.drawing("drawing.inspect") else { return };
    let Some(note) = drawing.notes.index_of(id).and_then(|at| drawing.notes.get(at)) else { return };
    let draft = app.drawing_workspace.note.get_or_insert_with(Draft::default);
    draft.read(note);
    draft.styled.ready_to_type();
}

/// The note the window shows: placed note `selected` as it is saved now, or the tool's, which opens ready to type in.
fn open(app: &mut SolveApp, selected: Option<u64>) {
    if let Some(id) = selected {
        let saved = app.session.drawing("drawing.inspect").ok().and_then(|drawing| drawing.notes.get(drawing.notes.index_of(id)?));
        if let Some(note) = saved {
            app.drawing_workspace.note.get_or_insert_with(Draft::default).read(note);
        }
    } else {
        app.drawing_workspace.note.get_or_insert_with(|| {
            let mut draft = Draft::default();
            draft.styled.align = Some(HAlign::Left);
            draft.styled.ready_to_type();
            draft
        });
    }
}

/// The window's last row, fixed under the others ([`note_format::footer`]). The button pressed.
pub(super) fn buttons(app: &mut SolveApp, ui: &mut egui::Ui, selected: Option<u64>) -> Option<Action> {
    let draft = app.drawing_workspace.note.as_mut()?;
    let unready = draft.unready();
    note_format::footer(ui, &mut draft.styled, selected.is_some(), unready)
}

/// The window's rows. `pressed`: the button of its last row ([`buttons`]) just pressed.
pub(super) fn editor(app: &mut SolveApp, ui: &mut egui::Ui, selected: Option<u64>, pressed: Option<Action>) {
    open(app, selected);
    if let Some(mut draft) = app.drawing_workspace.note.take() {
        read_fields(app, &mut draft);
        app.drawing_workspace.note = Some(draft);
    }
    let mut put_down = false;
    super::inset_to_the_end(ui, |ui| {
        let Some(draft) = app.drawing_workspace.note.as_mut() else { return };
        // The inset's own margin: the rules and the grounds go to the panel's edges.
        let margin = Tokens::get().space_12;
        let id = ui.scope_id().with("note_text");
        note_format::body(ui, id, &mut draft.styled, margin, too_long, |ui, styled| {
            if let Some(reads) = draft.reads.as_ref().filter(|reads| !reads.values.is_empty()) {
                let line = tr!("ui.drawing_note.format.shows", values = &reads.values);
                let shown = ui_kit::text(ui, &line, ui_kit::Text::Note("drawing_note_shows"));
                crate::scenario::publish_rect("drawing:note:shows", shown.rect);
            }
            if selected.is_none() && too_long(styled).is_none() {
                // A click places nothing without a text.
                let step = if styled.text.trim().is_empty() { tr!("ui.note_type_first") } else { tr!("ui.drawing_note.place") };
                ui_kit::text(ui, step, ui_kit::Text::Note("drawing_note_place"));
            }
        });
        // Esc in a box with a text only leaves the box. The tool took the keyboard by itself, so with no text yet it
        // is put down at once.
        put_down = selected.is_none() && draft.styled.text.is_empty() && ui_kit::text_edit_escape_owner(ui.ctx()) == Some(id);
        ui.add_space(margin);
        note_format::leader_row(ui, &mut draft.styled);
        draft.angle.row(ui);
        ui.add_space(margin);
    });
    if put_down {
        app.esc_handled = true;
    }
    let saved = pressed == Some(Action::Ok) && selected.is_some_and(|id| save(app, id));
    if put_down || pressed == Some(Action::Cancel) || saved {
        drop_panel(app);
    }
}

pub(crate) fn on_sheet(app: &mut SolveApp, painter: &egui::Painter, at: crate::drawing_sheet_page::OnScreen, point: Vec2, sheet: u64, clicked: bool) {
    let Some(draft) = app.drawing_workspace.note.as_mut().filter(|draft| ready(&draft.styled)) else { return };
    let Some(turned) = draft.angle.degrees() else {
        if clicked {
            draft.angle.say_refused(painter.ctx());
        }
        return;
    };
    let Some(mut draft) = app.drawing_workspace.note.take() else { return };
    let mut params = json!({"anchor":{"sheet":ids::encode(sheet)}, "at":[point.x, point.y], "content":content(&draft.styled.rich), "align": draft.styled.align.map(word)});
    if let Some(cap_mm) = draft.styled.cap_mm {
        params["cap_mm"] = json!(cap_mm);
    }
    if turned != 0.0 {
        params["rotation"] = json!(turned);
    }
    // The note as the sheet will draw it once placed: its own group, in the drawing's lettering, at
    // its paper size, in the accent colour as every preview on the sheet is.
    if draft.shown.as_ref().is_none_or(|(of, _)| *of != params) {
        let marks = solidcraft_engine::drawing_scene::note_preview_scene(&app.session, &params)
            .ok()
            .map(|scene| crate::drawing_sheet_page::Marks::of(&scene, 0, PREVIEW_TOLERANCE_MM));
        draft.shown = Some((params.clone(), marks));
    }
    if let Some((_, Some(marks))) = &draft.shown {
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
            Err(error) => super::say_plainly(app, "drawing.note.add", &error),
        }
    }
}
