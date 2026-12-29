use super::*;

const BOX: [[f64; 2]; 4] = [[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]];

/// The reason `points` with arcs `arc_mm` long are refused, if they are.
fn refusal(points: &[[f64; 2]], arc_mm: f64) -> Option<&'static str> {
    check_outline(points, arc_mm).err().map(|e| e.reason)
}

/// The outline's rules, each at its bound: the least area, a crossing outline, the shortest side
/// (0.1 mm) and the most arcs (4 sides of 2500 mm in 1 mm arcs are 10,000; sides of 2500.6 mm round
/// to 10,004).
#[test]
fn an_outlines_rules_hold_at_their_bounds() {
    assert_eq!(refusal(&BOX, 10.0), None);
    assert_eq!(refusal(&BOX[..2], 10.0), Some("a cloud's outline has 3 to 200 corners"));
    // A sliver 100 mm long closes 50 mm² per mm of height: 0.019 mm high is 0.95 mm².
    assert_eq!(refusal(&[[0.0, 0.0], [100.0, 0.0], [50.0, 0.019]], 10.0), Some("a cloud closes at least 1 mm²"));
    assert_eq!(refusal(&[[0.0, 0.0], [100.0, 0.0], [50.0, 0.0200001]], 10.0), None);
    assert_eq!(refusal(&[[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]], 10.0), Some("a cloud closes at least 1 mm²"));
    assert_eq!(refusal(&[[0.0, 0.0], [f64::NAN, 0.0], [0.0, 5.0]], 10.0), Some("a cloud closes at least 1 mm²"));
    // Its first side, y = x, and its third, (20, 0) to (0, 30), cross at (12, 12); it closes 100 mm².
    let bow_tie = [[0.0, 0.0], [20.0, 20.0], [20.0, 0.0], [0.0, 30.0]];
    assert_eq!(refusal(&bow_tie, 10.0), Some("a cloud's outline never crosses itself"));
    assert_eq!(refusal(&[[0.0, 0.0], [0.09, 0.0], [0.0, 30.0]], 10.0), Some("a cloud's corners are at least 0.1 mm apart"));
    assert_eq!(refusal(&[[0.0, 0.0], [0.1, 0.0], [0.0, 30.0]], 10.0), None);
    let square = |side: f64| [[0.0, 0.0], [side, 0.0], [side, side], [0.0, side]];
    assert_eq!(refusal(&square(2500.0), 1.0), None);
    assert_eq!(refusal(&square(2500.6), 1.0), Some("a cloud draws at most 10,000 arcs: make its arcs longer"));
}

/// Random corners, crossing or not, of any size and arc size: the rules decide without a panic, and
/// the arcs of those kept are finite.
#[test]
fn fuzzed_outlines_never_panic_the_rules() {
    let mut seed: u64 = 0xc10d;
    let mut unit = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    const NUMBERS: [f64; 8] = [0.0, -1.0, 1e-300, 0.05, 4999.0, 5001.0, f64::NAN, f64::INFINITY];
    let mut kept = 0;
    for round in 0..3000 {
        let n = [0, 1, 2, 3, 4, 7, 50, 201][round % 8];
        let mut number = || if round % 5 == 0 { NUMBERS[(unit() * 8.0) as usize % 8] } else { unit() * 100.0 };
        let points: Vec<[f64; 2]> = (0..n).map(|_| [number(), number()]).collect();
        let arc_mm = [0.5, 1.0, 10.0, 50.0, f64::NAN][round % 5];
        if check_outline(&points, arc_mm).is_ok() {
            kept += 1;
            let arcs = cloud_arcs(&points, arc_mm, anticlockwise(&points));
            assert!(
                arcs.iter().all(|seg| matches!(seg, Seg2::Arc { center, radius, .. } if center.is_finite() && radius.is_finite())),
                "round {round}"
            );
        }
    }
    assert!(kept > 0, "some outlines are kept");
}

/// Each arc of `arcs`: where it starts, its middle and where it ends.
fn arc_points(arcs: &[Seg2]) -> Vec<(Vec2, Vec2, Vec2)> {
    let at = |center: Vec2, radius: f64, t: f64| center + Vec2::from_angle(t) * radius;
    let ends = |seg: &Seg2| match *seg {
        Seg2::Arc { center, radius, start, sweep } => {
            (at(center, radius, start), at(center, radius, start + sweep / 2.0), at(center, radius, start + sweep))
        }
        _ => panic!("a cloud draws arcs only: {seg:?}"),
    };
    arcs.iter().map(ends).collect()
}

