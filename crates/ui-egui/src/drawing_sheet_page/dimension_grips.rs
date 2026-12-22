//! A selected dimension's grips on the sheet (#32542): its text, its line, each arrowhead, and each end
//! where it takes hold of what it measures. They sit on the sheet's shared grip path ([`super::grips`]).
//! The text, the line and an arrowhead only show where the dimension's own drag starts: a press on one
//! is left to that drag ([`GripSet::yields`]), which shows the dimension going and snaps it. Where they
//! sit is the engine's: `drawing.dimension.inspect` is asked once for a dimension and a revision
//! ([`read`]), never as the pointer moves.
use cad_geom::polyline::polyline_point_at;
use cad_values::{Vec2, Vec3};
use egui::{Color32, CursorIcon, Modifiers, Pos2};
use serde_json::{Value, json};
use solidcraft_engine::{
    Sel,
    doc::{drawing::Drawing, ids::encode},
    geom::{Aabb2, prelude::*},
};

use super::grips::{GRAB_PX, GripSet, Handle, Look, Sheet};
use super::{OnScreen, view_tools};
use crate::{SolveApp, drawing_workspace};

/// How far two of its grips are apart on screen at least: nearer, the one that matters less isn't shown.
const APART_PX: f64 = 1.5 * GRAB_PX as f64;
/// How long its line is on screen at least for more than its ends' grips to show. Under it the text and
/// the line still drag by a press on them.
const ROOMY_PX: f64 = 60.0;
/// How far behind its arrowhead's tip an arrow's grip sits on screen: clear of an end's grip at the tip.
const ARROW_BACK_PX: f64 = 14.0;

/// Where a dimension's parts are on its sheet, in paper millimetres, as of a revision.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Dimension {
    object: u64,
    revision: u64,
    /// Each reference where it is taken hold of, by the slot that names it.
    ends: Vec<(Value, Vec2)>,
    /// Each arrowhead's tip and the way it points.
    arrows: Vec<(Vec2, Vec2)>,
    /// The box round each of its texts: a chain has one for each member.
    texts: Vec<Aabb2>,
    /// Where its line's grip sits, clear of its texts, and how long that line is.
    line: Option<(Vec2, f64)>,
}

fn point(value: &Value) -> Option<Vec2> {
    serde_json::from_value::<[f64; 2]>(value.clone()).ok().map(Vec2::from)
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

impl Dimension {
    /// What `layout` (an inspect's) says of dimension `object`; nothing of one that isn't laid out.
    fn from_layout(object: u64, revision: u64, layout: &Value) -> Dimension {
        let texts: Vec<Aabb2> = list(&layout["text_boxes"])
            .filter_map(|corners| {
                let corners: Vec<Vec2> = list(corners).filter_map(point).collect();
                (corners.len() == 4).then(|| corners.iter().fold(Aabb2::EMPTY, |all, p| all.union(&Aabb2 { min: *p, max: *p })))
            })
            .collect();
        let ends = list(&layout["ends"]).filter_map(|end| Some((end["slot"].clone(), point(&end["at"])?))).collect();
        let arrows = list(&layout["arrows"]).filter_map(|arrow| Some((point(&arrow["tip"])?, point(&arrow["points"])?))).collect();
        let lines: Vec<Vec<Vec2>> = list(&layout["dimension_lines"]).map(|line| list(line).filter_map(point).collect()).collect();
        let line = line_grip(&lines, &texts);
        Dimension { object, revision, ends, arrows, texts, line }
    }

    /// Dimension `object`'s grips, once [`keep`] has read them. None off the sheet that draws it, while
    /// its view is drawn out of date, and while the dimension itself is dragged, when they would stay behind.
    pub(super) fn of(app: &SolveApp, sheet: Sheet, object: u64) -> Option<Dimension> {
        let kept = kept(app, object)?;
        let view = sheet.drawing.dimension(object)?.view;
        let drawn = !sheet.stale.contains(&view) && sheet.objects.iter().any(|one| one.object == object);
        (drawn && !view_tools::dragging_dimension()).then(|| kept.clone())
    }

    /// Whether `point` on paper is on one of its texts, within `band`.
    pub(super) fn over_text(&self, point: Vec2, band: f64) -> bool {
        self.texts.iter().any(|text| text.inflated(band).contains(point))
    }
}

/// Where the grip of a dimension's longest line sits: a quarter of the way along, or as near as that is
/// clear of its `texts`; and how far apart the line's ends are.
fn line_grip(lines: &[Vec<Vec2>], texts: &[Aabb2]) -> Option<(Vec2, f64)> {
    let span = |line: &[Vec2]| line.first().zip(line.last()).map_or(0.0, |(a, b)| a.dist(*b));
    let line = lines.iter().max_by(|a, b| span(a).total_cmp(&span(b)))?;
    let points: Vec<Vec3> = line.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
    let along = |t: f64| polyline_point_at(&points, t).map(|p| Vec2::new(p.x, p.y));
    let clear = |p: &Vec2| !texts.iter().any(|text| text.contains(*p));
    [0.25, 0.75, 0.1, 0.9].into_iter().filter_map(along).find(clear).map(|p| (p, span(line)))
}

fn kept(app: &SolveApp, object: u64) -> Option<&Dimension> {
    app.drawing_workspace.page.dimension.as_ref().filter(|kept| kept.object == object && kept.revision == app.session.revision)
}

/// Whether `point` on paper is on dimension `object`'s text, within `band`, as it was last [`read`].
pub(super) fn over_kept_text(app: &SolveApp, object: u64, point: Vec2, band: f64) -> bool {
    kept(app, object).is_some_and(|kept| kept.over_text(point, band))
}

/// Dimension `object` as the sheet draws it now: asked of the engine once for each revision, and kept
/// while nothing else is asked for.
pub(super) fn read(app: &mut SolveApp, object: u64) -> &Dimension {
    let revision = app.session.revision;
    let kept = app.drawing_workspace.page.dimension.take().filter(|kept| kept.object == object && kept.revision == revision);
    let now = kept.unwrap_or_else(|| {
        #[cfg(test)]
        view_tools::inspects::count();
        let read = app.run("drawing.dimension.inspect", json!({"dimension": encode(object)})).unwrap_or_default();
        Dimension::from_layout(object, revision, &read["layout"])
    });
    app.drawing_workspace.page.dimension.insert(now)
}

/// Reads the dimension selected alone for its grips, when it shows them: not with the Dimension tool in
/// hand, nor while its view is drawn out of date.
pub(super) fn keep(app: &mut SolveApp, drawing: &Drawing, stale: &[u64]) {
    let [Sel::Drawing { drawing: on, object }] = app.session.selection.as_slice() else { return };
    let (on, object) = (*on, *object);
    let shown = on == drawing.id && drawing.dimension(object).is_some_and(|dimension| !stale.contains(&dimension.view));
    if shown && !drawing_workspace::placing_dimension(app) {
        read(app, object);
    }
}

/// A grip, by its place among the dimension's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Grip {
    Text(usize),
    End(usize),
    Arrow(usize),
    Line,
}

