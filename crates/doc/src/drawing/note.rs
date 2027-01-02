//! A drawing's notes (W19e, #4896): text on a sheet, in its fields and its words, that may point at
//! the model with leaders.
//!
//! - **The anchor** says what a note belongs to: a sheet, a view, or an edge or a corner of a view's
//!   model, saved by name as a dimension's is ([`super::dimension`]). It is one type so that other
//!   symbols placed on a drawing can use it too.
//! - **The place** is on paper: in millimetres from the sheet's lower-left corner for a note on a
//!   sheet, and from the view's centre for any other, so that note moves with its view.
//! - **The alignment** ([`HAlign`], the one title blocks and tables use) says which end of the text
//!   sits at the place: its start (left), its middle (centre) or its end (right), each line the same
//!   way. A new note starts at its place; a note saved before this has none and keeps its layout.
//! - **The rotation** (#34834) turns the text about the place, its lines and its wrap with it, so it
//!   can run along an edge or a fold line. It is on paper: a view's own turn doesn't add to it.
//! - **The leader's text** ([`LeaderText`]) stands beside the leader's end, or on a line the leader goes on as, with
//!   its first line above and the rest below.
//! - **The content** is the title block's text with fields ([`Content`](solidcraft_geom::cell::Content)), so a sheet's number works
//!   (styled by paragraph and run since #27221, [`RichContent`]; an unstyled note saves as before)
//!   in a note. It reads what a note can name: never an answer given when a block was placed, or a
//!   table's row.
//! - **The branches** (#13059) are more leaders of a note on a view, each to an edge or a corner of
//!   the view's model, saved by name as the anchor's are. One let go of on an edge keeps its place
//!   along it, as the anchor's can ([`Branch::EdgeAt`]). A note on a view alone has its first branch
//!   as its first leader.
//! - **A centre annotation** of the note's view (#32487) can end a leader too, the anchor's or a
//!   branch's: named by id as a dimension between centres names it ([`CentreEnd`]), it ends on a
//!   mark's or a pitch circle's centre, on one of a centre line's own ends, or on a centre line's
//!   middle, and is lost while that annotation is deleted.
//! - **A callout** ([`Callout`], #36468) is a note that reads a hole or a chamfer of the model: its text
//!   follows it, and its leaders aim at the hole's centre and stop on its rim, except one let go of
//!   on the rim, which ends there.
//! - **The leaders** are worked out, never saved, from where the anchor and each branch stand with
//!   the model now ([`Document::resolve_notes`]). A lost reference loses only its own leader: the note
//!   and its text stay where they are.
//!
//! The rules, beside the record's: its sheet or view is one of the drawing's; an edge or a corner
//! keeps a dimension's reference rules; branches only on a note on a view, and at most
//! [`MAX_LEADERS`] leaders in all ([`leaders_refused`]); its place is on paper
//! ([`is_paper_coordinate`]); its text height is [`CAP_MM`], and the width it wraps to
//! [`WRAP_MM`]; at most [`MAX_NOTES`] notes, listed by id.

use std::ops::RangeInclusive;

use cad_values::{Plane, Vec3};
use serde::{Deserialize, Serialize};
use solidcraft_geom::cell::{HAlign, Part, Source};
use solidcraft_geom::drawing_view::is_paper_coordinate;
use solidcraft_geom::paper::MAX_SIDE_MM;
use solidcraft_sketch::{LineBreaks, List, Rich};

use super::by_id::Record;
use super::callout::{Callout, Reading};
use super::dimension::{CentreEnd, Lookup, ModelEdge, ModelPoint, Reference, Status, check_edge, check_point};
use super::hardware_callout::{self, HardwareRef};
use super::rich_content::RichContent;
use super::view::kept_turn;
use super::{Drawing, require};
use crate::{DocError, Document, Model, Result, ids};

