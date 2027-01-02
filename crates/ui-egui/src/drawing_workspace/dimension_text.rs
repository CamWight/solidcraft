//! The Text section of a placed dimension's panel (#32090): its text round the measured number (notes
//! above and below the number's line, and the words before and after the number on it), its text
//! height, the gap between its text and its line, where its text sits (#27222) and its decimals.
//!
//! The state is apart from the looks: a [`Draft`] of the fields, the part of the panel's one
//! `drawing.dimension.edit` it makes ([`changes`]), and [`TextSection::rows`], which draws the draft.
//!
//! Notes above and below stay in the dimension's own text, as lines round the line that holds
//! `{value}`: the text is the one place they are kept, and the sheet draws it as it is. A chain or
//! a set has no text: each of its members shows its own number, and the panel edits what they share.
use serde_json::{Map, Value, json};
use solidcraft_engine::doc::drawing::dimension::{
    self as dim, MAX_DECIMALS, MAX_TEXT_BYTES, QUANTITY_TOKEN, TextAlong, TextLine, TextPlace, VALUE_TOKEN, symbol_name,
};
use solidcraft_engine::doc::ids;
use solidcraft_engine::drawing_dimension_paper::GAP_MM;
use solidcraft_engine::geom::gdt::{self, Characteristic};

use solidcraft_theme::Tokens;
use solidcraft_ui_text::tr;

use crate::SolveApp;
use crate::ui_kit::{self, BackingTooltipExt as _};

const EDIT: &str = "drawing.dimension.edit";

/// The most bytes the text's fields take: more than a dimension saves, so a text pasted too long is seen whole and the
/// section says so, instead of cutting it.
const TYPED_BYTES: usize = 4 * MAX_TEXT_BYTES;

/// Text heights offered, in millimetres: ISO 3098's.
const TEXT_HEIGHTS: [f64; 6] = [1.8, 2.5, 3.5, 5.0, 7.0, 10.0];
/// Gaps between a text and its line offered, in millimetres: the usual 1 and a step either side.
const GAPS: [f64; 4] = [0.5, 1.0, 1.5, 2.0];
/// Decimals offered: every count a dimension shows.
const DECIMALS: [f64; 7] = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
/// The places along its line a text is offered (#27222), in the order the Text position list shows
/// them; a dragged text's own place follows them, shown but never offered.
const ALONG: [Along; 5] = [
    Along::Middle,
    Along::End(TextAlong::NearLeft),
    Along::End(TextAlong::NearRight),
    Along::End(TextAlong::BeyondLeft),
    Along::End(TextAlong::BeyondRight),
];
/// Above its line or in it (#27222), as the Text line list shows them; none follows the standard.
const LINE: [Option<TextLine>; 3] = [None, Some(TextLine::Above), Some(TextLine::InLine)];

/// A size on paper in millimetres: the dimension's own, or its drawing's while it sets none.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Size {
    mm: f64,
    own: bool,
}

impl Size {
    /// The size `own`, or `drawings` while the dimension sets none.
    fn of(own: Option<f64>, drawings: f64) -> Size {
        Size { mm: own.unwrap_or(drawings), own: own.is_some() }
    }

    /// What takes a dimension from `saved` to this in an edit's `set`: `null` back to its drawing's.
    fn change(self, saved: Size) -> Option<Value> {
        if !self.own {
            return saved.own.then_some(Value::Null);
        }
        (self.mm.is_finite() && (!saved.own || (self.mm - saved.mm).abs() > 1e-9)).then(|| json!(self.mm))
    }

    /// Its box, whose list starts with the way back to `drawings`, the size its drawing gives it.
    fn show(&mut self, ui: &mut egui::Ui, combo: ui_kit::ValueCombo<'_>, drawings: f64) {
        let mut given_back = false;
        let changed = combo.own(tr!("ui.drawing_panel.as_drawing"), &mut given_back).show(ui, &mut self.mm).changed();
        if given_back {
            *self = Size::of(None, drawings);
        } else if changed {
            self.own = true;
        }
    }
}

