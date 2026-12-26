//! Points along a polyline by length: the point a share of the way along it, and how far along
//! it the point nearest a given one lies (a drawing leader's end on an edge, #22195). Points are
//! [`Vec3`].

use cad_values::{Vec2, Vec3};

use crate::affine::distance_along;
use crate::vec_geom::{Vec2Geom, Vec3Geom, polyline_distance};

/// The polyline's pieces, each from one point to the next.
fn pieces(line: &[Vec3]) -> impl Iterator<Item = (Vec3, Vec3)> + '_ {
    line.iter().copied().zip(line.iter().skip(1).copied())
}

/// The point `t` of the way along polyline `line` (0 its first point, 1 its last), by length; `None`
/// for a line of no length.
#[must_use]
pub fn polyline_point_at(line: &[Vec3], t: f64) -> Option<Vec3> {
    let total: f64 = pieces(line).map(|(a, b)| a.dist(b)).sum();
    if !(total > 0.0 && t.is_finite()) {
        return None;
    }
    let goal = total * t.clamp(0.0, 1.0);
    let mut acc = 0.0;
    for (a, b) in pieces(line) {
        let l = a.dist(b);
        if l > 0.0 && acc + l >= goal {
            return Some(a + (b - a) * ((goal - acc) / l));
        }
        acc += l;
    }
    line.last().copied()
}

/// Where a point `end` stops along a sampled path (`line`, with its direction `tangents` at each
/// sample), measured by length along the path: `(total, stop, reached)`. `total` is the path's
/// length; `reached` how far along it sample `i - 1` lies (0 for `i == 0`). `stop` is where `end`
/// lies when it is past sample `i - 1`'s plane (square to the path there) and short of sample
/// `i`'s, read linearly between the two; `None` otherwise. A guide rail that ends between two
/// stations says how far short of the path's end it stops (#33928).
#[must_use]
pub fn polyline_stop_between(
    line: &[Vec3],
    tangents: &[Vec3],
    i: usize,
    end: Vec3,
) -> (f64, Option<f64>, f64) {
    let mut run = Vec::with_capacity(line.len());
    let mut total = 0.0;
    for (k, p) in line.iter().enumerate() {
        if let Some(prev) = k.checked_sub(1).and_then(|j| line.get(j)) {
            total += prev.dist(*p);
        }
        run.push(total);
    }
    let reached = i
        .checked_sub(1)
        .and_then(|h| run.get(h))
        .copied()
        .unwrap_or(0.0);
    let stop = i.checked_sub(1).and_then(|h| {
        let along = |k: usize| Some((end - *line.get(k)?).dot(tangents.get(k)?.normalized()?));
        let (a, b) = (along(h)?, along(i)?);
        let (ra, rb) = (*run.get(h)?, *run.get(i)?);
        (a >= 0.0 && b < 0.0).then(|| ra + (rb - ra) * a / (a - b))
    });
    (total, stop, reached)
}

/// How far along polyline `line` its point nearest `at` lies, as a part of its length (0 to 1);
/// `None` when the polyline has no length. A drawing leader picked on an edge keeps this fraction
/// so it follows the edge when the model changes.
#[must_use]
pub fn polyline_fraction_at(line: &[Vec3], at: Vec3) -> Option<f64> {
    let total: f64 = pieces(line).map(|(a, b)| a.dist(b)).sum();
    if total.is_nan() || total <= 0.0 {
        return None;
    }
    let (mut acc, mut best) = (0.0, None::<(f64, f64)>);
    for (a, b) in pieces(line) {
        let d = b - a;
        let l = a.dist(b);
        if l > 0.0 {
            // How far along the segment the pick's foot is.
            let s = (distance_along(a.into(), d.into(), at.into()) / (l * l)).clamp(0.0, 1.0);
            let gap = (a + d * s).dist(at);
            if best.is_none_or(|(g, _)| gap < g) {
                best = Some((gap, (acc + s * l) / total));
            }
        }
        acc += l;
    }
    best.map(|(_, f)| f.clamp(0.0, 1.0))
}

