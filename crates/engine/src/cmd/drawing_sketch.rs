//! Sheet-owned sketch lifecycle on the embedded drawing receiver (W38a).
//! Geometry tools reuse cmd::sketch and cmd::sketch_store; there is no second sketcher.
//! A view's sketch may link to the model edges its view draws (#5425): they are read on the
//! session the view draws from ([`link_source`]) and follow each change in the command that made
//! it ([`follow_view_links`]), so every reader draws the curves the record holds.
//! The sketch of a section's cutting line (#36887) is one of them, on the view the section cuts
//! ([`solidcraft_doc::drawing::cut_sketch`]). It is opened by the section ([`open_cutting_line`]); its Finish
//! gives the section the line it draws, in one undo step with every edit since it was opened
//! ([`finish_cutting_line`]).
use super::{CommandSpec, sketch_store};
use crate::drawing_view::ViewSessions;
use crate::params::bad;
use crate::schema::{drawing_sketch as contract, output_schema_for};
use crate::{HistoryPlace, Result, Session, SheetSketchEdit, Snapshot};
use serde::de::DeserializeOwned;
use serde_json::Value;
use solidcraft_doc::Document;
use solidcraft_doc::drawing::cut_sketch;
use solidcraft_doc::drawing::cutting_line::CuttingLine;
use solidcraft_doc::drawing::dimension::Status;
use solidcraft_doc::drawing::view::{View, ViewKind};
use solidcraft_doc::drawing::{Drawing, Owner, SheetSketch, ViewLinkState, ViewLinks};
use solidcraft_doc::ids;
use solidcraft_sketch::Sketch;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("drawing.sketch.create", "Create Sheet Sketch", crate::checked!("drawing.sketch.create", create)).begins_edit()
        .in_drawing().enabled(in_drawing_workspace).doc_only().icon("sketch")
        .contract(&contract::CREATE).output(output_schema_for::<contract::Reading>)
        .params("owner: exact sheet or drawing-view id in the open drawing; name?: text; view?: open Sheet tile displaying the owner's sheet. Hosted calls default to the focused or most recent matching Sheet tile and return sketching_view; headless calls omit view and have no tile owner. Creates and enters one sketch: a sheet's in paper XY millimetres, a drawing view's in model millimetres in its plane; one drawing undo step. cutting_line?: true with a section view as owner opens the sketch of its cutting line instead, on the view it cuts, made from the line the first time: its plain lines are the cutting line, and dimensions, formulas and links to the view's edges hold it. sketch.finish gives the section the line they draw and cuts it again, as one undo step with every edit since; lines that make no cutting line are refused there and the sketch stays open; sketch.cancel leaves the section as it was."),
    CommandSpec::new("drawing.sketch.edit", "Edit Sheet Sketch", crate::checked!("drawing.sketch.edit", edit)).begins_edit()
        .in_drawing().enabled(in_drawing_workspace).doc_only().noundo().icon("sketch")
        .contract(&contract::EDIT).output(output_schema_for::<contract::Reading>)
        .params("sketch: exact encoded sketch id in the open drawing; view?: matching open Sheet tile (headless calls omit it). Returns sketching_view for hosted edits, distinct from the encoded drawing view in the reply's view field. Enters that sketch (a sheet's in paper XY millimetres, a drawing view's in model millimetres in its plane) without changing its data or the source design."),
    CommandSpec::new("drawing.sketch.inspect", "Inspect Sheet Sketch", crate::checked!("drawing.sketch.inspect", inspect))
        .in_drawing().doc_only().noundo().icon("inspect")
        .contract(&contract::INSPECT).output(output_schema_for::<contract::Reading>)
        .params("sketch?: exact encoded id, else the active sheet sketch. Reports resolved points in its owner's frame (paper millimetres for a sheet's sketch, model millimetres in the view's plane for a view's) and local entity ids without adopting the solution."),
    CommandSpec::new("drawing.sketch.rename", "Rename Sheet Sketch", crate::checked!("drawing.sketch.rename", rename))
        .in_drawing().doc_only().icon("rename")
        .contract(&contract::RENAME).output(output_schema_for::<contract::Reading>)
        .params("sketch: exact encoded sketch id in the open drawing; name: text (spaces round it are dropped; two sketches may share a name). One drawing undo step, none for the name it has. Refused for a sketch that is part of its sheet's format, and for the one being edited."),
];

