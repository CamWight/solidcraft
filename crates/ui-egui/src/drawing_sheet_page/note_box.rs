//! A note's width, gripped on its sheet (#27222). Selected alone, a note shows a thin frame round its
//! text's box, along its lines (level, unless the note itself is turned: #34834), and a square on each
//! corner of it. The frame stands the same way off the text at every zoom, so no square covers a letter. A
//! drag of any of them sets the width its lines wrap to, and nothing else: the text reflows under the pointer, its
//! leaders meeting the new box; the other side stays where it is, whichever way the text is aligned. The
//! width stops at the widest word and at a note's own limits ([`NoteDrag::width_dragged`]). Release sends
//! one `drawing.note.edit` (one undo step) of the width, with the note's place where its alignment doesn't
//! hold the other side by itself. A double-click on a corner takes the width away. The window sets a note's
//! width here only, its card open or not. Only the dragged note is laid out, and only when the width
//! changes. The drag never leaves what the drawing takes, so it has no refusal to say. Every box here is on
//! the text's own axes, and [`NoteBox::turn`] puts it on paper.
use std::rc::Rc;

use cad_values::Vec2;
use egui::{Color32, CursorIcon, Modifiers, Pos2, Rect, Shape, Stroke};
use serde_json::{Value, json};
use solidcraft_engine::Sel;
use solidcraft_engine::cmd::{NoteDrag, NoteSide};
use solidcraft_engine::doc::ids::encode;
use solidcraft_engine::drawing_dimension_paper::Turn;
use solidcraft_engine::geom::Aabb2;

use super::grips::{GRAB_PX, GripSet, Handle, LINE_PX, Look, SQUARE_PX, Sheet, grip_at};
use super::{Marks, OnScreen};
use crate::SolveApp;
use crate::drawing_workspace::{kinds, note::PREVIEW_TOLERANCE_MM};

const EDIT: &str = "drawing.note.edit";

/// How far outside its text a note's frame is drawn and gripped (screen points): half a square, its line
/// and a little paper between. It clears the text however the note is turned.
const ROOM_PX: f32 = SQUARE_PX / 2.0 + LINE_PX + 2.0;

/// A corner of a note's frame: the side a drag of it moves, which end of that side it is on, and whether
/// the text runs more up the paper than across it, for the pointer to point along it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Corner {
    side: NoteSide,
    upper: bool,
    upright: bool,
}

/// A note's text box as its grips have it.
#[derive(Clone)]
pub(super) struct NoteBox {
    id: u64,
    /// How far its text is turned.
    turn: Turn,
    /// The box as the sheet draws it now.
    drawn: Aabb2,
    /// The note made ready to lay out, once a grip is pressed: none where it can't be, and the drag
    /// then changes nothing.
    ready: Option<Rc<Ready>>,
    dragged: Option<Dragged>,
}

/// A note read for one drag, and laid out as it is when the drag starts.
struct Ready {
    drag: NoteDrag,
    kept: Rc<Laid>,
}

/// Where a drag has a side of the box: how wide its lines may be there, and the note laid out so.
#[derive(Clone)]
struct Dragged {
    side: NoteSide,
    width_mm: f64,
    laid: Rc<Laid>,
}

/// The note laid out alone, for the window to draw.
struct Laid {
    at: [f64; 2],
    text_box: Aabb2,
    marks: Marks,
}

/// `drag`'s note with a side `dragged` to a wrap width, or as it is.
fn lay(drag: &NoteDrag, dragged: Option<(NoteSide, f64)>) -> Option<Rc<Laid>> {
    #[cfg(test)]
    layouts::count();
    let laid = drag.laid(dragged).ok()?;
    Some(Rc::new(Laid { at: laid.at, text_box: laid.text_box_mm, marks: Marks::of(&laid.scene, 0, PREVIEW_TOLERANCE_MM) }))
}

impl NoteBox {
    /// Note `id`'s box as `sheet` draws it. None for a note drawn without its text, and while the note
    /// or the view it sits on is drawn out of date: its box would be the old one.
    pub(super) fn of(sheet: Sheet, id: u64) -> Option<NoteBox> {
        let state = sheet.notes.iter().find(|one| one.note == id)?;
        if sheet.stale_notes.contains(&id) || state.view.is_some_and(|view| sheet.stale.contains(&view)) {
            return None;
        }
        let turn = Turn::of(sheet.drawing.notes.by_id(id)?.rotation);
        let drawn = state.text_box_mm?.into_iter().map(|corner| turn.back(corner)).collect();
        Some(NoteBox { id, turn, drawn, ready: None, dragged: None })
    }

