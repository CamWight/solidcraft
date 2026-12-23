//! Where the ends of a drawing's annotations were last found, for those the model has lost since
//! (#25795, #36966): a note's and a balloon's leaders, a frame's and a datum feature's, and what a centre
//! mark, a centre line and a pitch circle stand on. A sheet draws a lost one there, in a drawing opened
//! again as before it was closed. A dimension keeps its own ([`super::dimension::LastSeen`]).
//!
//! They are one field of the drawing and not one of each record: the last release sets aside a whole
//! record with a field it doesn't know, and keeps such a field of the drawing. It also refuses to delete
//! any object whose id a field it doesn't know holds, so no entry here holds a bare id ([`KEY`]).
//!
//! Each place says what it was found for ([`named`]), so an end put onto something else since has none:
//! a leader to a wrong place is worse than none.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};

use super::Drawing;
use super::balloon::Balloon;
use super::centre_circle::{CentreCircle, MAX_CIRCLE_HOLES};
use super::centre_line::{CentreLine, LineEnds};
use super::centre_mark::CentreMark;
use super::dimension::LastSeen;
use super::gdt::Controls;
use super::note::Note;
use crate::format::MAX_REAL;
use crate::{Document, ids};

/// What an entry's key starts with, before its annotation's id.
const KEY: &str = "on-";
/// The most places one annotation has: a note's leaders or the ends of anything else.
const MAX_PLACES: usize = 1024;
/// The most points or numbers at one place: a pitch circle's centre and its holes'.
const MAX_AT: usize = MAX_CIRCLE_HOLES + 1;

/// What `reference` is called among an annotation's places: a digest of it as a drawing saves it, the
/// same in every build, so a file's is found again.
pub fn named(reference: &impl Serialize) -> String {
    let text = serde_json::to_vec(reference).unwrap_or_default();
    Sha256::digest(&text).iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

impl Note {
    /// What each of its ends is called ([`named`]): its anchor's, then its branches'.
    pub fn ends_named(&self) -> Vec<String> {
        std::iter::once(named(&self.anchor)).chain(self.branches.iter().map(named)).collect()
    }
}

impl Balloon {
    /// What the end of its leader is called ([`named`]).
    pub fn end_named(&self) -> String {
        named(&(&self.edge, self.along))
    }
}

impl Controls {
    /// What the end of a frame's or a datum feature's leader is called ([`named`]).
    pub fn end_named(&self) -> String {
        named(self)
    }
}

impl CentreMark {
    /// What the place it stands at is called ([`named`]).
    pub fn end_named(&self) -> String {
        named(&(&self.edge, &self.along))
    }
}

impl CentreLine {
    /// What the place it stands at is called ([`named`]).
    pub fn end_named(&self) -> String {
        match &self.runs {
            LineEnds::Points { a, b } => named(&(a, b)),
            LineEnds::Between { a, b } => named(&(a, b)),
        }
    }
}

impl CentreCircle {
    /// What the place it stands at is called ([`named`]).
    pub fn end_named(&self) -> String {
        named(&self.holes)
    }
}

/// Where one end was last found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LastPlace {
    /// What it was found for ([`named`]).
    pub of: String,
    /// The points it was at, in the design's frame.
    pub points: Vec<[f64; 3]>,
    /// The radii there, in model millimetres.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<f64>,
}

impl LastPlace {
    /// `at` as the last place of end `of`.
    pub fn new(of: String, at: &LastSeen) -> LastPlace {
        LastPlace { of, points: at.points.clone(), values: at.values.clone() }
    }

    /// The place itself.
    pub fn at(&self) -> LastSeen {
        LastSeen { points: self.points.clone(), values: self.values.clone() }
    }

    /// Whether a drawing may hold it.
    fn holds(&self) -> bool {
        let known = |value: &f64| value.abs() <= MAX_REAL;
        self.of.len() == 16
            && self.of.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            && (1..=MAX_AT).contains(&self.points.len())
            && self.values.len() <= MAX_AT
            && self.points.iter().flatten().chain(&self.values).all(known)
    }
}

/// The last places of a drawing's lost annotations, by annotation id, each in its ends' order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LastPlaces(BTreeMap<u64, Vec<LastPlace>>);

impl LastPlaces {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Where end `of` of annotation `object` was last found.
    pub fn get(&self, object: u64, of: &str) -> Option<&LastPlace> {
        self.0.get(&object)?.iter().find(|place| place.of == of)
    }

