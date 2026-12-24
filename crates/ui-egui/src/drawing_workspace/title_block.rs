//! The Title Block window (#19010): a picture of the sheet's block, a cell of it picked with a click, and
//! that cell's text under it with the text tools and Design Info ([`super::format_row`]). A click anywhere
//! on the block on the sheet opens it on that cell, and so does the block's row in the Drawing Browser.
//!
//! - **The picture** is the block as the sheet draws it ([`title_block_picture`]), with each linked value
//!   shown by its name, green, in place of what it reads now.
//! - **A built-in template's words** show in the drawing's language, as they print, and stay a message that
//!   follows it until the cell is edited; its label is in that language too (#19884).
//! - **What is typed changes only that cell.** Where the cell showed a property of the whole drawing, a
//!   line under its text names the property and offers to change it for the whole drawing instead.
//! - **A cell's own content** comes back with one button: nothing is then saved for it.
//! - **A cell can show a logo** in place of its text ([`logo`]).
//! - **Its second tab, Layout**, moves, resizes, takes out and puts in the block's cells ([`layout`]).
//!
//! OK and Apply run `drawing.sheet.set` for the layout, `drawing.properties.set`, `drawing.title_block.logo`
//! and `drawing.sheet.set` for what was edited, in one undo step; Cancel, the close button and Esc change nothing. The drawing is read when the
//! window opens, after Apply and when it changes under the window (an undo): a cell not edited then shows it
//! as it now is.

use serde_json::{Map, Value, json};
use solidcraft_engine::Session;
use solidcraft_engine::doc::bom::Tree;
use solidcraft_engine::doc::drawing::cell_content::Typed;
use solidcraft_engine::doc::drawing::design_info::{InfoGroup, parse_field_token};
use solidcraft_engine::doc::drawing::fields::{ParamGroup, TITLE};
use solidcraft_engine::doc::drawing::rich_content::RichContent;
use solidcraft_engine::doc::drawing::template::cell_words;
use solidcraft_engine::doc::drawing::title_block_layout::Locks;
use solidcraft_engine::doc::drawing::{Drawing, Sheet};
use solidcraft_engine::doc::ids::encode;
use solidcraft_engine::doc::metadata::{DESCRIPTION, Owner, keys};
use solidcraft_engine::drawing_scene::{title_block_picture, with_logos};
use solidcraft_engine::geom::Aabb2;
use solidcraft_engine::geom::cell::{Content, HAlign, Part, Source, Warning, right_to_left};
use solidcraft_engine::geom::paper::Item;
use solidcraft_engine::geom::title_block::{self, CellKind};
use solidcraft_engine::sketch::{LineBreaks, Paragraph, Rgb, Rich, Run, RunStyle, TextAlign};
use solidcraft_engine::title_block_text::{self, CellText, Note, TooLong};
use solidcraft_kernel::api::record::Vec2;
use solidcraft_ui_text::Msg;

use super::note_format::{self, Styled, put_caret};
use crate::drawing_sheet_page::{Marks, OnScreen};
use crate::{SolveApp, ui_kit};

mod layout;
mod logo;
mod source;

pub(crate) use layout::KeptLocks;

/// How a linked value's name shows in the picture.
const LINKED: Rgb = Rgb([0x0b, 0x7a, 0x3b]);
/// How a cell's label shows in the picture: lighter than its value, and still easy to read on white.
const LABEL: Rgb = Rgb([0x5a, 0x5f, 0x6b]);
/// The most the picture is high, in screen points.
const PICTURE_HEIGHT: f32 = 220.0;
/// The window's width, in form cards: the text tools on one row with the longest word a language has.
const CARDS: f32 = 2.82;
/// How wide the list of a template's words is.
const BUILT_IN_WIDTH: f32 = 150.0;

/// A text cell as the window edits it.
struct Cell {
    name: String,
    /// What the block calls it: its label as the sheet prints it, in display order, else its name.
    label: String,
    /// The block's own content for it.
    own: RichContent,
    /// Its content as the window read it: `styled` differs once it is edited.
    read: RichContent,
    styled: Styled,
    /// Its mass in the unit the block saves for it, when it saves one: Design Info has the drawing's own unit.
    mass: Option<String>,
    /// Where the plain text it had when the window read it breaks: text typed since breaks by its script.
    breaks: LineBreaks,
    /// The built-in message it showed when the window read it, and one picked here since: a template's words, which
    /// follow the drawing's language.
    message: Option<String>,
    given: Option<(&'static str, RichContent)>,
    /// The logo it shows in place of its text.
    logo: logo::Logo,
    /// What it showed on the sheet when the window read it, or would without its logo.
    shown: CellText,
    /// The text height and alignment the block gives it.
    text: (f64, TextAlign),
    sources: Vec<Msg>,
    /// The drawing property that is all of its own content, when one is: its key and its label.
    property: Option<(&'static str, &'static str)>,
}

impl Cell {
    fn content(&self) -> RichContent {
        RichContent::new(self.styled.rich.clone())
    }

    fn edited(&self) -> bool {
        self.content() != self.read || self.gives().is_some_and(|id| self.message.as_deref() != Some(id))
    }

    /// The built-in message picked here, while nothing else is typed over it.
    fn gives(&self) -> Option<&'static str> {
        self.given.as_ref().filter(|(_, words)| *words == self.content()).map(|(id, _)| *id)
    }

    /// The built-in message `id`, in `words`, in its text box: one step of its undo, as an edit is.
    fn give(&mut self, id: &'static str, words: String) {
        self.styled.insert("");
        let content = RichContent::plain(&Content(vec![Part::Text(words)]));
        let given = Styled::of(content.rich().clone());
        (self.styled.rich, self.styled.text, self.styled.selection) = (given.rich, given.text, given.selection);
        self.given = Some((id, content));
    }

    /// Whether something is typed over the block's own content.
    fn overridden(&self) -> bool {
        self.content() != self.own
    }

    /// Where its plain text breaks once it is saved.
    fn line_breaks(&self) -> LineBreaks {
        match (self.overridden(), self.edited()) {
            (false, _) => LineBreaks::AtSpaces,
            (true, false) => self.breaks,
            (true, true) => LineBreaks::ByScript,
        }
    }

    /// Its text, when that is all it is: no field and no style.
    fn plain(&self) -> Option<String> {
        let content = self.content();
        let text = |part: Part| if let Part::Text(text) = part { Some(text) } else { None };
        content.is_unstyled().then(|| content.parts().0.into_iter().map(text).collect()).flatten()
    }
}

/// One value Design Info offers: its field, its group's name, its own and what it reads now.
struct Info {
    source: Source,
    key: String,
    group: String,
    name: String,
    value: String,
}

/// The block's picture, as last drawn.
struct Picture {
    marks: Marks,
    outline: Aabb2,
    cells: Vec<(String, Aabb2)>,
    /// Where its letters are, line by line: nothing of the window's own is put on them.
    letters: Vec<Aabb2>,
    /// What each cell's text says of itself once printed.
    notes: Vec<(String, Note)>,
}