    /// The box of its text, as wide as its lines may be.
    fn frame(&self) -> Aabb2 {
        let [left, right] = self.sides();
        let text = self.laid().map_or(self.drawn, |laid| laid.text_box);
        Aabb2 { min: Vec2::new(left, text.min.y), max: Vec2::new(right, text.max.y) }
    }

    /// Its frame as `at` shows it: [`NoteBox::frame`] with [`ROOM_PX`] round it.
    fn frame_on(&self, at: OnScreen) -> Aabb2 {
        self.frame().inflated(f64::from(ROOM_PX) / at.scale)
    }

    /// The left and the right of the width its lines wrap to while a side is dragged, else of its box.
    fn sides(&self) -> [f64; 2] {
        let now = self.kept().map_or(self.drawn, |kept| kept.text_box);
        match &self.dragged {
            None => [now.min.x, now.max.x],
            Some(Dragged { side: NoteSide::Left, width_mm, .. }) => [now.max.x - width_mm, now.max.x],
            Some(Dragged { side: NoteSide::Right, width_mm, .. }) => [now.min.x, now.min.x + width_mm],
        }
    }

    fn kept(&self) -> Option<&Rc<Laid>> {
        self.ready.as_ref().map(|ready| &ready.kept)
    }

    /// The note laid out where the drag has it.
    fn laid(&self) -> Option<&Rc<Laid>> {
        self.dragged.as_ref().map(|dragged| &dragged.laid).or_else(|| self.kept())
    }

    fn paint_ink(&self, painter: &egui::Painter, at: OnScreen, colour: Color32) {
        if let Some(laid) = self.laid() {
            at.paint_preview(painter, &laid.marks, Vec2::ZERO, colour);
        }
    }

    /// A thin frame round its text, as wide as its lines may be: always there while the note is selected
    /// alone, and round what a drag shows. Its leaders cross it to end at the text.
    fn paint_frame(&self, painter: &egui::Painter, at: OnScreen, colour: Color32) {
        let Aabb2 { min, max } = self.frame_on(at);
        let corners = [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)].map(|corner| at.screen(self.turn.on(corner)));
        crate::scenario::publish_rect("drawing:note:frame", Rect::from_points(&corners));
        painter.add(Shape::closed_line(corners.to_vec(), Stroke::new(1.0, colour.gamma_multiply(0.45))));
    }

    /// The box its text takes where the drag has it, for tests of what the drag shows.
    #[cfg(test)]
    pub(super) fn shown(&self) -> Option<Aabb2> {
        self.laid().map(|laid| laid.text_box)
    }
}

impl std::fmt::Debug for NoteBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let dragged = self.dragged.as_ref().map(|dragged| (dragged.side, dragged.width_mm));
        f.debug_struct("NoteBox").field("id", &self.id).field("drawn", &self.drawn).field("dragged", &dragged).finish_non_exhaustive()
    }
}

/// The same note with the same side at the same width: how it is laid out follows from them.
impl PartialEq for NoteBox {
    fn eq(&self, other: &NoteBox) -> bool {
        let dragged = |set: &NoteBox| set.dragged.as_ref().map(|dragged| (dragged.side, dragged.width_mm));
        self.id == other.id && self.turn == other.turn && self.drawn == other.drawn && dragged(self) == dragged(other)
    }
}

impl GripSet for NoteBox {
    type Grip = Corner;

