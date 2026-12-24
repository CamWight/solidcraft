//! The Parts List tool's card ([`drawing_tool_panel`]): the fields of a list through the shared form
//! renderer. The drawing workspace's Parts List (`drawing_workspace::parts_list`) owns what is typed
//! and what the buttons do; this module only presents it, as a tool source the UI guard checks.
use solidcraft_engine::doc::drawing::table::{MAX_MASS_DECIMALS, MassUnit};
use solidcraft_ui_intent::form::Quantity;

use crate::{
    SolveApp,
    dialogs::tool_body::ToolBody,
    drawing_tool_panel::{self, Card},
    tool_form::{
        Control, Field,
        host::{SecondaryAction, ToolActions},
    },
    ui_kit,
};

/// The card's id: its window, its remembered drag and its handles.
const CARD: &str = "sc_drawing_parts_list";
/// The command whose icon heads the card.
const COMMAND: &str = "drawing.parts_list";
/// The heading's segments, as tests and agents click them.
const HEADING_TARGETS: [&str; 2] = ["drawing:parts_list:heading:top", "drawing:parts_list:heading:bottom"];

/// The decimals a mass can show, each at its own number.
const MASS_DECIMALS: [&str; MAX_MASS_DECIMALS as usize + 1] = ["0", "1", "2", "3", "4", "5", "6"];

/// How a list shows a mass, as chosen.
pub(crate) struct MassFields<'a> {
    /// A place in [`MassUnit::ALL`].
    pub(crate) unit: &'a mut usize,
    pub(crate) decimals: &'a mut usize,
}

/// One column of a list, as typed: whether it prints, and its width.
pub(crate) struct ColumnFields<'a> {
    /// The column's own name, which its field ids and test handles carry.
    pub(crate) name: &'a str,
    pub(crate) heading: &'a str,
    pub(crate) shown: &'a mut bool,
    pub(crate) width: &'a mut String,
}

/// The alignments of a column's text, as tests and agents click them.
const ALIGN_TARGETS: [&str; 3] = ["drawing:parts_list:align:left", "drawing:parts_list:align:center", "drawing:parts_list:align:right"];

/// The Edit column row: what it can be on (no column, each of the list's, a new one), and the rows
/// for the one it is on.
pub(crate) struct ColumnEdit<'a> {
    pub(crate) options: Vec<&'a str>,
    pub(crate) on: &'a mut usize,
    pub(crate) rows: ColumnRows<'a>,
}

/// The rows under Edit column.
pub(crate) enum ColumnRows<'a> {
    Nothing,
    Column {
        heading: &'a mut String,
        /// The alignments' names, in the order of [`ALIGN_TARGETS`], and the one it has.
        aligns: &'a [&'a str; 3],
        align: &'a mut usize,
        /// Whether a column stands before it and after it, which it can change places with.
        can_move: [bool; 2],
        up: &'a mut bool,
        down: &'a mut bool,
        remove: &'a mut bool,
    },
    New {
        /// What the column can show: none chosen yet, then each field its rows have.
        properties: &'a [&'a str],
        property: &'a mut usize,
        heading: &'a mut String,
        add: &'a mut bool,
    },
}

/// A placed list's fields, as typed.
pub(crate) struct ListFields<'a> {
    pub(crate) model: &'a str,
    /// 0: the heading at the top; 1: at the bottom.
    pub(crate) heading: &'a mut usize,
    pub(crate) row_height: &'a mut String,
    pub(crate) columns: Vec<ColumnFields<'a>>,
    pub(crate) edit: ColumnEdit<'a>,
    /// None for a list with no column that shows a mass.
    pub(crate) mass: Option<MassFields<'a>>,
    pub(crate) hardware: &'a mut bool,
    /// Set when Renumber is pressed: the caller numbers the list again.
    pub(crate) renumber: &'a mut bool,
    /// Why the fields make no list, if they don't: OK and Apply wait, and the card says why.
    pub(crate) refused: Option<&'a str>,
}

/// The card while placing: how to place a list when `hint`, and Finish, which puts the tool down
/// (D08). The answer: the button pressed, if any.
pub(crate) fn placing(app: &mut SolveApp, ctx: &egui::Context, title: &str, hint: bool) -> Option<ui_kit::Action> {
    // The footer translates the key.
    let actions = ToolActions { accept: None, cancel: "ui.drawing_panel.finish", secondary: None, valid: true, applying: false };
    drawing_tool_panel::show(app, ctx, Card { key: CARD, command: COMMAND, title, actions }, |_, fields| {
        if hint {
            fields.fields(vec![Field::hint("place", tr!("ui.drawing_parts_list.place"))]);
        }
    })
}

