//! Edit Hatch opens a hatch's sketch on the sheet with the Hatch card beside it (#19046). This file keeps the
//! two together and nothing more: what the card holds is [`super::fill`]'s.
use serde_json::json;
use solidcraft_engine::{Sel, doc::ids};

use super::{close_panel, fill, fill_shown};
use crate::SolveApp;

/// Whether hatch `hatch` of the open drawing belongs to the sketch open on the sheet.
fn in_open_sketch(app: &SolveApp, hatch: u64) -> bool {
    let Some(open) = app.session.active_sheet_sketch.as_ref().filter(|open| app.session.open_drawing == Some(open.drawing)) else { return false };
    sketch_of(app, hatch) == Some(open.sketch)
}

fn sketch_of(app: &SolveApp, hatch: u64) -> Option<u64> {
    app.session.drawing("drawing.inspect").ok()?.sheet_fill(hatch).map(|fill| fill.sketch)
}

/// Opens the sketch of hatch `hatch`, unless it is open: another one that is open is finished first. A sketch
/// that can't be opened, as when its view shows another side, stays closed: the status line says why, and the
/// card then opens alone.
pub(super) fn open_sketch(app: &mut SolveApp, hatch: u64) {
    let Some(sketch) = sketch_of(app, hatch).filter(|_| !in_open_sketch(app, hatch)) else { return };
    close_panel(app);
    if let Err(error) = crate::sketch_view::enter_sheet_sketch(app, "drawing.sketch.edit", json!({"sketch": ids::encode(sketch)})) {
        app.set_status(crate::i18n::tr_engine_error(&error), true);
    }
}

/// Whether the card of a hatch is open beside that hatch's open sketch.
fn beside(app: &SolveApp) -> bool {
    fill_shown(app).is_some_and(|hatch| in_open_sketch(app, hatch))
}

/// Whether the card beside the open sketch changes to `hatch` when that is picked: another hatch of the sketch.
pub(super) fn takes(app: &SolveApp, hatch: u64) -> bool {
    beside(app) && fill_shown(app) != Some(hatch) && in_open_sketch(app, hatch)
}

/// The hatch at screen point `at` when a click there is for the card beside the open sketch ([`takes`]).
pub(crate) fn picked_at(app: &mut SolveApp, at: egui::Pos2) -> Option<Sel> {
    if !beside(app) {
        return None;
    }
    crate::drawing_sheet_page::fill_under(app, at).filter(|sel| matches!(sel, Sel::Drawing { object, .. } if takes(app, *object)))
}

/// Whether the card is picking another shape for its hatch: the sheet's clicks are then the hatch's, and the
/// open sketch waits. A sketch tool taken up meanwhile has them first.
pub(crate) fn picks_shape(app: &SolveApp) -> bool {
    app.tool.is_none() && fill::picking(app) && beside(app)
}

/// Esc with the card open beside its sketch: the picking of a shape ends, or else the card closes. The sketch
/// stays open. Whether there was a card.
pub(crate) fn escape(app: &mut SolveApp) -> bool {
    beside(app) && (fill::stop_picking(app) || close_panel(app))
}
