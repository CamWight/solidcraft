//! GD&T on a sheet (#26059): each feature control frame and datum feature of the views drawn, in
//! view-local paper millimetres as the centre marks are ([`super::marks`]), so the sheet moves them
//! with their view. The frame's and the datum box's strokes are #7362's ([`solidcraft_geom::gdt`]); the
//! leader and its arrowhead are the paper leader's ([`Leader`]).
//!
//! - A frame on an edge or a face has a leader from the nearer end of its box to what it controls,
//!   ending in a filled arrowhead. A frame on a size dimension sits by it with no leader.
//! - A datum feature has a leader from the middle of its box's lower side to a filled triangle on
//!   what it is, its base across the leader.
//! - A datum feature on a size dimension has its triangle on the dimension line, at the point of it
//!   nearest its box (#31806).
//! - A lost reference loses only the leader, dashed to where it last ended ([`Lost`]): the frame or box
//!   stays where it is, and the drawing check says why. One on a dimension that is lost keeps its own: the
//!   dimension says it for both.

use std::cell::OnceCell;
use std::collections::BTreeMap;

use solidcraft_doc::display_units::{NumberFormat, rewritten_in, unit_scale};
use solidcraft_doc::drawing::Drawing;
use solidcraft_doc::drawing::dimension::{LastSeen, Status};
use solidcraft_doc::drawing::gdt::{AxisPick, Controls, DatumFeature, FeatureFrame};
use solidcraft_feature_drawing::gdt_leader::{datum_box_point, datum_triangle, foot_on_dimension, foot_on_line};
use solidcraft_geom::Aabb2;
use solidcraft_geom::drawing_view::ViewFrame;
use solidcraft_geom::gdt::{self, DatumIdentifier, Style};
use solidcraft_geom::paper::annotate::{ArrowShape, Leader, Terminator};
use solidcraft_geom::paper::line::LineGroup;
use solidcraft_geom::paper::{Group, Item, ObjectKind};
use solidcraft_kernel::api::record::Vec2;
use solidcraft_sketch::PaperFonts;

use super::marks::{Mark, Set, view_line_group};
use crate::Session;
use crate::drawing_dimension_paper::{Layout, OnPaper, text_box};
use crate::drawing_lost::{Lost, Places, Stands, beside, points};

/// The lettering height of frames and datum boxes, in millimetres of paper: the drawing's text height
/// (D27), so a frame is 7 mm high.
pub const TEXT_HEIGHT_MM: f64 = 3.5;
/// A leader's line width: thin (ISO 128 line group 0.5).
const LEADER_MM: f64 = 0.25;
/// A frame's arrowhead: 3 mm long, its sides 20° apart.
const ARROW_MM: f64 = 3.0;
const ARROW_ANGLE: f64 = 20.0 * std::f64::consts::PI / 180.0;
/// A datum triangle's height and half its base.
const TRIANGLE_MM: f64 = 2.5;

/// A tolerance as the frame writes it: up to four decimals with no trailing zeros, a point for the
/// decimal sign, and the value it reads as.
pub fn tolerance_text(value: f64) -> gdt::Result<(String, f64)> {
    let text = format!("{value:.4}");
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text };
    let read = text.parse().map_err(|_| gdt::Invalid("a tolerance is a number"))?;
    Ok((text, read))
}

/// The frame of `characteristic` and tolerance as #7362 draws it, at its paper size with its lower-left
/// corner at the origin: for a preview, or a picker's symbol.
pub fn frame_items(frame: &gdt::Frame) -> gdt::Result<gdt::Layout> {
    frame.layout(Style { text_height_mm: TEXT_HEIGHT_MM }, tolerance_text)
}

/// [`frame_items`] with its numbers in `units`, a drawing's length unit: a tolerance and a projected
/// height are kept in millimetres, and a sheet writes them in the units its dimensions read in, and in
/// their `number` format. The sheet and the tool's preview of a frame on it both draw it so.
pub fn frame_items_in(frame: &gdt::Frame, units: &str, number: NumberFormat) -> gdt::Result<gdt::Layout> {
    let (per_mm, _) = unit_scale(units);
    frame.layout(Style { text_height_mm: TEXT_HEIGHT_MM }, |value| {
        let (text, read) = tolerance_text(value * per_mm)?;
        Ok((rewritten_in(&text, number), read))
    })
}

fn shifted(items: Vec<Item>, by: Vec2) -> Vec<Item> {
    super::moved(&Group { object: 0, kind: ObjectKind::FeatureFrame, items }, by).items
}

/// The dimension lines of each dimension drawn, by its id, in its view's paper millimetres as the
/// marks are: where a datum feature on a dimension puts its triangle.
pub(super) type DimensionLines = BTreeMap<u64, Vec<Vec<Vec2>>>;

