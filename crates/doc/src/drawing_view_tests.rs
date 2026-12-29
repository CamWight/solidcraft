use cad_values::Vec3;
use serde_json::json;
use solidcraft_geom::Vec3Geom;

use super::*;

/// Every field has its default, and the settings read and write back the same.
#[test]
fn view_settings_default_to_a_front_view_that_fits_its_page() {
    let settings: ViewSettings = serde_json::from_value(json!({})).unwrap();
    assert_eq!(settings, ViewSettings::default());
    assert_eq!(settings.view, ViewDirection::Named(NamedView::Front));
    assert_eq!((settings.scale, settings.visual_style, settings.tangent_edges), (None, VisualStyle::Visible, TangentEdges::Hide));
    assert_eq!(settings.validate().unwrap(), NamedView::Front.basis());
    assert_eq!(serde_json::to_value(settings).unwrap().get("scale"), None, "no scale is written, not null");
    let full = json!({
        "view": {"direction": [0.0, 1.0, 0.0], "up": [0.0, 0.0, 1.0], "origin": [1.0, 2.0, 3.0]},
        "scale": "1:2", "visual_style": "visible_hidden", "reference_style": "shaded", "reference_look": "dashed",
        "reference_hides_model": true, "reference_shown_percent": 5.0, "tangent_edges": "show",
    });
    let read: ViewSettings = serde_json::from_value(full.clone()).unwrap();
    assert_eq!(serde_json::to_value(read).unwrap(), full);
    assert_eq!(read.validate().unwrap().origin, Vec3::new(1.0, 2.0, 3.0));
    for (margin, room) in [(json!(7.5), ReferenceMargin::Mm(7.5)), (json!("all"), ReferenceMargin::All)] {
        let read: ViewSettings = serde_json::from_value(json!({"reference_margin_mm": margin})).unwrap();
        assert_eq!((read.reference_room(), read.validate().is_ok()), (ReferenceRoom::Margin(room), true));
        assert_eq!(serde_json::to_value(read).unwrap()["reference_margin_mm"], margin);
    }
    assert!(settings.reference_room().is_none() && !read.reference_room().is_none());
    let iso: ViewSettings = serde_json::from_value(json!({"view": "iso"})).unwrap();
    assert_eq!(iso.view, ViewDirection::Named(NamedView::IsoFrontRight));
}

/// What the settings refuse: unknown fields (`display_style` among them: the field is `visual_style`,
/// #5307), unknown names, a basis that can't be built and a margin out of range.
#[test]
fn view_settings_refuse_what_they_cant_draw() {
    for not_settings in [
        json!({"scael": "1:2"}),
        json!({"view": 3}),
        json!({"view": "Front"}),
        json!({"view": {"direction": [0, 1, 0]}}),
        json!({"view": {"direction": [0, 1, 0], "up": [0, 0, 1], "roll": 1}}),
        json!({"scale": 0.5}),
        json!({"visual_style": "hidden"}),
        json!({"display_style": "visible"}),
        json!({"tangent_edges": "thin"}),
        json!({"reference_margin_mm": "some"}),
        json!({"reference_margin_mm": [1.0]}),
    ] {
        assert!(serde_json::from_value::<ViewSettings>(not_settings.clone()).is_err(), "{not_settings}");
    }
    let refused = [
        json!({"view": {"direction": [0, 0, 0], "up": [0, 0, 1]}}),
        json!({"view": {"direction": [0, 0, 1], "up": [0, 0, -1]}}),
        json!({"reference_shown_percent": -0.001}),
        json!({"reference_shown_percent": 100.001}),
        json!({"reference_margin_mm": -0.001}),
        json!({"reference_margin_mm": 1_000_000.001}),
        json!({"reference_margin_mm": 5, "reference_shown_percent": 5}),
    ];
    for settings in refused {
        let read: ViewSettings = serde_json::from_value(settings.clone()).unwrap();
        assert!(read.validate().is_err(), "{settings}");
    }
    for edge in [json!({"reference_shown_percent": 100.0}), json!({"reference_margin_mm": 1e6}), json!({"reference_margin_mm": 0})] {
        assert!(serde_json::from_value::<ViewSettings>(edge.clone()).unwrap().validate().is_ok(), "{edge}");
    }
    for mm in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(!ReferenceMargin::Mm(mm).in_range(), "{mm}");
    }
    // A saved view's own settings read the same name, and refuse the old one.
    let own: ViewOverrides = serde_json::from_value(json!({"visual_style": "shaded"})).unwrap();
    assert_eq!(own.visual_style, Some(VisualStyle::Shaded));
    assert!(serde_json::from_value::<ViewOverrides>(json!({"display_style": "shaded"})).is_err());
}

