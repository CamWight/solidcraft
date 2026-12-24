use egui::{Pos2, Rect};
use serde_json::json;
use solidcraft_engine::geom::title_block::{CellKind, TitleBlock, iso_7200_block};

use super::super::{Draft, is_open, open_layout};
use super::*;
use crate::scenario::{Harness, rect_of};

/// A box's drawing with the window open on its Layout tab.
fn opened() -> Harness {
    let mut h = Harness::new();
    h.app.home.open = false;
    h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
    super::super::super::enter(&mut h.app, true).unwrap();
    h.app.run("drawing.create", json!({})).unwrap();
    h.frames(8);
    open(&mut h);
    h
}

fn open(h: &mut Harness) {
    let sheet = h.app.session.drawing("drawing.inspect").unwrap().sheets[0].id;
    assert!(open_layout(&mut h.app, sheet));
    h.frames(6);
}

fn draft(h: &Harness) -> &Draft {
    h.app.drawing_workspace.title_block.as_ref().expect("the window is open")
}

fn now(h: &Harness) -> TitleBlock {
    draft(h).layout.now.clone()
}

/// The block the first sheet has.
fn saved(h: &Harness) -> TitleBlock {
    h.app.session.drawing("drawing.inspect").unwrap().sheets[0].title_block.clone().unwrap()
}

fn rect(block: &TitleBlock, name: &str) -> [f64; 4] {
    block.cells.iter().find(|cell| cell.name == name).unwrap_or_else(|| panic!("no cell {name}")).rect_mm
}

fn on_screen(name: &str) -> Rect {
    rect_of(&format!("drawing:title_layout:cell:{name}")).unwrap_or_else(|| panic!("{name} isn't on the picture"))
}

fn drag(h: &mut Harness, from: Pos2, to: Pos2) {
    h.step(&json!({"drag": [[from.x, from.y], [to.x, to.y]], "steps": 8})).unwrap();
    h.frames(4);
}

fn click(h: &mut Harness, target: &str) {
    h.step(&json!({"click": {"handle": target}})).unwrap();
    h.frames(4);
}

fn key(h: &mut Harness, key: serde_json::Value) {
    h.step(&key).unwrap();
    h.frames(3);
}

/// A line dragged on the picture moves both cells on it, by half millimetres, and nothing else; the drawing
/// has it on OK, in one undo step.
#[test]
fn a_dragged_line_resizes_its_cells_and_ok_saves_it_in_one_step() {
    let mut h = opened();
    let (before, steps) = (saved(&h), h.app.session.undo.len());
    let line = on_screen("finish").left_center();
    drag(&mut h, line, line + vec2(-24.0, 0.0));
    let after = now(&h);
    let (was, is) = (rect(&before, "finish"), rect(&after, "finish"));
    assert!(is[0] < was[0] && is[0] == rect(&after, "material")[2] && (is[0] * 2.0).fract() == 0.0, "{was:?} to {is:?}");
    let others =
        |block: &TitleBlock| block.cells.iter().filter(|cell| !["finish", "material"].contains(&cell.name.as_str())).cloned().collect::<Vec<_>>();
    assert_eq!(others(&after), others(&before));
    assert_eq!((saved(&h), h.app.session.undo.len()), (before.clone(), steps), "nothing is sent by a drag");
    click(&mut h, "dialog:OK");
    assert!(!is_open(&h.app), "{:?}", draft(&h).error);
    assert_eq!((saved(&h), h.app.session.undo.len()), (after, steps + 1));
    h.app.run("edit.undo", json!({})).unwrap();
    assert_eq!(saved(&h), before);
}

