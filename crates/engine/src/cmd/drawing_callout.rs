//! `drawing.hole_callout.add` (#36468) and `drawing.chamfer_note.add` (#13028): a callout of a hole or a chamfer on a view, a note
//! ([`solidcraft_doc::drawing::callout`]) whose text the model gives and whose leader ends on the hole's rim
//! or the chamfer's edge. What it reads is found from the edge picked, whose persistent name says which
//! feature made it, so a user picks the hole in the view and names nothing. Adding is one undo step; the
//! callout is moved, edited, deleted and inspected as any note is, with `callout` in `drawing.note.edit` for what is its own.

use std::sync::Arc;

use serde_json::Value;
use solidcraft_doc::bom::Tree;
use solidcraft_doc::drawing::Drawing;
use solidcraft_doc::drawing::callout::{Callout, CalloutKind, Measured, Reading, Source};
use solidcraft_doc::drawing::dimension::ModelEdge;
use solidcraft_doc::drawing::note::{Anchor, Branch, Note, Resolved, leaders_refused};
use solidcraft_doc::drawing::rich_content::RichContent;
use solidcraft_doc::drawing::view::kept_turn;
use solidcraft_doc::{Document, ids};
use solidcraft_geom::cell::{Content, HAlign};
use solidcraft_sketch::LineBreaks;

use super::CommandSpec;
use super::drawing_balloon::leader_along;
use super::drawing_note::answer;
use super::drawing_view::check_drawn;
use crate::drawing_callout::{READ_OTHERWISE, TYPED_OVER};
use crate::params::bad;
use crate::schema::drawing_balloon::AtEdge;
use crate::schema::drawing_callout::{AddParams, CalloutPiece, CalloutResult, CalloutSet};
use crate::schema::drawing_dimension::EdgeParam;
use crate::schema::drawing_note::NoteResult;
use crate::schema::{TypedContract, output_schema_for};
use crate::{Result, Session};

const HOLE: &str = "drawing.hole_callout.add";
const CHAMFER: &str = "drawing.chamfer_note.add";
const HOLE_CONTRACT: TypedContract<AddParams> = TypedContract::new();
const CHAMFER_CONTRACT: TypedContract<AddParams> = TypedContract::new();

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(HOLE, "Add Hole Callout", crate::checked!("drawing.hole_callout.add", add_hole))
        .begins_edit()
        .icon("new")
        .in_drawing()
        .doc_only()
        .contract(&HOLE_CONTRACT)
        .output(output_schema_for::<NoteResult>)
        .params(
            "view: id or unambiguous saved Browser name, printed label text, or structural label (trimmed, case-sensitive; ids take priority); \
             edge: {body, index} or {point: [x, y, z]}, path?, an edge of the hole in the view's model, as drawing.dimension.add picks one: its \
             name says which Hole feature and which of its holes; at: [x, y] on paper in mm from the view's centre; text?: typed text with \
             {callout} where the model's goes (default, `2× ⌀6 THRU`), or {without_quantity} (`⌀6 THRU`), or its pieces {quantity}, {size} (the thread, or without one the diameter), {drill_diameter} (what is drilled for a thread), \
             {tolerance} (a diameter dimension's on the hole in the model's own annotations; in no other text), {depth}, {drill} (under a \
             thread shorter than its hole) and {top} (counterbore or countersink), {{ and }} being braces, or what \
             drawing.note.inspect records, its parts or its paragraphs of styled runs, which can have a note's fields too: a piece the hole doesn't have leaves no gap; decimals?: 0…6 (default: the drawing's drafting profile's; inches show at least 3); cap_mm?: 0.5..100; wrap_mm?: 1..5000; align?: left (default), centre or right; leader_text?: beside (default) or on_line and rotation?: degrees, as drawing.note.add takes them; at_edge?: middle \
             (default: the leader aims at the hole's centre and stops on its rim) or picked (it ends at the edge's `point`); edges?: more edges of \
             the same feature, each with its own leader, 16 in all → what drawing.note.inspect answers for it. A note whose text is what \
             drawing.hole_callout answers for the hole, in the drawing's unit and language, and follows the model. A hole that is gone makes it \
             lost, keeping its last text and drawing no leader; it never moves to another hole. Refused for an edge no Hole feature made, or a \
             hole that can't be read now. One undo step; edit it with drawing.note.edit (`callout`), delete it as a note.",
        ),
    CommandSpec::new(CHAMFER, "Add Chamfer Note", crate::checked!("drawing.chamfer_note.add", add_chamfer))
        .begins_edit()
        .icon("new")
        .in_drawing()
        .doc_only()
        .contract(&CHAMFER_CONTRACT)
        .output(output_schema_for::<NoteResult>)
        .params(
            "as drawing.hole_callout.add, for a chamfer: edge is an edge of the face a Chamfer feature cut, the leader ends on its middle, and \
             its text starts as {without_quantity}, where {callout} writes how many edges the feature cuts too (its pieces: {quantity}, {size}) → what drawing.note.inspect answers for it. Its \
             text is what drawing.chamfer_note answers (`2 × 45°`) and follows the model. One undo step; edit it with drawing.note.edit (`callout`).",
        ),
];

