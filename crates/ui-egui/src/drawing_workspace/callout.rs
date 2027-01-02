//! The Drawing workspace's Hole Callout and Chamfer Note tools, and a placed callout's window (#36468,
//! #13028, #27222). They are one tool with two kinds of edge to pick ([`CalloutKind`]).
//!
//! The tool picks an edge of a hole (or of a chamfer) with the drawing tools' shared pick, and shades only
//! the edges it takes ([`under`]). The callout then follows the pointer as it will be placed; a click on
//! another hole of the same feature adds a leader to it, a click on one that has a leader takes it away, and
//! a click anywhere else places the callout, in one undo step. The tool stays in hand; Esc drops the picks,
//! then leaves the tool. What a callout says, and which feature an edge is of, are the engine's.
//!
//! Its window is the note's ([`note_format`]): the same bar and box, where what the model says stands as green
//! pieces ([`CalloutText`]), with a button for each piece and the callout's decimals under it. A placed
//! callout's window is the same. OK sends what was changed as one `drawing.note.edit`. While it is open, a click on an
//! edge of the callout's own feature gives it a leader or takes one away, at once ([`leaders_on_sheet`]); which
//! hole it reads, where its arrows end and how wide its lines are is dragged on the sheet. How far its text is turned is
//! the note's row too ([`Angle`]).

use std::sync::Arc;

use cad_values::{Seg2, Vec2};
use serde_json::{Map, Value, json};
use solidcraft_engine::cmd::NoteDrag;
use solidcraft_engine::doc::{
    ModelState,
    drawing::{
        callout::{CalloutKind, Piece, Source},
        dimension::{MAX_DECIMALS, fractions_in},
        note::{Branch, LeaderText, Note},
    },
    ids,
};
use solidcraft_engine::drawing_callout::{self, LEFT_OUT, READ_OTHERWISE, TYPED_OVER, add_command, place_on_edge, placed_pieces};
use solidcraft_engine::geom::{Vec2Geom, cell::HAlign};
use solidcraft_theme::Tokens;

use super::callout_text::CalloutText;
use super::note_format::Angle;
use super::{Tool, close_panel, drop_panel, edge_pick, note, note_format};
use crate::{
    SolveApp,
    drawing_sheet_page::{Marks, OnScreen},
    ui_kit::{self, Action, BackingTooltipExt as _},
};

const EDIT: &str = "drawing.note.edit";

/// The ribbon command of `kind`'s tool, whose icon heads its window.
pub(crate) fn command(kind: CalloutKind) -> &'static str {
    match kind {
        CalloutKind::Hole => "drawing.hole_callout.planned",
        CalloutKind::Chamfer => "drawing.note.chamfer",
    }
}

pub(crate) fn title(kind: CalloutKind) -> &'static str {
    match kind {
        CalloutKind::Hole => tr!("cmd.drawing_hole_callout"),
        CalloutKind::Chamfer => tr!("cmd.drawing.note.chamfer"),
    }
}

/// A callout's options as its window has them. Its alignment, its height and where it stands against its leader are its
/// text's.
#[derive(Clone, Debug)]
struct Form {
    text: CalloutText,
    angle: Angle,
    /// The decimals of its lengths; none for the drawing's.
    decimals: Option<u8>,
}

impl Form {
    /// A new callout's: the ones its command starts one with, on its leader's line.
    fn new(kind: CalloutKind) -> Form {
        let mut text = CalloutText::new(kind);
        (text.styled.align, text.styled.leader_text) = (Some(HAlign::Left), Some(LeaderText::OnLine));
        Form { text, angle: Angle::default(), decimals: None }
    }

    /// Why no callout can be saved with them; none when one can.
    fn unready(&self) -> Option<String> {
        note_format::unready(self.text.is_edited() && self.text.is_blank(), self.text.too_long(), &self.angle)
    }

    /// Whether a callout can be saved with them.
    fn is_ready(&self) -> bool {
        self.unready().is_none()
    }
}

/// An edge of a hole or a chamfer in a view, that a callout's leader can end on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Target {
    view: u64,
    /// The hole or chamfer it is an edge of.
    of: Source,
    body: String,
    index: usize,
    path: Vec<u64>,
    shape: edge_pick::Shape,
    stroke: Vec<Seg2>,
}

impl Target {
    /// The line `picked` of view `view`, when a `kind` callout can point at it: an edge of a hole or a chamfer, or
    /// a hole's side line, which stands for its rim. Otherwise why not; no reason for a line that is no edge.
    fn new(app: &SolveApp, kind: CalloutKind, view: u64, picked: &edge_pick::Picked) -> Result<Target, Option<String>> {
        let index = match picked.of {
            edge_pick::Of::Edge(index) => index,
            edge_pick::Of::Outline(_) => {
                let [rim, _] = edge_pick::with_outline(app, view, picked.clone()).ends.ok_or(None::<String>)?;
                rim
            }
            edge_pick::Of::Flat(_) => return Err(None),
        };
        let edge = edge_pick::Picked { of: edge_pick::Of::Edge(index), ..picked.clone() };
        let reference = edge.reference(app).ok_or(None::<String>)?;
        let of = Source::of_edge(&app.session.doc, kind, &reference).map_err(|why| Some(why.to_string()))?;
        let edge_pick::Picked { body, path, shape, stroke, .. } = edge;
        Ok(Target { view, of, body, index, path, shape, stroke })
    }

