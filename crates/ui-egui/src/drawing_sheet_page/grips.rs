//! Grips on a drawing sheet (#32740): the handles of what is selected alone, written once for every
//! kind that has them: a section's cutting line ([`cut_line`]), a detail's region ([`detail_region`])
//! a placed symbol's turn and scale ([`symbol_grips`]), a centre mark's or centre line's ends
//! ([`centre_ends`]), a dimension's text, line, arrowheads and ends ([`dimension_grips`]), and the lost leaders
//! of anything else that points at the model ([`leader_ends`]). A kind says where its handles are on paper, how a
//! drag of each reshapes it, and what its release sends or why the drawing would refuse it ([`GripSet`]). This module takes the press, follows the
//! pointer with nothing sent, previews the shape (in the error colour, with the rule's words, while
//! the drawing would refuse it) and on release runs the kind's one command: one undo step, or a status
//! line saying why nothing was sent. A kind may say which point of its shape a drag puts on the points the
//! placing tool snaps to ([`GripSet::snaps`]). Esc, an undo, another selection or the pan and zoom tools drop
//! the drag with nothing sent. A dimension's end can also be carried with no button down, from the
//! right-click menu ([`carry_end`]): the next click on something it goes onto drops it there. The workspace's
//! table of kinds says which record shows which grips
//! ([`kinds::grips`]).
use cad_geom::paper_snap::PaperSnap;
use cad_values::Vec2;
use egui::{CursorIcon, Modifiers, PointerButton, Pos2, Rect, Stroke, StrokeKind, vec2};
use serde_json::Value;
use solidcraft_engine::{
    Sel,
    doc::drawing::Drawing,
    drawing_scene::{self, CentreState, CutState, LostEnd, SheetObject},
};
use solidcraft_theme::Tokens;

use super::{OnScreen, centre_ends, cut_line, detail_region, dimension_grips, leader_ends, symbol_grips, view_tools};
use crate::{
    SolveApp,
    drawing_workspace::{kinds, section},
};

/// How near the pointer must be to a handle to take it (screen points).
pub(super) const GRAB_PX: f32 = 8.0;

/// How a handle is drawn: a point of the shape, a slide along a side, a flip, or a see-through dot
/// that leaves what is under it showing (what moves a whole region).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    Square,
    Diamond,
    Round,
    Clear,
}

/// One handle on paper: what a press on it takes, and its name for scenarios ([`crate::scenario::publish_handle`]).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Handle<G> {
    pub grip: G,
    pub at: Vec2,
    pub look: Look,
    pub name: String,
}

/// What a drag of a grip snaps ([`GripSet::snaps`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Snaps {
    /// The view whose lines and centre are snapped to.
    pub view: u64,
    /// The point of the shape that lands on them, where it is before the drag.
    pub at: Vec2,
    /// A point whose horizontal and vertical paths guide it too.
    pub from: Option<Vec2>,
}

