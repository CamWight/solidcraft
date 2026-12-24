//! A title block's text (#3875, #4890 B3): what each text cell shows on a sheet, and the block's
//! labels and values set on paper by the cell text rule ([`solidcraft_geom::cell`]), in the
//! drawing's font and language.
//!
//! - [`shown`] works out each text cell's text: what is given over it on the sheet, typed plain or styled
//!   with fields of its own (#19010), or a built-in template's words in the drawing's language
//!   ([`crate::paper_words`]); or its content, with each field read ([`read`], [`Values::text`]).
//!   `drawing.inspect` lists it, and the sheet scene sets it. A note's text reads its fields by the same
//!   [`read`], and a dimension's text the fields it names by the same values ([`dimension_texts`]).
//! - [`lay`] measures each label as one line at its place (a built-in one in the drawing's
//!   language, [`crate::paper_words`]), and each value's lines in its value box,
//!   broken between words, or between Chinese or Japanese characters, to the box's width when its fit wraps. A label or a line too wide is set
//!   smaller, on one row or two, and never cut ([`fitted`]), so no text prints over the cell below it or
//!   reads as whole when it isn't; and a value whose letters reach its label or the line under it (Devanagari's
//!   and Arabic's marks) is moved, then set smaller, to clear both ([`clear_of_edges`]); what else doesn't
//!   fit is shown whole. Each is noted ([`Warning`]). A text the drawing's font can't set is left off the sheet and noted
//!   with why, so one name in a script no font has never fails the sheet or its export. The window's
//!   sheet doesn't wait for the search for fonts to fall back to: a text it is still looking for is
//!   off the sheet until then ([`Laid::pending`]), never noted as refused.
//!   `drawing.inspect` reads the notes; the sheet scene sets what was measured ([`Laid::set`]),
//!   without measuring again.

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use cad_geom::det::DetMath;
use cad_values::Vec2;
use solidcraft_doc::bom::{Mass, Tree, Unmade};
use solidcraft_doc::drawing::cell_content::Typed;
use solidcraft_doc::drawing::design_info::{InfoRow, info_rows};
use solidcraft_doc::drawing::dimension::{text_fields, text_with_fields};
use solidcraft_doc::drawing::fields::{Component, Documented, ParamField, SHEET_METAL, SheetBody, SheetMetal, Values};
use solidcraft_doc::drawing::note::Anchor;
use solidcraft_doc::drawing::rich_content::RichContent;
use solidcraft_doc::drawing::{Drawing, Sheet, Units};
use solidcraft_doc::{Document, ModelState};
use solidcraft_geom::cell::{CellAlign, Content, DESCENDER_OF_CAP, HAlign, PADDING_MM, Part, Source, Warning, place_lines, right_to_left};
use solidcraft_geom::date::DateFormat;
use solidcraft_geom::drawing_sheet::{LabelAlign, SheetLayout};
use solidcraft_geom::paper::Rgb;
use solidcraft_geom::paper::text::{Font, TextRun, font_in};
use solidcraft_geom::title_block::{Cell, CellKind, MassUnit, TextCell, TitleBlock, TitleBlockLayout};
use solidcraft_geom::{Aabb2, EPS, Seg2Geom};
use solidcraft_sketch::{LineBreaks, Outcome, PaperFonts, PaperLines, PaperRichLines, Rich, RichStroke, SketchError, TextAlign, TextStyle};

use crate::Session;

/// A text cell as its sheet shows it: its name, its text, and the value typed text hides.
#[derive(Clone, Debug, PartialEq)]
pub struct CellText {
    pub name: String,
    pub text: String,
    /// Its text with its styles, when what is typed over it has any or reads a field: `text` is what
    /// that says.
    pub styled: Option<Rich<String>>,
    /// Where its plain text may break ([`solidcraft_doc::drawing::Sheet::line_breaks`]); styled text always
    /// breaks inside Japanese and Chinese text too.
    pub breaks: LineBreaks,
    /// The cell's own value, when text typed over it is shown instead.
    pub replaced: Option<String>,
}

/// What a cell's text on paper says of itself: what doesn't fit, or why the text is off the sheet.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Fit(Warning),
    Refused(String),
}

/// A block's text measured in its cells: each label's and value's lines with where the first
/// starts, in cell order (each cell's label, then its value), and each cell's notes by its name.
#[derive(Debug, Default)]
pub struct Laid {
    texts: Vec<(CellLines, Vec2)>,
    /// Which of them are the cells' labels.
    labels: Vec<usize>,
    /// The date formats under its dates ([`date_hint`]), kept apart from the text they only explain.
    hints: Vec<(PaperLines, Vec2)>,
    pub notes: Vec<(String, Note)>,
    /// Whether a text is off the sheet only until the search for a font to fall back to answers.
    pub pending: bool,
}

/// A block's text set on paper: its runs in cell order, and the fonts they are set in (a font may be
/// listed more than once; the scene keeps each once).
#[derive(Clone, Debug, Default)]
pub struct Set {
    pub runs: Vec<TextRun>,
    /// Which of the runs are the cells' labels, for a picture that tells them from the values.
    pub labels: Vec<usize>,
    /// What the block's styled cells draw beside their runs: underlines and strikethroughs.
    pub strokes: Vec<RichStroke>,
    /// The frame's text, set apart from the block's ([`lay_frame`]): it belongs to the border, which
    /// a sheet has with no title block.
    pub frame: Vec<TextRun>,
    pub fonts: Vec<Font>,
    /// The cells whose text is too long for them.
    pub too_long: Vec<TooLong>,
}

/// A cell whose text is too long for it: in letters under the smallest a drawing should have, or, in a drawing
/// that prints as it was saved, cut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TooLong {
    pub cell: String,
    pub cut: bool,
}

impl Set {
    /// The faces it is set in, each once, in order of id: one family name can mean another face once
    /// a font is installed or removed, and that face has another id.
    pub fn faces(&self) -> Vec<[u8; 32]> {
        let ids: std::collections::BTreeSet<[u8; 32]> = self.fonts.iter().map(|font| font.id).collect();
        ids.into_iter().collect()
    }
}

/// The text cells of sheet `at`'s title block as the sheet shows them, in the block's order: each
/// the text given over it, in the drawing's language when it is a built-in message, or its content
/// as [`read`] reads it. A cell that shows a logo shows no text (`TextCell::image`).
pub fn shown(s: &Session, tree: &mut Tree<'_>, d: &Drawing, at: usize) -> Vec<CellText> {
    let mut out = Vec::new();
    shown_with(s, tree, d, at, |cell, _, _| out.push(cell));
    out
}

/// [`shown`], each cell given to `each` with the content it shows (its own, or what is typed over it) and
/// the values its fields read, for a caller that reads more of them than the sheet shows
/// (`drawing.check`'s empty fields).
pub fn shown_with(s: &Session, tree: &mut Tree<'_>, d: &Drawing, at: usize, mut each: impl FnMut(CellText, &Content, &Values)) {
    let Some(sheet) = d.sheets.get(at) else { return };
    let Some(block) = &sheet.title_block else { return };
    let texts: Vec<(&String, &Content, Option<MassUnit>)> = block
        .cells
        .iter()
        .filter_map(|cell| match &cell.kind {
            CellKind::Text(text) if text.image.is_none() => Some((&cell.name, &text.content, text.mass_unit)),
            _ => None,
        })
        .collect();
    // The fields of a cell's styled content are read with its own: each cell in its own mass unit.
    let typed: Vec<Content> = sheet.title_block_content.values().map(RichContent::joined).collect();
    let resolved = SheetValues::new(s, tree, d, at, texts.iter().map(|(_, content, _)| *content).chain(&typed));
    for &(name, content, mass_unit) in &texts {
        resolved.with(mass_unit, |values| {
            let value = values.text(content);
            let name = name.clone();
            match sheet.typed(&name) {
                Some(Typed::Text(typed)) => {
                    let shows = Content(vec![Part::Text(typed.into())]);
                    let breaks = sheet.line_breaks(&name);
                    each(CellText { name, text: typed.into(), styled: None, breaks, replaced: Some(value) }, &shows, values);
                }
                Some(Typed::BuiltIn(id)) => {
                    // A built-in template's note writes its tolerances as the dimensions beside it do.
                    let text = d.decimal_marker().written_in(crate::paper_words::word(&d.language, id)).into_owned();
                    let shows = Content(vec![Part::Text(text.clone())]);
                    // No drawing saved before the messages has one, so it breaks by its script from the start.
                    each(CellText { name, text, styled: None, breaks: LineBreaks::ByScript, replaced: Some(value) }, &shows, values);
                }
                Some(Typed::Content(typed)) => {
                    let said = typed.said(typed.reads().iter().map(|content| values.text(content)).collect());
                    let text = said.text();
                    each(CellText { name, text, styled: Some(said), breaks: LineBreaks::ByScript, replaced: Some(value) }, &typed.joined(), values);
                }
                None => each(CellText { name, text: value, styled: None, breaks: LineBreaks::AtSpaces, replaced: None }, content, values),
            }
        });
    }
}

