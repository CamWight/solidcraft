# #36458 joined with #37713: review for the push (code: wip/36458-code at b715da5724; the draft's head is dd83cb8a02)

## What the push does
- Two commits on top of the one merge with main (fdf2c797e0). 3 files: `drawing_sheet_page.rs` (+154), its tests (+118), `gpu/mesh_picture.rs`.
- No new words, no saved data, no preference, no default.

## The rule
- A zoom stretches the last picture; 0.08 s after the last step the sheet is drawn sharp.
- Zoomed out past the sharp picture: the whole sheet's picture, if kept (16 MB at most); else drawn again in that frame.
- An edit, colour, interface scale or resize draws at once.

## Checked at 5660a9abe1 (the same files as b715da5724)
- check: compiles. Window tests drawing_sheet_page, mesh_picture, drawing_workspace: 432 passed, 0 failed, 2 ignored. Clippy: clean.
- Faults: z1 (picture two points beside the lines), z2 (a picture that doesn't reach is shown), z3 (an edit keeps the old picture): 3 of 3 caught, tree clean after.
- Test change: `a_zoom_a_colour_a_scale_or_a_resize_draws_the_picture_again`: a new picture once the zoom rests, not at each step.

## Timed (release apps, quiet PC)
- Rover: 107/117 ms a step on main, 15.0/16.1 with the fix (two runs).
- Big drawing (A0, 6 views, 360 dimensions), one run: main 64, before #32725 55, fix 4.2. Sharp 0.13 to 0.15 s after the last step.
- The fix's app is from before the merge with main (built 16:43Z, merge 17:44Z). The merged version is tested, not timed. The text says so.
- The slow touchpad and "a hand's pace" figures of the big drawing are left out: the script caught only 3 to 5 frames in some versions.

## Left open, and in the text
- Sheets with a shaded view stay as slow as before (they never had this picture). #36447 isn't solved, so "Part of".
- No graphics card and the web app: read from the code, not timed.

## Still to do before the push
- Done: every commit has the private GitHub address, 0 without it; only the commit ids changed, not the files.
- Head check: the draft must still be at dd83cb8a02.
- Before ready: lost_tests.py. Step 6c: no words changed, so nothing to look at in the 7 languages.
- Claim: the bot reads a PR only when it is opened, so #37713 has no claim (no assignee, no label). A `/claim` comment on it is needed. No other open PR names it.
