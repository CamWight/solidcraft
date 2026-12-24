//! A section view's straight cutting line lined up on its sheet (#33230): turned about its middle to
//! lie horizontal or vertical on the paper, or moved across itself to pass through a point. The line
//! is on its parent view's plane and `map` takes that plane to paper, so it works on a turned view.
//! And a square step put into the line or taken out of it (#36886): the points of a stepped line are
//! legs that all run one way, joined by steps square to them, a leg first and last.

use cad_values::Vec2;

use crate::det;
use crate::profile::Similarity2;
use crate::vec_geom::{Vec2Geom, nearest_on_polylines, split_along};

/// Where [`lined_up`] puts a cutting line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineUp {
    /// Horizontal on the paper.
    Horizontal,
    /// Vertical on the paper.
    Vertical,
    /// Through this point of the paper, in the direction it has.
    Through(Vec2),
}

/// The cutting line `a` to `b` on a view's plane lined up as `to` says, with `map` taking the plane
/// to paper. A turn keeps the line's middle, its length and its sense, the way it runs along the
/// axis (a line square to the axis runs along it positively), so the arrows stay on their side;
/// a move keeps its direction and its length. A line of no length stays where it is, a point that
/// isn't finite moves nothing.
#[must_use]
pub fn lined_up(map: &Similarity2, [a, b]: [Vec2; 2], to: LineUp) -> [Vec2; 2] {
    // The paper's axes on the plane: turned back by the map's turn; exact for an unturned view.
    let (sin, cos) = det::sin_cos(map.angle());
    let paper_axis = |x: f64, y: f64| Vec2::new(cos * x + sin * y, cos * y - sin * x);
    let axis = match to {
        LineUp::Horizontal => paper_axis(1.0, 0.0),
        LineUp::Vertical => paper_axis(0.0, 1.0),
        LineUp::Through(point) => {
            let centre = map.unapply(point);
            let Some(across) = (b - a).normalized().map(Vec2Geom::perp) else {
                return [a, b];
            };
            let by = across * (centre - a).dot(across);
            return if by.is_finite() {
                [a + by, b + by]
            } else {
                [a, b]
            };
        }
    };
    let half = axis * (b.dist(a) / 2.0);
    let middle = a.lerp(b, 0.5);
    if (b - a).dot(axis) < 0.0 {
        [middle + half, middle - half]
    } else {
        [middle - half, middle + half]
    }
}

/// The points of a stepped line with a jog in the leg nearest `at`: the leg goes out by `deep`,
/// along for `wide` and back, about the place of the leg nearest `at`, so both its ends stay. A
/// positive `deep` goes to the left of the way the line runs. The jog is at most a third of its
/// leg wide and its middle stays at least its width from each end of the leg, so a piece of the
/// leg is left on each side. None for a line with no leg of any length, a width that isn't above 0,
/// or a number that isn't finite.
#[must_use]
pub fn jogged(points: &[Vec2], at: Vec2, wide: f64, deep: f64) -> Option<Vec<Vec2>> {
    let leg = nearest_piece(points, at, 0)?;
    let (a, b) = (*points.get(leg)?, *points.get(leg + 1)?);
    let (along, length) = ((b - a).normalized()?, a.dist(b));
    let half = wide.min(length / 3.0) / 2.0;
    if !(wide > 0.0 && half > 0.0 && deep != 0.0 && deep.is_finite()) {
        return None;
    }
    let middle = (at - a).dot(along).max(2.0 * half).min(length - 2.0 * half);
    let (near, far) = (a + along * (middle - half), a + along * (middle + half));
    let out = along.perp() * deep;
    let mut stepped = points.to_vec();
    stepped.splice(leg + 1..leg + 1, [near, near + out, far + out, far]);
    Some(stepped)
}