/// A sheet sketch is started or entered only where the sketch tools work on it (#19860): not while
/// the model has the focus ([`Session::model_focus`], the Design and Render workspaces, #19179),
/// where the shared tools, Finish and Cancel work on the model's sketch and would say no sketch is
/// being edited.
fn in_drawing_workspace(s: &Session) -> std::result::Result<(), String> {
    if s.model_focus {
        return Err("a sheet sketch is edited in the Drawing workspace: switch to Drawing first".into());
    }
    Ok(())
}

/// The same refusal, asked before the session finishes an open edit for the command
/// ([`Session::execute`]): refused, `drawing.sketch.create` and `drawing.sketch.edit` leave the
/// model's open sketch as it was.
pub(crate) fn refuse_outside_drawing(s: &Session, spec: &CommandSpec) -> Result<()> {
    if matches!(spec.id, "drawing.sketch.create" | "drawing.sketch.edit") {
        in_drawing_workspace(s).map_err(|why| crate::EngineError::Disabled(spec.id.to_string(), why))?;
    }
    Ok(())
}

fn parsed<T: DeserializeOwned>(cmd: &str, p: &Value) -> Result<T> {
    T::deserialize(p).map_err(|e| bad(cmd, e.to_string()))
}
fn id(cmd: &str, text: &str) -> Result<u64> {
    ids::decode(text).ok_or_else(|| bad(cmd, "an exact encoded drawing object id is required"))
}
fn no_entry(s: &Session, cmd: &str) -> Result<()> {
    if s.active_sheet_sketch.is_some() {
        return Err(bad(cmd, "finish or cancel the sheet sketch before entering another"));
    }
    Ok(())
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drawing.sketch.create";
    let p: contract::Create = parsed(cmd, p)?;
    no_entry(s, cmd)?;
    let owner = s.drawing(cmd)?.clone();
    owner.validate().map_err(|e| bad(cmd, e.to_string()))?;
    // Ids are unique in a drawing, so the id says which kind of owner it is.
    let given = id(cmd, &p.owner)?;
    if p.cutting_line == Some(true) {
        return open_cutting_line(s, given, p.name, p.view, cmd);
    }
    let place = if owner.sheets.iter().any(|record| record.id == given) {
        Owner::Sheet(given)
    } else if owner.view(given).is_some() {
        Owner::View(given)
    } else {
        return Err(bad(cmd, "the open drawing has no such sheet or view"));
    };
    let sheet = match place {
        Owner::Sheet(sheet) => sheet,
        Owner::View(view) => owner.view(view).map(|record| record.sheet).ok_or_else(|| bad(cmd, "the drawing view's sheet no longer exists"))?,
    };
    let view = s.requested_sheet_view(owner.id, sheet, p.view, cmd)?;
    let name = p.name.unwrap_or_else(|| super::motion::free_name("Sheet sketch ", owner.sketches.iter().map(|sketch| sketch.name.as_str())));
    let since = s.undo.last().map(|step| step.id);
    let sketch = new_id(s, &owner, cmd)?;
    s.edit_drawing(cmd, |drawing| {
        drawing.sketches.push(Arc::new(SheetSketch { id: sketch, owner: place, name, sketch: Sketch::new(), format: false, cuts: None }));
        Ok(())
    })?;
    s.active_sheet_sketch =
        Some(Arc::new(SheetSketchEdit { drawing: owner.id, owner: place, view, sketch, original: None, begun: None, by_person: false, since }));
    s.clear_selection();
    reading(s, sketch, cmd)
}

/// An id for a new sketch of `drawing`. Any object id held by drawing undo/redo must not name it either.
fn new_id(s: &mut Session, drawing: &Drawing, cmd: &str) -> Result<u64> {
    let taken: std::collections::BTreeSet<u64> = std::iter::once(drawing)
        .chain(s.undo.iter().chain(&s.redo).filter_map(|step| step.doc.drawing(drawing.id).map(AsRef::as_ref)))
        .flat_map(|drawing| drawing.object_ids())
        .collect();
    s.ids.next(&taken).map_err(|e| bad(cmd, e.to_string()))
}

/// What the undo step of a finished cutting line's sketch is called.
const EDIT_LINE: &str = "Edit Section Line";

