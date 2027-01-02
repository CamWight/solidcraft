//! A note's styled text in the note editor (#27221): the text box that shows its styles, and the
//! format bar over it.
//!
//! - **The box** shows the note's text through [`crate::rich_editor`]: each field as one piece named
//!   by its key in brackets, each run in its style (bold, italic, underline, strikethrough, raised or
//!   lowered, its colour, its size relative to the drawing's text).
//! - **The bar** acts on what is selected in the box. With nothing selected, a style chosen is what
//!   the next letters typed take. A button is on only when all of the selection has its style; a size
//!   or colour all of it shares is shown, and a mixed one shows as mixed.
//! - **Paragraph settings** (list, indent, line spacing) go to every paragraph the selection touches.
//! - **Alignment** is the note's own when the selection touches every paragraph, else those paragraphs'.
//! - **Height** is the whole text's with nothing selected, else the selection's.
//! - **Symbols** from the drawing symbol list ([`super::text_symbols::SYMBOLS`]) go in at the caret.
//! - **Fields** (the component's, the drawing's and the sheet's) go in at the caret whole, and
//!   stay live.
//!
//! - **A callout's pieces** are fields too ([`super::callout_text`]): the box shows the words each one reads now
//!   ([`Styled::show`]), in green, because they follow the model.
//! - **The leader's line**: the text of a note with a leader stands above and below the line the leader goes on as, or
//!   beside its end ([`leader_row`]). On the line, the box draws the leader and the line as the sheet does.
//! - **Undo and redo** in the editor take back what was done in it, a style as much as a word, before
//!   they reach the drawing: the text box alone would give back a deleted field as plain letters.
//!
//! The actions are plain functions on [`Styled`], so each is tested without a window.

use std::ops::Range;

use solidcraft_engine::doc::drawing::note::{LeaderText, above_the_line};
use solidcraft_engine::geom::cell::{HAlign, Part, Source};
use solidcraft_engine::sketch::{Baseline, List, MAX_INDENT, Paragraph, Rgb, Rich, RunStyle, TextAlign};
use solidcraft_theme::Tokens;

use super::placement::{format_angle_deg, parse_angle_deg};
use crate::rich_editor;
use crate::ui_kit::{self, Action, BackingTooltipExt as _, FormatButton, FormatMark, Item};

/// Text heights offered, in sheet millimetres.
pub(super) const SIZES_MM: [f64; 8] = [1.8, 2.5, 3.5, 5.0, 7.0, 10.0, 14.0, 20.0];
/// Line spacings offered, as multiples of the line height.
pub(super) const SPACINGS: [f64; 7] = [1.0, 1.15, 1.25, 1.5, 2.0, 2.5, 3.0];
/// The heights and spacings a typed value is kept within.
const SIZE_RANGE_MM: std::ops::RangeInclusive<f64> = 0.5..=100.0;
const SPACING_RANGE: std::ops::RangeInclusive<f64> = 0.5..=5.0;
/// The text height of a drawing, which a note with none of its own has.
pub(super) const BOX_TEXT_MM: f64 = 3.5;

/// A note's text as the editor holds it: the rich text, the box's text for it, the style chosen for
/// the next letters (if any), the box's selection in characters, and the note's own alignment and height.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Styled {
    pub rich: Rich<Part>,
    pub text: String,
    pub typing: Option<RunStyle>,
    pub selection: Range<usize>,
    /// Which end of the text sits at the note's place, and how its lines stand. None for a note saved
    /// before alignments, which stays as it is until one is chosen.
    pub align: Option<HAlign>,
    /// The note's own text height, which letters with none of their own have. None: the drawing's.
    pub cap_mm: Option<f64>,
    /// Where the text stands against its leader; none for a note with no leader.
    pub leader_text: Option<LeaderText>,
    /// The words the box shows a field by, where that isn't its key ([`field_name`]).
    words: Vec<(Part, String)>,
    /// The selection was set here since the box was drawn: the box takes it, not the other way round.
    moved: bool,
    /// The window opened to be typed in, or something went in from its last row, which is drawn after the box: the box
    /// takes the keyboard as it is next drawn, once.
    goes_on: bool,
    history: History,
}

/// How the box names a field: its key in brackets.
pub(super) fn field_name(part: &Part) -> String {
    match part {
        Part::Field { key, .. } => format!("({key})"),
        Part::Text(text) => text.clone(),
    }
}

/// How the box names a field of a text that shows its fields by `words`.
fn named(words: &[(Part, String)]) -> impl Fn(&Part) -> String + '_ {
    move |part| words.iter().find(|(of, _)| of == part).map_or_else(|| field_name(part), |(_, said)| said.clone())
}

/// A style the bar turns on and off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Toggle {
    Bold,
    Italic,
    Underline,
    Strike,
    Super,
    Sub,
}

impl Toggle {
    fn is_on(self, style: &RunStyle) -> bool {
        match self {
            Toggle::Bold => style.bold,
            Toggle::Italic => style.italic,
            Toggle::Underline => style.underline,
            Toggle::Strike => style.strike,
            Toggle::Super => style.baseline == Baseline::Super,
            Toggle::Sub => style.baseline == Baseline::Sub,
        }
    }

    fn set(self, style: &mut RunStyle, on: bool) {
        match self {
            Toggle::Bold => style.bold = on,
            Toggle::Italic => style.italic = on,
            Toggle::Underline => style.underline = on,
            Toggle::Strike => style.strike = on,
            Toggle::Super | Toggle::Sub => {
                let wanted = if self == Toggle::Super { Baseline::Super } else { Baseline::Sub };
                style.baseline = if on { wanted } else { Baseline::Normal };
            }
        }
    }

    /// The key that turns it on and off with Ctrl while the text has the keyboard, and the two as its
    /// button's tip names them.
    fn key(self) -> Option<(egui::Key, &'static str)> {
        match self {
            Toggle::Bold => Some((egui::Key::B, "Ctrl+B")),
            Toggle::Italic => Some((egui::Key::I, "Ctrl+I")),
            Toggle::Underline => Some((egui::Key::U, "Ctrl+U")),
            Toggle::Strike | Toggle::Super | Toggle::Sub => None,
        }
    }
}

/// What was done in the editor, to undo and redo. Two texts are the same whatever led to them.
#[derive(Clone, Debug, Default)]
struct History {
    past: Vec<Kept>,
    undone: Vec<Kept>,
    /// The last thing done was a letter typed: the next one joins it in one step.
    typing: bool,
}

/// The text, the selection and the note's alignment and height at one moment.
#[derive(Clone, Debug)]
struct Kept {
    rich: Rich<Part>,
    selection: Range<usize>,
    align: Option<HAlign>,
    cap_mm: Option<f64>,
}

/// The most steps kept.
const MAX_UNDO: usize = 200;

