//! What a sheet draws for an annotation that has lost its reference to the model (#25795, #36966): the
//! one look every kind takes. [`Status::is_lost`](solidcraft_doc::drawing::dimension::Status::is_lost)
//! says what is lost; it is drawn where it was last seen, in a group of
//! [`ObjectKind::Lost`](solidcraft_geom::paper::ObjectKind), whose colour and place under everything true
//! every writer knows. Its lines are dashed and end in no arrowhead, a [`cross`] stands at each end that is lost,
//! the drawing's own [`word`] for lost is on a line under its text, and a dimension's number, which is
//! no longer true, has a [`strike`] through it.
//!
//! What stays on the sheet when it loses its reference, a note, a balloon, a frame, a datum feature, a
//! placed symbol or a revision tag, is still true: nothing in it is struck out, and [`Lost`] draws the
//! rest of the look for each of them. A centre mark, centre line or pitch circle is drawn as it last
//! stood ([`restroked`]), with the crosses and the word that [`Lost`] draws.
//!
//! [`DimensionValues`] is what this session has read of each dimension, so a lost one has a last place,
//! and where it last found the ends of everything else.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use cad_values::{Seg2, Vec2, Vec3};
use solidcraft_doc::Document;
use solidcraft_doc::drawing::Drawing;
use solidcraft_doc::drawing::dimension::{Dimension, DimensionKind, LastSeen, Resolved, Status};
use solidcraft_doc::drawing::last_place::LastPlace;
use solidcraft_geom::Aabb2;
use solidcraft_geom::drawing_view::ViewFrame;
use solidcraft_geom::paper::line::{LineGroup, LineKind};
use solidcraft_geom::paper::{Dashes, Group, Item, ObjectKind};
use solidcraft_sketch::{PaperFonts, TextStyle};

use crate::drawing_dimension_paper::{GAP_MM, OnPaper, Text, placed, text_box};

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

/// What an annotation whose own words are still true draws for the ends it has lost: a dashed line to
/// each from where it was last seen, its cross, and the word.
pub(crate) struct Lost<'a> {
    /// The box round what the word goes under.
    pub(crate) block: Aabb2,
    /// Each lost leader's points, from its lost end.
    pub(crate) lines: Vec<Vec<Vec2>>,
    /// Where the crosses stand.
    pub(crate) crosses: Vec<Vec2>,
    pub(crate) group: LineGroup,
    pub(crate) lettering: &'a PaperFonts,
    /// The height of the word's capitals: its text's.
    pub(crate) cap_mm: f64,
}

impl Lost<'_> {
    /// Draws them with `on`, the annotation as it stands. With `whole`, nothing it points at is found: all of
    /// it is lost, in one group. Otherwise only these are, in the group given back, and `on` keeps
    /// what is found.
    pub(crate) fn draw(self, on: &mut OnPaper, whole: bool) -> Option<Group> {
        let Lost { block, lines, crosses, group, lettering, cap_mm } = self;
        if !(block.min.is_finite() && block.max.is_finite()) {
            return None;
        }
        let mut items: Vec<Item> = lines.iter().filter_map(|line| dashed(line, group)).collect();
        items.extend(crosses.into_iter().flat_map(|at| cross(at, group)));
        let word = word(lettering, cap_mm);
        if !word.runs.is_empty() {
            let around: Vec<&Vec<Vec2>> = lines.iter().chain(on.layout.lines.iter().map(|(_, line)| line)).filter(|line| line.len() > 1).collect();
            let (centre, stands) = word_place(block, &word, cap_mm, &around);
            on.layout.text_boxes.push(stands);
            items.extend(placed(word.runs, word.half, cap_mm, centre, Vec2::X));
        }
        on.pending |= word.pending;
        on.why = on.why.take().or(word.why);
        on.fonts.extend(word.fonts);
        if whole {
            on.group.kind = ObjectKind::Lost;
            on.group.items.extend(items);
            return None;
        }
        Some(Group { object: on.group.object, kind: ObjectKind::Lost, items })
    }
}

