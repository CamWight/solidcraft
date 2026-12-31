//! Pure paper emission of resolved drawing-owned fills (W38d).
//! D6 clips hatch centre-lines and dot centres; explicit physical pen width
//! paints lines and filled circular dots. No zero becomes a degenerate stroke.
//! And the region a fill picked at a point of a sheet takes ([`fill_under`]).

use std::sync::Arc;

use cad_values::{Region2, Seg2, Vec2};
use solidcraft_doc::drawing::hatch::{Invalid, Pattern};
use solidcraft_doc::drawing::{Drawing, FillPaint, FillPick, ResolvedSketchFill, SheetFillProfile, SheetFillProfiles};
use solidcraft_doc::ids;
use solidcraft_geom::Similarity2;
use solidcraft_geom::paper::{GridItem, Group, Item, MAX_RECORDS, ObjectKind, Piece, Scene};
use solidcraft_geom::prelude::*;
use solidcraft_kernel::hatch::Mark;

use super::{FillState, SketchContext, SketchState, SourceInputs};
use crate::{EngineError, Result, Session};

fn dot_item(at: Vec2, width: f64) -> std::result::Result<Item, String> {
    let region = solidcraft_kernel::hatch::dot_region(at, width)
        .ok_or_else(|| "pen width cannot represent a finite positive filled disk at the dot centre".to_string())?;
    let item = Item::Fill { region };
    let scene = Scene::new(Vec2::new(1.0, 1.0), vec![Group { object: 1, kind: ObjectKind::Fill, items: vec![item.clone()] }]);
    let prepared = scene.prepare().map_err(|error| format!("dot disk: {error}"))?;
    // Every paper writer's grid, as io lists them. Refuse precision loss here
    // while the item is still known to be a hatch dot.
    let grids = solidcraft_io::paper::writer_grids().map_err(|error| format!("dot disk: {error}"))?;
    for grid in grids {
        let on = prepared.on_grid(grid).map_err(|error| format!("dot disk on {} steps/mm: {error}", grid.per_mm()))?;
        let survives = on.report.pieces_merged == 0
            && on.groups.first().is_some_and(|group| match group.items.as_slice() {
                [GridItem::Fill { loops }] => match loops.as_slice() {
                    [path] => {
                        path.closed
                            && path.pieces.len() == 4
                            && path.pieces.iter().all(|piece| matches!(piece, Piece::Arc { radius, .. } if *radius > 0))
                            && path.pieces.last().is_some_and(|piece| piece.to() == path.start)
                    }
                    _ => false,
                },
                _ => false,
            });
        if !survives {
            return Err(format!("dot disk cannot survive the {} steps/mm grid without merged or empty geometry", grid.per_mm()));
        }
    }
    Ok(item)
}
use crate::params::bad;

/// `resolved` with its region through `place`, its view's place for its sketch
/// ([`super::sketch::placement`]). Only the region is scaled: a hatch's spacing and pen are paper
/// sizes, so they are the same on a view at any scale.
pub(super) fn on_paper(resolved: &ResolvedSketchFill, place: &Similarity2) -> ResolvedSketchFill {
    ResolvedSketchFill { region: crate::drawing_view::similar(&resolved.region, place), ..resolved.clone() }
}

/// `region` of `sketch`, a sketch on view `view`, at the view's scale and turned as it lies on the view
/// ([`super::sketch::on_view`]), about its own middle: enough to say whether its paint can be made,
/// before the view is drawn.
pub(crate) fn sized(drawing: &Drawing, view: u64, sketch: u64, region: &Region2) -> std::result::Result<Region2, String> {
    let factor = drawing.resolve_view(view).map_err(|error| error.to_string())?.scale.value.factor();
    let angle = super::sketch::on_view(drawing, sketch)?.angle();
    let turned = Similarity2::new(factor, angle, Vec2::ZERO).ok_or("a view's turn is a finite number of degrees")?;
    let middle = turned.apply(region.bounds().center());
    let place = Similarity2::new(factor, angle, -middle).ok_or("the region's place on paper isn't finite")?;
    Ok(crate::drawing_view::similar(region, &place))
}