    /// The edge as the drawing commands take it: a leader on it aims at the hole's centre.
    fn edge(&self) -> Value {
        json!({"body": self.body, "index": self.index, "path": self.path})
    }

    /// The edge named by the place on it the view draws nearest `point` of the sheet, for a leader that
    /// ends there.
    fn place(&self, app: &SolveApp, point: Vec2) -> Option<Value> {
        let at = place_on_edge(&app.session, self.view, &self.body, self.index, &self.path, point)?;
        Some(json!({"point": [at.x, at.y, at.z], "path": self.path}))
    }

    pub(crate) fn paint(&self, painter: &egui::Painter, at: OnScreen) {
        edge_pick::paint_pick(painter, at, self.shape, &self.stroke);
    }
}

/// What the line last under the pointer is to a callout, worked out once for each line.
pub(super) struct Hover {
    kind: CalloutKind,
    revision: u64,
    picked: edge_pick::Picked,
    target: Option<Target>,
}

/// The edge a `kind` callout could point at under paper point `point`, looked up once while the pointer rests
/// on one line ([`edge_pick::hovered`]).
pub(crate) fn under(app: &mut SolveApp, kind: CalloutKind, at: OnScreen, sheet: u64, point: Vec2, band: f64) -> Option<Target> {
    let (view, picked) = edge_pick::hovered(app, at, sheet, point, band, true)?;
    let revision = app.session.revision;
    let kept = app.drawing_workspace.callout_hover.take().filter(|h| h.kind == kind && h.revision == revision && h.picked.same(&picked));
    let hover = kept.unwrap_or_else(|| Hover { kind, revision, target: Target::new(app, kind, view, &picked).ok(), picked });
    let target = hover.target.clone();
    app.drawing_workspace.callout_hover = Some(hover);
    target
}

/// Says on the status line why a click did nothing.
fn say(app: &mut SolveApp, words: &str) {
    app.set_status(words.to_owned(), true);
}

/// What a tool in hand has: its options, kept from one callout to the next, and its picks.
pub(super) struct Draft {
    kind: CalloutKind,
    form: Form,
    picks: Option<Picks>,
}

impl Draft {
    fn new(kind: CalloutKind) -> Draft {
        Draft { kind, form: Form::new(kind), picks: None }
    }

    /// The draft of the `kind` tool in hand, its picks dropped if the design has changed since.
    fn take(app: &mut SolveApp, kind: CalloutKind) -> Draft {
        let revision = app.session.revision;
        let mut draft = app.drawing_workspace.callout.take().filter(|draft| draft.kind == kind).unwrap_or_else(|| Draft::new(kind));
        draft.picks = draft.picks.filter(|picks| picks.revision == revision);
        draft
    }

    /// Reads the callout again when an option or a pick changed, and shows what its pieces say.
    fn read(&mut self, app: &SolveApp) {
        match &mut self.picks {
            Some(picks) => picks.read(app, self.kind, &mut self.form),
            None => self.form.text.read(Vec::new()),
        }
    }
}

/// The holes picked for the next callout, all of one feature in one view, on one sheet as of one revision
/// of the design: a moved view or an undo drops them.
struct Picks {
    sheet: u64,
    revision: u64,
    /// Its leaders, the one it reads first.
    leaders: Vec<Target>,
    shown: Option<Shown>,
}

/// The callout about to be placed, for the parameters it was read with, and its marks with the text at a
/// paper point.
struct Shown {
    params: Value,
    draft: Result<drawing_callout::Draft, String>,
    marks: Option<(Vec2, Marks)>,
}

impl Picks {
    /// What the add command takes for them with options `form`, but the place. A text or an angle that can't be saved is
    /// left out: the callout is then read for its pieces only.
    fn params(&self, form: &Form) -> Option<Value> {
        let (first, others) = self.leaders.split_first()?;
        let mut params = Map::from_iter([("view".to_owned(), json!(ids::encode(first.view))), ("edge".to_owned(), first.edge())]);
        if !others.is_empty() {
            params.insert("edges".into(), others.iter().map(Target::edge).collect());
        }
        if let Some(text) = form.text.content().filter(|_| form.text.is_ready()) {
            params.insert("text".into(), json!(text));
        }
        if let Some(decimals) = form.decimals {
            params.insert("decimals".into(), json!(decimals));
        }
        if let Some(align) = form.text.styled.align {
            params.insert("align".into(), json!(note::word(align)));
        }
        if let Some(cap_mm) = form.text.styled.cap_mm {
            params.insert("cap_mm".into(), json!(cap_mm));
        }
        if let Some(leader_text) = form.text.styled.leader_text {
            params.insert("leader_text".into(), json!(leader_text));
        }
        if let Some(degrees) = form.angle.degrees().filter(|degrees| *degrees != 0.0) {
            params.insert("rotation".into(), json!(degrees));
        }
        Some(Value::Object(params))
    }

    /// Adds a leader to `target`, or takes its own away: whether any leader is left.
    fn toggle(&mut self, target: Target) -> bool {
        match self.leaders.iter().position(|one| one.of == target.of) {
            Some(at) => {
                self.leaders.remove(at);
            }
            None => self.leaders.push(target),
        }
        !self.leaders.is_empty()
    }

