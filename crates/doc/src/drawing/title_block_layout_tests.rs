use proptest::prelude::*;
use solidcraft_geom::title_block::{compact_block, default_block, iso_7200_block};

use super::*;

/// The room an A3 sheet's border has for a block.
const ROOM: Vec2 = Vec2 { x: 400.0, y: 277.0 };
/// A screen point on paper with the 180 mm block 658 points wide, as the window shows it.
const POINT_MM: f64 = 180.0 / 658.0;

/// Whether `a` and `b` are the same rectangle.
fn at(a: Rect, b: Rect) -> bool {
    a.iter().zip(b).all(|(a, b)| same(*a, b))
}

fn rect(block: &TitleBlock, name: &str) -> Rect {
    named(block, name).unwrap().rect_mm
}

/// The part of the block no cell is on, in square millimetres.
fn empty_mm2(block: &TitleBlock) -> f64 {
    block.size_mm.x * block.size_mm.y - block.cells.iter().map(|cell| side(cell.rect_mm, X) * side(cell.rect_mm, Y)).sum::<f64>()
}

fn names(cells: &[Cell]) -> Vec<&str> {
    let mut names: Vec<&str> = cells.iter().map(|cell| cell.name.as_str()).collect();
    names.sort_unstable();
    names
}

fn line_at(block: &TitleBlock, x: f64, y: f64) -> Line {
    match grab(block, Vec2::new(x, y), POINT_MM) {
        Some(Grab::Line(line)) => line,
        other => panic!("a line is at {x}, {y}, not {other:?}"),
    }
}

/// A block of the smallest cells the rule takes, in the letters of the 160 x 45 mm proposal: three rows
/// of eight.
fn smallest() -> TitleBlock {
    let mut block = iso_7200_block();
    let mut cell = iso_7200_block().cells.remove(2);
    if let (Some(label), CellKind::Text(text)) = (&mut cell.label, &mut cell.kind) {
        (label.cap_mm, text.cap_mm) = (1.8, 2.5);
    }
    let high = least(&block, &cell, Y);
    let cells = (0..24).map(|n| {
        let (row, column) = (f64::from(n / 8), f64::from(n % 8));
        let x0 = -LEAST_WIDTH_MM * (8.0 - column);
        Cell { name: format!("cell_{n}"), rect_mm: [x0, high * row, x0 + LEAST_WIDTH_MM, high * (row + 1.0)], ..cell.clone() }
    });
    block.cells = cells.collect();
    block.size_mm = Vec2::new(LEAST_WIDTH_MM * 8.0, high * 3.0);
    block.validate().unwrap();
    block
}

#[test]
fn the_list_and_the_block_hold_each_ready_made_cell_once() {
    // The default block's cells first, then the five only the ISO 7200 block has.
    let (built_in, iso) = (default_block(), iso_7200_block());
    let list = ready_made();
    assert_eq!(list[..built_in.cells.len()], built_in.cells[..]);
    let own = ["department", "document_status", "identification_number", "revision"];
    assert_eq!(names(&to_add(&built_in)), own);
    assert_eq!(names(&to_add(&iso)), ["reference"]);
    let every: BTreeSet<&str> = list.iter().map(|cell| cell.name.as_str()).collect();
    assert_eq!(every.len(), list.len(), "each name once");
    assert_eq!(to_add(&compact_block()).len(), list.len() - compact_block().cells.len());
    let (less, gone) = remove(&iso, &Locks::new(), "department").unwrap();
    assert_eq!(gone, *named(&iso, "department").unwrap());
    let list = to_add(&less);
    assert_eq!(names(&list), ["department", "reference"]);
    let back = list.iter().find(|cell| cell.name == "department").unwrap();
    assert_eq!((&back.label, &back.kind), (&gone.label, &gone.kind));
}

/// A cell of one's own has a name no other has, the label it is given and the block's letters, and goes in as a
/// ready-made one does.
#[test]
fn an_own_cell_goes_in_with_its_label() {
    let mut block = default_block();
    for (n, label) in ["Customer", "Order number"].into_iter().enumerate() {
        let own = own_cell(&block, &BTreeSet::new(), label);
        assert_eq!(own.name, format!("cell_{}", n + 1));
        assert_eq!(own.label.as_ref().map(|label| (label.text.typed_text(), label.cap_mm)), Some((Some(label), 1.8)));
        block = put(&block, &Locks::new(), own, &Place::Row(block.size_mm.y), ROOM).unwrap().0;
    }
    assert_eq!(block.cells.len(), 18);
    block.validate().unwrap();
}