/// What the picture was asked for: the cells' contents, the layout's changes, for which tab, and the language it
/// is looked at in.
type Asked = (Vec<RichContent>, u64, bool, Option<&'static str>);

/// The open window: its sheet, what it edits, and where it opened. Every app window draws the
/// drawing's cards, so like the Add Sheet card it paints only in the one it opened in.
pub(crate) struct Draft {
    document: u64,
    drawing: u64,
    sheet: u64,
    window: solidcraft_views::WindowId,
    /// The Layout tab is in front.
    arranging: bool,
    layout: layout::Layout,
    /// The layout's changes `cells` and `kept` were last sorted by.
    sorted: u64,
    /// The text cells of the block, in its order.
    cells: Vec<Cell>,
    /// The text cells taken out of it here, with what was typed in them.
    kept: Vec<Cell>,
    /// The cell whose text is under the picture.
    picked: usize,
    /// Its text box takes the keyboard on the next frame.
    focus: bool,
    info: Vec<Info>,
    /// Drawing properties to set for the whole drawing: each one's key and its value.
    whole: Vec<(&'static str, String)>,
    /// What the sheet documents.
    shows: Option<source::Shows>,
    /// The drawing has a revision table, whose window changes a revision's row; without one, a new revision is added.
    revision_table: bool,
    /// The line about the picked cell's linked value, once it was asked for.
    saying: Option<source::Place>,
    /// The text box takes the selection `styled` has.
    select: bool,
    /// Where to go once this frame's window is drawn.
    going: Option<source::Place>,
    /// It sent someone to the model, and waits as it is for the drawing to be in front again.
    away: bool,
    picture: Option<Picture>,
    /// The contents the picture was last asked for: nothing while it is to be drawn again whatever they are
    /// (a logo chosen or removed, a text waiting for its font).
    asked: Option<Asked>,
    pixels: logo::Pixels,
    /// The picked cell's logo is to be asked for, once this frame's window is drawn.
    choosing: bool,
    /// The session's revision the cells were read at: another one (an undo, a redo) reads them again. Not
    /// the design itself, which held here would make each edit under the window copy it.
    revision: u64,
    /// Why the last OK or Apply was refused.
    error: Option<String>,
}

/// Where `content`'s value comes from, as the window says it: each source once, in the order its
/// fields come; text with no field is typed text only.
pub(crate) fn sources(content: &Content) -> Vec<Msg> {
    let mut out = Vec::new();
    for part in &content.0 {
        let Part::Field { source, key, .. } = part else { continue };
        let id = match source {
            Source::Component | Source::Parameter => msg!("ui.drawing_title_block.from_model"),
            Source::Drawing if property(key).is_some() => msg!("ui.drawing_title_block.from_properties"),
            Source::Drawing => msg!("ui.drawing_title_block.from_drawing"),
            Source::Sheet => msg!("ui.drawing_title_block.from_sheet"),
            Source::Revision => msg!("ui.drawing_title_block.from_revision"),
            Source::Prompt => msg!("ui.drawing_title_block.from_prompt"),
            Source::Row => continue,
        };
        if !out.contains(&id) {
            out.push(id);
        }
    }
    if out.is_empty() {
        out.push(msg!("ui.drawing_title_block.typed_only"));
    }
    out
}

/// The drawing property a `drawing` field reads, by its key: its number is its part number, and
/// `properties.<key>` the property itself. None for its name and language, which aren't properties.
fn property(field: &str) -> Option<&str> {
    match field {
        "number" => Some("part_number"),
        "organization" | "author" | "project" => Some(field),
        _ => field.strip_prefix("properties."),
    }
}

/// The label of the drawing property `key`.
fn property_label(key: &str) -> Option<(&'static str, &'static str)> {
    keys(Owner::Design).find(|known| known.name == key).map(|known| (known.name, known.label))
}

/// The name of a group of Design Info's rows.
fn group_name(group: InfoGroup) -> &'static str {
    solidcraft_ui_text::tr(match group {
        InfoGroup::Design => msg!("ui.drawing_title_block.group.design"),
        InfoGroup::Drawing => msg!("ui.drawing_title_block.group.drawing"),
        InfoGroup::Sheet => msg!("ui.drawing_title_block.group.sheet"),
        InfoGroup::Revision => msg!("ui.drawing_title_block.group.revision"),
        InfoGroup::Parameter(ParamGroup::User) => msg!("ui.drawing_title_block.group.user"),
        InfoGroup::Parameter(ParamGroup::Sketch) => msg!("ui.drawing_title_block.group.sketch"),
        InfoGroup::Parameter(ParamGroup::Feature) => msg!("ui.drawing_title_block.group.feature"),
        InfoGroup::Parameter(ParamGroup::Driven) => msg!("ui.drawing_title_block.group.driven"),
    })
}

/// The size a field's name is shown in where the picture can't have it in the cell's own `cap_mm`: letters that reach
/// far over and under their line (Arabic, Hebrew, the scripts of India, Thai) would touch the label and a date's format.
fn name_size(name: &str, cap_mm: f64) -> Option<f64> {
    name.chars().any(|c| ('\u{590}'..='\u{e7f}').contains(&c)).then_some(0.7 * cap_mm)
}

/// `content` as the picture shows it: each field by its name, green unless it has a colour of its own. The block's own
/// content of several values (the sheet's number and how many there are) goes by the cell's label: their names one
/// after the other are too long for it to be read.
fn named(cell: &Cell, content: &RichContent) -> CellText {
    let sources: Vec<Source> =
        content.parts().0.iter().filter_map(|part| if let Part::Field { source, .. } = part { Some(*source) } else { None }).collect();
    if sources.len() > 1 && !cell.overridden() {
        // The sheet's own by the interface's word for it, as the names beside it are the interface's.
        let word = if sources.iter().all(|source| *source == Source::Sheet) { group_name(InfoGroup::Sheet) } else { &cell.label };
        let name = solidcraft_ui_text::bidi::visual(&format!("({word})")).into_owned();
        let style = RunStyle { colour: Some(LINKED), size_mm: name_size(&name, cell.text.0), ..RunStyle::default() };
        let run = Run { content: name.clone(), style };
        let paragraph = Paragraph { runs: vec![run], align: None, list: Default::default(), indent: 0, line_spacing: 1.0 };
        let styled = Some(Rich { paragraphs: vec![paragraph] });
        return CellText { name: cell.name.clone(), text: name, styled, breaks: LineBreaks::AtSpaces, replaced: None };
    }
    let has_field = content.has_field(|_, _| true);
    let run = |run: &Run<Part>| match &run.content {
        Part::Text(text) => Run { content: text.clone(), style: run.style },
        field @ Part::Field { .. } => {
            // Interface words come in display order ([`solidcraft_ui_text::bidi`]); the sheet sets text in
            // reading order, which ordering them once more gives back.
            let name = solidcraft_ui_text::bidi::visual(&note_format::field_name(field)).into_owned();
            let mut style = run.style;
            style.colour = style.colour.or(Some(LINKED));
            style.size_mm = style.size_mm.or_else(|| name_size(&name, cell.text.0));
            Run { content: name, style }
        }
    };
    let paragraphs = content.rich().paragraphs.iter().map(|p| Paragraph {
        runs: p.runs.iter().map(run).collect(),
        align: p.align,
        list: p.list,
        indent: p.indent,
        line_spacing: p.line_spacing,
    });
    let rich = Rich { paragraphs: paragraphs.collect() };
    let text = rich.text();
    let styled = (has_field || !content.is_unstyled()).then_some(rich);
    CellText { name: cell.name.clone(), text, styled, breaks: cell.line_breaks(), replaced: None }
}

/// `cell` as the sheet prints it once it is saved, each linked value as `info` reads it now: what its fit is
/// measured on, where the picture shows the links' names.
fn printed(cell: &Cell, info: &[Info]) -> CellText {
    if !cell.edited() {
        return cell.shown.clone();
    }
    let name = cell.name.clone();
    if !cell.overridden() {
        // The block's own content again: the value the text typed over it hid.
        let text = cell.shown.replaced.clone().unwrap_or_else(|| cell.shown.text.clone());
        return CellText { name, text, styled: None, breaks: LineBreaks::AtSpaces, replaced: None };
    }
    let says = |part: &Part| match part {
        Part::Text(text) => text.clone(),
        Part::Field { source: Source::Component, key, .. } if key == "mass" && cell.mass.is_some() => cell.mass.clone().unwrap_or_default(),
        Part::Field { source, key, .. } => {
            let read = |key: &str| info.iter().find(|info| info.source == *source && info.key == key).map(|info| info.value.clone());
            // The title is the description, or the name while there is none.
            let title = || read(DESCRIPTION).filter(|text| !text.is_empty()).or_else(|| read("name"));
            if (*source, key.as_str()) == (Source::Component, TITLE) { title() } else { read(key) }.unwrap_or_default()
        }
    };
    let content = cell.content();
    let said = content.said(content.reads().iter().map(|read| read.0.iter().map(says).collect()).collect());
    let text = said.text();
    CellText { name, text, styled: cell.plain().is_none().then_some(said), breaks: cell.line_breaks(), replaced: None }
}

/// The text box of `cell`, by its id in `ui`.
fn text_id(ui: &egui::Ui, cell: &Cell) -> egui::Id {
    ui.scope_id().with(("title_block_text", &cell.name))
}

impl Cell {
    /// The block's own content back in the text box: one step of its undo, as an edit is.
    fn give_back(&mut self) {
        // Nothing put in place of the selection keeps the text as it was for the undo; then it is replaced.
        self.styled.insert("");
        let own = Styled::of(self.own.rich().clone());
        (self.styled.rich, self.styled.text, self.styled.selection) = (own.rich, own.text, own.selection);
    }
}

/// The block's cell `cell` of sheet `record` of `drawing` as the window edits it, `shown` being what each cell
/// shows: none for the projection symbol.
fn read_cell(drawing: &Drawing, record: &Sheet, cell: &title_block::Cell, shown: &[CellText]) -> Option<Cell> {
    let CellKind::Text(text) = &cell.kind else { return None };
    let shown = shown.iter().find(|shown| shown.name == cell.name)?.clone();
    let own = RichContent::plain(&text.content);
    let read = match record.typed(&cell.name) {
        // A built-in message by the words it prints: not edited, nothing is sent and it stays one.
        Some(Typed::Text(_) | Typed::BuiltIn(_)) => RichContent::plain(&Content(vec![Part::Text(shown.text.clone())])),
        Some(Typed::Content(typed)) => typed.clone(),
        None => own.clone(),
    };
    let align = match text.align.on_paper(right_to_left(&drawing.language)) {
        HAlign::Left => TextAlign::Left,
        HAlign::Centre => TextAlign::Center,
        HAlign::Right => TextAlign::Right,
    };
    let property = match text.content.0.as_slice() {
        [Part::Field { source: Source::Drawing, key, .. }] => property(key).and_then(property_label),
        _ => None,
    };
    Some(Cell {
        name: cell.name.clone(),
        label: called(&drawing.language, cell),
        styled: Styled::of(read.rich().clone()),
        breaks: shown.breaks,
        mass: None,
        logo: logo::Logo::read(text.image.is_some()),
        own,
        read,
        shown,
        message: record.title_block_overrides.get(&cell.name).and_then(|text| text.message()).map(str::to_owned),
        given: None,
        text: (text.cap_mm, align),
        sources: sources(&text.content),
        property,
    })
}

/// Gives each of `cells` whose cell of `block` saves a mass unit the mass of what sheet `at` documents in it.
fn weigh(app: &SolveApp, tree: &mut Tree<'_>, drawing: &Drawing, at: usize, block: &title_block::TitleBlock, cells: &mut [Cell]) {
    for cell in cells {
        let own = block.cells.iter().find(|own| own.name == cell.name);
        let unit = own.and_then(|own| if let CellKind::Text(text) = &own.kind { text.mass_unit } else { None });
        cell.mass = unit.map(|unit| title_block_text::mass_in(&app.session, tree, drawing, at, unit));
    }
}

/// What the block calls `cell`: its label as a sheet in `language` prints it, in display order, else its name.
pub(super) fn called(language: &str, cell: &title_block::Cell) -> String {
    let printed = cell.label.as_ref().map(|label| solidcraft_engine::paper_words::resolve(language, &label.text));
    printed.map_or_else(|| cell.name.clone(), |label| solidcraft_ui_text::bidi::visual(&short(&label)).into_owned())
}

/// `label` as far as a row or a line of the window has room for it. Its own box has all of it.
fn short(label: &str) -> std::borrow::Cow<'_, str> {
    const MOST: usize = 40;
    match label.char_indices().nth(MOST) {
        Some((end, _)) => format!("{}…", label[..end].trim_end()).into(),
        None => label.into(),
    }
}