    /// Reads the callout again when an option or a pick changed since: from the engine, once, not for each
    /// place the pointer takes it. The text shows what its pieces say.
    fn read(&mut self, app: &SolveApp, kind: CalloutKind, form: &mut Form) {
        let Some(params) = self.params(form) else { return };
        if self.shown.as_ref().is_some_and(|shown| shown.params == params) {
            return;
        }
        let mut placed = params.clone();
        placed["at"] = json!([0.0, 0.0]);
        let draft = drawing_callout::Draft::new(&app.session, kind, &placed);
        let draft = draft.map_err(|error| super::plain_refusal(add_command(kind), &error.to_string()));
        if let Ok(draft) = &draft {
            form.text.read(draft.pieces().to_vec());
        }
        self.shown = Some(Shown { params, draft, marks: None });
    }

    /// Why no callout can be placed on them, if none can.
    fn refused(&self) -> Option<&String> {
        self.shown.as_ref()?.draft.as_ref().err()
    }

    /// The centre of the view they are in, on its sheet.
    fn centre(&self, app: &SolveApp) -> Option<Vec2> {
        let first = self.leaders.first()?;
        app.session.drawing("drawing.inspect").ok()?.view_centre(first.view).ok()
    }
}

impl Shown {
    /// The callout as the sheet will draw it with its text at `point`, in the accent colour as every preview
    /// is; `centre` is its view's. Laid out again only when the pointer has moved a pixel.
    fn paint(&mut self, app: &SolveApp, painter: &egui::Painter, at: OnScreen, point: Vec2, centre: Vec2) {
        let Ok(draft) = &mut self.draft else { return };
        let near = |drawn: Vec2| drawn.dist(point) * edge_pick::at_scale(at) <= edge_pick::RELAYOUT_PX;
        if self.marks.as_ref().is_none_or(|(drawn, _)| !near(*drawn)) {
            let to = point - centre;
            let scene = draft.scene(&app.session, [to.x, to.y]).ok();
            self.marks = scene.map(|scene| (point, Marks::of(&scene, 0, note::PREVIEW_TOLERANCE_MM)));
        }
        if let Some((_, marks)) = &self.marks {
            at.paint_preview(painter, marks, Vec2::ZERO, Tokens::get().accent);
        }
    }
}

/// The callout tool in hand, if one is.
fn in_hand(app: &SolveApp) -> Option<CalloutKind> {
    match app.drawing_workspace.options {
        Some(Tool::Callout(kind, None)) => Some(kind),
        _ => None,
    }
}

/// How many holes or chamfers are picked for the next callout, for tests.
#[cfg(test)]
pub(crate) fn leaders_picked(app: &SolveApp) -> usize {
    app.drawing_workspace.callout.as_ref().and_then(|draft| draft.picks.as_ref()).map_or(0, |picks| picks.leaders.len())
}

/// Whether a callout tool in hand takes the sheet's clicks.
pub(crate) fn takes_clicks(app: &SolveApp) -> bool {
    in_hand(app).is_some()
}

/// The first Esc: drops the tool's picks and keeps the tool. Whether there were any.
pub(crate) fn clear_picks(app: &mut SolveApp) -> bool {
    app.drawing_workspace.callout.as_mut().is_some_and(|draft| draft.picks.take().is_some())
}

/// The edge a click picks: the views out of date are drawn first, so it is one of the model as it is now. A
/// line no `kind` callout can point at says why on the status line.
fn clicked_target(app: &mut SolveApp, kind: CalloutKind, sheet: u64, point: Vec2, band: f64) -> Option<Target> {
    match edge_pick::pick(app, sheet, point, band, true) {
        Ok(hit) => {
            let (view, picked) = hit?;
            let target = Target::new(app, kind, view, &picked);
            if let Err(why) = &target {
                match (why, kind) {
                    (Some(why), _) => super::say_plainly(app, add_command(kind), why),
                    (None, CalloutKind::Hole) => say(app, tr!("ui.drawing_callout.not_hole")),
                    (None, CalloutKind::Chamfer) => say(app, tr!("ui.drawing_callout.not_chamfer")),
                }
            }
            target.ok()
        }
        Err(error) => {
            // What lies under the pointer, not a command's words.
            app.set_status(error, true);
            None
        }
    }
}