/// The most notes a drawing may have.
pub const MAX_NOTES: usize = 10_000;
/// The most leaders one note may have: its anchor's, when it points at the model, and its branches.
pub const MAX_LEADERS: usize = 16;
/// The text heights a note may set, in millimetres of paper.
pub const CAP_MM: RangeInclusive<f64> = 0.5..=100.0;
/// The widths a note's lines may wrap to, in millimetres of paper: from a word's width up to the
/// largest paper.
pub const WRAP_MM: RangeInclusive<f64> = 1.0..=MAX_SIDE_MM;

/// What a note belongs to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Anchor {
    /// A sheet, by its id.
    Sheet(#[serde(with = "crate::ids")] u64),
    /// A view, by its id.
    View(#[serde(with = "crate::ids")] u64),
    /// An edge of a view's model: its leader ends `along` it, as a part of its length from its start
    /// (#22195), else on its middle.
    Edge {
        #[serde(with = "crate::ids")]
        view: u64,
        edge: ModelEdge,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        along: Option<f64>,
    },
    /// A corner or a centre of a view's model: its leader ends there.
    Corner {
        #[serde(with = "crate::ids")]
        view: u64,
        point: ModelPoint,
    },
    /// A centre annotation of a view, by id (#32487): its leader ends on a mark's or a pitch circle's
    /// centre, on one of a centre line's own ends, or on a centre line's middle.
    Centre {
        #[serde(with = "crate::ids")]
        view: u64,
        on: CentreEnd,
    },
}

impl Anchor {
    /// The view it moves with, if any.
    pub fn view(&self) -> Option<u64> {
        match self {
            Anchor::Sheet(_) => None,
            Anchor::View(view) | Anchor::Edge { view, .. } | Anchor::Corner { view, .. } | Anchor::Centre { view, .. } => Some(*view),
        }
    }

    /// The model references its leader points at (empty for a sheet or view anchor and a centre
    /// annotation, whose own are the annotation's; one for an edge or body corner/centre; two for a
    /// line intersection).
    pub fn references(&self) -> Vec<Reference<'_>> {
        match self {
            Anchor::Sheet(_) | Anchor::View(_) => Vec::new(),
            Anchor::Edge { edge, .. } => vec![Reference::Edge(edge)],
            Anchor::Corner { point, .. } => point.references(),
            Anchor::Centre { on, .. } => on.references(),
        }
    }

    /// Whether it has a leader: to the model (an edge or a corner) or to a centre annotation.
    pub fn on_model(&self) -> bool {
        matches!(self, Anchor::Edge { .. } | Anchor::Corner { .. } | Anchor::Centre { .. })
    }

    /// The centre annotation its leader ends on, to name another in its place: a view's copy names
    /// the copies of its annotations.
    pub fn centre_mut(&mut self) -> Option<&mut CentreEnd> {
        match self {
            Anchor::Centre { on, .. } => Some(on),
            Anchor::Sheet(_) | Anchor::View(_) | Anchor::Edge { .. } | Anchor::Corner { .. } => None,
        }
    }

    /// Whether it is on sheet `sheet` or in one of `views` (listed by id): it goes with them.
    pub fn within(&self, sheet: Option<u64>, views: &[u64]) -> bool {
        sheet.is_some_and(|sheet| *self == Anchor::Sheet(sheet)) || self.view().is_some_and(|v| views.binary_search(&v).is_ok())
    }

    /// Where its leader stands with the model now, a centre annotation's read in `drawing`: a sheet or
    /// a view alone reads no model ([`End::NONE`]). A note's and anything else placed as one is.
    pub(super) fn end(&self, lookup: &mut Lookup<'_>, drawing: &Drawing, basis: Option<&Plane>) -> End {
        match self {
            Anchor::Sheet(_) | Anchor::View(_) => End::NONE,
            Anchor::Edge { edge, along, .. } => End::edge(lookup, edge, *along),
            Anchor::Corner { point, .. } => End::corner(lookup, point, basis),
            Anchor::Centre { on, .. } => End::centre(lookup, drawing, on, basis),
        }
    }

    /// The same anchor on view `view`, when it is on one.
    pub fn on_view(&self, view: u64) -> Anchor {
        let mut anchor = self.clone();
        if let Anchor::View(on) | Anchor::Edge { view: on, .. } | Anchor::Corner { view: on, .. } | Anchor::Centre { view: on, .. } = &mut anchor {
            *on = view;
        }
        anchor
    }
}

