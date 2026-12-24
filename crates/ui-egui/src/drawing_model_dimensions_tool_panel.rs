//! The Model Dimensions card (#36966), on the shared drawing tool card ([`crate::drawing_tool_panel`]). What it
//! brings in, and from which view, lives in `drawing_workspace::model_dimensions`; this builds only the card's
//! fields and actions.

use crate::SolveApp;
use crate::dialogs::tool_body::ToolBody;
use crate::drawing_tool_panel::{self, Card};
use crate::tool_form::Field;
use crate::tool_form::host::{SecondaryAction, ToolActions};
use crate::ui_kit::Action;

/// The card's key: its window, its remembered drag and its scenario handles.
const CARD: &str = "drawing:model_dimensions";
/// The ribbon button that opens the card, whose icon heads it.
pub(crate) const COMMAND: &str = "drawing.dimension.from_model.planned";
/// Everything the view shows, or the chosen features, as tests and agents click them.
const CHOICES: [&str; 2] = ["drawing:model_dimensions:all", "drawing:model_dimensions:chosen"];

/// A sketch or feature that can bring dimensions in, and whether it is ticked.
pub(crate) struct Source {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) ticked: bool,
}

/// What the card shows, borrowed from the tool's draft.
pub(crate) struct Rows<'a> {
    /// The view the dimensions go on, as the Browser calls it.
    pub(crate) view: &'a str,
    /// 0: everything the view shows; 1: the ticked features.
    pub(crate) choice: &'a mut usize,
    /// 0: every body; else one past its place in `bodies`.
    pub(crate) body: &'a mut usize,
    pub(crate) bodies: &'a [String],
    pub(crate) sources: &'a mut [Source],
    /// What the last Apply added and left out, and why.
    pub(crate) said: &'a [String],
}

/// The card: OK brings the dimensions in and closes it, Apply keeps it open. Neither can be pressed while only
/// ticked features come in and none is ticked. The answer: the button pressed, if any.
pub(crate) fn card(app: &mut SolveApp, ctx: &egui::Context, title: &str, rows: Rows<'_>) -> Option<Action> {
    let Rows { view, choice, body, bodies, sources, said } = rows;
    let valid = *choice == 0 || sources.iter().any(|source| source.ticked);
    let actions = ToolActions { secondary: Some(SecondaryAction::ApplyAndContinue("Apply")), ..ToolActions::confirm(valid) };
    let choices = [tr!("ui.drawing_model_dimensions.everything"), tr!("ui.drawing_model_dimensions.chosen")];
    let mut all_bodies = vec![tr!("ui.drawing_model_dimensions.all_bodies")];
    all_bodies.extend(bodies.iter().map(String::as_str));
    let handles: Vec<String> = sources.iter().map(|source| format!("drawing:model_dimensions:source:{}", source.id)).collect();
    let said_at: Vec<String> = (0..said.len()).map(|line| format!("said_{line}")).collect();
    drawing_tool_panel::show(app, ctx, Card { key: CARD, command: COMMAND, title, actions }, |_, fields| {
        let chosen = *choice == 1;
        let mut list = vec![
            Field::value("view", tr!("ui.drawing_model_dimensions.view"), view),
            Field::segments("bring_in", tr!("ui.drawing_model_dimensions.bring_in"), choice, &choices, &CHOICES),
        ];
        // One body is the whole design: nothing to choose.
        if bodies.len() > 1 {
            let label = tr!("ui.drawing_model_dimensions.body");
            list.push(Field::choice("body", label, body, &all_bodies).target("drawing:model_dimensions:body"));
        }
        if chosen {
            if sources.is_empty() {
                list.push(Field::hint("none", tr!("ui.drawing_model_dimensions.no_sources")));
            } else {
                let rows = sources.iter_mut().zip(&handles).map(|(source, at)| Field::toggle(at, &source.name, &mut source.ticked).target(at));
                list.push(Field::section("sources", tr!("ui.drawing_model_dimensions.sources"), true, rows.collect()));
                list.push(Field::hint("sketches", tr!("ui.drawing_model_dimensions.sources_help")));
            }
        }
        list.extend(said.iter().zip(&said_at).map(|(line, at)| Field::hint(at, line)));
        fields.fields(list);
    })
}
