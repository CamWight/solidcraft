//! The cards of the Hole Callout and Chamfer Note tools and of a placed callout (#36468), on the shared
//! drawing tool card ([`crate::drawing_tool_panel`]). The tools and the callout they edit live in
//! `drawing_workspace::callout`; this builds only the cards' fields and actions.

use std::borrow::Cow;

use solidcraft_engine::doc::drawing::callout::{CALLOUT_TOKEN, CalloutKind};
use solidcraft_engine::doc::drawing::dimension::MAX_TEXT_BYTES;

use crate::SolveApp;
use crate::dialogs::tool_body::ToolBody;
use crate::drawing_tool_panel::{self, Card};
use crate::drawing_workspace::callout::{ALIGN_KEYS, COUNTS, Form, Picking, command, title};
use crate::tool_form::host::{SecondaryAction, ToolActions};
use crate::tool_form::{Content, Control, Field};
use crate::ui_kit::Action;

/// The cards' key: their window, remembered drag and scenario handles.
const CARD: &str = "drawing:callout";
const DECIMALS: [&str; 7] = ["0", "1", "2", "3", "4", "5", "6"];

/// The words of each choice, by the row its form keeps.
struct Words {
    decimals: Vec<&'static str>,
    counts: [&'static str; 3],
    aligns: [&'static str; 3],
    arrow: [&'static str; 2],
    /// What the token in the text stands for.
    text_hint: String,
}

impl Words {
    fn new() -> Words {
        let tr = solidcraft_ui_text::tr_by_id;
        Words {
            decimals: std::iter::once(tr!("ui.drawing_panel.auto")).chain(DECIMALS).collect(),
            counts: COUNTS.map(|(_, _, key)| tr(key)),
            aligns: ALIGN_KEYS.map(tr),
            arrow: [tr!("ui.drawing_panel.auto"), tr!("ui.drawing_callout.arrow_picked")],
            text_hint: tr!("ui.drawing_callout.text_hint", token = CALLOUT_TOKEN),
        }
    }
}

/// The options both cards have, bound to `form`. `arrow`: where a new callout's arrow ends too, which a
/// placed one's sets by dragging it.
fn options<'a>(form: &'a mut Form, words: &'a Words, arrow: bool, typed: &'a mut bool) -> Vec<Field<'a>> {
    let Form { text, decimals, count, height, wrap, align, picked_end } = form;
    let label = tr!("ui.drawing_panel.text");
    let text_area = Content::Multiline { label, value: text, rows: 2, limit: MAX_TEXT_BYTES, changed: typed };
    let mut fields = vec![
        Field::content("drawing:callout:text", text_area).target("drawing:callout:text"),
        Field::hint("drawing:callout:text_hint", &words.text_hint),
        Field::choice("drawing:callout:decimals", tr!("ui.drawing_panel.decimals"), decimals, &words.decimals).target("drawing:callout:decimals"),
        Field::segments(
            "drawing:callout:count",
            tr!("ui.drawing_callout.count"),
            count,
            &words.counts,
            &["drawing:callout:count:before", "drawing:callout:count:after", "drawing:callout:count:none"],
        ),
        Field::text("drawing:callout:height", tr!("ui.drawing_callout.height"), height, tr!("ui.drawing_panel.default"))
            .target("drawing:callout:height"),
        Field::text("drawing:callout:wrap", tr!("ui.drawing_note.wrap"), wrap, tr!("ui.drawing_note.wrap_none")).target("drawing:callout:wrap"),
        Field::segments(
            "drawing:callout:align",
            tr!("ui.drawing_note.align"),
            align,
            &words.aligns,
            &["drawing:callout:align:left", "drawing:callout:align:centre", "drawing:callout:align:right"],
        ),
    ];
    if arrow {
        let ends = &["drawing:callout:arrow:auto", "drawing:callout:arrow:picked"];
        fields.push(Field::segments("drawing:callout:arrow", tr!("ui.drawing_callout.arrow"), picked_end, &words.arrow, ends));
    }
    fields
}

/// What a callout says, as its card's row shows it: a long text's start, so the options below stay in sight. The
/// sheet shows all of it.
fn brief(says: &str) -> Cow<'_, str> {
    const LINES: usize = 4;
    const CHARS: usize = 100;
    let end = says.char_indices().nth(CHARS).map_or(says.len(), |(at, _)| at);
    let end = says.match_indices('\n').nth(LINES - 1).map_or(end, |(at, _)| at.min(end));
    match says.split_at(end) {
        (all, "") => Cow::Borrowed(all),
        (start, _) => Cow::Owned(format!("{}…", start.trim_end())),
    }
}

