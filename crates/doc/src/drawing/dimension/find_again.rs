//! Finds again what a view's lost annotations pointed at (#36966). Each lost reference goes onto the thing of
//! its own kind that stands where it was last seen, and only when exactly one does. It never chooses: with two
//! there, or none, the reference stays as it is and says why ([`Left`]).
//!
//! It looks only at bodies the view draws, placed through the same occurrences: at the body the reference
//! names, while the design has it, else at every other. What another part has in the place of an edge that was
//! rounded off isn't that edge. A thing is read as its annotation
//! reads it, so a hole is found by the centre and the radius its mark stood at, and a corner by the place
//! its edges meet. A dimension must also read what it last read: one whose other end has moved since would
//! show another number that nobody has looked at.
//!
//! Centre annotations are found first, so what stands on one comes back with it.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use cad_values::Vec3;

use super::super::by_id::{ById, Record};
use super::super::centre_line::{self, LineEnds};
use super::super::gdt::{self, Controls};
use super::super::last_place::parts_of_mm;
use super::super::note::{self, Anchor, Branch};
use super::super::view::ResolvedView;
use super::super::{Drawing, RecordKind, centre_circle};
use super::{
    AngleArm, AngleLine, BodyPoint, CentreEnd, Curved, Dimension, DimensionKind, EdgeEnd, LastSeen, Lookup, MAX_VERTEX_EDGES, ModelEdge, ModelFace,
    ModelPoint, Reference, Resolved, SectionPlane, Status, along_view, as_circle, curved_of, edges_at_vertex, faces_named, lost, section_plane,
    surface_tolerance,
};
use crate::{Document, Mat, Model, ModelBody, Result, apply_point, mat_inverse};
use solidcraft_geom::Vec3Geom as _;
use solidcraft_kernel::edge_circle;

/// How near two numbers are to be the same one, in millimetres or radians: no drawing shows more.
const SAME_NUMBER: f64 = 1e-6;
/// How near a place is to where a thing was, in the steps a place is kept to: each of its three numbers is
/// rounded, and stays the one it was when the model is only built again.
const NEAR: f64 = 2.0;
/// The most faces one lost face is looked for among: with more there, there is no one answer.
const MOST_FACES: usize = 16;

/// What is known of where a drawing's annotations were last seen.
pub trait Known {
    /// Lost dimension `d` of `drawing`, one of `doc`'s, as it last read, `now` being how it stands.
    fn dimension(&self, doc: &Document, drawing: &Drawing, d: &Dimension, now: &Resolved) -> Option<Resolved>;
    /// Where the end of `object` that is called `named` ([`super::super::last_place::named`]) was.
    fn end(&self, drawing: &Drawing, object: u64, named: &str) -> Option<LastSeen>;
}

/// What became of one lost annotation.
#[derive(Clone, Debug, PartialEq)]
pub struct Again {
    pub object: u64,
    pub kind: RecordKind,
    /// How many of the things it points at were lost.
    pub lost: usize,
    /// How many of those it is on again.
    pub found: usize,
    /// Why the first of the others isn't: none when it is all back.
    pub left: Option<Left>,
}

/// Why a lost reference was left as it is.
#[derive(Clone, Debug, PartialEq)]
pub enum Left {
    /// Where it was isn't known, or not well enough to look there.
    Unplaced,
    /// Nothing of its kind is there now.
    Nothing,
    /// More than one thing is there.
    Several,
    /// What is there makes its dimension read something else.
    Changed,
    /// It isn't put back by pointing at the model: why it is lost.
    Never(String),
}

impl Document {
    /// Puts what view `view` of `drawing` (one of this design's drawings) shows as lost back onto what stands
    /// where `known` says it was, on bodies `drawn` keeps (an occurrence path and a body's name), and says
    /// what became of each. `model` is this design's, evaluated to its end. An annotation nothing was found
    /// for stays as it is, shared with the drawing it came from.
    pub fn find_again(
        &self,
        model: &Model,
        drawing: &mut Drawing,
        view: u64,
        known: &dyn Known,
        drawn: &dyn Fn(&[u64], &str) -> bool,
    ) -> Result<Vec<Again>> {
        let resolved = drawing.resolve_view(view)?;
        let on = drawing.with_contents(vec![view]);
        let mut finder = Finder {
            lookup: Lookup::new(self, model),
            view: &resolved,
            section: section_plane(&resolved),
            along: None,
            step: NEAR / parts_of_mm(resolved.scale.value.factor()),
            known,
            drawn,
            circles: BTreeMap::new(),
        };
        let mut missing = Vec::new();
        for (kind, objects) in [
            (RecordKind::CentreMark, on.centre_marks),
            (RecordKind::CentreLine, on.centre_lines),
            (RecordKind::CentreCircle, on.centre_circles),
            (RecordKind::Dimension, on.dimensions),
            (RecordKind::FeatureFrame, on.feature_frames),
            (RecordKind::DatumFeature, on.datum_features),
            (RecordKind::Note, on.notes),
            (RecordKind::Balloon, on.balloons),
            (RecordKind::PlacedSymbol, on.placed_symbols),
        ] {
            for object in objects {
                if finder.why_lost(drawing, kind, object).is_some() {
                    // Where a dimension was is read before a centre annotation it names is put back.
                    missing.push((kind, object, finder.last_read(drawing, object)));
                }
            }
        }
        Ok(missing.into_iter().map(|(kind, object, was)| finder.put(drawing, kind, object, was.as_ref())).collect())
    }
}

/// Where one thing stands, as its annotation reads it: its points, in no order, and a round one's radius.
#[derive(Clone, Debug, PartialEq)]
struct Stood {
    points: Vec<Vec3>,
    radius: Option<f64>,
}

