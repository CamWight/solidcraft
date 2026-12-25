# #27222: review before it goes ready. Brought up to 48e60883db on 25 Dec 2026; first written 18:14Z
Work head **48e60883db0d18f9e8f89f78a0cc06f3a36c5dc1** (fork wip/27222-coloured-words): 68e7753e3c and the style keys. The Wrap width row stays in it. 690b0a8dab, which takes the row away, is kept on wip/27222-no-wrap-row and is in no run; it goes on top only on Cam's yes, with ready/body-row-gone.md. Published head 8ae31ca9d4, not touched. Order: #32488, #32741, then this. No push to the PR before the dispatcher's OK.
Texts and rows: ready/body-row-kept.md (the one to use now), ready/body-row-gone.md (both from ready/template.md), ready/app-rows.md. Older notes: plan.md, cold-review.md, ready-list.md.

## State
| Check | At which commit | Result |
|---|---|---|
| Text, documents, export files (sketch, doc, io) | dbcd71ef5b, 23 Dec | 966, 549 and 1,476 passed. They count for 690b0a8dab but for one test: since then only rich_text_tests.rs changed in these three (36e6d6baa0), and that test is NOT RUN |
| Drawing tests of the engine | 8ee6c535a7, 25 Dec 02:30Z | 1,823 passed, 0 failed. Since then the engine has one changed comment and two changed help texts |
| Window tests | none whole here | NOT RUN. On 23 Dec one of three picked tests failed (text typed after a field was lost); c0c0e5771d is the fix; its rerun never ended (arch/27222ui2.txt), so it is NOT PROVEN |
| Compile of 68e7753e3c, 48e60883db and 690b0a8dab | | NOT RUN: written, never compiled |
| Clippy | dbcd71ef5b | clean; later commits NOT RUN |
| Quick repository checks | 48e60883db | format, ui-text-ids, lists, ui-containers, ui-modules and app-geometry pass; i18n is red only for two separator messages of main |
| Planted faults | dbcd71ef5b, 23 Dec | five caught, one missed (font of other lines); its test was changed after that (36e6d6baa0), not proven again. No more faults: over four already |
| Our tests lost | 690b0a8dab | one, on purpose: the_wrap_field_follows_a_width_dragged_on_the_sheet, only if the row goes |
| Main's tests changed or gone | 690b0a8dab | all in the PR text, both versions (changed-keep.txt, changed-gone.txt) |
| Default line | | both versions read right by the repo's own pr-checks.js |
| App rows, languages, times, releases, pictures | | NOT RUN, all in ready/app-rows.md |
| Personal address in commits | | LAST, just before the ready push |

## The newest commits, read again
| Commit | What | Looked at |
|---|---|---|
| 68e7753e3c | A selected note shows its frame all the time; a note just placed is selected | Tests: a_selected_notes_frame_is_round_its_text_all_the_time (plain, wrapped, leader, turned view, right to left, tiny; none and two selected; during a drag) and two lines in note_tool_places_text_on_the_active_sheet |
| 48e60883db | Ctrl+B, Ctrl+I and Ctrl+U; their tips; the help of the note commands | ctrl_b_i_and_u_style_a_notes_words_while_its_text_has_the_keyboard. The keys are read only while the text box has the keyboard (note_format.rs, text_box and style_keys), before the box itself sees them: a plain box takes the text before the caret away on Ctrl+U. While any box has the keyboard the app's own shortcuts don't act (toolbar.rs, shortcuts), so Ctrl+B and Ctrl+I elsewhere stay the app's (Print Face, Isolate) |
| 690b0a8dab | The Wrap width row goes from the Note card, with its words in every language | an_open_note_editors_ok_keeps_a_width_dragged_on_the_sheet. The command keeps `wrap_mm`; OK no longer sends a width. Dropped if Cam keeps the row |

## Found while writing this (25 Dec)
1. DONE in 48e60883db: Ctrl+B, Ctrl+I and Ctrl+U did nothing on the Note card, though #27221 asks for them.
2. **If the Wrap width row goes, a maintainer has to agree.** Nothing brings the old row back, so the line has to say "approved by the owner", and pr-checks.js then fails until the PR has the label `owner-approved` (scripts/pr-checks/pr-checks.js:76-83, 371-377). With the row kept the line is "no" and nothing is needed.
3. **The window doesn't say that a DXF rounded a color.** Only the command's report counts them (cmd/drawing_export.rs:327); nothing in crates/ui-egui reads `colours_rounded`.
4. DONE in 48e60883db: the written help of the note commands named only text and fields (their schema had the styles already). Still open: no help page about notes in docs/book.
5. Three sentences of the older draft (body-ready.md) were wrong and are right in the new texts: colored words are black in a PDF unless "By line kind" is chosen; a double-click on a dimension edits its text in place, the window comes from the menu; a release before this one opens a drawing with styled notes and sets them aside, it only refuses one with the new names in a dimension's text.
6. The design review stays in both texts, shorter (dispatcher, 25 Dec).

## Suggestions, not for this PR unless asked
- Say in the export window that a DXF rounded a color (point 3). Only the command's report says it now.

## Left before ready, in order
1. Cam: Wrap width row; the card's new look (nothing is built for it).
2. #32488 and #32741 land. Merge main; compile first (at-the-merge.md, ready-list.md: the diameter sign, weld symbols).
3. First prove that the new test can fail: run ctrl_b_i_and_u_style_a_notes_words_while_its_text_has_the_keyboard with note_format.rs from 68e7753e3c (it must fail), then with 48e60883db's (it must pass). Not done before the code was written: the queue was busy.
4. Tests on that head: sketch, doc, io, engine drawing, window; clippy. The head's sha goes here.
5. Release app; ready/app-rows.md; pictures to Cam.
6. Fill in the [AFTER THE RUN] places; dispatcher's OK; address swap; push; ready.
