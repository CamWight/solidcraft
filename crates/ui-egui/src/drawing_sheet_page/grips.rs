//! Grips on a drawing sheet (#32740): the handles of what is selected alone, written once for every
//! kind that has them: a section's cutting line ([`cut_line`]), a detail's region ([`detail_region`])
//! a placed symbol's turn and scale ([`symbol_grips`]), a centre mark's or centre line's ends
//! ([`centre_ends`]), and a dimension's text, line, arrowheads and ends ([`dimension_grips`]). A
//! kind says where its handles are on paper, how a drag of each reshapes it, and what its release
//! sends or why the drawing would refuse it ([`GripSet`]). This module takes the press, follows the
//! pointer with nothing sent, previews the shape (in the error colour, with the rule's words, while
//! the drawing would refuse it) and on release runs the kind's one command: one undo step, or a status
//! line saying why nothing was sent. Esc, an undo, another selection or the pan and zoom tools drop
//! the drag with nothing sent. A dimension's end can also be carried with no button down, from the
//! right-click menu ([`carry_end`]): the next click on something it goes onto drops it there. The
//! workspace's table of kinds says which record shows which grips ([`kinds::grips`]).
use cad_values::Vec2;
use egui::{CursorIcon, Modifiers, PointerButton, Pos2, Rect, Stroke, StrokeKind, vec2};
use serde_json::Value;
use solidcraft_engine::{
    Sel,
    doc::drawing::Drawing,
    drawing_scene::{self, CentreState, CutState, SheetObject},
};
use solidcraft_theme::Tokens;

use super::{OnScreen, centre_ends, cut_line, detail_region, dimension_grips, symbol_grips, view_tools};
use crate::{SolveApp, drawing_workspace::kinds};

/// How near the pointer must be to a handle to take it (screen points).
pub(super) const GRAB_PX: f32 = 8.0;

/// How a handle is drawn: a point of the shape, a slide along a side, a flip, a see-through dot that
/// leaves what is under it showing (what moves a whole region), or not at all, where a dot would hide
/// what it moves (a dimension's number): the pointer and the tip say it is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    Square,
    Diamond,
    Round,
    Clear,
    Unseen,
}

/// How wide a handle's outline is drawn (screen points).
const OUTLINE_PX: f32 = 1.5;

impl Look {
    /// From a handle's middle to its corner, or a square's side, its outline left out (screen points).
    fn half_px(self) -> f32 {
        match self {
            Look::Square | Look::Round => 4.0,
            Look::Diamond | Look::Clear => 5.0,
            Look::Unseen => 0.0,
        }
    }

    /// How far from its middle a round handle or a diamond is drawn at most, its outline and the
    /// outline's corners included (screen points).
    pub(super) fn reach_px(self) -> f64 {
        f64::from(self.half_px() + OUTLINE_PX)
    }
}

/// One handle on paper: what a press on it takes, and its name for scenarios ([`crate::scenario::publish_handle`]).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Handle<G> {
    pub grip: G,
    pub at: Vec2,
    pub look: Look,
    pub name: String,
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
    /// This shape as the pointer, pressed at `press` on `grip`, has moved `by` on paper, with `held` keys.
    fn reshape(&self, grip: Self::Grip, press: Vec2, by: Vec2, held: Modifiers) -> Self;
    /// Reads what lies under the grip dragged, for a kind whose drop goes onto something drawn: a
    /// dimension's end. `before` is this shape as the last frame left it, so nothing is read twice.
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
}

/// The drag under way, of whichever kind.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Live {
    /// Boxed, as it is far larger than the others.
    Cut(Box<Drag<cut_line::Cut>>),
    Region(Drag<detail_region::Region>),
    Symbol(Drag<symbol_grips::Placed>),
    Centre(Drag<centre_ends::Ends>),
    /// Boxed, as the cutting line's is.
    Dimension(Box<Drag<dimension_grips::Dimension>>),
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
}

