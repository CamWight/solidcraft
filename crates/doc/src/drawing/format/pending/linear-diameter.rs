//! A diameter dimension can be shown as a linear dimension (#32740): a `radial` dimension's kind may hold
//! `linear`, the way it runs (`horizontal`, `vertical` or `along` a direction), its extension lines from the
//! circle's two sides and its line between them, with the diameter's symbol. An older drawing needs no
//! transformation: none of its diameters has `linear`, and they keep their leaders. The last release warns
//! about the newer format; it can't read `linear`, so it keeps the dimensions that have it through a save
//! without drawing them, and opens the rest.
