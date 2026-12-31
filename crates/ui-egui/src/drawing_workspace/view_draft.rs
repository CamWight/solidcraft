//! Edit View's changes before OK (#38702). The sheet shows them on a copy of the design, and the design stays as it is
//! until OK: its undo and redo steps, its unsaved mark, what an autosave writes and what a script reads. Each change
//! makes the copy again from the design as it is then, so nothing is undone in it. The copy keeps the views drawn so far:
//! only what a change changes is drawn again, and OK draws none again. Every command still goes to the design.
use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use solidcraft_engine::Session;
use solidcraft_engine::doc::{Document, ModelState, ids};
use solidcraft_engine::drawing_scene::{self, SheetView};
use solidcraft_engine::drawing_view::outside_as_drawn;

use crate::SolveApp;

/// What Edit View changes, not in the drawing yet.
#[derive(Clone, Debug, Default)]
pub(crate) struct Changes {
    /// What `drawing.view.edit` sets.
    pub(crate) set: Map<String, Value>,
    /// The parameters of `drawing.auto_center_mark.set`; none when the view's marks stay as they are.
    pub(crate) marks: Option<Value>,
}

impl Changes {
    /// The commands that make the changes on `view`: what the copy runs, and OK as one undo step. Marks turned off go
    /// first, so the view edit is checked without them (an exploded view takes none). Marks turned on, or changed, go
    /// after it, checked against the view's new settings.
    pub(crate) fn steps(&self, view: u64) -> Vec<(&'static str, Value)> {
        let edit = (!self.set.is_empty()).then(|| ("drawing.view.edit", json!({"view": ids::encode(view), "set": self.set})));
        let off = self.marks.as_ref().is_some_and(|params| params["enabled"] == json!(false));
        let marks = self.marks.clone().map(|params| ("drawing.auto_center_mark.set", params));
        let (first, last) = if off { (marks, None) } else { (None, marks) };
        first.into_iter().chain(edit).chain(last).collect()
    }
}

/// Edit View open on a view: its changes, and the copy the sheet shows them on.
pub(crate) struct ViewDraft {
    drawing: u64,
    view: u64,
    changes: Changes,
    /// None while nothing is changed.
    shown: Option<Shown>,
    /// How many views the status line last said lie outside the drawing area ([`say_outside`]).
    outside: usize,
}

impl ViewDraft {
    /// The design has no such view any more: it, or its drawing, was deleted.
    fn is_gone(&self, session: &Session) -> bool {
        session.doc.drawing(self.drawing).is_none_or(|drawing| drawing.view(self.view).is_none())
    }
}

struct Shown {
    copy: Session,
    /// The design the copy was made from.
    of: Made,
    /// The view and every view that follows it: what sits on them waits for OK ([`holds`]).
    views: BTreeSet<u64>,
    /// The sheet has drawn the changed views, and [`tell_outside`] has said whether they fit.
    told: bool,
}

/// The document and the model a copy was made from. A click on the sheet changes neither.
struct Made(Arc<Document>, Arc<ModelState>);

impl Made {
    fn from(session: &Session) -> Result<Self, String> {
        Ok(Self(session.doc.clone(), session.world_state().map_err(|e| e.to_string())?))
    }

    fn is_still(&self, session: &Session) -> bool {
        Arc::ptr_eq(&self.0, &session.doc) && session.world_state().is_ok_and(|model| Arc::ptr_eq(&self.1, &model))
    }
}

/// Opens Edit View's changes on `view` of the open drawing, with none made yet. False when what was open stays.
#[cfg_attr(not(test), expect(dead_code, reason = "Edit View's window opens it (#38702)"))]
pub(crate) fn open(app: &mut SolveApp, view: u64) -> bool {
    if !super::make_room(app) {
        return false;
    }
    app.drawing_workspace.view_draft =
        app.session.open_drawing.map(|drawing| ViewDraft { drawing, view, changes: Changes::default(), shown: None, outside: 0 });
    app.drawing_workspace.view_draft.is_some()
}

/// Puts all of the window's changes on the sheet, in place of those shown so far. When the drawing refuses them, says why
/// and the sheet stays as it was.
pub(crate) fn change(app: &mut SolveApp, changes: Changes) -> Result<(), String> {
    let Some(mut draft) = app.drawing_workspace.view_draft.take() else { return Ok(()) };
    draft.changes = changes;
    let drawn = draw(app, &mut draft);
    app.session.unsaved_edits = !draft.changes.steps(draft.view).is_empty();
    app.drawing_workspace.view_draft = Some(draft);
    drawn
}

