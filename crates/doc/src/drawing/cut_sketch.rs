//! A section view's cutting line as a sketch (#36887): lines on the plane of the view it is drawn on,
//! which dimensions, formulas and ties to the part's edges hold. The sketch is one of the drawing's
//! ([`super::SheetSketch::cuts`]), on the section's parent, and is never drawn on the sheet itself. The
//! section keeps its [`CuttingLine`], which is what is cut, drawn and exported: the line is worked out
//! from the sketch ([`line_from`]) when the sketch is finished and when the part moves what it is tied to.
//!
//! - The sketch's plain lines are the cutting line. Construction, centerlines and lines projected from
//!   the part only hold them.
//! - A line without a sketch gets one the first time it is edited as one ([`of_line`]), tied to nothing.
//! - A drag on the sheet moves the sketch's points with the line ([`moved_onto`]); a step put in or taken
//!   out makes its lines again and keeps what still fits ([`rebuilt`]).

use cad_geom::affine::direction_cosine;
use cad_geom::section_line::{chained, squared_up};
use cad_values::{Plane, Vec2};
use serde::{Deserialize, Serialize};
use solidcraft_geom::prelude::*;
use solidcraft_sketch::{ConstraintKind, CurveKind, Sketch};

use super::cutting_line::{ArrowSide, CuttingLine, MIN_LENGTH, SectionKind};
use crate::{DocError, Result};

/// How far apart the ends of two lines may be and still meet, and how far a corner may be from square, in
/// millimetres: more than a solve's rounding, less than anybody draws.
const MEET: f64 = MIN_LENGTH;
/// How far apart the points of two lines may be for them to be one line, in millimetres: a sketch solved
/// again where it was gives the line it gave, so nothing is cut again.
const SAME: f64 = 1e-7;

/// How a point of a new cutting line is held to a place on the part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hold {
    /// On it.
    On,
    /// Level with it on the view's plane.
    Level,
    /// Straight above or below it on the view's plane.
    Upright,
}

impl Hold {
    pub const ALL: [Hold; 3] = [Hold::On, Hold::Level, Hold::Upright];
}

/// The sketch of `line`: its points and its lines in order, each corner held square. Nothing else is held.
pub fn of_line(line: &CuttingLine) -> Result<Sketch> {
    let mut sketch = Sketch::new();
    let points = line.points().iter().map(|p| sketch.add_point(*p, None)).collect::<std::result::Result<Vec<_>, _>>()?;
    let lines = points.windows(2).map(|w| sketch.add_line_pts(w[0], w[1], None)).collect::<std::result::Result<Vec<_>, _>>()?;
    square(&mut sketch, line.kind(), &lines, |_| true)?;
    Ok(sketch)
}

/// Holds each corner between two of `lines`, a cutting line's of `kind` in order, square, where one of the
/// two is `new`. An aligned line's arms meet at any angle.
fn square(sketch: &mut Sketch, kind: SectionKind, lines: &[usize], new: impl Fn(usize) -> bool) -> Result<()> {
    if kind == SectionKind::Aligned {
        return Ok(());
    }
    for pair in lines.windows(2).filter(|pair| pair.iter().any(|line| new(*line))) {
        sketch.add_constraint(ConstraintKind::Perpendicular { a: pair[0], b: pair[1] }, None)?;
    }
    Ok(())
}

/// The sketch's plain lines end to end: each one's place among its curves with its two points, walked the
/// way `was` runs, and where the run's points are.
struct Run {
    lines: Vec<(usize, [usize; 2])>,
    points: Vec<Vec2>,
}

impl Run {
    fn of(sketch: &Sketch, was: &CuttingLine) -> Result<Run> {
        let mut own = Vec::new();
        for (i, curve) in sketch.curves.iter().enumerate().filter(|(_, c)| !c.construction && !c.centerline && !c.infinite && c.link.is_none()) {
            let CurveKind::Line { a, b } = curve.kind else {
                return Err(DocError::Invalid("a cutting line is made of straight lines: make any other curve construction".into()));
            };
            own.push((i, [a, b]));
        }
        if own.is_empty() {
            return Err(DocError::Invalid("the sketch has no line to cut along".into()));
        }
        let at = |i: usize| sketch.point(i).ok_or_else(|| DocError::Invalid("a line of the sketch has no such point".into()));
        let pieces = own.iter().map(|(_, [a, b])| Ok([at(*a)?, at(*b)?])).collect::<Result<Vec<[Vec2; 2]>>>()?;
        let apart = || DocError::Invalid("a cutting line's lines join end to end in one run that never branches or closes".into());
        let walked = chained(&pieces, MEET).ok_or_else(apart)?;
        let mut lines = Vec::with_capacity(walked.len());
        for (piece, back) in walked {
            let &(line, [a, b]) = own.get(piece).ok_or_else(apart)?;
            lines.push((line, if back { [b, a] } else { [a, b] }));
        }
        let mut run = Run { lines, points: Vec::new() };
        run.read(&at)?;
        if run.runs_back(was) {
            run.lines.reverse();
            run.lines.iter_mut().for_each(|(_, ends)| ends.reverse());
            run.read(&at)?;
        }
        Ok(run)
    }

