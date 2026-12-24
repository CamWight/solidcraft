//! Title block text that is too long for its cell (#19012), in every place the window says so.
//!
//! - **The cell is red** on the sheet page and in the Title Block window's pictures: a red fill and frame, and a
//!   warning sign in its label's row, so it is never colour alone. The sign covers no letters. A cell too low
//!   for it has its sign above the block's corner, once for all of them.
//! - **On screen only.** The page paints it over the sheet, as it does the selection; the sheet's scene, which
//!   prints and exports, has nothing of it.
//! - **An export or a print from the window asks first**, naming the sheets and their cells. A command or a
//!   script is never asked: its reply says it (`too_long`).
//!
//! What is too long is the drawing's own rule ([`solidcraft_engine::title_block_text::TooLong`]), worked out
//! where the block's text is laid out. **Cost:** nothing in a frame of a sheet that has none; the question lays
//! out the block of each sheet it is for once, at the click.

use egui::{Rect, Stroke, StrokeKind, pos2, vec2};
use solidcraft_engine::doc::drawing::Drawing;
use solidcraft_engine::drawing_scene::SheetView;
use solidcraft_engine::geom::cell::right_to_left;
use solidcraft_engine::geom::paper::ObjectKind;
use solidcraft_engine::title_block_text::{self, TooLong};
use solidcraft_theme::Tokens;

use super::{export, print, title_block};
use crate::drawing_sheet_page::OnScreen;
use crate::{SolveApp, ui_kit};

/// A cell shown lower than this has no sign of its own, in screen points.
const LEAST_HEIGHT: f32 = 16.0;
/// The sign's side: this share of the cell's height, a label's row, within these bounds.
const OF_HEIGHT: f32 = 0.3;
const SIDE: (f32, f32) = (9.0, 14.0);
/// Its room to the cell's sides, and to what stands beside it.
const INSET: f32 = 3.0;
/// The most lines of sheets the question shows before they scroll.
const MOST_LINES: usize = 6;

/// Where the sign of a cell shown at `cell` goes: at the end of its label's row, moved up as far as the letters under
/// or beside it need, still on the cell's upper line. Clear of all `letters`, and of `beside` (a padlock at that end).
/// None when there is no such place.
pub(super) fn sign_in(cell: Rect, letters: &[Rect], beside: Option<Rect>, right_to_left: bool) -> Option<Rect> {
    if cell.height() < LEAST_HEIGHT {
        return None;
    }
    let side = (cell.height() * OF_HEIGHT).clamp(SIDE.0, SIDE.1);
    let x = if right_to_left {
        beside.map_or(cell.left() + INSET, |beside| beside.right() + INSET)
    } else {
        beside.map_or(cell.right() - INSET, |beside| beside.left() - INSET) - side
    };
    let (left, right) = (x, x + side);
    let under = |letters: &&Rect| letters.left() < right && letters.right() > left && letters.bottom() > cell.top() && letters.top() < cell.bottom();
    let highest = letters.iter().filter(under).map(|letters| letters.top()).fold(f32::INFINITY, f32::min);
    // Half a point apart: boxes that touch count as crossing.
    let y = (cell.top() + INSET).min(highest - side - 0.5);
    let at = Rect::from_min_size(pos2(x, y), vec2(side, side));
    let there = left >= cell.left() && right <= cell.right() && at.bottom() >= cell.top();
    (there && !letters.iter().any(|letters| letters.intersects(at))).then_some(at)
}

/// The red of `cell`, with its sign at `sign`.
pub(super) fn paint_cell(painter: &egui::Painter, cell: Rect, sign: Option<Rect>) {
    let red = Tokens::get().error;
    painter.rect_filled(cell, 0.0, red.gamma_multiply(0.2));
    painter.rect_stroke(cell, 0.0, Stroke::new(2.0, red), StrokeKind::Inside);
    if let Some(sign) = sign {
        crate::icons::paint_ink(painter, sign, "status_warning", red);
    }
}

/// The one sign above the corner of a block shown at `block`, for the cells that have none of their own.
pub(super) fn paint_corner(painter: &egui::Painter, block: Rect, right_to_left: bool) {
    let x = if right_to_left { block.left() + SIDE.1 / 2.0 } else { block.right() - SIDE.1 / 2.0 };
    let at = Rect::from_center_size(pos2(x, block.top() - SIDE.1 / 2.0 - INSET), vec2(SIDE.1, SIDE.1));
    crate::icons::paint_ink(painter, at, "status_warning", Tokens::get().error);
    crate::scenario::publish_rect("title_block:too_long:corner", at);
}

