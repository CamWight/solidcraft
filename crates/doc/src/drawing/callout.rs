//! A callout on a sheet (#36468): a note whose text the model gives, by the feature it names: a hole's
//! callout ([`super::hole_callout`]) or a chamfer's note ([`super::chamfer_note`]).
//!
//! - It is a [`Note`](super::note::Note) with a [`Callout`], so its place, its leaders, its height and
//!   its alignment are a note's. `content` is the text it last had, kept for when the feature is gone.
//! - It saves which feature it reads, never the numbers. It is read with the note
//!   ([`Document::resolve_notes`]), on the model of the note's view: its text and how it stands come from
//!   one [`Reading`]. A hole or chamfer that is gone, or that can't be read, is not moved to another one.
//! - Its **text** is typed round what the model says. It is saved as a note's content is ([`RichContent`]), with
//!   its styles, and what the model says is a field of source `callout`: the whole of it, or one [`Piece`] of it. A text with
//!   none is shown as it is, and the callout is then overridden, as a dimension with typed text is. A command can take it as
//!   one string: `{callout}` stands for the whole, a piece's name in braces for the piece, and `{{` and `}}` are
//!   a brace each ([`read_text`]), as a dimension's text reads `{value}`. It can have the fields of
//!   its sheet a note has ([`Callout::sheet_fields`]) too, which whoever shows it reads.
//! - A piece the hole no longer has leaves no gap: the round brackets directly round it, one space beside it
//!   and its line when nothing else is on it go with it ([`Callout::text`]).
//! - Its numbers are in the drawing's length unit and its words in the drawing's language, as a
//!   dimension's are; its decimals are its own when it sets them, else the drawing's drafting profile's.
//! - Reading a hole looks through the model, so what a model was found to say is kept with that model
//!   ([`Kept`]): a pointer that moves a new callout about asks many times and reads once.

use std::collections::BTreeMap;
use std::hash::{Hash as _, Hasher as _};
use std::sync::{Arc, Mutex, Weak};

use serde::{Deserialize, Serialize};
use solidcraft_geom::cell::{Content, Format, Part, Source as FieldSource};
use solidcraft_sketch::{Paragraph, Rich};

use super::chamfer_note::{self, ChamferNote, ChamferRef};
use super::dimension::{DimensionTolerance, MAX_DECIMALS, MAX_TEXT_BYTES, ModelEdge, Status, read_template, tolerance_text};
use super::hole_callout::{self, CountPlace, HoleCallout, HoleRef, Pieces, TextStyle};
use super::note::{LeaderText, above_the_line};
use super::require;
use super::rich_content::RichContent;
use crate::tolerance::ToleranceText;
use crate::{DocError, Document, Model, ModelState, Result};

/// What stands in a callout's text for what the model says.
pub const CALLOUT_TOKEN: &str = "{callout}";
/// The name each [`Piece`] has in braces, in the order of [`PIECES`]. The whole has the callout's own.
const TOKENS: [&str; 9] = ["callout", "without_quantity", "quantity", "size", "drill_diameter", "tolerance", "depth", "drill", "top"];

/// Stands for a piece that says nothing until the text round it is closed up. No text has it: a callout's
/// text has no control character but a line break.
const GAP: char = '\u{1}';

/// What a field of a callout's text shows of the model: all of it or one part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// The whole text, with how many it describes before it.
    All,
    /// The whole text but how many.
    WithoutQuantity,
    /// How many holes read alike, or how many edges the chamfer cuts, when more than one.
    Quantity,
    /// What the hole is called by, its thread or without one its diameter; or the chamfer's size. A text typed round it
    /// still says a size when the hole gets a thread or loses it.
    Size,
    /// The diameter drilled for a thread. A hole without a thread has none beside its [`Piece::Size`]. The whole text
    /// never has it.
    DrillDiameter,
    /// The tolerance the model's own annotations give the diameter. The whole text never has it.
    Tolerance,
    /// How deep the hole or its thread goes.
    Depth,
    /// The drill under a thread shorter than its hole.
    Drill,
    /// The counterbore or the countersink.
    Top,
}

