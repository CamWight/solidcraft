use cad_values::{Loop2, Region2, Seg2, Vec2};
use solidcraft_geom::paper::{Clip, Dashes, Grid, Group, Item, ObjectKind, Scene};
use solidcraft_geom::prelude::*;

use super::*;

fn p(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn line(a: Vec2, b: Vec2) -> Seg2 {
    Seg2::Line { a, b }
}

/// A solid open stroke along `path`, `width_mm` wide.
fn stroke(path: Vec<Seg2>, width_mm: f64) -> Item {
    Item::Stroke { path, closed: false, width_mm, pattern: None }
}

/// A solid open straight stroke from `a` to `b`, 0.5 mm wide.
fn edge(a: Vec2, b: Vec2) -> Item {
    stroke(vec![line(a, b)], 0.5)
}

/// A hidden line: a dashed stroke from `a` to `b`, 0.25 mm wide.
fn hidden(a: Vec2, b: Vec2) -> Item {
    Item::Stroke { path: vec![line(a, b)], closed: false, width_mm: 0.25, pattern: Some(Dashes { lengths_mm: vec![3.0, 1.5], phase_mm: 0.0 }) }
}

fn view(items: Vec<Item>) -> Group {
    Group { object: 1, kind: ObjectKind::View, items }
}

fn sheet(groups: Vec<Group>) -> Scene {
    Scene::new(p(420.0, 297.0), groups)
}

/// The scene's chains, group by group.
fn chains_of(scene: &Scene) -> Vec<Vec<Chain>> {
    chains(&scene.prepare().unwrap())
}

/// The scene on the nanometre grid.
fn grid_of(scene: &Scene) -> OnGrid {
    scene.prepare().unwrap().on_grid(Grid::NANOMETRE).unwrap()
}

/// Each group's marks on `on`, the scene's nanometre grid, and how many joints parted there.
fn marks_of<'a>(scene: &Scene, on: &'a OnGrid) -> (Vec<Vec<Mark<'a>>>, usize) {
    let (drawn, parted) = drawn_groups(&scene.prepare().unwrap(), on);
    (drawn.into_iter().map(|d| d.marks).collect(), parted)
}

fn gp(x: f64, y: f64) -> GridPoint {
    GridPoint { x: (x * 1e6).round() as i64, y: (y * 1e6).round() as i64 }
}

/// A box's four sides, given in any order and either way round, are one closed chain: on the grid
/// one path round the box, its closing line left to the writer's close, 0.5 mm wide.
#[test]
fn a_boxs_four_sides_join_into_one_closed_path() {
    let scene = sheet(vec![view(vec![
        edge(p(0.0, 0.0), p(40.0, 0.0)),
        edge(p(40.0, 20.0), p(40.0, 0.0)),
        edge(p(40.0, 20.0), p(0.0, 20.0)),
        edge(p(0.0, 0.0), p(0.0, 20.0)),
    ])]);
    assert_eq!(chains_of(&scene), [vec![Chain { strokes: vec![(0, false), (1, true), (2, false), (3, true)], closed: true }]]);
    let on = grid_of(&scene);
    let (marks, parted) = marks_of(&scene, &on);
    let path = GridPath {
        start: gp(0.0, 0.0),
        pieces: vec![Piece::Line { to: gp(40.0, 0.0) }, Piece::Line { to: gp(40.0, 20.0) }, Piece::Line { to: gp(0.0, 20.0) }],
        closed: true,
    };
    assert_eq!(marks, [vec![Mark::Joined { width: 500_000, path }]]);
    assert_eq!(parted, 0);
}

/// A visible edge meeting a hidden one at a corner: both keep their ends, each drawn as it is.
#[test]
fn a_visible_edge_meeting_a_hidden_one_keeps_both_ends() {
    let scene = sheet(vec![view(vec![edge(p(0.0, 0.0), p(10.0, 0.0)), hidden(p(10.0, 0.0), p(10.0, 10.0))])]);
    assert_eq!(chains_of(&scene), [Vec::<Chain>::new()]);
    let on = grid_of(&scene);
    let (marks, _) = marks_of(&scene, &on);
    assert!(marks[0].iter().all(|m| matches!(m, Mark::Item(_))) && marks[0].len() == 2, "{marks:?}");
}

