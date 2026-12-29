//! `drawing.source.replace` (#13029): views of one part made to show another with the same
//! history (its Paste New copy, or one built the same way), keeping each annotation that still
//! finds what it points at on the new part.
//!
//! The two parts' features are paired by their timelines ([`FeaturePairs::between`]), each
//! reference is moved through the pairs, and an annotation whose every reference then finds the one
//! edge, corner or face it names on the new part is kept ([`solidcraft_doc::Document::finds_each`]).
//! Nothing reattaches to a nearby edge: an annotation that doesn't come across keeps its old
//! record, which names the old part, so its view leaves it undrawn and `drawing.status` says why.
//! One undo step; no model is evaluated.
//!
//! [`Retarget`] is the one entry both `drawing.source.replace` and `drawing.paste` (with `to`, or
//! from another design) take: the part the views showed, the part they show now, and what follows.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::Value;
use solidcraft_doc::drawing::balloon::Balloon;
use solidcraft_doc::drawing::by_id::{ById, Record};
use solidcraft_doc::drawing::centre_line::CentreLine;
use solidcraft_doc::drawing::centre_mark::CentreMark;
use solidcraft_doc::drawing::dimension::{Dimension, Reference};
use solidcraft_doc::drawing::gdt::{DatumFeature, FeatureFrame};
use solidcraft_doc::drawing::note::Note;
use solidcraft_doc::drawing::symbol::PlacedSymbol;
use solidcraft_doc::drawing::table::Kind;
use solidcraft_doc::drawing::view::ViewKind;
use solidcraft_doc::drawing::{Drawing, SheetComponent};
use solidcraft_doc::drawing_view::HiddenBody;
use solidcraft_doc::feature_pairs::{FeaturePairs, Side};
use solidcraft_doc::{Document, ModelState, ids};

use super::CommandSpec;
use crate::drawing_view::ViewSessions;
use crate::params::bad;
use crate::schema::drawing_source::{DroppedHideResult, KeptResult, LostResult, ReplaceParams, ReplaceResult, ToParam};
use crate::schema::{TypedContract, output_schema_for};
use crate::{EngineError, Result, Session};

const REPLACE: &str = "drawing.source.replace";
const REPLACE_CONTRACT: TypedContract<ReplaceParams> = TypedContract::new();

pub static COMMANDS: &[CommandSpec] = &[CommandSpec::new(REPLACE, "Replace Model", crate::checked!("drawing.source.replace", replace))
    .icon("edit")
    .in_drawing()
    .doc_only()
    .contract(&REPLACE_CONTRACT)
    .output(output_schema_for::<ReplaceResult>)
    .params(
        "exactly one of view: a base view's id (it and the views made from it), sheet: id or name (its base views, the \
         component it documents and its parts lists), drawing: true (every sheet); to: {component: id (0 the design), path?: the \
         occurrences it is placed through, from the top (default its only placement)}; dry_run?: true to answer without changing \
         anything → {views, kept: [{id, kind: dimension|note|balloon|centre_mark|centre_line|feature_frame|datum_feature|placed_symbol}], \
         lost: [{id, kind, why}], dropped_hide: [{view, path, body?}], sheets, parts_lists, dry_run}. Each view must show one part \
         of the design the drawing is in, all of them the same one, and the new part has the same history: the two parts' \
         features pair in timeline order while their kinds match. An annotation whose every reference finds the one thing it \
         names on the new part is moved onto it; one that doesn't keeps its old record, and its view no longer draws it \
         (drawing.status lists it as not_drawn). A hide path under the old part is dropped; a hidden body of the old part moves \
         to its pair, or is dropped when it has none (body names it); a flat pattern view is left as it is. Not supported yet: a \
         view of more than one part, or of a linked design. One undo step, none for a dry run; no model is evaluated.",
    )];

/// One part of the design: its component and the occurrences it is placed through.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    component: u64,
    path: Vec<u64>,
}

