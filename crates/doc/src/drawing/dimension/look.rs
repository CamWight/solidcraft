//! How a dimension looks beside its number (#36966): an inspection dimension's rounded frame
//! ([`Inspection`]), and the choices of an ordinate set ([`SetLook`]). Neither changes what a dimension
//! measures, and one that chooses nothing saves nothing.

use serde::{Deserialize, Serialize};

use super::super::measure::Measured;
use super::{Dimension, DimensionKind};
use crate::Result;
use crate::drawing::require;

/// The longest text on either side of an inspection dimension's number, in characters.
pub const MAX_INSPECTION_CHARS: usize = 32;

/// A dimension marked for inspection: its number stands in a frame with round ends, a chain's or a set's
/// each number in its own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inspection {
    /// What it is called where it is inspected (`A1`), in the frame before its number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How many of the parts are inspected (`100%`), in the frame after its number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<String>,
}

/// When an ordinate set's leaders bend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeaderBends {
    /// Where numbers would overlap, moved apart as little as can be.
    #[default]
    Automatic,
    /// Every one but its origin's.
    Always,
    /// None: numbers stay in line with their points, over each other where the points are that near.
    Never,
}

/// How an ordinate set looks, over what every set has always looked like: the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetLook {
    /// Its numbers read without a minus on both sides of its origin. What they measure keeps its sign.
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub unsigned: bool,
    /// Its numbers grow the other way from its origin.
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub reversed: bool,
    /// An arrow at its origin points the way its numbers grow.
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub arrow: bool,
    /// One line runs through all its leaders.
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub running_line: bool,
    #[serde(default, skip_serializing_if = "LeaderBends::is_automatic")]
    pub bends: LeaderBends,
    /// Its origin's leader and 0 aren't drawn.
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub origin_hidden: bool,
}

impl LeaderBends {
    fn is_automatic(&self) -> bool {
        *self == LeaderBends::Automatic
    }
}

impl SetLook {
    /// Whether it chooses nothing, which saves nothing.
    pub fn is_default(&self) -> bool {
        *self == SetLook::default()
    }

    /// `members`, how far a set's targets are from its origin, as this look has them grow.
    pub(super) fn grown(self, members: &mut [Measured]) {
        // One in line with the origin reads 0, never -0.
        for member in members.iter_mut().filter(|member| self.reversed && member.value != 0.0) {
            member.value = -member.value;
        }
    }

    /// `member` of a set as its text reads it.
    pub(super) fn read(self, member: Measured) -> Measured {
        if self.unsigned { Measured { value: member.value.abs(), ..member } } else { member }
    }
}

/// The rules of `d`'s look: an inspection's texts are short and on one line, and only an ordinate set has
/// its choices.
pub(super) fn check(d: &Dimension) -> Result<()> {
    let ordinate = matches!(d.kind, DimensionKind::Ordinate { .. });
    require(ordinate || d.set_look.is_default(), || "only an ordinate set has `set_look`".into())?;
    let texts = d.inspection.iter().flat_map(|inspection| [&inspection.label, &inspection.rate]).flatten();
    for text in texts {
        let short = (1..=MAX_INSPECTION_CHARS).contains(&text.chars().count());
        require(short && !text.trim().is_empty() && !text.chars().any(char::is_control), || {
            format!("an inspection's label and rate are each 1 to {MAX_INSPECTION_CHARS} characters on one line")
        })?;
    }
    Ok(())
}
