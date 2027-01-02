//! A drawing's notes on paper (#4896 W19i): one group for each note, its text starting at, centred on
//! or ending at its place by its alignment ([`HAlign`], #20122), each line standing that way too (a note
//! with no alignment, saved before them, is centred as a block with its lines starting at its left edge),
//! at its own cap height or a dimension's, set in the drawing's lettering by the dimension's text
//! rule ([`Text::set`]), with its own line breaks, and broken between words to its wrap width when it
//! sets one (#25829), and all of it turned about the place by the note's rotation (#34834), its
//! leaders' landings with it. A note that points at the model has a leader
//! from where each thing it points at is now to its text, ending as its sheet's dimensions end, with a
//! landing on the side of the text it comes from: drawn once on each side, where the other leaders
//! from that side meet it; or, with its text on the line ([`LeaderText::OnLine`]), going on as a line as
//! long as the text's longest row, the first line above it and the rest below. A lost reference has no leader; the text stays where it is. A note on a
//! view is centred on the view, as the view's lines are, and the scene moves it to the view's
//! centre; one on a sheet sits from the sheet's corner. Where its parts sit, as drawn, is its
//! layout, which `drawing.note.inspect` answers with. A view's label is set the same way, without
//! a leader ([`label_group`]).

use cad_values::Vec2;
use solidcraft_doc::drawing::Drawing;
use solidcraft_doc::drawing::dimension::Status;
use solidcraft_doc::drawing::note::{End, LeaderText, Note, Resolved, above_the_line};
use solidcraft_feature_drawing::leader;
use solidcraft_geom::Aabb2;
use solidcraft_geom::cell::{Content, HAlign};
use solidcraft_geom::drawing_view::ViewFrame;
use solidcraft_geom::paper::annotate::{EndStyle, LANDING_PER_LINE_WIDTH, Leader};
use solidcraft_geom::paper::text::TextRun;
use solidcraft_geom::paper::{Group, Item, ObjectKind};
use solidcraft_geom::prelude::*;
use solidcraft_sketch::{PaperFonts, Rich, RichStroke, TextAlign, TextStyle};

use crate::drawing_dimension_paper::{GAP_MM, Layout, LineRole, OnPaper, TEXT_MM, Text, Turn, cap_of, merge_fonts, placed, terminator};

/// Where a leader ends on paper: at a point, or, for a callout's (#36468), on the rim of the circle it aims
/// at the centre of, seen through its view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tip {
    At(Vec2),
    /// The circle's centre and two half-diameters of it that are square to each other in space.
    Rim {
        centre: Vec2,
        half: [Vec2; 2],
    },
}

/// A note's own axes on paper, level with its text: its place, and its text's turn about it (#34834).
/// Those of a level note are the paper's.
#[derive(Clone, Copy)]
struct Axes {
    place: Vec2,
    turn: Turn,
}

impl Axes {
    fn of(note: &Note) -> Axes {
        Axes { place: Vec2::new(note.at[0], note.at[1]), turn: Turn::of(note.rotation) }
    }

    fn level(self) -> bool {
        self.turn == Turn::default()
    }

    /// A point on them, on paper.
    fn on(self, p: Vec2) -> Vec2 {
        if self.level() { p } else { self.place + self.turn.on(p - self.place) }
    }

    /// A point on paper, on them.
    fn back(self, p: Vec2) -> Vec2 {
        if self.level() { p } else { self.place + self.turn.back(p - self.place) }
    }
}

impl Tip {
    /// What the leader aims at, by which it takes a side of its text.
    fn aim(self) -> Vec2 {
        match self {
            Tip::At(at) => at,
            Tip::Rim { centre, .. } => centre,
        }
    }

    /// Where the leader from `from` ends: a circle seen edge on has no rim to stop on, so there it ends
    /// at the centre.
    fn end(self, from: Vec2) -> Vec2 {
        match self {
            Tip::At(at) => at,
            Tip::Rim { centre, half } => cad_geom::rim::leader_to_rim(centre, half, from).unwrap_or(centre),
        }
    }
}