/// What the section can change, apart from how it shows it: the three parts of the dimension's text,
/// its text height and the gap between its text and its line in millimetres, and its decimals.
#[derive(Clone, Debug, PartialEq)]
struct Draft {
    /// Lines of notes above the number's line.
    above: ui_kit::TokenText,
    /// The line with the measured number (`{value}`) and the words before and after it, or the
    /// whole text when it shows no number.
    line: ui_kit::TokenText,
    /// Lines of notes below the number's line.
    below: ui_kit::TokenText,
    text_height: Size,
    /// The gap between the text and its line: the usual one ([`GAP_MM`]) until [`Draft::with_gap`].
    gap: Size,
    /// A whole number of decimals; a field's in-between value rounds ([`whole_decimals`]).
    decimals: f64,
    /// Where its text sits along its line or arc (#27222): the middle until [`Draft::with_position`].
    along: Along,
    /// Whether its text stands above its line or in it, or as its standard sets them (#27222).
    text_line: Option<TextLine>,
}

/// Where a dimension's text sits along its line or arc, as the section offers it (#27222).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Along {
    /// In the middle.
    Middle,
    /// Near or beyond an end.
    End(TextAlong),
    /// At a place of its own, dragged there: shown, never picked.
    Dragged,
}

impl Draft {
    /// The draft with the gap `gap` between its text and its line.
    fn with_gap(self, gap: Size) -> Draft {
        Draft { gap, ..self }
    }

    /// The draft with its text at `along` its line, above or in it as `text_line` says.
    fn with_position(self, along: Along, text_line: Option<TextLine>) -> Draft {
        Draft { along, text_line, ..self }
    }

    /// The draft of a dimension whose text is `text` (`{value}` alone when it has none of its own).
    /// Each part holds as a token what the dimension's text does: `{value}`, `{qty}` and each field
    /// its sheet has ([`dim::is_text_token`]).
    fn of(text: &str, text_height: Size, decimals: u8) -> Draft {
        let lines: Vec<&str> = text.split('\n').collect();
        let part = |lines: &[&str]| ui_kit::TokenText::ruled(&lines.join("\n"), dim::is_text_token, TYPED_BYTES);
        let (above, line, below) = match lines.iter().position(|line| dim::text_shows_value(line)) {
            Some(at) => {
                let (above, rest) = lines.split_at(at);
                // The line found is the first of `rest`, which is never empty.
                let (line, below) = rest.split_at(rest.len().min(1));
                (part(above), part(line), part(below))
            }
            None => (part(&[]), part(lines.as_slice()), part(&[])),
        };
        Draft { above, line, below, text_height, gap: Size::of(None, GAP_MM), decimals: f64::from(decimals), along: Along::Middle, text_line: None }
    }

    /// The dimension's text: the parts that hold anything, a line apart.
    fn text(&self) -> String {
        [&self.above, &self.line, &self.below].iter().map(|part| part.text()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n")
    }

    /// Says that its text is longer than a dimension saves; nothing for one that fits.
    fn too_long(&self) -> Option<String> {
        super::note_format::too_long(self.text().trim().len(), MAX_TEXT_BYTES)
    }
}

/// `decimals` as the whole number of decimals it rounds to, within what a dimension shows.
fn whole_decimals(decimals: f64) -> u8 {
    // A float cast saturates, and NaN casts to 0.
    decimals.round().clamp(0.0, f64::from(MAX_DECIMALS)) as u8
}

/// The text a dimension keeps for what was typed as it, here or in the box on the sheet: none (its
/// number, measured) for nothing, `{value}` alone or the number itself as `measured` reads, else the
/// text without the spaces round it.
pub(crate) fn typed_text<'a>(typed: &'a str, measured: Option<&str>) -> Option<&'a str> {
    dim::own_text(typed.trim()).filter(|text| measured != Some(*text))
}

/// What takes a dimension from `saved` to `draft` in a `drawing.dimension.edit`'s `set`: only what
/// changed, nothing when nothing did.
fn changes(saved: &Draft, draft: &Draft) -> Map<String, Value> {
    let mut set = Map::new();
    let text = draft.text();
    if text != saved.text() {
        set.insert("override_text".into(), json!(typed_text(&text, None)));
    }
    let decimals = whole_decimals(draft.decimals);
    if decimals != whole_decimals(saved.decimals) {
        set.insert("decimals".into(), json!(decimals));
    }
    for (key, now, was) in [("text_height", draft.text_height, saved.text_height), ("text_gap_mm", draft.gap, saved.gap)] {
        if let Some(change) = now.change(was) {
            set.insert(key.into(), change);
        }
    }
    // The middle takes a dragged text back to it, or a text near or beyond an end off that end.
    match draft.along {
        _ if draft.along == saved.along => {}
        Along::Middle if saved.along == Along::Dragged => {
            set.insert("text".into(), json!(TextPlace::Centred));
        }
        Along::Middle => {
            set.insert("text_along".into(), Value::Null);
        }
        Along::End(along) => {
            set.insert("text_along".into(), json!(along));
        }
        Along::Dragged => {}
    }
    if draft.text_line != saved.text_line {
        set.insert("text_line".into(), json!(draft.text_line));
    }
    set
}

