//! The Drawing workspace's Ordinate and Baseline tools (#33833): a whole set of dimensions from one
//! origin, placed in one go as one dimension. The first click picks the origin, each next one a
//! target, on one view: the centre of a round edge, also seen edge-on, or the end of a straight edge
//! nearest the click ([`drawing_picked_corner`]). A point picked again is refused, and so is a target
//! past the engine's [`MAX_SET_TARGETS`], a line with no such point and a line of another view.
//!
//! From the first target on, the set follows the pointer as the placed one will be, laid out by
//! `drawing.dimension.add` itself (the Dimension tool's [`laid_out`]): its line passes through the
//! pointer, and it measures across the way the pointer is pulled off the view ([`set_axis`]). A
//! click on the paper away from the views' lines, or Enter, places it, or says what is missing;
//! Backspace drops the last pick, and Esc drops them all, through the workspace's own Esc. The picks go
//! with the tool: closing its panel, taking another tool or leaving Drawing drops them.
use cad_values::Vec2;
use serde_json::{Value, json};
use solidcraft_engine::cmd::drawing_picked_corner;
use solidcraft_engine::doc::drawing::dimension::{MAX_SET_TARGETS, SetKind, check_set_targets};
use solidcraft_engine::doc::ids;
use solidcraft_engine::drawing_dimension_paper::Turn;
use solidcraft_engine::drawing_scene::{self, SheetObject};
use solidcraft_engine::geom::{Vec2Geom, paper::ObjectKind};
use solidcraft_theme::Tokens;

use super::close_panel;
use super::dimension::{COMMAND, Preview, laid_out};
use super::edge_pick::{Of, Picked, RELAYOUT_PX, Shape, at_scale, hovered, paint_pick, pick};
use crate::{
    SolveApp,
    drawing_sheet_page::OnScreen,
    ui_kit::{self, Button},
};

/// A set's picks and its preview, on one sheet as of one revision of the design.
pub(super) struct Draft {
    sheet: u64,
    revision: u64,
    view: u64,
    kind: SetKind,
    /// How far the view is turned on its sheet: which way the set measures is read on its own axes.
    turn: Turn,
    /// The corners of the box round what the view draws, on its own axes: what the pointer is pulled off.
    drawn: Vec<Vec2>,
    /// The origin first, then the targets.
    points: Vec<Point>,
    /// Where the pointer was last on the sheet: where Enter places the set with no preview to go by.
    at: Vec2,
    preview: Option<Preview>,
    /// How many previews were laid out: the work-per-move test reads it.
    #[cfg(test)]
    laid_out: usize,
}

/// A picked point: as `drawing.dimension.add` names a corner, and where the view draws it on the sheet.
struct Point {
    corner: Value,
    at: Vec2,
}

fn kind_name(kind: SetKind) -> &'static str {
    match kind {
        SetKind::Ordinate => "ordinate",
        SetKind::Baseline => "baseline",
    }
}

/// Which way a set of `points` measures with the pointer at `at`, all on the view's own axes. Pulled up
/// or down off the view it measures along the view's width, pulled sideways along its height, `drawn`
/// being the corners of the box round what the view draws: anywhere below a part is below it, however
/// near together the points are. Within that box the points' own box counts, and within both the set
/// measures along the width.
fn set_axis(drawn: &[Vec2], points: &[Vec2], at: Vec2) -> &'static str {
    // How far the pointer is past the box round `of`, across and up: 0 within it.
    let past = |of: &[Vec2]| {
        let outside = |v: f64, along: fn(&Vec2) -> f64| {
            let (lo, hi) = of.iter().map(along).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)));
            (lo - v).max(v - hi).max(0.0)
        };
        (outside(at.x, |p| p.x), outside(at.y, |p| p.y))
    };
    let (across, up) = Some(past(drawn)).filter(|off| !drawn.is_empty() && *off != (0.0, 0.0)).unwrap_or_else(|| past(points));
    if across > up { "vertical" } else { "horizontal" }
}

impl Draft {
    /// What `drawing.dimension.add` takes for the set with its line through `at`, or why not yet.
    fn params(&self, at: Vec2) -> Result<Value, String> {
        let [origin, targets @ ..] = self.points.as_slice() else { return Err(String::new()) };
        check_set_targets(self.kind, targets.len()).map_err(|why| crate::i18n::tr_diagnostic(&why.to_string()))?;
        let on_view: Vec<Vec2> = self.points.iter().map(|p| self.turn.back(p.at)).collect();
        let set = json!({
            "origin": origin.corner,
            "targets": targets.iter().map(|p| &p.corner).collect::<Vec<_>>(),
            "direction": set_axis(&self.drawn, &on_view, self.turn.back(at)),
        });
        Ok(json!({"view": ids::encode(self.view), "kind": {kind_name(self.kind): set}, "line_through_mm": [at.x, at.y]}))
    }