/// Where the views a [`Retarget`] moves came from.
pub(super) struct Origin<'a> {
    /// The design they were drawn in, and its evaluated model.
    pub(super) doc: &'a Document,
    pub(super) state: &'a ModelState,
    /// The drawing they were in, as it was: the part its base views show is read there.
    pub(super) drawing: &'a Drawing,
    /// Those base views, by their ids there: none when only tables or sheets move.
    pub(super) bases: &'a BTreeSet<u64>,
    /// Whether that is another design: its occurrence paths name nothing in this one.
    pub(super) other_design: bool,
}

/// Which of a [`Scope`]'s sheets and parts lists follow the part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Follows {
    /// Those that documented or listed the old part (a replace).
    OldPart,
    /// Every sheet that documents a component, and every parts list (a paste).
    Any,
}

/// What a [`Retarget`] changes in the drawing it is applied to, each by its id there.
#[derive(Clone, Copy)]
pub(super) struct Scope<'a> {
    pub(super) views: &'a BTreeSet<u64>,
    /// The base views among `views`: each shows the new part.
    pub(super) bases: &'a BTreeSet<u64>,
    pub(super) sheets: &'a BTreeSet<u64>,
    pub(super) tables: &'a BTreeSet<u64>,
    /// The drawing's source: the design a followed sheet or parts list names.
    pub(super) source: u64,
    pub(super) follows: Follows,
}

/// What a [`Retarget`] changed: the annotations kept and lost, the hide paths dropped, and the
/// sheets and parts lists that follow the part now.
#[derive(Default)]
pub(super) struct Retargeted {
    pub(super) kept: Vec<KeptResult>,
    pub(super) lost: Vec<LostResult>,
    pub(super) dropped_hide: Vec<DroppedHideResult>,
    pub(super) sheets: Vec<String>,
    pub(super) parts_lists: Vec<String>,
}

/// Which of a view's hide paths, and hidden bodies with no pair, name nothing once it shows the new
/// part.
#[derive(Clone, Debug, PartialEq)]
enum Stale {
    /// Those under the old part's path, from the same design: a copy's nested occurrences have other
    /// ids. None when the old part is the design's own bodies (no path), which have no occurrences
    /// under them.
    Under(Vec<u64>),
    /// Every one: another design's occurrence paths name nothing in this one.
    Every,
}

impl Stale {
    fn covers(&self, path: &[u64]) -> bool {
        match self {
            Stale::Under(from) => !from.is_empty() && path.starts_with(from),
            Stale::Every => true,
        }
    }
}

/// Views made to show another part of this design, with the same history: the part they showed
/// (none when no base view moves), the part they show now, and the two parts' features paired.
pub(super) struct Retarget {
    from: Option<Part>,
    to: Part,
    pairs: FeaturePairs,
    stale: Stale,
}

impl Retarget {
    /// From the one part `origin`'s base views show to the part `to` names in `s`'s design.
    /// Refused when either isn't one part ([`one_part`], [`target`]).
    pub(super) fn new(s: &Session, origin: Origin, to: &ToParam, cmd: &str) -> Result<Retarget> {
        let from = if origin.bases.is_empty() { None } else { Some(one_part(s, origin.doc, origin.drawing, origin.bases, cmd)?) };
        let to = target(&s.doc, to, cmd)?;
        let pairs = match &from {
            Some(from) => {
                let state = s.model.state();
                let old = Side { doc: origin.doc, state: origin.state, component: from.component };
                FeaturePairs::between(old, Side { doc: &s.doc, state: &state, component: to.component })
            }
            None => FeaturePairs::default(),
        };
        let stale = match &from {
            Some(from) if !origin.other_design => Stale::Under(from.path.clone()),
            _ => Stale::Every,
        };
        Ok(Retarget { from, to, pairs, stale })
    }

    /// Whether the views show the new part already.
    pub(super) fn same_part(&self) -> bool {
        self.from.as_ref() == Some(&self.to)
    }

