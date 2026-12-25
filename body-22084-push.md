A drawing made in French (or any other language) printed English text: title block labels, parts list and revision table headings, and view labels. With this PR, every word the app writes on a drawing prints in the drawing's own language. Text people typed stays as they typed it.

A new drawing also starts with a smaller title block, 170 x 45 mm. Saved drawings keep the block they have.

Fixes #19884.

Changes a default: yes — a new drawing's title block is 170 x 45 mm with 16 cells instead of 180 x 61 mm with 19, old behaviour kept behind preference iso-7200

Three more things start differently in a new drawing. The Title is the design's description; it's the name, as before, while there is no description, and always in the ISO 7200 block. Dates are written YYYY-MM-DD; Drawing Settings, "Dates as", has three more forms and the computer's own order, as before. A drawing started in the app takes the app's language; Drawing Settings, "Language", changes it, and scripts and the CLI still start in English. Saved drawings keep all of this as they have it. This "yes" waits for a maintainer's decision.

## What changes

- **Built-in words follow the drawing's language.** A new drawing saves the words SolidCraft gives it as built-in messages, not as English text: its title block labels, its table headings and its view label words ("DETAIL", "SECTION", "SCALE"). Each prints in the drawing's language. Change the drawing's language and they print again in the new one.
- **A table's heading has room.** A heading longer than in English, such as the Dutch GECONTROLEERD, gets the room its word needs from the table's widest column, so the table keeps its size.
- **Typed text stays as typed.** Anything someone typed over a cell, a heading or a label is saved and printed as typed, in every language.
- **Old drawings print as before.** A drawing saved before this PR has its words as typed English text, and it prints and saves exactly as it did. A block saved with the English built-in labels still counts as the built-in block in the sheet panel.
- **A drawing made in the app takes the app's language.** Scripts and the CLI keep `en` unless they ask for another.
- **The command-line program still prints English words.** It has no language catalogs, so a drawing in Arabic exported with it gets the right-to-left layout with English labels and headings. The file keeps its built-in messages, and the app prints them in the drawing's language.
- **An untitled design's name prints in the drawing's language**, as its tab shows it (Untitled, Sketch1, Body2, Component3).
- **Paper words use the screen's own words where it has them.** 62 new messages in the pending catalog files, with text in 38 languages beside English; Lao lacks four of them and Malay one, which print in English.
- **The screen's labels don't change.** A screen label whose English matches a paper word, such as "Assembly" or "Scale", shows what it showed before. The paper words are read only by id (`READ_BY_ID_ONLY`, as main does for the Measure messages).
- **It works in the app, not only in tests.** The app keeps most catalogs as a packed table without their JSON. The drawing's words are read through `Locale::reading`, which reads that table, so the app prints the same words as the tests.

## How it fits

- `geom::cell::PaperText` holds a typed string or a built-in message id. It is data only, so geom gains no lookup. A plain string reads as typed text, so old files are unchanged.
- `engine::paper_words::resolve` is the one rule every layout calls: the catalog for the exact language, then its base language (`fr-CA`, then `fr`), then English, then the id.
- One pending drawing-format note (`paper-text-messages.rs`), with no format step. A newer file opened by the last release takes the documented newer-file path.
- `drawing.inspect` still returns the printed text in `title_block_cells[].text`, so its readers see what the paper shows.

## A smaller title block for new drawings

**This part changes what a new drawing looks like, so it needs a maintainer's decision.**

A new drawing now starts with a title block of 170 x 45 mm. Today's is 180 x 61 mm.