/// What a hatch says of a shape with more holes or edges than the line clipping takes.
pub const TOO_MANY_HOLES: &str = "Too many holes or curves to hatch in one shape. Use a solid fill, or split the shape.";

/// What a hatch says when its lines are so close together that they are more than can be drawn.
pub const TOO_MANY_LINES: &str = "At this scale there are too many lines to draw. Enter a larger scale.";

/// What a hatch says when its lines are so far apart that none of them is in its shape.
pub const NO_LINES: &str = "At this scale no line of the pattern is in the shape. Enter a smaller scale.";

/// The words for a person in `why`, a refusal that may name a command and a fill before its reason.
pub(super) fn plain(why: &str) -> Option<&'static str> {
    [TOO_MANY_HOLES, TOO_MANY_LINES, NO_LINES].into_iter().find(|words| why.ends_with(words))
}

/// Why the marks of a pattern at `scale` can't be made: in plain words where the shape has too much in it, or
/// the scale is one no lines can be drawn at.
fn unhatched(why: Invalid, scale: f64) -> String {
    match why.0 {
        // The clipping's limits, in the words it refuses them with.
        "too many region holes" | "input piece budget exhausted" | "boundary event budget exhausted" => TOO_MANY_HOLES.into(),
        // Each line is cut at each edge of the shape. At the pattern's own size it is the shape that has too much
        // in it.
        "geometry work budget exhausted" => if scale < 1.0 { TOO_MANY_LINES } else { TOO_MANY_HOLES }.into(),
        "candidate line budget exhausted" | "dash step budget exhausted" | "output mark budget exhausted" => TOO_MANY_LINES.into(),
        // A saved pattern is within these, so it is the scale that took it past them.
        "perpendicular spacing must be nonzero" => TOO_MANY_LINES.into(),
        "origin must be finite and within +/-100000 mm"
        | "deltas must be finite and within +/-100000 mm"
        | "dash lengths must be finite and within +/-100000 mm" => NO_LINES.into(),
        _ => why.to_string(),
    }
}

/// What `paint` makes of `region`, which is on paper, for fill `fill` of `drawing`. Refused with the reason alone.
fn painted(drawing: &Drawing, fill: u64, region: &Region2, paint: &FillPaint) -> std::result::Result<Group, String> {
    let items = match paint {
        FillPaint::Solid => vec![Item::Fill { region: region.clone() }],
        FillPaint::Hatch { pattern, pen_width_mm, scale, angle_deg } => {
            let pattern = drawing.hatch_pattern(*pattern).ok_or("pattern snapshot does not exist")?;
            hatched(&pattern.pattern, region, *pen_width_mm, *scale, *angle_deg)?
        }
    };
    let group = Group { object: fill, kind: ObjectKind::Fill, items };
    if group.records() > MAX_RECORDS {
        return Err(format!("fill exceeds {MAX_RECORDS} paper records"));
    }
    Scene::new(Vec2::new(1.0, 1.0), vec![group.clone()]).validate().map_err(|e| e.to_string())?;
    Ok(group)
}

/// The lines and dots of `pattern` in `region`, at `scale` and turned `angle_deg` degrees, drawn with a pen
/// `pen_width_mm` wide.
fn hatched(pattern: &Pattern, region: &Region2, pen_width_mm: f64, scale: f64, angle_deg: f64) -> std::result::Result<Vec<Item>, String> {
    // The hatcher takes straight sides, and few curves: no ellipse, no spline, no circle turned
    // with its view. A boundary with any curve is followed by straight sides, as a section's is.
    let curved = region.loops().flat_map(|ring| &ring.segs).any(|seg| !matches!(seg, Seg2::Line { .. }));
    let followed = curved.then(|| crate::drawing_view::polygonal(region));
    let laid = pattern.laid(scale, angle_deg).map_err(|e| e.to_string())?;
    let marks = laid.marks(followed.as_ref().unwrap_or(region)).map_err(|e| unhatched(e, scale))?;
    // Count the complete result before growing paper item storage. D6's
    // 40,000-mark cap does not by itself bound four-record filled dots.
    let records = marks.iter().fold(1usize, |count, mark| {
        count.saturating_add(match mark {
            Mark::Line { .. } => 2,
            Mark::Dot { .. } => 4,
        })
    });
    if records > MAX_RECORDS {
        return Err(TOO_MANY_LINES.into());
    }
    let mut items = Vec::new();
    items.try_reserve_exact(marks.len()).map_err(|_| "cannot allocate bounded hatch items")?;
    for mark in marks {
        items.push(match mark {
            Mark::Line { a, b } => Item::Stroke { path: vec![Seg2::Line { a, b }], closed: false, width_mm: pen_width_mm, pattern: None },
            Mark::Dot { at } => dot_item(at, pen_width_mm)?,
        });
    }
    Ok(items)
}

