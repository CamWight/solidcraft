//! Strokes on paper joined end to end, so that where two of them meet at a corner they are drawn
//! as one path with a mitred join: which ends meet, which pairs join and the order of each joined
//! path, read from the strokes' ends alone (each end's point and the stroke's direction there, as
//! `[x, y]`). Also the corners of a line that a stroker with no mitre limit of its own has to draw
//! by hand ([`corners`]).
//!
//! The joining rule ([`chains`]):
//! - Two ends meet when they are at most `tolerance` apart, measured as
//!   [`Vec2Geom::dist`] measures it, so the pieces of a joined path meet as a stroke's own do.
//! - Two strokes may join only when their `key`s are equal (the caller's choice of what may join:
//!   one group, one run of strokes, one width, solid) and both are smooth ([`smooth`]: no turn of
//!   their own sharper than 30°). A joined path's only sharp joins are then the corners where its
//!   strokes meet.
//! - A pair joins only where its corner can be mitred within [`MITRE_LIMIT`]. Past it, and where
//!   two strokes lie back over each other, both ends stay as they are.
//! - Where three or more ends meet, the straightest pair joins first, then the straightest of
//!   those left, each by the same test: at a T the bar's two halves join and the stem stays free.
//!   Equally straight pairs go to the lowest ends.
//! - A stroke never joins itself. An end with more than [`MAX_ENDS_NEAR`] other ends near it joins
//!   nothing, which bounds the work where many strokes end at one point.
//! - Each chain is walked from the far end behind its lowest stroke, through that stroke the way
//!   it runs, to the far end ahead. A chain that comes back to its lowest stroke is closed. Chains
//!   come out in the order of their lowest stroke, so nothing depends on a hash's order.
//!
//! Cost: the ends go into a hash of cells 4 × `tolerance` wide, once each; each end is looked for
//! in its own cell and the eight round it; then the pairs found are sorted, at most
//! [`MAX_ENDS_NEAR`] for each end. O(n log n) time and O(n) memory for n strokes.

use cad_values::{Seg2, Vec2};

use crate::hash::BitsMap;
use crate::profile::Seg2Geom;
use crate::vec_geom::{EPS, Vec2Geom};

/// The longest mitre, in line widths, a join may have: SVG's default `stroke-miterlimit`, and what
/// the PDF and PNG writers set, so every format mitres the same corners.
pub const MITRE_LIMIT: f64 = 4.0;

/// The cosine of the sharpest turn mitred within [`MITRE_LIMIT`]. A turn θ's mitre is
/// 1 / cos(θ / 2) widths long, at most the limit L while cos θ = 2 cos²(θ / 2) − 1 is at least
/// 2 / L² − 1: −7/8, a turn of about 151.04°.
pub const MITRE_COS: f64 = 2.0 / (MITRE_LIMIT * MITRE_LIMIT) - 1.0;

/// The cosine of the sharpest turn a smooth stroke makes between its own pieces: 30°, where a
/// mitre is 3.5% of the half width longer than a round join (the sheet page's same bound).
pub const SMOOTH_TURN_COS: f64 = 0.866;

/// The cosine of the gentlest turn [`corners`] lists: 60°, well clear of the 90° past which egui
/// cuts a mitre off, where floats can land either side.
pub const CORNER_TURN_COS: f64 = 0.5;

/// The most other ends an end may have near it (in its cell and the eight round it) and still
/// join.
pub const MAX_ENDS_NEAR: usize = 16;

/// One stroke's two ends: each end's point and the stroke's direction there, the way the stroke
/// runs. A direction need not be a unit: one with no length (or not a number) never joins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokeEnds {
    /// Strokes join only when their keys are equal.
    pub key: u64,
    /// Where the stroke starts.
    pub start: [f64; 2],
    /// The stroke's direction at its start.
    pub start_dir: [f64; 2],
    /// Where the stroke ends.
    pub end: [f64; 2],
    /// The stroke's direction at its end.
    pub end_dir: [f64; 2],
    /// Whether the stroke has no turn of its own sharper than 30° ([`smooth`]): only smooth
    /// strokes join.
    pub smooth: bool,
}