/// `drawing` with `block` on its sheet `sheet`, typed text and all: the drawing as the layout has it.
fn arranged(drawing: &Drawing, sheet: u64, block: &title_block::TitleBlock) -> Drawing {
    let mut drawing = drawing.clone();
    if let Some(record) = drawing.sheets.iter_mut().find(|record| record.id == sheet) {
        std::sync::Arc::make_mut(record).title_block = Some(block.clone());
    }
    drawing
}

/// What each text cell of sheet `sheet` of `drawing`, one not saved, shows.
fn shown_in(app: &SolveApp, drawing: &Drawing, sheet: u64) -> Option<Vec<CellText>> {
    let at = drawing.sheets.iter().position(|record| record.id == sheet)?;
    let state = app.session.model.state();
    Some(title_block_text::shown(&app.session, &mut Tree::new(&app.session.doc, &state), drawing, at))
}

/// Where the letters of `groups` are: each run's box, from below its descenders to its capitals' tops.
pub(super) fn letters<'a>(groups: impl IntoIterator<Item = &'a solidcraft_engine::geom::paper::Group>) -> Vec<Aabb2> {
    /// A capital's height in font units, and how far below the line and above it letters reach of that.
    const CAP_UNITS: f64 = 1409.0;
    const REACH: [f64; 2] = [0.3, 1.3];
    let runs = groups.into_iter().flat_map(|group| &group.items).filter_map(|item| if let Item::Text(run) = item { Some(run) } else { None });
    let of = |run: &solidcraft_engine::geom::paper::text::TextRun| {
        let cap = run.scale * CAP_UNITS;
        let end = run.glyphs.iter().map(|glyph| glyph.x + glyph.advance).fold(0.0, f64::max);
        Aabb2 { min: run.origin - Vec2::new(0.0, cap * REACH[0]), max: run.origin + Vec2::new(end, cap * REACH[1]) }
    };
    runs.map(of).collect()
}

impl Draft {
    /// The window's cells for sheet `sheet` of the open drawing, as it is now: none without the sheet or
    /// its title block.
    fn read(app: &mut SolveApp, sheet: u64) -> Option<Draft> {
        let drawing = app.session.drawing("drawing.inspect").ok()?.clone();
        let at = drawing.sheets.iter().position(|record| record.id == sheet)?;
        let record = &drawing.sheets[at];
        let block = record.title_block.as_ref()?;
        let state = app.session.model.state();
        let mut tree = Tree::new(&app.session.doc, &state);
        // Each cell's text, a cell's that shows a logo as it is without it.
        let has_logo = |cell: &&title_block::Cell| matches!(&cell.kind, CellKind::Text(text) if text.image.is_some());
        let logos = block.cells.iter().filter(has_logo).map(|cell| (cell.name.as_str(), None));
        let texts = with_logos(&drawing, sheet, logos).ok()?;
        let shown = title_block_text::shown(&app.session, &mut tree, &texts, at);
        let mut cells: Vec<Cell> = block.cells.iter().filter_map(|cell| read_cell(&drawing, record, cell, &shown)).collect();
        weigh(app, &mut tree, &drawing, at, block, &mut cells);
        let resolved = drawing.resolved_sheet(record).ok()?;
        let layout = layout::Layout::read(&drawing, &resolved, app.drawing_workspace.title_block_locks.get(&(app.session.uid, drawing.id, sheet)))?;
        let info = title_block_text::design_info(&app.session, &mut tree, &drawing, at)
            .into_iter()
            .filter_map(|row| {
                let (source, key) = parse_field_token(&row.token)?;
                let name = format!("({})", note_format::field_label(source, &key));
                Some(Info { source, key, group: group_name(row.group).to_owned(), name, value: row.value })
            })
            .collect();
        Some(Draft {
            document: app.session.uid,
            drawing: drawing.id,
            sheet,
            window: app.view_windows.current_window(),
            arranging: false,
            sorted: layout.changes,
            layout,
            cells,
            kept: Vec::new(),
            picked: 0,
            focus: true,
            info,
            whole: Vec::new(),
            shows: source::Shows::read(&app.session.doc, &drawing, sheet),
            revision_table: drawing.tables.iter().any(|table| super::table_window::is_revision_table(app, table.id)),
            saying: None,
            select: false,
            going: None,
            away: false,
            picture: None,
            asked: None,
            pixels: logo::Pixels::default(),
            choosing: false,
            revision: app.session.revision,
            error: None,
        })
    }

