use crate::test_support::*;
use crate::*;

use solidcraft_ui_registry as registry;

const SIZES: [f64; 8] = [1.8, 2.5, 3.5, 5.0, 7.0, 10.0, 14.0, 20.0];
const SPACINGS: [f64; 7] = [1.0, 1.15, 1.25, 1.5, 2.0, 2.5, 3.0];

/// One frame of a kit window holding a size and a spacing combo. Gives the window's action and
/// whether either combo said its value changed.
fn window_frame(ctx: &egui::Context, events: Vec<egui::Event>, size: &mut f64, spacing: &mut f64) -> (Action, bool) {
    let (action, changed, _) = window_output(ctx, events, size, spacing);
    (action, changed)
}

/// [`window_frame`], with the events the frame told the platform (what a screen reader hears).
fn window_output(ctx: &egui::Context, events: Vec<egui::Event>, size: &mut f64, spacing: &mut f64) -> (Action, bool, Vec<egui::output::OutputEvent>) {
    registry::clear_handles();
    let mut changed = false;
    let mut action = Action::None;
    let output = raw_frame(
        ctx,
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
            focused: true,
            events,
            ..Default::default()
        },
        |ui| {
            action = Window::new(egui::Id::unique("value_combo_window"), "settings", "Text")
                .actions("OK", "Cancel", None)
                .show(ui.ctx(), true, |ui| {
                    ui.horizontal(|ui| {
                        changed |= ValueCombo::new("size", &SIZES).range(1.0..=20.0).suffix(" mm").width(82.0).hover("Size").show(ui, size).changed();
                        changed |= ValueCombo::new("spacing", &SPACINGS).range(0.8..=3.0).width(76.0).show(ui, spacing).changed();
                    });
                })
                .1;
        },
    );
    (action, changed, output.platform_output.events)
}

/// Press and release on a handle, over two frames.
fn click(ctx: &egui::Context, handle: &str, size: &mut f64, spacing: &mut f64) -> bool {
    let at = registry::handle_at(handle).unwrap_or_else(|| panic!("no handle {handle}"));
    let pressed = window_frame(ctx, pointer(at, true), size, spacing).1;
    let released = window_frame(ctx, pointer(at, false), size, spacing).1;
    pressed || released
}

/// Frames with no input, so a list stays open across several (egui drops a popup it is not told
/// to keep, and one frame would not show that).
fn idle(ctx: &egui::Context, frames: usize, size: &mut f64, spacing: &mut f64) {
    for _ in 0..frames {
        window_frame(ctx, Vec::new(), size, spacing);
    }
}

/// Frames until the window has sized and placed itself, so a handle read now is where the next
/// click lands.
fn settle(ctx: &egui::Context, size: &mut f64, spacing: &mut f64) {
    idle(ctx, 4, size, spacing);
}

/// A preset list shows as many decimals as its presets need: whole numbers none ("2", not "2.0").
#[test]
fn presets_show_the_decimals_they_need() {
    assert_eq!(preset_decimals(&[1.0, 2.0, 4.0]), 0);
    assert_eq!(preset_decimals(&SIZES), 1);
    assert_eq!(preset_decimals(&SPACINGS), 2);
    assert_eq!(preset_decimals(&[0.125]), 3);
    assert_eq!(preset_decimals(&[]), 0);
    assert_eq!(preset_decimals(&[1.0 / 3.0]), 6, "at most 6");
}

/// The arrow opens the list under the whole box, as wide as the box, every preset shown whole.
#[test]
fn the_list_opens_under_the_whole_box_with_every_preset_shown() {
    let ctx = context();
    let (mut size, mut spacing) = (3.5, 1.15);
    settle(&ctx, &mut size, &mut spacing);
    assert!(registry::rect_of("size:list").is_none(), "closed at first");
    click(&ctx, "size:arrow", &mut size, &mut spacing);
    idle(&ctx, 3, &mut size, &mut spacing);
    let field = registry::rect_of("size").unwrap();
    let arrow = registry::rect_of("size:arrow").unwrap();
    let list = registry::rect_of("size:list").expect("open after the arrow");
    assert!(field.contains_rect(arrow), "the arrow is inside the box: {arrow:?} in {field:?}");
    assert!((list.left() - field.left()).abs() <= 1.0 && list.top() >= field.bottom() - 0.5, "under the box: {list:?} {field:?}");
    assert!(list.width() >= field.width() - 1.0, "as wide as the box: {list:?} {field:?}");
    for at in 0..SIZES.len() {
        let row = registry::rect_of(&format!("size:preset:{at}")).unwrap();
        assert!(list.contains_rect(row), "preset {at} shown whole: {row:?} in {list:?}");
    }
}

