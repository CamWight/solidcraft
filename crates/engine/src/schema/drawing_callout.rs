//! The contracts of `drawing.hole_callout.add` and `drawing.chamfer_note.add` (`cmd/drawing_callout.rs`, #36468), and of
//! what `drawing.note.edit` changes of a callout. Their replies are `drawing.note.inspect`'s
//! ([`super::drawing_note::NoteResult`]), with a [`CalloutResult`].

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use solidcraft_geom::cell::HAlign;

use super::drawing_balloon::AtEdge;
use super::drawing_dimension::EdgeParam;
use super::drawing_note::{align, align_schema};
use super::drawing_view::ViewIdParam;
use super::hole_callout::{CountPlaceParam, DecimalsParam};

/// What `drawing.hole_callout.add` and `drawing.chamfer_note.add` take.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct AddParams {
    /// The view to put it on.
    /// An existing view id (priority), saved Browser name, printed label text, or structural label in the open drawing; text is trimmed, case-sensitive, and must identify exactly one view across all forms.
    pub view: ViewIdParam,
    /// An edge of the hole (of its bore, its counterbore or its countersink) or of the chamfer, picked as
    /// `drawing.dimension.add` picks an edge: what the callout reads, and where its leader ends.
    pub edge: EdgeParam,
    /// Where its text sits on paper, in millimetres from the view's centre.
    pub at: [f64; 2],
    /// The text typed for it, with `{callout}` where the model's goes. Default: the model's alone.
    #[serde(default, deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub text: Option<String>,
    /// The decimals of its lengths, 0 to 6 (inches show at least 3). Default: 2, as a new dimension's.
    #[serde(default, deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "DecimalsParam")]
    pub decimals: Option<DecimalsParam>,
    /// Where it writes how many holes read alike, or how many edges the chamfer cuts: `before`, `after` or
    /// `none`. Default: `before` for a hole, `none` for a chamfer.
    #[serde(default, deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "CountPlaceParam")]
    pub count: Option<CountPlaceParam>,
    /// The height of its capitals on paper, in millimetres: 0.5 to 100.
    #[serde(default, deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "f64")]
    pub cap_mm: Option<f64>,
    /// The width its lines wrap to on paper, in millimetres: 1 to 5000.
    #[serde(default, deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "f64")]
    pub wrap_mm: Option<f64>,
    /// Which end of its text sits at its place: `left` (the default), `centre` or `right`.
    #[serde(default, deserialize_with = "align", skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "align_schema")]
    pub align: Option<HAlign>,
    /// Where its leader ends on the edge: `middle` (the default: a round edge's leader aims at its centre and stops
    /// on its rim, another's ends on its middle; a chamfer's leader ends on the edge of the chamfer nearest the text)
    /// or `picked`, the edge's `point`.
    #[serde(default)]
    pub at_edge: AtEdge,
    /// Other edges of the same feature, each with a leader of its own: 16 leaders in all, `edge`'s included.
    #[serde(default)]
    pub edges: Vec<EdgeParam>,
}

/// What `drawing.note.edit` changes of a callout, each only when given.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct CalloutSet {
    /// Another edge for its leader to end on, of the same feature or another: the callout then reads that hole
    /// or chamfer. On another feature its other leaders go, as they point at the one before.
    #[serde(deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "EdgeParam")]
    pub edge: Option<EdgeParam>,
    /// Where its leader ends on the edge, as an add takes it: `picked` with an `edge` picked by a point, `middle`
    /// alone to aim at the centre again.
    #[serde(deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "AtEdge")]
    pub at_edge: Option<AtEdge>,
    /// The text typed for it, or `null` for the model's alone.
    #[serde(deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub text: Option<Option<String>>,
    /// Its decimals, or `null` for the default.
    #[serde(deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<DecimalsParam>")]
    pub decimals: Option<Option<DecimalsParam>>,
    /// Where it writes the count.
    #[serde(deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "CountPlaceParam")]
    pub count: Option<CountPlaceParam>,
}

/// What a callout reads now.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CalloutResult {
    /// `hole` or `chamfer`.
    pub kind: String,
    /// The Hole or Chamfer feature.
    pub feature: u64,
    /// How many holes read as this one, or how many edges the chamfer cuts; none when it isn't found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    /// Whether its text follows the model: not when a text typed for it has no `{callout}`.
    pub follows_model: bool,
}
