//! Model Dimensions (#36966): the ribbon button's card. It brings the design's own dimensions into the view
//! selected on the sheet (`drawing.dimension.from_model`): all the view can show, those of one body, or those of
//! the sketches and features ticked. Each Apply is one undo step, and the card says what was left out and why.
//! `engine.execute` never opens it.

use serde_json::{Value, json};
use solidcraft_engine::doc::ids;
use solidcraft_engine::schema::drawing_model_dimensions::SkipReason;

use super::{Tool, close_panel};
use crate::SolveApp;
use crate::drawing_model_dimensions_tool_panel::{self as panel, Rows, Source};
use crate::ui_kit;

const FROM_MODEL: &str = "drawing.dimension.from_model";

/// What the card chooses, while it is open.
pub(super) struct Draft {
    view: u64,
    /// 0: everything the view shows; 1: the ticked features.
    choice: usize,
    /// The body the dimensions are of, by name; none for every body.
    body: Option<String>,
    sources: Vec<Source>,
    bodies: Vec<String>,
    /// The session and its revision `sources` and `bodies` were read at.
    read_at: (u64, u64),
    said: Vec<String>,
}

/// Opens the card for the view selected on the sheet, or says to select one.
pub(super) fn start(app: &mut SolveApp) {
    let Some(view) = crate::drawing_sheet_page::selected_drawing_view(app) else {
        app.set_status(tr!(app, "ui.drawing_ribbon.select_view_first").to_string(), true);
        return;
    };
    let mut draft = Draft { view, choice: 0, body: None, sources: Vec::new(), bodies: Vec::new(), read_at: (0, 0), said: Vec::new() };
    draft.read(app);
    app.drawing_workspace.model_dimensions = Some(draft);
    app.drawing_workspace.options = Some(Tool::ModelDimensions);
}

impl Draft {
    /// The design's sketches, features and bodies as they are now, keeping what is ticked and the body chosen.
    fn read(&mut self, app: &SolveApp) {
        let ticked = |id: u64| self.sources.iter().any(|source| source.id == id && source.ticked);
        let sources = solidcraft_engine::cmd::drawing_dimension_sources(&app.session);
        self.sources = sources.into_iter().map(|(id, name)| Source { id, name, ticked: ticked(id) }).collect();
        self.bodies = app.session.model.state().bodies.iter().map(|body| body.name.clone()).collect();
        self.body = self.body.take().filter(|body| self.bodies.contains(body));
        self.read_at = (app.session.uid, app.session.revision);
    }

    /// What the command is given.
    fn params(&self) -> Value {
        let mut params = json!({"view": ids::encode(self.view)});
        if self.choice == 1 {
            let ticked = self.sources.iter().filter(|source| source.ticked).map(|source| source.id.to_string());
            params["features"] = json!(ticked.collect::<Vec<String>>());
        }
        if let Some(body) = &self.body {
            params["body"] = json!(body);
        }
        params
    }
}

/// The card: the view it works on follows the one selected on the sheet. It closes when that view goes.
pub(super) fn card(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut draft) = app.drawing_workspace.model_dimensions.take() else {
        close_panel(app);
        return;
    };
    if let Some(view) = crate::drawing_sheet_page::selected_drawing_view(app).filter(|view| *view != draft.view) {
        draft.view = view;
        draft.said.clear();
    }
    let Some(name) = super::browser::name_of(app, draft.view) else {
        close_panel(app);
        return;
    };
    if draft.read_at != (app.session.uid, app.session.revision) {
        draft.read(app);
    }
    let mut body = draft.body.as_ref().and_then(|body| draft.bodies.iter().position(|each| each == body)).map_or(0, |at| at + 1);
    let rows =
        Rows { view: &name, choice: &mut draft.choice, body: &mut body, bodies: &draft.bodies, sources: &mut draft.sources, said: &draft.said };
    let answer = panel::card(app, ctx, Tool::ModelDimensions.title(), rows);
    draft.body = body.checked_sub(1).and_then(|at| draft.bodies.get(at).cloned());
    let close = match answer {
        Some(ui_kit::Action::Cancel) => true,
        Some(action @ (ui_kit::Action::Ok | ui_kit::Action::Apply)) => match app.run(FROM_MODEL, draft.params()) {
            Ok(reply) => {
                let count = |list: &str| reply[list].as_array().map_or(0, Vec::len).to_string();
                let text = tr!(app, "ui.drawing_ribbon.model_dimensions_added", added = &count("added"), skipped = &count("skipped"));
                draft.said = std::iter::once(text.clone()).chain(left_out(&reply)).collect();
                app.set_status(text, false);
                action == ui_kit::Action::Ok
            }
            // The card stays open with what was chosen, and the status says why.
            Err(why) => {
                app.set_status(why, true);
                false
            }
        },
        _ => false,
    };
    if close {
        close_panel(app);
    } else {
        app.drawing_workspace.model_dimensions = Some(draft);
    }
}

/// Why `reply` left dimensions out, a line for each reason with how many.
fn left_out(reply: &Value) -> Vec<String> {
    let skipped = reply["skipped"].as_array().map(Vec::as_slice).unwrap_or_default();
    let line = |reason: &SkipReason| {
        let code = json!(reason);
        let count = skipped.iter().filter(|each| each["reason"] == code).count();
        let count = Some(count).filter(|count| *count > 0)?.to_string();
        Some(match reason {
            SkipReason::AlreadyShown => tr!("ui.drawing_model_dimensions.already_shown", count = &count),
            SkipReason::NotSupported => tr!("ui.drawing_model_dimensions.not_supported", count = &count),
            SkipReason::Driven => tr!("ui.drawing_model_dimensions.driven", count = &count),
            SkipReason::NotFaceOn => tr!("ui.drawing_model_dimensions.not_face_on", count = &count),
            SkipReason::NotFound => tr!("ui.drawing_model_dimensions.not_found", count = &count),
            SkipReason::NotDrawn => tr!("ui.drawing_model_dimensions.not_drawn", count = &count),
            SkipReason::Unmeasurable => tr!("ui.drawing_model_dimensions.unmeasurable", count = &count),
            SkipReason::ValueDiffers => tr!("ui.drawing_model_dimensions.value_differs", count = &count),
            SkipReason::InComponent => tr!("ui.drawing_model_dimensions.in_component", count = &count),
        })
    };
    SkipReason::ALL.iter().filter_map(line).collect()
}
