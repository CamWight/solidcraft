use super::*;
use crate::test_support::{context, key, pointer, raw_frame};
use solidcraft_ui_registry::{clear_handles, handle_at, rect_of};
use std::cell::Cell;

thread_local! {
    static DRAWN: Cell<usize> = const { Cell::new(0) };
}

fn picture_of(_: &Painter, _: Rect) {
    DRAWN.with(|drawn| drawn.set(drawn.get() + 1));
}

fn tile<'a>(key: &'a str, name: &'a str) -> LibraryTile<'a> {
    LibraryTile { key, name, picked: false, deletable: true, picture: &picture_of }
}

fn section<'a>(key: &'a str, tiles: Vec<LibraryTile<'a>>) -> LibrarySection<'a> {
    LibrarySection { key, title: key, add: None, tiles }
}

/// Two patterns of a drawing, and a basic one with the tile that adds another.
fn sample() -> Vec<LibrarySection<'static>> {
    vec![
        section("drawing", vec![tile("a", "Steel"), tile("b", "Rubber")]),
        LibrarySection { add: Some("From file"), ..section("basic", vec![LibraryTile { deletable: false, ..tile("a", "Lines") }]) },
    ]
}

struct Rig {
    ctx: egui::Context,
    query: String,
    hint: &'static str,
    size: egui::Vec2,
}

impl Rig {
    fn new() -> Rig {
        Rig { ctx: context(), query: String::new(), hint: "Search", size: vec2(280.0, 600.0) }
    }

    fn frame(&mut self, sections: &[LibrarySection<'_>], events: Vec<egui::Event>) -> Option<LibraryAnswer> {
        clear_handles();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, self.size);
        let hint = self.hint;
        let query = &mut self.query;
        let mut answer = None;
        raw_frame(&self.ctx, egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| {
            let library = TileLibrary { id: "t", search_hint: hint, nothing_found: "Nothing found", delete: "Delete", sections };
            answer = egui::ScrollArea::vertical().show(ui, |ui| library.show(ui, query)).inner.or(answer.take());
        });
        answer
    }