    /// The window's cells read again from the drawing as it now is, the edited ones kept as they were
    /// edited: None without the sheet or its title block.
    fn reread(self, app: &mut SolveApp) -> Option<Draft> {
        let mut fresh = Draft::read(app, self.sheet)?;
        let picked = self.cells.get(self.picked).map(|cell| cell.name.clone());
        fresh.layout = self.layout.follow(fresh.layout);
        // What was typed goes with its cell, in the block or taken out here. A cell the saved block hasn't got, new here
        // or taken out before, waits as it is, and [`Draft::sort`] puts it where the layout has it.
        let mut waiting: Vec<Cell> = Vec::new();
        let taken_out = self.kept.into_iter().map(|cell| (cell, true));
        for (edited, out) in self.cells.into_iter().map(|cell| (cell, false)).chain(taken_out) {
            let Some(cell) = fresh.cells.iter_mut().find(|cell| cell.name == edited.name) else {
                if out || edited.edited() || edited.logo.step().is_some() {
                    waiting.push(edited);
                }
                continue;
            };
            // One that reads as it did keeps its box too: its caret, and what an undo in it gives back.
            if edited.edited() || edited.read == cell.read {
                (cell.styled, cell.given) = (edited.styled, edited.given);
            }
            cell.logo.follow(edited.logo);
        }
        fresh.pick(picked.as_deref());
        (fresh.window, fresh.error, fresh.whole, fresh.focus) = (self.window, self.error, self.whole, self.focus);
        (fresh.pixels, fresh.choosing, fresh.arranging) = (self.pixels, self.choosing, self.arranging);
        (fresh.saying, fresh.away) = (self.saying, self.away);
        fresh.kept = waiting;
        fresh.sort(app);
        Some(fresh)
    }

    /// Its cells sorted by the layout: the block's in its order, the ones taken out waiting with their text, and
    /// one put in that the window hasn't had read from the drawing as the layout has it.
    fn sort(&mut self, app: &SolveApp) {
        let Some(drawing) = app.session.doc.drawing(self.drawing) else { return };
        let picked = self.cells.get(self.picked).map(|cell| cell.name.clone());
        let mut all: Vec<Cell> = std::mem::take(&mut self.cells).into_iter().chain(std::mem::take(&mut self.kept)).collect();
        let block = &self.layout.now;
        let is_new = |cell: &title_block::Cell| matches!(cell.kind, CellKind::Text(_)) && !all.iter().any(|known| known.name == cell.name);
        if block.cells.iter().any(is_new) {
            let arranged = arranged(drawing, self.sheet, block);
            if let Some(at) = arranged.sheets.iter().position(|record| record.id == self.sheet) {
                let state = app.session.model.state();
                let mut tree = Tree::new(&app.session.doc, &state);
                let shown = title_block_text::shown(&app.session, &mut tree, &arranged, at);
                let mut new: Vec<Cell> = block
                    .cells
                    .iter()
                    .filter(|cell| is_new(cell))
                    .filter_map(|cell| read_cell(&arranged, &arranged.sheets[at], cell, &shown))
                    .collect();
                weigh(app, &mut tree, &arranged, at, block, &mut new);
                all.extend(new);
            }
        }
        for cell in &block.cells {
            if let Some(at) = all.iter().position(|known| known.name == cell.name) {
                let mut known = all.remove(at);
                known.label = called(&drawing.language, cell);
                self.cells.push(known);
            }
        }
        self.kept = all;
        self.picked = self.cells.iter().position(|cell| Some(&cell.name) == picked.as_ref()).unwrap_or(0);
        self.sorted = self.layout.changes;
    }

    /// Goes to the other tab, on the cell picked in this one.
    fn turn(&mut self, app: &SolveApp, arranging: bool) {
        if arranging {
            let picked = self.cells.get(self.picked).map(|cell| cell.name.clone());
            self.layout.pick(picked.as_deref());
        } else {
            self.layout.end_drag();
            self.sort(app);
            let picked = self.layout.picked().map(str::to_owned);
            self.pick(picked.as_deref());
        }
        self.arranging = arranging;
    }

    /// Picks the cell named `name`, else the first.
    fn pick(&mut self, name: Option<&str>) {
        self.picked = self.cells.iter().position(|cell| Some(cell.name.as_str()) == name).unwrap_or(0);
        self.focus = true;
    }

    /// A logo was chosen or removed: the picture is drawn again, and what was refused before no longer
    /// counts.
    fn logo_changed(&mut self) {
        self.error = None;
        self.asked = None;
    }

    /// Whether it holds edits OK would save, on a sheet and a block `session`'s design still has.
    fn holds(&self, session: &Session) -> bool {
        let drawing = session.doc.drawing(self.drawing).filter(|_| self.document == session.uid);
        drawing.is_some_and(|drawing| self.has_block(drawing) && (self.away || !self.steps(drawing).is_empty()))
    }

    fn has_block(&self, drawing: &Drawing) -> bool {
        drawing.sheets.iter().any(|sheet| sheet.id == self.sheet && sheet.title_block.is_some())
    }

    /// The commands that make the drawing what the window says: the layout, as text and logos need their cells
    /// to be there; the properties set for the whole drawing, the logos chosen and removed, then the cells edited, each its text, its styled content, or
    /// null for the block's own content. A cell not edited sends nothing. None when nothing changed.
    fn steps(&self, drawing: &Drawing) -> Vec<(&'static str, Value)> {
        let mut steps = self.layout_steps(drawing);
        let whole = self.whole.iter().filter(|(key, value)| value != drawing.properties.text(key).unwrap_or_default());
        let values: Map<String, Value> = whole.map(|(key, value)| ((*key).to_owned(), json!(value))).collect();
        if !values.is_empty() {
            steps.push(("drawing.properties.set", json!({"values": values})));
        }
        for (cell, file) in self.cells.iter().filter_map(|cell| Some((cell, cell.logo.step()?))) {
            steps.push(("drawing.title_block.logo", json!({"cell": cell.name, "file": file, "sheets": [encode(self.sheet)]})));
        }
        let typed = |cell: &Cell| match cell.plain() {
            _ if cell.gives().is_some() => json!({"message": cell.gives()}),
            _ if !cell.overridden() => Value::Null,
            Some(text) => json!(text),
            None => serde_json::to_value(cell.content()).unwrap_or_default(),
        };
        let cells: Map<String, Value> = self.cells.iter().filter(|cell| cell.edited()).map(|cell| (cell.name.clone(), typed(cell))).collect();
        if !cells.is_empty() {
            steps.push(("drawing.sheet.set", json!({"sheet": encode(self.sheet), "title_block_overrides": cells})));
        }
        steps
    }