/// `note`, reading `text` (its content with its fields read), at its place (from its sheet's corner,
/// or from its view's centre as its view's lines are), in lines `line_mm` wide, a leader ending at
/// each of `tips`, the ends it points at that are found: its group, and where its leaders, their
/// arrowheads and its text's box sit.
pub fn note_group(note: &Note, text: &str, tips: &[Vec2], line_mm: f64, ends: EndStyle, lettering: &PaperFonts) -> OnPaper {
    note_group_rich(note, &Rich::plain(text), tips, line_mm, ends, lettering)
}

/// [`note_group`] for styled text `rich` (its fields read): unstyled, exactly the plain text's group;
/// styled, its runs in their faces, sizes and baselines and its underlines and strikethroughs, in a
/// box that holds them, which its leaders and landings meet (#27221).
pub fn note_group_rich(note: &Note, rich: &Rich<String>, tips: &[Vec2], line_mm: f64, ends: EndStyle, lettering: &PaperFonts) -> OnPaper {
    note_group_at(note, rich, &points(tips), line_mm, ends, lettering)
}

/// [`note_group_rich`] for leaders that end at a point or on a circle's rim.
pub fn note_group_at(note: &Note, rich: &Rich<String>, tips: &[Tip], line_mm: f64, ends: EndStyle, lettering: &PaperFonts) -> OnPaper {
    SetNote::of(note, rich, lettering).group(note, tips, line_mm, ends)
}

/// Leaders' ends at `tips`.
fn points(tips: &[Vec2]) -> Vec<Tip> {
    tips.iter().copied().map(Tip::At).collect()
}

/// A note's text set at its height, wrap width and alignment, before its place puts it on paper: its
/// box can be read, and its place chosen by it, before [`SetNote::group`] draws it with its leaders.
pub(crate) struct SetNote {
    text: Text,
    /// What its styles draw beside its runs.
    strokes: Vec<RichStroke>,
    cap_mm: f64,
    /// How far under the top of its box the line it stands on is, level with its place; none beside its leader, whose
    /// place is level with the box's middle.
    line_mm: Option<f64>,
}

/// How deep the letters under a baseline reach, in capitals' heights: a line under a row of text stands clear of them.
const DESCENT_CAPS: f64 = 0.4;

impl SetNote {
    /// `note`'s text reading `rich` (its fields read): unstyled, set exactly as plain text is.
    pub(crate) fn of(note: &Note, rich: &Rich<String>, lettering: &PaperFonts) -> SetNote {
        let on_line = note.leader_text == LeaderText::OnLine && note.has_leader();
        on_line.then(|| SetNote::on_line(note, rich, lettering)).flatten().unwrap_or_else(|| SetNote::set(note, rich, None, lettering))
    }

    /// `rich` as `note` sets its text, its paragraphs lined up in a box at least `box_mm` wide.
    fn set(note: &Note, rich: &Rich<String>, box_mm: Option<f64>, lettering: &PaperFonts) -> SetNote {
        let cap_mm = note.cap_mm.unwrap_or(TEXT_MM);
        let (text, strokes) = if rich.is_unstyled() {
            (Text::set_within(Some(&rich.text()), cap_mm, note.wrap_mm, lettering, &style(note)), Vec::new())
        } else {
            Text::set_rich(rich, cap_mm, note.wrap_mm, box_mm, lettering, &style(note))
        };
        SetNote { text, strokes, cap_mm, line_mm: None }
    }