/// Fill `state` of `drawing` with `paint` in place of its own, alone on a scene of its sheet's size and where
/// the sheet would draw it: what the Hatch window shows while a value is dragged, before the drawing has it.
/// Refused with the reason alone, in the words an edit is refused with.
pub fn fill_preview(drawing: &Drawing, size_mm: Vec2, state: &FillState, paint: &FillPaint) -> std::result::Result<Scene, String> {
    let region = state.region.as_ref().ok_or(super::NOT_DRAWN)?;
    let back = Similarity2::new(1.0, 0.0, -state.origin_mm).ok_or(super::NOT_DRAWN)?;
    let group = painted(drawing, state.fill, &crate::drawing_view::similar(region, &back), paint)?;
    Ok(Scene::new(size_mm, vec![super::moved(&group, state.origin_mm)]))
}

/// The paint of `resolved`, whose region is on paper: a view's comes through [`on_paper`] first.
pub fn paper_group(drawing: &Drawing, resolved: &ResolvedSketchFill) -> Result<Group> {
    let error = |message: String| {
        bad(
            super::CMD,
            format!(
                "drawing {} sheet {} sketch {} fill {}: {message}",
                ids::encode(resolved.drawing),
                ids::encode(resolved.sheet),
                ids::encode(resolved.sketch),
                ids::encode(resolved.id)
            ),
        )
    };
    drawing.validate().map_err(|e| error(e.to_string()))?;
    if drawing.id != resolved.drawing
        || !drawing.sheet_fill(resolved.id).is_some_and(|fill| fill.sketch == resolved.sketch && fill.paint == resolved.paint)
        || !drawing.sheet_sketch(resolved.sketch).is_some_and(|sketch| drawing.sketch_sheet(sketch) == Some(resolved.sheet))
    {
        return Err(error("resolved fill owner or paint differs from its drawing record".into()));
    }
    painted(drawing, resolved.id, &resolved.region, &resolved.paint).map_err(error)
}

/// What a fill pick says where no closed region holds the point.
pub const NO_FILL_REGION: &str = "No closed region here.";

/// What a fill pick says in a region whose edges are not whole curves.
pub const UNCERTIFIED_FILL_REGION: &str = "This region can't be filled: its edges are not whole curves.";

/// One sketch's profile search for fill picks, kept in the drawings' cache and keyed as its strokes are.
pub(super) struct PickEntry {
    sketch: u64,
    source: Arc<SourceInputs>,
    context: Arc<SketchContext>,
    profiles: std::result::Result<Arc<SheetFillProfiles>, String>,
}

/// The profile of sketch `sketch`, of the drawing open, that a fill picked at `point_mm`, in the
/// sketch's own millimetres, takes ([`SheetFillProfiles::at`]): the innermost profile that holds the
/// point, with the complete boundary `drawing.sketch.fill` saves and the region it paints, in the
/// same millimetres. The sketch's profiles are searched once for its drawing as it is, kept in the
/// sheet's cache and keyed as its strokes are, so a Fill tool may ask on every hover: it searches
/// again only after an edit. Refused, in the engine's words, for a sketch that is gone, a search the
/// sketch's curves refuse, a region whose edges are not whole curves ([`UNCERTIFIED_FILL_REGION`]),
/// and a point in no closed region or not a finite number ([`NO_FILL_REGION`]).
pub fn fill_profile_at(s: &mut Session, sketch: u64, point_mm: Vec2) -> Result<SheetFillProfile> {
    match searched(s, sketch)?.at(point_mm) {
        FillPick::Profile(profile) => Ok(profile.clone()),
        FillPick::Uncertified => Err(EngineError::Other(UNCERTIFIED_FILL_REGION.into())),
        FillPick::Nothing => Err(EngineError::Other(NO_FILL_REGION.into())),
    }
}