/// The name of the sketch of section view `section`'s cutting line: what a note about it says.
pub(super) fn cutting_line_name(d: &Drawing, section: u64) -> String {
    let letter = d.view(section).and_then(|view| view.label.as_ref()).map(|label| label.letter.clone());
    format!("Section line {}", letter.unwrap_or_else(|| ids::encode(section)))
}

/// Opens the sketch of section view `section`'s cutting line, on the view it cuts: the one it has, or a new
/// one of the line as it is, tied to nothing. The section keeps its line until the sketch is finished.
fn open_cutting_line(s: &mut Session, section: u64, name: Option<String>, tile: Option<u64>, cmd: &str) -> Result<Value> {
    let d = s.drawing(cmd)?.clone();
    let (parent, line) = d.cutting_line(section).ok_or_else(|| bad(cmd, "only a section view has a cutting line to edit"))?;
    if let Some(why) = crate::drawing_view::not_cut_yet_kind(line.kind()) {
        return Err(bad(cmd, why));
    }
    if let Some(record) = d.cut_sketch(section) {
        return edit(s, &serde_json::json!({"sketch": ids::encode(record.id), "view": tile}));
    }
    let sheet = d.view(parent).map(|view| view.sheet).ok_or_else(|| bad(cmd, "the view the section cuts no longer exists"))?;
    let view = s.requested_sheet_view(d.id, sheet, tile, cmd)?;
    let since = s.undo.last().map(|step| step.id);
    let id = new_id(s, &d, cmd)?;
    let sketch = cut_sketch::of_line(line).map_err(|e| bad(cmd, e.to_string()))?;
    let name = name.unwrap_or_else(|| cutting_line_name(&d, section));
    let owner = Owner::View(parent);
    s.edit_drawing(cmd, |drawing| {
        drawing.sketches.push(Arc::new(SheetSketch { id, owner, name, sketch, format: false, cuts: Some(section) }));
        Ok(())
    })?;
    s.active_sheet_sketch =
        Some(Arc::new(SheetSketchEdit { drawing: d.id, owner, view, sketch: id, original: None, begun: None, by_person: false, since }));
    s.clear_selection();
    reading(s, id, cmd)
}

/// Whether `sketch` draws `line`, the line its section keeps. It doesn't while it is being edited, nor once a
/// release that doesn't know the sketch has moved the line: the part then moves the line no more, until the
/// sketch is opened and finished.
fn in_step(sketch: &Sketch, line: &CuttingLine) -> bool {
    cut_sketch::line_from(sketch, line).is_ok_and(|drawn| cut_sketch::same(&drawn, line))
}

/// Finishes `entry` when it is the sketch of a section's cutting line, and says whether it is: the section
/// takes the line the sketch draws and is cut again, once. Every step of the drawing since the sketch was opened
/// becomes one, which takes back the line and the sketch together. A sketch opened on a line that had none,
/// and left as it was, goes again: that line stays where it is. An error for lines that make no cutting
/// line, in words to show, with the sketch still open.
pub(crate) fn finish_cutting_line(s: &mut Session, entry: &SheetSketchEdit) -> Result<bool> {
    const CMD: &str = "sketch.finish";
    let Some(d) = s.doc.drawing(entry.drawing).cloned() else { return Ok(false) };
    let Some(record) = d.sheet_sketch(entry.sketch) else { return Ok(false) };
    let Some((section, was)) = record.cuts.and_then(|section| Some((section, d.cutting_line(section)?.1))) else { return Ok(false) };
    let start = entry.since.and_then(|since| s.undo.iter().rposition(|step| step.id == since)).map_or(0, |at| at + 1);
    let steps: Vec<usize> = (start..s.undo.len()).filter(|at| s.undo.get(*at).is_some_and(|step| step.part == Some(d.id))).collect();
    if let ([made], None) = (steps.as_slice(), &entry.original) {
        let before = s.undo.get(*made).and_then(|step| step.doc.drawing(d.id)).cloned();
        let mut without = Drawing::clone(&d);
        without.sketches.retain(|record| record.id != entry.sketch);
        if let Some(before) = before.filter(|before| without == **before) {
            s.undo.remove(*made);
            s.redo.retain(|step| step.part != Some(d.id));
            s.doc_mut().put_drawing(before);
            return Ok(true);
        }
    }
    let drawn = d.solve_sheet_sketch(&s.doc, entry.sketch).map_err(|e| bad(CMD, e.to_string()))?.sketch;
    let line = cut_sketch::line_from(&drawn, was).map_err(|why| bad(CMD, why.to_string()))?;
    let changed = line != *was;
    let before = Snapshot { part: Some(d.id), active_sheet_sketch: None, ..Snapshot::of(s, EDIT_LINE) };
    if changed {
        // Another command can end the edit with another drawing open.
        let open = s.open_drawing.replace(d.id);
        let cut = super::drawing_view::recut(s, section, &line, CMD);
        s.open_drawing = open;
        cut?;
    }
    match steps.split_first() {
        Some((first, rest)) => {
            for at in rest.iter().rev() {
                s.undo.remove(*at);
            }
            if let Some(step) = s.undo.get_mut(*first) {
                step.label = EDIT_LINE.into();
                step.active_sheet_sketch = None;
            }
        }
        None if changed => {
            s.undo.push(before);
            s.trim_undo_history();
        }
        None => {}
    }
    if changed {
        s.redo.retain(|step| step.part != Some(d.id));
    }
    Ok(true)
}