/// What a callout of `kind` reads, as its selector is labelled.
fn reads(kind: CalloutKind) -> &'static str {
    match kind {
        CalloutKind::Hole => tr!("ui.drawing_callout.hole"),
        CalloutKind::Chamfer => tr!("ui.drawing_callout.chamfer"),
    }
}

/// What a tool's card shows of its picks.
pub(crate) struct Placing<'a> {
    /// What is picked: the feature's name, with how many leaders when there are several.
    pub(crate) picked: Option<&'a str>,
    /// What the callout about to be placed says.
    pub(crate) says: Option<&'a str>,
    /// What to know of it that is no refusal.
    pub(crate) warning: Option<&'a str>,
    /// Why it can't be placed as it is, if it can't.
    pub(crate) refused: Option<&'a str>,
    /// What the next click does.
    pub(crate) step: &'a str,
}

/// The tool's card while it is in hand. Whether the selector's clear was pressed, with the card's answer.
pub(crate) fn placing(app: &mut SolveApp, ctx: &egui::Context, kind: CalloutKind, form: &mut Form, shown: Placing<'_>) -> (bool, Option<Action>) {
    let (mut pick, mut clear, mut typed) = (false, false, false);
    let words = Words::new();
    let says = shown.says.map(brief);
    let answer = drawing_tool_panel::placing(app, ctx, CARD, command(kind), title(kind), None, |_, body| {
        let edge = Control::Pick {
            label: reads(kind),
            text: shown.picked.unwrap_or(tr!("dialog.select")),
            active: shown.picked.is_none(),
            filled: shown.picked.is_some(),
            tip: shown.step,
            clear_tip: tr!("ui.clear"),
            handles: ["drawing:callout:pick", "drawing:callout:pick:clear"],
            pick: &mut pick,
            clear: &mut clear,
        };
        let mut fields = vec![Field::control("drawing:callout:pick", edge)];
        if let Some(says) = &says {
            fields.push(Field::value("drawing:callout:says", tr!("ui.drawing_callout.says"), says));
        }
        if let Some(warning) = shown.warning {
            fields.push(Field::warning("drawing:callout:warning", warning));
        }
        fields.extend(options(form, &words, true, &mut typed));
        if let Some(why) = shown.refused {
            fields.push(Field::error_status("drawing:callout:refused", why));
        }
        fields.push(Field::hint("drawing:callout:step", shown.step));
        body.fields(fields);
    });
    (clear, answer)
}

/// What a placed callout's card shows of it.
pub(crate) struct Placed<'a> {
    /// The feature it reads, and how many leaders it has.
    pub(crate) feature: &'a str,
    pub(crate) leaders: &'a str,
    /// What the next click on the sheet picks, when one of its selectors is on.
    pub(crate) picking: Option<Picking>,
    /// What it says now.
    pub(crate) says: &'a str,
    /// Why what it reads isn't found, when it isn't.
    pub(crate) lost: Option<&'a str>,
    /// What to know of it that is no refusal.
    pub(crate) warning: Option<&'a str>,
    /// Why what is typed can't be used, if it can't.
    pub(crate) refused: Option<&'a str>,
    /// Its arrow ends where it was put, not where a new callout's does.
    pub(crate) pinned: bool,
}

