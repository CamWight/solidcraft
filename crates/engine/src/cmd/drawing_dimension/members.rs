//! `drawing.dimension.detach` and `drawing.dimension.join` (#36966): one of a set's numbers taken out as a
//! dimension of its own, and one put back among a set's. Every number keeps its value and its sign, and the
//! one that moves keeps the set's origin and direction, so joining what was taken out draws the sheet as it
//! was. An ordinate set's numbers all stay in place. A baseline set's nearest number does, and as its lines
//! close up, one taken out from between two goes to the line the set leaves free, its outermost, where nothing
//! lies over it. Each is one undo step.

use std::sync::Arc;

use serde_json::Value;
use solidcraft_doc::drawing::dimension::{
    CentreEnd, Dimension, DimensionKind, ModelPoint, Resolved, SetKind, SetLook, Status, TextPlace, check_set_targets,
};
use solidcraft_doc::drawing::line_maths::{LineCoords, side_of};
use solidcraft_doc::drawing::measure::{self, LinearDirection, Reading, kept_line};
use solidcraft_doc::drawing::{Drawing, OnSheet};
use solidcraft_doc::ids;
use solidcraft_geom::EPS;
use solidcraft_geom::prelude::*;

use super::{DimensionDrag, Ready, answer, no_dimension, origin_of, targets_of};
use crate::drawing_dimension_paper::{Drag, baseline_offsets};
use crate::params::bad;
use crate::schema::drawing_dimension::{DetachParams, DetachResult, JoinParams};
use crate::{EngineError, Result, Session};

pub(super) const DETACH: &str = "drawing.dimension.detach";
pub(super) const JOIN: &str = "drawing.dimension.join";

/// How far from parallel two lines are the same direction to join a dimension: the sine of the angle.
const SAME_WAY: f64 = 1e-9;

/// What of a dimension stays where it is as its targets change.
#[derive(Clone, Copy)]
enum Held {
    /// Its line, by the point a drag holds it by ([`DimensionDrag`]'s grip).
    Line(Drag),
    /// A baseline set's line of one target, by the target's number after the change, and the offset that line
    /// had ([`baseline_offsets`]).
    Target(usize, f64),
}

pub(super) fn detach(s: &mut Session, p: &Value) -> Result<Value> {
    let request: DetachParams = crate::schema::read(DETACH, p)?;
    let (id, number) = (request.dimension.0, request.target);
    let open = s.drawing(DETACH)?.clone();
    let set = open.dimension(id).ok_or_else(|| no_dimension(DETACH, id))?;
    let (Some(kind), Some(origin)) = (set.kind.set(), origin_of(&set.kind)) else {
        return Err(bad(DETACH, "only one of a baseline or an ordinate set's numbers is taken out"));
    };
    let mut targets = targets_of(&set.kind).to_vec();
    if number >= targets.len() {
        return Err(bad(DETACH, format!("`target` numbers this set's targets, 0 to {}", targets.len().saturating_sub(1))));
    }
    let target = targets.remove(number);
    check_set_targets(kind, targets.len()).map_err(|_| {
        bad(
            DETACH,
            match kind {
                SetKind::Baseline => "a baseline set keeps two numbers or more: with one taken out this one would have only one left",
                SetKind::Ordinate => "it is the set's only number: there is nothing to take it out of",
            },
        )
    })?;
    let was = DimensionDrag::of(s, &open, id, DETACH)?;
    readable(&was.ready.read, DETACH)?;
    let direction = way(&open, set, &was.ready.read).ok_or_else(|| bad(DETACH, "the set has no direction on its view"))?;
    let line = was.grip.as_ref().ok().copied().map(Held::Line);
    let value = |number: usize| was.ready.read.members.get(number).map_or(0.0, |member| member.measured.value);
    // Those that stay, by their number after it.
    let witness = (0..targets.len()).map(|n| (n, value(n + usize::from(n >= number)))).find(|(_, value)| value.abs() > EPS);

    let mut staged = Drawing::clone(&open);
    let loose = staged.allocate_id(&mut s.ids).map_err(|e| bad(DETACH, e.to_string()))?;
    // The new dimension, and what of the set and of it stays where it is.
    let (alone, offset_mm, set_look, sign, held, its) = match kind {
        SetKind::Ordinate => {
            let alone = DimensionKind::Ordinate { origin: origin.clone(), targets: vec![target], direction, grows: super::grows_of(&set.kind) };
            let look = SetLook { origin_hidden: true, ..set.set_look };
            (alone, set.offset_mm, look, Some((0, value(number))), line, line)
        }
        SetKind::Baseline => {
            let lines = offsets(&was.ready);
            let stays = lines.iter().find(|(n, _)| *n != number).map(|&(n, offset)| Held::Target(n - usize::from(n > number), offset));
            let offset = lines.iter().position(|(n, _)| *n == number).map_or(set.offset_mm, |rank| {
                // Its own line where the set leaves that free: the nearest one's, and the outermost.
                let out = if rank == 0 { 0 } else { lines.len() - 1 - rank };
                let own = lines.get(rank).map_or(set.offset_mm, |(_, offset)| *offset);
                own + side_of(set.offset_mm) * was.ready.size.line_spacing_mm * out as f64
            });
            (between(origin, &target, direction), offset, set.set_look, None, stays, None)
        }
    };
    let alone = Dimension { id: loose, kind: alone, offset_mm, text: TextPlace::Centred, last_good: None, from_model: None, set_look, ..set.clone() };
    staged.add_dimensions([Arc::new(alone)]);
    retarget(&mut staged, id, targets, direction);
    settle(s, &mut staged, id, witness, held.as_slice(), DETACH)?;
    settle(s, &mut staged, loose, sign, its.as_slice(), DETACH)?;
    let made = [id, loose].map(|id| staged.dimensions.iter().find(|d| d.id == id).cloned());
    let [Some(set_now), Some(alone)] = made else { return Err(no_dimension(DETACH, id)) };
    s.dimension_values.take_over(&open, set);
    s.edit_drawing(DETACH, |d| {
        put(d, set_now);
        d.add_dimensions([alone]);
        Ok(())
    })?;
    let reply = DetachResult { dimension: ids::encode(id), detached: ids::encode(loose), param_warnings: Vec::new() };
    serde_json::to_value(reply).map_err(|e| EngineError::Other(e.to_string()))
}