    /// Takes `point` into the set, or says why not.
    fn add(&mut self, point: Point) -> Result<(), String> {
        if self.points.iter().any(|p| p.corner == point.corner) {
            return Err(tr!("ui.drawing_set_tool.twice").to_owned());
        }
        // The origin and MAX_SET_TARGETS targets are in: one more is past the engine's cap.
        if self.points.len() > MAX_SET_TARGETS {
            let why = check_set_targets(self.kind, self.points.len()).err().map(|why| why.to_string()).unwrap_or_default();
            return Err(crate::i18n::tr_diagnostic(&why));
        }
        self.points.push(point);
        self.preview = None;
        Ok(())
    }
}

/// The point `picked` names for a set, picked at `at` on the sheet ([`drawing_picked_corner`]): a round
/// edge's centre, or the end of a straight edge nearest `at`, marked where the set measures it. None
/// for a line that names neither, such as an outline or a spline.
fn point_of(app: &SolveApp, view: u64, picked: &Picked, at: Vec2) -> Option<Point> {
    let (Shape::Round(_) | Shape::Straight(_), Of::Edge(edge)) = (picked.shape, &picked.of) else { return None };
    let (corner, at) = drawing_picked_corner(&app.session, view, &picked.body, *edge, &picked.path, at)?;
    Some(Point { corner, at })
}

/// The corners of the box round what `view` draws, among a sheet's `objects`, on the view's own axes.
fn drawn_corners(objects: &[SheetObject], view: u64, turn: Turn) -> Vec<Vec2> {
    let of_view = objects.iter().find(|o| o.kind == ObjectKind::View && o.object == view).map(|o| o.bounds_mm);
    of_view.map_or_else(Vec::new, |b| [b.min, Vec2::new(b.max.x, b.min.y), b.max, Vec2::new(b.min.x, b.max.y)].map(|p| turn.back(p)).to_vec())
}

pub(super) fn panel(app: &mut SolveApp, ui: &mut egui::Ui) {
    let draft = app.drawing_workspace.dimension_set.as_ref();
    let refused = draft.and_then(|d| d.preview.as_ref()).and_then(|p| p.refused.clone());
    let key = match (draft.map_or(0, |d| d.points.len()), &refused) {
        (0, _) => "ui.drawing_set_tool.origin",
        (_, Some(_)) => "ui.drawing_dimension_tool.refused",
        _ => "ui.drawing_set_tool.targets",
    };
    let text = match &refused {
        Some(reason) if key == "ui.drawing_dimension_tool.refused" => solidcraft_ui_text::format(key, &[("reason", reason)]),
        _ => solidcraft_ui_text::tr_by_id(key).to_owned(),
    };
    let close = super::inset(ui, |ui| {
        ui_kit::text(ui, &text, ui_kit::Text::Note(key));
        ui.separator();
        ui_kit::button(ui, tr!("ui.cancel"), Button::Normal).clicked()
    });
    if close {
        close_panel(app);
    }
}

/// Whether the tool has picked something for the set it is making.
pub(crate) fn has_picks(app: &SolveApp) -> bool {
    app.drawing_workspace.dimension_set.as_ref().is_some_and(|draft| !draft.points.is_empty())
}

/// Drops the tool's picks, keeping the tool: the first Esc. Whether there were any.
pub(crate) fn clear_picks(app: &mut SolveApp) -> bool {
    app.drawing_workspace.dimension_set.take().is_some_and(|draft| !draft.points.is_empty())
}

/// Backspace: drops the last pick, the origin once no target is left, and with it the view the set was
/// on. Whether the tool took the key: always while it is in hand, so one Backspace too many deletes
/// nothing on the sheet.
pub(crate) fn drop_last(app: &mut SolveApp) -> bool {
    if super::placing_dimension_set(app).is_none() {
        return false;
    }
    if let Some(mut draft) = app.drawing_workspace.dimension_set.take() {
        draft.preview = None;
        draft.points.pop();
        app.drawing_workspace.dimension_set = Some(draft).filter(|draft| !draft.points.is_empty());
    }
    true
}

