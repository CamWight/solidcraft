//! A callout on a sheet (#36468): a note whose text the model gives, by the feature it names: a hole's
//! callout ([`super::hole_callout`]) or a chamfer's note ([`super::chamfer_note`]).
//!
//! - It is a [`Note`](super::note::Note) with a [`Callout`], so its place, its leaders, its height and
//!   its alignment are a note's. `content` is the text it last had, kept for when the feature is gone.
//! - It saves which feature it reads, never the numbers. It is read with the note
//!   ([`Document::resolve_notes`]), on the model of the note's view: its text and how it stands come from
//!   one [`Reading`]. A hole or chamfer that is gone, or that can't be read, is not moved to another one.
//! - Its **text** is typed round what the model says: `{callout}` stands for that, `{{` and `}}` are a
//!   brace each, as a dimension's text reads `{value}`. A text without it is shown as it is, and the callout
//!   is then overridden, as a dimension with typed text is.
//! - Its numbers are in the drawing's length unit and its words in the drawing's language, as a
//!   dimension's are; its decimals are its own when it sets them.
//! - Reading a hole looks through the model, so what a model was found to say is kept with that model
//!   ([`Kept`]): a pointer that moves a new callout about asks many times and reads once.

use std::collections::BTreeMap;
use std::hash::{Hash as _, Hasher as _};
use std::sync::{Arc, Mutex, Weak};

use serde::{Deserialize, Serialize};
use solidcraft_geom::cell::{Content, Part};

use super::chamfer_note::{self, ChamferNote, ChamferRef};
use super::dimension::{MAX_DECIMALS, MAX_TEXT_BYTES, ModelEdge, Status, Template};
use super::hole_callout::{self, CountPlace, DEFAULT_DECIMALS, HoleCallout, HoleRef, TextStyle};
use super::require;
use crate::{DocError, Document, Model, ModelState, Result};

/// What stands in a callout's text for what the model says.
pub const CALLOUT_TOKEN: &str = "{callout}";
const TEXT: Template = Template { token: "callout", of: "a callout's text", is: "text from the model" };

/// Whether `text` can be a callout's: it names nothing in braces but [`CALLOUT_TOKEN`], and has no brace
/// on its own.
pub fn text_reads(text: &str) -> bool {
    TEXT.check(text).is_ok()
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
    /// The text typed for it, with [`CALLOUT_TOKEN`] where the model's goes. None: the model's alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The decimals of its lengths, when it sets its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
    /// Where it writes how many holes or edges it describes.
    #[serde(default, skip_serializing_if = "CountPlace::is_before")]
    pub count: CountPlace,
}

/// What the model says of a [`Source`].
#[derive(Clone, Debug, PartialEq)]
pub enum Measured {
    Hole(HoleCallout),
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
        let state = model.state();
        let key = KeptKey { state: Arc::downgrade(&state), feature: self.written(doc), source: self.clone() };
        if let Some(measured) = model.callouts.find(&key) {
            return Reading::Found(measured);
        }
        let read = match self {
            Source::Hole(hole) => hole_callout::resolve(doc, model, hole).map(|r| match r {
                hole_callout::Resolution::Resolved { callout } => Reading::Found(Measured::Hole(callout)),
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
    /// A callout of `of` as a tool starts one: a hole's count before its text, a chamfer's left out.
    pub fn new(of: Source) -> Callout {
        let count = match of.kind() {
            CalloutKind::Hole => CountPlace::Before,
            CalloutKind::Chamfer => CountPlace::Omitted,
        };
        Callout { of, text: None, decimals: None, count }
    }

    /// Its rules: ids that can be ones, a typed text that reads as a template and says something, and as
    /// many decimals as a dimension's at most.
    pub(super) fn validate(&self) -> Result<()> {
        self.of.validate()?;
        require(self.decimals.is_none_or(|n| n <= MAX_DECIMALS), || format!("its decimals are 0 to {MAX_DECIMALS}"))?;
        let Some(text) = &self.text else { return Ok(()) };
        require(!text.trim().is_empty() && text.len() <= MAX_TEXT_BYTES, || format!("its text is 1 to {MAX_TEXT_BYTES} bytes"))?;
        require(!text.chars().any(|c| c.is_control() && c != '\n'), || "its text has no control characters but line breaks".into())?;
        TEXT.check(text).map_err(|why| DocError::Invalid(format!("its text: {why}")))
    }

    /// Whether its text shows what the model says, so it follows the model.
    pub fn follows_model(&self) -> bool {
        self.text.as_deref().is_none_or(|text| TEXT.follows(text))
    }

    /// What it says on its sheet where the model says `measured`: written in `style`, with its own decimals
    /// and count, its typed text round it. Refused where a number is too small to show.
    pub fn text(&self, measured: &Measured, style: TextStyle) -> Result<String> {
        let style = TextStyle { decimals: self.decimals.unwrap_or(DEFAULT_DECIMALS), count: self.count, ..style };
        let said = match measured {
            Measured::Hole(hole) => hole_callout::text(hole, &style)?.join("\n"),
            Measured::Chamfer(chamfer) => chamfer_note::text(chamfer, &style)?,
        };
        Ok(match &self.text {
            Some(text) => TEXT.shown(text, &said),
            None => said,
        })
    }
}

impl Document {
    /// Writes in the callouts of this design's drawings the text each last had, by drawing and note, for a
    /// file's copy, as [`Document::keep_last_good`] writes a dimension's last value: so one whose feature
    /// goes while the file is closed says what it last said.
    pub fn keep_last_texts(&mut self, texts: &BTreeMap<(u64, u64), String>) {
        for drawing in &mut self.drawings {
            let id = drawing.id;
            for (&(_, note), text) in texts.range((id, 0)..=(id, u64::MAX)) {
                let last = Content(vec![Part::Text(text.clone())]);
                let Some(at) = drawing.notes.index_of(note) else { continue };
                let new = drawing.notes.by_id(note).is_some_and(|n| n.callout.is_some() && n.content != last) && last.validate().is_ok();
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
