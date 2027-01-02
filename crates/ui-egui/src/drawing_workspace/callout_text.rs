//! A callout's text in its window's box (#36468, #27222): what the model says as green pieces, a field each
//! ([`Piece`]), with what is typed round and between them.
//!
//! - A callout with no text of its own shows the model's whole text in its pieces, and is still the model's
//!   alone until something in the box is changed ([`CalloutText::content`]). Changed back to just that, it is the
//!   model's alone again.
//! - A saved text is shown as it was saved. One that has the whole of the model's text in one field keeps it as
//!   one piece, so opening a window changes nothing.
//! - A piece the hole or chamfer doesn't have shows its name in brackets: the callout leaves it out.
//! - The count at the start of a single hole's text says nothing, so the box doesn't show it. The text is saved with
//!   it still ([`CalloutText::count`]): it reads "4×" by itself once the hole is four.
//! - Text not edited here follows the callout (an undo, another hole, other decimals); an edited one stays, and
//!   its pieces say what they say now.
//!
//! No window is needed for any of it, so each rule is tested by itself.

use solidcraft_engine::doc::drawing::{
    callout::{self, Callout, CalloutKind, Piece, in_pieces},
    dimension::MAX_TEXT_BYTES,
    rich_content::RichContent,
};
use solidcraft_engine::geom::cell::{Content, Part};
use solidcraft_engine::sketch::{Rich, Run, RunStyle};

use super::note_format::Styled;

/// The one-part pieces a window names, in the order of its buttons.
const ONE_PART: [Piece; 7] = [Piece::Quantity, Piece::Size, Piece::DrillDiameter, Piece::Depth, Piece::Tolerance, Piece::Drill, Piece::Top];

/// The sign a countersink's text starts with; a counterbore's has its own.
const COUNTERSINK: char = '⌵';

/// A callout's text as its window has it.
#[derive(Clone, Debug)]
pub(super) struct CalloutText {
    kind: CalloutKind,
    /// The box: its text, its selection, and the callout's alignment.
    pub styled: Styled,
    /// What each piece the hole or chamfer has says now; empty before one is picked and while it isn't found.
    pieces: Vec<(Piece, String)>,
    /// The text the callout is saved with; none for the model's alone.
    own: Option<RichContent>,
    /// The words a placed callout last had, for while its hole or chamfer isn't found. None for a new one.
    last: Option<String>,
    /// The text last put in the box, which an edit makes it differ from.
    shown: RichContent,
    /// The text starts with how many holes there are, which the box doesn't show as there is one: the style it has.
    count: Option<RunStyle>,
}

fn nothing() -> Rich<Part> {
    Rich { paragraphs: Vec::new() }
}

/// `rich` without the count it starts with and the space after it, and that count's style; none when it starts with
/// something else.
fn without_count(mut rich: Rich<Part>) -> (Rich<Part>, Option<RunStyle>) {
    let Some(first) = rich.paragraphs.first_mut() else { return (rich, None) };
    let style = first.runs.first().filter(|run| run.content == Piece::Quantity.part()).map(|run| run.style);
    if style.is_some() {
        first.runs.remove(0);
        if let Some(Run { content: Part::Text(after), .. }) = first.runs.first_mut()
            && after.starts_with(' ')
        {
            after.remove(0);
        }
        first.runs.retain(|run| run.content != Part::Text(String::new()));
    }
    (rich, style)
}

/// `rich` with the count at its start in `style`, a space after it: [`without_count`] the other way.
fn with_count(mut rich: Rich<Part>, style: RunStyle) -> Rich<Part> {
    if let Some(first) = rich.paragraphs.first_mut() {
        match first.runs.first_mut() {
            Some(Run { content: Part::Text(after), style: own }) if *own == style => after.insert(0, ' '),
            _ => first.runs.insert(0, Run { content: Part::Text(" ".into()), style }),
        }
        first.runs.insert(0, Run { content: Piece::Quantity.part(), style });
    }
    rich
}

impl CalloutText {
    /// The text of a new callout, nothing picked for it yet.
    pub fn new(kind: CalloutKind) -> CalloutText {
        CalloutText { kind, styled: Styled::default(), pieces: Vec::new(), own: None, last: None, shown: RichContent::new(nothing()), count: None }
    }

    /// Empty again for the next callout. The alignment stays.
    pub fn clear(&mut self) {
        *self = CalloutText { styled: std::mem::take(&mut self.styled), ..CalloutText::new(self.kind) };
        self.put(nothing());
    }

    /// The callout as it is saved now: with this text of its `own`, and the words it `last` had.
    pub fn record(&mut self, own: Option<RichContent>, last: String) {
        (self.own, self.last) = (own, Some(last));
        self.follow();
    }

