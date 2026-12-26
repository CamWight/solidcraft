//! The plain 2D maths of placing a label among other drawn things.

use cad_values::Vec2;

/// The letter height at which a text, broken into rows as wide as `room` (width, height), fills it:
/// `long` is the text's length on one row and `pitch` the distance between rows, both for letters 1
/// high. With letters `c` high there are `long * c / width` rows, the first's own height with them,
/// so `pitch * long * c² / width = height + pitch * c`; the positive root.
#[must_use]
pub fn filling_height(long: f64, pitch: f64, room: Vec2) -> f64 {
    let wide = room.x * pitch;
    (wide + (wide * wide + 4.0 * pitch * long * room.x * room.y).sqrt()) / (2.0 * pitch * long)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At that height the rows' whole depth is the box's height and one pitch more, for texts short and
    /// long in boxes low and high; a longer text or a smaller box has smaller letters.
    #[test]
    fn a_text_fills_its_box_at_its_filling_height() {
        for (long, pitch, room) in [
            (100.0, 1.67, Vec2::new(47.65, 5.0)),
            (3.0, 1.2, Vec2::new(10.0, 80.0)),
            (4096.0, 1.67, Vec2::new(27.0, 4.0)),
        ] {
            let high = filling_height(long, pitch, room);
            let rows = long * high / room.x;
            assert!(
                high > 0.0 && (rows * pitch * high - room.y - pitch * high).abs() < 1e-9 * room.y,
                "{long} on {room:?}: {high}"
            );
            assert!(filling_height(2.0 * long, pitch, room) < high);
            assert!(filling_height(long, pitch, room * 0.5) < high);
        }
    }
}
