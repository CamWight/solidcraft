//! A selected dimension's grips on the sheet (#32542): its text, its line, each arrowhead, and each end
//! where it takes hold of what it measures. They sit on the sheet's shared grip path ([`super::grips`]).
//! The text, the line and an arrowhead only show where the dimension's own drag starts: a press on one
//! is left to that drag ([`GripSet::yields`]), which shows the dimension going and snaps it. An end drags
//! onto another line of its view ([`EndDrag`]): what it would go onto lights up, once the pointer rests the
//! new value shows beside it, and the release is one `drawing.dimension.attach`. Where the grips sit is
//! the engine's: `drawing.dimension.inspect` is asked once for a dimension and a revision ([`read`]),
//! never as the pointer moves. A right-click on an end offers Re-attach End, which carries it with no button
//! down ([`super::grips::carry_end`]).
use cad_geom::polyline::polyline_point_at;
use cad_values::{Vec2, Vec3};
use egui::{Align2, Color32, CursorIcon, FontId, Modifiers, Pos2, Stroke, vec2};
use serde_json::{Value, json};
use solidcraft_engine::{
    Sel,
    cmd::{DrawingAttachView, DrawingNoAttach, DrawingPointedLine, drawing_attach_preview, drawing_attach_target_on},
    doc::{drawing::Drawing, ids::encode},
    geom::{Aabb2, prelude::*},
};
use solidcraft_theme::Tokens;

use super::grips::{GRAB_PX, GripSet, Handle, Look, Sheet};
use super::{HOVER_BAND, OnScreen, view_tools};
use crate::{
    SolveApp,
    drawing_workspace::{
        self,
        edge_pick::{self, Picked, RELAYOUT_PX},
    },
};

/// How far two of its grips are apart on screen at least: nearer, the one that matters less isn't shown.
const APART_PX: f64 = 1.5 * GRAB_PX as f64;
/// How long its line is on screen at least for more than its ends' grips to show. Under it the text and
/// the line still drag by a press on them.
const ROOMY_PX: f64 = 60.0;
/// How far behind its arrowhead's tip an arrow's grip sits on screen: clear of an end's grip at the tip.
const ARROW_BACK_PX: f64 = 14.0;
/// How long the pointer rests on a line before the value the dimension would read there is worked out,
/// in seconds.
const REST_S: f64 = 0.1;

/// One of a dimension's arrowheads.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Arrow {
    tip: Vec2,
    /// The way it points.
    way: Vec2,
    /// Which end of its line it is, whose style it is drawn in: 0 the first, 1 the second.
    end: Option<usize>,
}

impl Arrow {
    /// What an inspect says of one arrowhead.
    fn read(arrow: &Value) -> Option<Arrow> {
        let end = ["first", "second"].iter().position(|end| arrow["end"] == *end);
        Some(Arrow { tip: point(&arrow["tip"])?, way: point(&arrow["points"])?, end })
    }

    /// Where its grip sits: behind its tip, on its line.
    fn grip(&self, scale: f64) -> Vec2 {
        self.tip - self.way * (ARROW_BACK_PX / scale)
    }
}

/// Where a dimension's parts are on its sheet, in paper millimetres, as of a revision.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Dimension {
    object: u64,
    revision: u64,
    /// Each reference where it is taken hold of, by the slot that names it.
    ends: Vec<(Value, Vec2)>,
    arrows: Vec<Arrow>,
    /// The box round each of its texts: a chain has one for each member.
    texts: Vec<Aabb2>,
    /// Which of a chain's or a set's members each of `texts` is the number of.
    members: Vec<Option<usize>>,
    /// Where its line's grip sits, clear of its texts, and how long that line is.
    line: Option<(Vec2, f64)>,
    /// Where its view is, for its ends dragged over that view's lines: placed once for a revision.
    view: DrawingAttachView,
    /// Which of its ends is dragged, and where to.
    dragged: Option<EndDrag>,
}

/// An end on its way to something else.
#[derive(Clone, Debug, PartialEq)]
struct EndDrag {
    /// Its place among the dimension's ends, and where it was.
    end: usize,
    was: Vec2,
    pointer: Vec2,
    over: Option<Over>,
}

