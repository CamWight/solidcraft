use super::*;
use crate::drawing::cutting_line::ArrowSide;

use solidcraft_sketch::{LinkGeom, LinkKind, LinkSource};

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn line(kind: SectionKind, points: &[(f64, f64)], arrows: ArrowSide) -> CuttingLine {
    CuttingLine::new(kind, points.iter().map(|&(x, y)| v(x, y)).collect(), arrows).unwrap()
}

/// A line of each kind a drawing cuts.
fn lines() -> [CuttingLine; 4] {
    [
        line(SectionKind::Full, &[(-10.0, 5.0), (110.0, 5.0)], ArrowSide::Left),
        line(SectionKind::Full, &[(-10.0, 5.0), (110.0, 45.0)], ArrowSide::Right),
        line(SectionKind::Half, &[(-10.0, 5.0), (50.0, 5.0), (50.0, -20.0)], ArrowSide::Left),
        line(SectionKind::Offset, &[(-10.0, 5.0), (50.0, 5.0), (50.0, 25.0), (110.0, 25.0)], ArrowSide::Right),
    ]
}

fn why(sketch: &Sketch, was: &CuttingLine) -> String {
    line_from(sketch, was).unwrap_err().to_string()
}

/// A line's sketch draws that very line, with each corner held square, and nothing else is held.
#[test]
fn a_line_and_its_sketch_are_one_line() {
    for line in lines() {
        let sketch = of_line(&line).unwrap();
        assert_eq!(line_from(&sketch, &line).unwrap(), line);
        assert_eq!(sketch.constraints.len(), line.points().len() - 2, "a square corner each: {line:?}");
        assert!(!follows(&sketch) && !is_lost(&sketch));
    }
}

/// The sketch may be drawn anew, its lines in any order and either way round, their ends apart by a
/// rounding: the section looks the way it did. Construction, centerlines and the part's own lines hold
/// the line and are no part of it.
#[test]
fn lines_drawn_anew_keep_the_way_the_section_looks() {
    let was = line(SectionKind::Offset, &[(-10.0, 5.0), (50.0, 5.0), (50.0, 25.0), (110.0, 25.0)], ArrowSide::Right);
    let mut sketch = Sketch::new();
    for (a, b) in [((110.0, 30.0), (60.0, 30.0)), ((60.0, 5.0), (60.0, 30.0)), ((60.0, 5.0 + 1e-8), (-10.0, 5.0))] {
        sketch.add_line(v(a.0, a.1), v(b.0, b.1), None, None, None).unwrap();
    }
    let helper = sketch.add_line(v(0.0, 0.0), v(7.0, 9.0), None, None, None).unwrap();
    sketch.curves[helper].construction = true;
    let axis = sketch.add_line(v(0.0, 0.0), v(9.0, 7.0), None, None, None).unwrap();
    sketch.curves[axis].centerline = true;
    let made = line_from(&sketch, &was).unwrap();
    assert_eq!((made.kind(), made.arrows()), (SectionKind::Offset, ArrowSide::Right));
    let want = [v(-10.0, 5.0), v(60.0, 5.0), v(60.0, 30.0), v(110.0, 30.0)];
    assert!(made.points().iter().zip(want).all(|(p, q)| p.dist(q) < 1e-6), "{made:?}");

    // One line, drawn the other way: a full section with its arrows where they were.
    let mut one = Sketch::new();
    one.add_line(v(110.0, 9.0), v(-10.0, 9.0), None, None, None).unwrap();
    assert_eq!(line_from(&one, &was).unwrap(), line(SectionKind::Full, &[(-10.0, 9.0), (110.0, 9.0)], ArrowSide::Right));
    // Two square ones: the turn says where the arrows go.
    let mut two = Sketch::new();
    two.add_line(v(-10.0, 5.0), v(50.0, 5.0), None, None, None).unwrap();
    two.add_line(v(50.0, 5.0), v(50.0, -20.0), None, None, None).unwrap();
    let half = line_from(&two, &was).unwrap();
    assert_eq!((half.kind(), half.arrows()), (SectionKind::Half, ArrowSide::Left));
}

/// Lines that make no cutting line are refused, each in words of its own.
#[test]
fn lines_that_make_no_cutting_line_say_why() {
    let was = &lines()[0];
    let drawn = |runs: &[[(f64, f64); 2]]| {
        let mut sketch = Sketch::new();
        for [a, b] in runs {
            sketch.add_line(v(a.0, a.1), v(b.0, b.1), None, None, None).unwrap();
        }
        why(&sketch, was)
    };
    assert_eq!(drawn(&[]), "the sketch has no line to cut along");
    let apart = "a cutting line's lines join end to end in one run that never branches or closes";
    assert_eq!(drawn(&[[(0.0, 0.0), (5.0, 0.0)], [(6.0, 0.0), (9.0, 0.0)]]), apart);
    assert_eq!(drawn(&[[(0.0, 0.0), (5.0, 0.0)], [(5.0, 0.0), (5.0, 5.0)], [(5.0, 5.0), (0.0, 0.0)]]), apart);
    let slanted = drawn(&[[(0.0, 0.0), (5.0, 0.0)], [(5.0, 0.0), (9.0, 5.0)]]);
    assert_eq!(slanted, "a half section's cutting line turns a square corner");
    let four = drawn(&[[(0.0, 0.0), (5.0, 0.0)], [(5.0, 0.0), (5.0, 5.0)], [(5.0, 5.0), (9.0, 5.0)], [(9.0, 5.0), (9.0, 9.0)]]);
    assert_eq!(four, "an offset section's cutting line has an even number of points, 4 or more");
    let mut round = of_line(was).unwrap();
    round.add_circle(v(0.0, 0.0), 5.0, None, None).unwrap();
    assert_eq!(why(&round, was), "a cutting line is made of straight lines: make any other curve construction");
}