    /// `rich` with a line between what stands above it and the rest, one box round both. None with nothing to show.
    fn on_line(note: &Note, rich: &Rich<String>, lettering: &PaperFonts) -> Option<SetNote> {
        let above = above_the_line(rich);
        let part = |paragraphs: &[solidcraft_sketch::Paragraph<String>]| Rich { paragraphs: paragraphs.to_vec() };
        let parts = [part(rich.paragraphs.get(..above)?), part(rich.paragraphs.get(above..)?)];
        let mut set = parts.each_ref().map(|part| SetNote::set(note, part, None, lettering));
        if let Some(unset) = set.iter().position(|part| part.text.why.is_some() || part.text.pending) {
            return set.into_iter().nth(unset);
        }
        let width = set.iter().map(|part| part.text.half.x * 2.0).fold(0.0, f64::max);
        let share = match style(note).align {
            TextAlign::Left => 0.0,
            TextAlign::Center => 0.5,
            TextAlign::Right => 1.0,
        };
        for (part, rich) in set.iter_mut().zip(&parts) {
            // A paragraph with an alignment of its own lines up in the box round both.
            if !rich.is_unstyled() && part.text.half.x * 2.0 < width {
                *part = SetNote::set(note, rich, Some(width), lettering);
            }
            part.moved(Vec2::new((width - part.text.half.x * 2.0) * share, 0.0));
        }
        let [mut over, mut under] = set;
        let cap_mm = over.cap_mm;
        let half = |down: f64| Vec2::new(width, cap_mm + down) * 0.5;
        match (over.text.runs.is_empty(), under.text.runs.is_empty()) {
            (true, true) => None,
            (true, false) => {
                under.text.half = half(under.down());
                Some(SetNote { line_mm: Some(-GAP_MM), ..under })
            }
            (false, true) => {
                over.text.half = half(over.down());
                Some(SetNote { line_mm: Some(cap_mm + over.line_under()), ..over })
            }
            (false, false) => {
                let line = over.line_under();
                let drop = line + GAP_MM + cap_mm;
                let deepest = drop + under.down();
                under.moved(Vec2::new(0.0, -drop));
                over.text.runs.append(&mut under.text.runs);
                over.strokes.append(&mut under.strokes);
                over.text.fonts = merge_fonts([std::mem::take(&mut over.text.fonts), under.text.fonts]);
                over.text.half = half(deepest);
                Some(SetNote { line_mm: Some(cap_mm + line), ..over })
            }
        }
    }

    /// Moves its text and its strokes `by` in its box.
    fn moved(&mut self, by: Vec2) {
        for run in &mut self.text.runs {
            run.origin += by;
        }
        for stroke in &mut self.strokes {
            (stroke.a, stroke.b) = (stroke.a + by, stroke.b + by);
        }
    }

    /// How far its box reaches under its first baseline.
    fn down(&self) -> f64 {
        self.text.half.y * 2.0 - self.cap_mm
    }

    /// How far under its first baseline a line under it stands, clear of its lowest letters.
    fn line_under(&self) -> f64 {
        let foot = |run: &TextRun| cap_of(run, &self.text.fonts).unwrap_or(self.cap_mm) * DESCENT_CAPS - run.origin.y;
        self.text.runs.iter().map(foot).fold(self.down() + GAP_MM, f64::max)
    }

    /// The middle of its box at `note`'s place by its alignment, on the note's own [`Axes`]: the box starts at the place for left, is centred on
    /// it, or ends at it for right, and stands level with it by its middle or by the line it is on. The one rule the
    /// group, its leaders and [`text_box`] share.
    fn centre(&self, note: &Note) -> Vec2 {
        let half = self.text.half;
        let reach = match note.align {
            Some(HAlign::Left) => half.x,
            Some(HAlign::Centre) | None => 0.0,
            Some(HAlign::Right) => -half.x,
        };
        Vec2::new(note.at[0] + reach, note.at[1] + self.line_mm.map_or(0.0, |line| line - half.y))
    }

    /// The upright box round its text at `note`'s place by its alignment (from its sheet's corner, or from its
    /// view's centre). None while it isn't set.
    pub(crate) fn text_box(&self, note: &Note) -> Option<Aabb2> {
        if self.text.runs.is_empty() {
            return None;
        }
        let axes = Axes::of(note);
        Some(crate::drawing_dimension_paper::text_box(axes.on(self.centre(note)), axes.turn.on(Vec2::X), self.text.half).into_iter().collect())
    }

