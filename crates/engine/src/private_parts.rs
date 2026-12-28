//! PRIVATE MEASURING BUILD for #38659, never for a pull request: where a sheet's frame spends the window's
//! thread. Each thread counts its own, so a worker's calls of the same code are left out.
use std::cell::Cell;

/// What each [`Part`] times. `extract1` to `extract2` follow one another in a frame; the rest lie inside them.
/// Those that begin with `f_` lie inside `finish`, one after another; those with `mb_` are sizes in kB, not times.
pub const NAMES: [&str; 37] = [
    "extract1",
    "finish",
    "begin",
    "step",
    "extract2",
    "drawable",
    "next",
    "copy",
    "before",
    "cells",
    "texts",
    "assemble",
    "marks",
    "scene",
    "sheet_pictures",
    "f_close_before",
    "f_close_after",
    "f_revision",
    "f_world",
    "f_resolve",
    "f_same",
    "f_drawing",
    "f_centre_key",
    "f_sizes",
    "f_shown",
    "f_prepared",
    "f_entry",
    "f_dimensions",
    "f_count",
    "f_free",
    "mb_prepared_old",
    "mb_kept_before",
    "mb_kept_after",
    "mb_index",
    "mb_meshes",
    "mb_prepared",
    "mb_found",
];

thread_local! {
    static US: Cell<[u64; NAMES.len()]> = const { Cell::new([0; NAMES.len()]) };
}

/// Times a named part until it is let go of.
pub struct Part(&'static str, web_time::Instant);

impl Part {
    pub fn of(name: &'static str) -> Self {
        Self(name, web_time::Instant::now())
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        let mut all = US.get();
        for (name, us) in NAMES.iter().zip(&mut all) {
            if *name == self.0 {
                *us += u64::try_from(self.1.elapsed().as_micros()).unwrap_or(u64::MAX);
            }
        }
        US.set(all);
    }
}

/// The most a store may keep: `SHEETTIME_KEEP_MB` in place of every limit when it is set, else `limit`.
pub fn most(limit: usize) -> usize {
    static MB: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    MB.get_or_init(|| std::env::var("SHEETTIME_KEEP_MB").ok()?.parse().ok()).map_or(limit, |mb| mb.saturating_mul(1 << 20))
}

/// Notes a size under `name`, in kB. The first one of a frame counts.
pub fn note(name: &str, bytes: usize) {
    let mut all = US.get();
    for (known, kb) in NAMES.iter().zip(&mut all) {
        if *known == name && *kb == 0 {
            *kb = u64::try_from(bytes / 1024).unwrap_or(u64::MAX);
        }
    }
    US.set(all);
}

/// The microseconds of each part since the last call.
pub fn take() -> [u64; NAMES.len()] {
    US.replace([0; NAMES.len()])
}
