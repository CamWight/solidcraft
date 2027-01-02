//! Hole callouts (W29a, #7605): what a drawing's callout of one hole says, worked out from the
//! model's Hole feature ([`solidcraft_doc::drawing::hole_callout`]). Read-only: nothing is saved
//! and nothing is placed on a sheet. It works with a drawing open or with none; with one open,
//! the drawing's fixed unit and its content language are the defaults.

use serde_json::Value;
use solidcraft_doc::display_units::DecimalMarker;
use solidcraft_doc::drawing::Units;
use solidcraft_doc::drawing::hole_callout::{self, CountPlace, DEFAULT_DECIMALS, HoleRef, Resolution, TextStyle};
use solidcraft_doc::expr;

use super::CommandSpec;
use crate::params::bad;
use crate::schema::hole_callout::{CalloutParams, CalloutResult, CalloutValues, DecimalsParam, HoleResult};
use crate::schema::{TypedContract, output_schema_for};
use crate::{Result, Session};

const CMD: &str = "drawing.hole_callout";
const CONTRACT: TypedContract<CalloutParams> = TypedContract::new();

pub static COMMANDS: &[CommandSpec] = &[CommandSpec::new(CMD, "Hole Callout", crate::checked!("drawing.hole_callout", callout))
    .icon("inspect")
    .any_part()
    .noundo()
    .contract(&CONTRACT)
    .output(output_schema_for::<CalloutResult>)
    .params(
        "feature: the Hole feature's id; point?: its sketch point id (one of the holes it drills at sketch points; none for a hole placed by \
         position); units?: a length unit (mm, in, yd, …; default the open drawing's fixed unit, else the design's); decimals?: 0…6 (default 2; \
         inches show at least 3; without it, a drawing that writes fractions of an inch writes them here too); language?: the content language, a BCP 47 tag (default the open drawing's, else en), which a through hole's word follows; \
         numbers take the open drawing's decimal mark (its profile's, as its dimensions'), else a point; count?: before (default, `2× ⌀6 THRU`), after (`⌀6 THRU (x2)`) or none, where the count of holes alike goes → hole: {feature, \
         point?}; status: resolved | suppressed (the feature is) | failed (it did not evaluate; a later feature removed the hole, moved it \
         some way other than solid.move, or changed its diameter or depth; or it is in sheet metal, not supported yet) | lost (the feature or \
         the point is gone; never moved to another hole); reason? (failed, lost); callout? {count (holes the feature drills and the copies of them, made by later patterns and mirrors, that read alike), unlike? (copies and holes of the feature that read otherwise, not counted), diameter (the \
         drilled one), thread? (its standard designation: M8x1, a coarse one without its pitch, M8), thread_class? (the feature's, such as 6H or 2B), hand? (right | left, with thread; the text writes the thread as ISO 965-1 and ASME B1.1 designate it: M22x1-6H-LH, 1/4-20 UNC-2B-LH), thread_depth? (from the face the hole starts on, past any counterbore or countersink), extent (this hole's): {type: through} | {type: blind, depth (from the face the \
         hole starts on)}, form: {type: simple} | {type: drilled, tip_angle} | {type: counterbore, diameter, depth} | {type: countersink, \
         diameter, angle}, start, start_face, direction (in the model as it is now, after a solid.move of the body, in the hole's own \
         component)} in mm and radians; lines?, text? (the lines joined by newlines). Works with a drawing open or with none. Holes of other \
         features are not supported yet",
    )];

/// How a callout or a chamfer note is written: `units`, `decimals` and `language` as given, else, with a
/// drawing open, its fixed unit and its language, and without one the design's unit and English. Without `decimals` a
/// drawing that writes fractions of an inch writes them here too.
pub(super) fn text_style(
    s: &Session,
    units: Option<String>,
    decimals: Option<DecimalsParam>,
    language: Option<String>,
    count: CountPlace,
    cmd: &str,
) -> Result<TextStyle> {
    let drawing = s.open_drawing.and_then(|id| s.doc.drawing(id));
    let units = match (units, drawing.map(|d| &d.units)) {
        (Some(u), _) => u,
        (None, Some(Units::Fixed { unit })) => unit.clone(),
        (None, _) => expr::length_unit_or_mm(&s.doc.units).to_string(),
    };
    let language = language.or_else(|| drawing.map(|d| d.language.clone())).unwrap_or_else(|| "en".to_string());
    let format = drawing.filter(|_| decimals.is_none()).map(|d| d.length_format).unwrap_or_default();
    // The open drawing's decimal mark, as its dimensions'; a point with none open.
    let marker = drawing.map_or(DecimalMarker::Point, |d| d.decimal_marker());
    let decimals = decimals.map_or(DEFAULT_DECIMALS, |d| d.0);
    let as_saved = drawing.is_some_and(|d| d.prints_as_saved);
    let style = TextStyle { format, ..crate::drawing_hardware_callout::text_style(units, decimals, language, count, marker, as_saved) };
    style.validate().map_err(|e| bad(cmd, e.to_string()))?;
    Ok(style)
}

fn callout(s: &mut Session, p: &Value) -> Result<Value> {
    let request: CalloutParams = crate::schema::read(CMD, p)?;
    let style = text_style(s, request.units, request.decimals, request.language, request.count.into(), CMD)?;
    let hole = HoleRef { feature: request.feature.0, point: request.point };
    let resolution = hole_callout::resolve(&s.doc, &s.model, &hole).map_err(|e| bad(CMD, e.to_string()))?;
    let mut reply = CalloutResult {
        hole: HoleResult { feature: hole.feature, point: hole.point },
        status: String::new(),
        reason: None,
        callout: None,
        lines: None,
        text: None,
        param_warnings: Vec::new(),
    };
    match &resolution {
        Resolution::Resolved { callout } => {
            let lines = hole_callout::text(callout, &style).map_err(|e| bad(CMD, e.to_string()))?;
            reply.status = "resolved".into();
            reply.callout = Some(CalloutValues::from(callout));
            reply.text = Some(lines.join("\n"));
            reply.lines = Some(lines);
        }
        Resolution::Suppressed => reply.status = "suppressed".into(),
        Resolution::Failed { reason } => {
            reply.status = "failed".into();
            reply.reason = Some(reason.clone());
        }
        Resolution::Lost { reason } => {
            reply.status = "lost".into();
            reply.reason = Some(reason.clone());
        }
    }
    serde_json::to_value(&reply).map_err(|e| bad(CMD, e.to_string()))
}