/// What the section shows read only, beside the draft.
struct Read {
    saved: Draft,
    /// The text height its drawing gives it.
    drawings_height: f64,
    /// The decimals its ± or limits tolerance is written with, if it has one.
    tolerance_decimals: Option<u8>,
    /// Whether its number is a fraction, which has no decimals.
    fraction: bool,
    /// Whether it has a text of its own: a chain's or a set's members each show their own number.
    own_text: bool,
    /// Whether its text keeps a gap of its own from its line: an ordinate set's numbers don't.
    text_gap: bool,
    /// Whether its text can stand near or beyond an end: a linear dimension's or an angle's.
    text_along: bool,
    /// Whether its text can stand above its line or in it as it chooses: a linear dimension's.
    text_line: bool,
}

/// Dimension `dimension` of the open drawing as the section reads it, a chain or a set as a whole
/// (its members share its text height, gap and decimals). None when there is no such dimension.
fn read(app: &SolveApp, dimension: u64) -> Option<Read> {
    let drawing = app.session.drawing("drawing.inspect").ok()?;
    let d = drawing.dimension(dimension)?;
    let along = match (d.text, d.text_along) {
        (TextPlace::At(_), _) => Along::Dragged,
        (TextPlace::Centred, Some(along)) => Along::End(along),
        (TextPlace::Centred, None) => Along::Middle,
    };
    let saved = Draft::of(d.override_text.as_deref().unwrap_or(VALUE_TOKEN), Size::of(d.text_height, drawing.text_height), d.decimals)
        .with_gap(Size::of(d.text_gap_mm, GAP_MM))
        .with_position(along, d.text_line);
    let units = app.session.doc.drawing_units(drawing);
    let tolerance_decimals = dim::tolerance_decimals(d, units);
    let fraction = !d.kind.is_angle() && dim::fractions_in(units, d.length_format.unwrap_or(drawing.length_format)).is_some();
    Some(Read {
        saved,
        drawings_height: drawing.text_height,
        tolerance_decimals,
        fraction,
        own_text: d.kind.takes_text(),
        text_gap: d.kind.takes_text_gap(),
        text_along: d.kind.takes_text_along(),
        text_line: d.kind.takes_text_line(),
    })
}

/// The section as it is open: whose dimension's, what is saved and what its fields hold now.
pub(super) struct TextSection {
    dimension: u64,
    /// The design's revision `read` was taken at.
    revision: u64,
    read: Read,
    draft: Draft,
    /// The text the last Apply or OK was refused for, and why: said beside the text until it changes.
    refused: Option<(String, String)>,
    /// The text has just been refused, or become too long: the words that say so come into sight, once.
    bring: bool,
    /// The GD&T symbols the section puts in, each laid out once as its feature control frame draws it.
    symbols: Vec<(Characteristic, gdt::Layout)>,
}

impl TextSection {
    /// The section of dimension `dimension` as it is saved. None when there is no such dimension.
    pub(super) fn of(app: &SolveApp, dimension: u64) -> Option<TextSection> {
        let read = read(app, dimension)?;
        Some(TextSection {
            dimension,
            revision: app.session.revision,
            draft: read.saved.clone(),
            read,
            refused: None,
            bring: false,
            symbols: Characteristic::ALL.iter().filter_map(|&c| Some((c, gdt::symbol(c, gdt::Style::default()).ok()?))).collect(),
        })
    }

    /// Takes a change made elsewhere (an undo, a drag on the sheet): what the draft left as it was
    /// follows it, what was typed stays.
    pub(super) fn follow(&mut self, app: &SolveApp) {
        if self.revision == app.session.revision {
            return;
        }
        if let Some(now) = read(app, self.dimension) {
            follow(&mut self.draft, &self.read.saved, &now.saved);
            self.read = now;
            self.revision = app.session.revision;
        }
    }