pub(super) fn join(s: &mut Session, p: &Value) -> Result<Value> {
    let request: JoinParams = crate::schema::read(JOIN, p)?;
    let (id, joined) = (request.set.0, request.dimension.0);
    let open = s.drawing(JOIN)?.clone();
    let set = open.dimension(id).ok_or_else(|| no_dimension(JOIN, id))?;
    let loose = open.dimension(joined).ok_or_else(|| no_dimension(JOIN, joined))?;
    let (Some(kind), Some(origin)) = (set.kind.set(), origin_of(&set.kind)) else {
        return Err(bad(JOIN, "`set` is a baseline or an ordinate set"));
    };
    if id == joined {
        return Err(bad(JOIN, "a set doesn't join itself"));
    }
    if set.view != loose.view {
        return Err(bad(JOIN, "the two are on different views"));
    }
    if loose.override_text.is_some() {
        return Err(bad(JOIN, "it shows a text of its own, which a set's number doesn't: clear its override text first"));
    }
    let given = points_from(kind, origin, &loose.kind).map_err(|why| bad(JOIN, why))?;
    let on_it = |c: &solidcraft_doc::drawing::gdt::Controls| c.dimension() == Some(joined);
    if open.feature_frames.iter().any(|f| on_it(&f.controls)) || open.datum_features.iter().any(|f| on_it(&f.controls)) {
        return Err(bad(JOIN, "a feature control frame or a datum stands on that dimension, and a set's number holds none: move it off first"));
    }
    let was = DimensionDrag::of(s, &open, id, JOIN)?;
    let other = Ready::of(s, &open, joined, JOIN)?;
    readable(&was.ready.read, JOIN)?;
    readable(&other.read, JOIN)?;
    let no_way = || bad(JOIN, "it has no direction on its view");
    let direction = way(&open, set, &was.ready.read).ok_or_else(no_way)?;
    let theirs = way(&open, loose, &other.read).ok_or_else(no_way)?;
    let line = |direction| LineCoords::forward(direction, Vec2::X).map(|coords| coords.unit);
    if !line(direction).zip(line(theirs)).is_some_and(|(a, b)| a.cross(b).abs() <= SAME_WAY) {
        return Err(bad(JOIN, "it measures along another direction than the set"));
    }
    let own = targets_of(&set.kind);
    let new: Vec<ModelPoint> = given.into_iter().filter(|point| point != origin && !own.contains(point)).collect();
    if new.is_empty() {
        return Err(bad(JOIN, "the set already has that number"));
    }
    let targets = [own, new.as_slice()].concat();
    check_set_targets(kind, targets.len()).map_err(|why| bad(JOIN, why.to_string()))?;
    let witness = was.ready.read.members.iter().map(|member| member.measured.value).enumerate().find(|(_, value)| value.abs() > EPS);
    // The set's line stays, a baseline set's nearest one; or the new number's own, when it is the nearest
    // now and stands nearer in than the set did.
    let mut held: Vec<Held> = was.grip.as_ref().ok().copied().map(Held::Line).into_iter().collect();
    let least = was.ready.read.members.iter().map(|member| member.measured.value).fold(f64::INFINITY, f64::min);
    let nearest = other.read.measured.is_some_and(|measured| measured.value < least);
    if kind == SetKind::Baseline && new.len() == 1 && loose.kind.set().is_none() && nearest {
        held.push(Held::Target(own.len(), loose.offset_mm));
    }

    let gone = OnSheet { dimensions: vec![joined], ..OnSheet::default() };
    let mut staged = Drawing::clone(&open);
    staged.remove_objects(&gone);
    retarget(&mut staged, id, targets, direction);
    settle(s, &mut staged, id, witness, &held, JOIN)?;
    let set_now = staged.dimensions.iter().find(|d| d.id == id).cloned().ok_or_else(|| no_dimension(JOIN, id))?;
    s.dimension_values.take_over(&open, set);
    s.edit_drawing(JOIN, |d| {
        d.remove_objects(&gone);
        put(d, set_now);
        Ok(())
    })?;
    answer(s, JOIN, id)
}

