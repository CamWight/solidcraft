Zooming a drawing sheet is fast again: a step of the wheel takes about 15 ms where it took about 100. While the wheel turns, the sheet's last picture is stretched; it is drawn sharp when the wheel stops.

Fixes #37713.
Part of #36447.

## What changes

Since #32725 the still sheet is one picture on the graphics card. Every step of a zoom has another scale, so every step drew the whole sheet again.

- **While it zooms, the last picture is stretched** to the new scale. Nothing is drawn again.
- **0.08 s after the last step it is drawn sharp.** With the drawing itself, that is 0.13 to 0.23 s after the last step on the test drawing.
- **Zooming out** shows more of the sheet than the sharp picture holds. The picture of the whole sheet is kept for that, when there is one. It was drawn to be shown anyway, so it costs nothing to make, and it takes 16 MB at most.
- An edit, another colour or a resize draws the sheet at once, as before.

**The lines and letters are a little soft while the wheel turns.** At rest the sheet looks as it does on `main`.

![The same title block on main and with this PR, while zooming and at rest](https://raw.githubusercontent.com/CamWight/solidcraft/88efdd25c8dd475da1a674fbc175bea64784f8ce/zoom-main-and-this-pr.png)

*A title block, enlarged three times: `main`, this PR while the wheel turns, and this PR 0.2 s after the last step.*

## Numbers

Release builds, 1280 x 720, a computer with a graphics card, nothing else running. The sample rover with four views. The middle frame time in ms, two runs each, the steps sent by a script.

| Zoom | Before #32725 | `main` | This PR |
|---|---|---|---|
| Whole sheet, 60 steps | 83, 93 | 107, 117 | **15.0, 16.1** |
| Full size, 200 steps | 35, 39 | 95, 106 | **14.6, 15.7** |
| Slow touchpad, 120 small steps | 31, 33 | 101, 106 | **14.5, 16.3** |

- In each of these the sheet was drawn once, at rest. At 150% interface scale the times are the same (one run).
- At rest, 10 pixels of the compared part of the sheet differ from `main`, each by 1 of 255.
- Memory after all zooms is as on `main`; the kept pictures take 8.4 MB at most here.
- Dragging a view: no clear difference. The longest frame varies from 50 to 130 ms in every version.

A bigger sheet, one run each: A0 with six views of a plate with 60 holes, and 360 diameter dimensions.

| Zoom | Before #32725 | `main` | This PR |
|---|---|---|---|
| Whole sheet, 60 steps | 55 | 64 | **4.2** |
| 24 steps in from the whole sheet | 51 | 60 | **4.3** |
| Full size, 200 steps | 44 | 51 | **4.2** |

The 60 steps took 2.1 s in all where `main` took 8.6. The sheet was sharp again within 0.15 s of the last step.

This PR's times were taken before its merge with main; the merged version was tested, not timed again.

## What stays as it is

- **A sheet with a shaded view** has never used this picture, so its zoom and pan are as slow as before.
- **Without a graphics card**, and in the web app, nothing changes: they don't use the picture. Read from the code, not timed.
- #36447 (a large sheet appears in full a little later) isn't solved by this. It has the same cause at another moment.

## Tests

New, on a graphics device:
- 200 zoom steps draw one picture, and that at rest.
- The stretched picture lies where the lines do, within a pixel, zoomed in and out.
- Zoomed out with no picture of the whole sheet, the lines are drawn again in that frame.
- A zoom that asks for finer curves keeps the picture; an edit doesn't.

Three faults were put into the code on purpose, and a test caught each: the picture two points beside the lines, a picture shown that doesn't reach the sheet's edge, and an edit that keeps the old picture.

Test change: `a_zoom_a_colour_a_scale_or_a_resize_draws_the_picture_again` expected a new picture at each new scale. It now expects it once the zoom rests. The colour, interface scale and resize parts are as they were.

Changes a default: no

Maintainers and their agents are welcome to push to this branch: merge main, fix conflicts, CI or small review points. No need to ask first.