/// What of the sheet the grips read: the drawing, what the sheet draws (its objects, its sections'
/// cutting lines, its centre marks' and lines' ends) and the views drawn out of date.
#[derive(Clone, Copy)]
pub(super) struct Sheet<'a> {
    pub drawing: &'a Drawing,
    pub objects: &'a [SheetObject],
    pub cuts: &'a [CutState],
    pub centres: &'a [CentreState],
    pub stale: &'a [u64],
}

/// The grips of the record selected alone, if it has any here.
fn shown(app: &SolveApp, sheet: Sheet) -> Option<Shown> {
    let [Sel::Drawing { drawing, object }] = app.session.selection.as_slice() else { return None };
    if *drawing != sheet.drawing.id {
        return None;
    }
    match kinds::grips(sheet.drawing, *object)? {
        kinds::Grips::CuttingLine => cut_line::Cut::of(sheet, *object).map(Shown::Cut),
        kinds::Grips::DetailRegion => detail_region::Region::of(sheet, *object).map(Shown::Region),
        kinds::Grips::PlacedSymbol => symbol_grips::Placed::of(sheet, *object).map(Shown::Symbol),
        kinds::Grips::CentreEnds => centre_ends::Ends::of(sheet, *object).map(Shown::Centre),
        kinds::Grips::Dimension => dimension_grips::Dimension::of(app, sheet, *object).map(|set| Shown::Dimension(Box::new(set))),
    }
}

/// What a press at `screen` takes of `set`: the nearest handle, else what lies under it off the handles.
pub(super) fn grip_at<S: GripSet>(set: &S, at: OnScreen, screen: Pos2) -> Option<S::Grip> {
    let on_screen = set.handles(at).into_iter().map(|handle| (handle.grip, at.screen(handle.at)));
    crate::selection::nearest_glyph(on_screen, screen, GRAB_PX).map(|(grip, _)| grip).or_else(|| set.off_handle(at, screen))
}