impl PartialEq for History {
    fn eq(&self, _: &History) -> bool {
        true
    }
}

impl Default for Styled {
    /// No text yet.
    fn default() -> Styled {
        Styled::of(Rich { paragraphs: Vec::new() })
    }
}

impl Styled {
    /// `rich` shown in the box, nothing selected.
    pub fn of(rich: Rich<Part>) -> Styled {
        let text = rich_editor::shown(&rich, &field_name);
        Styled {
            rich,
            text,
            typing: None,
            selection: 0..0,
            align: None,
            cap_mm: None,
            leader_text: None,
            words: Vec::new(),
            moved: false,
            goes_on: false,
            history: History::default(),
        }
    }

    /// `rich` in place of the text, its fields shown by `words`, the caret after it and nothing to undo. The
    /// alignment, the height and where it stands on its leader stay.
    pub fn show(&mut self, rich: Rich<Part>, words: Vec<(Part, String)>) {
        *self = Styled { align: self.align, cap_mm: self.cap_mm, leader_text: self.leader_text, words, moved: true, ..Styled::of(rich) };
        self.name_fields();
        let end = self.text.chars().count();
        self.selection = end..end;
    }

    /// Its window opens to be typed in: the box takes the keyboard as it is drawn next, the caret after the text.
    pub fn ready_to_type(&mut self) {
        let end = self.text.chars().count();
        self.selection = end..end;
        self.goes_on = true;
    }

    /// Its fields shown by `words` from now on, the selection and each one an undo goes back to on the same letters.
    pub fn set_words(&mut self, words: Vec<(Part, String)>) {
        if self.words == words {
            return;
        }
        let before = std::mem::replace(&mut self.words, words);
        let carry = |rich: &Rich<Part>, chars: &mut Range<usize>| {
            let (was, is) = (rich_editor::spans(rich, &named(&before)), rich_editor::spans(rich, &named(&self.words)));
            *chars = rich_editor::carried(chars.start, &was, &is)..rich_editor::carried(chars.end, &was, &is);
        };
        carry(&self.rich, &mut self.selection);
        for kept in self.history.past.iter_mut().chain(&mut self.history.undone) {
            carry(&kept.rich, &mut kept.selection);
        }
        self.moved = true;
        self.name_fields();
    }

    /// The box's text again, for the text as it is now.
    fn name_fields(&mut self) {
        self.text = rich_editor::shown(&self.rich, &named(&self.words));
    }

    fn now(&self) -> Kept {
        Kept { rich: self.rich.clone(), selection: self.selection.clone(), align: self.align, cap_mm: self.cap_mm }
    }

    /// The text as it is, for an undo of what is done next. A letter typed on from the last one, with no
    /// space between them, is one step with it.
    fn keep(&mut self, letter: bool) {
        if letter && self.history.typing {
            return;
        }
        self.history.typing = letter;
        self.history.undone.clear();
        self.history.past.push(self.now());
        if self.history.past.len() > MAX_UNDO {
            self.history.past.remove(0);
        }
    }

    /// What tells one state of the editor from the next: how many things were done, and the style chosen
    /// for the next letters.
    pub fn steps(&self) -> (usize, Option<RunStyle>) {
        (self.history.past.len(), self.typing)
    }

    /// Takes back the last thing done, or does it again; false when there is none.
    pub fn undo(&mut self, again: bool) -> bool {
        let now = self.now();
        let history = &mut self.history;
        let (from, to) = if again { (&mut history.undone, &mut history.past) } else { (&mut history.past, &mut history.undone) };
        let Some(kept) = from.pop() else { return false };
        to.push(now);
        (self.rich, self.selection, self.align, self.cap_mm) = (kept.rich, kept.selection, kept.align, kept.cap_mm);
        history.typing = false;
        self.name_fields();
        self.typing = None;
        true
    }

    /// The styles of what is selected; nothing selected, or no letter in it (a line's end alone): the style
    /// the next letter takes.
    fn styles(&self) -> Vec<RunStyle> {
        if self.selection.is_empty()
            && let Some(typing) = self.typing
        {
            return vec![typing];
        }
        let name = named(&self.words);
        let styles = rich_editor::styles_in(&self.rich, &name, self.selection.clone());
        if styles.is_empty() { rich_editor::styles_in(&self.rich, &name, self.selection.start..self.selection.start) } else { styles }
    }

    /// Whether all of the selection has `toggle`'s style.
    pub fn is_on(&self, toggle: Toggle) -> bool {
        let styles = self.styles();
        !styles.is_empty() && styles.iter().all(|style| toggle.is_on(style))
    }

    /// The one value `read` gives for all of the selection: None when they differ (mixed).
    fn common<T: PartialEq>(&self, read: impl Fn(&RunStyle) -> T) -> Option<T> {
        let mut values = self.styles().into_iter().map(|style| read(&style));
        let first = values.next()?;
        values.all(|value| value == first).then_some(first)
    }

    /// The text height all of the selection shares, or with nothing selected all of the text: Some(None) for the
    /// drawing's own, None mixed.
    pub fn size(&self) -> Option<Option<f64>> {
        let height = |style: &RunStyle| style.size_mm.or(self.cap_mm);
        if !self.selection.is_empty() {
            return self.common(height);
        }
        let mut all = self.rich.paragraphs.iter().flat_map(|p| &p.runs).map(|run| height(&run.style));
        let first = all.next().unwrap_or(self.cap_mm);
        all.all(|one| one == first).then_some(first)
    }

    /// The colour all of the selection shares: Some(None) for the text's own, None mixed.
    pub fn colour(&self) -> Option<Option<Rgb>> {
        self.common(|style| style.colour)
    }

    /// `change` made to the style of the selection, or with nothing selected to the next letters'.
    fn restyle(&mut self, change: impl Fn(&mut RunStyle)) {
        if self.selection.is_empty() {
            let mut next = self.styles().first().copied().unwrap_or_default();
            change(&mut next);
            self.typing = Some(next);
        } else {
            self.keep(false);
            self.rich = rich_editor::restyle(&self.rich, &named(&self.words), self.selection.clone(), change);
            self.name_fields();
        }
    }

    /// `toggle` turned on for all of the selection, or off when all of it has it already.
    pub fn toggle(&mut self, toggle: Toggle) {
        let on = !self.is_on(toggle);
        self.restyle(|style| toggle.set(style, on));
    }

    /// The selection's text height set (None: the note's own). With nothing selected the note's own (None: the
    /// drawing's), and no letter has another any more.
    pub fn set_size(&mut self, size_mm: Option<f64>) {
        if !self.selection.is_empty() {
            self.restyle(|style| style.size_mm = size_mm);
            return;
        }
        if self.size() == Some(size_mm) {
            return;
        }
        self.keep(false);
        self.cap_mm = size_mm;
        let all = 0..self.text.chars().count();
        self.rich = rich_editor::restyle(&self.rich, &named(&self.words), all, |style| style.size_mm = None);
        if let Some(typing) = &mut self.typing {
            typing.size_mm = None;
        }
    }

