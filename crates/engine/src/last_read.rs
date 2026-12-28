//! What a session last read of its drawings: each dimension's value and each callout's text (#36468), kept
//! for the file's copy of the design ([`crate::as_saved`]) and for one that can't be read now. A read
//! is no change to undo or to ask about saving, so neither is written in the design itself.

use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};

use solidcraft_doc::Document;
use solidcraft_sketch::Rich;

/// The last value of each dimension read, by drawing and dimension, and the last text of each callout.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct DimensionValues {
    values: BTreeMap<(u64, u64), f64>,
    texts: BTreeMap<(u64, u64), Rich<String>>,
}

impl Deref for DimensionValues {
    type Target = BTreeMap<(u64, u64), f64>;
    fn deref(&self) -> &Self::Target {
        &self.values
    }
}

impl DerefMut for DimensionValues {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.values
    }
}

impl DimensionValues {
    /// Whether nothing was read, no value and no text.
    pub(crate) fn is_empty(&self) -> bool {
        self.values.is_empty() && self.texts.is_empty()
    }

    /// The text callout `note` of `drawing` last had this session.
    pub(crate) fn text(&self, drawing: u64, note: u64) -> Option<&Rich<String>> {
        self.texts.get(&(drawing, note))
    }

    pub(crate) fn keep_text(&mut self, drawing: u64, note: u64, text: &Rich<String>) {
        if self.text(drawing, note) != Some(text) {
            self.texts.insert((drawing, note), text.clone());
        }
    }

    /// Writes what was last read in `design`, a file's copy.
    pub(crate) fn write(&self, design: &mut Document) {
        design.keep_last_good(&self.values);
        design.keep_last_texts(&self.texts);
    }
}
