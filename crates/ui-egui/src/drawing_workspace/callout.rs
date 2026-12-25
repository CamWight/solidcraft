//! The Drawing workspace's Hole Callout and Chamfer Note tools, and a placed callout's card (#36468,
//! #13028). They are one tool with two kinds of edge to pick ([`CalloutKind`]).
//!
//! The tool picks an edge of a hole (or of a chamfer) with the drawing tools' shared pick, and shades only
//! the edges it takes ([`under`]). The callout then follows the pointer as it will be placed; a click on
//! another hole of the same feature adds a leader to it, a click on one that has a leader takes it away, and
//! a click anywhere else places the callout, in one undo step. The tool stays in hand; Esc drops the picks,
//! then leaves the tool. What a callout says, and which feature an edge is of, are the engine's.
//!
//! A placed callout's card has the same options. Apply and OK send what was changed as one
//! `drawing.note.edit`. Its two selectors pick on the sheet: the hole it reads, and its other leaders.

use std::ops::RangeInclusive;

use cad_values::{Seg2, Vec2};
use serde_json::{Map, Value, json};
use solidcraft_engine::doc::{
    drawing::{
        callout::{CALLOUT_TOKEN, CalloutKind, Source, text_reads},
        hole_callout::CountPlace,
        note::{Anchor, Branch, CAP_MM, Note, WRAP_MM},
    },
    ids,
};
use solidcraft_engine::drawing_callout::{self, READ_OTHERWISE, TYPED_OVER, add_command, place_on_edge};
use solidcraft_engine::geom::Vec2Geom;
use solidcraft_theme::Tokens;

use super::{Tool, close_panel, edge_pick, note};
use crate::{
    SolveApp,
    drawing_callout_tool_panel::{self, Placed, Placing},
    drawing_sheet_page::{Marks, OnScreen},
    ui_kit::Action,
};

/// How finely a preview's letters are flattened, on paper, as the Note tool's are.
const PREVIEW_TOLERANCE_MM: f64 = 0.01;

/// Where the quantity goes, in the order the card lists it, with the word the commands take for each and its
/// name's message.
pub(crate) const COUNTS: [(CountPlace, &str, &str); 3] = [
    (CountPlace::Before, "before", "ui.drawing_callout.count_before"),
    (CountPlace::After, "after", "ui.drawing_callout.count_after"),
    (CountPlace::Omitted, "none", "ui.drawing_callout.count_none"),
];
/// The alignments' names' messages, as the Note tool lists them.
pub(crate) const ALIGN_KEYS: [&str; 3] = [note::ALIGNS[0].2, note::ALIGNS[1].2, note::ALIGNS[2].2];

/// The ribbon command of `kind`'s tool, whose icon heads its cards.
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

/// A callout's options as its card has them: what is typed, and the rows chosen.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Form {
    /// The text typed for it; empty for the model's alone.
    pub(crate) text: String,
    /// Row 0 leaves the decimals out, row n is n - 1 of them.
    pub(crate) decimals: usize,
    /// A row of [`COUNTS`].
    pub(crate) count: usize,
    pub(crate) height: String,
    pub(crate) wrap: String,
    /// A row of the Note tool's alignments.
    pub(crate) align: usize,
    /// 1: a new callout's arrow ends where its edge is clicked.
    pub(crate) picked_end: usize,
}

fn row_of_count(count: CountPlace) -> usize {
    COUNTS.iter().position(|(one, ..)| *one == count).unwrap_or_default()
}

/// A saved size as its field shows it: empty without one.
fn typed_size(size: Option<f64>) -> String {
    size.map(|mm| format!("{mm} mm")).unwrap_or_default()
}

impl Form {
    /// A new callout's options: the ones its command starts one with.
    fn new(kind: CalloutKind) -> Form {
        let count = match kind {
            CalloutKind::Hole => CountPlace::Before,
            CalloutKind::Chamfer => CountPlace::Omitted,
        };
        Form { text: String::new(), decimals: 0, count: row_of_count(count), height: String::new(), wrap: String::new(), align: 0, picked_end: 0 }
    }

