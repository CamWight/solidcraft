//! The frame of the view Edit View is open on (#38702). A drag of a corner scales the view about its middle, so views
//! lined up with it stay lined up. The scale snaps to the nearest listed one; with the suppress-snap keys held it is any
//! scale, to two figures. While a corner drags, the frame shows the new size and a bubble the scale, and the view's lines
//! stay as they are. The release puts the scale among Edit View's changes, which OK or Cancel then ends.
use cad_values::Vec2;
use egui::{Color32, CursorIcon, Modifiers, Pos2, Stroke};
use serde_json::{Value, json};
use solidcraft_engine::doc::drawing::view::ViewKind;
use solidcraft_engine::geom::drawing_view::Scale;
use solidcraft_engine::geom::paper::ObjectKind;
use solidcraft_engine::geom::{Aabb2, Similarity2};

use super::OnScreen;
use super::grips::{GripSet, Handle, Look, Sheet};
use crate::SolveApp;
use crate::drawing_workspace::view_draft;

/// How far the frame stands off the view's lines (screen points), so its corners cover none of them.
const GAP_PX: f64 = 8.0;

/// The view Edit View is open on, as its corners have it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Frame {
    view: u64,
    /// The view's middle on the sheet: what it scales about.
    middle: Vec2,
    /// The box round its lines, as the sheet draws it now.
    drawn: Aabb2,
    /// The scale the sheet draws it at.
    kept: Scale,
    /// How much larger the frame is than `drawn`.
    factor: f64,
    /// The scale a release sets, or why there is none that size.
    scale: Result<Scale, String>,
}

/// A corner, counted anticlockwise from the bottom left.
pub(super) type Corner = usize;

impl Frame {
    /// None without Edit View, and for a view with grips of its own (a section's line, a detail's region) or that only
    /// follows another; also while the view is drawn out of date, when its box would be the old one.
    pub(super) fn of(app: &SolveApp, sheet: Sheet) -> Option<Frame> {
        let view = view_draft::edited(app)?;
        let kind = &sheet.drawing.view(view)?.kind;
        if sheet.stale.contains(&view) || !matches!(kind, ViewKind::Base { .. } | ViewKind::Projected { .. } | ViewKind::Flat { .. }) {
            return None;
        }
        let drawn = sheet.objects.iter().find(|one| one.object == view && one.kind == ObjectKind::View)?.bounds_mm;
        let kept = sheet.drawing.resolve_view(view).ok()?.scale.value;
        let middle = sheet.drawing.view_centre(view).ok()?;
        (!drawn.is_empty()).then_some(Frame { view, middle, drawn, kept, factor: 1.0, scale: Ok(kept) })
    }

    fn corners(&self, at: OnScreen) -> [Vec2; 4] {
        let sized = |p: Vec2| Similarity2::new(self.factor, 0.0, Vec2::ZERO).map_or(p, |change| self.middle + change.apply(p - self.middle));
        let Aabb2 { min, max } = Aabb2 { min: sized(self.drawn.min), max: sized(self.drawn.max) }.inflated(GAP_PX / at.scale);
        [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)]
    }

    /// The frame at the scale its size asks for: the nearest listed one, or any to two figures when `free`.
    fn scaled(&self, free: bool) -> Frame {
        let asked = self.kept.factor() * self.factor;
        let scale = if free { Scale::to_two_figures(asked) } else { Scale::nearest_preset(asked) };
        match scale {
            // The same size as now, however it is written, stays as it is written.
            Ok(scale) if scale.factor() == self.kept.factor() => Frame { factor: 1.0, scale: Ok(self.kept), ..self.clone() },
            Ok(scale) => Frame { factor: scale.factor() / self.kept.factor(), scale: Ok(scale), ..self.clone() },
            Err(why) => Frame { scale: Err(why.to_string()), ..self.clone() },
        }
    }
}

impl GripSet for Frame {
    type Grip = Corner;

    fn command(&self) -> &'static str {
        "drawing.view.edit"
    }

    fn object(&self) -> u64 {
        self.view
    }

    fn handles(&self, at: OnScreen) -> Vec<Handle<Corner>> {
        let corner = |(grip, at)| Handle { grip, at, look: Look::Square, name: format!("view_corner_{grip}") };
        self.corners(at).into_iter().enumerate().map(corner).collect()
    }

    fn off_handle(&self, _: OnScreen, _: Pos2) -> Option<Corner> {
        None
    }

    fn reshape(&self, _: Corner, press: Vec2, by: Vec2, _: Modifiers) -> Frame {
        // A pointer on the middle has no size to give: the frame stays.
        let stretch = cad_geom::vec_geom::scale_and_turn_about(self.middle, press, press + by).map_or(1.0, |(stretch, _)| stretch);
        Frame { factor: self.factor * stretch, ..self.clone() }
    }

    fn land(&mut self, app: &mut SolveApp, _: OnScreen, _: Corner, _: Vec2, held: Modifiers, _: bool) {
        *self = self.scaled(crate::prefs::suppress_sketch_snap_held(app, held));
    }

    fn release(&self) -> Result<Value, String> {
        self.scale.as_ref().map(|scale| json!({"scale": scale})).map_err(Clone::clone)
    }

    fn stays(&self, app: &SolveApp) -> bool {
        view_draft::edited(app) == Some(self.view)
    }

    fn keep(&self, app: &mut SolveApp, params: Value) -> Result<(), String> {
        let Value::Object(set) = params else { return Ok(()) };
        view_draft::set(app, set)
    }

    fn says(&self) -> Option<String> {
        self.scale.as_ref().ok().map(ToString::to_string)
    }

    fn paint_at_rest(&self) -> bool {
        true
    }

    fn paint_live(&self, painter: &egui::Painter, at: OnScreen, colour: Color32) {
        painter.add(egui::Shape::closed_line(self.corners(at).map(|corner| at.screen(corner)).to_vec(), Stroke::new(1.0, colour)));
    }

    fn cursor(corner: Corner) -> CursorIcon {
        if corner.is_multiple_of(2) { CursorIcon::ResizeNeSw } else { CursorIcon::ResizeNwSe }
    }
}

