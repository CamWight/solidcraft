# #32741: the app rows and pictures for the build that goes ready

Written 23 Dec 15:5xZ, before the build exists. Every row is NOT RUN until it has a result here.

- **Build:** release, at the head that goes ready (52bcb03afb if #32488's review passes as it is). It starts when that review passes and the engine tests are green.
- **How:** control channel, 1280x720, isolated settings, recovery, crash and control folders. Row scripts: fork branch `wip/row-scripts-32741-33834` (`rows-32741.py`, `realuse-32741.py`, `oldfile-32741.py`).
- **Design:** the mounting plate made by the scripts. Never a private design.
- **After every row:** Undo until the drawing is as set up. Report PASS or FAIL with a picture named after the row. A row that can't run is NOT RUN with the reason.
- **Before the first picture:** English (US), light theme, no crash window, no personal names or paths on screen.

## Rows

### Cutting line
| Row | Do | Expect |
| --- | --- | --- |
| C1 | Drag A's line, then its end, then an arrow | One undo step each. After each undo the line can be picked again |
| C2 | Drag one end onto the other | Refused while held, with the reason. Nothing changes |
| C3 | Flip A by its arrow, then flip it back. On it: three dimensions, a note, a balloon, a tolerance frame on a face, and a position frame on a hole's axis picked by the hole's wall | The numbers stay. Everything goes with the picture, **the axis frame's leader end too (new)**. The second flip puts it all back |
| C4 | Turn that section by 30 degrees and repeat C3 | The same |
| C5 | Slide A's line past a boss | What is placed on it goes with the picture. One undo step |
| C6 | Make Horizontal, Make Vertical, Through View Center | One undo step each |
| C7 | Untick Show cutting line, save, reopen, export | The line, arrows and letters are gone in all of them, and Undo brings them back |
| C8 | Open the older drawing with a hidden letter and export it | SVG and DXF the same as the older build's; the PDF differs only in its ID |
| C9 | A section cut at a slant from another section: flip the parent | Its picture turns by twice the slant. Record it with a picture: the text must say so |

### Center marks and lines (from #32488, joined)
| Row | Do | Expect |
| --- | --- | --- |
| M1 | Isometric view of a plate with 12 mm rounded corners. A center mark on a corner arc, the view turned by 45 degrees, Align to Edge on a vertical edge | The long arm reaches 14 mm from the center (12 to the rim and 2 past it), at 1:1. The same at -45, 135 and -135 |
| M2 | Two center marks on arcs seen at an angle; a dimension between them | It reads the distance between the centers. Its lines start past the marks' arms |
| M3 | Center Line tool: two arcs seen at an angle, then the same two again | One line; the second time it says the view has it already |
| M4 | Dimension tool: a center, then a covered edge with Prefer hidden lines on; then the same with it off | On: the hidden edge lights up and is taken. Off: the front one |
| M5 | The view card's automatic center marks off, then on | They go and come back, one undo step each |
| M6 | Start a section line on a center mark with one longer arm | It starts at the hole's middle |

### Tables and the sheet
| Row | Do | Expect |
| --- | --- | --- |
| T1 | Parts list dropped 2 mm above the title block | Flush on it |
| T2 | Revision table dragged 2 mm from the parts list's edge | Flush on that edge (other tables, no app row before) |
| T3 | Revision Table placed, dragged off its corner, undone | Snaps to the border; one Undo puts it back |
| T4 | Zoom, pan and Fit Sheet, then drag a line's end | The end stays under the pointer |
| T5 | - | Settled from the code on 23 Dec: no sheet drag shows an Undo message, so no app row |

### Languages, Hindi first
| Row | Do | Expect |
| --- | --- | --- |
| H1 | Hindi, 100% and 150%: Edit View on a section, the section's menu, the dimension options, the Dimension tool's angle, the Center Line tool, the symbol's options | New words in Hindi. Nothing cut off, overlapping or in the wrong order |
| H2 | Hindi: C2's reason, at 100% and 150% | In Hindi, inside the free part of the sheet |
| H3 | Japanese, Chinese, Arabic, Hindi, English (UK): a 12.5 mm hole's diameter shown as Horizontal, on the sheet and in PDF, SVG and DXF | The number is the same as for Shown as Leader, and the PDF's text reads back |

### Speed
| Row | Do | Expect |
| --- | --- | --- |
| P1 | 120 pointer moves with no button, then an end dragged 120 steps | ms a frame, middle and worst. Before: 8.2 to 9.0 dragging, 8.5 without |

## Pictures

All at 1280x720 except number 6. The first two show the same view, zoom and window, so the change is the only difference. Attach them to the PR; no picture goes into the branch.

| No. | Name | Shows | Now |
| --- | --- | --- | --- |
| 1 | line-before | Section A-A as placed, level across the plate, A selected, Edit View open, detail B in sight | From an older build; take again |
| 2 | line-after | The same after its right end is dragged up. The section and detail B have followed | From an older build; take again |
| 3 | section-menu | The section's right-click menu with Make Horizontal, Make Vertical, Through View Center and Flip | From an older build; take again |
| 4 | parts-list-on-title-block | The parts list flush on the title block | From an older build; take again |
| 5 | dimension-direction | The Dimension tool's options with the direction list | From an older build; take again |
| 6 | small-window | The same sheet at 900x600, with a diameter shown as linear, a parts list and a revision table | From an older build; take again |

If the last build's pictures can't be taken, the older ones can go in only where nothing on them has changed. Compare each first.

## Still NOT CHECKED by hand, and it stays so in the text
Esc, Ctrl+Z, Shift, the middle button, leaving the window and switching programs during a drag. Closest tests: `each_grip_set_cancels_on_undo_selection_and_navigation`, `esc_or_undo_during_a_cutting_line_drag_changes_nothing`, `a_cutting_line_drag_meets_the_wheel_the_middle_button_a_lost_focus_and_the_windows_edge`.
