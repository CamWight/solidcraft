use egui::Pos2;
use serde_json::json;

use super::*;
use crate::scenario::{Harness, rect_of};

/// More than two rows of 1.8 mm letters in the built-in block's 50 mm Finish cell.
const LONG: &str = "Powder coat, RAL 9016, gloss, both sides, 60 to 80 µm, after drilling, mask both bearing seats, see order 4711";

fn wait(h: &mut Harness) {
    let began = std::time::Instant::now();
    loop {
        h.frames(1);
        if h.app.file_load.idle() {
            break;
        }
        assert!(began.elapsed().as_secs() < 30, "the export did not finish");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// A box's drawing, open, with `finish` typed in its Finish cell.
fn drawn(finish: &str) -> Harness {
    let mut h = Harness::new();
    h.app.home.open = false;
    h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
    super::super::enter(&mut h.app, true).unwrap();
    h.app.run("drawing.create", json!({})).unwrap();
    type_finish(&mut h, finish);
    h
}

fn type_finish(h: &mut Harness, finish: &str) {
    h.app.run("drawing.sheet.set", json!({"sheet": "Sheet 1", "title_block_overrides": {"finish": finish}})).unwrap();
    h.frames(12);
}

fn red(cell: &str) -> bool {
    rect_of(&format!("sheet:title_block:too_long:{cell}")).is_some()
}

fn exported(h: &mut Harness) -> serde_json::Value {
    h.app.run("drawing.export", json!({"sheet": "Sheet 1"})).unwrap()
}

/// The sign stands at the end of the label's row, clear of the letters: beside a padlock there, higher where the
/// value comes close under it, on the cell's upper line when the label fills the row, at the other end in a language
/// that reads from the right; and nowhere in a cell shown too low.
#[test]
fn the_sign_covers_no_letters() {
    let cell = Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 40.0));
    let free = sign_in(cell, &[], None, false).unwrap();
    assert!(cell.contains_rect(free) && free.right() == cell.right() - INSET && free.top() == cell.top() + INSET);
    let mirrored = sign_in(cell, &[], None, true).unwrap();
    assert_eq!((mirrored.left(), mirrored.top()), (cell.left() + INSET, free.top()));
    let lock = Rect::from_min_size(pos2(282.0, 104.0), vec2(14.0, 14.0));
    let beside = sign_in(cell, &[], Some(lock), false).unwrap();
    assert!(beside.right() < lock.left() && !beside.intersects(lock));
    let label = Rect::from_min_size(pos2(104.0, 104.0), vec2(192.0, 12.0));
    let above = sign_in(cell, &[label], None, false).unwrap();
    assert!(!above.intersects(label) && above.top() < cell.top() && above.bottom() >= cell.top(), "{above:?}");
    let value = Rect::from_min_size(pos2(104.0, 113.0), vec2(192.0, 20.0));
    let close = sign_in(cell, &[value], None, false).unwrap();
    assert!(!close.intersects(value) && close.top() > cell.top() && close.top() < free.top(), "in the row still: {close:?}");
    let over = Rect::from_min_size(pos2(104.0, 90.0), vec2(192.0, 30.0));
    assert_eq!(sign_in(cell, &[over], None, false), None);
    assert_eq!(sign_in(Rect::from_min_size(Pos2::ZERO, vec2(200.0, LEAST_HEIGHT - 1.0)), &[], None, false), None);
}

/// The sign is painted, on a cell and over the block's corner: a painter that doesn't know a name draws nothing.
#[test]
fn the_sign_is_painted() {
    let ctx = crate::fonts::test_context();
    let cell = Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 40.0));
    let painted = |paint: &dyn Fn(&egui::Painter)| {
        let output = ctx.run_ui(egui::RawInput::default(), |ui| paint(ui.painter()));
        let count = output.shapes.iter().filter(|shape| !matches!(shape.shape, egui::Shape::Noop)).count();
        output.drop_without_applying_deltas();
        count
    };
    let without = painted(&|painter| paint_cell(painter, cell, None));
    let with = painted(&|painter| paint_cell(painter, cell, sign_in(cell, &[], None, false)));
    assert!(with > without, "{with} shapes with the sign, {without} without");
    assert!(painted(&|painter| paint_corner(painter, cell, false)) > 0, "the corner's");
}

/// A cell is red on the sheet exactly while the drawing says its text is too long, an undo included, and what is
/// exported is the same with the window open on it or closed.
#[test]
fn a_cell_is_red_while_its_text_is_too_long_and_no_export_has_it() {
    let mut h = drawn("Anodized, black");
    assert!(!red("finish") && exported(&mut h).get("too_long").is_none());
    let sheet = h.app.session.drawing("drawing.inspect").unwrap().sheets[0].id;
    let mut seen = [false; 2];
    for letters in (10..=LONG.len()).step_by(9) {
        let text: String = LONG.chars().take(letters).collect();
        type_finish(&mut h, &text);
        let long = exported(&mut h)["too_long"].as_array().is_some_and(|cells| cells.iter().any(|long| long["cell"] == "finish"));
        assert_eq!(red("finish"), long, "{letters} letters");
        seen[usize::from(long)] = true;
    }
    assert_eq!(seen, [true, true], "short enough and too long were both tried");
    type_finish(&mut h, LONG);
    assert!(red("finish") && !red("material"));
    let closed = exported(&mut h)["svg"].clone();
    assert!(title_block::open(&mut h.app, sheet, Some("finish")));
    h.frames(6);
    assert!(rect_of("drawing:title_block:too_long:finish").is_some(), "red in the window too");
    assert_eq!(exported(&mut h)["svg"], closed);
    h.app.drawing_workspace.title_block = None;
    type_finish(&mut h, "Anodized");
    assert!(!red("finish"));
    h.app.run("edit.undo", json!({})).unwrap();
    h.frames(12);
    assert!(red("finish"), "an undo brings it back");
}

