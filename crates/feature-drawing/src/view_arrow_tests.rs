use super::*;
use solidcraft_math::{Seg2Geom, Vec3};

/// The front view's basis: paper x along the design's X, paper y along its Z, looking along +Y.
fn front() -> Plane {
    Plane { origin: Vec3::new(0.0, 0.0, 0.0), x: Vec3::new(1.0, 0.0, 0.0), y: Vec3::new(0.0, 0.0, 1.0) }
}

fn close(a: Vec2, b: Vec2) -> bool {
    (a - b).len() < 1e-12
}

/// The right view looks along -X: on the front view's paper, from its right side into it. A view
/// square onto a face sloped 30° from the top (its outward normal (sin 30°, 0, cos 30°), which the
/// front view sees edge-on) looks along (-1/2, 0, -√3/2): on the front's paper (-1/2, -√3/2), square
/// to the line the face shows as, which runs along (√3/2, -1/2). A view looking along the front's own
/// line of sight has no way to point on its paper.
#[test]
fn a_view_looks_on_its_parents_paper_square_to_the_fold_line() {
    let right = Plane { origin: Vec3::new(0.0, 0.0, 0.0), x: Vec3::new(0.0, 1.0, 0.0), y: Vec3::new(0.0, 0.0, 1.0) };
    assert!(close(looking_on(&front(), &right).unwrap(), Vec2::new(-1.0, 0.0)));
    let (s, c) = (0.5, 3f64.sqrt() / 2.0);
    // Paper x down the slope's width, paper y along the block: x × y points back out of the face.
    let onto_slope = Plane { origin: Vec3::new(0.0, 0.0, 0.0), x: Vec3::new(-c, 0.0, s), y: Vec3::new(0.0, -1.0, 0.0) };
    let looking = looking_on(&front(), &onto_slope).unwrap();
    assert!(close(looking, Vec2::new(-s, -c)), "{looking:?}");
    assert!(looking.dot(Vec2::new(c, -s)).abs() < 1e-12, "square to the fold line");
    assert_eq!(looking_on(&front(), &front()), None, "along the parent's own line of sight");
    let broken = Plane { origin: Vec3::new(0.0, 0.0, 0.0), x: Vec3::new(f64::NAN, 0.0, 0.0), y: Vec3::new(0.0, 0.0, 1.0) };
    assert_eq!(looking_on(&front(), &broken), None);
    assert_eq!(looking_on(&broken, &right), None);
}

/// Pointing left into a parent 50 by 10 round (150, 150), the arrow stands right of it: its tip
/// [`GAP_MM`] past the right side on the middle's line, its tail [`LENGTH_MM`] further right, and its
/// letter's box [`GAP_MM`] past the tail, its middle on the line. An offset moves all three.
#[test]
fn an_arrow_stands_a_gap_past_its_parents_outline() {
    let outline = Aabb2 { min: Vec2::new(125.0, 145.0), max: Vec2::new(175.0, 155.0) };
    let half = Vec2::new(1.75, 2.5);
    let arrow = place(outline, Vec2::new(-2.0, 0.0), half, Vec2::ZERO).unwrap();
    assert_eq!(arrow.direction, Vec2::new(-1.0, 0.0), "made a unit");
    assert_eq!(arrow.tip, Vec2::new(175.0 + GAP_MM, 150.0));
    assert_eq!(arrow.tail, Vec2::new(175.0 + GAP_MM + LENGTH_MM, 150.0));
    let middle = Vec2::new(175.0 + GAP_MM + LENGTH_MM + GAP_MM + half.x, 150.0);
    assert!(close(arrow.letter.center(), middle) && close(arrow.letter.size(), half * 2.0), "{:?}", arrow.letter);
    let moved = place(outline, Vec2::new(-1.0, 0.0), half, Vec2::new(4.0, -6.0)).unwrap();
    let by = Vec2::new(4.0, -6.0);
    assert!(close(moved.tip, arrow.tip + by) && close(moved.tail, arrow.tail + by) && close(moved.letter.center(), middle + by));
    // Pointing down, it stands over the top side, its letter over its tail.
    let down = place(outline, Vec2::new(0.0, -1.0), half, Vec2::ZERO).unwrap();
    assert_eq!(down.tip, Vec2::new(150.0, 155.0 + GAP_MM));
    assert!(close(down.letter.center(), Vec2::new(150.0, 155.0 + GAP_MM + LENGTH_MM + GAP_MM + half.y)));
}