/// Why a cutting line isn't moved: what its sketch holds doesn't let it.
const HELD: &str = "the cutting line is held by its sketch's dimensions and ties: double-click the line to change them";

/// Section view `section`'s cutting line was `was` and is moved in `d` by an edit of the view: its sketch, when
/// it has one, draws the line where it is now. Refused when what the sketch holds doesn't allow it. A line
/// with more or fewer points keeps the dimensions and ties that still fit, and the answer is how many went.
pub(super) fn line_moved(d: &mut Drawing, design: &Document, section: u64, was: &CuttingLine, cmd: &str) -> Result<usize> {
    let Some(record) = d.cut_sketch(section).filter(|record| in_step(&record.sketch, was)).cloned() else { return Ok(0) };
    let Some(to) = d.cutting_line(section).map(|(_, line)| line.clone()).filter(|to| to != was) else { return Ok(0) };
    // Solves `sketch` as the record's, and whether it still draws the line.
    let draws = |d: &mut Drawing, sketch: Sketch| {
        let solved = d.edit_sheet_sketch(design, record.id, |held| {
            *held = sketch;
            Ok(())
        });
        solved.is_ok_and(|(_, solved)| in_step(&solved.sketch, &to))
    };
    if let Some(moved) = cut_sketch::moved_onto(&record.sketch, was, &to) {
        return if draws(d, moved) { Ok(0) } else { Err(bad(cmd, HELD)) };
    }
    let (made, gone) = cut_sketch::rebuilt(&record.sketch, was, &to).map_err(|e| bad(cmd, e.to_string()))?;
    if draws(d, made) {
        return Ok(gone);
    }
    // What was left holds the line somewhere else: the line alone, tied to nothing.
    let bare = cut_sketch::of_line(&to).map_err(|e| bad(cmd, e.to_string()))?;
    let held = record.sketch.constraints.len().saturating_sub(was.points().len().saturating_sub(2));
    if draws(d, bare) { Ok(held) } else { Err(bad(cmd, HELD)) }
}

/// The note that `gone` dimensions and ties of section view `section`'s cutting line's sketch went with the
/// lines they were on, for the command's reply.
pub(super) fn ties_gone(d: &Drawing, section: u64, gone: usize) -> Option<ViewSketchNote> {
    let record = d.cut_sketch(section).filter(|_| gone > 0)?;
    let why = format!("{gone} of the sketch's dimensions and ties were on lines that are gone");
    Some(ViewSketchNote { count: Some(gone), ..ViewSketchNote::new(record, ViewSketchNoteKind::TiesRemoved, why) })
}