/// One more leader of a note on a view (#13059).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Branch {
    /// It ends on the edge's middle.
    Edge(ModelEdge),
    /// It ends where it was let go of on the edge: `along` is that part of the edge's length from its
    /// start, 0 to 1, as an anchor's.
    EdgeAt { edge: ModelEdge, along: f64 },
    /// It ends on the corner or the centre.
    Corner(ModelPoint),
    /// It ends on a centre annotation of the note's view, as an anchor on one does (#32487).
    Centre(CentreEnd),
}

impl Branch {
    /// The model references it points at (one for an edge or body corner; two for a line
    /// intersection; none for a centre annotation, whose own are the annotation's).
    pub fn references(&self) -> Vec<Reference<'_>> {
        match self {
            Branch::Edge(edge) | Branch::EdgeAt { edge, .. } => vec![Reference::Edge(edge)],
            Branch::Corner(point) => point.references(),
            Branch::Centre(on) => on.references(),
        }
    }

    /// The edge it ends on, and where along it: none for its middle. None for one on no edge.
    pub fn edge(&self) -> Option<(&ModelEdge, Option<f64>)> {
        match self {
            Branch::Edge(edge) => Some((edge, None)),
            Branch::EdgeAt { edge, along } => Some((edge, Some(*along))),
            Branch::Corner(_) | Branch::Centre(_) => None,
        }
    }
}

/// Why a note can't have `branches` branches and `leaders` leaders in all, when it can't: branches
/// point at a view's model, so a note on a sheet has none, and a note has at most [`MAX_LEADERS`].
/// The record and the commands share it, so a command refuses before it looks anything up.
pub fn leaders_refused(on_view: bool, branches: usize, leaders: usize) -> Option<String> {
    if branches > 0 && !on_view {
        Some("a note on a sheet has no branches: it points at no model".into())
    } else if leaders > MAX_LEADERS {
        Some(format!("a note has at most {MAX_LEADERS} leaders, its anchor's included"))
    } else {
        None
    }
}

/// Where the text of a note with a leader stands against it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeaderText {
    /// The leader ends beside the text, level with its middle: how every note saved before stands.
    #[default]
    Beside,
    /// The leader goes on as a line as long as the text's longest row: what comes before the text's first line break
    /// stands on it, the rest under it ([`above_the_line`]).
    OnLine,
}

impl LeaderText {
    /// Whether this is how a note saved with none stands.
    pub fn is_beside(&self) -> bool {
        *self == LeaderText::Beside
    }
}

/// How many of `text`'s paragraphs stand above the line of a note on one ([`LeaderText::OnLine`]): its first, or the
/// whole of the list it starts with, whose numbers go on.
pub fn above_the_line<T>(text: &Rich<T>) -> usize {
    let list = text.paragraphs.iter().take_while(|paragraph| paragraph.list != List::None).count();
    list.max(1).min(text.paragraphs.len())
}