    /// What each piece says now.
    pub fn read(&mut self, pieces: Vec<(Piece, String)>) {
        self.pieces = pieces;
        self.follow();
    }

    /// The box again where nothing in it was edited, else the words of its pieces.
    fn follow(&mut self) {
        if !self.is_edited() {
            let form = self.form();
            // Only a hole that is found is known to be alone.
            let alone = !self.pieces.is_empty() && self.says(Piece::Quantity).is_none();
            let (form, count) = if alone && self.own.is_some() { without_count(form) } else { (form, None) };
            let models = alone && self.own.is_none() && Callout::untyped(self.kind) == Piece::All;
            self.count = count.or(models.then(RunStyle::default));
            if RichContent::new(form.clone()) != self.shown {
                self.put(form);
                return;
            }
        } else if self.says(Piece::Quantity).is_some()
            && self.follows()
            && let Some(style) = self.count.take()
        {
            // It is several now: the count is in the box with what was typed.
            let words = self.words();
            self.styled.show(with_count(self.styled.rich.clone(), style), words);
            return;
        }
        let words = self.words();
        self.styled.set_words(words);
    }

    fn put(&mut self, rich: Rich<Part>) {
        self.shown = RichContent::new(rich.clone());
        let words = self.words();
        self.styled.show(rich, words);
    }

    /// The model's text alone, in the pieces there are now.
    fn models(&self) -> Rich<Part> {
        RichContent::plain(&in_pieces(self.kind, Callout::untyped(self.kind), &self.pieces)).rich().clone()
    }

    /// What the box shows of a callout nobody has edited here.
    fn form(&self) -> Rich<Part> {
        match &self.own {
            Some(own) => own.rich().clone(),
            None if !self.pieces.is_empty() => self.models(),
            // Its hole isn't found, so it isn't known what its pieces are: one piece, with the words it had.
            None if self.last.is_some() => RichContent::plain(&Content(vec![Callout::untyped(self.kind).part()])).rich().clone(),
            None => nothing(),
        }
    }

    /// What the callout says for `piece`; none when it has no such piece.
    pub fn says(&self, piece: Piece) -> Option<&str> {
        self.pieces.iter().find(|(one, _)| *one == piece).map(|(_, said)| said.as_str())
    }

    /// Whether the hole has a thread: its size is then the thread, and what is drilled for it a piece of its own.
    fn is_threaded(&self) -> bool {
        self.says(Piece::DrillDiameter).is_some()
    }

    fn is_countersunk(&self) -> bool {
        self.says(Piece::Top).is_some_and(|text| text.starts_with(COUNTERSINK))
    }

