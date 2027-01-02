use solidcraft_doc::drawing::note::Anchor;
use solidcraft_geom::cell::{Content, HAlign, Part};
use solidcraft_geom::paper::text::TextRun;
use solidcraft_sketch::{TextMetrics, TextStyle, font_data};

use super::*;

const LINE_MM: f64 = 0.25;

fn note(at: [f64; 2], cap_mm: Option<f64>) -> Note {
    Note {
        id: 9,
        anchor: Anchor::Sheet(1),
        at,
        content: Content(vec![Part::Text("ROUND".into())]).into(),
        cap_mm,
        wrap_mm: None,
        align: None,
        rotation: 0.0,
        branches: Vec::new(),
        hardware: None,
        callout: None,
        format: false,
        line_breaks: Default::default(),
        leader_text: Default::default(),
    }
}

/// `note` reading `text`, in the built-in font, in English.
fn drawn(note: &Note, text: &str, tip: Option<Vec2>) -> OnPaper {
    note_group(note, text, tip.as_slice(), LINE_MM, EndStyle::default(), &PaperFonts::new("", "en", true))
}

fn runs(group: &Group) -> Vec<&TextRun> {
    group.items.iter().filter_map(|item| if let Item::Text(run) = item { Some(run) } else { None }).collect()
}

/// The leader's line point by point, and its arrowhead's tip.
fn leader_of(group: &Group) -> Option<(Vec<Vec2>, Vec2)> {
    let line = group.items.iter().find_map(|item| match item {
        Item::Stroke { path, .. } => Some(std::iter::once(path[0].start()).chain(path.iter().map(|seg| seg.end())).collect()),
        _ => None,
    })?;
    let tip = group.items.iter().find_map(|item| if let Item::Fill { region } = item { Some(region.outer.segs[0].start()) } else { None })?;
    Some((line, tip))
}