fn edit(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drawing.sketch.edit";
    let p: contract::Edit = parsed(cmd, p)?;
    let sketch = id(cmd, &p.sketch)?;
    let owner = s.drawing(cmd)?.clone();
    let original = owner.sheet_sketch(sketch).cloned().ok_or_else(|| bad(cmd, "the open drawing has no such sketch"))?;
    if original.format {
        return Err(bad(cmd, "this sketch is part of its sheet's format, so it can't be edited: apply another template to change it"));
    }
    let sheet = owner.sketch_sheet(&original).ok_or_else(|| bad(cmd, "the sketch's sheet no longer exists"))?;
    let requested = p
        .view
        .or_else(|| s.active_sheet_sketch.as_ref().filter(|entry| entry.drawing == owner.id && entry.sketch == sketch).and_then(|entry| entry.view));
    let view = s.requested_sheet_view(owner.id, sheet, requested, cmd)?;
    if let Some(entry) = &s.active_sheet_sketch {
        if entry.drawing == owner.id && entry.sketch == sketch && entry.view == view {
            return reading(s, sketch, cmd); // keep the original cancel boundary
        }
        return Err(bad(cmd, "finish or cancel the sheet sketch before entering another"));
    }
    // Solving first refuses a sketch that can't be edited, before the entry is made.
    s.doc.solve_sheet_sketch(owner.id, sketch)?;
    let begun = Some(HistoryPlace::of(s));
    let since = s.undo.last().map(|step| step.id);
    s.active_sheet_sketch = Some(Arc::new(SheetSketchEdit {
        drawing: owner.id,
        owner: original.owner,
        view,
        sketch,
        original: Some(original),
        begun,
        by_person: false,
        since,
    }));
    s.clear_selection();
    s.revision += 1;
    reading(s, sketch, cmd)
}

fn rename(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drawing.sketch.rename";
    let p: contract::Rename = parsed(cmd, p)?;
    let sketch = id(cmd, &p.sketch)?;
    // Cancel would put the record back as it was when it was entered, its name too.
    if s.active_sheet_sketch.as_ref().is_some_and(|entry| entry.sketch == sketch) {
        return Err(bad(cmd, "finish or cancel the sheet sketch before renaming it"));
    }
    s.edit_drawing(cmd, |drawing| {
        let slot = drawing.sketches.iter_mut().find(|record| record.id == sketch).ok_or_else(|| bad(cmd, "the open drawing has no such sketch"))?;
        if slot.format {
            return Err(bad(cmd, "this sketch is part of its sheet's format, so it can't be renamed: apply another template to change it"));
        }
        Arc::make_mut(slot).name = p.name.trim().to_string();
        Ok(())
    })?;
    reading(s, sketch, cmd)
}

fn inspect(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drawing.sketch.inspect";
    let p: contract::Inspect = parsed(cmd, p)?;
    let sketch = match p.sketch {
        Some(text) => id(cmd, &text)?,
        None => sketch_store::sheet_target(s, &Value::Null, cmd)?.sketch,
    };
    reading(s, sketch, cmd)
}

fn reading(s: &Session, sketch: u64, cmd: &str) -> Result<Value> {
    let owner = s.drawing(cmd)?;
    let solved = s.doc.solve_sheet_sketch(owner.id, sketch)?;
    let record = owner.sheet_sketch(sketch).ok_or_else(|| bad(cmd, "the open drawing has no such sketch"))?;
    let mut sessions = ViewSessions::kept(s);
    let states = link_states(s, &mut sessions, owner, record);
    sessions.keep();
    let reading = contract::Reading {
        drawing: ids::encode(owner.id),
        sheet: ids::encode(solved.sheet),
        view: record.owner.view().map(ids::encode),
        sketching_view: s
            .active_sheet_sketch
            .as_ref()
            .filter(|entry| entry.drawing == owner.id && entry.sketch == sketch)
            .and_then(|entry| entry.view),
        sketch: ids::encode(sketch),
        name: record.name.clone(),
        editing: s
            .active_sheet_sketch
            .as_ref()
            .is_some_and(|active| active.drawing == owner.id && active.owner == record.owner && active.sketch == sketch),
        solved: solved.report.keeps_orientation(),
        dof: solved.report.shown_dof(),
        points: solved
            .sketch
            .points
            .iter()
            .map(|point| contract::Point { id: point.id.clone(), at: [point.pos.x, point.pos.y], fixed: point.fixed })
            .collect(),
        curves: solved.sketch.curves.iter().map(|curve| curve.id.clone()).collect(),
        constraints: solved.sketch.constraints.iter().map(|constraint| constraint.id.clone()).collect(),
        links: states
            .into_iter()
            .map(|state| {
                let (status, why, candidates) = super::drawing_dimension::status_words(state.status);
                contract::LinkReading { link: state.link, status, why, candidates }
            })
            .collect(),
    };
    serde_json::to_value(reading).map_err(|e| bad(cmd, e.to_string()))
}