/// A drag's line is put onto the sketch's own points; one with more points isn't, and a point of the part
/// stays where the part has it.
#[test]
fn a_dragged_line_moves_the_sketchs_points() {
    for was in lines() {
        let by = v(3.0, -4.0);
        let to = CuttingLine::new(was.kind(), was.points().iter().map(|p| *p + by).collect(), was.arrows()).unwrap();
        let moved = moved_onto(&of_line(&was).unwrap(), &was, &to).unwrap();
        assert!(same(&line_from(&moved, &was).unwrap(), &to), "{was:?}");
    }
    let [full, .., offset] = lines();
    assert_eq!(moved_onto(&of_line(&full).unwrap(), &full, &offset), None);
    let mut held = of_line(&full).unwrap();
    let source = LinkSource::Vertex { body: "Plate".into(), at: cad_values::Vec3::ZERO };
    let link = held.add_link(LinkKind::Project, source, &[LinkGeom::Point(v(0.0, 0.0))]).unwrap();
    let corner = held.link_points(&link)[0];
    held.curves[0].kind = CurveKind::Line { a: corner, b: 2 };
    let to = line(SectionKind::Full, &[(5.0, 5.0), (110.0, 5.0)], ArrowSide::Left);
    assert_eq!(moved_onto(&held, &full, &to).unwrap().point(corner), Some(v(0.0, 0.0)));
}

/// A step put in makes the lines round it again: what holds the ends stays, a dimension on the line that
/// was split goes and is counted; taken out again, a dimension on the step goes.
#[test]
fn a_step_keeps_what_still_fits() {
    let full = lines()[0].clone();
    let mut sketch = of_line(&full).unwrap();
    let hole = sketch.add_point(v(-10.0, 0.0), None).unwrap();
    tie(&mut sketch, &full, 0, Hold::Upright, hole).unwrap();
    keep_way(&mut sketch, &full).unwrap();
    sketch.add_constraint(ConstraintKind::Length { l: 0, value: 120.0 }, Some("120".into())).unwrap();
    let stepped = full.with_step(v(50.0, 5.0), 20.0, 10.0).unwrap();
    let (made, gone) = rebuilt(&sketch, &full, &stepped).unwrap();
    assert!(same(&line_from(&made, &full).unwrap(), &stepped), "{made:?}");
    assert_eq!(gone, 1, "the length of the line that is gone");
    assert!(made.constraints.iter().any(|c| matches!(c.kind, ConstraintKind::VerticalPoints { .. })), "the tie of its end stays");
    let level = |sketch: &Sketch| sketch.constraints.iter().filter(|c| matches!(c.kind, ConstraintKind::Horizontal { .. })).count();
    assert_eq!((level(&sketch), level(&made)), (1, 1), "the line is still held level");
    let (back, gone) = rebuilt(&made, &stepped, &full).unwrap();
    assert!(same(&line_from(&back, &stepped).unwrap(), &full));
    assert_eq!((gone, back.curves.len()), (0, 1));
    assert!(back.constraints.iter().any(|c| matches!(c.kind, ConstraintKind::VerticalPoints { .. })));
}

/// A line keeps its way only when it was drawn level or upright.
#[test]
fn a_level_line_is_kept_level_and_a_slanted_one_is_free() {
    for (line, kept) in lines().into_iter().zip([true, false, true, true]) {
        let mut sketch = of_line(&line).unwrap();
        keep_way(&mut sketch, &line).unwrap();
        assert_eq!(sketch.constraints.iter().any(|c| matches!(c.kind, ConstraintKind::Horizontal { .. })), kept, "{line:?}");
    }
}

proptest::proptest! {
    /// Fuzz (#36887): lines drawn anywhere in any number either make a cutting line the drawing keeps, or say
    /// why not; one read back from a cutting line's own sketch, put anywhere, is that line.
    #[test]
    fn any_sketch_makes_a_line_or_says_why(
        points in proptest::collection::vec((-1e3f64..1e3, -1e3f64..1e3), 0..12),
        joined in proptest::bool::ANY,
        by in (-1e3f64..1e3, -1e3f64..1e3),
        pick in 0usize..4,
    ) {
        let was = lines()[pick].clone();
        let mut sketch = Sketch::new();
        let step = if joined { 1 } else { 2 };
        for pair in points.windows(2).step_by(step) {
            let _ = sketch.add_line(v(pair[0].0, pair[0].1), v(pair[1].0, pair[1].1), None, None, None);
        }
        if let Ok(made) = line_from(&sketch, &was) {
            proptest::prop_assert!(CuttingLine::new(made.kind(), made.points().to_vec(), made.arrows()).is_ok());
        }
        let to = CuttingLine::new(was.kind(), was.points().iter().map(|p| *p + v(by.0, by.1)).collect(), was.arrows()).unwrap();
        let moved = moved_onto(&of_line(&was).unwrap(), &was, &to).unwrap();
        proptest::prop_assert!(same(&line_from(&moved, &was).unwrap(), &to));
    }
}
