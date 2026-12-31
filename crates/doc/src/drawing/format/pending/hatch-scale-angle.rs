//! A drawing's hatch can have its own scale and angle: its paint saves `scale` and `angle_deg`. An
//! older drawing has neither, and a hatch at the pattern's own size with no turn is saved as before.
//! The last release warns about the newer format number, keeps a hatch that has one aside unread and
//! opens the rest of the drawing.