/// A cell is widened from the side that has the most to spare, never past what a neighbour needs, and one that is
/// locked or has no room beside it is named.
#[test]
fn cells_are_widened_from_a_neighbour_with_room() {
    let block = default_block();
    let width = |block: &TitleBlock, name: &str| side(rect(block, name), X);
    let needs = |needs: &[(&str, f64)]| needs.iter().map(|(name, mm)| ((*name).to_owned(), *mm)).collect::<BTreeMap<_, _>>();
    // The language stands between the date and the sheet: the date, 30 mm, has more to spare.
    let (wider, left) = widen(&block, &Locks::new(), &needs(&[("language", 24.2)]));
    assert_eq!((width(&wider, "language"), width(&wider, "date_of_issue"), width(&wider, "sheet")), (24.5, 25.5, 20.0));
    assert!(left.is_empty() && wider.size_mm == block.size_mm);
    // The date needs its 30 mm: the sheet gives, and the units, at the edge, take from the scale.
    let (wider, left) = widen(&block, &Locks::new(), &needs(&[("language", 24.0), ("date_of_issue", 30.0), ("units", 23.0)]));
    assert_eq!((width(&wider, "date_of_issue"), width(&wider, "sheet"), width(&wider, "units")), (30.0, 16.0, 23.0));
    assert!(left.is_empty(), "{left:?}");
    let locked: Locks = ["scale".to_owned()].into();
    let (same_block, left) = widen(&block, &locked, &needs(&[("units", 23.0)]));
    assert_eq!((same_block == block, left), (true, vec!["units".to_owned()]));
    let (_, left) = widen(&block, &Locks::new(), &needs(&[("title", 90.0), ("reference", 90.0)]));
    assert!(!left.is_empty(), "the row is 170 mm in all");
    assert_eq!(widen(&block, &Locks::new(), &BTreeMap::new()), (block.clone(), Vec::new()));
}

#[test]
fn a_cell_put_in_a_block_with_smaller_letters_gets_them() {
    let mut block = remove(&smallest(), &Locks::new(), "cell_23").unwrap().0;
    let list = to_add(&block);
    let title = list.iter().find(|cell| cell.name == "title").unwrap();
    let CellKind::Text(text) = &title.kind else { panic!("the title is text") };
    assert_eq!((title.label.as_ref().unwrap().cap_mm, text.cap_mm), (1.8, 2.5));
    // Smaller than most of the block's stay as small as they are.
    for cell in &mut block.cells {
        if let CellKind::Text(text) = &mut cell.kind {
            text.cap_mm = 10.0;
        }
    }
    let list = to_add(&block);
    let CellKind::Text(text) = &list[0].kind else { panic!("the title is text") };
    assert_eq!(text.cap_mm, 3.5);
}

