//! W38a's first record slice: sheet-owned, paper-mm geometry, with no model evaluation.
//! The Sketch payload stays the shared type. A view's sketch may link to the model edges its view
//! draws ([`crate::Document::follow_view_links`], #5425). Other links, patterns and offsets await
//! the receiver-aware store: refusing them here is explicit, never silent data loss.

use std::collections::BTreeSet;
use std::sync::Arc;

use cad_values::Vec2;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;
use solidcraft_sketch::{ConstraintKind, CurveKind, Link, LinkKind, MAX_CONSTRAINTS, MAX_COORD, MAX_CURVES, MAX_POINTS, MAX_SPLINE_POINTS, Sketch};

use super::dimension::{Lookup, ModelEdge, Status, check_edge};
use super::view::ViewKind;
use super::{Drawing, MAX_DRAWING_BYTES, check_name, require};
use crate::{DocError, Result};

/// Maximum sheet sketches in one drawing; independently of the number of sheets.
pub const MAX_SHEET_SKETCHES: usize = 1000;
/// Maximum view sketches with links to model edges in one drawing: a change to the model follows
/// each of them ([`crate::Document::follow_view_links`]), so this bounds that work, as
/// [`super::MAX_FILLED_SKETCHES`] bounds a change's fill refresh.
pub const MAX_LINKED_SKETCHES: usize = 128;
// One drawing cannot multiply the shared sketch array caps by its sketch count.
const MAX_ENTITIES: usize = MAX_POINTS + MAX_CURVES + MAX_CONSTRAINTS;
const MAX_VALIDATION_WORK: usize = 2_000_000;
const MAX_STORED_TEXT_BYTES: usize = 4096;
const MAX_LOCAL_ID_BYTES: usize = 512;
const AUXILIARY: [&str; 7] = ["links", "patterns", "offsets", "freeform_offsets", "freeform_chain_offsets", "wires", "equations"];

/// What a drawing sketch belongs to. A sheet's sketch is in paper millimetres, from the sheet's
/// lower-left corner. A view's sketch is in model millimetres in the view's plane, in the plane's
/// own coordinates (from its basis's origin, as the view's section curves are), and is placed on
/// paper at the view's scale, so it moves and scales with its view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Owner {
    Sheet(#[serde(with = "crate::ids")] u64),
    View(#[serde(with = "crate::ids")] u64),
}

impl Owner {
    /// The view it moves with, if any.
    pub fn view(self) -> Option<u64> {
        match self {
            Owner::Sheet(_) => None,
            Owner::View(view) => Some(view),
        }
    }
}

/// Authored drawing geometry, in its owner's frame ([`Owner`]), regardless of the drawing's
/// display units. A sheet sketch's origin is the sheet's lower-left corner, with x right and
/// y up, not the border corner. No source path.
/// Expressions are retained verbatim; interpreting them is the later read-only store's job.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetSketch {
    #[serde(with = "crate::ids")]
    pub id: u64,
    pub owner: Owner,
    pub name: String,
    pub sketch: Sketch,
    /// Part of its sheet's format, as an imported template brings its line work (#3875): only on a
    /// sheet, read-only to the sketch commands, and replaced when a template is applied.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub format: bool,
}

fn invalid(message: impl Into<String>) -> DocError {
    DocError::Invalid(format!("sheet sketch: {}", message.into()))
}

fn charge(used: &mut usize, amount: usize, limit: usize, what: &str) -> Result<()> {
    *used = used.checked_add(amount).filter(|n| *n <= limit).ok_or_else(|| invalid(format!("{what} limit exceeded")))?;
    Ok(())
}

fn text(s: &str) -> Result<()> {
    require(!s.trim().is_empty() && s.len() <= MAX_STORED_TEXT_BYTES && !s.chars().any(char::is_control), || {
        "sheet sketch expression is empty, too long or contains control characters".into()
    })
}