/// Strokes of two widths, strokes with a fill between them, strokes of two groups and a closed
/// stroke meet at corners, and none joins.
#[test]
fn only_open_solid_strokes_of_one_width_in_one_run_join() {
    let (a, b, c) = (p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0));
    let widths = sheet(vec![view(vec![edge(a, b), stroke(vec![line(b, c)], 0.25)])]);
    assert_eq!(chains_of(&widths), [Vec::<Chain>::new()]);
    let square = Region2 { outer: Loop2::polygon(&[p(50.0, 50.0), p(60.0, 50.0), p(60.0, 60.0)]), holes: vec![] };
    let fill = sheet(vec![view(vec![edge(a, b), Item::Fill { region: square }, edge(b, c)])]);
    assert_eq!(chains_of(&fill), [Vec::<Chain>::new()]);
    let groups = sheet(vec![view(vec![edge(a, b)]), view(vec![edge(b, c)])]);
    assert_eq!(chains_of(&groups), [Vec::<Chain>::new(), Vec::new()]);
    let triangle = Item::Stroke { path: vec![line(a, b), line(b, c), line(c, a)], closed: true, width_mm: 0.5, pattern: None };
    let closed = sheet(vec![view(vec![triangle, edge(b, p(20.0, 0.0))])]);
    assert_eq!(chains_of(&closed), [Vec::<Chain>::new()]);
    // The same corner, solid, one width, one run: joined.
    let joined = sheet(vec![view(vec![edge(a, b), edge(b, c)])]);
    assert_eq!(chains_of(&joined), [vec![Chain { strokes: vec![(0, false), (1, false)], closed: false }]]);
}

/// A stroke with a 45° turn of its own (a leader's shoulder) doesn't join; one turning 20° does.
#[test]
fn a_stroke_with_a_sharp_turn_of_its_own_does_not_join() {
    let bent = |degrees: f64| {
        let a = degrees.to_radians();
        let corner = p(10.0, 0.0);
        let end = corner + Vec2::from_angle(a) * 10.0;
        let out = Vec2::from_angle(a + std::f64::consts::FRAC_PI_2) * 10.0;
        sheet(vec![view(vec![stroke(vec![line(p(0.0, 0.0), corner), line(corner, end)], 0.5), edge(end, end + out)])])
    };
    assert_eq!(chains_of(&bent(45.0)), [Vec::<Chain>::new()]);
    assert_eq!(chains_of(&bent(20.0)), [vec![Chain { strokes: vec![(0, false), (1, false)], closed: false }]]);
}

/// A chain is drawn where its last stroke stands: the first side moves up past the hidden line
/// between them, which is drawn as it is.
#[test]
fn a_chain_is_drawn_where_its_last_stroke_stands() {
    let scene = sheet(vec![view(vec![edge(p(0.0, 0.0), p(10.0, 0.0)), hidden(p(30.0, 0.0), p(30.0, 10.0)), edge(p(10.0, 0.0), p(10.0, 10.0))])]);
    let on = grid_of(&scene);
    let (marks, _) = marks_of(&scene, &on);
    let [Mark::Item(GridItem::Stroke { dashes: Some(_), .. }), Mark::Joined { path, .. }] = marks[0].as_slice() else {
        panic!("the hidden line, then the joined sides: {marks:?}")
    };
    assert_eq!((path.start, end(path), path.pieces.len(), path.closed), (gp(0.0, 0.0), gp(10.0, 10.0), 2, false));
}

/// A detail view's clip cuts first, then the parts that meet join.
#[test]
fn clipped_parts_that_meet_join() {
    let mut scene = sheet(vec![view(vec![edge(p(-10.0, 10.0), p(10.0, 10.0)), edge(p(10.0, 10.0), p(10.0, -10.0))])]);
    scene.clips = vec![(1, Clip::Rect { min: p(0.0, 0.0), max: p(20.0, 20.0) })];
    assert_eq!(chains_of(&scene), [vec![Chain { strokes: vec![(0, false), (1, false)], closed: false }]]);
    let on = grid_of(&scene);
    let (marks, _) = marks_of(&scene, &on);
    let [Mark::Joined { path, .. }] = marks[0].as_slice() else { panic!("one joined path: {marks:?}") };
    assert_eq!((path.start, end(path)), (gp(0.0, 10.0), gp(10.0, 0.0)));
}