/// The profiles of sketch `sketch` of the drawing open, searched once until an edit changes them.
fn searched(s: &mut Session, sketch: u64) -> Result<Arc<SheetFillProfiles>> {
    let d = s.drawing(super::CMD)?.clone();
    let (source, context) = s.drawing_scenes.sketch_inputs(&s.doc, &d);
    let cache = &mut s.drawing_scenes;
    cache.fill_picks.retain(|entry| Arc::ptr_eq(&entry.source, &source) && Arc::ptr_eq(&entry.context, &context));
    if let Some(entry) = cache.fill_picks.iter().find(|entry| entry.sketch == sketch) {
        return entry.profiles.clone().map_err(EngineError::Other);
    }
    #[cfg(test)]
    {
        cache.fill_searches += 1;
    }
    let profiles = d.sheet_fill_profiles(&s.doc, sketch).map(Arc::new).map_err(|e| e.to_string());
    cache.fill_picks.push(PickEntry { sketch, source, context, profiles: profiles.clone() });
    profiles.map_err(EngineError::Other)
}

/// What a fill picked at a point of a sheet takes ([`fill_under`]).
#[derive(Clone, Debug)]
pub struct FillTarget {
    pub sketch: u64,
    /// The profile, in the sketch's own millimetres.
    pub profile: SheetFillProfile,
    /// The profile's region as it lies on the sheet, in paper millimetres.
    pub on_paper: Region2,
}

/// The closed region a fill picked at paper point `point` of a sheet takes, of the sheet's drawn
/// `sketches`: its own and its views'. Where regions of several sketches hold the point, the one that
/// is smallest on paper. The sketches of the sheet's format are left out, as they are read-only. Each
/// sketch is searched once until an edit ([`searched`]), so this can be asked at every pointer move.
/// Refused as [`fill_profile_at`] is; a sketch that can't be searched says why only when no other can.
pub fn fill_under(s: &mut Session, sketches: &[SketchState], point: Vec2) -> Result<FillTarget> {
    let d = s.drawing(super::CMD)?.clone();
    let mut smallest: Option<(f64, FillTarget)> = None;
    let (mut any_searched, mut uncertified, mut failed) = (false, false, None);
    for state in sketches {
        let Some(record) = d.sheet_sketch(state.sketch).filter(|record| !record.format) else { continue };
        let own = match (record.owner.view(), &state.place) {
            (None, _) => point,
            (Some(_), Some(place)) => place.unapply(point),
            // Its view isn't drawn, so neither is the sketch.
            (Some(_), None) => continue,
        };
        let profiles = match searched(s, state.sketch) {
            Ok(profiles) => profiles,
            Err(error) => {
                failed = Some(error);
                continue;
            }
        };
        any_searched = true;
        match profiles.at(own) {
            FillPick::Profile(profile) => {
                let on_paper = match &state.place {
                    Some(place) => crate::drawing_view::similar(&profile.region, place),
                    None => profile.region.clone(),
                };
                let area = on_paper.area();
                if smallest.as_ref().is_none_or(|(least, _)| area < *least) {
                    smallest = Some((area, FillTarget { sketch: state.sketch, profile: profile.clone(), on_paper }));
                }
            }
            FillPick::Uncertified => uncertified = true,
            FillPick::Nothing => {}
        }
    }
    match (smallest, failed) {
        (Some((_, target)), _) => Ok(target),
        (None, _) if uncertified => Err(EngineError::Other(UNCERTIFIED_FILL_REGION.into())),
        (None, Some(error)) if !any_searched => Err(error),
        (None, _) => Err(EngineError::Other(NO_FILL_REGION.into())),
    }
}