impl Stood {
    fn at(points: impl IntoIterator<Item = Vec3>) -> Stood {
        Stood { points: points.into_iter().collect(), radius: None }
    }

    /// The `points` of `last`, and the radius that is its number `radius`: none unless it has them all.
    fn of(last: Option<&LastSeen>, points: Range<usize>, radius: Option<usize>) -> Option<Stood> {
        let last = last?;
        let at = last.points.get(points)?.iter().map(|&[x, y, z]| Vec3::new(x, y, z)).collect();
        let radius = match radius {
            Some(k) => Some(*last.values.get(k)?),
            None => None,
        };
        Some(Stood { points: at, radius })
    }

    /// The circle of `radius`, or an arc of it, that a view reads at `points`: its centre, then its start,
    /// middle and end. A whole circle starts at its seam, which says nothing of where it is.
    fn arc(points: [Vec3; 4], radius: f64, step: f64) -> Stood {
        let [centre, start, _, end] = points;
        let points = if start.dist(end) <= step { vec![centre] } else { points.to_vec() };
        Stood { points, radius: Some(radius) }
    }

    /// Whether it is where `other` is, and as large.
    fn same(&self, other: &Stood, step: f64) -> bool {
        let round = match (self.radius, other.radius) {
            (Some(a), Some(b)) => same_number(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        round && self.same_place(other, step)
    }

    /// Whether it is where `other` is, whatever their radii, each point within `step` of one of the other's: the
    /// same edge made again may run the other way.
    fn same_place(&self, other: &Stood, step: f64) -> bool {
        let among = |points: &[Vec3], all: &[Vec3]| points.iter().all(|p| all.iter().any(|q| p.dist(*q) <= step));
        self.points.len() == other.points.len() && among(&self.points, &other.points) && among(&other.points, &self.points)
    }
}

fn same_number(a: f64, b: f64) -> bool {
    (a - b).abs() <= SAME_NUMBER
}

/// How an annotation reads the edge it points at.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Read {
    /// The point this part of its length along it, or its middle.
    Tip(Option<f64>),
    /// Its middle and its two ends: a leader may end anywhere along it.
    Leader,
    /// The straight line it is, or is seen as.
    Line,
    /// A circle, or an arc from its start to its end ([`Stood::arc`]).
    Arc,
    /// A circle's or an arc's centre and radius.
    Round,
}

/// One thing of the model an annotation points at.
#[derive(Clone, Debug, PartialEq)]
enum Thing {
    Edge(ModelEdge, Read),
    Point(ModelPoint),
    /// The axis of a round face.
    Axis(ModelFace),
}

impl Thing {
    /// Its one reference: none for a point two lines meet at, or a centre annotation's.
    fn reference(&self) -> Option<Reference<'_>> {
        match self {
            Thing::Edge(edge, _) => Some(Reference::Edge(edge)),
            Thing::Point(point) => match point.references().as_slice() {
                [one] => Some(*one),
                _ => None,
            },
            Thing::Axis(face) => Some(Reference::Face(face)),
        }
    }
}

/// Where an annotation keeps a [`Thing`].
enum Slot<'r> {
    Edge(&'r mut ModelEdge, Read),
    Point(&'r mut ModelPoint),
    Axis(&'r mut ModelFace),
}

impl Slot<'_> {
    fn thing(&self) -> Thing {
        match self {
            Slot::Edge(edge, read) => Thing::Edge((**edge).clone(), *read),
            Slot::Point(point) => Thing::Point((**point).clone()),
            Slot::Axis(face) => Thing::Axis((**face).clone()),
        }
    }

    /// Puts `thing`, one of its own kind, in it.
    fn put(self, thing: Thing) {
        match (self, thing) {
            (Slot::Edge(edge, _), Thing::Edge(now, _)) => *edge = now,
            (Slot::Point(point), Thing::Point(now)) => *point = now,
            (Slot::Axis(face), Thing::Axis(now)) => *face = now,
            _ => {}
        }
    }
}

/// A thing that may be the one looked for. Two pieces of one edge, cut by a seam, are one thing to an annotation
/// that reads the whole circle: `edge` is then the first of them.
struct Like {
    thing: Thing,
    edge: Option<usize>,
}

/// The things an annotation keeps, each with where it was when that is known.
type Slots<'r> = Vec<(Slot<'r>, Option<Stood>)>;

/// How an annotation's lost references came out.
#[derive(Default)]
struct Tally {
    lost: usize,
    found: usize,
    left: Option<Left>,
}

impl Tally {
    fn missed(&mut self, why: Left) {
        self.left.get_or_insert(why);
    }
}

/// One call's search on one view.
struct Finder<'a> {
    lookup: Lookup<'a>,
    view: &'a ResolvedView,
    section: Option<SectionPlane>,
    /// The way the dimension being put back is measured, for its outermost points.
    along: Option<Vec3>,
    /// How near a place is to where a thing was, in model millimetres.
    step: f64,
    known: &'a dyn Known,
    drawn: &'a dyn Fn(&[u64], &str) -> bool,
    /// The round edges of each body looked at, with their centres, in its own frame.
    circles: BTreeMap<usize, Arc<Vec<(usize, Vec3)>>>,
}