/// What was pressed on a placed callout's card, besides its answer.
#[derive(Default)]
pub(crate) struct Pressed {
    pub(crate) reads: bool,
    pub(crate) leaders: bool,
    pub(crate) reset_arrow: bool,
}

/// A placed callout's card, with Cancel, Apply and OK.
pub(crate) fn editing(app: &mut SolveApp, ctx: &egui::Context, kind: CalloutKind, form: &mut Form, shown: Placed<'_>) -> (Pressed, Option<Action>) {
    let (mut pressed, mut typed) = (Pressed::default(), false);
    // The selectors have no clear: a callout always reads something.
    let mut no_clear = [false; 2];
    let [clear_reads, clear_leaders] = &mut no_clear;
    let words = Words::new();
    let says = brief(shown.says);
    let secondary = Some(SecondaryAction::ApplyAndContinue("Apply"));
    let actions = ToolActions { secondary, ..ToolActions::confirm(shown.refused.is_none()) };
    let card = Card { key: CARD, command: command(kind), title: title(kind), actions };
    let answer = drawing_tool_panel::show(app, ctx, card, |_, body| {
        let mut fields = vec![Field::value("drawing:callout:says", tr!("ui.drawing_callout.says"), &says)];
        if let Some(why) = shown.lost {
            fields.push(Field::warning("drawing:callout:lost", why));
        }
        if let Some(warning) = shown.warning {
            fields.push(Field::warning("drawing:callout:warning", warning));
        }
        let selector = |label, text, one, tip, handle, pick, clear| Control::Pick {
            label,
            text,
            active: shown.picking == Some(one),
            filled: true,
            tip,
            clear_tip: "",
            handles: [handle, ""],
            pick,
            clear,
        };
        let (on_reads, on_leaders) = (tr!("ui.drawing_callout.pick_reads"), tr!("ui.drawing_callout.pick_leaders"));
        let read = selector(reads(kind), shown.feature, Picking::Reads, on_reads, "drawing:callout:reads", &mut pressed.reads, clear_reads);
        fields.push(Field::control("drawing:callout:reads", read));
        let label = tr!("ui.drawing_callout.leaders");
        let handle = "drawing:callout:leaders";
        let leaders = selector(label, shown.leaders, Picking::Leaders, on_leaders, handle, &mut pressed.leaders, clear_leaders);
        fields.push(Field::control(handle, leaders));
        if let Some(picking) = shown.picking {
            let step = match picking {
                Picking::Reads => on_reads,
                Picking::Leaders => on_leaders,
            };
            fields.push(Field::hint("drawing:callout:step", step));
        }
        let reset = tr!("ui.drawing_balloon.reset_arrow_tip");
        fields
            .push(Field::action("drawing:callout:reset_arrow", reset, shown.pinned, &mut pressed.reset_arrow).target("drawing:callout:reset_arrow"));
        fields.extend(options(form, &words, false, &mut typed));
        if let Some(why) = shown.refused {
            fields.push(Field::error_status("drawing:callout:refused", why));
        }
        body.fields(fields);
    });
    (pressed, answer)
}

#[cfg(test)]
mod tests {
    use super::brief;

    /// A callout of a usual length shows whole on its card; a long text or one of many lines, its start.
    #[test]
    fn a_card_shows_the_start_of_a_long_text() {
        for says in ["", "3× Ø6.00 THRU", "4× Ø6.60 THRU\n⌴ Ø11.00 ↧ 6.40\nM6×1 - 6H\nTYP"] {
            assert_eq!(brief(says), says);
        }
        assert_eq!(brief(&"Ø".repeat(4000)), format!("{}…", "Ø".repeat(100)));
        assert_eq!(brief("a\nb\nc\nd\ne"), "a\nb\nc\nd…");
    }
}