    /// Placed callout `note`'s options; none for any other note.
    fn of(note: &Note) -> Option<Form> {
        let callout = note.callout.as_ref()?;
        Some(Form {
            text: callout.text.clone().unwrap_or_default(),
            decimals: callout.decimals.map_or(0, |n| usize::from(n) + 1),
            count: row_of_count(callout.count),
            height: typed_size(note.cap_mm),
            wrap: typed_size(note.wrap_mm),
            align: note.align.and_then(|align| note::ALIGNS.iter().position(|(one, ..)| *one == align)).unwrap_or_default(),
            picked_end: 0,
        })
    }

    /// Why what is typed can't be used, in the card's words.
    fn refused(&self) -> Option<String> {
        if !text_reads(&self.text) {
            return Some(tr!("ui.drawing_callout.text_refused", token = CALLOUT_TOKEN, open = "{{", close = "}}"));
        }
        if note::typed_mm(&self.height, &CAP_MM).is_err() {
            let (min, max) = (CAP_MM.start().to_string(), CAP_MM.end().to_string());
            return Some(tr!("ui.drawing_callout.height_range", min = &min, max = &max));
        }
        note::typed_mm(&self.wrap, &WRAP_MM).is_err().then(|| tr!("ui.drawing_note.wrap_range").to_owned())
    }

    /// The options the commands take: a note's, then the callout's own. Null is the default of each that has one.
    fn params(&self) -> [Map<String, Value>; 2] {
        let size = |typed: &str, range: &RangeInclusive<f64>| json!(note::typed_mm(typed, range).ok().flatten());
        let align = note::ALIGNS.get(self.align).map_or("left", |(_, word, ..)| *word);
        let count = COUNTS.get(self.count).map_or("before", |(_, word, _)| *word);
        let text = Some(self.text.as_str()).filter(|text| !text.trim().is_empty());
        [
            Map::from_iter([
                ("cap_mm".to_owned(), size(&self.height, &CAP_MM)),
                ("wrap_mm".to_owned(), size(&self.wrap, &WRAP_MM)),
                ("align".to_owned(), json!(align)),
            ]),
            Map::from_iter([
                ("text".to_owned(), json!(text)),
                ("decimals".to_owned(), json!(self.decimals.checked_sub(1))),
                ("count".to_owned(), json!(count)),
            ]),
        ]
    }

    /// `drawing.note.edit`'s `set` for what differs from `saved`; none when nothing does.
    fn changes(&self, saved: &Form) -> Option<Value> {
        let ([mut set, mut own], [note_before, own_before]) = (self.params(), saved.params());
        set.retain(|key, value| note_before.get(key) != Some(&*value));
        own.retain(|key, value| own_before.get(key) != Some(&*value));
        if !own.is_empty() {
            set.insert("callout".into(), Value::Object(own));
        }
        (!set.is_empty()).then_some(Value::Object(set))
    }

