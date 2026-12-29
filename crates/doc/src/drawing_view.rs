//! A drawing view's settings (W07, #5866): which way it looks, its scale and how it draws.
//! `drawing.view.snapshot` takes them whole; a saved view (W12) keeps the same fields, each one
//! optional so that a projected view can follow its parent.

use std::sync::Arc;

use cad_values::Plane;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use solidcraft_feature_drawing::view_orientation::{looking_along, match_named_view, rotated_looking};
use solidcraft_geom::Vec3Geom;
use solidcraft_geom::cell::Projection;
use solidcraft_geom::drawing_view::{Invalid, NamedView, ProjectedSide, Scale, basis_looking, projected_basis};
use solidcraft_geom::paper::line::LineGroup;
use solidcraft_render::VisualStyle;

use crate::drawing::fold::{Axonometry, pictorial_basis};
use crate::drawing::view::{kept_turn, turn_sin_cos};
use crate::{DocError, Result as DocResult};

/// The most of its reference parts a view shows, as a percent.
pub const MAX_REFERENCE_SHOWN_PERCENT: f64 = 100.0;
/// The widest margin a view shows its reference parts in, in model millimetres.
pub const MAX_REFERENCE_MARGIN_MM: f64 = 1e6;
/// Why a view takes only one of the two.
pub const ONE_REFERENCE_ROOM: &str = "give reference_shown_percent or reference_margin_mm, not both";

/// Occurrence paths from the design's root, each the subtree it places. Shared, so resolving a view
/// on every redraw copies none of them.
pub type OccurrencePaths = Arc<[Vec<u64>]>;

/// One body of a part a view leaves out (#22107): the occurrences that place it, from the design's
/// root (`[]` for the design's own bodies), and its definition's body name, the pair a view's shown
/// body carries. Matched by name, so a body rebuilt by its feature stays left out; a body renamed
/// since matches nothing and is drawn again.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HiddenBody {
    #[serde(default)]
    pub path: Vec<u64>,
    pub body: String,
}

/// The bodies a view leaves out, each on its own ([`HiddenBody`]). Shared, as [`OccurrencePaths`].
pub type HiddenBodies = Arc<[HiddenBody]>;

/// Which way a view looks: by name, or along any direction with an up.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ViewDirection {
    Named(NamedView),
    Looking(Looking),
}

/// A view along `direction` with `up` toward the top of the paper, through `origin` (the world
/// origin when not given).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Looking {
    pub direction: [f64; 3],
    pub up: [f64; 3],
    #[serde(default)]
    pub origin: [f64; 3],
}

impl<'de> Deserialize<'de> for ViewDirection {
    /// One message for anything that is neither, rather than serde's "did not match any variant".
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<ViewDirection, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Either {
            Named(NamedView),
            Looking(Looking),
        }
        let message = "view is front, back, top, bottom, left, right, iso, iso_front_right, iso_front_left, iso_back_right, iso_back_left, or {direction, up, origin?}";
        Ok(match Either::deserialize(d).map_err(|_| serde::de::Error::custom(message))? {
            Either::Named(view) => ViewDirection::Named(view),
            Either::Looking(looking) => ViewDirection::Looking(looking),
        })
    }
}

impl Default for ViewDirection {
    fn default() -> Self {
        ViewDirection::Named(NamedView::Front)
    }
}

impl ViewDirection {
    /// The view's basis: a named view's exact one, or one built from the direction and up.
    pub fn basis(&self) -> Result<Plane, Invalid> {
        match *self {
            ViewDirection::Named(view) => Ok(view.basis()),
            ViewDirection::Looking(Looking { direction, up, origin }) => basis_looking(direction.into(), up.into(), origin.into()),
        }
    }

    /// `view` turned anticlockwise on paper by `degrees` (kept to 0.01° in 0..360°).
    /// Returns [`ViewDirection::Named`] at 0°, and [`ViewDirection::Looking`] with the same
    /// line of sight and rotated `up` otherwise, so views projected from it stay aligned.
    pub fn rotated(view: NamedView, degrees: f64) -> Self {
        let angle = kept_turn(degrees);
        if angle == 0.0 {
            return ViewDirection::Named(view);
        }
        let (sin, cos) = turn_sin_cos(angle);
        let (direction, up) = rotated_looking(view, sin, cos);
        ViewDirection::Looking(Looking { direction, up, origin: [0.0, 0.0, 0.0] })
    }

