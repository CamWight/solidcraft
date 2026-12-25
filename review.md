# #27222: review before it goes ready. Brought up to 690b0a8dab on 25 Dec 2026, 18:14Z
Work head **690b0a8dabf9201189e5198f879be4b9933981a8** (fork wip/27222-coloured-words). Published head 8ae31ca9d4, not touched. Order: #32488, #32741, then this. No push to the PR before the dispatcher's OK.
Texts and rows: ready/body-row-kept.md, ready/body-row-gone.md (both from ready/template.md), ready/app-rows.md. Older notes: plan.md, cold-review.md, ready-list.md.

## State
| Check | At which commit | Result |
|---|---|---|
| Text, documents, export files (sketch, doc, io) | dbcd71ef5b, 23 Dec | 966, 549 and 1,476 passed. They count for 690b0a8dab but for one test: since then only rich_text_tests.rs changed in these three (36e6d6baa0), and that test is NOT RUN |
| Drawing tests of the engine | 8ee6c535a7, 25 Dec 02:30Z | 1,823 passed, 0 failed. 68e7753e3c and 690b0a8dab change only a comment in the engine |
| Window tests | none whole here | NOT RUN. On 23 Dec one of three picked tests failed (text typed after a field was lost); c0c0e5771d is the fix; its rerun never ended (arch/27222ui2.txt), so it is NOT PROVEN |
| Compile of 68e7753e3c and 690b0a8dab | | NOT RUN: written, never compiled |
| Clippy | dbcd71ef5b | clean; later commits NOT RUN |
| Quick repository checks | 690b0a8dab | pass; i18n is red only for two separator messages of main |
| Planted faults | dbcd71ef5b, 23 Dec | five caught, one missed (font of other lines); its test was changed after that (36e6d6baa0), not proven again. No more faults: over four already |
| Our tests lost | 690b0a8dab | one, on purpose: the_wrap_field_follows_a_width_dragged_on_the_sheet, only if the row goes |
| Main's tests changed or gone | 690b0a8dab | all in the PR text, both versions (changed-keep.txt, changed-gone.txt) |
| Default line | | both versions read right by the repo's own pr-checks.js |
| App rows, languages, times, releases, pictures | | NOT RUN, all in ready/app-rows.md |
| Personal address in commits | | LAST, just before the ready push |

## The two newest commits, read again
| Commit | What | Looked at |
|---|---|---|
| 68e7753e3c | A selected note shows its frame all the time; a note just placed is selected | Tests: a_selected_notes_frame_is_round_its_text_all_the_time (plain, wrapped, leader, turned view, right to left, tiny; none and two selected; during a drag) and two lines in note_tool_places_text_on_the_active_sheet |
| 690b0a8dab | The Wrap width row goes from the Note card, with its words in every language | an_open_note_editors_ok_keeps_a_width_dragged_on_the_sheet. The command keeps `wrap_mm`; OK no longer sends a width. Dropped if Cam keeps the row |

## Found while writing this (25 Dec), not fixed
1. **Ctrl+B, Ctrl+I and Ctrl+U do nothing on the Note card.** #27221 asks for them. The card takes only undo and redo keys: note_format.rs:422-432; no key for B or U is read anywhere in crates/ui-egui/src.
2. **If the Wrap width row goes, a maintainer has to agree.** Nothing brings the old row back, so the line has to say "approved by the owner", and pr-checks.js then fails until the PR has the label `owner-approved` (scripts/pr-checks/pr-checks.js:76-83, 371-377). With the row kept the line is "no" and nothing is needed.
3. **The window doesn't say that a DXF rounded a color.** Only the command's report counts them (cmd/drawing_export.rs:327); nothing in crates/ui-egui reads `colours_rounded`.
4. **Help:** the written help of `drawing.note.add` names only text and fields for `content`, not styles (cmd/drawing_note.rs:60-62). No help page about notes in docs/book.
5. Three sentences of the older draft (body-ready.md) were wrong and are right in the new texts: colored words are black in a PDF unless "By line kind" is chosen; a double-click on a dimension edits its text in place, the window comes from the menu; a release before this one opens a drawing with styled notes and sets them aside, it only refuses one with the new names in a dimension's text.
6. The live text still asks for a design review of the shared text code and for @Nathan-Dane's choice of a layout (#27221 says the look is theirs to approve). The new texts leave that out. To decide before the push.

## Left before ready, in order
1. Cam: Wrap width row; the card's new look (nothing is built for it).
2. #32488 and #32741 land. Merge main; compile first (at-the-merge.md, ready-list.md: the diameter sign, weld symbols).
3. Tests on that head: sketch, doc, io, engine drawing, window; clippy. The head's sha goes here.
4. Release app; ready/app-rows.md; pictures to Cam.
5. Fill in the [AFTER THE RUN] places; dispatcher's OK; address swap; push; ready.
