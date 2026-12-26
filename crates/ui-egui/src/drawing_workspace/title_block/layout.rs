//! The Title Block window's Layout tab (#19012): the block's cells moved, resized, taken out and put in on
//! its picture. What a step does to the block is [`title_block_layout`]'s; here are the pointer, the keys
//! and the words for it.
//!
//! - **Nothing is sent before OK or Apply.** The steps change [`Layout::now`], which the picture shows as it
//!   prints; Ctrl+Z and Ctrl+Y step through them, and never reach the design under the window.
//! - **What a press takes is decided at the press** ([`title_block_layout::grab`]) and stays so for the whole
//!   drag. A drag always starts from the block as it was at the press, so it gives back what it took on the
//!   way. Esc ends the drag alone.
//! - **A cell taken out waits in the list** with its text, its logo and its letters, as it was.
//! - **A locked cell keeps its size** while others change. Locks belong to the open app, by drawing and sheet
//!   ([`KeptLocks`]): they are in no file and on no paper.
//!
//! - **The block can be looked at in another language** ([`Layout::preview`]): only its picture changes, never the
//!   drawing. The built-in labels are checked in every language, one a frame, and the cells that have too
//!   little room for one can be widened at once.
//! - **A cell of one's own** is the list's last entry; any cell's label can be typed. A built-in label that was
//!   changed follows the drawing's language no longer, and the window says so.
//!
//! **Cost:** a drag works the block out again only when the pointer reaches another half millimetre, and the
//! picture is laid out once for each of those; no command runs and the sheet isn't drawn.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use egui::{Color32, CursorIcon, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::{Value, json};
use solidcraft_engine::doc::drawing::title_block_layout::{self, CATCH_POINTS, Grab, Line, Locks, Place, Refused};
use solidcraft_engine::doc::drawing::{Drawing, Sheet};
use solidcraft_engine::doc::ids::encode;
use solidcraft_engine::geom::Aabb2;
use solidcraft_engine::geom::cell::{PaperText, Part, Source};
use solidcraft_engine::geom::title_block::{Cell, CellKind, MAX_CELLS, TitleBlock, TitleBlockLayout};
use solidcraft_engine::sketch::PaperFonts;
use solidcraft_engine::title_block_text::{self, TooLong};
use solidcraft_kernel::api::record::Vec2;
use solidcraft_theme::Tokens;

use super::{Draft, arranged, called, warning_line};
use crate::drawing_sheet_page::OnScreen;
use crate::ui_kit::{self, Button};

/// What the width of the tools beside the tabs is kept under.
pub(super) const TOOLS: &str = "drawing_title_layout_tools";
/// The most the picture is high before it scrolls, in screen points.
const PICTURE_HEIGHT: f32 = 236.0;
/// The least the smallest cell's shorter side is on screen, in points: the picture is larger for it.
const SMALLEST_CELL: f64 = 24.0;
/// The list of cells to add scrolls after this many rows of tiles.
const LIST_ROWS: f32 = 3.0;
/// The padlock on a cell: how far its middle is from the cell's sides, and its size at rest and under the
/// pointer. A cell smaller than [`LOCK_ROOM`] has none, and is locked beside its width and height.
const LOCK_INSET: f32 = 11.0;
const LOCK_SIZE: f32 = 12.0;
const LOCK_HOVERED: f32 = 14.0;
const LOCK_ROOM: egui::Vec2 = vec2(44.0, 26.0);
/// The most steps back the window keeps.
const MOST_STEPS: usize = 200;

/// The locks of each sheet's block, by document, drawing and sheet, while the app is open.
pub(crate) type KeptLocks = BTreeMap<(u64, u64, u64), Locks>;

/// What one step back gives again.
#[derive(Clone)]
struct Step {
    block: TitleBlock,
    locked: Locks,
    out: Vec<Cell>,
}

/// What a drag has.
enum What {
    Line(Line),
    Cell(String),
    /// One from the list.
    New(Cell),
}

struct Drag {
    what: What,
    from: Pos2,
    /// Screen points a millimetre at the press.
    scale: f64,
    /// What the pointer asked for last: nothing is worked out again before it asks for something else.
    asked: Option<Asked>,
    /// The block as a release now would leave it.
    to: Option<Released>,
    /// Where a cell would go, and why it can't.
    place: Option<Place>,
    refused: Option<Refused>,
    /// Where a dragged line is now, and whether it has caught on another.
    line: Option<(f64, bool)>,
}

impl Drag {
    fn new(what: What, from: Pos2, scale: f64) -> Drag {
        Drag { what, from, scale, asked: None, to: None, place: None, refused: None, line: None }
    }
}

#[derive(Clone, PartialEq)]
enum Asked {
    Line(i64),
    Place(Place),
    /// Off the block.
    Off,
}

struct Released {
    block: TitleBlock,
    /// What it puts out of the block.
    out: Option<Cell>,
}

/// The tab's own part of the open window.
pub(super) struct Layout {
    /// The drawing's language, which the cells are called in.
    language: String,
    /// The block as the window read it.
    pub read: TitleBlock,
    pub now: TitleBlock,
    /// It counts what the picture shows: another number, another picture.
    pub changes: u64,
    locked: Locks,
    picked: Option<String>,
    /// The cells taken out here, and the ones only other sheets have.
    out: Vec<Cell>,
    others: Vec<Cell>,
    /// Every cell name the drawing's sheets have, in a block or with typed text, and every one this window gave: a
    /// new cell gets none of them.
    used: BTreeSet<String>,
    /// What the sheet's border has for the block.
    room: Vec2,
    back: Vec<Step>,
    forth: Vec<Step>,
    /// The cell and the side a number is being typed for, with the block before it.
    typing: Option<(String, bool, TitleBlock)>,
    drag: Option<Drag>,
    /// What was refused last, or happened behind the window.
    says: Option<String>,
    twice: bool,
    every: bool,
    /// The language the picture is looked at in, when it isn't the drawing's own.
    preview: Option<&'static str>,
    labels: Labels,
    /// The label being typed for this cell.
    naming: Option<(String, String)>,
    /// The language list has the keyboard: the arrows and Delete are its own.
    listing: bool,
    /// What OK would do to the other sheets, worked out once for each layout and each state of the drawing.
    others_get: Option<((u64, usize), Rc<Every>)>,
}

/// The built-in labels in every language: worked out one language a frame, and again when the layout changes.
#[derive(Default)]
struct Labels {
    /// The layout's changes the check under way is for, and what it has of the block's place on the sheet.
    of: Option<(u64, TitleBlockLayout)>,
    /// The languages still to check, by their place in [`crate::i18n::LOCALES`].
    left: Vec<usize>,
    found: Found,
    /// What the last whole check found: it stays until the next is done.
    done: Found,
}

#[derive(Clone, Default)]
struct Found {
    /// The cells whose label is too long, each with the languages it is so in.
    too_long: Vec<(String, Vec<usize>)>,
    /// How wide each cell has to be for its label in every language, in millimetres.
    needs: BTreeMap<String, f64>,
    /// The languages this computer has no font for.
    unchecked: Vec<usize>,
}

/// `mm` as the window writes a size: tenths at most, none when it is whole.
fn mm(value: f64) -> String {
    let text = format!("{:.1}", (value * 10.0).round() / 10.0);
    text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
}

fn size_of(rect: [f64; 4]) -> [f64; 2] {
    [rect[2] - rect[0], rect[3] - rect[1]]
}

/// Where a cell that fills in by itself has its value from; nothing for one of one's own text.
fn filled_from(cell: &Cell) -> &'static str {
    let CellKind::Text(text) = &cell.kind else { return "" };
    let source = text.content.0.iter().find_map(|part| if let Part::Field { source, .. } = part { Some(*source) } else { None });
    match source {
        Some(Source::Component | Source::Parameter) => tr!("ui.drawing_title_layout.from_model"),
        Some(Source::Drawing) => tr!("ui.drawing_title_layout.from_drawing"),
        Some(Source::Sheet) => tr!("ui.drawing_title_layout.from_sheet"),
        Some(Source::Revision) => tr!("ui.drawing_title_layout.from_revision"),
        Some(Source::Prompt | Source::Row) | None => "",
    }
}