#[test]
fn rotated_named_views_preserve_line_of_sight_and_round_trip() {
    for named in NamedView::ALL {
        assert_eq!(ViewDirection::rotated(named, 0.0), ViewDirection::Named(named));
        assert_eq!(ViewDirection::rotated(named, 360.0), ViewDirection::Named(named));
        assert_eq!(ViewDirection::rotated(named, f64::NAN), ViewDirection::Named(named));
        assert_eq!(ViewDirection::Named(named).named_and_angle(), Some((named, 0.0)));
        let base = named.basis();
        let base_dir = base.y.cross(base.x);
        for &(input, expected) in &[(90.0, 90.0), (180.0, 180.0), (270.0, 270.0), (-90.0, 270.0), (35.25, 35.25), (405.0, 45.0)] {
            let rotated = ViewDirection::rotated(named, input);
            assert!(matches!(rotated, ViewDirection::Looking(_)), "{named:?} @ {input}");
            let plane = rotated.basis().unwrap();
            let dir = plane.y.cross(plane.x);
            assert!(dir.dot(base_dir) > 1.0 - 1e-12, "line of sight unchanged for {named:?} @ {input}");
            assert_eq!(rotated.named_and_angle(), Some((named, expected)), "round-trip {named:?} @ {input}");
        }
    }
    // Front turned 90° anticlockwise moves model +X (originally paper right) to paper up.
    let front_90 = ViewDirection::rotated(NamedView::Front, 90.0).basis().unwrap();
    assert!((front_90.y - Vec3::X).len() < 1e-12);
    assert!((front_90.x + Vec3::Z).len() < 1e-12);

    // An arbitrary oblique view or shifted origin is not misclassified as a named view.
    let oblique = ViewDirection::Looking(Looking { direction: [1.0, 2.0, 3.0], up: [0.0, 0.0, 1.0], origin: [0.0, 0.0, 0.0] });
    assert_eq!(oblique.named_and_angle(), None);
    let shifted = ViewDirection::Looking(Looking { direction: [0.0, 1.0, 0.0], up: [0.0, 0.0, 1.0], origin: [10.0, 0.0, 0.0] });
    assert_eq!(shifted.named_and_angle(), None);
}

