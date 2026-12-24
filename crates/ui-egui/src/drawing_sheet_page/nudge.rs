//! The arrow keys on a drawing's sheet (#38695): what is selected moves on paper by a step for each
//! press, by the one move a drag makes (`drawing.object.move`).
//!
//! The first press moves at once. A key held down goes on as a drag led by the keys
//! ([`dim_view::begin_keys_drag`]): the sheet shows what moves where it goes, and it moves once, when
//! the key goes up. Presses one after another are one run, with one undo step. A run counts whole steps
//! and multiplies once, so five steps end where one step of five does.
use cad_values::Vec2;
use egui::{Key, Modifiers};
use solidcraft_engine::doc::display_units::unit_scale;

use super::view_tools;
use crate::dim_view::{self, Dragged, Landed};
use crate::{SolveApp, drawing_workspace};

/// A step in millimetres of paper, and in inches on a drawing in inches.
const STEP_MM: f64 = 1.0;
const STEP_IN: f64 = 0.05;
/// The steps a press with Shift takes.
const SHIFT_STEPS: i64 = 5;
/// Seconds with no arrow down that end a run.
const RUN_ENDS_S: f64 = 1.0;

const ARROWS: [Key; 4] = [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown];

/// What a run moves and where: the window whose keys lead it, the design, drawing and sheet shown, and
/// the objects selected. A run ends when any of it changes.
#[derive(Clone, Debug, PartialEq)]
struct Target {
    window: egui::ViewportId,
    session: u64,
    drawing: u64,
    sheet: u64,
    objects: Vec<u64>,
}

impl Target {
    /// What an arrow pressed in `ctx`'s window moves now; none with nothing selected.
    fn now(app: &SolveApp, ctx: &egui::Context) -> Option<Target> {
        let drawing = app.session.open_drawing?;
        let sheet = super::active_sheet(app)?;
        let objects = view_tools::selected(app, drawing);
        (!objects.is_empty()).then(|| Target { window: ctx.viewport_id(), session: app.session.uid, drawing, sheet, objects })
    }

    /// Whether what it moves is still there to move: its drawing open, with every one of its objects.
    fn there(&self, app: &SolveApp) -> bool {
        self.session == app.session.uid
            && app.session.open_drawing == Some(self.drawing)
            && app.session.doc.drawing(self.drawing).is_some_and(|drawing| self.objects.iter().all(|object| drawing.has_object(*object)))
    }
}

/// A run of arrow presses.
#[derive(Clone, Debug)]
pub(crate) struct Run {
    target: Target,
    /// The step in millimetres of paper.
    step_mm: f64,
    /// The steps taken, across and up.
    steps: [i64; 2],
    /// What has moved so far; the rest of the way is only shown.
    landed: Landed,
    /// When the last arrow went up; none while one is down.
    let_go: Option<f64>,
}

impl Run {
    fn way(&self) -> Vec2 {
        Vec2::new(self.steps[0] as f64 * self.step_mm, self.steps[1] as f64 * self.step_mm)
    }

    /// Whether another press belongs to this run: the same things on the same sheet, no undo step made
    /// or taken back since, nothing it showed dropped, and no pause.
    fn goes_on(&self, app: &SolveApp, target: Option<&Target>) -> bool {
        target == Some(&self.target)
            && self.landed.on_top(app)
            && (dim_view::led_by_keys() || self.way() == self.landed.way)
            && self.let_go.is_none_or(|at| app.now - at <= RUN_ENDS_S)
    }
}

/// The steps `key` takes with `mods` held, across and up the paper: one, or [`SHIFT_STEPS`] with Shift.
/// None for any other key, and with Ctrl or Alt.
pub(super) fn steps(key: Key, mods: Modifiers) -> Option<[i64; 2]> {
    if mods.ctrl || mods.command || mods.mac_cmd || mods.alt {
        return None;
    }
    let by = if mods.shift { SHIFT_STEPS } else { 1 };
    match key {
        Key::ArrowLeft => Some([-by, 0]),
        Key::ArrowRight => Some([by, 0]),
        Key::ArrowUp => Some([0, by]),
        Key::ArrowDown => Some([0, -by]),
        _ => None,
    }
}

/// The step in millimetres of paper of a drawing that measures in `units`.
pub(super) fn step_mm(units: &str) -> f64 {
    let (per_mm, name) = unit_scale(units);
    if name == unit_scale("in").1 { STEP_IN / per_mm } else { STEP_MM }
}