    /// The section's part of the panel's one edit: only what was changed.
    pub(super) fn changes(&self) -> Map<String, Value> {
        changes(&self.read.saved, &self.draft)
    }

    /// The measured number typed as the text in `set` is that number again, measured ([`typed_text`]).
    pub(super) fn measure_again(&self, app: &mut SolveApp, set: &mut Map<String, Value>) {
        if let Some(text) = set.get_mut("override_text")
            && let Ok(read) = app.run("drawing.dimension.inspect", json!({"dimension": ids::encode(self.dimension)}))
            && typed_text(text.as_str().unwrap_or_default(), read["measured_text"].as_str()).is_none()
        {
            *text = Value::Null;
        }
    }

    /// The edit `set` was refused with `error`. When its text is the reason, the section says so beside
    /// the text too, which stays as it was typed.
    pub(super) fn refuse(&mut self, app: &SolveApp, set: &Map<String, Value>, error: &str) {
        let why = reason(error);
        if let Some(text) = set.get("override_text")
            && refusal(app, self.dimension, text).is_some_and(|alone| reason(&alone) == why)
        {
            self.refused = Some((self.draft.text(), why));
            self.bring = true;
        }
    }

    /// The section's rows. `take_keyboard`: the line with the number takes the keyboard, where the
    /// dimension has a text of its own.
    pub(super) fn rows(&mut self, ui: &mut egui::Ui, take_keyboard: bool) {
        ui_kit::section_heading(ui, tr!("ui.drawing_panel.text"));
        if self.read.own_text {
            self.text_fields(ui, take_keyboard);
        } else {
            // A chain's or a set's members each show their own number: what follows is what they share.
            ui_kit::text(ui, tr!("ui.drawing_dimension_panel.members"), ui_kit::Text::Note("drawing_dimension_members"));
        }
        let TextSection { read, draft, .. } = self;
        // The control's own width, or what a narrow panel leaves it.
        let width = |ui: &egui::Ui| (Tokens::get().form_card_width * 0.5).min(ui.available_width());
        ui_kit::row(ui, tr!("ui.drawing_dimension_panel.text_height"), |ui| {
            let heights = ui_kit::ValueCombo::new("drawing:dimension:text_height", &TEXT_HEIGHTS)
                .range(solidcraft_engine::doc::drawing::TEXT_HEIGHT_MM)
                .speed(0.1)
                .suffix(" mm")
                .decimals(1)
                .width(width(ui));
            draft.text_height.show(ui, heights, read.drawings_height);
        });
        if read.text_gap {
            ui_kit::row(ui, tr!("ui.drawing_dimension_panel.gap"), |ui| {
                let gaps = ui_kit::ValueCombo::new("drawing:dimension:gap", &GAPS)
                    .range(solidcraft_engine::doc::drawing::TEXT_GAP_MM)
                    .speed(0.05)
                    .suffix(" mm")
                    .decimals(1)
                    .width(width(ui))
                    .hover(tr!("ui.drawing_dimension_panel.gap_hint"));
                draft.gap.show(ui, gaps, GAP_MM);
            });
        }
        position_rows(ui, draft, read);
        // Grey where it changes nothing. A tolerance is written in decimals beside a fraction too.
        let on = !read.fraction || read.tolerance_decimals.is_some();
        let decimals = ui.add_enabled_ui(on, |ui| {
            ui_kit::row(ui, tr!("ui.drawing_panel.decimals"), |ui| {
                ui_kit::ValueCombo::new("drawing:dimension:decimals", &DECIMALS)
                    .range(0.0..=f64::from(MAX_DECIMALS))
                    .speed(0.05)
                    .decimals(0)
                    .width(width(ui))
                    .show(ui, &mut draft.decimals)
            })
        });
        if !on {
            decimals.inner.backing_on_disabled_hover_text(tr!("ui.drawing_callout.fractions"));
        }
        if let Some(decimals) = read.tolerance_decimals {
            ui_kit::row(ui, tr!("ui.drawing_dimension_panel.tolerance_decimals"), |ui| {
                ui_kit::text(ui, &decimals.to_string(), ui_kit::Text::Inline);
            });
        }
    }

