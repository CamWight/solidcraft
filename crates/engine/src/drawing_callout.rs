//! What a callout of a hole or a chamfer (#36468, [`solidcraft_doc::drawing::callout`]) says on its sheet
//! now, for the sheet, for `drawing.note.inspect` and for the commands that place and edit one: in the
//! drawing's unit and language with its drafting profile's decimals ([`style`]), read with its note on the
//! model of its view.

use std::sync::Arc;

use cad_values::{Vec2, Vec3};
use serde_json::Value;
use solidcraft_doc::bom::Tree;
use solidcraft_doc::drawing::Drawing;
use solidcraft_doc::drawing::callout::{self, Callout, CalloutKind, Piece, Reading};
use solidcraft_doc::drawing::dimension::EdgePick;
use solidcraft_doc::drawing::hole_callout::{MAX_DECIMALS, TextStyle};
use solidcraft_doc::drawing::note::{Note, Resolved};
use solidcraft_doc::{Document, ids};
use solidcraft_geom::paper::Scene;
use solidcraft_sketch::Rich;

use crate::drawing_view::{ViewOnSheet, ViewSessions, view_on_sheet};
use crate::params::bad;
use crate::{Result, Session};

/// The warning of a callout when other holes of its feature, or copies of them, read otherwise, after how many
/// there are.
pub const READ_OTHERWISE: &str = " not counted: different from this hole, so use a separate callout";
/// The start of the warning of a callout whose typed text leaves the model's out.
pub const TYPED_OVER: &str = "its text doesn't follow the model";
/// The end of the warning of a callout whose typed text leaves out something its hole or chamfer has, after what it is.
pub const LEFT_OUT: &str = " that its text doesn't show";

/// How a callout on `d` is written: in the drawing's unit, length format and language and, without decimals of its own, with its drafting
/// profile's. A hardware callout keeps 2, which drawings already have.
pub(crate) fn style(s: &Session, d: &Drawing) -> TextStyle {
    let decimals = d.drafting_profile().length_decimals.min(MAX_DECIMALS);
    TextStyle { decimals, format: d.length_format, ..crate::drawing_hardware_callout::style(s, d) }
}

/// What callout `note` of `d` says, its note read as `r`: none for any other note and for one whose hole
/// or chamfer isn't found, which keeps its last text ([`last`]); or why what is found can't be written. The fields of
/// its sheet are read as a note's are, in `tree`, the tree of `s`'s design.
pub(crate) fn says(s: &Session, d: &Drawing, note: &Note, r: &Resolved, tree: &mut Tree<'_>) -> Option<std::result::Result<Rich<String>, String>> {
    let (Some(callout), Some(Reading::Found(measured))) = (&note.callout, &r.callout) else { return None };
    let fields = callout.sheet_fields();
    let read = match d.sheet_of(&note.anchor) {
        Some(at) if !fields.is_empty() => crate::title_block_text::read(s, tree, d, at, fields.iter()),
        _ => Vec::new(),
    };
    Some(callout.text(measured, style(s, d), read, note.leader_text).map_err(|why| why.to_string()))
}

/// What each piece of callout `note` of `d`, read as `r`, says ([`Callout::pieces`]); none for one that isn't found, and
/// where a number is too small to show, which its text's own refusal says.
pub(crate) fn pieces(s: &Session, d: &Drawing, note: &Note, r: &Resolved) -> Vec<(Piece, String)> {
    let (Some(callout), Some(Reading::Found(measured))) = (&note.callout, &r.callout) else { return Vec::new() };
    Callout::pieces(callout, measured, style(s, d)).unwrap_or_default()
}

/// A warning for each thing the hole or chamfer of callout `note` of `d`, read as `r`, has that its typed text leaves out
/// ([`callout::left_out`]): what its reply and Check Drawing say.
pub(crate) fn left_out(s: &Session, d: &Drawing, note: &Note, r: &Resolved) -> Vec<String> {
    let Some((callout, text)) = note.callout.as_ref().and_then(|callout| Some((callout, callout.text.as_ref()?))) else { return Vec::new() };
    let pieces = pieces(s, d, note, r);
    let says = |piece: Piece| pieces.iter().find(|(one, _)| *one == piece).map(|(_, says)| says.as_str());
    let kind = callout.of.kind();
    let named = |piece: Piece| match (kind, piece) {
        (CalloutKind::Chamfer, _) => "chamfer has a size",
        (CalloutKind::Hole, Piece::Depth) => "hole has a depth",
        (CalloutKind::Hole, Piece::Top) if says(piece).is_some_and(|top| top.starts_with('⌵')) => "hole has a countersink",
        (CalloutKind::Hole, Piece::Top) => "hole has a counterbore",
        (CalloutKind::Hole, _) if says(Piece::DrillDiameter).is_some() => "hole has a thread",
        (CalloutKind::Hole, _) => "hole has a diameter",
    };
    callout::left_out(text, &pieces).into_iter().map(|piece| format!("the {}{LEFT_OUT}", named(piece))).collect()
}

/// What each piece of callout `id` of the open drawing would say with `decimals` of its own (none: the drawing's), as
/// [`Draft::pieces`] of one about to be placed: what a window that edits it shows before anything is saved. Empty for a
/// callout whose hole or chamfer isn't found.
pub fn placed_pieces(s: &Session, id: u64, decimals: Option<u8>) -> Result<Vec<(Piece, String)>> {
    const CMD: &str = "drawing.note.inspect";
    let d = s.drawing(CMD)?;
    let mut note = d.notes.by_id(id).cloned().ok_or_else(|| bad(CMD, format!("the drawing has no note {}", ids::encode(id))))?;
    let view = note.anchor.view().ok_or_else(|| bad(CMD, "the callout is on no view"))?;
    let read = ViewSessions::new(s).read_on(d, &[(id, view)], Document::resolve_notes);
    let resolved = read.map_err(|e| bad(CMD, e.to_string()))?.into_iter().next().ok_or_else(|| bad(CMD, "the callout wasn't read"))?;
    if let Some(callout) = &mut note.callout {
        callout.decimals = decimals;
    }
    Ok(pieces(s, d, &note, &resolved))
}

