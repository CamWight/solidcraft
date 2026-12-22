//! What a sheet draws for an annotation that has lost its reference to the model (#25795, #36966): the
//! one look every kind takes. [`Status::is_lost`](solidcraft_doc::drawing::dimension::Status::is_lost)
//! says what is lost; it is drawn where it was last seen, in a group of
//! [`ObjectKind::Lost`](solidcraft_geom::paper::ObjectKind), whose colour and place under everything true
//! every writer knows. Its lines are dashed and end in no arrowhead, a [`cross`] stands at each end that is lost,
//! the drawing's own [`word`] for lost is on a line under its text, and a dimension's number, which is
//! no longer true, has a [`strike`] through it.
//!
//! [`DimensionValues`] is what this session has read of each dimension, so a lost one has a last place.

use std::collections::BTreeMap;
use std::sync::Arc;

use cad_values::{Seg2, Vec2};
use solidcraft_doc::drawing::Drawing;
use solidcraft_doc::drawing::dimension::{Dimension, DimensionKind, LastSeen, Resolved};
use solidcraft_geom::paper::line::{LineGroup, LineKind};
use solidcraft_geom::paper::{Dashes, Item};
use solidcraft_sketch::{PaperFonts, TextStyle};

use crate::drawing_dimension_paper::{Text, text_box};

/// How wide and high a cross is: an arrowhead's length, which it stands in the place of.
pub(crate) const CROSS_MM: f64 = 3.0;
/// The strike's width and how far it runs past the number on each side, for each millimetre of the
/// number's capitals: near twice its strokes, so it reads as a line through them at every text height.
const STRIKE_WIDTH: f64 = 0.18;
const STRIKE_PAST: f64 = 0.5;

/// The dashes of a lost annotation's lines in `group`.
pub(crate) fn dashes(group: LineGroup) -> Option<Dashes> {
    LineKind::Lost.dashes_mm(group).map(|lengths| Dashes { lengths_mm: lengths.to_vec(), phase_mm: 0.0 })
}

/// The cross where an end lost at `at` was, solid and as wide as a visible edge: its two strokes.
pub(crate) fn cross(at: Vec2, group: LineGroup) -> [Item; 2] {
    [1.0, -1.0].map(|up| {
        let arm = Vec2::new(1.0, up) * (CROSS_MM * 0.5);
        let path = vec![Seg2::Line { a: at - arm, b: at + arm }];
        Item::Stroke { path, closed: false, width_mm: LineKind::Visible.width_mm(group), pattern: None }
    })
}

/// The line through a lost dimension's number, its box `half` in size round `centre`, running along
/// `dir`, its capitals `cap_mm` high: through the middle of its one line (`level`), or from corner to
/// corner of a number on several, so it crosses them all.
pub(crate) fn strike(centre: Vec2, dir: Vec2, half: Vec2, level: bool, cap_mm: f64) -> Item {
    let [low, _, high, _] = text_box(centre, dir, if level { Vec2::new(half.x, 0.0) } else { half });
    let past = dir * (STRIKE_PAST * cap_mm);
    Item::Stroke { path: vec![Seg2::Line { a: low - past, b: high + past }], closed: false, width_mm: STRIKE_WIDTH * cap_mm, pattern: None }
}

/// The word for what has lost its reference, in the drawing's own language and `lettering`, for the line
/// under a text of its height ([`Text::struck`]): set there by the font's own line spacing. It is never
/// part of what a text saves.
pub(crate) fn word(lettering: &PaperFonts, cap_mm: f64) -> Text {
    let word = solidcraft_ui_text::shared_text(lettering.language(), "drawing.lost").unwrap_or_default();
    Text::set(Some(&format!("\n{word}")), cap_mm, lettering, &TextStyle::default())
}

/// What the drawings' dimensions last read this session, by drawing and dimension id. Only the file's
/// copy of the document keeps any of it ([`crate::as_saved`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct DimensionValues {
    /// Each number a command read: the file's last good value.
    read: BTreeMap<(u64, u64), f64>,
    /// How each dimension stood when a sheet last drew it or a command last read it.
    seen: BTreeMap<(u64, u64), Seen>,
}