    /// Which [`NamedView`] this direction looks along and how far anticlockwise on paper it is
    /// turned (0 up to 360°, in steps of 0.01°), when its origin is at the world origin and its
    /// line of sight matches one of [`NamedView::ALL`].
    pub fn named_and_angle(&self) -> Option<(NamedView, f64)> {
        match *self {
            ViewDirection::Named(view) => Some((view, 0.0)),
            ViewDirection::Looking(Looking { origin, .. }) => {
                if origin.iter().any(|&c| !c.is_finite() || c.abs() > 1e-9) {
                    return None;
                }
                let basis = self.basis().ok()?;
                let (named, degrees) = match_named_view(basis.x, basis.y)?;
                Some((named, kept_turn(degrees)))
            }
        }
    }

    /// The view from `side` of what this one shows, with the edge they share kept in line: Right sees
    /// what is on this view's right. That is a view projected to that side in third angle, whatever
    /// angle the drawing projects in.
    pub fn toward(&self, side: ProjectedSide) -> DocResult<Self> {
        let invalid = |why: Invalid| DocError::Invalid(why.to_string());
        Ok(Self::of_basis(&projected_basis(&self.basis().map_err(invalid)?, side, Projection::Third).map_err(invalid)?))
    }

    /// The isometric view from the corner of what this one shows that lies `right` and `up` (each 1 or
    /// -1) on its paper.
    pub fn corner(&self, right: f64, up: f64) -> DocResult<Self> {
        let basis = self.basis().map_err(|why| DocError::Invalid(why.to_string()))?;
        Ok(Self::of_basis(&pictorial_basis(&basis, (right, up), Projection::Third, Axonometry::Isometric)?))
    }

    /// The direction whose basis is `basis`: the named view it is, turned or not, else the direction itself.
    fn of_basis(basis: &Plane) -> Self {
        let (direction, up) = looking_along(basis);
        let looking = ViewDirection::Looking(Looking { direction, up, origin: basis.origin.into() });
        let named = looking.named_and_angle().map(|(view, degrees)| Self::rotated(view, degrees));
        // One that is only near a named view, or turned between two steps of 0.01°, stays the direction it is: a name
        // would move it a little each time.
        let same = |&Plane { x, y, .. }: &Plane| (x - basis.x).len().max((y - basis.y).len()) < 1e-9;
        named.filter(|named| named.basis().is_ok_and(|named| same(&named))).unwrap_or(looking)
    }
}

/// Tangent edges, where faces meet smoothly: left out (the default) or drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TangentEdges {
    #[default]
    Hide,
    Show,
}

/// Which of the bodies its design places a view draws (#22107): every one (the default, whatever the
/// browser shows), or only those the design shows, as the browser's eyes leave them: a body's own,
/// its placements', its folders' and groups'. Its own `source`, `hide` and `hide_bodies` apply on top
/// of either.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shows {
    #[default]
    All,
    Design,
}

/// Which state of its assembly a view draws (#13048): as the design places its parts (the default),
/// or one of the design's exploded views, by its id. The design is never changed: the view draws a
/// copy. An id the design no longer has draws a placeholder, never refuses the file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exploded {
    #[default]
    Assembled,
    View(u64),
}

/// Which configuration of the design a view draws (#13048): the design's active one, as the design
/// is now (the default), or a row of its configuration table by the row's id
/// ([`crate::config::ConfigRow`]), which a rename keeps. The design is never changed: the view draws a
/// copy. A row the design no longer has draws a placeholder, never refuses the file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewConfiguration {
    #[default]
    Active,
    Row(u64),
}

/// Most joints a view's position sets.
pub const MAX_POSE_JOINTS: usize = 64;
/// Most values one joint has in a position: at least as many as any joint kind has
/// ([`crate::joints::JointKind::dofs`]).
pub const MAX_JOINT_VALUES: usize = 6;
/// The largest value a position saves, either way, in radians or millimetres.
pub const MAX_POSE_VALUE: f64 = 1e9;
/// Most overlays a view draws over its own position.
pub const MAX_OVERLAYS: usize = 8;

/// One joint's values in a view's position, by the joint's id, in the units and order joints save them
/// ([`crate::joints::JointKind::dofs`]: angles in radians, distances in mm).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JointPose {
    pub joint: u64,
    pub values: Vec<f64>,
}

/// A step of one of the design's motion studies, by the study's id: a whole step, as studies count
/// them ([`crate::motion::MotionStudy::steps`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudyStep {
    pub id: u64,
    pub step: u32,
}

impl StudyStep {
    /// Its study among `studies` and the step a view draws of it: a step past the study's end draws
    /// its last. None when the design no longer has the study.
    pub fn drawn<'a>(&self, studies: &'a [crate::motion::MotionStudy]) -> Option<(&'a crate::motion::MotionStudy, u32)> {
        studies.iter().find(|m| m.id == self.id).map(|m| (m, self.step.min(m.steps)))
    }
}

