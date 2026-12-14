//! A drawing can save a title block label, a table heading, a view label's words or the text over a
//! title block cell (`title_block_overrides`) as a built-in message
//! (`{"message": "drawing.paper.cell.title"}`, #19884) in place of its English text, so the words
//! print in the drawing's language and follow a change of it. New title blocks, tables and view
//! labels save their words so, and so do the note and document type a built-in template gives its
//! first sheet's cells. Text someone typed is still saved as the text itself. An older drawing has
//! typed text only: it reads and prints exactly as it did, in English, and no step rewrites it, as
//! its English can't be told from English typed on purpose. The last release warns about the newer
//! format number. It sets aside a sheet whose title block holds a built-in message, with everything
//! on that sheet, and a table or view whose words are one, and writes them back on save. It opens
//! the drawing while a sheet is left: one with no title block, or with typed words only. When every
//! sheet's title block holds a built-in message, as a new title block does, no sheet is left, so it
//! refuses the drawing and asks for an update. In a design, that drawing stays closed and is
//! written back on save.