    /// Frames with each of `steps`' events in turn: the last answer any of them gave.
    fn run(&mut self, sections: &[LibrarySection<'_>], steps: Vec<Vec<egui::Event>>) -> Option<LibraryAnswer> {
        let mut answer = None;
        for events in steps {
            answer = self.frame(sections, events).or(answer);
        }
        answer
    }

    fn click(&mut self, sections: &[LibrarySection<'_>], handle: &str) -> Option<LibraryAnswer> {
        self.run(sections, vec![vec![], vec![]]);
        let at = handle_at(handle).unwrap_or_else(|| panic!("no {handle}"));
        self.run(sections, vec![vec![egui::Event::PointerMoved(at)], pointer(at, true), pointer(at, false), vec![]])
    }
}

/// Whether the tile with this handle has the keyboard.
fn has_keyboard(rig: &Rig, handle: &str) -> bool {
    rig.ctx.memory(|memory| memory.focused()) == Some(Id::unique(("tile_library", "t", handle)))
}

fn drawn(handle: &str) -> bool {
    rect_of(handle).is_some()
}

#[test]
fn a_section_without_tiles_hides_unless_it_can_add_one() {
    let mut rig = Rig::new();
    let none = [section("drawing", vec![]), LibrarySection { add: Some("From file"), ..section("basic", vec![]) }];
    rig.run(&none, vec![vec![], vec![]]);
    assert!(!drawn("t:drawing"));
    assert!(drawn("t:basic") && drawn("t:basic:add"));
}

#[test]
fn a_section_folds_and_stays_folded() {
    let mut rig = Rig::new();
    rig.click(&sample(), "t:drawing");
    assert!(drawn("t:drawing") && !drawn("t:drawing:tile:a"));
    assert!(drawn("t:basic:tile:a"), "the same key in another section is another tile");
    rig.run(&[], vec![vec![], vec![]]);
    rig.run(&sample(), vec![vec![], vec![]]);
    assert!(!drawn("t:drawing:tile:a"), "also after the library was away");
    rig.click(&sample(), "t:drawing");
    assert!(drawn("t:drawing:tile:a"));
}

/// A search opens what is folded, leaves out what it finds nothing in and the tile that adds, and finds one
/// character of any script.
#[test]
fn a_search_finds_names_in_every_script() {
    let sections = [
        LibrarySection { add: Some("New"), ..section("drawing", vec![tile("a", "Prüfpunkt"), tile("b", "基准点")]) },
        section("words", vec![tile("c", "منطقة"), tile("d", "भूमि"), tile("e", "Earth")]),
    ];
    let mut rig = Rig::new();
    rig.click(&sections, "t:words");
    let mut found = |query: &str| {
        rig.query = query.into();
        rig.run(&sections, vec![vec![], vec![]]);
        let keys = [("drawing", "a"), ("drawing", "b"), ("words", "c"), ("words", "d"), ("words", "e")];
        let found: String = keys.iter().filter(|(section, key)| drawn(&format!("t:{section}:tile:{key}"))).map(|(_, key)| *key).collect();
        (found, drawn("t:drawing"), drawn("t:drawing:add"))
    };
    assert_eq!(found("PRÜF"), ("a".into(), true, false));
    assert_eq!(found("准"), ("b".into(), true, false));
    assert_eq!(found("منطقة"), ("c".into(), false, false));
    assert_eq!(found("भूमि"), ("d".into(), false, false));
    assert_eq!(found(" art "), ("e".into(), false, false));
    assert_eq!(found("zz"), (String::new(), false, false));
    assert_eq!(found(""), ("ab".into(), true, true), "the words are folded again");
}

#[test]
fn a_click_answers_with_what_was_clicked() {
    let mut rig = Rig::new();
    assert_eq!(rig.click(&sample(), "t:basic:tile:a"), Some(LibraryAnswer::Picked { section: 1, tile: 0 }));
    assert_eq!(rig.click(&sample(), "t:basic:add"), Some(LibraryAnswer::Add { section: 1 }));
    assert_eq!(rig.click(&sample(), "t:drawing"), None);
}

#[test]
fn the_arrow_keys_go_from_tile_to_tile_and_enter_picks() {
    let mut rig = Rig::new();
    rig.click(&sample(), "t:drawing:tile:a");
    let answer = rig.run(&sample(), vec![key(Key::ArrowRight), vec![], key(Key::Enter), vec![]]);
    assert_eq!(answer, Some(LibraryAnswer::Picked { section: 0, tile: 1 }));
}

#[test]
fn del_deletes_only_a_tile_that_can_be() {
    let mut rig = Rig::new();
    rig.click(&sample(), "t:drawing:tile:b");
    assert_eq!(rig.run(&sample(), vec![key(Key::Delete), vec![]]), Some(LibraryAnswer::Delete { section: 0, tile: 1 }));
    rig.click(&sample(), "t:basic:tile:a");
    assert_eq!(rig.run(&sample(), vec![key(Key::Delete), vec![]]), None);
}

/// The tile that takes the deleted one's place gets the keyboard, else the one before it, else the next section's
/// first, else the search. None of them is picked, and a deletion the host refuses moves nothing.
#[test]
fn the_keyboard_stays_in_the_list_after_a_deletion() {
    let left = |keys: &[&'static str]| vec![section("drawing", keys.iter().map(|&key| tile(key, key)).collect()), sample().remove(1)];
    let still = || vec![vec![], vec![]];
    let mut rig = Rig::new();
    rig.click(&left(&["a", "b", "c"]), "t:drawing:tile:b");
    let mut del = |shown: &[&'static str], number: usize, then: &[&'static str], takes: &str| {
        assert_eq!(rig.run(&left(shown), vec![key(Key::Delete)]), Some(LibraryAnswer::Delete { section: 0, tile: number }), "{shown:?}");
        assert_eq!(rig.run(&left(then), still()), None, "{shown:?}: nothing is picked");
        assert!(has_keyboard(&rig, takes), "{shown:?} to {then:?}: {takes}");
    };
    del(&["a", "b", "c"], 1, &["a", "b", "c"], "t:drawing:tile:b");
    del(&["a", "b", "c"], 1, &["a", "c"], "t:drawing:tile:c");
    del(&["a", "c"], 1, &["a"], "t:drawing:tile:a");
    del(&["a"], 0, &[], "t:basic:tile:a");
    assert_eq!(rig.run(&left(&[]), vec![key(Key::Delete), vec![]]), None);

    // By the right-click menu too.
    rig.run(&left(&["a", "b"]), still());
    let at = handle_at("t:drawing:tile:a").unwrap();
    let right = |pressed| vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE }];
    rig.run(&left(&["a", "b"]), vec![vec![egui::Event::PointerMoved(at)], right(true), right(false), vec![]]);
    rig.run(&left(&["a", "b"]), still());
    let row = handle_at("menu:delete").unwrap();
    let mut asked = None;
    for events in [vec![egui::Event::PointerMoved(row)], pointer(row, true), pointer(row, false), vec![]] {
        asked = rig.frame(&left(&["a", "b"]), events).or(asked);
    }
    assert_eq!(asked, Some(LibraryAnswer::Delete { section: 0, tile: 0 }));
    rig.run(&left(&["b"]), still());
    assert!(has_keyboard(&rig, "t:drawing:tile:b"));

    // With every later section folded.
    rig.click(&left(&["b"]), "t:basic");
    rig.click(&left(&["b"]), "t:drawing:tile:b");
    rig.run(&left(&["b"]), vec![key(Key::Delete)]);
    rig.run(&left(&[]), still());
    assert!(rig.ctx.text_edit_focused(), "the search");
}

/// A right-click on a tile that can be deleted opens a menu with the one row for it; on another it opens none.
#[test]
fn a_right_click_offers_delete_only_where_it_can() {
    let right =
        |at, pressed| vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE }];
    let mut rig = Rig::new();
    for (handle, deletable) in [("t:basic:tile:a", false), ("t:drawing:tile:b", true)] {
        rig.run(&sample(), vec![vec![], vec![]]);
        let at = handle_at(handle).unwrap();
        let opened = rig.run(&sample(), vec![vec![egui::Event::PointerMoved(at)], right(at, true), right(at, false), vec![], vec![]]);
        assert_eq!((opened, drawn("menu:delete")), (None, deletable), "{handle}");
    }
    assert_eq!(rig.click(&sample(), "menu:delete"), Some(LibraryAnswer::Delete { section: 0, tile: 1 }));
    rig.run(&sample(), vec![vec![], vec![]]);
    assert!(!drawn("menu:delete"), "the menu closes");
}