fn position(p: Vec2) -> Result<()> {
    require(p.is_finite() && p.x.abs() < MAX_COORD && p.y.abs() < MAX_COORD, || "sheet sketch point is out of range".into())
}

fn identity<'a>(seen: &mut BTreeSet<&'a str>, id: &'a str) -> Result<()> {
    require(!id.trim().is_empty() && id.len() <= MAX_LOCAL_ID_BYTES && !id.chars().any(char::is_control), || {
        "sheet sketch local id is empty, too long or contains control characters".into()
    })?;
    require(seen.insert(id), || "sheet sketch local ids must be unique".into())
}

/// Every collection is bounded before serde allocates the typed sketch payload.
/// A raw JSON Value already exists here; the drawing reader separately caps encoded bytes.
pub(super) fn check_raw(value: &Value) -> Result<()> {
    check_raw_bounds(value)?;
    for record in value.get("sketches").and_then(Value::as_array).into_iter().flatten() {
        check_raw_support(record)?;
    }
    Ok(())
}

/// Bound the whole drawing's sketches, including any records the reader will set aside.
pub(super) fn check_raw_bounds(value: &Value) -> Result<()> {
    let Some(records) = value.get("sketches") else { return Ok(()) };
    let records = records.as_array().ok_or_else(|| invalid("sketches must be an array"))?;
    require(records.len() <= MAX_SHEET_SKETCHES, || "too many sheet sketches".into())?;
    check_raw_records(records)
}

pub(super) fn check_raw_records<'a>(records: impl IntoIterator<Item = &'a Value>) -> Result<()> {
    let mut total = 0;
    let mut nodes = 0;
    let mut bytes = 0;
    for record in records {
        raw_tree(record, 0, &mut nodes, &mut bytes)?;
        let Some(sketch) = record.get("sketch") else { continue };
        // A view's sketch may hold links to its view's edges ([`check_view_link`]): each makes a curve.
        let links = on_view(record).then_some(("links", MAX_CURVES));
        for (key, limit) in [("points", MAX_POINTS), ("curves", MAX_CURVES), ("constraints", MAX_CONSTRAINTS)].into_iter().chain(links) {
            if let Some(array) = sketch.get(key) {
                let array = array.as_array().ok_or_else(|| invalid(format!("{key} must be an array")))?;
                require(array.len() <= limit, || format!("sheet sketch {key} limit exceeded"))?;
                charge(&mut total, array.len(), MAX_ENTITIES, "drawing sketch entity")?;
            }
        }
        for key in AUXILIARY {
            if let Some(array) = sketch.get(key)
                && !array.is_array()
            {
                return Err(invalid(format!("{key} must be an array")));
            }
        }
        if let Some(curves) = sketch.get("curves").and_then(Value::as_array) {
            for curve in curves {
                if let Some(points) = curve.get("pts").and_then(Value::as_array) {
                    require(points.len() <= MAX_SPLINE_POINTS, || "sheet sketch spline point limit exceeded".into())?;
                    charge(&mut total, points.len(), MAX_ENTITIES, "drawing sketch entity")?;
                }
            }
        }
        if let Some(counters) = sketch.get("counters").and_then(Value::as_object) {
            require(counters.len() <= 64, || "sheet sketch counter prefix limit exceeded".into())?;
            require(counters.keys().all(|key| key.len() <= MAX_LOCAL_ID_BYTES), || "sheet sketch counter prefix too long".into())?;
        }
    }
    Ok(())
}

/// Whether a raw sketch record is owned by a view.
fn on_view(record: &Value) -> bool {
    record.get("owner").and_then(|owner| owner.get("view")).is_some()
}

/// Reject unsupported auxiliary arrays in one sketch after checking the drawing's raw bounds: a
/// view's sketch may hold links.
pub(super) fn check_raw_support(record: &Value) -> Result<()> {
    if let Some(sketch) = record.get("sketch") {
        for key in AUXILIARY.into_iter().filter(|key| !(on_view(record) && *key == "links")) {
            if let Some(array) = sketch.get(key).and_then(Value::as_array) {
                require(array.is_empty(), || format!("not supported yet: sheet sketch {key}"))?;
            }
        }
    }
    Ok(())
}