/// Where the leader of a frame or a datum feature ends ([`leader_end`]).
struct LeaderEnd {
    /// The end on its view's paper, view-local, when it has one.
    at: Option<Vec2>,
    /// Whether what it points at is lost: `at` is then where it was last seen, or, drawn ([`lose`]), where its
    /// cross stands.
    lost: bool,
    /// How the edge it is on stands, to remember.
    places: Places,
}

impl LeaderEnd {
    /// Where its cross stands, when it is lost.
    fn lost_at(&self) -> Option<Vec2> {
        self.at.filter(|_| self.lost)
    }
}

/// Where the edge that the leader of `controls`, on `object` of `drawing`, ends on is, or, lost, was last
/// seen: the place the leader ends at, then the edge's two ends when it may end anywhere along it. With how
/// that stands, to remember. Neither for a leader that ends on no edge.
fn edge_seen(s: &Session, drawing: &Drawing, object: u64, controls: &Controls) -> (Option<LastSeen>, Places) {
    let on = controls.surface();
    let Controls::Edge { edge, along } = &on else { return (None, Places::new()) };
    let read = |along| s.doc.edge_along(&s.model, edge, along);
    // An axis whose hole or boss is no longer whole points at nothing (#35507), though its edge is found.
    let axis = matches!(controls, Controls::Axis(_)).then(|| s.doc.resolve_controls(&s.model, drawing, controls));
    let (status, found) = axis.unwrap_or_else(|| read(*along));
    let name = controls.end_named();
    if let Some(place) = found {
        let ends = along.is_none().then(|| read(Some(0.0)).1.zip(read(Some(1.0)).1)).flatten();
        let seen = LastSeen::at(std::iter::once(place).chain(ends.into_iter().flat_map(|(a, b)| [a, b])), []);
        return (Some(seen.clone()), vec![(name, Stands::Found(seen))]);
    }
    if !status.is_lost() {
        return (None, Places::new());
    }
    let last = s.dimension_values.last_place(drawing, object, &name);
    (last.clone(), vec![(name, Stands::Lost(last))])
}

/// Where the leader of `controls`, on `object` of `drawing`, ends on view `view`'s paper, view-local: on a
/// straight edge the point of it nearest `toward` (the box's centre), so the leader drops square to it; on a
/// curved edge its middle; an outline's saved place; on a dimension with `dimension` lines the point of
/// them nearest `toward`; an axis as the rim or outline it was picked by, while it is still a whole round
/// hole's or boss's; none for a dimension without them. On a lost edge, where it was last seen, read the
/// same way.
fn leader_end(
    s: &Session,
    drawing: &Drawing,
    object: u64,
    frame: &ViewFrame,
    controls: &Controls,
    toward: Vec2,
    dimension: Option<&[Vec<Vec2>]>,
) -> LeaderEnd {
    let status = || s.doc.resolve_controls(&s.model, drawing, controls).0;
    let gone = || status().is_lost();
    let (seen, places) = edge_seen(s, drawing, object, controls);
    let (at, lost) = match controls {
        Controls::Face { end, .. } => (Some(Vec2::new(end[0], end[1])), gone()),
        Controls::Dimension(_) => (dimension.and_then(|lines| foot_on_dimension(lines, toward)), gone()),
        Controls::Axis(AxisPick::Face { end, .. }) => {
            let status = status();
            let lost = status.is_lost();
            ((lost || matches!(status, Status::Ok)).then(|| Vec2::new(end[0], end[1])), lost)
        }
        Controls::Edge { .. } | Controls::Axis(AxisPick::Edge { .. }) => {
            let on: Vec<Vec2> = seen.iter().flat_map(points).map(|p| frame.to_paper(p)).collect();
            let at = match on.as_slice() {
                // Kept off the edge's very ends, where it would read as pointing at the next face.
                &[middle, a, b] => Some(foot_on_line(a, b, middle, toward, 0.05).unwrap_or(middle)),
                others => others.first().copied(),
            };
            (at, places.iter().any(|(_, stands)| matches!(stands, Stands::Lost(_))))
        }
    };
    LeaderEnd { at, lost, places }
}

/// `items`, a frame or a datum box in `block` on a view centred at `at`, with what it draws for its lost `leader`:
/// a line from where it last ended to the box, when that is known. With the leader, which ends at its cross.
fn lose(object: u64, items: Vec<Item>, block: Aabb2, leader: LeaderEnd, at: Vec2, group: LineGroup, lettering: &PaperFonts) -> (OnPaper, LeaderEnd) {
    let mut on = on_paper(object, ObjectKind::Lost, items);
    let last = leader.at.map(|end| end + at);
    let end = last.unwrap_or_else(|| beside(block));
    let lines = last.map(|end| vec![end, nearest_side(block.min, block.max, end)]).into_iter().collect();
    Lost { block, lines, crosses: vec![end], group, lettering, cap_mm: TEXT_HEIGHT_MM }.draw(&mut on, true);
    (on, LeaderEnd { at: Some(end - at), ..leader })
}

