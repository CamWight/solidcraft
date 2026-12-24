//! A section view's cutting line, gripped on its parent (#32740). Selected alone, the section shows a
//! square at each end of its line and at each corner, a diamond at the middle of each leg, a dot on
//! each arrow and at its tip, and a see-through dot on each letter. An end of a full line goes where it
//! is dragged (Shift keeps the line along a paper axis, as the Section View tool's second click does),
//! and dragged past the other end it leaves the section looking the way it did; an end of a half or
//! offset line slides along its own leg. A corner slides both its legs and a leg's diamond slides that
//! leg square to itself, so every corner stays square. A drag on the line itself moves the whole line,
//! and an arrow dragged across the line, or double-clicked, flips the section to look the other way.
//! The line is moved on the sheet and taken back to the parent's plane through the very map it was drawn with
//! ([`CutState`]); a line the drawing's rule refuses ([`CuttingLine::new`]) shows in the error colour
//! with the rule's words and is never sent. Release sends one `drawing.view.edit` of the line (one
//! undo step); the section keeps its letter and its place. A note, a dimension's text or anything else
//! with text that lies over the line or an arrow is on top there: a click, a drag and a double-click on
//! it are its own ([`CutState::covered_at`]). A handle keeps its press, as it is drawn over them all.
//!
//! A letter goes where it is dragged, and an arrow's tip dragged along the arrow sets the length of
//! both arrows. Those two are the section's label's (#36886), so their release changes the label and
//! never the line: nothing is cut again. The tip dragged across the line flips the section, as the
//! arrow's own dot does: on a short arrow the two are too close together to choose between.
//!
//! An end, a corner, or the place where a leg or the line itself is held snaps to what the Section View
//! tool's points snap to ([`GripSet::snaps`]).
use cad_values::Vec2;
use egui::{Color32, CursorIcon, Modifiers, Pos2, Stroke, StrokeKind};
use serde_json::{Value, json};
use solidcraft_engine::doc::drawing::cutting_line::{ArrowSide, CuttingLine, SectionKind};
use solidcraft_engine::doc::drawing::view::{CUT_ARROW_LENGTH_MM, ViewKind, check_line_look, flipped_letter};
use solidcraft_engine::drawing_scene::CutState;
use solidcraft_engine::drawing_view::not_cut_yet_kind;
use solidcraft_engine::geom::prelude::*;
use solidcraft_theme::Tokens;

use super::grips::{GRAB_PX, GripSet, Handle, Look, Sheet, Snaps};
use super::{HOVER_BAND, OnScreen};
use crate::SolveApp;
use crate::drawing_workspace::{kinds, section};

/// A section's cutting line as its grips have it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Cut {
    /// The line as the sheet draws it now, and the map it was drawn through.
    drawn: CutState,
    /// Its points on the sheet, as the grips have moved them.
    points: Vec<Vec2>,
    /// The side its arrows are on, as a flip leaves it.
    arrows: ArrowSide,
    /// Its arrows' length and how far its letters are moved, as the grips have them ([`CutState`]).
    arrow_length_mm: f64,
    letters: [Vec2; 2],
}

/// What a press on the line takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Grip {
    /// The first or last point.
    End(usize),
    /// A point between.
    Corner(usize),
    /// The segment from point `i` to point `i + 1`, slid square to itself.
    Leg(usize),
    /// The whole line, moved.
    Whole,
    /// An arrow, dragged across the line to flip it.
    Arrow,
    /// The tip of the first or last end's arrow, dragged along it to set both arrows' length, or across
    /// the line to flip it.
    Tip(usize),
    /// The letter at the first or last end.
    Letter(usize),
}

impl Cut {
    /// Section view `view`'s line as `sheet` draws it. None while the section or its parent is drawn
    /// out of date, or the drawn line is no longer the section's: grips on an old drawing would send
    /// a line read through an old map.
    pub(super) fn of(sheet: Sheet, view: u64) -> Option<Cut> {
        let drawn = sheet.cuts.iter().find(|cut| cut.view == view)?;
        let ViewKind::Section { line, .. } = &sheet.drawing.view(view)?.kind else { return None };
        if sheet.stale.contains(&view) || sheet.stale.contains(&drawn.parent) || *line != drawn.line {
            return None;
        }
        Some(Cut::drawn(drawn.clone()))
    }

    /// The line as the sheet draws it, nothing moved yet.
    fn drawn(drawn: CutState) -> Cut {
        let (arrow_length_mm, letters) = (drawn.arrow_length_mm, drawn.letters);
        Cut { points: drawn.points_mm(), arrows: drawn.line.arrows(), arrow_length_mm, letters, drawn }
    }

    /// The line on the parent's plane, or why the drawing would refuse it: the rule
    /// `drawing.view.edit`'s `line` is checked by.
    fn line(&self) -> Result<CuttingLine, String> {
        let kind = self.drawn.line.kind();
        if let Some(why) = not_cut_yet_kind(kind) {
            return Err(why.to_owned());
        }
        let plane = self.points.iter().map(|p| self.drawn.to_plane(*p)).collect();
        CuttingLine::new(kind, plane, self.arrows).map_err(|e| e.to_string())
    }

    /// The line, its arrows and its letters where the sheet would draw them as the grips have them now.
    /// None for a line the drawing refuses.
    fn now(&self) -> Option<CutState> {
        let line = self.line().ok()?;
        let mut now = CutState { line, arrow_length_mm: self.arrow_length_mm, letters: self.letters, ..self.drawn.clone() };
        // The drawing takes the letters of a flipped line to its other side with the arrows.
        if let (Some(was), Some(way)) = (self.drawn.arrows_way(), now.arrows_way())
            && (was + way).len() < 1e-9
        {
            now.letters = now.letters.map(|by| flipped_letter(by, way));
        }
        Some(now)
    }

