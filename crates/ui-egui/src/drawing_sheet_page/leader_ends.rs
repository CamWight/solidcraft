//! The grips of the lost leaders of a selected note, balloon, feature control frame or datum feature, and of what a
//! selected placed symbol was on (#36966): a square where each end was last seen, on its red cross. Dragged onto a
//! line of its view it goes onto that, as a dimension's end does ([`super::dimension_grips`]), and the release is
//! its kind's one command ([`Leaders::params`]): one undo step. A leader still found has no grip here. Where the
//! ends are, and what a line gives one, is the engine's ([`LostEnd`](solidcraft_engine::drawing_scene::LostEnd),
//! [`drawing_leader_target_on`]).
use cad_values::Vec2;
use egui::{Color32, CursorIcon, Modifiers, Pos2};
use serde_json::{Value, json};
use solidcraft_engine::{
    cmd::{DrawingAttachView, DrawingPointedLine, drawing_leader_target_on},
    doc::{drawing::RecordKind, ids::encode},
    geom::Vec2Geom,
};

use super::dimension_grips::{back_home, line_under, paint_end, refusal};
use super::grips::{GripSet, Handle, Look, Sheet};
use super::{HOVER_BAND, OnScreen, view_tools};
use crate::{
    SolveApp,
    drawing_workspace::edge_pick::{Picked, RELAYOUT_PX},
};

/// The lost leaders of a record.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Leaders {
    object: u64,
    kind: RecordKind,
    /// Each by its number, and where its end is.
    ends: Vec<(usize, Vec2)>,
    /// Where its view is, for an end dragged over that view's lines: placed once in a drag.
    view: DrawingAttachView,
    dragged: Option<EndDrag>,
}

/// An end on its way to something else.
#[derive(Clone, Debug, PartialEq)]
struct EndDrag {
    /// Its place among `ends`, and where it was.
    end: usize,
    was: Vec2,
    pointer: Vec2,
    over: Option<Over>,
}

/// The line of a view under the end dragged.
#[derive(Clone, Debug, PartialEq)]
struct Over {
    line: Picked,
    /// Where the pointer was when it was looked up.
    asked: Vec2,
    /// What a release here runs, or why the end doesn't go onto this line.
    params: Result<Value, String>,
    /// The point the end goes onto. None for a whole edge.
    onto: Option<Vec2>,
}

impl Leaders {
    /// The lost leaders of `object` as `sheet` draws it. None while its view is drawn out of date, and while
    /// something placed on the sheet is dragged, when they would stay behind.
    pub(super) fn of(sheet: Sheet, object: u64) -> Option<Leaders> {
        if view_tools::dragging_dimension() {
            return None;
        }
        // A hardware callout's own leader stays on the hole its text is read from.
        let own = sheet.drawing.notes.by_id(object).is_some_and(|note| note.hardware.is_some());
        let lost = sheet.lost_ends.iter().filter(|lost| lost.object == object && !sheet.stale.contains(&lost.view));
        let ends: Vec<(usize, Vec2)> = lost.filter(|lost| !own || lost.end > 0).map(|lost| (lost.end, lost.at_mm)).collect();
        let kind = sheet.drawing.record_kind(object)?;
        (!ends.is_empty()).then(|| Leaders { object, kind, ends, view: DrawingAttachView::default(), dragged: None })
    }

    /// What [`Self::command`] takes to put leader `number` onto `pick`.
    fn params(&self, number: usize, pick: Value) -> Value {
        let id = encode(self.object);
        match self.kind {
            RecordKind::Balloon => json!({"balloon": id, "pick": pick}),
            RecordKind::FeatureFrame => json!({"frame": id, "set": {"controls": pick}}),
            RecordKind::DatumFeature => json!({"datum": id, "set": {"controls": pick}}),
            RecordKind::PlacedSymbol => json!({"placement": id, "to": pick}),
            _ => json!({"note": id, "leader": number, "to": pick}),
        }
    }
}

impl GripSet for Leaders {
    /// An end, by its place among them.
    type Grip = usize;