/// One note of a drawing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    #[serde(with = "crate::ids")]
    pub id: u64,
    pub anchor: Anchor,
    /// Where it sits, in millimetres of paper from its sheet's corner, or from its view's centre.
    pub at: [f64; 2],
    pub content: RichContent,
    /// The height of its capitals on paper, when it sets its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap_mm: Option<f64>,
    /// The width its lines wrap to on paper, in millimetres, when it sets one (#25829): a line longer
    /// than that breaks between words, a word wider than it stands on a line of its own, and the
    /// note's own line breaks stay. None, as every note was before wrapping: each line is as long as
    /// its text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap_mm: Option<f64>,
    /// Where its lines break when they wrap (#27221). At spaces is what every note saved before had, and
    /// such a note keeps those lines, so its drawing prints as it did, until its text, its height or its
    /// width is edited ([`Note::set_line_breaks`]).
    #[serde(default, skip_serializing_if = "LineBreaks::is_at_spaces")]
    pub line_breaks: LineBreaks,
    /// Which end of its text sits at its place, and how each line stands in the block: left starts at the
    /// place, centre centres on it, right ends at it, each line of several the same way (#20122). None
    /// is the layout every note had before alignments: the block centred on the place, its lines
    /// starting at the block's left edge. A note saved without one reads as None and draws exactly as it
    /// did; the commands make a new note left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<HAlign>,
    /// How far its text is turned about its place, in degrees anticlockwise, kept as a view's turn is
    /// ([`kept_turn`], #34834). 0, as every note was before: level, and not written.
    #[serde(default, skip_serializing_if = "level")]
    pub rotation: f64,
    /// Whether its text stands beside its leader or on it. A note with no leader has no line to stand on.
    #[serde(default, skip_serializing_if = "LeaderText::is_beside")]
    pub leader_text: LeaderText,
    /// Its leaders beside its anchor's, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<Branch>,
    /// The press-in hardware hole it reads (#20112): its text is then the hardware record's now
    /// ([`super::hardware_callout`]), and `content` is the text it last had, kept for when the hole is lost.
    /// A flat pattern view's leader ends on that hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware: Option<HardwareRef>,
    /// The hole or chamfer of the model it reads (#36468): its text is then what the model says of it
    /// ([`super::callout`]), and `content` is the text it last had, as `hardware` keeps it. Never with `hardware`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callout: Option<Callout>,
    /// Part of its sheet's format, as an imported template brings its text (#3875): only on a sheet,
    /// read-only to the note commands, and replaced when a template is applied.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub format: bool,
}

/// Whether a note isn't turned.
fn level(rotation: &f64) -> bool {
    *rotation == 0.0
}

impl Note {
    /// Breaks its lines as a note made now does: inside Japanese and Chinese text too. Saved only on a
    /// note whose lines can differ for it, one that wraps and says such text or may come to (a field's
    /// value, what the model says for a callout), so an app that doesn't know it still reads every other note.
    pub fn set_line_breaks(&mut self) {
        let may_say = |part: &Part| match part {
            Part::Text(text) => solidcraft_sketch::has_script_breaks(text),
            Part::Field { .. } => true,
        };
        let differs = self.wrap_mm.is_some() && (self.hardware.is_some() || self.callout.is_some() || self.content.parts().0.iter().any(may_say));
        self.line_breaks = if differs { LineBreaks::ByScript } else { LineBreaks::AtSpaces };
    }

    /// The model references its leaders point at: the anchor's, then each branch's.
    pub fn references(&self) -> impl Iterator<Item = Reference<'_>> {
        self.anchor.references().into_iter().chain(self.branches.iter().flat_map(Branch::references))
    }

    /// The occurrence paths of the model references its leaders point at ([`Note::references`]).
    pub fn paths(&self) -> impl Iterator<Item = &[u64]> {
        self.references().map(Reference::path)
    }

    /// Whether it has a leader, wherever that ends now.
    pub fn has_leader(&self) -> bool {
        self.anchor.on_model() || !self.branches.is_empty()
    }

    /// Whether one of its leaders points at the model ([`Note::references`]).
    pub fn on_model(&self) -> bool {
        self.references().next().is_some()
    }

    /// Each centre annotation end its leaders name, the anchor's then each branch's, to name another
    /// in its place: a view's copy names the copies of its annotations.
    pub fn centre_ends_mut(&mut self) -> impl Iterator<Item = &mut CentreEnd> {
        let branches = self.branches.iter_mut().filter_map(|branch| if let Branch::Centre(on) = branch { Some(on) } else { None });
        self.anchor.centre_mut().into_iter().chain(branches)
    }

    /// The drawing's centre annotations its leaders end on, by id: a sheet reads it again when one of
    /// them changes or is deleted, as it reads a dimension that measures one.
    pub fn centre_annotations(&self) -> Vec<u64> {
        let anchor = if let Anchor::Centre { on, .. } = &self.anchor { Some(on) } else { None };
        let branches = self.branches.iter().filter_map(|branch| if let Branch::Centre(on) = branch { Some(on) } else { None });
        anchor.into_iter().chain(branches).filter_map(CentreEnd::annotation).collect()
    }
}