/// A baseline set's targets, nearest first, each with its line's offset ([`baseline_offsets`]).
fn offsets(set: &Ready) -> Vec<(usize, f64)> {
    let Ready { dimension, read, on, size, .. } = set;
    baseline_offsets(dimension, read, &on.frame, on.rotation, on.breaks.as_ref(), *size).unwrap_or_default()
}

/// Refuses, for `cmd`, a dimension that doesn't read its own number now: where its numbers and its line
/// stand is what a change keeps.
fn readable(read: &Resolved, cmd: &str) -> Result<()> {
    if read.status == Status::Ok { Ok(()) } else { Err(bad(cmd, "it isn't found on the model now: repair it first")) }
}

/// The direction `dimension` of `d`, read as `read`, measures along on its view: an aligned one's own line
/// as it stands, so that taking a point out or adding one doesn't turn it.
fn way(d: &Drawing, dimension: &Dimension, read: &Resolved) -> Option<LinearDirection> {
    let basis = d.resolve_view(dimension.view).ok()?.basis;
    let direction = match &dimension.kind {
        DimensionKind::Centres { direction, .. } => *direction,
        kind => kind.direction()?,
    };
    match (direction, dimension.kind.set()) {
        (_, Some(set)) => Some(kept_line(&basis, &read.points, direction, set).unwrap_or(direction)),
        (LinearDirection::Aligned, None) => {
            let [a, b, ..] = read.points.as_slice() else { return None };
            measure::axis(direction, basis.dir_to_local(*b - *a)).ok().map(LinearDirection::Along)
        }
        (_, None) => Some(direction),
    }
}

/// One of a baseline set's numbers as a dimension of its own: a linear one, or one between centres when an
/// end is a centre annotation, which a linear one doesn't name.
fn between(origin: &ModelPoint, target: &ModelPoint, direction: LinearDirection) -> DimensionKind {
    let reading = Reading::Projected;
    if ![origin, target].iter().any(|point| matches!(point, ModelPoint::Centre(_))) {
        return DimensionKind::Linear { a: origin.clone(), b: target.clone(), direction, reading };
    }
    let end = |point: &ModelPoint| match point {
        ModelPoint::Centre(centre) => CentreEnd::from(centre),
        point => CentreEnd::Point(point.clone()),
    };
    DimensionKind::Centres { a: end(origin), b: end(target), direction, reading }
}