    /// `scope`'s views of `d` made to show the new part: each base view shows it, its stale hide
    /// paths and hidden bodies are dropped or moved ([`point_views`]), and each annotation on them
    /// moves onto it when it finds its one thing there, read where its view draws
    /// ([`move_annotations`]). Then the sheets and parts lists `scope.follows` names document and
    /// list it.
    pub(super) fn apply(&self, s: &Session, d: &mut Drawing, scope: Scope) -> Retargeted {
        let mut done = Retargeted::default();
        if let Some(from) = &self.from {
            done.dropped_hide = point_views(d, scope, &self.stale, &self.pairs, (from, &self.to));
            let moves = move_annotations(&mut ViewSessions::new(s), d, scope.views, &self.pairs, (&from.path, &self.to.path));
            (done.kept, done.lost) = (moves.kept, moves.lost);
        }
        let new = SheetComponent { source: scope.source, component: self.to.component };
        let old = self.from.as_ref().map(|from| SheetComponent { source: scope.source, component: from.component });
        let follows = |of: SheetComponent| match scope.follows {
            Follows::OldPart => Some(of) == old,
            Follows::Any => true,
        };
        for sheet in d.sheets.iter_mut().filter(|sheet| scope.sheets.contains(&sheet.id) && sheet.documents.is_some_and(follows)) {
            Arc::make_mut(sheet).documents = Some(new);
            done.sheets.push(ids::encode(sheet.id));
        }
        for table in d.tables.iter_mut().filter(|table| scope.tables.contains(&table.id)) {
            let id = table.id;
            match &mut Arc::make_mut(table).kind {
                Kind::PartsList(list) if follows(list.of) => {
                    list.of = new;
                    done.parts_lists.push(ids::encode(id));
                }
                Kind::PartsList(_) | Kind::Revision => {}
            }
        }
        done
    }
}

/// `scope`'s views made to show part `to` instead of `from`: each of its base views shows it, every
/// hide path `stale` covers is dropped, and a hidden body of the old part becomes the body `pairs`
/// make of it on the new part, or is dropped when it has none, as is one `stale` covers. The
/// dropped entries, by view.
fn point_views(d: &mut Drawing, scope: Scope, stale: &Stale, pairs: &FeaturePairs, (from, to): (&Part, &Part)) -> Vec<DroppedHideResult> {
    let mut dropped = Vec::new();
    for view in d.views.iter_mut().filter(|v| scope.views.contains(&v.id)) {
        let view = Arc::make_mut(view);
        if scope.bases.contains(&view.id) {
            view.settings.occurrences = Some(Arc::from(vec![to.path.clone()]));
        }
        let id = ids::encode(view.id);
        let gone = |path: Vec<u64>, body: Option<String>| DroppedHideResult { view: id.clone(), path, body };
        if let Some(hide) = view.settings.hide.take() {
            let (stale_paths, kept): (Vec<Vec<u64>>, Vec<Vec<u64>>) = hide.iter().cloned().partition(|path| stale.covers(path));
            dropped.extend(stale_paths.into_iter().map(|path| gone(path, None)));
            view.settings.hide = (!kept.is_empty()).then(|| Arc::from(kept));
        }
        if let Some(hidden) = view.settings.hide_bodies.take() {
            let mut kept = Vec::new();
            for body in hidden.iter() {
                match pairs.bodies.get(&body.body).filter(|_| body.path == from.path) {
                    Some(paired) => kept.push(HiddenBody { path: to.path.clone(), body: paired.clone() }),
                    None if body.path == from.path || stale.covers(&body.path) => dropped.push(gone(body.path.clone(), Some(body.body.clone()))),
                    None => kept.push(body.clone()),
                }
            }
            view.settings.hide_bodies = (!kept.is_empty()).then(|| Arc::from(kept));
        }
    }
    dropped
}