/// Why a sketch on `view` can't link to the model's edges, if it can't: its kind draws none
/// ([`crate::drawing_view::no_model_edges`]), or it is a section view, whose cut edges aren't
/// read yet.
fn no_links(view: &View) -> Option<&'static str> {
    let section = matches!(view.kind, ViewKind::Section { .. }).then_some("not supported yet: a link to a section view's edges");
    crate::drawing_view::no_model_edges(view).or(section)
}

/// The session view `view` of `d` draws from ([`ViewSessions::of`]): where its sketch's links read
/// their edges, so each follows its edge where the view draws it (an exploded, posed or configuration
/// view on its own copy, as its dimensions do). Or why they can't be read there: [`no_links`], a view
/// that doesn't resolve, a source that isn't this design ([`Session::drawn`]), or a copy that can't be
/// made.
pub(super) fn link_source<'a>(s: &Session, sessions: &'a mut ViewSessions<'_>, d: &Drawing, view: u64) -> std::result::Result<&'a Session, String> {
    let record = d.view(view).ok_or_else(|| format!("the drawing has no view {}", ids::encode(view)))?;
    if let Some(why) = no_links(record) {
        return Err(why.into());
    }
    let resolved = d.resolve_view(view).map_err(|e| e.to_string())?;
    s.drawn(d, resolved.source).map_err(|why| why.to_string())?;
    sessions.of(&resolved).map_err(|why| why.to_string())
}

/// Each link of `record`, a sketch of `d`, as the model has its edge now ([`link_source`]); none for a
/// sheet's sketch. A link found where the sketch can't be solved says so: the sketch stays as it last
/// solved ([`follow_view_links`]). Read only: nothing is kept.
pub(super) fn link_states(s: &Session, sessions: &mut ViewSessions<'_>, d: &Drawing, record: &SheetSketch) -> Vec<ViewLinkState> {
    let Some(view) = record.owner.view().filter(|_| !record.sketch.links.is_empty()) else { return Vec::new() };
    let mut sketch = record.sketch.clone();
    let read = link_source(s, sessions, d, view).and_then(|from| {
        let mut states = from.doc.refresh_view_links(&from.model, d, view, &mut sketch).map_err(|e| e.to_string())?;
        // Links the sketch followed are where it has them, so only one that didn't solve costs a solve.
        if sketch != record.sketch
            && let Err(why) = d.solve_followed_sketch(&from.doc, record.id, sketch)
        {
            for state in states.iter_mut().filter(|state| state.status == Status::Ok) {
                state.status = Status::Unmeasurable(format!("the sketch can't be solved where its edge is now: {why}"));
            }
        }
        Ok(states)
    });
    read.unwrap_or_else(|why| {
        let state =
            |link: &solidcraft_sketch::Link| ViewLinkState { link: link.id.clone(), status: Status::Unmeasurable(why.clone()), warning: None };
        record.sketch.links.iter().map(state).collect()
    })
}

/// What following the model took from the user's own work in one view sketch ([`follow_view_links`]).
/// The kind is for a window to say in its own language; `why` is the detail, in English.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct ViewSketchNote {
    sketch: String,
    kind: ViewSketchNoteKind,
    why: String,
    /// How many dimensions and ties went, for [`ViewSketchNoteKind::TiesRemoved`].
    #[serde(skip_serializing_if = "Option::is_none")]
    count: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum ViewSketchNoteKind {
    /// An edge changed shape, and constraints were on geometry it no longer has.
    ConstraintsRemoved,
    /// The sketch can't be solved where its edges are now: it stays as it last solved.
    NotSolved,
    /// A cutting line's sketch was made again round a step, and dimensions and ties were on lines it no
    /// longer has.
    TiesRemoved,
}

impl ViewSketchNote {
    fn new(record: &SheetSketch, kind: ViewSketchNoteKind, why: String) -> ViewSketchNote {
        ViewSketchNote { sketch: record.name.clone(), kind, why, count: None }
    }
}

