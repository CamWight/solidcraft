//! Contracts and result types for the commands in `cmd/drawing_annotations.rs`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::drawing_view::ViewIdParam;

/// What `drawing.annotations.repair` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct RepairParams {
    /// The views whose lost annotations are looked for, by id.
    #[schemars(length(min = 1))]
    pub views: Vec<ViewIdParam>,
    /// Answers what would become of each, and changes nothing.
    #[serde(default)]
    pub dry_run: Option<bool>,
}

/// What became of a lost annotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RepairOutcome {
    /// It is on the model again, all of it.
    Back,
    /// Someone has to say what it points at now.
    NeedsYou,
    /// Pointing at the model doesn't put it back.
    Cant,
}

/// Why one that isn't back isn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RepairReason {
    /// Where it was isn't known.
    Unplaced,
    /// Nothing of its kind is where it was.
    Nothing,
    /// More than one thing of its kind is where it was.
    Several,
    /// Its dimension would read another number there.
    Changed,
    /// It isn't lost by what it points at on the model: `why` says by what.
    Other,
}

/// A lost annotation, and what became of it.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RepairItem {
    pub object: String,
    pub view: String,
    /// The kind of annotation: `dimension`, `note`, `balloon`, `centre_mark`, `centre_line`, `centre_circle`,
    /// `feature_frame`, `datum_feature` or `placed_symbol`.
    pub kind: &'static str,
    pub outcome: RepairOutcome,
    /// How many of the things it points at were lost.
    pub lost: usize,
    /// How many of those were found again: they are put back even when others are not.
    pub found: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<RepairReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// A view that couldn't be looked at, and why.
#[derive(Debug, Serialize, JsonSchema)]
pub struct NotRead {
    pub view: String,
    pub why: String,
}

/// What `drawing.annotations.repair` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RepairResult {
    /// Every annotation of those views that was lost.
    pub items: Vec<RepairItem>,
    /// How many of them are back.
    pub back: usize,
    /// How many need someone to say what they point at now.
    pub needs_you: usize,
    /// How many can't be put back by pointing at the model.
    pub cant: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_read: Vec<NotRead>,
    /// Whether this only says what would happen.
    pub dry_run: bool,
    /// In the warn parameter-check mode: what the call's parameters got wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub param_warnings: Vec<String>,
}