/// Whether an arrow pressed in `ctx`'s window is the sheet's: no field, menu, window, table cell or
/// Browser row has the keyboard, no sheet sketch is being edited and no tool is in hand.
fn has_keys(app: &SolveApp, ctx: &egui::Context) -> bool {
    crate::toolbar::drawing_keys(app)
        && crate::toolbar::design_shown(app)
        && app.session.active_sketch.is_none()
        && app.dialog.is_none()
        && !drawing_workspace::tool_in_hand(app)
        && !dim_view::editing()
        && !drawing_workspace::table_window::editing(app, ctx)
        && !crate::navigation::view_keys_blocked(app, ctx, None)
        && !(app.preferences.browser_arrow_keys && app.tree.content.browser_focused())
}

/// Moves what is selected on the sheet by the arrow `key` (true: the key was the sheet's). `repeat`: the
/// key is held down and the platform sends it again.
pub(crate) fn key(app: &mut SolveApp, ctx: &egui::Context, key: Key, mods: Modifiers, repeat: bool) -> bool {
    let Some([across, up]) = steps(key, mods) else { return false };
    if !has_keys(app, ctx) {
        return false;
    }
    let Some(target) = Target::now(app, ctx) else { return false };
    // Not under a drag, or any other press of the pointer.
    if ctx.input(|input| input.pointer.any_down()) {
        return true;
    }
    if app.drawing_workspace.nudge.as_ref().is_some_and(|run| !run.goes_on(app, Some(&target))) {
        end(app);
    }
    // A key still held from before the run, or after Esc or another command ended it, moves nothing
    // until it is pressed again.
    if repeat && app.drawing_workspace.nudge.as_ref().is_none_or(|run| run.let_go.is_some()) {
        return true;
    }
    let mut run = match app.drawing_workspace.nudge.take() {
        Some(run) => run,
        None => {
            let doc = &app.session.doc;
            let step_mm = doc.drawing(target.drawing).map_or(STEP_MM, |drawing| step_mm(doc.drawing_units(drawing)));
            Run { target, step_mm, steps: [0; 2], landed: Landed::nothing(app), let_go: None }
        }
    };
    run.let_go = None;
    run.steps = [run.steps[0].saturating_add(across), run.steps[1].saturating_add(up)];
    let shown = dim_view::led_by_keys();
    if !shown {
        let items = run.target.objects.iter().map(|object| (Dragged::Drawing(*object), Vec2::ZERO)).collect();
        dim_view::begin_keys_drag(app, items, &run.landed);
    }
    dim_view::keys_drag_to(run.way());
    // A press moves at once, so a tap never shows a copy. A provisional design (its tab still
    // rebuilding) queues commands where Esc can't take them back: there only the key going up moves it.
    if !repeat && !shown && !app.session.provisional {
        match dim_view::land_keys_drag(app) {
            Some(landed) => run.landed = landed,
            None => return true,
        }
    }
    app.drawing_workspace.nudge = Some(run);
    true
}

/// After the frame's keys: what a held key shows moves once no arrow is down. It moves, and the run ends,
/// when the keyboard goes elsewhere, the pointer is pressed, or the run can't go on ([`Run::goes_on`]).
pub(crate) fn on_frame(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(run) = &app.drawing_workspace.nudge else {
        // Its run went with the design it was in.
        if dim_view::led_by_keys() {
            dim_view::drag_end();
        }
        return;
    };
    // Each window has its own keys.
    if run.target.window != ctx.viewport_id() {
        return;
    }
    let (down, pressed) = ctx.input(|input| (ARROWS.iter().any(|key| input.key_down(*key)), input.pointer.any_down()));
    if pressed || !has_keys(app, ctx) || !run.goes_on(app, Target::now(app, ctx).as_ref()) {
        end(app);
    } else if !down && run.let_go.is_none() {
        let landed = if dim_view::led_by_keys() { dim_view::land_keys_drag(app) } else { Some(run.landed) };
        let now = app.now;
        // A move refused on the way ends the run: the status line says why.
        app.drawing_workspace.nudge = app.drawing_workspace.nudge.take().zip(landed).map(|(run, landed)| Run { landed, let_go: Some(now), ..run });
    }
}

/// Esc with an arrow down: everything goes back to where the run began (true: it did).
pub(crate) fn cancel(app: &mut SolveApp) -> bool {
    let Some(run) = app.drawing_workspace.nudge.take_if(|run| run.let_go.is_none()) else { return false };
    dim_view::cancel_keys_drag(app, &run.landed);
    true
}

/// Ends the run. What the sheet shows moves there, unless an undo took the run back or what it moves is
/// gone.
fn end(app: &mut SolveApp) {
    let Some(run) = app.drawing_workspace.nudge.take() else { return };
    if !dim_view::led_by_keys() {
        return;
    }
    if run.landed.undone(app) || !run.target.there(app) {
        dim_view::drag_end();
    } else {
        dim_view::land_keys_drag(app);
    }
}