impl Record for Note {
    fn id(&self) -> u64 {
        self.id
    }
}

impl Drawing {
    /// The notes' rules (the module's notes). The views are checked first, so they are in id order
    /// here.
    pub(super) fn check_notes(&self) -> Result<()> {
        self.notes.check(MAX_NOTES, "note", |n| self.check_note(n))
    }

    /// Where in `sheets` the sheet a note with `anchor` is on sits: its own sheet, or its view's.
    pub fn sheet_of(&self, anchor: &Anchor) -> Option<usize> {
        let sheet = match anchor {
            Anchor::Sheet(sheet) => *sheet,
            _ => self.view(anchor.view()?)?.sheet,
        };
        self.sheets.iter().position(|one| one.id == sheet)
    }

    /// An anchor's rules, for a note and for anything else placed as one is: its sheet or view is
    /// one of the drawing's, and an edge or a corner keeps a dimension's reference rules.
    pub(super) fn check_anchor(&self, anchor: &Anchor) -> Result<()> {
        match anchor {
            Anchor::Sheet(sheet) => {
                require(self.sheets.iter().any(|s| s.id == *sheet), || {
                    format!("it is on sheet {}, which the drawing doesn't have", ids::encode(*sheet))
                })?;
            }
            Anchor::View(_) => {}
            Anchor::Edge { edge, along, .. } => check_edge_end(edge, *along)?,
            Anchor::Corner { point, .. } => check_point(point)?,
            Anchor::Centre { view, on } => self.check_centre_leader(on, *view)?,
        }
        match anchor.view() {
            Some(view) => require(self.view(view).is_some(), || format!("it is on view {}, which the drawing doesn't have", ids::encode(view))),
            None => Ok(()),
        }
    }

    /// A leader's end on centre annotation `on`, for a note or anything placed as one on view `view`:
    /// a mark, a line or one of its ends, or a pitch circle, on the same view, as a dimension's end is
    /// ([`Drawing::check_centre_end`]). A model point or edge is a corner's or an edge's.
    fn check_centre_leader(&self, on: &CentreEnd, view: u64) -> Result<()> {
        require(on.annotation().is_some(), || {
            "a leader on a centre annotation names a mark, a line, a line's end or a pitch circle: a model point is a corner, an edge an edge".into()
        })?;
        self.check_centre_end(on, view)
    }