/// How far along polyline `line` the place lies that is drawn nearest `at`, as a part of its own
/// length (0 to 1): `seen` is each of its points as a view draws it. A leader's end dragged on a
/// drawing lands there. `None` when the polyline has no length, `seen` is not its points, one for
/// one, or no piece is drawn at a measurable distance from `at`.
#[must_use]
pub fn polyline_fraction_seen_at(line: &[Vec3], seen: &[Vec2], at: Vec2) -> Option<f64> {
    let total: f64 = pieces(line).map(|(a, b)| a.dist(b)).sum();
    if !(total > 0.0 && total.is_finite() && at.is_finite()) || seen.len() != line.len() {
        return None;
    }
    let (mut acc, mut best) = (0.0, None::<(f64, f64)>);
    for ((a, b), (p, q)) in pieces(line).zip(seen.iter().zip(seen.iter().skip(1))) {
        let l = a.dist(b);
        let d = *q - *p;
        // A piece seen end on is one point: its start.
        let s = if d.len2() > 0.0 {
            ((at - *p).dot(d) / d.len2()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let gap = (*p + d * s).dist(at);
        // A piece with a point drawn nowhere, or too far away to measure, has no place on it.
        if gap.is_finite() && best.is_none_or(|(g, _)| gap < g) {
            best = Some((gap, (acc + s * l) / total));
        }
        acc += l;
    }
    best.map(|(_, f)| f.clamp(0.0, 1.0))
}

/// How much nearer or longer one line drawn on paper is than another before the two are told apart,
/// in millimetres; a line no longer than this is drawn as a point.
const SAME_ON_PAPER: f64 = 1e-6;

/// Which of `lines`, each as it is drawn on paper, lies nearest `at`. Of lines as near as each other,
/// such as two whose shared corner is the nearest, it is the longest, then the first. A line drawn as
/// one point, seen end on, and one with a point drawn nowhere are passed over; `None` when that
/// leaves none.
#[must_use]
pub fn nearest_polyline(lines: &[Vec<Vec2>], at: Vec2) -> Option<usize> {
    let mut best: Option<(usize, f64, f64)> = None;
    for (i, line) in lines.iter().enumerate() {
        let drawn: Vec<Vec3> = line.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let long: f64 = pieces(&drawn).map(|(a, b)| a.dist(b)).sum();
        let gap = polyline_distance(Vec3::new(at.x, at.y, 0.0), &drawn);
        if !(long.is_finite() && long > SAME_ON_PAPER && gap.is_finite()) {
            continue;
        }
        let better = best.is_none_or(|(_, near, length)| {
            gap < near - SAME_ON_PAPER
                || (gap <= near + SAME_ON_PAPER && long > length + SAME_ON_PAPER)
        });
        if better {
            best = Some((i, gap, long));
        }
    }
    best.map(|(i, ..)| i)
}

#[cfg(test)]
mod tests {
    use super::{
        nearest_polyline, polyline_fraction_at, polyline_fraction_seen_at, polyline_point_at,
    };
    use crate::vec_geom::Vec3Geom;
    use cad_values::{Vec2, Vec3};

    /// A chamfer's four edges as a view draws them, 100 by 2: the side a point is on is the nearest; off
    /// a corner, where two are as near, the long one is, in any order. A line seen end on, a torn one
    /// and no line at all are never the answer.
    #[test]
    fn the_nearest_line_drawn_is_the_side_a_point_is_on() {
        let line = |a: [f64; 2], b: [f64; 2]| vec![Vec2::new(a[0], a[1]), Vec2::new(b[0], b[1])];
        let outer = line([0.0, 0.0], [100.0, 0.0]);
        let end = line([100.0, 0.0], [100.0, 2.0]);
        let inner = line([100.0, 2.0], [0.0, 2.0]);
        let start = line([0.0, 2.0], [0.0, 0.0]);
        let lines = [start, inner, end, outer];
        let nearest = |x: f64, y: f64| nearest_polyline(&lines, Vec2::new(x, y));
        assert_eq!(nearest(80.0, -60.0), Some(3));
        assert_eq!(nearest(50.0, 0.9), Some(3));
        assert_eq!(nearest(50.0, 1.1), Some(1));
        assert_eq!(nearest(140.0, 1.0), Some(2));
        assert_eq!(nearest(-9.0, 1.0), Some(0));
        assert_eq!(nearest(110.0, -60.0), Some(3));
        assert_eq!(nearest(110.0, 60.0), Some(1));
        assert_eq!(nearest(f64::NAN, 0.0), None);
        // Drawn one on the other, the first.
        let twice = [lines[3].clone(), lines[3].clone()];
        assert_eq!(nearest_polyline(&twice, Vec2::new(1.0, 1.0)), Some(0));
        let point = line([5.0, 5.0], [5.0, 5.0]);
        let torn = line([5.0, 5.0], [f64::NAN, 5.0]);
        let odd = [point, torn, Vec::new(), lines[3].clone()];
        assert_eq!(nearest_polyline(&odd, Vec2::new(5.0, 5.0)), Some(3));
        assert_eq!(nearest_polyline(&odd[..3], Vec2::new(5.0, 5.0)), None);
        assert_eq!(nearest_polyline(&[], Vec2::ZERO), None);
    }

    /// The place drawn nearest a point, by the line's own length: the second leg runs away from the
    /// viewer, drawn at a tenth of its length, and still counts for its whole length.
    #[test]
    fn the_place_seen_nearest_a_point_is_measured_by_the_lines_own_length() {
        let line = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::new(10.0, 3.0, 30.0),
        ];
        let seen = line.map(|p| Vec2::new(p.x, p.y));
        let total = 10.0 + line[1].dist(line[2]);
        let at = |x: f64, y: f64| polyline_fraction_seen_at(&line, &seen, Vec2::new(x, y));
        assert!((at(5.0, -2.0).unwrap() - 5.0 / total).abs() < 1e-12);
        let mid = at(12.0, 1.5).unwrap();
        assert!(
            (mid - (10.0 + line[1].dist(line[2]) / 2.0) / total).abs() < 1e-12,
            "{mid}"
        );
        assert_eq!(at(-5.0, 0.0), Some(0.0));
        assert_eq!(at(f64::NAN, 0.0), None);
        assert_eq!(
            polyline_fraction_seen_at(&line, &seen[..2], Vec2::new(0.0, 0.0)),
            None
        );
        // A point drawn nowhere takes the pieces that meet it away, and only those.
        let mut torn = seen;
        torn[0] = Vec2::new(f64::INFINITY, 0.0);
        let place = polyline_fraction_seen_at(&line, &torn, Vec2::new(12.0, 1.5)).unwrap();
        assert!((place - mid).abs() < 1e-12, "{place}");
        torn[1] = Vec2::new(0.0, f64::NAN);
        assert_eq!(
            polyline_fraction_seen_at(&line, &torn, Vec2::new(12.0, 1.5)),
            None
        );
        // Seen end on, a line is one point: its start.
        let on_end = [Vec2::new(1.0, 1.0); 3];
        assert_eq!(
            polyline_fraction_seen_at(&line, &on_end, Vec2::new(4.0, 4.0)),
            Some(0.0)
        );
    }

    /// A drawing leader on an edge's polyline (#22195): the fraction of its length nearest a
    /// picked point, and the point a fraction along it, are each other's inverse and measure by
    /// length.
    #[test]
    fn polyline_fraction_and_point_measure_by_length() {
        let line = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::new(10.0, 30.0, 0.0),
        ];
        let f = polyline_fraction_at(&line, Vec3::new(12.0, 10.0, 5.0)).unwrap();
        assert!((f - 0.5).abs() < 1e-12, "{f}");
        let p = polyline_point_at(&line, f).unwrap();
        assert!(p.dist(Vec3::new(10.0, 10.0, 0.0)) < 1e-12, "{p:?}");
        assert_eq!(
            polyline_fraction_at(&line, Vec3::new(-5.0, 1.0, 0.0)),
            Some(0.0)
        );
        assert_eq!(polyline_point_at(&line, 2.0), Some(line[2]));
        let still = [Vec3::new(1.0, 1.0, 1.0); 2];
        assert_eq!(polyline_fraction_at(&still, Vec3::new(0.0, 0.0, 0.0)), None);
        assert_eq!(polyline_point_at(&still, 0.5), None);
        assert_eq!(polyline_point_at(&line, f64::NAN), None);
    }

    /// #33928: a point between two samples' planes is read linearly between them; one before
    /// the first plane, or past the last, has no stop.
    #[test]
    fn a_point_between_two_stations_stops_between_them() {
        let line: Vec<Vec3> = (0..=10)
            .map(|k| Vec3::new(f64::from(k) * 10.0, 0.0, 0.0))
            .collect();
        let tangents = vec![Vec3::new(1.0, 0.0, 0.0); line.len()];
        let (total, stop, reached) =
            super::polyline_stop_between(&line, &tangents, 10, Vec3::new(99.9, 5.0, 0.0));
        assert!((total - 100.0).abs() < 1e-12 && (reached - 90.0).abs() < 1e-12);
        assert!(stop.is_some_and(|s| (s - 99.9).abs() < 1e-9), "{stop:?}");
        assert_eq!(
            super::polyline_stop_between(&line, &tangents, 10, Vec3::new(85.0, 0.0, 0.0)).1,
            None
        );
        assert_eq!(
            super::polyline_stop_between(&line, &tangents, 0, Vec3::new(5.0, 0.0, 0.0)),
            (100.0, None, 0.0)
        );
    }

    /// Fuzz: whatever the line, its drawing and the point, the place is none or on the line.
    #[test]
    fn a_place_seen_on_any_line_is_on_it() {
        let odd = [0.0, -0.0, 1.0, 1e-300, -1e300, f64::NAN, f64::INFINITY];
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let pick = usize::try_from(state % 40).unwrap_or(0);
            let plain = f64::from(u32::try_from(state >> 32).unwrap_or(0) % 2000) / 10.0 - 100.0;
            odd.get(pick).copied().unwrap_or(plain)
        };
        for round in 0..4000 {
            let line: Vec<Vec3> = (0..round % 6)
                .map(|_| Vec3::new(next(), next(), next()))
                .collect();
            let seen: Vec<Vec2> = line.iter().map(|_| Vec2::new(next(), next())).collect();
            let at = Vec2::new(next(), next());
            let place = polyline_fraction_seen_at(&line, &seen, at);
            assert!(
                place.is_none_or(|f| (0.0..=1.0).contains(&f)),
                "{line:?} {seen:?} {at:?}: {place:?}"
            );
        }
    }
}
