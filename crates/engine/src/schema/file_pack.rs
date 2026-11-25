//! Contracts and result types for `file.pack` (`cmd/file_pack.rs`, #3890 K12).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Pack the saved design and the files its links and its drawings' sources name into one .zip
/// to hand on.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct PackParams {
    /// The .zip file to write.
    pub path: String,
    /// Pack the linked files outside the design's folder too. Default: false, only the files in
    /// the design's folder and the folders below it are packed, and the others are listed in
    /// `left_out`.
    #[serde(default)]
    pub include_outside: bool,
}

/// A linked file in the pack: a linked design, a linked STEP file or a drawing's source.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PackedDesign {
    /// The file it was copied from.
    pub file: String,
    /// Its name in the pack, under `designs/`.
    pub entry: String,
}

/// A file a linked design names, left out of the pack: packs go one level deep.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DeeperLink {
    /// The linked design that names it, by its name in the pack.
    pub design: String,
    /// The file's whole path, as that design's link or drawing source finds it from the file
    /// the design was copied from.
    pub path: String,
}

/// A file the design's links or its drawings' sources name, left out of the pack. The design's
/// link to it is kept as the design's file keeps it.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LeftOut {
    /// The file's whole path.
    pub path: String,
    pub reason: LeftOutReason,
}

/// Why a linked file is left out of the pack. A closed list, so a script can act on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LeftOutReason {
    /// It is outside the design's folder and the folders below it; `include_outside` packs it.
    OutsideFolder,
    /// Its name is a STEP file's, but its text doesn't start as STEP text does (`ISO-10303-21;`).
    NotStep,
}

impl LeftOutReason {
    /// Every reason, in the order the schema lists them.
    pub const ALL: [LeftOutReason; 2] = [LeftOutReason::OutsideFolder, LeftOutReason::NotStep];
}

/// What `file.pack` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PackResult {
    /// The .zip file written.
    pub path: String,
    /// Its size in bytes.
    pub bytes: usize,
    /// The design's name in the pack, at the top level.
    pub design: String,
    /// Each file its links and its drawings' sources name, once each, in the order first named.
    pub designs: Vec<PackedDesign>,
    /// The files those designs name, not followed.
    pub deeper: Vec<DeeperLink>,
    /// The files its links and its drawings' sources name that are not in the pack, and why.
    pub left_out: Vec<LeftOut>,
    /// In the warn parameter-check mode: what the call's parameters got wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub param_warnings: Vec<String>,
}

#[cfg(test)]
#[path = "file_pack_tests.rs"]
mod tests;