/// The tool at paper point `point` of sheet `sheet`: an edge within `band` millimetres is what a click picks, and is
/// shaded before it.
pub(crate) fn on_sheet(app: &mut SolveApp, painter: &egui::Painter, at: OnScreen, sheet: u64, point: Vec2, band: f64, clicked: bool) {
    let Some(kind) = in_hand(app) else { return };
    let mut draft = Draft::take(app, kind);
    let picks = draft.picks.take().filter(|picks| picks.sheet == sheet);
    let first = picks.as_ref().and_then(|picks| picks.leaders.first()).map(|first| (first.view, first.of.feature()));
    let target = if clicked && first.is_none() { clicked_target(app, kind, sheet, point, band) } else { under(app, kind, at, sheet, point, band) };
    // Another view's edge is no leader of this callout: a click there places it.
    let target = target.filter(|target| first.is_none_or(|(view, _)| view == target.view));
    // Over an edge a click picks it, so the callout isn't shown there.
    let picks_here = target.is_some();
    if let Some(target) = &target {
        target.paint(painter, at);
    }
    draft.picks = match (picks, target) {
        (picks, _) if !clicked => picks,
        (None, None) => None,
        (None, Some(target)) => {
            // The click may have drawn a view again first.
            let mut picks = Picks { sheet, revision: app.session.revision, leaders: vec![target], shown: None };
            picks.read(app, kind, &mut draft.form);
            // One no callout can be placed on, in a view with breaks say, is refused here, before its text is typed.
            match picks.refused().cloned() {
                Some(why) => {
                    say(app, &why);
                    None
                }
                None => Some(picks),
            }
        }
        (Some(mut picks), Some(target)) => {
            if first.is_some_and(|(_, feature)| feature == target.of.feature()) {
                picks.toggle(target).then_some(picks)
            } else {
                say(app, tr!("ui.drawing_callout.other_feature"));
                Some(picks)
            }
        }
        (Some(picks), None) => {
            draft.form.angle.say_refused(painter.ctx());
            place(app, kind, picks, &mut draft.form, point)
        }
    };
    draft.read(app);
    let ready = draft.form.is_ready();
    if let Some(picks) = &mut draft.picks {
        for leader in &picks.leaders {
            leader.paint(painter, at);
        }
        let centre = picks.centre(app);
        if let (Some(shown), Some(centre), true) = (&mut picks.shown, centre, ready && !picks_here) {
            shown.paint(app, painter, at, point, centre);
        }
    }
    app.drawing_workspace.callout = Some(draft);
}

/// Adds the callout with its text at `point`, unless its text or its angle can't be saved, which its window shows. The
/// tool starts again with its options but the text, which was typed for this one. Refused, the picks stay, and the
/// status line says why.
fn place(app: &mut SolveApp, kind: CalloutKind, picks: Picks, form: &mut Form, point: Vec2) -> Option<Picks> {
    if !form.is_ready() {
        return Some(picks);
    }
    let (Some(mut params), Some(centre)) = (picks.params(form), picks.centre(app)) else { return Some(picks) };
    // On paper, from the view's centre, so it moves with the view.
    let to = point - centre;
    params["at"] = json!([to.x, to.y]);
    match app.run(add_command(kind), params) {
        Ok(_) => {
            form.text.clear();
            None
        }
        Err(error) => {
            super::say_plainly(app, add_command(kind), &error);
            Some(picks)
        }
    }
}

/// What the engine warns of, in the window's language, a line each; none when it warns of nothing. That a text doesn't
/// follow the model, or leaves a part of it out, the window says by itself, as it is typed.
fn warned<'a>(warnings: impl Iterator<Item = &'a str>) -> Option<String> {
    let said = |warning: &str| match warning.strip_suffix(READ_OTHERWISE) {
        Some(count) => tr!("ui.drawing_callout.read_otherwise", count = count),
        None => crate::i18n::tr_diagnostic(warning),
    };
    let of_text = |warning: &&str| warning.starts_with(TYPED_OVER) || warning.ends_with(LEFT_OUT);
    let lines: Vec<String> = warnings.filter(|warning| !of_text(warning)).map(said).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// What a window says under its text.
#[derive(Default)]
struct Says<'a> {
    /// What a click on the sheet does next.
    step: &'a str,
    /// The callout has its hole or chamfer, so its text has something to follow.
    found: bool,
    /// Why the callout can't be placed, or why what it reads isn't found.
    refused: Option<&'a str>,
    warning: Option<&'a str>,
    /// The drawing writes its lengths as fractions, which have no decimals.
    fractions: bool,
}

/// Whether the open drawing writes a callout's lengths as fractions.
fn in_fractions(app: &SolveApp) -> bool {
    app.session.drawing("drawing.inspect").is_ok_and(|d| fractions_in(app.session.doc.drawing_units(d), d.length_format).is_some())
}