/// Picking a preset sets the value, says it changed and closes the list.
#[test]
fn picking_a_preset_sets_the_value_and_closes_the_list() {
    let ctx = context();
    let (mut size, mut spacing) = (3.5, 1.15);
    settle(&ctx, &mut size, &mut spacing);
    click(&ctx, "size:arrow", &mut size, &mut spacing);
    idle(&ctx, 2, &mut size, &mut spacing);
    assert!(click(&ctx, "size:preset:4", &mut size, &mut spacing), "a pick is a change");
    idle(&ctx, 1, &mut size, &mut spacing);
    assert_eq!(size, 7.0);
    assert_eq!(spacing, 1.15);
    assert!(registry::rect_of("size:list").is_none(), "closed after the pick");
}

/// Escape on an open list closes the list only: the window stays open and the value is kept. The
/// next Escape closes the window.
#[test]
fn escape_on_an_open_list_closes_the_list_not_the_window() {
    let ctx = context();
    let (mut size, mut spacing) = (3.5, 1.15);
    settle(&ctx, &mut size, &mut spacing);
    click(&ctx, "size:arrow", &mut size, &mut spacing);
    idle(&ctx, 3, &mut size, &mut spacing);
    assert!(registry::rect_of("size:list").is_some());
    let (action, _) = window_frame(&ctx, key(egui::Key::Escape), &mut size, &mut spacing);
    assert_eq!(action, Action::None, "the window stays open");
    idle(&ctx, 1, &mut size, &mut spacing);
    assert!(registry::rect_of("size:list").is_none(), "the list closed");
    assert_eq!(size, 3.5, "the value is kept");
    let (action, _) = window_frame(&ctx, key(egui::Key::Escape), &mut size, &mut spacing);
    assert_eq!(action, Action::Cancel, "with no list open, Escape closes the window");
}

/// Opening one list closes another; Escape then closes the one open, and the window stays open.
#[test]
fn opening_one_list_closes_the_other() {
    let ctx = context();
    let (mut size, mut spacing) = (3.5, 1.15);
    settle(&ctx, &mut size, &mut spacing);
    click(&ctx, "size:arrow", &mut size, &mut spacing);
    idle(&ctx, 2, &mut size, &mut spacing);
    assert!(registry::rect_of("size:list").is_some(), "size open first");
    click(&ctx, "spacing:arrow", &mut size, &mut spacing);
    idle(&ctx, 2, &mut size, &mut spacing);
    assert!(registry::rect_of("spacing:list").is_some(), "spacing open");
    assert!(registry::rect_of("size:list").is_none(), "size closed");
    let (action, _) = window_frame(&ctx, key(egui::Key::Escape), &mut size, &mut spacing);
    assert_eq!(action, Action::None, "the window stays open");
    idle(&ctx, 1, &mut size, &mut spacing);
    assert!(registry::rect_of("spacing:list").is_none() && registry::rect_of("size:list").is_none());
    assert_eq!((size, spacing), (3.5, 1.15));
}