/// The window's picture at 100% and 150% has the same points, 150% more pixels in each: from one pixel
/// off every line, and from the middle of every cell, at several sizes of the picture.
#[test]
fn the_middle_of_the_smallest_cell_moves_it_and_its_lines_resize_it() {
    for block in [smallest(), iso_7200_block(), compact_block()] {
        for points in [200.0, 330.0, 658.0, 1316.0] {
            let point_mm = block.size_mm.x / points;
            for cell in &block.cells {
                let [x0, y0, x1, y1] = cell.rect_mm;
                let (x, y) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                let shorter = side(cell.rect_mm, X).min(side(cell.rect_mm, Y));
                // All of its middle half, each way.
                for (dx, dy) in [(0.0, 0.0), (-0.24, 0.0), (0.24, 0.0), (0.0, -0.24), (0.0, 0.24)] {
                    let press = Vec2::new(x + dx * (x1 - x0), y + dy * (y1 - y0));
                    assert_eq!(grab(&block, press, point_mm), Some(Grab::Cell(cell.name.clone())), "{} at {points} points", cell.name);
                }
                for pixels_per_point in [1.0, 1.5] {
                    let pixel = (point_mm / pixels_per_point).min(shorter / 8.0);
                    for (press, upright, line, corner) in [
                        (Vec2::new(x0 + pixel, y), true, x0, false),
                        (Vec2::new(x1 - pixel, y), true, x1, same(x1, 0.0)),
                        (Vec2::new(x, y0 + pixel), false, y0, same(y0, 0.0)),
                        (Vec2::new(x, y1 - pixel), false, y1, false),
                    ] {
                        match grab(&block, press, point_mm) {
                            Some(Grab::Line(got)) => assert!(!corner && got.upright == upright && same(got.at, line), "{got:?} for {}", cell.name),
                            // The block's right and bottom edges stay in the sheet's corner.
                            got => assert!(corner && got == Some(Grab::Cell(cell.name.clone())), "{got:?} for {} {press:?}", cell.name),
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_line_moves_with_the_cells_beside_it_and_no_others() {
    let block = iso_7200_block();
    // Mass starts at -30, as Sheet under it and the projection symbol above it do.
    let line = line_at(&block, -30.2, 29.0);
    assert_eq!(line, Line { upright: true, at: -30.0, from: 24.0, to: 34.0 });
    let moved = move_line(&block, &Locks::new(), &line, -39.8, 0.0, ROOM);
    assert_eq!((moved.at, moved.in_line, &moved.stopped_by), (-40.0, false, &None));
    assert!(at(rect(&moved.block, "mass"), [-40.0, 24.0, 0.0, 34.0]) && at(rect(&moved.block, "finish"), [-100.0, 24.0, -40.0, 34.0]));
    for name in ["sheet", "date_of_issue", "projection", "general_tolerances"] {
        assert_eq!(rect(&moved.block, name), rect(&block, name));
    }
    // One across the paper goes on along the whole row.
    let line = line_at(&block, -90.0, 33.8);
    assert_eq!(line, Line { upright: false, at: 34.0, from: -180.0, to: 0.0 });
    let moved = move_line(&block, &Locks::new(), &line, 36.0, 0.0, ROOM);
    assert_eq!(moved.stopped_by, None);
    assert_eq!((rect(&moved.block, "material")[3], rect(&moved.block, "projection")[1]), (36.0, 36.0));
    assert!(same(empty_mm2(&moved.block), 0.0));
}

#[test]
fn a_line_stops_at_the_least_its_cells_may_be_however_far_it_is_dragged() {
    let block = iso_7200_block();
    let line = line_at(&block, -30.2, 29.0);
    for (to, by) in [(-1000.0, "finish"), (1000.0, "mass")] {
        let moved = move_line(&block, &Locks::new(), &line, to, 0.0, ROOM);
        assert_eq!(moved.stopped_by.as_deref(), Some(by));
        assert!(same(side(rect(&moved.block, by), X), LEAST_WIDTH_MM));
        moved.block.validate().unwrap();
    }
    // Upwards the symbol's cell stops it, with room for the smallest symbol; the rule refuses a step more.
    let line = line_at(&block, -90.0, 33.8);
    let moved = move_line(&block, &Locks::new(), &line, 1000.0, 0.0, ROOM);
    assert!(moved.stopped_by.is_some() && moved.at > 34.0 && moved.at < 49.0, "{moved:?}");
    assert_eq!(move_line(&moved.block, &Locks::new(), &Line { at: moved.at, ..line }, 1000.0, 0.0, ROOM).at, moved.at);
}

#[test]
fn a_dragged_line_catches_on_another_and_says_so() {
    let block = iso_7200_block();
    // Title and the number meet at -68; Created by and Approved by at -121 above them.
    let line = line_at(&block, -68.2, 7.0);
    let caught = move_line(&block, &Locks::new(), &line, -120.6, 0.7, ROOM);
    assert_eq!((caught.at, caught.in_line), (-121.0, true));
    let free = move_line(&block, &Locks::new(), &line, -119.8, 0.7, ROOM);
    assert_eq!((free.at, free.in_line), (-120.0, false));
    let same_step = move_line(&block, &Locks::new(), &line, -120.6, 0.0, ROOM);
    assert_eq!((same_step.at, same_step.in_line), (-120.5, false));
}

#[test]
fn the_left_and_top_edges_size_the_block_up_to_its_room() {
    let block = iso_7200_block();
    let left = line_at(&block, -180.3, 7.0);
    assert_eq!((left.upright, left.from, left.to), (true, 0.0, 61.0));
    let moved = move_line(&block, &Locks::new(), &left, -200.0, 0.0, ROOM);
    assert_eq!((moved.block.size_mm.x, rect(&moved.block, "scale")[0], rect(&moved.block, "title")[0]), (200.0, -200.0, -200.0));
    assert_eq!(move_line(&block, &Locks::new(), &left, -1000.0, 0.0, ROOM).block.size_mm.x, 400.0);
    let top = line_at(&block, -90.0, 61.2);
    assert_eq!(move_line(&block, &Locks::new(), &top, 1000.0, 0.0, Vec2::new(400.0, 70.0)).block.size_mm.y, 70.0);
    // The edges in the sheet's corner stay.
    assert_eq!(grab(&block, Vec2::new(0.3, 7.0), POINT_MM), None);
    assert_eq!(grab(&block, Vec2::new(-90.0, -0.3), POINT_MM), None);
}

#[test]
fn a_typed_width_and_height_move_the_cells_own_lines() {
    let block = iso_7200_block();
    let wide = set_side(&block, &Locks::new(), "title", true, 120.0, ROOM).unwrap().block;
    assert_eq!((rect(&wide, "title")[2], rect(&wide, "identification_number")[0]), (-60.0, -60.0));
    let number = set_side(&block, &Locks::new(), "identification_number", true, 50.0, ROOM).unwrap().block;
    assert_eq!(rect(&number, "identification_number")[0], -50.0);
    let high = set_side(&block, &Locks::new(), "scale", false, 20.0, ROOM).unwrap().block;
    assert_eq!(high.size_mm.y, 69.0);
    assert_eq!(set_side(&block, &Locks::new(), "nothing", true, 5.0, ROOM), None);
}

#[test]
fn a_drop_has_five_targets_on_a_cell_and_one_between_rows() {
    let block = iso_7200_block();
    // Material: 80 mm wide, 24 to 34 up.
    let on = |x, y| target(&block, Vec2::new(x, y), POINT_MM);
    let name = || "material".to_owned();
    assert_eq!(on(-179.0, 29.0), Some(Place::Left(name())));
    assert_eq!(on(-101.0, 29.0), Some(Place::Right(name())));
    assert_eq!(on(-140.0, 31.5), Some(Place::Above(name())));
    assert_eq!(on(-140.0, 26.5), Some(Place::Below(name())));
    assert_eq!(on(-140.0, 29.0), Some(Place::On(name())));
    assert_eq!(on(-140.0, 33.5), Some(Place::Row(34.0)));
    assert_eq!(on(-140.0, 24.5), Some(Place::Row(24.0)));
    assert_eq!((on(-140.0, 62.0), on(-140.0, -1.0)), (Some(Place::Row(61.0)), Some(Place::Row(0.0))));
    assert_eq!((on(-140.0, 80.0), on(-190.0, 29.0), on(1.0, 29.0)), (None, None, None));
}

#[test]
fn a_cell_from_the_list_goes_beside_another_which_gives_the_room() {
    let (block, department) = remove(&iso_7200_block(), &Locks::new(), "department").unwrap();
    // Units took its place: nothing is left empty.
    assert!(at(rect(&block, "units"), [-48.0, 49.0, 0.0, 61.0]));
    let (right, out) = put(&block, &Locks::new(), department.clone(), &Place::Right("approved_by".into()), ROOM).unwrap();
    assert_eq!(out, None);
    assert!(at(rect(&right, "approved_by"), [-121.0, 14.0, -84.0, 24.0]) && at(rect(&right, "department"), [-84.0, 14.0, -62.0, 24.0]));
    let (left, _) = put(&block, &Locks::new(), department.clone(), &Place::Left("approved_by".into()), ROOM).unwrap();
    assert!(at(rect(&left, "department"), [-121.0, 14.0, -99.0, 24.0]) && at(rect(&left, "approved_by"), [-99.0, 14.0, -62.0, 24.0]));
    // Never more than half of its neighbour.
    let (half, _) = put(&block, &Locks::new(), department, &Place::Right("sheet".into()), ROOM).unwrap();
    assert!(at(rect(&half, "sheet"), [-30.0, 14.0, -15.0, 24.0]) && at(rect(&half, "department"), [-15.0, 14.0, 0.0, 24.0]));
}

#[test]
fn a_row_with_no_room_beside_one_cell_gives_it_together_or_refuses() {
    let block = smallest();
    let new = iso_7200_block().cells.remove(18);
    // Every cell is as narrow as it gets.
    assert_eq!(put(&block, &Locks::new(), dressed(&block, new.clone()), &Place::Right("cell_3".into()), ROOM).unwrap_err(), Refused::NoRoom);
    // The first cell of the row gives what its neighbour can't.
    let line = line_at(&block, -40.1, 3.0);
    let wider = move_line(&block, &Locks::new(), &line, -50.0, 0.0, ROOM).block;
    let (with, _) = put(&wider, &Locks::new(), dressed(&wider, new), &Place::Right("cell_3".into()), ROOM).unwrap();
    assert!(same(empty_mm2(&with), 0.0));
    assert!(rect(&with, "cell_3")[2] == rect(&with, "department")[0] && same(side(rect(&with, "cell_0"), X), 10.0));
}

#[test]
fn a_cell_above_or_below_another_makes_the_row_as_high_as_both() {
    let (block, department) = remove(&iso_7200_block(), &Locks::new(), "department").unwrap();
    for (place, first, second) in [(Place::Above("mass".into()), "mass", "department"), (Place::Below("mass".into()), "department", "mass")] {
        let (with, _) = put(&block, &Locks::new(), department.clone(), &place, ROOM).unwrap();
        let (lower, upper) = (rect(&with, first), rect(&with, second));
        assert!((lower[1], lower[3]) == (24.0, upper[1]) && (lower[0], lower[2]) == (-30.0, 0.0));
        // Material, beside them, is as high as both, and the block is higher by as much.
        assert!(same(rect(&with, "material")[3], upper[3]) && same(with.size_mm.y - 61.0, upper[3] - 34.0));
        assert!(same(empty_mm2(&with), 0.0));
        // No room for a higher block.
        assert_eq!(put(&block, &Locks::new(), department.clone(), &place, Vec2::new(400.0, 61.0)).unwrap_err(), Refused::NoRoom);
    }
}

#[test]
fn a_cell_from_the_list_on_another_puts_it_out_and_a_new_row_goes_all_the_way() {
    let (block, department) = remove(&iso_7200_block(), &Locks::new(), "department").unwrap();
    let (with, out) = put(&block, &Locks::new(), department.clone(), &Place::On("finish".into()), ROOM).unwrap();
    assert_eq!(out.as_ref().map(|cell| cell.name.as_str()), Some("finish"));
    assert!(at(rect(&with, "department"), rect(&block, "finish")) && named(&with, "finish").is_none());
    for y in [0.0, 24.0, 61.0] {
        let (with, _) = put(&block, &Locks::new(), department.clone(), &Place::Row(y), ROOM).unwrap();
        let row = rect(&with, "department");
        assert!((row[0], row[1], row[2]) == (-180.0, y, 0.0) && same(with.size_mm.y, 61.0 + side(row, Y)) && same(empty_mm2(&with), 0.0));
    }
    // A cell that doesn't fit the place is refused by the block's own rule.
    let (block, projection) = remove(&iso_7200_block(), &Locks::new(), "projection").unwrap();
    assert!(matches!(put(&block, &Locks::new(), projection, &Place::On("revision".into()), ROOM), Err(Refused::Check(_))));
}

#[test]
fn two_cells_swap_and_one_moves_along_its_row_as_wide_as_it_is() {
    let block = iso_7200_block();
    let swapped = move_cell(&block, &Locks::new(), "title", &Place::On("material".into()), ROOM);
    // The title's letters are too high for Material's row.
    assert!(matches!(swapped, Err(Refused::Check(_))), "{swapped:?}");
    let swapped = move_cell(&block, &Locks::new(), "mass", &Place::On("created_by".into()), ROOM).unwrap();
    assert_eq!((rect(&swapped, "mass"), rect(&swapped, "created_by")), (rect(&block, "created_by"), rect(&block, "mass")));
    let along = move_cell(&block, &Locks::new(), "department", &Place::Left("document_type".into()), ROOM).unwrap();
    assert!(at(rect(&along, "department"), [-158.0, 49.0, -136.0, 61.0]) && at(rect(&along, "document_type"), [-136.0, 49.0, -94.0, 61.0]));
    assert!(at(rect(&along, "units"), [-26.0, 49.0, 0.0, 61.0]));
    assert_eq!(names(&along.cells), names(&block.cells));
    assert_eq!(move_cell(&block, &Locks::new(), "mass", &Place::Left("mass".into()), ROOM), Ok(block.clone()));
    // To another row: its neighbour there gives, its old one takes, and it keeps its name and its turn.
    let across = move_cell(&block, &Locks::new(), "mass", &Place::Right("title".into()), ROOM).unwrap();
    assert!(at(rect(&across, "mass"), [-98.0, 0.0, -68.0, 14.0]) && at(rect(&across, "finish"), [-100.0, 24.0, 0.0, 34.0]));
    assert_eq!(across.cells.iter().position(|cell| cell.name == "mass"), block.cells.iter().position(|cell| cell.name == "mass"));
}

#[test]
fn a_block_as_full_as_it_may_be_still_moves_its_cells() {
    let mut block = iso_7200_block();
    while block.cells.len() < title_block::MAX_CELLS {
        let new = Cell { name: free_name(|name| named(&block, name).is_some()), ..iso_7200_block().cells.remove(18) };
        block = put(&block, &Locks::new(), new, &Place::Row(block.size_mm.y), Vec2::new(400.0, 1000.0)).unwrap().0;
    }
    let one_more = Cell { name: free_name(|name| named(&block, name).is_some()), ..iso_7200_block().cells.remove(18) };
    assert!(matches!(put(&block, &Locks::new(), one_more, &Place::Right("title".into()), ROOM), Err(Refused::Check(_))));
    let moved = move_cell(&block, &Locks::new(), "mass", &Place::Right("title".into()), Vec2::new(400.0, 1000.0)).unwrap();
    assert_eq!(names(&moved.cells), names(&block.cells));
}

#[test]
fn a_cell_taken_out_leaves_its_room_to_a_neighbour_or_its_row_goes() {
    let block = iso_7200_block();
    assert_eq!(rect(&remove(&block, &Locks::new(), "finish").unwrap().0, "material")[2], -30.0);
    assert_eq!(rect(&remove(&block, &Locks::new(), "material").unwrap().0, "finish")[0], -180.0);
    let (one, _) = remove(&block, &Locks::new(), "identification_number").unwrap();
    let (less, _) = remove(&one, &Locks::new(), "title").unwrap();
    assert_eq!((less.size_mm.y, rect(&less, "created_by")[1]), (47.0, 0.0));
    assert!(remove(&block, &Locks::new(), "nothing") == Err(Refused::NoCell));
    // The last cell leaves the block as it is, empty.
    let mut last = block;
    while let Some(name) = last.cells.first().map(|cell| cell.name.clone()) {
        last = remove(&last, &Locks::new(), &name).unwrap().0;
        last.validate().unwrap();
    }
    let whole = [-180.0, 0.0, 0.0, last.size_mm.y];
    assert_eq!(target(&last, Vec2::new(-20.0, 5.0), POINT_MM), Some(Place::Empty(whole)));
    let title = iso_7200_block().cells.remove(0);
    // Its letters need a higher block than the last cell left.
    let with = put(&last, &Locks::new(), title, &Place::Empty(whole), ROOM).unwrap().0;
    assert!(last.size_mm.y == 12.0 && with.size_mm.y > 12.0 && same(empty_mm2(&with), 0.0));
}

#[test]
fn a_cell_covers_the_row_above_it_and_gives_it_back() {
    let block = iso_7200_block();
    assert_eq!(covers(&block, "title"), None);
    let covered = cover(&block, &Locks::new(), "title", true).unwrap();
    assert!(at(rect(&covered, "title"), [-180.0, 0.0, -68.0, 24.0]));
    // The four above it are beside it now, in the order they were in.
    assert_eq!(rect(&covered, "created_by")[0], -68.0);
    assert_eq!(rect(&covered, "sheet")[2], 0.0);
    assert!(same(empty_mm2(&covered), 0.0));
    assert_eq!(covers(&covered, "title"), Some(14.0));
    let back = uncover(&covered, &Locks::new(), "title").unwrap();
    assert!(at(rect(&back, "title"), rect(&block, "title")) && rect(&back, "created_by")[0] == -180.0);
    assert!(same(empty_mm2(&back), 0.0));
    // Below, and none past the block's edge.
    assert!(at(rect(&cover(&block, &Locks::new(), "mass", false).unwrap(), "mass"), [-30.0, 14.0, 0.0, 34.0]));
    assert_eq!(cover(&block, &Locks::new(), "title", false), Err(Refused::NoRoom));
    assert_eq!(uncover(&block, &Locks::new(), "title"), Err(Refused::NoCell));
}

#[test]
fn a_row_changes_places_with_the_next_and_rows_a_cell_covers_move_together() {
    let block = iso_7200_block();
    let up = move_row(&block, &Locks::new(), "title", true).unwrap();
    assert_eq!((rect(&up, "title")[1], rect(&up, "title")[3], rect(&up, "sheet")[1], rect(&up, "sheet")[3]), (10.0, 24.0, 0.0, 10.0));
    assert_eq!(move_row(&up, &Locks::new(), "title", false), Some(block.clone()));
    assert_eq!((move_row(&block, &Locks::new(), "title", false), move_row(&block, &Locks::new(), "scale", true)), (None, None));
    let covered = cover(&block, &Locks::new(), "title", true).unwrap();
    let up = move_row(&covered, &Locks::new(), "title", true).unwrap();
    assert_eq!((rect(&up, "title")[1], rect(&up, "sheet")[3], rect(&up, "material")[1]), (10.0, 34.0, 0.0));
}

#[test]
fn a_row_that_comes_to_lie_on_the_thicker_outline_gets_as_high_as_it_needs() {
    let block = iso_7200_block();
    // A row above the 12 mm one, so that this is inside: there the title's letters just fit it.
    let own = Cell { name: free_name(|name| named(&block, name).is_some()), ..iso_7200_block().cells.remove(18) };
    let (tight, _) = put(&block, &Locks::new(), own, &Place::Row(61.0), ROOM).unwrap();
    let tight = move_cell(&tight, &Locks::new(), "title", &Place::On("scale".into()), ROOM).unwrap();
    let high = side(rect(&tight, "title"), Y);
    let (on_top, _) = remove(&tight, &Locks::new(), "cell_1").unwrap();
    on_top.validate().unwrap();
    assert!(rect(&on_top, "title")[3] == on_top.size_mm.y && same(side(rect(&on_top, "title"), Y), high + STEP_MM));
}

#[test]
fn an_empty_place_of_a_template_is_found_and_filled_and_stops_a_line() {
    let mut block = iso_7200_block();
    block.cells.retain(|cell| cell.name != "finish");
    let hole = target(&block, Vec2::new(-60.0, 29.0), POINT_MM).unwrap();
    assert_eq!(hole, Place::Empty([-100.0, 24.0, -30.0, 34.0]));
    // Material's right line goes over it as far as Mass.
    let moved = move_line(&block, &Locks::new(), &line_at(&block, -100.2, 29.0), 0.0, 0.0, ROOM);
    assert_eq!((moved.at, moved.stopped_by.as_deref()), (-30.0, Some("mass")));
    let (with, _) = put(&block, &Locks::new(), iso_7200_block().cells.remove(7), &hole, ROOM).unwrap();
    assert!(same(empty_mm2(&with), 0.0));
}

/// The arrows go to the cell that shares the most of a side, over an empty place too, and nowhere off the block.
#[test]
fn a_cells_neighbours_are_the_ones_beside_most_of_it() {
    let mut block = iso_7200_block();
    let next = |block: &TitleBlock, name: &str, across, forward| neighbour(block, name, across, forward).map(|cell| cell.name.clone());
    assert_eq!(next(&block, "finish", true, false).as_deref(), Some("material"));
    assert_eq!(next(&block, "finish", true, true).as_deref(), Some("mass"));
    // Finish is over Approved by for 38 mm and Date of issue for 32.
    assert_eq!(next(&block, "finish", false, false).as_deref(), Some("approved_by"));
    assert_eq!((next(&block, "title", true, false), next(&block, "title", false, false)), (None, None));
    block.cells.retain(|cell| cell.name != "finish");
    assert_eq!(next(&block, "material", true, true).as_deref(), Some("mass"));
}

/// The cells `names` locked.
fn locks(names: &[&str]) -> Locks {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn size(block: &TitleBlock, name: &str) -> [f64; 2] {
    let rect = rect(block, name);
    [side(rect, X), side(rect, Y)]
}

/// No line of a locked cell moves, whichever side it is taken from, nor does a typed size: the cell says so.
/// A row's line is every cell's on it, so one locked cell holds its row's height. A line elsewhere moves.
#[test]
fn a_locked_cells_lines_stay_and_the_others_move() {
    let block = iso_7200_block();
    let locked = locks(&["finish"]);
    for (x, y) in [(-100.0, 29.0), (-30.0, 29.0), (-65.0, 34.0), (-65.0, 24.0), (-150.0, 34.0)] {
        let line = line_at(&block, x, y);
        let moved = move_line(&block, &locked, &line, line.at + 5.0, 0.0, ROOM);
        assert_eq!((moved.block == block, moved.at, moved.stopped_by.as_deref()), (true, line.at, Some("finish")), "{line:?}");
    }
    let typed = set_side(&block, &locked, "finish", true, 40.0, ROOM).unwrap();
    assert_eq!((typed.block == block, typed.stopped_by.as_deref()), (true, Some("finish")));
    let elsewhere = line_at(&block, -121.0, 19.0);
    assert_eq!(move_line(&block, &locked, &elsewhere, -115.0, 0.0, ROOM).at, -115.0);
}

/// A locked cell slides along its row while the others give or take the room, and never gives any itself.
#[test]
fn a_row_changes_round_a_locked_cell() {
    let block = iso_7200_block();
    let locked = locks(&["finish"]);
    let was = size(&block, "finish");
    // Taken out on its left: it slides, and Mass, the only one free, gets the rest.
    let (less, _) = remove(&block, &locked, "material").unwrap();
    assert_eq!((size(&less, "finish"), rect(&less, "finish")[0]), (was, -180.0));
    assert!(same(empty_mm2(&less), 0.0) && size(&less, "mass")[0] > size(&block, "mass")[0]);
    // Put in beside it: the rest of the row gives.
    let mut own = iso_7200_block().cells.remove(2);
    own.name = "own".into();
    own.rect_mm = [-30.0, 0.0, 0.0, 10.0];
    let (with, _) = put(&block, &locked, own.clone(), &Place::Right("finish".into()), ROOM).unwrap();
    assert_eq!(size(&with, "finish"), was);
    assert!(size(&with, "material")[0] < size(&block, "material")[0]);
    // With no cell of the row free there is no room for one. A place left goes to the cell above it, and
    // stays empty when that and the one below are locked too.
    let row = locks(&["material", "finish", "mass"]);
    assert_eq!(put(&block, &row, own.clone(), &Place::Right("finish".into()), ROOM), Err(Refused::NoRoom));
    let around = ["material", "finish", "projection", "sheet"];
    for (count, empty) in [(2, 0.0), (4, 30.0 * 10.0)] {
        let (less, _) = remove(&block, &locks(&around[..count]), "mass").unwrap();
        assert!(same(empty_mm2(&less), empty), "{count} locked");
    }
    // One put above it makes the rest of the row higher. It isn't put out, nor made higher by its neighbour.
    let (over, _) = put(&block, &locked, own.clone(), &Place::Above("finish".into()), ROOM).unwrap();
    assert!(size(&over, "finish") == was && size(&over, "material")[1] > size(&block, "material")[1]);
    for place in [Place::On("finish".into()), Place::Below("material".into())] {
        assert_eq!(put(&block, &locked, own.clone(), &place, ROOM), Err(Refused::Locked("finish".into())), "{place:?}");
    }
}

/// A locked cell moves along its row and swaps with one of its size, and goes nowhere that would change it.
/// It doesn't cover another row, and a row of locked cells still changes places with the next.
#[test]
fn a_locked_cell_goes_only_where_it_keeps_its_size() {
    let block = iso_7200_block();
    let locked = locks(&["finish"]);
    let was = size(&block, "finish");
    let along = move_cell(&block, &locked, "finish", &Place::Left("material".into()), ROOM).unwrap();
    assert_eq!((size(&along, "finish"), rect(&along, "finish")[0]), (was, -180.0));
    for place in [Place::On("mass".into()), Place::Row(24.0), Place::Above("created_by".into())] {
        assert_eq!(move_cell(&block, &locked, "finish", &place, ROOM), Err(Refused::Locked("finish".into())), "{place:?}");
    }
    assert_eq!(cover(&block, &locked, "finish", true), Err(Refused::Locked("finish".into())));
    let both = locks(&["created_by", "approved_by"]);
    let swapped = move_cell(&block, &both, "created_by", &Place::On("approved_by".into()), ROOM).unwrap();
    assert_eq!(size(&swapped, "created_by"), size(&block, "created_by"));
    let higher = move_row(&block, &locked, "finish", false).unwrap();
    assert_eq!((size(&higher, "finish"), rect(&higher, "finish")[1]), (was, 14.0));
}

/// One of the tab's own steps, by numbers.
#[derive(Clone, Copy, Debug)]
struct Step {
    kind: u8,
    cell: usize,
    x: f64,
    y: f64,
    by: f64,
}

fn step() -> impl Strategy<Value = Step> {
    (0_u8..11, 0_usize..64, 0.0..1.0, -0.05..1.05, -60.0..60.0).prop_map(|(kind, cell, x, y, by)| Step { kind, cell, x, y, by })
}

/// Each cell's rectangle, to read a failure by.
fn map(block: &TitleBlock) -> String {
    block.cells.iter().map(|cell| format!("{} {:?}; ", cell.name, cell.rect_mm)).collect()
}

/// Whether an empty place of `block` has on each of its sides a cell that goes past it: no neighbour can
/// take it and stay a rectangle.
fn has_a_place_no_side_fits(block: &TitleBlock) -> bool {
    let middles = |axis: usize| {
        let mut at: Vec<f64> = block.cells.iter().flat_map(|cell| [cell.rect_mm[axis], cell.rect_mm[axis + 2]]).collect();
        at.sort_by(f64::total_cmp);
        at.windows(2).filter(|pair| pair[1] - pair[0] > 1e-3).map(|pair| (pair[0] + pair[1]) / 2.0).collect::<Vec<_>>()
    };
    let free = middles(X).into_iter().flat_map(|x| middles(Y).into_iter().map(move |y| Vec2::new(x, y))).find(|at| cell_at(block, *at).is_none());
    let hole = empty_place(block, free.unwrap());
    [(X, X + 2, X), (X, X, X + 2), (Y, Y + 2, Y), (Y, Y, Y + 2)].into_iter().all(|(axis, theirs, ours)| {
        let other = 1 - axis;
        let past = |r: Rect| r[other] < hole[other] - SAME_MM || r[other + 2] > hole[other + 2] + SAME_MM;
        block.cells.iter().any(|cell| facing(cell.rect_mm, hole, axis) && same(cell.rect_mm[theirs], hole[ours]) && past(cell.rect_mm))
    })
}

/// `block` after `step`, as the window does it: none when there is nothing to do or it is refused.
fn stepped(block: &TitleBlock, locked: &mut Locks, list: &mut Vec<Cell>, step: Step) -> Option<TitleBlock> {
    let point_mm = block.size_mm.x / 658.0;
    let at = Vec2::new(-block.size_mm.x * step.x, block.size_mm.y * step.y);
    let name = &block.cells.get(step.cell % block.cells.len().max(1))?.name;
    match step.kind {
        0 | 1 => {
            let [x0, y0, x1, y1] = named(block, name)?.rect_mm;
            let press = if step.kind == 0 { Vec2::new(x1, (y0 + y1) / 2.0) } else { Vec2::new((x0 + x1) / 2.0, y1) };
            let Some(Grab::Line(line)) = grab(block, press, point_mm) else { return None };
            Some(move_line(block, locked, &line, line.at + step.by, CATCH_POINTS * point_mm, ROOM).block)
        }
        2 | 3 => move_cell(block, locked, name, &target(block, at, point_mm)?, ROOM).ok(),
        4 if block.cells.len() > 1 => {
            let (less, gone) = remove(block, locked, name).ok()?;
            list.push(gone);
            Some(less)
        }
        5 if !list.is_empty() => {
            let cell = list.remove(step.cell % list.len());
            match target(block, at, point_mm).map(|place| put(block, locked, cell.clone(), &place, ROOM)) {
                Some(Ok((with, out))) => {
                    list.extend(out);
                    Some(with)
                }
                _ => {
                    list.push(cell);
                    None
                }
            }
        }
        6 => move_row(block, locked, name, step.by > 0.0),
        7 => cover(block, locked, name, step.by > 0.0).ok(),
        8 => uncover(block, locked, name).ok(),
        9 => {
            if !locked.remove(name) {
                locked.insert(name.clone());
            }
            None
        }
        _ => None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    /// However the built-in block is rearranged, its rule takes it, no cell is lost, a locked one keeps its
    /// size, and with none locked a place is left empty only where no neighbour fits it.
    #[test]
    fn any_steps_leave_a_whole_block_with_every_cell(steps in proptest::collection::vec(step(), 1..40)) {
        let (mut block, mut locked, mut list) = (iso_7200_block(), Locks::new(), Vec::new());
        let every = names(&block.cells).into_iter().map(str::to_owned).collect::<Vec<_>>();
        for step in steps {
            if let Some(next) = stepped(&block, &mut locked, &mut list, step) {
                let failed = || format!("{step:?} on {} gave {}", map(&block), map(&next));
                prop_assert!(next.validate().is_ok(), "{}: {:?}", failed(), next.validate());
                let newly_empty = empty_mm2(&next) > 1e-3 && empty_mm2(&block) < 1e-3;
                prop_assert!(!newly_empty || !locked.is_empty() || has_a_place_no_side_fits(&next), "{}", failed());
                for name in locked.iter().filter(|name| named(&block, name).is_some() && named(&next, name).is_some()) {
                    let (was, is) = (size(&block, name), size(&next, name));
                    prop_assert!(was.into_iter().zip(is).all(|(was, is)| same(was, is)), "{name} is locked: {}", failed());
                }
                prop_assert!(next.size_mm.y <= ROOM.y && next.size_mm.x <= ROOM.x);
                block = next;
            }
            let all: Vec<Cell> = block.cells.iter().chain(&list).cloned().collect();
            prop_assert_eq!(&names(&all), &every, "{:?}", step);
        }
    }
}

/// A cell of one's own gets a name nothing in the drawing has: another sheet's text of the same name would print in it.
#[test]
fn an_own_cells_name_is_free_in_the_whole_drawing() {
    let block = default_block();
    let used: BTreeSet<String> = ["cell_1", "cell_2", "cell_4"].map(String::from).into();
    assert_eq!(own_cell(&block, &used, "Customer").name, "cell_3");
    let with = TitleBlock { cells: vec![Cell { name: "cell_1".into(), ..block.cells[0].clone() }], ..block };
    assert_eq!(own_cell(&with, &BTreeSet::new(), "Customer").name, "cell_2");
}

/// Rows at heights that aren't whole steps: a row taken out leaves the one above exactly on the one below, a block
/// its own rule takes.
#[test]
fn a_row_of_odd_height_taken_out_leaves_a_block_that_stands() {
    let cell = |name: &str, low: f64, high: f64| {
        let mut cell = default_block().cells.remove(0);
        (cell.name, cell.label, cell.rect_mm) = (name.into(), None, [-60.0, low, 0.0, high]);
        if let CellKind::Text(text) = &mut cell.kind {
            text.cap_mm = 1.8;
        }
        cell
    };
    for [a, b, c] in [[4.7, 12.8, 18.8], [5.3, 11.9, 20.1], [7.1, 14.3, 21.7]] {
        let cells = vec![cell("low", 0.0, a), cell("middle", a, b), cell("high", b, c)];
        let block = TitleBlock { size_mm: Vec2::new(60.0, c), cells, ..default_block() };
        block.validate().unwrap();
        let (to, gone) = remove(&block, &Locks::new(), "middle").unwrap();
        assert_eq!(gone.name, "middle");
        to.validate().unwrap();
        assert_eq!(named(&to, "low").unwrap().rect_mm[3], named(&to, "high").unwrap().rect_mm[1]);
    }
}