/// The drawings of `s` whose view sketches' links follow a change from `before`: each link moved to its
/// edge where its view draws it now ([`link_source`]) and its sketch solved again from where it was, or
/// marked lost and kept where it was when its edge can't be read. A model change (`model`) reaches every
/// drawing's view sketches; otherwise only those whose record or view changed. Nothing is read for a
/// sketch with no links. The caller puts the drawings into the design in the same step: a change is
/// never a step of its own (`Session::refresh_sheet_fill_sources` does the same for fills). With them,
/// what following took from the user's own work ([`ViewSketchNote`]).
///
/// The sketch of a section's cutting line follows its formulas too, and the section takes the line it draws in
/// that step, unless the sketch is being edited. A line the sketch doesn't draw stays where it is.
pub(crate) fn follow_view_links(s: &Session, before: &Document, model: bool) -> (Vec<Arc<Drawing>>, Vec<ViewSketchNote>) {
    let (mut changed, mut notes) = (Vec::new(), Vec::new());
    let mut sessions = ViewSessions::kept(s);
    // Views that draw the design itself are read with one table of its edges' names, however many there are.
    let mut own: Option<ViewLinks<'_>> = None;
    for d in &s.doc.drawings {
        // Without a model change, a drawing as it was, and a sketch whose record and view are, read the same.
        let old = before.drawing(d.id).filter(|_| !model);
        if old.is_some_and(|old| Arc::ptr_eq(old, d)) {
            continue;
        }
        let mut next: Option<Drawing> = None;
        for record in &d.sketches {
            let cut = record.cuts.and_then(|section| Some((section, d.cutting_line(section)?.1.clone())));
            let follows = if cut.is_some() { cut_sketch::follows(&record.sketch) } else { !record.sketch.links.is_empty() };
            let Some(view) = record.owner.view().filter(|_| follows) else { continue };
            let as_it_was = |old: &Arc<Drawing>| {
                old.sheet_sketch(record.id).is_some_and(|was| Arc::ptr_eq(was, record)) && old.resolve_view(view).ok() == d.resolve_view(view).ok()
            };
            if old.is_some_and(as_it_was) {
                continue;
            }
            let mut moved = record.sketch.clone();
            // Formulas alone need no edges, so no view that draws them.
            let source = match link_source(s, &mut sessions, d, view) {
                Err(_) if record.sketch.links.is_empty() => Ok(s),
                source => source,
            };
            match source {
                Ok(from) => {
                    #[cfg(test)]
                    s.drawing_scenes.links_followed.fetch_add(moved.links.len() as u64, std::sync::atomic::Ordering::Relaxed);
                    let read = if std::ptr::eq(from, s) {
                        own.get_or_insert_with(|| ViewLinks::new(&s.doc, &s.model)).refresh(d, view, &mut moved)
                    } else {
                        from.doc.refresh_view_links(&from.model, d, view, &mut moved)
                    };
                    let Ok(states) = read else { continue };
                    // Only links that moved or were lost cost a solve, and a cutting line's formulas.
                    if moved == record.sketch && !(cut.is_some() && cut_sketch::has_formulas(&moved)) {
                        continue;
                    }
                    let target = next.get_or_insert_with(|| (**d).clone());
                    match target.follow_sheet_sketch(&from.doc, record.id, moved) {
                        Ok(_) => {
                            let warnings = states.into_iter().filter_map(|state| state.warning);
                            notes.extend(warnings.map(|why| ViewSketchNote::new(record, ViewSketchNoteKind::ConstraintsRemoved, why)));
                            let open = s.active_sheet_sketch.as_ref().is_some_and(|entry| entry.drawing == d.id && entry.sketch == record.id);
                            if let Some((section, was)) = cut.as_ref().filter(|(_, was)| !open && in_step(&record.sketch, was))
                                && let Err(why) = take_line(target, *section, was)
                            {
                                notes.push(ViewSketchNote::new(record, ViewSketchNoteKind::NotSolved, why.to_string()));
                            }
                        }
                        Err(why) => notes.push(ViewSketchNote::new(record, ViewSketchNoteKind::NotSolved, why.to_string())),
                    }
                }
                Err(_) => {
                    for link in &record.sketch.links {
                        moved.set_link_lost(&link.id, true);
                    }
                    if moved != record.sketch
                        && let Some(slot) = next.get_or_insert_with(|| (**d).clone()).sketches.iter_mut().find(|slot| slot.id == record.id)
                    {
                        Arc::make_mut(slot).sketch = moved;
                    }
                }
            }
        }
        if let Some(mut next) = next.filter(|next| next != &**d) {
            let followed = |id: u64| d.sheet_sketch(id).map(|was| &was.sketch) != next.sheet_sketch(id).map(|now| &now.sketch);
            let filled: BTreeSet<u64> = next.fills.iter().map(|fill| fill.sketch).filter(|sketch| followed(*sketch)).collect();
            // A fill keeps the region its sketch has now, for when its boundary is lost, as after an edit of
            // the sketch (`Session::edit_drawing`). Past the budget each keeps the one it had.
            if !filled.is_empty() {
                let _ = next.refresh_fill_regions(&s.doc, &filled);
            }
            changed.push(Arc::new(next));
        }
    }
    sessions.keep();
    (changed, notes)
}