/// Strokes joined end to end, in the order a path runs through them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chain {
    /// Each stroke, by its index in the input, with whether the path runs against its own way.
    pub strokes: Vec<(usize, bool)>,
    /// Whether the last stroke's end joins the first stroke's start.
    pub closed: bool,
}

/// Whether a stroke along `path` turns no sharper than 30° ([`SMOOTH_TURN_COS`]) where one piece
/// meets the next. A piece's own turns aren't read.
#[must_use]
pub fn smooth(path: &[Seg2]) -> bool {
    path.iter()
        .zip(path.iter().skip(1))
        .all(|(a, b)| a.end_tangent().dot(b.start_tangent()) >= SMOOTH_TURN_COS)
}

/// The chains `strokes` join into by the module's rule, ends meeting within `tolerance` (above 0
/// and finite, or nothing joins). A stroke that joins nothing is in no chain.
#[must_use]
pub fn chains(strokes: &[StrokeEnds], tolerance: f64) -> Vec<Chain> {
    let partner = pairs(strokes, tolerance);
    let mut taken = vec![false; strokes.len()];
    let mut out = Vec::new();
    for i in 0..strokes.len() {
        let joined = |e: usize| partner.get(e).is_some_and(Option::is_some);
        if !(joined(2 * i) || joined(2 * i + 1)) {
            continue;
        }
        match taken.get_mut(i) {
            Some(t) if !*t => *t = true,
            _ => continue,
        }
        let (ahead, closed) = walk(&partner, &mut taken, 2 * i + 1, i);
        let behind = if closed {
            Vec::new()
        } else {
            walk(&partner, &mut taken, 2 * i, i).0
        };
        // Behind `i` the walk ran away from it: turned round, it runs into `i`.
        let mut path: Vec<(usize, bool)> = behind.into_iter().rev().map(|(k, r)| (k, !r)).collect();
        path.push((i, false));
        path.extend(ahead);
        out.push(Chain {
            strokes: path,
            closed,
        });
    }
    out
}

/// End `e`'s point and its stroke's unit direction out of the stroke there (along the stroke at
/// its end, against it at its start), with the stroke. End `2 i` is stroke `i`'s start and
/// `2 i + 1` its end. `None` when there is no such end or its direction has no length.
fn end_of(strokes: &[StrokeEnds], e: usize) -> Option<(Vec2, Vec2, &StrokeEnds)> {
    let s = strokes.get(e / 2)?;
    let (at, out) = if e & 1 == 0 {
        (s.start, -Vec2::from(s.start_dir))
    } else {
        (s.end, Vec2::from(s.end_dir))
    };
    Some((Vec2::from(at), out.normalized()?, s))
}