    /// The selection's colour set (None: the text's own).
    pub fn set_colour(&mut self, colour: Option<Rgb>) {
        self.restyle(|style| style.colour = colour);
    }

    /// The text as it is saved: a row opened under its leader's line and left empty isn't there.
    pub fn said(&self) -> Rich<Part> {
        let mut rich = self.rich.clone();
        let blank = |run: &solidcraft_engine::sketch::Run<Part>| matches!(&run.content, Part::Text(text) if text.trim().is_empty());
        let only_row = self.leader_text == Some(LeaderText::OnLine) && rich.paragraphs.len() == above_the_line(&rich) + 1;
        if only_row && rich.paragraphs.last().is_some_and(|row| row.runs.iter().all(blank)) {
            rich.paragraphs.pop();
        }
        rich
    }

    /// The first row under the leader's line, the caret in it. It is no more of the list above the line.
    pub fn go_under(&mut self) {
        let end = self.text.chars().count();
        self.selection = end..end;
        self.insert("\n");
        if self.paragraph(|p| p.list) != Some(List::None) {
            self.set_list(List::None);
        }
    }

    /// The paragraphs the selection touches.
    fn paragraphs(&self) -> Vec<&Paragraph<Part>> {
        let range = rich_editor::paragraphs_in(&self.rich, &named(&self.words), self.selection.clone());
        self.rich.paragraphs.iter().skip(range.start).take(range.len()).collect()
    }

    /// The one value `read` gives for every paragraph the selection touches, if they agree.
    pub fn paragraph<T: PartialEq>(&self, read: impl Fn(&Paragraph<Part>) -> T) -> Option<T> {
        let mut values = self.paragraphs().into_iter().map(read);
        let first = values.next()?;
        values.all(|value| value == first).then_some(first)
    }

    fn set_paragraphs(&mut self, change: impl Fn(&mut Paragraph<Part>)) {
        self.keep(false);
        // A list chosen before the first letter: the letters go in it.
        if self.rich.paragraphs.is_empty() {
            self.rich.paragraphs.push(Paragraph { runs: Vec::new(), align: None, list: List::None, indent: 0, line_spacing: 1.0 });
        }
        self.rich = rich_editor::set_paragraphs(&self.rich, &named(&self.words), self.selection.clone(), change);
    }

    /// Each paragraph the selection touches made a list of `list` (or none).
    pub fn set_list(&mut self, list: List) {
        self.set_paragraphs(|p| p.list = list);
    }

    /// Each paragraph the selection touches indented by `steps` (back when negative), within
    /// 0..=[`MAX_INDENT`].
    pub fn indent(&mut self, steps: i16) {
        self.set_paragraphs(|p| p.indent = (i16::from(p.indent) + steps).clamp(0, i16::from(MAX_INDENT)) as u8);
    }

    /// How all of the paragraphs the selection touches stand: their own alignment, else the note's. None
    /// when they differ, and for a note saved before alignments.
    pub fn alignment(&self) -> Option<TextAlign> {
        let own = self.align.map(of_lines);
        if self.rich.paragraphs.is_empty() { own } else { self.paragraph(|p| p.align.or(own)).flatten() }
    }

    /// What the selection touches aligned so. Every paragraph: the note itself, and none of them has one of its
    /// own any more. Only some: those paragraphs.
    pub fn set_align(&mut self, align: HAlign) {
        if self.alignment() == Some(of_lines(align)) {
            return;
        }
        if self.paragraphs().len() < self.rich.paragraphs.len() {
            self.set_paragraphs(|p| p.align = Some(of_lines(align)));
            return;
        }
        self.keep(false);
        self.align = Some(align);
        for p in &mut self.rich.paragraphs {
            p.align = None;
        }
    }

    /// Each paragraph the selection touches spaced so.
    pub fn set_spacing(&mut self, spacing: f64) {
        self.set_paragraphs(|p| p.line_spacing = spacing);
    }

    /// The box edited to read `now`, its caret then at `caret`: the rich text follows it.
    pub fn typed(&mut self, now: &str, caret: usize) {
        let before = caret.checked_sub(2).and_then(|at| now.chars().nth(at));
        let one_more = self.selection.is_empty() && caret == self.selection.end + 1 && now.chars().count() == self.text.chars().count() + 1;
        self.history.typing &= one_more && !before.is_some_and(char::is_whitespace);
        self.keep(one_more);
        let edited = rich_editor::typed(&self.rich, &named(&self.words), now, caret, self.typing);
        self.rich = edited.text;
        self.name_fields();
        self.selection = edited.caret..edited.caret;
        self.typing = None;
    }

    /// `symbol` put in place of the selection, the caret after it.
    pub fn insert(&mut self, symbol: &str) {
        let chars: Vec<char> = self.text.chars().collect();
        let (start, end) = (self.selection.start.min(chars.len()), self.selection.end.min(chars.len()));
        let now: String = chars[..start].iter().copied().chain(symbol.chars()).chain(chars[end..].iter().copied()).collect();
        self.typed(&now, start + symbol.chars().count());
    }

    /// `field` put in place of the selection whole, styled as the text before it, the caret after it.
    pub fn insert_field(&mut self, field: Part) {
        self.insert_with(rich_editor::insert_field, field);
    }

    /// [`Styled::insert_field`], with a space before `field` where it would run into what stands before it. Both are
    /// one step to undo.
    pub fn insert_field_apart(&mut self, field: Part) {
        self.insert_with(rich_editor::insert_field_apart, field);
    }

    fn insert_with(&mut self, insert: impl Fn(&Rich<Part>, &rich_editor::Names, Range<usize>, Part) -> rich_editor::Edited, field: Part) {
        self.keep(false);
        let edited = insert(&self.rich, &named(&self.words), self.selection.clone(), field);
        self.rich = edited.text;
        self.name_fields();
        self.selection = edited.caret..edited.caret;
        self.typing = None;
    }
}

/// How lines stand in a note aligned so.
fn of_lines(align: HAlign) -> TextAlign {
    match align {
        HAlign::Left => TextAlign::Left,
        HAlign::Centre => TextAlign::Center,
        HAlign::Right => TextAlign::Right,
    }
}

/// The fields the bar offers, by source: each source's name and its keys.
pub(super) const FIELDS: [(Source, &str, &[&str]); 3] = [
    (Source::Component, "component", &solidcraft_engine::doc::drawing::fields::COMPONENT),
    (Source::Drawing, "drawing", &solidcraft_engine::doc::drawing::fields::DRAWING),
    (Source::Sheet, "sheet", &solidcraft_engine::doc::drawing::fields::SHEET),
];