fn drag<S: GripSet>(app: &SolveApp, from: S, grip: S::Grip, pointer: Vec2) -> Drag<S> {
    Drag { live: from.clone(), from, grip, pointer, revision: app.session.revision, carried: false }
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
/// moves its whole line (as a detail's outline takes its detail). `placed_under`: something placed on
/// the sheet that drags by itself is under the press.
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
    Some((Some(cut.object()), Live::Cut(Box::new(drag(app, cut, cut_line::Grip::Whole, press)))))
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

/// Follow the pointer; on release keep the shape, as one undo step. `None`: the drag is over. One carried
/// ([`carry_end`]) goes on after a click that keeps nothing.
pub(super) fn follow(app: &mut SolveApp, ui: &egui::Ui, response: &egui::Response, at: OnScreen, live: Live) -> Option<Live> {
    match live {
        Live::Cut(drag) => follow_set(app, ui, response, at, *drag).map(|drag| Live::Cut(Box::new(drag))),
        Live::Region(drag) => follow_set(app, ui, response, at, drag).map(Live::Region),
        Live::Symbol(drag) => follow_set(app, ui, response, at, drag).map(Live::Symbol),
        Live::Centre(drag) => follow_set(app, ui, response, at, drag).map(Live::Centre),
        Live::Dimension(drag) => follow_set(app, ui, response, at, *drag).map(|drag| Live::Dimension(Box::new(drag))),
    }
}

fn follow_set<S: GripSet>(app: &mut SolveApp, ui: &egui::Ui, response: &egui::Response, at: OnScreen, mut drag: Drag<S>) -> Option<Drag<S>> {
    let still_selected = matches!(app.session.selection.as_slice(), [Sel::Drawing { object, .. }] if *object == drag.from.object());
    if drag.revision != app.session.revision || !still_selected {
        return None;
    }
    let pointer =
        if drag.carried { response.hover_pos().filter(|point| !crate::shell::covered(app, *point)) } else { view_tools::drag_point(ui, response) };
    let Some(pointer) = pointer else {
        return (drag.carried || ui.input(|input| input.pointer.primary_down())).then_some(drag);
    };
    let held = ui.input(|input| input.modifiers);
    let now = drag.from.reshape(drag.grip, drag.pointer, at.paper(pointer) - drag.pointer, held);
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
                Err(error) => crate::drawing_workspace::say_refused(app, drag.live.command(), &error),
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
        (Shown::Cut(set), Some(Live::Cut(drag))) => paint_set(ui, painter, at, &set, Some(drag), hover),
        (Shown::Region(set), Some(Live::Region(drag))) => paint_set(ui, painter, at, &set, Some(drag), hover),
        (Shown::Symbol(set), Some(Live::Symbol(drag))) => paint_set(ui, painter, at, &set, Some(drag), hover),
        (Shown::Centre(set), Some(Live::Centre(drag))) => paint_set(ui, painter, at, &set, Some(drag), hover),
        (Shown::Dimension(set), Some(Live::Dimension(drag))) => paint_set(ui, painter, at, &*set, Some(&**drag), hover),
        (Shown::Cut(set), _) => paint_set(ui, painter, at, &set, None, hover),
        (Shown::Region(set), _) => paint_set(ui, painter, at, &set, None, hover),
        (Shown::Symbol(set), _) => paint_set(ui, painter, at, &set, None, hover),
        (Shown::Centre(set), _) => paint_set(ui, painter, at, &set, None, hover),
        (Shown::Dimension(set), _) => paint_set(ui, painter, at, &*set, None, hover),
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
        refused.map(|why| Said::Refused(tr!("ui.drawing_section.refused", why = &why)))
    });
    let under = drag.map(|drag| drag.grip).or_else(|| hover.and_then(|p| grip_at(set, at, p)));
    for handle in set.handles(at) {
        let p = at.screen(handle.at);
        let fill = if under == Some(handle.grip) { tk.accent } else { tk.panel };
        let (line, half) = (Stroke::new(OUTLINE_PX, tk.accent), handle.look.half_px());
        match handle.look {
            Look::Square => {
                let r = Rect::from_center_size(p, vec2(2.0 * half, 2.0 * half));
                painter.rect_filled(r, 1.0, fill);
                painter.rect_stroke(r, 1.0, line, StrokeKind::Middle);
            }
            Look::Diamond => {
                let corners = vec![p + vec2(0.0, -half), p + vec2(half, 0.0), p + vec2(0.0, half), p + vec2(-half, 0.0)];
                painter.add(egui::Shape::convex_polygon(corners, fill, line));
            }
            Look::Round => {
                painter.circle(p, half, fill, line);
            }
            Look::Clear => {
                painter.circle_filled(p, half, tk.accent.gamma_multiply(if under == Some(handle.grip) { 0.7 } else { 0.35 }));
            }
            Look::Unseen => {}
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

/// Random drags for the grips' tests (#32741), each test from its own fixed seed, so a failure comes
/// again with the case number it names.
#[cfg(test)]
pub(super) mod random {
    pub(in crate::drawing_sheet_page) use cad_geom::random_shapes::Rng;
    use cad_values::Vec2;

    /// How many drags each test makes.
    pub(in crate::drawing_sheet_page) const CASES: usize = 4000;

    /// A number from `low` up to `high`.
    pub(in crate::drawing_sheet_page) fn between(rng: &mut Rng, low: f64, high: f64) -> f64 {
        low + (high - low) * rng.unit()
    }

    /// A point at most `reach` from the middle along each axis.
    pub(in crate::drawing_sheet_page) fn point(rng: &mut Rng, reach: f64) -> Vec2 {
        Vec2::new(between(rng, -reach, reach), between(rng, -reach, reach))
    }
}