    /// The block's picture for what the cells say now, drawn again only when one changes or while a text
    /// waits for its font.
    fn draw(&mut self, app: &SolveApp, drawing: &Drawing, ctx: &egui::Context) {
        let preview = self.layout.preview().filter(|_| self.arranging);
        let of: Asked = (self.cells.iter().map(Cell::content).collect(), self.layout.changes, self.arranging, preview);
        if self.asked.as_ref() == Some(&of) {
            return;
        }
        let block = if self.arranging { self.layout.shown() } else { &self.layout.now };
        let there = |cell: &Cell| block.cells.iter().any(|known| known.name == cell.name);
        // Only a layout that changed needs a drawing of its own.
        let mut arranged = (*block != self.layout.read || preview.is_some()).then(|| arranged(drawing, self.sheet, block));
        if let (Some(arranged), Some(language)) = (&mut arranged, preview) {
            // Looked at in another language, as the sheet would print it were it the drawing's.
            (arranged.language, arranged.prints_as_saved) = (language.to_owned(), false);
        }
        let drawing = arranged.as_ref().unwrap_or(drawing);
        // What the cells nobody typed in here say in that language.
        let there_in = preview.and_then(|_| shown_in(app, drawing, self.sheet));
        let texts = || self.cells.iter().zip(&of.0).filter(|(cell, _)| there(cell) && !cell.logo.shows());
        let prints: Vec<CellText> = texts()
            .map(|(cell, _)| {
                let shown = there_in.iter().flatten().find(|shown| shown.name == cell.name).filter(|_| !cell.edited());
                shown.cloned().unwrap_or_else(|| printed(cell, &self.info))
            })
            .collect();
        // The Layout tab shows what prints: a linked value's name is longer than its value.
        let cells: Vec<CellText> = if self.arranging { prints.clone() } else { texts().map(|(cell, content)| named(cell, content)).collect() };
        let logos: Vec<_> = self.cells.iter().filter(|cell| there(cell)).filter_map(|cell| Some((cell.name.as_str(), cell.logo.file()?))).collect();
        let drawn = if logos.is_empty() {
            title_block_picture(&app.session, drawing, self.sheet, &cells, &prints)
        } else {
            with_logos(drawing, self.sheet, logos).and_then(|drawing| title_block_picture(&app.session, &drawing, self.sheet, &cells, &prints))
        };
        self.asked = Some(of);
        match drawn {
            Ok(Some(mut drawn)) => {
                if drawn.pending {
                    self.asked = None;
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                // The labels a little lighter than the values, in this picture alone: the sheet prints both in black.
                let runs = drawn.scene.groups.iter_mut().flat_map(|group| &mut group.items);
                let runs = runs.filter_map(|item| if let Item::Text(run) = item { Some(run) } else { None });
                for (_, run) in runs.enumerate().filter(|(at, _)| drawn.labels.contains(at)) {
                    run.ink = Some(LABEL);
                }
                let marks = Marks::of(&drawn.scene, 0, super::note::PREVIEW_TOLERANCE_MM).in_own_colours();
                self.pixels.show(drawn.logos);
                let letters = letters(&drawn.scene.groups);
                self.picture = Some(Picture { marks, outline: drawn.outline, cells: drawn.cells, letters, notes: drawn.notes });
            }
            Ok(None) => self.picture = None,
            // A text the paper can't take: the last picture stays, and OK says why.
            Err(_) => {}
        }
    }
}

/// Open the window on sheet `sheet` of the open drawing, on its cell `cell`, when it has a title block
/// (true: opened). As every editor of the sheet's objects does, an open sketch finishes first and the
/// right panel closes. Open on that sheet already, it only goes to the cell, its edits as they are; with
/// edits on another sheet's block it stays there, and the status line says to finish it.
pub(crate) fn open(app: &mut SolveApp, sheet: u64, cell: Option<&str>) -> bool {
    let window = app.view_windows.current_window();
    let shown = (app.session.uid, app.session.open_drawing);
    if let Some(draft) = &mut app.drawing_workspace.title_block {
        if (draft.document, Some(draft.drawing)) == shown && draft.sheet == sheet {
            draft.window = window;
            draft.pick(cell);
            if cell.is_some() {
                draft.layout.pick(cell);
            }
            return true;
        }
        if draft.holds(&app.session) {
            draft.window = window;
            say_finish(app);
            return false;
        }
    }
    let has_block = app.session.drawing("drawing.inspect").is_ok_and(|d| d.sheets.iter().any(|s| s.id == sheet && s.title_block.is_some()));
    let entry = json!({"sheet": encode(sheet), "title_block_overrides": {}});
    if !has_block || !super::prepare_editor_with(app, "drawing.sheet.set", &entry) {
        return false;
    }
    // The locks of a drawing that isn't open any more go.
    app.drawing_workspace.title_block_locks.retain(|(document, drawing, _), _| (*document, Some(*drawing)) == shown);
    let Some(mut draft) = Draft::read(app, sheet) else { return false };
    draft.pick(cell);
    super::close_panel(app);
    app.drawing_workspace.title_block = Some(draft);
    true
}

/// [`open`] on the Layout tab.
pub(crate) fn open_layout(app: &mut SolveApp, sheet: u64) -> bool {
    if !open(app, sheet, None) {
        return false;
    }
    if let Some(mut draft) = app.drawing_workspace.title_block.take() {
        draft.turn(app, true);
        app.drawing_workspace.title_block = Some(draft);
    }
    true
}

/// Whether the window is open here on its Layout tab: Ctrl+Z and Ctrl+Y step through the layout then, not
/// through the design under it.
pub(crate) fn arranging(app: &SolveApp) -> bool {
    editing(app) && app.drawing_workspace.title_block.as_ref().is_some_and(|draft| draft.arranging)
}

/// Whether `state`, `session`'s Drawing workspace, has the window with edits in it that OK would save: text
/// nobody may lose without a word.
pub(crate) fn holds(session: &Session, state: &super::State) -> bool {
    state.title_block.as_ref().is_some_and(|draft| draft.holds(session))
}

/// Whether the window is open on the sheet's drawing in this app window: it then has the keyboard, and takes
/// Esc after a list it opened ([`crate::toolbar`]), as the Edit Dimension window does.
pub(crate) fn editing(app: &SolveApp) -> bool {
    super::active(app)
        && app.drawing_workspace.title_block.as_ref().is_some_and(|draft| {
            draft.window == app.view_windows.current_window() && (draft.document, Some(draft.drawing)) == (app.session.uid, app.session.open_drawing)
        })
}

/// Drawing is left: the window closes, unless it holds edits. It then waits, and shows again with Drawing.
pub(super) fn leave(app: &mut SolveApp) {
    if !holds(&app.session, &app.drawing_workspace) {
        app.drawing_workspace.title_block = None;
    }
}

/// The status line's word that the open window's edits come first, by its sheet's name.
fn say_finish(app: &mut SolveApp) {
    let Some(draft) = &app.drawing_workspace.title_block else { return };
    let sheet = app.session.doc.drawing(draft.drawing).and_then(|drawing| drawing.sheets.iter().find(|sheet| sheet.id == draft.sheet));
    let says = tr!("ui.drawing_title_block.finish_first", sheet = sheet.map_or("", |sheet| sheet.name.as_str()));
    app.set_localized_status(says, true);
}

/// The window with its edits in front, its drawing open on its sheet, and the word to finish it: what closing
/// the design shows in place of losing them.
pub(crate) fn finish_first(app: &mut SolveApp) {
    let Some((drawing, sheet)) = app.drawing_workspace.title_block.as_ref().map(|draft| (draft.drawing, draft.sheet)) else { return };
    if !super::active(app)
        && let Err(why) = super::enter(app, true)
    {
        return app.set_status(why, true);
    }
    super::open_drawing(app, drawing);
    crate::drawing_sheet_page::select_sheet(app, sheet);
    let window = app.view_windows.current_window();
    if let Some(draft) = &mut app.drawing_workspace.title_block {
        draft.window = window;
    }
    say_finish(app);
}

/// What of sheet `sheet`'s title block is at `point` on its paper: the block's box, and the text cell
/// there (one that shows a logo too) with its box, if one is.
pub(crate) fn at(app: &SolveApp, sheet: u64, point: Vec2) -> Option<(Aabb2, Option<(String, Aabb2)>)> {
    let drawing = app.session.drawing("drawing.inspect").ok()?;
    let record = drawing.sheets.iter().find(|record| record.id == sheet)?;
    let placed = drawing.sheet_title_block_layout(record).ok()??;
    let block = record.title_block.as_ref()?;
    let is_text = |cell: &title_block::Cell| matches!(cell.kind, CellKind::Text(_));
    placed.outline.contains(point).then(|| {
        let mut cells = block.cells.iter().zip(&placed.cells);
        let cell = cells.find(|(cell, placed)| is_text(cell) && placed.rect.contains(point));
        (placed.outline, cell.map(|(cell, placed)| (cell.name.clone(), placed.rect)))
    })
}

/// A click at `point` on the paper of sheet `sheet`: on its title block, the window opens on the cell
/// there, or on the block's first where none is (the projection symbol).
pub(crate) fn open_on(app: &mut SolveApp, sheet: u64, point: Vec2) -> bool {
    let Some((_, cell)) = at(app, sheet, point) else { return false };
    open(app, sheet, cell.as_ref().map(|(name, _)| name.as_str()))
}

/// The open window's cell labelled `label`: its text as its box shows it, and whether something is typed
/// over it (for the tests).
#[cfg(test)]
pub(crate) fn field(app: &SolveApp, label: &str) -> Option<(String, bool)> {
    let draft = app.drawing_workspace.title_block.as_ref()?;
    draft.cells.iter().find(|cell| cell.label == label).map(|cell| (cell.styled.text.clone(), cell.overridden()))
}

/// The label of the cell whose text the open window shows (for the tests).
#[cfg(test)]
pub(crate) fn picked(app: &SolveApp) -> Option<String> {
    let draft = app.drawing_workspace.title_block.as_ref()?;
    draft.cells.get(draft.picked).map(|cell| cell.label.clone())
}

/// Whether the open window's cell labelled `label` shows a logo, and whether its picture shows every logo's
/// own pixels (for the tests).
#[cfg(test)]
pub(crate) fn logo_shown(app: &SolveApp, label: &str) -> Option<(bool, bool)> {
    let draft = app.drawing_workspace.title_block.as_ref()?;
    draft.cells.iter().find(|cell| cell.label == label).map(|cell| (cell.logo.shows(), draft.pixels.all_shown()))
}

/// What the open window says of the fit of its cell labelled `label` (for the tests).
#[cfg(test)]
pub(crate) fn fit(app: &SolveApp, label: &str) -> Vec<Note> {
    let Some(draft) = &app.drawing_workspace.title_block else { return Vec::new() };
    let Some(cell) = draft.cells.iter().find(|cell| cell.label == label) else { return Vec::new() };
    let notes = draft.picture.iter().flat_map(|picture| &picture.notes);
    notes.filter(|(name, _)| *name == cell.name).map(|(_, note)| note.clone()).collect()
}

/// What the open window says was refused (for the tests).
#[cfg(test)]
pub(crate) fn refused(app: &SolveApp) -> Option<String> {
    app.drawing_workspace.title_block.as_ref()?.error.clone()
}

/// Whether the window is open.
#[cfg(test)]
pub(crate) fn is_open(app: &SolveApp) -> bool {
    app.drawing_workspace.title_block.is_some()
}

/// The open window, if any. Its sheet or title block gone (an undo) closes it. Its drawing closed, or Drawing
/// left, closes it when nothing was edited; with edits it waits out of sight until its drawing shows again.
pub(crate) fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut draft) = app.drawing_workspace.title_block.take() else { return };
    if draft.window != app.view_windows.current_window() {
        app.drawing_workspace.title_block = Some(draft);
        return;
    }
    if !super::active(app) || (draft.document, Some(draft.drawing)) != (app.session.uid, app.session.open_drawing) {
        if draft.holds(&app.session) {
            app.drawing_workspace.title_block = Some(draft);
        }
        return;
    }
    let Some(mut drawing) = app.session.doc.drawing(draft.drawing).filter(|drawing| draft.has_block(drawing)).cloned() else { return };
    if draft.revision != app.session.revision {
        // The design changed under the window (an undo, a redo).
        let Some(fresh) = draft.reread(app) else { return };
        draft = fresh;
        let Some(now) = app.session.doc.drawing(draft.drawing).cloned() else { return };
        drawing = now;
    }
    // Esc ends a drag, and only that: the window stays.
    if draft.layout.dragging() && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        draft.layout.end_drag();
    }
    if draft.sorted != draft.layout.changes && !draft.layout.dragging() {
        draft.sort(app);
    }
    draft.draw(app, &drawing, ctx);
    draft.work_out_every(&drawing);
    if draft.arranging && !draft.layout.dragging() {
        draft.layout.check_labels(ctx, &drawing, draft.sheet);
    }
    draft.pixels.tick(ctx);
    let can_choose = logo::can_choose(app);
    let fits = draft.layout_fits(&drawing);
    let changed = fits && !draft.steps(&drawing).is_empty();
    draft.away = false;
    let mut arranging = draft.arranging;
    let (closed, action) =
        ui_kit::Window::new(egui::Id::unique(("sc_drawing_title_block", draft.sheet)), "drawing_edit_table", tr!("ui.drawing_title_block.title"))
            .fields()
            .cards(CARDS)
            .actions(tr!("ui.heading_ok"), tr!("ui.cancel"), Some(tr!("ui.apply")))
            .apply_enabled(changed)
            .show(ctx, fits, |ui| body(ui, &mut draft, &drawing, &mut arranging, can_choose));
    if closed || action == ui_kit::Action::Cancel {
        // Its Esc is taken: nothing behind the window acts on it too.
        ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        return;
    }
    keep_locks(app, &draft);
    if arranging != draft.arranging {
        draft.turn(app, arranging);
    }
    if matches!(action, ui_kit::Action::Ok | ui_kit::Action::Apply) {
        match app.run_as_one(&draft.steps(&drawing)) {
            Ok(()) if action == ui_kit::Action::Ok => return,
            // Apply keeps the window, its cells read again from the drawing as it now is.
            Ok(()) => {
                let picked = draft.cells.get(draft.picked).map(|cell| cell.name.clone());
                if let Some(mut fresh) = Draft::read(app, draft.sheet) {
                    fresh.pick(picked.as_deref());
                    fresh.pixels = std::mem::take(&mut draft.pixels);
                    fresh.arranging = draft.arranging;
                    fresh.layout.go_on(&draft.layout);
                    draft = fresh;
                }
            }
            Err(error) => draft.error = Some(error),
        }
    }
    let choosing = std::mem::take(&mut draft.choosing);
    let going = draft.going.take();
    app.drawing_workspace.title_block = Some(draft);
    if let Some(place) = going {
        source::go(app, place);
    }
    if choosing {
        logo::choose(app);
    }
}