/// The pieces, each with the key its field is saved under.
const PIECES: [(Piece, &str); 9] = [
    (Piece::All, "all"),
    (Piece::WithoutQuantity, "without_quantity"),
    (Piece::Quantity, "quantity"),
    (Piece::Size, "size"),
    (Piece::DrillDiameter, "drill_diameter"),
    (Piece::Tolerance, "tolerance"),
    (Piece::Depth, "depth"),
    (Piece::Drill, "drill"),
    (Piece::Top, "top"),
];

impl Piece {
    /// The key its field is saved under.
    pub fn key(self) -> &'static str {
        PIECES.iter().find(|(one, _)| *one == self).map_or("all", |(_, key)| key)
    }

    /// Its field in a callout's text.
    pub fn part(self) -> Part {
        Part::Field { source: FieldSource::Callout, key: self.key().to_owned(), format: Format::default() }
    }

    /// The piece `part` is the field of; none for typed text and any other field.
    pub fn of(part: &Part) -> Option<Piece> {
        let Part::Field { source: FieldSource::Callout, key, .. } = part else { return None };
        PIECES.iter().find(|(_, one)| one == key).map(|(piece, _)| *piece)
    }

    /// Whether a callout of `kind` has it: a chamfer's size is all it has beside the quantity.
    fn is_of(self, kind: CalloutKind) -> bool {
        kind == CalloutKind::Hole || matches!(self, Piece::All | Piece::WithoutQuantity | Piece::Quantity | Piece::Size)
    }
}

/// `text` as typed in one string, a name in braces for each piece, read into a callout's parts; or why it can't be.
pub fn read_text(text: &str) -> std::result::Result<Content, String> {
    let named = |name: &str| {
        let piece = TOKENS.iter().position(|token| *token == name).and_then(|at| PIECES.get(at));
        let refused = || format!("`{{{name}}}` is not something a callout's text can show: `{CALLOUT_TOKEN}` is its text from the model");
        piece.map(|(piece, _)| piece.part()).ok_or_else(refused)
    };
    read_template(text, "`{callout}` for the text from the model", Part::Text, named).map(Content)
}

/// The text of a callout of `kind` with nothing typed, each of the `pieces` its hole or chamfer has
/// ([`Callout::pieces`]) a field of its own: what a user types round and in. `whole` is what it shows of the model, all of
/// it or all but how many. It says what the field of `whole` says.
pub fn in_pieces(kind: CalloutKind, whole: Piece, pieces: &[(Piece, String)]) -> Content {
    let has = |piece: Piece| pieces.iter().any(|(one, _)| *one == piece);
    let counted = whole == Piece::All && has(Piece::Quantity);
    if kind == CalloutKind::Chamfer && counted {
        return Content(vec![Piece::Quantity.part(), Part::Text(" (".into()), Piece::Size.part(), Part::Text(")".into())]);
    }
    // The whole text never has the tolerance or a thread's drill diameter.
    let shown = [Piece::Quantity, Piece::Size, Piece::Depth, Piece::Drill, Piece::Top];
    let mut parts = Vec::new();
    for piece in shown.into_iter().filter(|piece| has(*piece) && (counted || *piece != Piece::Quantity)) {
        if !parts.is_empty() {
            let own_line = matches!(piece, Piece::Drill | Piece::Top);
            parts.push(Part::Text(if own_line { "\n" } else { " " }.into()));
        }
        parts.push(piece.part());
    }
    Content(parts)
}