    /// What of the label the grips have changed, as `drawing.view.edit` takes it, or why the drawing
    /// would refuse it. Letters back in their usual place save none.
    fn label(&self) -> Result<Option<Value>, String> {
        if self.letters != self.drawn.letters {
            let letters = (self.letters != [Vec2::ZERO; 2]).then(|| self.letters.map(<[f64; 2]>::from));
            check_line_look(None, letters).map_err(|e| e.to_string())?;
            return Ok(Some(json!({"line_letters": letters})));
        }
        Ok((self.arrow_length_mm != self.drawn.arrow_length_mm).then(|| json!({"arrow_length_mm": self.arrow_length_mm})))
    }

    /// Whether the grips have made a part of the line shorter on the sheet than the Section View tool
    /// draws one ([`section::LEAST_MM`]): an end dropped a hair off the other leaves a line nobody can
    /// see or take hold of. A part drawn shorter than that already may still be moved or made longer;
    /// the last 1e-9 mm is a move's rounding.
    fn too_short(&self) -> bool {
        let drawn = self.drawn.points_mm();
        self.points.windows(2).zip(drawn.windows(2)).any(|(now, was)| {
            let length = now[0].dist(now[1]);
            length < section::LEAST_MM && length < was[0].dist(was[1]) - 1e-9
        })
    }

    /// The same section with line `line` on the parent's plane.
    fn with(&self, line: &CuttingLine) -> Cut {
        Cut { points: line.points().iter().map(|p| self.drawn.to_sheet(*p)).collect(), arrows: line.arrows(), ..self.clone() }
    }

    /// The point `i` moved by `by`, if there is one.
    fn shift(&mut self, i: usize, by: Vec2) {
        if let Some(p) = self.points.get_mut(i) {
            *p += by;
        }
    }

    /// The part of `by` square to leg `i`: how far the leg slides. Nothing for a leg with no length.
    fn across(&self, i: usize, by: Vec2) -> Vec2 {
        match (self.points.get(i), self.points.get(i + 1)) {
            (Some(a), Some(b)) => cad_geom::vec_geom::split_along(by, *a, *b).map_or(Vec2::ZERO, |(_, across)| across),
            _ => Vec2::ZERO,
        }
    }

    /// Whether a full line now runs back the way the drawn one ran: an end dragged past the other. The
    /// arrows' side is told by the way the line runs, so it changes with it. Within 45 degrees of straight
    /// back, so an end swung round the other takes its arrows round with it first.
    fn turned_back(&self) -> bool {
        let way = |points: &[Vec2]| Some(*points.last()? - *points.first()?);
        let (Some(was), Some(now)) = (way(&self.drawn.points_mm()), way(&self.points)) else { return false };
        cad_geom::affine::direction_cosine([was.x, was.y, 0.0], [now.x, now.y, 0.0]).is_some_and(|c| c < -std::f64::consts::FRAC_1_SQRT_2)
    }

    /// Whether `p` on the sheet is on the other side of the line's first segment from its arrows.
    fn across_from_arrows(&self, p: Vec2) -> bool {
        let (Some(a), Some(b)) = (self.points.first(), self.points.get(1)) else { return false };
        let (d, q) = (*b - *a, p - *a);
        // The exact sign of the cross product: left of the walk from a to b is positive.
        let side = cad_geom::exact::diff_products_sign(d.x, q.y, d.y, q.x);
        match self.arrows {
            ArrowSide::Left => side == Some(-1),
            ArrowSide::Right => side == Some(1),
        }
    }
}

impl GripSet for Cut {
    type Grip = Grip;