    fn check_note(&self, n: &Note) -> Result<()> {
        self.check_anchor(&n.anchor)?;
        let leaders = usize::from(n.anchor.on_model()) + n.branches.len();
        if let Some(why) = leaders_refused(n.anchor.view().is_some(), n.branches.len(), leaders) {
            return Err(DocError::Invalid(why));
        }
        // Branches are only on a note on a view (just above), so it has one.
        let view = n.anchor.view().unwrap_or_default();
        for branch in &n.branches {
            match branch {
                Branch::Edge(edge) => check_edge(edge)?,
                Branch::EdgeAt { edge, along } => check_edge_end(edge, Some(*along))?,
                Branch::Corner(point) => check_point(point)?,
                Branch::Centre(on) => self.check_centre_leader(on, view)?,
            }
        }
        if let Some(hole) = &n.hardware {
            hole.validate()?;
            require(n.anchor.view().is_some(), || "a hardware callout is on a view".into())?;
        }
        if let Some(callout) = &n.callout {
            callout.validate()?;
            require(n.hardware.is_none(), || "it reads one thing of the model: a hardware hole, or a hole or chamfer".into())?;
            require(matches!(n.anchor, Anchor::Edge { .. }), || "a callout of a hole or chamfer points at an edge of a view's model".into())?;
        }
        // What it says is checked as a plain content's is: a style change is no new part.
        let says = n.content.joined();
        require(!says.0.is_empty(), || "it has some text".into())?;
        require(!n.format || matches!(n.anchor, Anchor::Sheet(_)), || "a note of a sheet's format is on a sheet".into())?;
        says.validate().map_err(|e| DocError::Invalid(e.0.into()))?;
        check_styles(&n.content)?;
        require(says.0.iter().all(can_read), || "its fields read the drawing, its sheet, its component or its newest revision".into())?;
        let [x, y] = n.at;
        require(is_paper_coordinate(x) && is_paper_coordinate(y), || format!("its place is at most {MAX_SIDE_MM} mm on paper"))?;
        require(n.cap_mm.is_none_or(|cap| CAP_MM.contains(&cap)), || format!("its text height is {} to {} mm", CAP_MM.start(), CAP_MM.end()))?;
        require(n.wrap_mm.is_none_or(|width| WRAP_MM.contains(&width)), || {
            format!("the width it wraps to is {} to {} mm", WRAP_MM.start(), WRAP_MM.end())
        })?;
        require(n.rotation == kept_turn(n.rotation), || "its rotation is 0 up to 360 degrees, kept to 0.01°".into())
    }
}

/// Whether a note can say `part`: words, or a field of what its sheet has.
pub(super) fn can_read(part: &Part) -> bool {
    !matches!(part, Part::Field { source: Source::Prompt | Source::Row | Source::Callout, .. })
}

/// The rules of `content`'s styles: the shape rich text has, and heights a note's text can have.
pub(super) fn check_styles(content: &RichContent) -> Result<()> {
    content.check().map_err(DocError::Invalid)?;
    let mut sizes = content.rich().paragraphs.iter().flat_map(|p| &p.runs).filter_map(|run| run.style.size_mm);
    require(sizes.all(|size| CAP_MM.contains(&size)), || format!("each word's text height is {} to {} mm", CAP_MM.start(), CAP_MM.end()))
}

/// Where one leader of a note, or of anything placed as one is, stands with the model now.
#[derive(Clone, Debug, PartialEq)]
pub struct End {
    pub status: Status,
    /// Where it ends, in the design's frame: when it is found.
    pub point: Option<Vec3>,
    /// What it points at was found by exact history, as one edge.
    pub exact: bool,
    /// For a callout's leader with no place of its own along a round rim: the rim's centre and two
    /// half-diameters square to each other, in the design's frame. It aims at the centre from its
    /// text and stops on the rim.
    pub rim: Option<[Vec3; 3]>,
}

impl End {
    /// The leader of no model reference: a note on a sheet or a view alone.
    const NONE: End = End { status: Status::Ok, point: None, exact: true, rim: None };

    fn edge(lookup: &mut Lookup<'_>, edge: &ModelEdge, along: Option<f64>) -> End {
        let (status, point, exact) = lookup.along(edge, along);
        End { status, point, exact, rim: None }
    }

    fn corner(lookup: &mut Lookup<'_>, point: &ModelPoint, basis: Option<&Plane>) -> End {
        // A note names no crossing ([`ModelPoint::Crossing`]): it reads no section's cut.
        match lookup.point(point, basis, None, None) {
            Ok(resolved) => End { status: Status::Ok, point: Some(resolved.at), exact: resolved.exact, rim: None },
            Err(status) => End { status, point: None, exact: false, rim: None },
        }
    }

    /// The leader on centre annotation `on` of `drawing`, on the view through `basis` (none: its view
    /// can't be read).
    fn centre(lookup: &mut Lookup<'_>, drawing: &Drawing, on: &CentreEnd, basis: Option<&Plane>) -> End {
        let Some(basis) = basis else {
            return End { status: Status::Unmeasurable("its view can't be read".into()), point: None, exact: false, rim: None };
        };
        match lookup.centre_tip(drawing, on, basis) {
            Ok((at, exact)) => End { status: Status::Ok, point: Some(at), exact, rim: None },
            Err(status) => End { status, point: None, exact: false, rim: None },
        }
    }
}

