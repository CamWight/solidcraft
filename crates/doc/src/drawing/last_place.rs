//! Where the ends of a drawing's annotations were last found (#25795, #36966): what a dimension measured
//! and read, a note's and a balloon's leaders, a frame's and a datum feature's, what a placed symbol is on, and
//! what a centre mark, a centre line and a pitch circle stand on. A sheet draws one the model has lost since
//! there, in a drawing opened again as before it was closed.
//!
//! Every place is kept and not only a lost one's: a save reads nothing of the model, so it can't tell which
//! are lost, and one lost while its drawing was closed has its place too. A place is as its sheet last drew
//! it, or, when that hasn't been since the file was opened, as the file has it.
//!
//! They are one field of the drawing and not one of each record: the last release sets aside a whole
//! record with a field it doesn't know, and keeps such a field of the drawing. It also refuses to delete
//! any object whose id a field it doesn't know holds, so no entry here holds a bare id ([`KEY`]).
//!
//! Each place says what it was found for ([`named`]), so an end put onto something else since has none:
//! a leader to a wrong place is worse than none.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};

use super::Drawing;
use super::balloon::{Balloon, MAX_BALLOONS};
use super::centre_circle::{CentreCircle, MAX_CENTRE_CIRCLES, MAX_CIRCLE_HOLES};
use super::centre_line::{CentreLine, LineEnds, MAX_CENTRE_LINES};
use super::centre_mark::{CentreMark, MAX_CENTRE_MARKS};
use super::dimension::{Dimension, LastSeen, MAX_DIMENSIONS, VALUE_PARTS, rounded};
use super::gdt::{Controls, MAX_DATUM_FEATURES, MAX_FEATURE_FRAMES};
use super::note::{MAX_NOTES, Note};
use super::symbol::{MAX_PLACEMENTS, PlacedSymbol};
use crate::format::MAX_REAL;
use crate::{Document, ids};

/// The drawing's field they are saved in.
pub(super) const FIELD: &str = "last_places";
/// What an entry's key starts with, before its annotation's id.
const KEY: &str = "on-";
/// The most places one annotation has: a note's leaders or the ends of anything else.
const MAX_PLACES: usize = 1024;
/// The most points or numbers at one place: a pitch circle's centre and its holes'.
const MAX_AT: usize = MAX_CIRCLE_HOLES + 1;
/// The most annotations with places: as many as a drawing has of every kind that has any.
const MAX_OBJECTS: usize = MAX_DIMENSIONS
    + MAX_NOTES
    + MAX_BALLOONS
    + MAX_FEATURE_FRAMES
    + MAX_DATUM_FEATURES
    + MAX_CENTRE_MARKS
    + MAX_CENTRE_LINES
    + MAX_CENTRE_CIRCLES
    + MAX_PLACEMENTS;
/// How finely a place is kept at least, in millimetres on paper: far finer than any line is wide.
const PAPER_STEP_MM: f64 = 0.001;