/// What the hole or chamfer has that `text`, typed for its callout, doesn't show, of its `pieces` ([`Callout::pieces`]):
/// its size, how deep it goes, its counterbore or countersink. A hole can get one of them after the text was typed.
///
/// A text may do without the rest: the count, which `without_quantity` leaves out on purpose; that a hole goes through;
/// what is drilled for a thread; and the tolerance, which the whole text hasn't got either. A text with nothing of the
/// model's in it doesn't follow the model, which is said by itself ([`Callout::follows_model`]).
pub fn left_out(text: &RichContent, pieces: &[(Piece, String)]) -> Vec<Piece> {
    let shown: Vec<Piece> = text.rich().paragraphs.iter().flat_map(|p| &p.runs).filter_map(|run| Piece::of(&run.content)).collect();
    if shown.is_empty() || shown.iter().any(|piece| matches!(piece, Piece::All | Piece::WithoutQuantity)) {
        return Vec::new();
    }
    let wanted = |piece: Piece, says: &str| match piece {
        Piece::Size | Piece::Top => true,
        Piece::Depth => says.starts_with(hole_callout::DEPTH_SIGN),
        Piece::All | Piece::WithoutQuantity | Piece::Quantity | Piece::DrillDiameter | Piece::Tolerance | Piece::Drill => false,
    };
    pieces.iter().filter(|(piece, says)| wanted(*piece, says) && !shown.contains(piece)).map(|(piece, _)| *piece).collect()
}

/// What a callout reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Source {
    /// A hole of a Hole feature.
    Hole(HoleRef),
    /// A chamfer of a Chamfer feature.
    Chamfer(ChamferRef),
}

/// Which kind of callout an edge is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalloutKind {
    Hole,
    Chamfer,
}

/// The model's part of a note that is a callout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Callout {
    pub of: Source,
    /// The text typed for it, with a field for each [`Piece`] of the model's. None: the model's alone, a hole's
    /// with how many before it, a chamfer's without.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<RichContent>,
    /// The decimals of its lengths, when it sets its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
}

/// What the model says of a [`Source`].
#[derive(Clone, Debug, PartialEq)]
pub enum Measured {
    /// A hole, with the tolerance the model's own annotations give its diameter ([`hole_callout::tolerance`]).
    Hole(Box<HoleCallout>, Option<DimensionTolerance>),
    Chamfer(ChamferNote),
}

/// What a callout's reference comes to on a model.
#[derive(Clone, Debug, PartialEq)]
pub enum Reading {
    Found(Measured),
    /// Its feature is suppressed.
    Suppressed,
    /// Its feature did not evaluate, or a later one removed or changed what it made.
    Failed(String),
    /// Its feature, or its place in it, is gone.
    Lost(String),
}

impl Source {
    pub fn kind(&self) -> CalloutKind {
        match self {
            Source::Hole(_) => CalloutKind::Hole,
            Source::Chamfer(_) => CalloutKind::Chamfer,
        }
    }

    /// The feature it reads.
    pub fn feature(&self) -> u64 {
        match self {
            Source::Hole(hole) => hole.feature,
            Source::Chamfer(chamfer) => chamfer.feature,
        }
    }

    pub(super) fn validate(&self) -> Result<()> {
        match self {
            Source::Hole(hole) => hole.validate(),
            Source::Chamfer(chamfer) => chamfer.validate(),
        }
    }

    /// The hole or chamfer of `doc` that `edge` is an edge of, read from the edge's name. Refused,
    /// saying why, for any other edge.
    pub fn of_edge(doc: &Document, kind: CalloutKind, edge: &ModelEdge) -> Result<Source> {
        match kind {
            CalloutKind::Hole => hole_callout::of_edge(doc, &edge.name).map(Source::Hole),
            CalloutKind::Chamfer => chamfer_note::of_edge(doc, &edge.name).map(Source::Chamfer),
        }
    }

    /// What `model` (of `doc`) says of it now.
    pub fn read(&self, doc: &Document, model: &Model) -> Reading {
        let mut read = self.measured(doc, model);
        // Read from the design each time, and not kept with the hole: an edited annotation makes no new model. A
        // tapped hole's diameter is its thread's, whose class is part of its size.
        if let (Source::Hole(hole), Reading::Found(Measured::Hole(found, tolerance))) = (self, &mut read)
            && found.thread.is_none()
        {
            *tolerance = hole_callout::tolerance(doc, hole, found.count);
        }
        read
    }