/// The arrow is named for screen readers, and in its tooltip, by what it offers: "Size presets"
/// with a hover label, "Presets" without one.
#[test]
fn the_arrow_says_what_it_offers() {
    let ctx = context();
    ctx.enable_accesskit();
    let (mut size, mut spacing) = (3.5, 1.15);
    settle(&ctx, &mut size, &mut spacing);
    for (handle, name) in [("size:arrow", "Size presets"), ("spacing:arrow", "Presets")] {
        let at = registry::handle_at(handle).unwrap();
        window_output(&ctx, pointer(at, true), &mut size, &mut spacing);
        let (_, _, events) = window_output(&ctx, pointer(at, false), &mut size, &mut spacing);
        let clicked = events.iter().find_map(|event| match event {
            egui::output::OutputEvent::Clicked(info) => Some(info.clone()),
            _ => None,
        });
        let clicked = clicked.unwrap_or_else(|| panic!("{handle}: a click says what was clicked"));
        assert_eq!((clicked.role, clicked.label.as_deref()), (egui::Role::ComboBox, Some(name)), "{handle}");
        window_frame(&ctx, key(egui::Key::Escape), &mut size, &mut spacing);
        idle(&ctx, 1, &mut size, &mut spacing);
    }
}

/// With the list open, Down and Up move a highlight from the current value, and Enter picks it:
/// the value changes, the list closes and the window takes neither key (no OK).
#[test]
fn up_down_and_enter_pick_from_the_open_list() {
    let ctx = context();
    let (mut size, mut spacing) = (3.5, 1.15);
    settle(&ctx, &mut size, &mut spacing);
    click(&ctx, "size:arrow", &mut size, &mut spacing);
    idle(&ctx, 2, &mut size, &mut spacing);
    for _ in 0..2 {
        window_frame(&ctx, key(egui::Key::ArrowDown), &mut size, &mut spacing);
    }
    idle(&ctx, 1, &mut size, &mut spacing);
    assert_eq!(registry::rect_of("size:highlight"), registry::rect_of("size:preset:4"), "two down from 3.5");
    assert_eq!(size, 3.5, "a highlight is not a pick: the number is not stepped");
    window_frame(&ctx, key(egui::Key::ArrowUp), &mut size, &mut spacing);
    idle(&ctx, 1, &mut size, &mut spacing);
    assert_eq!(registry::rect_of("size:highlight"), registry::rect_of("size:preset:3"));
    let (action, changed) = window_frame(&ctx, key(egui::Key::Enter), &mut size, &mut spacing);
    assert_eq!(action, Action::None, "Enter picks; it does not press OK");
    assert!(changed);
    idle(&ctx, 1, &mut size, &mut spacing);
    assert_eq!(size, 5.0);
    assert!(registry::rect_of("size:list").is_none(), "closed after Enter");
    // Up at the top stays at the top; opened again, the highlight starts from the new value.
    click(&ctx, "size:arrow", &mut size, &mut spacing);
    idle(&ctx, 2, &mut size, &mut spacing);
    for _ in 0..5 {
        window_frame(&ctx, key(egui::Key::ArrowUp), &mut size, &mut spacing);
    }
    idle(&ctx, 1, &mut size, &mut spacing);
    assert_eq!(registry::rect_of("size:highlight"), registry::rect_of("size:preset:0"));
    assert_eq!(size, 5.0);
}

/// A number typed with a decimal comma is taken as one with a point (#22084), in either box.
#[test]
fn a_decimal_comma_is_typed() {
    let ctx = egui::Context::default();
    let (mut size, mut spacing) = (3.5, 1.0);
    settle(&ctx, &mut size, &mut spacing);
    for (name, typed) in [("size", "2,5"), ("spacing", "1,25")] {
        // The number, left of the arrow: a click begins typing, its text all selected.
        let arrow = registry::handle_at(&format!("{name}:arrow")).unwrap();
        let at = arrow - egui::vec2(40.0, 0.0);
        window_frame(&ctx, pointer(at, true), &mut size, &mut spacing);
        window_frame(&ctx, pointer(at, false), &mut size, &mut spacing);
        idle(&ctx, 2, &mut size, &mut spacing);
        window_frame(&ctx, vec![egui::Event::Text(typed.into())], &mut size, &mut spacing);
        window_frame(&ctx, key(egui::Key::Enter), &mut size, &mut spacing);
        idle(&ctx, 2, &mut size, &mut spacing);
    }
    assert_eq!((size, spacing), (2.5, 1.25));
}