    fn command(&self) -> &'static str {
        "drawing.view.edit"
    }

    fn object(&self) -> u64 {
        self.drawn.view
    }

    /// Each letter, each arrow's tip, each end, each corner, each leg's middle (none on a leg too short
    /// on screen to hold it apart from its ends), then each arrow's middle: of handles as near the
    /// pointer as each other, a press takes the first ([`super::grips::grip_at`]).
    fn handles(&self, at: OnScreen) -> Vec<Handle<Grip>> {
        // The arrows and letters where the sheet would draw them on the line as it is now; a line the
        // drawing refuses has none.
        let now = self.now();
        let arrows = now.as_ref().map(CutState::arrows_mm).unwrap_or_default();
        let letters = now.as_ref().map(CutState::letters_mm).unwrap_or_default();
        let mut handles: Vec<Handle<Grip>> = letters
            .iter()
            .enumerate()
            .map(|(k, letter)| Handle { grip: Grip::Letter(k), at: letter.center(), look: Look::Clear, name: format!("cut_letter_{k}") })
            .collect();
        let tip = |(k, (_, tip)): (usize, &(Vec2, Vec2))| Handle { grip: Grip::Tip(k), at: *tip, look: Look::Round, name: format!("cut_tip_{k}") };
        handles.extend(arrows.iter().enumerate().map(tip));
        let last = self.points.len().saturating_sub(1);
        let point = |i: usize, grip: Grip, name: &str| {
            self.points.get(i).map(|p| Handle { grip, at: *p, look: Look::Square, name: format!("cut_{name}_{i}") })
        };
        handles.extend([0, last].into_iter().filter_map(|i| point(i, Grip::End(i), "end")));
        handles.extend((1..last).filter_map(|i| point(i, Grip::Corner(i), "corner")));
        for (i, pair) in self.points.windows(2).enumerate() {
            if pair[0].dist(pair[1]) * at.scale >= 3.0 * f64::from(GRAB_PX) {
                handles.push(Handle { grip: Grip::Leg(i), at: pair[0].lerp(pair[1], 0.5), look: Look::Diamond, name: format!("cut_leg_{i}") });
            }
        }
        for (i, (base, tip)) in arrows.iter().enumerate() {
            handles.push(Handle { grip: Grip::Arrow, at: base.lerp(*tip, 0.5), look: Look::Round, name: format!("cut_arrow_{i}") });
        }
        handles
    }

    /// A press anywhere in a letter's box takes the letter, else one on the line or on an arrow's shaft
    /// takes the whole line.
    fn off_handle(&self, at: OnScreen, screen: Pos2) -> Option<Grip> {
        let p = at.paper(screen);
        if self.drawn.covered_at(p) {
            return None;
        }
        let now = self.now();
        if let Some(k) = now.as_ref().and_then(|now| now.letters_mm().iter().position(|letter| letter.contains(p))) {
            return Some(Grip::Letter(k));
        }
        let strokes = now.map_or_else(|| vec![self.points.clone()], |now| now.strokes_mm());
        let near = cad_geom::vec_geom::nearest_on_polylines(&strokes, p)?;
        (near.dist(p) <= HOVER_BAND / at.scale).then_some(Grip::Whole)
    }

    /// An end or a corner itself; the place of a leg, or of the whole line, that was pressed, so the line
    /// goes through what it lands on. A full line's end is guided by the other end's paths too, and with
    /// Shift it keeps to a paper axis in place of the snaps, as the tool's second click does.
    fn snaps(&self, grip: Grip, press: Vec2, held: Modifiers) -> Option<Snaps> {
        let full = self.drawn.line.kind() == SectionKind::Full;
        let place = |run: &[Vec2]| cad_geom::vec_geom::nearest_on_polylines(&[run.to_vec()], press);
        let (at, from) = match grip {
            Grip::End(_) if full && held.shift => return None,
            Grip::End(i) if full => (*self.points.get(i)?, if i == 0 { self.points.last() } else { self.points.first() }),
            Grip::End(i) | Grip::Corner(i) => (*self.points.get(i)?, None),
            Grip::Leg(i) => (place(self.points.windows(2).nth(i)?)?, None),
            Grip::Whole => (place(&self.points)?, None),
            Grip::Arrow | Grip::Tip(_) | Grip::Letter(_) => return None,
        };
        Some(Snaps { view: self.drawn.parent, at, from: from.copied() })
    }

    fn reshape(&self, grip: Grip, press: Vec2, by: Vec2, held: Modifiers) -> Cut {
        let mut cut = self.clone();
        let last = self.points.len().saturating_sub(1);
        match grip {
            Grip::Whole => cut.points.iter_mut().for_each(|p| *p += by),
            Grip::Leg(i) => {
                let slide = self.across(i, by);
                cut.shift(i, slide);
                cut.shift(i + 1, slide);
            }
            // Both legs slide: the corner follows the pointer and each far end slides with its leg.
            Grip::Corner(i) => {
                let Some(prev) = i.checked_sub(1) else { return cut };
                let (before, after) = (self.across(prev, by), self.across(i, by));
                cut.shift(prev, before);
                cut.shift(i, before + after);
                cut.shift(i + 1, after);
            }
            // A full line's end goes where it is dragged; Shift keeps the line along a paper axis.
            Grip::End(i) if self.drawn.line.kind() == SectionKind::Full => {
                let other = if i == 0 { last } else { 0 };
                if let (Some(end), Some(other)) = (self.points.get(i), self.points.get(other)) {
                    let to = section::end_at(*other, *end + by, held.shift);
                    cut.shift(i, to - *end);
                }
                if cut.turned_back() {
                    cut.arrows = cut.arrows.other();
                }
            }
            // A square kind's end slides along its own leg, so its corner stays square.
            Grip::End(i) => {
                let next = if i == 0 { 1 } else { i.saturating_sub(1) };
                if let (Some(end), Some(next)) = (self.points.get(i), self.points.get(next)) {
                    let slide = cad_geom::vec_geom::split_along(by, *end, *next).map_or(Vec2::ZERO, |(along, _)| along);
                    cut.shift(i, slide);
                }
            }
            // Across the line, the section looks the other way; back again, it is as it was.
            Grip::Arrow | Grip::Tip(_) if self.across_from_arrows(press + by) => {
                if let Ok(flipped) = self.line().and_then(|line| line.flipped().map_err(|e| e.to_string())) {
                    cut = self.with(&flipped);
                }
            }
            Grip::Arrow => {}
            // Along the arrow only, both arrows the same length, between the shortest and the longest.
            Grip::Tip(k) => {
                let along = self.drawn.arrows_mm().get(k).and_then(|(base, tip)| cad_geom::circle_points::along(*base, *tip, by));
                let (least, most) = (*CUT_ARROW_LENGTH_MM.start(), *CUT_ARROW_LENGTH_MM.end());
                cut.arrow_length_mm = along.map_or(self.arrow_length_mm, |by| (self.arrow_length_mm + by).clamp(least, most));
            }
            Grip::Letter(k) => {
                if let Some(letter) = cut.letters.get_mut(k) {
                    *letter += by;
                }
            }
        }
        cut
    }

    fn release(&self) -> Result<Value, String> {
        if let Some(label) = self.label().map_err(|why| crate::i18n::tr_engine_error(&why))? {
            return Ok(section::label_edit(self.drawn.view, label));
        }
        if self.too_short() {
            return Err(tr!("ui.drawing_section.too_short").to_string());
        }
        let line = self.line().map_err(|why| crate::i18n::tr_engine_error(&why))?;
        Ok(section::line_edit(self.drawn.view, &line))
    }

    fn paint_live(&self, painter: &egui::Painter, at: OnScreen, colour: Color32) {
        section::preview(painter, at, self.drawn.line.kind(), &self.points, Some((self.arrows, self.arrow_length_mm)), colour);
        // The box of a letter off where the sheet draws it.
        let letters = self.now().map(|now| now.letters_mm()).unwrap_or_default();
        for (letter, _) in letters.iter().zip(self.drawn.letters_mm()).filter(|(now, was)| *now != was) {
            painter.rect_stroke(at.rect(letter), 0.0, Stroke::new(1.5, colour), StrokeKind::Middle);
        }
    }

    fn cursor(grip: Grip) -> CursorIcon {
        match grip {
            Grip::End(_) | Grip::Corner(_) => CursorIcon::Crosshair,
            Grip::Leg(_) | Grip::Arrow | Grip::Tip(_) => CursorIcon::Grab,
            Grip::Whole | Grip::Letter(_) => CursorIcon::Move,
        }
    }
}