impl GripSet for Dimension {
    type Grip = Grip;

    fn command(&self) -> &'static str {
        "drawing.dimension.attach"
    }

    fn object(&self) -> u64 {
        self.object
    }

    /// A see-through dot on each text, a square on each end, a diamond on each arrowhead and a round one
    /// on the line, in that order: one too near one before it isn't shown. Only the ends of a dimension
    /// drawn small.
    fn handles(&self, at: OnScreen) -> Vec<Handle<Grip>> {
        let handle = |grip, at, look, name| Handle { grip, at, look, name };
        let ends = (self.ends.iter().enumerate()).map(|(i, (_, p))| handle(Grip::End(i), *p, Look::Square, format!("dimension_end_{i}")));
        let roomy = self.line.is_some_and(|(_, span)| span * at.scale >= ROOMY_PX);
        let texts = (self.texts.iter().enumerate()).map(|(i, text)| handle(Grip::Text(i), text.center(), Look::Clear, format!("dimension_text_{i}")));
        let back = ARROW_BACK_PX / at.scale;
        let arrows = (self.arrows.iter().enumerate())
            .map(|(i, (tip, way))| handle(Grip::Arrow(i), *tip - *way * back, Look::Diamond, format!("dimension_arrow_{i}")));
        let line = self.line.iter().map(|(p, _)| handle(Grip::Line, *p, Look::Round, "dimension_line".to_owned()));
        let mut shown: Vec<Handle<Grip>> = Vec::new();
        for one in texts.filter(|_| roomy).chain(ends).chain(arrows.chain(line).filter(|_| roomy)) {
            if shown.iter().all(|other| other.at.dist(one.at) * at.scale >= APART_PX) {
                shown.push(one);
            }
        }
        shown
    }

    /// A press on its line or its text off a grip is its own drag's already.
    fn off_handle(&self, _: OnScreen, _: Pos2) -> Option<Grip> {
        None
    }

    /// Every press on it is the dimension's own drag's.
    fn yields(&self, _: Grip) -> bool {
        true
    }

    fn reshape(&self, _: Grip, _: Vec2, _: Vec2, _: Modifiers) -> Dimension {
        self.clone()
    }

    fn release(&self) -> Result<Value, String> {
        Ok(json!({}))
    }

    fn paint_live(&self, _: &egui::Painter, _: OnScreen, _: Color32) {}

    fn cursor(grip: Grip) -> CursorIcon {
        match grip {
            Grip::Text(_) | Grip::Line | Grip::Arrow(_) => CursorIcon::Move,
            Grip::End(_) => CursorIcon::Grab,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::grips::grip_at;
    use super::*;

    /// A 100 mm dimension 20 mm above what it measures, its text on the middle of its line.
    fn linear() -> Dimension {
        let layout = json!({
            "ends": [{"slot": "a", "at": [0.0, 0.0]}, {"slot": "b", "at": [100.0, 0.0]}],
            "arrows": [{"tip": [0.0, 20.0], "points": [-1.0, 0.0]}, {"tip": [100.0, 20.0], "points": [1.0, 0.0]}],
            "dimension_lines": [[[0.0, 20.0], [100.0, 20.0]]],
            "text_boxes": [[[45.0, 21.0], [55.0, 21.0], [55.0, 25.0], [45.0, 25.0]]],
        });
        Dimension::from_layout(7, 1, &layout)
    }

    fn grips(d: &Dimension, scale: f64) -> Vec<Grip> {
        d.handles(OnScreen { scale, ..OnScreen::for_test() }).into_iter().map(|h| h.grip).collect()
    }

    /// Text, ends, arrowheads and line where there is room; drawn small, only the ends; and of two ends
    /// drawn on top of each other, the first.
    #[test]
    fn a_dimensions_grips_make_way_for_each_other_as_it_is_drawn_smaller() {
        let d = linear();
        assert_eq!(grips(&d, 2.0), [Grip::Text(0), Grip::End(0), Grip::End(1), Grip::Arrow(0), Grip::Arrow(1), Grip::Line]);
        assert_eq!(grips(&d, 0.5), [Grip::End(0), Grip::End(1)], "50 points long");
        assert_eq!(grips(&d, 0.05), [Grip::End(0)], "5 points long");
        assert_eq!(d.line, Some((Vec2::new(25.0, 20.0), 100.0)));
    }

    /// The line's grip leaves the quarter where a text sits on it, and a dimension that isn't laid out
    /// has no grips.
    #[test]
    fn the_line_grip_keeps_off_the_text() {
        let line = vec![vec![Vec2::ZERO, Vec2::new(100.0, 0.0)]];
        let text = |x: f64| Aabb2 { min: Vec2::new(x - 5.0, -2.0), max: Vec2::new(x + 5.0, 2.0) };
        assert_eq!(line_grip(&line, &[text(50.0)]).unwrap().0, Vec2::new(25.0, 0.0));
        assert_eq!(line_grip(&line, &[text(25.0)]).unwrap().0, Vec2::new(75.0, 0.0));
        assert_eq!(line_grip(&line, &[Aabb2 { min: Vec2::new(-1.0, -1.0), max: Vec2::new(101.0, 1.0) }]), None);
        assert!(Dimension::from_layout(7, 1, &Value::Null).handles(OnScreen::for_test()).is_empty());
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(400))]
        /// Fuzz (#32542): whatever the layout and the zoom, no two grips shown are on top of each other,
        /// and a press takes the nearest one in reach or none.
        #[test]
        fn grips_keep_apart_and_a_press_takes_the_nearest(
            ends in proptest::collection::vec((-1e3f64..1e3, -1e3f64..1e3), 0..8),
            line in proptest::collection::vec((-1e3f64..1e3, -1e3f64..1e3), 0..5),
            texts in proptest::collection::vec((-1e3f64..1e3, -1e3f64..1e3), 0..4),
            scale in 0.1f64..8.0,
            press in (-2e3f32..2e3, -2e3f32..2e3),
        ) {
            let boxes: Vec<_> = texts.iter().map(|(x, y)| [[*x, *y], [x + 9.0, *y], [x + 9.0, y + 3.0], [*x, y + 3.0]]).collect();
            let layout = json!({
                "ends": ends.iter().map(|(x, y)| json!({"slot": "a", "at": [x, y]})).collect::<Vec<_>>(),
                "arrows": line.iter().map(|(x, y)| json!({"tip": [x, y], "points": [1.0, 0.0]})).collect::<Vec<_>>(),
                "dimension_lines": [line.iter().map(|(x, y)| [*x, *y]).collect::<Vec<_>>()],
                "text_boxes": boxes,
            });
            let d = Dimension::from_layout(7, 1, &layout);
            let at = OnScreen { scale, ..OnScreen::for_test() };
            let handles = d.handles(at);
            for (i, one) in handles.iter().enumerate() {
                for other in &handles[..i] {
                    proptest::prop_assert!(one.at.dist(other.at) * at.scale >= APART_PX);
                }
            }
            let press = Pos2::new(press.0, press.1);
            let nearest = handles.iter().map(|h| at.screen(h.at).distance(press)).fold(f32::INFINITY, f32::min);
            match grip_at(&d, at, press) {
                Some(grip) => {
                    let taken = handles.iter().find(|h| h.grip == grip).unwrap();
                    proptest::prop_assert!(at.screen(taken.at).distance(press) <= nearest + 1e-3);
                }
                None => proptest::prop_assert!(nearest > GRAB_PX - 1e-3),
            }
        }
    }
}