/// The red cells of sheet `sheet`'s title block, over the sheet drawn at `at`.
pub(crate) fn on_sheet(painter: &egui::Painter, at: &OnScreen, drawing: &Drawing, sheet: u64, view: &SheetView) {
    if view.too_long.is_empty() {
        return;
    }
    let Some(record) = drawing.sheets.iter().find(|record| record.id == sheet) else { return };
    let Some((block, placed)) = record.title_block.as_ref().zip(drawing.sheet_title_block_layout(record).ok().flatten()) else { return };
    let groups = view.scene.groups.iter().filter(|group| group.kind == ObjectKind::TitleBlock);
    let letters: Vec<Rect> = title_block::letters(groups).iter().map(|letters| at.rect(letters)).collect();
    let right_to_left = right_to_left(&drawing.language);
    let mut without = false;
    for (cell, placed) in block.cells.iter().zip(&placed.cells).filter(|(cell, _)| view.too_long.iter().any(|long| long.cell == cell.name)) {
        let place = at.rect(&placed.rect);
        let sign = sign_in(place, &letters, None, right_to_left);
        without |= sign.is_none();
        paint_cell(painter, place, sign);
        crate::scenario::publish_rect(&format!("sheet:title_block:too_long:{}", cell.name), place);
    }
    if without {
        paint_corner(painter, at.rect(&placed.outline), right_to_left);
    }
}

/// What a cell that is `long` says of itself.
pub(crate) fn says(long: &TooLong) -> &'static str {
    if long.cut { tr!("ui.drawing_title_block.cut") } else { tr!("ui.drawing_title_block.too_long") }
}

/// What goes on once the question is answered with yes.
#[derive(Clone)]
pub(super) enum Way {
    /// The Export panel's choices, and whether they are files for a folder.
    Export(export::ExportForm, bool),
    Print,
}

/// The question before an export or a print, while it is open.
pub(super) struct Asks {
    document: u64,
    drawing: u64,
    /// Each sheet's name with its cells' labels.
    sheets: Vec<(String, String)>,
    /// The text is cut, as the release that saved the drawing did.
    cut: bool,
    way: Way,
}

/// Opens the question when a sheet `way` is for (every printed one when `sheets` names none) has text that is too
/// long, and says so: the caller then writes nothing.
pub(super) fn asks(app: &mut SolveApp, sheets: Option<&dyn Fn(u64) -> bool>, way: Way) -> bool {
    let Ok(drawing) = app.session.drawing("drawing.inspect").cloned() else { return false };
    let found = title_block_text::too_long(&app.session, &drawing, sheets);
    if found.is_empty() {
        return false;
    }
    let cut = found.iter().flat_map(|(_, cells)| cells).any(|long| long.cut);
    let named = |(sheet, cells): &(u64, Vec<TooLong>)| {
        let record = drawing.sheets.iter().find(|record| record.id == *sheet)?;
        let block = record.title_block.as_ref()?;
        let called = |long: &TooLong| block.cells.iter().find(|cell| cell.name == long.cell).map(|cell| title_block::called(&drawing.language, cell));
        Some((record.name.clone(), cells.iter().filter_map(called).collect::<Vec<_>>().join(", ")))
    };
    let sheets = found.iter().filter_map(named).collect();
    app.drawing_workspace.too_long = Some(Asks { document: app.session.uid, drawing: drawing.id, sheets, cut, way });
    true
}

/// The question, if it is open. Go back leaves everything as it was, the Export panel too.
pub(super) fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(asks) = app.drawing_workspace.too_long.take() else { return };
    if (asks.document, Some(asks.drawing)) != (app.session.uid, app.session.open_drawing) {
        return;
    }
    let printing = matches!(asks.way, Way::Print);
    let (title, note, go) = if printing {
        (tr!("ui.drawing_print.too_long"), tr!("ui.drawing_print.too_long_note"), tr!("ui.drawing_print.anyway"))
    } else {
        (tr!("ui.drawing_export.too_long"), tr!("ui.drawing_export.too_long_note"), tr!("ui.drawing_export.anyway"))
    };
    let (closed, action) = ui_kit::Confirm::new(egui::Id::unique("sc_drawing_too_long"), "status_warning", title)
        .tone(ui_kit::Tone::Warning)
        .actions(tr!("ui.drawing_export.go_back"), "", Some(go))
        .secondary_left()
        .show(ctx, true, |ui| {
            ui_kit::text(ui, if asks.cut { tr!("ui.drawing_export.cut_note") } else { note }, ui_kit::Text::Report("too_long", false));
            let line = ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y;
            egui::ScrollArea::vertical().id_salt("too_long_sheets").max_height(line * MOST_LINES as f32).show(ui, |ui| {
                egui::Grid::new("too_long_cells").num_columns(2).show(ui, |ui| {
                    for (sheet, cells) in &asks.sheets {
                        ui_kit::text(ui, sheet, ui_kit::Text::Note("too_long_sheet"));
                        ui.add(egui::Label::new(cells.as_str()).wrap());
                        ui.end_row();
                    }
                });
            });
        });
    match action {
        ui_kit::Action::Apply => match asks.way {
            Way::Export(form, batch) => export::go(app, form, batch),
            Way::Print => print::go(app),
        },
        ui_kit::Action::Ok | ui_kit::Action::Cancel => {}
        _ if closed => {}
        _ => app.drawing_workspace.too_long = Some(asks),
    }
}

/// Whether the question is open, and the lines it shows (for the tests).
#[cfg(test)]
pub(crate) fn asked(app: &SolveApp) -> Option<Vec<(String, String)>> {
    app.drawing_workspace.too_long.as_ref().map(|asks| asks.sheets.clone())
}

#[cfg(test)]
#[path = "too_long_tests.rs"]
mod tests;