/// A lost line through `points`, dashed; none for fewer than two.
fn dashed(points: &[Vec2], group: LineGroup) -> Option<Item> {
    let path: Vec<Seg2> = points.array_windows().map(|&[a, b]| Seg2::Line { a, b }).collect();
    (!path.is_empty()).then(|| Item::Stroke { path, closed: false, width_mm: LineKind::Lost.width_mm(group), pattern: dashes(group) })
}

/// `group`, a centre annotation's strokes, each as a lost line is drawn.
pub(crate) fn restroked(group: Group, line: LineGroup) -> Group {
    let items = group.items.into_iter().map(|item| match item {
        Item::Stroke { path, closed, .. } => Item::Stroke { path, closed, width_mm: LineKind::Lost.width_mm(line), pattern: dashes(line) },
        other => other,
    });
    Group { object: group.object, kind: ObjectKind::Lost, items: items.collect() }
}

/// Where `word` goes with `block`, as [`placed`] takes it, and the box its line stands in: under the block
/// as a second line of its text is, or over it when one of `lines` runs through that place.
fn word_place(block: Aabb2, word: &Text, cap_mm: f64, lines: &[&Vec<Vec2>]) -> (Vec2, [Vec2; 4]) {
    let middle = block.center();
    // The word is set a line down in its own box: the font's pitch under a first line that is empty.
    let pitch = word.half.y * 2.0 - cap_mm;
    let (down, up) = (cap_mm - word.half.y, word.half.y + pitch - cap_mm);
    let at = |y: f64| {
        let centre = Vec2::new(middle.x, y);
        let line = centre + Vec2::new(0.0, cap_mm * 0.5 - word.half.y);
        (centre, text_box(line, Vec2::X, Vec2::new(word.half.x, cap_mm * 0.5)))
    };
    let clear = |stands: [Vec2; 4]| {
        lines.iter().all(|line| cad_geom::vec_geom::polyline_outside_rect(line, stands, 0.0).first().is_some_and(|run| run == *line))
    };
    let (under, over) = (at(block.min.y + down), at(block.max.y + up));
    if clear(under.1) || !clear(over.1) { under } else { over }
}

/// Where the cross of an annotation in `block` stands when the place of its lost end isn't known: at the
/// left of it, as a lost dimension's with no last place does.
pub(crate) fn beside(block: Aabb2) -> Vec2 {
    let middle = block.center();
    Vec2::new(block.min.x - (GAP_MM + CROSS_MM * 0.5), middle.y)
}

/// How an end of something other than a dimension stands.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Stands {
    /// Found, there.
    Found(LastSeen),
    /// Lost, and where it was last found when that is known.
    Lost(Option<LastSeen>),
}

/// How each end of something other than a dimension stands, by what it is called
/// ([`solidcraft_doc::drawing::last_place::named`]): an end put onto something else is called something
/// else, so it has no place until it is found there. One neither found nor lost isn't listed.
pub(crate) type Places = Vec<(String, Stands)>;

/// The points of `last`, in the design's frame.
pub(crate) fn points(last: &LastSeen) -> impl Iterator<Item = Vec3> + '_ {
    last.points.iter().map(|&[x, y, z]| Vec3::new(x, y, z))
}

/// How the ends an annotation's leaders point at stand.
#[derive(Clone, Debug, Default)]
pub(crate) struct Ends {
    /// How each stands, to keep.
    pub(crate) places: Places,
    /// Whether one is lost.
    pub(crate) lost: bool,
    /// Where each lost one was last seen, when that is known.
    pub(crate) last: Vec<Vec3>,
}

impl Ends {
    /// The `ends` of `object` of `drawing`, each by its name, as it was just read.
    pub(crate) fn read<'a>(
        values: &DimensionValues,
        drawing: &Drawing,
        object: u64,
        ends: impl IntoIterator<Item = (String, &'a Status, Option<Vec3>)>,
    ) -> Ends {
        let mut read = Ends::default();
        for (name, status, point) in ends {
            if let Some(point) = point {
                read.places.push((name, Stands::Found(LastSeen::at([point], []))));
            } else if status.is_lost() {
                read.lost = true;
                let last = values.last_place(drawing, object, &name);
                read.last.extend(last.as_ref().and_then(|last| points(last).next()));
                read.places.push((name, Stands::Lost(last)));
            }
        }
        read
    }

