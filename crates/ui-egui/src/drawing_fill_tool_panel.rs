//! The Hatch window (#19046), for the Hatch tool and for a placed hatch, on the shared drawing tool card
//! ([`crate::drawing_tool_panel`]). The tool and the hatch it edits live in `drawing_workspace::fill`; this
//! only puts the window together.

use crate::SolveApp;
use crate::dialogs::tool_body::ToolBody;
use crate::drawing_tool_panel::{self, Window};
use crate::drawing_workspace::hatch_window::{Asked, Note, Patterns};
use crate::tool_form::Field;

/// What the window shows above its controls, borrowed from the tool's draft, and what was clicked there.
pub(crate) struct Rows<'a> {
    /// None when there is nothing to say.
    pub(crate) note: Option<&'a Note>,
    /// Set when the button beside the note is pressed, which picks another shape for a hatch that lost its
    /// own; none while it has one.
    pub(crate) mend: Option<&'a mut bool>,
    pub(crate) patterns: Patterns<'a>,
    /// What is typed in the search box.
    pub(crate) query: &'a mut String,
    pub(crate) asked: &'a mut Option<Asked>,
}

/// Draws the window, with `controls` along its bottom, while filling (`placing`) or for a placed hatch.
/// Whether it was closed.
pub(crate) fn window(app: &mut SolveApp, ctx: &egui::Context, placing: bool, rows: Rows<'_>, controls: impl FnOnce(&mut egui::Ui)) -> bool {
    let t = solidcraft_theme::Tokens::get();
    // Four tiles to a row.
    let width = t.form_card_width + t.space_24 + t.space_16;
    let window = Window { key: "drawing:fill", command: "drawing.hatch", title: tr!("cmd.drawing.hatch"), width, placing };
    let Rows { note, mend, patterns, query, asked } = rows;
    let body = |body: &mut crate::dialogs::tool_body::DesktopToolBody<'_>| {
        let mut fields = Vec::new();
        if let Some(note) = note {
            fields.push(match note {
                Note::Hint(text) => Field::hint("drawing_fill_note", text),
                Note::Warning(text) => Field::warning("drawing_fill_note", text),
                Note::Unseen(text) => Field::error_status("drawing_fill_note", text),
            });
        }
        if let Some(mend) = mend {
            fields.push(Field::action("drawing:fill:shape", tr!("ui.drawing_fill_tool.change_shape"), true, mend).target("drawing:fill:shape"));
        }
        body.fields(fields);
        *asked = body.hatch_patterns(&patterns, query);
    };
    drawing_tool_panel::window(app, ctx, window, body, controls)
}