/// What one kind of gripped object offers.
pub(super) trait GripSet: Clone + PartialEq {
    type Grip: Copy + PartialEq + std::fmt::Debug;
    /// The command a release runs, and whose name a refusal's words carry.
    fn command(&self) -> &'static str;
    /// The record it is: what must stay selected alone while it is dragged.
    fn object(&self) -> u64;
    fn handles(&self, at: OnScreen) -> Vec<Handle<Self::Grip>>;
    /// What a press at `screen` on no handle takes, if anything: a line, an inside.
    fn off_handle(&self, at: OnScreen, screen: Pos2) -> Option<Self::Grip>;
    /// Whether a press on `grip` is left to a note, a dimension or a table placed under it, which
    /// then drags by itself: a detail's move, and a dimension's text, line and arrowheads.
    fn yields(&self, _grip: Self::Grip) -> bool {
        false
    }
    /// What a drag of `grip`, pressed at `press` with `held` keys, snaps as the Section View tool's points do;
    /// none: it follows the pointer as it is.
    fn snaps(&self, _grip: Self::Grip, _press: Vec2, _held: Modifiers) -> Option<Snaps> {
        None
    }
    /// This shape as the pointer, pressed at `press` on `grip`, has moved `by` on paper, with `held` keys.
    fn reshape(&self, grip: Self::Grip, press: Vec2, by: Vec2, held: Modifiers) -> Self;
    /// Reads what lies under the grip dragged, for a kind whose drop goes onto something drawn: a
    /// dimension's end, a lost leader's. `before` is this shape as the last frame left it, so nothing is read twice.
    fn aim(&mut self, _app: &mut SolveApp, _ctx: &egui::Context, _at: OnScreen, _before: &Self) {}
    /// Whether a release here changes what `from` was, so its command runs.
    fn changed(&self, from: &Self) -> bool {
        self != from
    }
    /// The parameters of the command that keeps this shape, or why the drawing would refuse it, in its
    /// rule's words.
    fn release(&self) -> Result<Value, String>;
    /// The shape while it is dragged, in `colour`.
    fn paint_live(&self, painter: &egui::Painter, at: OnScreen, colour: egui::Color32);
    /// The pointer over `grip`; a grab is shown grabbing while it drags.
    fn cursor(grip: Self::Grip) -> CursorIcon;
    /// What the pointer resting on `grip` says it does.
    fn tip(_grip: Self::Grip) -> Option<String> {
        None
    }
}

/// A drag of one grip: the shape it started from, what it took and where, and the shape now.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Drag<S: GripSet> {
    from: S,
    grip: S::Grip,
    pointer: Vec2,
    live: S,
    revision: u64,
    /// It follows the pointer with no button down, and a click drops it ([`carry_end`]).
    carried: bool,
    /// What the pointer snapped to last, with the points whose paths guided it, to be shown.
    snap: Option<(PaperSnap, Vec<Vec2>)>,
    /// The two snap points it rested on last, newer first ([`section::Draft::tracked`]).
    tracked: [Option<Vec2>; 2],
}

/// The drag under way, of whichever kind.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Live {
    /// Boxed, as it is far larger than the others.
    Cut(Box<Drag<cut_line::Cut>>),
    Region(Drag<detail_region::Region>),
    Symbol(Drag<symbol_grips::Placed>),
    Centre(Drag<centre_ends::Ends>),
    /// Boxed, as [`Live::Cut`] is.
    Dimension(Box<Drag<dimension_grips::Dimension>>),
    Leaders(Box<Drag<leader_ends::Leaders>>),
}

impl Live {
    /// Whether it follows the pointer with no button down, so a click is its drop.
    pub(super) fn carried(&self) -> bool {
        matches!(self, Self::Dimension(drag) if drag.carried)
    }

    /// Counts the drag from the session's `revision`.
    fn restart_at(&mut self, revision: u64) {
        match self {
            Self::Cut(drag) => drag.revision = revision,
            Self::Region(drag) => drag.revision = revision,
            Self::Symbol(drag) => drag.revision = revision,
            Self::Centre(drag) => drag.revision = revision,
            Self::Dimension(drag) => drag.revision = revision,
            Self::Leaders(drag) => drag.revision = revision,
        }
    }
}

/// The grips shown, of the record selected alone.
#[derive(Clone, Debug, PartialEq)]
enum Shown {
    Cut(cut_line::Cut),
    Region(detail_region::Region),
    Symbol(symbol_grips::Placed),
    Centre(centre_ends::Ends),
    /// Boxed, as in [`Live`].
    Dimension(Box<dimension_grips::Dimension>),
    Leaders(Box<leader_ends::Leaders>),
}

/// What of the sheet the grips read: the drawing, what the sheet draws (its objects, its sections'
/// cutting lines, its centre marks' and lines' ends, where lost leaders were) and the views drawn out of date.
#[derive(Clone, Copy)]
pub(super) struct Sheet<'a> {
    pub drawing: &'a Drawing,
    pub objects: &'a [SheetObject],
    pub cuts: &'a [CutState],
    pub centres: &'a [CentreState],
    pub lost_ends: &'a [LostEnd],
    pub stale: &'a [u64],
}