/// The rows of a callout's window, new or placed: the note's bar and box, a button for each piece, where its
/// text stands, how far it is turned, and the decimals.
fn rows(ui: &mut egui::Ui, kind: CalloutKind, form: &mut Form, says: &Says<'_>) {
    // The names are in the app's language already: shown as they are, never looked up again.
    let _verbatim = solidcraft_ui_text::resolved_labels();
    // The inset's own margin: the rules and the grounds go to the panel's edges.
    let margin = Tokens::get().space_12;
    let id = ui.scope_id().with("callout_text");
    let follows = if form.text.is_typed_over() {
        tr!("ui.drawing_callout.typed_over")
    } else {
        match kind {
            CalloutKind::Hole => tr!("ui.drawing_callout.follows_hole"),
            CalloutKind::Chamfer => tr!("ui.drawing_callout.follows_chamfer"),
        }
    };
    let left_out = form.text.left_out().join("\n");
    let too_long = form.text.too_long();
    note_format::body(
        ui,
        id,
        &mut form.text.styled,
        margin,
        |_| too_long,
        |ui, _| {
            if says.found {
                ui_kit::text(ui, follows, ui_kit::Text::Note("drawing_callout_follows"));
            }
            if !left_out.is_empty() {
                ui_kit::text(ui, &left_out, ui_kit::Text::Report("drawing_callout_left_out", false));
            }
            if !says.step.is_empty() {
                ui_kit::text(ui, says.step, ui_kit::Text::Note("drawing_callout_step"));
            }
            if let Some(warning) = says.warning {
                ui_kit::text(ui, warning, ui_kit::Text::Report("drawing_callout_warning", false));
            }
            if let Some(why) = says.refused {
                ui_kit::text(ui, why, ui_kit::Text::Error("drawing_callout_refused"));
            }
        },
    );
    ui.add_space(margin);
    ui_kit::section_heading(ui, tr!("ui.insert"));
    ui.horizontal_wrapped(|ui| {
        for (piece, name, on) in form.text.buttons() {
            let width = ui_kit::ContentWidth::button(ui, name);
            note_format::make_room(ui, width);
            let pressed = ui_kit::button(ui, name, ui_kit::Button::Enabled(on));
            crate::scenario::publish_target(&format!("drawing:callout:insert:{}", piece.key()), pressed.rect);
            if pressed.clicked() {
                form.text.styled.insert_field_apart(piece.part());
                note_format::goes_on_typing(ui, id, &form.text.styled);
            }
            if let Some(why) = form.text.no_tolerance().filter(|_| piece == Piece::Tolerance) {
                pressed.backing_on_disabled_hover_text(why);
            }
        }
    });
    note_format::leader_row(ui, &mut form.text.styled);
    form.angle.row(ui);
    // A tolerance is written in decimals beside a fraction too.
    decimals_row(ui, &mut form.decimals, !says.fractions || form.text.has_tolerance());
}

/// The numbers of decimals a callout can have, as its list shows them.
const DECIMALS: [&str; MAX_DECIMALS as usize + 1] = ["0", "1", "2", "3", "4", "5", "6"];

/// The decimals of a callout's lengths, grey where they change nothing (`on` is false).
fn decimals_row(ui: &mut egui::Ui, decimals: &mut Option<u8>, on: bool) {
    let mut options = vec![tr!("ui.drawing_panel.text_way_drawing")];
    options.extend(DECIMALS);
    let mut chosen = decimals.map_or(0, |n| usize::from(n) + 1);
    let row = |ui: &mut egui::Ui| ui_kit::choice_row(ui, tr!("ui.drawing_panel.decimals"), "drawing_callout_decimals", &mut chosen, &options);
    let picked = ui.add_enabled_ui(on, row).inner;
    if picked.changed() {
        *decimals = chosen.checked_sub(1).and_then(|n| u8::try_from(n).ok());
    }
    if !on {
        picked.backing_on_disabled_hover_text(tr!("ui.drawing_callout.fractions"));
    }
}

/// A callout's window: of the `kind` tool in hand, or of placed callout `selected`. `pressed`: the button of its last
/// row ([`buttons`]) just pressed.
pub(super) fn window(app: &mut SolveApp, ui: &mut egui::Ui, kind: CalloutKind, selected: Option<u64>, pressed: Option<Action>) {
    match selected {
        Some(id) => editor(app, ui, kind, id, pressed),
        None => tool(app, ui, kind, pressed),
    }
}

/// The window's last row, the note's, fixed under the others ([`note_format::footer`]). The tool's has no OK: a click on
/// the sheet places its callout. The button pressed.
pub(super) fn buttons(app: &mut SolveApp, ui: &mut egui::Ui, kind: CalloutKind, selected: Option<u64>) -> Option<Action> {
    let Some(id) = selected else {
        let mut draft = Draft::take(app, kind);
        let shown = note_format::footer(ui, &mut draft.form.text.styled, false, None);
        app.drawing_workspace.callout = Some(draft);
        return shown;
    };
    let mut edit = Edit::open(app, kind, id)?;
    let unready = edit.form.unready();
    let shown = note_format::footer(ui, &mut edit.form.text.styled, true, unready);
    app.drawing_workspace.callout_edit = Some(edit);
    shown
}

/// The tool's window. Cancel leaves the tool.
fn tool(app: &mut SolveApp, ui: &mut egui::Ui, kind: CalloutKind, pressed: Option<Action>) {
    let mut draft = Draft::take(app, kind);
    // Read here too: an option changes with the pointer on the window, not on the sheet.
    draft.read(app);
    let read = draft.picks.as_ref().and_then(|picks| picks.shown.as_ref()?.draft.as_ref().ok());
    let warning = read.and_then(|read| warned(read.warnings().iter().map(String::as_str)));
    let refused = draft.picks.as_ref().and_then(Picks::refused).cloned();
    let step = match (&draft.picks, kind) {
        // A click places nothing without a text, nor one too long, which the line under the text says.
        (Some(_), _) if !draft.form.text.is_ready() => {
            if draft.form.text.is_blank() {
                tr!("ui.note_type_first")
            } else {
                ""
            }
        }
        (Some(_), _) => tr!("ui.drawing_callout.place"),
        (None, CalloutKind::Hole) => tr!("ui.drawing_callout.pick_hole"),
        (None, CalloutKind::Chamfer) => tr!("ui.drawing_callout.pick_chamfer"),
    };
    let says = Says { step, found: draft.picks.is_some(), refused: refused.as_deref(), warning: warning.as_deref(), fractions: in_fractions(app) };
    super::inset(ui, |ui| rows(ui, kind, &mut draft.form, &says));
    app.drawing_workspace.callout = Some(draft);
    if pressed == Some(Action::Cancel) {
        close_panel(app);
    }
}

