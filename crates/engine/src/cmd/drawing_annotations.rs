//! `drawing.annotations.repair`: puts the lost annotations of some views back onto what stands where each was
//! last seen (#36966), in one undo step. The search is [`solidcraft_doc::Document::find_again`]: it never
//! chooses between two things, and leaves what it isn't sure of as it is, with why.

use std::collections::BTreeSet;

use serde_json::Value;
use solidcraft_doc::drawing::dimension::find_again::{Again, Known, Left};
use solidcraft_doc::drawing::dimension::{Dimension, LastSeen, Resolved};
use solidcraft_doc::drawing::{Drawing, RecordKind};
use solidcraft_doc::{Document, ids};

use super::CommandSpec;
use crate::drawing_lost::DimensionValues;
use crate::drawing_view::{ViewSessions, drawn_view, left_out};
use crate::params::bad;
use crate::schema::drawing_annotations::{NotRead, RepairItem, RepairOutcome, RepairParams, RepairReason, RepairResult};
use crate::schema::{TypedContract, output_schema_for};
use crate::{EngineError, Result, Session};

const REPAIR: &str = "drawing.annotations.repair";
const REPAIR_CONTRACT: TypedContract<RepairParams> = TypedContract::new();

pub static COMMANDS: &[CommandSpec] =
    &[CommandSpec::new(REPAIR, "Repair Annotations", crate::checked!("drawing.annotations.repair", repair)).begins_edit_when(crate::edit_start::not_a_dry_run)
        .icon("edit")
        .in_drawing()
        .doc_only()
        .contract(&REPAIR_CONTRACT)
        .output(output_schema_for::<RepairResult>)
        .params(
            "views: ids of views of the open drawing; dry_run?: true to answer what would become of each, changing nothing → {items: \
             [{object, view, kind, outcome: back, needs_you or cant, lost, found, reason?, why?}], back, needs_you, cant, not_read?: [{view, why}], \
             dry_run}. Looks for each lost dimension, centre annotation, frame, datum feature, note, balloon and placed symbol of those views where it was \
             last seen, and puts it onto the thing of the same kind that stands there. Only when exactly one does: with two there, or none, or \
             where a dimension would read another number, it stays as it is and `reason` says so (unplaced, nothing, several, changed, or \
             other with `why`). Put those onto what they mean with drawing.dimension.attach, drawing.note.attach, drawing.balloon.repair, \
             drawing.symbol.placed.attach or the edit of a frame or a datum feature; delete a centre annotation or a hardware \
             callout and add it again. One undo step for them all, none when nothing is found. \
             Refused while the timeline is rolled back; no model is evaluated.",
        )];

/// Where a session last saw a drawing's annotations.
struct LastPlaces<'a>(&'a DimensionValues);

impl Known for LastPlaces<'_> {
    fn dimension(&self, doc: &Document, drawing: &Drawing, d: &Dimension, now: &Resolved) -> Option<Resolved> {
        self.0.last_read(doc, drawing, d, now).map(|(read, _)| read)
    }

    fn end(&self, drawing: &Drawing, object: u64, named: &str) -> Option<LastSeen> {
        self.0.last_place(drawing, object, named)
    }
}

