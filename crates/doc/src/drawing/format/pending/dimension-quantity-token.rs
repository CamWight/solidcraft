//! A dimension's text (`override_text`) may hold `{qty}` beside `{value}` (#32090): how many holes
//! alike the Hole feature's hole it measures is, its own and the copies later Patterns and Mirrors
//! make, counted as its hole callout counts them, so a text such as `{qty}× {value} THRU` follows
//! the model. Only a text that holds it changes; an older drawing's text can't hold it (its braces
//! were doubled when templates came in), so nothing in it is rewritten. A drawing using `{qty}` in a
//! dimension's text needs this release or newer: older releases refuse the drawing, saying to update.
