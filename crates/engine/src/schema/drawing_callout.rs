//! The contracts of `drawing.hole_callout.add` and `drawing.chamfer_note.add` (`cmd/drawing_callout.rs`, #36468), and of
//! what `drawing.note.edit` changes of a callout. Their replies are `drawing.note.inspect`'s
//! ([`super::drawing_note::NoteResult`]), with a [`CalloutResult`].

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use solidcraft_doc::drawing::callout::read_text;
use solidcraft_doc::drawing::note::LeaderText;
use solidcraft_doc::drawing::rich_content::RichContent;
use solidcraft_geom::cell::{Content, HAlign, Part, Source};

use super::drawing_balloon::AtEdge;
use super::drawing_dimension::EdgeParam;
use super::drawing_note::{align, align_schema, leader_text_schema};
use super::drawing_view::ViewIdParam;
use super::hole_callout::DecimalsParam;

/// The text typed for a callout, in one string with names in braces or as it is saved: its parts, or paragraphs of
/// styled runs of them.
#[derive(Clone, Debug, PartialEq)]
pub struct CalloutTextParam(pub RichContent);

impl<'de> Deserialize<'de> for CalloutTextParam {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match Value::deserialize(d)? {
            Value::String(text) => read_text(&text).map(|parts| CalloutTextParam(parts.into())).map_err(D::Error::custom),
            saved => {
                let content = serde_json::from_value::<RichContent>(saved).map_err(D::Error::custom)?;
                content.check().map_err(D::Error::custom)?;
                // A piece is the hole's to have or not; a field its sheet can't read is refused as a note's is.
                let of_sheet = content.joined().0.into_iter().filter(|part| !matches!(part, Part::Field { source: Source::Callout, .. }));
                match solidcraft_doc::drawing::fields::unknown_field(&Content(of_sheet.collect())) {
                    Some(why) => Err(D::Error::custom(why)),
                    None => Ok(CalloutTextParam(content)),
                }
            }
        }
    }
}

impl JsonSchema for CalloutTextParam {
    fn schema_name() -> Cow<'static, str> {
        "CalloutText".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "A callout's text: a string where {callout} is all the model says, {without_quantity} the same without how many, and {quantity}, {size}, {drill_diameter}, {tolerance}, {depth}, {drill} and {top} its pieces ({{ and }} are braces); or a list of {text} and {field: {source: callout, key: all|without_quantity|quantity|size|drill_diameter|tolerance|depth|drill|top}} or a field a note's content can have; or paragraphs of styled runs of them, as a note's content is.",
            "anyOf": [{"type": "string"}, {"type": "array"}]
        })
    }
}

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
    /// The text typed for it, with `{callout}` where the model's goes, or the names of its pieces. Default: the
    /// model's alone, a hole's with how many before it, a chamfer's without.
    #[serde(default, deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "CalloutTextParam")]
    pub text: Option<CalloutTextParam>,
    /// The decimals of its lengths, 0 to 6 (inches show at least 3). Default: the drawing's drafting profile's.
    #[serde(default, deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "DecimalsParam")]
    pub decimals: Option<DecimalsParam>,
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
    /// Where its text stands against its leader: `beside` its end (the default), or `on_line`: the leader goes on as a
    /// line, with the text's first line above it and the rest under it.
    #[serde(default)]
    #[schemars(schema_with = "leader_text_schema")]
    pub leader_text: LeaderText,
    /// How far its text is turned about its place, in degrees anticlockwise, kept as 0 up to 360, to 0.01. None: level.
    #[serde(default, deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "f64")]
    pub rotation: Option<f64>,
    /// Where its leader ends on the edge: `middle` (the default: a round edge's leader aims at its centre and stops
    /// on its rim, another's ends on its middle) or `picked`, the edge's `point`.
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
    /// alone to aim at the centre again, as each of its other leaders then does.
    #[serde(deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "AtEdge")]
    pub at_edge: Option<AtEdge>,
    /// The text typed for it, or `null` for the model's alone.
    #[serde(deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<CalloutTextParam>")]
    pub text: Option<Option<CalloutTextParam>>,
    /// Its decimals, or `null` for the default.
    #[serde(deserialize_with = "super::present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<DecimalsParam>")]
    pub decimals: Option<Option<DecimalsParam>>,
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
    /// Whether its text follows the model: not when a text typed for it has none of the model's pieces.
    pub follows_model: bool,
    /// What each piece of the model's text says now, in the order the whole has them; none when it isn't found.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pieces: Vec<CalloutPiece>,
}

/// One piece of what the model says of a callout's hole or chamfer.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CalloutPiece {
    /// `quantity`, `size`, `tolerance`, `depth`, `drill` or `top`, as a callout's text names it.
    pub key: String,
    pub text: String,
}