/// The locks of the window's sheet, kept for the next time it opens.
fn keep_locks(app: &mut SolveApp, draft: &Draft) {
    let of = (draft.document, draft.drawing, draft.sheet);
    let locks: &Locks = draft.layout.locks();
    if locks.is_empty() {
        app.drawing_workspace.title_block_locks.remove(&of);
    } else if app.drawing_workspace.title_block_locks.get(&of) != Some(locks) {
        app.drawing_workspace.title_block_locks.insert(of, locks.clone());
    }
}

/// The two tabs, and the one in front.
fn body(ui: &mut egui::Ui, draft: &mut Draft, drawing: &Drawing, arranging: &mut bool, can_choose: bool) {
    let labels = [tr!("ui.drawing_title_layout.text_tab"), tr!("ui.drawing_title_layout.layout_tab")];
    let targets = ["drawing:title_block:tab:text", "drawing:title_block:tab:layout"];
    let tabs = ui_kit::PageSwitch::new("drawing_title_block_pages", &labels).targets(&targets);
    // The Layout tab's tools stand beside the tabs, or on a row of their own in a language too long for that.
    let gap = solidcraft_theme::Tokens::get().space_16;
    let beside = draft.arranging && {
        let need = tabs.width(ui) + gap + ui_kit::kept_width(ui, layout::TOOLS);
        ui_kit::fits_steadily(ui, "title_block_tools", need, ui.available_width())
    };
    let tools = |ui: &mut egui::Ui, draft: &mut Draft| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui_kit::width_kept(ui, layout::TOOLS, |ui| draft.layout.tools(ui));
        });
    };
    ui.horizontal(|ui| {
        let mut page = usize::from(*arranging);
        tabs.show(ui, &mut page);
        *arranging = page == 1;
        if beside {
            tools(ui, draft);
        }
    });
    if draft.arranging && !beside {
        ui.horizontal(|ui| tools(ui, draft));
    }
    if draft.arranging {
        draft.show_layout(ui, drawing);
    } else {
        text_tab(ui, draft, can_choose);
    }
}

/// The picture, then the picked cell: its text with the text tools, or its logo.
fn text_tab(ui: &mut egui::Ui, draft: &mut Draft, can_choose: bool) {
    // Tab and Shift+Tab go to the next cell and the one before, but not from another box being typed in (the
    // size, Design Info's search). Shift+Tab is asked first: the plain key is found in it too.
    let ours = draft.cells.get(draft.picked).map(|cell| text_id(ui, cell));
    let elsewhere = ui.ctx().text_edit_focused() && ui.memory(|memory| memory.focused()) != ours;
    let (before, next) = if elsewhere {
        (false, false)
    } else {
        let take = |modifiers| ui.input_mut(|input| input.consume_key(modifiers, egui::Key::Tab));
        (take(egui::Modifiers::SHIFT), take(egui::Modifiers::NONE))
    };
    let count = draft.cells.len();
    if count > 0 && (next || before) {
        draft.picked = (draft.picked + if next { 1 } else { count - 1 }) % count;
        draft.focus = true;
    }
    ui_kit::text(ui, tr!("ui.drawing_title_block.hint"), ui_kit::Text::Hint("drawing_title_block_hint"));
    ui_kit::picture_bed(ui, |ui| picture(ui, draft));
    // What is too long stands right under the picture, where a low window shows it without scrolling.
    draft.long_line(ui);
    let Some(cell) = draft.cells.get(draft.picked) else { return };
    let ask = if cell.logo.shows() {
        draft.focus = false;
        ui_kit::text(ui, &cell.label, ui_kit::Text::Heading("drawing_title_block_cell"));
        logo::show(ui, can_choose)
    } else {
        text(ui, draft, can_choose)
    };
    match ask {
        Some(logo::Ask::Choose) => draft.choosing = true,
        Some(logo::Ask::Remove) => {
            if let Some(cell) = draft.cells.get_mut(draft.picked) {
                cell.logo.remove();
            }
            draft.focus = true;
            draft.logo_changed();
        }
        None => {}
    }
    if let Some(error) = &draft.error {
        ui_kit::text(ui, error, ui_kit::Text::Report("error", true));
    }
}