#[cfg(test)]
mod tests {
    use cad_geom::random_shapes::Rng;
    use solidcraft_engine::geom::prelude::*;

    use super::*;

    /// A view at 1:2 with its middle at (140, 180), 50 mm wide and 10 mm high on the sheet.
    fn frame() -> Frame {
        let kept = Scale::new(1.0, 2.0).unwrap();
        let drawn = Aabb2 { min: Vec2::new(115.0, 175.0), max: Vec2::new(165.0, 185.0) };
        Frame { view: 7, middle: Vec2::new(140.0, 180.0), drawn, kept, factor: 1.0, scale: Ok(kept) }
    }

    /// `frame` with `corner` dragged until it is `times` as far from the middle.
    fn dragged(frame: &Frame, corner: Corner, times: f64, free: bool) -> Frame {
        let press = frame.corners(OnScreen::for_test())[corner];
        frame.reshape(corner, press, (press - frame.middle) * (times - 1.0), Modifiers::NONE).scaled(free)
    }

    #[test]
    fn a_corner_snaps_to_the_listed_scales_and_the_middle_stays() {
        let (frame, at) = (frame(), OnScreen::for_test());
        for corner in 0..4 {
            for (times, scale) in [(1.9, "1:1"), (0.7, "1:3"), (1.05, "1:2"), (9.0, "5:1"), (1e6, "50:1"), (1e-4, "1:10000")] {
                let live = dragged(&frame, corner, times, false);
                assert_eq!((live.release().unwrap(), live.says()), (json!({"scale": scale}), Some(scale.to_owned())), "{times} of corner {corner}");
                let [low, _, high, _] = live.corners(at);
                assert!((low.lerp(high, 0.5) - frame.middle).len() < 1e-9, "{live:?}");
            }
            assert_eq!(dragged(&frame, corner, 1.05, false), frame, "the same scale is no change");
        }
        // At 1:1 the frame is where the view's lines will be, with the same gap.
        assert_eq!(dragged(&frame, 2, 1.9, false).corners(at)[2], Vec2::new(198.0, 198.0));
    }

    #[test]
    fn without_snapping_a_corner_gives_any_scale_to_two_figures_up_to_the_limits() {
        for (times, scale) in [(1.9, "1:1.1"), (2.6, "1.3:1"), (0.1, "1:20"), (1.0, "1:2")] {
            assert_eq!(dragged(&frame(), 0, times, true).release(), Ok(json!({"scale": scale})), "{times}");
        }
        for times in [1e4, 1e-6] {
            let live = dragged(&frame(), 0, times, true);
            assert!(live.release().is_err() && live.says().is_none(), "{live:?}");
        }
        let onto = frame().reshape(0, Vec2::new(107.0, 167.0), Vec2::new(33.0, 13.0), Modifiers::NONE);
        assert_eq!(onto, frame(), "the pointer on the middle");
    }

    /// Fuzz, from a fixed seed: any corner pressed anywhere and dragged any way gives a scale the drawing takes, or none.
    #[test]
    fn any_drag_of_a_corner_gives_a_scale_the_drawing_takes() {
        let mut rng = Rng::new(38702);
        let mut taken = 0;
        for case in 0..4000 {
            let mut between = |lo: f64, hi: f64| lo + (hi - lo) * rng.unit();
            let (press, far) = (Vec2::new(between(-100.0, 400.0), between(-100.0, 400.0)), Vec2::new(between(-1e9, 1e9), between(-1e9, 1e9)));
            // Every other drag stays about the sheet.
            let by = if case % 2 == 0 { far } else { far * 5e-7 };
            let (corner, free) = (rng.below(4), rng.chance(0.5));
            let live = frame().reshape(corner, press, by, Modifiers::NONE).scaled(free);
            assert!(live.factor.is_finite(), "case {case}");
            match live.release() {
                Ok(params) => {
                    assert!(params["scale"].as_str().unwrap().parse::<Scale>().is_ok(), "case {case}: {params}");
                    taken += 1;
                }
                Err(_) => assert!(free, "case {case}: a listed scale is always there"),
            }
        }
        assert!(taken >= 2000, "only {taken} drags gave a scale");
    }
}
