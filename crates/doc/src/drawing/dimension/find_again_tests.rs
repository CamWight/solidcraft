use proptest::prelude::*;

use super::*;

/// A point within 50 mm, to a tenth.
fn point() -> impl Strategy<Value = Vec3> {
    prop::array::uniform3(-500..500_i32).prop_map(|[x, y, z]| Vec3::new(f64::from(x), f64::from(y), f64::from(z)) * 0.1)
}

fn stood() -> impl Strategy<Value = Stood> {
    (prop::collection::vec(point(), 1..5), prop::option::of(0.5..40.0)).prop_map(|(points, radius)| Stood { points, radius })
}

proptest! {
    /// A thing is where it was though it runs the other way and each point is off by less than the step, and
    /// isn't once a point is further off, a radius is another or there is one point fewer.
    #[test]
    fn a_thing_is_the_same_only_where_it_was(was in stood(), off in 0.0..0.9_f64, which in 0..4_usize) {
        let step = 0.01;
        let shifted = |by: f64| Stood { points: was.points.iter().rev().map(|p| *p + Vec3::X * by).collect(), radius: was.radius };
        prop_assert!(was.same(&shifted(off * step), step));
        prop_assert!(shifted(off * step).same(&was, step));

        let which = which % was.points.len();
        let mut moved = was.clone();
        moved.points[which] += Vec3::Z * 200.0;
        prop_assert!(!was.same(&moved, step) && !moved.same(&was, step));
        prop_assert!(!was.same_place(&moved, step));

        let mut other = was.clone();
        other.radius = Some(was.radius.map_or(1.0, |radius| radius + 2.0 * SAME_NUMBER));
        prop_assert!(!was.same(&other, step) && was.same_place(&other, step));
        let mut fewer = was.clone();
        fewer.points.pop();
        prop_assert!(!was.same(&fewer, step));
    }

    /// A place is read out of what was kept only when it has every point and number asked for.
    #[test]
    fn a_place_is_read_whole_or_not_at_all(points in 0..6_usize, values in 0..4_usize, from in 0..6_usize, len in 0..6_usize, radius in prop::option::of(0..5_usize)) {
        let last = LastSeen { points: vec![[1.0, 2.0, 3.0]; points], values: vec![4.0; values] };
        let read = Stood::of(Some(&last), from..from + len, radius);
        let whole = from + len <= points && radius.is_none_or(|k| k < values);
        prop_assert_eq!(read.is_some(), whole);
        prop_assert_eq!(read.map(|read| read.points.len()), whole.then_some(len));
        prop_assert!(Stood::of(None, 0..0, None).is_none());
    }
}

/// A whole circle is known by its centre and radius, wherever its seam is; an arc by its ends and middle too.
#[test]
fn a_whole_circle_is_the_same_wherever_it_starts() {
    let on = |x: f64, y: f64| Vec3::new(x, y, 0.0);
    let circle = |start: Vec3| Stood::arc([Vec3::ZERO, start, start * -1.0, start], 5.0, 0.001);
    assert!(circle(on(5.0, 0.0)).same(&circle(on(0.0, 5.0)), 0.001));
    let arc = |start: Vec3, end: Vec3| Stood::arc([Vec3::ZERO, start, on(3.0, 4.0), end], 5.0, 0.001);
    let (a, b) = (on(5.0, 0.0), on(0.0, 5.0));
    assert!(arc(a, b).same(&arc(b, a), 0.001), "the same arc run the other way");
    assert!(!arc(a, b).same(&arc(a, on(-5.0, 0.0)), 0.001) && !arc(a, b).same(&circle(a), 0.001));
}