    fn measured(&self, doc: &Document, model: &Model) -> Reading {
        let state = model.state();
        let key = KeptKey { state: Arc::downgrade(&state), feature: self.written(doc), source: self.clone() };
        if let Some(measured) = model.callouts.find(&key) {
            return Reading::Found(measured);
        }
        let read = match self {
            Source::Hole(hole) => hole_callout::resolve(doc, model, hole).map(|r| match r {
                hole_callout::Resolution::Resolved { callout } => Reading::Found(Measured::Hole(Box::new(callout), None)),
                hole_callout::Resolution::Suppressed => Reading::Suppressed,
                hole_callout::Resolution::Failed { reason } => Reading::Failed(reason),
                hole_callout::Resolution::Lost { reason } => Reading::Lost(reason),
            }),
            Source::Chamfer(chamfer) => chamfer_note::resolve(doc, model, chamfer).map(|r| match r {
                chamfer_note::Resolution::Resolved { note } => Reading::Found(Measured::Chamfer(note)),
                chamfer_note::Resolution::Suppressed => Reading::Suppressed,
                chamfer_note::Resolution::Failed { reason } => Reading::Failed(reason),
                chamfer_note::Resolution::Lost { reason } => Reading::Lost(reason),
            }),
        };
        // An id that names something else now, or an edge the feature no longer cuts: what it named is gone.
        let read = read.unwrap_or_else(|why| Reading::Lost(why.to_string()));
        if let Reading::Found(measured) = &read {
            model.callouts.keep(key, measured.clone());
        }
        read
    }

    /// Its feature as `doc` has it written, for telling a model that was evaluated from another edit of it.
    fn written(&self, doc: &Document) -> u64 {
        let mut hasher = std::hash::DefaultHasher::new();
        if let Some(f) = doc.feature(self.feature()) {
            f.suppressed.hash(&mut hasher);
            format!("{:?}", f.kind).hash(&mut hasher);
        }
        hasher.finish()
    }
}

impl Reading {
    /// How a callout that came to this stands: none when it is found.
    pub(super) fn status(&self) -> Option<Status> {
        match self {
            Reading::Found(_) => None,
            Reading::Suppressed => Some(Status::Suppressed),
            Reading::Failed(why) => Some(Status::Failed(why.clone())),
            Reading::Lost(why) => Some(Status::lost(why.clone())),
        }
    }
}

impl Callout {
    /// Whether its text has the hole's tolerance, which the design's annotations give: an edit of them makes no new
    /// model, and changes what it says.
    pub fn reads_annotations(&self) -> bool {
        self.parts().any(|part| Piece::of(part) == Some(Piece::Tolerance))
    }

    /// The fields of its text that its sheet answers and not the model (the drawing's title, a component's material), in
    /// their order, each a content of its own: what [`Self::text`] is given the words of.
    pub fn sheet_fields(&self) -> Vec<Content> {
        let fields = self.parts().filter(|part| matches!(part, Part::Field { source, .. } if *source != FieldSource::Callout));
        fields.map(|part| Content(vec![part.clone()])).collect()
    }

    /// The parts of its typed text; none without one.
    fn parts(&self) -> impl Iterator<Item = &Part> {
        self.text.iter().flat_map(|text| &text.rich().paragraphs).flat_map(|p| p.runs.iter().map(|run| &run.content))
    }

    /// A callout of `of` as a tool starts one.
    pub fn new(of: Source) -> Callout {
        Callout { of, text: None, decimals: None }
    }

    /// What a callout of `kind` with no typed text shows of the model: a hole's quantity too, a chamfer's not.
    pub fn untyped(kind: CalloutKind) -> Piece {
        match kind {
            CalloutKind::Hole => Piece::All,
            CalloutKind::Chamfer => Piece::WithoutQuantity,
        }
    }