/// `contents` as sheet `at` of `d` shows them, in their order: text as written, each field read
/// ([`Values::text`]). The component the sheet documents is weighed in `tree` only when a field reads
/// its material or mass. A title block's cells and a note's text read their fields by this one rule.
pub fn read<'c>(s: &Session, tree: &mut Tree<'_>, d: &Drawing, at: usize, contents: impl Iterator<Item = &'c Content> + Clone) -> Vec<String> {
    with_values(s, tree, d, at, contents.clone(), |values| contents.map(|content| values.text(content)).collect())
}

/// `answer` given what sheet `at` of `d` reads its fields from ([`Values`]), for `contents`: the
/// component the sheet documents, in the design its source names ([`Session::drawn`]; one that
/// can't be read has nothing to show), its name as the drawing prints it
/// ([`crate::paper_words::given_name`]), weighed in `tree`, the tree of `s`'s design, only when one of
/// them reads its material or mass, and its sheet metal bodies read ([`sheet_metal`]) only when one
/// reads a sheet metal field. [`read`] and a note's inspect read through this one rule; a placed
/// symbol's answers its prompts as well ([`Values::answers`]).
pub fn with_values<'c, R>(
    s: &Session,
    tree: &mut Tree<'_>,
    d: &Drawing,
    at: usize,
    contents: impl Iterator<Item = &'c Content>,
    answer: impl FnOnce(&Values) -> R,
) -> R {
    SheetValues::new(s, tree, d, at, contents).with(None, answer)
}

/// The texts of dimensions `ids` of `d` that name their sheet's fields, each with them written in as
/// a note on that sheet reads them ([`with_values`]), by dimension: what
/// [`solidcraft_doc::Document::resolve_dimensions_with`] shows in place of each one's own. A text that
/// names no field costs a read of it here, nothing more; the component a sheet documents is weighed
/// once for all its texts, and only when one of them reads its material or mass.
pub fn dimension_texts(s: &Session, d: &Drawing, ids: &[u64]) -> BTreeMap<u64, String> {
    let mut on: BTreeMap<usize, Vec<(u64, &str, Content)>> = BTreeMap::new();
    for &id in ids {
        let Some(dimension) = d.dimension(id) else { continue };
        let Some(text) = dimension.override_text.as_deref() else { continue };
        let fields = text_fields(text);
        if let (false, Some(at)) = (fields.0.is_empty(), d.sheet_of(&Anchor::View(dimension.view))) {
            on.entry(at).or_default().push((id, text, fields));
        }
    }
    let mut texts = BTreeMap::new();
    if on.is_empty() {
        return texts;
    }
    let state = s.model.state();
    let mut tree = Tree::new(&s.doc, &state);
    for (at, dimensions) in &on {
        with_values(s, &mut tree, d, *at, dimensions.iter().map(|(_, _, fields)| fields), |values| {
            // Each field read by the one rule a note's are ([`Values::text`]).
            let read = |source, key: &str| values.text(&Content(vec![Part::Field { source, key: key.to_owned(), format: Default::default() }]));
            for (id, text, _) in dimensions {
                texts.insert(*id, text_with_fields(text, read));
            }
        });
    }
    texts
}

/// Every field sheet `at` of `d` can read, as Design Info lists it ([`info_rows`]): the component
/// it documents weighed and its sheet metal read, and the parameters of the design it documents (of
/// `s`'s design when it documents none). Each row reads what its field on paper shows. The design's
/// parameters are kept between calls ([`design_parameters`]).
pub fn design_info(s: &Session, tree: &mut Tree<'_>, d: &Drawing, at: usize) -> Vec<InfoRow> {
    SheetValues::reading(s, tree, d, at, Reads { weighs: true, sheets: true, parameters: true }).with(None, info_rows)
}

/// The mass of the component sheet `at` of `d` documents, as a cell that saves `unit` shows it: empty with none.
pub fn mass_in(s: &Session, tree: &mut Tree<'_>, d: &Drawing, at: usize, unit: MassUnit) -> String {
    let mass = Content(vec![Part::Field { source: Source::Component, key: "mass".into(), format: Default::default() }]);
    SheetValues::reading(s, tree, d, at, Reads { weighs: true, sheets: false, parameters: false }).with(Some(unit), |values| values.text(&mass))
}

/// What a sheet's fields need read beyond the drawing's own.
#[derive(Clone, Copy)]
struct Reads {
    /// The documented component's material or mass.
    weighs: bool,
    /// Its sheet metal bodies.
    sheets: bool,
    /// The design's parameters.
    parameters: bool,
}

/// The parameters of `design` as its drawings' fields read them ([`ParamField`]), in its parameter
/// table's order. Kept ([`ParamsAnswer`]) until the design or its model changes: each parameter is
/// evaluated to read it, and Design Info and every field that reads one ask for them all.
pub fn design_parameters(design: &Session) -> Arc<Vec<ParamField>> {
    let state = design.model.state();
    let now = || -> Arc<Vec<ParamField>> {
        let driven = state.driven_params();
        Arc::new(design.doc.param_completion_rows_with(Some(&driven)).iter().map(ParamField::of).collect())
    };
    let Ok(mut answer) = design.design_parameters_cache().lock() else { return now() };
    if let Some(kept) = answer.as_ref().filter(|a| a.doc.as_ptr() == Arc::as_ptr(&design.doc) && a.state.as_ptr() == Arc::as_ptr(&state)) {
        return kept.parameters.clone();
    }
    let parameters = now();
    *answer = Some(ParamsAnswer { doc: Arc::downgrade(&design.doc), state: Arc::downgrade(&state), parameters: parameters.clone() });
    parameters
}

/// The parameters [`design_parameters`] last read, and the design and model they were read from, both
/// held weakly: an edit in place moves a weakly held value to an allocation of its own, so a list is
/// never given for a design or a model it wasn't read from. The session lets it go before it edits its
/// design in place, so that edit stays in place.
pub(crate) struct ParamsAnswer {
    doc: Weak<Document>,
    state: Weak<ModelState>,
    parameters: Arc<Vec<ParamField>>,
}

/// The name of the file drawing `d` is in, without its extension, for its `drawing.file_name` field: its
/// own drawing file's when it is kept in one ([`Session::drawing_files`]), else its design's. None until
/// it is saved. A copy ([`Session::scratch`]), which exports, checks and a view's lines are read from beside the
/// window, has no file of its own to save to: it reads the one it was copied from.
pub(crate) fn file_name(s: &Session, d: &Drawing) -> Option<String> {
    let path = s.drawing_files.get(&d.id).or(s.path.as_ref()).or(s.source_path.as_ref())?;
    let stem = std::path::Path::new(path).file_stem()?.to_string_lossy().trim().to_string();
    (!stem.is_empty()).then_some(stem)
}

/// The documented component of sheet `at` weighed and measured at most once across all cells on the
/// sheet, so each cell formats `component.mass` in its own [`MassUnit`] without re-evaluating the
/// tree or sheet metal bodies.
struct SheetValues<'a> {
    drawing: &'a Drawing,
    at: usize,
    model_units: &'a str,
    design: Option<Option<&'a Session>>,
    id: Option<u64>,
    grams: Option<f64>,
    material: Option<String>,
    sheet: Option<SheetMetal>,
    parameters: Option<Arc<Vec<ParamField>>>,
    file_name: Option<String>,
}