    /// The box its text takes at `note`'s place, on paper turned back by the note's rotation about the
    /// origin, where its lines are level: what a drag of a side reads widths and sides in, whatever its
    /// place. None while it isn't set.
    pub(crate) fn level_box(&self, note: &Note) -> Option<Aabb2> {
        if self.text.runs.is_empty() {
            return None;
        }
        let axes = Axes::of(note);
        let centre = axes.turn.back(axes.on(self.centre(note)));
        Some(Aabb2 { min: centre - self.text.half, max: centre + self.text.half })
    }

    /// Its group at `note`'s place, with a leader to each of `tips`.
    pub(crate) fn group(self, note: &Note, tips: &[Tip], line_mm: f64, ends: EndStyle) -> OnPaper {
        let axes = Axes::of(note);
        let centre = self.centre(note);
        let SetNote { text, strokes, cap_mm, line_mm: on_line } = self;
        // A note is its text: one whose text can't be set draws nothing, leaders included, and says why,
        // so the scene leaves it out rather than drawing an empty note.
        if text.why.is_some() {
            let group = Group { object: note.id, kind: ObjectKind::Note, items: Vec::new() };
            return OnPaper { group, fonts: Vec::new(), why: text.why, pending: false, layout: Layout::default() };
        }
        // The text's box stands from its place by the alignment, level with it or turned about it; its
        // leaders, its landings and its group are laid out from the box, on the note's own axes.
        let mut why = text.why;
        let (mut items, mut layout) = (Vec::new(), Layout::default());
        let mut side = match on_line {
            Some(_) => Beside::Line { across: across(&text.runs, (centre - text.half).x), y: note.at[1], drawn: None },
            None => Beside::Landing { centre, half: text.half, landed: [false; 2] },
        };
        for tip in tips {
            let Some((tip, drawn)) = side.leader(*tip, axes, line_mm, ends) else {
                why = why.or_else(|| Some("its leader ends too near its text to draw".to_string()));
                continue;
            };
            let points = leader_points(tip, &drawn);
            // Its arrowhead points at its tip from the next point, as the arrowhead is placed.
            layout.arrows.extend(points.get(1).and_then(|next| leader::arrow_direction(tip, *next)).map(|dir| (tip, dir)));
            layout.lines.push((LineRole::Leader, points));
            items.extend(drawn);
        }
        let (middle, dir) = (axes.on(centre), axes.turn.on(Vec2::X));
        if !text.runs.is_empty() {
            layout.text_boxes.push(crate::drawing_dimension_paper::text_box(middle, dir, text.half));
        }
        items.extend(placed(text.runs, text.half, cap_mm, middle, dir));
        // Its strokes, placed as its runs are ([`placed`]): from the box's start, its first baseline
        // `cap_mm` below the box's top.
        let start = centre - Vec2::new(text.half.x, cap_mm - text.half.y);
        items.extend(strokes.into_iter().map(|stroke| Item::Rule {
            a: axes.on(start + stroke.a),
            b: axes.on(start + stroke.b),
            width_mm: stroke.width,
            ink: stroke.colour,
        }));
        OnPaper { group: Group { object: note.id, kind: ObjectKind::Note, items }, fonts: text.fonts, why, pending: text.pending, layout }
    }
}

/// How far across the paper `runs` reach, in a box whose left is at `left`: the length of the line under them.
fn across(runs: &[TextRun], left: f64) -> [f64; 2] {
    let ends = runs.iter().map(|run| [run.origin.x, run.origin.x + run.reach()]);
    ends.reduce(|[a, b], [c, d]| [a.min(c), b.max(d)]).unwrap_or_default().map(|x| left + x)
}

/// Where the ends `note` of `d`, read as `r`, points at that are found are on paper through `frame`
/// (centred on its view): its anchor's, then its branches', in order. A hardware callout on a flat
/// pattern view ends first on its hole's centre in the flat, and a callout's leader on its hole's rim. A
/// note's leaders end there, on the sheet and in its layout; `cmd` names the command that asks.
pub fn note_tips(s: &crate::Session, d: &Drawing, note: &Note, r: &Resolved, frame: &ViewFrame, cmd: &str) -> Vec<Tip> {
    let on_paper = |end: &End| {
        let at = frame.to_paper(end.point?);
        Some(match end.rim {
            Some([centre, u, v]) => {
                let paper = frame.to_paper(centre);
                Tip::Rim { centre: paper, half: [u, v].map(|half| frame.to_paper(centre + half) - paper) }
            }
            None => Tip::At(at),
        })
    };
    let mut tips: Vec<Tip> = std::iter::once(&r.anchor).chain(&r.branches).filter_map(on_paper).collect();
    if r.anchor.status == Status::Ok
        && let Some(at) = crate::drawing_hardware_callout::flat_tip(s, d, note, cmd)
    {
        tips.insert(0, Tip::At(frame.paper_map().apply(at)));
    }
    tips
}