/// What `reference` is called among an annotation's places: a digest of it as a drawing saves it, the
/// same in every build, so a file's is found again.
pub fn named(reference: &impl Serialize) -> String {
    let text = serde_json::to_vec(reference).unwrap_or_default();
    Sha256::digest(&text).iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

/// To how many parts of a model millimetre a place is kept on a view drawn at `scale`: a thousand, or by tens as
/// many as are within [`PAPER_STEP_MM`] of each other on paper. Never fewer on a reduced view: a number is read
/// between places, and a lost reference is looked for at one.
pub(super) fn parts_of_mm(scale: f64) -> f64 {
    let mut parts = 1e3;
    while parts < 1e6 && scale > PAPER_STEP_MM * parts {
        parts *= 10.0;
    }
    parts
}

impl Dimension {
    /// What the place it was measured at is called ([`named`]).
    pub fn end_named(&self) -> String {
        named(&self.kind)
    }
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

impl PlacedSymbol {
    /// What the end of its anchor is called ([`named`]).
    pub fn end_named(&self) -> String {
        named(&self.anchor)
    }
}

/// Where one end was last found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LastPlace {
    /// What it was found for ([`named`]).
    pub of: String,
    /// The points it was at, in the design's frame.
    pub points: Vec<[f64; 3]>,
    /// The radii there, in model millimetres; or what a dimension read there, as [`LastSeen::values`] has it.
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

    /// It as a drawing keeps it, its points to one of `parts` of a millimetre. `was`, the place the drawing
    /// has already, stays when it says the same: a model built again differs in its last digits, and that
    /// is no change to a file.
    fn kept(mut self, parts: f64, was: Option<&LastPlace>) -> LastPlace {
        if let Some(was) = was.filter(|was| was.says(&self, parts)) {
            return was.clone();
        }
        for c in self.points.iter_mut().flatten() {
            *c = rounded(*c, parts);
        }
        self
    }

    /// Whether it says what `other` does: every point nearer than one of `parts` of a millimetre, and every
    /// number the same to the digits one is kept to. A whole part is another place, so one rounded to it stays there.
    fn says(&self, other: &LastPlace, parts: f64) -> bool {
        let near = |a: &f64, b: &f64, step: f64| (a - b).abs() <= step;
        let points = self.points.iter().flatten().zip(other.points.iter().flatten());
        self.points.len() == other.points.len()
            && self.values.len() == other.values.len()
            && points.into_iter().all(|(a, b)| near(a, b, 0.9 / parts))
            && self.values.iter().zip(&other.values).all(|(a, b)| near(a, b, 1.5 / VALUE_PARTS))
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

/// The last places of a drawing's annotations, by annotation id, each in its ends' order.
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

/// What the entry of annotation `object` is under.
pub(super) fn key(object: u64) -> String {
    format!("{KEY}{}", ids::encode(object))
}

impl Serialize for LastPlaces {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(self.0.iter().map(|(object, places)| (key(*object), places)))
    }
}

impl<'de> Deserialize<'de> for LastPlaces {
    /// Passes over what isn't an entry a drawing may hold: a place lost costs a dashed leader, and is no
    /// reason to refuse the drawing.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        let mut read = LastPlaces::default();
        for (key, places) in value.as_object().filter(|map| map.len() <= MAX_OBJECTS).into_iter().flatten() {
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
        one(self.dimension(object).map(Dimension::end_named))
            .or_else(|| self.notes.by_id(object).map(Note::ends_named))
            .or_else(|| one(self.balloons.by_id(object).map(Balloon::end_named)))
            .or_else(|| one(controls()))
            .or_else(|| one(self.centre_marks.by_id(object).map(CentreMark::end_named)))
            .or_else(|| one(self.centre_lines.by_id(object).map(CentreLine::end_named)))
            .or_else(|| one(self.centre_circles.by_id(object).map(CentreCircle::end_named)))
            .or_else(|| one(self.placed_symbols.by_id(object).map(PlacedSymbol::end_named)))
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
        self.last_places = Arc::new(self.places_with(&BTreeMap::new()));
    }

    /// `at`, where end `of` of annotation `object` was last found, as its file keeps it: what is lost is drawn
    /// from there, so its sheet prints the same before the file is closed and once it is opened again.
    pub fn as_kept(&self, object: u64, of: &str, at: &LastSeen) -> LastSeen {
        let parts = self.place_parts(self.view_under(object));
        LastPlace::new(of.to_string(), at).kept(parts, self.last_places.get(object, of)).at()
    }

    /// To how many parts of a millimetre a place on `view`, or on no view, is kept ([`parts_of_mm`]).
    fn place_parts(&self, view: Option<u64>) -> f64 {
        let resolved = view.and_then(|view| self.resolve_view(view).ok());
        parts_of_mm(resolved.map_or(1.0, |view| view.scale.value.factor()))
    }

    /// The last place of each end its annotations have: as `seen` has it, by drawing and annotation id, else
    /// as it is kept already.
    fn places_with(&self, seen: &BTreeMap<(u64, u64), Vec<LastPlace>>) -> LastPlaces {
        let of = self.id;
        let objects: BTreeSet<u64> = self.last_places.objects().chain(seen.range((of, 0)..=(of, u64::MAX)).map(|((_, object), _)| *object)).collect();
        let mut kept = LastPlaces::default();
        let mut parts: BTreeMap<Option<u64>, f64> = BTreeMap::new();
        for object in objects {
            let now = seen.get(&(of, object));
            let view = self.view_under(object);
            let parts = *parts.entry(view).or_insert_with(|| self.place_parts(view));
            // Two leaders to one edge end at one place.
            let mut ends = self.ends_named(object);
            let mut said = BTreeSet::new();
            ends.retain(|end| said.insert(end.clone()));
            let places = ends.into_iter().filter_map(|end| {
                let was = self.last_places.get(object, &end);
                let now = now.and_then(|places| places.iter().find(|place| place.of == end && place.holds()));
                now.map(|now| now.clone().kept(parts, was)).or_else(|| was.cloned())
            });
            kept.set(object, places);
        }
        kept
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
    /// Keeps where each annotation was last `seen`, by drawing and annotation id, in its drawing, as a
    /// design's file does. An end not in it keeps the place its drawing has; one no annotation has any more
    /// goes, and so does a place no drawing may hold, so the file still opens. A drawing with nothing new
    /// stays shared.
    pub fn keep_last_places(&mut self, seen: &BTreeMap<(u64, u64), Vec<LastPlace>>) {
        for drawing in &mut self.drawings {
            let kept = drawing.places_with(seen);
            if kept != *drawing.last_places {
                Arc::make_mut(drawing).last_places = Arc::new(kept);
            }
        }
    }
}

#[cfg(test)]
#[path = "last_place_tests.rs"]
mod tests;