fn add_hole(s: &mut Session, p: &Value) -> Result<Value> {
    add(s, p, HOLE, CalloutKind::Hole)
}

fn add_chamfer(s: &mut Session, p: &Value) -> Result<Value> {
    add(s, p, CHAMFER, CalloutKind::Chamfer)
}

fn add(s: &mut Session, p: &Value, cmd: &str, kind: CalloutKind) -> Result<Value> {
    let request: AddParams = crate::schema::read(cmd, p)?;
    // Counted before anything is looked up.
    if let Some(why) = leaders_refused(true, request.edges.len(), 1 + request.edges.len()) {
        return Err(bad(cmd, why));
    }
    let record = s.drawing(cmd)?.clone();
    let view = request.view.resolve(s, cmd)?;
    record.view(view).ok_or_else(|| bad(cmd, format!("the drawing has no view {}", ids::encode(view))))?;
    let edge = model_edge(s, &request.edge, cmd)?;
    let along = leader_along(s, &edge, &request.edge.pick, request.at_edge, cmd)?;
    let of = Source::of_edge(&s.doc, kind, &edge).map_err(|why| bad(cmd, why.to_string()))?;
    let mut callout = Callout::new(of);
    callout.text = request.text.map(|text| text.0);
    callout.decimals = request.decimals.map(|n| n.0);
    let branches = request.edges.iter().map(|one| model_edge(s, one, cmd).map(Branch::Edge)).collect::<Result<Vec<_>>>()?;
    check_leaders(s, &callout, &branches, cmd)?;
    let mut note = Note {
        id: 0,
        anchor: Anchor::Edge { view, edge, along },
        at: request.at,
        content: Content(Vec::new()).into(),
        cap_mm: request.cap_mm,
        wrap_mm: request.wrap_mm,
        align: Some(request.align.unwrap_or(HAlign::Left)),
        leader_text: request.leader_text,
        rotation: request.rotation.map_or(0.0, kept_turn),
        branches,
        hardware: None,
        callout: Some(callout),
        format: false,
        line_breaks: LineBreaks::default(),
    };
    note.set_line_breaks();
    check_drawn(s, &record, view, note.references(), cmd)?;
    note.id = record.allocate_id(&mut s.ids).map_err(|e| bad(cmd, e.to_string()))?;
    let note = with_text(s, &record, note, true, cmd)?;
    let id = note.id;
    s.edit_drawing(cmd, |d| {
        d.notes.add([Arc::new(note)]);
        Ok(())
    })?;
    answer(s, cmd, id)
}

fn model_edge(s: &Session, edge: &EdgeParam, cmd: &str) -> Result<ModelEdge> {
    s.doc.edge_reference(&s.model, &edge.pick, &edge.path).map_err(|why| bad(cmd, why.to_string()))
}

/// Refuses `leaders` of `callout` that don't point at the feature it reads: its text would be said of
/// something else.
pub(super) fn check_leaders(s: &Session, callout: &Callout, leaders: &[Branch], cmd: &str) -> Result<()> {
    for leader in leaders {
        let Some((edge, _)) = leader.edge() else {
            return Err(bad(cmd, "a callout's other leaders end on edges of the same feature"));
        };
        let of = Source::of_edge(&s.doc, callout.of.kind(), edge).map_err(|why| bad(cmd, why.to_string()))?;
        if of.feature() != callout.of.feature() {
            return Err(bad(cmd, "a callout's other leaders end on the same feature: place another callout for this one"));
        }
    }
    Ok(())
}

/// Callout `note` of `record`, with the text the model gives it now for its last. When `must_find`, refused
/// where what it reads isn't found; always where a number is too small to show or its text can't be one.
fn with_text(s: &Session, record: &Drawing, mut note: Note, must_find: bool, cmd: &str) -> Result<Note> {
    note.callout.as_ref().map_or(Ok(()), Callout::validate).map_err(|why| bad(cmd, why.to_string()))?;
    let mut probe = record.clone();
    let at = probe.notes.index_of(note.id);
    match at.and_then(|at| probe.notes.get_mut(at)) {
        Some(kept) => *kept = Arc::new(note.clone()),
        None => probe.notes.add([Arc::new(note.clone())]),
    }
    let view = note.anchor.view().unwrap_or_default();
    let read = crate::drawing_view::ViewSessions::new(s)
        .read_on(&probe, &[(note.id, view)], Document::resolve_notes)
        .map_err(|e| bad(cmd, e.to_string()))?;
    let r = read.into_iter().next().ok_or_else(|| bad(cmd, "the callout wasn't read"))?;
    let state = s.model.state();
    let said = crate::drawing_callout::says(s, record, &note, &r, &mut Tree::new(&s.doc, &state));
    match said {
        Some(said) => {
            note.content = RichContent::from(&said.map_err(|why| bad(cmd, why))?);
            note.content.joined().validate().map_err(|e| bad(cmd, format!("its text: {}", e.0)))?;
        }
        None if must_find => return Err(bad(cmd, not_found(&r))),
        None => {}
    }
    Ok(note)
}

