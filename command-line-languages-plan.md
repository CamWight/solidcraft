# Plan: the command line prints a drawing's words in the drawing's language (follow-up to #22084)

State: PLAN ONLY, 25 Dec 2026. No issue exists (titles and texts searched). Nothing claimed, no code.

## Today, with #22084
- An export by `solidcraft-cli`, or by its MCP server without the app, prints SolidCraft's own words in English in every language. Seen in ar and ja PDFs from edd83c1691.
- Installed SolidCraft has it too: its `solidcraft-cli` starts the app's program with `--cli`, which returns (apps/solidcraft/src/lib.rs:2000) before the languages are installed (line 2029).
- Scripts that drive the open app are right: the app does the printing.

## What to build
A small catalog with only the words a drawing prints, inside the engine, that `paper_words::translated` reads when the host has installed no catalog for the language.
- Words: `drawing.paper.*`, `ui.finish.common.*`, `ui.untitled` (72 ids), and to add: `browser.sketch_name`, `browser.body_name`, `browser.component_name`. When #36966 lands: `drawing.lost`.
- All 40 catalogs, among them en-GB. Serbian in Latin script is made from the Cyrillic one, as the app's build does.

## Size
- The words alone: 140 KB as JSON, 48 KB packed (measured on edd83c1691's catalogs, without the three browser ids).
- Every message in every language: 6.6 MB of tables, as the app has them. Not needed, and it would break the next rule.

## Why not install the app's catalogs in the command line
- The catalogs are in solidcraft-ui-egui, which the command line doesn't depend on.
- With catalogs installed, its other texts (refusals, notes) could follow the computer's language, and scripts read those. They must stay English.

## Files
- crates/engine/build.rs: gather those ids from assets/locales and its pending files, in reading order, packed. The merge rules are in crates/ui-egui/build.rs; share them, don't copy them. TO CHECK: whether the engine's build may read assets/locales (package-includes, layers).
- crates/engine/src/paper_words.rs: the fallback, and its comment on line 12.
- docs: the command line page and the MCP page, if they say anything about languages (TO CHECK).

## Tests
- Every id `paper_words` can print is in the small catalog, in each language whose full catalog has it, with the same text: compared with the app's catalogs, so none can be forgotten.
- An export by the command line in ar, ja and de prints that language's labels and headings (PDF text and SVG), reads right to left in ar, and equals what the app exports.
- A language no catalog has, a region (`fr-CA`), and a word a language lacks: as in the app.
- The command line's replies and refusals stay English whatever the computer's language is.
- A drawing saved before #22084 exports as before, byte for byte.
- The built program: its size before and after; time of one export before and after.

## Not in it
- Translated replies or help of the command line itself.
- An app check by window: nothing in the window changes. The app's own print stays covered by #22084's tests.

## Open
- An issue first or the PR alone: Cam's or the dispatcher's word. The PR needs #22084 landed.