fn replace(s: &mut Session, p: &Value) -> Result<Value> {
    let request: ReplaceParams = crate::schema::read(REPLACE, p)?;
    let record = s.drawing(REPLACE)?.clone();
    // Every record a drawing holds, with no `..`: a new kind fails to build here until it says
    // whether a replace moves it. Views and every annotation on a view's model (dimensions, notes,
    // balloons, centre marks and lines, GD&T frames and datum features, placed symbols) name the
    // model and move; a sheet's documented component and a parts list's follow the part; the rest
    // name paper, files, symbol definitions, revision rows or the drawing itself.
    let Drawing {
        sheets: _,
        views: _,
        dimensions: _,
        balloons: _,
        notes: _,
        centre_marks: _,
        centre_lines: _,
        placed_symbols: _,
        feature_frames: _,
        datum_features: _,
        tables: _,
        format: _,
        format_pending: _,
        id: _,
        name: _,
        sources: _,
        properties: _,
        units: _,
        length_format: _,
        projection: _,
        updates: _,
        language: _,
        font: _,
        line_group: _,
        view_letters: _,
        images: _,
        sheet_images: _,
        symbols: _,
        gdt_standard: _,
        revisions: _,
        sketches: _,
        fills: _,
        patterns: _,
        newer_file: _,
        load_warnings: _,
    } = &*record;
    let (bases, sheets) = scope(&record, &request)?;
    let state = s.model.state();
    let origin = Origin { doc: &s.doc, state: &state, drawing: &record, bases: &bases, other_design: false };
    let retarget = Retarget::new(s, origin, &request.to, REPLACE)?;
    if retarget.same_part() {
        return Err(bad(REPLACE, "the views show that part already"));
    }
    let mut d = Drawing::clone(&record);
    let views = record.with_projected(&bases);
    let tables: BTreeSet<u64> = d.tables.iter().filter(|table| sheets.contains(&table.sheet)).map(|table| table.id).collect();
    let source = d.resolve_view(bases.first().copied().unwrap_or_default()).map_err(|e| bad(REPLACE, e.to_string()))?.source;
    let within = Scope { views: &views, bases: &bases, sheets: &sheets, tables: &tables, source, follows: Follows::OldPart };
    let done = retarget.apply(s, &mut d, within);
    let reply = ReplaceResult {
        views: views.iter().map(|v| ids::encode(*v)).collect(),
        kept: done.kept,
        lost: done.lost,
        dropped_hide: done.dropped_hide,
        sheets: done.sheets,
        parts_lists: done.parts_lists,
        dry_run: request.dry_run.unwrap_or(false),
        param_warnings: Vec::new(),
    };
    if !reply.dry_run {
        s.edit_drawing(REPLACE, |live| {
            *live = d;
            Ok(())
        })?;
    }
    serde_json::to_value(reply).map_err(|e| EngineError::Other(e.to_string()))
}

/// The base views a request names, and the sheets whose documented component and parts lists
/// follow: none for a view.
fn scope(d: &Drawing, request: &ReplaceParams) -> Result<(BTreeSet<u64>, BTreeSet<u64>)> {
    let sheets: BTreeSet<u64> = match (&request.view, &request.sheet, request.drawing) {
        (Some(view), None, None) => {
            let found = d.view(view.0).ok_or_else(|| bad(REPLACE, format!("the drawing has no view {}", ids::encode(view.0))))?;
            let named = ids::encode(view.0);
            // Every kind, with no `_`: a new kind must say whether a replace starts from it.
            match &found.kind {
                ViewKind::Base { .. } => {}
                ViewKind::Projected { parent, .. }
                | ViewKind::Section { parent, .. }
                | ViewKind::Pictorial { parent, .. }
                | ViewKind::Auxiliary { parent, .. }
                | ViewKind::Looking { parent, .. }
                | ViewKind::Detail { parent, .. } => {
                    let (kind, parent) = (found.kind.name(), ids::encode(*parent));
                    return Err(bad(REPLACE, format!("view {named} is a {kind} view of view {parent}: name its base view")));
                }
                ViewKind::Flat { .. } => {
                    return Err(bad(REPLACE, format!("not supported yet: view {named} is a flat pattern view, which draws a body by name")));
                }
            }
            return Ok(([view.0].into(), BTreeSet::new()));
        }
        (None, Some(sheet), None) => {
            let at = d.sheet_index(sheet).map_err(|e| bad(REPLACE, e.to_string()))?;
            d.sheets.get(at).map(|sheet| sheet.id).into_iter().collect()
        }
        (None, None, Some(true)) => d.sheets.iter().map(|sheet| sheet.id).collect(),
        _ => return Err(bad(REPLACE, "give exactly one of view, sheet and drawing: true")),
    };
    let bases: BTreeSet<u64> =
        d.views.iter().filter(|v| sheets.contains(&v.sheet) && matches!(v.kind, ViewKind::Base { .. })).map(|v| v.id).collect();
    if bases.is_empty() {
        return Err(bad(REPLACE, "there are no views to replace there"));
    }
    Ok((bases, sheets))
}