impl Finder<'_> {
    /// Why `object` of `drawing` is lost, when it is.
    fn why_lost(&mut self, drawing: &Drawing, kind: RecordKind, object: u64) -> Option<String> {
        let view = self.view;
        let lookup = &mut self.lookup;
        let why = |status: Status| if let Status::Lost(why, _) = status { Some(why) } else { None };
        match kind {
            RecordKind::CentreMark => lookup.whole_arc(&drawing.centre_marks.by_id(object)?.edge, &view.basis).err().and_then(why),
            RecordKind::CentreLine => centre_line::ends_in_view(lookup, &drawing.centre_lines.by_id(object)?.runs, &view.basis).err().and_then(why),
            RecordKind::CentreCircle => centre_circle::centre_on_part(lookup, drawing.centre_circles.by_id(object)?, &view.basis).err().and_then(why),
            RecordKind::Dimension => lookup.measure(drawing, drawing.dimension(object)?, view).err().and_then(why),
            RecordKind::FeatureFrame => why(gdt::controls_now(lookup, drawing, &drawing.feature_frames.by_id(object)?.controls).0),
            RecordKind::DatumFeature => why(gdt::controls_now(lookup, drawing, &drawing.datum_features.by_id(object)?.controls).0),
            RecordKind::Note => {
                let state = Arc::clone(&lookup.state);
                let read = note::note_now(lookup, &state, drawing, drawing.notes.by_id(object)?);
                std::iter::once(read.anchor).chain(read.branches).find_map(|end| why(end.status))
            }
            RecordKind::Balloon => {
                let balloon = drawing.balloons.by_id(object)?;
                why(lookup.along(&balloon.edge, balloon.along).0)
            }
            RecordKind::PlacedSymbol => why(drawing.placed_symbols.by_id(object)?.anchor.end(lookup, drawing, Some(&view.basis)).status),
            RecordKind::View | RecordKind::SheetImage | RecordKind::RevisionTag | RecordKind::Table | RecordKind::Sketch | RecordKind::Fill => None,
        }
    }

    /// Lost dimension `object` of `drawing` as it last read: none for anything else.
    fn last_read(&mut self, drawing: &Drawing, object: u64) -> Option<Resolved> {
        let d = drawing.dimension(object)?;
        let doc = self.lookup.doc;
        let units = doc.drawing_units(drawing);
        let now = self.lookup.now(drawing, d, self.view, units, drawing.dimension_number_format(units));
        self.known.dimension(doc, drawing, d, &now)
    }

    /// Puts what lost `object` of `drawing` points at back where it can, a dimension last reading `was`.
    fn put(&mut self, drawing: &mut Drawing, kind: RecordKind, object: u64, was: Option<&Resolved>) -> Again {
        let tally = self.put_record(drawing, kind, object, was).unwrap_or_default();
        // Nothing of its own left to find, and still lost: it stands on a centre annotation that is, or is
        // read from something that is no longer there.
        let Tally { lost, found, left } = tally;
        let never = if left.is_none() { self.why_lost(drawing, kind, object) } else { None };
        let lost = (lost + usize::from(never.is_some())).max(1);
        let left = left.or(never.map(Left::Never));
        Again { object, kind, lost, found: if left.is_none() { lost } else { found }, left }
    }

    fn put_record(&mut self, drawing: &mut Drawing, kind: RecordKind, object: u64, was: Option<&Resolved>) -> Option<Tally> {
        let end = |drawing: &Drawing, named: String| self.known.end(drawing, object, &named);
        match kind {
            RecordKind::CentreMark => {
                let mut mark = drawing.centre_marks.by_id(object)?.clone();
                let last = end(drawing, mark.end_named());
                let mut slots = vec![(Slot::Edge(&mut mark.edge, Read::Round), Stood::of(last.as_ref(), 0..1, Some(0)))];
                slots.extend(mark.along.as_mut().map(|edge| (Slot::Edge(edge, Read::Line), Stood::of(last.as_ref(), 1..3, None))));
                let tally = self.put_back(slots);
                Some(keep(&mut drawing.centre_marks, mark, tally))
            }
            RecordKind::CentreLine => {
                let mut line = drawing.centre_lines.by_id(object)?.clone();
                let last = end(drawing, line.end_named());
                let slots = match &mut line.runs {
                    LineEnds::Points { a, b } => {
                        vec![(Slot::Point(a), Stood::of(last.as_ref(), 0..1, None)), (Slot::Point(b), Stood::of(last.as_ref(), 1..2, None))]
                    }
                    // Its two ends lie between the edges, so they say of neither where it was.
                    LineEnds::Between { a, b } => vec![(Slot::Edge(a, Read::Line), None), (Slot::Edge(b, Read::Line), None)],
                };
                let tally = self.put_back(slots);
                Some(keep(&mut drawing.centre_lines, line, tally))
            }
            RecordKind::CentreCircle => {
                let mut circle = drawing.centre_circles.by_id(object)?.clone();
                let last = end(drawing, circle.end_named());
                let holes = circle.holes.clone();
                let mut slots = Slots::new();
                // The circle's own centre and radius come first.
                for (edge, k) in circle.holes.iter_mut().zip(1..) {
                    slots.push((Slot::Edge(edge, Read::Round), Stood::of(last.as_ref(), k..k + 1, Some(k))));
                }
                let tally = self.put_back(slots);
                let renamed: Vec<(ModelEdge, ModelEdge)> =
                    holes.into_iter().zip(circle.holes.iter().cloned()).filter(|(was, now)| was != now).collect();
                follow_holes(drawing, object, &renamed);
                Some(keep(&mut drawing.centre_circles, circle, tally))
            }
            RecordKind::Dimension => self.put_dimension(drawing, object, was),
            RecordKind::FeatureFrame => {
                let mut frame = drawing.feature_frames.by_id(object)?.clone();
                let last = end(drawing, frame.controls.end_named());
                let tally = self.put_controls(&mut frame.controls, last.as_ref());
                Some(keep(&mut drawing.feature_frames, frame, tally))
            }
            RecordKind::DatumFeature => {
                let mut datum = drawing.datum_features.by_id(object)?.clone();
                let last = end(drawing, datum.controls.end_named());
                let tally = self.put_controls(&mut datum.controls, last.as_ref());
                Some(keep(&mut drawing.datum_features, datum, tally))
            }
            RecordKind::Note => {
                let mut note = drawing.notes.by_id(object)?.clone();
                let mut ends = note.ends_named().into_iter().map(|named| Stood::of(end(drawing, named).as_ref(), 0..1, None));
                let mut slots = Slots::new();
                let stood = ends.next().flatten();
                // A hardware callout's own leader is on the hole its record names: an edge there wouldn't bring it back.
                let own = if note.hardware.is_none() { anchor_slot(&mut note.anchor) } else { None };
                slots.extend(own.map(|slot| (slot, stood)));
                for (branch, stood) in note.branches.iter_mut().zip(ends) {
                    match branch {
                        Branch::Edge(edge) => slots.push((Slot::Edge(edge, Read::Tip(None)), stood)),
                        Branch::Corner(point) => slots.push((Slot::Point(point), stood)),
                        Branch::Centre(_) => {}
                    }
                }
                let tally = self.put_back(slots);
                Some(keep(&mut drawing.notes, note, tally))
            }
            RecordKind::Balloon => {
                let mut balloon = drawing.balloons.by_id(object)?.clone();
                let last = end(drawing, balloon.end_named());
                let along = balloon.along;
                let tally = self.put_back(vec![(Slot::Edge(&mut balloon.edge, Read::Tip(along)), Stood::of(last.as_ref(), 0..1, None))]);
                Some(keep(&mut drawing.balloons, balloon, tally))
            }
            RecordKind::PlacedSymbol => {
                let mut placed = drawing.placed_symbols.by_id(object)?.clone();
                let last = end(drawing, placed.end_named());
                let slots = anchor_slot(&mut placed.anchor).map(|slot| (slot, Stood::of(last.as_ref(), 0..1, None))).into_iter().collect();
                let tally = self.put_back(slots);
                Some(keep(&mut drawing.placed_symbols, placed, tally))
            }
            RecordKind::View | RecordKind::SheetImage | RecordKind::RevisionTag | RecordKind::Table | RecordKind::Sketch | RecordKind::Fill => None,
        }
    }

    fn put_controls(&mut self, controls: &mut Controls, last: Option<&LastSeen>) -> Tally {
        match controls {
            Controls::Edge { edge, along } => {
                let (read, points) = if along.is_some() { (Read::Tip(*along), 0..1) } else { (Read::Leader, 0..3) };
                self.put_back(vec![(Slot::Edge(edge, read), Stood::of(last, points, None))])
            }
            // An outline has no place on its face, only on paper.
            Controls::Face { .. } => Tally { lost: 1, found: 0, left: Some(Left::Unplaced) },
            Controls::Dimension(_) => Tally::default(),
        }
    }

    /// Puts lost dimension `object` of `drawing` back, when it then reads what it did: `was`.
    fn put_dimension(&mut self, drawing: &mut Drawing, object: u64, was: Option<&Resolved>) -> Option<Tally> {
        let view = self.view;
        let index = drawing.dimension_index(object)?;
        let mut d = drawing.dimension(object)?.clone();
        self.along = d.kind.direction().and_then(|direction| along_view(&view.basis, direction));
        let tally = match faces_of(&mut d.kind).len() {
            0 => self.put_back(dimension_slots(&mut d.kind, was, self.step)),
            _ => self.put_faces(drawing, &mut d, was),
        };
        self.along = None;
        if tally.found == 0 {
            return Some(tally);
        }
        let reads = match self.lookup.measure(drawing, &d, view) {
            Ok(found) => was.is_some_and(|was| {
                let members = found.members.iter().zip(&was.members);
                was.measured.is_some_and(|measured| same_number(measured.value, found.measured.value))
                    && was.members.len() == found.members.len()
                    && members.into_iter().all(|(now, was)| same_number(now.value, was.measured.value))
            }),
            // Another of its ends is lost still: this one is where it was.
            Err(status) => status.is_lost(),
        };
        if !reads {
            return Some(Tally { found: 0, left: Some(Left::Changed), ..tally });
        }
        *drawing.dimensions.get_mut(index)? = Arc::new(d);
        Some(tally)
    }

    /// Puts each lost one of `slots` onto the one thing that stands where it was.
    fn put_back(&mut self, slots: Slots<'_>) -> Tally {
        let mut tally = Tally::default();
        for (slot, stood) in slots {
            let was = slot.thing();
            if !lost(self.read(&was)) {
                continue;
            }
            tally.lost += 1;
            let Some((at, mut there)) = stood.and_then(|at| self.there(&was, &at, Stood::same).map(|there| (at, there))) else {
                tally.missed(Left::Unplaced);
                continue;
            };
            match (there.pop(), there.is_empty()) {
                (Some(one), true) => {
                    slot.put(one);
                    tally.found += 1;
                }
                (Some(_), false) => tally.missed(Left::Several),
                // A dimension of a circle's size, with a circle of another size in its place.
                (None, _)
                    if matches!(was, Thing::Edge(_, Read::Arc))
                        && self.there(&was, &at, Stood::same_place).is_some_and(|other| !other.is_empty()) =>
                {
                    tally.missed(Left::Changed);
                }
                (None, _) => tally.missed(Left::Nothing),
            }
        }
        tally
    }

    /// Where `thing` stands now, read as its annotation reads it.
    fn read(&mut self, thing: &Thing) -> std::result::Result<Stood, Status> {
        let basis = &self.view.basis;
        let lookup = &mut self.lookup;
        match thing {
            Thing::Edge(edge, Read::Tip(along)) => tip(lookup, edge, *along).map(|at| Stood::at([at])),
            Thing::Edge(edge, Read::Leader) => {
                let [middle, start, end] = [None, Some(0.0), Some(1.0)].map(|along| tip(lookup, edge, along));
                Ok(Stood::at([middle?, start?, end?]))
            }
            Thing::Edge(edge, Read::Line) => lookup.line(edge, basis).map(|(ends, _)| Stood::at(ends)),
            Thing::Edge(edge, Read::Arc) => lookup.whole_arc(edge, basis).map(|(radius, points, _)| Stood::arc(points, radius, self.step)),
            Thing::Edge(edge, Read::Round) => {
                lookup.whole_arc(edge, basis).map(|(radius, [centre, ..], _)| Stood { points: vec![centre], radius: Some(radius) })
            }
            Thing::Point(point) => lookup.point(point, Some(basis), self.section.as_ref(), self.along).map(|found| Stood::at([found.at])),
            Thing::Axis(face) => lookup.arm(&AngleArm::axis(face.clone()), basis).map(|(ends, _)| Stood::at(ends)),
        }
    }

    /// The bodies `reference` may be found on: those it names, drawn or not, while the design has one, else all.
    fn bodies_for(&self, reference: Reference<'_>) -> Vec<usize> {
        let all = || self.lookup.state.bodies.iter().enumerate();
        let own: Vec<usize> = all().filter(|(_, b)| names_body(reference, b)).map(|(i, _)| i).collect();
        if own.is_empty() { all().map(|(i, _)| i).collect() } else { own }
    }

    /// The things like `was` that stand `at` its place, as `same` tells ([`Stood::same`]), two at most, on the
    /// bodies it may be found on ([`Finder::bodies_for`]). None at all for a thing that no one reference names.
    fn there(&mut self, was: &Thing, at: &Stood, same: fn(&Stood, &Stood, f64) -> bool) -> Option<Vec<Thing>> {
        let of = was.reference()?;
        let state = Arc::clone(&self.lookup.state);
        let mut found = Vec::new();
        for i in self.bodies_for(of) {
            let Some(b) = state.bodies.get(i) else { continue };
            let Some(back) = self.back(b, of.path()) else { continue };
            let mut here: Vec<Like> = Vec::new();
            for like in self.like(was, at, i, b, &back) {
                let known = here.iter().any(|one| one.thing == like.thing || (like.edge.is_some() && one.edge == like.edge));
                if !known && here.len() < 2 && self.read(&like.thing).is_ok_and(|now| same(&now, at, self.step)) {
                    here.push(like);
                }
            }
            found.extend(here.into_iter().map(|one| one.thing));
            if found.len() > 1 {
                break;
            }
        }
        Some(found)
    }

    /// The way from the design's frame into body `b`'s own, placed through `path`: none for one the view
    /// doesn't draw there.
    fn back(&self, b: &ModelBody, path: &[u64]) -> Option<Mat> {
        if b.body.is_mesh() || !(self.drawn)(path, &b.name) {
            return None;
        }
        self.lookup.doc.body_frame_at(b, path).ok().and_then(|frame| mat_inverse(&frame))
    }

    /// What of body `b`, the `i`th, could be `was` at `at`, `back` being the way into the body's frame. Each is
    /// still to be read ([`Finder::there`]).
    fn like(&mut self, was: &Thing, at: &Stood, i: usize, b: &ModelBody, back: &Mat) -> Vec<Like> {
        let local: Vec<Vec3> = at.points.iter().map(|p| apply_point(back, *p)).collect();
        let path = was.reference().map(|of| of.path().to_vec()).unwrap_or_default();
        let edge = |name: String| ModelEdge { body: b.name.clone(), origin_feature: b.feature, name, path: path.clone() };
        let alone = |thing: Thing| Like { thing, edge: None };
        let whole = |e: usize| b.whole_edge(e).first().copied();
        match was {
            Thing::Edge(_, read) => {
                let edges = match (read, local.as_slice()) {
                    (Read::Round, _) | (Read::Arc, [_]) => self.edges_round(i, b, &local),
                    // An arc's centre isn't on it.
                    (Read::Arc, _) => self.edges_through(i, b, local.get(1..).unwrap_or_default()),
                    (Read::Tip(_) | Read::Leader | Read::Line, _) => self.edges_through(i, b, &local),
                };
                let like = |(e, name)| Like { thing: Thing::Edge(edge(name), *read), edge: whole(e).filter(|_| *read == Read::Round) };
                self.names(i, &edges).into_iter().map(like).collect()
            }
            Thing::Point(ModelPoint::Body(point)) if point.centre || point.extreme.is_some() || point.end_of_first == Some(EdgeEnd::Midpoint) => {
                let edges = if point.centre { self.edges_round(i, b, &local) } else { self.edges_through(i, b, &local) };
                let named =
                    |name| BodyPoint { body: b.name.clone(), origin_feature: b.feature, edges: vec![name], path: path.clone(), ..point.clone() };
                let like = |(e, name)| Like { thing: Thing::Point(ModelPoint::Body(named(name))), edge: whole(e) };
                self.names(i, &edges).into_iter().map(like).collect()
            }
            Thing::Point(ModelPoint::Body(_)) => local.first().and_then(|p| self.corner(i, b, *p, &path, at)).map(alone).into_iter().collect(),
            Thing::Point(ModelPoint::Crossing(_)) => {
                let edges = self.edges_through(i, b, &local);
                let near = at.points.first().copied();
                let crossing = |name| near.map(|near| Thing::Point(ModelPoint::crossing(edge(name), near)));
                self.names(i, &edges).into_iter().filter_map(|(_, name)| crossing(name)).map(alone).collect()
            }
            Thing::Point(ModelPoint::Intersection(_) | ModelPoint::Centre(_)) => Vec::new(),
            Thing::Axis(_) => {
                let round = |curved: &Curved| matches!(curved, Curved::Cylinder(_) | Curved::Cone(_));
                let all: Vec<usize> = (0..b.body.face_count()).collect();
                let faces = self.one_of_each(i, b, &all, |curved| curved.is_some_and(round));
                self.face_names(b, &faces, &path).into_iter().map(Thing::Axis).map(alone).collect()
            }
        }
    }

    /// The edges of body `b`, the `i`th, that run through each of `points`, in its own frame, as near as its
    /// lines are drawn.
    fn edges_through(&mut self, i: usize, b: &ModelBody, points: &[Vec3]) -> Vec<usize> {
        if points.is_empty() || !points.iter().all(|p| self.may_hold(b, *p)) {
            return Vec::new();
        }
        let slack = self.step + b.display_tol();
        let Ok(names) = self.lookup.names(i) else { return Vec::new() };
        let on = |line: &[Vec3], p: &Vec3| line.array_windows().any(|&[a, b]| p.dist_to_segment(a, b) <= slack);
        names.mesh.edges.iter().enumerate().filter(|(_, line)| points.iter().all(|p| on(line, p))).map(|(e, _)| e).collect()
    }

    /// Whether something of body `b` may be at `p`, in its own frame.
    fn may_hold(&self, b: &ModelBody, p: Vec3) -> bool {
        b.exact_box().is_none_or(|within| within.inflated(self.step + surface_tolerance(b)).contains(p))
    }

    /// The circles and arcs of body `b`, the `i`th, round the first of `points`, in its own frame.
    fn edges_round(&mut self, i: usize, b: &ModelBody, points: &[Vec3]) -> Vec<usize> {
        let Some(at) = points.first() else { return Vec::new() };
        let slack = self.step + b.display_tol();
        let circles = match self.circles.get(&i) {
            Some(known) => Arc::clone(known),
            None => {
                let Ok(names) = self.lookup.names(i) else { return Vec::new() };
                let centre = |(e, line): (usize, &Vec<Vec3>)| {
                    let exact = edge_circle(&b.body, e).map(|circle| circle.center);
                    exact.or_else(|| as_circle(line).map(|(centre, ..)| centre)).map(|centre| (e, centre))
                };
                let circles = Arc::new(names.mesh.edges.iter().enumerate().filter_map(centre).collect::<Vec<_>>());
                self.circles.insert(i, Arc::clone(&circles));
                circles
            }
        };
        circles.iter().filter(|(_, centre)| centre.dist(*at) <= slack).map(|(e, _)| *e).collect()
    }

    /// Those of body `i`'s `edges` that have a name, with it.
    fn names(&mut self, i: usize, edges: &[usize]) -> Vec<(usize, String)> {
        let Ok(names) = self.lookup.names(i) else { return Vec::new() };
        edges.iter().filter_map(|e| Some((*e, names.name(*e)?.to_string()))).collect()
    }

    /// The corner of body `b`, the `i`th, at `p` in its own frame, which is `at` in the design's: where 2 or
    /// more of its edges meet, or where one ends alone, named as a picked corner is.
    fn corner(&mut self, i: usize, b: &ModelBody, p: Vec3, path: &[u64], at: &Stood) -> Option<Thing> {
        if !self.may_hold(b, p) {
            return None;
        }
        let (edges, _) = edges_at_vertex(&b.body, p, self.step);
        let names: Vec<String> = self.names(i, &edges).into_iter().map(|(_, name)| name).collect();
        let ends: &[Option<EdgeEnd>] = match names.len() {
            1 => &[Some(EdgeEnd::Alone)],
            2 => &[None, Some(EdgeEnd::Start), Some(EdgeEnd::End)],
            3..=MAX_VERTEX_EDGES => &[None],
            _ => return None,
        };
        if names.len() != edges.len() {
            return None;
        }
        let corner = |end: &Option<EdgeEnd>| {
            let point = BodyPoint {
                body: b.name.clone(),
                origin_feature: b.feature,
                edges: names.clone(),
                centre: false,
                end_of_first: *end,
                extreme: None,
                path: path.to_vec(),
            };
            Thing::Point(ModelPoint::Body(point))
        };
        ends.iter().map(corner).find(|thing| self.read(thing).is_ok_and(|now| now.same(at, self.step)))
    }

    /// `faces` of body `b`, the `i`th, that `keep` takes by the curved surface each lies on, one of each surface:
    /// two faces of one cylinder are one cylinder to a dimension.
    fn one_of_each(&mut self, i: usize, b: &ModelBody, faces: &[usize], keep: impl Fn(Option<&Curved>) -> bool) -> Vec<usize> {
        let curved = self.lookup.curved.entry(i).or_insert_with(|| curved_of(b));
        let on = |f: usize| curved.get(f).and_then(Option::as_ref);
        let tol = surface_tolerance(b);
        let mut kept: Vec<usize> = Vec::new();
        for &f in faces.iter().filter(|f| keep(on(**f))) {
            let same = |other: &usize| on(f).zip(on(*other)).is_some_and(|(a, b)| a.same(b, tol));
            if !kept.iter().any(same) {
                kept.push(f);
            }
        }
        kept
    }

    fn face_names(&self, b: &ModelBody, faces: &[usize], path: &[u64]) -> Vec<ModelFace> {
        let names = super::face_names(b);
        let named = |f: &usize| {
            let name = names.get(*f)?.clone();
            Some(ModelFace { body: b.name.clone(), origin_feature: b.feature, name, path: path.to_vec() })
        };
        faces.iter().filter_map(named).collect()
    }

    /// Puts the lost faces of `d` back: the one choice of faces, of those its last points lie on, that it is
    /// measured on where it was.
    fn put_faces(&mut self, drawing: &Drawing, d: &mut Dimension, was: Option<&Resolved>) -> Tally {
        let view = self.view;
        let faces: Vec<ModelFace> = faces_of(&mut d.kind).into_iter().map(|face| face.clone()).collect();
        let gone: Vec<bool> = faces.iter().map(|face| self.face_gone(face)).collect();
        let mut tally = Tally { lost: gone.iter().filter(|gone| **gone).count(), ..Tally::default() };
        let Some(at) = was.map(|was| Stood::at(was.points.iter().copied())).filter(|at| !at.points.is_empty()) else {
            tally.missed(Left::Unplaced);
            return tally;
        };
        // A dimension between two has the first's two points, then the second's.
        let each = at.points.len().div_ceil(faces.len());
        let mut choices: Vec<Vec<ModelFace>> = Vec::new();
        for ((face, gone), points) in faces.iter().zip(&gone).zip(at.points.chunks(each)) {
            let there = if *gone { self.faces_holding(face, points) } else { vec![face.clone()] };
            if there.len() > MOST_FACES {
                tally.missed(Left::Several);
                return tally;
            }
            choices.push(there);
        }
        let mut found: Vec<DimensionKind> = Vec::new();
        let pairs: Vec<Vec<ModelFace>> = match choices.as_slice() {
            [one] => one.iter().map(|face| vec![face.clone()]).collect(),
            [a, b] => a.iter().flat_map(|a| b.iter().map(|b| vec![a.clone(), b.clone()])).collect(),
            _ => Vec::new(),
        };
        for choice in pairs {
            let mut tried = d.clone();
            for (face, now) in faces_of(&mut tried.kind).into_iter().zip(choice) {
                *face = now;
            }
            let read = self.lookup.measure(drawing, &tried, view);
            if found.len() < 2 && read.is_ok_and(|now| Stood::at(now.points).same(&at, self.step)) {
                found.push(tried.kind);
            }
        }
        match (found.pop(), found.is_empty()) {
            (Some(kind), true) => {
                d.kind = kind;
                tally.found = tally.lost;
            }
            (Some(_), false) => tally.missed(Left::Several),
            (None, _) => tally.missed(Left::Nothing),
        }
        tally
    }

    /// Whether the model has no face `face` names any more.
    fn face_gone(&self, face: &ModelFace) -> bool {
        match self.lookup.body(&face.body, face.origin_feature, &face.path) {
            Ok((i, _)) => self.lookup.state.bodies.get(i).is_none_or(|b| faces_named(b, &face.name).0.is_empty()),
            Err(_) => true,
        }
    }

    /// The faces one of `points` lies on, on the bodies `face` may be found on ([`Finder::bodies_for`]), one of
    /// each curved surface.
    fn faces_holding(&mut self, face: &ModelFace, points: &[Vec3]) -> Vec<ModelFace> {
        let state = Arc::clone(&self.lookup.state);
        let mut found = Vec::new();
        for i in self.bodies_for(Reference::Face(face)) {
            let Some(b) = state.bodies.get(i) else { continue };
            let Some(back) = self.back(b, &face.path) else { continue };
            let slack = self.step + surface_tolerance(b);
            let local: Vec<Vec3> = points.iter().map(|p| apply_point(&back, *p)).filter(|p| self.may_hold(b, *p)).collect();
            let holds = |f: &usize| local.iter().any(|p| b.body.point_lies_on_face(*f, *p, slack).ok().flatten().is_some());
            let faces: Vec<usize> = if local.is_empty() { Vec::new() } else { (0..b.body.face_count()).filter(holds).collect() };
            let faces = self.one_of_each(i, b, &faces, |_| true);
            found.extend(self.face_names(b, &faces, &face.path));
        }
        found
    }
}