impl Layout {
    /// The tab on sheet `sheet` of `drawing`, with the locks kept for it: none without a block or a border.
    pub fn read(drawing: &Drawing, sheet: &Sheet, locks: Option<&Locks>) -> Option<Layout> {
        let block = sheet.title_block.clone()?;
        let border = sheet.border_layout().ok()??;
        let mut others: Vec<Cell> = Vec::new();
        for cell in drawing.sheets.iter().filter_map(|other| other.title_block.as_ref()).flat_map(|other| &other.cells) {
            if !others.iter().any(|known| known.name == cell.name) {
                let mut cell = cell.clone();
                // Its logo stays with the sheet that has it.
                if let CellKind::Text(text) = &mut cell.kind {
                    text.image = None;
                }
                others.push(cell);
            }
        }
        let has = |name: &String| block.cells.iter().any(|cell| cell.name == *name);
        let blocks = drawing.sheets.iter().filter_map(|sheet| sheet.title_block.as_ref()).flat_map(|block| &block.cells);
        let texts = drawing.sheets.iter().flat_map(|sheet| sheet.title_block_overrides.keys().chain(sheet.title_block_content.keys()));
        let used = blocks.map(|cell| &cell.name).chain(texts).cloned().collect();
        Some(Layout {
            language: drawing.language.clone(),
            now: block.clone(),
            changes: 0,
            locked: locks.into_iter().flatten().filter(|name| has(name)).cloned().collect(),
            picked: None,
            out: Vec::new(),
            others,
            used,
            room: border.drawing_border.size(),
            read: block,
            back: Vec::new(),
            forth: Vec::new(),
            typing: None,
            drag: None,
            says: None,
            twice: false,
            every: false,
            preview: None,
            labels: Labels::default(),
            naming: None,
            listing: false,
            others_get: None,
        })
    }

    /// This tab's edits kept over `fresh`, read since from a drawing that changed under the window: only when
    /// the saved block is still the one they started from. Else they are dropped, and the window says so.
    pub fn follow(self, mut fresh: Layout) -> Layout {
        fresh.used.extend(self.used.iter().cloned());
        if fresh.read == self.read {
            return Layout {
                language: fresh.language,
                others: fresh.others,
                used: fresh.used,
                room: fresh.room,
                drag: None,
                others_get: None,
                ..self
            };
        }
        if self.edited() {
            fresh.says = Some(tr!("ui.drawing_title_layout.changed_under").to_owned());
        }
        (fresh.twice, fresh.every, fresh.picked, fresh.changes) = (self.twice, self.every, self.picked, self.changes + 1);
        fresh.preview = self.preview;
        fresh
    }

    /// After Apply: the tab stays as it was, on the same cell.
    pub fn go_on(&mut self, before: &Layout) {
        self.preview = before.preview;
        (self.twice, self.every, self.picked) = (before.twice, before.every, before.picked.clone());
    }

    pub fn edited(&self) -> bool {
        self.now != self.read
    }

    /// The drawing's own language.
    pub fn language(&self) -> &str {
        &self.language
    }