/// The one part every view of `bases` shows ([`shown_part`]); refused when they show different
/// parts.
fn one_part(s: &Session, doc: &Document, d: &Drawing, bases: &BTreeSet<u64>, cmd: &str) -> Result<Part> {
    let mut parts = bases.iter().map(|view| shown_part(s, doc, d, *view, cmd));
    let first = parts.next().unwrap_or_else(|| Err(bad(cmd, "there are no views of a part there")))?;
    for part in parts {
        if part? != first {
            return Err(bad(cmd, "the views there show different parts: name each view on its own"));
        }
    }
    Ok(first)
}

/// The part base view `view` shows: the component at its one occurrence path, or the design's own
/// bodies (component 0, no path) when it draws them alone or the design places nothing else.
/// `doc` is the design drawing `d` is in. Refused for a view of a linked design: the parts are
/// paired in the design the drawing is in. [`Session::drawn`] reads only `d`'s sources, so it says
/// so for a drawing of another design too.
fn shown_part(s: &Session, doc: &Document, d: &Drawing, view: u64, cmd: &str) -> Result<Part> {
    let resolved = d.resolve_view(view).map_err(|e| bad(cmd, e.to_string()))?;
    if let Err(why) = s.drawn(d, resolved.source) {
        return Err(bad(cmd, format!("view {}: {why}", ids::encode(view))));
    }
    let several = || bad(cmd, format!("not supported yet: view {} shows more than one part", ids::encode(view)));
    let path = match resolved.occurrences.value.as_deref() {
        Some([path]) => path.clone(),
        None if doc.occurrences.is_empty() => Vec::new(),
        _ => return Err(several()),
    };
    let part =
        placed(doc, &path).ok_or_else(|| bad(cmd, format!("view {} shows occurrence path {path:?}, which no longer exists", ids::encode(view))))?;
    if holds_parts(doc, &part) {
        return Err(several());
    }
    Ok(part)
}

/// The part the request's `to` names: refused when the design doesn't have it, it is placed more
/// than once and no path says which, or it holds other parts.
fn target(doc: &Document, to: &ToParam, cmd: &str) -> Result<Part> {
    let path = match &to.path {
        Some(path) => path.clone(),
        None if to.component == 0 => Vec::new(),
        None => {
            let mut paths = doc.placements().into_iter().filter(|(c, _, _)| *c == to.component).map(|(_, path, _)| path);
            match (paths.next(), paths.next()) {
                (Some(path), None) => path,
                (Some(_), Some(_)) => return Err(bad(cmd, format!("component {} is placed more than once: give to.path", to.component))),
                (None, _) => return Err(bad(cmd, format!("the design has no placed component {}", to.component))),
            }
        }
    };
    let part = placed(doc, &path).filter(|part| part.component == to.component);
    let part = part.ok_or_else(|| bad(cmd, format!("occurrence path {path:?} doesn't place component {}", to.component)))?;
    if holds_parts(doc, &part) {
        return Err(bad(cmd, format!("not supported yet: component {} holds other parts", to.component)));
    }
    Ok(part)
}

/// The part occurrence path `path` places, if it still does.
fn placed(doc: &Document, path: &[u64]) -> Option<Part> {
    doc.path_placement(path).map(|(component, _)| Part { component, path: path.to_vec() })
}

