//! `file.pack` (#3890 K12): the saved design and the files its links name, in one `.zip` to hand
//! on. The design goes at the top level, written as `file.save` writes it, with each link path
//! pointing at `designs/<name>`; each file a link names (a linked design, a linked STEP file, a
//! drawing's source) goes under `designs/`, byte for byte. Packs go one level deep: what a linked
//! design names in turn is listed in the reply, not followed. A link to a design that came from the
//! session names no file, so nothing is packed for it.
//!
//! A pack holds the files as saved, so a design with unsaved changes or no file is refused; the
//! design, its file and its links are left as they were. Every linked file is checked before any
//! is read, and the sizes are summed before any is read, within [`solidcraft_io::MAX_PACK_BYTES`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;
use solidcraft_io::{MAX_PACK_DESIGNS, PACK_DESIGNS, PackWriter};

use super::CommandSpec;
use super::component_link::is_step_source;
use super::design_link::{absolute, linked_files, map_paths, read_linked_file, resolve};
use crate::params::bad;
use crate::schema::file_pack::{DeeperLink, PackParams, PackResult, PackedDesign};
use crate::schema::{TypedContract, output_schema_for};
use crate::{EngineError, Result, Session};

const CMD: &str = "file.pack";
const CONTRACT: TypedContract<PackParams> = TypedContract::new();
/// The longest path taken, in bytes, as `drawing.export`'s.
const MAX_PATH_BYTES: usize = 4096;

pub static COMMANDS: &[CommandSpec] = &[CommandSpec::new(CMD, "Pack Design", crate::checked!("file.pack", pack))
    .any_part()
    .icon("export")
    .noundo()
    .doc_only()
    .contract(&CONTRACT)
    .output(output_schema_for::<PackResult>)
    .params("path: .zip file → {path, bytes, design, designs: [{file, entry}], deeper: [{design, path}]}. The saved design at the top level, as file.save writes it (linked_bodies as last saved), its links and its drawings' sources pointing at designs/<name>, and each file they name under designs/, byte for byte, once each; a link to a design from the session names no file and is kept as it is; the files a linked design names are listed in deeper, not followed. Refused when the design has no file or unsaved changes, or a linked file can't be read or isn't a design or STEP file; at most 1 GiB in all.")];

fn pack(s: &mut Session, p: &Value) -> Result<Value> {
    let request: PackParams = crate::schema::read(CMD, p)?;
    let path = request.path;
    if path.len() > MAX_PATH_BYTES || !solidcraft_io::is_pack_path(&path) {
        return Err(bad(CMD, "path must be a .zip file"));
    }
    let io = |e: std::io::Error| EngineError::Other(e.to_string());
    solidcraft_io::vfs::check(&path).map_err(io)?;
    let own = s.path.clone().ok_or_else(|| bad(CMD, "the design has no file yet: save it first"))?;
    if s.is_dirty() {
        return Err(bad(CMD, "the design has unsaved changes: save it first"));
    }
    let files = packed_files(s, &own)?;
    // Every file checked from its text, then measured, before any is read.
    for file in &files {
        let shown = file.to_string_lossy();
        solidcraft_io::vfs::check_design_path(&shown, Some(&own)).map_err(|e| bad(CMD, format!("{shown}: {e}")))?;
    }
    let mut total = 0u64;
    for file in &files {
        let shown = file.to_string_lossy();
        total = total.saturating_add(solidcraft_io::vfs::len(&shown).map_err(|e| bad(CMD, format!("{shown}: {e}")))?);
    }
    solidcraft_io::fits_pack(total).map_err(|e| bad(CMD, e.to_string()))?;

    let mut pack = PackWriter::default();
    let (mut designs, mut deeper, mut entries) = (Vec::new(), Vec::new(), BTreeMap::new());
    for file in files {
        let shown = file.to_string_lossy().into_owned();
        let bytes = read_linked_file(&file, Some(&own)).map_err(|e| bad(CMD, e.reason))?;
        // A design is read to list what it names; anything else but a STEP file is refused by its
        // path alone, never quoted.
        let named = if is_step_source(&shown) {
            Vec::new()
        } else {
            let linked = solidcraft_io::read_design(&bytes).map_err(|_| bad(CMD, format!("{shown}: not a design file")))?;
            linked_files(&linked, Some(&shown))
        };
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let entry = pack.add(Some(PACK_DESIGNS), &name, &bytes).map_err(|e| bad(CMD, e.to_string()))?;
        deeper.extend(named.iter().map(|f| DeeperLink { design: entry.clone(), path: f.to_string_lossy().into_owned() }));
        designs.push(PackedDesign { file: shown, entry: entry.clone() });
        entries.insert(file, entry);
    }
    // The design as its file keeps it (without the linked bodies when it is saved so), its link
    // paths whole until they are made the entries' names.
    let mut design = s.design_saved(None);
    map_paths(&mut design, |link| entries.get(&absolute(&resolve(Some(&own), link))).cloned().unwrap_or_else(|| link.to_string()));
    let format = super::file::default_design_format(&own);
    // As file.save writes it by default: fast compression, no preview, the saved model kept.
    let top = s.unsigned_bytes(&design, &own, format, solidcraft_io::DesignCompression::Fast, false, true)?;
    let name = Path::new(&own).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let design = pack.add(None, &name, &top).map_err(|e| bad(CMD, e.to_string()))?;
    let bytes = pack.finish().map_err(|e| bad(CMD, e.to_string()))?;
    // Checked again just before writing, as drawing.export does.
    solidcraft_io::vfs::check(&path).map_err(io)?;
    solidcraft_io::write_atomic(Path::new(&path), &bytes, false).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    let reply = PackResult { path, bytes: bytes.len(), design, designs, deeper, param_warnings: Vec::new() };
    serde_json::to_value(reply).map_err(|e| EngineError::Other(e.to_string()))
}

/// Each file the design's links and its drawings' sources name, once, in the order first named
/// ([`linked_files`]), within what a pack carries. The design itself is never one of them.
fn packed_files(s: &Session, own: &str) -> Result<Vec<PathBuf>> {
    let files = linked_files(&s.doc, Some(own));
    let itself = absolute(Path::new(own));
    if let Some(file) = files.iter().find(|file| **file == itself) {
        return Err(bad(CMD, format!("{}: a design can't be packed as its own link", file.display())));
    }
    if files.len() > MAX_PACK_DESIGNS {
        return Err(bad(CMD, format!("the design links {} files; a pack holds at most {MAX_PACK_DESIGNS}", files.len())));
    }
    Ok(files)
}

#[cfg(test)]
#[path = "file_pack_tests.rs"]
mod tests;