/// The line of a view under the end dragged.
#[derive(Clone, Debug, PartialEq)]
struct Over {
    line: Picked,
    /// Where the pointer was when it was looked up, and since when it has rested there, in seconds.
    asked: Vec2,
    since: f64,
    /// The attach a release here runs, or why the end doesn't go onto this line.
    params: Result<Value, String>,
    /// The point the end goes onto. None for a whole edge or face.
    onto: Option<Vec2>,
    /// What the dimension would read, once the pointer rested, or why the drawing refuses it.
    reads: Option<Result<String, String>>,
}

impl Over {
    /// The line `on` (a view's) under the pointer at `pointer`, for the end of `dimension` that `slot` names.
    fn read(app: &SolveApp, at: OnScreen, dimension: &Dimension, slot: &Value, on: (u64, Picked), pointer: Vec2, now: f64) -> Over {
        let (view, line) = on;
        let pointed = DrawingPointedLine {
            view,
            body: &line.body,
            index: line.index(),
            path: &line.path,
            outline: line.is_outline(),
            at_mm: pointer,
            near_mm: HOVER_BAND / at.scale,
        };
        let (params, onto) = match drawing_attach_target_on(&app.session, &dimension.view, dimension.object, slot, &pointed) {
            Ok(target) => (Ok(json!({"dimension": encode(dimension.object), "slot": slot, "pick": target.pick})), target.at_mm),
            Err(why) => (Err(refusal(why)), None),
        };
        Over { line, asked: pointer, since: now, params, onto, reads: None }
    }
}

/// Why a drawing's end dropped on a line goes onto nothing, for the status line: a dimension's, or a note's or a
/// balloon's leader's.
pub(super) fn refusal(why: DrawingNoAttach) -> String {
    match why {
        DrawingNoAttach::OtherView => tr!("ui.drawing_dimension.drop_other_view"),
        DrawingNoAttach::Point => tr!("ui.drawing_dimension.drop_point"),
        DrawingNoAttach::Edge => tr!("ui.drawing_dimension.drop_edge"),
        DrawingNoAttach::Outline => tr!("ui.drawing_dimension.drop_outline"),
        DrawingNoAttach::FlatFace => tr!("ui.drawing_dimension.drop_flat_face"),
        DrawingNoAttach::OwnPart => tr!("ui.drawing_leader.drop_own_part"),
        DrawingNoAttach::Gone => tr!("ui.drawing_dimension.drop_gone"),
    }
    .to_string()
}

/// Whether an end dragged from `was` is back there, within the hover band: a hesitant press changes nothing.
pub(super) fn back_home(at: OnScreen, was: Vec2, pointer: Vec2) -> bool {
    pointer.dist(was) * at.scale <= HOVER_BAND
}

/// The line of a view under an end dragged to `pointer`, and that view. None over a panel: the line hidden
/// under it is nothing to go onto.
pub(super) fn line_under(app: &mut SolveApp, at: OnScreen, pointer: Vec2) -> Option<(u64, Picked)> {
    if crate::shell::covered(app, at.screen(pointer)) {
        return None;
    }
    let sheet = super::active_sheet(app)?;
    edge_pick::hovered(app, at, sheet, pointer, HOVER_BAND / at.scale, true)
}