/// The position of its assembly a view draws (#13048): as the design places its parts (the
/// default), with some of its joints at values of its own, or at a step of one of its motion
/// studies. The design is never changed: the view draws a copy. A joint or study the design no
/// longer has is skipped, never refuses the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pose {
    #[default]
    Designed,
    Joints(Arc<[JointPose]>),
    Study(StudyStep),
}

/// How a view draws its reference parts (bill of materials type `reference`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceStyle {
    /// As the view draws its other parts, whatever style that is.
    SameAsView,
    Of(VisualStyle),
}

impl ReferenceStyle {
    /// What [`ReferenceStyle::SameAsView`] is written as; a style is written by its own name.
    pub const SAME_AS_VIEW: &str = "same_as_view";

    /// The style they draw in, in a view of style `view`.
    pub fn in_view(self, view: VisualStyle) -> VisualStyle {
        match self {
            ReferenceStyle::SameAsView => view,
            ReferenceStyle::Of(style) => style,
        }
    }
}

impl Default for ReferenceStyle {
    fn default() -> Self {
        ReferenceStyle::Of(VisualStyle::default())
    }
}

impl Serialize for ReferenceStyle {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            ReferenceStyle::SameAsView => serializer.serialize_str(ReferenceStyle::SAME_AS_VIEW),
            ReferenceStyle::Of(style) => style.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ReferenceStyle {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::IntoDeserializer as _;
        match String::deserialize(deserializer)?.as_str() {
            ReferenceStyle::SAME_AS_VIEW => Ok(ReferenceStyle::SameAsView),
            name => VisualStyle::deserialize(name.into_deserializer()).map(ReferenceStyle::Of),
        }
    }
}

/// What a view makes of its reference parts (#38701).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceLook {
    /// Thin lines of a long dash and two dots, whole around a section's cut.
    Dashed,
    /// Thin solid lines, whole around a section's cut.
    #[default]
    Thin,
    /// As the view draws its other parts: in its style, at its visible width, and cut by a section.
    LikeOtherParts,
    /// Not drawn.
    Hidden,
}

impl ReferenceLook {
    /// Whether they draw apart from the view's other parts, in a [`ReferenceStyle`] of their own.
    pub fn draws_apart(self) -> bool {
        matches!(self, ReferenceLook::Dashed | ReferenceLook::Thin)
    }
}

/// How far past its model a view reaches on each side to show its reference parts (#38701).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReferenceMargin {
    /// This many model millimetres, or as far as they go when that is less: 0 to [`MAX_REFERENCE_MARGIN_MM`].
    Mm(f64),
    /// As far as they go.
    All,
}

impl ReferenceMargin {
    /// What [`ReferenceMargin::All`] is written as; a distance is written as its number.
    pub const ALL: &str = "all";

    pub fn in_range(self) -> bool {
        match self {
            ReferenceMargin::Mm(mm) => mm.is_finite() && (0.0..=MAX_REFERENCE_MARGIN_MM).contains(&mm),
            ReferenceMargin::All => true,
        }
    }
}

impl Default for ReferenceMargin {
    fn default() -> Self {
        ReferenceMargin::Mm(0.0)
    }
}

impl Serialize for ReferenceMargin {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            ReferenceMargin::Mm(mm) => serializer.serialize_f64(*mm),
            ReferenceMargin::All => serializer.serialize_str(ReferenceMargin::ALL),
        }
    }
}

impl<'de> Deserialize<'de> for ReferenceMargin {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Mm(f64),
            Named(String),
        }
        match Written::deserialize(deserializer) {
            Ok(Written::Mm(mm)) => Ok(ReferenceMargin::Mm(mm)),
            Ok(Written::Named(name)) if name == ReferenceMargin::ALL => Ok(ReferenceMargin::All),
            _ => Err(D::Error::custom("a margin is a number of millimetres or \"all\"")),
        }
    }
}

/// How much of its reference parts a view shows round its model: every view has one of the two.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReferenceRoom {
    /// This part of the way to the box that also holds them, each side on its own: its own
    /// `reference_shown_percent`, which no other view follows.
    Percent(f64),
    Margin(ReferenceMargin),
}

impl ReferenceRoom {
    /// A view's own percentage, when it has one, else `margin`.
    pub fn of(percent: f64, margin: Option<ReferenceMargin>) -> Self {
        if percent > 0.0 { ReferenceRoom::Percent(percent) } else { ReferenceRoom::Margin(margin.unwrap_or_default()) }
    }