#[test]
fn only_tiles_in_view_are_drawn() {
    let names: Vec<String> = (0..1000).map(|i| format!("Pattern {i}")).collect();
    let sections = [section("drawing", names.iter().map(|name| tile(name, name)).collect())];
    let mut rig = Rig::new();
    rig.run(&sections, vec![vec![], vec![]]);
    DRAWN.with(|drawn| drawn.set(0));
    rig.frame(&sections, vec![]);
    let drawn = DRAWN.with(Cell::get);
    assert!((20..=80).contains(&drawn), "{drawn}");
}

/// Every tile lies in the width there is, without touching another, whatever it is; from right to left the
/// first one is on the right.
#[test]
fn tiles_fit_any_width_and_both_directions() {
    for width in [90.0_f32, 150.0, 280.0, 420.0] {
        for hint in ["Search", "חיפוש"] {
            let mut rig = Rig { hint, size: vec2(width, 900.0), ..Rig::new() };
            rig.run(&sample(), vec![vec![], vec![]]);
            let two: Vec<Rect> = ["t:drawing:tile:a", "t:drawing:tile:b"].iter().map(|name| rect_of(name).unwrap()).collect();
            for rect in &two {
                assert!(rect.left() >= -0.5 && rect.right() <= width + 0.5, "{width} {hint} {rect:?}");
            }
            assert!(!two[0].shrink(0.5).intersects(two[1]), "{width} {hint}");
            if width > 200.0 {
                assert_eq!(two[0].left() < two[1].left(), hint == "Search", "{width} {hint}");
            }
        }
    }
}