/// The grips of the record selected alone, if it has any here.
fn shown(app: &SolveApp, sheet: Sheet) -> Option<Shown> {
    let [Sel::Drawing { drawing, object }] = app.session.selection.as_slice() else { return None };
    if *drawing != sheet.drawing.id {
        return None;
    }
    let leaders = || leader_ends::Leaders::of(sheet, *object).map(|set| Shown::Leaders(Box::new(set)));
    match kinds::grips(sheet.drawing, *object)? {
        kinds::Grips::CuttingLine => cut_line::Cut::of(sheet, *object).map(Shown::Cut),
        kinds::Grips::DetailRegion => detail_region::Region::of(sheet, *object).map(Shown::Region),
        // What it was on comes first: its turn and scale are back once it is on something.
        kinds::Grips::PlacedSymbol => leaders().or_else(|| symbol_grips::Placed::of(sheet, *object).map(Shown::Symbol)),
        kinds::Grips::CentreEnds => centre_ends::Ends::of(sheet, *object).map(Shown::Centre),
        kinds::Grips::Dimension => dimension_grips::Dimension::of(app, sheet, *object).map(|set| Shown::Dimension(Box::new(set))),
        kinds::Grips::LeaderEnds => leaders(),
    }
}

/// What a press at `screen` takes of `set`: the nearest handle, else what lies under it off the handles.
pub(super) fn grip_at<S: GripSet>(set: &S, at: OnScreen, screen: Pos2) -> Option<S::Grip> {
    let on_screen = set.handles(at).into_iter().map(|handle| (handle.grip, at.screen(handle.at)));
    crate::selection::nearest_glyph(on_screen, screen, GRAB_PX).map(|(grip, _)| grip).or_else(|| set.off_handle(at, screen))
}

fn drag<S: GripSet>(app: &SolveApp, from: S, grip: S::Grip, pointer: Vec2) -> Drag<S> {
    Drag { live: from.clone(), from, grip, pointer, revision: app.session.revision, carried: false, snap: None, tracked: [None, None] }
}

/// The end whose grip is at `screen`, of the dimension selected alone: that dimension, and which of its
/// ends it is.
pub(super) fn dimension_end_at(app: &SolveApp, at: OnScreen, sheet: Sheet, screen: Pos2) -> Option<(u64, usize)> {
    let Shown::Dimension(set) = shown(app, sheet)? else { return None };
    match grip_at(&*set, at, screen)? {
        dimension_grips::Grip::End(end) => Some((set.object(), end)),
        _ => None,
    }
}

/// The dimension whose own drag a press at `screen` starts by one of its lit grips ([`GripSet::yields`]):
/// that one, though something smaller placed on the sheet is there too.
pub(super) fn own_drag_at(app: &SolveApp, at: OnScreen, sheet: Sheet, screen: Pos2) -> Option<u64> {
    let Shown::Dimension(set) = shown(app, sheet)? else { return None };
    grip_at(&*set, at, screen).filter(|grip| set.yields(*grip)).map(|_| set.object())
}

/// End `end` of dimension `object` taken hold of with no button down, for anyone who can't drag: it goes
/// where the pointer goes until a click drops it. None once the design has changed since its grips were read.
pub(super) fn carry_end(app: &SolveApp, object: u64, end: usize) -> Option<Live> {
    let (from, at) = dimension_grips::held(app, object, end)?;
    Some(Live::Dimension(Box::new(Drag { carried: true, ..drag(app, from, dimension_grips::Grip::End(end), at) })))
}

/// The drag a press at `screen` (`press` on paper) starts on `set`, unless it is on none of its grips
/// or `placed_under` takes it ([`GripSet::yields`]).
fn take<S: GripSet>(app: &SolveApp, set: S, at: OnScreen, screen: Pos2, press: Vec2, placed_under: bool) -> Option<Drag<S>> {
    let grip = grip_at(&set, at, screen)?;
    (!(placed_under && set.yields(grip))).then(|| drag(app, set, grip, press))
}

