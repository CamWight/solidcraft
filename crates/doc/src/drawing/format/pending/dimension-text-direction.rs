//! A dimension can set how its own text sits (#32740): it may hold `text_direction`, `aligned` (with and
//! above its line) or `unidirectional` (horizontal), in place of the way the drawing's standard sets it. An
//! older drawing needs no transformation: none of its dimensions has `text_direction`, and they keep
//! following the drawing. The last release warns about the newer format; it can't read `text_direction`, so
//! it keeps the dimensions that have one through a save without drawing them, and opens the rest.