/// Adds the set with its line through `at`, as one dimension; on a refusal the status bar says why
/// and the picks stay. Whether it was added.
fn place(app: &mut SolveApp, draft: &Draft, at: Vec2) -> bool {
    match draft.params(at) {
        // `run` puts a refusal's reason in the status bar itself.
        Ok(params) => app.run(COMMAND, params).is_ok(),
        Err(why) => {
            app.set_status(why, true);
            false
        }
    }
}

/// Enter: places the set where its preview is, as a click there would, or says why it can't, such as
/// too few points picked. Whether the tool took the key: only while it has picks on the drawing's open
/// sheet, as of this revision.
pub(crate) fn place_preview(app: &mut SolveApp) -> bool {
    let (kind, revision) = (super::placing_dimension_set(app), app.session.revision);
    let sheet = crate::drawing_sheet_page::active_sheet(app);
    let draft = app.drawing_workspace.dimension_set.take();
    let Some(draft) = draft.filter(|d| Some(d.kind) == kind && Some(d.sheet) == sheet && d.revision == revision) else { return false };
    let at = draft.preview.as_ref().map_or(draft.at, |p| p.at);
    if !place(app, &draft, at) {
        app.drawing_workspace.dimension_set = Some(draft);
    }
    true
}

/// A click at `point` on the paper of `sheet`, whose objects are `objects`: on a line of a view, that
/// line's point goes into the set; on empty paper the set is placed there. A line with no point to
/// measure, or of another view than the set's, does neither and the status bar says so.
fn click(app: &mut SolveApp, draft: &mut Option<Draft>, sheet: u64, point: Vec2, band: f64, kind: SetKind, objects: &[SheetObject]) {
    let (view, picked) = match pick(app, sheet, point, band, true) {
        Ok(Some(hit)) => hit,
        Ok(None) => {
            if drawing_scene::on_view_line(&mut app.session, sheet, point, band).unwrap_or(false) {
                app.set_status(tr!("ui.drawing_set_tool.no_point"), true);
            } else if draft.as_ref().is_some_and(|d| place(app, d, point)) {
                *draft = None;
            }
            return;
        }
        Err(error) => return app.set_status(error, true),
    };
    if draft.as_ref().is_some_and(|d| d.view != view) {
        return app.set_status(tr!("ui.drawing_set_tool.other_view"), true);
    }
    let Some(new) = point_of(app, view, &picked, point) else { return app.set_status(tr!("ui.drawing_set_tool.no_point"), true) };
    let d = draft.get_or_insert_with(|| Draft {
        sheet,
        revision: app.session.revision,
        view,
        kind,
        turn: picked.turn,
        drawn: drawn_corners(objects, view, picked.turn),
        points: Vec::new(),
        at: point,
        preview: None,
        #[cfg(test)]
        laid_out: 0,
    });
    if let Err(why) = d.add(new) {
        app.set_status(why, true);
    }
}

pub(crate) fn on_sheet(
    app: &mut SolveApp,
    painter: &egui::Painter,
    at: OnScreen,
    sheet: u64,
    point: Vec2,
    band: f64,
    clicked: bool,
    kind: SetKind,
    objects: &[SheetObject],
) {
    let revision = app.session.revision;
    let mut draft = app.drawing_workspace.dimension_set.take().filter(|d| d.sheet == sheet && d.revision == revision && d.kind == kind);
    if clicked {
        click(app, &mut draft, sheet, point, band, kind, objects);
    }
    // The line a click would pick is shaded first, as the Dimension tool's is.
    if let Some((view, line)) = hovered(app, at, sheet, point, band, true)
        && draft.as_ref().is_none_or(|d| d.view == view)
    {
        paint_pick(painter, at, line.shape, &line.stroke);
    }
    if let Some(d) = &mut draft {
        d.at = point;
        let stale = d.preview.as_ref().is_none_or(|p| p.at.dist(point) * at_scale(at) > RELAYOUT_PX);
        if stale && d.points.len() > 1 {
            d.preview = d.params(point).ok().map(|params| laid_out(app, &params, point));
            #[cfg(test)]
            {
                d.laid_out += 1;
            }
        }
        let accent = Tokens::get().accent;
        for p in &d.points {
            painter.circle_stroke(at.screen(p.at), 4.0, egui::Stroke::new(2.0, accent));
        }
        if let Some(marks) = d.preview.as_ref().and_then(|p| p.marks.as_ref()) {
            at.paint_preview(painter, marks, Vec2::ZERO, accent);
        }
        painter.ctx().request_repaint();
    }
    app.drawing_workspace.dimension_set = draft;
}