impl<'a> SheetValues<'a> {
    fn new<'c>(s: &'a Session, tree: &mut Tree<'_>, d: &'a Drawing, at: usize, contents: impl Iterator<Item = &'c Content>) -> Self {
        let mut component_keys: Vec<&str> = Vec::new();
        let mut parameters = false;
        for part in contents.flat_map(|content| &content.0) {
            match part {
                Part::Field { source: Source::Component, key, .. } => component_keys.push(key.as_str()),
                Part::Field { source: Source::Parameter, .. } => parameters = true,
                _ => {}
            }
        }
        let weighs = component_keys.iter().any(|key| *key == "material" || *key == "mass");
        let sheets = component_keys.iter().any(|key| SHEET_METAL.contains(key));
        Self::reading(s, tree, d, at, Reads { weighs, sheets, parameters })
    }

    fn reading(s: &'a Session, tree: &mut Tree<'_>, d: &'a Drawing, at: usize, reads: Reads) -> Self {
        let Reads { weighs, sheets, parameters } = reads;
        // What the model says of the component it documents: a component since deleted, or of a design
        // that can't be read, has nothing.
        let documents = d.sheets.get(at).and_then(|sheet| sheet.documents);
        let design = documents.map(|documents| s.drawn(d, documents.source).ok());
        let id = documents.map(|documents| documents.component);
        let weighed = id.filter(|_| weighs && matches!(design, Some(Some(design)) if std::ptr::eq(design, s)));
        let (mass, materials) = weighed.and_then(|id| tree.component(id).ok()).unzip();
        let unmade = weighed.map(|id| unmade(tree, d, id)).unwrap_or_default();
        // A mass with a body of no material in it is a guess: it isn't printed (#22084).
        let grams = mass.filter(|_| unmade.is_empty()).and_then(|mass| if let Mass::Grams(grams) = mass { Some(grams) } else { None });
        let named = |m: Vec<String>| m.iter().map(|name| crate::paper_words::material_name(d, name)).collect::<Vec<_>>().join("; ");
        let material = materials.map(|m| crate::paper_words::materials(d, m, &unmade)).filter(|m| !m.is_empty()).map(named);
        let sheet = match (design, id) {
            (Some(Some(design)), Some(id)) if sheets => Some(sheet_metal(design, d, id)),
            _ => None,
        };
        // The parameters of the design it documents; of this design, when it documents none.
        let parameters = match design {
            _ if !parameters => None,
            Some(Some(design)) => Some(design_parameters(design)),
            Some(None) => None,
            None => Some(design_parameters(s)),
        };
        Self { drawing: d, at, model_units: &s.doc.units, design, id, grams, material, sheet, file_name: file_name(s, d), parameters }
    }

    /// `answer` given the values, a mass in `unit`: in the drawing's own ([`own_mass`]) when a cell saves none.
    fn with<R>(&self, unit: Option<MassUnit>, answer: impl FnOnce(&Values) -> R) -> R {
        let marker = self.drawing.decimal_marker();
        let written = |grams| unit.map_or_else(|| own_mass(grams, self.drawing, self.model_units), |unit| format_mass(grams, unit));
        let mass = self.grams.map(|grams| marker.written(&written(grams)).into_owned());
        let component = match (self.design, self.id) {
            (Some(Some(design)), Some(id)) => documented(&design.doc, id, self.material.as_deref(), mass.as_deref(), self.sheet.as_ref())
                .map_or(Documented::Gone, Documented::Present),
            (Some(None), _) => Documented::Gone,
            _ => Documented::Nothing,
        };
        // What it says of itself as the drawing prints it: a default name in the drawing's language, as
        // the screen shows it (#19884), so an untitled design's Title cell reads "Sans titre" in French, and
        // SolidCraft's own materials and finishes too (#22084). A material its bodies have was named in `new`.
        let d = self.drawing;
        let printed = component.component().map(|c| {
            let material = c.metadata.text(solidcraft_doc::metadata::MATERIAL).filter(|_| c.material.is_none());
            let name = crate::paper_words::given_name(d.words_language(), c.name);
            (name, material.map(|m| crate::paper_words::material_name(d, m)), c.own_finish().map(|finish| crate::paper_words::finish(d, finish)))
        });
        let component = match (component, &printed) {
            (Documented::Present(c), Some((name, material, finish))) => {
                Documented::Present(Component { name, material: c.material.or(material.as_deref()), finish: finish.as_deref(), ..c })
            }
            (other, _) => other,
        };
        let parameters = self.parameters.as_deref().map(Vec::as_slice);
        let file_name = self.file_name.as_deref();
        answer(&Values {
            drawing: self.drawing,
            sheet: self.at,
            component,
            model_units: Some(self.model_units),
            file_name,
            answers: None,
            parameters,
        })
    }
}

/// The bodies of component `id` that keep drawing `d` from printing its mass: none in a drawing that prints as
/// saved.
fn unmade(tree: &mut Tree<'_>, d: &Drawing, id: u64) -> Unmade {
    if d.prints_as_saved { Unmade::default() } else { tree.unmade_in(id) }
}

/// The bodies with no material in what sheet `at` of `d` documents: why its mass, or its material too, is
/// empty.
pub(crate) fn unmade_on(s: &Session, tree: &mut Tree<'_>, d: &Drawing, at: usize) -> Unmade {
    let documents = d.sheets.get(at).and_then(|sheet| sheet.documents);
    let own = documents.filter(|documents| s.drawn(d, documents.source).is_ok_and(|design| std::ptr::eq(design, s)));
    own.map(|documents| unmade(tree, d, documents.component)).unwrap_or_default()
}

/// Component `id` of the design (0: the design itself) as a title block's fields read it, with
/// what the model says of it; none when the design has no such component.
fn documented<'a>(
    doc: &'a Document,
    id: u64,
    material: Option<&'a str>,
    mass: Option<&'a str>,
    sheet_metal: Option<&'a SheetMetal>,
) -> Option<Component<'a>> {
    if id == 0 {
        return Some(Component {
            name: &doc.name,
            metadata: &doc.metadata,
            properties: None,
            name_split: None,
            material,
            finish: None,
            mass,
            sheet_metal,
        });
    }
    let c = doc.components.iter().find(|c| c.id == id)?;
    Some(Component {
        name: &c.name,
        metadata: &c.metadata,
        properties: Some(&c.properties),
        name_split: c.name_split.as_ref(),
        material,
        finish: None,
        mass,
        sheet_metal,
    })
}

/// What the sheet metal bodies component `id` (0: the design) of `design` owns agree on, as
/// drawing `d` writes it ([`SheetMetal::of`], in the drawing's units). Its own bodies only, not
/// those of the components it places; its bodies that aren't sheet metal don't count.
fn sheet_metal(design: &Session, d: &Drawing, id: u64) -> SheetMetal {
    let state = design.model.state();
    let owners = design.doc.model_body_components(&state);
    let own: std::collections::HashSet<&str> =
        state.bodies.iter().zip(owners).filter(|(_, owner)| *owner == id).map(|(body, _)| body.name.as_str()).collect();
    let bodies: Vec<SheetBody> = state.surface_sheets.iter().filter(|sheet| own.contains(sheet.body.as_str())).map(sheet_body).collect();
    SheetMetal::of(&bodies, design.doc.drawing_units(d), d.decimal_marker())
}

/// A sheet metal body as a component's fields read it: its rule, thickness and K-factor; the
/// radius its bend table's bends share; and its flat's exact extent. The bends and the flat only
/// while the flat describes the body (`sheet.flat_pattern` refuses it otherwise).
fn sheet_body(sheet: &solidcraft_doc::SurfaceSheet) -> SheetBody<'_> {
    let described = sheet.flat_matches_body().is_ok();
    let radii: Vec<f64> = if described { sheet.bend_infos().iter().map(|bend| bend.radius).collect() } else { Vec::new() };
    let bend_radius = radii.first().copied().filter(|first| radii.iter().all(|r| (r - first).abs() <= EPS));
    let flat = described.then(|| {
        let outline = sheet.regions.iter().flat_map(|region| &region.outer.segs);
        let size = outline.fold(Aabb2::EMPTY, |b, seg| b.union(&seg.bounds())).size();
        [size.x, size.y]
    });
    SheetBody { rule: &sheet.rule, thickness: sheet.thickness, k_factor: sheet.k_factor, bend_radius, flat }
}