/// The point of the box `min`..`max` nearest `to`, on its outline: where a leader leaves it.
pub(super) fn nearest_side(min: Vec2, max: Vec2, to: Vec2) -> Vec2 {
    let middle_y = (min.y + max.y) / 2.0;
    if to.x < min.x {
        Vec2::new(min.x, middle_y)
    } else if to.x > max.x {
        Vec2::new(max.x, middle_y)
    } else if to.y < min.y {
        Vec2::new(to.x.clamp(min.x, max.x), min.y)
    } else {
        Vec2::new(to.x.clamp(min.x, max.x), max.y)
    }
}

/// The length unit and the number format `drawing`'s sheets write their numbers in.
fn written_in<'a>(s: &'a Session, drawing: &'a Drawing) -> (&'a str, NumberFormat) {
    let units = s.doc.drawing_units(drawing);
    (units, drawing.dimension_number_format(units))
}

/// Frame `f` laid out in `standard` with its numbers in `units`, and its box's lower-left corner on a
/// view centred at `at`: where [`groups`] draws it and [`text_boxes`] reads its box.
fn placed_frame(
    f: &FeatureFrame,
    standard: gdt::Standard,
    (units, number): (&str, NumberFormat),
    at: Vec2,
) -> std::result::Result<(gdt::Layout, Vec2), String> {
    // The drawing's rules, an axis's included, before the frame's own.
    f.check(standard)?;
    let layout = frame_items_in(&f.frame(standard), units, number).map_err(|e| e.0.to_owned())?;
    Ok((layout, Vec2::new(f.at[0], f.at[1]) + at))
}

/// Datum feature `d` laid out in `standard`, and its box's lower-left corner on a view centred at
/// `at` (its own `at` is the middle of the box's lower side), as [`placed_frame`] places a frame.
fn placed_datum(d: &DatumFeature, standard: gdt::Standard, at: Vec2) -> std::result::Result<(gdt::Layout, Vec2), String> {
    let label = DatumIdentifier { standard, letters: d.letters.clone() };
    let layout = label.layout(Style { text_height_mm: TEXT_HEIGHT_MM }).map_err(|e| e.0.to_owned())?;
    let foot = Vec2::new(d.at[0], d.at[1]) + at;
    let corner = foot - Vec2::new(layout.size_mm.x / 2.0, 0.0);
    Ok((layout, corner))
}

/// The box of every frame and datum feature in the views of `frames` that lays out, each with its
/// kind, as [`crate::drawing_dimension_paper::Layout::text_boxes`] has a text's: what a centre style
/// that breaks at text breaks centre marks and lines at. Their leaders are left out.
pub(super) fn text_boxes(s: &Session, drawing: &Drawing, frames: &BTreeMap<u64, (ViewFrame, Vec2)>) -> Vec<(ObjectKind, [Vec2; 4])> {
    let standard = drawing.gdt_standard_in_use();
    let written = written_in(s, drawing);
    let at = |view: u64| frames.get(&view).map(|(_, at)| *at);
    let feature_frames =
        drawing.feature_frames.iter().filter_map(|f| Some((ObjectKind::FeatureFrame, placed_frame(f, standard, written, at(f.view)?).ok()?)));
    let datums = drawing.datum_features.iter().filter_map(|d| Some((ObjectKind::DatumFeature, placed_datum(d, standard, at(d.view)?).ok()?)));
    let half = |layout: &gdt::Layout| layout.size_mm * 0.5;
    feature_frames.chain(datums).map(|(kind, (layout, corner))| (kind, text_box(corner + half(&layout), Vec2::X, half(&layout)))).collect()
}