/// The view Edit View is open on, when its drawing is the open one.
pub(crate) fn edited(app: &SolveApp) -> Option<u64> {
    app.drawing_workspace.view_draft.as_ref().filter(|draft| app.session.open_drawing == Some(draft.drawing)).map(|draft| draft.view)
}

/// Adds `set` to what the window changes, for a drag on the sheet. When the drawing refuses it, says why and the changes
/// stay as they were.
pub(crate) fn set(app: &mut SolveApp, set: Map<String, Value>) -> Result<(), String> {
    let Some(before) = app.drawing_workspace.view_draft.as_ref().map(|draft| draft.changes.clone()) else { return Ok(()) };
    let mut changes = before.clone();
    changes.set.extend(set);
    change(app, changes).inspect_err(|_| {
        if let Some(draft) = &mut app.drawing_workspace.view_draft {
            app.session.unsaved_edits = !before.steps(draft.view).is_empty();
            draft.changes = before;
        }
    })
}

/// Makes `draft`'s copy from the design as it is now, with its changes.
fn draw(app: &mut SolveApp, draft: &mut ViewDraft) -> Result<(), String> {
    let steps = draft.changes.steps(draft.view);
    if steps.is_empty() {
        give_back(app, draft.shown.take());
        say_outside(app, draft, 0);
        return Ok(());
    }
    let of = Made::from(&app.session)?;
    let mut copy = app.session.draft_as_shown();
    for (id, params) in &steps {
        if let Err(why) = copy.execute(id, params) {
            app.session.take_drawing_read(copy);
            return Err(why.to_string());
        }
    }
    if let Some(before) = draft.shown.take() {
        copy.take_drawing_read(before.copy);
    }
    let views = copy.drawing(steps[0].0).map(|drawing| drawing.with_projected(&BTreeSet::from([draft.view]))).unwrap_or_default();
    draft.shown = Some(Shown { copy, of, views, told: false });
    Ok(())
}

/// The design takes what the copy drew that shows the same there.
fn give_back(app: &mut SolveApp, shown: Option<Shown>) {
    if let Some(shown) = shown {
        app.session.take_drawing_read(shown.copy);
    }
}

/// Once the sheet shows the changed views as they are now, says how many of them lie outside the drawing area, as placing
/// views does. The copy didn't measure them, so a turn doesn't wait for that; a view turned again since isn't drawn yet
/// and says nothing. `view` is what the sheet shows of `sheet`.
pub(crate) fn tell_outside(app: &mut SolveApp, sheet: u64, view: &SheetView) {
    let open = app.session.open_drawing;
    let Some(mut draft) = app.drawing_workspace.view_draft.take_if(|draft| open == Some(draft.drawing)) else { return };
    let outside = draft.shown.as_ref().filter(|shown| !shown.told).and_then(|shown| {
        let drawing = shown.copy.drawing(drawing_scene::CMD).ok().filter(|drawing| drawing.view(draft.view).is_some_and(|one| one.sheet == sheet))?;
        outside_as_drawn(drawing, sheet, view, shown.copy.views_drawn_first()?).ok()?
    });
    if let (Some(outside), Some(shown)) = (outside, &mut draft.shown) {
        shown.told = true;
        say_outside(app, &mut draft, outside);
    }
    app.drawing_workspace.view_draft = Some(draft);
}

/// Says in the status line that `outside` of the changed views lie outside the drawing area, when that isn't what it last
/// said. With none left there, what it said goes.
fn say_outside(app: &mut SolveApp, draft: &mut ViewDraft, outside: usize) {
    let before = std::mem::replace(&mut draft.outside, outside);
    let words = |count: usize| tr!("ui.drawing_settings.outside", count = &count.to_string()).to_string();
    if outside == before {
        return;
    }
    if outside > 0 {
        app.set_status(words(outside), false);
    } else if app.status.as_ref().is_some_and(|(text, ..)| *text == words(before)) {
        app.status = None;
    }
}