/// A mass in grams as drawing `d` writes it by itself (#19012): in pounds when its lengths are in inches or another
/// inch unit, else in kilograms. `model_units` are the lengths' of a drawing that follows its model. A drawing that
/// prints as it was saved keeps the kilograms it always had.
fn own_mass(grams: f64, d: &Drawing, model_units: &str) -> String {
    let lengths = match &d.units {
        Units::Fixed { unit } => unit.as_str(),
        Units::FollowModel => model_units,
    };
    if d.prints_as_saved || !matches!(lengths, "in" | "inch" | "ft" | "yd" | "mil") {
        return format_mass(grams, MassUnit::Kg);
    }
    let grams = if grams.is_finite() && grams > 0.0 { grams } else { 0.0 };
    format!("{:.2} lb", grams / 453.592_37)
}

/// A mass in grams as a cell shows it in `unit` .
fn format_mass(grams: f64, unit: MassUnit) -> String {
    let grams = if grams.is_finite() && grams > 0.0 { grams } else { 0.0 };
    match unit {
        MassUnit::Kg => format!("{:.2} kg", grams / 1000.0),
        MassUnit::G => format!("{grams:.1} g"),
        MassUnit::Auto if grams < 999.95 => format!("{grams:.1} g"),
        MassUnit::Auto => format!("{:.2} kg", grams / 1000.0),
        MassUnit::Both => format!("{grams:.1} g ({:.4} kg)", grams / 1000.0),
    }
}

/// `block`'s labels, built-in ones in the drawing's `language` ([`crate::paper_words`]), and its text
/// cells' values as `shown` gives them, measured in the drawing's lettering (`fonts`) where `layout`
/// places them. A label or a value at its start or end side sits by the language's direction
/// (#22084): at the right in Arabic or Hebrew.
///
/// Every text is there whole ([`fitted`]). In a drawing that prints `as_saved` a text that doesn't fit is what
/// it was in the release that saved it, cut with an ellipsis or over the cell below ([`value_as_saved`]).
pub fn lay(
    block: &TitleBlock,
    layout: &TitleBlockLayout,
    fonts: &PaperFonts,
    shown: &[CellText],
    language: &str,
    dates: DateFormat,
    as_saved: bool,
) -> Laid {
    lay_printed(block, layout, fonts, [shown, shown], language, dates, as_saved)
}

/// [`lay`] for a picture whose cells say something in place of what they print (a linked value's name): what they
/// say, then what they print, by which a date's format stands under it as it does on the sheet.
pub(crate) fn lay_printed(
    block: &TitleBlock,
    layout: &TitleBlockLayout,
    fonts: &PaperFonts,
    [shown, prints]: [&[CellText]; 2],
    language: &str,
    dates: DateFormat,
    as_saved: bool,
) -> Laid {
    let mut out = Laid::default();
    let right_to_left = right_to_left(language);
    let printed = |name: &str| prints.iter().find(|prints| prints.name == name).map(|prints| prints.text.as_str());
    for (cell, placed) in block.cells.iter().zip(&layout.cells) {
        let mut notes = Vec::new();
        let label = cell.label.as_ref().zip(placed.label_at);
        // A label has the width its value has below it: both are padded in from the cell's sides.
        let width = placed.value_box.size().x;
        let label =
            label.map(|(label, at)| (crate::paper_words::resolve(language, &label.text), label.cap_mm, label.align.on_paper(right_to_left), at));
        // Where the value goes: under the label's second row, when it has one.
        let mut value_box = placed.value_box;
        let label = label.map(|(words, cap_mm, side, at)| {
            // The layout's place is a left label's start: a centred or a right one is across that width.
            let across = match side {
                HAlign::Left => 0.0,
                HAlign::Centre => width / 2.0,
                HAlign::Right => width,
            };
            let at = at + Vec2::new(across, 0.0);
            if as_saved {
                return label_as_saved(&words, cap_mm, width, side, fonts, &mut notes).map(|lines| (CellLines::Plain(lines), at));
            }
            let (lines, up) = label_rows(&words, cap_mm, label_room(cell, value_box), side, fonts, &mut notes)?;
            let at = at + Vec2::new(0.0, up);
            value_box.max.y -= (lines.below(cap_mm) - up).max(0.0);
            Ok((lines, at))
        });
        let mut value = match (&cell.kind, shown.iter().find(|shown| shown.name == cell.name)) {
            (CellKind::Text(text), Some(value)) => {
                let says = value.styled.as_ref().map_or(Says::Plain(&value.text), Says::Styled);
                Some(value_lines(text, value_box, fonts, says, value.breaks, right_to_left, as_saved, &mut notes))
            }
            _ => None,
        };
        if let (false, CellKind::Text(text), Some(Ok((lines, at)))) = (as_saved, &cell.kind, &mut value)
            && text.fit.wrap
            && cell.label.as_ref().is_some_and(|label| label.cap_mm < SMALL_LABEL_MM)
        {
            // Rows that run down from the label start as far under it as a single one does in the rows beside theirs,
            // or halfway down the room they leave when that is less.
            let spare = at.y - lines.below(text.cap_mm) - value_box.min.y;
            at.y -= (spare / 2.0).clamp(0.0, UNDER_A_SMALL_LABEL_MM);
        }
        if let (CellKind::Text(text), Some(printed), Some(Ok((lines, at)))) = (&cell.kind, printed(&cell.name), &mut value)
            && text.date_format
            && shows_a_date(&text.content)
            && dates.stands_by(printed)
            && lines.widths().len() <= 1
            && let (text, start) = as_set(text, shown.iter().find(|shown| shown.name == cell.name), lines, value_box, *at)
            && let Some((hint, date_y)) = date_hint(dates, &text, value_box, start, right_to_left, fonts)
        {
            at.y = date_y;
            out.hints.push(hint);
        } else if let (false, CellKind::Text(text), Some(Ok(set))) = (as_saved, &cell.kind, &mut value) {
            let label = label.as_ref().and_then(|label| label.as_ref().ok()).zip(cell.label.as_ref()).map(|((lines, at), label)| {
                // Its own marks count; a g's or a y's tail, for which the padding allows, doesn't.
                // From its last row's baseline.
                let last = lines.below(label.cap_mm);
                at.y - last + ink(lines).map_or(0.0, |(low, _)| (low + last + label.cap_mm * DESCENDER_OF_CAP * 1.1).min(0.0))
            });
            // Without a label the value has the cell up to its own padding.
            let above = label.unwrap_or(value_box.max.y + PADDING_MM);
            clear_of_edges(set, text, [value_box.min.y - PADDING_MM, above], right_to_left, fonts);
        }
        for (is_label, text) in [(true, label), (false, value)] {
            let Some(text) = text else { continue };
            match Outcome::from(text) {
                Outcome::Set(text) => {
                    if is_label {
                        out.labels.push(out.texts.len());
                    }
                    out.texts.push(text);
                }
                Outcome::Pending => out.pending = true,
                Outcome::Refused(why) => notes.push(Note::Refused(why)),
            }
        }
        out.notes.extend(notes.into_iter().map(|note| (cell.name.clone(), note)));
    }
    out
}

/// A label under this height, in millimetres, is a small one: the built-in block's, not ISO 7200's, whose text stays
/// where it is.
const SMALL_LABEL_MM: f64 = 2.5;

/// How much further under a small label rows that run down from it start, in millimetres: with the padding, as far as
/// a single one in the middle of the built-in block's 10 mm rows.
const UNDER_A_SMALL_LABEL_MM: f64 = 1.2;

/// The width a label of `cell` has, and the room a second row of it may take: the value's, down to one row of its
/// smallest letters.
fn label_room(cell: &Cell, value_box: Aabb2) -> Vec2 {
    let room = value_box.size();
    Vec2::new(room.x, if matches!(cell.kind, CellKind::Text(_)) { room.y - LEAST_CAP_MM } else { 0.0 })
}

/// What a block's built-in labels are in one language ([`check_labels`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabelCheck {
    /// The cells whose label is too long there, by name, in the block's order.
    pub too_long: Vec<String>,
    /// How wide each labelled cell has to be for its label to stand on one row of the smallest letters.
    pub needs: Vec<(String, f64)>,
    /// A label waits for the search for a font to fall back to.
    pub pending: bool,
    /// No font on this computer has the language's letters: its labels aren't checked.
    pub refused: bool,
}