const SYMBOL_ITEM: &str = "note_symbol:";
const FIELD_ITEM: &str = "note_field:";

/// The Symbol menu: every drawing symbol, with its name.
fn symbol_items() -> Vec<Item> {
    let item = |(i, (symbol, key)): (usize, &(&str, &str))| {
        let label = format!("{symbol}  {}", solidcraft_ui_text::tr_by_id(key));
        Item::action(&format!("{SYMBOL_ITEM}{i}"), &label, "").alias(&format!("drawing:note:format:symbol:{i}"))
    };
    super::text_symbols::SYMBOLS.iter().enumerate().map(item).collect()
}

/// The symbol a Symbol menu item stands for.
fn symbol_of(item: &str) -> Option<&'static str> {
    let at = item.strip_prefix(SYMBOL_ITEM)?.parse::<usize>().ok()?;
    super::text_symbols::SYMBOLS.get(at).map(|(symbol, _)| *symbol)
}

/// The Field menu: a group for the component, the drawing and the sheet, each with its fields.
fn field_items() -> Vec<Item> {
    let label = |key: String| solidcraft_ui_text::tr_by_id(&key).to_owned();
    let group = |(_, name, keys): (Source, &str, &[&str])| {
        let field = |key: &&str| {
            Item::action(&format!("{FIELD_ITEM}{name}:{key}"), &label(format!("ui.drawing_note.format.field.{name}.{key}")), "")
                .alias(&format!("drawing:note:format:field:{name}:{key}"))
        };
        Item::submenu(&format!("{FIELD_ITEM}{name}"), &label(format!("ui.drawing_note.format.field.{name}")), "", keys.iter().map(field).collect())
            .alias(&format!("drawing:note:format:field:{name}"))
    };
    FIELDS.into_iter().map(group).collect()
}

/// The field a Field menu item stands for; a group's own row stands for none.
fn field_of(item: &str) -> Option<Part> {
    let (group, key) = item.strip_prefix(FIELD_ITEM)?.split_once(':')?;
    let (source, _, keys) = FIELDS.into_iter().find(|(_, name, _)| *name == group)?;
    keys.contains(&key).then(|| Part::Field { source, key: key.into(), format: Default::default() })
}

/// How the box draws a run: its letters sized against `cap_mm`, the note's own height, raised or lowered smaller. A
/// field stands on a ground of its own, green for a callout's piece (`field`: what it is read from).
fn format(style: &RunStyle, field: Option<Source>, size: f32, cap_mm: f64) -> egui::TextFormat {
    let t = Tokens::get();
    let (own, ground) = match field {
        Some(Source::Callout) => (t.form_success, t.form_success_fill),
        Some(_) => (t.accent, t.accent_soft),
        None => (t.form_ink, egui::Color32::TRANSPARENT),
    };
    let scale = style.size_mm.map_or(1.0, |mm| (mm / cap_mm).clamp(0.6, 2.0) as f32);
    let shifted = style.baseline != Baseline::Normal;
    let px = size * scale * if shifted { 0.7 } else { 1.0 };
    let font = if style.bold { ui_kit::type_face::bold(px) } else { egui::FontId::proportional(px) };
    let ink = style.colour.map_or(own, |Rgb([r, g, b])| egui::Color32::from_rgb(r, g, b));
    let line = |on: bool| if on { egui::Stroke::new(1.0, ink) } else { egui::Stroke::NONE };
    egui::TextFormat {
        font_id: font,
        color: ink,
        italics: style.italic,
        underline: line(style.underline),
        strikethrough: line(style.strike),
        valign: match style.baseline {
            Baseline::Super => egui::Align::TOP,
            Baseline::Sub => egui::Align::BOTTOM,
            Baseline::Normal => egui::Align::Center,
        },
        background: ground,
        ..Default::default()
    }
}

/// The box's text laid out in its styles: `spans` when `text` is the text they are for, else plain.
fn layout(text: &str, shown: &str, spans: &[rich_editor::Span], size: f32, cap_mm: f64, wrap: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap;
    if text != shown {
        job.append(text, 0.0, format(&RunStyle::default(), None, size, cap_mm));
        return job;
    }
    let bytes: Vec<usize> = text.char_indices().map(|(at, _)| at).chain([text.len()]).collect();
    let byte = |c: usize| bytes.get(c).copied().unwrap_or(text.len());
    for span in spans {
        job.append(&text[byte(span.chars.start)..byte(span.chars.end)], 0.0, format(&span.style, span.field, size, cap_mm));
    }
    job
}

/// How far the text of a note on its leader's line stands from the box's edge: the leader is there.
const LEADER_WIDTH: f32 = 22.0;
/// How far the line is from the rows above and below it, and how long it is with nothing on it yet.
const LINE_GAP: f32 = 4.0;
const LINE_LENGTH: f32 = 40.0;

/// `galley` with room for a leader before its rows, and for its line between its first `above` paragraphs and the rest;
/// where that line ends, level with the longest row, as on the sheet; and whether a row stands under it. The caret, the
/// selection and a click go by the rows, so they follow.
fn on_a_line(galley: &egui::Galley, above: usize) -> (egui::Galley, egui::Pos2, bool) {
    use egui::emath::GuiRounding as _;
    let mut galley = galley.clone();
    let mut line = egui::pos2(LEADER_WIDTH + LINE_LENGTH, LINE_GAP);
    let (mut ended, mut taken) = (0, false);
    galley.mesh_bounds = egui::Rect::NOTHING;
    for row in &mut galley.rows {
        let under = ended >= above;
        taken |= under;
        if !under {
            line.y = row.max_y() + LINE_GAP;
        }
        ended += usize::from(row.ends_with_newline);
        let by = egui::vec2(LEADER_WIDTH, if under { 2.0 * LINE_GAP } else { 0.0 });
        row.pos = (row.pos + by).round_to_pixels(galley.pixels_per_point);
        line.x = line.x.max(row.rect().right());
        galley.mesh_bounds = galley.mesh_bounds.union(row.row.visuals.mesh_bounds.translate(row.pos.to_vec2()));
    }
    // With no row under the line yet, there is room for the one its hint stands in.
    let hint = galley.rows.last().filter(|_| !taken).map_or(0.0, |row| row.row.size.y);
    galley.rect.max += egui::vec2(LEADER_WIDTH, 2.0 * LINE_GAP + hint);
    (galley, line, taken)
}