    /// Whether its text is one a dimension can save: not too long.
    pub(super) fn fits(&self) -> bool {
        self.draft.too_long().is_none()
    }

    /// The three parts of the dimension's own text, why it was refused, and the symbols put in at the
    /// caret of the line with the number.
    fn text_fields(&mut self, ui: &mut egui::Ui, take_keyboard: bool) {
        let TextSection { dimension, draft, refused, bring, symbols, .. } = self;
        let (says, fitted) = (std::mem::take(bring), draft.too_long().is_none());
        let id = egui::Id::unique(("sc_drawing_dimension_text", *dimension));
        // Each field, under its label, with a handle for tests and scenarios: `drawing:dimension:text:<salt>`.
        let field = |ui: &mut egui::Ui, key: &str, salt: &str, text: &mut ui_kit::TokenText, rows: usize| {
            let label = tr(key);
            ui_kit::text(ui, label, ui_kit::Text::Inline);
            let response = ui_kit::token_text_area(ui, label, id.with(salt), text, rows, TYPED_BYTES);
            crate::scenario::publish_target(&format!("drawing:dimension:text:{salt}"), response.rect);
            response
        };
        field(ui, "ui.drawing_dimension_panel.notes_above", "above", &mut draft.above, 2);
        let value = field(ui, "ui.drawing_dimension_panel.value", "line", &mut draft.line, 1);
        if take_keyboard {
            value.request_focus();
            value.scroll_to_me(None);
        }
        let say = |ui: &mut egui::Ui, why: &str, report: &'static str| {
            let said = ui_kit::text(ui, why, ui_kit::Text::Error(report));
            if says && why.is_empty() {
                said.scroll_to_me(None);
            }
        };
        if let Some((_, why)) = refused.as_ref().filter(|(text, _)| *text == draft.text()) {
            say(ui, why, "drawing_dimension_text_refused");
        }
        if let Some(why) = draft.too_long() {
            say(ui, &why, "drawing_dimension_text_too_long");
        }
        let line = value.id;
        ui.horizontal_wrapped(|ui| {
            ui_kit::text(ui, tr!("ui.drawing_dimension_panel.symbols"), ui_kit::Text::Inline);
            // The symbols every drawing text's palette offers ([`text_symbols::SYMBOLS`]); the GD&T ones follow.
            for &(glyph, name) in super::text_symbols::SYMBOLS {
                if ui_kit::button(ui, glyph, ui_kit::Button::Small).on_hover_text(tr(name)).clicked() {
                    insert(ui.ctx(), line, &mut draft.line, glyph);
                }
            }
            if ui_kit::button(ui, tr!("ui.drawing_dimension_panel.value"), ui_kit::Button::Small).clicked() {
                insert(ui.ctx(), line, &mut draft.line, VALUE_TOKEN);
            }
            let quantity = ui_kit::button(ui, tr!("ui.drawing_dimension_panel.quantity"), ui_kit::Button::Small);
            if quantity.on_hover_text(tr!("ui.drawing_dimension_panel.quantity_hint")).clicked() {
                insert(ui.ctx(), line, &mut draft.line, QUANTITY_TOKEN);
            }
        });
        // The GD&T symbols (#32090), each drawn as its feature control frame draws it: a click puts in its
        // frame's name (`{position}`), which the sheet draws with the frame's own strokes.
        ui.horizontal_wrapped(|ui| {
            // The name stands level with the buttons, which are higher.
            ui.set_row_height(Tokens::get().control_height);
            ui_kit::text(ui, tr!("ui.drawing_dimension_panel.geometric_characteristics"), ui_kit::Text::Inline);
            for (symbol, laid) in symbols.iter() {
                let icon = |painter: &egui::Painter, rect: egui::Rect, ink: egui::Color32| super::gdt::paint_layout(painter, rect, laid, ink);
                let button = ui_kit::painted_button(ui, super::gdt::name(*symbol), &icon, ui_kit::Button::Small);
                crate::scenario::publish_target(&format!("drawing:dimension:gdt:{}", symbol_name(*symbol)), button.rect);
                if button.clicked() {
                    insert(ui.ctx(), line, &mut draft.line, &format!("{{{}}}", symbol_name(*symbol)));
                }
            }
        });
        field(ui, "ui.drawing_dimension_panel.notes_below", "below", &mut draft.below, 2);
        // Typed in any of the three, or put in by a button.
        if fitted && draft.too_long().is_some() {
            *bring = true;
            ui.ctx().request_repaint();
        }
    }
}