/// The middle of a cell takes the cell: dropped on another one they swap; off the block it goes to the list,
/// and comes back with the text typed in it. Back where it started, OK has nothing to save.
#[test]
fn a_cell_swaps_is_dragged_off_and_comes_back_with_its_text() {
    let mut h = opened();
    h.app.drawing_workspace.title_block = None;
    h.app.run("drawing.sheet.set", json!({"sheet": "Sheet 1", "title_block_overrides": {"finish": "Black oxide"}})).unwrap();
    open(&mut h);
    let before = saved(&h);
    let (finish, material) = (on_screen("finish").center(), on_screen("material").center());
    drag(&mut h, finish, material);
    assert_eq!((rect(&now(&h), "finish"), rect(&now(&h), "material")), (rect(&before, "material"), rect(&before, "finish")));
    drag(&mut h, material, finish);
    assert_eq!(now(&h), before);
    let off = rect_of("drawing:title_layout:picture").unwrap().left_center() - vec2(400.0, 0.0);
    drag(&mut h, finish, off);
    assert!(!now(&h).cells.iter().any(|cell| cell.name == "finish"));
    assert!(draft(&h).kept.iter().any(|cell| cell.name == "finish" && cell.overridden()));
    // One step back, as Ctrl+Z does it here: the design under the window is left alone.
    let steps = h.app.session.undo.len();
    key(&mut h, json!({"key": "Z", "ctrl": true}));
    assert_eq!((now(&h), h.app.session.undo.len()), (before.clone(), steps));
    assert!(draft(&h).steps(&h.app.session.drawing("drawing.inspect").unwrap().clone()).is_empty(), "nothing to save");
    drag(&mut h, finish, off);
    click(&mut h, "drawing:title_layout:add:finish");
    let drawing = h.app.session.drawing("drawing.inspect").unwrap().clone();
    let sent = draft(&h).steps(&drawing);
    assert!(sent.iter().all(|(_, params)| params.get("title_block_overrides").is_none()), "its text is still the sheet's: {sent:?}");
}

/// Esc ends a drag and leaves the window and the block as they were at the press; pressed again it closes the
/// window.
#[test]
fn esc_ends_the_drag_and_not_the_window() {
    let mut h = opened();
    let before = now(&h);
    let line = on_screen("finish").left_center();
    let layout = |h: &mut Harness| h.app.drawing_workspace.title_block.as_mut().map(|draft| draft.layout.drag.is_some());
    let button =
        |pos: Pos2, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    let to = line - vec2(30.0, 0.0);
    h.frame_with(vec![egui::Event::PointerMoved(line), button(line, true)]);
    for step in 1..=6 {
        h.frame_with(vec![egui::Event::PointerMoved(line.lerp(to, step as f32 / 6.0))]);
    }
    h.frames(2);
    assert_eq!(layout(&mut h), Some(true));
    key(&mut h, json!({"key": "Escape"}));
    assert_eq!((layout(&mut h), now(&h)), (Some(false), before.clone()));
    h.frame_with(vec![button(to, false)]);
    h.frames(2);
    assert_eq!(now(&h), before);
    key(&mut h, json!({"key": "Escape"}));
    assert!(!is_open(&h.app));
}

/// A click on a cell's padlock locks its size: its lines don't move then and its width can't be typed. The
/// window has the lock again when it opens next, and the drawing never hears of it.
#[test]
fn a_locked_cell_keeps_its_lines_and_the_lock_waits_for_the_window() {
    let mut h = opened();
    let (before, steps) = (saved(&h), h.app.session.undo.len());
    click(&mut h, "drawing:title_layout:lock:finish");
    assert!(draft(&h).layout.locks().contains("finish"));
    let line = on_screen("finish").left_center();
    drag(&mut h, line, line + vec2(-24.0, 0.0));
    assert_eq!(now(&h), before);
    assert!(draft(&h).layout.says.is_some(), "it says which cell is locked");
    key(&mut h, json!({"key": "Escape"}));
    assert!(!is_open(&h.app));
    open(&mut h);
    assert!(draft(&h).layout.locks().contains("finish"));
    assert_eq!((saved(&h), h.app.session.undo.len()), (before, steps));
    click(&mut h, "drawing:title_layout:lock:finish");
    assert!(draft(&h).layout.locks().is_empty());
}