    /// Where the lost ones were last seen, through `frame`.
    pub(crate) fn last_on(&self, frame: &ViewFrame) -> Vec<Vec2> {
        self.last.iter().map(|p| frame.to_paper(*p)).collect()
    }
}

/// What the drawings' dimensions last read this session, by drawing and dimension id. Only the file's
/// copy of the document keeps any of it ([`crate::as_saved`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct DimensionValues {
    /// Each number a command read: the file's last good value.
    read: BTreeMap<(u64, u64), f64>,
    /// How each dimension stood when a sheet last drew it or a command last read it.
    seen: BTreeMap<(u64, u64), Seen>,
    /// Where the ends of everything else were last found, by drawing, object and end.
    places: BTreeMap<(u64, u64, String), LastSeen>,
    /// How the ends of each object stood when they were last read, by drawing and object.
    ends: BTreeMap<(u64, u64), SeenEnds>,
}

#[derive(Clone, Debug, PartialEq)]
struct SeenEnds {
    /// The document's revision they were read at.
    revision: u64,
    /// The lost ones, each with its last place when that is known: what the file keeps.
    lost: Vec<(String, Option<LastSeen>)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Seen {
    lost: bool,
    /// Whether the newest of `last` is what it measures now: not when it has no place measuring that.
    placed: bool,
    /// The document's revision it was read at.
    revision: u64,
    /// What it read and where, for each thing it has measured, the newest last: a repair undone goes
    /// back to where the dimension stood before it.
    last: Vec<(DimensionKind, Arc<LastSeen>)>,
}

impl DimensionValues {
    pub(crate) fn is_empty(&self) -> bool {
        self.read.is_empty() && self.seen.is_empty() && self.ends.is_empty()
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

    /// The ends of object `key` (its drawing's id and its own) stood as `places` has them at `revision`.
    pub(crate) fn keep_places(&mut self, key: (u64, u64), places: &Places, revision: u64) {
        if places.is_empty() && !self.ends.contains_key(&key) {
            return;
        }
        let mut lost = Vec::new();
        for (name, stands) in places {
            match stands {
                Stands::Found(at) => {
                    self.places.insert((key.0, key.1, name.clone()), at.clone());
                }
                Stands::Lost(last) => lost.push((name.clone(), last.clone())),
            }
        }
        self.ends.insert(key, SeenEnds { revision, lost });
    }

    /// Where end `name` of `object` of `drawing` was last found: this session, else as its file saved it.
    pub(crate) fn last_place(&self, drawing: &Drawing, object: u64, name: &str) -> Option<LastSeen> {
        let seen = self.places.get(&(drawing.id, object, name.to_string())).cloned();
        seen.or_else(|| drawing.last_places.get(object, name).map(LastPlace::at))
    }

    /// Each object whose ends were read this session, for [`solidcraft_doc::Document::keep_last_places`]:
    /// the last places of those lost, none for one with nothing lost.
    pub(crate) fn lost_places(&self) -> BTreeMap<(u64, u64), Vec<LastPlace>> {
        let places = |seen: &SeenEnds| {
            let known = seen.lost.iter().filter_map(|(name, last)| Some((name.clone(), last.as_ref()?)));
            known.map(|(name, last)| LastPlace::new(name, last)).collect()
        };
        self.ends.iter().map(|(key, seen)| (*key, places(seen))).collect()
    }

    /// The objects of `drawing` whose ends a file saved at `revision` needs read again: those last read at
    /// another, and those its file keeps a place of that this session hasn't read.
    pub(crate) fn ends_behind(&self, drawing: &Drawing, revision: u64) -> BTreeSet<u64> {
        let of = drawing.id;
        let read = self.ends.range((of, 0)..=(of, u64::MAX)).filter(|(_, seen)| seen.revision != revision).map(|(key, _)| key.1);
        read.chain(drawing.last_places.objects().filter(|object| !self.ends.contains_key(&(of, *object)))).collect()
    }

    /// Dimension `key`, measuring `kind`, was read at `revision`: `lost` or not, and with the `last` place
    /// it was found at, when it has one.
    pub(crate) fn saw(&mut self, key: (u64, u64), kind: &DimensionKind, lost: bool, last: Option<Arc<LastSeen>>, revision: u64) {
        let seen = self.seen.entry(key).or_insert_with(|| Seen { lost, placed: false, revision, last: Vec::new() });
        (seen.lost, seen.revision) = (lost, revision);
        let was = seen.last.iter().position(|(of, _)| of == kind).map(|at| seen.last.remove(at));
        let now = match (was, last) {
            (Some((of, _)), Some(last)) => Some((of, last)),
            (None, Some(last)) => Some((kind.clone(), last)),
            (was, None) => was,
        };
        seen.placed = now.is_some();
        seen.last.extend(now);
    }

    /// Dimension `id` of `drawing` was read as `resolved` has it at `revision` ([`DimensionValues::saw`]).
    pub(crate) fn saw_now(&mut self, doc: &Document, drawing: &Drawing, id: u64, resolved: &Resolved, revision: u64) {
        let Some(record) = drawing.dimension(id) else { return };
        let last = self.last_read(doc, drawing, record, resolved).map_or_else(|| LastSeen::of(resolved).map(Arc::new), |(_, last)| last);
        self.saw((drawing.id, id), &record.kind, resolved.status.is_lost(), last, revision);
    }

    /// `record` of `drawing`, one of `doc`'s, read `now`, as it was last seen when it is lost and has been
    /// ([`Document::last_reading`]), with the place to keep of it: a set some of which is still found is
    /// kept where that is now. One a set had measuring other points is no place of what it measures.
    pub(crate) fn last_read(
        &self,
        doc: &Document,
        drawing: &Drawing,
        record: &Dimension,
        now: &Resolved,
    ) -> Option<(Resolved, Option<Arc<LastSeen>>)> {
        if !now.status.is_lost() {
            return None;
        }
        let (kind, last) = self.last_seen(drawing.id, record)?;
        let read = doc.last_reading(drawing, record, now, (kind, last));
        let keep =
            if !read.stands.is_empty() { LastSeen::of(&read).map(Arc::new) } else { (kind.points() == record.kind.points()).then(|| last.clone()) };
        Some((read, keep))
    }

    /// Where `record` of drawing `drawing` was last found and what it read there, with what it measured
    /// then: this session, else as its file saved it, else this session measuring something else (a changed
    /// direction, a set's other targets).
    fn last_seen<'a>(&'a self, drawing: u64, record: &'a Dimension) -> Option<(&'a DimensionKind, &'a Arc<LastSeen>)> {
        let seen = self.seen.get(&(drawing, record.id)).map_or(&[][..], |seen| &seen.last);
        let same = seen.iter().find(|(of, _)| *of == record.kind);
        let kept = same.map(|(of, last)| (of, last)).or(record.last_seen.as_ref().map(|last| (&record.kind, last)));
        kept.or(seen.last().map(|(of, last)| (of, last)))
    }

    /// Takes over the place the file of drawing `drawing` keeps of `record`, before an edit changes what it
    /// measures: that place is of what it measures now.
    pub(crate) fn take_over(&mut self, drawing: u64, record: &Dimension, revision: u64) {
        let seen = self.seen.get(&(drawing, record.id)).is_some_and(|seen| seen.last.iter().any(|(of, _)| *of == record.kind));
        if let Some(last) = record.last_seen.clone().filter(|_| !seen) {
            self.saw((drawing, record.id), &record.kind, true, Some(last), revision);
        }
    }

    /// Each dimension seen this session, for [`solidcraft_doc::Document::keep_last_seen`]: a lost one with
    /// its last place, any other with none. A lost one this session has no place of keeps its file's.
    pub(crate) fn lost(&self) -> impl Iterator<Item = ((u64, u64), Option<&Arc<LastSeen>>)> {
        self.seen.iter().filter_map(|(key, seen)| match seen.last.last() {
            Some((_, last)) if seen.lost && seen.placed => Some((*key, Some(last))),
            _ if seen.lost => None,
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