/// The Text tab says what is too long right under the picture, over the text tools: in view in a low window without
/// scrolling. What a click does is said over the picture, and stays there.
#[test]
fn the_window_says_what_is_too_long_under_its_picture() {
    let mut h = drawn(LONG);
    let sheet = h.app.session.drawing("drawing.inspect").unwrap().sheets[0].id;
    assert!(title_block::open(&mut h.app, sheet, Some("material")));
    h.frames(6);
    let says = crate::tr!("ui.drawing_title_block.too_long_cells", cells = "Finish");
    let at = |name: &str| -> Rect { rect_of(name).unwrap_or_else(|| panic!("no {name}")) };
    let line = at(&format!("dialog:status:{says}"));
    let (picture, tools) = (at("drawing:title_block:picture"), at("drawing:title_block:format:bold"));
    assert!(line.top() >= picture.bottom() && line.bottom() <= tools.top(), "{line:?} between {picture:?} and {tools:?}");
    assert!(h.widget(crate::tr!("ui.drawing_title_block.hint")).is_some(), "beside the hint");
    type_finish(&mut h, "Anodized");
    assert!(rect_of(&format!("dialog:status:{says}")).is_none() && h.widget(crate::tr!("ui.drawing_title_block.hint")).is_some());
}

/// Export and Print from the window ask first and name the sheet and its cell. Go back writes nothing and leaves the
/// Export panel as it was; the other answer writes. With nothing too long neither asks, and a command never does.
#[test]
fn an_export_and_a_print_ask_once_about_text_that_is_too_long() {
    let mut h = drawn(LONG);
    let path = h.dir.join("asked.pdf").to_string_lossy().into_owned();
    let chosen = path.clone();
    h.app.services.pick_save = Some(Box::new(move |_, _| Box::pin(std::future::ready(Some(chosen.clone())))));
    h.app.ui.tab = "DRAWING REVIEW".into();
    h.frames(4);
    let go = |h: &mut Harness| {
        h.step(&json!({"click": {"handle": "button:drawing.export"}})).unwrap();
        h.frames(4);
        h.step(&json!({"click": {"handle": "drawing:export:go"}})).unwrap();
        h.frames(4);
    };
    go(&mut h);
    assert_eq!(asked(&h.app), Some(vec![("Sheet 1".to_string(), "Finish".to_string())]));
    h.step(&json!({"key": "Enter"})).unwrap();
    h.frames(4);
    assert!(asked(&h.app).is_none() && !std::path::Path::new(&path).exists(), "Enter goes back");
    assert!(rect_of("drawing:export:go").is_some() || h.app.drawing_workspace.export.is_some(), "the panel is still there");
    h.step(&json!({"click": {"handle": "drawing:export:go"}})).unwrap();
    h.frames(4);
    let anyway = h.widget(tr!("ui.drawing_export.anyway")).expect("the other answer");
    h.step(&json!({"click": anyway})).unwrap();
    wait(&mut h);
    assert!(std::fs::read(&path).unwrap().starts_with(b"%PDF-"));
    assert!(asked(&h.app).is_none());

    let opened = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = opened.clone();
    h.app.services.open_path = Some(Box::new(move |_| {
        count.set(count.get() + 1);
        Ok(())
    }));
    print::start(&mut h.app);
    h.frames(4);
    assert!(asked(&h.app).is_some() && opened.get() == 0);
    h.step(&json!({"key": "Escape"})).unwrap();
    h.frames(4);
    assert!(asked(&h.app).is_none() && opened.get() == 0, "Esc goes back");
    print::start(&mut h.app);
    h.frames(4);
    let anyway = h.widget(tr!("ui.drawing_print.anyway")).expect("the other answer");
    h.step(&json!({"click": anyway})).unwrap();
    wait(&mut h);
    assert_eq!(opened.get(), 1);

    // A command says it in its reply, and opens nothing.
    let reply = h.app.run("drawing.print", json!({"path": h.dir.join("command.pdf").to_string_lossy()})).unwrap();
    assert_eq!((&reply["too_long"][0]["cell"], asked(&h.app)), (&json!("finish"), None));
    type_finish(&mut h, "Anodized");
    print::start(&mut h.app);
    wait(&mut h);
    assert_eq!((asked(&h.app), opened.get()), (None, 2), "nothing too long: no question");
}