/// The leader and its line in the box, whose text starts at `from`, the line ending at `end` from there; and `hint`,
/// where the row under it will be. Where that hint is.
fn paint_line(ui: &egui::Ui, inside: egui::Rect, from: egui::Pos2, end: egui::Pos2, hint: Option<&str>) -> Option<egui::Rect> {
    let t = Tokens::get();
    let painter = ui.painter_at(inside);
    let ink = egui::Stroke::new(1.5, t.accent);
    let elbow = from + egui::vec2(LEADER_WIDTH * 0.6, end.y);
    painter.line_segment([elbow, from + end.to_vec2()], ink);
    painter.arrow(elbow, egui::vec2(-LEADER_WIDTH * 0.45, LEADER_WIDTH * 0.7), ink);
    hint.map(|hint| {
        let at = from + egui::vec2(LEADER_WIDTH, end.y + LINE_GAP);
        let font = egui::FontId::proportional(t.font_label);
        let hint = painter.layout(hint.to_owned(), font, t.form_dim, inside.right() - at.x);
        let place = egui::Rect::from_min_size(at, hint.size());
        painter.galley(at, hint, t.form_dim);
        place
    })
}

/// The row that says where the text of a note with a leader stands; nothing for one without.
pub(super) fn leader_row(ui: &mut egui::Ui, styled: &mut Styled) {
    let Some(now) = styled.leader_text else { return };
    let options = [tr!("ui.drawing_note.format.on_line"), tr!("ui.drawing_note.format.beside_line")];
    let mut chosen = usize::from(now.is_beside());
    if ui_kit::choice_row(ui, tr!("ui.drawing_panel.text"), "drawing_note_leader_text", &mut chosen, &options).changed() {
        styled.leader_text = Some(if chosen == 0 { LeaderText::OnLine } else { LeaderText::Beside });
    }
}

/// How far a note's text is turned about its place, as the Angle row of its window has it (#34834): what is typed, empty
/// for level.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Angle {
    typed: String,
    /// A click on the sheet has placed nothing because of it: the row brings the reason into sight, once.
    refused: bool,
}

impl Angle {
    /// A turn of `degrees`, as the row shows it.
    pub fn of(degrees: f64) -> Angle {
        let typed = if degrees == 0.0 { String::new() } else { format!("{}°", format_angle_deg(degrees)) };
        Angle { typed, refused: false }
    }

    /// The turn typed, read as a view's is ([`parse_angle_deg`]): 0 where nothing is, none for anything that isn't a
    /// number of degrees.
    pub fn degrees(&self) -> Option<f64> {
        if self.typed.trim().is_empty() { Some(0.0) } else { parse_angle_deg(&self.typed) }
    }

    /// Goes with a note turned by `now`, saved with `last` when its window last read it (none: it has just opened): an
    /// angle typed here since stays until OK or Cancel.
    pub fn follow(&mut self, last: Option<f64>, now: f64) {
        if last.is_none_or(|last| self.degrees() == Some(last)) {
            *self = Angle::of(now);
        }
    }

    /// Tells why a click on the sheet at `ctx` placed nothing, when that is the angle: the words under the row come into
    /// sight, however short the panel is.
    pub fn say_refused(&mut self, ctx: &egui::Context) {
        if self.degrees().is_none() {
            self.refused = true;
            ctx.request_repaint();
        }
    }

    /// The row, with why the angle can't be used under it.
    pub fn row(&mut self, ui: &mut egui::Ui) {
        ui_kit::text_row(ui, tr!("ui.drawing_panel.angle"), &mut self.typed, "0°");
        let refused = std::mem::take(&mut self.refused);
        if self.degrees().is_none() {
            let why = ui_kit::text(ui, tr!("ui.drawing_panel.angle_invalid"), ui_kit::Text::Error("drawing_note_angle_invalid"));
            if refused {
                why.scroll_to_me(None);
            }
        }
    }
}

/// Why what a window has can't be saved: its text is `blank` or `too_long` ([`too_long`]), or its `angle` is no number of
/// degrees.
pub(super) fn unready(blank: bool, too_long: Option<String>, angle: &Angle) -> Option<String> {
    if blank {
        return Some(tr!("ui.note_type_first").to_owned());
    }
    too_long.or_else(|| angle.degrees().is_none().then(|| tr!("ui.drawing_panel.angle_invalid").to_owned()))
}

/// Says that a text of `bytes` is longer than the `most` a drawing saves of it; nothing for one that fits.
pub(super) fn too_long(bytes: usize, most: usize) -> Option<String> {
    (bytes > most).then(|| tr!("ui.drawing_note.format.too_long").to_owned())
}

/// The note's text in a box that shows its styles, with every text field's right-click menu; the selection
/// is read back into `styled`.
fn text_box(ui: &mut egui::Ui, id: egui::Id, styled: &mut Styled) -> egui::Response {
    // The style keys act only while the text itself has the keyboard: elsewhere they are the app's.
    if ui.memory(|memory| memory.has_focus(id)) {
        for toggle in style_keys(ui) {
            styled.toggle(toggle);
            // The bar was drawn before this.
            ui.ctx().request_repaint();
        }
    }
    let size = Tokens::get().font_label;
    let cap_mm = styled.cap_mm.unwrap_or(BOX_TEXT_MM);
    let shown = styled.text.clone();
    let spans = rich_editor::spans(&styled.rich, &named(&styled.words));
    let above = (styled.leader_text == Some(LeaderText::OnLine)).then(|| above_the_line(&styled.rich).max(1));
    // Enter goes under the line, but in a list it starts the next item, above it.
    let hint = above.filter(|above| styled.rich.paragraphs.len() <= *above).map(|_| match styled.rich.paragraphs.first() {
        Some(first) if first.list != List::None => tr!("ui.drawing_note.format.click_below"),
        _ => tr!("ui.drawing_note.format.type_below"),
    });
    let pieces: Vec<_> = spans.iter().filter(|span| span.field.is_some()).map(|span| span.chars.clone()).collect();
    let mut line = None;
    let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| {
        let laid = |wrap: f32| ui.fonts_mut(|f| f.layout_job(layout(text.as_str(), &shown, &spans, size, cap_mm, wrap)));
        let Some(above) = above else { return laid(wrap) };
        let (galley, end, taken) = on_a_line(&laid((wrap - LEADER_WIDTH).max(1.0)), above);
        line = Some((end, taken));
        std::sync::Arc::new(galley)
    };
    // Undo and redo are the editor's own, while its text or nothing else has the keyboard.
    if ui.memory(|memory| memory.focused().is_none_or(|focused| focused == id))
        && let Some(again) = undo_keys(ui)
        && styled.undo(again)
    {
        put_caret(ui, id, styled);
    }
    if std::mem::take(&mut styled.moved) {
        put_caret(ui, id, styled);
    }
    let mut now = styled.text.clone();
    let (response, range, from) = ui_kit::styled_text_area(ui, id, &mut now, 4, &styled.selection, &pieces, &mut layouter);
    // A text read as one piece, as a lost callout's is, has its rows under the line without a paragraph for them.
    let hint = line.and_then(|(end, taken)| paint_line(ui, response.rect, from, end, hint.filter(|_| !taken || true)));
    if let Some(hint) = hint {
        crate::scenario::publish_rect("drawing:note:under_line", hint);
    }
    // A click under a line with nothing under it yet types there.
    let under = hint.filter(|_| response.clicked()).zip(response.interact_pointer_pos());
    if response.changed() {
        let caret = range.as_ref().map_or(now.chars().count(), |r| r.end);
        styled.typed(&now, caret);
        // The box shows the rich text's own text (a field taken whole), the caret where it lands.
        put_caret(ui, id, styled);
    } else if under.is_some_and(|(hint, at)| at.y >= hint.top()) {
        styled.go_under();
        put_caret(ui, id, styled);
        ui.ctx().request_repaint();
    } else if let Some(range) = range
        && range != styled.selection
    {
        styled.selection = range;
        styled.typing = None;
        styled.history.typing = false;
    }
    response
}