/// Each end's partner by the module's rule: the end it joins, if any, indexed as [`end_of`] reads.
fn pairs(strokes: &[StrokeEnds], tolerance: f64) -> Vec<Option<usize>> {
    let ends = strokes.len().saturating_mul(2);
    let mut partner = vec![None; ends];
    if !(tolerance > 0.0 && tolerance.is_finite()) {
        return partner;
    }
    let size = 4.0 * tolerance;
    // An end's cell: none for a point that is not a number or too far out for a cell's index, so
    // it never meets anything.
    let cell = |p: Vec2| {
        let (x, y) = ((p.x / size).floor(), (p.y / size).floor());
        (x.abs() < 1e18 && y.abs() < 1e18).then_some((x as i64, y as i64))
    };
    let joinable = |e: usize| {
        end_of(strokes, e)
            .filter(|(_, _, s)| s.smooth)
            .and_then(|(p, out, s)| Some((p, out, s.key, cell(p)?)))
    };
    let mut cells: BitsMap<(i64, i64), Vec<usize>> = BitsMap::default();
    for e in 0..ends {
        if let Some((.., c)) = joinable(e) {
            cells.entry(c).or_default().push(e);
        }
    }
    // The ends in a cell and the eight round it (the end itself among them).
    let cells = &cells;
    let near = move |(x, y): (i64, i64)| {
        (-1..=1)
            .flat_map(move |dx| (-1..=1).map(move |dy| (x + dx, y + dy)))
            .filter_map(move |c| cells.get(&c))
            .flatten()
            .copied()
    };
    // Every pair of ends that may join, with the cosine of its turn: a straight run on is 1.
    let mut found: Vec<(f64, usize, usize)> = Vec::new();
    for e in 0..ends {
        let Some((p, out, key, c)) = joinable(e) else {
            continue;
        };
        if near(c).count() > MAX_ENDS_NEAR + 1 {
            continue;
        }
        for f in near(c) {
            // Each pair once, and never a stroke's two ends.
            if f <= e || f / 2 == e / 2 {
                continue;
            }
            let Some((q, out_f, key_f, c_f)) = joinable(f) else {
                continue;
            };
            let meets = p.dist(q) <= tolerance;
            if key_f != key || !meets || near(c_f).count() > MAX_ENDS_NEAR + 1 {
                continue;
            }
            // In along `e`'s stroke, the way out of it, then on along `f`'s, against its way out.
            let turn_cos = -out.dot(out_f);
            if turn_cos >= MITRE_COS {
                found.push((turn_cos, e, f));
            }
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let free = |p: &[Option<usize>], i: usize| matches!(p.get(i), Some(None));
    for (_, e, f) in found {
        if free(&partner, e) && free(&partner, f) {
            if let Some(slot) = partner.get_mut(e) {
                *slot = Some(f);
            }
            if let Some(slot) = partner.get_mut(f) {
                *slot = Some(e);
            }
        }
    }
    partner
}

/// The strokes on from end `exit` through the joined ends, each with whether the walk runs against
/// its own way, and whether the walk came back to stroke `first`. Each stroke walked is `taken`;
/// one taken already stops the walk (each end has one partner, so that never happens, but it
/// bounds the walk).
fn walk(
    partner: &[Option<usize>],
    taken: &mut [bool],
    mut exit: usize,
    first: usize,
) -> (Vec<(usize, bool)>, bool) {
    let mut out = Vec::new();
    while let Some(&Some(enter)) = partner.get(exit) {
        let k = enter / 2;
        if k == first {
            return (out, true);
        }
        match taken.get_mut(k) {
            Some(t) if !*t => *t = true,
            _ => break,
        }
        // Entered at its end, the walk runs it backwards and leaves at its start.
        out.push((k, enter & 1 == 1));
        exit = enter ^ 1;
    }
    (out, false)
}

/// How a corner of a line is joined, as offsets from the corner for each unit of half the line's
/// width, on the outside of the turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CornerJoin {
    /// The mitre's outer tip, where the two outer edges meet.
    Mitre {
        /// The tip, 1 / cos(θ / 2) half widths out for a turn θ.
        tip: [f64; 2],
    },
    /// Past [`MITRE_LIMIT`], the outer corners of the line in and of the line out, which a bevel
    /// joins with a straight edge.
    Bevel {
        /// The line in's outer corner.
        from: [f64; 2],
        /// The line out's outer corner.
        to: [f64; 2],
    },
}

/// A corner of a line that turns 60° or more ([`CORNER_TURN_COS`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    /// The corner's index among the line's points.
    pub at: usize,
    /// How it is joined.
    pub join: CornerJoin,
}

/// The corners of the line through `points` (round to its start when `closed`) that turn 60° or
/// more, in order, each mitred within [`MITRE_LIMIT`] or bevelled past it. A point at most
/// [`EPS`] from the one before it is the same point (the corner is at the first of them), a point
/// that is not a number is left out, and a closed line's end that repeats its start is its start.
#[must_use]
pub fn corners(points: &[[f64; 2]], closed: bool) -> Vec<Corner> {
    let mut kept: Vec<(usize, Vec2)> = Vec::new();
    for (i, &p) in points.iter().enumerate() {
        let p = Vec2::from(p);
        let apart = kept
            .last()
            .map_or(p.is_finite(), |&(_, last)| p.dist(last) > EPS);
        if apart {
            kept.push((i, p));
        }
    }
    while closed
        && kept.len() > 1
        && kept
            .last()
            .zip(kept.first())
            .is_some_and(|(last, first)| last.1.dist(first.1) <= EPS)
    {
        kept.pop();
    }
    let n = kept.len();
    let mut out = Vec::new();
    if n < 3 {
        return out;
    }
    let vertices = if closed { 0..n } else { 1..n - 1 };
    for k in vertices {
        let before = if k == 0 { n - 1 } else { k - 1 };
        let after = if k + 1 == n { 0 } else { k + 1 };
        let (Some(&(_, prev)), Some(&(at, here)), Some(&(_, next))) =
            (kept.get(before), kept.get(k), kept.get(after))
        else {
            continue;
        };
        let (Some(u), Some(v)) = ((here - prev).normalized(), (next - here).normalized()) else {
            continue;
        };
        if let Some(join) = corner(u, v) {
            out.push(Corner { at, join });
        }
    }
    out
}

