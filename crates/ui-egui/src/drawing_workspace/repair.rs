//! Repair Annotations (#36966), on a view's and a sheet's right-click menu: puts what has lost its place on the
//! model back where it was last seen. The window shows what a dry run says before anything changes, with each one
//! that can't go back by itself and why: a click selects it on its sheet, where its end can be dragged onto
//! something. Its Apply is one undo step. `engine.execute` never opens it.

use std::collections::{BTreeSet, HashMap};

use serde_json::{Value, json};
use solidcraft_engine::Sel;
use solidcraft_engine::doc::drawing::Drawing;
use solidcraft_engine::doc::ids;

use super::kinds;
use crate::SolveApp;
use crate::ui_kit;

/// The command the window runs, and the id `ui.start` opens it by.
pub(super) const REPAIR: &str = "drawing.annotations.repair";

/// The window while it is open.
pub(super) struct Repair {
    /// The design tab and the drawing it was opened on: it closes when either is no longer open.
    owner: (u64, u64),
    views: Vec<u64>,
    /// The dry run at a revision: what it says, or the engine's refusal. Asked again at another revision.
    answer: Option<(u64, Result<Answer, String>)>,
}

/// What a dry run says.
struct Answer {
    /// How many go back whole, of how many that are lost.
    back: u64,
    total: usize,
    /// Whether any lost end is found.
    any: bool,
    /// Those that don't go back whole, by why.
    left: Vec<(String, Vec<Lost>)>,
    /// Why each view that couldn't be looked at couldn't be.
    not_read: Vec<String>,
}

/// One that is still lost: what it is, and its number among its kind on its sheet, as the Browser counts them.
#[derive(Clone)]
struct Lost {
    object: u64,
    sheet: u64,
    /// Its kind, as the reply and the Browser's labels name it.
    kind: String,
    number: usize,
}

impl Repair {
    /// The window for `views` of the drawing open now; none without a drawing or a view.
    pub(super) fn open(app: &SolveApp, views: Vec<u64>) -> Option<Self> {
        let drawing = app.session.drawing(REPAIR).ok().filter(|_| super::active(app) && !views.is_empty())?;
        Some(Self { owner: (app.session.uid, drawing.id), views, answer: None })
    }

    /// The window for every view of `sheet`.
    pub(super) fn of_sheet(app: &SolveApp, sheet: u64) -> Option<Self> {
        let views = app.session.drawing(REPAIR).ok()?.views.iter().filter(|view| view.sheet == sheet).map(|view| view.id).collect();
        Self::open(app, views)
    }

    fn run(&self, app: &mut SolveApp, dry_run: bool) -> Result<Value, String> {
        let views: Vec<String> = self.views.iter().copied().map(ids::encode).collect();
        app.run(REPAIR, json!({"views": views, "dry_run": dry_run}))
    }

    /// Runs the dry run when it has no answer at this revision. Never while a picker is open, since the engine
    /// refuses commands then.
    fn ask(&mut self, app: &mut SolveApp, drawing: &Drawing) {
        let revision = app.session.revision;
        if self.answer.as_ref().is_some_and(|(at, _)| *at == revision) || app.file_picker_busy() {
            return;
        }
        let reply = self.run(app, true).map(|reply| Answer::read(drawing, &self.views, &reply));
        self.answer = Some((revision, reply));
    }
}

impl Answer {
    fn read(drawing: &Drawing, views: &[u64], reply: &Value) -> Answer {
        let items = reply["items"].as_array().map(Vec::as_slice).unwrap_or_default();
        let numbers = numbers(drawing, views);
        let mut left: Vec<(String, Vec<Lost>)> = Vec::new();
        for item in items.iter().filter(|item| item["outcome"] != "back") {
            let object = item["object"].as_str().and_then(ids::decode);
            let Some((object, &(sheet, number))) = object.and_then(|object| Some((object, numbers.get(&object)?))) else { continue };
            let lost = Lost { object, sheet, kind: item["kind"].as_str().unwrap_or_default().to_string(), number };
            // In the reply's own words, which the window puts in the interface's language as it draws them.
            let why = item["why"].as_str().or(item["reason"].as_str()).unwrap_or_default();
            match left.iter_mut().find(|(reason, _)| reason == why) {
                Some((_, those)) => those.push(lost),
                None => left.push((why.to_string(), vec![lost])),
            }
        }
        let not_read = reply["not_read"].as_array().into_iter().flatten().filter_map(|view| view["why"].as_str());
        Answer {
            back: reply["back"].as_u64().unwrap_or_default(),
            total: items.len(),
            any: items.iter().any(|item| item["found"].as_u64().is_some_and(|found| found > 0)),
            left,
            not_read: not_read.map(str::to_string).collect(),
        }
    }
}