fn width(text: &str, cap_mm: f64) -> f64 {
    TextMetrics::new(&font_data(None).unwrap(), &TextStyle::default()).unwrap().line_width(text, cap_mm).unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// A note's text is centred on its place, at its own capital height or a dimension's, in a group of
/// its own kind.
#[test]
fn a_notes_text_is_centred_on_its_place() {
    for (cap_mm, at) in [(None, [20.0, 10.0]), (Some(5.0), [120.0, 60.0])] {
        let on = drawn(&note(at, cap_mm), "ROUND", None);
        assert_eq!((on.group.object, on.group.kind, on.why.as_deref()), (9, ObjectKind::Note, None));
        let cap = cap_mm.unwrap_or(TEXT_MM);
        let texts = runs(&on.group);
        assert_eq!(texts.len(), 1);
        assert!(close(texts[0].origin.x + width("ROUND", cap) / 2.0, at[0]), "{:?}", texts[0].origin);
        assert!(leader_of(&on.group).is_none());
    }
}

/// `note` aligned as `align`.
fn aligned(at: [f64; 2], align: HAlign) -> Note {
    Note { align: Some(align), ..note(at, None) }
}

/// A note starts at its place, is centred on it, or ends at it, by its alignment, level with it either
/// way: the one line's first glyph is at the place for left, its last for right.
#[test]
fn a_note_starts_at_is_centred_on_or_ends_at_its_place() {
    let text = "2 x 8.5mm Holes - Smooth Bore";
    let w = width(text, TEXT_MM);
    for (align, start) in [(HAlign::Left, 15.0), (HAlign::Centre, 15.0 - w / 2.0), (HAlign::Right, 15.0 - w)] {
        let on = drawn(&aligned([15.0, 60.0], align), text, None);
        let texts = runs(&on.group);
        assert_eq!(texts.len(), 1, "{align:?}");
        assert!(close(texts[0].origin.x, start), "{align:?}: {:?} wants {start}", texts[0].origin);
    }
}

/// A note saved before alignments (no `align` in its file) has none and draws exactly as it did: its text centred on its place, however long, and what it saves again has no `align`.
#[test]
fn a_note_saved_before_alignments_is_still_centred() {
    let old = solidcraft_derive::json!({"id": "0000000000009", "anchor": {"sheet": "0000000000001"}, "at": [15.0, 60.0], "content": [{"text": "2 x 8.5mm Holes - Smooth Bore"}]});
    let note: Note = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(note.align, None);
    assert_eq!(serde_json::to_value(&note).unwrap(), old);
    let text = "2 x 8.5mm Holes - Smooth Bore";
    let on = drawn(&note, text, None);
    let texts = runs(&on.group);
    assert!(close(texts[0].origin.x + width(text, TEXT_MM) / 2.0, 15.0), "{:?}", texts[0].origin);
}

/// A multi-line note saved before alignments draws as it did on main: the block of lines centred on its
/// place, every line starting at the block's left edge. Derived from the old layout, not from this one:
/// the block is as wide as its longest line, and main set each line from the block's left edge.
#[test]
fn a_multi_line_note_saved_before_alignments_draws_as_it_did() {
    let (long, short) = ("TAPPED M8 THROUGH ALL", "M8");
    let old = solidcraft_derive::json!({"id": "0000000000009", "anchor": {"sheet": "0000000000001"}, "at": [100.0, 60.0], "content": [{"text": format!("{long}\n{short}")}]});
    let note: Note = serde_json::from_value(old).unwrap();
    let on = drawn(&note, &format!("{long}\n{short}"), None);
    let lines = runs(&on.group);
    assert_eq!(lines.len(), 2);
    let left_edge = 100.0 - width(long, TEXT_MM) / 2.0;
    for line in lines {
        assert!(close(line.origin.x, left_edge), "{:?} wants x {left_edge}", line.origin);
    }
}

/// Each line of a note with several starts at the place for left, is centred on it for centre and ends at it
/// for right.
#[test]
fn each_line_of_a_note_stands_as_the_note_does() {
    let (long, short) = ("TAPPED M8 THROUGH", "M8");
    let text = format!("{long}\n{short}");
    let (wl, ws) = (width(long, TEXT_MM), width(short, TEXT_MM));
    assert!(ws < wl);
    let line = |align: HAlign| {
        let on = drawn(&aligned([100.0, 60.0], align), &text, None);
        let mut lines: Vec<(f64, f64)> = runs(&on.group).iter().map(|run| (run.origin.y, run.origin.x)).collect();
        lines.sort_by(|a, b| b.0.total_cmp(&a.0));
        assert_eq!(lines.len(), 2, "{align:?}");
        (lines[0].1, lines[1].1)
    };
    let (l_long, l_short) = line(HAlign::Left);
    assert!(close(l_long, 100.0) && close(l_short, 100.0), "{l_long} {l_short}");
    let (c_long, c_short) = line(HAlign::Centre);
    assert!(close(c_long, 100.0 - wl / 2.0) && close(c_short, 100.0 - ws / 2.0), "{c_long} {c_short}");
    let (r_long, r_short) = line(HAlign::Right);
    assert!(close(r_long + wl, 100.0) && close(r_short + ws, 100.0), "{r_long} {r_short}");
}

/// A leader meets the text where it is, not where its place is: from the left of a note that starts at its
/// place it ends beside its first letter.
#[test]
fn a_leader_follows_an_aligned_notes_text() {
    let w = width("ROUND", TEXT_MM);
    let tip = Vec2::new(-40.0, 0.0);
    for (align, left_edge) in [(HAlign::Left, 0.0), (HAlign::Right, -w)] {
        let on = drawn(&aligned([0.0, 0.0], align), "ROUND", Some(tip));
        let (line, _) = leader_of(&on.group).unwrap();
        let end = line.last().unwrap();
        assert!(end.x < left_edge && end.x > tip.x, "{align:?}: {line:?}");
        assert!(left_edge - end.x < w, "{align:?}: {line:?}");
    }
}

/// From beside the text, a leader ends with a landing up to the text's gap, on the side it comes
/// from; its arrowhead's tip is where it points.
#[test]
fn a_leader_lands_on_the_side_it_comes_from() {
    let half = width("ROUND", TEXT_MM) / 2.0 + GAP_MM;
    let landing = LANDING_PER_LINE_WIDTH * LINE_MM;
    for (tip, side) in [(Vec2::new(-40.0, -30.0), -1.0), (Vec2::new(60.0, 25.0), 1.0)] {
        let on = drawn(&note([0.0, 0.0], None), "ROUND", Some(tip));
        let (line, end) = leader_of(&on.group).unwrap();
        assert_eq!(end, tip);
        let last = line.last().copied().unwrap();
        let before = line[line.len() - 2];
        assert!(close(last.x, side * half) && close(last.y, 0.0), "{line:?}");
        assert!(close(before.x, side * (half + landing)) && close(before.y, 0.0), "{line:?}");
    }
}

/// Each leader's line point by point, and the arrowheads' tips.
fn leaders_of(group: &Group) -> (Vec<Vec<Vec2>>, Vec<Vec2>) {
    let lines = group.items.iter().filter_map(|item| match item {
        Item::Stroke { path, .. } => Some(std::iter::once(path[0].start()).chain(path.iter().map(|seg| seg.end())).collect()),
        _ => None,
    });
    let tips = group.items.iter().filter_map(|item| if let Item::Fill { region } = item { Some(region.outer.segs[0].start()) } else { None });
    (lines.collect(), tips.collect())
}

/// A note with several leaders draws each, its arrowhead where it points. The landing on a side is
/// drawn once, by the first leader from that side; the next from that side ends where it starts, so
/// they meet there. A leader that can't be drawn leaves the landing to the next one.
#[test]
fn leaders_from_one_side_meet_at_its_landing() {
    let half = width("ROUND", TEXT_MM) / 2.0 + GAP_MM;
    let landing = LANDING_PER_LINE_WIDTH * LINE_MM;
    let tips = [Vec2::new(-40.0, -30.0), Vec2::new(-50.0, 10.0), Vec2::new(60.0, 25.0)];
    let on = note_group(&note([0.0, 0.0], None), "ROUND", &tips, LINE_MM, EndStyle::default(), &PaperFonts::new("", "en", true));
    let (lines, ends) = leaders_of(&on.group);
    assert_eq!(ends, tips);
    let knee = |side: f64| Vec2::new(side * (half + landing), 0.0);
    let text = |side: f64| Vec2::new(side * half, 0.0);
    // Each line starts at its arrowhead's base, an arrowhead's length from the tip towards the knee.
    let solidcraft_geom::paper::annotate::Terminator::Arrow { length_mm: arrow, .. } = crate::drawing_dimension_paper::ARROW else {
        panic!("a dimension's arrowhead")
    };
    let base = |tip: Vec2, to: Vec2| tip + (to - tip) * (arrow / tip.dist(to));
    let expected = [
        vec![base(tips[0], knee(-1.0)), knee(-1.0), text(-1.0)],
        vec![base(tips[1], knee(-1.0)), knee(-1.0)],
        vec![base(tips[2], knee(1.0)), knee(1.0), text(1.0)],
    ];
    assert_eq!(lines.len(), 3, "{lines:?}");
    for (line, want) in lines.iter().zip(&expected) {
        assert!(line.len() == want.len() && line.iter().zip(want).all(|(a, b)| a.dist(*b) < 1e-9), "{line:?} != {want:?}");
    }
    // The first from the left is too short to draw: the second draws the landing.
    let short = Vec2::new(-(half + landing + 0.1), 0.0);
    let on = note_group(&note([0.0, 0.0], None), "ROUND", &[short, tips[0]], LINE_MM, EndStyle::default(), &PaperFonts::new("", "en", true));
    let (lines, ends) = leaders_of(&on.group);
    assert_eq!((ends, on.why.as_deref()), (vec![tips[0]], Some("its leader ends too near its text to draw")));
    assert!(lines.len() == 1 && lines[0].len() == 3 && lines[0][2].dist(text(-1.0)) < 1e-9, "{lines:?}");
}

/// From over or under the text, where a landing would run back through it, the leader runs straight
/// to the nearer side, with no landing.
#[test]
fn a_leader_from_above_runs_straight_to_the_nearer_side() {
    let half = width("ROUND", TEXT_MM) / 2.0 + GAP_MM;
    for (tip, side) in [(Vec2::new(-1.0, 30.0), -1.0), (Vec2::new(1.0, -30.0), 1.0)] {
        let on = drawn(&note([0.0, 0.0], None), "ROUND", Some(tip));
        let (line, _) = leader_of(&on.group).unwrap();
        assert_eq!(line.len(), 2, "{line:?}");
        assert!(close(line[1].x, side * half) && close(line[1].y, 0.0), "{line:?}");
    }
}

/// A note on its leader's line, aligned as `align`.
fn on_line(align: HAlign) -> Note {
    let end = solidcraft_doc::drawing::dimension::CentreEnd::Mark(5);
    Note { anchor: Anchor::Centre { view: 2, on: end }, leader_text: LeaderText::OnLine, ..aligned([0.0, 0.0], align) }
}

/// The lowest and the highest baseline of `group`'s text, and how far across it reaches.
fn reach_of(group: &Group) -> ([f64; 2], [f64; 2]) {
    let (mut down, mut across) = ([f64::MAX, f64::MIN], [f64::MAX, f64::MIN]);
    for run in runs(group) {
        down = [down[0].min(run.origin.y), down[1].max(run.origin.y)];
        across = [across[0].min(run.origin.x), across[1].max(run.origin.x + run.reach())];
    }
    (down, across)
}

/// With the text on its line the leader turns where it turns beside a text and goes on, level with the note's place, to
/// the end of the longest row, above it or below. The first row stands on it and the rest under it, clear of it.
#[test]
fn a_leader_goes_on_as_the_line_its_text_stands_on() {
    let landing = LANDING_PER_LINE_WIDTH * LINE_MM;
    for text in ["4X M8 THRU\nCB", "4X\nCOUNTERBORE\nTYP", "ROUND edge"] {
        for align in [HAlign::Left, HAlign::Centre, HAlign::Right] {
            for (tip, from_left) in [(Vec2::new(-60.0, -30.0), true), (Vec2::new(60.0, 25.0), false)] {
                let on = drawn(&on_line(align), text, Some(tip));
                let ([lowest, highest], [start, end]) = reach_of(&on.group);
                let (line, at) = leader_of(&on.group).unwrap();
                let what = format!("{text:?} {align:?} {line:?}");
                assert_eq!(at, tip);
                let (turn, far) = if from_left { (start - GAP_MM - landing, end) } else { (end + GAP_MM + landing, start) };
                assert!(line.len() == 3 && close(line[1].x, turn) && close(line[2].x, far), "{what} {start} {end}");
                assert!(close(line[1].y, 0.0) && close(line[2].y, 0.0), "level with its place: {what}");
                assert!(highest > TEXT_MM * 0.25, "the first row stands clear above it: {what} {highest}");
                let rows = text.split('\n').count();
                if rows > 1 {
                    let mut second: Vec<f64> = runs(&on.group).iter().map(|run| run.origin.y).filter(|y| *y < 0.0).collect();
                    second.sort_by(f64::total_cmp);
                    assert_eq!(second.len(), rows - 1, "only the first row is above: {what}");
                    assert!(close(second[rows - 2], -GAP_MM - TEXT_MM), "its capitals a gap under the line: {what} {second:?}");
                }
                // One box round all of it, from the first row's capitals to the last row's baseline.
                let [[a, b, _, d]] = on.layout.text_boxes[..] else { panic!("one box: {:?}", on.layout) };
                assert!(
                    close(a.x, start) && close(b.x, end) && close(d.y, highest + TEXT_MM) && close(a.y, lowest),
                    "{what} {a:?} {b:?} {d:?} {lowest}"
                );
                assert_eq!(on.layout.lines.len(), 1);
            }
        }
    }
    // Its place is where the text starts, is centred or ends.
    for (align, at) in [(HAlign::Left, 0.0), (HAlign::Centre, 0.5), (HAlign::Right, 1.0)] {
        let on = drawn(&on_line(align), "4X\nCOUNTERBORE", Some(Vec2::new(-60.0, 0.0)));
        let (_, [start, end]) = reach_of(&on.group);
        assert!(close(start + (end - start) * at, 0.0), "{align:?}: {start} {end}");
    }
}

/// A first paragraph that wraps stands above the line with all its rows, and the line is as long as the longest row, also
/// when that is the one under it.
#[test]
fn a_wrapped_paragraph_stands_above_the_line_whole() {
    let wrapped = Note { wrap_mm: Some(width("4X M8", TEXT_MM) + 0.5), ..on_line(HAlign::Left) };
    let long = width("COUNTERBORES", TEXT_MM);
    for (under, longest) in [("COUNTERBORES", Some(long)), ("CB", None)] {
        let on = drawn(&wrapped, &format!("4X M8 THRU ALL\n{under}"), Some(Vec2::new(-60.0, -30.0)));
        let rows: Vec<f64> = runs(&on.group).iter().map(|run| run.origin.y).collect();
        assert!(rows.iter().filter(|y| **y > 0.0).count() >= 2, "it wrapped: {rows:?}");
        assert_eq!(rows.iter().filter(|y| **y < 0.0).count(), 1, "only the second paragraph is under it: {rows:?}");
        let (line, _) = leader_of(&on.group).unwrap();
        let [[_, right, ..]] = on.layout.text_boxes[..] else { panic!("one box: {:?}", on.layout) };
        assert!(close(line[2].x, right.x) && close(line[2].y, 0.0), "{under}: {line:?} {right:?}");
        assert_eq!(longest.is_some_and(|long| close(right.x, long)), under.len() > 2, "{under}: {right:?} {long}");
    }
}

/// The line is drawn once: another leader from its side ends where it starts, and one from the other side goes on to
/// its end. From over the text the first turns beside it, and the next draws the piece that is left. A lost leader
/// leaves the text where it is, with no line.
#[test]
fn leaders_share_the_line_their_text_stands_on() {
    let note = on_line(HAlign::Left);
    let text = "COUNTERBORE\nTYP";
    let fonts = PaperFonts::new("", "en", true);
    let landing = LANDING_PER_LINE_WIDTH * LINE_MM;
    let on = |tips: &[Vec2]| note_group(&note, text, tips, LINE_MM, EndStyle::default(), &fonts);
    let lines = |tips: &[Vec2]| -> Vec<Vec<f64>> {
        let (lines, ends) = leaders_of(&on(tips).group);
        assert_eq!(ends, tips);
        lines.iter().map(|line| line[1..].iter().map(|p| p.x).collect()).collect()
    };
    let end = reach_of(&on(&[]).group).1[1];
    let (left, right) = (-GAP_MM, end + GAP_MM);
    let same = |got: Vec<Vec<f64>>, want: &[&[f64]]| {
        assert!(
            got.len() == want.len() && got.iter().zip(want).all(|(a, b)| a.len() == b.len() && a.iter().zip(*b).all(|(a, b)| close(*a, *b))),
            "{got:?} {want:?}"
        );
    };
    let (west, south, east) = (Vec2::new(-60.0, -30.0), Vec2::new(-50.0, 10.0), Vec2::new(90.0, 20.0));
    same(lines(&[west, south, east]), &[&[left - landing, end], &[left - landing], &[right + landing, end]]);
    same(lines(&[Vec2::new(1.0, 40.0), west]), &[&[left, end], &[left - landing, left]]);
    let none = on(&[]);
    assert!(none.layout.lines.is_empty() && leader_of(&none.group).is_none() && none.why.is_none());
    let places = |on: &OnPaper| runs(&on.group).iter().map(|run| run.origin).collect::<Vec<_>>();
    assert_eq!(places(&none), places(&on(&[west])), "the text stays");
    // A note that has no leader has no line: it stands as it does beside one.
    let alone = Note { leader_text: LeaderText::OnLine, ..aligned([0.0, 0.0], HAlign::Left) };
    assert_eq!(drawn(&alone, text, None).group, drawn(&aligned([0.0, 0.0], HAlign::Left), text, None).group);
}

/// With only what goes under the line, or nothing at all: the line is as long as what there is, and an empty text
/// draws what one beside its leader draws.
#[test]
fn a_line_with_nothing_above_it_still_carries_the_rest() {
    let tip = Vec2::new(-60.0, -30.0);
    let on = drawn(&on_line(HAlign::Left), "\nTYP", Some(tip));
    let ([_, highest], [_, end]) = reach_of(&on.group);
    let (line, _) = leader_of(&on.group).unwrap();
    assert!(close(highest, -GAP_MM - TEXT_MM) && close(line[2].x, end) && close(line[2].y, 0.0), "{line:?} {highest}");
    let empty = Note { leader_text: LeaderText::Beside, ..on_line(HAlign::Left) };
    assert_eq!(drawn(&on_line(HAlign::Left), "", Some(tip)).group, drawn(&empty, "", Some(tip)).group);
}

/// A leader too short for its arrowhead is left out and said why; the text stays.
#[test]
fn a_leader_too_short_for_its_arrowhead_is_left_out() {
    let half = width("ROUND", TEXT_MM) / 2.0 + GAP_MM;
    for tip in [Vec2::new(half, 0.0), Vec2::new(half + 0.5, 0.0)] {
        let on = drawn(&note([0.0, 0.0], None), "ROUND", Some(tip));
        assert!(leader_of(&on.group).is_none(), "{tip:?}");
        assert_eq!(on.why.as_deref(), Some("its leader ends too near its text to draw"));
        assert_eq!(runs(&on.group).len(), 1);
    }
}

/// A note's layout is its group's. Each leader's points are those it draws, the landing's end
/// included, from the arrowhead's tip where its line starts at the arrowhead's base; each arrow is at
/// its leader's tip, pointing there from the next point. Its text's box is as wide as the text
/// measures and as tall as its lines, a descender included, round its place, and starts where its
/// text starts. A text that isn't set has no box.
#[test]
fn a_notes_layout_is_its_groups() {
    let tips = [Vec2::new(-40.0, -30.0), Vec2::new(-50.0, 10.0), Vec2::new(60.0, 25.0)];
    let on = note_group(&note([0.0, 0.0], None), "ROUND", &tips, LINE_MM, EndStyle::default(), &PaperFonts::new("", "en", true));
    let (lines, _) = leaders_of(&on.group);
    assert!(on.layout.lines.len() == 3 && on.layout.lines.iter().all(|(role, _)| *role == LineRole::Leader), "{:?}", on.layout);
    for (((_, leader), line), tip) in on.layout.lines.iter().zip(&lines).zip(tips) {
        assert!(leader[0] == tip && leader[1..] == line[1..], "{leader:?} {line:?}");
    }
    let arrows: Vec<(Vec2, Vec2)> = on.layout.lines.iter().map(|(_, leader)| (leader[0], (leader[0] - leader[1]).normalized().unwrap())).collect();
    assert_eq!(on.layout.arrows, arrows);

    let fonts = PaperFonts::new("", "en", true);
    let two = note_group(&note([20.0, 10.0], None), "ROUND\nedge", &[], LINE_MM, EndStyle::default(), &fonts);
    let text = Text::set(Some("ROUND\nedge"), TEXT_MM, &fonts, &TextStyle::default());
    assert!(text.half.y > TEXT_MM, "two lines and a descender: {:?}", text.half);
    let [[a, b, c, d]] = two.layout.text_boxes[..] else { panic!("one box: {:?}", two.layout) };
    assert!(close(b.x - a.x, 2.0 * text.half.x) && close(d.y - a.y, 2.0 * text.half.y) && c == Vec2::new(b.x, d.y), "{a:?} {b:?} {c:?} {d:?}");
    assert!(close((a.x + b.x) / 2.0, 20.0) && close((a.y + d.y) / 2.0, 10.0), "{a:?} {d:?}");
    assert!(close(runs(&two.group)[0].origin.x, a.x));
    assert!(drawn(&note([0.0, 0.0], None), "", None).layout.text_boxes.is_empty());
}

/// Hostile places and tips never panic: each is a group, with or without its leader.
#[test]
fn hostile_places_never_panic() {
    let odd = [f64::NAN, f64::INFINITY, -f64::INFINITY, 1e300, -1e300, 0.0, f64::MIN_POSITIVE];
    for x in odd {
        for y in odd {
            for align in [HAlign::Left, HAlign::Centre, HAlign::Right] {
                let on = drawn(&Note { align: Some(align), ..note([x, y], Some(x.abs())) }, "ROUND\nTWO", Some(Vec2::new(x, y)));
                assert_eq!(on.group.kind, ObjectKind::Note);
                let on = drawn(&Note { at: [x, y], cap_mm: Some(x.abs()), ..on_line(align) }, "ROUND\nTWO", Some(Vec2::new(y, x)));
                assert_eq!(on.group.kind, ObjectKind::Note);
            }
        }
    }
    let empty = drawn(&note([0.0, 0.0], None), "", Some(Vec2::new(-50.0, 0.0)));
    assert!(runs(&empty.group).is_empty());
    let many: Vec<Vec2> = odd.iter().flat_map(|x| odd.map(|y| Vec2::new(*x, y))).collect();
    assert_eq!(drawn(&note([0.0, 0.0], None), "ROUND", None).group.kind, ObjectKind::Note);
    let all = note_group(&note([0.0, 0.0], None), "ROUND", &many, LINE_MM, EndStyle::default(), &PaperFonts::new("", "en", true));
    assert_eq!(all.group.kind, ObjectKind::Note);
}

/// A hole table as one note: `lines` lines, each "H<i> X<x> Y<y> DIA 1 THRU".
fn hole_table(lines: usize) -> String {
    (0..lines).map(|i| format!("H{} X{} Y{} DIA 1 THRU", i + 1, 2 + 2 * (i % 20), 2 + 2 * (i / 20))).collect::<Vec<_>>().join("\n")
}

/// A long note is drawn, every line of it (B22): fifty lines, 1,078 characters, past a sketch text's
/// 1,000, are fifty runs reading the fifty lines, with its leader, and nothing said against it.
#[test]
fn a_long_note_is_drawn_every_line() {
    let text = hole_table(50);
    assert!(text.chars().count() > solidcraft_sketch::MAX_TEXT_CHARS);
    let on = drawn(&note([20.0, 260.0], Some(1.0)), &text, Some(Vec2::new(-40.0, 0.0)));
    assert_eq!(on.why, None);
    let read: Vec<&str> = runs(&on.group).iter().map(|run| run.text.as_str()).collect();
    assert_eq!(read, text.split('\n').collect::<Vec<_>>());
    assert!(leader_of(&on.group).is_some());
}

/// A note whose text can't be set draws nothing, not even its leader, and says why: the scene leaves
/// it out rather than drawing a blank note (B22). Past what text on paper holds is one such text.
#[test]
fn a_note_whose_text_cant_be_set_draws_nothing_and_says_why() {
    let text = "A".repeat(solidcraft_sketch::MAX_PAPER_TEXT_CHARS + 1);
    let on = drawn(&note([20.0, 260.0], None), &text, Some(Vec2::new(-40.0, 0.0)));
    assert!(on.group.items.is_empty(), "{:?}", on.group.items.len());
    assert!(on.why.as_deref().is_some_and(|why| why.contains("a text on paper is at most 4096 characters")), "{:?}", on.why);
}

/// View label capital height follows the drawing standard: 5.0 mm for ISO (ISO 3098-2) and
/// 6.0 mm for ASME (ASME Y14.2-2014 Table 1).
#[test]
fn view_label_cap_height_follows_drafting_standard() {
    use solidcraft_geom::gdt::Standard;
    let fonts = PaperFonts::new("", "en", true);
    for (standard, want) in [(Standard::Iso1101_2017Iso5459_2024, 5.0), (Standard::AsmeY14_5_2018, 6.0)] {
        let cap = label_cap_mm(standard);
        assert!(close(cap, want), "{standard:?}: {cap}");
        let (on, _) = label_group(4, "VIEW A", cap, &fonts);
        let texts = runs(&on.group);
        assert_eq!(texts.len(), 1);
        let font = on.fonts.iter().find(|f| f.id == texts[0].font).unwrap();
        let measured = f64::from(font.metrics.cap_height) * texts[0].scale;
        assert!(close(measured, want), "{standard:?}: measured {measured}, want {want}");
    }
}

/// The heights of `group`'s lines, top first, each with where its first run starts and how far its
/// runs reach.
fn lines_of(group: &Group) -> Vec<(f64, f64, f64)> {
    let mut lines: Vec<(f64, f64, f64)> = Vec::new();
    for run in runs(group) {
        let (start, end) = (run.origin.x, run.origin.x + run.reach());
        match lines.iter_mut().find(|line| close(line.0, run.origin.y)) {
            Some(line) => (line.1, line.2) = (line.1.min(start), line.2.max(end)),
            None => lines.push((run.origin.y, start, end)),
        }
    }
    lines.sort_by(|a, b| b.0.total_cmp(&a.0));
    lines
}

/// A note with a wrap width breaks its lines between words to stand within it, each starting at its
/// place for left, and its box is no wider than the width; without one, the same words stand on one
/// line. Its own line breaks stay, and a word wider than the width stands on a line of its own
/// (#25829).
#[test]
fn a_note_wraps_its_lines_to_its_width() {
    let words = "BREAK ALL SHARP EDGES AND REMOVE BURRS";
    let first = "BREAK ALL SHARP";
    let wrap = width(first, TEXT_MM) + 0.5;
    assert!(width(words, TEXT_MM) > 2.0 * wrap);
    let one = drawn(&aligned([100.0, 60.0], HAlign::Left), words, None);
    assert_eq!(lines_of(&one.group).len(), 1);
    let wrapped = Note { wrap_mm: Some(wrap), ..aligned([100.0, 60.0], HAlign::Left) };
    let on = drawn(&wrapped, words, None);
    assert_eq!(on.why, None);
    let lines = lines_of(&on.group);
    assert!(lines.len() >= 3, "{lines:?}");
    for (_, start, end) in &lines {
        assert!(close(*start, 100.0), "{lines:?}");
        assert!(end - start <= wrap + 1e-9, "{lines:?} wraps to {wrap}");
    }
    assert!(close(lines[0].2 - lines[0].1, width(first, TEXT_MM)), "{lines:?}: the first line is {first:?}");
    let [corner, far, ..] = on.layout.text_boxes[0][..] else { panic!("{:?}", on.layout) };
    assert!((far - corner).length() <= wrap + 1e-9, "{:?}", on.layout);
    // A line break stays a line break, and a word wider than the width stands alone.
    let narrow = Note { wrap_mm: Some(width("SHARP", TEXT_MM) + 0.5), ..aligned([100.0, 60.0], HAlign::Left) };
    let lines = lines_of(&drawn(&narrow, "A\nDEBURRED EDGES", None).group);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[1].2 - lines[1].1 > width("SHARP", TEXT_MM) + 0.5, "{lines:?}: DEBURRED stands alone");
}