/// Worked by hand: a 40 x 20 mm box with 10 mm arcs cuts its long sides into 4 chords and its short
/// ones into 2, 12 arcs of radius 10 / √3 turning 120°. Each bulges out of the box by
/// 10 / √3 - 10 / (2√3) = 10 / (2√3) mm at its middle, and each starts where the one before ends.
#[test]
fn a_cloud_round_a_box_draws_120_degree_arcs_bulging_outward() {
    let arcs = cloud_arcs(&BOX, 10.0, true);
    assert_eq!(arcs.len(), 12);
    let bulge = 10.0 / (2.0 * 3f64.sqrt());
    for seg in &arcs {
        let Seg2::Arc { radius, sweep, .. } = *seg else { panic!("{seg:?}") };
        assert!((radius - 10.0 / 3f64.sqrt()).abs() < 1e-12 && (sweep - CLOUD_SWEEP).abs() < 1e-12, "{seg:?}");
    }
    let points = arc_points(&arcs);
    assert!(points[0].0.dist(Vec2::ZERO) < 1e-12, "it starts on the first corner");
    for (k, (_, _, end)) in points.iter().enumerate() {
        let next = points[(k + 1) % points.len()].0;
        assert!(end.dist(next) < 1e-9, "arc {k} ends where the next starts");
    }
    // The first chord runs (0, 0) to (10, 0): its arc's middle is below it. The long side's last
    // arc ends on the corner (40, 0). The short side's first chord, (40, 0) to (40, 5), bulges right.
    assert!(points[0].1.dist(Vec2::new(5.0, -bulge)) < 1e-9, "{:?}", points[0].1);
    assert!(points[3].2.dist(Vec2::new(40.0, 0.0)) < 1e-9);
    assert!(points[4].1.dist(Vec2::new(40.0 + bulge, 2.5)) < 1e-9, "{:?}", points[4].1);
    // A side under half an arc long is still one chord, and one 14 mm long with 10 mm arcs is one.
    assert_eq!(cloud_arcs(&[[0.0, 0.0], [14.0, 0.0], [14.0, 4.0]], 10.0, true).len(), 3);
}

/// Drawn clockwise, the same box gives the same arcs, still bulging out of it: they turn the other
/// way.
#[test]
fn a_clockwise_cloud_still_bulges_outward() {
    let clockwise: Vec<[f64; 2]> = BOX.iter().rev().copied().collect();
    assert!(!anticlockwise(&clockwise) && anticlockwise(&BOX));
    let arcs = cloud_arcs(&clockwise, 10.0, false);
    assert_eq!(arcs.len(), 12);
    let inside = |p: Vec2| p.x > 0.0 && p.x < 40.0 && p.y > 0.0 && p.y < 20.0;
    for (seg, (_, middle, _)) in arcs.iter().zip(arc_points(&arcs)) {
        let Seg2::Arc { sweep, .. } = *seg else { panic!("{seg:?}") };
        assert!((sweep + CLOUD_SWEEP).abs() < 1e-12, "{seg:?}");
        assert!(!inside(middle), "{middle:?}");
    }
    let sorted_middles = |arcs: &[Seg2]| {
        let mut middles: Vec<[f64; 2]> = arc_points(arcs).iter().map(|(_, m, _)| [m.x, m.y]).collect();
        middles.sort_by(|a, b| a.partial_cmp(b).unwrap());
        middles
    };
    for (a, b) in sorted_middles(&cloud_arcs(&BOX, 10.0, true)).iter().zip(&sorted_middles(&arcs)) {
        assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9, "{a:?} {b:?}");
    }
}

/// Random outlines, star-shaped round a centre so they never cross, with sides from 0.1 mm to
/// 4000 mm, drawn either way round, in arcs of 1 to 50 mm: every arc is finite and starts where the
/// one before ends, the count is each side's chords summed, and each arc bulges away from the
/// centre.
#[test]
fn fuzzed_clouds_close_with_no_gap_and_bulge_outward() {
    let mut seed: u64 = 0xc10d;
    let mut unit = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for round in 0..2000 {
        let n = 3 + (unit() * [5.0, 40.0, 197.0][round % 3]) as usize;
        let scale = [3.0, 20.0, 1000.0][round % 3];
        let mut angles: Vec<f64> = (0..n).map(|_| unit() * std::f64::consts::TAU).collect();
        angles.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let centre = Vec2::new(unit() * 200.0, unit() * 200.0);
        let mut points: Vec<[f64; 2]> = angles.iter().map(|t| centre + Vec2::from_angle(*t) * (scale * (0.2 + unit()))).map(|p| [p.x, p.y]).collect();
        if round % 2 == 1 {
            points.reverse();
        }
        // The centre is inside, and sees every side from inside, while no gap between corners is a
        // half turn or more.
        let gaps = angles.windows(2).map(|w| w[1] - w[0]).chain([angles[0] + std::f64::consts::TAU - angles[n - 1]]);
        let centre_inside = gaps.fold(0.0, f64::max) < std::f64::consts::PI;
        let arc_mm = 1.0 + unit() * 49.0;
        let arcs = cloud_arcs(&points, arc_mm, anticlockwise(&points));
        let sides = points.iter().zip(points.iter().cycle().skip(1));
        let count: usize = sides.map(|(a, b)| chords(Vec2::from(*a).dist(Vec2::from(*b)), arc_mm)).sum();
        assert_eq!(arcs.len(), count, "round {round}");
        let ends = arc_points(&arcs);
        for (k, (start, middle, end)) in ends.iter().enumerate() {
            assert!(start.is_finite() && middle.is_finite() && end.is_finite(), "round {round} arc {k}");
            let next = ends[(k + 1) % ends.len()].0;
            assert!(end.dist(next) <= 1e-9 * (1.0 + end.dist(Vec2::ZERO)), "round {round} arc {k}: {end:?} {next:?}");
            // The middle of the arc is farther from the centre than the middle of its chord.
            let outward = middle.dist(centre) > start.lerp(*end, 0.5).dist(centre) - 1e-9;
            assert!(outward || !centre_inside, "round {round} arc {k} bulges in");
        }
    }
}