    /// The language the picture is looked at in, when it isn't the drawing's own.
    pub fn preview(&self) -> Option<&'static str> {
        self.preview.filter(|language| *language != self.language)
    }

    /// By the tabs, while the picture is in another language: which, and what that leaves as it is.
    pub fn preview_words(&self, ui: &mut egui::Ui) {
        let name = |id: &str| crate::i18n::LOCALES.iter().find(|locale| locale.id == id).map(|locale| locale.display_name().into_owned());
        let Some(shown) = self.preview().and_then(name) else { return };
        let own = name(&self.language).unwrap_or_else(|| self.language.clone());
        ui.vertical(|ui| {
            let says = tr!("ui.drawing_title_layout.preview", shown = &shown, own = &own);
            ui_kit::text(ui, &says, ui_kit::Text::Note("drawing_title_layout_preview"));
            ui_kit::text(ui, tr!("ui.drawing_title_layout.preview_typed"), ui_kit::Text::Note("drawing_title_layout_typed"));
        });
    }

    /// Checks the built-in labels in one language more, the block standing on `sheet` of `drawing` as it is here.
    pub fn check_labels(&mut self, ctx: &egui::Context, drawing: &Drawing, sheet: u64) {
        let locales = crate::i18n::LOCALES;
        if self.labels.of.as_ref().is_none_or(|(changes, _)| *changes != self.changes) {
            let arranged = arranged(drawing, sheet, &self.now);
            let record = arranged.sheets.iter().find(|record| record.id == sheet);
            let Some(placed) = record.and_then(|record| arranged.sheet_title_block_layout(record).ok().flatten()) else { return };
            (self.labels.of, self.labels.left, self.labels.found) =
                (Some((self.changes, placed)), (0..locales.len()).rev().collect(), Found::default());
        }
        let Some(at) = self.labels.left.pop() else { return };
        let (Some(locale), Some((_, placed))) = (locales.get(at), &self.labels.of) else { return };
        let check = title_block_text::check_labels(&self.now, placed, &PaperFonts::new(&drawing.font, locale.id, false), locale.id);
        if check.pending {
            // Its font is being looked for: the others first.
            self.labels.left.insert(0, at);
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        let found = &mut self.labels.found;
        for (name, need) in check.needs {
            let most = found.needs.entry(name).or_default();
            *most = most.max(need);
        }
        for name in check.too_long {
            match found.too_long.iter_mut().find(|(known, _)| *known == name) {
                Some((_, languages)) => languages.push(at),
                None => found.too_long.push((name, vec![at])),
            }
        }
        if check.refused {
            found.unchecked.push(at);
        }
        if self.labels.left.is_empty() {
            self.labels.done = std::mem::take(found);
        }
        ctx.request_repaint();
    }

    /// Widens the cells whose built-in label is too long in some language, from the cells beside them.
    fn fit_languages(&mut self) {
        let done = &self.labels.done;
        let short = |name: &str| done.too_long.iter().any(|(known, _)| known == name);
        let width = |name: &str| self.cell(name).map_or(0.0, |cell| size_of(cell.rect_mm)[0]);
        // One that is fine keeps what its label needs, on two rows if that is what it has.
        let needs = done.needs.iter().map(|(name, need)| (name.clone(), if short(name) { *need } else { need.min(width(name)) })).collect();
        let (block, left) = title_block_layout::widen(&self.now, &self.locked, &needs);
        self.take(block, None);
        if !left.is_empty() {
            let cells: Vec<String> = left.iter().filter_map(|name| self.cell(name)).map(|cell| self.called(cell)).collect();
            self.says = Some(tr!("ui.drawing_title_layout.still_long", cells = &cells.join(", ")));
        }
    }

    /// Cell `name` labelled `to`; with nothing typed it keeps its label.
    fn rename(&mut self, name: &str, to: &str) {
        let to = to.trim();
        let Some(at) = self.now.cells.iter().position(|cell| cell.name == name) else { return };
        if to.is_empty() || self.reads(&self.now.cells[at]) == to {
            return;
        }
        let mut block = self.now.clone();
        if let Some(label) = &mut block.cells[at].label {
            label.text = PaperText::typed(to);
        }
        match block.validate() {
            Ok(()) => self.take(block, None),
            Err(why) => self.refuse(&Refused::Check(why)),
        }
    }

    /// Whether `cell` is one of ours whose label someone changed, so that it follows the language no longer.
    fn relabelled(cell: &Cell) -> bool {
        let typed = cell.label.as_ref().is_some_and(|label| label.text.typed_text().is_some());
        typed && title_block_layout::ready_made().iter().any(|ready| ready.name == cell.name)
    }

    /// The block the picture shows: as a drag would leave it, else as it is.
    pub fn shown(&self) -> &TitleBlock {
        let dragged = self.drag.as_ref().filter(|drag| matches!(drag.what, What::Line(_))).and_then(|drag| drag.to.as_ref());
        dragged.map_or(&self.now, |to| &to.block)
    }

    pub fn locks(&self) -> &Locks {
        &self.locked
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn end_drag(&mut self) {
        self.drag = None;
        self.changes += 1;
    }

    pub fn picked(&self) -> Option<&str> {
        self.picked.as_deref()
    }

    pub fn pick(&mut self, name: Option<&str>) {
        self.picked = name.map(str::to_owned).or_else(|| self.now.cells.first().map(|cell| cell.name.clone()));
    }

    /// What the block calls `cell`.
    fn called(&self, cell: &Cell) -> String {
        called(&self.language, cell)
    }

    /// The same in reading order, as a text box has it: in Arabic and Hebrew the words of [`Self::called`] stand the
    /// other way round.
    fn reads(&self, cell: &Cell) -> String {
        let label = cell.label.as_ref().map(|label| solidcraft_engine::paper_words::resolve(&self.language, &label.text));
        label.map_or_else(|| cell.name.clone(), std::borrow::Cow::into_owned)
    }

    fn cell(&self, name: &str) -> Option<&Cell> {
        self.now.cells.iter().find(|cell| cell.name == name)
    }

    fn step(&self) -> Step {
        Step { block: self.now.clone(), locked: self.locked.clone(), out: self.out.clone() }
    }

    /// One step: what it leaves is `block`, and `out` waits in the list.
    fn take(&mut self, block: TitleBlock, out: Option<Cell>) {
        self.says = None;
        if block == self.now {
            return;
        }
        self.keep_step();
        self.now = block;
        let now = &self.now;
        self.used.extend(now.cells.iter().map(|cell| cell.name.clone()));
        self.out.retain(|cell| !now.cells.iter().any(|has| has.name == cell.name));
        self.out.extend(out);
        // A cell that isn't in the block has no size to hold.
        self.locked.retain(|name| now.cells.iter().any(|cell| cell.name == *name));
        self.changes += 1;
        if self.picked.as_ref().is_none_or(|picked| self.cell(picked).is_none()) {
            self.pick(None);
        }
    }

    fn keep_step(&mut self) {
        self.back.push(self.step());
        if self.back.len() > MOST_STEPS {
            self.back.remove(0);
        }
        self.forth.clear();
        self.typing = None;
    }

    /// One step back, or forth again.
    fn undo(&mut self, forth: bool) {
        let now = self.step();
        let (from, to) = if forth { (&mut self.forth, &mut self.back) } else { (&mut self.back, &mut self.forth) };
        let Some(step) = from.pop() else { return };
        to.push(now);
        (self.now, self.locked, self.out) = (step.block, step.locked, step.out);
        (self.typing, self.says) = (None, None);
        self.changes += 1;
        let picked = self.picked.take().filter(|name| self.cell(name).is_some());
        self.pick(picked.as_deref());
    }

    fn toggle_lock(&mut self, name: &str) {
        self.keep_step();
        if !self.locked.remove(name) {
            self.locked.insert(name.to_owned());
        }
    }

    fn remove(&mut self, name: &str) {
        match title_block_layout::remove(&self.now, &self.locked, name) {
            Ok((block, cell)) => self.take(block, Some(cell)),
            Err(why) => self.refuse(&why),
        }
    }

    fn attempt(&mut self, tried: Result<TitleBlock, Refused>) {
        match tried {
            Ok(block) => self.take(block, None),
            Err(why) => self.refuse(&why),
        }
    }

    fn refuse(&mut self, why: &Refused) {
        self.says = Some(self.reason(why));
    }

    /// Why a step isn't done, in the window's language.
    fn reason(&self, why: &Refused) -> String {
        match why {
            Refused::NoRoom | Refused::NoCell => tr!("ui.drawing_title_layout.no_room").to_owned(),
            Refused::Locked(name) => self.locked_at(name),
            Refused::Check(why) => crate::i18n::tr_diagnostic(why.0),
        }
    }

    fn locked_at(&self, name: &str) -> String {
        let Some(cell) = self.cell(name) else { return tr!("ui.drawing_title_layout.no_room").to_owned() };
        let [width, height] = size_of(cell.rect_mm).map(mm);
        tr!("ui.drawing_title_layout.locked_at", cell = &self.called(cell), width = &width, height = &height)
    }

    /// The cells it can be given: the ones taken out here as they were, the ready-made ones, and the ones
    /// other sheets have.
    fn list(&self) -> Vec<Cell> {
        let ready = title_block_layout::to_add(&self.now).into_iter();
        let mut list: Vec<Cell> = ready.map(|cell| self.out.iter().find(|out| out.name == cell.name).cloned().unwrap_or(cell)).collect();
        for cell in self.out.iter().chain(&self.others) {
            if self.cell(&cell.name).is_none() && !list.iter().any(|known| known.name == cell.name) {
                list.push(cell.clone());
            }
        }
        list
    }

    /// `cell` put in without a drag: beside the picked cell when its row has the room, else in a new row on top.
    fn add(&mut self, cell: Cell) {
        let name = cell.name.clone();
        let beside = self.picked.clone().filter(|picked| self.cell(picked).is_some()).map(Place::Right);
        let places = beside.into_iter().chain([Place::Row(self.now.size_mm.y)]);
        let mut refused = Refused::NoRoom;
        for place in places {
            match title_block_layout::put(&self.now, &self.locked, cell.clone(), &place, self.room) {
                // Beside a narrow cell, neither would have room for its text: a row of its own then.
                Ok((block, _)) if matches!(place, Place::Right(_)) && self.crowded(&block, &name) => {}
                Ok((block, out)) => {
                    self.take(block, out);
                    return self.pick(Some(&name));
                }
                Err(why) => refused = why,
            }
        }
        self.refuse(&refused);
    }

    /// Whether `block`, with the new cell `name` in it, has that cell or one it took room from narrower than
    /// [`ROOMY_MM`], and not so before.
    fn crowded(&self, block: &TitleBlock, name: &str) -> bool {
        let narrow = |cell: &Cell| size_of(cell.rect_mm)[0] < ROOMY_MM - 1e-6;
        block.cells.iter().any(|cell| narrow(cell) && (cell.name == name || self.cell(&cell.name).is_some_and(|was| !narrow(was))))
    }

    /// Width (`width` true) or height of cell `name` typed as `to`: one step however many numbers it goes
    /// through.
    fn type_side(&mut self, name: &str, width: bool, to: f64) {
        let before = match self.typing.take() {
            Some((cell, side, before)) if cell == name && side == width => before,
            _ => {
                self.keep_step();
                self.now.clone()
            }
        };
        if let Some(moved) = title_block_layout::set_side(&before, &self.locked, name, width, to, self.room) {
            self.says = moved.stopped_by.as_ref().map(|by| self.stopped(by));
            if self.now != moved.block {
                self.now = moved.block;
                self.changes += 1;
            }
        }
        self.typing = Some((name.to_owned(), width, before));
    }

    fn stopped(&self, by: &str) -> String {
        if self.locked.contains(by) {
            return self.locked_at(by);
        }
        let cell = self.cell(by).map_or_else(|| by.to_owned(), |cell| self.called(cell));
        tr!("ui.drawing_title_layout.stopped", cell = &cell)
    }

    /// Moves the drag to `pointer`, `at` being where that is on the block in millimetres from its corner
    /// (none off the picture's view).
    fn drag_to(&mut self, pointer: Pos2, at: Option<Vec2>) {
        let Some(mut drag) = self.drag.take() else { return };
        let point_mm = 1.0 / drag.scale;
        let asked = match &drag.what {
            What::Line(line) => {
                let by = pointer - drag.from;
                let moved = if line.upright { by.x } else { -by.y };
                // Tenths: finer than a step, so that a line to catch on is never passed over.
                Asked::Line(((line.at + f64::from(moved) * point_mm) * 10.0).round() as i64)
            }
            _ => at.and_then(|at| title_block_layout::target(&self.now, at, point_mm)).map_or(Asked::Off, Asked::Place),
        };
        if drag.asked.as_ref() == Some(&asked) {
            self.drag = Some(drag);
            return;
        }
        (drag.to, drag.refused, drag.place, drag.line, self.says) = (None, None, None, None, None);
        match (&drag.what, &asked) {
            (What::Line(line), Asked::Line(tenths)) => {
                let to = *tenths as f64 / 10.0;
                let moved = title_block_layout::move_line(&self.now, &self.locked, line, to, CATCH_POINTS * point_mm, self.room);
                self.says = moved.stopped_by.as_ref().map(|by| self.stopped(by));
                drag.line = Some((moved.at, moved.in_line));
                drag.to = Some(Released { block: moved.block, out: None });
                self.changes += 1;
            }
            (What::Cell(name), Asked::Place(place)) => {
                drag.place = Some(place.clone());
                match title_block_layout::move_cell(&self.now, &self.locked, name, place, self.room) {
                    Ok(block) => drag.to = Some(Released { block, out: None }),
                    Err(why) => drag.refused = Some(why),
                }
            }
            (What::New(cell), Asked::Place(place)) => {
                drag.place = Some(place.clone());
                match title_block_layout::put(&self.now, &self.locked, cell.clone(), place, self.room) {
                    Ok((block, out)) => drag.to = Some(Released { block, out }),
                    Err(why) => drag.refused = Some(why),
                }
            }
            // Dragged off the block, one of its cells goes back to the list.
            (What::Cell(name), Asked::Off) => match title_block_layout::remove(&self.now, &self.locked, name) {
                Ok((block, out)) => drag.to = Some(Released { block, out: Some(out) }),
                Err(why) => drag.refused = Some(why),
            },
            _ => {}
        }
        drag.asked = Some(asked);
        self.drag = Some(drag);
    }

    /// The drag let go: what it shows is done, and a refusal stays to be read.
    fn release(&mut self) {
        let Some(drag) = self.drag.take() else { return };
        self.changes += 1;
        if let Some(why) = &drag.refused {
            return self.refuse(why);
        }
        let Some(to) = drag.to else { return };
        let said = self.says.take();
        self.take(to.block, to.out);
        if let What::Line(_) = drag.what {
            self.says = said;
        }
        if let What::Cell(name) | What::New(Cell { name, .. }) = &drag.what
            && self.cell(name).is_some()
        {
            self.pick(Some(name));
        }
    }

    /// What a drag or the last step has to say, and whether it is a refusal.
    fn line(&self) -> (String, bool) {
        let Some(drag) = &self.drag else {
            return self.says.clone().map_or_else(|| (tr!("ui.drawing_title_layout.hint").to_owned(), false), |says| (says, true));
        };
        if let Some(why) = &drag.refused {
            return (self.reason(why), true);
        }
        if let Some(says) = &self.says {
            return (says.clone(), true);
        }
        if let Some((_, true)) = drag.line {
            return (tr!("ui.drawing_title_layout.in_line").to_owned(), false);
        }
        let name = match &drag.what {
            What::Line(line) => {
                // The cell on its left or under it, else (the block's left edge) the one on its right.
                let [axis, end] = if line.upright { [0, 2] } else { [1, 3] };
                let at = drag.line.map_or(line.at, |(at, _)| at);
                let ends_on_it = |side: usize| self.shown().cells.iter().find(|cell| cell.rect_mm[side] == at);
                let Some(cell) = ends_on_it(end).or_else(|| ends_on_it(axis)) else { return (tr!("ui.drawing_title_layout.hint").to_owned(), false) };
                let [width, height] = size_of(cell.rect_mm).map(mm);
                return (tr!("ui.drawing_title_layout.size", cell = &self.called(cell), width = &width, height = &height), false);
            }
            What::Cell(name) => name.as_str(),
            What::New(cell) => cell.name.as_str(),
        };
        let gone = matches!(drag.asked, Some(Asked::Off));
        match (&drag.what, drag.to.as_ref().and_then(|to| to.block.cells.iter().find(|cell| cell.name == name))) {
            (What::Cell(_), None) if gone => {
                let cell = self.cell(name).map_or_else(|| name.to_owned(), |cell| self.called(cell));
                (tr!("ui.drawing_title_layout.let_go", cell = &cell), false)
            }
            (_, Some(cell)) => {
                let [width, height] = size_of(cell.rect_mm).map(mm);
                (tr!("ui.drawing_title_layout.size", cell = &self.called(cell), width = &width, height = &height), false)
            }
            _ => (tr!("ui.drawing_title_layout.hint").to_owned(), false),
        }
    }

    /// The keys of the tab, when no box is typed in: the arrows pick the next cell, with Alt they swap with
    /// it; Delete takes the cell out; Ctrl+Z and Ctrl+Y step back and forth.
    fn keys(&mut self, ui: &egui::Ui) {
        if ui.ctx().text_edit_focused() {
            return;
        }
        let take = |modifiers, key| ui.input_mut(|input| input.consume_key(modifiers, key));
        if take(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || take(Modifiers::COMMAND, Key::Y) {
            self.undo(true);
        } else if take(Modifiers::COMMAND, Key::Z) {
            self.undo(false);
        }
        // An open list, or the closed one that has the keyboard, goes through its entries.
        if self.listing || egui::Popup::is_any_open(ui.ctx()) {
            return;
        }
        let Some(picked) = self.picked.clone() else { return };
        if take(Modifiers::NONE, Key::Delete) {
            return self.remove(&picked);
        }
        for (key, across, forward) in
            [(Key::ArrowLeft, true, false), (Key::ArrowRight, true, true), (Key::ArrowDown, false, false), (Key::ArrowUp, false, true)]
        {
            let swap = take(Modifiers::ALT, key);
            if !swap && !take(Modifiers::NONE, key) {
                continue;
            }
            let Some(next) = title_block_layout::neighbour(&self.now, &picked, across, forward).map(|cell| cell.name.clone()) else { continue };
            if swap {
                self.attempt(title_block_layout::move_cell(&self.now, &self.locked, &picked, &Place::On(next), self.room));
            } else {
                self.picked = Some(next);
            }
        }
    }
}

/// What OK would do to the drawing's other sheets.
#[derive(Default)]
pub(super) struct Every {
    /// Each sheet with a title block: its id and the block it gets.
    blocks: Vec<(u64, TitleBlock)>,
    /// The names of the ones whose own layout goes.
    replaced: Vec<String>,
    /// The ones that lose typed text or a logo, each with the cells' labels.
    lost: Vec<(String, Vec<String>)>,
    /// The ones too small for the block, each with its room.
    small: Vec<(String, Vec2)>,
}

impl Every {
    /// Whether it can be done.
    pub fn fits(&self) -> bool {
        self.small.is_empty()
    }
}

/// `block` for each sheet of `drawing` that has a title block, `sheet` as the window has it: every other one
/// keeps its own logos by its cells' names.
fn every(drawing: &Drawing, sheet: u64, block: &TitleBlock) -> Every {
    let mut every = Every { blocks: vec![(sheet, block.clone())], ..Every::default() };
    for other in drawing.sheets.iter().filter(|other| other.id != sheet) {
        let Some(own) = &other.title_block else { continue };
        let mut theirs = block.clone();
        for cell in &mut theirs.cells {
            let logo = own
                .cells
                .iter()
                .find(|own| own.name == cell.name)
                .and_then(|own| if let CellKind::Text(text) = &own.kind { text.image } else { None });
            if let CellKind::Text(text) = &mut cell.kind {
                text.image = logo;
            }
        }
        if theirs == *own {
            continue;
        }
        every.replaced.push(other.name.clone());
        if let Ok(Some(border)) = other.border_layout()
            && theirs.layout(&border).is_err()
        {
            every.small.push((other.name.clone(), border.drawing_border.size()));
        }
        let logo = |cell: &Cell| matches!(&cell.kind, CellKind::Text(text) if text.image.is_some());
        let holds = |cell: &Cell| other.typed(&cell.name).is_some() || logo(cell);
        let gone = |cell: &&Cell| holds(cell) && !theirs.cells.iter().any(|kept| kept.name == cell.name);
        let lost: Vec<String> = own.cells.iter().filter(gone).map(|cell| called(&drawing.language, cell)).collect();
        if !lost.is_empty() {
            every.lost.push((other.name.clone(), lost));
        }
        every.blocks.push((other.id, theirs));
    }
    every
}

/// `add` with ids of its own: a field in it keeps the keyboard when a line comes or goes above it, as the one
/// about the labels does while someone types.
fn steady(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    let id = ui.scope_id().with(name);
    ui.scope_builder(egui::UiBuilder::new().scope_id(id), add);
}

impl Draft {
    /// What OK would do to the other sheets: as [`Draft::work_out_every`] kept it, else worked out now.
    fn every(&self, drawing: &Drawing) -> Rc<Every> {
        let of = (self.layout.changes, std::ptr::from_ref(drawing).addr());
        let kept = self.layout.others_get.as_ref().filter(|(known, _)| *known == of).map(|(_, every)| Rc::clone(every));
        kept.unwrap_or_else(|| Rc::new(every(drawing, self.sheet, &self.layout.now)))
    }

    /// Works that out once for the frames until the layout or the drawing changes. `drawing` is the record the
    /// session has, which stays where it is until it changes.
    pub(super) fn work_out_every(&mut self, drawing: &Drawing) {
        let every = self.layout.every.then(|| self.every(drawing));
        let of = (self.layout.changes, std::ptr::from_ref(drawing).addr());
        self.layout.others_get = every.map(|every| (of, every));
    }

    /// What the layout sends: the block for this sheet, or for every one that has a block.
    pub(super) fn layout_steps(&self, drawing: &Drawing) -> Vec<(&'static str, Value)> {
        let set = |(sheet, block): (u64, TitleBlock)| ("drawing.sheet.set", json!({"sheet": encode(sheet), "title_block": block}));
        let layout = &self.layout;
        let blocks = if layout.every { self.every(drawing).blocks.clone() } else { vec![(self.sheet, layout.now.clone())] };
        // This sheet's comes first, and only when it changed.
        blocks.into_iter().filter(|(sheet, _)| *sheet != self.sheet || layout.edited()).map(set).collect()
    }

    /// Whether every sheet it is for has room for the block.
    pub(super) fn layout_fits(&self, drawing: &Drawing) -> bool {
        !self.layout.every || self.every(drawing).fits()
    }

    /// The Layout tab.
    pub(super) fn show_layout(&mut self, ui: &mut egui::Ui, drawing: &Drawing) {
        if self.layout.picked.is_none() {
            self.layout.pick(None);
        }
        self.layout.keys(ui);
        self.layout.label_lines(ui);
        self.layout.preview_words(ui);
        ui_kit::picture_bed(ui, |ui| self.arrange(ui));
        self.long_line(ui);
        let (says, refused) = self.layout.line();
        ui_kit::status_line(ui, &says, if refused { ui_kit::StatusTone::Warning } else { ui_kit::StatusTone::Dim });
        steady(ui, "title_layout_cell", |ui| self.layout.cell_row(ui));
        steady(ui, "title_layout_sizes_row", |ui| self.layout.sizes(ui));
        ui.separator();
        self.layout.cells_to_add(ui);
        self.lost_here(ui);
        ui.separator();
        self.use_on(ui, drawing);
        if let Some(error) = &self.error {
            ui_kit::text(ui, error, ui_kit::Text::Report("error", true));
        }
    }

    /// Which sheets get it, how large it is, and what the others lose.
    fn use_on(&mut self, ui: &mut egui::Ui, drawing: &Drawing) {
        let layout = &mut self.layout;
        let [width, height, across, up] = [layout.now.size_mm.x, layout.now.size_mm.y, layout.room.x, layout.room.y].map(mm);
        let mut chosen = usize::from(layout.every);
        ui.horizontal(|ui| {
            ui_kit::named_label(ui, tr!("ui.drawing_title_layout.use_on"), "drawing_title_layout_use_on", false);
            let labels = [tr!("ui.drawing_title_layout.this_sheet"), tr!("ui.drawing_title_layout.every_sheet")];
            let targets = ["drawing:title_layout:this_sheet", "drawing:title_layout:every_sheet"];
            let segments = ui_kit::Segments { targets: &targets, intrinsic: true, compact: true, ..Default::default() };
            ui_kit::segmented(ui, &mut chosen, &labels, segments);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let says = tr!("ui.drawing_title_layout.block", width = &width, height = &height);
                let size = ui_kit::quiet_label(ui, &says, "drawing_title_layout_size");
                // What the sheet has room for is only for who asks.
                let room = tr!("ui.drawing_title_layout.block_size", width = &width, height = &height, across = &across, up = &up);
                ui_kit::Container::tooltip(&size, &room);
            });
        });
        layout.every = chosen == 1;
        if !layout.every {
            return;
        }
        let every = self.every(drawing);
        for (name, room) in &every.small {
            let says = tr!("ui.drawing_title_layout.too_small", sheet = name, width = &mm(room.x), height = &mm(room.y));
            ui_kit::status_line(ui, &says, ui_kit::StatusTone::Error);
        }
        if !every.replaced.is_empty() {
            ui_kit::status_line(ui, &tr!("ui.drawing_title_layout.replaced", sheets = &every.replaced.join(", ")), ui_kit::StatusTone::Dim);
        }
        for (name, cells) in &every.lost {
            ui_kit::status_line(ui, &tr!("ui.drawing_title_layout.lost_on", sheet = name, cells = &cells.join(", ")), ui_kit::StatusTone::Warning);
        }
    }

    /// The cells taken out that held typed text or a logo, before OK: their text goes with them.
    fn lost_here(&self, ui: &mut egui::Ui) {
        let held = |cell: &&super::Cell| cell.overridden() || cell.logo.shows();
        let lost: Vec<&str> = self.kept.iter().filter(held).map(|cell| cell.label.as_str()).collect();
        if !lost.is_empty() {
            ui_kit::status_line(ui, &tr!("ui.drawing_title_layout.lost", cells = &lost.join(", ")), ui_kit::StatusTone::Warning);
        }
    }

    /// The block's picture, with what the pointer takes on it.
    fn arrange(&mut self, ui: &mut egui::Ui) {
        let (long, mirrored) = (self.too_long(), self.mirrored());
        let Some(drawn) = &self.picture else { return };
        let layout = &mut self.layout;
        let size = drawn.outline.size();
        let shorter = layout.now.cells.iter().flat_map(|cell| size_of(cell.rect_mm)).fold(f64::INFINITY, f64::min);
        let fit = (f64::from(ui.available_width()) / size.x).min(f64::from(PICTURE_HEIGHT) / size.y);
        let scale = fit.max(SMALLEST_CELL / shorter) * if layout.twice { 2.0 } else { 1.0 };
        let wanted = vec2((size.x * scale) as f32, (size.y * scale) as f32);
        let bars = egui::scroll_area::ScrollSource { scroll_bar: true, mouse_wheel: true, ..egui::scroll_area::ScrollSource::NONE };
        let area = egui::ScrollArea::both().id_salt("title_block_layout").max_height(PICTURE_HEIGHT + 1.0).scroll_source(bars);
        area.show(ui, |ui| {
            let (rect, response) = ui.vertical_centered(|ui| ui.allocate_exact_size(wanted, Sense::click_and_drag())).inner;
            crate::scenario::publish_rect("drawing:title_layout:picture", rect);
            let view = ui.clip_rect();
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0.0, Color32::WHITE);
            let at = OnScreen::fitting(&drawn.outline, rect);
            let corner = Vec2::new(drawn.outline.max.x, drawn.outline.min.y);
            let screen = |r: [f64; 4]| at.rect(&Aabb2 { min: corner + Vec2::new(r[0], r[1]), max: corner + Vec2::new(r[2], r[3]) });
            let on_block = |p: Pos2| Vec2::new(f64::from(p.x - rect.right()) / scale, f64::from(rect.bottom() - p.y) / scale);
            at.paint_pictured(&painter, &drawn.marks, Vec2::ZERO, Color32::from_gray(20), self.pixels.textures());
            let letters: Vec<Rect> = drawn.letters.iter().map(|letters| at.rect(letters)).collect();
            layout.point(ui, &response, &painter, view, scale, &letters, (&long, mirrored), &screen, &on_block);
        });
    }
}

