//! What a callout of a hole or a chamfer (#36468, [`solidcraft_doc::drawing::callout`]) says on its sheet
//! now, for the sheet, for `drawing.note.inspect` and for the commands that place and edit one: in the
//! drawing's unit and language ([`crate::drawing_hardware_callout::style`]), read with its note on the
//! model of its view.

use std::sync::Arc;

use cad_geom::polyline::nearest_polyline;
use cad_values::{Vec2, Vec3};
use serde_json::Value;
use solidcraft_doc::drawing::Drawing;
use solidcraft_doc::drawing::callout::{CalloutKind, Reading, Source};
use solidcraft_doc::drawing::dimension::{EdgePick, ModelEdge};
use solidcraft_doc::drawing::note::{Anchor, Branch, Note, Resolved};
use solidcraft_doc::{Document, ids};
use solidcraft_geom::paper::Scene;

use crate::drawing_view::{ViewOnSheet, ViewSessions, view_on_sheet};
use crate::params::bad;
use crate::{Result, Session};

/// The warning of a callout when other holes of its feature, or copies of them, read otherwise, after how many
/// there are.
pub const READ_OTHERWISE: &str = " not counted: different from this hole, so use a separate callout";
/// The start of the warning of a callout whose typed text leaves the model's out.
pub const TYPED_OVER: &str = "its text doesn't follow the model";

/// What callout `note` of `d` says, its note read as `r`: none for any other note and for one whose hole
/// or chamfer isn't found, which keeps its last text ([`last`]); or why what is found can't be written.
pub(crate) fn says(s: &Session, d: &Drawing, note: &Note, r: &Resolved) -> Option<std::result::Result<String, String>> {
    let (Some(callout), Some(Reading::Found(measured))) = (&note.callout, &r.callout) else { return None };
    Some(callout.text(measured, crate::drawing_hardware_callout::style(s, d)).map_err(|why| why.to_string()))
}

/// The text callout `note` of `d` last had this session; none for any other note, or for one not read
/// yet, whose own content is the text its file kept.
pub(crate) fn last<'a>(s: &'a Session, d: &Drawing, note: &Note) -> Option<&'a str> {
    note.callout.as_ref()?;
    s.dimension_values.text(d.id, note.id)
}

/// The edges leaders of `note` end on that were given no place of their own along them, its anchor's first.
fn unplaced(note: &mut Note) -> impl Iterator<Item = &mut ModelEdge> {
    let anchor = match &mut note.anchor {
        Anchor::Edge { edge, along: None, .. } => Some(edge),
        _ => None,
    };
    anchor.into_iter().chain(note.branches.iter_mut().filter_map(|branch| if let Branch::Edge(edge) = branch { Some(edge) } else { None }))
}

/// Where the leaders of a chamfer's note that were given no place of their own ([`unplaced`], in its order)
/// can end: the edges of each one's chamfer, and the line its view draws each as, from the view's centre.
/// Empty for any other note.
struct Ends(Vec<(Vec<ModelEdge>, Vec<Vec<Vec2>>)>);

impl Ends {
    fn read(s: &Session, d: &Drawing, note: &Note, view: u64, on: &ViewOnSheet) -> Ends {
        let Some(Source::Chamfer(chamfer)) = note.callout.as_ref().map(|callout| &callout.of) else { return Ends(Vec::new()) };
        let mut sessions = ViewSessions::new(s);
        let mut edges_of = |edge: &ModelEdge| {
            let found = sessions.read_on(d, &[(0, view)], |doc, model, _, _| Ok(vec![doc.chamfer_edges(model, edge, chamfer.feature)]));
            let edges = found.ok().and_then(|mut found| found.pop()).unwrap_or_default();
            edges.into_iter().map(|(edge, line)| (edge, line.iter().map(|p| on.frame.to_paper(*p)).collect())).unzip()
        };
        Ends(unplaced(&mut note.clone()).map(|edge| edges_of(&*edge)).collect())
    }

