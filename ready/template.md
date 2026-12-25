Words in a drawing note can now be bold, underlined, colored, raised or in a list, and a note is made wider or narrower by dragging a corner of it on the sheet. A dimension gets a window for its text, symbols, position and decimals.

Part of #27221
Part of #32090

Changes a default: [[no||yes — the Note card's Wrap width row goes, as a note's width is now set by dragging its corners on the sheet. I'm asking a maintainer to approve this: no setting brings the row back, so this check stays red until the PR has the `owner-approved` label]]

Test change: a note's content is now rich text (`RichContent`), so main's tests that build a note or read its text go through it and check the same text as before: `broken_views_allow_sheet_notes_but_refuse_unmapped_view_anchors`, `a_callout_on_a_view_of_the_model_reads_the_record`, `a_lost_property_a_formats_note_reads_comes_back`, `mutated_note_files_read_or_are_refused`, `an_svg_sheet_format_becomes_a_template`, `note_tool_places_text_on_the_active_sheet` (it also checks that the note just placed is selected, in its frame), `double_click_edits_a_dimensions_or_a_notes_text_in_place`[[, `drawing_canvas_places_and_moves_views_and_notes_outside_the_sheet` and `an_open_note_editor_preserves_external_wrap_width_changes_and_saves_an_explicit_clear`, whose note with fields is now edited, each field whole, where it was read-only|| and `drawing_canvas_places_and_moves_views_and_notes_outside_the_sheet`]]. Text on paper has a color and lines under or through it, so tests that build or match drawn items name them: `a_dimensions_layout_with_a_move_not_captured_is_where_the_sheet_draws_it`, `a_moved_group_of_good_pieces_is_every_point_moved`, `a_sheet_of_dense_text_within_the_scene_budget_is_written`, `each_kind_of_line_is_on_its_own_layer`, `hidden_pieces_are_dashed_strokes_under_the_visible_ones`, `provisional_characteristics_do_not_cross_the_frame_ink`, `text_glyph_outline_with_zero_length_and_sliver_exports_on_text_layer`, `text_is_its_outlines_filled_black_nonzero`, `text_moves_with_its_group`, `text_on_the_grid_is_its_placed_outlines`, `visible_pieces_are_strokes_and_closed_ones_join`. From bold: main's `bold_takes_a_bold_face_and_italic_leans_without_one` expected an error for bold in a font with no bold face. That text is now drawn in the font's own letters, thicker: `bold_without_a_bold_face_draws_the_fonts_own_letters_thicker`; the test's checks of italic and of text on a path are in `italic_leans_without_an_italic_face`; `measuring_refuses_what_setting_would` no longer expects that refusal, and `a_font_fallen_back_to_takes_its_nearest_style` checks that only the font without a bold face is thickened. [[`a_wrap_width_is_a_number_with_or_without_its_unit_and_only_an_empty_field_clears_it` also takes a decimal comma.||From the Wrap width row, which goes: `an_open_note_editor_preserves_external_wrap_width_changes_and_saves_an_explicit_clear` is now `an_open_note_editors_ok_keeps_a_width_dragged_on_the_sheet`, the same check with the width set by a drag, and a width is taken away in `a_double_click_on_a_note_corner_fits_it_to_its_text`; `a_wrap_width_is_a_number_with_or_without_its_unit_and_only_an_empty_field_clears_it` went with the box it read.]] From the Edit Dimension window: a dimension record has new `text_gap_mm`, `text_along` and `text_line`, so main's tests that build one name them, `schemas_and_the_key_check_agree` lists the keys, and `right_click_opens_the_shared_menu_on_what_is_under_the_pointer` expects Edit Dimension… between Edit Text and Delete.

**Design review, please.** The look of the Note card's format tools is @Nathan-Dane's to approve (#27221); pictures are below. Title block cells (#19012) will use the same formatted text, so please review its two types and what they save too: `Rich<T>` in `crates/sketch/src/rich_text.rs` and `RichContent` in `crates/doc/src/drawing/rich_content.rs`.

## Notes

- **Format tools on the Note card**: bold, italic, underline, strikethrough, super- and subscript, text height, color, symbols, fields, lists (bullets, numbers, letters), indents, line spacing and alignment. A style goes on the selected words, or on what is typed next. Ctrl+B, Ctrl+I and Ctrl+U work while the text has the keyboard. A click on a note opens its card, as before.
- **Fields stay live** between styled words. Each is edited as one piece. A note with fields could not be edited on the card before.
- **Undo inside the card** (Ctrl+Z) takes back a style as well as a word, before it reaches the drawing.
- **The width is set on the sheet.** A selected note shows a thin frame with a dot on each corner. Drag any of them left or right and the lines wrap under the pointer; the opposite side stays where it is and a leader meets the new box. The drag stops at the widest word, in steps of 0.1 mm. Double-click a dot and each line is as long as its text again. Each is one undo step. A note just placed is selected, so its dots show at once. A note that is very low on screen shows only the lower two, and a very narrow one none until you zoom in.
[[- **The Wrap width row stays** on the Note card, for an exact width. It and the dots set the same width, and each follows the other. It takes a decimal comma now.||- **The Wrap width row is gone** from the Note card. The dots set the same width where you can see the result, with the card open or not, so a second control isn't needed. An exact width can no longer be typed in the window. `drawing.note.edit` still takes `wrap_mm`, and notes that have a width keep it.]]
- **Colored words** keep their color on the sheet. In PDF, SVG and full color PNG they are black unless "By line kind" is chosen in the export window, as "All black" is the first choice there. DXF always has them, in the nearest of its own colors, and the command's report counts the words whose color was rounded.
- **Bold in a font without a bold face** is drawn in that font's own letters, thicker. Before, it was refused.
- **Japanese and Chinese text wraps** inside its box, between characters. Styled Arabic and Hebrew words stay joined and in order on their line.
- A note with a leader takes the same formatting and the same dots.

## Dimensions

- **One Edit Dimension window**, from a dimension's right-click menu: words before and after the value, notes above and below it, symbols, GD&T symbols, `{qty}` (how many holes are alike), text height, gap to the line and decimals. Sheet fields such as `{sheet.number}` can be typed in the text.
- **Text position** (Centered, Near left end, Near right end, Beyond left end, Beyond right end) and **Text line** (As the standard, Above the line, In the line), for the dimensions that can have them.
- A double-click still edits a dimension's text where it is. It opens the window when there is no single line to edit: a text of several lines, or a chain's or a set's member.
- A preview runs the edit on a copy, so what can't be done is refused in the window, with the reason.

## Old and new files

- A note with no style saves the same content as before and prints the same. An old note's line breaks change only when its text, height or width is edited.
- A release before this one opens a drawing with styled notes, with a warning. It doesn't show those notes, and it keeps them when it saves. The same goes for a dimension with its own gap or text position.
- A release before this one refuses a drawing with a dimension text that holds a GD&T symbol, `{qty}` or a sheet field, and asks for an update.
- [AFTER THE RUN: checked with releases 0.69.2 and 0.70.0.]

## Not in this PR

- In #36967: placing a note with a leader by mouse, dragging a leader's arrow end or its bend, formatted text in tables, black lines with colored words in an export, pasting with formatting, named text styles, find and replace.
- In #36966: the tolerance methods from #32090.

## Checked in the app

[AFTER THE RUN: head, what passed, the seven languages, the times beside main's, and what was not checked.]

[AFTER THE RUN: pictures at 1280 x 720, before and after.]

Maintainers and their agents are welcome to push to this branch: merge main, fix conflicts, CI or small review points. No need to ask first.
