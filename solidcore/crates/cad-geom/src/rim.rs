//! Where a leader that aims at the centre of a circle meets its rim, the circle seen at any angle
//! (#36468): seen through a view it is an ellipse, held as its centre and two half-diameters that
//! are square to each other on the circle, wherever they point on paper.

use cad_values::{Vec2, Vec3};

use crate::vec_geom::{Vec2Geom, Vec3Geom};

/// How flat an ellipse may be, as its area over its longer half-diameter squared, before it is a
/// circle seen edge on: a line with no rim to stop on.
const EDGE_ON: f64 = 1e-9;

/// Two half-diameters, square to each other, of a circle of `radius` round the unit direction `axis`:
/// with its centre, all that [`leader_to_rim`] needs once a view shows them.
#[must_use]
pub fn half_diameters(axis: Vec3, radius: f64) -> [Vec3; 2] {
    let u = axis.any_perp() * radius;
    [u, axis.cross(u)]
}

/// Where a leader that comes from `from` and aims at `centre` stops on the ellipse round it with the
/// conjugate half-diameters `u` and `v`: on the near rim from outside, and from inside through the
/// centre on the far one, so its arrow never turns back. Exact, by the ellipse's own coordinates
/// (`from` is `centre + a·u + b·v`, and the rim is where `a² + b²` is 1). `None` for a circle seen edge
/// on, a `from` at the centre, or numbers that aren't finite.
#[must_use]
pub fn leader_to_rim(centre: Vec2, [u, v]: [Vec2; 2], from: Vec2) -> Option<Vec2> {
    let out = from - centre;
    let area = u.cross(v);
    let longest = u.len2().max(v.len2());
    if !(area.is_finite() && area.abs() > EDGE_ON * longest) {
        return None;
    }
    let on = Vec2::new(out.cross(v) / area, u.cross(out) / area);
    let far = on.len();
    if !(far.is_finite() && far > 0.0) {
        return None;
    }
    let at = if far < 1.0 {
        centre - out / far
    } else {
        centre + out / far
    };
    at.is_finite().then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec2, b: Vec2, tolerance: f64) -> bool {
        a.dist(b) <= tolerance
    }

    #[test]
    fn half_diameters_are_square_to_the_axis_and_a_radius_long() {
        let mut rng = crate::test_rng::Rng::new(0x3646_8002);
        for _ in 0..1000 {
            let (turn, up) = (rng.range(0.0, std::f64::consts::TAU), rng.range(-1.0, 1.0));
            let flat = Vec2::from_angle(turn) * (1.0 - up * up).sqrt();
            let (axis, radius) = (Vec3::new(flat.x, flat.y, up), rng.range(0.1, 100.0));
            let [u, v] = half_diameters(axis, radius);
            let near = |a: f64, b: f64| (a - b).abs() <= 1e-12 * radius * radius.max(1.0);
            assert!(
                near(u.len(), radius) && near(v.len(), radius),
                "{u:?} {v:?}"
            );
            assert!(
                near(u.dot(axis), 0.0) && near(v.dot(axis), 0.0) && near(u.dot(v), 0.0),
                "{u:?} {v:?}"
            );
        }
    }

    #[test]
    fn a_circle_seen_square_on_is_met_one_radius_out() {
        let centre = Vec2::new(10.0, 20.0);
        let axes = [Vec2::new(5.0, 0.0), Vec2::new(0.0, 5.0)];
        let at = leader_to_rim(centre, axes, Vec2::new(13.0, 24.0)).unwrap();
        // A 3-4-5 triangle: the pointer is on the rim itself.
        assert!(close(at, Vec2::new(13.0, 24.0), 1e-12), "{at:?}");
        let far = leader_to_rim(centre, axes, Vec2::new(40.0, 60.0)).unwrap();
        assert!(close(far, Vec2::new(13.0, 24.0), 1e-12), "{far:?}");
        // From inside, through the centre to the far side.
        let inside = leader_to_rim(centre, axes, Vec2::new(10.6, 20.8)).unwrap();
        assert!(close(inside, Vec2::new(7.0, 16.0), 1e-9), "{inside:?}");
    }

    #[test]
    fn a_tilted_circle_is_met_on_its_ellipse() {
        // Half as high as it is wide: along the axes, its two half-diameters.
        let axes = [Vec2::new(4.0, 0.0), Vec2::new(0.0, 2.0)];
        let along = |to: Vec2| leader_to_rim(Vec2::ZERO, axes, to).unwrap();
        assert!(close(
            along(Vec2::new(9.0, 0.0)),
            Vec2::new(4.0, 0.0),
            1e-12
        ));
        assert!(close(
            along(Vec2::new(0.0, -9.0)),
            Vec2::new(0.0, -2.0),
            1e-12
        ));
        // On the diagonal x = y: x²/16 + x²/4 = 1, so x = 4/√5.
        let d = 4.0 / 5f64.sqrt();
        assert!(close(along(Vec2::new(7.0, 7.0)), Vec2::new(d, d), 1e-12));
    }

    #[test]
    fn an_edge_on_circle_and_bad_numbers_have_no_rim() {
        let to = Vec2::new(9.0, 1.0);
        let flat = [Vec2::new(4.0, 0.0), Vec2::new(0.0, 0.0)];
        assert_eq!(leader_to_rim(Vec2::ZERO, flat, to), None);
        let round = [Vec2::new(4.0, 0.0), Vec2::new(0.0, 4.0)];
        assert_eq!(leader_to_rim(Vec2::ZERO, round, Vec2::ZERO), None);
        for bad in [f64::NAN, f64::INFINITY] {
            assert_eq!(leader_to_rim(Vec2::ZERO, round, Vec2::new(bad, 1.0)), None);
            assert_eq!(leader_to_rim(Vec2::new(bad, 0.0), round, to), None);
            let axes = [Vec2::new(bad, 0.0), Vec2::new(0.0, 4.0)];
            assert_eq!(leader_to_rim(Vec2::ZERO, axes, to), None);
        }
    }

    /// Any ellipse and start: the point is on the ellipse, on the line through the centre, on the start's
    /// side from outside and past the centre from inside.
    #[test]
    fn the_point_is_on_the_ellipse_and_the_line_through_its_centre() {
        let mut rng = crate::test_rng::Rng::new(0x3646_8001);
        for _ in 0..4000 {
            let size = rng.wide();
            let centre = rng.point(100.0);
            let turn = Vec2::from_angle(rng.range(0.0, std::f64::consts::TAU));
            let tilt = rng.range(0.01, 1.0);
            // A circle tilted about `turn`, its half-diameters taken at any angle round it.
            let round = Vec2::from_angle(rng.range(0.0, std::f64::consts::TAU));
            let at = |x: f64, y: f64| (turn * x + turn.perp() * (y * tilt)) * size;
            let axes = [at(round.x, round.y), at(-round.y, round.x)];
            let to = centre + rng.point(10.0 * size);
            let Some(rim) = leader_to_rim(centre, axes, to) else {
                assert!(centre.dist(to) <= 1e-6 * size, "only the centre has none");
                continue;
            };
            let out = rim - centre;
            let (x, y) = (out.dot(turn) / size, out.dot(turn.perp()) / (size * tilt));
            // `centre` can be far larger than the ellipse: what its own digits hold.
            let digits = 1e-12 * 100.0 / (size * tilt);
            assert!(
                (x * x + y * y - 1.0).abs() <= 1e-9 + 8.0 * digits,
                "{x} {y}"
            );
            let ray = to - centre;
            let (a, b) = (ray.dot(turn) / size, ray.dot(turn.perp()) / (size * tilt));
            let start = a * a + b * b;
            if (start - 1.0).abs() > 1e-6 + 8.0 * digits {
                assert_eq!(out.dot(ray) > 0.0, start > 1.0, "{start}");
            }
            assert!(out.cross(ray).abs() <= (1e-9 * out.len() + 1e-12) * ray.len());
        }
    }
}