    /// Puts each of those leaders of `note` on the edge of its chamfer nearest the note's text, so it never runs
    /// across the chamfer; one already the end of another leader is left to it. Whether any went to another edge.
    fn nearest(&self, note: &mut Note) -> bool {
        let at = Vec2::new(note.at[0], note.at[1]);
        let mut ends: Vec<ModelEdge> = unplaced(note).map(|edge| ModelEdge::clone(edge)).collect();
        let mut moved = false;
        for (i, (edge, (edges, lines))) in unplaced(note).zip(&self.0).enumerate() {
            let Some(nearest) = nearest_polyline(lines, at).and_then(|i| edges.get(i)).filter(|nearest| !ends.contains(nearest)) else {
                continue;
            };
            edge.clone_from(nearest);
            if let Some(end) = ends.get_mut(i) {
                end.clone_from(nearest);
            }
            moved = true;
        }
        moved
    }
}

/// Puts the leaders of a chamfer's note `note` of `d`, just placed or moved, on the edges of its chamfer nearest
/// its text ([`Ends::nearest`]). Any other note, a leader given a place of its own, and a note on a view that isn't
/// drawn are left as they are.
pub(crate) fn lead_to_nearest(s: &Session, d: &Drawing, note: &mut Note) {
    let chamfer = note.callout.as_ref().is_some_and(|callout| callout.of.kind() == CalloutKind::Chamfer);
    let Some(view) = note.anchor.view().filter(|_| chamfer) else { return };
    if let Ok(on) = view_on_sheet(s, d, view, true, add_command(CalloutKind::Chamfer)) {
        Ends::read(s, d, note, view, &on).nearest(note);
    }
}

/// A callout about to be placed, read once: what the Hole Callout and Chamfer Note tools show while it
/// follows the pointer. Only its text and its leaders are laid out again for each place.
pub struct Draft {
    drawing: Arc<Drawing>,
    note: Note,
    resolved: Resolved,
    text: String,
    warnings: Vec<String>,
    view: u64,
    on: ViewOnSheet,
    ends: Ends,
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
        let resolved = read_note(&copy, &drawing, id, view).map_err(|why| bad(cmd, why))?;
        let text = says(&copy, &drawing, &note, &resolved).ok_or_else(|| bad(cmd, "the callout wasn't read"))?.map_err(|why| bad(cmd, why))?;
        let on = view_on_sheet(&copy, &drawing, view, true, cmd).map_err(|why| bad(cmd, why))?;
        let warnings = reply["warnings"].as_array().into_iter().flatten().filter_map(|why| why.as_str().map(str::to_owned)).collect();
        let ends = Ends::read(&copy, &drawing, &note, view, &on);
        Ok(Draft { drawing, note, resolved, text, warnings, view, on, ends })
    }

    /// What it says.
    pub fn text(&self) -> &str {
        &self.text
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
        if self.ends.nearest(&mut self.note) {
            let drawing = Arc::make_mut(&mut self.drawing);
            if let Some(kept) = drawing.notes.index_of(self.note.id).and_then(|at| drawing.notes.get_mut(at)) {
                *kept = Arc::new(self.note.clone());
            }
            self.resolved = read_note(s, &self.drawing, self.note.id, self.view)?;
        }
        crate::cmd::note_laid_out(s, &self.drawing, &self.note, &self.resolved, &self.text, self.view, &self.on).map(|(_, scene)| scene)
    }
}

/// Note `id` of `d`, on view `view`, as the model has it now.
fn read_note(s: &Session, d: &Drawing, id: u64, view: u64) -> std::result::Result<Resolved, String> {
    let read = ViewSessions::new(s).read_on(d, &[(id, view)], Document::resolve_notes).map_err(|e| e.to_string())?;
    read.into_iter().next().ok_or_else(|| "the callout wasn't read".to_string())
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
