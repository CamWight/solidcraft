//! A revision cloud's paper maths (#13061), in paper millimetres: the rules that measure its outline
//! and the arcs it draws round it. The record ([`solidcraft_geom::revision::Cloud`]) holds the
//! outline as data; the drawing checks it with [`check_outline`] and draws it with [`cloud_arcs`].
//!
//! Each side is cut into [`chords`] about the arc size long, each chord one arc turning through
//! [`CLOUD_SWEEP`] and bulging away from the outline's inside.

use solidcraft_geom::fill::segments_meet;
use solidcraft_math::{Seg2, Vec2, Vec2Geom};

use crate::paper_gaps::straight_length;
use crate::{Refused, Result};

/// The most arcs a cloud may draw.
pub const MAX_CLOUD_ARCS: usize = 10_000;
/// Each arc's chord, about, when none is given.
pub const DEFAULT_CLOUD_ARC_MM: f64 = 10.0;
/// The shortest side a cloud's outline may have.
pub const CLOUD_SIDE_MM: f64 = 0.1;
/// The least area a cloud's outline may close.
const CLOUD_AREA_MM2: f64 = 1.0;
/// The angle each of a cloud's arcs turns through.
pub const CLOUD_SWEEP: f64 = 2.0 * std::f64::consts::FRAC_PI_3;

fn refused(reason: &'static str) -> Refused {
    Refused { operation: "revision cloud", reason }
}

/// The rules that measure a cloud's outline `points` with arcs about `arc_mm` long: it closes at
/// least 1 mm², never crosses itself (no two sides meet but neighbours), each side is at least
/// [`CLOUD_SIDE_MM`] long, and it draws at most [`MAX_CLOUD_ARCS`] arcs in all. The record keeps the
/// rest: its corner count, paper coordinates and arc size.
///
/// # Errors
/// The rule `points` breaks.
pub fn check_outline(points: &[[f64; 2]], arc_mm: f64) -> Result<()> {
    if points.len() < 3 {
        return Err(refused("a cloud's outline has 3 to 200 corners"));
    }
    if !(signed_area(points).abs() / 2.0 >= CLOUD_AREA_MM2) {
        return Err(refused("a cloud closes at least 1 mm²"));
    }
    let sides: Vec<([f64; 2], [f64; 2])> = points.iter().copied().zip(points.iter().copied().cycle().skip(1)).collect();
    // A simple outline, so its outside is one side of every side.
    let last = sides.len().saturating_sub(1);
    for (k, (a, b)) in sides.iter().enumerate() {
        for (l, (c, d)) in sides.iter().enumerate().skip(k + 2) {
            let neighbours = k == 0 && l == last;
            if !neighbours && segments_meet(*a, *b, *c, *d) {
                return Err(refused("a cloud's outline never crosses itself"));
            }
        }
    }
    let lengths: Vec<f64> = sides.iter().map(|(a, b)| straight_length(*a, *b)).collect();
    if !lengths.iter().all(|length| *length >= CLOUD_SIDE_MM) {
        return Err(refused("a cloud's corners are at least 0.1 mm apart"));
    }
    // Summed as floats, as a count can saturate.
    let arcs: f64 = lengths.iter().map(|length| chords(*length, arc_mm) as f64).sum();
    if !(arcs <= MAX_CLOUD_ARCS as f64) {
        return Err(refused("a cloud draws at most 10,000 arcs: make its arcs longer"));
    }
    Ok(())
}

/// Whether the outline `points` runs anticlockwise, so its inside is on the left of each side.
pub fn anticlockwise(points: &[[f64; 2]]) -> bool {
    signed_area(points) >= 0.0
}

/// Twice the area `points` close, positive when they run anticlockwise.
fn signed_area(points: &[[f64; 2]]) -> f64 {
    let next = points.iter().cycle().skip(1);
    points.iter().zip(next).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum()
}

/// How many equal chords a side `length` long is cut into: the count nearest arcs `arc_mm` long, at
/// least one.
pub fn chords(length: f64, arc_mm: f64) -> usize {
    // Rounded and at least one; `as` saturates, and the caller's cap bounds the count.
    ((length / arc_mm).round() as usize).max(1)
}

/// The arcs of a cloud round `points` (a simple outline, `anticlockwise` or not), with chords about
/// `arc_mm` long ([`chords`]), in order round the outline. Each arc turns through [`CLOUD_SWEEP`]
/// and bulges away from the outline's inside, and starts on the corner or cut where the one before
/// it ends. A chord with no direction (its ends one point, or not finite) draws none.
pub fn cloud_arcs(points: &[[f64; 2]], arc_mm: f64, anticlockwise: bool) -> Vec<Seg2> {
    // Anticlockwise, the inside is on the left of each side, so each arc's centre is on that side
    // and the arc turns anticlockwise round it, bulging out to the right; clockwise, the reverse.
    let turn = if anticlockwise { 1.0 } else { -1.0 };
    // A 120° arc on a chord c has radius c / √3, and its centre is half that in from the chord's
    // middle.
    let radius_per_chord = 1.0 / 3f64.sqrt();
    let mut arcs = Vec::new();
    for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
        let count = chords(straight_length(*a, *b), arc_mm);
        let (a, b) = (Vec2::from(*a), Vec2::from(*b));
        let at = |k: usize| a.lerp(b, k as f64 / count as f64);
        for k in 0..count {
            let (p, q) = (at(k), at(k + 1));
            let Some(left) = (q - p).normalized().map(Vec2Geom::perp) else { continue };
            let radius = p.dist(q) * radius_per_chord;
            let center = p.lerp(q, 0.5) + left * (turn * radius * 0.5);
            arcs.push(Seg2::Arc { center, radius, start: (p - center).angle(), sweep: CLOUD_SWEEP * turn });
        }
    }
    arcs
}

#[cfg(test)]
#[path = "revision_cloud_tests.rs"]
mod tests;