/// The drag a press at the press origin starts, and the record it selects first, if any: a grip of
/// the record selected alone, else the line of a section not selected, which takes the section and
/// moves its whole line (as a detail's outline takes its detail), or the letter pressed alone.
/// `placed_under`: something placed on the sheet that drags by itself is under the press.
fn taken(app: &SolveApp, response: &egui::Response, at: OnScreen, sheet: Sheet, placed_under: bool) -> Option<(Option<u64>, Live)> {
    let screen = response.ctx.input(|input| input.pointer.press_origin())?;
    if crate::shell::covered(app, screen) {
        return None;
    }
    let press = at.paper(screen);
    let selected = match shown(app, sheet) {
        Some(Shown::Cut(set)) => take(app, set, at, screen, press, placed_under).map(|drag| Live::Cut(Box::new(drag))),
        Some(Shown::Region(set)) => take(app, set, at, screen, press, placed_under).map(Live::Region),
        Some(Shown::Symbol(set)) => take(app, set, at, screen, press, placed_under).map(Live::Symbol),
        Some(Shown::Centre(set)) => take(app, set, at, screen, press, placed_under).map(Live::Centre),
        Some(Shown::Dimension(set)) => take(app, *set, at, screen, press, placed_under).map(|drag| Live::Dimension(Box::new(drag))),
        Some(Shown::Leaders(set)) => take(app, *set, at, screen, press, placed_under).map(|drag| Live::Leaders(Box::new(drag))),
        None => None,
    };
    if let Some(live) = selected {
        return Some((None, live));
    }
    let band = super::HOVER_BAND / at.scale;
    let cut = cut_line::unselected_at(sheet, press, band)?;
    // One of several selected things: the drag moves them all together, as from anything selected.
    if view_tools::is_selected(app, cut.object()) {
        return None;
    }
    // Something selected and placed on the sheet that the line crosses (a note, a dimension) keeps its drag.
    if drawing_scene::hit(sheet.objects, press, band).is_some_and(|hit| view_tools::placed(hit.kind) && view_tools::is_selected(app, hit.object)) {
        return None;
    }
    // It shows no handles yet: a letter moves alone, and the line or an arrow moves the whole line.
    let grip = cut.off_handle(at, screen).unwrap_or(cut_line::Grip::Whole);
    Some((Some(cut.object()), Live::Cut(Box::new(drag(app, cut, grip, press)))))
}

/// Whether a primary drag now starts as a grip's.
pub(super) fn owns(app: &SolveApp, response: &egui::Response, at: OnScreen, sheet: Sheet) -> bool {
    response.dragged_by(PointerButton::Primary) && taken(app, response, at, sheet, false).is_some()
}

/// A drag that starts on a grip (`None`: it isn't a grip's). A press on the line of a section not
/// selected selects that section first. `placed_under`: something placed on the sheet that drags by
/// itself is under the press, and takes a press its grip yields ([`GripSet::yields`]).
pub(super) fn start(app: &mut SolveApp, response: &egui::Response, at: OnScreen, sheet: Sheet, placed_under: bool) -> Option<Live> {
    let (select, mut live) = taken(app, response, at, sheet, placed_under)?;
    if let Some(object) = select {
        crate::viewport::select(app, Some(Sel::Drawing { drawing: sheet.drawing.id, object }), false, false);
        // Selecting runs a command, which moves the session on: the drag starts from there, or
        // [`follow`] would take it for a stale one and end it before it moved.
        live.restart_at(app.session.revision);
    }
    Some(live)
}

/// Follow the pointer on `sheet`, whose centre marks' middles are `marks`; on release keep the shape, as one
/// undo step. `None`: the drag is over. One carried ([`carry_end`]) goes on after a click that keeps nothing.
pub(super) fn follow(
    app: &mut SolveApp,
    ui: &egui::Ui,
    response: &egui::Response,
    at: OnScreen,
    (sheet, marks): (u64, &[Vec2]),
    live: Live,
) -> Option<Live> {
    let on = (sheet, marks);
    match live {
        Live::Cut(drag) => follow_set(app, ui, response, at, on, *drag).map(|drag| Live::Cut(Box::new(drag))),
        Live::Region(drag) => follow_set(app, ui, response, at, on, drag).map(Live::Region),
        Live::Symbol(drag) => follow_set(app, ui, response, at, on, drag).map(Live::Symbol),
        Live::Centre(drag) => follow_set(app, ui, response, at, on, drag).map(Live::Centre),
        Live::Dimension(drag) => follow_set(app, ui, response, at, on, *drag).map(|drag| Live::Dimension(Box::new(drag))),
        Live::Leaders(drag) => follow_set(app, ui, response, at, on, *drag).map(|drag| Live::Leaders(Box::new(drag))),
    }
}