/// The text callout `note` of `d` last had this session; none for any other note, or for one not read
/// yet, whose own content is the text its file kept.
pub(crate) fn last<'a>(s: &'a Session, d: &Drawing, note: &Note) -> Option<&'a Rich<String>> {
    note.callout.as_ref()?;
    s.dimension_values.text(d.id, note.id)
}

/// A callout about to be placed, read once: what the Hole Callout and Chamfer Note tools show while it
/// follows the pointer. Only its text and its leaders are laid out again for each place.
pub struct Draft {
    drawing: Arc<Drawing>,
    note: Note,
    resolved: Resolved,
    text: Rich<String>,
    pieces: Vec<(Piece, String)>,
    warnings: Vec<String>,
    view: u64,
    on: ViewOnSheet,
}

impl Draft {
    /// The callout `params` (as `kind`'s [`add_command`] takes them) would add. Refused as the add refuses it,
    /// or in the sheet's words when its view isn't drawn. Added on a copy of the session, so nothing is added
    /// and no undo step made.
    pub fn new(s: &Session, kind: CalloutKind, params: &Value) -> Result<Draft> {
        let cmd = add_command(kind);
        let mut copy = s.scratch();
        let reply = copy.execute(cmd, params)?;
        let id = reply["note"].as_str().and_then(ids::decode).ok_or_else(|| bad(cmd, "the callout wasn't added"))?;
        let drawing = copy.drawing(cmd)?.clone();
        let note = drawing.notes.by_id(id).cloned().ok_or_else(|| bad(cmd, "the callout wasn't added"))?;
        let view = note.anchor.view().ok_or_else(|| bad(cmd, "the callout is on no view"))?;
        let read = ViewSessions::new(&copy).read_on(&drawing, &[(id, view)], Document::resolve_notes);
        let resolved = read.map_err(|e| bad(cmd, e.to_string()))?.into_iter().next().ok_or_else(|| bad(cmd, "the callout wasn't read"))?;
        let state = copy.model.state();
        let said = says(&copy, &drawing, &note, &resolved, &mut Tree::new(&copy.doc, &state));
        let text = said.ok_or_else(|| bad(cmd, "the callout wasn't read"))?.map_err(|why| bad(cmd, why))?;
        let pieces = pieces(&copy, &drawing, &note, &resolved);
        let on = view_on_sheet(&copy, &drawing, view, true, cmd).map_err(|why| bad(cmd, why))?;
        let warnings = reply["warnings"].as_array().into_iter().flatten().filter_map(|why| why.as_str().map(str::to_owned)).collect();
        Ok(Draft { drawing, note, resolved, text, pieces, warnings, view, on })
    }

    /// What it says.
    pub fn text(&self) -> &Rich<String> {
        &self.text
    }

    /// What each piece of its hole or chamfer says ([`Callout::pieces`]).
    pub fn pieces(&self) -> &[(Piece, String)] {
        &self.pieces
    }

    /// What to know of it that is no refusal, as the add would answer: a typed text that doesn't follow the
    /// model, holes made with it that read otherwise.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// It alone on its sheet, its text at `at` on paper in millimetres from its view's centre, drawn exactly as
    /// the sheet will draw it once placed there. `s` is the session it was read from.
    pub fn scene(&mut self, s: &Session, at: [f64; 2]) -> std::result::Result<Scene, String> {
        self.note.at = at;
        crate::cmd::note_laid_out(s, &self.drawing, &self.note, &self.resolved, &self.text, self.view, &self.on).map(|(_, scene)| scene)
    }
}

/// The place in the model on edge `edge` of body `body` (placed through the occurrences `path`) that view
/// `view` of the open drawing draws nearest `at_mm`, a point of its sheet: what `at_edge: picked` takes for a
/// leader let go of there. None when the edge isn't found as one edge or the view isn't drawn.
pub fn place_on_edge(s: &Session, view: u64, body: &str, edge: usize, path: &[u64], at_mm: Vec2) -> Option<Vec3> {
    const CMD: &str = "drawing.note.edit";
    let d = s.drawing(CMD).ok()?;
    let on = view_on_sheet(s, d, view, true, CMD).ok()?;
    let edge = s.doc.edge_reference(&s.model, &EdgePick::Index { body: body.to_owned(), index: edge }, path).ok()?;
    let at = at_mm - on.centre;
    // Along the edge as its view draws it, its parts moved out or driven; then the place there in the design.
    let along = ViewSessions::new(s)
        .read_on(d, &[(0, view)], |doc, model, _, _| Ok(vec![doc.along_edge_seen(model, &edge, |p| on.frame.to_paper(p), at)]))
        .ok()?
        .into_iter()
        .next()??;
    s.doc.edge_along(&s.model, &edge, Some(along)).1
}

/// The command that adds a callout of kind `kind`.
pub fn add_command(kind: CalloutKind) -> &'static str {
    match kind {
        CalloutKind::Hole => "drawing.hole_callout.add",
        CalloutKind::Chamfer => "drawing.chamfer_note.add",
    }
}