/// Why a callout read as `r` has nothing to say.
fn not_found(r: &Resolved) -> String {
    match &r.callout {
        Some(Reading::Suppressed) => "its feature is suppressed".to_string(),
        Some(Reading::Failed(why)) => why.clone(),
        // Its own reason names the feature by a number that no window shows.
        Some(Reading::Lost(_)) => "the hole or chamfer it reads is gone".to_string(),
        Some(Reading::Found(_)) | None => "it can't be read".to_string(),
    }
}

/// Callout `id` of the open drawing after `set`, for `cmd`. Moved to another feature it loses its other leaders,
/// which point at the one before. Refused for a note that is no callout, and for a changed text whose hole or chamfer
/// isn't found: the sheet keeps the last text it read, so the change wouldn't show.
pub(super) fn edited(s: &Session, id: u64, set: CalloutSet, cmd: &str) -> Result<Note> {
    let record = s.drawing(cmd)?;
    let note = record.notes.by_id(id).ok_or_else(|| bad(cmd, format!("the drawing has no note {}", ids::encode(id))))?;
    let mut note = Note::clone(note);
    let (Some(callout), Anchor::Edge { view, edge, along }) = (note.callout.as_mut(), &mut note.anchor) else {
        return Err(bad(cmd, "`callout` changes a callout of a hole or a chamfer: this note is none"));
    };
    let mut must_find = set.edge.is_some();
    match (&set.edge, set.at_edge) {
        (Some(one), at_edge) => {
            let new = model_edge(s, one, cmd)?;
            *along = leader_along(s, &new, &one.pick, at_edge.unwrap_or_default(), cmd)?;
            let of = Source::of_edge(&s.doc, callout.of.kind(), &new).map_err(|why| bad(cmd, why.to_string()))?;
            check_drawn(s, record, *view, std::iter::once(solidcraft_doc::drawing::dimension::Reference::Edge(&new)), cmd)?;
            if of.feature() != callout.of.feature() {
                note.branches.clear();
            }
            (callout.of, *edge) = (of, new);
        }
        (None, Some(AtEdge::Middle)) => {
            *along = None;
            for branch in &mut note.branches {
                if let Branch::EdgeAt { edge, .. } = branch {
                    *branch = Branch::Edge(edge.clone());
                }
            }
        }
        (None, Some(AtEdge::Picked)) => return Err(bad(cmd, "`at_edge: picked` needs `edge`, picked by a point")),
        (None, None) => {}
    }
    if let Some(text) = set.text {
        let text = text.map(|text| text.0);
        must_find |= text != callout.text;
        callout.text = text;
    }
    if let Some(decimals) = set.decimals {
        callout.decimals = decimals.map(|n| n.0);
    }
    with_text(s, record, note, must_find, cmd)
}

/// What a reply says of callout `note` of `d`, read as `r`; none for any other note.
pub(super) fn result(s: &Session, d: &Drawing, note: &Note, r: &Resolved) -> Option<CalloutResult> {
    let callout = note.callout.as_ref()?;
    let pieces =
        crate::drawing_callout::pieces(s, d, note, r).into_iter().map(|(piece, text)| CalloutPiece { key: piece.key().to_owned(), text }).collect();
    let count = match &r.callout {
        Some(Reading::Found(Measured::Hole(hole, _))) => Some(hole.count),
        Some(Reading::Found(Measured::Chamfer(chamfer))) => Some(chamfer.count),
        Some(Reading::Suppressed | Reading::Failed(_) | Reading::Lost(_)) | None => None,
    };
    let kind = match callout.of.kind() {
        CalloutKind::Hole => "hole",
        CalloutKind::Chamfer => "chamfer",
    };
    Some(CalloutResult { kind: kind.to_string(), feature: callout.of.feature(), count, follows_model: callout.follows_model(), pieces })
}

/// What to know about callout `note` of `d`, read as `r`: copies of its hole that read otherwise, and a typed text that
/// leaves the model's out, all of it or a part.
pub(super) fn warnings(s: &Session, d: &Drawing, note: &Note, r: &Resolved) -> Vec<String> {
    let Some(callout) = &note.callout else { return Vec::new() };
    let mut out = Vec::new();
    if let Some(Reading::Found(Measured::Hole(hole, _))) = &r.callout
        && hole.unlike > 0
    {
        out.push(format!("{}{READ_OTHERWISE}", hole.unlike));
    }
    if !callout.follows_model() {
        out.push(format!("{TYPED_OVER}: put {} where the model's text goes", solidcraft_doc::drawing::callout::CALLOUT_TOKEN));
    }
    out.extend(crate::drawing_callout::left_out(s, d, note, r));
    out
}

#[cfg(test)]
#[path = "drawing_callout_tests.rs"]
mod tests;