/// Why an edit of dimension `dimension`'s text alone, to `text`, is refused; none when it isn't. It
/// runs on a copy of the session, so it changes nothing.
fn refusal(app: &SolveApp, dimension: u64, text: &Value) -> Option<String> {
    let request = json!({"dimension": ids::encode(dimension), "set": {"override_text": text}});
    let request = serde_json::from_value::<solidcraft_engine::schema::drawing_dimension::EditParams>(request).ok()?;
    solidcraft_engine::cmd::drawing_dimension_edit_preview(&app.session, &request).err().map(|error| error.to_string())
}

/// Where the text sits (#27222): along its line or arc, and above or in its line, each where the
/// dimension takes it.
fn position_rows(ui: &mut egui::Ui, draft: &mut Draft, read: &Read) {
    if read.text_along {
        let mut labels = vec![
            tr!("ui.drawing_dimension_panel.text_centred"),
            tr!("ui.drawing_dimension_panel.text_near_left"),
            tr!("ui.drawing_dimension_panel.text_near_right"),
            tr!("ui.drawing_dimension_panel.text_beyond_left"),
            tr!("ui.drawing_dimension_panel.text_beyond_right"),
        ];
        let mut index = ALONG.iter().position(|along| *along == draft.along).unwrap_or_else(|| {
            labels.push(tr!("ui.drawing_dimension_panel.text_dragged"));
            ALONG.len()
        });
        let was = index;
        ui_kit::choice_row(ui, tr!("ui.drawing_dimension_panel.text_position"), "drawing:dimension:text_position", &mut index, &labels);
        if index != was
            && let Some(along) = ALONG.get(index)
        {
            draft.along = *along;
        }
    }
    if read.text_line {
        let labels = [
            tr!("ui.drawing_dimension_panel.text_line_standard"),
            tr!("ui.drawing_dimension_panel.text_line_above"),
            tr!("ui.drawing_dimension_panel.text_line_in"),
        ];
        let mut index = LINE.iter().position(|line| *line == draft.text_line).unwrap_or(0);
        let was = index;
        ui_kit::choice_row(ui, tr!("ui.drawing_dimension_panel.text_line"), "drawing:dimension:text_line", &mut index, &labels);
        if index != was
            && let Some(line) = LINE.get(index)
        {
            draft.text_line = *line;
        }
    }
}

/// Put `what` in `text` at the caret of its field `id`, over what is selected there, or at its end
/// when the field has never had a caret; the caret then follows it and the field takes the keyboard.
fn insert(ctx: &egui::Context, id: egui::Id, text: &mut ui_kit::TokenText, what: &str) {
    use egui::TextBuffer as _;
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let end = egui::text::CCursor { index: egui::text::CharIndex(text.text().chars().count()), prefer_next_row: false };
    let selected = state.cursor.char_range().map_or([end, end], |range| range.sorted_cursors());
    let mut at = text.delete_selected_ccursor_range(selected);
    text.insert_text_at(&mut at, what, usize::MAX);
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(at)));
    state.store(ctx, id);
    ctx.memory_mut(|memory| memory.request_focus(id));
}

/// `draft` after the dimension changed elsewhere from `was` to `now`: each field the draft left as
/// it was takes the dimension's new value, and each it changed keeps what was typed.
fn follow(draft: &mut Draft, was: &Draft, now: &Draft) {
    fn take<T: PartialEq + Clone>(field: &mut T, was: &T, now: &T) {
        if *field == *was {
            *field = now.clone();
        }
    }
    take(&mut draft.above, &was.above, &now.above);
    take(&mut draft.line, &was.line, &now.line);
    take(&mut draft.below, &was.below, &now.below);
    take(&mut draft.text_height, &was.text_height, &now.text_height);
    take(&mut draft.gap, &was.gap, &now.gap);
    take(&mut draft.decimals, &was.decimals, &now.decimals);
    take(&mut draft.along, &was.along, &now.along);
    take(&mut draft.text_line, &was.text_line, &now.text_line);
}