    /// The margin, for a view that has no percentage.
    pub fn margin(self) -> Option<ReferenceMargin> {
        match self {
            ReferenceRoom::Percent(_) => None,
            ReferenceRoom::Margin(margin) => Some(margin),
        }
    }

    /// Whether the view stops at its model.
    pub fn is_none(self) -> bool {
        self == ReferenceRoom::Margin(ReferenceMargin::default())
    }
}

/// What a view shows and how. Every field has a default: the front view at the scale that fits
/// its page, visible lines only, tangent edges hidden.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ViewSettings {
    pub view: ViewDirection,
    /// None: the largest preset scale at which the view fits its page ([`Scale::fit`]). Not
    /// written when None: a snapshot refuses a null scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<Scale>,
    pub visual_style: VisualStyle,
    /// How reference parts draw (bill of materials type `reference`).
    pub reference_style: VisualStyle,
    pub reference_look: ReferenceLook,
    /// Whether reference parts hide the model's lines behind them.
    pub reference_hides_model: bool,
    /// How far the view's boundary grows from the model's box towards the box that also holds its
    /// reference parts, each side on its own: 0 to [`MAX_REFERENCE_SHOWN_PERCENT`].
    pub reference_shown_percent: f64,
    /// Or how far past the model's box it reaches to show them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_margin_mm: Option<ReferenceMargin>,
    pub tangent_edges: TangentEdges,
}

/// The settings a saved view sets itself, each on its own: one left out follows the view's parent,
/// then [`ViewSettings`]'s default ([`crate::drawing::Drawing::resolve_view`]). None is written.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ViewOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<Scale>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visual_style: Option<VisualStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_style: Option<ReferenceStyle>,
    /// What it makes of its reference parts: [`ReferenceLook::Thin`] when no view of its chain sets it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_look: Option<ReferenceLook>,
    /// How far past the model it reaches to show them: not at all when no view of its chain sets it. A view with a
    /// percentage of its own has none, and no view follows one past it ([`ReferenceRoom`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_margin_mm: Option<ReferenceMargin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_hides_model: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tangent_edges: Option<TangentEdges>,
    /// The subtrees it draws, with `[]` for the design's own bodies: every body the design places
    /// when no view of its chain sets them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occurrences: Option<OccurrencePaths>,
    /// The subtrees it leaves out: none when no view of its chain sets them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide: Option<OccurrencePaths>,
    /// The bodies of its parts it leaves out, each on its own: none when no view of its chain sets
    /// them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_bodies: Option<HiddenBodies>,
    /// Which bodies it draws, every one or only those the design shows: every one when no view of
    /// its chain sets it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shows: Option<Shows>,
    /// The ISO 128 line group its lines are drawn in: its sheet's, then its drawing's, when no view
    /// of its chain sets one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_group: Option<LineGroup>,
    /// The state of its assembly it draws: assembled when no view of its chain sets one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exploded: Option<Exploded>,
    /// The position of its assembly it draws: the design's when no view of its chain sets one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pose: Option<Pose>,
    /// The other positions of its assembly it draws over its own, in phantom lines (#13048): none
    /// when no view of its chain sets them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlays: Option<Arc<[Pose]>>,
    /// The configuration of the design it draws: the active one when no view of its chain sets one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub configuration: Option<ViewConfiguration>,
}

impl ViewOverrides {
    /// Sets nothing: every setting follows.
    pub fn is_empty(&self) -> bool {
        self == &ViewOverrides::default()
    }
}

impl ViewSettings {
    /// How much of its reference parts it shows round its model.
    pub fn reference_room(&self) -> ReferenceRoom {
        ReferenceRoom::of(self.reference_shown_percent, self.reference_margin_mm)
    }

    /// What reading alone can't check: the percent's and the margin's range, and the view's basis.
    pub fn validate(&self) -> Result<Plane, Invalid> {
        let percent = self.reference_shown_percent;
        if !(percent.is_finite() && (0.0..=MAX_REFERENCE_SHOWN_PERCENT).contains(&percent)) {
            return Err(Invalid("reference_shown_percent is a number from 0 to 100"));
        }
        if !self.reference_margin_mm.is_none_or(ReferenceMargin::in_range) {
            return Err(Invalid("reference_margin_mm is a number from 0 to 1000000, or \"all\""));
        }
        if percent > 0.0 && self.reference_margin_mm.is_some() {
            return Err(Invalid(ONE_REFERENCE_ROOM));
        }
        self.view.basis()
    }
}

#[cfg(test)]
#[path = "drawing_view_tests.rs"]
mod tests;