    /// The annotations with a place kept.
    pub fn objects(&self) -> impl Iterator<Item = u64> + '_ {
        self.0.keys().copied()
    }

    /// Keeps `places` as all there is of `object`, but for those no drawing may hold: none takes it out.
    pub fn set(&mut self, object: u64, places: impl IntoIterator<Item = LastPlace>) {
        let places: Vec<LastPlace> = places.into_iter().filter(LastPlace::holds).take(MAX_PLACES).collect();
        if places.is_empty() {
            self.0.remove(&object);
        } else {
            self.0.insert(object, places);
        }
    }
}

impl Serialize for LastPlaces {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(self.0.iter().map(|(object, places)| (format!("{KEY}{}", ids::encode(*object)), places)))
    }
}

impl<'de> Deserialize<'de> for LastPlaces {
    /// Passes over what isn't an entry a drawing may hold: a place lost costs a dashed leader, and is no
    /// reason to refuse the drawing.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        let mut read = LastPlaces::default();
        for (key, places) in value.as_object().into_iter().flatten() {
            let Some(object) = key.strip_prefix(KEY).and_then(ids::decode) else { continue };
            let places = places.as_array().into_iter().flatten().filter_map(|place| LastPlace::deserialize(place).ok());
            read.set(object, places);
        }
        Ok(read)
    }
}

impl Drawing {
    /// What each end of annotation `object` is called ([`named`]), in order: none for an object that isn't
    /// an annotation with places here.
    pub fn ends_named(&self, object: u64) -> Vec<String> {
        let one = |named: Option<String>| named.map(|named| vec![named]);
        let controls = || {
            let frame = self.feature_frames.by_id(object).map(|frame| &frame.controls);
            frame.or_else(|| self.datum_features.by_id(object).map(|datum| &datum.controls)).map(Controls::end_named)
        };
        self.notes
            .by_id(object)
            .map(Note::ends_named)
            .or_else(|| one(self.balloons.by_id(object).map(Balloon::end_named)))
            .or_else(|| one(controls()))
            .or_else(|| one(self.centre_marks.by_id(object).map(CentreMark::end_named)))
            .or_else(|| one(self.centre_lines.by_id(object).map(CentreLine::end_named)))
            .or_else(|| one(self.centre_circles.by_id(object).map(CentreCircle::end_named)))
            .unwrap_or_default()
    }

    /// Whether it keeps a place for an annotation that is gone, or for an end one no longer has.
    pub fn has_stray_places(&self) -> bool {
        self.last_places.0.iter().any(|(object, places)| {
            let ends = self.ends_named(*object);
            places.iter().any(|place| !ends.contains(&place.of))
        })
    }

    /// Takes out the places [`Drawing::has_stray_places`] finds.
    pub fn drop_stray_places(&mut self) {
        let mut kept = LastPlaces::default();
        for (object, places) in &self.last_places.0 {
            let ends = self.ends_named(*object);
            kept.set(*object, places.iter().filter(|place| ends.contains(&place.of)).cloned());
        }
        self.last_places = Arc::new(kept);
    }

    /// What each kept place's annotation calls its ends, before their references are rewritten to name the
    /// same things otherwise ([`Drawing::rename_places`]).
    pub(super) fn places_named(&self) -> Vec<(u64, Vec<String>)> {
        self.last_places.objects().map(|object| (object, self.ends_named(object))).collect()
    }

    /// Calls each kept place by what its end is called now, `was` being what they were called before.
    pub(super) fn rename_places(&mut self, was: Vec<(u64, Vec<String>)>) {
        for (object, was) in was {
            let now = self.ends_named(object);
            for place in Arc::make_mut(&mut self.last_places).0.get_mut(&object).into_iter().flatten() {
                if let Some(named) = was.iter().position(|of| *of == place.of).and_then(|at| now.get(at)) {
                    place.of.clone_from(named);
                }
            }
        }
    }
}

impl Document {
    /// Keeps `places` as all there is of each annotation in it, by drawing and annotation id, in its
    /// drawing, as a design's file does: none takes out one found again. One no annotation has any more
    /// goes too. A drawing with nothing new stays shared.
    pub fn keep_last_places(&mut self, places: &BTreeMap<(u64, u64), Vec<LastPlace>>) {
        for drawing in &mut self.drawings {
            let id = drawing.id;
            let mut kept = drawing.last_places.clone();
            for ((_, object), places) in places.range((id, 0)..=(id, u64::MAX)) {
                Arc::make_mut(&mut kept).set(*object, places.iter().cloned());
            }
            if kept != drawing.last_places {
                Arc::make_mut(drawing).last_places = kept;
            }
            if drawing.has_stray_places() {
                Arc::make_mut(drawing).drop_stray_places();
            }
        }
    }
}

#[cfg(test)]
#[path = "last_place_tests.rs"]
mod tests;
