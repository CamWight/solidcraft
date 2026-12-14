//! A table can stand in parts side by side, each with its heading (`split`: `rows`, `gap_mm` and
//! `side`, #13056), saved only when it is split. An older drawing's tables are each one part. The last
//! release warns about the newer format number, opens the rest of the drawing, and sets aside, then
//! writes back, each table that has `split`; other tables read as usual.