impl Draft {
    /// The cells of the picture whose text is too long for them.
    fn too_long(&self) -> Vec<TooLong> {
        self.picture.as_ref().map(|picture| title_block_text::too_long_of(&picture.notes)).unwrap_or_default()
    }

    /// Whether the language the picture is in reads from the right.
    fn mirrored(&self) -> bool {
        right_to_left(self.layout.preview().filter(|_| self.arranging).unwrap_or(self.layout.language()))
    }

    /// Names the cells whose text is too long for them, with the warning sign. True when there is one.
    fn long_line(&self, ui: &mut egui::Ui) -> bool {
        let long = self.too_long();
        let labels: Vec<&str> =
            self.cells.iter().filter(|cell| long.iter().any(|long| long.cell == cell.name)).map(|cell| cell.label.as_str()).collect();
        if !labels.is_empty() {
            warning_line(ui, &tr!("ui.drawing_title_block.too_long_cells", cells = &labels.join(", ")), ui_kit::StatusTone::Error);
        }
        !labels.is_empty()
    }
}

/// `text` after the warning sign, both in `tone`.
fn warning_line(ui: &mut egui::Ui, text: &str, tone: ui_kit::StatusTone) {
    let t = solidcraft_theme::Tokens::get();
    let ink = if matches!(tone, ui_kit::StatusTone::Error) { t.error } else { t.warning };
    ui.horizontal(|ui| {
        let (sign, _) = ui.allocate_exact_size(egui::vec2(t.space_16, t.space_16), egui::Sense::hover());
        crate::icons::paint_ink(ui.painter(), sign, "status_warning", ink);
        ui_kit::status_line(ui, text, tone);
    });
}

/// The picked cell's name with where its value comes from, its text under the text tools, and what there is to say
/// of it. What a click asked of its logo.
fn text(ui: &mut egui::Ui, draft: &mut Draft, can_choose: bool) -> Option<logo::Ask> {
    let mut ask = None;
    // Before the name's row, which can give the cell a text or its own back.
    let over = draft.cells.get(draft.picked)?.overridden();
    let mut go = heading(ui, draft);
    let items: Vec<ui_kit::InfoItem> =
        draft.info.iter().map(|info| ui_kit::InfoItem { group: &info.group, token: &info.name, value: &info.value }).collect();
    let cell = draft.cells.get_mut(draft.picked)?;
    let id = text_id(ui, cell);
    let done = cell.styled.steps();
    let floor = ui.clip_rect().bottom();
    let picked = std::cell::Cell::new(None);
    // Both halves act on the cell, one after the other.
    let cell_in_tools = std::cell::RefCell::new(&mut *cell);
    let ((), field) = ui_kit::tool_box(
        ui,
        |ui| {
            let mut cell = cell_in_tools.borrow_mut();
            let of_cell = cell.text;
            let (info, logo) = super::format_row::show(ui, &mut cell.styled, of_cell, &items, floor, |ui| {
                if !can_choose {
                    return false;
                }
                super::format_row::separator(ui);
                let choose = ui_kit::quiet_button(ui, tr!("ui.drawing_title_cell.logo"), None);
                crate::scenario::publish_target("drawing:title_block:logo", choose.rect);
                choose.clicked()
            });
            picked.set(info);
            ask = logo.then_some(logo::Ask::Choose);
        },
        |ui| {
            let mut cell = cell_in_tools.borrow_mut();
            // A click on a tool goes on with the text, as in the note's editor: the next letters are typed in it.
            if cell.styled.steps() != done && ui.input(|input| input.pointer.any_click()) {
                draft.focus = true;
            }
            if let Some(info) = picked.get().and_then(|at| draft.info.get(at)) {
                // At the caret, which is the end of what is still selected: nothing selected is replaced.
                cell.styled.selection.start = cell.styled.selection.end;
                cell.styled.insert_field(Part::Field { source: info.source, key: info.key.clone(), format: Default::default() });
                put_caret(ui, id, &cell.styled);
                draft.focus = true;
            }
            let linked = solidcraft_theme::Tokens::get().form_success;
            let field = note_format::text_box_of(ui, id, &mut cell.styled, 2, linked);
            // What the linked value reads now, under it.
            if !cell.edited() && cell.content().has_field(|_, _| true) && !cell.shown.text.is_empty() {
                ui_kit::text(ui, &tr!("ui.drawing_title_block.shows", value = &cell.shown.text), ui_kit::Text::Hint("drawing_title_block_shows"));
            }
            field
        },
    );
    crate::scenario::publish_target("drawing:title_block:text", field.rect);
    if std::mem::take(&mut draft.focus) {
        ui.memory_mut(|memory| memory.request_focus(id));
    }
    let cell = draft.cells.get_mut(draft.picked)?;
    // A double-click on a linked value goes where its button does.
    go |= field.double_clicked() && source::first_place(&cell.content()).is_some();
    // Text typed over the cell again is the last choice: the whole drawing doesn't get the one before it.
    if !over
        && cell.overridden()
        && let Some((key, _)) = cell.property
    {
        draft.whole.retain(|(set, _)| *set != key);
    }
    whole_drawing(ui, cell, &mut draft.whole);
    only_here(ui, cell);
    if go {
        draft.go_to_source();
    }
    draft.source_lines(ui);
    if std::mem::take(&mut draft.select)
        && let Some(cell) = draft.cells.get(draft.picked)
    {
        put_caret(ui, id, &cell.styled);
    }
    let Some(cell) = draft.cells.get(draft.picked) else { return ask };
    let notes = || draft.picture.iter().flat_map(|picture| &picture.notes).filter(|(name, _)| *name == cell.name);
    // Too long for its cell says all that "smaller to fit" does.
    let long = notes().any(|(_, note)| *note == Note::Fit(Warning::TooLong));
    for (_, note) in notes().filter(|(_, note)| !long || *note != Note::Fit(Warning::Width)) {
        let says = match note {
            Note::Fit(Warning::Width) => tr!("ui.drawing_title_block.fit_width").to_owned(),
            Note::Fit(Warning::Clipped) => tr!("ui.drawing_title_block.fit_clipped").to_owned(),
            Note::Fit(Warning::TooLong) => tr!("ui.drawing_title_block.too_long").to_owned(),
            Note::Fit(Warning::Height) => tr!("ui.drawing_title_block.fit_height").to_owned(),
            Note::Fit(Warning::Chars { count, max }) => {
                tr!("ui.drawing_title_block.fit_chars", count = &count.to_string(), max = &max.to_string())
            }
            Note::Refused(why) => crate::i18n::tr_diagnostic(why),
        };
        ui_kit::text(ui, &says, ui_kit::Text::Note("drawing_title_block_fit"));
    }
    ask
}