/// The style keys pressed now, in order, taken so that nothing else acts on them: a plain text box takes the
/// text before the caret away on Ctrl+U. Only Ctrl with the letter, no other key held; held down, it counts once.
fn style_keys(ui: &egui::Ui) -> Vec<Toggle> {
    let mut styles = Vec::new();
    ui.input_mut(|input| {
        input.events.retain(|event| {
            let egui::Event::Key { key, pressed: true, repeat, modifiers, .. } = event else { return true };
            let keyed = [Toggle::Bold, Toggle::Italic, Toggle::Underline];
            let style = keyed.into_iter().find(|toggle| toggle.key().is_some_and(|(own, _)| own == *key));
            let Some(style) = style.filter(|_| modifiers.matches_exact(egui::Modifiers::COMMAND)) else { return true };
            if !repeat {
                styles.push(style);
            }
            false
        });
    });
    styles
}

/// The undo (false) or redo (true) pressed now, taken so that nothing else acts on it.
fn undo_keys(ui: &egui::Ui) -> Option<bool> {
    let command = egui::Modifiers::COMMAND;
    ui.input_mut(|input| {
        if input.consume_key(command | egui::Modifiers::SHIFT, egui::Key::Z) || input.consume_key(command, egui::Key::Y) {
            Some(true)
        } else {
            input.consume_key(command, egui::Key::Z).then_some(false)
        }
    })
}

/// The box's selection where `styled` has it: after an edit the box didn't make, its own caret is where it was.
fn put_caret(ui: &egui::Ui, id: egui::Id, styled: &Styled) {
    let at = |at: usize| egui::text::CCursor::new(at);
    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(at(styled.selection.start), at(styled.selection.end))));
    egui::TextEdit::store_state(ui.ctx(), id, state);
}

/// After something put in the text from outside the box `id`, drawn already: the next letters go on after it, with no
/// click in the box.
pub(super) fn goes_on_typing(ui: &egui::Ui, id: egui::Id, styled: &Styled) {
    put_caret(ui, id, styled);
    ui.memory_mut(|memory| memory.request_focus(id));
    ui.ctx().request_repaint();
}

/// An editor's bar, and its text on the ground under it with what `under` adds below the text. `margin` is what the
/// panel insets its rows by: the rules and the ground go to its edges. `long` says when the text is longer than can
/// be saved ([`too_long`]): that stands right under it.
pub(super) fn body(
    ui: &mut egui::Ui,
    id: egui::Id,
    styled: &mut Styled,
    margin: f32,
    long: impl FnOnce(&Styled) -> Option<String>,
    under: impl FnOnce(&mut egui::Ui, &Styled),
) {
    let done = styled.steps();
    bar(ui, styled, margin);
    // A click on the bar goes on with the text: the next letters are typed in it. The box gives up the
    // keyboard as it is drawn in a frame with a click elsewhere, so it is asked for once it is drawn.
    let pressed = styled.steps() != done && ui.input(|input| input.pointer.any_click());
    let goes_on = std::mem::take(&mut styled.goes_on) || pressed;
    if goes_on {
        put_caret(ui, id, styled);
    }
    ui_kit::text_ground(ui, margin, |ui| {
        let field = text_box(ui, id, styled);
        if goes_on {
            field.request_focus();
        }
        crate::scenario::publish_rect("drawing:note:text", field.rect);
        if let Some(why) = long(styled) {
            let said = ui_kit::text(ui, &why, ui_kit::Text::Error("drawing_text_too_long"));
            // Typed or pasted at its end, a text taller than the panel leaves the caret, not this, at the panel's edge.
            if field.changed() && styled.selection.end >= styled.text.chars().count() {
                said.scroll_to_me(None);
            }
        }
        under(ui, styled);
    });
}

/// The width of Cancel, and of OK where there is one, at the end of an editor's last row.
fn ends_width(ui: &egui::Ui, ok: bool) -> f32 {
    let labels = [Some(tr!("ui.cancel")), ok.then(|| tr!("ui.heading_ok"))];
    labels.iter().flatten().map(|label| ui_kit::ContentWidth::button(ui, label) + ui.spacing().item_spacing.x).sum()
}

/// How many rows an editor's last row takes ([`footer`]), with an OK or without: Cancel and OK have a row of their own
/// where one row is too narrow for all of them.
pub(super) fn footer_rows(ui: &egui::Ui, ok: bool) -> usize {
    let starts: f32 = [tr!("ui.drawing_note.format.symbol"), tr!("ui.drawing_note.format.fields")]
        .map(|label| FormatButton::width(ui, FormatMark::Plain(label), true) + ui.spacing().item_spacing.x)
        .iter()
        .sum();
    // A point to spare: each place is rounded.
    let one_row = starts + ends_width(ui, ok) + 1.0 <= ui.available_width() - 2.0 * Tokens::get().space_12;
    if one_row { 1 } else { 2 }
}

/// An editor's last row, fixed under its rows: what goes in at the caret of its box, Cancel, and OK where there is
/// something to save (`ok`), grey with the reason in its tip while it can't be (`unready`). The button pressed.
pub(super) fn footer(ui: &mut egui::Ui, styled: &mut Styled, ok: bool, unready: Option<String>) -> Option<Action> {
    let (rows, ends) = (footer_rows(ui, ok), ends_width(ui, ok));
    let row = |ui: &mut egui::Ui| {
        // Two rows are as high as the ground has room for, whatever the height of their buttons.
        let high = Tokens::get().control_height;
        ui.set_row_height(high);
        inserts(ui, styled);
        if rows > 1 {
            ui.end_row();
            ui.set_row_height(high);
        }
        to_the_end(ui, ends);
        let cancel = ui_kit::button(ui, tr!("ui.cancel"), ui_kit::Button::Normal).clicked();
        let save = |ui: &mut egui::Ui| ui_kit::button(ui, tr!("ui.heading_ok"), ui_kit::Button::Primary);
        let save = ok && {
            let button = ui.add_enabled_ui(unready.is_none(), save).inner;
            let pressed = button.clicked();
            if let Some(why) = unready {
                button.backing_on_disabled_hover_text(why);
            }
            pressed
        };
        cancel.then_some(Action::Cancel).or(save.then_some(Action::Ok))
    };
    ui_kit::footer_ground(ui, rows, |ui| ui.horizontal_wrapped(row).inner)
}