    /// Follows the record from `was` to `now` (an undo, a script) where nothing is typed over it.
    fn follow(&mut self, was: &Form, now: &Form) {
        fn keep<T: Clone + PartialEq>(shown: &mut T, was: &T, now: &T) {
            if shown == was {
                shown.clone_from(now);
            }
        }
        keep(&mut self.text, &was.text, &now.text);
        keep(&mut self.decimals, &was.decimals, &now.decimals);
        keep(&mut self.count, &was.count, &now.count);
        keep(&mut self.height, &was.height, &now.height);
        keep(&mut self.wrap, &was.wrap, &now.wrap);
        keep(&mut self.align, &was.align, &now.align);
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
    /// a hole's side line, which stands for its rim.
    fn new(app: &SolveApp, kind: CalloutKind, view: u64, picked: &edge_pick::Picked) -> Option<Target> {
        let index = match picked.of {
            edge_pick::Of::Edge(index) => index,
            edge_pick::Of::Outline(_) => {
                let [rim, _] = edge_pick::with_outline(app, view, picked.clone()).ends?;
                rim
            }
            edge_pick::Of::Flat(_) => return None,
        };
        let edge = edge_pick::Picked { of: edge_pick::Of::Edge(index), ..picked.clone() };
        let of = Source::of_edge(&app.session.doc, kind, &edge.reference(app)?).ok()?;
        let edge_pick::Picked { body, path, shape, stroke, .. } = edge;
        Some(Target { view, of, body, index, path, shape, stroke })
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
    let hover = kept.unwrap_or_else(|| Hover { kind, revision, target: Target::new(app, kind, view, &picked), picked });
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
}

/// The holes picked for the next callout, all of one feature in one view, on one sheet as of one revision
/// of the design: a moved view or an undo drops them.
struct Picks {
    sheet: u64,
    revision: u64,
    /// Its leaders, the one it reads first, each with the place clicked on it.
    leaders: Vec<(Target, Option<Value>)>,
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
    /// What the add command takes for them with options `form`, but the place.
    fn params(&self, form: &Form) -> Option<Value> {
        let ((first, place), others) = self.leaders.split_first()?;
        let [mut params, own] = form.params();
        params.extend(own);
        // An add takes an option left out, not null.
        params.retain(|_, value| !value.is_null());
        params.insert("view".into(), json!(ids::encode(first.view)));
        match place.as_ref().filter(|_| form.picked_end == 1) {
            Some(place) => {
                params.insert("edge".into(), place.clone());
                params.insert("at_edge".into(), json!("picked"));
            }
            None => {
                params.insert("edge".into(), first.edge());
            }
        }
        if !others.is_empty() {
            params.insert("edges".into(), others.iter().map(|(one, _)| one.edge()).collect());
        }
        Some(Value::Object(params))
    }

    /// Adds a leader to `target`, clicked at `place`, or takes its own away: whether any leader is left.
    fn toggle(&mut self, target: Target, place: Option<Value>) -> bool {
        match self.leaders.iter().position(|(one, _)| one.of == target.of) {
            Some(at) => {
                self.leaders.remove(at);
            }
            None => self.leaders.push((target, place)),
        }
        !self.leaders.is_empty()
    }

    /// Reads the callout again when an option or a pick changed since: from the engine, once, not for each
    /// place the pointer takes it.
    fn read(&mut self, app: &SolveApp, kind: CalloutKind, form: &Form) {
        let Some(params) = self.params(form) else { return };
        if self.shown.as_ref().is_some_and(|shown| shown.params == params) {
            return;
        }
        let mut placed = params.clone();
        placed["at"] = json!([0.0, 0.0]);
        let draft = drawing_callout::Draft::new(&app.session, kind, &placed);
        let draft = draft.map_err(|error| crate::friendly_error(add_command(kind), &error.to_string()));
        self.shown = Some(Shown { params, draft, marks: None });
    }

    /// The centre of the view they are in, on its sheet.
    fn centre(&self, app: &SolveApp) -> Option<Vec2> {
        let (first, _) = self.leaders.first()?;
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
            self.marks = scene.map(|scene| (point, Marks::of(&scene, 0, PREVIEW_TOLERANCE_MM)));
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

/// Whether the callout tools or a placed callout's selector take the sheet's clicks.
pub(crate) fn takes_clicks(app: &SolveApp) -> bool {
    in_hand(app).is_some() || app.drawing_workspace.callout_edit.as_ref().is_some_and(|edit| edit.picking.is_some())
}

/// Turns a placed callout's selector off, and leaves its card open: whether one was on.
pub(crate) fn stop_picking(app: &mut SolveApp) -> bool {
    app.drawing_workspace.callout_edit.as_mut().is_some_and(|edit| edit.picking.take().is_some())
}

/// The first Esc: drops the tool's picks and keeps the tool, or turns a placed callout's selector off.
/// Whether there was anything to drop.
pub(crate) fn clear_picks(app: &mut SolveApp) -> bool {
    app.drawing_workspace.callout.as_mut().is_some_and(|draft| draft.picks.take().is_some()) || stop_picking(app)
}

/// The tool, or a placed callout's selector, at paper point `point` of sheet `sheet`: an edge within `band`
/// millimetres is what a click picks, and is shaded before it.
pub(crate) fn on_sheet(app: &mut SolveApp, painter: &egui::Painter, at: OnScreen, sheet: u64, point: Vec2, band: f64, clicked: bool) {
    match in_hand(app) {
        Some(kind) => tool_on_sheet(app, painter, at, sheet, point, band, clicked, kind),
        None => selector_on_sheet(app, painter, at, sheet, point, band, clicked),
    }
}

/// The edge a click picks: the views out of date are drawn first, so it is one of the model as it is now. A
/// line no `kind` callout can point at says why on the status line.
fn clicked_target(app: &mut SolveApp, kind: CalloutKind, sheet: u64, point: Vec2, band: f64) -> Option<Target> {
    match edge_pick::pick(app, sheet, point, band, true) {
        Ok(hit) => {
            let (view, picked) = hit?;
            let target = Target::new(app, kind, view, &picked);
            if target.is_none() {
                let why = match kind {
                    CalloutKind::Hole => tr!("ui.drawing_callout.not_hole"),
                    CalloutKind::Chamfer => tr!("ui.drawing_callout.not_chamfer"),
                };
                say(app, why);
            }
            target
        }
        Err(error) => {
            app.set_status(error, true);
            None
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn tool_on_sheet(app: &mut SolveApp, painter: &egui::Painter, at: OnScreen, sheet: u64, point: Vec2, band: f64, clicked: bool, kind: CalloutKind) {
    let revision = app.session.revision;
    let mut draft = app.drawing_workspace.callout.take().filter(|draft| draft.kind == kind).unwrap_or_else(|| Draft::new(kind));
    let picks = draft.picks.take().filter(|picks| picks.sheet == sheet && picks.revision == revision);
    let first = picks.as_ref().and_then(|picks| picks.leaders.first()).map(|(first, _)| (first.view, first.of.feature()));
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
            let place = target.place(app, point);
            // The click may have drawn a view again first.
            let mut picks = Picks { sheet, revision: app.session.revision, leaders: vec![(target, place)], shown: None };
            if draft.form.refused().is_none() {
                picks.read(app, kind, &draft.form);
            }
            // One no callout can be placed on, in a view with breaks say, is refused here, before its options are filled in.
            match picks.shown.as_ref().and_then(|shown| shown.draft.as_ref().err()).cloned() {
                Some(why) => {
                    say(app, &why);
                    None
                }
                None => Some(picks),
            }
        }
        (Some(mut picks), Some(target)) => {
            if first.is_some_and(|(_, feature)| feature == target.of.feature()) {
                let place = target.place(app, point);
                picks.toggle(target, place).then_some(picks)
            } else {
                say(app, tr!("ui.drawing_callout.other_feature"));
                Some(picks)
            }
        }
        (Some(picks), None) => place(app, kind, picks, &mut draft.form, point),
    };
    if let Some(picks) = &mut draft.picks {
        for (leader, _) in &picks.leaders {
            leader.paint(painter, at);
        }
        if draft.form.refused().is_none() {
            picks.read(app, kind, &draft.form);
            let centre = picks.centre(app);
            if let (Some(shown), Some(centre), false) = (&mut picks.shown, centre, picks_here) {
                shown.paint(app, painter, at, point, centre);
            }
        }
    }
    app.drawing_workspace.callout = Some(draft);
}

/// Adds the callout with its text at `point`. The tool starts again with its options but the text, which was
/// typed for this one. Refused, the picks stay, and the status line says why.
fn place(app: &mut SolveApp, kind: CalloutKind, picks: Picks, form: &mut Form, point: Vec2) -> Option<Picks> {
    if let Some(why) = form.refused() {
        app.set_status(why, true);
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
            app.set_status(crate::friendly_error(add_command(kind), &error), true);
            Some(picks)
        }
    }
}

/// The name of feature `id`; empty when the design no longer has it.
fn feature_name(app: &SolveApp, id: u64) -> String {
    app.session.doc.feature(id).map(|feature| feature.name.clone()).unwrap_or_default()
}

/// What the engine warns of, in the window's language, a line each; none when it warns of nothing.
fn warned<'a>(warnings: impl Iterator<Item = &'a str>) -> Option<String> {
    let said = |warning: &str| match warning.strip_suffix(READ_OTHERWISE) {
        Some(count) => tr!("ui.drawing_callout.read_otherwise", count = count),
        None if warning.starts_with(TYPED_OVER) => tr!("ui.drawing_callout.typed_over", token = CALLOUT_TOKEN),
        None => crate::i18n::tr_diagnostic(warning),
    };
    let lines: Vec<String> = warnings.map(said).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The tool's card: what is picked, what the callout will say, its options, and what the next click does, then
/// Finish (D08).
pub(super) fn card(app: &mut SolveApp, ctx: &egui::Context, kind: CalloutKind) {
    let mut draft = app.drawing_workspace.callout.take().filter(|draft| draft.kind == kind).unwrap_or_else(|| Draft::new(kind));
    draft.picks = draft.picks.filter(|picks| picks.revision == app.session.revision);
    // Read here too: an option changes with the pointer on the card, not on the sheet.
    if let Some(picks) = draft.picks.as_mut().filter(|_| draft.form.refused().is_none()) {
        picks.read(app, kind, &draft.form);
    }
    let picked = draft.picks.as_ref().and_then(|picks| {
        let (first, _) = picks.leaders.first()?;
        let name = feature_name(app, first.of.feature());
        Some(match picks.leaders.len() {
            1 => name,
            many => tr!("ui.drawing_callout.picked_many", feature = &name, count = &many.to_string()),
        })
    });
    let shown = draft.picks.as_ref().and_then(|picks| picks.shown.as_ref()).map(|shown| shown.draft.as_ref());
    let says = shown.and_then(Result::ok).map(|read| read.text().to_owned());
    let warning = shown.and_then(Result::ok).and_then(|read| warned(read.warnings().iter().map(String::as_str)));
    let refused = draft.form.refused().or_else(|| shown.and_then(Result::err).cloned());
    let step = match (&picked, kind) {
        (Some(_), _) => tr!("ui.drawing_callout.place"),
        (None, CalloutKind::Hole) => tr!("ui.drawing_callout.pick_hole"),
        (None, CalloutKind::Chamfer) => tr!("ui.drawing_callout.pick_chamfer"),
    };
    let shown = Placing { picked: picked.as_deref(), says: says.as_deref(), warning: warning.as_deref(), refused: refused.as_deref(), step };
    let (clear, answer) = drawing_callout_tool_panel::placing(app, ctx, kind, &mut draft.form, shown);
    if clear {
        draft.picks = None;
    }
    app.drawing_workspace.callout = Some(draft);
    match answer {
        // Esc in one of the card's fields, too, only drops the picks first.
        Some(Action::Cancel) if app.esc_handled && clear_picks(app) => {}
        Some(_) => {
            close_panel(app);
        }
        None => {}
    }
}

/// What a placed callout's card picks on the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Picking {
    /// The hole or chamfer it reads.
    Reads,
    /// Its other leaders: each click adds one or takes one away.
    Leaders,
}

/// A placed callout's card: its options as saved and as typed, and what it says at revision `read_at`.
pub(super) struct Edit {
    note: u64,
    saved: Form,
    form: Form,
    picking: Option<Picking>,
    read_at: Option<u64>,
    says: String,
    /// Why what it reads isn't found, when it isn't.
    lost: Option<String>,
    warning: Option<String>,
}

/// Placed callout `id` of the open drawing; none for any other note.
fn placed(app: &SolveApp, id: u64) -> Option<Note> {
    app.session.drawing("drawing.inspect").ok()?.notes.by_id(id).filter(|note| note.callout.is_some()).cloned()
}

/// What kind of callout note `id` is; none for any other note.
pub(crate) fn kind_of(app: &SolveApp, id: u64) -> Option<CalloutKind> {
    Some(app.session.drawing("drawing.inspect").ok()?.notes.by_id(id)?.callout.as_ref()?.of.kind())
}

/// One change to callout `id`, one undo step. Whether it was made; a refusal goes on the status line, without
/// the note's id, which the window shows nowhere.
fn change(app: &mut SolveApp, id: u64, set: Value) -> bool {
    const EDIT: &str = "drawing.note.edit";
    match app.run(EDIT, json!({"note": ids::encode(id), "set": set})) {
        Ok(_) => true,
        Err(error) => {
            let why = error.replace(&format!("note {}: ", ids::encode(id)), "");
            app.set_status(crate::friendly_error(EDIT, &why), true);
            false
        }
    }
}

/// A placed callout's card. Apply and OK send what was changed; OK and Cancel close it, and so does an undo that
/// takes the callout away. Its selectors and Reset Arrow Tip act at once, as a drag on the sheet does.
pub(super) fn editor(app: &mut SolveApp, ctx: &egui::Context, kind: CalloutKind, selected: u64) {
    let Some((note, saved)) = placed(app, selected).and_then(|note| Form::of(&note).map(|form| (note, form))) else {
        close_panel(app);
        return;
    };
    let kept = app.drawing_workspace.callout_edit.take().filter(|edit| edit.note == selected);
    let mut edit = kept.unwrap_or_else(|| Edit {
        note: selected,
        saved: saved.clone(),
        form: saved.clone(),
        picking: None,
        read_at: None,
        says: String::new(),
        lost: None,
        warning: None,
    });
    if edit.saved != saved {
        edit.form.follow(&edit.saved, &saved);
        edit.saved = saved;
    }
    let revision = app.session.revision;
    if edit.read_at != Some(revision) {
        let read = app.run("drawing.note.inspect", json!({"note": ids::encode(selected)})).unwrap_or_default();
        edit.says = read["text"].as_str().unwrap_or_default().to_owned();
        edit.lost = match (read["status"].as_str(), read["why"].as_str()) {
            (Some("ok" | "overridden"), _) => None,
            (_, Some(why)) => Some(tr!("ui.drawing_callout.lost", why = &crate::i18n::tr_diagnostic(why))),
            _ => Some(tr!("ui.drawing_callout.unread").to_owned()),
        };
        edit.warning = warned(read["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str));
        edit.read_at = Some(revision);
    }
    let feature = note.callout.as_ref().map(|callout| feature_name(app, callout.of.feature())).unwrap_or_default();
    let leaders = (1 + note.branches.len()).to_string();
    let refused = edit.form.refused();
    let shown = Placed {
        feature: &feature,
        leaders: &leaders,
        picking: edit.picking,
        says: &edit.says,
        lost: edit.lost.as_deref(),
        warning: edit.warning.as_deref(),
        refused: refused.as_deref(),
        pinned: matches!(note.anchor, Anchor::Edge { along: Some(_), .. }),
    };
    let (pressed, answer) = drawing_callout_tool_panel::editing(app, ctx, kind, &mut edit.form, shown);
    for (one, on) in [(Picking::Reads, pressed.reads), (Picking::Leaders, pressed.leaders)] {
        if on {
            edit.picking = if edit.picking == Some(one) { None } else { Some(one) };
        }
    }
    let changes = edit.form.changes(&edit.saved);
    app.drawing_workspace.callout_edit = Some(edit);
    if pressed.reset_arrow {
        change(app, selected, json!({"callout": {"at_edge": "middle"}}));
    }
    let done = match answer {
        Some(Action::Cancel) => !(app.esc_handled && stop_picking(app)),
        // An edit refused keeps the card open, with what was typed.
        Some(Action::Ok) => changes.is_none_or(|set| change(app, selected, set)),
        Some(Action::Apply) => {
            if let Some(set) = changes {
                change(app, selected, set);
            }
            false
        }
        _ => false,
    };
    if done {
        close_panel(app);
    }
}

/// The change that puts leader `at` of callout `note` on `target` (its first at 0): that one ends at `point`
/// itself, another aims at the hole as before. None when the view draws the edge nowhere to end on.
pub(crate) fn moved_leader(app: &SolveApp, note: u64, at: usize, target: &Target, point: Vec2) -> Option<Value> {
    let set = match at.checked_sub(1) {
        None => json!({"callout": {"edge": target.place(app, point)?, "at_edge": "picked"}}),
        Some(branch) => json!({"branches": {"remove": [branch], "add": [{"edge": target.edge()}]}}),
    };
    Some(json!({"note": ids::encode(note), "set": set}))
}

/// The leader of `note` that ends on the hole or chamfer `of`, by its place among them, its first at 0.
fn leader_on(app: &SolveApp, note: &Note, of: &Source) -> Option<usize> {
    if note.callout.as_ref().is_some_and(|callout| callout.of == *of) {
        return Some(0);
    }
    let on = |branch: &Branch| match branch {
        Branch::Edge(edge) => Source::of_edge(&app.session.doc, of.kind(), edge).is_ok_and(|one| one == *of),
        Branch::Corner(_) | Branch::Centre(_) => false,
    };
    note.branches.iter().position(on).map(|at| at + 1)
}

/// A placed callout's selector at paper point `point`: a click changes the callout at once.
fn selector_on_sheet(app: &mut SolveApp, painter: &egui::Painter, at: OnScreen, sheet: u64, point: Vec2, band: f64, clicked: bool) {
    let Some((id, picking)) = app.drawing_workspace.callout_edit.as_ref().and_then(|edit| Some((edit.note, edit.picking?))) else { return };
    let Some(note) = placed(app, id) else { return };
    let Some((kind, feature)) = note.callout.as_ref().map(|callout| (callout.of.kind(), callout.of.feature())) else { return };
    let found = if clicked { clicked_target(app, kind, sheet, point, band) } else { under(app, kind, at, sheet, point, band) };
    let Some(target) = found else { return };
    if Some(target.view) != note.anchor.view() {
        if clicked {
            say(app, tr!("ui.drawing_callout.other_view"));
        }
        return;
    }
    target.paint(painter, at);
    if !clicked {
        return;
    }
    match picking {
        Picking::Reads => {
            if change(app, id, json!({"callout": {"edge": target.edge()}})) {
                stop_picking(app);
            }
        }
        Picking::Leaders if target.of.feature() != feature => say(app, tr!("ui.drawing_callout.other_feature")),
        Picking::Leaders => match leader_on(app, &note, &target.of).map(|at| at.checked_sub(1)) {
            Some(None) => say(app, tr!("ui.drawing_callout.reads_it")),
            Some(Some(branch)) => {
                change(app, id, json!({"branches": {"remove": [branch]}}));
            }
            None => {
                change(app, id, json!({"branches": {"add": [{"edge": target.edge()}]}}));
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only what was changed is sent, an emptied field as null, and nothing for nothing.
    #[test]
    fn a_card_sends_only_what_was_changed() {
        let saved = Form { height: "5 mm".into(), text: "{callout} TYP".into(), ..Form::new(CalloutKind::Hole) };
        assert_eq!(saved.changes(&saved), None);
        let same = Form { height: " 5".into(), ..saved.clone() };
        assert_eq!(same.changes(&saved), None, "the same height, typed otherwise");
        let edited = Form { height: String::new(), text: " ".into(), decimals: 1, count: 2, align: 1, wrap: "40".into(), ..saved.clone() };
        let set = json!({"cap_mm": null, "wrap_mm": 40.0, "align": "centre", "callout": {"text": null, "decimals": 0, "count": "none"}});
        assert_eq!(edited.changes(&saved), Some(set));
    }

    /// An undo shows in a field nothing was typed in, and leaves the others.
    #[test]
    fn a_card_follows_its_record_where_nothing_is_typed() {
        let was = Form { wrap: "40 mm".into(), ..Form::new(CalloutKind::Chamfer) };
        let now = Form { wrap: String::new(), decimals: 3, ..was.clone() };
        let mut form = Form { text: "typed".into(), ..was.clone() };
        form.follow(&was, &now);
        assert_eq!(form, Form { text: "typed".into(), ..now });
    }

    /// A text with a name or a brace the callout can't show is refused on the card, before it is sent, in words that
    /// name no command.
    #[test]
    fn a_card_refuses_a_text_it_cant_show() {
        let typed = |text: &str| Form { text: text.into(), ..Form::new(CalloutKind::Hole) }.refused();
        for text in ["", "TYP", "{callout} TYP", "{{x}} {callout}"] {
            assert_eq!(typed(text), None, "{text:?}");
        }
        for text in ["{x}", "{callout", "TYP }"] {
            assert_eq!(typed(text).as_deref(), Some("The text can show only {callout}. Type {{ or }} for a brace."), "{text:?}");
        }
    }

    /// The engine's warnings are said in the card's own words, each a sentence.
    #[test]
    fn a_cards_warnings_are_its_own_words() {
        let copies = format!("2{READ_OTHERWISE}");
        let typed = format!("{TYPED_OVER}: put {CALLOUT_TOKEN} where the model's text goes");
        let said = warned([copies.as_str(), typed.as_str()].into_iter()).unwrap();
        let [copies, typed] = said.lines().collect::<Vec<_>>()[..] else { panic!("a line each: {said}") };
        assert_eq!(copies, "Holes made with this one that read otherwise and are not counted: 2. Give them a callout of their own.");
        assert_eq!(typed, "The text doesn't follow the model. Put {callout} where the model's text goes.");
        assert_eq!(warned(std::iter::empty()), None);
    }

    proptest::proptest! {
        /// Fuzz: whatever is typed for the sizes, the card refuses it or sends a size the commands take.
        #[test]
        fn a_typed_size_is_refused_or_in_range(height in "[-+0-9.,emNan ]{0,12}", wrap in "[-+0-9.,emNan ]{0,12}") {
            let form = Form { height, wrap, ..Form::new(CalloutKind::Hole) };
            if form.refused().is_none() {
                let [of_note, _] = form.params();
                for (key, range) in [("cap_mm", &CAP_MM), ("wrap_mm", &WRAP_MM)] {
                    proptest::prop_assert!(of_note[key].is_null() || of_note[key].as_f64().is_some_and(|mm| range.contains(&mm)));
                }
            }
        }
    }
}