    /// Its rules: ids that can be ones, a typed text that says something and whose fields are pieces its hole
    /// or chamfer can have or a note's, and as many decimals as a dimension's at most.
    pub fn validate(&self) -> Result<()> {
        self.of.validate()?;
        require(self.decimals.is_none_or(|n| n <= MAX_DECIMALS), || format!("its decimals are 0 to {MAX_DECIMALS}"))?;
        let Some(text) = &self.text else { return Ok(()) };
        let says = text.joined();
        says.validate().map_err(|why| DocError::Invalid(format!("its text: {}", why.0)))?;
        super::note::check_styles(text)?;
        let parts = says.0;
        let (mut bytes, mut says) = (0_usize, false);
        for part in &parts {
            match part {
                Part::Text(typed) => {
                    bytes = bytes.saturating_add(typed.len());
                    says |= !typed.trim().is_empty();
                }
                Part::Field { format, .. } => {
                    let piece = Piece::of(part).is_some_and(|piece| piece.is_of(self.of.kind())) && *format == Format::default();
                    require(piece || super::note::can_read(part), || {
                        "its text's fields are pieces of what its hole or chamfer says, or read the drawing, its sheet, its component or its newest \
                         revision"
                            .into()
                    })?;
                    says = true;
                }
            }
        }
        require(says && bytes <= MAX_TEXT_BYTES, || format!("its text is 1 to {MAX_TEXT_BYTES} bytes"))
    }

    /// Whether its text shows what the model says, so it follows the model.
    pub fn follows_model(&self) -> bool {
        self.text.is_none() || self.parts().any(|part| Piece::of(part).is_some())
    }

    /// What each piece says where the model says `measured`, in `style` with its own decimals: the ones its hole
    /// or chamfer has, in the order the whole text has them.
    pub fn pieces(&self, measured: &Measured, style: TextStyle) -> Result<Vec<(Piece, String)>> {
        let style = self.styled(style);
        let (Pieces { quantity, size, depth, drill, drill_diameter, top }, tolerance) = match measured {
            Measured::Hole(hole, tolerance) => (hole_callout::pieces(hole, &style)?, tolerance.as_ref().map(|tolerance| (hole.diameter, tolerance))),
            Measured::Chamfer(chamfer) => (chamfer_note::pieces(chamfer, &style)?, None),
        };
        let tolerance = tolerance.and_then(|(diameter, tolerance)| written_tolerance(tolerance, diameter, &style));
        let all = [
            (Piece::Quantity, quantity),
            (Piece::Size, Some(size)),
            (Piece::DrillDiameter, drill_diameter),
            (Piece::Tolerance, tolerance),
            (Piece::Depth, depth),
            (Piece::Drill, drill),
            (Piece::Top, top),
        ];
        Ok(all.into_iter().filter_map(|(piece, says)| says.map(|says| (piece, says))).collect())
    }

    fn styled(&self, style: TextStyle) -> TextStyle {
        TextStyle { decimals: self.decimals.unwrap_or(style.decimals), ..style }
    }

    /// The whole text where the model says `measured`, with or without how many it describes.
    fn whole(&self, measured: &Measured, style: &TextStyle, quantity: bool) -> Result<String> {
        let count = if quantity { CountPlace::Before } else { CountPlace::Omitted };
        let style = TextStyle { count, ..self.styled(style.clone()) };
        match measured {
            Measured::Hole(hole, _) => hole_callout::text(hole, &style).map(|lines| lines.join("\n")),
            Measured::Chamfer(chamfer) => chamfer_note::text(chamfer, &style),
        }
    }