/// Whether `reference` names body `b`.
fn names_body(reference: Reference<'_>, b: &ModelBody) -> bool {
    let feature = match reference {
        Reference::Edge(edge) => edge.origin_feature,
        Reference::Point(point) => point.origin_feature,
        Reference::Face(face) => face.origin_feature,
    };
    reference.body() == b.name && feature == b.feature
}

/// The point `along` edge `edge`, else its middle.
fn tip(lookup: &mut Lookup<'_>, edge: &ModelEdge, along: Option<f64>) -> std::result::Result<Vec3, Status> {
    let (status, point, _) = lookup.along(edge, along);
    point.ok_or(status)
}

/// `record` back in `list` when something of it was found, and `tally`.
fn keep<T: Record>(list: &mut ById<T>, record: T, tally: Tally) -> Tally {
    if tally.found > 0
        && let Some(kept) = list.index_of(record.id()).and_then(|at| list.get_mut(at))
    {
        *kept = Arc::new(record);
    }
    tally
}

/// Each angle of `drawing` from pitch circle `circle` out to one of its holes names that hole as the circle
/// does: what it was `renamed` to.
fn follow_holes(drawing: &mut Drawing, circle: u64, renamed: &[(ModelEdge, ModelEdge)]) {
    let now = |line: &AngleLine| match line {
        AngleLine::Radius { circle: of, hole } if *of == circle => renamed.iter().find(|(was, _)| was == hole).map(|(_, now)| now.clone()),
        _ => None,
    };
    for d in drawing.dimensions.iter_mut() {
        let DimensionKind::CentreAngle { a, b, .. } = &d.kind else { continue };
        let holes = [now(a), now(b)];
        if holes.iter().all(Option::is_none) {
            continue;
        }
        if let DimensionKind::CentreAngle { a, b, .. } = &mut Arc::make_mut(d).kind {
            for (line, now) in [a, b].into_iter().zip(holes) {
                if let (AngleLine::Radius { hole, .. }, Some(now)) = (line, now) {
                    *hole = now;
                }
            }
        }
    }
}