/// Goes to the next row where this one has no room for what comes next, `width` wide: a button that can be grey
/// doesn't wrap by itself.
pub(super) fn make_room(ui: &mut egui::Ui, width: f32) {
    if ui.available_size_before_wrap().x < width {
        ui.end_row();
    }
}

/// Moves on along a bar's row so that what comes next, `width` wide, ends where the row ends. Where the row has no
/// room for it, it goes to the next one.
fn to_the_end(ui: &mut egui::Ui, width: f32) {
    make_room(ui, width);
    ui.add_space((ui.available_size_before_wrap().x - width).max(0.0).floor());
}

/// `button` drawn, its place told to tests and scenarios as `target`.
fn button(ui: &mut egui::Ui, button: FormatButton<'_>, target: &str) -> egui::Response {
    let response = button.show(ui);
    crate::scenario::publish_target(target, response.rect);
    response
}

/// The widths of the height and the line spacing.
const SIZE_WIDTH: f32 = 70.0;
const SPACING_WIDTH: f32 = 62.0;
/// The room a rule between two groups of buttons takes.
const RULE_WIDTH: f32 = 6.0;

/// A button of the first row that turns a style on and off: the style, how its letter shows it, the letter's text,
/// the button's name and its handle.
type Switch = (Toggle, fn(&'static str) -> FormatMark<'static>, &'static str, &'static str, &'static str);

const SWITCHES: &[Switch] = &[
    (Toggle::Bold, FormatMark::Bold, "ui.drawing_note.format.bold_mark", "ui.drawing_note.format.bold", "drawing:note:format:bold"),
    (Toggle::Italic, FormatMark::Italic, "ui.drawing_note.format.italic_mark", "ui.drawing_note.format.italic", "drawing:note:format:italic"),
    (
        Toggle::Underline,
        FormatMark::Underlined,
        "ui.drawing_note.format.underline_mark",
        "ui.drawing_note.format.underline",
        "drawing:note:format:underline",
    ),
    (Toggle::Strike, FormatMark::Struck, "ui.drawing_note.format.strike_mark", "ui.drawing_note.format.strike", "drawing:note:format:strike"),
    (Toggle::Super, FormatMark::Plain, "ui.drawing_note.format.super_mark", "ui.drawing_note.format.super", "drawing:note:format:super"),
    (Toggle::Sub, FormatMark::Plain, "ui.drawing_note.format.sub_mark", "ui.drawing_note.format.sub", "drawing:note:format:sub"),
];

fn rule(ui: &mut egui::Ui) {
    ui.add(egui::Separator::default().spacing(RULE_WIDTH));
}

/// The first row's width with nothing between its controls: the wider of the two rows.
fn letters_width(ui: &egui::Ui) -> f32 {
    let switches: f32 = SWITCHES.iter().map(|(_, mark, letter, ..)| FormatButton::width(ui, mark(solidcraft_ui_text::tr_by_id(letter)), false)).sum();
    let colour = FormatButton::width(ui, FormatMark::Colour(tr!("ui.drawing_note.format.colour_mark"), None), true);
    switches + 2.0 * RULE_WIDTH + colour + SIZE_WIDTH
}

/// The format bar, its two rows with a rule between them `margin` past them: the letters' style, colour and height;
/// then lists, indents, alignment and line spacing.
fn bar(ui: &mut egui::Ui, styled: &mut Styled, margin: f32) {
    // The names are in the app's language already: shown as they are, never looked up again.
    let _verbatim = solidcraft_ui_text::resolved_labels();
    // The buttons stand side by side, a little apart where the panel has the room: between the first row's switches,
    // its two rules, its colour and its height. Whole points, with one to spare: gaps that fill the row to its last
    // fraction make it too wide once each place is rounded, and the height goes to a row of its own.
    let sides = SWITCHES.len() as f32 + 3.0;
    let free = ui.available_width() - letters_width(ui) - 1.0;
    let gap = (free / sides).clamp(0.0, Tokens::get().space_2).floor();
    let row = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            // The height of its highest control, so the buttons before that one are level with it.
            ui.set_row_height(Tokens::get().control_height);
            add(ui);
        });
    };
    row(ui, &mut |ui| letters(ui, styled));
    ui_kit::format_rule(ui, margin);
    row(ui, &mut |ui| lines(ui, styled));
}

/// The first row: bold, italic, underline, strikethrough; raised, lowered; colour; height.
fn letters(ui: &mut egui::Ui, styled: &mut Styled) {
    for &(toggle, mark, letter, name, target) in SWITCHES {
        if toggle == Toggle::Super {
            rule(ui);
        }
        let name = solidcraft_ui_text::tr_by_id(name);
        let tip = toggle.key().map_or_else(|| name.to_owned(), |(_, chord)| format!("{name} ({})", ui_kit::chord_label(chord)));
        let shown = FormatButton::new(mark(solidcraft_ui_text::tr_by_id(letter)), name).on(styled.is_on(toggle)).tip(&tip);
        if button(ui, shown, target).clicked() {
            styled.toggle(toggle);
        }
    }
    rule(ui);
    colour(ui, styled);
    let shared = styled.size();
    let mut size = shared.flatten().unwrap_or(BOX_TEXT_MM);
    let mut own = false;
    to_the_end(ui, SIZE_WIDTH);
    let combo = ui_kit::ValueCombo::new("drawing:note:format:size", &SIZES_MM)
        .range(SIZE_RANGE_MM)
        .suffix(" mm")
        .width(SIZE_WIDTH)
        .hover(tr!("ui.drawing_note.format.size"))
        .flat()
        .own(tr!("ui.drawing_note.format.size_default"), &mut own)
        .mixed(shared.is_none().then(|| tr!("ui.drawing_note.format.mixed")))
        .show(ui, &mut size);
    if combo.changed() {
        styled.set_size((!own).then_some(size));
    }
}