/// A placed callout's window: the callout as it was last saved, and what is changed of it here.
pub(super) struct Edit {
    saved: Arc<Note>,
    form: Form,
    /// The design, the decimals and the model its pieces were read for.
    read_for: Option<(u64, Option<u8>, Arc<ModelState>)>,
    /// Why what it reads isn't found, when it isn't.
    lost: Option<String>,
    warning: Option<String>,
}

/// Placed callout `id` of the open drawing; none for any other note.
fn placed(app: &SolveApp, id: u64) -> Option<Arc<Note>> {
    let notes = &app.session.drawing("drawing.inspect").ok()?.notes;
    notes.get(notes.index_of(id)?).filter(|note| note.callout.is_some()).cloned()
}

fn decimals_of(note: &Note) -> Option<u8> {
    note.callout.as_ref().and_then(|callout| callout.decimals)
}

impl Edit {
    fn new(kind: CalloutKind, note: Arc<Note>) -> Edit {
        let mut text = CalloutText::new(kind);
        (text.styled.align, text.styled.cap_mm, text.styled.leader_text) = (note.align, note.cap_mm, Some(note.leader_text));
        let form = Form { text, angle: Angle::of(note.rotation), decimals: decimals_of(&note) };
        Edit { form, saved: note, read_for: None, lost: None, warning: None }
    }

    /// Placed callout `id` as its window has it: what is changed here, the rest as it is saved now. None once it is gone.
    fn open(app: &mut SolveApp, kind: CalloutKind, id: u64) -> Option<Edit> {
        let note = placed(app, id)?;
        let kept = app.drawing_workspace.callout_edit.take().filter(|edit| edit.saved.id == id);
        let mut edit = kept.unwrap_or_else(|| Edit::new(kind, Arc::clone(&note)));
        if !Arc::ptr_eq(&edit.saved, &note) {
            edit.follow(note);
        }
        edit.read(app);
        Some(edit)
    }

    /// The callout as it is saved `now` (an undo, a drag, a script): what wasn't changed here follows it.
    fn follow(&mut self, now: Arc<Note>) {
        if self.form.text.styled.align == self.saved.align {
            self.form.text.styled.align = now.align;
        }
        if self.form.text.styled.cap_mm == self.saved.cap_mm {
            self.form.text.styled.cap_mm = now.cap_mm;
        }
        if self.form.text.styled.leader_text == Some(self.saved.leader_text) {
            self.form.text.styled.leader_text = Some(now.leader_text);
        }
        self.form.angle.follow(Some(self.saved.rotation), now.rotation);
        if self.form.decimals == decimals_of(&self.saved) {
            self.form.decimals = decimals_of(&now);
        }
        self.saved = now;
        self.read_for = None;
    }

