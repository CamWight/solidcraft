# Cam's 170 x 45 mm layout: what fits (23 Dec 2026, the 16:58Z layout)

A try, not approved. It replaces the one of 16:47Z. Drawn with the app of main; no size changed. The widths are the app's own text widths, not the ink. 16 cells, no gap.
The date's grey format isn't in main's app yet: it is the app's own letters at the place and height #22084 will give them, turned grey.

| Check | Result |
|---|---|
| 1. Labels, 39 languages | **All fit but one:** Dimensions in, Finnish, 0.26 mm too wide |
| Scale and Sheet at 20 mm | **Fit in every language.** Widest: Scale, Finnish, 5.0 mm to spare; Sheet, Georgian, 4.8 |
| 2. Usual long values | **Fit**, see below for the ones that don't |
| 3. Date with its format | **Fits** in all four formats. Up and down it just fits: the row needs 9.9 of its 10 mm |
| 4. Tolerances note at 2.5 mm letters | Part note fits in 17 languages, English among them. Assembly note in 15, English not among them |
| 4. The same with #22084's held code | **Fits in all 39**, at 2.2 to 2.4 mm where it's too long |
| 4. Document type | **English fits.** #22084 translates both words: in 28 of 39 languages both fit, in 11 one is cut, see below |
| 5. The app's own rule (`TitleBlock::validate`) | **Passes**, on A4 and A3 |
| 5. A4 portrait | **Fits:** 170 of the 190 mm inside the border |

## The tolerances note, with the lines at -40 left alone

The cell is 67.5 mm. Two lines of 2.5 mm fit; a third is 1.2 mm too high.

| Letters with the held code | Part note | Assembly note |
|---|---|---|
| 2.5 mm, no change | 17 languages | 15 languages |
| 2.4 mm | de, id, it, ko, nb, sv, tr, uk | **en**, bg, ca, de, fr, id, sv, tr, uk |
| 2.3 mm | es, eu, gl, hr, ms, pt-BR, pt-PT | fi, nl, ro |
| 2.2 mm | bg, da, fi, hu, ka, ro, sr | bs, da, eu, gl, hr, hu, it, ka, ms, pt-BR, pt-PT, sr |

The languages in the lower three rows are the ones that need a third line at 2.5 mm: 22 for the part note, 24 for the assembly note. Georgian needs four.
The letters are worked out by the held code's own rule from the app's line breaks; the code itself hasn't run yet.

**The other way, moving Legal owner's line from -107.5 to -110:** the cell gets 70 mm, as wide as today's. Too long at 2.5 mm are then 14 languages (part) and 17 (assembly), none of them English, German or French. Legal owner loses 2.5 mm: *Harbour Street Machine Works Ltd* still fits on one line with 2.1 mm to spare, and longer names break at the same words.

**Best: the held code alone.** The layout stays exactly as drawn, and the smallest change of size is 0.1 mm in English, German and French.

## Dimensions in, Finnish

*Mitat yksikössä* needs 20.26 mm; the cell has 20. The letters themselves would end about 0.8 mm from the line instead of 1 mm, so there is nothing wrong to see, but the rule cuts the word to *Mitat yksik...*

- **Smallest fix: the word *Mittayksikkö*** ("unit of measurement"). It needs 16.8 mm, 3.2 to spare. The app already says *Yksikkö* for Unit; that needs 11.5. Neither has had a native check.
- **A smaller label:** #22084's code can't do that. A label is set smaller only down to 1.8 mm, which it already is, the smallest lettering ISO 3098 has.

## Values

| Cell | Fits | Doesn't fit |
|---|---|---|
| Title (67.5 mm) | Mounting bracket, left 80. *Mounting bracket, left, 80 mm, long arm* is set at 2.6 mm instead of 3.5 | *Gearbox housing, lower half, machined, with bearing seats*: over by 26.9 mm at the smallest size |
| Reference (67.7 mm) | left-bracket-v2. *BR-1042-0087-L-A-REV-B-2026* is set at 3.25 mm | *gearbox-housing-lower-half-machined-v12* (39 characters): over by 0.4 mm |
| Created by, Approved by (47.5) | Margaret Hollingwood | *Alexandra Montgomery-Smith*: over by 0.6 in Created by, 0.4 in Approved by |
| Material (47.5) | Aluminium EN AW-6082 T6 | *Stainless steel 1.4404 (AISI 316L)*: over by 7.5 |
| Finish (47.7) | Anodised 15 µm, black | *Zinc-nickel plated 10 µm, passivated*: over by 11.2 |
| Legal owner (60.0) | Two lines: *Harbour Street Precision Machine Works and Toolmaking Ltd* | A name of three lines, 1.2 mm too high. The held code sets it smaller |
| Mass (27.7) | 1250.5 kg | *1250.5 kg (2756.9 lb)*: over by 6.7 |
| Document type (27.5) | Part drawing, Assembly | *Assembly drawing*, typed by hand: over by 2.0 |
| Scale, Lang., Sheet, Dimensions in | 1:1000, zh-TW, 100/120, mm [in] | none tried |

What doesn't fit on one line is cut with "...".

## Document type in the 39 languages

#22084 prints "Part drawing" and "Assembly" from the built-in templates in the drawing's language. The cell has 27.5 mm for them. Too wide, so cut:

| Language | Word | Over by, mm |
|---|---|---|
| Italian | Disegno di particolare | 7.7 |
| Indonesian | Gambar komponen | 3.6 |
| Dutch | Onderdeeltekening | 3.2 |
| Bulgarian | Чертеж на детайл | 3.1 |
| Malay | Lukisan komponen | 3.0 |
| Ukrainian | Креслення деталі | 2.4 |
| Georgian | დეტალის ნახაზი | 2.2 |
| Portuguese, both | Desenho de peça | 1.0 |
| Latvian | Detaļas rasējums | 0.6 |
| Swedish | Sammanställning (assembly) | 0.4 |

**Settled: shorter words, no cell changed.** Each is the word SolidCraft itself uses for a part in that language, except Bulgarian, which keeps the word its drawing had. None has had a native check.

| Language | Part drawing | To spare, mm | Assembly |
|---|---|---|---|
| Italian | Disegno di parte | 1.0 | Assieme |
| Indonesian | Gambar part | 7.1 | Rakitan |
| Dutch | Onderdeel | 10.5 | Samenstelling |
| Bulgarian | Детайл | 15.2 | Сглобка |
| Malay | Bahagian | 12.1 | Pemasangan |
| Ukrainian | Деталь | 15.3 | Складання |
| Georgian | დეტალი | 12.6 | ანაწყობი |
| Portuguese, Brazil | Peça | 19.2 | Montagem |
| Portuguese, Portugal | Peça | 19.2 | Conjunto |
| Latvian | Detaļa | 17.0 | Montāža |
| Swedish | Detaljritning, as it was | - | Sammanst. (9.1 to spare) |

Swedish: SolidCraft says *sammanställning* for an assembly everywhere, so it's shortened rather than replaced by another word.