/// Gives section view `section` of `d` the line its sketch draws now, in place of `was`. What is made from the
/// section stays on the same part of the model. An error when the sketch draws no cutting line.
fn take_line(d: &mut Drawing, section: u64, was: &CuttingLine) -> solidcraft_doc::Result<()> {
    let Some(line) = d.cut_sketch(section).map(|record| cut_sketch::line_from(&record.sketch, was)).transpose()? else { return Ok(()) };
    if line == *was {
        return Ok(());
    }
    d.keeping_children(section, &BTreeMap::new(), |d| {
        d.set_cutting_line(section, line);
        Ok(())
    })
}

/// The sections of `d` whose cutting line isn't where its sketch draws it, by id: an older release moved it,
/// or its sketch was left without Finish.
pub(super) fn out_of_step(d: &Drawing) -> impl Iterator<Item = u64> + '_ {
    d.sketches.iter().filter_map(|record| {
        let section = record.cuts?;
        let (_, line) = d.cutting_line(section)?;
        (!in_step(&record.sketch, line)).then_some(section)
    })
}

pub(super) fn finish(s: &mut Session, p: &Value) -> Result<Value> {
    let _: contract::Empty = parsed("sketch.finish", p)?;
    let entry = sketch_store::sheet_target(s, &Value::Null, "sketch.finish")?;
    let mut result = reading(s, entry.sketch, "sketch.finish")?;
    // As a model's sketch does: one a script or an agent made stays, for a later command to draw in.
    if !finish_cutting_line(s, &entry)? && entry.by_person {
        s.drop_blank_sheet_sketch(&entry);
    }
    end_edit(s);
    if let Some(object) = result.as_object_mut() {
        object.insert("editing".into(), Value::Bool(false));
        object.remove("sketching_view");
    }
    Ok(result)
}

/// The sketch being edited is finished or cancelled, and the copies it was read on go with it.
fn end_edit(s: &mut Session) {
    s.active_sheet_sketch = None;
    s.drawing_scenes.view_copies = Default::default();
    s.clear_selection();
    s.revision += 1;
}

pub(super) fn cancel(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "sketch.cancel";
    let _: contract::Empty = parsed(cmd, p)?;
    let entry = sketch_store::sheet_target(s, &Value::Null, cmd)?;
    let removed = entry.original.is_none();
    // The sheet it is on, read before a new sketch is taken out again.
    let open = s.drawing(cmd)?;
    let sheet = open
        .sheet_sketch(entry.sketch)
        .and_then(|record| open.sketch_sheet(record))
        .ok_or_else(|| bad(cmd, "the edited sheet sketch no longer exists"))?;
    s.edit_drawing(cmd, |drawing| {
        let at = drawing
            .sketches
            .iter()
            .position(|record| record.id == entry.sketch)
            .ok_or_else(|| bad(cmd, "the edited sheet sketch no longer exists"))?;
        match &entry.original {
            Some(original) => {
                let slot = drawing.sketches.get_mut(at).ok_or_else(|| bad(cmd, "the sheet sketch changed while cancelling"))?;
                *slot = original.clone();
            }
            None => {
                drawing.sketches.remove(at);
            }
        }
        Ok(())
    })?;
    end_edit(s);
    serde_json::to_value(contract::Cancelled {
        drawing: ids::encode(entry.drawing),
        sheet: ids::encode(sheet),
        view: entry.owner.view().map(ids::encode),
        sketch: ids::encode(entry.sketch),
        removed,
    })
    .map_err(|e| bad(cmd, e.to_string()))
}

#[cfg(test)]
#[path = "drawing_sketch_tests.rs"]
mod tests;