/// The join where a line coming in along unit `u` goes out along unit `v`: none for a turn under
/// 60°, a mitre up to [`MITRE_LIMIT`], a bevel past it. The outside of a turn to the left is the
/// right (and of a full reversal, too).
fn corner(u: Vec2, v: Vec2) -> Option<CornerJoin> {
    let c = u.dot(v);
    if c > CORNER_TURN_COS {
        return None;
    }
    let side = if u.cross(v) >= 0.0 { -1.0 } else { 1.0 };
    let (nu, nv) = (u.perp() * side, v.perp() * side);
    Some(if c >= MITRE_COS {
        // The outer edges meet along the sum of their normals, whose length is 2 cos(θ / 2), at
        // 1 / cos(θ / 2): the sum over 2 cos²(θ / 2) = 1 + cos θ.
        CornerJoin::Mitre {
            tip: ((nu + nv) / (1.0 + c)).into(),
        }
    } else {
        CornerJoin::Bevel {
            from: nu.into(),
            to: nv.into(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::det;

    const TOL: f64 = EPS;

    /// A straight stroke from `a` to `b`, smooth, with `key`.
    fn line(key: u64, a: [f64; 2], b: [f64; 2]) -> StrokeEnds {
        let d = Vec2::from(b) - Vec2::from(a);
        let t: [f64; 2] = (d / d.len()).into();
        StrokeEnds {
            key,
            start: a,
            start_dir: t,
            end: b,
            end_dir: t,
            smooth: true,
        }
    }

    fn open(strokes: &[(usize, bool)]) -> Chain {
        Chain {
            strokes: strokes.to_vec(),
            closed: false,
        }
    }

    /// No strokes, or one, join nothing; neither does a tolerance that isn't above 0 and finite.
    #[test]
    fn nothing_or_one_stroke_joins_nothing() {
        assert!(chains(&[], TOL).is_empty());
        assert!(chains(&[line(0, [0.0, 0.0], [10.0, 0.0])], TOL).is_empty());
        let l = [
            line(0, [0.0, 0.0], [10.0, 0.0]),
            line(0, [10.0, 0.0], [10.0, 10.0]),
        ];
        for tolerance in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(chains(&l, tolerance).is_empty(), "{tolerance}");
        }
    }

    /// A stroke that closes on itself is not joined to itself.
    #[test]
    fn a_stroke_never_joins_itself() {
        let mut ring = line(0, [0.0, 0.0], [10.0, 0.0]);
        ring.end = ring.start;
        ring.end_dir = [0.0, -1.0];
        ring.start_dir = [1.0, 0.0];
        assert!(chains(&[ring], TOL).is_empty());
    }

    /// An L whose second side points into the corner: one open chain that runs it backwards.
    #[test]
    fn an_l_is_one_open_chain_whichever_way_its_sides_run() {
        let l = [
            line(0, [0.0, 0.0], [10.0, 0.0]),
            line(0, [10.0, 10.0], [10.0, 0.0]),
        ];
        assert_eq!(chains(&l, TOL), [open(&[(0, false), (1, true)])]);
        // Given the other way round, the lowest stroke still runs its own way.
        let l = [
            line(0, [10.0, 10.0], [10.0, 0.0]),
            line(0, [0.0, 0.0], [10.0, 0.0]),
        ];
        assert_eq!(chains(&l, TOL), [open(&[(0, false), (1, true)])]);
    }

    /// A square's four sides, shuffled and two of them reversed: one closed chain from the lowest
    /// side, each side run the way the loop goes.
    #[test]
    fn a_square_in_any_order_and_direction_is_one_closed_chain() {
        let square = [
            line(0, [10.0, 0.0], [10.0, 10.0]),
            line(0, [0.0, 0.0], [0.0, 10.0]),
            line(0, [10.0, 10.0], [0.0, 10.0]),
            line(0, [10.0, 0.0], [0.0, 0.0]),
        ];
        assert_eq!(
            chains(&square, TOL),
            [Chain {
                strokes: vec![(0, false), (2, false), (1, true), (3, true)],
                closed: true,
            }]
        );
    }

    /// At a T the bar's two halves join, whichever end is found first, and the stem stays free.
    #[test]
    fn a_t_joins_its_bar_and_leaves_its_stem_free() {
        let t = [
            line(0, [0.0, -10.0], [0.0, 0.0]),
            line(0, [-10.0, 0.0], [0.0, 0.0]),
            line(0, [0.0, 0.0], [10.0, 0.0]),
        ];
        assert_eq!(chains(&t, TOL), [open(&[(1, false), (2, false)])]);
    }

    /// Three edges of a cube seen corner on, 120° apart: two join (the lowest, at a tie), the
    /// third stays free.
    #[test]
    fn a_three_edge_vertex_joins_one_pair() {
        let s = det::sqrt(3.0) / 2.0;
        let vertex = [
            line(0, [0.0, 0.0], [1.0, 0.0]),
            line(0, [0.0, 0.0], [-0.5, s]),
            line(0, [0.0, 0.0], [-0.5, -s]),
        ];
        assert_eq!(chains(&vertex, TOL), [open(&[(1, true), (0, false)])]);
    }

    /// Ends exactly the tolerance apart meet; a hair more apart they don't.
    #[test]
    fn ends_exactly_the_tolerance_apart_meet_and_a_hair_more_do_not() {
        let l = |gap: f64| {
            [
                line(0, [-10.0, 0.0], [0.0, 0.0]),
                line(0, [gap, 0.0], [gap, 10.0]),
            ]
        };
        assert_eq!(chains(&l(TOL), TOL), [open(&[(0, false), (1, false)])]);
        assert!(chains(&l(1.0001 * TOL), TOL).is_empty());
    }

    /// Ends on either side of a cell's edge (cells are 4 × the tolerance) still meet.
    #[test]
    fn ends_either_side_of_a_cell_edge_meet() {
        let (a, b) = (3.75 * TOL, 4.25 * TOL);
        let l = [
            line(0, [-10.0, 0.0], [a, 0.0]),
            line(0, [b, 0.0], [b, 10.0]),
        ];
        assert_eq!(chains(&l, TOL), [open(&[(0, false), (1, false)])]);
        // Across a cell's corner too.
        let l = [line(0, [-10.0, -10.0], [a, a]), line(0, [b, b], [b, 10.0])];
        assert_eq!(chains(&l, TOL), [open(&[(0, false), (1, false)])]);
    }

    /// Two strokes laid back over each other turn 180°: past any mitre, never joined.
    #[test]
    fn strokes_laid_back_over_each_other_do_not_join() {
        let back = [
            line(0, [0.0, 0.0], [10.0, 0.0]),
            line(0, [10.0, 0.0], [0.0, 0.0]),
        ];
        assert!(chains(&back, TOL).is_empty());
    }

    /// A turn just inside the mitre limit (cos θ = −0.874) joins; just past it (−0.876) not.
    #[test]
    fn a_turn_joins_up_to_the_mitre_limit() {
        let turn = |c: f64| {
            let out = [c, det::sqrt(1.0 - c * c)];
            [
                line(0, [-10.0, 0.0], [0.0, 0.0]),
                line(0, [0.0, 0.0], [10.0 * out[0], 10.0 * out[1]]),
            ]
        };
        assert!((MITRE_COS - (-0.875)).abs() < 1e-15);
        assert_eq!(
            chains(&turn(-0.874), TOL),
            [open(&[(0, false), (1, false)])]
        );
        assert!(chains(&turn(-0.876), TOL).is_empty());
    }

    /// Strokes join only when their keys are equal and both are smooth.
    #[test]
    fn only_smooth_strokes_with_equal_keys_join() {
        let l = |k: u64| {
            [
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(k, [10.0, 0.0], [10.0, 10.0]),
            ]
        };
        assert!(chains(&l(1), TOL).is_empty());
        let mut rough = l(0);
        rough[1].smooth = false;
        assert!(chains(&rough, TOL).is_empty());
        assert_eq!(chains(&l(0), TOL), [open(&[(0, false), (1, false)])]);
    }

    /// A point or a direction that is not a number never joins and stops nothing else; a square
    /// at 1e5 mm (the paper scene's largest coordinate) joins as one near the origin does.
    #[test]
    fn numbers_that_are_not_numbers_never_join_and_huge_ones_do() {
        let mut strokes = vec![
            line(0, [0.0, 0.0], [10.0, 0.0]),
            line(0, [10.0, 0.0], [10.0, 10.0]),
            line(0, [10.0, 10.0], [0.0, 10.0]),
        ];
        strokes[2].start = [f64::NAN, 10.0];
        strokes.push(line(0, [0.0, 10.0], [0.0, 0.0]));
        strokes[3].end_dir = [f64::NAN, 0.0];
        // The square's corners at (10, 10) and (0, 0) stay apart; the other two join.
        assert_eq!(
            chains(&strokes, TOL),
            [
                open(&[(0, false), (1, false)]),
                open(&[(2, false), (3, false)])
            ]
        );
        for far in [1e5, -1e5] {
            let at = |x: f64, y: f64| [far + x, far + y];
            let square = [
                line(0, at(-10.0, -10.0), at(0.0, -10.0)),
                line(0, at(0.0, -10.0), at(0.0, 0.0)),
                line(0, at(0.0, 0.0), at(-10.0, 0.0)),
                line(0, at(-10.0, 0.0), at(-10.0, -10.0)),
            ];
            let joined = chains(&square, TOL);
            assert_eq!(joined.len(), 1, "{far}");
            assert!(joined[0].closed && joined[0].strokes.len() == 4, "{far}");
        }
    }

    /// Where more than [`MAX_ENDS_NEAR`] other ends meet an end, nothing joins there; at the
    /// limit the straightest pairs do.
    #[test]
    fn a_crowded_point_joins_nothing() {
        let star = |n: usize| -> Vec<StrokeEnds> {
            (0..n)
                .map(|i| {
                    let a = std::f64::consts::TAU * i as f64 / n as f64;
                    line(0, [0.0, 0.0], [10.0 * det::cos(a), 10.0 * det::sin(a)])
                })
                .collect()
        };
        assert!(chains(&star(MAX_ENDS_NEAR + 2), TOL).is_empty());
        let joined = chains(&star(MAX_ENDS_NEAR + 1), TOL);
        assert!(!joined.is_empty());
        assert!(joined.iter().all(|c| c.strokes.len() == 2 && !c.closed));
    }

    /// 100,000 strokes, 25,000 squares apart from each other: 25,000 closed chains, each a
    /// square, in the order of their lowest stroke. A count, not a timing.
    #[test]
    fn a_hundred_thousand_strokes_make_their_squares() {
        let mut strokes = Vec::new();
        for k in 0..25_000_u32 {
            let (x, y) = (f64::from(k % 500) * 20.0, f64::from(k / 500) * 20.0);
            let c = [[x, y], [x + 10.0, y], [x + 10.0, y + 10.0], [x, y + 10.0]];
            for i in 0..4 {
                strokes.push(line(0, c[i], c[(i + 1) % 4]));
            }
        }
        let joined = chains(&strokes, TOL);
        assert_eq!(joined.len(), 25_000);
        for (k, chain) in joined.iter().enumerate() {
            assert!(chain.closed);
            let first = 4 * k;
            let expected: Vec<(usize, bool)> = (first..first + 4).map(|i| (i, false)).collect();
            assert_eq!(chain.strokes, expected);
        }
    }

    /// A stroke whose pieces turn 20° is smooth; one that turns 45° is not; one piece always is.
    #[test]
    fn a_stroke_is_smooth_up_to_a_thirty_degree_turn() {
        let bend = |degrees: f64| {
            let a = degrees.to_radians();
            let corner = Vec2::new(10.0, 0.0);
            [
                Seg2::Line {
                    a: Vec2::new(0.0, 0.0),
                    b: corner,
                },
                Seg2::Line {
                    a: corner,
                    b: corner + Vec2::new(det::cos(a), det::sin(a)) * 10.0,
                },
            ]
        };
        assert!(smooth(&bend(20.0)));
        assert!(!smooth(&bend(45.0)));
        assert!(smooth(&bend(45.0)[..1]));
        assert!(smooth(&[]));
    }

    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12
    }

    /// The one corner of a line of three points, at its middle point.
    fn middle(c: &[Corner]) -> CornerJoin {
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(c[0].at, 1);
        c[0].join
    }

    /// The point a line from (10, 0) turns to, 10 along at `degrees` from the x axis.
    fn turned(degrees: f64) -> [f64; 2] {
        let a = degrees.to_radians();
        [10.0 + 10.0 * det::cos(a), 10.0 * det::sin(a)]
    }

    /// A right angle's mitre tip is (1, −1) half widths off the corner, outside the turn.
    #[test]
    fn a_right_angle_gets_its_full_mitre_tip() {
        let join = middle(&corners(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], false));
        assert!(
            matches!(join, CornerJoin::Mitre { tip } if close(tip, [1.0, -1.0])),
            "{join:?}"
        );
    }

    /// A 120° turn is mitred 2 half widths out (1 / cos 60°), on the bisector of the outer edges;
    /// a turn to the right has its tip on the left.
    #[test]
    fn a_turn_of_120_degrees_is_mitred_two_half_widths_out() {
        let s = det::sqrt(3.0);
        let join = middle(&corners(&[[0.0, 0.0], [10.0, 0.0], turned(120.0)], false));
        assert!(
            matches!(join, CornerJoin::Mitre { tip } if close(tip, [s, -1.0])),
            "{join:?}"
        );
        let join = middle(&corners(&[[0.0, 0.0], [10.0, 0.0], turned(-120.0)], false));
        assert!(
            matches!(join, CornerJoin::Mitre { tip } if close(tip, [s, 1.0])),
            "{join:?}"
        );
    }

    /// A 155° turn is past the mitre limit: a bevel between the outer corners of the two lines.
    #[test]
    fn a_turn_of_155_degrees_is_bevelled() {
        let join = middle(&corners(&[[0.0, 0.0], [10.0, 0.0], turned(155.0)], false));
        let CornerJoin::Bevel { from, to } = join else {
            panic!("a bevel: {join:?}")
        };
        let a = 155f64.to_radians();
        assert!(close(from, [0.0, -1.0]), "{from:?}");
        assert!(close(to, [det::sin(a), -det::cos(a)]), "{to:?}");
    }

    /// No corner where a line runs straight on or turns under 60°.
    #[test]
    fn a_straight_or_gentle_line_has_no_corners() {
        assert!(corners(&[[0.0, 0.0], [5.0, 0.0], [10.0, 0.0]], false).is_empty());
        assert!(corners(&[[0.0, 0.0], [10.0, 0.0], turned(30.0)], false).is_empty());
        assert!(corners(&[[0.0, 0.0], [10.0, 0.0]], false).is_empty());
        assert!(corners(&[], true).is_empty());
    }

    /// A repeated point is one point (the corner at the first of them), a point that is not a
    /// number is left out, and a closed square has four corners whether or not its start is
    /// repeated at its end.
    #[test]
    fn repeated_points_are_one_point() {
        let at = |c: &[Corner]| c.iter().map(|c| c.at).collect::<Vec<_>>();
        let c = corners(&[[0.0, 0.0], [10.0, 0.0], [10.0, 0.0], [10.0, 10.0]], false);
        assert_eq!(at(&c), [1]);
        assert!(matches!(c[0].join, CornerJoin::Mitre { tip } if close(tip, [1.0, -1.0])));
        let nan = [[0.0, 0.0], [10.0, 0.0], [f64::NAN, 3.0], [10.0, 10.0]];
        assert_eq!(at(&corners(&nan, false)), [1]);
        let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let four = corners(&square, true);
        assert_eq!(at(&four), [0, 1, 2, 3]);
        let mut repeated = square.to_vec();
        repeated.push(square[0]);
        assert_eq!(corners(&repeated, true), four);
        // Open, the same square has corners only between its ends.
        assert_eq!(at(&corners(&square, false)), [1, 2]);
    }
}