/// A leader's points as `items` ([`Leader::items`]) draw its line, its landing's end included, from
/// `tip`, where its arrowhead points, rather than the arrowhead's base, where the line starts.
fn leader_points(tip: Vec2, items: &[Item]) -> Vec<Vec2> {
    let line = items.iter().find_map(|item| if let Item::Stroke { path, .. } = item { Some(path) } else { None });
    std::iter::once(tip).chain(line.into_iter().flatten().map(|seg| seg.end())).collect()
}

/// How `note`'s lines stand in its box: by its alignment, or from the box's left edge for a note with none.
fn style(note: &Note) -> TextStyle {
    let align = match note.align {
        Some(HAlign::Centre) => TextAlign::Center,
        Some(HAlign::Right) => TextAlign::Right,
        Some(HAlign::Left) | None => TextAlign::Left,
    };
    TextStyle { align, breaks: note.line_breaks, ..TextStyle::default() }
}

/// The height of a view label's capitals for ISO drawings: the ISO 3098-2 height after a
/// dimension's (at least 3.5 mm).
pub(crate) const ISO_LABEL_MM: f64 = 5.0;
/// The height of a view or section label's capitals for ASME drawings (ASME Y14.2-2014 Table 1:
/// at least 6 mm / 0.24 in on every sheet size).
pub(crate) const ASME_LABEL_MM: f64 = 6.0;

/// The capital height of a view or detail label for `standard`.
pub(crate) fn label_cap_mm(standard: solidcraft_geom::gdt::Standard) -> f64 {
    match standard {
        solidcraft_geom::gdt::Standard::Iso1101_2017Iso5459_2024 => ISO_LABEL_MM,
        solidcraft_geom::gdt::Standard::AsmeY14_5_2018 => ASME_LABEL_MM,
    }
}

/// View `view`'s label reading `text` (#13044), set as a note's text is, its capitals `cap_mm`
/// high, centred on the origin for the scene to place by its view: its group, and half its size.
pub fn label_group(view: u64, text: &str, cap_mm: f64, lettering: &PaperFonts) -> (OnPaper, Vec2) {
    let text = Text::set(Some(text), cap_mm, lettering, &TextStyle::default());
    let items = placed(text.runs, text.half, cap_mm, Vec2::ZERO, Vec2::X).collect();
    let group = Group { object: view, kind: ObjectKind::ViewLabel, items };
    (OnPaper { group, fonts: text.fonts, why: text.why, pending: text.pending, layout: Layout::default() }, text.half)
}

/// What `note`'s fields are read from, each as a sheet reads it ([`crate::title_block_text`]): its
/// whole content, as few parts as say it, when it has no style; else each run's content alone, in
/// order. [`note_text`] makes its text from what each says.
pub fn note_contents(note: &Note) -> Vec<Content> {
    if note.content.is_unstyled() {
        return vec![note.content.joined()];
    }
    note.content.rich().paragraphs.iter().flat_map(|p| p.runs.iter().map(|run| Content(vec![run.content.clone()]))).collect()
}

/// `note`'s text, from `read`, what each of its [`note_contents`] says on its sheet: unstyled, the
/// plain text a line a paragraph, as plain notes were always set; styled, each run saying what its
/// content says in its own style, a line break in what a field says starting the next paragraph in
/// the same paragraph style. A content `read` doesn't reach says nothing.
pub fn note_text(note: &Note, read: Vec<String>) -> Rich<String> {
    let mut read = read.into_iter();
    if note.content.is_unstyled() {
        return Rich::plain(&read.next().unwrap_or_default());
    }
    let Ok(said) = note.content.said(|_| Ok::<_, std::convert::Infallible>(read.next().unwrap_or_default()));
    said
}

