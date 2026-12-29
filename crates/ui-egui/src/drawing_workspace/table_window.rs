//! A revision table's editor in its own window in the middle of the app (#18983), not the right
//! panel. The window is the kit's centred card; each frame it takes the width its table asked for,
//! and the card itself stays inside the app window. Its body is the table's rows
//! ([`super::revision_table::editor`]). Issue Revision opens it too, on a sheet without a table as well: the
//! revisions are the drawing's, and the table only lists them (#38702). A parts list is edited in the right panel, as
//! before. A cell's text goes in the drawing when the cell is left. Until then the window knows it, so that nothing
//! that closes the window or saves the design loses it ([`keep`]). With another drawing opened the window closes, and
//! the text goes in its own.
use solidcraft_engine::doc::drawing::table::Kind;
use solidcraft_theme::Tokens;

use crate::{SolveApp, ui_kit};

/// The open table window: its table (none: the drawing's revisions, with no table on the sheet), the width it shows
/// at, and the window it opened in. Every app
/// window draws the drawing's cards, so like the Add Sheet card it paints only there (#20937).
#[derive(Clone, Debug)]
pub(super) struct TableWindow {
    drawing: u64,
    table: Option<u64>,
    width: f32,
    window: solidcraft_views::WindowId,
    /// The issued row whose Remove was pressed: the question about it is open.
    asks: Option<u64>,
    /// Not drawn yet: the grid still knows the cell a window before it had open.
    new: bool,
    /// Its drawing was left and the text being typed was refused: the window waits to be shown there again.
    waits: bool,
    /// The cell being typed in, as last drawn.
    typing: Option<Typing>,
}

/// A cell being typed in, as the grid gives it: its row, its column and the text so far.
pub(super) type Typing = (String, usize, String);

/// Whether `table` is a revision table of the open drawing.
fn is_revision_table(app: &SolveApp, table: u64) -> bool {
    app.session
        .drawing("drawing.inspect")
        .is_ok_and(|drawing| drawing.tables.by_id(table).is_some_and(|placed| matches!(placed.kind, Kind::Revision)))
}

/// Open revision table `table`'s window, at the width an Add Sheet card does; it grows to fit the
/// table's columns.
pub(super) fn open(app: &mut SolveApp, table: u64) {
    if !is_revision_table(app, table) {
        return;
    }
    show_rows_of(app, Some(table));
}

fn show_rows_of(app: &mut SolveApp, table: Option<u64>) {
    let Some(drawing) = app.session.open_drawing else { return };
    let window = app.view_windows.current_window();
    let width = Tokens::get().form_card_width * 2.5;
    app.drawing_workspace.table_window = Some(TableWindow { drawing, table, width, window, asks: None, new: true, waits: false, typing: None });
}

/// Puts the text being typed in a cell in the drawing, as leaving the cell does, and leaves the window as it is. False
/// when the drawing refuses it, and the status line says why.
pub(super) fn keep(app: &mut SolveApp) -> bool {
    let open = app.drawing_workspace.table_window.as_ref();
    let Some((drawing, typing)) = open.and_then(|open| Some((open.drawing, open.typing.clone()?))) else { return true };
    if let Some(edit) = super::revision_table::typed_edit(app, drawing, &typing)
        && let Err(why) = app.run_as_one_on(drawing, &[("drawing.revision.edit", edit)])
    {
        app.set_status(why, true);
        return false;
    }
    app.session.unsaved_edits = false;
    true
}

/// Closes the window for something that takes its place. It stays open while the drawing refuses the text being typed.
pub(super) fn leave(app: &mut SolveApp) {
    if keep(app) {
        app.drawing_workspace.table_window = None;
    }
}

/// Whether the window is open and on this app window: its cells take the keyboard from the design's shortcuts.
pub(super) fn here(app: &SolveApp) -> bool {
    let open = app.drawing_workspace.table_window.as_ref();
    open.is_some_and(|open| on_its_drawing(app, open) && open.window == app.view_windows.current_window())
}

/// Whether the drawing `open` was opened on is the one shown.
fn on_its_drawing(app: &SolveApp, open: &TableWindow) -> bool {
    super::active(app) && app.session.open_drawing == Some(open.drawing)
}

/// Issue Revision: the open drawing's revisions, as the table of the sheet shown lists them, else the drawing's first
/// table, else with none.
pub(super) fn open_revisions(app: &mut SolveApp) {
    let shown = super::active_sheet(app);
    let table = app.session.drawing("drawing.inspect").ok().and_then(|drawing| {
        let mut tables = drawing.tables.iter().filter(|placed| matches!(placed.kind, Kind::Revision));
        let first = tables.clone().next();
        tables.find(|placed| Some(placed.sheet) == shown).or(first).map(|placed| placed.id)
    });
    show_rows_of(app, table);
}