/// The grippable line of a section not selected alone that passes within `band` of `point` on the
/// sheet, or has a letter there: a press there takes the section and moves the letter, else its whole line.
pub(super) fn unselected_at(sheet: Sheet, point: Vec2, band: f64) -> Option<Cut> {
    let view = solidcraft_engine::drawing_scene::cut_at(sheet.cuts, point, band)?;
    kinds::grips(sheet.drawing, view)?;
    Cut::of(sheet, view)
}

/// Whether a press at `point` on the sheet is on the line of a section that has no grips because the
/// sheet draws it, or its parent, out of date. The line is still lit there, so the press is the
/// section's, never its parent's view's.
pub(super) fn waits_at(sheet: Sheet, point: Vec2, band: f64) -> bool {
    solidcraft_engine::drawing_scene::cut_at(sheet.cuts, point, band)
        .is_some_and(|view| kinds::grips(sheet.drawing, view).is_some() && Cut::of(sheet, view).is_none())
}

/// Draws `cut`'s line and arrows over the sheet's own in the warning colour: what it was tied to is gone.
pub(super) fn paint_lost(painter: &egui::Painter, at: OnScreen, cut: &CutState) {
    let stroke = Stroke::new(1.5, Tokens::get().warning);
    for pair in cut.strokes_mm().iter().flat_map(|run| run.windows(2)) {
        painter.line_segment([at.screen(pair[0]), at.screen(pair[1])], stroke);
    }
}