/// An end dragged from `was` to `end`: a dashed line between them, and `onto`, the line it goes onto, lit up.
pub(super) fn paint_end(painter: &egui::Painter, at: OnScreen, was: Vec2, end: Vec2, onto: Option<&Picked>, colour: Color32) {
    let tk = Tokens::get();
    painter.extend(egui::Shape::dashed_line(&[at.screen(was), at.screen(end)], Stroke::new(1.5, colour), tk.space_8, tk.space_4));
    if let Some(line) = onto {
        edge_pick::paint_pick(painter, at, line.shape, &line.stroke);
    }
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
        let (texts, members): (Vec<Aabb2>, Vec<Option<usize>>) = list(&layout["text_boxes"])
            .enumerate()
            .filter_map(|(n, corners)| {
                let corners: Vec<Vec2> = list(corners).filter_map(point).collect();
                let member = layout["text_members"][n].as_u64().and_then(|member| usize::try_from(member).ok());
                (corners.len() == 4).then(|| (corners.iter().fold(Aabb2::EMPTY, |all, p| all.union(&Aabb2 { min: *p, max: *p })), member))
            })
            .unzip();
        let ends = list(&layout["ends"]).filter_map(|end| Some((end["slot"].clone(), point(&end["at"])?))).collect();
        let arrows = list(&layout["arrows"]).filter_map(Arrow::read).collect();
        let lines: Vec<Vec<Vec2>> = list(&layout["dimension_lines"]).map(|line| list(line).filter_map(point).collect()).collect();
        let line = line_grip(&lines, &texts);
        Dimension { object, revision, ends, arrows, texts, members, line, view: DrawingAttachView::default(), dragged: None }
    }

    /// Dimension `object`'s grips, once [`keep`] has read them. None off the sheet that draws it, while
    /// its view is drawn out of date, and while the dimension itself is dragged, when they would stay behind.
    pub(super) fn of(app: &SolveApp, sheet: Sheet, object: u64) -> Option<Dimension> {
        let kept = kept(app, object)?;
        let view = sheet.drawing.dimension(object)?.view;
        let drawn = !sheet.stale.contains(&view) && sheet.objects.iter().any(|one| one.object == object);
        (drawn && !view_tools::dragging_dimension()).then(|| kept.clone())
    }

    /// The end of its line whose arrowhead, or that arrowhead's grip, is at `screen`: the nearest in reach
    /// of a press. None on one of its texts, which a double-click edits.
    fn arrow_end_at(&self, at: OnScreen, screen: Pos2) -> Option<usize> {
        let p = at.paper(screen);
        let away = |arrow: &Arrow| arrow.tip.dist(p).min(arrow.grip(at.scale).dist(p));
        let nearest = self.arrows.iter().min_by(|a, b| away(a).total_cmp(&away(b)))?;
        (away(nearest) * at.scale <= f64::from(GRAB_PX) && !self.over_text(p, 0.0)).then_some(nearest.end)?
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

/// Dimension `object` as it was last [`read`], and where its end `end` is.
pub(super) fn held(app: &SolveApp, object: u64, end: usize) -> Option<(Dimension, Vec2)> {
    let kept = kept(app, object)?;
    Some((kept.clone(), kept.ends.get(end)?.1))
}

/// Whether `point` on paper is on dimension `object`'s text, within `band`, as it was last [`read`].
pub(super) fn over_kept_text(app: &SolveApp, object: u64, point: Vec2, band: f64) -> bool {
    kept(app, object).is_some_and(|kept| kept.over_text(point, band))
}

/// How many arrowheads dimension `object` was last [`read`] with, whatever their styles. None when another
/// was read since, or none was.
pub(crate) fn arrows_read(app: &SolveApp, object: u64) -> Option<usize> {
    app.drawing_workspace.page.dimension.as_ref().filter(|kept| kept.object == object).map(|kept| kept.arrows.len())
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
/// hand, nor while its view is drawn out of date, nor while something placed on the sheet is dragged: a
/// dimension dragged hides its grips ([`Dimension::of`]), and the frame that picks it up has enough to do.
pub(super) fn keep(app: &mut SolveApp, drawing: &Drawing, stale: &[u64]) {
    if view_tools::dragging_dimension() {
        return;
    }
    let [Sel::Drawing { drawing: on, object }] = app.session.selection.as_slice() else { return };
    let (on, object) = (*on, *object);
    let shown = on == drawing.id && drawing.dimension(object).is_some_and(|dimension| !stale.contains(&dimension.view));
    if shown && !drawing_workspace::placing_dimension(app) {
        read(app, object);
    }
}

/// A double-click at `screen` on an arrowhead of the dimension selected alone: the menu of that end's
/// style opens there. False when no arrowhead of one is there.
pub(super) fn open_end_styles_at(app: &mut SolveApp, at: OnScreen, sheet: Sheet, screen: Pos2) -> bool {
    let [Sel::Drawing { drawing, object }] = app.session.selection.as_slice() else { return false };
    let (drawing, object) = (*drawing, *object);
    let end = (drawing == sheet.drawing.id).then(|| Dimension::of(app, sheet, object)).flatten().and_then(|d| d.arrow_end_at(at, screen));
    end.is_some_and(|end| drawing_workspace::open_end_styles(app, object, end, screen))
}

/// The number under `point` on paper, within `band`, of the chain or the set selected alone: that dimension,
/// and which of its members the number is. Asks the engine where they are at most once a revision ([`read`]).
pub(super) fn member_at(app: &mut SolveApp, point: Vec2, band: f64) -> Option<(u64, usize)> {
    let [Sel::Drawing { object, .. }] = app.session.selection.as_slice() else { return None };
    let object = *object;
    app.session.drawing("drawing.inspect").ok()?.dimension(object)?.kind.set()?;
    let kept = read(app, object);
    let on = kept.texts.iter().zip(&kept.members).find(|(text, _)| text.inflated(band).contains(point))?;
    Some((object, (*on.1)?))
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
        let arrows = (self.arrows.iter().enumerate())
            .map(|(i, arrow)| handle(Grip::Arrow(i), arrow.grip(at.scale), Look::Diamond, format!("dimension_arrow_{i}")));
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

    /// Every press on it but on an end is the dimension's own drag's.
    fn yields(&self, grip: Grip) -> bool {
        !matches!(grip, Grip::End(_))
    }

    fn reshape(&self, grip: Grip, press: Vec2, by: Vec2, _: Modifiers) -> Dimension {
        let mut live = self.clone();
        if let Grip::End(end) = grip
            && let Some((_, at)) = live.ends.get_mut(end)
        {
            let (was, pointer) = (*at, press + by);
            *at = pointer;
            live.dragged = Some(EndDrag { end, was, pointer, over: None });
        }
        live
    }

    /// The line under the end, looked up again once the pointer moved a pixel; and what the dimension
    /// would read there, worked out once, when the pointer rests.
    fn aim(&mut self, app: &mut SolveApp, ctx: &egui::Context, at: OnScreen, before: &Dimension) {
        let Some((end, was, pointer)) = self.dragged.as_ref().map(|drag| (drag.end, drag.was, drag.pointer)) else { return };
        if back_home(at, was, pointer) {
            if let Some((_, place)) = self.ends.get_mut(end) {
                *place = was;
            }
            return;
        }
        let Some(slot) = self.ends.get(end).map(|(slot, _)| slot.clone()) else { return };
        let Some((view, line)) = line_under(app, at, pointer) else { return };
        let now = ctx.input(|input| input.time);
        let last = before.dragged.as_ref().and_then(|drag| drag.over.as_ref()).filter(|over| over.line.same(&line));
        let mut over = match last {
            Some(over) if over.asked.dist(pointer) * at.scale <= RELAYOUT_PX => over.clone(),
            last => {
                let over = Over::read(app, at, self, &slot, (view, line), pointer, now);
                // The same corner again reads the same.
                let reads = last.filter(|last| last.params == over.params).and_then(|last| last.reads.clone());
                Over { reads, ..over }
            }
        };
        if let (Ok(params), None) = (&over.params, &over.reads) {
            let left = REST_S - (now - over.since);
            if left <= 0.0 {
                #[cfg(test)]
                previews::count();
                let read = drawing_attach_preview(&app.session, params);
                let read = read.map_err(|error| crate::friendly_error(self.command(), &error.to_string()));
                over.reads = Some(read.map(|read| read["text"].as_str().unwrap_or_default().to_owned()));
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left + 0.01));
            }
        }
        if let (Some(onto), Some((_, at))) = (over.onto, self.ends.get_mut(end)) {
            *at = onto;
        }
        if let Some(drag) = &mut self.dragged {
            drag.over = Some(over);
        }
    }

    /// Let go over nothing drawn, over a panel or where it was, the end goes back.
    fn changed(&self, _: &Dimension) -> bool {
        self.dragged.as_ref().is_some_and(|drag| drag.over.is_some())
    }

    fn release(&self) -> Result<Value, String> {
        let Some(over) = self.dragged.as_ref().and_then(|drag| drag.over.as_ref()) else { return Ok(json!({})) };
        match (&over.params, &over.reads) {
            (Ok(_), Some(Err(why))) => Err(why.clone()),
            (params, _) => params.clone(),
        }
    }

    /// The line the end goes onto lit up, a dashed line from where the end was, and what the dimension
    /// would read.
    fn paint_live(&self, painter: &egui::Painter, at: OnScreen, colour: Color32) {
        let Some(drag) = &self.dragged else { return };
        let Some((_, end)) = self.ends.get(drag.end) else { return };
        let onto = drag.over.as_ref().filter(|over| over.params.is_ok()).map(|over| &over.line);
        paint_end(painter, at, drag.was, *end, onto, colour);
        if let Some(Ok(text)) = drag.over.as_ref().and_then(|over| over.reads.as_ref()) {
            let (tk, end) = (Tokens::get(), at.screen(*end));
            painter.text(end + vec2(tk.space_8, tk.space_8), Align2::LEFT_TOP, text, FontId::proportional(tk.font_label), colour);
        }
    }

    fn cursor(grip: Grip) -> CursorIcon {
        match grip {
            Grip::Text(_) | Grip::Line | Grip::Arrow(_) => CursorIcon::Move,
            Grip::End(_) => CursorIcon::Grab,
        }
    }

    fn tip(grip: Grip) -> Option<String> {
        Some(match grip {
            Grip::Text(_) => tr!("ui.drawing_dimension.tip_text").to_string(),
            Grip::End(_) => tr!("ui.drawing_dimension.tip_end").to_string(),
            Grip::Arrow(_) => tr!("ui.drawing_dimension.tip_arrow").to_string(),
            Grip::Line => tr!("ui.drawing_dimension.tip_line").to_string(),
        })
    }
}