/// The card for a placed list: `list`'s fields, then Cancel, Apply and OK (D08). The answer: the
/// button pressed, if any.
pub(crate) fn editing(app: &mut SolveApp, ctx: &egui::Context, title: &str, list: ListFields<'_>) -> Option<ui_kit::Action> {
    let ListFields { model, heading, row_height, columns, edit, mass, hardware, renumber, refused } = list;
    let actions = ToolActions { secondary: Some(SecondaryAction::ApplyAndContinue("Apply")), ..ToolActions::confirm(refused.is_none()) };
    // Each column's field ids and test handles, by the column's own name.
    let names: Vec<[String; 4]> = columns
        .iter()
        .map(|c| {
            let n = c.name;
            [
                format!("shown_{n}"),
                format!("width_{n}"),
                format!("drawing:parts_list:column:{n}:shown"),
                format!("drawing:parts_list:column:{n}:width"),
            ]
        })
        .collect();
    let sides = [tr!("ui.top"), tr!("ui.bottom")];
    let units: Vec<&str> = MassUnit::ALL.iter().map(|unit| unit.symbol()).collect();
    let unit_targets: Vec<String> = units.iter().map(|unit| format!("drawing:parts_list:mass_unit:{unit}")).collect();
    let unit_targets: Vec<&str> = unit_targets.iter().map(String::as_str).collect();
    let ColumnEdit { options, on, rows: edited } = edit;
    drawing_tool_panel::show(app, ctx, Card { key: CARD, command: COMMAND, title, actions }, |_, fields| {
        let mut rows = Vec::new();
        for (column, [shown, width, shown_at, width_at]) in columns.into_iter().zip(&names) {
            rows.push(Field::toggle(shown, column.heading, column.shown).target(shown_at));
            rows.push(
                Field::expr(width, tr!("ui.width"), column.width, tr!("ui.drawing_panel.auto")).with_quantity(Quantity::Length).target(width_at),
            );
        }
        rows.push(Field::choice("edit_column", tr!("ui.drawing_parts_list.edit_column"), on, &options).target("drawing:parts_list:edit_column"));
        rows.extend(edited.fields());
        let mut list = vec![
            Field::value("model", tr!("ui.drawing_panel.model"), model),
            Field::segments("heading", tr!("ui.drawing_panel.heading"), heading, &sides, &HEADING_TARGETS),
            Field::expr("row_height", tr!("ui.drawing_panel.row_height"), row_height, "")
                .with_quantity(Quantity::Length)
                .target("drawing:parts_list:row_height"),
            Field::section("columns", tr!("ui.drawing_panel.columns"), true, rows),
        ];
        if let Some(MassFields { unit, decimals }) = mass {
            let shown = vec![
                Field::segments("mass_unit", tr!("Unit"), unit, &units, &unit_targets),
                Field::choice("mass_decimals", tr!("ui.drawing_panel.decimals"), decimals, &MASS_DECIMALS).target("drawing:parts_list:mass_decimals"),
            ];
            list.push(Field::section("mass", tr!("Mass"), true, shown));
        }
        list.push(
            Field::toggle("press_in_hardware", tr!("ui.drawing_panel.press_in_hardware"), hardware).target("drawing:parts_list:press_in_hardware"),
        );
        if let Some(why) = refused {
            list.push(Field::error_status("refused", why));
        }
        let renumber_row = Field::action("renumber", tr!("ui.drawing_panel.renumber"), true, renumber)
            .with_help(tr!("ui.drawing_parts_list.renumber"))
            .target("drawing:parts_list:renumber");
        list.push(Field::section("items", tr!("ui.drawing_panel.items"), true, vec![renumber_row]));
        fields.fields(list);
    })
}

impl<'a> ColumnRows<'a> {
    fn fields(self) -> Vec<Field<'a>> {
        let heading_row = |heading: &'a mut String| {
            Field::text("column_heading", tr!("ui.drawing_parts_list.column_heading"), heading, "").target("drawing:parts_list:column_heading")
        };
        match self {
            ColumnRows::Nothing => Vec::new(),
            ColumnRows::Column { heading, aligns, align, can_move: [before, after], up, down, remove } => {
                let buttons = vec![
                    ("drawing:parts_list:move_up", tr!("Move up"), before, up),
                    ("drawing:parts_list:move_down", tr!("Move down"), after, down),
                    ("drawing:parts_list:remove_column", tr!("ui.drawing_parts_list.remove_column"), true, remove),
                ];
                vec![
                    heading_row(heading),
                    Field::segments("column_align", tr!("Alignment"), align, aligns, &ALIGN_TARGETS),
                    Field::control("column_actions", Control::Actions { buttons }),
                ]
            }
            ColumnRows::New { properties, property, heading, add } => {
                let chosen = *property > 0;
                vec![
                    Field::choice("column_property", tr!("ui.drawing_parts_list.property"), property, properties)
                        .target("drawing:parts_list:property"),
                    heading_row(heading),
                    Field::action("add_column", tr!("Add column"), chosen, add).target("drawing:parts_list:add_column"),
                ]
            }
        }
    }
}