/// A double-click on an arrow of a section's line at `screen`: the section flips to look the other way,
/// in one `drawing.view.edit` (one undo step), and keeps its letter and its place. False when no
/// arrow of a line with grips is there, or a text lies over it: the double-click is that text's.
pub(super) fn flip_at(app: &mut SolveApp, at: OnScreen, sheet: Sheet, screen: Pos2) -> bool {
    let p = at.paper(screen);
    let reach = f64::from(GRAB_PX) / at.scale;
    let on_arrow = |cut: &Cut| {
        let arrows: Vec<Vec<Vec2>> = cut.drawn.arrows_mm().into_iter().map(|(base, tip)| vec![base, tip]).collect();
        !cut.drawn.covered_at(p) && cad_geom::vec_geom::nearest_on_polylines(&arrows, p).is_some_and(|near| near.dist(p) <= reach)
    };
    let Some(cut) = sheet
        .cuts
        .iter()
        .rev()
        .filter(|cut| kinds::grips(sheet.drawing, cut.view).is_some())
        .find_map(|cut| Cut::of(sheet, cut.view).filter(on_arrow))
    else {
        return false;
    };
    section::recut(app, cut.drawn.view, cut.drawn.line.flipped());
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use solidcraft_engine::geom::Similarity2;

    /// A cut of `kind` through `points` on a plane drawn at 1:2, turned `angle` radians, about (100, 50)
    /// on the sheet.
    fn cut(kind: SectionKind, points: &[(f64, f64)], arrows: ArrowSide, angle: f64) -> Cut {
        cut_at(0.5, kind, points, arrows, angle)
    }

    /// [`cut`] on a plane drawn at `scale`.
    fn cut_at(scale: f64, kind: SectionKind, points: &[(f64, f64)], arrows: ArrowSide, angle: f64) -> Cut {
        // A refusal is read as it is shown.
        crate::i18n::install();
        let line = CuttingLine::new(kind, points.iter().map(|(x, y)| Vec2::new(*x, *y)).collect(), arrows).unwrap();
        let map = Similarity2::new(scale, angle, Vec2::ZERO).unwrap();
        let (centre, letters) = (Vec2::new(100.0, 50.0), [Vec2::ZERO; 2]);
        let over = Default::default();
        Cut::drawn(CutState { view: 7, parent: 3, line, map, centre, letter_half: None, over, arrow_length_mm: 3.0, letters, lost: false })
    }

    fn near(a: &[Vec2], b: &[(f64, f64)]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(p, (x, y))| (*p - Vec2::new(*x, *y)).len() < 1e-9)
    }

    fn half() -> Cut {
        // On the sheet: (90, 50) to (100, 50), then down to (100, 40); arrows up.
        cut(SectionKind::Half, &[(-20.0, 0.0), (0.0, 0.0), (0.0, -20.0)], ArrowSide::Left, 0.0)
    }

    const NONE: Modifiers = Modifiers::NONE;

    #[test]
    fn a_leg_slides_along_its_normal_and_keeps_its_corners_square() {
        let c = half();
        assert!(near(&c.points, &[(90.0, 50.0), (100.0, 50.0), (100.0, 40.0)]), "{:?}", c.points);
        let slid = c.reshape(Grip::Leg(0), Vec2::new(95.0, 50.0), Vec2::new(3.0, 4.0), NONE);
        assert!(near(&slid.points, &[(90.0, 54.0), (100.0, 54.0), (100.0, 40.0)]), "only square to the leg: {:?}", slid.points);
        assert!(slid.release().is_ok(), "still square: {:?}", slid.release());
    }

    #[test]
    fn a_corner_moves_both_legs_and_the_ends_stay_on_their_lines() {
        let moved = half().reshape(Grip::Corner(1), Vec2::new(100.0, 50.0), Vec2::new(-2.0, 3.0), NONE);
        assert!(near(&moved.points, &[(90.0, 53.0), (98.0, 53.0), (98.0, 40.0)]), "{:?}", moved.points);
        assert!(moved.release().is_ok());
    }

    #[test]
    fn a_half_lines_end_moves_only_along_its_leg() {
        let moved = half().reshape(Grip::End(0), Vec2::new(90.0, 50.0), Vec2::new(-4.0, 6.0), NONE);
        assert!(near(&moved.points, &[(86.0, 50.0), (100.0, 50.0), (100.0, 40.0)]), "{:?}", moved.points);
        let last = half().reshape(Grip::End(2), Vec2::new(100.0, 40.0), Vec2::new(5.0, -2.0), NONE);
        assert!(near(&last.points, &[(90.0, 50.0), (100.0, 50.0), (100.0, 38.0)]), "{:?}", last.points);
    }

    #[test]
    fn a_full_lines_end_moves_freely_and_shift_keeps_a_paper_axis() {
        let full = cut(SectionKind::Full, &[(-20.0, 0.0), (20.0, 0.0)], ArrowSide::Right, 0.0);
        let free = full.reshape(Grip::End(1), Vec2::new(110.0, 50.0), Vec2::new(2.0, 3.0), NONE);
        assert!(near(&free.points, &[(90.0, 50.0), (112.0, 53.0)]), "{:?}", free.points);
        let held = full.reshape(Grip::End(1), Vec2::new(110.0, 50.0), Vec2::new(2.0, 3.0), Modifiers::SHIFT);
        assert!(near(&held.points, &[(90.0, 50.0), (112.0, 50.0)]), "along the paper's x: {:?}", held.points);
        let whole = full.reshape(Grip::Whole, Vec2::new(100.0, 50.0), Vec2::new(1.0, -1.0), NONE);
        assert!(near(&whole.points, &[(91.0, 49.0), (111.0, 49.0)]), "{:?}", whole.points);
    }

    /// An end dragged past the other end is a line that runs the other way, not a flip nobody asked for
    /// (#32741): the arrows stay on the side of the paper they were on, for either end, whichever way the
    /// view is turned, and with Shift too. An end swung round the other takes its arrows round with it.
    #[test]
    fn an_end_dragged_past_the_other_end_keeps_the_way_the_section_looks() {
        let way = |c: &Cut| CutState { line: c.line().unwrap(), ..c.drawn.clone() }.arrows_way().unwrap();
        for arrows in [ArrowSide::Left, ArrowSide::Right] {
            for angle in [0.0, 0.7, -2.0] {
                let full = cut(SectionKind::Full, &[(-20.0, 0.0), (20.0, 0.0)], arrows, angle);
                let looked = way(&full);
                for (end, other) in [(0, 1), (1, 0)] {
                    let past = (full.points[other] - full.points[end]) * 1.6;
                    let dragged = full.reshape(Grip::End(end), full.points[end], past, NONE);
                    assert!(way(&dragged).dot(looked) > 0.999, "end {end} at {angle}: {:?} not {looked:?}", way(&dragged));
                    let aside = full.reshape(Grip::End(end), full.points[end], past + looked * 2.0, NONE);
                    assert!(way(&aside).dot(looked) > 0.9, "end {end} at {angle}, a little aside: {:?}", way(&aside));
                    // A quarter turn round the other end: the arrows go round with the line.
                    let quarter = full.reshape(Grip::End(end), full.points[end], past / 1.6 + looked * 20.0, NONE);
                    assert_eq!(quarter.arrows, arrows, "end {end} at {angle}");
                }
            }
        }
        let level = cut(SectionKind::Full, &[(-20.0, 0.0), (20.0, 0.0)], ArrowSide::Right, 0.0);
        let held = level.reshape(Grip::End(1), level.points[1], Vec2::new(-35.0, 2.0), Modifiers::SHIFT);
        assert!(near(&held.points, &[(90.0, 50.0), (75.0, 50.0)]) && way(&held).dot(way(&level)) > 0.999, "{held:?}");
    }

    #[test]
    fn a_flip_turns_the_arrows_and_mirrors_a_half_lines_turn() {
        let c = half();
        // The arrow points up from (90, 50): dragged below the line, the section looks down.
        let flipped = c.reshape(Grip::Arrow, Vec2::new(90.0, 51.5), Vec2::new(0.0, -4.0), NONE);
        assert_eq!(flipped.arrows, ArrowSide::Right);
        assert!(near(&flipped.points, &[(90.0, 50.0), (100.0, 50.0), (100.0, 60.0)]), "the last leg mirrored: {:?}", flipped.points);
        let (line, own) = (flipped.line().unwrap(), c.drawn.line.flipped().unwrap());
        assert_eq!(line.arrows(), own.arrows());
        assert!(line.points().iter().zip(own.points()).all(|(a, b)| (*a - *b).len() < 1e-9), "the line's own flip: {line:?}");
        let still = c.reshape(Grip::Arrow, Vec2::new(90.0, 51.5), Vec2::new(3.0, 2.0), NONE);
        assert_eq!(still, c, "not across: nothing changes");
    }

    /// What each grip puts on a snap point (#35226): an end or a corner itself, and the place a leg or the
    /// line is held at, wherever the pointer took it. Only a full line's end is guided by its other end, and
    /// Shift, which keeps it to a paper axis, is in place of the snaps. An arrow, its tip and a letter have none.
    #[test]
    fn a_grip_snaps_the_point_it_holds() {
        let c = half();
        // The first leg runs level from (90, 50) to (100, 50) on the sheet.
        let press = Vec2::new(94.0, 50.4);
        let at = |c: &Cut, grip: Grip, held: Modifiers| c.snaps(grip, press, held).map(|s| (s.view, [s.at.x, s.at.y], s.from.map(|p| [p.x, p.y])));
        let near = |got: Option<(u64, [f64; 2], Option<[f64; 2]>)>, want: [f64; 2]| {
            let (view, at, from) = got.unwrap();
            assert!(view == 3 && Vec2::from(at).dist(Vec2::from(want)) < 1e-9 && from.is_none(), "{got:?}, not {want:?}");
        };
        near(at(&c, Grip::End(0), NONE), [90.0, 50.0]);
        near(at(&c, Grip::End(2), Modifiers::SHIFT), [100.0, 40.0]);
        near(at(&c, Grip::Corner(1), NONE), [100.0, 50.0]);
        near(at(&c, Grip::Leg(0), NONE), [94.0, 50.0]);
        near(at(&c, Grip::Whole, NONE), [94.0, 50.0]);
        for grip in [Grip::Arrow, Grip::Tip(0), Grip::Letter(0)] {
            assert_eq!(at(&c, grip, NONE), None, "{grip:?}");
        }
        let full = cut(SectionKind::Full, &[(-20.0, 0.0), (20.0, 0.0)], ArrowSide::Right, 0.0);
        for (end, other) in [(0, 1), (1, 0)] {
            let snaps = full.snaps(Grip::End(end), press, NONE).unwrap();
            assert_eq!((snaps.at, snaps.from), (full.points[end], Some(full.points[other])));
            assert_eq!(full.snaps(Grip::End(end), press, Modifiers::SHIFT), None);
        }
    }

    #[test]
    fn a_line_the_drawing_refuses_says_why_while_dragged() {
        // The corner dragged past the first end turns the line towards its arrows.
        let past = half().reshape(Grip::End(0), Vec2::new(90.0, 50.0), Vec2::new(15.0, 0.0), NONE);
        let why = past.release().unwrap_err();
        assert!(why.contains("turns away from its arrows"), "{why}");
        let onto = half().reshape(Grip::End(2), Vec2::new(100.0, 40.0), Vec2::new(0.0, 10.0), NONE);
        assert!(onto.release().unwrap_err().contains("0.5 mm"), "an end on its corner: {:?}", onto.release());
    }

    /// The reason is in the interface language, as the words in front of it are (#32741).
    #[test]
    fn a_refused_drag_gives_its_reason_in_the_interface_language() {
        use solidcraft_ui_text::{Locale, scope};
        let steps = cut(SectionKind::Offset, &[(-20.0, 0.0), (0.0, 0.0), (0.0, -20.0), (20.0, -20.0)], ArrowSide::Left, 0.0);
        let past = |c: Cut| c.reshape(Grip::End(0), Vec2::new(90.0, 50.0), Vec2::new(15.0, 0.0), NONE);
        let onto = half().reshape(Grip::End(2), Vec2::new(100.0, 40.0), Vec2::new(0.0, 10.0), NONE);
        let far = half().reshape(Grip::Letter(0), Vec2::ZERO, Vec2::new(5000.5, 0.0), NONE);
        for (refused, id) in [
            (far, "diagnostic.cutting_line_letters_far"),
            (past(half()), "diagnostic.cutting_line_half_turn"),
            (past(steps), "diagnostic.cutting_line_legs"),
            (onto, "ui.drawing_section.too_short"),
        ] {
            let english = Locale::for_language("en").text(id);
            assert_eq!(refused.release().unwrap_err(), english);
            for language in ["de", "ja", "zh", "ko", "vi", "ar", "he"] {
                let _scope = scope(language);
                let why = refused.release().unwrap_err();
                assert_eq!(why, Locale::for_language(language).text(id), "{language}");
                assert_ne!(why, english, "{language}");
            }
        }
        let least = format!("{} mm", section::LEAST_MM);
        assert!(Locale::for_language("en").text("ui.drawing_section.too_short").contains(&least));
        assert!(Locale::for_language("de").text("ui.drawing_section.too_short").contains(&least.replace('.', ",")));
    }

    /// A drop a hair off the other end is refused as one on it is (#32741): at 150% scale the pointer
    /// lands beside the end, not on it, and a line that short can't be seen or taken hold of again.
    #[test]
    fn a_line_dragged_too_short_to_see_is_refused() {
        // On the sheet: (90, 50) to (110, 50).
        let full = cut(SectionKind::Full, &[(-20.0, 0.0), (20.0, 0.0)], ArrowSide::Right, 0.0);
        let end_at = |c: &Cut, x: f64| c.reshape(Grip::End(1), Vec2::ZERO, Vec2::new(x, 50.0) - c.points[1], NONE).release();
        for x in [90.0, 90.00002, 89.99998, 90.49, 89.51] {
            let why = end_at(&full, x).unwrap_err();
            assert!(why.contains("0.5 mm"), "an end at {x}: {why}");
        }
        assert!(end_at(&full, 90.51).is_ok(), "as short as the Section View tool draws one");
        // A command's own line 0.2 mm long on the sheet moves and grows, and doesn't shrink.
        let short = cut(SectionKind::Full, &[(-0.2, 0.0), (0.2, 0.0)], ArrowSide::Right, 0.3);
        for by in [Vec2::new(40.0, -7.3), Vec2::new(-1234.5, 987.6)] {
            assert!(short.reshape(Grip::Whole, Vec2::ZERO, by, NONE).release().is_ok(), "moved by {by:?}");
        }
        let along = short.points[1] - short.points[0];
        assert!(short.reshape(Grip::End(1), Vec2::ZERO, along * 0.5, NONE).release().is_ok(), "longer");
        assert!(short.reshape(Grip::End(1), Vec2::ZERO, along * -0.5, NONE).release().is_err(), "shorter");
    }

    /// The least length is the sheet's, not the part's: a line a few micrometres long across a tiny part
    /// drawn large is a fine line, and one 40 mm long across a big part drawn small can't be seen.
    #[test]
    fn a_lines_least_length_is_measured_on_the_sheet() {
        for scale in [0.01, 0.5, 1.0, 100.0] {
            // On the sheet at every scale: (90, 50) to (110, 50).
            let half = 10.0 / scale;
            let full = cut_at(scale, SectionKind::Full, &[(-half, 0.0), (half, 0.0)], ArrowSide::Right, 0.0);
            let end_at = |x: f64| full.reshape(Grip::End(1), Vec2::ZERO, Vec2::new(x, 50.0) - full.points[1], NONE).release();
            assert!(end_at(90.6).is_ok(), "0.6 mm on the sheet at {scale}: {:?}", end_at(90.6));
            assert!(end_at(90.4).is_err(), "0.4 mm on the sheet at {scale}");
        }
    }

    #[test]
    fn the_nearer_grip_wins_and_a_short_legs_slide_grip_hides() {
        // Ten points a millimetre: a handle is in reach within 0.8 mm, the line within 0.6 mm.
        let at = OnScreen { scale: 10.0, ..OnScreen::for_test() };
        let c = half();
        let names: Vec<String> = c.handles(at).into_iter().map(|h| h.name).collect();
        assert_eq!(names, ["cut_tip_0", "cut_end_0", "cut_end_2", "cut_corner_1", "cut_leg_0", "cut_leg_1", "cut_arrow_0"]);
        let take = |x: f64, y: f64| super::super::grips::grip_at(&c, at, at.screen(Vec2::new(x, y)));
        assert_eq!(take(99.6, 49.6), Some(Grip::Corner(1)));
        assert_eq!(take(95.0, 50.3), Some(Grip::Leg(0)));
        assert_eq!(take(93.0, 50.2), Some(Grip::Whole), "on the line, on no handle");
        let long = Cut::drawn(CutState { arrow_length_mm: 20.0, ..c.drawn.clone() });
        let on_shaft = super::super::grips::grip_at(&long, at, at.screen(Vec2::new(90.3, 65.0)));
        assert_eq!(on_shaft, Some(Grip::Whole), "on a long arrow's shaft, on no handle: never the parent view");
        assert_eq!(take(93.0, 60.0), None, "off the line");
        // Two handles in reach: the nearer wins.
        let close = OnScreen { scale: 1.0, ..at };
        assert_eq!(
            super::super::grips::grip_at(&c, close, close.screen(Vec2::new(99.0, 49.0))),
            Some(Grip::Corner(1)),
            "nearer the corner than the leg's middle"
        );
        // Each leg is 10 mm on the sheet: 30 points apart keeps its slide grip, 20 hides it.
        assert!(c.handles(OnScreen { scale: 3.0, ..at }).iter().any(|h| h.grip == Grip::Leg(0)));
        assert!(!c.handles(OnScreen { scale: 2.0, ..at }).iter().any(|h| matches!(h.grip, Grip::Leg(_))), "under 24 points apart: no slide grip");
    }

    /// A letter goes where it is dragged and a tip only along its arrow, from 3 to 50 mm (#36886): each
    /// release changes that part of the label and never the line. A letter dragged back to its usual
    /// place saves none, and one dragged further than a sheet is refused with the rule's words.
    #[test]
    fn a_letter_and_a_tip_change_the_label_and_never_the_line() {
        // The arrow points up from (90, 50) to (90, 53).
        let c = half();
        let label = |cut: &Cut| cut.release().unwrap()["set"].clone();
        let moved = c.reshape(Grip::Letter(0), Vec2::ZERO, Vec2::new(4.0, -2.5), NONE);
        assert_eq!(label(&moved), json!({"label": {"line_letters": [[4.0, -2.5], [0.0, 0.0]]}}));
        assert_eq!(moved.points, c.points);
        let off = c.reshape(Grip::Letter(0), Vec2::ZERO, Vec2::new(5000.5, 0.0), NONE);
        assert!(off.release().unwrap_err().contains("at most 5000 mm"), "{:?}", off.release());
        assert_eq!(c.reshape(Grip::Tip(0), Vec2::new(90.0, 53.0), Vec2::new(0.0, -2.0), NONE), c, "the standard arrow is the shortest");
        let long = Cut::drawn(CutState { arrow_length_mm: 10.0, ..c.drawn.clone() });
        let tip = Vec2::new(90.0, 60.0);
        for (by, length) in [((9.0, 4.0), 14.0), ((0.0, -4.5), 5.5), ((0.0, -9.0), 3.0), ((0.0, 400.0), 50.0)] {
            let longer = long.reshape(Grip::Tip(0), tip, Vec2::new(by.0, by.1), NONE);
            assert_eq!(label(&longer), json!({"label": {"arrow_length_mm": length}}), "dragged by {by:?}");
            assert_eq!(longer.points, c.points);
        }
        let across = Vec2::new(0.0, -11.0);
        let flipped = long.reshape(Grip::Tip(0), tip, across, NONE);
        assert_eq!(flipped, long.reshape(Grip::Arrow, tip, across, NONE), "across the line it flips, as the arrow's own dot does");
        assert_eq!((flipped.arrows, flipped.arrow_length_mm), (ArrowSide::Right, 10.0));
        assert_eq!(label(&flipped)["line"]["arrows"], "right");
        let lettered = Cut::drawn(CutState { letters: [Vec2::new(4.0, -2.5), Vec2::ZERO], ..c.drawn.clone() });
        let flipped = lettered.reshape(Grip::Arrow, Vec2::new(90.0, 53.0), Vec2::new(0.0, -6.0), NONE);
        let shown = flipped.now().unwrap().letters;
        assert!(near(&shown, &[(4.0, 2.5), (0.0, 0.0)]), "shown where the drawing will put them: {shown:?}");
        assert!(label(&flipped).get("label").is_none(), "the drawing moves them");
        let saved = Cut::drawn(CutState { letters: moved.letters, ..c.drawn.clone() });
        let back = saved.reshape(Grip::Letter(0), Vec2::ZERO, Vec2::new(-4.0, 2.5), NONE);
        assert_eq!(label(&back), json!({"label": {"line_letters": null}}));
    }

    /// Grips on the same spot are taken in the order letter, tip, end (#36886), and a press inside a
    /// letter's box off every grip takes the letter, not the line under it.
    #[test]
    fn overlapping_grips_are_taken_letter_first() {
        let at = OnScreen { scale: 10.0, ..OnScreen::for_test() };
        let lettered = CutState { letter_half: Some(Vec2::new(2.0, 2.0)), ..half().drawn };
        let usual = lettered.letters_mm()[0].center();
        let put = |x: f64, y: f64| Cut::drawn(CutState { letters: [Vec2::new(x, y) - usual, Vec2::ZERO], ..lettered.clone() });
        let take = |c: &Cut, x: f64, y: f64| super::super::grips::grip_at(c, at, at.screen(Vec2::new(x, y)));
        assert_eq!(take(&put(90.0, 53.0), 90.0, 53.0), Some(Grip::Letter(0)), "on the tip");
        assert_eq!(take(&put(90.0, 50.0), 90.0, 50.0), Some(Grip::Letter(0)), "on the end");
        assert_eq!(take(&put(90.0, 60.0), 90.0, 53.0), Some(Grip::Tip(0)), "the tip, clear of the letter");
        assert_eq!(take(&put(93.0, 50.0), 91.8, 50.0), Some(Grip::Letter(0)), "in its box, on the line");
    }

    #[test]
    fn points_go_back_through_the_map_they_were_drawn_with() {
        // A parent turned 30 degrees: the line moved on the sheet comes back square on its plane.
        let turned = cut(SectionKind::Half, &[(-20.0, 0.0), (0.0, 0.0), (0.0, -20.0)], ArrowSide::Left, std::f64::consts::FRAC_PI_6);
        let line = turned.line().unwrap();
        assert!(line.points().iter().zip(turned.drawn.line.points()).all(|(a, b)| (*a - *b).len() < 1e-9), "{line:?}");
        // The first leg slid half the second's length towards its end, on the sheet.
        let slid = turned.reshape(Grip::Leg(0), Vec2::ZERO, (turned.points[2] - turned.points[1]) * 0.5, NONE);
        let moved = slid.line().unwrap();
        let want = [(-20.0, -10.0), (0.0, -10.0), (0.0, -20.0)];
        assert!(moved.points().iter().zip(want).all(|(p, (x, y))| (*p - Vec2::new(x, y)).len() < 1e-9), "{moved:?}");
        let json = slid.release().unwrap();
        assert_eq!(json["set"]["line"]["kind"], "half");
    }

    /// Every grip of `c`: the whole line, the arrows, a letter, a tip, both ends, each corner and each leg.
    fn grips_of(c: &Cut) -> Vec<Grip> {
        let last = c.points.len() - 1;
        let mut grips = vec![Grip::Whole, Grip::Arrow, Grip::Letter(0), Grip::Tip(0), Grip::End(0), Grip::End(last)];
        grips.extend((1..last).map(Grip::Corner));
        grips.extend((0..last).map(Grip::Leg));
        grips
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(400))]
        /// Fuzz (#32741): any grip of a full, half, offset or aligned line on a view turned any way,
        /// pressed anywhere and dragged any way, a little or far past a sheet, leaves every point a
        /// number and the arrows a length the drawing takes, and its release answers (the line, the
        /// label, or why the drawing would refuse it). A letter leaves the line as it was, and so does a
        /// tip on its own side of it. A drag of nothing changes nothing, unless Shift squares a full
        /// line's end or the press itself is across from the arrows.
        #[test]
        fn any_drag_of_any_grip_keeps_the_line_sound(
            kind in 0usize..4,
            pick in 0usize..18,
            angle in -7.0f64..7.0,
            press in (-2e3f64..2e3, -2e3f64..2e3),
            by in (-1e6f64..1e6, -1e6f64..1e6),
            shift in proptest::bool::ANY,
        ) {
            let c = match kind {
                0 => cut(SectionKind::Full, &[(-20.0, 0.0), (20.0, 0.0)], ArrowSide::Left, angle),
                1 => cut(SectionKind::Half, &[(-20.0, 0.0), (0.0, 0.0), (0.0, -20.0)], ArrowSide::Left, angle),
                2 => cut(SectionKind::Offset, &[(-30.0, 0.0), (0.0, 0.0), (0.0, 10.0), (30.0, 10.0)], ArrowSide::Left, angle),
                _ => cut(SectionKind::Aligned, &[(-20.0, 0.0), (0.0, 0.0), (14.0, 14.0)], ArrowSide::Left, angle),
            };
            let grips = grips_of(&c);
            let grip = grips[pick % grips.len()];
            let press = Vec2::new(press.0, press.1);
            let held = if shift { Modifiers::SHIFT } else { NONE };
            proptest::prop_assert!(c.snaps(grip, press, held).is_none_or(|s| s.at.is_finite()), "{grip:?} snaps {:?}", c.snaps(grip, press, held));
            let moved = c.reshape(grip, press, Vec2::new(by.0, by.1), held);
            proptest::prop_assert!(moved.points.iter().all(|p| p.is_finite()), "{grip:?} gave {:?}", moved.points);
            proptest::prop_assert!(CUT_ARROW_LENGTH_MM.contains(&moved.arrow_length_mm), "{}", moved.arrow_length_mm);
            proptest::prop_assert!(moved.letters.iter().all(|by| by.is_finite()), "{:?}", moved.letters);
            let flips = |at: Vec2| matches!(grip, Grip::Arrow | Grip::Tip(_)) && c.across_from_arrows(at);
            if matches!(grip, Grip::Letter(_) | Grip::Tip(_)) && !flips(press + Vec2::new(by.0, by.1)) {
                proptest::prop_assert_eq!(&moved.points, &c.points);
            }
            let _ = moved.release();
            if !shift && !flips(press) {
                proptest::prop_assert_eq!(c.reshape(grip, press, Vec2::ZERO, NONE), c.clone());
            }
        }
    }
}