/// Counts the values worked out for an end dragged, on this thread.
#[cfg(test)]
pub(super) mod previews {
    use std::cell::Cell;
    thread_local! { static RUNS: Cell<usize> = const { Cell::new(0) }; }
    pub(super) fn count() {
        RUNS.set(RUNS.get() + 1);
    }
    pub(crate) fn take() -> usize {
        RUNS.take()
    }
}

#[cfg(test)]
mod tests {
    use cad_geom::plate_layout::seg_distance;
    use cad_values::Seg2;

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

    /// A double-click takes the arrowhead it is on, by its tip or by its grip, and never one from the text
    /// or from an arrowhead that says no end (#32542).
    #[test]
    fn an_arrowhead_is_found_by_its_tip_and_its_grip() {
        let layout = json!({
            "arrows": [
                {"tip": [0.0, 20.0], "points": [-1.0, 0.0], "end": "first"},
                {"tip": [100.0, 20.0], "points": [1.0, 0.0], "end": "second"},
                {"tip": [0.0, 60.0], "points": [1.0, 0.0]},
            ],
            "text_boxes": [[[95.0, 21.0], [105.0, 21.0], [105.0, 25.0], [95.0, 25.0]]],
        });
        let d = Dimension::from_layout(7, 1, &layout);
        let at = OnScreen { scale: 2.0, ..OnScreen::for_test() };
        let found = |x: f64, y: f64| d.arrow_end_at(at, at.screen(Vec2::new(x, y)));
        assert_eq!((found(0.0, 20.0), found(7.0, 20.0)), (Some(0), Some(0)), "its tip, its grip");
        assert_eq!((found(100.0, 20.0), found(93.0, 20.0)), (Some(1), Some(1)));
        assert_eq!(found(100.0, 22.0), None, "on the text");
        assert_eq!((found(50.0, 20.0), found(0.0, 60.0)), (None, None), "on the line, and an arrowhead of no end");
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

        /// Fuzz (#32542): wherever a dimension's lines and texts lie, its line's grip is on the longest of
        /// its lines and on no text. Only texts in the way, or a line of no length, leave it out.
        #[test]
        fn a_lines_grip_is_on_the_longest_line_and_on_no_text(
            lines in proptest::collection::vec(proptest::collection::vec((-1e3f64..1e3, -1e3f64..1e3), 0..5), 0..4),
            texts in proptest::collection::vec((-1e3f64..1e3, -1e3f64..1e3, 0.0f64..900.0), 0..4),
        ) {
            let lines: Vec<Vec<Vec2>> = lines.iter().map(|line| line.iter().map(|(x, y)| Vec2::new(*x, *y)).collect()).collect();
            let texts: Vec<Aabb2> =
                texts.iter().map(|(x, y, size)| Aabb2 { min: Vec2::new(*x, *y), max: Vec2::new(x + size, y + size) }).collect();
            let span = |line: &[Vec2]| line.first().zip(line.last()).map_or(0.0, |(a, b)| a.dist(*b));
            let longest = lines.iter().map(|line| span(line)).fold(0.0, f64::max);
            match line_grip(&lines, &texts) {
                Some((at, long)) => {
                    proptest::prop_assert_eq!(long, longest);
                    proptest::prop_assert!(!texts.iter().any(|text| text.contains(at)));
                    let pieces = lines.iter().filter(|line| span(line) == long).flat_map(|line| line.windows(2));
                    let away = pieces.map(|ends| seg_distance(&Seg2::Line { a: ends[0], b: ends[1] }, at)).fold(f64::INFINITY, f64::min);
                    proptest::prop_assert!(away < 1e-9, "{at:?} is {away} off its line");
                }
                None => proptest::prop_assert!(!texts.is_empty() || longest == 0.0),
            }
        }

        /// Fuzz (#32542): dragged any way, an end goes where the pointer does and nothing else of the
        /// dimension moves, and over nothing drawn there is nothing to send. A grip that isn't an end's
        /// moves nothing.
        #[test]
        fn a_dragged_end_moves_alone(
            ends in proptest::collection::vec((-1e3f64..1e3, -1e3f64..1e3), 1..8),
            pick in 0usize..8,
            press in (-2e3f64..2e3, -2e3f64..2e3),
            by in (-1e6f64..1e6, -1e6f64..1e6),
        ) {
            let d = Dimension { ends: ends.iter().map(|(x, y)| (json!("a"), Vec2::new(*x, *y))).collect(), ..linear() };
            let (end, press, by) = (pick % ends.len(), Vec2::new(press.0, press.1), Vec2::new(by.0, by.1));
            let moved = d.reshape(Grip::End(end), press, by, Modifiers::NONE);
            let mut want = d.ends.clone();
            want[end].1 = press + by;
            proptest::prop_assert_eq!(&moved.ends, &want);
            proptest::prop_assert!(!moved.changed(&d));
            proptest::prop_assert_eq!(moved.release(), Ok(json!({})));
            proptest::prop_assert_eq!(Dimension { ends: d.ends.clone(), dragged: None, ..moved }, d.clone());
            for other in [Grip::Text(pick), Grip::Arrow(pick), Grip::Line, Grip::End(ends.len())] {
                proptest::prop_assert_eq!(d.reshape(other, press, by, Modifiers::NONE), d.clone());
            }
        }

        /// Fuzz (#32542): a double-click takes the end of the arrowhead nearest it in reach, by its tip or
        /// its grip, and none on a text, out of reach or on an arrowhead that says no end.
        #[test]
        fn a_double_click_takes_the_nearest_arrowhead_off_the_text(
            arrows in proptest::collection::vec((-50.0f64..50.0, -50.0f64..50.0, 0usize..3), 0..5),
            text in (-50.0f64..50.0, -50.0f64..50.0),
            scale in 0.5f64..4.0,
            press in (-60.0f64..60.0, -60.0f64..60.0),
        ) {
            let (x, y) = text;
            let names = ["first", "second", "neither"];
            let layout = json!({
                "arrows": arrows.iter().map(|(x, y, end)| json!({"tip": [x, y], "points": [1.0, 0.0], "end": names[*end]})).collect::<Vec<_>>(),
                "text_boxes": [[[x, y], [x + 9.0, y], [x + 9.0, y + 3.0], [x, y + 3.0]]],
            });
            let d = Dimension::from_layout(7, 1, &layout);
            let text = Aabb2 { min: Vec2::new(x, y), max: Vec2::new(x + 9.0, y + 3.0) };
            let at = OnScreen { scale, ..OnScreen::for_test() };
            let press = Vec2::new(press.0, press.1);
            // How far each arrowhead is on screen, and which end it says it is at.
            let away: Vec<(f64, usize)> = arrows.iter().map(|(x, y, end)| {
                let tip = Vec2::new(*x, *y);
                (tip.dist(press).min((tip - Vec2::new(ARROW_BACK_PX / scale, 0.0)).dist(press)) * scale, *end)
            }).collect();
            let nearest = away.iter().map(|(away, _)| *away).fold(f64::INFINITY, f64::min);
            let of_nearest = |end: usize| away.iter().any(|(away, its)| *its == end && *away <= nearest + 1e-3);
            match d.arrow_end_at(at, at.screen(press)) {
                Some(end) => {
                    proptest::prop_assert!(of_nearest(end) && nearest <= f64::from(GRAB_PX) + 1e-3);
                    proptest::prop_assert!(!text.inflated(-1e-3).contains(press));
                }
                None => proptest::prop_assert!(nearest > f64::from(GRAB_PX) - 1e-3 || text.inflated(1e-3).contains(press) || of_nearest(2)),
            }
        }
    }
}