/// The block on every sheet (trap 1 of the plan): each keeps its own logo by its cell's name, a sheet that has
/// it already gets nothing, one that loses typed text is named with the cell, and one too small stops it.
#[test]
fn every_sheet_gets_the_layout_with_its_own_logos() {
    let mut h = opened();
    for size in ["a3", "a5"] {
        h.app.run("drawing.sheet.add", json!({"size": {"standard": size}, "orientation": "portrait", "title_block": null})).unwrap();
    }
    let mut drawing = Drawing::clone(h.app.session.drawing("drawing.inspect").unwrap());
    let first = drawing.sheets[0].id;
    let logo = |block: &TitleBlock| {
        let cell = block.cells.iter().find(|cell| cell.name == "department")?;
        if let CellKind::Text(text) = &cell.kind { text.image } else { None }
    };
    let with_logo = |image: u64| {
        let mut block = iso_7200_block();
        for cell in block.cells.iter_mut().filter(|cell| cell.name == "department") {
            if let CellKind::Text(text) = &mut cell.kind {
                text.image = Some(image);
            }
        }
        block
    };
    for (at, image) in [(0, 7), (1, 8), (2, 9)] {
        let sheet = std::sync::Arc::make_mut(&mut drawing.sheets[at]);
        sheet.title_block = Some(with_logo(image));
        sheet.title_block_overrides.insert("finish".into(), solidcraft_engine::geom::cell::PaperText::typed("Black oxide"));
    }
    let same = every(&drawing, first, &with_logo(7));
    assert_eq!((same.blocks.len(), same.replaced.len()), (1, 0), "only its own logo differs");
    let (less, _) = title_block_layout::remove(&with_logo(7), &Locks::new(), "finish").unwrap();
    let all = every(&drawing, first, &less);
    assert_eq!(all.blocks.iter().map(|(_, block)| logo(block)).collect::<Vec<_>>(), [Some(7), Some(8), Some(9)]);
    assert_eq!((all.replaced.len(), &all.lost[0].1), (2, &vec!["Finish".to_string()]));
    // A5 upright is 128 mm wide inside its border.
    assert!(!all.fits() && all.small.len() == 1);
}

/// The padlock is on no letters: it goes to the first corner none reach, and a small cell has none.
#[test]
fn the_padlock_keeps_off_the_letters() {
    let cell = Rect::from_min_size(pos2(100.0, 100.0), vec2(120.0, 40.0));
    let top = padlock_at(cell, &[], false).unwrap();
    assert!(top.center() == pos2(209.0, 111.0) && cell.contains_rect(top));
    let label = Rect::from_min_size(pos2(104.0, 102.0), vec2(112.0, 10.0));
    let below = padlock_at(cell, &[label], false).unwrap();
    assert!(below.center() == pos2(209.0, 129.0) && !below.intersects(label));
    let value = Rect::from_min_size(pos2(104.0, 116.0), vec2(112.0, 20.0));
    assert_eq!(padlock_at(cell, &[label, value], false), None);
    assert_eq!(padlock_at(Rect::from_min_size(Pos2::ZERO, vec2(40.0, 40.0)), &[], false), None);
    let mirrored = padlock_at(cell, &[], true).unwrap();
    assert!(mirrored.center() == pos2(111.0, 111.0), "at the other end where the language reads from the right");
}

/// A cell of one's own goes in from the list's last entry, and the label typed for it at once is on the block; a
/// built-in label typed over is one's own too, and the window says that it follows the language no longer.
#[test]
fn a_new_cell_takes_the_label_typed_for_it() {
    let mut h = opened();
    let before = now(&h);
    click(&mut h, "drawing:title_layout:new_cell");
    let block = now(&h);
    let own = block.cells.iter().find(|cell| cell.name == "cell_1").expect("it is in the block");
    assert_eq!((block.cells.len(), called("en", own).as_str()), (before.cells.len() + 1, "New cell"));
    h.step(&json!({"text": "Customer"})).unwrap();
    key(&mut h, json!({"key": "Enter"}));
    assert!(is_open(&h.app), "Enter in the label's box is the label's");
    let label = |h: &Harness, name: &str| now(h).cells.iter().find(|cell| cell.name == name).map(|cell| called("en", cell)).unwrap();
    assert_eq!(label(&h, "cell_1"), "Customer");
    click(&mut h, "drawing:title_layout:cell:finish");
    click(&mut h, "drawing:title_layout:label");
    h.step(&json!({"text": "Coating"})).unwrap();
    key(&mut h, json!({"key": "Enter"}));
    assert_eq!(label(&h, "finish"), "Coating");
    assert!(h.widget(tr!("ui.drawing_title_layout.own_label")).is_some());
    key(&mut h, json!({"key": "Z", "ctrl": true}));
    assert_eq!(label(&h, "finish"), "Finish");
}