/// The view from each side of a view and from each of its corners, by name where it has one. Right then left comes back,
/// as do four steps the same way, from every side of the model.
#[test]
fn a_views_sides_and_corners_are_the_views_named_for_them() {
    use NamedView::{Back, Bottom, Front, IsoBackLeft, IsoBackRight, IsoFrontLeft, IsoFrontRight, Left, Right, Top};
    use ProjectedSide as Side;
    let named = ViewDirection::Named;
    let sides = [
        (Front, [Left, Right, Top, Bottom]),
        (Right, [Front, Back, Top, Bottom]),
        (Back, [Right, Left, Top, Bottom]),
        (Left, [Back, Front, Top, Bottom]),
        (Top, [Left, Right, Back, Front]),
        (Bottom, [Left, Right, Front, Back]),
    ];
    // How far each is turned on paper: what is above a right view is the top, with the model's front on its left.
    let turns =
        [[0.0; 4], [0.0, 0.0, 270.0, 90.0], [0.0, 0.0, 180.0, 180.0], [0.0, 0.0, 90.0, 270.0], [270.0, 90.0, 180.0, 0.0], [90.0, 270.0, 0.0, 180.0]];
    for ((from, to), turned) in sides.into_iter().zip(turns) {
        for ((side, to), turned) in Side::ALL.into_iter().zip(to).zip(turned) {
            assert_eq!(named(from).toward(side).unwrap().named_and_angle(), Some((to, turned)), "{side:?} of {from:?}");
        }
        for (there, back) in [(Side::Left, Side::Right), (Side::Above, Side::Below)] {
            assert_eq!(named(from).toward(there).unwrap().toward(back).unwrap(), named(from));
            assert_eq!(named(from).toward(back).unwrap().toward(there).unwrap(), named(from));
            let round = (0..4).fold(named(from), |view, _| view.toward(there).unwrap());
            assert_eq!(round, named(from), "four times {there:?} of {from:?}");
        }
    }
    let corners = [
        (Front, IsoFrontLeft, IsoFrontRight),
        (Right, IsoFrontRight, IsoBackRight),
        (Back, IsoBackRight, IsoBackLeft),
        (Left, IsoBackLeft, IsoFrontLeft),
    ];
    for (from, left, right) in corners {
        assert_eq!((named(from).corner(-1.0, 1.0).unwrap(), named(from).corner(1.0, 1.0).unwrap()), (named(left), named(right)), "{from:?}");
        // From below there is no name, and it looks up.
        let below = named(from).corner(1.0, -1.0).unwrap();
        assert!(matches!(below, ViewDirection::Looking(Looking { direction, .. }) if direction[2] > 0.5) && below.named_and_angle().is_none());
    }
}

/// A side or a corner of a view turned by hand, looking any way, through any point: square to it, with their shared edge in
/// line, through the same point, and back again within rounding.
#[test]
fn the_sides_of_any_view_line_up_with_it_and_come_back() {
    let any = Looking { direction: [1.0, 2.0, 3.0], up: [0.2, 0.1, 1.0], origin: [10.0, -4.0, 2.5] };
    for view in [ViewDirection::Looking(any), ViewDirection::rotated(NamedView::Top, 33.33), ViewDirection::Named(NamedView::IsoBackLeft)] {
        let was = view.basis().unwrap();
        let right = view.toward(ProjectedSide::Right).unwrap().basis().unwrap();
        let above = view.toward(ProjectedSide::Above).unwrap().basis().unwrap();
        assert!((right.y - was.y).len() < 1e-9 && (above.x - was.x).len() < 1e-9);
        assert!((right.x.cross(right.y) - was.x).len() < 1e-9, "it looks from the parent's right");
        assert!((above.x.cross(above.y) - was.y).len() < 1e-9, "it looks from above the parent");
        assert_eq!((right.origin, above.origin), (was.origin, was.origin));
        let back = view.toward(ProjectedSide::Right).unwrap().toward(ProjectedSide::Left).unwrap().basis().unwrap();
        assert!((back.x - was.x).len() < 1e-9 && (back.y - was.y).len() < 1e-9);
        let corner = view.corner(1.0, 1.0).unwrap().basis().unwrap();
        let toward = corner.x.cross(corner.y);
        for axis in [was.x, was.y, was.x.cross(was.y)] {
            assert!((toward.dot(axis) - 1.0 / 3f64.sqrt()).abs() < 1e-9, "as far along each axis of the parent");
        }
    }
    // Turned between two steps, or 0.05° off the front: it keeps its own direction, not the name's.
    for up in [[1e-4, 0.0, 1.0], [0.0, 0.0, 1.0]] {
        let near = ViewDirection::Looking(Looking { direction: [if up[0] == 0.0 { 0.0009 } else { 0.0 }, 1.0, 0.0], up, origin: [0.0; 3] });
        let back = near.toward(ProjectedSide::Right).unwrap().toward(ProjectedSide::Left).unwrap();
        assert!((back.basis().unwrap().x - near.basis().unwrap().x).len() < 1e-12, "{back:?}");
        assert!((back.basis().unwrap().y - near.basis().unwrap().y).len() < 1e-12, "{back:?}");
    }
    let flat = ViewDirection::Looking(Looking { direction: [0.0; 3], up: [0.0, 0.0, 1.0], origin: [0.0; 3] });
    assert!(flat.toward(ProjectedSide::Right).is_err() && flat.corner(1.0, 1.0).is_err());
}