// These guards apply to from_value as well as from_json, and precede typed decoding.
fn raw_tree(value: &Value, depth: usize, nodes: &mut usize, bytes: &mut usize) -> Result<()> {
    require(depth <= 32, || "sheet sketch payload nested too deeply".into())?;
    charge(nodes, 1, MAX_ENTITIES * 16, "raw node")?;
    match value {
        Value::String(s) => {
            require(s.len() <= MAX_STORED_TEXT_BYTES, || "sheet sketch stored text too long".into())?;
            charge(bytes, s.len(), MAX_DRAWING_BYTES, "stored text")?;
        }
        Value::Array(array) => {
            require(array.len() <= MAX_ENTITIES, || "sheet sketch raw array too large".into())?;
            for item in array {
                raw_tree(item, depth + 1, nodes, bytes)?;
            }
        }
        Value::Object(object) => {
            require(object.len() <= MAX_ENTITIES, || "sheet sketch raw object too large".into())?;
            for (key, item) in object {
                require(key.len() <= MAX_LOCAL_ID_BYTES, || "sheet sketch field name too long".into())?;
                charge(bytes, key.len(), MAX_DRAWING_BYTES, "stored text")?;
                raw_tree(item, depth + 1, nodes, bytes)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Cheap cumulative admission precedes validation/solving of any candidate. It
/// counts unchanged records too: editing one record cannot exceed a drawing cap.
fn check_budget<'a>(records: impl Iterator<Item = &'a SheetSketch>) -> Result<()> {
    let mut entities = 0;
    let mut work = 0;
    let mut linked = 0;
    for record in records {
        let sk = &record.sketch;
        if !sk.links.is_empty() {
            charge(&mut linked, 1, MAX_LINKED_SKETCHES, "linked view sketch")?;
        }
        let counts =
            [(sk.points.len(), MAX_POINTS), (sk.curves.len(), MAX_CURVES), (sk.constraints.len(), MAX_CONSTRAINTS), (sk.links.len(), MAX_CURVES)];
        for (count, cap) in counts {
            require(count <= cap, || "sheet sketch array limit exceeded".into())?;
            charge(&mut entities, count, MAX_ENTITIES, "drawing sketch entity")?;
        }
        for curve in &sk.curves {
            if let CurveKind::Spline { pts, .. } = &curve.kind {
                require(pts.len() <= MAX_SPLINE_POINTS, || "sheet sketch spline point limit exceeded".into())?;
                charge(&mut entities, pts.len(), MAX_ENTITIES, "drawing sketch entity")?;
            }
        }
        for constraint in &sk.constraints {
            // The shared slot validator can search the list twice. Keep the same
            // conservative work charge, before invoking it, even on staged edits.
            let cost = if matches!(constraint.kind, ConstraintKind::SlotOverallLength { .. }) {
                sk.constraints
                    .len()
                    .checked_mul(sk.constraints.len())
                    .and_then(|n| n.checked_mul(4))
                    .ok_or_else(|| invalid("validation work overflow"))?
            } else {
                1
            };
            charge(&mut work, cost, MAX_VALIDATION_WORK, "validation work")?;
        }
    }
    Ok(())
}

pub(super) fn check_drawing(drawing: &Drawing) -> Result<()> {
    require(drawing.sketches.len() <= MAX_SHEET_SKETCHES, || "too many sheet sketches".into())?;
    check_budget(drawing.sketches.iter().map(AsRef::as_ref))?;
    for record in &drawing.sketches {
        check_payload(record)?;
    }
    Ok(())
}

// Only after check_budget: the single payload is checked before and after the
// solver, while the Session's publication boundary checks the complete drawing.
fn check_payload(record: &SheetSketch) -> Result<()> {
    check_name(&record.name, "sheet sketch")?;
    require(!record.format || matches!(record.owner, Owner::Sheet(_)), || "a sketch of a sheet's format is on a sheet".into())?;
    let sk = &record.sketch;
    let on_view = matches!(record.owner, Owner::View(_));
    require(
        (on_view || sk.links.is_empty())
            && sk.patterns.is_empty()
            && sk.offsets.is_empty()
            && sk.freeform_offsets.is_empty()
            && sk.freeform_chain_offsets.is_empty()
            && sk.wires.is_empty(),
        || "not supported yet: sheet sketch links, patterns, offsets or 3D wires".into(),
    )?;
    let mut links = BTreeSet::new();
    for link in &sk.links {
        check_view_link(link)?;
        identity(&mut links, &link.id)?;
    }
    // A linked point or curve names one of its own sketch's links: only a view's sketch has any.
    let linked = |link: &Option<String>, what: &str| match link {
        None => Ok(()),
        Some(_) if !on_view => Err(invalid(format!("not supported yet: linked sheet sketch {what}"))),
        Some(id) => require(links.contains(id.as_str()), || format!("sheet sketch {what} names no link of its sketch")),
    };
    require(sk.equations.is_empty(), || "not supported yet: sheet sketch equations".into())?;
    require(!sk.view.three_d && !sk.view.slice, || "model-only sketch view is not a sheet sketch".into())?;
    sk.validate_groups().map_err(|e| invalid(format!("groups: {e}")))?;
    let origin = sk.points.first().ok_or_else(|| invalid("missing sketch origin"))?;
    require(origin.id == "origin" && origin.pos == Vec2::ZERO && origin.fixed && origin.link.is_none() && origin.exprs.is_none(), || {
        "sheet sketch point zero must be its fixed local origin".into()
    })?;
    let mut seen = BTreeSet::new();
    for point in &sk.points {
        identity(&mut seen, &point.id)?;
        position(point.pos)?;
        linked(&point.link, "point")?;
        if let Some(expressions) = &point.exprs {
            for expression in [&expressions.x, &expressions.y].into_iter().flatten() {
                text(expression)?;
            }
        }
    }
    for curve in &sk.curves {
        identity(&mut seen, &curve.id)?;
        require(!curve.centerline, || "not supported yet: paper centerline styling".into())?;
        linked(&curve.link, "curve")?;
        if let CurveKind::Spline { pts, degree, control, .. } = &curve.kind {
            require(
                (2..=MAX_SPLINE_POINTS).contains(&pts.len()) && (1..=5).contains(degree) && (!control || pts.len() > usize::from(*degree)),
                || "invalid sheet sketch spline size or degree".into(),
            )?;
        }
        require(curve.kind.point_ids().iter().all(|&i| i < sk.points.len()), || "sheet sketch curve references an unknown point".into())?;
        match curve.kind {
            CurveKind::Line { a, b } => require(a != b, || "sheet sketch line needs distinct point identities".into())?,
            CurveKind::Circle { r, .. } | CurveKind::Ellipse { r, .. } => {
                require(r.is_finite() && r > 0.0 && r < MAX_COORD, || "sheet sketch radius is out of range".into())?;
            }
            CurveKind::Conic { rho, .. } => require(rho.is_finite() && rho > 0.0 && rho < 1.0, || "sheet sketch conic rho is out of range".into())?,
            _ => {}
        }
        require(!curve.infinite || (curve.construction && matches!(curve.kind, CurveKind::Line { .. })), || {
            "only a construction line can be infinite in a sheet sketch".into()
        })?;
    }
    for constraint in &sk.constraints {
        identity(&mut seen, &constraint.id)?;
        sk.validate(&constraint.kind).map_err(|e| invalid(e.to_string()))?;
        if let Some(value) = &constraint.param {
            text(value)?;
        }
        if let Some(at) = constraint.text {
            position(at)?;
        }
    }
    sk.validate_periodic_splines().map_err(|e| invalid(e.to_string()))?;
    Ok(())
}

/// A view sketch's link: a projection of one model edge its view draws, named by the drawing's edge
/// reference rules ([`check_edge`]), with none of a model sketch's own link state. Its curves are in
/// the view plane's own coordinates.
fn check_view_link(link: &Link) -> Result<()> {
    let plain = link.kind == LinkKind::Project
        && link.face_name.is_none()
        && link.edge_name.is_none()
        && link.vertex_name.is_none()
        && link.sketch_placements.is_empty()
        && link.profile_boundary.is_empty()
        && link.omit_edges.is_empty()
        && link.placement.is_none()
        && !link.auto_face
        && !link.frozen
        && !link.name_dropped;
    let edge = ModelEdge::from_source(&link.source)
        .filter(|_| plain)
        .ok_or_else(|| invalid("a view sketch link projects one of its view's edges, nothing else"))?;
    check_edge(&edge)
}

/// Sort references, not the live geometry. Sheet order stays authored; sketch
/// record order depends only on ids, so insertion order never changes saved bytes.
pub(super) fn serialize_sorted<S: Serializer>(records: &[Arc<SheetSketch>], serializer: S) -> std::result::Result<S::Ok, S::Error> {
    if records.len() > MAX_SHEET_SKETCHES {
        return Err(serde::ser::Error::custom("too many sheet sketches"));
    }
    let mut sorted: Vec<_> = records.iter().collect();
    sorted.sort_by_key(|record| record.id);
    sorted.serialize(serializer)
}

/// A sheet sketch resolved by the shared solver, in paper XY millimetres.
/// This is runtime data, not another stored sketch or a model feature. The drawing
/// and sheet ids remain explicit even when two drawings reuse the same sketch id.
#[derive(Clone, Debug)]
pub struct SolvedSheetSketch {
    pub drawing: u64,
    pub sheet: u64,
    pub id: u64,
    pub sketch: Sketch,
    pub report: solidcraft_sketch::SolveReport,
}

impl crate::Document {
    /// Resolve a stored sketch without modifying its record or the model. This
    /// public document read checks the complete drawing, including other records.
    pub fn solve_sheet_sketch(&self, drawing: u64, sketch: u64) -> Result<SolvedSheetSketch> {
        super::check_count(self.drawings.len())?;
        let mut owners = self.drawings.iter().filter(|owner| owner.id == drawing);
        let owner = owners.next().ok_or_else(|| invalid("the containing design has no such drawing"))?;
        require(owners.next().is_none(), || "sheet sketch owner id is ambiguous in this design".into())?;
        owner.validate()?;
        owner.solve_sheet_sketch(self, sketch)
    }
}

impl Drawing {
    /// Resolve one admitted record against the read-only source design. Checks
    /// owner identities, cumulative budgets and this payload, not every unrelated
    /// payload. File reads/saves and Session::edit_drawing validate the whole drawing.
    pub fn solve_sheet_sketch(&self, design: &crate::Document, sketch: u64) -> Result<SolvedSheetSketch> {
        self.validate_structure()?;
        check_budget(self.sketches.iter().map(AsRef::as_ref))?;
        let original = self.sheet_sketch(sketch).ok_or_else(|| invalid("the selected drawing has no such sheet sketch"))?;
        solve_record(design, self, original, (**original).clone(), false)
    }

    /// Stage an atomic edit of one sketch on this drawing, without writing to the
    /// source Document. Commands call this inside Session::edit_drawing, the one
    /// publication/whole-drawing validation boundary. A library caller adopting
    /// this drawing must likewise validate it before publishing the complete record.
    ///
    /// Failed callbacks, unsafe candidates and solve failures leave self unchanged.
    /// Only the selected record is checked deeply here; unchanged Arcs are NOT a
    /// certificate that other records are valid. Their validation is never skipped
    /// by the outer publication boundary or the file reader/writer.
    pub fn edit_sheet_sketch<T>(
        &mut self,
        design: &crate::Document,
        sketch: u64,
        change: impl FnOnce(&mut Sketch) -> Result<T>,
    ) -> Result<(T, SolvedSheetSketch)> {
        self.validate_structure()?;
        let original = self.sheet_sketch(sketch).cloned().ok_or_else(|| invalid("the selected drawing has no such sheet sketch"))?;
        require(!original.format, || "this sketch is part of its sheet's format, so it can't be edited".into())?;
        check_budget(self.sketches.iter().map(AsRef::as_ref))?;
        check_payload(&original)?;
        let mut candidate = (*original).clone();
        let out = change(&mut candidate.sketch)?;
        let records = || self.sketches.iter().map(|record| if record.id == sketch { &candidate } else { record.as_ref() });
        check_budget(records())?;
        if let Some(file) = &self.newer_file {
            file.check_sketch_budget(records())?;
        }
        let solved = solve_record(design, self, &original, candidate, false)?;
        // The solve can move a tangent handle far enough that its curve no longer fits; check the result too.
        solved.sketch.validate_spline_handles().map_err(|e| invalid(e.to_string()))?;
        if solved.sketch != original.sketch {
            let next = SheetSketch { sketch: solved.sketch.clone(), ..(*original).clone() };
            let records = || self.sketches.iter().map(|record| if record.id == sketch { &next } else { record.as_ref() });
            check_budget(records())?;
            if let Some(file) = &self.newer_file {
                file.check_sketch_budget(records())?;
            }
            let slot = self.sketches.iter_mut().find(|record| record.id == sketch).ok_or_else(|| invalid("sheet sketch disappeared"))?;
            *slot = Arc::new(next);
        }
        Ok((out, solved))
    }
}

/// `followed`: the candidate is the original with its links moved to their edges, so the solve walks
/// from the stored state ([`crate::Document::solve_sketch`]'s `moved_from`), as a model sketch's does
/// after its links moved. An edit solves from where the edit put things.
fn solve_record(
    design: &crate::Document,
    owner: &Drawing,
    original: &SheetSketch,
    mut candidate: SheetSketch,
    followed: bool,
) -> Result<SolvedSheetSketch> {
    // Only the candidate is admitted before the solver sees its input-derived
    // indices. No link/pattern/offset or 3D path bypasses the existing checks.
    check_payload(&candidate)?;
    let names = parameter_names(&candidate.sketch)?;
    let mut values = if names.is_empty() {
        std::collections::BTreeMap::new()
    } else {
        require(owner.sources.len() == 1, || "sheet sketch parameters need the drawing's declared design source".into())?;
        let (values, errors) = design.param_values();
        for name in &names {
            if let Some(why) = errors.get(name) {
                return Err(invalid(format!("source parameter `{name}`: {why}")));
            }
            require(values.contains_key(name), || format!("sheet sketch: unknown source parameter `{name}`"))?;
        }
        values
    };
    // A sheet dimension owns its authored expression, not a model parameter. Keep
    // original source parameter values intact and add expression results under
    // their exact stored keys, which the shared sketch solver already consumes.
    // Mixed angle/length uses of an identical key would be ambiguous: refuse.
    let mut expression_kinds = std::collections::BTreeMap::new();
    for constraint in &candidate.sketch.constraints {
        let Some(expression) = &constraint.param else { continue };
        let is_angle = constraint.kind.is_angle();
        if let Some(previous) = expression_kinds.insert(expression.as_str(), is_angle) {
            require(previous == is_angle, || "one sheet expression cannot drive both lengths and angles".into())?;
        }
        if !values.contains_key(expression) {
            let kind = if is_angle { crate::expr::Kind::Angle } else { crate::expr::Kind::Length };
            let evaluated = crate::Document::eval_in(&values, expression, kind)?;
            let resolved = if is_angle { crate::expr::Value::angle(evaluated) } else { crate::expr::Value::length(evaluated) };
            values.insert(expression.clone(), resolved);
        }
    }
    let stored = original.sketch.driving_values();
    let report = design.solve_sketch(&values, &mut candidate.sketch, &stored, followed.then_some(&original.sketch))?;
    require(report.keeps_orientation(), || report.failure(|conflicts| format!("sheet sketch edit would conflict with {conflicts}")))?;
    check_budget(std::iter::once(&candidate))?;
    check_payload(&candidate)?;
    let sheet = owner.sketch_sheet(original).ok_or_else(|| invalid("its owner is not in this drawing"))?;
    Ok(SolvedSheetSketch { drawing: owner.id, sheet, id: original.id, sketch: candidate.sketch, report })
}

/// How a view sketch's link to a model edge stands with the model ([`crate::Document::follow_view_links`]),
/// in a drawing dimension's words: ok, ambiguous (a split edge's pieces), suppressed, failed, lost or
/// unmeasurable, with why.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewLinkState {
    pub link: String,
    pub status: Status,
}

/// A view sketch as its links read the model now ([`crate::Document::follow_view_links`]).
#[derive(Clone, Debug)]
pub struct FollowedSketch {
    pub sketch: u64,
    /// Each link and how it stands, in the sketch's order.
    pub links: Vec<ViewLinkState>,
    /// The sketch with each link's curves moved to its edge, a link that can't be read marked lost
    /// and kept where it was, solved again from where it was. `None` when every link reads as the
    /// record has it, or when its links' new places leave the sketch unsolvable: then it keeps its
    /// last solved state, and its next edit says why.
    pub moved: Option<Sketch>,
}

impl Drawing {
    /// Why a sketch on view `view` can't link to the model's edges, if it can't: the view isn't one
    /// of this drawing's or doesn't resolve, its kind draws no model edges
    /// ([`ViewKind::no_model_edges`]), it is a section view (its cut edges aren't read yet), or it
    /// draws another design's file. The one rule a link is made and followed by.
    pub fn no_view_links(&self, view: u64) -> Option<String> {
        let Some(record) = self.view(view) else { return Some(format!("the drawing has no view {}", crate::ids::encode(view))) };
        if let Some(why) = record.kind.no_model_edges() {
            return Some(why.into());
        }
        if matches!(record.kind, ViewKind::Section { .. }) {
            return Some("not supported yet: a link to a section view's edges".into());
        }
        match self.resolve_view(view) {
            Err(e) => Some(e.to_string()),
            Ok(resolved) if self.own_source() != resolved.source => {
                Some("not supported yet: a link to the edges of another design's file (#3890)".into())
            }
            Ok(_) => None,
        }
    }
}

impl crate::Document {
    /// Each of `sketches`, sketches of views of `drawing` (one of this design's drawings), with its
    /// links followed to their model edges as `model` has them: this design's model, or the copy a
    /// view draws from (an exploded, posed or configuration view's). Each link's curves move to where
    /// the view draws its edge, in the view plane's own coordinates ([`FollowedSketch::moved`]). A
    /// link whose edge is gone, split, seen end on, or on a view that can't hold links
    /// ([`Drawing::no_view_links`]) is marked lost and keeps its last curves: a sketch never fails for
    /// a link. Edge names are worked out once per body for the call. A sheet's sketch, one with no
    /// links and one the drawing doesn't have are left out.
    pub fn follow_view_links(&self, model: &crate::Model, drawing: &Drawing, sketches: &[u64]) -> Result<Vec<FollowedSketch>> {
        let mut lookup = Lookup::new(self, model);
        let records = sketches.iter().take(MAX_SHEET_SKETCHES).filter_map(|id| drawing.sheet_sketch(*id));
        Ok(records.filter_map(|record| self.followed(&mut lookup, drawing, record)).collect())
    }

    /// [`Self::follow_view_links`] for one sketch: `None` for a sheet's sketch or one with no links.
    fn followed(&self, lookup: &mut Lookup<'_>, drawing: &Drawing, record: &SheetSketch) -> Option<FollowedSketch> {
        let view = record.owner.view().filter(|_| !record.sketch.links.is_empty())?;
        let mut sketch = record.sketch.clone();
        let links = follow_links(lookup, drawing, view, &mut sketch);
        let moved = (sketch != record.sketch)
            .then(|| SheetSketch { id: record.id, owner: record.owner, name: record.name.clone(), sketch, format: record.format })
            .and_then(|candidate| solve_record(self, drawing, record, candidate, true).ok())
            .map(|solved| solved.sketch);
        Some(FollowedSketch { sketch: record.id, links, moved })
    }

    /// The curves model edge `edge` gives a sketch on view `view` of `drawing`, read on `model` (the
    /// model that view draws from) as its link follows it ([`Self::follow_view_links`]), in the view
    /// plane's own coordinates; or, when it gives none, how it stands and why. What Project in a
    /// view's sketch links.
    pub fn view_edge_curves(
        &self,
        model: &crate::Model,
        drawing: &Drawing,
        view: u64,
        edge: &ModelEdge,
    ) -> std::result::Result<Vec<solidcraft_sketch::LinkGeom>, Status> {
        let basis = view_basis(drawing, view)?;
        Lookup::new(self, model).view_edge(edge, &basis)
    }
}

/// The plane view `view` of `drawing` draws on, for its sketch's links, or why its sketch can hold
/// none ([`Drawing::no_view_links`]).
fn view_basis(drawing: &Drawing, view: u64) -> std::result::Result<cad_values::Plane, Status> {
    if let Some(why) = drawing.no_view_links(view) {
        return Err(Status::Unmeasurable(why));
    }
    drawing.resolve_view(view).map(|resolved| resolved.basis).map_err(|e| Status::Unmeasurable(e.to_string()))
}

/// Each link of `sketch`, a sketch of view `view` of `drawing`, followed to its edge through `lookup`:
/// its curves given by Sketch Project's update step ([`crate::project::link_curves_into`]), or, when
/// its edge can't be read, marked lost with its curves kept.
fn follow_links(lookup: &mut Lookup<'_>, drawing: &Drawing, view: u64, sketch: &mut Sketch) -> Vec<ViewLinkState> {
    let basis = view_basis(drawing, view);
    let links = sketch.links.clone();
    links
        .iter()
        .map(|link| {
            let read = basis.clone().and_then(|basis| {
                let edge =
                    ModelEdge::from_source(&link.source).ok_or_else(|| Status::Unmeasurable("a view sketch link names a model edge".into()))?;
                lookup.view_edge(&edge, &basis)
            });
            let status = match read {
                Ok(geom) => {
                    let mut warn = Vec::new();
                    let updated = crate::project::link_curves_into(sketch, link, geom, &[]);
                    match crate::project::said_link_update(sketch, link, updated, || link.source.describe(), false, &mut warn) {
                        Some(_) => Status::Ok,
                        None => Status::lost(warn.pop().unwrap_or_default()),
                    }
                }
                Err(status) => {
                    sketch.set_link_lost(&link.id, true);
                    status
                }
            };
            ViewLinkState { link: link.id.clone(), status }
        })
        .collect()
}

/// Names are collected after record admission, with cumulative expression work
/// bounded by the existing drawing byte ceiling. Literal expressions need no
/// source and keep the expression engine's paper-mm/degree defaults.
fn parameter_names(sketch: &Sketch) -> Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    let mut bytes = 0;
    for point in &sketch.points {
        if let Some(expressions) = &point.exprs {
            for expression in [&expressions.x, &expressions.y].into_iter().flatten() {
                charge(&mut bytes, expression.len(), MAX_DRAWING_BYTES, "expression text")?;
                names.extend(crate::expr::references(expression));
            }
        }
    }
    for constraint in &sketch.constraints {
        if let Some(name) = &constraint.param {
            require(constraint.kind.is_dimension(), || "only a sheet sketch dimension can refer to a source parameter".into())?;
            charge(&mut bytes, name.len(), MAX_DRAWING_BYTES, "expression text")?;
            names.extend(crate::expr::references(name));
        }
    }
    Ok(names)
}