/// The line that names a label too long in another language comes a moment after a change, above the row a label or
/// a size is typed in: the box keeps the keyboard, and what is typed next goes in it.
#[test]
fn a_line_that_comes_above_a_box_leaves_it_the_keyboard() {
    let mut h = opened();
    let warned = |h: &mut Harness, name: &str| {
        for _ in 0..600 {
            h.frames(1);
            if draft(h).layout.labels.done.too_long.iter().any(|(cell, _)| cell == name) {
                h.frames(2);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("no label of {name} is too long: {:?}", draft(h).layout.labels.done.too_long);
    };
    click(&mut h, "drawing:title_layout:cell:finish");
    click(&mut h, "drawing:title_layout:new_cell");
    warned(&mut h, "finish");
    h.step(&json!({"text": "Customer"})).unwrap();
    key(&mut h, json!({"key": "Enter"}));
    let own = now(&h).cells.iter().find(|cell| cell.name == "cell_1").map(|cell| called("en", cell));
    assert_eq!(own.as_deref(), Some("Customer"));
}

/// A label far longer than the window's rows: the block has all of it, its box too, and the rows show its start and
/// keep the window as wide as it was.
#[test]
fn a_very_long_label_leaves_the_windows_rows_as_they_are() {
    let mut h = opened();
    click(&mut h, "drawing:title_layout:cell:finish");
    let place = |target: &str| rect_of(target).unwrap_or_else(|| panic!("no {target}"));
    let was = place("drawing:title_layout:remove");
    let long = "W".repeat(400);
    click(&mut h, "drawing:title_layout:rename");
    h.step(&json!({"text": long})).unwrap();
    key(&mut h, json!({"key": "Enter"}));
    h.frames(4);
    let block = now(&h);
    let cell = block.cells.iter().find(|cell| cell.name == "finish").unwrap();
    assert_eq!(cell.label.as_ref().and_then(|label| label.text.typed_text()), Some(long.as_str()));
    assert_eq!(called("en", cell), format!("{}…", "W".repeat(40)));
    let (pencil, remove) = (place("drawing:title_layout:rename"), place("drawing:title_layout:remove"));
    assert!(pencil.right() < remove.left() && (remove.right() - was.right()).abs() < 0.5, "{pencil:?}, {remove:?}, {was:?}");
}

/// Looking at the block in each language changes its picture and nothing else: the drawing is the same to the byte,
/// with as many undo steps, and OK has nothing to save.
#[test]
fn a_look_in_another_language_leaves_the_drawing_alone() {
    let mut h = opened();
    let drawing = |h: &Harness| h.app.session.drawing("drawing.inspect").unwrap().to_json().unwrap();
    let (before, steps) = (drawing(&h), h.app.session.undo.len());
    for locale in crate::i18n::LOCALES {
        if let Some(draft) = &mut h.app.drawing_workspace.title_block {
            draft.layout.preview = Some(locale.id);
        }
        h.frames(2);
        let own = locale.id == draft(&h).layout.language;
        assert_eq!(draft(&h).layout.preview().is_none(), own, "{}", locale.id);
        assert!(draft(&h).picture.is_some(), "{}", locale.id);
    }
    assert_eq!((drawing(&h), h.app.session.undo.len()), (before, steps));
    let open = h.app.session.drawing("drawing.inspect").unwrap().clone();
    assert!(draft(&h).steps(&open).is_empty());
}

/// Every language's labels are checked, one a frame, and a cell too narrow for one is named and widened from its
/// neighbour; the cells that were wide enough stay so.
#[test]
fn a_cell_too_narrow_for_a_label_in_some_language_is_widened() {
    let mut h = opened();
    let checked = |h: &mut Harness| {
        for _ in 0..600 {
            h.frames(1);
            let labels = &draft(h).layout.labels;
            if labels.left.is_empty() && labels.of.as_ref().is_some_and(|(changes, _)| *changes == draft(h).layout.changes) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the labels aren't checked: {:?} left", draft(h).layout.labels.left);
    };
    checked(&mut h);
    let too_long = |h: &Harness| draft(h).layout.labels.done.too_long.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>();
    if let Some(draft) = &mut h.app.drawing_workspace.title_block {
        draft.layout.type_side("units", true, 6.0);
    }
    checked(&mut h);
    let units = rect(&now(&h), "units");
    assert!(too_long(&h).contains(&"units".to_string()), "{:?}, {units:?}", too_long(&h));
    click(&mut h, "drawing:title_layout:fit_languages");
    checked(&mut h);
    let wider = rect(&now(&h), "units");
    assert!(wider[2] - wider[0] > units[2] - units[0] && !too_long(&h).contains(&"units".to_string()), "{units:?} to {wider:?}, {:?}", too_long(&h));
}

/// The text box's own words of cell `name`, in the block or taken out of it.
fn typed_in(h: &Harness, name: &str) -> Option<String> {
    let draft = draft(h);
    draft.cells.iter().chain(&draft.kept).find(|cell| cell.name == name).map(|cell| cell.styled.text.clone())
}

/// `text` typed over the picked cell on the Text tab, then the Layout tab again.
fn type_over(h: &mut Harness, name: &str, text: &str) {
    click(h, "drawing:title_block:tab:text");
    click(h, &format!("drawing:title_block:cell:{name}"));
    key(h, json!({"key": "A", "cmd": true}));
    h.step(&json!({"text": text})).unwrap();
    h.frames(2);
    click(h, "drawing:title_block:tab:layout");
}

/// A change of the design under the open window keeps what was typed: in a cell that is new here, and in one taken
/// out here, which has it again when it is put back.
#[test]
fn a_change_under_the_window_keeps_the_text_of_new_and_removed_cells() {
    let mut h = opened();
    click(&mut h, "drawing:title_layout:new_cell");
    key(&mut h, json!({"key": "Enter"}));
    type_over(&mut h, "cell_1", "ACME");
    type_over(&mut h, "finish", "Black oxide");
    click(&mut h, "drawing:title_layout:cell:finish");
    click(&mut h, "drawing:title_layout:remove");
    h.app.run("drawing.set", json!({"name": "Bracket"})).unwrap();
    h.frames(4);
    assert_eq!((typed_in(&h, "cell_1").as_deref(), typed_in(&h, "finish").as_deref()), (Some("ACME"), Some("Black oxide")));
    click(&mut h, "drawing:title_layout:add:finish");
    click(&mut h, "dialog:OK");
    let sheet = &h.app.session.drawing("drawing.inspect").unwrap().sheets[0];
    let over = |name: &str| sheet.title_block_overrides.get(name).and_then(|text| text.typed_text()).map(str::to_owned);
    assert_eq!((over("cell_1").as_deref(), over("finish").as_deref()), (Some("ACME"), Some("Black oxide")));
}

/// A new cell is named as no cell of any sheet is, nor as one taken out here, so no other cell's text prints in it.
#[test]
fn a_new_cell_shares_its_name_with_no_other_sheets() {
    let mut h = opened();
    click(&mut h, "drawing:title_layout:new_cell");
    key(&mut h, json!({"key": "Enter"}));
    click(&mut h, "dialog:OK");
    h.app.run("drawing.sheet.add", json!({"name": "Sheet 2", "title_block": "built-in"})).unwrap();
    h.frames(4);
    let second = h.app.session.drawing("drawing.inspect").unwrap().sheets[1].id;
    assert!(open_layout(&mut h.app, second));
    h.frames(6);
    let own = |h: &Harness| now(h).cells.iter().filter(|cell| cell.name.starts_with("cell_")).map(|cell| cell.name.clone()).collect::<Vec<_>>();
    assert_eq!(own(&h), Vec::<String>::new());
    click(&mut h, "drawing:title_layout:new_cell");
    key(&mut h, json!({"key": "Enter"}));
    assert_eq!(own(&h), ["cell_2"]);
    click(&mut h, "drawing:title_layout:remove");
    click(&mut h, "drawing:title_layout:new_cell");
    key(&mut h, json!({"key": "Enter"}));
    assert_eq!(own(&h), ["cell_3"], "not the name of the one taken out, whose text waits");
}

/// In a drawing that reads from the right, a label's box left as it was changes nothing: the label is still the
/// built-in one, in every language.
#[test]
fn a_label_left_as_it_was_stays_built_in_in_every_direction() {
    for language in ["ar", "he", "en"] {
        let mut h = opened();
        click(&mut h, "dialog:Cancel");
        h.app.run("drawing.set", json!({"language": language})).unwrap();
        open(&mut h);
        for name in ["created_by", "date_of_issue", "material"] {
            click(&mut h, &format!("drawing:title_layout:cell:{name}"));
            click(&mut h, "drawing:title_layout:label");
            key(&mut h, json!({"key": "Enter"}));
        }
        assert!(!draft(&h).layout.edited(), "{language}");
    }
}

/// With the closed language list in hand, Up and Down go through the languages and Delete is not the cells'. A
/// drawing in a language the app has no catalog of its own for has its tag first, and comes back to it.
#[test]
fn the_language_list_takes_its_keys() {
    let mut h = opened();
    click(&mut h, "dialog:Cancel");
    h.app.run("drawing.set", json!({"language": "fr-CA"})).unwrap();
    open(&mut h);
    let picked = draft(&h).layout.picked.clone();
    let cells = now(&h).cells.len();
    click(&mut h, "drawing:title_layout:language");
    key(&mut h, json!({"key": "Delete"}));
    key(&mut h, json!({"key": "Escape"}));
    assert!(is_open(&h.app) && now(&h).cells.len() == cells, "the open list's keys aren't the cells'");
    assert!(h.widget("fr-CA").is_some(), "the drawing's own language by its tag");
    key(&mut h, json!({"key": "ArrowDown"}));
    let first = draft(&h).layout.preview();
    key(&mut h, json!({"key": "ArrowDown"}));
    assert!(first.is_some() && draft(&h).layout.preview().is_some_and(|next| Some(next) != first), "one language on with each");
    key(&mut h, json!({"key": "ArrowUp"}));
    key(&mut h, json!({"key": "ArrowUp"}));
    assert_eq!(draft(&h).layout.preview(), None, "the drawing's own again");
    assert_eq!(draft(&h).layout.picked, picked);
}

/// The languages stand over the picture they change, on the tabs' row or on one right under it.
#[test]
fn the_languages_stand_over_the_picture() {
    let _h = opened();
    let at = |target: &str| -> Rect { rect_of(target).unwrap_or_else(|| panic!("no {target}")) };
    let (tabs, list, picture) = (at("drawing:title_block:tab:layout"), at("drawing:title_layout:language"), at("drawing:title_layout:picture"));
    assert!(list.bottom() <= picture.top(), "{list:?} is over {picture:?}");
    assert!(list.top() - tabs.bottom() <= 24.0, "{list:?} is beside or right under {tabs:?}");
}

/// A click on a cell of the sheet goes to it on the Layout tab too.
#[test]
fn a_cell_clicked_on_the_sheet_is_picked_on_the_layout_tab() {
    let mut h = opened();
    let sheet = h.app.session.drawing("drawing.inspect").unwrap().sheets[0].id;
    assert!(super::super::open(&mut h.app, sheet, Some("finish")));
    h.frames(3);
    assert_eq!(draft(&h).layout.picked(), Some("finish"));
    click(&mut h, "drawing:title_block:tab:text");
    assert_eq!(super::super::picked(&h.app).as_deref(), Some("Finish"));
}