/// `block`'s built-in labels as a sheet in `language` prints them, `fonts` being that language's: which are too long
/// where `layout` has their cells, and how wide the cells would have to be. A label someone typed is the same in
/// every language and isn't in it.
pub fn check_labels(block: &TitleBlock, layout: &TitleBlockLayout, fonts: &PaperFonts, language: &str) -> LabelCheck {
    let mut out = LabelCheck::default();
    for (cell, placed) in block.cells.iter().zip(&layout.cells) {
        let Some(label) = cell.label.as_ref().filter(|label| label.text.message().is_some()) else { continue };
        let words = crate::paper_words::resolve(language, &label.text);
        let (side, mut notes) = (label.align.on_paper(right_to_left(language)), Vec::new());
        let cap_mm = label.cap_mm.min(LEAST_CAP_MM);
        let set = label_rows(&words, label.cap_mm, label_room(cell, placed.value_box), side, fonts, &mut notes)
            .and_then(|_| fonts.lines(&words, cap_mm, None, &TextStyle::default()));
        match Outcome::from(set) {
            Outcome::Set(lines) => {
                let padding = placed.rect.size().x - placed.value_box.size().x;
                out.needs.push((cell.name.clone(), widest(&lines.lines) + padding + 2.0 * EPS));
                if notes.contains(&Note::Fit(Warning::TooLong)) {
                    out.too_long.push(cell.name.clone());
                }
            }
            Outcome::Pending => out.pending = true,
            Outcome::Refused(_) => out.refused = true,
        }
    }
    out
}

/// The cells of `notes`, a picture's or a block's as measured, whose text is too long for them, their label's too:
/// each once, in the block's order.
pub fn too_long_of(notes: &[(String, Note)]) -> Vec<TooLong> {
    let mut out: Vec<TooLong> = Vec::new();
    for (cell, note) in notes {
        let cut = match note {
            Note::Fit(Warning::Clipped) => true,
            Note::Fit(Warning::TooLong) => false,
            _ => continue,
        };
        match out.iter_mut().find(|known| known.cell == *cell) {
            Some(known) => known.cut |= cut,
            None => out.push(TooLong { cell: cell.clone(), cut }),
        }
    }
    out
}

/// The cells of sheet `at` of `d` whose text is too long for them, as the sheet prints it: none without a block.
/// Fonts to fall back to are searched for here.
pub fn too_long_on(s: &Session, tree: &mut Tree<'_>, d: &Drawing, at: usize) -> Vec<TooLong> {
    let shown = shown(s, tree, d, at);
    d.sheets.get(at).map(|sheet| too_long_in(d, sheet, &shown)).unwrap_or_default()
}

/// The sheets of `d` that have cells whose text is too long, of `sheets` (every one printed when none are named),
/// in the drawing's order: each with its cells. What the window asks about before an export or a print.
pub fn too_long(s: &Session, d: &Drawing, sheets: Option<&dyn Fn(u64) -> bool>) -> Vec<(u64, Vec<TooLong>)> {
    let state = s.model.state();
    let mut tree = Tree::new(&s.doc, &state);
    let asked = |sheet: &Sheet| sheets.map_or(!sheet.excluded.print, |asked| asked(sheet.id));
    let asked = d.sheets.iter().enumerate().filter(|(_, sheet)| asked(sheet));
    asked.map(|(at, sheet)| (sheet.id, too_long_on(s, &mut tree, d, at))).filter(|(_, cells)| !cells.is_empty()).collect()
}

/// [`too_long_on`] for `sheet` of `d` with its cells' text as `shown` gives it.
pub(crate) fn too_long_in(d: &Drawing, sheet: &Sheet, shown: &[CellText]) -> Vec<TooLong> {
    // A block with no layout is a drawing's own error, which `Drawing::validate` names.
    let Some((block, placed)) = sheet.title_block.as_ref().zip(d.sheet_title_block_layout(sheet).ok().flatten()) else { return Vec::new() };
    lay(block, &placed, &PaperFonts::new(&d.font, &d.language, true), shown, &d.language, d.dates, d.prints_as_saved).too_long()
}

/// Whether `content` shows a revision's date.
fn shows_a_date(content: &Content) -> bool {
    content.0.iter().any(|part| matches!(part, Part::Field { source: Source::Revision, key, .. } if key == "date"))
}

/// A date format's hint's cap height, in millimetres: ISO 3098-0's smallest lettering, near enough.
const HINT_CAP_MM: f64 = 1.75;

/// Its colour: a grey that a black and white print still shows. An export in black prints it black.
const HINT_INK: Rgb = Rgb([0x73, 0x73, 0x73]);

/// The room between a date and its hint, in millimetres: this much where the cell has it, and no less
/// than [`HINT_LEAST_GAP_MM`].
const HINT_GAP_MM: f64 = 0.7;
const HINT_LEAST_GAP_MM: f64 = 0.5;

/// How far a hint stands into the padding under its cell's text, in millimetres: in the built-in block that leaves as
/// much between the label and the date as between the date and the hint, and between the hint and the line.
const HINT_DROP_MM: f64 = 0.3;

/// The cell `text` with the size and side its value has where styled content gives it its own, and where a line at
/// that side starts in `value_box`: so what stands under a date goes with it. `at` is where the value starts.
fn as_set(text: &TextCell, shown: Option<&CellText>, lines: &CellLines, value_box: Aabb2, at: Vec2) -> (TextCell, Vec2) {
    let mut text = text.clone();
    let CellLines::Styled(set) = lines else { return (text, at) };
    text.cap_mm = set.first_cap;
    let own = shown.and_then(|shown| shown.styled.as_ref()).and_then(|rich| rich.paragraphs.first()).and_then(|paragraph| paragraph.align);
    let Some(own) = own else { return (text, at) };
    let x = match own {
        TextAlign::Left => value_box.min.x,
        TextAlign::Center => value_box.center().x,
        TextAlign::Right => value_box.max.x,
    };
    text.align = match own {
        TextAlign::Left => CellAlign::Left,
        TextAlign::Center => CellAlign::Centre,
        TextAlign::Right => CellAlign::Right,
    };
    (text, Vec2::new(x, at.y))
}

/// The drawing's date format as its pattern (`DD/MM/YYYY`), small under the date of a cell that shows a
/// revision's (#22084), so whoever fills the cell in or reads it knows which format the drawing writes:
/// its line with where it starts, and the baseline the date moves to, the two centred in `value_box`
/// together, the hint [`HINT_DROP_MM`] further down. It prints and exports as the cell's other text.
///
/// `at` is where the date's own line starts, and the hint starts at the same side. A cell too low or too
/// narrow for both has no hint, and its date stays where it was. Nor is there one for
/// [`DateFormat::Computer`], whose dates are in no one format, nor (as the caller asks) under a date that
/// isn't written in the format ([`DateFormat::stands_by`]).
fn date_hint(
    dates: DateFormat,
    text: &TextCell,
    value_box: Aabb2,
    at: Vec2,
    right_to_left: bool,
    fonts: &PaperFonts,
) -> Option<((PaperLines, Vec2), f64)> {
    let room = value_box.size();
    let gap = (room.y - text.cap_mm - HINT_CAP_MM).min(HINT_GAP_MM);
    if text.fit.wrap || gap < HINT_LEAST_GAP_MM - EPS {
        return None;
    }
    let style = TextStyle { align: text_align(text.align.on_paper(right_to_left)), ..TextStyle::default() };
    let lines = fonts.lines(dates.pattern()?, HINT_CAP_MM, None, &style).ok().filter(|lines| widest(&lines.lines) <= room.x + EPS)?;
    let hint_y = value_box.center().y - (text.cap_mm + gap + HINT_CAP_MM) / 2.0;
    Some(((lines, Vec2::new(at.x, hint_y - HINT_DROP_MM)), hint_y + HINT_CAP_MM + gap))
}

/// The least a value is shrunk to fit its box's width, as a part of its cap height.
const MIN_SHRINK: f64 = 0.4;

/// The least cap height a value is shrunk to, in millimetres (#25953): the smallest lettering for a
/// title block's entries (ASME Y14.2, ISO 3098-0). A cell whose own size is smaller isn't shrunk.
const MIN_CAP_MM: f64 = 2.5;

/// What stands for the characters a clipped value leaves off.
pub(crate) const ELLIPSIS: &str = "...";

/// The least cap height a value set at `cap_mm` is shrunk to: [`MIN_CAP_MM`], or `cap_mm` when
/// that is smaller, and never less than [`MIN_SHRINK`] of `cap_mm`.
fn least_cap(cap_mm: f64) -> f64 {
    cap_mm.min(MIN_CAP_MM).max(cap_mm * MIN_SHRINK)
}

