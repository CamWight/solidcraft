//! Points along a polyline by length: the point a share of the way along it, and how far along
//! it the point nearest a given one lies (a drawing leader's end on an edge, #22195). Points are
//! [`Vec3`].

use cad_values::{Plane, Vec2, Vec3};

use crate::affine::distance_along;
use crate::plane_geom::PlaneGeom;
use crate::vec_geom::{Vec2Geom, Vec3Geom};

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

/// How far along polyline `line` the point of it lies that is seen nearest `at`, looking along
/// `plane`'s normal (`at` in the plane's own coordinates), as a part of its length in space (0 to
/// 1); `None` when the polyline has no length or a number isn't finite. The first of two places
/// seen equally near is taken. A drawing leader picked on a view, which has no depth, keeps this
/// fraction as it does [`polyline_fraction_at`]'s.
#[must_use]
pub fn polyline_fraction_seen(line: &[Vec3], plane: &Plane, at: Vec2) -> Option<f64> {
    let total: f64 = pieces(line).map(|(a, b)| a.dist(b)).sum();
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    let (mut acc, mut best) = (0.0, None::<(f64, f64)>);
    for (a, b) in pieces(line) {
        let l = a.dist(b);
        let (p, q) = (plane.to_local(a), plane.to_local(b));
        let d = q - p;
        let seen = d.dot(d);
        // A piece seen end-on is one point there: its start.
        let s = if seen > 0.0 {
            ((at - p).dot(d) / seen).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let gap = (p + d * s).dist(at);
        if l > 0.0 && gap.is_finite() && best.is_none_or(|(g, _)| gap < g) {
            best = Some((gap, (acc + s * l) / total));
        }
        acc += l;
    }
    best.map(|(_, f)| f.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::{polyline_fraction_at, polyline_fraction_seen, polyline_point_at};
    use crate::vec_geom::Vec3Geom;
    use cad_values::{Plane, Vec2, Vec3};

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

    /// #36965: the fraction seen nearest a point on a view is a part of the length in space, however
    /// much of it the view's direction hides; depth doesn't count; hostile numbers have none.
    #[test]
    fn a_polyline_fraction_seen_on_a_plane_measures_by_length_in_space() {
        // Along x, then away from the viewer at a slope of 4 in 3, then straight away.
        let line = [
            Vec3::new(0.0, 0.0, 9.0),
            Vec3::new(10.0, 0.0, 9.0),
            Vec3::new(13.0, 0.0, 5.0),
            Vec3::new(13.0, 0.0, 0.0),
        ];
        let seen = |x: f64, y: f64| polyline_fraction_seen(&line, &Plane::XY, Vec2::new(x, y));
        for (x, want) in [(4.0, 0.2), (11.5, 0.625), (-3.0, 0.0)] {
            let f = seen(x, 2.0).unwrap();
            assert!((f - want).abs() < 1e-12, "{x}: {f}");
        }
        // The last piece is one point there: the first place seen there is taken.
        assert!((seen(20.0, 0.0).unwrap() - 0.75).abs() < 1e-12);
        let away = [line[2], line[3]];
        assert_eq!(
            polyline_fraction_seen(&away, &Plane::XY, Vec2::new(13.0, 0.0)),
            Some(0.0)
        );
        assert_eq!(seen(f64::NAN, 0.0), None);
        assert_eq!(seen(f64::INFINITY, 0.0), None);
        assert_eq!(
            polyline_fraction_seen(&[line[0]; 2], &Plane::XY, Vec2::ZERO),
            None
        );
        assert_eq!(polyline_fraction_seen(&[], &Plane::XY, Vec2::ZERO), None);
        let endless = [line[0], Vec3::new(f64::INFINITY, 0.0, 0.0)];
        assert_eq!(
            polyline_fraction_seen(&endless, &Plane::XY, Vec2::ZERO),
            None
        );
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
}
