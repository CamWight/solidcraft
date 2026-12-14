//! A table can hold cells typed in (`kind: {general: {rows: [{key: text}]}}`, #13056), each row its
//! cells by column key, as plain text. An older drawing has no general tables. The last release
//! warns about the newer format number, opens the rest of the drawing, and sets aside, then writes
//! back, each general table.
