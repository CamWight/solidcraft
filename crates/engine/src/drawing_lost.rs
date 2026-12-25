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
//! [`DimensionValues`] is what this session has read of each dimension and where, and where it last found the
//! ends of everything else, so a lost one has a last place. A saved file keeps every one of them, lost or not
//! ([`solidcraft_doc::drawing::last_place`]).

use std::collections::BTreeMap;
use std::sync::Arc;

use cad_values::{Seg2, Vec2, Vec3};
use solidcraft_doc::Document;
use solidcraft_doc::drawing::Drawing;
use solidcraft_doc::drawing::dimension::{Dimension, DimensionKind, LastSeen, Resolved, Status, VALUE_PARTS};
use solidcraft_doc::drawing::last_place::{LastPlace, named};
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
    Text::set(Some(&said(lettering)), cap_mm, lettering, &TextStyle::default())
}

/// What [`word`] sets: an empty first line, and the word under it.
pub(crate) fn said(lettering: &PaperFonts) -> String {
    format!("\n{}", solidcraft_ui_text::shared_text(lettering.language(), "drawing.lost").unwrap_or_default())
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
pub(crate) fn dashed(points: &[Vec2], group: LineGroup) -> Option<Item> {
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

/// The box of the text that `on` was laid out with first: an annotation's own.
pub(crate) fn text_block(on: &OnPaper) -> Option<Aabb2> {
    on.layout.text_boxes.first().map(|&[min, _, max, _]| Aabb2 { min, max })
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
    /// Where each lost one was last seen, when that is known, with its place among the ends.
    pub(crate) last: Vec<(usize, Vec3)>,
    /// The first lost one with no such place, among the ends.
    pub(crate) unplaced: Option<usize>,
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
        for (end, (name, status, point)) in ends.into_iter().enumerate() {
            if let Some(point) = point {
                read.places.push((name, Stands::Found(LastSeen::at([point], []))));
            } else if status.is_lost() {
                read.lost = true;
                let last = values.last_place(drawing, object, &name);
                match last.as_ref().and_then(|last| points(last).next()) {
                    Some(point) => read.last.push((end, point)),
                    None => read.unplaced = read.unplaced.or(Some(end)),
                }
                read.places.push((name, Stands::Lost(last)));
            }
        }
        read
    }

    /// Where the lost ones were last seen, through `frame`, each with its place among the ends.
    pub(crate) fn last_on(&self, frame: &ViewFrame) -> Vec<(usize, Vec2)> {
        self.last.iter().map(|(end, p)| (*end, frame.to_paper(*p))).collect()
    }
}

/// What the drawings' dimensions last read this session, by drawing and dimension id, and where, and where
/// every other annotation was last found. Only the file's copy of the document keeps any of it
/// ([`crate::as_saved`]). A step of the model keeps it as it was then ([`crate::Snapshot`]), so undo and redo
/// put it back with the model it was read from; each map is shared until one of them changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct DimensionValues {
    /// Each number a command read: the file's last good value.
    read: Arc<BTreeMap<(u64, u64), f64>>,
    /// What each dimension read and where, as a sheet last drew it or a command last read it, for each thing
    /// it has measured, the newest last: a repair undone goes back to where the dimension stood before it.
    seen: Arc<BTreeMap<(u64, u64), Vec<(DimensionKind, Arc<LastSeen>)>>>,
    /// Where the ends of everything else were last found, by drawing, object and end.
    places: Arc<BTreeMap<(u64, u64, String), LastSeen>>,
}

impl DimensionValues {
    pub(crate) fn is_empty(&self) -> bool {
        self.read.is_empty() && self.seen.is_empty() && self.places.is_empty()
    }

    pub(crate) fn insert(&mut self, key: (u64, u64), value: f64) {
        if self.read.get(&key) != Some(&value) {
            Arc::make_mut(&mut self.read).insert(key, value);
        }
    }

    /// Puts back what a step of the model had, `then`, and keeps what only this session's reading since has: a
    /// dimension added after the step, or what one measures since.
    pub(crate) fn put_back(&mut self, then: DimensionValues) {
        let now = std::mem::replace(self, then);
        for (key, value) in now.read.iter() {
            if !self.read.contains_key(key) {
                Arc::make_mut(&mut self.read).insert(*key, *value);
            }
        }
        for (key, at) in now.places.iter() {
            if !self.places.contains_key(key) {
                Arc::make_mut(&mut self.places).insert(key.clone(), at.clone());
            }
        }
        for (key, kinds) in now.seen.iter() {
            let had = self.seen.get(key).map_or(&[][..], Vec::as_slice);
            let since: Vec<_> = kinds.iter().filter(|(kind, _)| had.iter().all(|(of, _)| of != kind)).cloned().collect();
            if !since.is_empty() {
                Arc::make_mut(&mut self.seen).entry(*key).or_default().splice(0..0, since);
            }
        }
    }

    /// Each number a command read, for [`solidcraft_doc::Document::keep_last_good`].
    pub(crate) fn read(&self) -> &BTreeMap<(u64, u64), f64> {
        &self.read
    }

    /// The ends of object `key` (its drawing's id and its own) stand as `places` has them.
    pub(crate) fn keep_places(&mut self, key: (u64, u64), places: &Places) {
        for (name, stands) in places {
            if let Stands::Found(at) = stands {
                self.place((key.0, key.1, name.clone()), at.clone());
            }
        }
    }

    /// The end `key` was last found `at`.
    fn place(&mut self, key: (u64, u64, String), at: LastSeen) {
        if self.places.get(&key) != Some(&at) {
            Arc::make_mut(&mut self.places).insert(key, at);
        }
    }