/// What a cell's value says, plain or styled.
#[derive(Clone, Copy)]
enum Says<'a> {
    Plain(&'a str),
    Styled(&'a Rich<String>),
}

/// How far apart plain lines stand, as a part of their cap height.
const PITCH_OF_CAP: f64 = 1.6;

/// A value's lines, measured.
#[derive(Debug)]
enum CellLines {
    Plain(PaperLines),
    Styled(PaperRichLines),
}

impl CellLines {
    fn widths(&self) -> &[(String, f64)] {
        match self {
            CellLines::Plain(lines) => &lines.lines,
            CellLines::Styled(lines) => &lines.lines,
        }
    }

    /// The widest of them, in millimetres.
    fn widest(&self) -> f64 {
        widest(self.widths())
    }

    /// How far apart they stand, in millimetres, set at the cap height `cap`: styled ones on average, and a
    /// single styled one as far as plain ones of that height.
    fn pitch(&self, cap: f64) -> f64 {
        match self {
            CellLines::Plain(lines) => lines.pitch,
            CellLines::Styled(lines) if lines.drop > 0.0 => lines.drop / lines.lines.len().saturating_sub(1).max(1) as f64,
            CellLines::Styled(_) => cap * PITCH_OF_CAP,
        }
    }

    /// From the first one's baseline down to the last one's, in millimetres, set at the cap height `cap`.
    fn below(&self, cap: f64) -> f64 {
        self.pitch(cap) * self.widths().len().saturating_sub(1) as f64
    }

    /// Set on paper with the first one's baseline from `at`: none when they draw nothing.
    fn set(&self, at: Vec2) -> Option<Set> {
        match self {
            CellLines::Plain(lines) => lines.set(at, 0.0).ok().flatten().map(|(runs, fonts)| Set { runs, fonts, ..Set::default() }),
            CellLines::Styled(lines) => {
                lines.set(at, 0.0).ok().flatten().map(|set| Set { runs: set.runs, fonts: set.fonts, strokes: set.strokes, ..Set::default() })
            }
        }
    }

    /// Where they go in `value_box` for a text `cap_mm` high, by the cell text rule ([`place_lines`]):
    /// styled lines by their first line's own capitals and how far apart they stand. Measured at `at_cap`,
    /// less when they were set smaller to fit, they start where the text's own size puts them.
    fn place(&self, value_box: Aabb2, cap_mm: f64, at_cap: f64, align: HAlign, wrap: bool) -> Result<(Vec2, Option<Warning>), SketchError> {
        let cap = match self {
            CellLines::Plain(_) => cap_mm,
            CellLines::Styled(lines) => lines.first_cap * cap_mm / at_cap,
        };
        place_lines(value_box, self.widths().len(), cap, self.pitch(at_cap), align, wrap).map_err(|e| SketchError::Invalid(e.to_string()))
    }
}

impl Says<'_> {
    /// It at the cap height `cap` in a cell whose own is `own`: styled, its runs' own sizes change in the
    /// same proportion, and a paragraph with its own alignment lines up in the cell, `width` wide.
    fn lines(self, fonts: &PaperFonts, own: f64, cap: f64, wrap: Option<f64>, width: f64, style: &TextStyle) -> Result<CellLines, SketchError> {
        match self {
            Says::Plain(text) => fonts.lines(text, cap, wrap, style).map(CellLines::Plain),
            Says::Styled(rich) => {
                // Styled cells are new with the line breaks by script, so none was ever drawn without them.
                let style = TextStyle { breaks: LineBreaks::ByScript, ..style.clone() };
                let scaled;
                let rich = if cap == own {
                    rich
                } else {
                    scaled = rich.scaled(cap / own);
                    &scaled
                };
                fonts.rich_lines_in_box(rich, cap, wrap, width, &style).map(CellLines::Styled)
            }
        }
    }

    /// [`Says::lines`] broken to rows at most `wrap` wide, between words and between the characters of Japanese
    /// and Chinese, which have no spaces.
    fn rows(self, fonts: &PaperFonts, own: f64, cap: f64, wrap: f64, width: f64, style: &TextStyle) -> Result<CellLines, SketchError> {
        self.lines(fonts, own, cap, Some(wrap), width, &TextStyle { breaks: LineBreaks::ByScript, ..style.clone() })
    }

    fn char_count(self) -> usize {
        match self {
            Says::Plain(text) => text.chars().count(),
            Says::Styled(rich) => rich.char_count(),
        }
    }

    fn text(self) -> String {
        match self {
            Says::Plain(text) => text.to_string(),
            Says::Styled(rich) => rich.text(),
        }
    }
}

/// The smallest letters a title block's text is set in before it is too long for its cell, in millimetres:
/// ISO 3098-0's smallest lettering, the built-in block's labels.
const LEAST_CAP_MM: f64 = 1.8;

/// The smallest letters of all: the longest text a cell takes, 4096 characters, still fits the smallest cell.
const FLOOR_CAP_MM: f64 = 0.02;

/// `value`'s lines in `value_box`, as `fonts` sets them, by the cell text rule, and where the first starts: at
/// the cell's own size where that fits, else as [`fitted`] sets it. A value at its start or end side sits by
/// the drawing's direction, `right_to_left`. Its plain text breaks by its script, but in a drawing that prints as it
/// was saved, where it breaks as `breaks` says. A drawing that prints `as_saved` has [`value_as_saved`]'s.
#[expect(clippy::too_many_arguments, reason = "a cell's text with what its drawing says of it")]
fn value_lines(
    text: &TextCell,
    value_box: Aabb2,
    fonts: &PaperFonts,
    value: Says,
    breaks: LineBreaks,
    right_to_left: bool,
    as_saved: bool,
    notes: &mut Vec<Note>,
) -> Result<(CellLines, Vec2), SketchError> {
    let side = text.align.on_paper(right_to_left);
    let style = TextStyle { align: text_align(side), breaks, ..TextStyle::default() };
    if as_saved {
        return value_as_saved(text, value_box, fonts, value, side, &style, notes);
    }
    notes.extend(text.fit.warn_chars(&value.text()).map(Note::Fit));
    fitted(value_box, fonts, value, text.cap_mm, text.fit.wrap, side, &style, notes)
}