/// How many points the open set tool has picked, and previews it has laid out, for tests.
#[cfg(test)]
pub(crate) fn counts(app: &SolveApp) -> (usize, usize) {
    app.drawing_workspace.dimension_set.as_ref().map_or((0, 0), |d| (d.points.len(), d.laid_out))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pulled up or down off its points a set measures along the view's width, sideways along its
    /// height, and inside them along its width.
    #[test]
    fn a_set_measures_across_the_way_the_pointer_is_pulled() {
        let points = [Vec2::new(0.0, 0.0), Vec2::new(30.0, 10.0), Vec2::new(60.0, 0.0)];
        assert_eq!(set_axis(&[], &points, Vec2::new(20.0, -15.0)), "horizontal");
        assert_eq!(set_axis(&[], &points, Vec2::new(20.0, 40.0)), "horizontal");
        assert_eq!(set_axis(&[], &points, Vec2::new(80.0, 5.0)), "vertical");
        assert_eq!(set_axis(&[], &points, Vec2::new(-30.0, 12.0)), "vertical");
        assert_eq!(set_axis(&[], &points, Vec2::new(30.0, 5.0)), "horizontal");
    }

    /// Below a part 100 wide a set measures along its width wherever the pointer is, though its two
    /// points are close together at one end; beside the part, along its height. Within the part the
    /// points' own box counts.
    #[test]
    fn a_set_measures_across_the_way_the_pointer_is_pulled_off_the_view() {
        let part = [Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), Vec2::new(100.0, 20.0), Vec2::new(0.0, 20.0)];
        let points = [Vec2::new(0.0, 0.0), Vec2::new(10.0, 10.0)];
        for x in [5.0, 50.0, 95.0] {
            assert_eq!(set_axis(&part, &points, Vec2::new(x, -8.0)), "horizontal", "below it at {x}");
            assert_eq!(set_axis(&part, &points, Vec2::new(x, 28.0)), "horizontal", "above it at {x}");
        }
        assert_eq!(set_axis(&part, &points, Vec2::new(110.0, 10.0)), "vertical", "beside it");
        assert_eq!(set_axis(&part, &points, Vec2::new(40.0, 5.0)), "vertical", "within it, beside the points");
    }

    /// A set takes its origin and MAX_SET_TARGETS targets. The next pick is refused with the engine's
    /// reason, which the tool puts in the status bar, and the set keeps what it had.
    #[test]
    fn a_target_past_the_cap_is_refused_and_says_why() {
        let point = |i: usize| Point { corner: json!({"probe": i}), at: Vec2::new(i as f64, 0.0) };
        let mut draft = Draft {
            sheet: 1,
            revision: 0,
            view: 1,
            kind: SetKind::Ordinate,
            turn: Turn::default(),
            drawn: Vec::new(),
            points: Vec::new(),
            at: Vec2::ZERO,
            preview: None,
            laid_out: 0,
        };
        for i in 0..=MAX_SET_TARGETS {
            assert_eq!(draft.add(point(i)), Ok(()), "pick {i}");
        }
        let why = draft.add(point(MAX_SET_TARGETS + 1)).unwrap_err();
        assert!(why.contains(&MAX_SET_TARGETS.to_string()), "{why}");
        assert_eq!(draft.points.len(), MAX_SET_TARGETS + 1, "the set keeps its origin and {MAX_SET_TARGETS} targets");
    }

    /// A fixed-seed xorshift, so a failure replays.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        /// A whole number in `-r..=r`, so moved and mirrored points stay exact.
        fn whole(&mut self, r: u64) -> f64 {
            let span = 2 * r + 1;
            (self.next() % span) as f64 - r as f64
        }

        fn pick(&mut self, n: usize) -> usize {
            usize::try_from(self.next() % n as u64).unwrap_or(0)
        }
    }

    /// Fuzz (#33833): for any points and pointer, from a millimetre to a kilometre apart, which way a
    /// set measures is the same when everything moves together or is mirrored either way, with the box
    /// the view draws round the points or none; and a pointer past that box (the points' own when there
    /// is none) on one axis only measures across that pull: past it sideways, along the view's height
    /// ("vertical"); above or below, along its width.
    #[test]
    fn which_way_a_set_measures_holds_for_any_points() {
        let mut rng = Rng(0x3383_3001);
        for case in 0..4000 {
            let r = [1, 100, 10_000, 1_000_000][rng.pick(4)];
            let points: Vec<Vec2> = (0..1 + rng.pick(8)).map(|_| Vec2::new(rng.whole(r), rng.whole(r))).collect();
            let at = Vec2::new(rng.whole(2 * r), rng.whole(2 * r));
            let (mut lo, mut hi) = points.iter().fold((Vec2::new(f64::MAX, f64::MAX), Vec2::new(f64::MIN, f64::MIN)), |(lo, hi), p| {
                (Vec2::new(lo.x.min(p.x), lo.y.min(p.y)), Vec2::new(hi.x.max(p.x), hi.y.max(p.y)))
            });
            let mut drawn = Vec::new();
            if rng.pick(2) == 0 {
                lo = lo - Vec2::new(rng.whole(r).abs(), rng.whole(r).abs());
                hi = hi + Vec2::new(rng.whole(r).abs(), rng.whole(r).abs());
                drawn = vec![lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
            }
            let way = set_axis(&drawn, &points, at);
            let by = Vec2::new(rng.whole(r), rng.whole(r));
            let moved: Vec<Vec2> = points.iter().map(|p| *p + by).collect();
            let box_moved: Vec<Vec2> = drawn.iter().map(|p| *p + by).collect();
            assert_eq!(set_axis(&box_moved, &moved, at + by), way, "case {case}: moved");
            let mirror = |p: &Vec2, x: f64, y: f64| Vec2::new(p.x * x, p.y * y);
            for (x, y) in [(-1.0, 1.0), (1.0, -1.0)] {
                let mirrored: Vec<Vec2> = points.iter().map(|p| mirror(p, x, y)).collect();
                let box_mirrored: Vec<Vec2> = drawn.iter().map(|p| mirror(p, x, y)).collect();
                assert_eq!(set_axis(&box_mirrored, &mirrored, mirror(&at, x, y)), way, "case {case}: mirrored");
            }
            let middle = (lo + hi) * 0.5;
            assert_eq!(set_axis(&drawn, &points, Vec2::new(hi.x + 1.0, middle.y)), "vertical", "case {case}: past them sideways");
            assert_eq!(set_axis(&drawn, &points, Vec2::new(middle.x, lo.y - 1.0)), "horizontal", "case {case}: below them");
        }
    }

    /// Fuzz (#33833): any run of picks, some repeated and some past the cap, on a view turned any way:
    /// a pick is taken unless it is already in the set or the set is full, a refused one changes
    /// nothing, and the set never holds more than its origin and MAX_SET_TARGETS targets. The set's
    /// parameters, once it has enough targets for its kind, name every target and measure the way
    /// [`set_axis`] says on the view's own axes; with too few they say so.
    #[test]
    fn a_set_tools_picks_and_parameters_hold_for_any_run_of_picks() {
        let mut rng = Rng(0x3383_3002);
        for case in 0..2000 {
            let kind = if rng.pick(2) == 0 { SetKind::Ordinate } else { SetKind::Baseline };
            let turn = Turn::of(rng.whole(720));
            let mut draft = Draft {
                sheet: 1,
                revision: 0,
                view: 1,
                kind,
                turn,
                drawn: Vec::new(),
                points: Vec::new(),
                at: Vec2::ZERO,
                preview: None,
                laid_out: 0,
            };
            let r = [1, 1_000, 1_000_000][rng.pick(3)];
            for _ in 0..rng.pick(MAX_SET_TARGETS + 8) {
                let corner = json!({"probe": rng.pick(100)});
                let at = Vec2::new(rng.whole(r), rng.whole(r));
                let (before, twice) = (draft.points.len(), draft.points.iter().any(|p| p.corner == corner));
                match draft.add(Point { corner, at }) {
                    Ok(()) => assert!(!twice && before <= MAX_SET_TARGETS && draft.points.len() == before + 1, "case {case}: taken"),
                    Err(_) => assert!((twice || before > MAX_SET_TARGETS) && draft.points.len() == before, "case {case}: refused"),
                }
            }
            assert!(draft.points.len() <= MAX_SET_TARGETS + 1, "case {case}: past the cap");
            let at = Vec2::new(rng.whole(2 * r), rng.whole(2 * r));
            let targets = draft.points.len().saturating_sub(1);
            match draft.params(at) {
                Ok(params) => {
                    assert!(check_set_targets(kind, targets).is_ok(), "case {case}: {targets} targets taken");
                    let set = &params["kind"][kind_name(kind)];
                    assert_eq!(set["targets"].as_array().map(Vec::len), Some(targets), "case {case}");
                    let on_view: Vec<Vec2> = draft.points.iter().map(|p| turn.back(p.at)).collect();
                    assert_eq!(set["direction"], json!(set_axis(&[], &on_view, turn.back(at))), "case {case}");
                }
                Err(_) => assert!(draft.points.is_empty() || check_set_targets(kind, targets).is_err(), "case {case}: refused"),
            }
        }
    }
}