/// The colour's button and its list: the text's own, or one chosen in the picker.
fn colour(ui: &mut egui::Ui, styled: &mut Styled) {
    const DEFAULT: &str = "note_colour:default";
    const CHOOSE: &str = "note_colour:choose";
    let shared = styled.colour();
    let set = shared.flatten().map(|Rgb(rgb)| rgb);
    let mark = FormatMark::Colour(tr!("ui.drawing_note.format.colour_mark"), set);
    let response = button(ui, FormatButton::new(mark, tr!("ui.drawing_note.format.colour")).arrow(), "drawing:note:format:colour");
    let items = [
        Item::action(DEFAULT, tr!("ui.drawing_note.format.colour_default"), "").alias("drawing:note:format:colour_default"),
        Item::action(CHOOSE, tr!("ui.drawing_note.format.colour_choose"), "").alias("drawing:note:format:colour_choose"),
    ];
    let picked = ui_kit::Menu::button_items(&response, &items);
    // The picker opens in the frame after the click that asks for it: that click is outside it, and would close it.
    let asked = response.id.with("choose");
    let open = ui.data_mut(|data| data.remove_temp::<bool>(asked)).is_some();
    match picked.as_ref().map(|item| item.id.as_str()) {
        Some(DEFAULT) => styled.set_colour(None),
        Some(CHOOSE) => {
            ui.data_mut(|data| data.insert_temp(asked, true));
            ui.ctx().request_repaint();
        }
        _ => {}
    }
    let mut rgb = set.unwrap_or_default();
    if ui_kit::color_popover_under(ui, &response, &mut rgb, shared.is_none(), open).changed() {
        styled.set_colour(Some(Rgb(rgb)));
    }
}

/// The second row, for the paragraphs the selection touches: lists, indents, alignment, line spacing.
fn lines(ui: &mut egui::Ui, styled: &mut Styled) {
    let list = styled.paragraph(|p| p.list);
    let numbered = matches!(list, Some(List::Number | List::Letter));
    let lists = [
        (List::Bullet, list == Some(List::Bullet), "text_bullets", "ui.drawing_note.format.list_bullet", "drawing:note:format:list:bullet"),
        (List::Number, numbered, "text_numbers", "ui.drawing_note.format.list_number", "drawing:note:format:list:number"),
    ];
    for (kind, on, icon, name, target) in lists {
        let shown = FormatButton::new(FormatMark::Icon(icon), solidcraft_ui_text::tr_by_id(name)).on(on).directional();
        if button(ui, shown, target).clicked() {
            styled.set_list(if on { List::None } else { kind });
        }
    }
    let more = button(ui, FormatButton::new(FormatMark::More, tr!("ui.drawing_note.format.list_more")), "drawing:note:format:list:more");
    const NUMBERS: &str = "note_list:number";
    const LETTERS: &str = "note_list:letter";
    let items = [
        Item::action(NUMBERS, tr!("ui.drawing_note.format.list_number"), "")
            .checked(list == Some(List::Number))
            .alias("drawing:note:format:list:style:number"),
        Item::action(LETTERS, tr!("ui.drawing_note.format.list_letter"), "")
            .checked(list == Some(List::Letter))
            .alias("drawing:note:format:list:style:letter"),
    ];
    match ui_kit::Menu::button_items(&more, &items).as_ref().map(|item| item.id.as_str()) {
        Some(NUMBERS) => styled.set_list(List::Number),
        Some(LETTERS) => styled.set_list(List::Letter),
        _ => {}
    }
    for (steps, icon, name, target) in [
        (-1, "text_indent_less", "ui.drawing_note.format.indent_less", "drawing:note:format:indent_less"),
        (1, "text_indent_more", "ui.drawing_note.format.indent_more", "drawing:note:format:indent_more"),
    ] {
        let shown = FormatButton::new(FormatMark::Icon(icon), solidcraft_ui_text::tr_by_id(name)).directional();
        if button(ui, shown, target).clicked() {
            styled.indent(steps);
        }
    }
    rule(ui);
    let aligned = styled.alignment();
    for (align, icon, name, target) in [
        (HAlign::Left, "text_align_left", "ui.drawing_note.align_left", "drawing:note:align:left"),
        (HAlign::Centre, "text_align_centre", "ui.drawing_note.align_centre", "drawing:note:align:centre"),
        (HAlign::Right, "text_align_right", "ui.drawing_note.align_right", "drawing:note:align:right"),
    ] {
        let shown = FormatButton::new(FormatMark::Icon(icon), solidcraft_ui_text::tr_by_id(name)).on(aligned == Some(of_lines(align)));
        if button(ui, shown, target).clicked() {
            styled.set_align(align);
        }
    }
    // No text yet has the spacing a new paragraph has.
    let shared = if styled.rich.paragraphs.is_empty() { Some(1.0) } else { styled.paragraph(|p| p.line_spacing) };
    let mut spacing = shared.unwrap_or(1.0);
    to_the_end(ui, SPACING_WIDTH);
    let combo = ui_kit::ValueCombo::new("drawing:note:format:spacing", &SPACINGS)
        .range(SPACING_RANGE)
        .suffix("×")
        .width(SPACING_WIDTH)
        .hover(tr!("ui.drawing_note.format.spacing"))
        .flat()
        .mixed(shared.is_none().then(|| tr!("ui.drawing_note.format.mixed")))
        .show(ui, &mut spacing);
    if combo.changed() {
        styled.set_spacing(spacing);
    }
}

/// What goes in at the caret of the box, drawn before this: a symbol or a field, each from its list. The text goes on
/// after it with no click in the box.
fn inserts(ui: &mut egui::Ui, styled: &mut Styled) {
    let _verbatim = solidcraft_ui_text::resolved_labels();
    let done = styled.steps();
    let symbol = FormatButton::new(FormatMark::Plain(tr!("ui.drawing_note.format.symbol")), tr!("ui.drawing_note.format.symbols")).arrow();
    let symbols = button(ui, symbol, "drawing:note:format:symbols");
    if let Some(symbol) = ui_kit::Menu::button_items(&symbols, &symbol_items()).and_then(|item| symbol_of(&item.id)) {
        styled.insert(symbol);
    }
    let field = FormatButton::new(FormatMark::Plain(tr!("ui.drawing_note.format.fields")), tr!("ui.drawing_note.format.fields_hint")).arrow();
    let fields = button(ui, field, "drawing:note:format:fields");
    if let Some(field) = ui_kit::Menu::button_items(&fields, &field_items()).and_then(|item| field_of(&item.id)) {
        styled.insert_field(field);
    }
    if styled.steps() != done {
        styled.goes_on = true;
        ui.ctx().request_repaint();
    }
}

/// The fields in `rich`, in their order.
pub(super) fn fields_of(rich: &Rich<Part>) -> Vec<Part> {
    let parts = rich.paragraphs.iter().flat_map(|p| p.runs.iter().map(|run| &run.content));
    parts.filter(|part| matches!(part, Part::Field { .. })).cloned().collect()
}

#[cfg(test)]
#[path = "note_format_tests.rs"]
mod tests;