    /// What it says on its sheet where the model says `measured`: written in `style` with its own decimals, its
    /// typed text round it in its styles, and what its [`Self::sheet_fields`] read in `fields`. Where the hole or
    /// chamfer has no such piece, the text closes up, but what is under its leader's line (`stands`) stays there. Refused where a number is too small to show, and where nothing is
    /// left to say.
    pub fn text(&self, measured: &Measured, style: TextStyle, fields: Vec<String>, stands: LeaderText) -> Result<Rich<String>> {
        let Some(text) = &self.text else {
            return self.whole(measured, &style, Callout::untyped(self.of.kind()) == Piece::All).map(|whole| Rich::plain(&whole));
        };
        let pieces = self.pieces(measured, style.clone())?;
        let mut fields = fields.into_iter();
        let said = text.said(|part| match (part, Piece::of(part)) {
            (Part::Text(typed), _) => Ok(typed.clone()),
            (Part::Field { source, .. }, _) if *source != FieldSource::Callout => Ok(fields.next().unwrap_or_default()),
            (_, Some(Piece::All)) => self.whole(measured, &style, true),
            (_, Some(Piece::WithoutQuantity)) => self.whole(measured, &style, false),
            (_, piece) => {
                let has = pieces.iter().find(|(one, _)| Some(*one) == piece);
                Ok(has.map_or_else(|| GAP.to_string(), |(_, says)| says.clone()))
            }
        })?;
        let above = if stands.is_beside() { 0 } else { above_the_line(&said) };
        let said = closed_up(said, above);
        let words = said.text();
        require(!words.trim().is_empty(), || "its text shows only what its hole or chamfer no longer has".into())?;
        // With no style it is one plain text, whatever parts it was typed in.
        Ok(if said.is_unstyled() { Rich::plain(&words) } else { said })
    }
}

/// A hole's tolerance as a dimension on the sheet writes it, limits in brackets after the size; none where it can't be
/// written, as a dimension then shows its number alone.
fn written_tolerance(tolerance: &DimensionTolerance, diameter: f64, style: &TextStyle) -> Option<String> {
    let written = match tolerance_text(tolerance, diameter, false, &style.units, style.decimals, style.format).ok()?.0 {
        ToleranceText::None => return None,
        ToleranceText::Code(text) | ToleranceText::Symmetric(text) => text,
        ToleranceText::Stacked { upper, lower } => format!("{upper}/{lower}"),
        ToleranceText::Limits { upper, lower } => format!("({upper}/{lower})"),
    };
    Some(style.marker.written(&written).into_owned())
}

/// A letter of a line and the run it is in.
type Letter = (char, usize);

/// `said` without its [`GAP`]s: those side by side are one, and each goes with the round brackets round it and one
/// space beside it, whatever their styles. A line that had nothing else goes whole, but one of the first `above`, which
/// stand on the leader's line, stays empty when all of them do: the rest is under that line still.
fn closed_up(said: Rich<String>, above: usize) -> Rich<String> {
    let mut paragraphs = said.paragraphs;
    let (mut at, mut gone) = (0, 0);
    paragraphs.retain_mut(|line| {
        at += 1;
        if !line.runs.iter().any(|run| run.content.contains(GAP)) {
            return true;
        }
        close(line);
        let stays = line.runs.iter().any(|run| !run.content.trim().is_empty());
        gone += usize::from(!stays && at <= above);
        stays
    });
    if above > 0 && gone == above {
        paragraphs.splice(0..0, Rich::plain("").paragraphs);
    }
    Rich { paragraphs }
}

/// Takes `line`'s [`GAP`]s out ([`closed_up`]).
fn close(line: &mut Paragraph<String>) {
    /// What stands round a gap, and which of its letters go: again and again until none is left.
    const ROUND: [(&str, &[usize]); 5] = [("\u{1}\u{1}", &[1]), ("\u{1} \u{1}", &[1, 2]), ("( \u{1}", &[1]), ("\u{1} )", &[1]), ("(\u{1})", &[0, 2])];
    /// Then each gap left goes, with a space beside it.
    const LEFT: [(&str, &[usize]); 3] = [("\u{1} ", &[0, 1]), (" \u{1}", &[0, 1]), ("\u{1}", &[0])];
    let mut letters: Vec<Letter> = line.runs.iter().enumerate().flat_map(|(at, run)| run.content.chars().map(move |c| (c, at))).collect();
    loop {
        let before = letters.len();
        for (round, gone) in ROUND {
            letters = without(&letters, round, gone);
        }
        // Each makes the line shorter, so this ends.
        if letters.len() == before {
            break;
        }
    }
    for (left, gone) in LEFT {
        letters = without(&letters, left, gone);
    }
    for run in &mut line.runs {
        run.content.clear();
    }
    for (letter, at) in letters {
        if let Some(run) = line.runs.get_mut(at) {
            run.content.push(letter);
        }
    }
    line.runs.retain(|run| !run.content.is_empty());
}