#[derive(Clone, Debug, PartialEq)]
struct Seen {
    lost: bool,
    /// The document's revision it was read at.
    revision: u64,
    /// What it read and where, for each thing it has measured, the newest last: a repair undone goes
    /// back to where the dimension stood before it.
    last: Vec<(DimensionKind, Arc<LastSeen>)>,
}

impl DimensionValues {
    pub(crate) fn is_empty(&self) -> bool {
        self.read.is_empty() && self.seen.is_empty()
    }

    pub(crate) fn insert(&mut self, key: (u64, u64), value: f64) {
        self.read.insert(key, value);
    }

    pub(crate) fn get(&self, key: &(u64, u64)) -> Option<&f64> {
        self.read.get(key)
    }

    /// Each number a command read, for [`solidcraft_doc::Document::keep_last_good`].
    pub(crate) fn read(&self) -> &BTreeMap<(u64, u64), f64> {
        &self.read
    }

    /// Dimension `key`, measuring `kind`, was read at `revision`: `lost` or not, and with the `last` place
    /// it was found at, when it has one.
    pub(crate) fn saw(&mut self, key: (u64, u64), kind: &DimensionKind, lost: bool, last: Option<Arc<LastSeen>>, revision: u64) {
        let seen = self.seen.entry(key).or_insert_with(|| Seen { lost, revision, last: Vec::new() });
        (seen.lost, seen.revision) = (lost, revision);
        let Some(last) = last else { return };
        match seen.last.iter().position(|(of, _)| of == kind) {
            Some(at) => {
                let (of, _) = seen.last.remove(at);
                seen.last.push((of, last));
            }
            None => seen.last.push((kind.clone(), last)),
        }
    }

    /// Dimension `id` of `drawing` was read as `resolved` has it at `revision` ([`DimensionValues::saw`]).
    pub(crate) fn saw_now(&mut self, drawing: &Drawing, id: u64, resolved: &Resolved, revision: u64) {
        let Some(record) = drawing.dimension(id) else { return };
        let lost = resolved.status.is_lost();
        let last = if lost { self.last_seen(drawing.id, record) } else { LastSeen::of(resolved).map(Arc::new) };
        self.saw((drawing.id, id), &record.kind, lost, last, revision);
    }

    /// Where `record` of drawing `drawing` was last found and what it read there: this session, else as
    /// its file saved it, else this session measuring something else (a changed direction).
    pub(crate) fn last_seen(&self, drawing: u64, record: &Dimension) -> Option<Arc<LastSeen>> {
        let seen = self.seen.get(&(drawing, record.id)).map_or(&[][..], |seen| &seen.last);
        let same = seen.iter().find(|(of, _)| *of == record.kind).map(|(_, last)| last);
        same.or(record.last_seen.as_ref()).or(seen.last().map(|(_, last)| last)).cloned()
    }

    /// Each dimension seen this session, for [`solidcraft_doc::Document::keep_last_seen`]: a lost one with
    /// its last place, any other with none. A lost one this session has no place of keeps its file's.
    pub(crate) fn lost(&self) -> impl Iterator<Item = ((u64, u64), Option<&Arc<LastSeen>>)> {
        self.seen.iter().filter_map(|(key, seen)| match seen.last.last() {
            Some((_, last)) if seen.lost => Some((*key, Some(last))),
            None if seen.lost => None,
            _ => Some((*key, None)),
        })
    }

    /// The dimensions last read at another `revision`, by drawing.
    pub(crate) fn behind(&self, revision: u64) -> BTreeMap<u64, Vec<u64>> {
        let mut behind: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for ((drawing, dimension), _) in self.seen.iter().filter(|(_, seen)| seen.revision != revision) {
            behind.entry(*drawing).or_default().push(*dimension);
        }
        behind
    }
}
