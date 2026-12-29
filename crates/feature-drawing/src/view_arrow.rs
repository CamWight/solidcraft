//! An auxiliary view's viewing arrow on its parent (#13044): which way the view looks on the
//! parent's paper ([`looking_on`]), and where the arrow and its letter stand beside the parent's
//! outline ([`place`]), in paper millimetres. The arrow stands on the side the view is seen from,
//! square to the fold line and pointing into the parent, its tip [`GAP_MM`] off the parent's
//! outline; its letter stands upright past its tail, as ISO 128-30's reference arrow names a view.

use std::f64::consts::PI;

use solidcraft_geom::paper::annotate::{ArrowShape, Leader, Terminator};
use solidcraft_geom::paper::{Item, MAX_COORDINATE_MM};
use solidcraft_math::{Aabb2, Plane, Vec2, Vec2Geom, Vec3Geom};

use crate::{Refused, Result};

/// How long the arrow is from its tail to its tip, in paper millimetres.
pub const LENGTH_MM: f64 = 10.0;
/// The gap between the parent's outline and the arrow's tip, and between its tail and its letter's
/// box, in paper millimetres.
pub const GAP_MM: f64 = 3.0;
/// The arrow's head: filled, 3.5 mm from its tip to its base, its sides 20° apart (ISO 129-1 takes
/// 15° to 90°).
pub const HEAD: Terminator = Terminator::Arrow { shape: ArrowShape::Filled, length_mm: 3.5, angle: PI / 9.0 };
/// The least a view's line of sight shows on its parent's paper, as a part of its length (the sine of
/// its angle to the parent's own line of sight): less, and the arrow would have no way to point.
pub const MIN_ON_PAPER: f64 = 1e-6;

const OPERATION: &str = "view arrow";

/// Which way a view of basis `view` looks, on the paper of its parent of basis `parent`: its line of
/// sight, `-(x × y)` of `view`, read along `parent`'s paper x and y, as a unit. For a view folded from
/// its parent that is square to the fold line, from the side it is seen from into the parent. None
/// when a basis isn't finite, or the line of sight shows on the parent's paper as less than
/// [`MIN_ON_PAPER`] of its length: the view looks along the parent's own line of sight.
pub fn looking_on(parent: &Plane, view: &Plane) -> Option<Vec2> {
    let sight = view.y.cross(view.x);
    let length = sight.len();
    if !(length.is_finite() && length > 0.0) {
        return None;
    }
    Vec2::new(sight.dot(parent.x), sight.dot(parent.y)).unit_above(MIN_ON_PAPER * length)
}

/// A viewing arrow placed on the sheet ([`place`]), in paper millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewArrow {
    /// Where it points to, [`GAP_MM`] off the parent's outline.
    pub tip: Vec2,
    /// The unit it points along: the view's line of sight on the parent's paper.
    pub direction: Vec2,
    /// Where it starts, [`LENGTH_MM`] back from its tip.
    pub tail: Vec2,
    /// The box its letter is set in, upright, [`GAP_MM`] past its tail along its line.
    pub letter: Aabb2,
}

/// Where the viewing arrow pointing along `direction` stands beside the parent's `outline` (its box
/// on the sheet), its letter's box `letter_half` in size, moved by `offset` from that place. From the
/// outline's middle, a line back along the arrow leaves the outline at the side it meets first; the
/// tip stands [`GAP_MM`] past that, the tail [`LENGTH_MM`] further back, and the letter's box
/// [`GAP_MM`] past the tail, its nearest side square to the line touching that gap. All three move by
/// `offset`.
///
/// # Errors
///
/// [`Refused`] for an outline that is empty or not finite, a direction of no length or not finite, a
/// letter size below 0 or not finite, an offset not finite, or a place past the paper's coordinates.
pub fn place(outline: Aabb2, direction: Vec2, letter_half: Vec2, offset: Vec2) -> Result<ViewArrow> {
    let refuse = |reason| Refused { operation: OPERATION, reason };
    if outline.is_empty() || !outline.min.is_finite() || !outline.max.is_finite() {
        return Err(refuse("the parent's outline is a box of finite numbers"));
    }
    let along = direction.normalized().ok_or(refuse("the arrow's direction has a length"))?;
    if !(letter_half.is_finite() && letter_half.x >= 0.0 && letter_half.y >= 0.0) {
        return Err(refuse("the letter's size is a finite number of at least 0 each way"));
    }
    if !offset.is_finite() {
        return Err(refuse("the arrow's offset is finite"));
    }
    let half = outline.size() * 0.5;
    // How far along the line back from the middle each pair of sides is; a side the line runs along is never met.
    let reach = |side: f64, run: f64| if run == 0.0 { f64::INFINITY } else { side / run.abs() };
    let out = reach(half.x, along.x).min(reach(half.y, along.y));
    let tip = outline.center() - along * (out + GAP_MM) + offset;
    let tail = tip - along * LENGTH_MM;
    // How far the letter's box reaches along the line from its middle.
    let across = along.x.abs() * letter_half.x + along.y.abs() * letter_half.y;
    let middle = tail - along * (GAP_MM + across);
    let letter = Aabb2 { min: middle - letter_half, max: middle + letter_half };
    let on_paper = |p: Vec2| p.x.abs() <= MAX_COORDINATE_MM && p.y.abs() <= MAX_COORDINATE_MM;
    if ![tip, tail, letter.min, letter.max].into_iter().all(on_paper) {
        return Err(refuse("the arrow lies within the paper's coordinates"));
    }
    Ok(ViewArrow { tip, direction: along, tail, letter })
}

/// `arrow`'s strokes, `width_mm` wide: its line from its tail to its [`HEAD`], then the head, filled,
/// its point on the tip ([`Leader::items`]).
///
/// # Errors
///
/// [`Refused`] when the leader can't be drawn there: a width the paper refuses is left to the scene.
pub fn items(arrow: &ViewArrow, width_mm: f64) -> Result<Vec<Item>> {
    let leader = Leader { points: vec![arrow.tip, arrow.tail], landing_mm: None, terminator: HEAD, width_mm };
    leader.items().map_err(|_| Refused { operation: OPERATION, reason: "the arrow can't be drawn there" })
}

#[cfg(test)]
#[path = "view_arrow_tests.rs"]
mod tests;