    /// Reads where its points are: the first line's first end, then each line's other end.
    fn read(&mut self, at: impl Fn(usize) -> Result<Vec2>) -> Result<()> {
        let first = self.lines.first().map(|(_, [a, _])| *a);
        self.points = first.into_iter().chain(self.lines.iter().map(|(_, [_, b])| *b)).map(at).collect::<Result<_>>()?;
        Ok(())
    }

    /// Whether it runs, from its first point to its last, more against the way `was` does than along it:
    /// the side its arrows are on is told by that way.
    fn runs_back(&self, was: &CuttingLine) -> bool {
        let way = |points: &[Vec2]| Some(*points.last()? - *points.first()?).map(|d| [d.x, d.y, 0.0]);
        way(&self.points).zip(way(was.points())).and_then(|(now, was)| direction_cosine(now, was)).is_some_and(|cos| cos < 0.0)
    }

    /// The sketch points at its point `k`: the end of the line before and the start of the line after, one
    /// point when they share it.
    fn at(&self, k: usize) -> impl Iterator<Item = usize> + '_ {
        let before = k.checked_sub(1).and_then(|before| self.lines.get(before)).map(|(_, [_, b])| *b);
        before.into_iter().chain(self.lines.get(k).map(|(_, [a, _])| *a))
    }
}

/// The cutting line `sketch` draws, in place of `was`: one line for a full section, two square to each
/// other for a half one, more for an offset one, with the arrows on the side that keeps the section looking the way it
/// did (a half line turns away from its arrows, so its turn may say otherwise). `was` itself when the
/// sketch draws it where it was. Refused, in the words the sketch's Finish shows, for lines that make no
/// cutting line.
pub fn line_from(sketch: &Sketch, was: &CuttingLine) -> Result<CuttingLine> {
    let Run { lines, points } = Run::of(sketch, was)?;
    let kind = match lines.len() {
        1 => SectionKind::Full,
        2 => SectionKind::Half,
        _ => SectionKind::Offset,
    };
    let points = squared_up(&points, MEET);
    let made = CuttingLine::new(kind, points.clone(), was.arrows());
    let other = |why| if kind == SectionKind::Half { CuttingLine::new(kind, points, was.arrows().other()).map_err(|_| why) } else { Err(why) };
    let made = made.or_else(other)?;
    Ok(if same(&made, was) { was.clone() } else { made })
}

/// Whether two cutting lines are one: the same kind, arrows and points.
pub fn same(a: &CuttingLine, b: &CuttingLine) -> bool {
    let near = |(p, q): (&Vec2, &Vec2)| p.dist(*q) <= SAME;
    a.kind() == b.kind() && a.arrows() == b.arrows() && a.points().len() == b.points().len() && a.points().iter().zip(b.points()).all(near)
}

/// `sketch`, which draws `was`, with its points where `to` has them, for the solver to say whether what
/// holds them allows it. A point that is the part's own stays. None when `to` has more or fewer points.
pub fn moved_onto(sketch: &Sketch, was: &CuttingLine, to: &CuttingLine) -> Option<Sketch> {
    let run = Run::of(sketch, was).ok().filter(|run| run.points.len() == to.points().len())?;
    let mut moved = sketch.clone();
    for (k, p) in to.points().iter().enumerate() {
        for i in run.at(k) {
            if let Some(point) = moved.points.get_mut(i).filter(|point| !point.fixed && point.link.is_none()) {
                point.pos = *p;
            }
        }
    }
    Some(moved)
}