impl Layout {
    /// The pointer on the picture: what it is over lights up, a press takes it, and a drag shows where it
    /// goes.
    #[expect(clippy::too_many_arguments, reason = "the picture's places, worked out once by its one caller")]
    fn point(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        painter: &egui::Painter,
        view: Rect,
        scale: f64,
        letters: &[Rect],
        (long, mirrored): (&[TooLong], bool),
        screen: &dyn Fn([f64; 4]) -> Rect,
        on_block: &dyn Fn(Pos2) -> Vec2,
    ) {
        let t = Tokens::get();
        let point_mm = 1.0 / scale;
        let hover = response.hover_pos().filter(|_| self.drag.is_none());
        let shown = self.shown().clone();
        // Each cell is its own thing to a screen reader, and to the tests.
        let mut padlocks: Vec<(String, Rect)> = Vec::new();
        let mut without = false;
        for cell in &shown.cells {
            let place = screen(cell.rect_mm);
            crate::scenario::publish_target(&format!("drawing:title_layout:cell:{}", cell.name), place);
            let id = response.id.with(("cell", &cell.name));
            let picked = self.picked.as_deref() == Some(cell.name.as_str());
            ui.interact(place, id, Sense::hover())
                .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), picked, self.called(cell)));
            let lock = padlock_at(place, letters, mirrored);
            let mut sign = None;
            if long.iter().any(|long| long.cell == cell.name) {
                let sign_in = |beside| super::super::too_long::sign_in(place, letters, beside, mirrored).filter(|_| place.width() >= LOCK_ROOM.x);
                // Beside the padlock where both have room; else in its place, while the pointer isn't on the cell.
                sign = sign_in(lock.filter(|lock| lock.center().y < place.center().y)).map(|at| (at, true)).or_else(|| Some((sign_in(None)?, false)));
                without |= sign.is_none();
                super::super::too_long::paint_cell(painter, place, sign.map(|(at, _)| at));
                crate::scenario::publish_rect(&format!("drawing:title_layout:too_long:{}", cell.name), place);
            }
            let covered = sign.is_some_and(|(at, both)| !both && lock.is_some_and(|lock| lock.intersects(at)));
            if let Some(lock) = lock.filter(|_| !covered || hover.is_some_and(|p| place.contains(p))) {
                padlocks.push((cell.name.clone(), lock));
            }
            if picked {
                painter.rect_filled(place, 0.0, t.accent.gamma_multiply(0.12));
                painter.rect_stroke(place, 0.0, Stroke::new(2.0, t.accent), StrokeKind::Inside);
            }
        }
        if without {
            super::super::too_long::paint_corner(ui.painter(), screen([-shown.size_mm.x, 0.0, 0.0, shown.size_mm.y]), mirrored);
        }
        let on_lock = hover.and_then(|p| padlocks.iter().find(|(_, at)| at.contains(p))).map(|(name, _)| name.clone());
        let over = hover.filter(|_| on_lock.is_none()).and_then(|p| title_block_layout::grab(&self.now, on_block(p), point_mm));
        match &over {
            Some(Grab::Cell(name)) => {
                if let Some(cell) = self.cell(name) {
                    painter.rect_filled(screen(cell.rect_mm), 0.0, t.accent.gamma_multiply(0.08));
                }
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }
            Some(Grab::Line(line)) => {
                let held = title_block_layout::holds(&self.now, &self.locked, line).is_some();
                self.paint_line(painter, line, line.at, screen, if held { t.text_dim } else { t.accent });
                ui.ctx().set_cursor_icon(match (held, line.upright) {
                    (true, _) => CursorIcon::NotAllowed,
                    (false, true) => CursorIcon::ResizeHorizontal,
                    (false, false) => CursorIcon::ResizeVertical,
                });
            }
            None => {}
        }
        self.padlocks(ui, painter, &padlocks, on_lock.as_deref(), hover);
        if response.clicked()
            && let Some(p) = response.interact_pointer_pos()
        {
            if let Some((name, _)) = padlocks.iter().find(|(_, at)| at.contains(p)) {
                self.toggle_lock(name);
            } else if let Some(Grab::Cell(name)) = title_block_layout::grab(&self.now, on_block(p), point_mm) {
                self.picked = Some(name);
                self.says = None;
            }
        }
        if response.drag_started()
            && let Some(from) = ui.input(|input| input.pointer.press_origin())
            && !padlocks.iter().any(|(_, at)| at.contains(from))
        {
            let what = title_block_layout::grab(&self.now, on_block(from), point_mm).map(|grab| match grab {
                Grab::Cell(name) => What::Cell(name),
                Grab::Line(line) => What::Line(line),
            });
            self.drag = what.map(|what| Drag::new(what, from, scale));
        }
        // One from the list was pressed before the picture's scale was known.
        if let Some(Drag { what: What::New(_), scale: at_press, .. }) = &mut self.drag {
            *at_press = scale;
        }
        let pointer = ui.input(|input| input.pointer.latest_pos());
        if let (Some(p), true) = (pointer, self.drag.is_some()) {
            // Held near the edge of a picture larger than its view, it scrolls on.
            ui_kit::held_drag_scroll(ui, p, true);
            ui_kit::held_drag_scroll(ui, p, false);
            self.drag_to(p, view.expand(24.0).contains(p).then(|| on_block(p)));
        }
        self.paint_drag(ui, painter, screen, &t);
        if ui.input(|input| input.pointer.any_released()) {
            self.release();
            ui.ctx().request_repaint();
        }
    }

    /// `line` lit where it is now.
    fn paint_line(&self, painter: &egui::Painter, line: &Line, at: f64, screen: &dyn Fn([f64; 4]) -> Rect, colour: Color32) {
        let r = if line.upright { screen([at, line.from, at, line.to]) } else { screen([line.from, at, line.to, at]) };
        painter.line_segment([r.left_top(), r.right_bottom()], Stroke::new(3.0, colour));
    }

    /// Where the drag goes, in the accent colour, or in the error colour where it can't.
    fn paint_drag(&self, ui: &egui::Ui, painter: &egui::Painter, screen: &dyn Fn([f64; 4]) -> Rect, t: &Tokens) {
        let Some(drag) = &self.drag else { return };
        let block = self.shown().size_mm;
        if let What::Line(line) = &drag.what {
            let held = title_block_layout::holds(&self.now, &self.locked, line).is_some();
            let (at, in_line) = drag.line.unwrap_or((line.at, false));
            self.paint_line(painter, line, at, screen, if held { t.error } else { t.accent });
            if in_line {
                let r = if line.upright { screen([at, 0.0, at, block.y]) } else { screen([-block.x, at, 0.0, at]) };
                painter.extend(egui::Shape::dashed_line(&[r.left_top(), r.right_bottom()], Stroke::new(1.0, t.accent), 4.0, 3.0));
            }
            ui.ctx().set_cursor_icon(match (held, line.upright) {
                (true, _) => CursorIcon::NotAllowed,
                (false, true) => CursorIcon::ResizeHorizontal,
                (false, false) => CursorIcon::ResizeVertical,
            });
            return;
        }
        ui.ctx().set_cursor_icon(if drag.refused.is_some() { CursorIcon::NotAllowed } else { CursorIcon::Grabbing });
        let name = match &drag.what {
            What::Cell(name) => name.as_str(),
            What::New(cell) => cell.name.as_str(),
            What::Line(_) => return,
        };
        if let Some(cell) = self.cell(name) {
            painter.rect_filled(screen(cell.rect_mm), 0.0, Color32::from_white_alpha(150));
        }
        let Some(place) = &drag.place else { return };
        let colour = if drag.refused.is_some() { t.error } else { t.accent };
        // As the block has it once it is dropped, where that is on the picture as it is now.
        let made = drag.to.as_ref().filter(|to| to.block.size_mm == self.now.size_mm);
        let made = made.and_then(|to| to.block.cells.iter().find(|cell| cell.name == name)).map(|cell| cell.rect_mm);
        let r = screen(made.or_else(|| self.near(place)).unwrap_or_default());
        painter.rect_filled(r, 0.0, colour.gamma_multiply(0.18));
        painter.rect_stroke(r, 0.0, Stroke::new(2.0, colour), StrokeKind::Inside);
    }

    /// Where `place` is on the block as it is now.
    fn near(&self, place: &Place) -> Option<[f64; 4]> {
        let rect = |name: &String| self.cell(name).map(|cell| cell.rect_mm);
        let part = 0.3;
        Some(match place {
            Place::Row(y) => [-self.now.size_mm.x, y - 0.8, 0.0, y + 0.8],
            Place::Empty(rect) => *rect,
            Place::On(name) => rect(name)?,
            Place::Left(name) => rect(name).map(|[x0, y0, x1, y1]| [x0, y0, x0 + (x1 - x0) * part, y1])?,
            Place::Right(name) => rect(name).map(|[x0, y0, x1, y1]| [x1 - (x1 - x0) * part, y0, x1, y1])?,
            Place::Above(name) => rect(name).map(|[x0, y0, x1, y1]| [x0, y1 - (y1 - y0) * part, x1, y1])?,
            Place::Below(name) => rect(name).map(|[x0, y0, x1, y1]| [x0, y0, x1, y0 + (y1 - y0) * part])?,
        })
    }

    /// A padlock on each cell with room for one: faint until the pointer is on the cell, clear when it is
    /// locked. A locked cell without room for it has a frame instead.
    fn padlocks(&self, ui: &egui::Ui, painter: &egui::Painter, padlocks: &[(String, Rect)], on_lock: Option<&str>, hover: Option<Pos2>) {
        let t = Tokens::get();
        for (name, at) in padlocks {
            let locked = self.locked.contains(name);
            let hot = on_lock == Some(name.as_str());
            let near = hover.is_some_and(|p| at.expand(LOCK_ROOM.x).contains(p));
            let ink = match (locked, hot || near) {
                (true, _) => t.accent,
                (false, true) => Color32::from_gray(60),
                (false, false) if self.picked.as_deref() == Some(name.as_str()) => Color32::from_gray(90),
                (false, false) => Color32::from_gray(20).gamma_multiply(0.22),
            };
            let side = if hot { LOCK_HOVERED } else { LOCK_SIZE };
            ui_kit::icons::glyphs::badge(painter, Rect::from_center_size(at.center(), vec2(side, side)), if locked { "lock" } else { "unlock" }, ink);
            crate::scenario::publish_target(&format!("drawing:title_layout:lock:{name}"), *at);
            if hot {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                let tip = if locked { tr!("ui.drawing_title_layout.unlock") } else { tr!("ui.drawing_title_layout.lock") };
                egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), ui.scope_id().with("title_layout_lock"), *at).show(|ui| ui.label(tip));
            }
        }
    }

    /// The picked cell's name, which a click or the pencil beside it types anew, and Remove at the row's end.
    fn cell_row(&mut self, ui: &mut egui::Ui) {
        let Some(cell) = self.picked.as_ref().and_then(|name| self.cell(name)).cloned() else { return };
        let mut remove = false;
        ui.horizontal(|ui| {
            self.label(ui, &cell);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = ui_kit::quiet_button(ui, tr!("ui.drawing_title_layout.remove"), Some("delete"));
                crate::scenario::publish_target("drawing:title_layout:remove", button.rect);
                remove = button.clicked();
            });
        });
        if remove {
            self.remove(&cell.name);
        }
        if self.cell(&cell.name).is_some_and(Self::relabelled) {
            ui_kit::text(ui, tr!("ui.drawing_title_layout.own_label"), ui_kit::Text::Note("drawing_title_layout_own_label"));
        }
    }

    /// The picked cell's width and height with its lock, then what makes it higher and moves its row: on one row, or on
    /// two in a language too long for that.
    fn sizes(&mut self, ui: &mut egui::Ui) {
        let (size, rows) = ("drawing_title_layout_size_group", "drawing_title_layout_rows_group");
        let gap = Tokens::get().space_16;
        let need = ui_kit::kept_width(ui, size) + gap + ui_kit::kept_width(ui, rows);
        let one_row = ui_kit::fits_steadily(ui, "title_layout_sizes", need, ui.available_width());
        ui.horizontal(|ui| {
            ui_kit::width_kept(ui, size, |ui| ui.horizontal(|ui| self.size_boxes(ui)));
            if one_row {
                ui.add_space(gap);
                ui_kit::width_kept(ui, rows, |ui| ui.horizontal(|ui| self.rows(ui)));
            }
        });
        if !one_row {
            ui.horizontal(|ui| ui_kit::width_kept(ui, rows, |ui| ui.horizontal(|ui| self.rows(ui))));
        }
    }

    fn size_boxes(&mut self, ui: &mut egui::Ui) {
        let Some(cell) = self.picked.as_ref().and_then(|name| self.cell(name)).cloned() else { return };
        let (name, locked) = (cell.name.clone(), self.locked.contains(&cell.name));
        let [width, height] = size_of(cell.rect_mm);
        let mut held = false;
        for (is_width, value, word) in [(true, width, tr!("ui.drawing_title_layout.width")), (false, height, tr!("ui.drawing_title_layout.height"))] {
            if !is_width {
                ui.add_space(Tokens::get().space_8);
            }
            ui_kit::quiet_label(ui, word, if is_width { "title_layout_width" } else { "title_layout_height" });
            let mut typed = value;
            let most = if is_width { self.room.x } else { self.room.y };
            let field = ui
                .add_enabled_ui(!locked, |ui| {
                    ui.set_max_width(NUMBER_WIDTH);
                    ui_kit::number_field_preserving(ui, &mut typed, 1.0..=most, 0.5, " mm")
                })
                .inner;
            let target = if is_width { "drawing:title_layout:width" } else { "drawing:title_layout:height" };
            crate::scenario::publish_target(target, field.rect);
            held |= field.has_focus() || field.dragged();
            if field.changed() && typed != value {
                self.type_side(&name, is_width, typed);
            }
        }
        if !held {
            self.typing = None;
        }
        let glyph = if locked { "lock" } else { "unlock" };
        let icon = |painter: &egui::Painter, at: Rect, ink: Color32| {
            ui_kit::icons::glyphs::badge(painter, Rect::from_center_size(at.center(), vec2(LOCK_HOVERED, LOCK_HOVERED)), glyph, ink);
        };
        // Its tip says whether the size is locked.
        let tip = if locked { tr!("ui.drawing_title_layout.unlock") } else { tr!("ui.drawing_title_layout.lock") };
        let toggle = ui_kit::painted_button(ui, tip, &icon, if locked { Button::SmallSelected } else { Button::Small });
        crate::scenario::publish_target("drawing:title_layout:lock", toggle.rect);
        if toggle.clicked() {
            self.toggle_lock(&name);
        }
    }

    /// The picked cell's label: a click on it types another.
    fn label(&mut self, ui: &mut egui::Ui, cell: &Cell) {
        let id = label_id();
        if self.naming.as_ref().is_some_and(|(name, _)| *name != cell.name) {
            // Another cell was picked meanwhile: what was typed is that one's.
            if let Some((name, text)) = self.naming.take() {
                self.rename(&name, &text);
            }
        }
        let Some((name, mut text)) = self.naming.take() else {
            let heading = ui_kit::named_label(ui, &self.called(cell), "drawing_title_layout_cell", true).interact(Sense::click());
            crate::scenario::publish_target("drawing:title_layout:label", heading.rect);
            if cell.label.is_some() {
                let heading = heading.on_hover_cursor(CursorIcon::Text);
                ui_kit::Container::tooltip(&heading, tr!("ui.drawing_title_layout.label_tip"));
                let pencil = |painter: &egui::Painter, at: Rect, ink: Color32| {
                    let side = Tokens::get().space_14;
                    crate::app_bar::paint_view_glyph(painter, Rect::from_center_size(at.center(), vec2(side, side)), "rename", ink);
                };
                let pencil = ui_kit::text_tool(ui, tr!("ui.drawing_title_layout.label_tip"), &pencil, false);
                crate::scenario::publish_target("drawing:title_layout:rename", pencil.rect);
                if heading.clicked() || pencil.clicked() {
                    self.naming = Some((cell.name.clone(), self.reads(cell)));
                    ui.memory_mut(|memory| memory.data.insert_temp(id, true));
                }
            }
            return;
        };
        let (enter, field) = ui
            .scope(|ui| {
                ui.set_max_width(LABEL_WIDTH);
                ui_kit::text_field_reserving(ui, &mut text, "", 0.0)
            })
            .inner;
        crate::scenario::publish_target("drawing:title_layout:label", field.rect);
        // The first frame gives it the keyboard, with all of it picked.
        if ui.memory_mut(|memory| memory.data.remove_temp::<bool>(id)).unwrap_or(false) {
            field.request_focus();
            let mut state = egui::TextEdit::load_state(ui.ctx(), field.id).unwrap_or_default();
            let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
            state.cursor.set_char_range(Some(all));
            egui::TextEdit::store_state(ui.ctx(), field.id, state);
            self.naming = Some((name, text));
        } else if ui.input_mut(|input| !enter && input.consume_key(Modifiers::NONE, Key::Escape)) {
            // As it was.
        } else if enter || field.lost_focus() {
            self.rename(&name, &text);
        } else {
            self.naming = Some((name, text));
        }
    }

    /// The labels that are too long in some language, and the languages that couldn't be checked.
    fn label_lines(&self, ui: &mut egui::Ui) {
        let done = &self.labels.done;
        let named = |languages: &[usize]| {
            languages
                .iter()
                .filter_map(|at| crate::i18n::LOCALES.get(*at))
                .map(|locale| locale.display_name().into_owned())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let labels = done.too_long.iter().filter_map(|(name, languages)| Some(format!("{} ({})", self.called(self.cell(name)?), named(languages))));
        let labels: Vec<String> = labels.collect();
        if !labels.is_empty() {
            let button = tr!("ui.drawing_title_layout.fit_languages");
            let says = tr!("ui.drawing_title_layout.labels_long", labels = &labels.join(", "), button = button);
            warning_line(ui, &says, ui_kit::StatusTone::Warning);
        }
        if !done.unchecked.is_empty() {
            let says = tr!("ui.drawing_title_layout.labels_unchecked", languages = &named(&done.unchecked));
            ui_kit::status_line(ui, &says, ui_kit::StatusTone::Dim);
        }
    }

    /// The picked cell made higher over the row next to it, back to one row when it is over two, and its row moved.
    fn rows(&mut self, ui: &mut egui::Ui) {
        let Some(name) = self.picked.clone().filter(|name| self.cell(name).is_some()) else { return };
        // What a click would do, or why it can't, for the tip.
        let covers = [true, false].map(|up| title_block_layout::cover(&self.now, &self.locked, &name, up));
        let words = [
            (tr!("ui.drawing_title_layout.extend_up"), tr!("ui.drawing_title_layout.extend_up_tip")),
            (tr!("ui.drawing_title_layout.extend_down"), tr!("ui.drawing_title_layout.extend_down_tip")),
        ];
        let tip = |at: usize| {
            let (word, does) = words[at];
            let says = covers[at].as_ref().map_or_else(|why| self.reason(why), |_| does.to_owned());
            format!("{word}\n{says}")
        };
        let (up, down) = (tip(0), tip(1));
        ui_kit::quiet_label(ui, tr!("ui.drawing_title_layout.extend"), "title_layout_extend");
        let clicked = ui_kit::arrow_pair(ui, "drawing:title_layout:extend", [(&up, covers[0].is_ok()), (&down, covers[1].is_ok())]);
        let [cover_up, cover_down] = covers;
        if let Some(Ok(block)) = clicked.map(|up| if up { cover_up } else { cover_down }) {
            self.take(block, None);
        }
        if title_block_layout::covers(&self.now, &name).is_some() {
            let one_row = ui_kit::button(ui, tr!("ui.drawing_title_layout.one_row"), Button::Normal);
            crate::scenario::publish_target("drawing:title_layout:one_row", one_row.rect);
            if one_row.clicked() {
                self.attempt(title_block_layout::uncover(&self.now, &self.locked, &name));
            }
        }
        let [row_up, row_down] = [true, false].map(|up| title_block_layout::move_row(&self.now, &self.locked, &name, up));
        ui.add_space(Tokens::get().space_8);
        ui_kit::quiet_label(ui, tr!("ui.drawing_title_layout.move_row"), "title_layout_move_row");
        let words = [(tr!("ui.drawing_title_layout.row_up"), row_up.is_some()), (tr!("ui.drawing_title_layout.row_down"), row_down.is_some())];
        let clicked = ui_kit::arrow_pair(ui, "drawing:title_layout:move_row", words);
        if let Some(block) = clicked.and_then(|up| if up { row_up } else { row_down }) {
            self.take(block, None);
        }
    }

    /// The cells the block hasn't got: a click on + puts one in, and one can be dragged onto the picture.
    fn cells_to_add(&mut self, ui: &mut egui::Ui) {
        let list = self.list();
        // What the interface calls it comes in display order; ordering it once more gives the words as they are read.
        let new_cell = solidcraft_ui_text::bidi::visual(tr!("ui.drawing_title_layout.new_cell")).into_owned();
        let own = title_block_layout::own_cell(&self.now, &self.used, &new_cell);
        ui.horizontal(|ui| {
            ui_kit::text(ui, tr!("ui.drawing_title_layout.to_add"), ui_kit::Text::Heading("drawing_title_layout_add"));
            let how = if self.now.cells.len() < MAX_CELLS { tr!("ui.drawing_title_layout.how") } else { tr!("ui.drawing_title_layout.full") };
            ui_kit::text(ui, how, ui_kit::Text::Note("drawing_title_layout_how"));
        });
        let room = self.now.cells.len() < MAX_CELLS;
        let high = LIST_ROWS * (ui_kit::NAV_TILE_HEIGHT + ui.spacing().item_spacing.y);
        egui::ScrollArea::vertical().id_salt("title_block_cells").max_height(high).show(ui, |ui| {
            ui.add_enabled_ui(room, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for cell in list {
                        let dragging = matches!(&self.drag, Some(Drag { what: What::New(dragged), .. }) if dragged.name == cell.name);
                        let (tile, add) = ui_kit::grip_tile(ui, &cell.name, &self.called(&cell), "", dragging);
                        let from = filled_from(&cell);
                        if !from.is_empty() {
                            ui_kit::Container::tooltip(&tile, from);
                        }
                        crate::scenario::publish_target(&format!("drawing:title_layout:add:{}", cell.name), add.rect);
                        crate::scenario::publish_target(&format!("drawing:title_layout:tile:{}", cell.name), tile.rect);
                        if add.clicked() || tile.clicked() {
                            self.add(cell);
                        } else if tile.drag_started()
                            && let Some(from) = ui.input(|input| input.pointer.press_origin())
                        {
                            self.drag = Some(Drag::new(What::New(cell), from, 1.0));
                        }
                    }
                    // The last one is a cell of one's own: put in, its label is typed at once.
                    let dragging = matches!(&self.drag, Some(Drag { what: What::New(dragged), .. }) if dragged.name == own.name);
                    let (tile, add) = ui_kit::grip_tile(ui, "drawing_title_layout_new", tr!("ui.drawing_title_layout.new_cell"), "", dragging);
                    crate::scenario::publish_target("drawing:title_layout:new_cell", add.rect);
                    if add.clicked() || tile.clicked() {
                        let name = own.name.clone();
                        self.add(own);
                        if self.cell(&name).is_some() {
                            self.naming = Some((name, new_cell));
                            ui.ctx().memory_mut(|memory| memory.data.insert_temp(label_id(), true));
                        }
                    } else if tile.drag_started()
                        && let Some(from) = ui.input(|input| input.pointer.press_origin())
                    {
                        self.drag = Some(Drag::new(What::New(own), from, 1.0));
                    }
                });
            });
        });
    }

    /// The languages to look at the block in, the button that makes room for all of them, and how large the picture
    /// is: drawn from the row's end.
    pub fn tools(&mut self, ui: &mut egui::Ui) {
        self.zoom(ui);
        let locales = crate::i18n::LOCALES;
        let fits = self.labels.done.too_long.is_empty();
        let fit = ui_kit::button(ui, tr!("ui.drawing_title_layout.fit_languages"), ui_kit::Button::Enabled(!fits));
        crate::scenario::publish_target("drawing:title_layout:fit_languages", fit.rect);
        if fit.clicked() {
            self.fit_languages();
        }
        // The drawing's own first, then the others as Drawing Settings lists them.
        let own = self.language.clone();
        // One the app has no catalog of its own for (`fr-CA`) goes by its tag.
        let own_at = locales.iter().position(|locale| locale.id == own);
        let others = (0..locales.len()).filter(|at| Some(*at) != own_at).map(Some);
        let order: Vec<Option<usize>> = std::iter::once(own_at).chain(others).collect();
        let name = |at: &Option<usize>| at.and_then(|at| locales.get(at)).map_or_else(|| own.clone(), |locale| locale.display_name().into_owned());
        let names: Vec<String> = order.iter().map(name).collect();
        let sign = |at: &Option<usize>| at.is_some_and(|at| self.labels.done.too_long.iter().any(|(_, languages)| languages.contains(&at)));
        let options: Vec<(&str, &str)> =
            order.iter().zip(&names).map(|(at, name)| (name.as_str(), if sign(at) { "status_warning" } else { "" })).collect();
        let shown = self.preview().unwrap_or(&own);
        let id = |at: Option<usize>| at.and_then(|at| locales.get(at)).map(|locale| locale.id);
        let mut chosen = order.iter().position(|at| id(*at) == Some(shown)).unwrap_or(0);
        let before = chosen;
        let list = ui
            .scope(|ui| {
                ui.set_width(LANGUAGE_WIDTH);
                ui_kit::dropdown_icons(ui, "drawing_title_layout_language", &mut chosen, &options)
            })
            .inner;
        crate::scenario::publish_target("drawing:title_layout:language", list.rect);
        self.listing = list.has_focus();
        let closed = !egui::Popup::is_any_open(ui.ctx());
        if list.has_focus() {
            // Up and Down would take the keyboard to the control above or below; in the open list they go
            // through its entries that way.
            let filter = egui::EventFilter { vertical_arrows: closed, ..Default::default() };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(list.id, filter));
        }
        // The kit's list doesn't go through its entries while it is closed.
        if list.has_focus() && closed {
            let take = |key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
            if take(Key::ArrowDown) {
                chosen = (chosen + 1).min(order.len().saturating_sub(1));
            } else if take(Key::ArrowUp) {
                chosen = chosen.saturating_sub(1);
            }
        }
        if chosen != before {
            self.preview = order.get(chosen).copied().and_then(id);
        }
        ui_kit::quiet_label(ui, tr!("ui.drawing_title_layout.preview_in"), "drawing_title_layout_preview_in");
    }

    /// The picture's size: all of it in view, or twice that.
    fn zoom(&mut self, ui: &mut egui::Ui) {
        let mut chosen = usize::from(self.twice);
        let labels = [tr!("ui.drawing_title_layout.fit"), "2×"];
        ui_kit::segmented(ui, &mut chosen, &labels, ui_kit::Segments { intrinsic: true, compact: true, ..Default::default() });
        self.twice = chosen == 1;
    }
}