/// A note as the model has it now ([`Document::resolve_notes`]): never saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    /// Its anchor's leader: always [`Status::Ok`], with no point, for a note on a sheet or a view,
    /// which reads no model. The note's status is this one's: a lost branch loses only itself.
    pub anchor: End,
    /// Each branch's, in order.
    pub branches: Vec<End>,
    /// What the model says of what it reads, for a callout of a hole or a chamfer. What isn't found is
    /// the anchor's status too, whose leader is then gone.
    pub callout: Option<Reading>,
}

/// The rules of a leader's end on `edge`, `along` it where it was let go of.
fn check_edge_end(edge: &ModelEdge, along: Option<f64>) -> Result<()> {
    check_edge(edge)?;
    require(along.is_none_or(|t| (0.0..=1.0).contains(&t)), || "where its leader ends along its edge is a part of it from 0 to 1".into())
}

impl Document {
    /// The notes `wanted` of `drawing` (one of this design's drawings) as `model` (this design's) has
    /// them now, as [`Document::resolve_balloons`] finds balloons'. `Err` only for an id the drawing
    /// doesn't have.
    pub fn resolve_notes(&self, model: &Model, drawing: &Drawing, wanted: &[u64]) -> Result<Vec<Resolved>> {
        let mut lookup = Lookup::new(self, model);
        let state = model.state();
        wanted
            .iter()
            .map(|id| {
                let n = drawing.notes.by_id(*id).ok_or_else(|| DocError::Unknown(format!("note {}", ids::encode(*id))))?;
                let basis = n.anchor.view().and_then(|v| drawing.resolve_view(v).ok().map(|r| r.basis));
                let anchor = n.anchor.end(&mut lookup, drawing, basis.as_ref());
                let mut branch = |branch: &Branch| match branch {
                    Branch::Edge(edge) => End::edge(&mut lookup, edge, None),
                    Branch::EdgeAt { edge, along } => End::edge(&mut lookup, edge, Some(*along)),
                    Branch::Corner(point) => End::corner(&mut lookup, point, basis.as_ref()),
                    Branch::Centre(on) => End::centre(&mut lookup, drawing, on, basis.as_ref()),
                };
                let mut anchor = anchor;
                if let Some(hole) = &n.hardware
                    && let Err(why) = hardware_callout::read(&state.surface_sheets, hole)
                {
                    anchor.status = Status::lost(why);
                    anchor.point = None;
                }
                let mut branches: Vec<End> = n.branches.iter().map(&mut branch).collect();
                let callout = n.callout.as_ref().map(|callout| (callout, callout.of.read(self, model)));
                if let Some((callout, reading)) = &callout {
                    if let Some(status) = reading.status() {
                        // It keeps its last text, and points at nothing.
                        for end in std::iter::once(&mut anchor).chain(&mut branches) {
                            end.point = None;
                        }
                        anchor.status = status;
                    } else if anchor.status == Status::Ok && !callout.follows_model() {
                        anchor.status = Status::Overridden;
                    }
                    let aimed = |edge: &ModelEdge, end: &mut End, lookup: &mut Lookup<'_>| {
                        if end.point.is_some() {
                            end.rim = lookup.rim(edge);
                        }
                    };
                    if let Anchor::Edge { edge, along: None, .. } = &n.anchor {
                        aimed(edge, &mut anchor, &mut lookup);
                    }
                    for (branch, end) in n.branches.iter().zip(&mut branches) {
                        if let Branch::Edge(edge) = branch {
                            aimed(edge, end, &mut lookup);
                        }
                    }
                }
                Ok(Resolved { anchor, branches, callout: callout.map(|(_, reading)| reading) })
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "note_tests.rs"]
mod tests;