    /// What it says and how it stands, read again when the design, its model or the decimals here changed.
    fn read(&mut self, app: &mut SolveApp) {
        let model = app.session.model.state();
        let (revision, decimals) = (app.session.revision, self.form.decimals);
        if self.read_for.as_ref().is_some_and(|(at, with, of)| *at == revision && *with == decimals && Arc::ptr_eq(of, &model)) {
            return;
        }
        let read = app.run("drawing.note.inspect", json!({"note": ids::encode(self.saved.id)})).unwrap_or_default();
        self.lost = match (read["status"].as_str(), read["why"].as_str()) {
            (Some("ok" | "overridden"), _) => None,
            // Its reason names the feature by its number in the design.
            (Some("lost"), _) => Some(tr!("ui.drawing_callout.gone").to_owned()),
            (_, Some(why)) => Some(tr!("ui.drawing_callout.lost", why = &crate::i18n::tr_diagnostic(why))),
            _ => Some(tr!("ui.drawing_callout.unread").to_owned()),
        };
        self.warning = warned(read["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str));
        let own = self.saved.callout.as_ref().and_then(|callout| callout.text.clone());
        self.form.text.record(own, read["text"].as_str().unwrap_or_default().to_owned());
        self.form.text.read(placed_pieces(&app.session, self.saved.id, decimals).unwrap_or_default());
        self.read_for = Some((revision, decimals, model));
    }

    /// `drawing.note.edit`'s `set` for what was changed here; empty when nothing was.
    fn changes(&self) -> Map<String, Value> {
        let (mut set, mut own) = (Map::new(), Map::new());
        if let Some(text) = self.form.text.change() {
            own.insert("text".into(), json!(text));
        }
        if self.form.decimals != decimals_of(&self.saved) {
            own.insert("decimals".into(), json!(self.form.decimals));
        }
        if !own.is_empty() {
            set.insert("callout".into(), Value::Object(own));
        }
        if let Some(align) = self.form.text.styled.align.filter(|align| Some(*align) != self.saved.align) {
            set.insert("align".into(), json!(note::word(align)));
        }
        if self.form.text.styled.cap_mm != self.saved.cap_mm {
            set.insert("cap_mm".into(), json!(self.form.text.styled.cap_mm));
        }
        if let Some(leader_text) = self.form.text.styled.leader_text.filter(|on| *on != self.saved.leader_text) {
            set.insert("leader_text".into(), json!(leader_text));
        }
        if let Some(degrees) = self.form.angle.degrees().filter(|degrees| *degrees != self.saved.rotation) {
            set.insert("rotation".into(), json!(degrees));
        }
        set
    }

    /// Saves what was changed, in one undo step. False when it can't be saved; the status line says why.
    fn save(&self, app: &mut SolveApp) -> bool {
        let mut set = self.changes();
        if set.is_empty() && self.form.angle.degrees().is_some() {
            return true;
        }
        if let Some(why) = self.form.unready() {
            app.set_status(why, true);
            return false;
        }
        // The alignment says which end of the text stands at the callout's place: the place goes to that end, so the
        // text stays where it is. A text with no box yet (its font not read) has no other end to go to.
        if let (true, Some(align)) = (set.contains_key("align"), self.form.text.styled.align) {
            let drag = NoteDrag::changed(&app.session, self.saved.id, |note| {
                note.cap_mm = self.form.text.styled.cap_mm;
                note.leader_text = self.form.text.styled.leader_text.unwrap_or_default();
                note.rotation = self.form.angle.degrees().unwrap_or(note.rotation);
                if let Some(callout) = &mut note.callout {
                    (callout.text, callout.decimals) = (self.form.text.content(), self.form.decimals);
                }
            });
            if let Ok(at) = drag.and_then(|drag| drag.place_aligned(align)) {
                set.insert("at".into(), json!(at));
            }
        }
        change(app, self.saved.id, Value::Object(set))
    }
}

/// Saves what was changed in callout `id`'s window ([`Edit::save`]). The window goes on from the callout as it is saved
/// now: kept again at once, nothing is left to save.
pub(super) fn keep(app: &mut SolveApp, kind: CalloutKind, id: u64) -> bool {
    let Some(edit) = app.drawing_workspace.callout_edit.take() else { return true };
    let kept = placed(app, id).is_none() || edit.save(app);
    app.drawing_workspace.callout_edit = Some(edit);
    if kept && let Some(edit) = Edit::open(app, kind, id) {
        app.drawing_workspace.callout_edit = Some(edit);
    }
    kept
}

/// The open window of a placed callout takes the keyboard, the caret after its text.
pub(super) fn ready_to_type(app: &mut SolveApp) {
    if let Some(edit) = &mut app.drawing_workspace.callout_edit {
        edit.form.text.styled.ready_to_type();
    }
}

/// Placed callout `id`'s window. OK sends what was changed; OK and Cancel close it, and so does an undo that takes the
/// callout away.
fn editor(app: &mut SolveApp, ui: &mut egui::Ui, kind: CalloutKind, id: u64, pressed: Option<Action>) {
    let Some(mut edit) = Edit::open(app, kind, id) else {
        close_panel(app);
        return;
    };
    let found = edit.lost.is_none();
    let step = if found { tr!("ui.drawing_callout.pick_leaders") } else { "" };
    let says = Says { step, found, refused: edit.lost.as_deref(), warning: edit.warning.as_deref(), fractions: in_fractions(app) };
    super::inset(ui, |ui| rows(ui, kind, &mut edit.form, &says));
    // An edit refused keeps the window open, with what was typed.
    let done = pressed == Some(Action::Cancel) || (pressed == Some(Action::Ok) && edit.save(app));
    app.drawing_workspace.callout_edit = Some(edit);
    if done {
        drop_panel(app);
    }
}

/// What kind of callout note `id` is; none for any other note.
pub(crate) fn kind_of(app: &SolveApp, id: u64) -> Option<CalloutKind> {
    Some(app.session.drawing("drawing.inspect").ok()?.notes.by_id(id)?.callout.as_ref()?.of.kind())
}

/// One change to callout `id`, one undo step. Whether it was made; a refusal goes on the status line.
fn change(app: &mut SolveApp, id: u64, set: Value) -> bool {
    match app.run(EDIT, json!({"note": ids::encode(id), "set": set})) {
        Ok(_) => true,
        Err(error) => {
            super::say_plainly(app, EDIT, &error);
            false
        }
    }
}

/// The change that puts leader `at` of callout `note` on `target` (its first at 0), where it ends at `point`
/// itself and keeps its place among them. None when the view draws the edge nowhere to end on.
pub(crate) fn moved_leader(app: &SolveApp, note: u64, at: usize, target: &Target, point: Vec2) -> Option<Value> {
    let place = target.place(app, point)?;
    let set = match at.checked_sub(1) {
        None => json!({"callout": {"edge": place, "at_edge": "picked"}}),
        Some(branch) => json!({"branches": {"change": [{"branch": branch, "to": {"edge": place}}], "at_edge": "picked"}}),
    };
    Some(json!({"note": ids::encode(note), "set": set}))
}

/// The leader of `note` that ends on the hole or chamfer `of`, by its place among them, its first at 0.
fn leader_on(app: &SolveApp, note: &Note, of: &Source) -> Option<usize> {
    if note.callout.as_ref().is_some_and(|callout| callout.of == *of) {
        return Some(0);
    }
    let on = |branch: &Branch| branch.edge().is_some_and(|(edge, _)| Source::of_edge(&app.session.doc, of.kind(), edge).is_ok_and(|one| one == *of));
    note.branches.iter().position(on).map(|at| at + 1)
}

/// The sheet at paper point `point` while a placed callout's window is open: whether a line under it is an edge of the
/// callout's own feature in its own view, which is shaded, and which a click gives a leader or takes its leader from, at
/// once. Any other line, and a click on it, is the sheet's.
pub(crate) fn leaders_on_sheet(app: &mut SolveApp, painter: &egui::Painter, at: OnScreen, sheet: u64, point: Vec2, band: f64, clicked: bool) -> bool {
    let Some(Tool::Callout(kind, Some(id))) = app.drawing_workspace.options else { return false };
    let Some(note) = placed(app, id) else { return false };
    let Some(feature) = note.callout.as_ref().map(|callout| callout.of.feature()) else { return false };
    let own = |target: &Target| Some(target.view) == note.anchor.view() && target.of.feature() == feature;
    let Some(over) = under(app, kind, at, sheet, point, band).filter(own) else { return false };
    over.paint(painter, at);
    if clicked && let Some(target) = clicked_target(app, kind, sheet, point, band).filter(own) {
        let branches = match leader_on(app, &note, &target.of).map(|at| at.checked_sub(1)) {
            Some(None) => {
                say(app, tr!("ui.drawing_callout.reads_it"));
                return true;
            }
            Some(Some(branch)) => json!({"remove": [branch]}),
            None => json!({"add": [{"edge": target.edge()}]}),
        };
        change(app, id, json!({"branches": branches}));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use solidcraft_engine::doc::drawing::callout::read_text;
    use solidcraft_engine::doc::drawing::rich_content::RichContent;

    /// The engine's warnings are said in the window's own words, each a sentence. That a text doesn't follow the model is
    /// said by the line under it.
    #[test]
    fn a_windows_warnings_are_its_own_words() {
        let copies = format!("2{READ_OTHERWISE}");
        let typed = format!("{TYPED_OVER}: put {{callout}} where the model's text goes");
        let left_out = format!("the hole has a counterbore{LEFT_OUT}");
        let said = warned([copies.as_str(), typed.as_str(), left_out.as_str()].into_iter()).unwrap();
        assert_eq!(said, "Not counted: 2. These holes are different from this one and need their own callout.");
        assert_eq!(warned([typed.as_str(), left_out.as_str()].into_iter()), None);
    }

    /// Only what was changed is sent, the drawing's decimals and the model's text as null, and nothing for nothing. What
    /// wasn't changed follows the callout.
    #[test]
    fn a_window_sends_only_what_was_changed() {
        let text = RichContent::plain(&read_text("{size} TYP").unwrap());
        let of = json!({"hole": {"feature": 7}});
        let saved: Arc<Note> = Arc::new(
            serde_json::from_value(json!({
                "id": ids::encode(5), "anchor": {"view": ids::encode(9)}, "at": [0.0, 0.0], "content": [], "align": "left",
                "callout": {"of": of, "text": text, "decimals": 1},
            }))
            .unwrap(),
        );
        let mut edit = Edit::new(CalloutKind::Hole, Arc::clone(&saved));
        edit.form.text.record(Some(text), String::new());
        assert_eq!(Value::Object(edit.changes()), json!({}));
        edit.form.decimals = None;
        edit.form.text.styled.align = Some(HAlign::Right);
        assert_eq!(Value::Object(edit.changes()), json!({"align": "right", "callout": {"decimals": null}}));
        edit.form.text.styled.cap_mm = Some(5.0);
        assert_eq!(edit.changes()["cap_mm"], json!(5.0));
        let moved = Arc::new(Note { at: [1.0, 2.0], align: Some(HAlign::Centre), cap_mm: Some(7.0), ..(*saved).clone() });
        edit.follow(moved);
        assert_eq!((edit.form.text.styled.align, edit.form.text.styled.cap_mm), (Some(HAlign::Right), Some(5.0)), "changed here: they stay");
        edit.form.text.styled.cap_mm = None;
        assert_eq!(edit.changes()["cap_mm"], Value::Null, "the drawing's again");
        let mut other = Edit::new(CalloutKind::Hole, saved);
        let now = Arc::new(Note { align: Some(HAlign::Centre), cap_mm: Some(7.0), ..(*other.saved).clone() });
        other.follow(now);
        let styled = &other.form.text.styled;
        assert_eq!((styled.align, styled.cap_mm, other.changes().len()), (Some(HAlign::Centre), Some(7.0), 0));
        // A callout saved beside its leader stays there until it is put on the line; one put there elsewhere shows so.
        assert_eq!(styled.leader_text, Some(LeaderText::Beside));
        other.form.text.styled.leader_text = Some(LeaderText::OnLine);
        assert_eq!(Value::Object(other.changes()), json!({"leader_text": "on_line"}));
        let on = Arc::new(Note { leader_text: LeaderText::OnLine, ..(*other.saved).clone() });
        other.follow(Arc::clone(&on));
        assert!(other.changes().is_empty());
        assert_eq!(Edit::new(CalloutKind::Hole, on).form.text.styled.leader_text, Some(LeaderText::OnLine));
    }
}