/// The box `note`'s text, reading `text`, takes at its place by its alignment (from its sheet's corner, or from
/// its view's centre), set in `lettering` as [`note_group`] sets it; None while it isn't set.
pub fn text_box(note: &Note, text: &Rich<String>, lettering: &PaperFonts) -> Option<Aabb2> {
    SetNote::of(note, text, lettering).text_box(note)
}

/// What a note's leaders end on, on the note's own [`Axes`], and what the ones drawn so far drew of it.
enum Beside {
    /// Its text's box, `half` in size round `centre`: a landing on each side a leader comes from (`landed`, left then
    /// right).
    Landing { centre: Vec2, half: Vec2, landed: [bool; 2] },
    /// The line its text stands on, at `y` as far `across` as its text; `drawn`: from where to where it is.
    Line { across: [f64; 2], y: f64, drawn: Option<[f64; 2]> },
}

impl Beside {
    /// A leader from `tip`, with where its tip is; none when it is too short for its arrowhead. From beside the text it
    /// turns a landing's length before it, from over or under it, where a landing would run back through it, at the
    /// nearer side. Beside a text, the first from a side draws the landing there, and another ends where that starts.
    /// On a line, the first goes on to the text's far side, and another ends on the line, or goes on to where it starts.
    /// The sides and the landings are the text's own: worked out on the note's `axes`, and turned with it on paper.
    fn leader(&mut self, tip: Tip, axes: Axes, line_mm: f64, ends: EndStyle) -> Option<(Vec2, Vec<Item>)> {
        let aim = axes.back(tip.aim());
        let landing = LANDING_PER_LINE_WIDTH * line_mm;
        let (middle, reach, y) = match self {
            Beside::Landing { centre, half, .. } => (centre.x, half.x, centre.y),
            Beside::Line { across: [start, end], y, .. } => ((*start + *end) * 0.5, (*end - *start) * 0.5, *y),
        };
        let beside = reach + GAP_MM;
        let (left, right) = (middle - beside, middle + beside);
        let from_left = aim.x < middle;
        let (bend, clear) = if aim.x < left - landing {
            (left - landing, true)
        } else if aim.x > right + landing {
            (right + landing, true)
        } else {
            (if from_left { left } else { right }, false)
        };
        let elbow = axes.on(Vec2::new(bend, y));
        let tip = tip.end(elbow);
        let (mut points, mut landing_mm) = (vec![tip, elbow], None);
        let mut now = None;
        match self {
            Beside::Landing { landed, .. } => landing_mm = (clear && !*landed.get(usize::from(!from_left))?).then_some(landing),
            Beside::Line { across: [start, end], drawn, .. } => {
                let [from, to] = drawn.unwrap_or(if from_left { [bend, *end] } else { [*start, bend] });
                now = Some([from.min(bend), to.max(bend)]);
                let far = match drawn {
                    None => Some(if from_left { to } else { from }),
                    Some(_) if bend < from => Some(from),
                    Some(_) => (bend > to).then_some(to),
                };
                points.extend(far.map(|x| axes.on(Vec2::new(x, y))));
            }
        }
        let lands = landing_mm.is_some();
        // [`Leader`] draws its landing level, so a turned text's is its line's last piece.
        if !axes.level() {
            points.extend(landing_mm.take().map(|mm| axes.on(Vec2::new(if from_left { bend + mm } else { bend - mm }, y))));
        }
        let items = Leader { points, landing_mm, terminator: terminator(ends, line_mm), width_mm: line_mm }.items().ok()?;
        match self {
            Beside::Landing { landed, .. } => *landed.get_mut(usize::from(!from_left))? |= lands,
            Beside::Line { drawn, .. } => *drawn = now,
        }
        Some((tip, items))
    }
}

#[cfg(test)]
#[path = "drawing_note_paper_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "drawing_note_rich_tests.rs"]
mod rich_tests;