/// Ends that meet in the scene but round to two points on the grid part there, counted: an L is
/// then its two strokes as they are, and a box one open path from the parting round to it.
#[test]
fn ends_that_round_apart_on_the_grid_part_there_and_are_counted() {
    // 10.0000004999 mm is 10000000 nm, 10.0000005001 mm 10000001: 2e-10 mm apart, within EPS.
    let (low, high) = (10.000_000_499_9, 10.000_000_500_1);
    let l = sheet(vec![view(vec![edge(p(0.0, 0.0), p(low, 0.0)), edge(p(high, 0.0), p(high, 10.0))])]);
    assert_eq!(chains_of(&l)[0].len(), 1);
    let on = grid_of(&l);
    let (marks, parted) = marks_of(&l, &on);
    assert!(marks[0].iter().all(|m| matches!(m, Mark::Item(_))) && marks[0].len() == 2, "{marks:?}");
    assert_eq!(parted, 1);
    let square = sheet(vec![view(vec![
        edge(p(0.0, 0.0), p(low, 0.0)),
        edge(p(high, 0.0), p(10.0, 10.0)),
        edge(p(10.0, 10.0), p(0.0, 10.0)),
        edge(p(0.0, 10.0), p(0.0, 0.0)),
    ])]);
    let on = grid_of(&square);
    let (marks, parted) = marks_of(&square, &on);
    let [Mark::Joined { path, .. }] = marks[0].as_slice() else { panic!("one joined path: {marks:?}") };
    assert_eq!(parted, 1);
    assert_eq!((path.start, end(path), path.pieces.len(), path.closed), (gp(high, 0.0), gp(low, 0.0), 4, false));
}

/// A group whose grid doesn't match it item for item is drawn as the grid has it, and a chain
/// that names an item the group hasn't got places nothing: no panic either way.
#[test]
fn a_group_that_does_not_match_its_grid_is_drawn_as_the_grid_has_it() {
    let l = view(vec![edge(p(0.0, 0.0), p(10.0, 0.0)), edge(p(10.0, 0.0), p(10.0, 10.0))]);
    let chains = group_chains(&l);
    assert_eq!(chains.len(), 1);
    let other = sheet(vec![view(vec![edge(p(0.0, 0.0), p(10.0, 0.0))])]);
    let on = other.prepare().unwrap().on_grid(Grid::NANOMETRE).unwrap();
    let mut parted = 0;
    let shown = drawn(&l, &chains, &on.groups[0], &mut parted);
    assert_eq!(shown, Drawn::from(&on.groups[0]));
    assert_eq!(parted, 0);
    let stray = [Chain { strokes: vec![(5, false), (0, false)], closed: false }];
    assert_eq!(places(2, &stray, |_| true), [Place::Alone, Place::Alone]);
}

/// A path reversed runs from its end to its start, each piece to where the one before ended: an
/// arc the other way round, a cubic's controls swapped. Reversed twice it is itself.
#[test]
fn a_reversed_path_runs_backwards_piece_by_piece() {
    let g = |x: i64, y: i64| GridPoint { x, y };
    let path = GridPath {
        start: g(0, 0),
        pieces: vec![
            Piece::Line { to: g(10, 0) },
            Piece::Arc { radius: 10, clockwise: false, to: g(20, 10) },
            Piece::Cubic { c1: g(21, 15), c2: g(25, 19), to: g(30, 20) },
            Piece::Quadratic { c: g(35, 25), to: g(40, 20) },
        ],
        closed: false,
    };
    let back = reversed(&path);
    assert_eq!(
        back,
        GridPath {
            start: g(40, 20),
            pieces: vec![
                Piece::Quadratic { c: g(35, 25), to: g(30, 20) },
                Piece::Cubic { c1: g(25, 19), c2: g(21, 15), to: g(20, 10) },
                Piece::Arc { radius: 10, clockwise: true, to: g(10, 0) },
                Piece::Line { to: g(0, 0) },
            ],
            closed: false,
        }
    );
    assert_eq!(reversed(&back), path);
}

/// What DXF writes for a chain: the strokes' own pieces end to end, a stroke the chain runs
/// against reversed piece by piece.
#[test]
fn a_joined_path_reverses_the_strokes_it_runs_against() {
    let l = view(vec![edge(p(0.0, 0.0), p(10.0, 0.0)), stroke(vec![line(p(10.0, 20.0), p(10.0, 10.0)), line(p(10.0, 10.0), p(10.0, 0.0))], 0.5)]);
    let chains = group_chains(&l);
    assert_eq!(chains, [Chain { strokes: vec![(0, false), (1, true)], closed: false }]);
    assert_eq!(
        joined_path(&l, &chains[0]),
        Some(vec![line(p(0.0, 0.0), p(10.0, 0.0)), line(p(10.0, 0.0), p(10.0, 10.0)), line(p(10.0, 10.0), p(10.0, 20.0))])
    );
    let missing = Chain { strokes: vec![(0, false), (7, false)], closed: false };
    assert_eq!(joined_path(&l, &missing), None);
}
