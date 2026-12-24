//! A parts list may save `mass_unit_in_heading: true` (in its `parts_list` record): its untouched MASS
//! heading is then drawn with the unit, `MASS (kg)`. The heading itself is saved as before. A drawing
//! saved without it has the flag off, so its parts lists keep exactly the headings they print. The last
//! release warns about the newer format number, opens what it can read and keeps the rest.