/// Whether the open window's grid has a cell edit open, or its question about an issued row is. Esc's routing asks before the window is
/// drawn: egui has already taken the focus from the cell's editor by then, so without this the
/// edit's Esc would reach the drawing's own Esc and close the window ([`super::escape_panel`]).
/// (The grid itself keeps the keyboard through Esc, so a range needs nothing here.)
pub(crate) fn editing(app: &SolveApp, ctx: &egui::Context) -> bool {
    let asks = app.drawing_workspace.table_window.as_ref().is_some_and(|open| open.asks.is_some());
    here(app) && (asks || super::revision_table::typing(ctx).is_some())
}

/// The open table window, if any: the revision table's rows inside the kit's centred card.
pub(super) fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut open) = app.drawing_workspace.table_window.take() else { return };
    // Another window's frame leaves it as it is; leaving the Drawing workspace or its drawing closes it.
    if open.window != app.view_windows.current_window() {
        app.drawing_workspace.table_window = Some(open);
        return;
    }
    // With its drawing deleted there is nowhere left to put the text.
    if app.session.doc.drawing(open.drawing).is_none() {
        app.session.unsaved_edits = false;
        return;
    }
    if !on_its_drawing(app, &open) {
        let tried = std::mem::replace(&mut open.waits, true);
        app.drawing_workspace.table_window = Some(open);
        if !tried {
            leave(app);
        }
        return;
    }
    open.waits = false;
    if std::mem::take(&mut open.new) {
        super::revision_table::forget(ctx);
    }
    let title = tr!("ui.drawing_panel.revision_table");
    let icon = solidcraft_engine::find_command("drawing.revision_table").map_or("", |c| c.icon);
    // A table an undo took away keeps the window, which says so; its close button closes it.
    let here = open.table.is_none_or(|table| is_revision_table(app, table));
    let mut overflow = 0.0;
    let closed = ui_kit::Window::new(egui::Id::unique(("sc_drawing_table_window", open.table)), icon, title)
        .cards(open.width / Tokens::get().form_card_width)
        .show_body(ctx, |ui| {
            if here {
                overflow = super::revision_table::editor(app, ui, open.table, &mut open.asks);
            } else {
                ui_kit::text(ui, tr!("ui.drawing_table_window.gone"), ui_kit::Text::Note("drawing_table_window_gone"));
            }
        });
    let typing = super::revision_table::typing(ctx);
    // Counted when it changes only: what the user let go with Don't Save stays let go.
    if typing != open.typing {
        app.session.unsaved_edits = typing.as_ref().is_some_and(|typing| super::revision_table::typed_edit(app, open.drawing, typing).is_some());
        open.typing = typing;
    }
    if let Some(row) = open.asks {
        open.asks = ask_about(app, ctx, row).then_some(row);
        app.drawing_workspace.table_window = (!closed).then_some(open);
        return;
    }
    // Esc the grid left (no cell edit or range to cancel) closes the window, as a footer's Cancel
    // would. With nothing focused the drawing's own Esc closes it first ([`super::close_panel`]).
    let closed = closed || (!app.esc_handled && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)));
    // Columns wider than the card: the card takes that much more next frame (the kit keeps it
    // inside the app window, and the grid scrolls sideways past that).
    if overflow.is_finite() && overflow > 0.5 {
        open.width = (open.width + overflow).min(Tokens::get().form_card_width * 16.0);
    }
    app.drawing_workspace.table_window = Some(open);
    if closed {
        leave(app);
    }
}

/// The question before an issued row is removed. Whether it stays open.
fn ask_about(app: &mut SolveApp, ctx: &egui::Context, row: u64) -> bool {
    let revision = app.session.drawing("drawing.inspect").ok().and_then(|drawing| {
        let row = drawing.revisions.rows().iter().find(|known| known.id == row)?;
        Some(row.revision.clone())
    });
    // Gone meanwhile (an undo, a script): nothing to ask about.
    let Some(revision) = revision else { return false };
    let title = crate::tr!("ui.drawing_revision_table.remove_issued", revision = &revision);
    let (closed, action) = ui_kit::Confirm::new(egui::Id::unique("sc_remove_issued_revision"), "delete", &title)
        .tone(ui_kit::Tone::Danger)
        .actions(tr!("ui.drawing_revision_table.remove"), tr!("ui.cancel"), None)
        .selected(ui_kit::Action::Cancel)
        .show(ctx, true, |ui| {
            ui_kit::text(ui, tr!("ui.drawing_revision_table.remove_issued_detail"), ui_kit::Text::Report("remove_issued", false));
        });
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        app.esc_handled = true;
        return false;
    }
    if action == ui_kit::Action::Ok
        && let Err(why) = app.run("drawing.revision.delete", serde_json::json!({"row": solidcraft_engine::doc::ids::encode(row)}))
    {
        app.set_status(why, true);
    }
    !closed && action == ui_kit::Action::None
}
