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
use cad_values::{Loop2, Vec2, Vec3};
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

    /// How far `p` on paper is from it: from its tip or from where its grip sits, the nearer.
    fn away(&self, p: Vec2, scale: f64) -> f64 {
        self.tip.dist(p).min(self.grip(scale).dist(p))
    }
}

/// The box round all that one of a dimension's texts prints, turned as the text is.
#[derive(Clone, Debug, PartialEq)]
struct TextBox {
    outline: Loop2,
    /// The upright box round it, which rules most points out at once.
    upright: Aabb2,
}

impl TextBox {
    fn of(corners: &[Vec2]) -> TextBox {
        let upright = corners.iter().fold(Aabb2::EMPTY, |all, p| all.union(&Aabb2 { min: *p, max: *p }));
        TextBox { outline: Loop2::polygon(corners), upright }
    }

    /// Whether `p` on paper is on the text or within `band` of it.
    fn reaches(&self, p: Vec2, band: f64) -> bool {
        self.upright.distance_to(p) <= band && (self.outline.contains(p) || self.outline.segs.iter().any(|side| side.distance_to(p) <= band))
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
    texts: Vec<TextBox>,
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

fn refusal(why: DrawingNoAttach) -> String {
    match why {
        DrawingNoAttach::OtherView => tr!("ui.drawing_dimension.drop_other_view"),
        DrawingNoAttach::Point => tr!("ui.drawing_dimension.drop_point"),
        DrawingNoAttach::Edge => tr!("ui.drawing_dimension.drop_edge"),
        DrawingNoAttach::Outline => tr!("ui.drawing_dimension.drop_outline"),
        DrawingNoAttach::FlatFace => tr!("ui.drawing_dimension.drop_flat_face"),
        DrawingNoAttach::Gone => tr!("ui.drawing_dimension.drop_gone"),
    }
    .to_string()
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
        let texts: Vec<TextBox> = list(&layout["text_boxes"])
            .filter_map(|corners| {
                let corners: Vec<Vec2> = list(corners).filter_map(point).collect();
                (corners.len() == 4).then(|| TextBox::of(&corners))
            })
            .collect();
        let ends = list(&layout["ends"]).filter_map(|end| Some((end["slot"].clone(), point(&end["at"])?))).collect();
        let arrows = list(&layout["arrows"]).filter_map(Arrow::read).collect();
        let lines: Vec<Vec<Vec2>> = list(&layout["dimension_lines"]).map(|line| list(line).filter_map(point).collect()).collect();
        let line = line_grip(&lines, &texts);
        Dimension { object, revision, ends, arrows, texts, line, view: DrawingAttachView::default(), dragged: None }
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
        let away = |arrow: &Arrow| arrow.away(p, at.scale);
        let nearest = self.arrows.iter().min_by(|a, b| away(a).total_cmp(&away(b)))?;
        (away(nearest) * at.scale <= f64::from(GRAB_PX) && !self.over_text(p, 0.0)).then_some(nearest.end)?
    }

    /// Whether `point` on paper is on one of its texts, within `band`.
    pub(super) fn over_text(&self, point: Vec2, band: f64) -> bool {
        self.texts.iter().any(|text| text.reaches(point, band))
    }

    /// Whether a grip drawn as `look` at `p` on paper would touch one of its texts: the circle round the
    /// grip does.
    fn covers_text(&self, p: Vec2, look: Look, scale: f64) -> bool {
        self.over_text(p, look.reach_px() / scale)
    }

    /// Whether there is room on screen for more than its ends' grips.
    fn roomy(&self, scale: f64) -> bool {
        self.line.is_some_and(|(_, span)| span * scale >= ROOMY_PX)
    }
}

/// Where the grip of a dimension's longest line sits: a quarter of the way along, or as near as that is
/// clear of its `texts`; and how far apart the line's ends are.
fn line_grip(lines: &[Vec<Vec2>], texts: &[TextBox]) -> Option<(Vec2, f64)> {
    let span = |line: &[Vec2]| line.first().zip(line.last()).map_or(0.0, |(a, b)| a.dist(*b));
    let line = lines.iter().max_by(|a, b| span(a).total_cmp(&span(b)))?;
    let points: Vec<Vec3> = line.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
    let along = |t: f64| polyline_point_at(&points, t).map(|p| Vec2::new(p.x, p.y));
    let clear = |p: &Vec2| !texts.iter().any(|text| text.reaches(*p, 0.0));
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

    /// A square on each end; one on each text, not drawn, so the number can be read; a diamond on each
    /// arrowhead and a round one on the line, in that order: one too near one before it isn't shown, and
    /// no diamond or round one that would touch a text ([`Self::off_handle`] answers there). Only the ends
    /// of a dimension drawn small.
    fn handles(&self, at: OnScreen) -> Vec<Handle<Grip>> {
        let handle = |grip, at, look, name| Handle { grip, at, look, name };
        let ends = (self.ends.iter().enumerate()).map(|(i, (_, p))| handle(Grip::End(i), *p, Look::Square, format!("dimension_end_{i}")));
        let roomy = self.roomy(at.scale);
        let texts = (self.texts.iter().enumerate())
            .map(|(i, text)| handle(Grip::Text(i), text.upright.center(), Look::Unseen, format!("dimension_text_{i}")));
        let arrows = (self.arrows.iter().enumerate())
            .map(|(i, arrow)| handle(Grip::Arrow(i), arrow.grip(at.scale), Look::Diamond, format!("dimension_arrow_{i}")));
        let line = self.line.iter().map(|(p, _)| handle(Grip::Line, *p, Look::Round, "dimension_line".to_owned()));
        let on_the_line = arrows.chain(line).filter(|one| roomy && !self.covers_text(one.at, one.look, at.scale));
        let mut shown: Vec<Handle<Grip>> = Vec::new();
        for one in ends.chain(texts.filter(|_| roomy)).chain(on_the_line) {
            if shown.iter().all(|other| other.at.dist(one.at) * at.scale >= APART_PX) {
                shown.push(one);
            }
        }
        shown
    }

    /// An arrowhead or the line whose grip would touch a text: where that grip would be, and at the
    /// arrowhead's tip, but not on the text. So it says what it does and drags there as with its grip.
    /// A press elsewhere on the line or on a text is the dimension's own drag's already.
    fn off_handle(&self, at: OnScreen, screen: Pos2) -> Option<Grip> {
        let (p, scale) = (at.paper(screen), at.scale);
        if !self.roomy(scale) || self.over_text(p, 0.0) {
            return None;
        }
        let arrows = self.arrows.iter().enumerate().filter(|(_, arrow)| self.covers_text(arrow.grip(scale), Look::Diamond, scale));
        let arrows = arrows.map(|(i, arrow)| (Grip::Arrow(i), arrow.away(p, scale)));
        let line = self.line.iter().filter(|(on, _)| self.covers_text(*on, Look::Round, scale)).map(|(on, _)| (Grip::Line, on.dist(p)));
        let (grip, away) = arrows.chain(line).min_by(|a, b| a.1.total_cmp(&b.1))?;
        (away * scale <= f64::from(GRAB_PX)).then_some(grip)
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
        // Near where it was taken hold of it is back there: a hesitant press changes nothing.
        if pointer.dist(was) * at.scale <= HOVER_BAND {
            if let Some((_, place)) = self.ends.get_mut(end) {
                *place = was;
            }
            return;
        }
        // Over a panel, the line hidden under it is nothing to go onto.
        if crate::shell::covered(app, at.screen(pointer)) {
            return;
        }
        let Some(slot) = self.ends.get(end).map(|(slot, _)| slot.clone()) else { return };
        let Some(sheet) = super::active_sheet(app) else { return };
        let Some((view, line)) = edge_pick::hovered(app, at, sheet, pointer, HOVER_BAND / at.scale, true) else { return };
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
        let tk = Tokens::get();
        let end = at.screen(*end);
        painter.extend(egui::Shape::dashed_line(&[at.screen(drag.was), end], Stroke::new(1.5, colour), tk.space_8, tk.space_4));
        let Some(over) = &drag.over else { return };
        if over.params.is_ok() {
            edge_pick::paint_pick(painter, at, over.line.shape, &over.line.stroke);
        }
        if let Some(Ok(text)) = &over.reads {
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
    use cad_geom::{det::sin_cos, plate_layout::seg_distance};
    use cad_values::Seg2;

    use super::super::grips::{
        grip_at,
        random::{self, CASES, Rng},
    };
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
        assert_eq!(grips(&d, 2.0), [Grip::End(0), Grip::End(1), Grip::Text(0), Grip::Arrow(0), Grip::Arrow(1), Grip::Line]);
        assert_eq!(grips(&d, 0.5), [Grip::End(0), Grip::End(1)], "50 points long");
        assert_eq!(grips(&d, 0.05), [Grip::End(0)], "5 points long");
        assert_eq!(d.line, Some((Vec2::new(25.0, 20.0), 100.0)));
        // An end beside the number keeps its grip: nothing else moves an end.
        let beside = Dimension { ends: vec![(json!("a"), Vec2::new(47.0, 20.0))], ..d };
        assert_eq!(grips(&beside, 2.0), [Grip::End(0), Grip::Arrow(0), Grip::Arrow(1), Grip::Line]);
    }

    /// One dimension line of `span` mm along x at y = 20, its number `width` mm wide and 3.5 mm high, a
    /// millimetre above the middle of it, all turned `degrees` about the origin.
    fn above(span: f64, width: f64, degrees: f64) -> Dimension {
        let (sin, cos) = sin_cos(degrees.to_radians());
        let turned = |x: f64, y: f64| [x * cos - y * sin, x * sin + y * cos];
        let (a, b) = ((span - width) * 0.5, (span + width) * 0.5);
        let layout = json!({
            "ends": [{"slot": "a", "at": turned(0.0, 0.0)}, {"slot": "b", "at": turned(span, 0.0)}],
            "arrows": [
                {"tip": turned(0.0, 20.0), "points": turned(-1.0, 0.0), "end": "first"},
                {"tip": turned(span, 20.0), "points": turned(1.0, 0.0), "end": "second"},
            ],
            "dimension_lines": [[turned(0.0, 20.0), turned(span, 20.0)]],
            "text_boxes": [[turned(a, 21.0), turned(b, 21.0), turned(b, 24.5), turned(a, 24.5)]],
        });
        Dimension::from_layout(7, 1, &layout)
    }

    /// No diamond and no round grip touches a number (#32542): on a short dimension it isn't there, and
    /// the arrowhead still answers at its tip, for what it says and its drag. With more room it is back.
    #[test]
    fn a_grip_that_would_cover_the_number_isnt_there() {
        // Points to the millimetre at 50 %, 64 % and 150 %.
        let (half, two_thirds, large) = (1.9, 2.42, 5.67);
        let all = [Grip::End(0), Grip::End(1), Grip::Text(0), Grip::Arrow(0), Grip::Arrow(1), Grip::Line];
        for (what, span, width, scale) in
            [("120.00", 33.0, 15.0, half), ("40.00", 26.0, 12.2, two_thirds), ("with a tolerance", 40.0, 26.0, two_thirds)]
        {
            for degrees in [0.0, 30.0] {
                let d = above(span, width, degrees);
                assert_eq!(grips(&d, scale), all[..3], "{what} turned {degrees}: its ends and its number");
                let at = OnScreen { scale, ..OnScreen::for_test() };
                for (i, arrow) in d.arrows.iter().enumerate() {
                    assert_eq!(grip_at(&d, at, at.screen(arrow.tip)), Some(Grip::Arrow(i)), "{what} turned {degrees}: arrowhead {i}");
                }
                assert_eq!(grip_at(&d, at, at.screen(d.texts[0].upright.center())), Some(Grip::Text(0)), "{what} turned {degrees}: the number");
                let back = grips(&d, large);
                assert!(back.contains(&Grip::Arrow(0)) && back.contains(&Grip::Arrow(1)), "{what} turned {degrees}: {back:?}");
            }
        }
        // The number's own box, not the upright one round it, which would take the round grip here.
        assert_eq!((grips(&above(64.0, 26.0, 0.0), half), grips(&above(64.0, 26.0, 30.0), half)), (all.to_vec(), all.to_vec()));

        // A chain of 60 mm and 6 mm, the short member's number level across its line and wider than it.
        let layout = json!({
            "arrows": [
                {"tip": [0.0, 20.0], "points": [-1.0, 0.0]}, {"tip": [60.0, 20.0], "points": [1.0, 0.0]},
                {"tip": [60.0, 20.0], "points": [1.0, 0.0]}, {"tip": [66.0, 20.0], "points": [-1.0, 0.0]},
            ],
            "dimension_lines": [[[0.0, 20.0], [23.0, 20.0]], [[37.0, 20.0], [60.0, 20.0]], [[54.6, 20.0], [71.4, 20.0]]],
            "text_boxes": [
                [[24.0, 18.25], [36.0, 18.25], [36.0, 21.75], [24.0, 21.75]],
                [[50.0, 18.25], [76.0, 18.25], [76.0, 21.75], [50.0, 21.75]],
            ],
        });
        let chain = Dimension::from_layout(7, 1, &layout);
        let clear = [Grip::Text(0), Grip::Text(1), Grip::Arrow(0), Grip::Line];
        assert_eq!(grips(&chain, 2.7), clear, "the long member's outer arrowhead and its line are clear of both numbers");
    }

    /// The line's grip leaves the quarter where a text sits on it, and a dimension that isn't laid out
    /// has no grips.
    #[test]
    fn the_line_grip_keeps_off_the_text() {
        let line = vec![vec![Vec2::ZERO, Vec2::new(100.0, 0.0)]];
        let text = |a: f64, b: f64| TextBox::of(&[Vec2::new(a, -2.0), Vec2::new(b, -2.0), Vec2::new(b, 2.0), Vec2::new(a, 2.0)]);
        assert_eq!(line_grip(&line, &[text(45.0, 55.0)]).unwrap().0, Vec2::new(25.0, 0.0));
        assert_eq!(line_grip(&line, &[text(20.0, 30.0)]).unwrap().0, Vec2::new(75.0, 0.0));
        assert_eq!(line_grip(&line, &[text(-1.0, 101.0)]), None);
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

    /// Fuzz (#32542): whatever the layout and the zoom, no two grips shown are on top of each other,
    /// none drawn touches a text, and a press takes the nearest one in reach, or off them all an
    /// arrowhead or the line whose grip isn't shown, never on a text. Half the layouts are small, with a
    /// text and the press near an arrowhead.
    #[test]
    fn grips_keep_apart_and_a_press_takes_the_nearest() {
        let mut rng = Rng::new(32542);
        let mut without_a_grip = 0;
        for case in 0..CASES {
            let small = rng.chance(0.5);
            let reach = if small { 30.0 } else { 1e3 };
            let mut places = |fewer_than: usize| -> Vec<Vec2> { (0..rng.below(fewer_than)).map(|_| random::point(&mut rng, reach)).collect() };
            let (ends, line, mut texts) = (places(8), places(5), places(4));
            if small && let (Some(text), Some(tip)) = (texts.first_mut(), line.first()) {
                *text = *tip + random::point(&mut rng, 6.0);
            }
            let boxes: Vec<_> = texts.iter().map(|p| [[p.x, p.y], [p.x + 9.0, p.y], [p.x + 9.0, p.y + 3.0], [p.x, p.y + 3.0]]).collect();
            let layout = json!({
                "ends": ends.iter().map(|p| json!({"slot": "a", "at": p})).collect::<Vec<_>>(),
                "arrows": line.iter().map(|p| json!({"tip": p, "points": [1.0, 0.0]})).collect::<Vec<_>>(),
                "dimension_lines": [line],
                "text_boxes": boxes,
            });
            let d = Dimension::from_layout(7, 1, &layout);
            let scale = random::between(&mut rng, 0.1, 8.0);
            let at = OnScreen { scale, ..OnScreen::for_test() };
            let (from, by) = match d.arrows.first() {
                Some(arrow) if small => (at.screen(arrow.grip(scale)), random::point(&mut rng, 12.0)),
                _ => (Pos2::ZERO, random::point(&mut rng, 2e3)),
            };
            let press = from + vec2(by.x as f32, by.y as f32);
            let inputs = || format!("case {case}: {layout} at {scale}, pressed at {press:?}");
            let handles = d.handles(at);
            for (i, one) in handles.iter().enumerate() {
                for other in &handles[..i] {
                    assert!(one.at.dist(other.at) * at.scale >= APART_PX, "{:?} on {:?}, {}", one.grip, other.grip, inputs());
                }
                if matches!(one.grip, Grip::Arrow(_) | Grip::Line) {
                    let away = d.texts.iter().map(|text| text.upright.distance_to(one.at) * scale).fold(f64::INFINITY, f64::min);
                    assert!(away > one.look.reach_px() - 1e-6, "{:?} is {away} from a text, {}", one.grip, inputs());
                }
            }
            let nearest = handles.iter().map(|h| at.screen(h.at).distance(press)).fold(f32::INFINITY, f32::min);
            match grip_at(&d, at, press) {
                Some(grip) => match handles.iter().find(|h| h.grip == grip) {
                    Some(taken) => assert!(at.screen(taken.at).distance(press) <= nearest + 1e-3, "{grip:?}, {}", inputs()),
                    None => {
                        without_a_grip += 1;
                        assert!(nearest > GRAB_PX - 1e-3 && !d.over_text(at.paper(press), 0.0), "{grip:?}, {}", inputs());
                    }
                },
                None => assert!(nearest > GRAB_PX - 1e-3, "{nearest} from a grip, {}", inputs()),
            }
        }
        assert!(without_a_grip >= 10, "only {without_a_grip} presses were on an arrowhead or a line whose grip isn't shown");
    }

    /// Fuzz (#32542): wherever a dimension's lines and texts lie, its line's grip is on the longest of
    /// its lines and on no text. Only texts in the way, or a line of no length, leave it out.
    #[test]
    fn a_lines_grip_is_on_the_longest_line_and_on_no_text() {
        let mut rng = Rng::new(32543);
        for case in 0..CASES {
            let mut lines: Vec<Vec<Vec2>> = Vec::new();
            for _ in 0..rng.below(4) {
                lines.push((0..rng.below(5)).map(|_| random::point(&mut rng, 1e3)).collect());
            }
            let mut texts: Vec<TextBox> = Vec::new();
            for _ in 0..rng.below(4) {
                let (low, size) = (random::point(&mut rng, 1e3), random::between(&mut rng, 0.0, 900.0));
                texts.push(TextBox::of(&[(0.0, 0.0), (size, 0.0), (size, size), (0.0, size)].map(|(x, y)| low + Vec2::new(x, y))));
            }
            let inputs = || format!("case {case}: lines {lines:?}, texts {texts:?}");
            let span = |line: &[Vec2]| line.first().zip(line.last()).map_or(0.0, |(a, b)| a.dist(*b));
            let longest = lines.iter().map(|line| span(line)).fold(0.0, f64::max);
            match line_grip(&lines, &texts) {
                Some((at, long)) => {
                    assert_eq!(long, longest, "{}", inputs());
                    assert!(!texts.iter().any(|text| text.upright.contains(at)), "{at:?}, {}", inputs());
                    let pieces = lines.iter().filter(|line| span(line) == long).flat_map(|line| line.windows(2));
                    let away = pieces.map(|ends| seg_distance(&Seg2::Line { a: ends[0], b: ends[1] }, at)).fold(f64::INFINITY, f64::min);
                    assert!(away < 1e-9, "{at:?} is {away} off its line, {}", inputs());
                }
                None => assert!(!texts.is_empty() || longest == 0.0, "{}", inputs()),
            }
        }
    }

    /// Fuzz (#32542): dragged any way, an end goes where the pointer does and nothing else of the
    /// dimension moves, and over nothing drawn there is nothing to send. A grip that isn't an end's
    /// moves nothing.
    #[test]
    fn a_dragged_end_moves_alone() {
        let mut rng = Rng::new(32544);
        for case in 0..CASES {
            let count = 1 + rng.below(7);
            let ends = (0..count).map(|_| (json!("a"), random::point(&mut rng, 1e3))).collect();
            let d = Dimension { ends, ..linear() };
            let (end, other) = (rng.below(count), rng.below(8));
            let (press, by) = (random::point(&mut rng, 2e3), random::point(&mut rng, 1e6));
            let inputs = || format!("case {case}: end {end} of {:?}, pressed at {press:?}, by {by:?}", d.ends);
            let moved = d.reshape(Grip::End(end), press, by, Modifiers::NONE);
            let mut want = d.ends.clone();
            want[end].1 = press + by;
            assert_eq!(moved.ends, want, "{}", inputs());
            assert!(!moved.changed(&d), "{}", inputs());
            assert_eq!(moved.release(), Ok(json!({})), "{}", inputs());
            assert_eq!(Dimension { ends: d.ends.clone(), dragged: None, ..moved }, d, "{}", inputs());
            for grip in [Grip::Text(other), Grip::Arrow(other), Grip::Line, Grip::End(count)] {
                assert_eq!(d.reshape(grip, press, by, Modifiers::NONE), d, "{grip:?}, {}", inputs());
            }
        }
    }

    /// Fuzz (#32542): a double-click takes the end of the arrowhead nearest it in reach, by its tip or
    /// its grip, and none on a text, out of reach or on an arrowhead that says no end.
    #[test]
    fn a_double_click_takes_the_nearest_arrowhead_off_the_text() {
        let names = ["first", "second", "neither"];
        let mut rng = Rng::new(32545);
        for case in 0..CASES {
            let arrows: Vec<(Vec2, usize)> = (0..rng.below(5)).map(|_| (random::point(&mut rng, 50.0), rng.below(names.len()))).collect();
            let low = random::point(&mut rng, 50.0);
            let text = Aabb2 { min: low, max: low + Vec2::new(9.0, 3.0) };
            let layout = json!({
                "arrows": arrows.iter().map(|(tip, end)| json!({"tip": tip, "points": [1.0, 0.0], "end": names[*end]})).collect::<Vec<_>>(),
                "text_boxes": [[text.min, [text.max.x, text.min.y], text.max, [text.min.x, text.max.y]]],
            });
            let d = Dimension::from_layout(7, 1, &layout);
            let scale = random::between(&mut rng, 0.5, 4.0);
            let at = OnScreen { scale, ..OnScreen::for_test() };
            let press = random::point(&mut rng, 60.0);
            let inputs = || format!("case {case}: {layout} at {scale}, pressed at {press:?}");
            // How far each arrowhead is on screen, and which end it says it is at.
            let back = Vec2::new(ARROW_BACK_PX / scale, 0.0);
            let away: Vec<(f64, usize)> = arrows.iter().map(|(tip, end)| (tip.dist(press).min((*tip - back).dist(press)) * scale, *end)).collect();
            let nearest = away.iter().map(|(away, _)| *away).fold(f64::INFINITY, f64::min);
            let of_nearest = |end: usize| away.iter().any(|(away, its)| *its == end && *away <= nearest + 1e-3);
            match d.arrow_end_at(at, at.screen(press)) {
                Some(end) => {
                    assert!(of_nearest(end) && nearest <= f64::from(GRAB_PX) + 1e-3, "{end}, {}", inputs());
                    assert!(!text.inflated(-1e-3).contains(press), "{end} from the text, {}", inputs());
                }
                None => {
                    let none_there = nearest > f64::from(GRAB_PX) - 1e-3 || of_nearest(2);
                    assert!(none_there || text.inflated(1e-3).contains(press), "{nearest} away, {}", inputs());
                }
            }
        }
    }
}