/// What a note's or a placed symbol's anchor points at on the model.
fn anchor_slot(anchor: &mut Anchor) -> Option<Slot<'_>> {
    match anchor {
        Anchor::Edge { edge, along, .. } => Some(Slot::Edge(edge, Read::Tip(*along))),
        Anchor::Corner { point, .. } => Some(Slot::Point(point)),
        Anchor::Sheet(_) | Anchor::View(_) | Anchor::Centre { .. } => None,
    }
}

/// The faces a dimension measures between or on.
fn faces_of(kind: &mut DimensionKind) -> Vec<&mut ModelFace> {
    match kind {
        DimensionKind::Cylinder { face } | DimensionKind::Sphere { face } | DimensionKind::Cone { face } | DimensionKind::Torus { face } => {
            vec![face]
        }
        DimensionKind::Silhouettes { a, b, .. } => vec![&mut a.face, &mut b.face],
        DimensionKind::Faces { a, b, .. } => vec![a, b],
        _ => Vec::new(),
    }
}

/// The edges, points and axes a dimension measures, each where it was, to `step`, when it last read as `was`.
/// None for one on faces ([`faces_of`]), and for what is found otherwise: a pitch circle by its holes, a
/// flat's by where they lie on it.
fn dimension_slots<'r>(kind: &'r mut DimensionKind, was: Option<&Resolved>, step: f64) -> Slots<'r> {
    // Where point `k` of what it measures was. A set may have points with no last place.
    let point = |k: usize| {
        let was = was?;
        let at = if was.placed.is_empty() { Some(k) } else { was.placed.iter().position(|placed| *placed == k) };
        at.and_then(|at| was.points.get(at)).copied()
    };
    let one = |k: usize| point(k).map(|at| Stood::at([at]));
    let several = |points: Range<usize>| points.map(point).collect::<Option<Vec<Vec3>>>().map(Stood::at);
    let arm = |arm: &'r mut AngleArm| match arm {
        AngleArm::Edge(edge) => Slot::Edge(edge, Read::Line),
        AngleArm::Axis(line) => Slot::Axis(&mut line.axis),
    };
    match kind {
        DimensionKind::Linear { a, b, .. } => vec![(Slot::Point(a), one(0)), (Slot::Point(b), one(1))],
        DimensionKind::Length { edge, .. } => vec![(Slot::Edge(edge, Read::Line), several(0..2))],
        DimensionKind::Angle { a, b, .. } => vec![(arm(a), several(0..2)), (arm(b), several(2..4))],
        DimensionKind::Radial { edge, diameter, .. } => {
            let radius = was.and_then(|was| was.measured).map(|read| if *diameter { read.value * 0.5 } else { read.value });
            let points = several(0..4).and_then(|at| <[Vec3; 4]>::try_from(at.points).ok());
            vec![(Slot::Edge(edge, Read::Arc), points.zip(radius).map(|(points, radius)| Stood::arc(points, radius, step)))]
        }
        DimensionKind::Chain { points, .. } => points.iter_mut().enumerate().filter_map(|(k, p)| Some((model_point(p)?, one(k)))).collect(),
        DimensionKind::Baseline { origin, targets, .. } | DimensionKind::Ordinate { origin, targets, .. } => {
            let points = std::iter::once(origin).chain(targets);
            points.enumerate().filter_map(|(k, p)| Some((model_point(p)?, one(k)))).collect()
        }
        DimensionKind::Centres { a, b, .. } => {
            let end = |(k, end): (usize, &'r mut CentreEnd)| match end {
                CentreEnd::Point(point) => Some((Slot::Point(point), one(k))),
                // Its point is a foot on the edge, which says nothing of where the edge ran.
                CentreEnd::Edge(edge) => Some((Slot::Edge(edge, Read::Line), None)),
                CentreEnd::Mark(_) | CentreEnd::LineEnd { .. } | CentreEnd::Line(_) | CentreEnd::Circle(_) => None,
            };
            [a, b].into_iter().enumerate().filter_map(end).collect()
        }
        DimensionKind::CentreAngle { a, b, .. } => {
            let line = |(k, line): (usize, &'r mut AngleLine)| match line {
                AngleLine::Edge(edge) => Some((Slot::Edge(edge, Read::Line), several(2 * k..2 * k + 2))),
                AngleLine::Line(_) | AngleLine::Radius { .. } => None,
            };
            [a, b].into_iter().enumerate().filter_map(line).collect()
        }
        DimensionKind::Pitch { .. }
        | DimensionKind::Cylinder { .. }
        | DimensionKind::Sphere { .. }
        | DimensionKind::Cone { .. }
        | DimensionKind::Torus { .. }
        | DimensionKind::Silhouettes { .. }
        | DimensionKind::Faces { .. }
        | DimensionKind::FlatDistance { .. }
        | DimensionKind::FlatLength { .. }
        | DimensionKind::FlatRadial { .. } => Vec::new(),
    }
}

/// A chain's or a set's point, unless it is a centre annotation's.
fn model_point(point: &mut ModelPoint) -> Option<Slot<'_>> {
    (!matches!(point, ModelPoint::Centre(_))).then_some(Slot::Point(point))
}

#[cfg(test)]
#[path = "find_again_tests.rs"]
mod tests;