/// A value outside the box's range, from a file or a command, stays as it is until it is edited.
#[test]
fn a_value_outside_the_range_is_left_alone() {
    let ctx = egui::Context::default();
    let (mut size, mut spacing) = (0.4, 8.0);
    for _ in 0..6 {
        let (_, changed) = window_frame(&ctx, Vec::new(), &mut size, &mut spacing);
        assert!(!changed && (size, spacing) == (0.4, 8.0), "{size} {spacing}");
    }
}

/// One frame of a flat combo over `value`, with an entry of no value, saying `mixed` in place of its number. Gives
/// whether that entry was picked, whether it said its value changed, and what it drew.
fn flat_frame(ctx: &egui::Context, events: Vec<egui::Event>, value: &mut f64, mixed: Option<&str>) -> (bool, bool, egui::FullOutput) {
    registry::clear_handles();
    let (mut own, mut changed) = (false, false);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 500.0))),
        focused: true,
        events,
        ..Default::default()
    };
    let full = raw_frame(ctx, input, |ui| {
        scope(ui, |ui| {
            let combo = ValueCombo::new("size", &SIZES).range(1.0..=20.0).suffix(" mm").width(70.0).flat();
            changed |= combo.own("Default height", &mut own).mixed(mixed).show(ui, value).changed();
        });
    });
    (own, changed, full)
}

/// While a combo stands for several values it holds one of them behind its word. That number typed is set for all of
/// them as any other is; the box entered and left with nothing typed changes nothing.
#[test]
fn a_number_typed_over_several_is_set_though_it_is_the_one_held() {
    for typed in [Some("3.5"), Some("5"), None] {
        let ctx = context();
        let mut value = 3.5;
        let mut frame = |events: Vec<egui::Event>| flat_frame(&ctx, events, &mut value, Some("Mixed")).1;
        frame(Vec::new());
        let at = registry::rect_of("size").expect("the box").left_center() + egui::vec2(12.0, 0.0);
        let mut changed = frame(pointer(at, true)) | frame(pointer(at, false)) | frame(Vec::new());
        assert!(!changed, "entered only");
        if let Some(text) = typed {
            changed = frame(vec![egui::Event::Text(text.to_owned())]);
        }
        changed |= frame(key(egui::Key::Enter)) | frame(Vec::new());
        assert_eq!(changed, typed.is_some(), "{typed:?}");
        assert_eq!(value, typed.map_or(3.5, |text| text.parse().unwrap()));
    }
}

/// A flat combo with an entry of no value lists it before the presets: a click on it says so and leaves the number
/// as it is. While its value is several, it says so in place of a number and lights no preset.
#[test]
fn a_flat_combo_offers_no_value_first_and_says_when_it_has_several() {
    let ctx = context();
    let frame = |events: Vec<egui::Event>, value: &mut f64, mixed: Option<&str>| flat_frame(&ctx, events, value, mixed);
    let mut value = 5.0;
    for _ in 0..3 {
        frame(Vec::new(), &mut value, None);
    }
    let click = |name: &str, value: &mut f64| {
        let at = registry::handle_at(name).unwrap_or_else(|| panic!("no {name}"));
        let pressed = frame(pointer(at, true), value, None);
        let released = frame(pointer(at, false), value, None);
        (pressed.0 || released.0, pressed.1 || released.1)
    };
    click("size:arrow", &mut value);
    for _ in 0..2 {
        frame(Vec::new(), &mut value, None);
    }
    let (own, preset) = (registry::rect_of("size:own").expect("its first entry"), registry::rect_of("size:preset:0").expect("a preset"));
    assert!(own.bottom() <= preset.top() + 0.5, "before the presets: {own:?} {preset:?}");
    assert_eq!(click("size:own", &mut value), (true, true));
    assert_eq!(value, 5.0, "the number is as it was");
    let (_, _, full) = frame(Vec::new(), &mut value, Some("Mixed"));
    // egui paints the number's empty prefix and suffix as texts of their own.
    let said: Vec<String> = text_shapes(&full).map(|shape| shape.galley.text().to_owned()).filter(|text| !text.is_empty()).collect();
    assert_eq!(said, ["Mixed"], "in place of a number");
}
