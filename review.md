# #27222: review before it goes ready. Brought up to 63901544ac on 25 Dec 2026, 18:37Z
Work head **63901544acad740e278d76f03c5f2eadb0b3b48f** (fork wip/27222-coloured-words). Published head 8ae31ca9d4, not touched. Order: #32488, #32741, then this. No push to the PR before the dispatcher's OK.
**Cam, 25 Dec 18:30Z:** "Note looks ok by why is it a box within a window, can we change that? Also the wrap text dots I would've expected in the corners. Drop the wrap width row". So: the row is gone (3f0a834339, the same change as 690b0a8dab), the dots are on the corners (63901544ac). The card with no box inside it waits for Cam's yes to a new picture: no code.
Texts and rows: ready/body-row-gone.md (from ready/template.md), ready/app-rows.md. The text for a kept row is in old/. Older notes: plan.md, cold-review.md, ready-list.md.

## State
| Check | At which commit | Result |
|---|---|---|
| Text, documents, export files (sketch, doc, io) | dbcd71ef5b, 23 Dec | 966, 549 and 1,476 passed. They count for 63901544ac but for one test: since then only rich_text_tests.rs changed in these three (36e6d6baa0), and that test is NOT RUN |
| Drawing tests of the engine | 8ee6c535a7, 25 Dec 02:30Z | 1,823 passed, 0 failed. Since then the engine has one changed comment and two changed help texts |
| Window tests | none whole here | NOT RUN. On 23 Dec one of three picked tests failed (text typed after a field was lost); c0c0e5771d is the fix; its rerun never ended (arch/27222ui2.txt), so it is NOT PROVEN |
| Compile of 68e7753e3c, 48e60883db, 3f0a834339 and 63901544ac | | NOT RUN: written, never compiled |
| Clippy | dbcd71ef5b | clean; later commits NOT RUN |
| Quick repository checks | 63901544ac | format, ui-text-ids, lists, ui-containers, ui-modules and app-geometry pass; i18n is red only for two separator messages of main |
| Planted faults | dbcd71ef5b, 23 Dec | five caught, one missed (font of other lines); its test was changed after that (36e6d6baa0), not proven again. No more faults: over four already |
| Our tests lost | 63901544ac | one, on purpose: the_wrap_field_follows_a_width_dragged_on_the_sheet went with the row. Four of ours have new names (side is corner) |
| Main's tests changed or gone | 63901544ac | all in the PR text (changed-gone.txt; the two commits since change none of main's but the ones named) |
| Default line | | "yes", and it asks for a maintainer's approval. The repo's own pr-checks.js keeps it red until the PR has the label `owner-approved`, then takes it: tried both ways |
| App rows, languages, times, releases, pictures | | NOT RUN, all in ready/app-rows.md |
| Personal address in commits | | LAST, just before the ready push |

## The newest commits, read again
| Commit | What | Looked at |
|---|---|---|
| 68e7753e3c | A selected note shows its frame all the time; a note just placed is selected | Tests: a_selected_notes_frame_is_round_its_text_all_the_time (plain, wrapped, leader, turned view, right to left, tiny; none and two selected; during a drag) and two lines in note_tool_places_text_on_the_active_sheet |
| 48e60883db | Ctrl+B, Ctrl+I and Ctrl+U; their tips; the help of the note commands | ctrl_b_i_and_u_style_a_notes_words_while_its_text_has_the_keyboard. The keys are read only while the text box has the keyboard (note_format.rs, text_box and style_keys), before the box itself sees them: a plain box takes the text before the caret away on Ctrl+U. While any box has the keyboard the app's own shortcuts don't act (toolbar.rs, shortcuts), so Ctrl+B and Ctrl+I elsewhere stay the app's (Print Face, Isolate) |
| 3f0a834339 | The Wrap width row goes from the Note card, with its words in every language | an_open_note_editors_ok_keeps_a_width_dragged_on_the_sheet. The command keeps `wrap_mm`; OK no longer sends a width |
| 63901544ac | The dots stand on the four corners of the frame, none on the sides; the lower two only on a frame up to 9.5 points high on screen (a dot with its line) | a_selected_note_shows_a_dot_on_each_corner (places, pointer), a_low_note_shows_only_its_lower_dots, a_dragged_note_corner_reflows_its_text_and_saves_one_step (four corners, three alignments), a_double_click_on_a_note_corner_fits_it_to_its_text, each_grip_set_cancels_on_undo_selection_and_navigation, and the frame's test, which now checks the dots on a turned view, with leaders, right to left and in a drag. In grips.rs two numbers got names; what the other grips draw is the same |

## Found while writing this (25 Dec)
1. DONE in 48e60883db: Ctrl+B, Ctrl+I and Ctrl+U did nothing on the Note card, though #27221 asks for them.
2. **The Wrap width row goes, so a maintainer has to agree.** Nothing brings the old row back. The line asks for the approval, and the check fails until the PR has the label `owner-approved` (scripts/pr-checks/pr-checks.js:76-83, 371-377).
3. **The window doesn't say that a DXF rounded a color.** Only the command's report counts them (cmd/drawing_export.rs:327); nothing in crates/ui-egui reads `colours_rounded`.
4. DONE in 48e60883db: the written help of the note commands named only text and fields (their schema had the styles already). Still open: no help page about notes in docs/book.
5. Three sentences of the older draft (body-ready.md) were wrong and are right in the new texts: colored words are black in a PDF unless "By line kind" is chosen; a double-click on a dimension edits its text in place, the window comes from the menu; a release before this one opens a drawing with styled notes and sets them aside, it only refuses one with the new names in a dimension's text.
6. The design review stays in the text, shorter (dispatcher, 25 Dec).

## Suggestions, not for this PR unless asked
- Say in the export window that a DXF rounded a color (point 3). Only the command's report says it now.

## Left before ready, in order
1. Cam: the card without a box inside it (nothing is built for it).
2. #32488 and #32741 land. Merge main; compile first (at-the-merge.md, ready-list.md: the diameter sign, weld symbols).
3. First prove that the new test can fail: run ctrl_b_i_and_u_style_a_notes_words_while_its_text_has_the_keyboard with note_format.rs from 68e7753e3c (it must fail), then with 48e60883db's (it must pass). The same for the corner tests with note_box.rs from 3f0a834339, which has the dots on the sides (they must fail). Not done before the code was written: the queue was busy.
4. Tests on that head: sketch, doc, io, engine drawing, window; clippy. The head's sha goes here.
5. Release app; ready/app-rows.md; pictures to Cam.
6. Fill in the [AFTER THE RUN] places; dispatcher's OK; address swap; push; ready.
