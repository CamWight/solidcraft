//! PRIVATE MEASURING BUILD for #38659, never for a pull request: where a sheet's frame spends the window's
//! thread. Each thread counts its own, so a worker's calls of the same code are left out.
use std::cell::Cell;

/// What each [`Part`] times. `extract1` to `extract2` follow one another in a frame; the rest lie inside them.
pub const NAMES: [&str; 15] = [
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

/// The microseconds of each part since the last call.
pub fn take() -> [u64; NAMES.len()] {
    US.replace([0; NAMES.len()])
}