/// Whether drawing `part` draws other parts too: those placed inside it. The design's own bodies
/// (no path) are drawn alone.
fn holds_parts(doc: &Document, part: &Part) -> bool {
    !part.path.is_empty() && doc.occurrences.iter().any(|o| o.parent == part.component)
}

/// Why an annotation doesn't come across: a feature or a body it names has no pair.
const NO_PAIR: &str = "a feature or body it names has no match on the new part";
/// Why an annotation doesn't come across: moved, it doesn't find its one thing.
const NOT_FOUND: &str = "what it points at isn't found as one thing on the new part";

/// What became of the annotations a replace moved: those that came across, and those that didn't,
/// with why.
#[derive(Default)]
struct Moves {
    kept: Vec<KeptResult>,
    lost: Vec<LostResult>,
}

impl Moves {
    /// Each of `moved` (an annotation's id, and its record moved onto the new part: `None` when a
    /// reference has no pair) kept when the next of `found` says every reference it has finds its
    /// one thing there, else lost with why. The kept records, to put in the drawing.
    fn sort<T>(&mut self, moved: Vec<(u64, Option<T>)>, kind: &'static str, found: &mut impl Iterator<Item = bool>) -> Vec<T> {
        let mut kept = Vec::new();
        for (id, record) in moved {
            let why = match record {
                None => NO_PAIR,
                Some(record) if found.next().unwrap_or(false) => {
                    kept.push(record);
                    self.kept.push(KeptResult { id: ids::encode(id), kind });
                    continue;
                }
                Some(_) => NOT_FOUND,
            };
            self.lost.push(LostResult { id: ids::encode(id), kind, why: why.to_string() });
        }
        kept
    }
}

/// Each record of `moved` that has one, read by `read`, in order: its references and its view,
/// what [`ViewSessions::each_on`] and [`Document::finds_each`] are asked about.
fn each<'a, T>(moved: &'a [(u64, Option<T>)], read: impl Fn(&'a T) -> (Vec<Reference<'a>>, u64)) -> impl Iterator<Item = (Vec<Reference<'a>>, u64)> {
    moved.iter().filter_map(|(_, record)| record.as_ref()).map(read)
}

/// Each of `records` in place of the record of its id in `list`.
fn put<T: Record>(list: &mut ById<T>, records: Vec<T>) {
    for record in records {
        if let Some(slot) = list.index_of(record.id()).and_then(|at| list.get_mut(at)) {
            *slot = Arc::new(record);
        }
    }
}