/// `a` and `b` are one point.
fn same(a: Vec2, b: Vec2) -> bool {
    a.dist(b) < 1e-9
}

/// A turned note is the level one turned about its place: its runs, its box and its two lines, for
/// every alignment, wrapped or not, by quarter turns and by others (#34834).
#[test]
fn a_turned_note_is_the_level_one_turned_about_its_place() {
    let at = Vec2::new(100.0, 60.0);
    for (align, wrap_mm) in [(HAlign::Left, None), (HAlign::Centre, Some(40.0)), (HAlign::Right, None)] {
        let level = Note { wrap_mm, ..aligned([at.x, at.y], align) };
        let text = "BREAK ALL SHARP EDGES\nAND DEBURR";
        let flat = drawn(&level, text, None);
        for degrees in [30.0, 90.0, 180.0, 270.0, 312.5] {
            let radians = f64::to_radians(degrees);
            let (x, y) = (Vec2::from_angle(radians), Vec2::from_angle(radians).perp());
            let turned = |p: Vec2| at + x * (p.x - at.x) + y * (p.y - at.y);
            let on = drawn(&Note { rotation: degrees, ..level.clone() }, text, None);
            assert_eq!(on.why, None);
            let (was, is) = (runs(&flat.group), runs(&on.group));
            assert!(was.len() >= 2 && was.len() == is.len(), "{align:?}, {degrees}");
            for (was, is) in was.iter().zip(is) {
                assert!(same(turned(was.origin), is.origin), "{align:?}, {degrees}: {:?} {:?}", was.origin, is.origin);
                assert!(same(Vec2::from_angle(is.angle), x), "{align:?}, {degrees}: runs along {}", is.angle);
            }
            for (was, is) in flat.layout.text_boxes[0].iter().zip(on.layout.text_boxes[0]) {
                assert!(same(turned(*was), is), "{align:?}, {degrees}");
            }
        }
    }
}