    /// The name of `piece` in the window.
    fn name(&self, piece: Piece) -> &'static str {
        match piece {
            Piece::All | Piece::WithoutQuantity => super::callout::title(self.kind),
            Piece::Quantity => tr!("ui.drawing_callout.count"),
            Piece::Size if self.kind == CalloutKind::Chamfer => tr!("ui.drawing_panel.size"),
            Piece::Size if self.is_threaded() => tr!("ui.thread"),
            Piece::Size | Piece::DrillDiameter => tr!("ui.diameter"),
            Piece::Tolerance => tr!("ui.drawing_panel.tolerance"),
            Piece::Depth => tr!("ui.depth"),
            Piece::Drill => tr!("ui.drawing_callout.drill"),
            Piece::Top if self.is_countersunk() => tr!("ui.countersink"),
            Piece::Top => tr!("ui.counterbore"),
        }
    }

    /// What the hole or chamfer has that the text in the box leaves out ([`callout::left_out`]), a sentence each.
    pub fn left_out(&self) -> Vec<&'static str> {
        let Some(text) = self.content() else { return Vec::new() };
        let sentence = |piece: Piece| match piece {
            _ if self.kind == CalloutKind::Chamfer => tr!("ui.drawing_callout.left_out_size"),
            Piece::Depth => tr!("ui.drawing_callout.left_out_depth"),
            Piece::Top if self.is_countersunk() => tr!("ui.drawing_callout.left_out_countersink"),
            Piece::Top => tr!("ui.drawing_callout.left_out_counterbore"),
            _ if self.is_threaded() => tr!("ui.drawing_callout.left_out_thread"),
            _ => tr!("ui.drawing_callout.left_out_diameter"),
        };
        callout::left_out(&text, &self.pieces).into_iter().map(sentence).collect()
    }

    /// Why the Tolerance button is grey; none when it isn't, and before there is a hole.
    pub fn no_tolerance(&self) -> Option<String> {
        if self.pieces.is_empty() || self.says(Piece::Tolerance).is_some() {
            return None;
        }
        Some(match self.says(Piece::Quantity) {
            _ if self.is_threaded() => tr!("ui.drawing_callout.thread_class").to_owned(),
            Some(count) => tr!("ui.drawing_callout.no_tolerance_of", count = count.trim_end_matches('×')),
            None => tr!("ui.drawing_callout.no_tolerance").to_owned(),
        })
    }

    /// The words the box shows each piece by.
    fn words(&self) -> Vec<(Part, String)> {
        let one = |piece: Piece| {
            let says = self.says(piece);
            (piece.part(), says.map_or_else(|| format!("({})", self.name(piece)), str::to_owned))
        };
        let mut words: Vec<_> = ONE_PART.into_iter().map(one).collect();
        for whole in [Piece::All, Piece::WithoutQuantity] {
            let said = if self.pieces.is_empty() {
                let last = self.last.clone().filter(|last| self.own.is_none() && !last.is_empty());
                last.unwrap_or_else(|| format!("({})", self.name(whole)))
            } else {
                let word = |part: &Part| match part {
                    Part::Text(text) => text.clone(),
                    Part::Field { .. } => words.iter().find(|(of, _)| of == part).map(|(_, said)| said.clone()).unwrap_or_default(),
                };
                in_pieces(self.kind, whole, &self.pieces).0.iter().map(word).collect()
            };
            words.push((whole.part(), said));
        }
        words
    }

    /// Whether the text was changed here since it was last put in the box.
    pub fn is_edited(&self) -> bool {
        RichContent::new(self.styled.said()) != self.shown
    }

    /// The text the callout is to be saved with; none for the model's alone.
    pub fn content(&self) -> Option<RichContent> {
        if !self.is_edited() {
            return self.own.clone();
        }
        let now = RichContent::new(self.styled.said());
        if !self.pieces.is_empty() && now == RichContent::new(self.models()) {
            return None;
        }
        // Text with nothing of the model's in it counts nothing.
        let count = self.count.filter(|_| self.follows());
        Some(count.map_or(now, |style| RichContent::new(with_count(self.styled.said(), style))))
    }

    /// [`Self::content`] when it isn't what the callout is saved with already.
    pub fn change(&self) -> Option<Option<RichContent>> {
        let now = self.content();
        (now != self.own).then_some(now)
    }

    /// Whether it says something a callout can be saved with. Nothing typed for a new callout is the model's alone.
    pub fn is_ready(&self) -> bool {
        !self.is_edited() || (self.too_long().is_none() && !self.is_blank())
    }

    /// Says that what is typed in it is more than a callout saves; nothing while it fits, and for the model's text.
    pub fn too_long(&self) -> Option<String> {
        let runs = self.styled.rich.paragraphs.iter().flat_map(|p| &p.runs).map(|run| &run.content);
        let typed = runs.map(|part| if let Part::Text(text) = part { text.len() } else { 0 }).sum();
        super::note_format::too_long(typed, MAX_TEXT_BYTES).filter(|_| self.is_edited())
    }

    /// Whether its box shows no text, as before the model's is read.
    pub fn is_blank(&self) -> bool {
        self.styled.text.trim().is_empty()
    }

    /// Whether it has something typed and nothing of the model's: it stays as it is when the model changes.
    pub fn is_typed_over(&self) -> bool {
        let mut parts = self.styled.rich.paragraphs.iter().flat_map(|p| &p.runs).map(|run| &run.content);
        !self.is_blank() && !parts.any(|part| Piece::of(part).is_some())
    }

    /// Whether what it says has something of the model's in it.
    fn follows(&self) -> bool {
        !self.is_blank() && !self.is_typed_over()
    }

    /// Whether its text says a tolerance the hole has.
    pub fn has_tolerance(&self) -> bool {
        let mut parts = self.styled.rich.paragraphs.iter().flat_map(|p| &p.runs).map(|run| &run.content);
        self.says(Piece::Tolerance).is_some() && parts.any(|part| Piece::of(part) == Some(Piece::Tolerance))
    }

    /// The pieces its window has a button for, each with its name and whether the hole or chamfer has it: the ones every
    /// one of its kind may have, then the ones only this hole has.
    pub fn buttons(&self) -> Vec<(Piece, &'static str, bool)> {
        let always: &[Piece] = match self.kind {
            CalloutKind::Hole => &[Piece::Quantity, Piece::Size, Piece::Depth, Piece::Tolerance],
            CalloutKind::Chamfer => &[Piece::Quantity, Piece::Size],
        };
        let shown = ONE_PART.into_iter().filter(|piece| always.contains(piece) || self.says(*piece).is_some());
        shown.map(|piece| (piece, self.name(piece), self.says(piece).is_some())).collect()
    }
}

#[cfg(test)]
#[path = "callout_text_tests.rs"]
mod tests;