![Today's title block and the new one on A4](https://raw.githubusercontent.com/CamWight/solidcraft/a5921b4e6c7076d5c2b0d3f3b6c1fdc59f4ff091/title-block-a4-today-and-new.png)
![The same on A3](https://raw.githubusercontent.com/CamWight/solidcraft/a5921b4e6c7076d5c2b0d3f3b6c1fdc59f4ff091/title-block-a3-today-and-new.png)

The new one in English, French, Arabic and Japanese:

![The new title block in four languages](https://raw.githubusercontent.com/CamWight/solidcraft/a5921b4e6c7076d5c2b0d3f3b6c1fdc59f4ff091/title-block-four-languages.png)

**Why:** today's block takes too much of a small sheet. On A4 upright it leaves 10 mm of width beside it and takes 61 mm of height. The new one is 16 mm lower and 10 mm narrower: 7,650 instead of 10,980 square millimetres, 30% less.

**What changes in it**
- **Title is the description** from Design Properties, or the component's own when the sheet documents one. Without a description it is the name, as today. It has no limit of 25 characters any more. Releases up to 0.72 show the name there.
- Its values are 2.5 mm high and its labels 1.8 mm, the smallest letters ISO 3098 has. The title and the reference are 3.5 mm. Today they are 3.5, 2.5 and 5 mm.
- **Reference** takes the place of Identification number: it's the name of the file, without its extension. A design saved under another name shows the new one.
- **Revision, Document status and Department** aren't in it. ISO 7200 asks for an identification number, so the new block isn't an ISO 7200 one; the old one stays for that.

**What stays**
- **Every saved drawing** keeps its block and prints as before.
- **Templates people saved** keep theirs, and new drawings from them too.
- **The old block** is one pick away, for any sheet: Sheet Settings or Add Sheet, Title block, "SolidCraft · ISO 7200". It's the same block as today, line for line; a test compares it with the one release 0.69.0 saved. Scripts get it with `"title_block": "iso-7200"`.
- **A script that writes over `identification_number`, `revision`, `document_status` or `department` on a new drawing now stops**, as the new block doesn't have these four cells: "its title block has no text cell `revision` to override". To avoid it, ask for the old block, in the same `drawing.sheet.set` or before it: `"title_block": "iso-7200"`. The error now names the standard block that has the cell.
- **The older 12-cell block** (180 x 49 mm) stays in both menus, under its size instead of "compact", as the new block is the smaller one. Scripts get it with `"title_block": "compact"`, as before.

## A fix: no material and no mass where no material is chosen

A drawing of a part with no material printed "Default" as its material and a mass. That mass came from an assumed density of 1.29 g/cm³, so a steel part would read about a sixth of its real weight, with nothing to say so. "Default" isn't a real material.

Both are now empty in the title block, the parts list and notes, until each body that counts has a material. Check Drawing says which bodies have none. A material typed as a property prints, but gives no mass. A mass typed over the cell stays. Saved drawings print as before until their language or drafting profile is set, even to the one they already have.

## Dates

- **The drawing sets how its dates print.** Drawing Settings has a "Dates as" row: `YYYY-MM-DD` (what a new drawing starts with), `DD/MM/YYYY`, `MM/DD/YYYY`, `DD.MM.YYYY`, or the computer's own order, as every drawing had before. The title block and the revision table print a revision's date in it, and a new row's date is filled in with it.
- **A date is saved one way.** A date typed in the drawing's format is saved as `YYYY-MM-DD`, so changing the format shows every date again in the new one. Other text, such as `TBC`, is saved and printed as typed. A date that could be two days in the drawing's format is refused, with the format to type it in. With the computer's own order dates stay text, as before.
- **The sheet says which format it is.** The new title block prints the format, small, under the date, so 03/04/2026 can't be read two ways. In a cell too low or too narrow for both, the date prints alone. The ISO 7200 block doesn't print it.
- **Room for it.** In the new block the date's cell is 30 mm wide, and "Created by" and "Approved by" are 50 mm each. A 20-letter name prints whole at full size.
- **Saved drawings print as they did**, in the computer's order and with no format beside the date.

## Numbers in Arabic text

After an Arabic word a number lost its sign and unit to the wrong side: "±0.2 mm" read "mm 0.2±". On paper a number now stays whole, with its sign, unit, tolerance or date, in every script that reads from the right. This also puts right notes and dimensions in saved drawings: only the wrong-side signs and units move. Text in a model's sketches stays as it was.

## Every text in the title block is whole

A text too long for its cell was cut with "...". Now it gets smaller, down to 1.8 mm, and goes on a second row. Labels do the same. If it still doesn't fit, it keeps getting smaller until all of it is there, and Check Drawing and `drawing.inspect` say that it's too long.

Chinese and Japanese have no spaces between words, so there a row can end between any two characters. It never ends after an opening mark, and the next never starts with a closing mark or a small kana, as in the window's own text. Lao has no spaces either, but finding its words needs a dictionary, so it breaks only at the spaces it has: a long Lao text stays on one row in smaller letters. Notes and tables still break between words only.

In a 50 x 10 mm cell about 900 letters come out 0.5 mm high, and the 4,096 a cell can hold about 0.24 mm. Those two figures are calculated, not measured on paper.

## Materials and finishes in the drawing's language

- The 13 materials of SolidCraft's library and the 9 finishes of its list print in the drawing's language, wherever the sheet shows them. The design keeps what it has.
- Only a whole text that is exactly one of ours is translated. "Anodised 15 µm, black" stays as typed; "Steel" typed by hand becomes "Stahl" on a German drawing.
- **Six wrong finish words are corrected.** A design that already has the old words prints them as saved.

| Language | Was | Now | What was wrong |
|---|---|---|---|
| Spanish, mill finish | Bruto de fresado | Bruto de laminación | said milled with a cutter |
| Catalan, mill finish | Brut de fresat | Brut de laminació | said milled with a cutter |
| Ukrainian, mill finish | Поверхня після фрезерування | Поверхня після прокатування | said milled with a cutter |
| Georgian, brushed | ხეხილი, #4, … | გახეხილი, #4, … | the word for fruit trees |
| Brazilian Portuguese, both powder coats | Pó de revestimento, … | Pintura a pó, … | said the powder itself |

**No native speaker has checked the new words.** These stay English, as I wasn't sure of a word: Nylon in Hebrew and Turkish; Titanium, Cast Iron, Polycarbonate and Oak in Lao; Oak in Malay; all finishes in Lao; six finishes in Malay; brushed and mill finish in Hindi and Indonesian; mill finish in Finnish and Bulgarian.

## English (US)

The language lists of Preferences and Drawing Settings now say "English (US)" beside "English (UK)". Languages are saved by their code, so nothing saved changes.

## Dual dimensioning

A dimension can now show its length in a second unit as well, for example `80 [3.15 in]`, or the second value on its own line under the first.

- **The drawing sets it, a dimension can change it.** `drawing.set` takes `alternate_unit` (`unit`, `decimals`, `place`: `brackets` or `below`), and so does the sheet settings panel. A dimension follows the drawing's choice unless its own options say otherwise: `"none"`, its own unit, or `"drawing"` to follow again.
- **Tolerances.** A dimension with a tolerance shows its limits in the second unit, rounded inward so they never allow more than the first unit does. For example, 79.9 to 80.1 mm shows as `[3.153/3.146 in]`.
- **Angles show none.** A second unit is only for lengths.
- **Saved only when set.** A drawing or a dimension with no second unit saves as it did before.
- **Older drawings print as they did.** A drawing's own numbers take the decimal mark of its drafting profile.
- **Hostile values are refused** with nothing changed: an unknown unit, an angle unit, a choice with no decimals or place, or a number.

Tests: `a_dimension_shows_the_drawings_second_unit_or_its_own`, `a_second_unit_writes_the_length_again_after_or_under_it`, `a_second_unit_rounds_a_tolerance_inward` and `a_second_unit_is_saved_only_when_set`. Each catches a planted fault in its own code.

## Tests

Test change: eleven tests of main went, each into a test that checks the same or what this PR changes on purpose.
- Same checks, the 180 x 61 mm block now asked for by its name: `the_built_in_blocks_iso_7200_cells_follow_the_drawing`, `the_built_in_block_draws_its_symbol_in_the_drawings_projection`, `the_default_geometry_validates_and_its_cells_tile_the_block`, `the_compact_block_is_the_old_built_in_block`, `the_default_block_has_the_iso_7200_cells_above_the_rest`. The new built-in block has these checks too.
- Same checks, moved with the code to `date_tests.rs`: `a_typed_date_is_read_in_the_regions_order` and `a_revisions_date_follows_the_region` are `a_region_writes_its_dates_in_its_own_order_and_reads_them_back`. `the_windows_date_is_picked_from_a_calendar` now runs in four date formats.
- Changed on purpose, with the old result kept for saved drawings: `mass_cell_preserves_default_density_marker_until_material_assigned` (no material and no mass where none is chosen), `a_box_narrower_than_the_ellipsis_draws_nothing_and_notes_it` and `a_word_too_wide_at_2_5_mm_is_clipped_not_shrunk_further` (a long text is whole, not cut).

Also, `a_bend_note_never_rounds_a_real_radius_to_zero` has three more cases, a German drawing's note in millimetres, inches and metres; main's own cases are as they were.

The screen test that looks for English left in a translated interface leaves out the words printed on paper: they follow the drawing's language, and a table's MATERIAL on paper is also German's own heading over a list on screen.

Also, main's tests that build a title block, a table or a view label name the new types (`CellAlign`, `PaperText`) and check the same as before; tests that count or place what the title block prints take the new block's cells or ask for the ISO 7200 one by name.

New tests:
- every word an assembly's sheet prints comes from its language, checked in the test pseudo-language in SVG, PDF, DXF and PNG, so a word left in English can't pass unseen;
- a zh-CN drawing's section label and title block (from @garatzio's report on #19884);
- hostile typed words (empty, very long, right-to-left, control characters and others) over every built-in word print as typed in every language, and only built-in words translate;
- old drawings, including one saved by 0.49.0, export as before;
- no screen label changes; every paper word is in every label language;
- the words with the catalogs as the app embeds them (in `tests/scenarios.rs`, which links the crate as the app does).

## Checked in the app

Through the app's control channel, with clicks and keys, on a release build of this branch from before the last merge of main:
- A new drawing has the 170 x 45 mm block; Title shows the description and Reference the file's name.
- Drawing Settings, "Dates as": each of the five forms prints in the block at once.
- Drawing Settings, "Language": German words print at once, typed text stays, and one undo gives English back.
- Sheet Settings, "Title block": the ISO 7200 block comes back with its 19 cells, and one undo gives the new one back. Add Sheet has the same choice.
- A cell double-clicked and typed over with words, Arabic with a number, an emoji, a 300-letter word and 2,000 letters: all of it is there, and one undo takes it back. Emptied, the cell has its own value again.
- With a body that has no material, material and mass are empty, and Check Drawing names the body.
- Sheet Settings, "Second unit": inches print in brackets after each length.
- The sheet, its two tables and its view labels in American and British English, German, Japanese, Chinese, Arabic and Hindi, on screen and in PDF and DXF.
- A drawing made here opens, is edited and saved in releases 0.69.2 and 0.70.0, and opens here again.

Maintainers and their agents are welcome to push to this branch: merge main, fix conflicts, CI or small review points. No need to ask first.


<!-- This is an auto-generated comment: release notes by coderabbit.ai -->

<!-- coderabbit-ai-generated:v1 -->

## Summary by CodeRabbit

* **New Features**
  * Drawings now support configurable date formats and alternate units for dimensions, including per-dimension choices.
  * Added an ISO 7200 title-block option; the default title block is now smaller. Drawing labels, tables, notes, and title-block text can appear in the drawing’s language.
  * Drawing tools accept decimal commas in supported numeric fields, and Japanese and Chinese title-block text wraps between characters.
* **Improvements**
  * Revision dates are checked against the selected format, and title-block checks flag text that does not fit.
  * Updated several translated material and finish labels.

<!-- end of auto-generated comment: release notes by coderabbit.ai -->