    fn command(&self) -> &'static str {
        match self.kind {
            RecordKind::Balloon => "drawing.balloon.repair",
            RecordKind::FeatureFrame => "drawing.gdt.frame.edit",
            RecordKind::DatumFeature => "drawing.gdt.datum.edit",
            RecordKind::PlacedSymbol => "drawing.symbol.placed.attach",
            _ => "drawing.note.attach",
        }
    }

    fn object(&self) -> u64 {
        self.object
    }

    fn handles(&self, _: OnScreen) -> Vec<Handle<usize>> {
        let handle =
            |(i, (number, at)): (usize, &(usize, Vec2))| Handle { grip: i, at: *at, look: Look::Square, name: format!("leader_end_{number}") };
        self.ends.iter().enumerate().map(handle).collect()
    }

    /// A press on the record itself is its own drag's.
    fn off_handle(&self, _: OnScreen, _: Pos2) -> Option<usize> {
        None
    }

    fn reshape(&self, grip: usize, press: Vec2, by: Vec2, _: Modifiers) -> Leaders {
        let mut live = self.clone();
        if let Some((_, at)) = live.ends.get_mut(grip) {
            let (was, pointer) = (*at, press + by);
            *at = pointer;
            live.dragged = Some(EndDrag { end: grip, was, pointer, over: None });
        }
        live
    }

    /// The line under the end, looked up again once the pointer moved a pixel.
    fn aim(&mut self, app: &mut SolveApp, _: &egui::Context, at: OnScreen, before: &Leaders) {
        let Some((end, was, pointer)) = self.dragged.as_ref().map(|drag| (drag.end, drag.was, drag.pointer)) else { return };
        let Some(number) = self.ends.get(end).map(|(number, _)| *number) else { return };
        let mut place = pointer;
        if back_home(at, was, pointer) {
            place = was;
        } else if let Some((view, line)) = line_under(app, at, pointer) {
            let last = before.dragged.as_ref().and_then(|drag| drag.over.as_ref());
            let same = last.filter(|over| over.line.same(&line) && over.asked.dist(pointer) * at.scale <= RELAYOUT_PX).cloned();
            let over = same.unwrap_or_else(|| {
                let pointed = DrawingPointedLine {
                    view,
                    body: &line.body,
                    index: line.index(),
                    path: &line.path,
                    outline: line.is_outline(),
                    at_mm: pointer,
                    near_mm: HOVER_BAND / at.scale,
                };
                let (params, onto) = match drawing_leader_target_on(&app.session, &self.view, self.object, &pointed) {
                    Ok(target) => (Ok(self.params(number, target.pick)), target.at_mm),
                    Err(why) => (Err(refusal(why)), None),
                };
                Over { line, asked: pointer, params, onto }
            });
            place = over.onto.unwrap_or(pointer);
            if let Some(drag) = &mut self.dragged {
                drag.over = Some(over);
            }
        }
        if let Some((_, at)) = self.ends.get_mut(end) {
            *at = place;
        }
    }

    /// Let go over nothing drawn, over a panel or where it was, the end goes back.
    fn changed(&self, _: &Leaders) -> bool {
        self.dragged.as_ref().is_some_and(|drag| drag.over.is_some())
    }

    fn release(&self) -> Result<Value, String> {
        self.dragged.as_ref().and_then(|drag| drag.over.as_ref()).map_or_else(|| Ok(json!({})), |over| over.params.clone())
    }

    /// The line the end goes onto lit up, and a dashed line from where the end was.
    fn paint_live(&self, painter: &egui::Painter, at: OnScreen, colour: Color32) {
        let Some(drag) = &self.dragged else { return };
        let Some((_, end)) = self.ends.get(drag.end) else { return };
        let onto = drag.over.as_ref().filter(|over| over.params.is_ok()).map(|over| &over.line);
        paint_end(painter, at, drag.was, *end, onto, colour);
    }

    fn cursor(_: usize) -> CursorIcon {
        CursorIcon::Grab
    }

    fn tip(_: usize) -> Option<String> {
        Some(tr!("ui.drawing_leader.tip_end").to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(400))]
        /// Fuzz (#36966): dragged any way, a lost leader's end goes where the pointer does and no other end
        /// moves, and over nothing drawn there is nothing to send. A grip it hasn't got moves nothing.
        #[test]
        fn a_dragged_leader_end_moves_alone(
            ends in proptest::collection::vec((-1e3f64..1e3, -1e3f64..1e3), 1..8),
            pick in 0usize..8,
            press in (-2e3f64..2e3, -2e3f64..2e3),
            by in (-1e6f64..1e6, -1e6f64..1e6),
            kind in proptest::sample::select(vec![
                RecordKind::Note, RecordKind::Balloon, RecordKind::FeatureFrame, RecordKind::DatumFeature, RecordKind::PlacedSymbol,
            ]),
        ) {
            let ends: Vec<(usize, Vec2)> = ends.iter().enumerate().map(|(i, (x, y))| (2 * i, Vec2::new(*x, *y))).collect();
            let set = Leaders { object: 7, kind, ends, view: DrawingAttachView::default(), dragged: None };
            let (end, press, by) = (pick % set.ends.len(), Vec2::new(press.0, press.1), Vec2::new(by.0, by.1));
            let moved = set.reshape(end, press, by, Modifiers::NONE);
            let mut want = set.ends.clone();
            want[end].1 = press + by;
            proptest::prop_assert_eq!(&moved.ends, &want);
            proptest::prop_assert!(!moved.changed(&set));
            proptest::prop_assert_eq!(moved.release(), Ok(json!({})));
            proptest::prop_assert_eq!(Leaders { ends: set.ends.clone(), dragged: None, ..moved }, set.clone());
            proptest::prop_assert_eq!(set.reshape(set.ends.len(), press, by, Modifiers::NONE), set);
        }
    }
}