/// How far the drag of `drag`'s grip moved it, `by` on paper, once the point the grip snaps ([`GripSet::snaps`])
/// is where the Section View tool would take it, by the same rule ([`section::snapped`]). The suppress-snap
/// keys leave it with the pointer.
fn snapped_by<S: GripSet>(app: &mut SolveApp, at: OnScreen, (sheet, marks): (u64, &[Vec2]), drag: &mut Drag<S>, by: Vec2, held: Modifiers) -> Vec2 {
    drag.snap = None;
    let snaps = drag.from.snaps(drag.grip, drag.pointer, held).filter(|_| !crate::prefs::suppress_sketch_snap_held(app, held));
    let Some(snaps) = snaps else { return by };
    let tracked = drag.tracked.into_iter().flatten().filter(|p| Some(*p) != snaps.from);
    let from: Vec<Vec2> = snaps.from.into_iter().chain(tracked).collect();
    let snap = section::snapped(app, at, marks, sheet, Some(snaps.view), snaps.at + by, &from);
    section::track(&mut drag.tracked, snap);
    let to = if snap.point.is_none() && snap.held == [None, None] { by } else { snap.at - snaps.at };
    drag.snap = Some((snap, from));
    to
}

fn follow_set<S: GripSet>(
    app: &mut SolveApp,
    ui: &egui::Ui,
    response: &egui::Response,
    at: OnScreen,
    on: (u64, &[Vec2]),
    mut drag: Drag<S>,
) -> Option<Drag<S>> {
    let still_selected = matches!(app.session.selection.as_slice(), [Sel::Drawing { object, .. }] if *object == drag.from.object());
    if drag.revision != app.session.revision || !still_selected {
        return None;
    }
    let pointer =
        if drag.carried { response.hover_pos().filter(|point| !crate::shell::covered(app, *point)) } else { response.interact_pointer_pos() };
    let Some(pointer) = pointer else {
        return (drag.carried || ui.input(|input| input.pointer.primary_down())).then_some(drag);
    };
    let held = ui.input(|input| input.modifiers);
    let by = at.paper(pointer) - drag.pointer;
    let by = snapped_by(app, at, on, &mut drag, by, held);
    let now = drag.from.reshape(drag.grip, drag.pointer, by, held);
    let before = std::mem::replace(&mut drag.live, now);
    drag.live.aim(app, ui.ctx(), at, &before);
    // A click that moved a little is a drag to egui, and still the drop of an end carried.
    if !response.drag_stopped_by(PointerButton::Primary) && !(drag.carried && response.clicked_by(PointerButton::Primary)) {
        return Some(drag);
    }
    let mut kept = false;
    if drag.live.changed(&drag.from) {
        match drag.live.release() {
            Ok(params) => match app.run(drag.live.command(), params) {
                Ok(_) => kept = true,
                Err(error) => app.set_status(error, true),
            },
            Err(why) => app.set_status(crate::friendly_error(drag.live.command(), &why), true),
        }
    }
    (drag.carried && !kept).then_some(drag)
}

/// What the grips have to say at the pointer, for the page to show there.
pub(super) enum Said {
    /// Why the drawing would refuse the shape a grip's drag gives.
    Refused(String),
    /// What the grip under the pointer does, while none is dragged ([`GripSet::tip`]).
    Tip(String),
}