/// `value` whole in `value_box` (#22084), as any text of a title block that is too large for its cell: in the
/// largest letters that fit, at most `cap_mm` high, on one row, or broken between words, and between Chinese or
/// Japanese characters ([`Says::rows`]), on as many as the box is high for, which in a row of the built-in
/// block is two. `wrap`: its rows run down from the box's top
/// however few they are; else a single one stands in the middle. Smaller than `cap_mm`, `notes` says so
/// ([`Warning::Width`]). Where it doesn't fit at [`LEAST_CAP_MM`] either, the letters get smaller until it
/// does, as a text cut short could be read as all there is, and `notes` says that it is too long
/// ([`Warning::TooLong`]).
#[expect(clippy::too_many_arguments, reason = "a text's cell and its style, from its two callers")]
fn fitted(
    value_box: Aabb2,
    fonts: &PaperFonts,
    value: Says,
    cap_mm: f64,
    wrap: bool,
    side: HAlign,
    style: &TextStyle,
    notes: &mut Vec<Note>,
) -> Result<(CellLines, Vec2), SketchError> {
    let width = value_box.size().x;
    let place = |lines: &CellLines, cap: f64, wrap: bool| lines.place(value_box, cap, cap, side, wrap);
    // As typed, on its own rows alone: none when that is too wide or too high.
    let on_its_rows = |cap: f64| -> Result<Option<(CellLines, Vec2)>, SketchError> {
        let lines = value.lines(fonts, cap_mm, cap, None, width, style)?;
        let (at, height) = place(&lines, cap, wrap)?;
        Ok((lines.widest() <= width + EPS && height.is_none()).then_some((lines, at)))
    };
    let broken = |cap: f64| -> Result<Option<(CellLines, Vec2)>, SketchError> {
        let lines = value.rows(fonts, cap_mm, cap, width, width, style)?;
        let (at, height) = place(&lines, cap, wrap || lines.widths().len() > 1)?;
        Ok((lines.widest() <= width + EPS && height.is_none()).then_some((lines, at)))
    };
    let whole = if wrap { broken(cap_mm)? } else { on_its_rows(cap_mm)? };
    if let Some(set) = whole {
        return Ok(set);
    }
    // One row, in letters as large as its width lets them be.
    let own = value.lines(fonts, cap_mm, cap_mm, None, width, style)?;
    let one = (cap_mm * width / own.widest().max(EPS) * (1.0 - 1e-9)).min(cap_mm);
    let least = LEAST_CAP_MM.min(cap_mm);
    // The largest between `low`, which may not fit itself, and `high`, which doesn't, with its rows.
    let largest = |mut low: f64, mut high: f64| -> Result<Option<(f64, (CellLines, Vec2))>, SketchError> {
        let Some(set) = broken(low)? else { return Ok(None) };
        let mut best = (low, set);
        for _ in 0..FIT_TRIES {
            let middle = (low + high) / 2.0;
            match broken(middle)? {
                Some(set) => (low, best) = (middle, (middle, set)),
                None => high = middle,
            }
        }
        Ok(Some(best))
    };
    let rows = largest(least, cap_mm)?;
    let one_row = if one >= least { on_its_rows(one)? } else { None };
    notes.push(Note::Fit(Warning::Width));
    match (one_row, rows) {
        // On one row unless two let the letters be larger.
        (Some(set), Some((cap, _))) if one >= cap => return Ok(set),
        (Some(set), None) | (None, Some((_, set))) | (Some(_), Some((_, set))) => return Ok(set),
        (None, None) => {}
    }
    notes.push(Note::Fit(Warning::TooLong));
    // Letters this size would fill the box, rows and all, and a quarter more: none larger fit, and the largest
    // that do are seldom under half of it, however long the text is.
    // The length is that of its rows end to end, which have one space for each run of them.
    let end_to_end = value.rows(fonts, cap_mm, cap_mm, ONE_ROW_MM, width, style)?;
    let (long, pitch) = (end_to_end.widths().iter().map(|(_, wide)| wide).sum::<f64>().max(EPS) / cap_mm, own.pitch(cap_mm) / cap_mm);
    let filled = (width * pitch + ((width * pitch).det_powi(2) + 4.0 * pitch * long * width * value_box.size().y).sqrt()) / (2.0 * pitch * long);
    let mut high = (filled * 1.25).min(least);
    let rows = loop {
        let low = (high / 2.0).max(FLOOR_CAP_MM.min(high));
        match largest(low, high)? {
            None if low > FLOOR_CAP_MM => high = low,
            rows => break rows,
        }
    };
    match (on_its_rows(one.min(least))?, rows) {
        (Some(set), Some((cap, _))) if one >= cap => Ok(set),
        (_, Some((_, set))) | (Some(set), None) => Ok(set),
        // Nothing sets it that small: it stands as it is, and is too long.
        (None, None) => {
            let lines = value.rows(fonts, cap_mm, FLOOR_CAP_MM, width, width, style)?;
            let (at, _) = place(&lines, FLOOR_CAP_MM, true)?;
            Ok((lines, at))
        }
    }
}

/// A width no text reaches, in millimetres: a paragraph stays on one row.
const ONE_ROW_MM: f64 = 1e9;

/// How many sizes [`fitted`] tries between the largest that fits and the smallest that doesn't: the last is
/// less than 0.01 mm from it.
const FIT_TRIES: u32 = 9;

/// A label's rows at `cap_mm`, by the rule a value's text has ([`fitted`]), in `room`: its cell's width, and what
/// a second row may take under the first. Also how much higher than a label's the first row stands: two rows of
/// smaller letters start where the label's capitals would.
fn label_rows(text: &str, cap_mm: f64, room: Vec2, side: HAlign, fonts: &PaperFonts, notes: &mut Vec<Note>) -> Result<(CellLines, f64), SketchError> {
    let style = TextStyle { align: text_align(side), ..TextStyle::default() };
    // The box its rows fill, down from the top of its capitals. A second row takes the value's room, so it is
    // there only when one of the smallest letters doesn't do.
    let rows = |high: f64| Aabb2 { min: Vec2::ZERO, max: Vec2::new(room.x, cap_mm + high) };
    let mut said = Vec::new();
    let mut set = (fitted(rows(0.0), fonts, Says::Plain(text), cap_mm, true, side, &style, &mut said)?.0, 0.0);
    if said.contains(&Note::Fit(Warning::TooLong)) && room.y > 0.0 {
        said.clear();
        let (lines, at) = fitted(rows(room.y), fonts, Says::Plain(text), cap_mm, true, side, &style, &mut said)?;
        let up = if lines.widths().len() > 1 { at.y - room.y } else { 0.0 };
        set = (lines, up);
    }
    notes.append(&mut said);
    Ok(set)
}

/// `value` as a release before #22084 set it, for a drawing that prints as it was saved. A line wider than the
/// box is set smaller, down to [`least_cap`] of the cell's cap height. Past that, a value that stays on one line
/// breaks between words onto more lines when they fit the box ([`broken_to_fit`]); otherwise it is clipped to the
/// box with [`ELLIPSIS`] (its first baseline stays where the cell's own size puts it). A value set smaller or
/// clipped is added to `notes` as [`Warning::Width`], and a clipped one as [`Warning::Clipped`] too. What else
/// doesn't fit is shown whole and added to `notes`.
fn value_as_saved(
    text: &TextCell,
    value_box: Aabb2,
    fonts: &PaperFonts,
    value: Says,
    side: HAlign,
    style: &TextStyle,
    notes: &mut Vec<Note>,
) -> Result<(CellLines, Vec2), SketchError> {
    let width = value_box.size().x;
    let wrap = text.fit.wrap.then_some(width);
    let mut cap = text.cap_mm;
    let mut lines = value.lines(fonts, cap, cap, wrap, width, style)?;
    notes.extend(text.fit.warn_chars(&value.text()).map(Note::Fit));
    if lines.widest() > width + EPS {
        cap = (cap * width / lines.widest() * (1.0 - 1e-9)).max(least_cap(cap));
        lines = value.lines(fonts, text.cap_mm, cap, wrap, width, style)?;
        if lines.widest() > width + EPS
            && !text.fit.wrap
            && let Some((broken, broken_cap, at)) = broken_to_fit(text, value_box, fonts, value, side, style)?
        {
            if broken_cap < text.cap_mm - EPS {
                notes.push(Note::Fit(Warning::Width));
            }
            return Ok((broken, at));
        }
        notes.push(Note::Fit(Warning::Width));
        if lines.widest() > width + EPS {
            lines = clipped(value, text.cap_mm, cap, wrap, width, fonts, style)?;
            notes.push(Note::Fit(Warning::Clipped));
        }
    }
    let (at, height) = lines.place(value_box, text.cap_mm, cap, side, text.fit.wrap)?;
    notes.extend(height.map(Note::Fit));
    Ok((lines, at))
}

/// The room given to a value's letters that would touch its label or the line under its cell, in millimetres.
const CLEAR_MM: f64 = 0.25;

/// How far the letters of `lines` reach below and above the first line's baseline, in millimetres; none
/// when they draw nothing.
fn ink(lines: &CellLines) -> Option<(f64, f64)> {
    let Set { runs, fonts, .. } = lines.set(Vec2::ZERO)?;
    let mut reach: Option<(f64, f64)> = None;
    for run in &runs {
        let Some(font) = font_in(&fonts, &run.font) else { continue };
        for placed in &run.glyphs {
            let Some(glyph) = font.glyphs.get(&placed.id) else { continue };
            for seg in glyph.outline.iter().flat_map(|outline| &outline.segs) {
                let bounds = seg.bounds();
                let at = |y: f64| run.origin.y + placed.rise + y * run.scale;
                let (low, high) = reach.unwrap_or((f64::INFINITY, f64::NEG_INFINITY));
                reach = Some((low.min(at(bounds.min.y)), high.max(at(bounds.max.y))));
            }
        }
    }
    reach
}