/// A turned note's leader is the level one's too, turned: with the tip turned about the place, every
/// point of the line, its landing's included, turns with it, whichever side it comes from, and the
/// landing ends in line with the text a gap from its box.
#[test]
fn a_turned_notes_leader_lands_along_its_text() {
    let at = Vec2::new(100.0, 60.0);
    let level = aligned([at.x, at.y], HAlign::Centre);
    let half = width("ROUND", TEXT_MM) / 2.0;
    // From its left, its right and from above it, where the leader has no landing.
    for tip in [Vec2::new(60.0, 35.0), Vec2::new(150.0, 75.0), Vec2::new(102.0, 90.0)] {
        let (flat, _) = leader_of(&drawn(&level, "ROUND", Some(tip)).group).unwrap();
        for degrees in [45.0, 90.0, 200.0] {
            let x = Vec2::from_angle(f64::to_radians(degrees));
            let turned = |p: Vec2| at + x * (p.x - at.x) + x.perp() * (p.y - at.y);
            let on = drawn(&Note { rotation: degrees, ..level.clone() }, "ROUND", Some(turned(tip)));
            let (line, end) = leader_of(&on.group).unwrap();
            assert!(same(end, turned(tip)), "{tip:?}, {degrees}: points at {end:?}");
            assert_eq!(line.len(), flat.len(), "{tip:?}, {degrees}: {line:?}");
            for (was, is) in flat.iter().zip(&line) {
                assert!(same(turned(*was), *is), "{tip:?}, {degrees}: {is:?} for {:?}", turned(*was));
            }
            let last = *line.last().unwrap() - at;
            assert!((last.length() - half - GAP_MM).abs() < 1e-9 && last.cross(x).abs() < 1e-9, "{tip:?}, {degrees}: {last:?}");
        }
    }
}

/// The upright box round a turned note, which tells whether it runs off the paper: at a quarter turn
/// the text's length stands up the sheet.
#[test]
fn a_turned_notes_box_holds_its_text() {
    let fonts = PaperFonts::new("", "en", true);
    let long = width("ROUND", TEXT_MM);
    let up = text_box(&Note { rotation: 90.0, ..aligned([100.0, 60.0], HAlign::Left) }, &Rich::plain("ROUND"), &fonts).unwrap();
    assert!(close(up.min.y, 60.0) && close(up.max.y, 60.0 + long), "{up:?}");
    assert!(close(up.min.x, 100.0 - TEXT_MM / 2.0) && close(up.max.x, 100.0 + TEXT_MM / 2.0), "{up:?}");
}