/// `letters` without those numbered `gone` of each place that reads `pattern`.
fn without(letters: &[Letter], pattern: &str, gone: &[usize]) -> Vec<Letter> {
    let pattern: Vec<char> = pattern.chars().collect();
    let mut kept = Vec::with_capacity(letters.len());
    let mut rest = letters;
    while let Some((first, after)) = rest.split_first() {
        match rest.split_at_checked(pattern.len()) {
            Some((here, next)) if here.iter().map(|(letter, _)| letter).eq(&pattern) => {
                kept.extend(here.iter().enumerate().filter(|(at, _)| !gone.contains(at)).map(|(_, letter)| *letter));
                rest = next;
            }
            _ => {
                kept.push(*first);
                rest = after;
            }
        }
    }
    kept
}

impl Document {
    /// Writes in the callouts of this design's drawings the text each last had, by drawing and note, for a
    /// file's copy, as [`Document::keep_last_good`] writes a dimension's last value: so one whose feature
    /// goes while the file is closed says what it last said.
    pub fn keep_last_texts(&mut self, texts: &BTreeMap<(u64, u64), Rich<String>>) {
        for drawing in &mut self.drawings {
            let id = drawing.id;
            for (&(_, note), text) in texts.range((id, 0)..=(id, u64::MAX)) {
                let last = RichContent::from(text);
                let Some(at) = drawing.notes.index_of(note) else { continue };
                let new = drawing.notes.by_id(note).is_some_and(|n| n.callout.is_some() && n.content != last)
                    && last.joined().validate().is_ok()
                    && last.check().is_ok();
                if new && let Some(record) = Arc::make_mut(drawing).notes.get_mut(at) {
                    Arc::make_mut(record).content = last;
                }
            }
        }
    }
}

/// How many readings a model keeps: more than a crowded drawing's callouts.
const MOST_KEPT: usize = 512;

/// What a model was found to say of the callouts read on it, shared with its copies. Only what was
/// found is kept, each for the one state it was read on: the state is held weakly, so its address is
/// given to no other while an answer for it lives, and the feature as it was written, so an edit the model has
/// not been evaluated with is no answer for the model after it.
#[derive(Debug, Default)]
pub struct Kept(Mutex<Vec<(KeptKey, Measured)>>);

#[derive(Debug)]
struct KeptKey {
    state: Weak<ModelState>,
    feature: u64,
    source: Source,
}

impl KeptKey {
    fn is(&self, other: &KeptKey) -> bool {
        self.state.ptr_eq(&other.state) && self.feature == other.feature && self.source == other.source
    }
}

impl Kept {
    fn find(&self, key: &KeptKey) -> Option<Measured> {
        let kept = self.0.lock().ok()?;
        kept.iter().find(|(own, _)| own.is(key)).map(|(_, measured)| measured.clone())
    }

    fn keep(&self, key: KeptKey, measured: Measured) {
        let Ok(mut kept) = self.0.lock() else { return };
        kept.retain(|(own, _)| own.state.strong_count() > 0 && !own.is(&key));
        if kept.len() >= MOST_KEPT {
            kept.remove(0);
        }
        kept.push((key, measured));
    }
}

#[cfg(test)]
#[path = "callout_tests.rs"]
mod tests;