    fn command(&self) -> &'static str {
        EDIT
    }

    fn object(&self) -> u64 {
        self.id
    }

    /// The corners of its frame. None round a text drawn too narrow to set a width by: a drag there moves the
    /// note.
    fn handles(&self, at: OnScreen) -> Vec<Handle<Corner>> {
        if self.dragged.is_none() && self.frame().size().x * at.scale < 3.0 * f64::from(GRAB_PX) {
            return Vec::new();
        }
        let frame = self.frame_on(at);
        let along = self.turn.on(Vec2::new(1.0, 0.0));
        let upright = along.y.abs() > along.x.abs();
        let corner = |side, upper, name: &str| {
            let x = if side == NoteSide::Left { frame.min.x } else { frame.max.x };
            let y = if upper { frame.max.y } else { frame.min.y };
            Handle { grip: Corner { side, upper, upright }, at: self.turn.on(Vec2::new(x, y)), look: Look::Square, name: name.into() }
        };
        vec![
            corner(NoteSide::Left, true, "note_top_left"),
            corner(NoteSide::Right, true, "note_top_right"),
            corner(NoteSide::Left, false, "note_bottom_left"),
            corner(NoteSide::Right, false, "note_bottom_right"),
        ]
    }

    /// A press on the text itself moves the note, as an unselected one does: no grip takes it.
    fn off_handle(&self, _: OnScreen, _: Pos2) -> Option<Corner> {
        None
    }

    fn pressed(mut self, app: &SolveApp, _: Corner) -> NoteBox {
        self.ready = NoteDrag::new(&app.session, self.id).ok().and_then(|drag| Some(Rc::new(Ready { kept: lay(&drag, None)?, drag })));
        self
    }

    fn reshape(&self, grip: Corner, press: Vec2, by: Vec2, held: Modifiers) -> NoteBox {
        self.reshape_on(self, grip, press, by, held)
    }

    /// Laid out again only when the width it wraps to changes; a width it can't be laid out at leaves
    /// it where it was.
    fn reshape_on(&self, last: &NoteBox, Corner { side, .. }: Corner, _: Vec2, by: Vec2, _: Modifiers) -> NoteBox {
        let along = self.turn.back(by).x;
        let out = match side {
            NoteSide::Left => -along,
            NoteSide::Right => along,
        };
        let width = self.ready.as_ref().and_then(|ready| Some((ready, ready.drag.width_dragged(out)?)));
        let dragged = width.and_then(|(ready, width_mm)| match &last.dragged {
            Some(shown) if shown.side == side && shown.width_mm == width_mm => Some(shown.clone()),
            shown => lay(&ready.drag, Some((side, width_mm))).map(|laid| Dragged { side, width_mm, laid }).or_else(|| shown.clone()),
        });
        NoteBox { dragged, ..self.clone() }
    }

    /// The width, and the note's place when it moved to hold the box's other side.
    fn release(&self) -> Result<Value, String> {
        // Only a changed shape is released ([`super::grips`]), and a change has its side.
        let Some(dragged) = &self.dragged else { return Ok(json!({"note": encode(self.id), "set": {}})) };
        let mut set = json!({"wrap_mm": dragged.width_mm});
        if self.kept().is_some_and(|kept| kept.at != dragged.laid.at) {
            set["at"] = json!(dragged.laid.at);
        }
        Ok(json!({"note": encode(self.id), "set": set}))
    }

    /// The note as the release draws it, in its frame.
    fn paint_live(&self, painter: &egui::Painter, at: OnScreen, colour: Color32) {
        self.paint_ink(painter, at, colour);
        self.paint_frame(painter, at, colour);
    }

    fn paint_still(&self, painter: &egui::Painter, at: OnScreen, colour: Color32) {
        self.paint_frame(painter, at, colour);
    }

    fn cursor(corner: Corner) -> CursorIcon {
        if corner.upright { CursorIcon::ResizeVertical } else { CursorIcon::ResizeHorizontal }
    }

    fn draws_itself(&self) -> bool {
        self.kept().is_some()
    }

    fn paint_let_go(&self, painter: &egui::Painter, at: OnScreen, colour: Color32) {
        self.paint_ink(painter, at, colour);
    }
}

/// The note or callout selected alone, when a corner of its frame is at `screen`.
pub(super) fn corner_at(app: &SolveApp, at: OnScreen, sheet: Sheet, screen: Pos2) -> Option<u64> {
    let [Sel::Drawing { drawing, object }] = app.session.selection.as_slice() else { return None };
    if *drawing != sheet.drawing.id || !matches!(kinds::grips(sheet.drawing, *object), Some(kinds::Grips::NoteSides | kinds::Grips::Callout)) {
        return None;
    }
    grip_at(&NoteBox::of(sheet, *object)?, at, screen).map(|_| *object)
}

/// A double-click at `screen` on a corner of the note or callout selected alone: its width goes, so each line
/// is as long as its text, in one `drawing.note.edit` (one undo step; none for a note with no width).
/// False when no such grip is there.
pub(super) fn fit_at(app: &mut SolveApp, at: OnScreen, sheet: Sheet, screen: Pos2) -> bool {
    let Some(id) = corner_at(app, at, sheet, screen) else { return false };
    if sheet.drawing.notes.by_id(id).is_some_and(|note| note.wrap_mm.is_some())
        && let Err(error) = app.run(EDIT, json!({"note": encode(id), "set": {"wrap_mm": null}}))
    {
        crate::drawing_workspace::say_refused(app, EDIT, &error);
    }
    true
}

/// Counts the layouts a drag asks for on this thread, for tests of when it lays out.
#[cfg(test)]
pub(super) mod layouts {
    use std::cell::Cell;

    thread_local! {
        static LAID: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn count() {
        LAID.with(|laid| laid.set(laid.get() + 1));
    }

    /// The layouts asked for since the last ask.
    pub(in crate::drawing_sheet_page) fn take() -> usize {
        LAID.with(|laid| laid.replace(0))
    }
}