/// The grips of the record selected alone and its shape while a grip drags it. Returns what they have
/// to say at the pointer.
pub(super) fn paint(
    app: &SolveApp,
    ui: &egui::Ui,
    painter: &egui::Painter,
    at: OnScreen,
    sheet: Sheet,
    live: Option<&Live>,
    hover: Option<Pos2>,
) -> Option<Said> {
    let shown = shown(app, sheet)?;
    match (shown, live) {
        (Shown::Cut(set), Some(Live::Cut(drag))) => paint_set(ui, painter, at, &set, Some(&**drag), hover),
        (Shown::Region(set), Some(Live::Region(drag))) => paint_set(ui, painter, at, &set, Some(drag), hover),
        (Shown::Symbol(set), Some(Live::Symbol(drag))) => paint_set(ui, painter, at, &set, Some(drag), hover),
        (Shown::Centre(set), Some(Live::Centre(drag))) => paint_set(ui, painter, at, &set, Some(drag), hover),
        (Shown::Dimension(set), Some(Live::Dimension(drag))) => paint_set(ui, painter, at, &*set, Some(&**drag), hover),
        (Shown::Leaders(set), Some(Live::Leaders(drag))) => paint_set(ui, painter, at, &*set, Some(&**drag), hover),
        (Shown::Cut(set), _) => paint_set(ui, painter, at, &set, None, hover),
        (Shown::Region(set), _) => paint_set(ui, painter, at, &set, None, hover),
        (Shown::Symbol(set), _) => paint_set(ui, painter, at, &set, None, hover),
        (Shown::Centre(set), _) => paint_set(ui, painter, at, &set, None, hover),
        (Shown::Dimension(set), _) => paint_set(ui, painter, at, &*set, None, hover),
        (Shown::Leaders(set), _) => paint_set(ui, painter, at, &*set, None, hover),
    }
}

fn paint_set<S: GripSet>(
    ui: &egui::Ui,
    painter: &egui::Painter,
    at: OnScreen,
    shown: &S,
    drag: Option<&Drag<S>>,
    hover: Option<Pos2>,
) -> Option<Said> {
    let tk = Tokens::get();
    let drag = drag.filter(|drag| drag.from.object() == shown.object());
    let set = drag.map_or(shown, |drag| &drag.live);
    let refused = drag.and_then(|drag| {
        let refused = drag.live.release().err();
        drag.live.paint_live(painter, at, if refused.is_some() { tk.error } else { tk.accent });
        if let Some((snap, from)) = &drag.snap {
            let tracked: Vec<Vec2> = drag.tracked.iter().flatten().copied().collect();
            section::paint_snap(painter, at, *snap, from, &tracked);
        }
        refused.map(|why| Said::Refused(tr!("ui.drawing_section.refused", why = &why)))
    });
    let under = drag.map(|drag| drag.grip).or_else(|| hover.and_then(|p| grip_at(set, at, p)));
    for handle in set.handles(at) {
        let p = at.screen(handle.at);
        let fill = if under == Some(handle.grip) { tk.accent } else { tk.panel };
        let line = Stroke::new(1.5, tk.accent);
        match handle.look {
            Look::Square => {
                let r = Rect::from_center_size(p, vec2(8.0, 8.0));
                painter.rect_filled(r, 1.0, fill);
                painter.rect_stroke(r, 1.0, line, StrokeKind::Middle);
            }
            Look::Diamond => {
                let corners = vec![p + vec2(0.0, -5.0), p + vec2(5.0, 0.0), p + vec2(0.0, 5.0), p + vec2(-5.0, 0.0)];
                painter.add(egui::Shape::convex_polygon(corners, fill, line));
            }
            Look::Round => {
                painter.circle(p, 4.0, fill, line);
            }
            Look::Clear => {
                painter.circle_filled(p, 5.0, tk.accent.gamma_multiply(if under == Some(handle.grip) { 0.7 } else { 0.35 }));
            }
        }
        crate::scenario::publish_handle(&handle.name, p);
    }
    if let Some(grip) = under {
        let cursor = match S::cursor(grip) {
            CursorIcon::Grab if drag.is_some() => CursorIcon::Grabbing,
            cursor => cursor,
        };
        ui.ctx().set_cursor_icon(cursor);
    }
    refused.or_else(|| under.filter(|_| drag.is_none()).and_then(S::tip).map(Said::Tip))
}
