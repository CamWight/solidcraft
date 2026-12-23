# Cam's 170 x 45 mm layout: what fits (23 Dec 2026)

A try, not approved. Drawn with the app of main; no size changed. The widths are the app's own text widths, not the ink. 16 cells, 7,650 mm² of 7,650, no gap.
The date's grey format isn't in main's app yet: it is the app's own letters at the place and height #22084 will give them, turned grey.

| Check | Result |
|---|---|
| 1. Labels, 39 languages | **All fit.** Tightest: Dimensions in, Finnish, 0.7 mm to spare; Date of issue, Georgian, 3.1; Document type, Georgian, 3.6 |
| 2. Usual long values | **Fit**, see below for the ones that don't |
| 3. Date with its format | **Fits** in all four formats: 10 mm to spare across. Up and down it just fits: the row needs 9.9 of its 10 mm |
| 4. Built-in tolerances note | **Part note fits in 17 languages, the assembly note in 13.** English: part fits, assembly doesn't |
| 4. Document type | **Part drawing and Assembly fit** (7.1 and 11.7 mm to spare) |
| 5. The app's own rule (`TitleBlock::validate`) | **Passes**, on A4 and A3 |
| 5. A4 portrait | **Fits:** 170 of the 190 mm inside the border |

## Values

| Cell | Fits | Doesn't fit |
|---|---|---|
| Title (67.5 mm) | Mounting bracket, left 80. *Mounting bracket, left, 80 mm, long arm* is set at 2.6 mm instead of 3.5 | *Gearbox housing, lower half, machined, with bearing seats*: over by 26.9 mm at the smallest size |
| Reference (67.7 mm) | left-bracket-v2. *BR-1042-0087-L-A-REV-B-2026* is set at 3.25 mm | *gearbox-housing-lower-half-machined-v12* (39 characters): over by 0.4 mm. The same with a date and "final": over by 29.7 |
| Created by, Approved by (47.5) | Margaret Hollingwood | *Alexandra Montgomery-Smith*: over by 0.6 in Created by, 0.4 in Approved by |
| Material (47.5) | Aluminium EN AW-6082 T6 | *Stainless steel 1.4404 (AISI 316L)*: over by 7.5 |
| Finish (47.7) | Anodised 15 µm, black | *Zinc-nickel plated 10 µm, passivated*: over by 11.2 |
| Legal owner (60.0) | Two lines: *Harbour Street Precision Machine Works and Toolmaking Ltd* | A name of three lines: 1.2 mm too high |
| Mass (26.7) | 1250.5 kg | *1250.5 kg (2756.9 lb)*: over by 7.7 |
| Document type (27.5) | Part drawing, Assembly | *Assembly drawing*, typed by hand: over by 2.0 |
| Scale, Lang., Sheet, Dimensions in | 1:1000, zh-TW, 100/120, mm [in] | none tried |

What doesn't fit is cut with "...", except in Legal owner and General tolerances, where a third line runs over the line below.

## The tolerances note

Two lines fit. Three are 1.2 mm too high, four 5.4 mm.

| Note | Three lines | Four lines |
|---|---|---|
| Part | bg, da, de, es, eu, fi, gl, hr, hu, id, it, ko, ms, nb, pt-BR, pt-PT, ro, sr, sv, tr, uk | ka |
| Assembly | **en**, ar, bg, bs, ca, da, de, eu, fi, fr, gl, hi, hr, hu, id, it, ms, nl, pt-BR, pt-PT, ro, sr, sv, tr, uk | ka |

- Today's block has the same fault in 14 languages (part) and 17 (assembly), but not in English, German or French: its cell is 3 mm wider.
- **With this cell 3 mm wider** (its line to Projection from -40.5 to -37.5), both notes fit in the same languages as today, English, German and French among them.
- #22084's held code sets a note smaller when it's too high. By calculation every language then fits at about 2.2 mm instead of 2.5, with no cell changed. That code has not been run yet.