/// The points `loose` would give a set of `kind` measured from `origin`, or why it gives none: [`between`]
/// the other way round, and every target of another set of that kind.
fn points_from(kind: SetKind, origin: &ModelPoint, loose: &DimensionKind) -> std::result::Result<Vec<ModelPoint>, &'static str> {
    let ends = match (kind, loose) {
        (_, loose) if loose.set() == Some(kind) => {
            let same = origin_of(loose) == Some(origin);
            return if same { Ok(targets_of(loose).to_vec()) } else { Err(OTHER_ORIGIN) };
        }
        (SetKind::Ordinate, _) => return Err("an ordinate set takes a number of another ordinate dimension"),
        (SetKind::Baseline, DimensionKind::Linear { a, b, reading: Reading::Projected, .. }) => [Some(a.clone()), Some(b.clone())],
        (SetKind::Baseline, DimensionKind::Centres { a, b, reading: Reading::Projected, .. }) => [a, b].map(|end| match end {
            CentreEnd::Point(point) => Some(point.clone()),
            end => end.point().map(ModelPoint::Centre),
        }),
        (SetKind::Baseline, _) => {
            return Err("a baseline set takes a linear dimension between two points, read as the view shows it, or another baseline set");
        }
    };
    let [Some(a), Some(b)] = ends else { return Err("a set measures between points, not to a line") };
    match (a == *origin, b == *origin) {
        (true, _) => Ok(vec![b]),
        (_, true) => Ok(vec![a]),
        _ => Err(OTHER_ORIGIN),
    }
}

/// The sets of `d` that dimension `id` can go into as far as the drawing itself says: of its view, measured
/// from the origin it is measured from. [`join`] reads the model too, for its direction.
pub fn sets_to_join(d: &Drawing, id: u64) -> Vec<u64> {
    let Some(loose) = d.dimension(id) else { return Vec::new() };
    let takes = |set: &Dimension| {
        let (Some(kind), Some(origin)) = (set.kind.set(), origin_of(&set.kind)) else { return false };
        set.id != id && set.view == loose.view && points_from(kind, origin, &loose.kind).is_ok()
    };
    d.dimensions.iter().filter(|set| takes(set)).map(|set| set.id).collect()
}

/// Why a dimension from another point doesn't join a set.
const OTHER_ORIGIN: &str = "it isn't measured from the set's origin";

/// Gives set `id` of `d` new `targets` along `direction`.
fn retarget(d: &mut Drawing, id: u64, targets: Vec<ModelPoint>, direction: LinearDirection) {
    let set = d.dimension_index(id).and_then(|at| d.dimensions.get_mut(at)).map(Arc::make_mut);
    if let Some(DimensionKind::Baseline { targets: own, direction: along, .. } | DimensionKind::Ordinate { targets: own, direction: along, .. }) =
        set.map(|set| &mut set.kind)
    {
        (*own, *along) = (targets, direction);
    }
}

/// Reads dimension `id` of `d` as it is staged, refused for `cmd` when its view can't measure it, and
/// puts it where it was: the one of `held` that keeps it nearest in, on the same side, in its place, and its
/// numbers growing the way they grew, `sign` being one of them by its number and what it read before.
fn settle(s: &Session, d: &mut Drawing, id: u64, sign: Option<(usize, f64)>, held: &[Held], cmd: &'static str) -> Result<()> {
    let ready = Ready::of(s, d, id, cmd)?;
    match &ready.read.status {
        Status::Unmeasurable(why) | Status::Lost(why, _) => return Err(bad(cmd, why.clone())),
        _ => {}
    }
    // A number whose target a break takes out would be a dimension with no place on its view.
    crate::cmd::drawing_break::check_dimension_anchors(d, &ready.dimension, &ready.read, cmd)
        .map_err(|_| bad(cmd, "a break in its view takes out what it measures"))?;
    let now = |number: usize| ready.read.members.get(number).map_or(0.0, |member| member.measured.value);
    let turned = sign.is_some_and(|(number, before)| now(number) * before < 0.0);
    let stands = ready.dimension.offset_mm;
    let kept = held.iter().filter_map(|held| match *held {
        Held::Line(line) => ready.at(line, None).ok().map(|(offset, _)| offset),
        Held::Target(number, was) => offsets(&ready).iter().find(|(n, _)| *n == number).map(|(_, now)| stands + (was - now)),
    });
    let offset_mm = kept.filter(|offset| side_of(*offset) == side_of(stands)).min_by(|a, b| a.abs().total_cmp(&b.abs()));
    if let Some(dimension) = d.dimension_index(id).and_then(|at| d.dimensions.get_mut(at)).map(Arc::make_mut) {
        dimension.set_look.reversed ^= turned;
        if let Some(offset_mm) = offset_mm {
            dimension.offset_mm = offset_mm;
        }
    }
    Ok(())
}

/// Puts `dimension` in place of the one of its id.
fn put(d: &mut Drawing, dimension: Arc<Dimension>) {
    if let Some(slot) = d.dimension_index(dimension.id).and_then(|at| d.dimensions.get_mut(at)) {
        *slot = dimension;
    }
}