/// `sketch`, which draws `was`, made to draw `to`, which has other points: a step put in or taken out, a full
/// line made a half one. A line and a point that `to` still has stay, with all that holds them; every other
/// line is made again, and a line that was held level or upright still is. With it, how many of the user's dimensions and ties went with a line or a point
/// that is gone.
pub fn rebuilt(sketch: &Sketch, was: &CuttingLine, to: &CuttingLine) -> Result<(Sketch, usize)> {
    let run = Run::of(sketch, was)?;
    let mut made = sketch.clone();
    // Each point of `to`, as the one of the old line there, or a new one.
    let old: Vec<Option<usize>> = to.points().iter().map(|p| run.points.iter().position(|q| q.dist(*p) <= SAME)).collect();
    let mut points = Vec::with_capacity(old.len());
    for (p, at) in to.points().iter().zip(&old) {
        let kept = at.and_then(|k| run.at(k).last());
        points.push(match kept {
            Some(point) => point,
            None => made.add_point(*p, None)?,
        });
    }
    let (mut lines, mut kept) = (Vec::new(), Vec::new());
    for (ends, at) in points.windows(2).zip(old.windows(2)) {
        let stays = match at {
            [Some(a), Some(b)] if *b == a + 1 => run.lines.get(*a).map(|(line, _)| *line),
            _ => None,
        };
        kept.extend(stays);
        lines.push(match stays {
            Some(line) => line,
            None => made.add_line_pts(ends[0], ends[1], None)?,
        });
    }
    let ours = |kind: &ConstraintKind| {
        !matches!(
            kind,
            ConstraintKind::Perpendicular { .. }
                | ConstraintKind::Parallel { .. }
                | ConstraintKind::Horizontal { .. }
                | ConstraintKind::Vertical { .. }
        )
    };
    let held = |sketch: &Sketch| sketch.constraints.iter().filter(|c| ours(&c.kind)).count();
    let before = held(&made);
    let first_new = sketch.curves.len();
    square(&mut made, to.kind(), &lines, |line| line >= first_new)?;
    let gone: Vec<usize> = run.lines.iter().map(|(line, _)| *line).filter(|line| !kept.contains(line)).collect();
    made.remove_curves(&gone);
    let level =
        |sketch: &Sketch| sketch.constraints.iter().any(|c| matches!(c.kind, ConstraintKind::Horizontal { .. } | ConstraintKind::Vertical { .. }));
    if level(sketch) && !level(&made) {
        keep_way(&mut made, to)?;
    }
    let gone = before.saturating_sub(held(&made));
    Ok((made, gone))
}

/// `sketch` on the plane of a view that was seen on `was` and is now seen on `now`, parallel to it: every
/// point where it is in the model, as the cutting line's own go ([`CuttingLine::carried`]).
pub fn carried(sketch: &Sketch, was: &Plane, now: &Plane) -> Sketch {
    let mut turned = sketch.clone();
    // The first point is the sketch's fixed origin.
    for point in turned.points.iter_mut().skip(1) {
        point.pos = now.to_local(was.to_world(point.pos));
    }
    turned
}

/// Holds point `point` of `line`, which `sketch` draws, to the sketch's point `to`, a place on the part.
pub fn tie(sketch: &mut Sketch, line: &CuttingLine, point: usize, hold: Hold, to: usize) -> Result<()> {
    let p = Run::of(sketch, line)?.at(point).next();
    let p = p.ok_or_else(|| DocError::Invalid(format!("the cutting line has no point {point}")))?;
    let kind = match hold {
        Hold::On => ConstraintKind::Coincident { p, q: to },
        Hold::Level => ConstraintKind::HorizontalPoints { p, q: to },
        Hold::Upright => ConstraintKind::VerticalPoints { p, q: to },
    };
    sketch.add_constraint(kind, None)?;
    Ok(())
}

/// Holds the first leg of `line`, which `sketch` draws, level or upright when it was drawn so, for a line
/// tied to the part at one end only: it moves with the part and keeps its way.
pub fn keep_way(sketch: &mut Sketch, line: &CuttingLine) -> Result<()> {
    let run = Run::of(sketch, line)?;
    let (Some((l, _)), [a, b, ..]) = (run.lines.first(), run.points.as_slice()) else { return Ok(()) };
    let way = *b - *a;
    let kind = match (way.y.abs() <= SAME, way.x.abs() <= SAME) {
        (true, false) => ConstraintKind::Horizontal { l: *l },
        (false, true) => ConstraintKind::Vertical { l: *l },
        _ => return Ok(()),
    };
    sketch.add_constraint(kind, None)?;
    Ok(())
}

/// Whether what a cutting line is tied to is gone: an edge its sketch is linked to is lost.
pub fn is_lost(sketch: &Sketch) -> bool {
    sketch.links.iter().any(|link| link.lost)
}

/// Whether a dimension or a point of `sketch` is a formula or a number typed, which a parameter can change.
pub fn has_formulas(sketch: &Sketch) -> bool {
    sketch.constraints.iter().any(|c| c.param.is_some()) || sketch.points.iter().any(|p| p.exprs.is_some())
}

/// Whether a change of the design can move the line `sketch` draws: it is linked to an edge or has a formula.
pub fn follows(sketch: &Sketch) -> bool {
    !sketch.links.is_empty() || has_formulas(sketch)
}

#[cfg(test)]
#[path = "cut_sketch_tests.rs"]
mod tests;
