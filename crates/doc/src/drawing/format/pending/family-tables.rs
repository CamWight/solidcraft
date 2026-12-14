//! A table can list the design's configurations, a row each (`kind: {family: {of}}`, #13056), with a
//! NAME column and a column per configuration column as it was when the table was added. An older
//! drawing has no family tables. The last release warns about the newer format number, opens the
//! rest of the drawing, and sets aside, then writes back, each family table.