/// The picked cell's name and what its value follows; at the row's end the ready words a template has for it, the way
/// back to the block's own content, and the way to where the value is changed. True when that was asked for.
fn heading(ui: &mut egui::Ui, draft: &mut Draft) -> bool {
    let language = draft.layout.language().to_owned();
    let elsewhere = draft.shows.as_ref().is_some_and(|shows| shows.file.is_some());
    let component = draft.shows.as_ref().is_some_and(|shows| shows.component != 0);
    let no_table = !draft.revision_table;
    let Some(cell) = draft.cells.get_mut(draft.picked) else { return false };
    let id = text_id(ui, cell);
    let mut go = false;
    let row = |ui: &mut egui::Ui| {
        let linked = source::first_link(&cell.content());
        let place = linked.as_ref().map(|(place, _)| *place);
        // No table to open: its button adds a revision, and is called what the ribbon's is.
        let adds = place == Some(source::Place::Revisions) && no_table;
        let window = place.filter(|_| !elsewhere && !adds).and_then(|place| place.window(component));
        if linked.is_some() {
            // A double-click does it too; the button says that it can be done, and Tab reaches it.
            let says = match window {
                Some(window) => tr!("ui.drawing_title_source.open", window = window),
                None if adds => tr!("cmd.drawing_revision").to_owned(),
                None => tr!("ui.drawing_title_source.edit").to_owned(),
            };
            let edit = ui_kit::button(ui, says, ui_kit::Button::Normal);
            crate::scenario::publish_target("drawing:title_block:edit_source", edit.rect);
            go = edit.clicked();
        }
        if cell.overridden() {
            let own = ui_kit::button(ui, tr!("ui.drawing_title_block.own"), ui_kit::Button::Normal);
            crate::scenario::publish_target("drawing:title_block:own", own.rect);
            if own.clicked() {
                cell.give_back();
                put_caret(ui, id, &cell.styled);
                draft.focus = true;
            }
        }
        // A template's words, in the drawing's language, for a cell that has any.
        let words = cell_words(&cell.name);
        if !words.is_empty() {
            let texts: Vec<String> = words.iter().map(|id| solidcraft_engine::paper_words::word(&language, id).into()).collect();
            let shown: Vec<String> = texts.iter().map(|text| solidcraft_ui_text::bidi::visual(text).into_owned()).collect();
            let mut options = vec![tr!("ui.drawing_title_block.built_in")];
            options.extend(shown.iter().map(String::as_str));
            let mut picked = 0;
            let list = ui
                .scope(|ui| {
                    ui.set_max_width(BUILT_IN_WIDTH);
                    ui_kit::dropdown(ui, "drawing_title_block_built_in", &mut picked, &options)
                })
                .inner;
            crate::scenario::publish_target("drawing:title_block:built_in", list.rect);
            if let Some((word, text)) = picked.checked_sub(1).and_then(|at| words.get(at).copied().zip(texts.into_iter().nth(at))) {
                cell.give(word, text);
                put_caret(ui, id, &cell.styled);
                draft.focus = true;
            }
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui_kit::named_label(ui, &cell.label, "drawing_title_block_cell", true);
            ui.add_space(solidcraft_theme::Tokens::get().space_4);
            // With text typed over it, its value comes from nowhere.
            if !cell.overridden() {
                let says = match (&linked, window) {
                    (Some((_, field)), Some(window)) if cell.sources.len() == 1 => {
                        tr!("ui.drawing_title_source.follows", field = field, window = window)
                    }
                    _ => cell.sources.iter().copied().map(solidcraft_ui_text::tr).collect::<Vec<_>>().join(" · "),
                };
                let font = egui::FontId::proportional(solidcraft_theme::Tokens::get().font_body);
                let width = ui.painter().layout_no_wrap(says.clone(), font, egui::Color32::PLACEHOLDER).size().x;
                // On its one row beside the name, or on as many as it takes.
                if width.ceil() <= ui.available_width() {
                    ui_kit::quiet_label(ui, &says, "drawing_title_block_from");
                } else {
                    ui_kit::text(ui, &says, ui_kit::Text::Hint("drawing_title_block_from"));
                }
            }
        });
    };
    ui.horizontal(|ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), row));
    go
}

/// Under a cell whose own value is linked elsewhere than in the drawing's properties, once text is typed over it: a
/// line that says only this cell changes.
fn only_here(ui: &mut egui::Ui, cell: &Cell) {
    let linked = cell.property.is_none() && source::first_place(&cell.own).is_some();
    if linked && cell.edited() && cell.overridden() {
        ui_kit::text(ui, tr!("ui.drawing_title_source.only_this"), ui_kit::Text::Note("drawing_title_block_only_here"));
    }
}

/// Under a cell that shows a property of the whole drawing, once text is typed over it: a line naming the
/// property, and a button that gives it that text for the whole drawing, the cell showing it again.
fn whole_drawing(ui: &mut egui::Ui, cell: &mut Cell, whole: &mut Vec<(&'static str, String)>) {
    let Some((key, label)) = cell.property else { return };
    let label = solidcraft_ui_text::tr_by_id(label);
    if let Some(text) = cell.plain().filter(|_| cell.edited() && cell.overridden()) {
        ui.horizontal_wrapped(|ui| {
            ui_kit::text(ui, &tr!("ui.drawing_title_block.only_this", property = label), ui_kit::Text::Note("drawing_title_block_only_this"));
            let button = ui_kit::button(ui, tr!("ui.drawing_title_block.whole"), ui_kit::Button::Small);
            crate::scenario::publish_target("drawing:title_block:whole", button.rect);
            if button.clicked() {
                whole.retain(|(set, _)| *set != key);
                whole.push((key, text.trim().to_owned()));
                cell.give_back();
            }
        });
    } else if let Some((_, value)) = whole.iter().find(|(set, _)| *set == key) {
        let says = tr!("ui.drawing_title_block.whole_set", property = label, value = value);
        ui_kit::text(ui, &says, ui_kit::Text::Note("drawing_title_block_whole_set"));
    }
}

/// The block as the sheet draws it, the picked cell lit; a click on a cell picks it.
fn picture(ui: &mut egui::Ui, draft: &mut Draft) {
    let Some(drawn) = &draft.picture else { return };
    let t = solidcraft_theme::Tokens::get();
    let size = drawn.outline.size();
    let scale = (f64::from(ui.available_width()) / size.x).min(f64::from(PICTURE_HEIGHT) / size.y);
    let wanted = egui::vec2((size.x * scale) as f32, (size.y * scale) as f32);
    let (rect, response) = ui.vertical_centered(|ui| ui.allocate_exact_size(wanted, egui::Sense::click())).inner;
    crate::scenario::publish_rect("drawing:title_block:picture", rect);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, egui::Color32::WHITE);
    let at = OnScreen::fitting(&drawn.outline, rect);
    let hover = response.hover_pos();
    let mut hovered = None;
    for (name, cell) in &drawn.cells {
        let Some(index) = draft.cells.iter().position(|cell| cell.name == *name) else { continue };
        let cell = at.rect(cell);
        crate::scenario::publish_target(&format!("drawing:title_block:cell:{name}"), cell);
        let over = hover.is_some_and(|p| cell.contains(p));
        if over {
            hovered = Some(index);
        }
        if index == draft.picked {
            painter.rect_filled(cell, 0.0, t.accent.gamma_multiply(0.12));
            painter.rect_stroke(cell, 0.0, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
        } else if over {
            painter.rect_filled(cell, 0.0, t.accent.gamma_multiply(0.08));
        }
    }
    at.paint_pictured(&painter, &drawn.marks, Vec2::ZERO, egui::Color32::from_gray(20), draft.pixels.textures());
    let long = draft.too_long();
    if !long.is_empty() {
        let letters: Vec<egui::Rect> = drawn.letters.iter().map(|letters| at.rect(letters)).collect();
        let mut without = false;
        for (name, cell) in drawn.cells.iter().filter(|(name, _)| long.iter().any(|long| long.cell == *name)) {
            let place = at.rect(cell);
            let sign = super::too_long::sign_in(place, &letters, None, draft.mirrored());
            without |= sign.is_none();
            super::too_long::paint_cell(&painter, place, sign);
            crate::scenario::publish_rect(&format!("drawing:title_block:too_long:{name}"), place);
        }
        if without {
            super::too_long::paint_corner(ui.painter(), rect, draft.mirrored());
        }
    }
    let picked = draft.cells.get(draft.picked).and_then(|picked| drawn.cells.iter().find(|(name, _)| *name == picked.name));
    if let Some((_, cell)) = picked {
        painter.rect_stroke(at.rect(cell), 0.0, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
    }
    if let Some(index) = hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if response.clicked() {
            draft.picked = index;
            draft.focus = true;
        }
        if response.double_clicked() {
            draft.go_to_source();
        }
    }
}