/// The least width that leaves a cell room for its text, in millimetres: the built-in block's narrowest.
const ROOMY_MM: f64 = 20.0;

/// How wide the box of a cell's label is.
const LABEL_WIDTH: f32 = 170.0;

/// Whether the box of a cell's label is to take the keyboard, in the window's memory.
fn label_id() -> egui::Id {
    egui::Id::unique("title_layout_label")
}

/// How wide a size's box is.
const NUMBER_WIDTH: f32 = 66.0;

/// How wide the list of languages is.
const LANGUAGE_WIDTH: f32 = 140.0;

/// Where the padlock of a cell shown at `cell` goes: the first of its corners no letters reach, the top right
/// one first, or the top left one in a language that reads from the right. None where the cell is too small.
fn padlock_at(cell: Rect, letters: &[Rect], right_to_left: bool) -> Option<Rect> {
    if cell.width() < LOCK_ROOM.x || cell.height() < LOCK_ROOM.y {
        return None;
    }
    let inner = cell.shrink(LOCK_INSET);
    let mut corners = [inner.right_top(), inner.right_bottom(), inner.left_top(), inner.left_bottom()];
    if right_to_left {
        corners.rotate_left(2);
    }
    let at = |corner: Pos2| Rect::from_center_size(pos2(corner.x, corner.y), vec2(LOCK_HOVERED, LOCK_HOVERED));
    corners.into_iter().map(at).find(|at| !letters.iter().any(|letters| letters.intersects(*at)))
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