/// Before the sheet is drawn: a design changed since (a script, an undo, a note dragged) gets a new copy with the same
/// changes. When it can't take them any more the sheet shows the design, and the changes wait for OK to say why again.
/// Beside another drawing the changes wait.
pub(crate) fn follow_design(app: &mut SolveApp) {
    close_without_view(app);
    let open = app.session.open_drawing;
    let Some(mut draft) = app.drawing_workspace.view_draft.take_if(|draft| open == Some(draft.drawing)) else { return };
    if draft.shown.as_ref().is_some_and(|shown| !shown.of.is_still(&app.session))
        && let Err(why) = draw(app, &mut draft)
    {
        give_back(app, draft.shown.take());
        app.set_status(why, true);
    }
    app.drawing_workspace.view_draft = Some(draft);
}

/// With its view or its drawing deleted, Edit View has nothing left to edit: it closes and says so. Asked in every
/// frame, because the tab of a deleted drawing draws no sheet.
pub(super) fn close_without_view(app: &mut SolveApp) {
    let session = &app.session;
    let Some(draft) = app.drawing_workspace.view_draft.take_if(|draft| draft.is_gone(session)) else { return };
    give_back(app, draft.shown);
    app.session.unsaved_edits = false;
    app.set_status(tr!("ui.drawing_view_settings.view_gone").to_string(), true);
}

/// Puts the changes in their drawing as one undo step, and leaves Edit View open. False when the drawing refuses them, and
/// the status line says why. With the view gone there is nothing to keep.
pub(super) fn keep(app: &mut SolveApp) -> bool {
    close_without_view(app);
    let Some(mut draft) = app.drawing_workspace.view_draft.take() else { return true };
    let steps = draft.changes.steps(draft.view);
    let kept = app.run_as_one_on(draft.drawing, &steps);
    if let Ok(replies) = &kept
        && !steps.is_empty()
    {
        draft.changes = Changes::default();
        give_back(app, draft.shown.take());
        app.session.unsaved_edits = false;
        // The command measured them, also when the sheet hadn't drawn them yet.
        let outside = replies.iter().filter_map(|reply| reply["outside"].as_array()).map(Vec::len).sum();
        say_outside(app, &mut draft, outside);
        draft.outside = 0;
    }
    app.drawing_workspace.view_draft = Some(draft);
    kept.map_err(|why| app.set_status(why, true)).is_ok()
}

/// OK, or a tool that takes Edit View's place. It stays open while the drawing refuses its changes.
pub(super) fn leave(app: &mut SolveApp) {
    if keep(app) {
        app.drawing_workspace.view_draft = None;
    }
}

/// Cancel: the changes go. Whether Edit View was open.
pub(super) fn cancel(app: &mut SolveApp) -> bool {
    let Some(mut draft) = app.drawing_workspace.view_draft.take() else { return false };
    give_back(app, draft.shown.take());
    say_outside(app, &mut draft, 0);
    app.session.unsaved_edits = false;
    true
}

/// Whether the sheet of the drawing open shows the copy.
pub(crate) fn is_shown(app: &SolveApp) -> bool {
    app.drawing_workspace.view_draft.as_ref().is_some_and(|draft| draft.shown.is_some() && app.session.open_drawing == Some(draft.drawing))
}

/// The session the sheet of the drawing open is drawn from. It is only for reading what is drawn: a command goes to the
/// design.
pub(crate) fn sheet_session(app: &mut SolveApp) -> &mut Session {
    let copy = is_shown(app);
    session_of(app, copy)
}

/// The `copy`, while there is one, else the design's session.
pub(crate) fn session_of(app: &mut SolveApp, copy: bool) -> &mut Session {
    match &mut app.drawing_workspace.view_draft {
        Some(ViewDraft { shown: Some(shown), .. }) if copy => &mut shown.copy,
        _ => &mut app.session,
    }
}

/// Whether what sits on `view` waits for OK. The sheet shows the view as the design doesn't have it yet, so a pick or a
/// drag there would be measured on the wrong one.
pub(crate) fn holds(app: &SolveApp, view: u64) -> bool {
    is_shown(app) && app.drawing_workspace.view_draft.as_ref().and_then(|draft| draft.shown.as_ref()).is_some_and(|shown| shown.views.contains(&view))
}

/// Before an edit of `view` made on the sheet itself, such as a section flipped by a double-click: changes that hold it
/// go in the drawing first, as OK does. False when the drawing refuses them.
pub(crate) fn ok_before_edit(app: &mut SolveApp, view: u64) -> bool {
    if holds(app, view) {
        leave(app);
    }
    !holds(app, view)
}
