On a large design, dragging a table, a note or a balloon on a drawing sheet lagged. I've made these drags about as quick as dragging a view.

Part of #30731, the lag when placing. Deleting a revision table (#23234) and editing its rows (#18984) are separate PRs.

What I changed:
- A table, note or balloon now drags the way a view does. The sheet shows it where it goes, and one move runs when you let go. Before, a move ran every frame and rebuilt the sheet every frame.
- A drag with a dimension's text in it still moves every frame. The engine can't yet lay out one dimension at a preview place.
- Esc during a drag puts the item back. If you rest during a drag, the item moves there.
- Every kind of table drags this way, because the drag never asks what kind of table it is. A test drags one table of each kind. A new kind can't be added without adding it to that test.
- What you drag is drawn once, as one picture, on the drag's first frame. After that, each frame moves that one picture instead of every line of the object. On a long parts list that was hundreds of thousands of points a frame.
- The picture holds the same pixels the lines would paint. I draw it from the same triangles the GPU would get, by the GPU's rules. A test checks it pixel for pixel. If the graphics card can't take a picture that big, the drag draws the lines as before.
- The picture is drawn again only when you zoom, drag something else, or drag past its edge. Tests check each case, and they check that the still sheet stays as it was.
- The sheet now sends only the marks on screen. A long parts list half off the canvas isn't sent whole every frame any more. Pans, hovers and drags all gain.
- A filled shape's triangles now share their corners. A glyph's fill has about one point per corner instead of three per triangle.
- A drawing edit now proves that only the drawings changed, without copying the whole design. On SELENE (5,484 features) that check took 6.7 ms of every move and 5.4 ms of every undo.

For maintainers: `Document` no longer derives `PartialEq`. `Document::same_apart_from` names every field, so a new field must be added there too, and the build says so. Merging main showed it working: main's new `first_box_picks` and `file_materials` fields had to be added there before the tree built.

Timings, SELENE, 120 drag steps through the same script, main against this PR:

<TIMINGS>

Pictures, a revision table being dragged at 1280 x 720, main against this PR, at the fit zoom and at 100 %, and in a small window:

<PICTURES>

What it doesn't do yet:
- On SELENE at the fit zoom, a drag frame is still about 24 ms. About 20 ms of it is the highlight of the selected table, which is repainted every frame. That is the next step, in its own commit.
- The frame that picks the table up still takes about 110 ms on SELENE. About 27 ms of that draws the picture, and the rest is outside the picture.
- A move on SELENE takes about 8.5 ms when you let go, and 7.2 ms of it is the floor for a design held in plain lists. A command makes a new copy of the whole design while its undo step keeps the old one. Going lower needs the design's lists shared between copies, which is its own piece of work.

Validation:

<VALIDATION>

Changes a default: no

Test change: none. No line of a test on main is changed or deleted; this PR only adds tests.