/// What is on the sheets of `views`: each one's sheet, and its number among its kind there.
fn numbers(drawing: &Drawing, views: &[u64]) -> HashMap<u64, (u64, usize)> {
    let sheets: BTreeSet<u64> = views.iter().filter_map(|view| Some(drawing.view(*view)?.sheet)).collect();
    let mut numbers = HashMap::new();
    for sheet in sheets {
        for (_, those) in drawing.on_sheet(sheet).by_kind() {
            numbers.extend(those.iter().enumerate().map(|(index, object)| (*object, (sheet, index + 1))));
        }
    }
    numbers
}

/// Draw the window when it is open, and run what it asks for. Called once per frame.
pub(super) fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut form) = app.drawing_workspace.repair.take() else { return };
    let Ok(drawing) = app.session.drawing(REPAIR).cloned() else { return };
    form.views.retain(|view| drawing.view(*view).is_some());
    if !super::active(app) || form.owner != (app.session.uid, drawing.id) || form.views.is_empty() {
        return;
    }
    form.ask(app, &drawing);
    let ready = matches!(&form.answer, Some((_, Ok(answer))) if answer.any);
    let chosen = super::selected_objects(app);
    let mut clicked = None;
    let (closed, action) = ui_kit::Window::new(egui::Id::unique("sc_drawing_repair"), "edit", tr!("cmd.drawing.annotations.repair"))
        .actions(tr!("ui.apply"), tr!("ui.cancel"), None)
        .show(ctx, ready, |ui| {
            if let Some((_, reply)) = &form.answer {
                clicked = body(ui, reply, &chosen);
            }
        });
    if closed || action == ui_kit::Action::Cancel {
        return;
    }
    if action == ui_kit::Action::Ok && ready {
        match form.run(app, false) {
            // What still needs someone stays listed, asked for anew at the next frame.
            Ok(reply) if reply["needs_you"].as_u64() == Some(0) => return,
            Ok(_) => {}
            Err(error) => app.set_status(error, true),
        }
    }
    if let Some(lost) = clicked
        && super::show_sheet(app, drawing.id, lost.sheet)
    {
        crate::viewport::select(app, Some(Sel::Drawing { drawing: drawing.id, object: lost.object }), false, false);
    }
    app.drawing_workspace.repair = Some(form);
}

/// The window's body: how many go back, then the others by why. The one clicked. Each one's handle is
/// `dialog:list:<id>`.
fn body(ui: &mut egui::Ui, reply: &Result<Answer, String>, chosen: &[u64]) -> Option<Lost> {
    let answer = match reply {
        Ok(answer) => answer,
        Err(error) => {
            ui_kit::text(ui, &crate::i18n::tr_diagnostic(error), ui_kit::Text::Error("drawing_repair_error"));
            return None;
        }
    };
    if answer.total == 0 && answer.not_read.is_empty() {
        ui_kit::text(ui, tr!("ui.drawing_repair.none"), ui_kit::Text::Note("drawing_repair_none"));
    }
    if answer.total > 0 {
        let (back, total) = (answer.back.to_string(), answer.total.to_string());
        ui_kit::text(ui, &tr!("ui.drawing_repair.back", back = &back, total = &total), ui_kit::Text::Report("drawing_repair_back", false));
    }
    for why in &answer.not_read {
        ui_kit::text(ui, &crate::i18n::tr_diagnostic(why), ui_kit::Text::Error("drawing_repair_not_read"));
    }
    if answer.left.is_empty() {
        return None;
    }
    ui.separator();
    ui_kit::text(ui, tr!("ui.drawing_repair.left"), ui_kit::Text::Hint("drawing_repair_left"));
    let height = ui_kit::row_height();
    let mut clicked = None;
    egui::ScrollArea::vertical().id_salt("drawing_repair").max_height(height * 10.0).show(ui, |ui| {
        for (why, those) in &answer.left {
            ui_kit::text(ui, &reason(why), ui_kit::Text::Note("drawing_repair_reason"));
            for lost in those {
                // Only the rows in sight are laid out: a big drawing can have lost thousands.
                let row = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), height));
                if !ui.is_rect_visible(row) {
                    ui.allocate_space(row.size());
                    continue;
                }
                let name = kinds::name(&lost.kind, lost.number);
                if ui_kit::list_picker(ui, &ids::encode(lost.object), &name, chosen.contains(&lost.object)).clicked() {
                    clicked = Some(lost.clone());
                }
            }
        }
    });
    clicked
}

/// Why one isn't back: a reason the engine names, or its own words.
fn reason(why: &str) -> String {
    match why {
        "unplaced" => tr!("ui.drawing_repair.unplaced").to_string(),
        "nothing" => tr!("ui.drawing_repair.nothing").to_string(),
        "several" => tr!("ui.drawing_repair.several").to_string(),
        "changed" => tr!("ui.drawing_repair.changed").to_string(),
        why => crate::i18n::tr_diagnostic(why),
    }
}