/// Looking down a 30° slope, (1/2, -√3/2), into an outline 25 by 10: the line back from its middle
/// leaves it through the top side, 5 / (√3/2) along, before the right side's 12.5 / (1/2), so the tip
/// is that far and [`GAP_MM`] more up the line, on the line through the middle.
#[test]
fn a_slanted_arrow_leaves_the_side_it_meets_first() {
    let outline = Aabb2 { min: Vec2::new(87.5, 95.0), max: Vec2::new(112.5, 105.0) };
    let along = Vec2::new(0.5, -(3f64.sqrt()) / 2.0);
    let arrow = place(outline, along, Vec2::new(1.75, 2.5), Vec2::ZERO).unwrap();
    let out = 5.0 / (3f64.sqrt() / 2.0);
    assert!(close(arrow.tip, Vec2::new(100.0, 100.0) - along * (out + GAP_MM)), "{:?}", arrow.tip);
    assert!(close(arrow.tail, arrow.tip - along * LENGTH_MM));
    let reach = 0.5 * 1.75 + 3f64.sqrt() / 2.0 * 2.5;
    assert!(close(arrow.letter.center(), arrow.tail - along * (GAP_MM + reach)), "{:?}", arrow.letter);
    // Its middle is on the arrow's line: no step sideways.
    assert!((arrow.letter.center() - Vec2::new(100.0, 100.0)).cross(along).abs() < 1e-9);
}

/// The arrow's strokes: its line from the head's base to its tail, then the head, filled, pointing at
/// the tip.
#[test]
fn an_arrow_draws_its_line_and_its_filled_head() {
    let outline = Aabb2 { min: Vec2::new(0.0, 0.0), max: Vec2::new(20.0, 10.0) };
    let arrow = place(outline, Vec2::new(0.0, -1.0), Vec2::new(1.0, 1.0), Vec2::ZERO).unwrap();
    let drawn = items(&arrow, 0.25).unwrap();
    let Some(Item::Stroke { path, closed: false, .. }) = drawn.first() else { panic!("{drawn:?}") };
    let ends: Vec<Vec2> = path.iter().flat_map(|seg| [seg.start(), seg.end()]).collect();
    assert_eq!(ends.last(), Some(&arrow.tail), "{ends:?}");
    assert!(close(ends[0], arrow.tip + Vec2::new(0.0, 3.5)), "the line starts at the head's base: {ends:?}");
    let Some(Item::Fill { region }) = drawn.get(1) else { panic!("{drawn:?}") };
    assert!(region.outer.segs.iter().any(|seg| seg.start() == arrow.tip), "the head points at the tip");
}

/// What the arrow can't be placed or set from is refused, never a panic: an empty or broken outline, a
/// direction of no length or not finite, a letter size below 0 or not finite, an offset not finite,
/// and a place past the paper.
#[test]
fn a_hostile_arrow_is_refused() {
    let outline = Aabb2 { min: Vec2::new(0.0, 0.0), max: Vec2::new(20.0, 10.0) };
    let (left, half) = (Vec2::new(-1.0, 0.0), Vec2::new(1.0, 1.0));
    let broken = [
        place(Aabb2::EMPTY, left, half, Vec2::ZERO),
        place(Aabb2 { min: Vec2::new(f64::NAN, 0.0), max: Vec2::new(1.0, 1.0) }, left, half, Vec2::ZERO),
        place(Aabb2 { min: Vec2::new(0.0, 0.0), max: Vec2::new(f64::INFINITY, 1.0) }, left, half, Vec2::ZERO),
        place(outline, Vec2::ZERO, half, Vec2::ZERO),
        place(outline, Vec2::new(f64::NAN, 1.0), half, Vec2::ZERO),
        place(outline, Vec2::new(f64::INFINITY, 0.0), half, Vec2::ZERO),
        place(outline, left, Vec2::new(-1.0, 1.0), Vec2::ZERO),
        place(outline, left, Vec2::new(f64::NAN, 1.0), Vec2::ZERO),
        place(outline, left, half, Vec2::new(f64::NAN, 0.0)),
        place(outline, left, half, Vec2::new(1e300, 0.0)),
        place(Aabb2 { min: Vec2::new(-1e300, 0.0), max: Vec2::new(1e300, 1.0) }, Vec2::new(1.0, 0.0), half, Vec2::ZERO),
    ];
    for (n, placed) in broken.iter().enumerate() {
        assert!(placed.is_err(), "{n}: {placed:?}");
    }
    // A box of no size still has a side to stand beside: its middle.
    let point = Aabb2 { min: Vec2::new(5.0, 5.0), max: Vec2::new(5.0, 5.0) };
    assert_eq!(place(point, left, half, Vec2::ZERO).unwrap().tip, Vec2::new(5.0 + GAP_MM, 5.0));
}