/// Every frame and datum feature in the views of `frames`, by kind then id. A lost one's word waits for a
/// font to fall back to when `wait` is set.
pub(super) fn groups(
    s: &Session,
    drawing: &Drawing,
    frames: &BTreeMap<u64, (ViewFrame, Vec2)>,
    dimensions: &DimensionLines,
    wait: bool,
) -> Vec<Mark> {
    let standard = drawing.gdt_standard_in_use();
    let written = written_in(s, drawing);
    let lettering = OnceCell::new();
    let lettering = || lettering.get_or_init(|| PaperFonts::new(&drawing.font, &drawing.language, wait));
    let mut out = Vec::new();
    for f in drawing.feature_frames.iter().filter(|f| frames.contains_key(&f.view)) {
        let Some((view, at)) = frames.get(&f.view) else { continue };
        let result = (|| -> std::result::Result<(OnPaper, LeaderEnd), String> {
            let (layout, corner) = placed_frame(f, standard, written, *at)?;
            let block = Aabb2 { min: corner, max: corner + layout.size_mm };
            let mut items = shifted(layout.items, corner);
            let leader = leader_end(s, drawing, f.id, view, &f.controls, corner + layout.size_mm * 0.5 - *at, None);
            if leader.lost {
                return Ok(lose(f.id, items, block, leader, *at, view_line_group(drawing, f.view), lettering()));
            }
            let line = leader.at.map(|p| p + *at).map(|end| [end, nearest_side(block.min, block.max, end)]);
            if let Some([end, start]) = line {
                let terminator = Terminator::Arrow { shape: ArrowShape::Filled, length_mm: ARROW_MM, angle: ARROW_ANGLE };
                // A frame on top of what it controls takes no leader: one shorter than its arrowhead is refused.
                if let Ok(strokes) = (Leader { points: vec![end, start], landing_mm: None, terminator, width_mm: LEADER_MM }).items() {
                    items.extend(strokes);
                }
            }
            Ok((on_paper(f.id, ObjectKind::FeatureFrame, items), leader))
        })();
        out.push(mark(f.id, f.view, ObjectKind::FeatureFrame, result));
    }
    for d in drawing.datum_features.iter().filter(|d| frames.contains_key(&d.view)) {
        let Some((view, at)) = frames.get(&d.view) else { continue };
        let result = (|| -> std::result::Result<(OnPaper, LeaderEnd), String> {
            let (layout, corner) = placed_datum(d, standard, *at)?;
            let block = Aabb2 { min: corner, max: corner + layout.size_mm };
            let mut items = shifted(layout.items, corner);
            let lines = d.controls.dimension().and_then(|id| dimensions.get(&id)).map(Vec::as_slice);
            let leader = leader_end(s, drawing, d.id, view, &d.controls, corner + layout.size_mm * 0.5 - *at, lines);
            if leader.lost {
                return Ok(lose(d.id, items, block, leader, *at, view_line_group(drawing, d.view), lettering()));
            }
            let line = leader.at.map(|p| p + *at).map(|end| [end, nearest_side(block.min, block.max, end)]);
            if let Some([end, side]) = line {
                let start = datum_box_point(block.min, block.max, end, side, TRIANGLE_MM);
                items.extend(datum_triangle(end, start, TRIANGLE_MM, LEADER_MM).into_iter().flatten());
            }
            Ok((on_paper(d.id, ObjectKind::DatumFeature, items), leader))
        })();
        out.push(mark(d.id, d.view, ObjectKind::DatumFeature, result));
    }
    out
}

/// `items` of `object` as a group on paper, with no text set in it yet.
pub(super) fn on_paper(object: u64, kind: ObjectKind, items: Vec<Item>) -> OnPaper {
    OnPaper { group: Group { object, kind, items }, lost: None, fonts: Vec::new(), why: None, pending: false, layout: Layout::default() }
}

fn mark(object: u64, view: u64, kind: ObjectKind, result: std::result::Result<(OnPaper, LeaderEnd), String>) -> Mark {
    match result {
        Ok((on, leader)) => {
            let set = Set { fonts: on.fonts, pending: on.pending, lost_end: leader.lost_at(), places: leader.places };
            Mark { object, view, kind, group: Some(on.group), why: None, set }
        }
        Err(why) => Mark { object, view, kind, group: None, why: Some(why), set: Set::default() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tolerance_is_written_with_no_trailing_zeros() {
        assert_eq!(tolerance_text(0.05).unwrap(), ("0.05".into(), 0.05));
        assert_eq!(tolerance_text(1.0).unwrap(), ("1".into(), 1.0));
        assert_eq!(tolerance_text(0.0).unwrap(), ("0".into(), 0.0));
        assert_eq!(tolerance_text(0.00001).unwrap().1, 0.0, "below the fourth decimal it reads as 0, which the frame refuses");
    }

    #[test]
    fn a_leader_leaves_the_side_nearest_its_end() {
        let (min, max) = (Vec2::new(0.0, 0.0), Vec2::new(20.0, 7.0));
        assert_eq!(nearest_side(min, max, Vec2::new(-10.0, 0.0)), Vec2::new(0.0, 3.5));
        assert_eq!(nearest_side(min, max, Vec2::new(30.0, 50.0)), Vec2::new(20.0, 3.5));
        assert_eq!(nearest_side(min, max, Vec2::new(5.0, -9.0)), Vec2::new(5.0, 0.0));
        assert_eq!(nearest_side(min, max, Vec2::new(5.0, 9.0)), Vec2::new(5.0, 7.0));
    }
}