/// Keeps a value's letters clear of its label above and the line below, whose heights are `edges`
/// (#22084): text whose marks reach further than a capital's height, as Devanagari's and Arabic's do, is
/// moved up or down as little as clears both, and set smaller, on the same lines, when no place does.
/// Never smaller than a value of its kind may be: past that it stands in the middle. Letters that touch
/// neither stay where the cell text rule puts them. Styled text, whose runs have sizes of their own, is only
/// moved.
fn clear_of_edges((lines, at): &mut (CellLines, Vec2), text: &TextCell, edges: [f64; 2], right_to_left: bool, fonts: &PaperFonts) {
    let Some((low, high)) = ink(lines) else { return };
    if at.y + low >= edges[0] - EPS && at.y + high <= edges[1] + EPS {
        return;
    }
    let [below, above] = [edges[0] + CLEAR_MM, edges[1] - CLEAR_MM];
    let mut reach = (low, high);
    if let CellLines::Plain(set) = &*lines
        && high - low > above - below
    {
        let style = TextStyle { align: text_align(text.align.on_paper(right_to_left)), ..TextStyle::default() };
        // The size they are set at now, which their pitch follows.
        let Ok(own) = fonts.lines("", text.cap_mm, None, &style) else { return };
        let run_cap = text.cap_mm * set.pitch / own.pitch;
        let least = run_cap.min(LEAST_CAP_MM);
        let cap = (run_cap * (above - below) / (high - low) * (1.0 - 1e-9)).max(least);
        let whole: Vec<&str> = set.lines.iter().map(|(line, _)| line.as_str()).collect();
        // The words were set a moment ago: should a smaller size of them not be, they stay as they are.
        let Some((smaller, now)) =
            fonts.lines(&whole.join("\n"), cap, None, &style).ok().map(CellLines::Plain).and_then(|set| ink(&set).map(|now| (set, now)))
        else {
            return;
        };
        (*lines, reach) = (smaller, now);
    }
    let (low, high) = reach;
    at.y = if high - low <= above - below { at.y.clamp(below - low, above - high) } else { (below + above - low - high) / 2.0 };
}

/// How lines stand on `side`'s anchor: from it at the left, round it in the middle, up to it at the right.
fn text_align(side: HAlign) -> TextAlign {
    match side {
        HAlign::Left => TextAlign::Left,
        HAlign::Centre => TextAlign::Center,
        HAlign::Right => TextAlign::Right,
    }
}

/// The widest of `lines`, in millimetres.
fn widest(lines: &[(String, f64)]) -> f64 {
    lines.iter().map(|(_, w)| *w).fold(0.0, f64::max)
}

/// `value` at `cap`, in a cell whose own cap height is `own`, with the most of its characters that fit
/// `width`, then [`ELLIPSIS`]; nothing at all when not even the ellipsis fits.
fn clipped(value: Says, own: f64, cap: f64, wrap: Option<f64>, width: f64, fonts: &PaperFonts, style: &TextStyle) -> Result<CellLines, SketchError> {
    let with = |kept: usize, end: &str| match value {
        Says::Plain(text) => {
            let cut: String = text.chars().take(kept).chain(end.chars()).collect();
            Says::Plain(&cut).lines(fonts, own, cap, wrap, width, style)
        }
        Says::Styled(rich) => Says::Styled(&rich.cut(kept, end)).lines(fonts, own, cap, wrap, width, style),
    };
    let (mut fits, mut over) = (None, value.char_count());
    let mut low = 0;
    while low < over {
        let mid = low + (over - low).div_ceil(2);
        let tried = with(mid, ELLIPSIS)?;
        if tried.widest() > width + EPS {
            over = mid - 1;
        } else {
            low = mid;
            fits = Some(tried);
        }
    }
    let lines = match fits {
        Some(lines) => lines,
        None => with(0, ELLIPSIS)?,
    };
    if lines.widest() > width + EPS {
        // Not even the ellipsis fits: the text draws nothing, and the notes say so.
        return with(0, "");
    }
    Ok(lines)
}

/// A label's one line at `cap_mm`, no wider than `width` (#24621), in a drawing that prints as it was saved, by
/// the rule a value's line has there:
/// set smaller down to [`least_cap`], and past that clipped with [`ELLIPSIS`], so no ink reaches
/// past the cell. Either is added to `notes` as [`Warning::Width`], a clipped one as
/// [`Warning::Clipped`] too.
fn label_as_saved(text: &str, cap_mm: f64, width: f64, side: HAlign, fonts: &PaperFonts, notes: &mut Vec<Note>) -> Result<PaperLines, SketchError> {
    let style = TextStyle { align: text_align(side), ..TextStyle::default() };
    let mut lines = fonts.lines(text, cap_mm, None, &style)?;
    if widest(&lines.lines) > width + EPS {
        notes.push(Note::Fit(Warning::Width));
        let cap = (cap_mm * width / widest(&lines.lines) * (1.0 - 1e-9)).max(least_cap(cap_mm));
        lines = fonts.lines(text, cap, None, &style)?;
        if widest(&lines.lines) > width + EPS {
            if let CellLines::Plain(cut) = clipped(Says::Plain(text), cap_mm, cap, None, width, fonts, &style)? {
                lines = cut;
            }
            notes.push(Note::Fit(Warning::Clipped));
        }
    }
    Ok(lines)
}

/// The most sizes [`broken_to_fit`] tries between a cell's own cap height and its least.
const BREAK_TRIES: f64 = 32.0;

/// `value` broken between words onto lines that fit `value_box`'s width and height, running down
/// from its top, at the largest cap height that fits from the cell's own down to [`least_cap`] of
/// it (in steps of at least 0.25 mm): its lines, that cap height and where the first starts. `None`
/// when no size fits, as for one word wider than the box or a box too short for a second line.
fn broken_to_fit(
    text: &TextCell,
    value_box: Aabb2,
    fonts: &PaperFonts,
    value: Says,
    side: HAlign,
    style: &TextStyle,
) -> Result<Option<(CellLines, f64, Vec2)>, SketchError> {
    let width = value_box.size().x;
    let least = least_cap(text.cap_mm);
    let step = ((text.cap_mm - least) / BREAK_TRIES).max(0.25);
    let mut cap = text.cap_mm;
    loop {
        let lines = value.lines(fonts, text.cap_mm, cap, Some(width), width, style)?;
        if lines.widths().iter().all(|(_, w)| *w <= width + EPS) {
            let (at, height) = lines.place(value_box, cap, cap, side, true)?;
            if height.is_none() {
                return Ok(Some((lines, cap, at)));
            }
        }
        // `max` keeps `least` when the step leaves no number, so this always ends.
        if cap.is_nan() || cap <= least {
            return Ok(None);
        }
        cap = (cap - step).max(least);
    }
}

/// The frame's labels on `sheet` ([`SheetLayout::frame_labels`]: the zone letters and numbers and the
/// sheet's size), each as one line in the drawing's lettering (`fonts`), centred or left on its place.
/// A label no font can set is left off and goes unnoted: the frame's text is never a reason to refuse
/// a sheet.
pub fn lay_frame(sheet: &SheetLayout, fonts: &PaperFonts) -> Laid {
    let mut out = Laid::default();
    for label in sheet.frame_labels() {
        let align = match label.align {
            LabelAlign::Centre => TextAlign::Center,
            LabelAlign::Left => TextAlign::Left,
        };
        let style = TextStyle { align, ..TextStyle::default() };
        // The anchor is the first baseline's start: the capitals are centred on the label's place.
        let at = Vec2::new(label.at.x, label.at.y - label.cap_mm / 2.0);
        match Outcome::from(fonts.lines(&label.text, label.cap_mm, None, &style).map(|lines| (CellLines::Plain(lines), at))) {
            Outcome::Set(text) => out.texts.push(text),
            Outcome::Pending => out.pending = true,
            Outcome::Refused(_) => {}
        }
    }
    out
}

impl Laid {
    /// The cells whose text is too long for them ([`too_long_of`]).
    pub fn too_long(&self) -> Vec<TooLong> {
        too_long_of(&self.notes)
    }

    /// The measured text set on paper, upright. Measuring admitted the font and found every glyph,
    /// so what was measured is set.
    pub fn set(&self) -> Set {
        let mut out = Set { too_long: self.too_long(), ..Set::default() };
        for (index, (lines, at)) in self.texts.iter().enumerate() {
            if let Some(set) = lines.set(*at) {
                let first = out.runs.len();
                out.runs.extend(set.runs);
                if self.labels.contains(&index) {
                    out.labels.extend(first..out.runs.len());
                }
                out.fonts.extend(set.fonts);
                out.strokes.extend(set.strokes);
            }
        }
        for (lines, at) in &self.hints {
            if let Ok(Some((runs, fonts))) = lines.set(*at, 0.0) {
                out.runs.extend(runs.into_iter().map(|run| TextRun { ink: Some(HINT_INK), ..run }));
                out.fonts.extend(fonts);
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "title_block_text_tests.rs"]
mod tests;