fn repair(s: &mut Session, p: &Value) -> Result<Value> {
    let request: RepairParams = crate::schema::read(REPAIR, p)?;
    let dry_run = request.dry_run == Some(true);
    let views: BTreeSet<u64> = request.views.iter().map(|view| view.0).collect();
    if views.is_empty() {
        return Err(bad(REPAIR, "`views` names at least one view"));
    }
    let before = s.drawing(REPAIR)?.clone();
    if let Some(unknown) = views.iter().find(|view| before.view(**view).is_none()) {
        return Err(bad(REPAIR, format!("the drawing open has no view {}", ids::encode(*unknown))));
    }
    if !s.has_finished_model() {
        return Err(bad(REPAIR, "the design isn't built to its end: move the timeline's marker to the end first"));
    }

    let mut drawing = Drawing::clone(&before);
    let (mut items, mut not_read) = (Vec::new(), Vec::new());
    let mut sessions = ViewSessions::new(s);
    for view in views {
        match on_view(s, &mut sessions, &mut drawing, view) {
            Ok(again) => items.extend(again.into_iter().map(|again| item(view, again))),
            Err(why) => not_read.push(NotRead { view: ids::encode(view), why }),
        }
    }
    drop(sessions);

    if !dry_run && items.iter().any(|item| item.found > 0) {
        for was in &before.dimensions {
            if drawing.dimension(was.id).is_some_and(|now| now.kind != was.kind) {
                s.dimension_values.take_over(&before, was);
            }
        }
        s.edit_drawing(REPAIR, |d| {
            *d = drawing;
            Ok(())
        })?;
    }
    let count = |outcome| items.iter().filter(|item| item.outcome == outcome).count();
    let (back, needs_you, cant) = (count(RepairOutcome::Back), count(RepairOutcome::NeedsYou), count(RepairOutcome::Cant));
    let reply = RepairResult { items, back, needs_you, cant, not_read, dry_run, param_warnings: Vec::new() };
    serde_json::to_value(reply).map_err(EngineError::from)
}

/// Puts the lost annotations of `view` of `drawing` back where they can be, on the model as that view draws
/// it: what became of each, or why the view can't be looked at.
fn on_view(s: &Session, sessions: &mut ViewSessions<'_>, drawing: &mut Drawing, view: u64) -> std::result::Result<Vec<Again>, String> {
    let shown = drawn_view(s, drawing, view).map_err(|e| e.to_string())?;
    let resolved = drawing.resolve_view(view).map_err(|e| e.to_string())?;
    let from = sessions.of(&resolved).map_err(|e| e.to_string())?;
    let drawn = |path: &[u64], body: &str| left_out(&shown, path, body).is_none();
    from.doc.find_again(&from.model, drawing, view, &LastPlaces(&s.dimension_values), &drawn).map_err(|e| e.to_string())
}

fn item(view: u64, again: Again) -> RepairItem {
    let Again { object, kind, lost, found, left } = again;
    let (outcome, reason, why) = match left {
        None => (RepairOutcome::Back, None, None),
        Some(Left::Unplaced) => (RepairOutcome::NeedsYou, Some(RepairReason::Unplaced), None),
        Some(Left::Nothing) => (RepairOutcome::NeedsYou, Some(RepairReason::Nothing), None),
        Some(Left::Several) => (RepairOutcome::NeedsYou, Some(RepairReason::Several), None),
        Some(Left::Changed) => (RepairOutcome::NeedsYou, Some(RepairReason::Changed), None),
        Some(Left::Never(why)) => (RepairOutcome::Cant, Some(RepairReason::Other), Some(why)),
    };
    RepairItem { object: ids::encode(object), view: ids::encode(view), kind: word(kind), outcome, lost, found, reason, why }
}

/// `kind` as the reply names it.
fn word(kind: RecordKind) -> &'static str {
    match kind {
        RecordKind::View => "view",
        RecordKind::Dimension => "dimension",
        RecordKind::Balloon => "balloon",
        RecordKind::Note => "note",
        RecordKind::CentreMark => "centre_mark",
        RecordKind::CentreLine => "centre_line",
        RecordKind::CentreCircle => "centre_circle",
        RecordKind::PlacedSymbol => "placed_symbol",
        RecordKind::SheetImage => "image",
        RecordKind::RevisionTag => "revision_tag",
        RecordKind::FeatureFrame => "feature_frame",
        RecordKind::DatumFeature => "datum_feature",
        RecordKind::Table => "table",
        RecordKind::Sketch => "sketch",
        RecordKind::Fill => "fill",
    }
}

#[cfg(test)]
#[path = "drawing_annotations_tests.rs"]
mod tests;