/// Why the edit is refused, in the user's words: the quantity's own reason where the text asks for a
/// count on a dimension of no Hole feature's hole. It stands right under the text, so it doesn't name it.
fn reason(error: &str) -> String {
    if error.contains("the quantity counts a Hole feature's holes") {
        return tr!("ui.drawing_dimension_panel.quantity_off_hole").to_owned();
    }
    super::plain_refusal(EDIT, &error.replacen("the text shown instead of its number: ", "", 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use solidcraft_engine::doc::drawing::dimension::TEXT_TOKENS;

    fn draft(text: &str) -> Draft {
        Draft::of(text, Size::of(None, 3.5), 2)
    }

    /// The section's part of the edit from `saved` to `draft`.
    fn set(saved: &Draft, draft: &Draft) -> Value {
        Value::Object(changes(saved, draft))
    }

    /// The text splits round the first line that shows the number, and joins back as it was; a text
    /// with no number is all one part.
    #[test]
    fn a_text_splits_round_its_numbers_line_and_joins_back() {
        let d = draft("2 HOLES\n2× {value} THRU\nEQS\nBOTH SIDES");
        assert_eq!((d.above.text(), d.line.text(), d.below.text()), ("2 HOLES", "2× {value} THRU", "EQS\nBOTH SIDES"));
        assert_eq!(d.text(), "2 HOLES\n2× {value} THRU\nEQS\nBOTH SIDES");
        let d = draft("SEE NOTE 3\nTYP");
        assert_eq!((d.above.text(), d.line.text(), d.below.text()), ("", "SEE NOTE 3\nTYP", ""));
        let d = draft(VALUE_TOKEN);
        assert_eq!(d.line.text(), VALUE_TOKEN);
        // A `{{value}}` is a brace pair's words, not the number: the line with the number is the next.
        let d = draft("{{value}}\n{value}");
        assert_eq!((d.above.text(), d.line.text()), ("{{value}}", "{value}"));
    }

    /// The edit holds only what changed, none when nothing did; the number alone again is no text of
    /// its own; decimals round to a whole number within what a dimension shows.
    #[test]
    fn the_command_holds_only_what_changed() {
        let saved = draft("{value}");
        assert_eq!(set(&saved, &saved), json!({}));
        let mut d = saved.clone();
        d.above = ui_kit::TokenText::new("2 HOLES", TEXT_TOKENS, MAX_TEXT_BYTES);
        assert_eq!(set(&saved, &d), json!({"override_text": "2 HOLES\n{value}"}));
        let back = set(&d, &saved);
        assert_eq!(back, json!({"override_text": null}));
        assert_eq!(set(&d, &draft(" ")), json!({"override_text": null}), "spaces alone are no text");
        let mut d = saved.clone();
        (d.decimals, d.text_height) = (3.4, Size::of(Some(5.0), 3.5));
        assert_eq!(set(&saved, &d), json!({"decimals": 3, "text_height": 5.0}));
        for (typed, whole) in [(-1.0, 0), (9.0, MAX_DECIMALS), (f64::NAN, 0), (2.5, 3)] {
            assert_eq!(whole_decimals(typed), whole, "{typed}");
        }
        assert_eq!(set(&d, &saved), json!({"decimals": 2, "text_height": null}), "back to the drawing's");
        // The drawing's number typed is the dimension's own all the same: it stays when the drawing's changes.
        d.text_height = Size::of(Some(3.5), 3.5);
        assert_eq!(set(&saved, &d), json!({"decimals": 3, "text_height": 3.5}));
        d.text_height = Size::of(Some(f64::NAN), 3.5);
        assert_eq!(set(&saved, &d), json!({"decimals": 3}));
    }

    /// A changed place along the line goes in the edit as `text_along`, the middle as `null`, and a
    /// dragged text's way back to the middle as `text: centred`; a changed line goes as `text_line`,
    /// the standard's as `null`. Each alone, and a place changed elsewhere reaches a draft that left
    /// it (#27222).
    #[test]
    fn the_command_holds_a_changed_text_position() {
        let saved = draft("{value}");
        let at = |along, line| saved.clone().with_position(along, line);
        let near = Along::End(TextAlong::NearRight);
        assert_eq!(set(&saved, &at(near, None)), json!({"text_along": "near_right"}));
        assert_eq!(set(&at(near, None), &saved), json!({"text_along": null}));
        let dragged = at(Along::Dragged, None);
        assert_eq!(set(&dragged, &saved), json!({"text": "centred"}));
        assert_eq!(set(&dragged, &at(near, None)), json!({"text_along": "near_right"}));
        assert_eq!(set(&saved, &at(Along::Middle, Some(TextLine::InLine))), json!({"text_line": "in_line"}));
        assert_eq!(set(&at(Along::Middle, Some(TextLine::Above)), &saved), json!({"text_line": null}));
        assert_eq!(set(&at(near, Some(TextLine::Above)), &at(near, Some(TextLine::Above))), json!({}));
        let mut d = saved.clone();
        follow(&mut d, &saved, &at(Along::Dragged, Some(TextLine::Above)));
        assert_eq!(d, at(Along::Dragged, Some(TextLine::Above)), "a drag on the sheet reaches the panel");
    }

    /// A changed gap between the text and its line goes in the edit as `text_gap_mm`, alone; a gap
    /// that isn't a number never does; a gap changed elsewhere reaches a draft that left it (#32090).
    #[test]
    fn the_command_holds_a_changed_gap() {
        let saved = draft("{value}");
        let gap = |mm: f64| saved.clone().with_gap(Size::of(Some(mm), GAP_MM));
        assert_eq!(set(&saved, &gap(2.5)), json!({"text_gap_mm": 2.5}));
        assert_eq!(set(&gap(2.5), &saved), json!({"text_gap_mm": null}), "back to the usual one");
        assert_eq!(set(&saved, &gap(f64::NAN)), json!({}));
        let mut d = saved.clone();
        follow(&mut d, &saved, &gap(4.0));
        assert_eq!(d, gap(4.0));
    }

    /// A change made elsewhere reaches each field the draft left as it was, and no other.
    #[test]
    fn a_change_elsewhere_reaches_only_the_untouched_fields() {
        let was = draft("{value}");
        let mut d = was.clone();
        d.decimals = 4.0;
        let height = Size::of(Some(5.0), 3.5);
        let now = Draft::of("{value} TYP", height, 1);
        follow(&mut d, &was, &now);
        assert_eq!((d.line.text(), d.text_height, d.decimals), ("{value} TYP", height, 4.0));
    }

    /// A field of its sheet the text names is a token in the section's fields as `{value}` is
    /// (#32090), so it shows as a chip and goes whole. A name its sheet has no field for stays
    /// words, which the edit then refuses, naming it; doubled braces stay words.
    #[test]
    fn a_field_the_text_names_is_a_token_like_the_number() {
        let d = draft("DWG {drawing.number}\n{value} ({sheet.name}) {{sheet.name}}");
        assert_eq!(d.above.spans(), [std::ops::Range { start: 4, end: 20 }]);
        assert_eq!(d.line.spans(), [0..7, 9..21]);
        assert_eq!(draft("{value} {sheet.nmber}").line.spans(), [std::ops::Range { start: 0, end: 7 }], "no such field: words");
        let mut line = d.line.clone();
        egui::TextBuffer::delete_char_range(&mut line, egui::text::CharIndex(12)..egui::text::CharIndex(13));
        assert_eq!(line.text(), "{value} () {{sheet.name}}", "a deletion inside the field takes it whole");
    }

    /// The section's one token rule takes a field of its sheet, `{qty}` and a GD&T symbol in one
    /// text (#32090): each is a token, as `{value}` is, and the text joins back as it was. A deletion
    /// inside the symbol takes it whole.
    #[test]
    fn a_field_the_count_and_a_gdt_symbol_are_tokens_in_one_text() {
        let text = "SHEET {sheet.number} {qty}X {position} {value}";
        let spans = [6..20, 21..26, 28..38, 39..46];
        assert_eq!(ui_kit::TokenText::ruled(text, dim::is_text_token, MAX_TEXT_BYTES).spans(), spans);
        let d = draft(text);
        assert_eq!((d.above.text(), d.line.spans(), d.below.text()), ("", spans.to_vec(), ""));
        assert_eq!(d.text(), text);
        let mut line = d.line.clone();
        egui::TextBuffer::delete_char_range(&mut line, egui::text::CharIndex(30)..egui::text::CharIndex(31));
        assert_eq!(line.text(), "SHEET {sheet.number} {qty}X  {value}", "a deletion inside the symbol takes it whole");
    }
}