    /// Where end `name` of `object` of `drawing` was last found, as its file keeps it ([`Drawing::as_kept`]):
    /// this session, else as that file has it.
    pub(crate) fn last_place(&self, drawing: &Drawing, object: u64, name: &str) -> Option<LastSeen> {
        let seen = self.places.get(&(drawing.id, object, name.to_string())).map(|at| drawing.as_kept(object, name, at));
        seen.or_else(|| drawing.last_places.get(object, name).map(LastPlace::at))
    }

    /// Where every annotation this session has read was last found, by drawing and annotation, for
    /// [`solidcraft_doc::Document::keep_last_places`].
    pub(crate) fn last_places(&self) -> BTreeMap<(u64, u64), Vec<LastPlace>> {
        let mut all: BTreeMap<(u64, u64), Vec<LastPlace>> = BTreeMap::new();
        for ((drawing, object, name), at) in self.places.iter() {
            all.entry((*drawing, *object)).or_default().push(LastPlace::new(name.clone(), at));
        }
        for (key, seen) in self.seen.iter() {
            all.entry(*key).or_default().extend(seen.iter().map(|(kind, last)| LastPlace::new(named(kind), last)));
        }
        all
    }

    /// Dimension `key`, measuring `kind`, was read, with the `last` place it was found at, when it has one.
    pub(crate) fn saw(&mut self, key: (u64, u64), kind: &DimensionKind, last: Option<Arc<LastSeen>>) {
        let Some(last) = last else { return };
        if self.seen.get(&key).and_then(|seen| seen.last()).is_some_and(|(of, at)| of == kind && *at == last) {
            return;
        }
        let seen = Arc::make_mut(&mut self.seen).entry(key).or_default();
        seen.retain(|(of, _)| of != kind);
        seen.push((kind.clone(), last));
    }

    /// `record` of `drawing`, one of `doc`'s, read `now`, as it was last seen when it is lost and has been
    /// ([`Document::last_reading`]), with the place to keep of it: what is still found of it is kept where
    /// that is now. One a set had measuring other points is no place of what it measures.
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
        let (kind, last) = self.last_seen(drawing, record)?;
        let read = doc.last_reading(drawing, record, now, (kind, &last));
        let as_read = !read.stands.is_empty() || record.kind.points().is_empty();
        let keep = if as_read { LastSeen::of(&read).map(Arc::new) } else { (kind.points() == record.kind.points()).then_some(last) };
        Some((read, keep))
    }

    /// Where `record` of `drawing` was last found and what it read there, as its file keeps it
    /// ([`Drawing::as_kept`]), with what it measured then: this session, else as that file has it, else this
    /// session measuring something else (a changed direction, a set's other targets).
    fn last_seen<'a>(&'a self, drawing: &Drawing, record: &'a Dimension) -> Option<(&'a DimensionKind, Arc<LastSeen>)> {
        let seen = self.seen.get(&(drawing.id, record.id)).map_or(&[][..], Vec::as_slice);
        let kept = |of: &DimensionKind, last: &LastSeen| Arc::new(drawing.as_kept(record.id, &named(of), last));
        let same = seen.iter().find(|(of, _)| *of == record.kind).map(|(of, last)| (of, kept(of, last)));
        let other = || seen.last().map(|(of, last)| (of, kept(of, last)));
        same.or_else(|| Some((&record.kind, Self::saved(drawing, record)?))).or_else(other)
    }

    /// The place `drawing`'s file keeps of `record`, for what it measures now.
    fn saved(drawing: &Drawing, record: &Dimension) -> Option<Arc<LastSeen>> {
        drawing.last_places.get(record.id, &record.end_named()).map(|last| Arc::new(last.at()))
    }

    /// The number `record` of `drawing` last read: where it was last seen, to all the digits a command read
    /// there, else what a command or its file last had.
    pub(crate) fn last_good(&self, drawing: &Drawing, record: &Dimension) -> Option<f64> {
        let read = self.read.get(&(drawing.id, record.id)).copied().or(record.last_good);
        let seen = self.last_seen(drawing, record).filter(|(kind, _)| **kind == record.kind).and_then(|(_, last)| last.values.first().copied());
        let same = |seen: f64| read.filter(|read| (read - seen).abs() <= 1.0 / VALUE_PARTS).unwrap_or(seen);
        seen.map(same).or(read)
    }

    /// Takes over the place `drawing`'s file keeps of `record`, before an edit changes what it measures: that
    /// place is of what it measures now.
    pub(crate) fn take_over(&mut self, drawing: &Drawing, record: &Dimension) {
        let key = (drawing.id, record.id);
        if !self.seen.get(&key).is_some_and(|seen| seen.iter().any(|(of, _)| *of == record.kind)) {
            self.saw(key, &record.kind, Self::saved(drawing, record));
        }
    }

    /// The annotation `new` of `after` is a copy of `old` of `before`, made with its view: it points at the
    /// same things, so it was last seen where that was.
    pub(crate) fn copied(&mut self, (before, old): (&Drawing, u64), (after, new): (&Drawing, u64)) {
        let key = (after.id, new);
        if let (Some(was), Some(now)) = (before.dimension(old), after.dimension(new)) {
            let last = self.last_seen(before, was).filter(|(kind, _)| **kind == was.kind).map(|(_, last)| last);
            self.saw(key, &now.kind, last);
            return;
        }
        for (was, now) in before.ends_named(old).iter().zip(after.ends_named(new)) {
            if let Some(at) = self.last_place(before, old, was) {
                self.place((key.0, key.1, now), at);
            }
        }
    }
}