/// The points of a stepped line without its step nearest `at`: the leg after the step slides level
/// with the leg before it and the two are one. A step and the one that takes the line back again
/// are a jog, which goes whole, whichever of the two is nearest, so the rest of the line stays; a
/// step between two jogs is of the one it closes. Two steps undo each other, and a step comes to
/// nothing, within `least`. None for a line with no step.
#[must_use]
pub fn step_removed(points: &[Vec2], at: Vec2, least: f64) -> Option<Vec<Vec2>> {
    let nearest = nearest_piece(points, at, 1)?;
    let step = |i: usize| Some(*points.get(i + 1)? - *points.get(i)?);
    let undone = |i: usize| {
        step(i)
            .zip(step(i + 2))
            .is_some_and(|(there, back)| (there + back).len() <= least)
    };
    // How far the leg at each end of the step is across from the first.
    let off = |i: usize| {
        let (first, second, p) = (*points.first()?, *points.get(1)?, *points.get(i)?);
        split_along(p - first, first, second).map(|(_, across)| across.len())
    };
    let closes = off(nearest)
        .zip(off(nearest + 1))
        .is_some_and(|(before, after)| after < before);
    let before = nearest.checked_sub(2).filter(|i| undone(*i));
    let from = before
        .filter(|_| closes || !undone(nearest))
        .unwrap_or(nearest);
    let mut left = points.to_vec();
    loop {
        let (corner, next) = (*left.get(from)?, *left.get(from + 1)?);
        *left.get_mut(from + 2)? += corner - next;
        left.drain(from..from + 2);
        // The next step is now longer or shorter by the one taken out: nothing left of it, it goes too.
        let gone = match (left.get(from), left.get(from + 1), left.get(from + 2)) {
            (Some(p), Some(q), Some(_)) => p.dist(*q) <= least,
            _ => false,
        };
        if !gone {
            return Some(left);
        }
    }
}