/// Each annotation on `views` that points at the model, moved through `pairs` from occurrence path
/// `from` to `to` by its own record's rule ([`Dimension::moved`], [`Note::moved`],
/// [`Balloon::moved`], [`CentreMark::moved`], [`CentreLine::moved`], [`FeatureFrame::moved`],
/// [`DatumFeature::moved`], [`PlacedSymbol::moved`]) when every reference it has then finds its one
/// thing where its view draws (`sessions`), and listed as kept or lost. One that points at nothing
/// (a note or a symbol on its view alone, a frame on a dimension) stays as it is.
fn move_annotations(
    sessions: &mut ViewSessions,
    d: &mut Drawing,
    views: &BTreeSet<u64>,
    pairs: &FeaturePairs,
    (from, to): (&[u64], &[u64]),
) -> Moves {
    let on = |view: Option<u64>| view.is_some_and(|v| views.contains(&v));
    let dimensions: Vec<(u64, Option<Dimension>)> =
        d.dimensions.iter().filter(|r| on(Some(r.view))).map(|r| (r.id, r.moved(pairs, from, to))).collect();
    let notes: Vec<(u64, Option<Note>)> =
        d.notes.iter().filter(|n| (n.on_model() || n.hardware.is_some()) && on(n.anchor.view())).map(|n| (n.id, n.moved(pairs, from, to))).collect();
    let balloons: Vec<(u64, Option<Balloon>)> = d.balloons.iter().filter(|b| on(Some(b.view))).map(|b| (b.id, b.moved(pairs, from, to))).collect();
    let marks: Vec<(u64, Option<CentreMark>)> =
        d.centre_marks.iter().filter(|m| on(Some(m.view))).map(|m| (m.id, m.moved(pairs, from, to))).collect();
    let lines: Vec<(u64, Option<CentreLine>)> =
        d.centre_lines.iter().filter(|l| on(Some(l.view))).map(|l| (l.id, l.moved(pairs, from, to))).collect();
    let frames: Vec<(u64, Option<FeatureFrame>)> =
        d.feature_frames.iter().filter(|f| f.controls.reference().is_some() && on(Some(f.view))).map(|f| (f.id, f.moved(pairs, from, to))).collect();
    let datums: Vec<(u64, Option<DatumFeature>)> =
        d.datum_features.iter().filter(|f| f.controls.reference().is_some() && on(Some(f.view))).map(|f| (f.id, f.moved(pairs, from, to))).collect();
    let symbols: Vec<(u64, Option<PlacedSymbol>)> =
        d.placed_symbols.iter().filter(|p| p.anchor.reference().is_some() && on(p.anchor.view())).map(|p| (p.id, p.moved(pairs, from, to))).collect();
    // Each moved record's references and its view, in the order sorted below, looked up once per
    // state of the assembly the views draw.
    let found: Vec<bool> = {
        let (groups, in_views): (Vec<Vec<Reference<'_>>>, Vec<u64>) = each(&dimensions, |r| (r.kind.references(), r.view))
            .chain(each(&notes, |n| (n.references().collect(), n.anchor.view().unwrap_or_default())))
            .chain(each(&balloons, |b| (b.references().to_vec(), b.view)))
            .chain(each(&marks, |m| (m.references().to_vec(), m.view)))
            .chain(each(&lines, |l| (l.references().to_vec(), l.view)))
            .chain(each(&frames, |f| (f.controls.reference().into_iter().collect(), f.view)))
            .chain(each(&datums, |f| (f.controls.reference().into_iter().collect(), f.view)))
            .chain(each(&symbols, |p| (p.anchor.reference().into_iter().collect(), p.anchor.view().unwrap_or_default())))
            .unzip();
        let mut found = vec![false; groups.len()];
        // A view whose state can't be made reads on the design as it places its parts
        // ([`ViewSessions::of_view`]): nothing here fails.
        let Ok(()) = sessions.each_on(d, &in_views, |session, ats| {
            let these: Vec<Vec<Reference<'_>>> = ats.iter().filter_map(|at| groups.get(*at).cloned()).collect();
            for (at, one) in ats.iter().zip(session.doc.finds_each(&session.model, &these)) {
                if let Some(slot) = found.get_mut(*at) {
                    *slot = one;
                }
            }
            Ok::<(), std::convert::Infallible>(())
        });
        found
    };
    let (mut found, mut moves) = (found.into_iter(), Moves::default());
    for record in moves.sort(dimensions, "dimension", &mut found) {
        if let Ok(at) = d.dimensions.binary_search_by_key(&record.id, |r| r.id)
            && let Some(slot) = d.dimensions.get_mut(at)
        {
            *slot = Arc::new(record);
        }
    }
    put(&mut d.notes, moves.sort(notes, "note", &mut found));
    put(&mut d.balloons, moves.sort(balloons, "balloon", &mut found));
    put(&mut d.centre_marks, moves.sort(marks, "centre_mark", &mut found));
    put(&mut d.centre_lines, moves.sort(lines, "centre_line", &mut found));
    put(&mut d.feature_frames, moves.sort(frames, "feature_frame", &mut found));
    put(&mut d.datum_features, moves.sort(datums, "datum_feature", &mut found));
    put(&mut d.placed_symbols, moves.sort(symbols, "placed_symbol", &mut found));
    moves
}

#[cfg(test)]
#[path = "drawing_source_tests.rs"]
pub(super) mod tests;