/// The piece of the line through `points` nearest `at`, by its first point's place, of the pieces
/// `first`, `first + 2`, and so on: a stepped line's legs from 0, its steps from 1. Pieces of no
/// length are passed over; of pieces equally near, the first.
fn nearest_piece(points: &[Vec2], at: Vec2, first: usize) -> Option<usize> {
    let pieces = points.iter().zip(points.iter().skip(1)).enumerate();
    pieces
        .skip(first)
        .step_by(2)
        .filter_map(|(i, (a, b))| {
            let near = nearest_on_polylines(&[vec![*a, *b]], at)?;
            Some((i, near.dist(at)))
        })
        .min_by(|p, q| p.1.total_cmp(&q.1))
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, y: f64) -> Vec2 {
        Vec2::new(x, y)
    }

    fn near(p: [Vec2; 2], q: [Vec2; 2]) -> bool {
        p.iter().zip(q).all(|(p, q)| p.dist(q) < 1e-9)
    }

    /// On an unturned view a slanted line turns about its middle onto the horizontal or the
    /// vertical, its length and its sense kept; a line already level stays exactly where it is.
    #[test]
    fn a_line_turns_level_or_upright_about_its_middle() {
        let map = Similarity2::new(0.5, 0.0, v(150.0, 150.0)).unwrap();
        let slanted = [v(-30.0, -40.0), v(30.0, 40.0)];
        assert_eq!(
            lined_up(&map, slanted, LineUp::Horizontal),
            [v(-50.0, 0.0), v(50.0, 0.0)]
        );
        assert_eq!(
            lined_up(&map, slanted, LineUp::Vertical),
            [v(0.0, -50.0), v(0.0, 50.0)]
        );
        let backwards = [v(30.0, 40.0), v(-30.0, -40.0)];
        assert_eq!(
            lined_up(&map, backwards, LineUp::Horizontal),
            [v(50.0, 0.0), v(-50.0, 0.0)],
            "its sense kept"
        );
        let level = [v(-20.0, 7.0), v(20.0, 7.0)];
        assert_eq!(lined_up(&map, level, LineUp::Horizontal), level);
    }

    /// On a view turned a quarter turn, the paper's horizontal is the plane's vertical.
    #[test]
    fn on_a_turned_view_the_papers_horizontal_is_used() {
        let map = Similarity2::new(1.0, std::f64::consts::FRAC_PI_2, v(0.0, 0.0)).unwrap();
        let got = lined_up(&map, [v(-3.0, -4.0), v(3.0, 4.0)], LineUp::Horizontal);
        assert!(near(got, [v(0.0, -5.0), v(0.0, 5.0)]), "{got:?}");
        let on_paper = got.map(|p| map.apply(p));
        assert!(
            (on_paper[0].y - on_paper[1].y).abs() < 1e-9,
            "level on paper: {on_paper:?}"
        );
    }

    /// A line moved through a point keeps its direction and its length; one of no length, or a
    /// point that isn't a number, moves nothing.
    #[test]
    fn a_line_moves_across_itself_through_a_point() {
        let map = Similarity2::new(0.5, 0.0, v(150.0, 150.0)).unwrap();
        // Paper (150, 155) is the plane's (0, 10).
        let got = lined_up(
            &map,
            [v(-20.0, 3.0), v(20.0, 3.0)],
            LineUp::Through(v(150.0, 155.0)),
        );
        assert!(near(got, [v(-20.0, 10.0), v(20.0, 10.0)]), "{got:?}");
        let point = [v(1.0, 1.0), v(1.0, 1.0)];
        assert_eq!(lined_up(&map, point, LineUp::Through(v(0.0, 0.0))), point);
        let line = [v(-20.0, 3.0), v(20.0, 3.0)];
        assert_eq!(
            lined_up(&map, line, LineUp::Through(v(f64::NAN, 0.0))),
            line
        );
    }

    /// Fuzz (#32741): under maps turned any way and scaled from a millionth to a million, with lines
    /// anywhere from tiny to huge, a turn keeps the line's middle and its length and lies it level (or
    /// upright) on the paper; a move through a point keeps its direction and its length and passes
    /// through that point.
    #[test]
    fn lining_up_keeps_the_middle_the_length_and_the_way_under_any_map() {
        let mut rng = crate::test_rng::Rng::new(0x3274_1001);
        for case in 0..4000 {
            let scale = rng.wide();
            let map = Similarity2::new(scale, rng.range(-7.0, 7.0), rng.point(1e4)).unwrap();
            let size = rng.wide();
            let (a, b) = (rng.point(size), rng.point(size));
            let length = a.dist(b);
            let tol = 1e-9 * (1.0 + a.len().max(b.len()));
            for to in [LineUp::Horizontal, LineUp::Vertical] {
                let [p, q] = lined_up(&map, [a, b], to);
                assert!(
                    (p.dist(q) - length).abs() <= tol,
                    "case {case} {to:?}: length"
                );
                assert!(
                    p.lerp(q, 0.5).dist(a.lerp(b, 0.5)) <= tol,
                    "case {case} {to:?}: middle"
                );
                let (pp, qq) = (map.apply(p), map.apply(q));
                let off = if to == LineUp::Horizontal {
                    pp.y - qq.y
                } else {
                    pp.x - qq.x
                };
                assert!(
                    off.abs() <= 4.0 * tol * scale,
                    "case {case} {to:?}: {off} off the paper axis"
                );
            }
            let through = rng.point(1e4);
            let [p, q] = lined_up(&map, [a, b], LineUp::Through(through));
            let Some(way) = (b - a).normalized() else {
                assert_eq!([p, q], [a, b], "case {case}: a line of no length stays");
                continue;
            };
            let centre = map.unapply(through);
            let tol_c = 1e-9 * (1.0 + a.len().max(b.len()) + centre.len());
            assert!(
                (p.dist(q) - length).abs() <= tol_c,
                "case {case}: moved length"
            );
            assert!((q - p).cross(way).abs() <= tol_c, "case {case}: moved way");
            assert!(
                (centre - p).cross(way).abs() <= tol_c,
                "case {case}: not through the point"
            );
        }
    }

    /// A jog goes out and back round the place clicked, on the leg clicked, and both ends stay; near
    /// an end it keeps a piece of the leg, and on a short leg it is a third of it wide.
    #[test]
    fn a_jog_goes_out_and_back_round_the_place_clicked() {
        let line = [v(0.0, 5.0), v(90.0, 5.0)];
        let jog = |at: Vec2, wide: f64, deep: f64| jogged(&line, at, wide, deep).unwrap();
        assert_eq!(
            jog(v(40.0, 6.0), 10.0, 4.0),
            [
                line[0],
                v(35.0, 5.0),
                v(35.0, 9.0),
                v(45.0, 9.0),
                v(45.0, 5.0),
                line[1]
            ]
        );
        assert_eq!(
            jog(v(-20.0, 0.0), 10.0, -4.0),
            [
                line[0],
                v(5.0, 5.0),
                v(5.0, 1.0),
                v(15.0, 1.0),
                v(15.0, 5.0),
                line[1]
            ],
            "kept off the end"
        );
        let widest = jog(v(45.0, 5.0), 1e9, 4.0);
        assert_eq!(
            (widest[1], widest[4]),
            (v(30.0, 5.0), v(60.0, 5.0)),
            "a third of its leg"
        );
        // On the second leg of a line with a step.
        let stepped = [v(0.0, 0.0), v(50.0, 0.0), v(50.0, 20.0), v(110.0, 20.0)];
        let second = jogged(&stepped, v(80.0, 21.0), 6.0, 2.0).unwrap();
        assert_eq!(second[..3], stepped[..3]);
        assert_eq!(
            second[3..],
            [
                v(77.0, 20.0),
                v(77.0, 22.0),
                v(83.0, 22.0),
                v(83.0, 20.0),
                v(110.0, 20.0)
            ]
        );
        let nan = f64::NAN;
        for (wide, deep) in [
            (0.0, 4.0),
            (-1.0, 4.0),
            (nan, 4.0),
            (5.0, 0.0),
            (5.0, nan),
            (5.0, f64::INFINITY),
        ] {
            assert_eq!(
                jogged(&line, v(40.0, 5.0), wide, deep),
                None,
                "{wide} by {deep}"
            );
        }
        assert_eq!(jogged(&line, v(nan, 5.0), 10.0, 4.0), None);
        assert_eq!(
            jogged(&[v(1.0, 1.0), v(1.0, 1.0)], v(1.0, 1.0), 10.0, 4.0),
            None
        );
        assert_eq!(jogged(&[], v(1.0, 1.0), 10.0, 4.0), None);
    }

    /// A step taken out slides the leg after it level with the one before; the next step takes up
    /// the difference. A jog goes whole by either of its steps, and of two jogs the one clicked.
    #[test]
    fn a_step_taken_out_slides_the_later_leg_and_a_jog_goes_whole() {
        let one = [v(0.0, 0.0), v(50.0, 0.0), v(50.0, 20.0), v(110.0, 20.0)];
        assert_eq!(
            step_removed(&one, v(52.0, 9.0), 1e-6).unwrap(),
            [v(0.0, 0.0), v(110.0, 0.0)]
        );
        let stairs = [
            v(0.0, 0.0),
            v(50.0, 0.0),
            v(50.0, 20.0),
            v(80.0, 20.0),
            v(80.0, 25.0),
            v(110.0, 25.0),
        ];
        assert_eq!(
            step_removed(&stairs, v(50.0, 10.0), 1e-6).unwrap(),
            [v(0.0, 0.0), v(80.0, 0.0), v(80.0, 25.0), v(110.0, 25.0)]
        );
        assert_eq!(
            step_removed(&stairs, v(80.0, 23.0), 1e-6).unwrap(),
            [v(0.0, 0.0), v(50.0, 0.0), v(50.0, 20.0), v(110.0, 20.0)]
        );
        let flat = [v(0.0, 5.0), v(90.0, 5.0)];
        let jog = jogged(&flat, v(30.0, 5.0), 10.0, 4.0).unwrap();
        for at in [v(25.0, 7.0), v(35.0, 7.0)] {
            assert_eq!(step_removed(&jog, at, 1e-6).unwrap(), flat, "{at:?}");
        }
        let two = jogged(&jog, v(70.0, 5.0), 10.0, 4.0).unwrap();
        let other = jogged(&flat, v(70.0, 5.0), 10.0, 4.0).unwrap();
        for (at, left) in [(25.0, &other), (35.0, &other), (65.0, &jog), (75.0, &jog)] {
            assert_eq!(
                &step_removed(&two, v(at, 7.0), 1e-6).unwrap(),
                left,
                "the step at {at}"
            );
        }
        assert_eq!(step_removed(&flat, v(30.0, 5.0), 1e-6), None);
        assert_eq!(step_removed(&one, v(f64::NAN, 0.0), 1e-6), None);
    }

    /// Fuzz (#36886): jogs put into a line lying any way, tiny to huge, wherever the click is, keep its
    /// ends, its legs' way and its square corners, and are never wider than a third of their leg;
    /// each taken out again gives the line there was.
    #[test]
    fn a_jog_put_in_and_taken_out_gives_the_line_there_was() {
        let mut rng = crate::test_rng::Rng::new(0x3688_6001);
        for case in 0..4000 {
            let size = rng.wide().max(1.0);
            let (a, way) = (rng.point(size), Vec2::from_angle(rng.range(-7.0, 7.0)));
            let mut line = vec![a, a + way * size];
            for round in 0..5 {
                let at = a.lerp(line[line.len() - 1], rng.range(-0.5, 1.5)) + rng.point(size * 0.1);
                let deep = size
                    * rng.range(0.05, 0.4)
                    * if rng.range(0.0, 1.0) < 0.5 { -1.0 } else { 1.0 };
                let wide = size * rng.range(0.01, 2.0);
                let made = jogged(&line, at, wide, deep).unwrap();
                let tol = 1e-9 * size;
                assert_eq!(
                    (made.len(), made[0], made[made.len() - 1]),
                    (line.len() + 4, line[0], line[line.len() - 1])
                );
                for (i, pair) in made.windows(2).enumerate() {
                    let run = pair[1] - pair[0];
                    let square = if i % 2 == 0 {
                        run.cross(way)
                    } else {
                        run.dot(way)
                    };
                    assert!(
                        square.abs() <= tol && run.len() > 0.0,
                        "case {case}.{round}: piece {i} {run:?}"
                    );
                    assert!(
                        i % 2 == 1 || run.dot(way) > 0.0,
                        "case {case}.{round}: leg {i} runs back"
                    );
                }
                let new = (0..line.len()).find(|&i| made[i] != line[i]).unwrap_or(1);
                let (step, back) = (
                    made[new].lerp(made[new + 1], 0.5),
                    made[new + 2].lerp(made[new + 3], 0.5),
                );
                let leg = line[new - 1].dist(line[new]);
                assert!(
                    made[new].dist(made[new + 3]) <= leg / 3.0 + tol,
                    "case {case}.{round}: too wide"
                );
                for clicked in [step, back] {
                    let again = step_removed(&made, clicked, tol).unwrap();
                    let same = again.len() == line.len()
                        && again
                            .iter()
                            .zip(&line)
                            .all(|(p, q)| p.dist(*q) <= 4.0 * tol);
                    assert!(same, "case {case}.{round}: {line:?} became {again:?}");
                }
                line = made;
            }
        }
    }
}
