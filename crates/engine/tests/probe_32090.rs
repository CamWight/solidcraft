//! #32090 scratch probes: NEVER COMMITTED. The heavy lane copies this file to
//! `crates/engine/tests/probe_32090.rs`, adds it to `crates/engine/tests/integration.rs`, runs it in
//! the `ci` profile, then removes both (steps in `.scratch/dimension-panel/slice1-engine-notes.md`).
//!
//! - M1: `hole_callout::resolve` on a Hole feature patterned into 12 x 12 = 144, 25 x 20 = 500 and
//!   50 x 30 = 1500 holes: the count, and the median and range of 20 timed calls (decision line 20 ms).
//! - M2: `edit_preview_scene` on a top view of the 144-hole plate with 200 dimensions (each hole's
//!   diameter, then 56 more on the first holes): a draft without `{qty}` and one with it, alternating,
//!   20 of each; median and range (decision line 8 ms).
//!
//! Timing as docs/perf.md does it: medians with the range, alternating the two cases in one process,
//! after a warm-up call each. Report the machine and the build profile with the numbers.

use serde_json::{Value, json};
use solidcraft_doc::drawing::hole_callout::{HoleRef, Resolution, resolve};
use solidcraft_engine::schema::drawing_dimension::EditParams;
use std::time::Instant;

fn run(s: &mut crate::Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A plate with a Ø3 hole `H` through it at (10, 10), patterned `cols` along X and `rows` along Y,
/// 10 mm apart (`P`), with 10 mm of plate past the last hole each way.
fn plate(cols: u32, rows: u32) -> crate::Session {
    let mut s = crate::session();
    let (length, width) = (f64::from(cols) * 10.0 + 10.0, f64::from(rows) * 10.0 + 10.0);
    run(&mut s, "solid.box", json!({"length": length, "width": width, "height": 8, "corner": [0, 0, 0], "body_name": "Plate"}));
    run(&mut s, "solid.hole", json!({"position": [10, 10, 8], "diameter": 3, "name": "H"}));
    let pattern = json!({"features": ["H"], "dir1": [1, 0, 0], "count1": cols, "spacing1": 10, "dir2": [0, 1, 0], "count2": rows, "spacing2": 10, "name": "P"});
    run(&mut s, "solid.pattern.rectangular", pattern);
    s
}

/// Median, fastest and slowest of `ms`.
fn spread(mut ms: Vec<f64>) -> (f64, f64, f64) {
    ms.sort_by(f64::total_cmp);
    let n = ms.len();
    let median = if n % 2 == 0 { (ms[n / 2 - 1] + ms[n / 2]) * 0.5 } else { ms[n / 2] };
    (median, ms[0], ms[n - 1])
}

fn timed(f: &mut dyn FnMut()) -> f64 {
    let t = Instant::now();
    f();
    t.elapsed().as_secs_f64() * 1000.0
}

#[test]
fn probe_32090_m1_quantity_resolve() {
    for (cols, rows) in [(12u32, 12u32), (25, 20), (50, 30)] {
        let t = Instant::now();
        let s = plate(cols, rows);
        let built_s = t.elapsed().as_secs_f64();
        let hole = HoleRef { feature: s.doc.find_feature("H").map(|f| f.id).unwrap(), point: None };
        let count = match resolve(&s.doc, &s.model, &hole).unwrap() {
            Resolution::Resolved { callout } => callout.count,
            other => panic!("{cols}x{rows}: {other:?}"),
        };
        let ms: Vec<f64> = (0..20).map(|_| timed(&mut || drop(std::hint::black_box(resolve(&s.doc, &s.model, &hole))))).collect();
        let (median, min, max) = spread(ms);
        println!("M1 copies={} count={count} median_ms={median:.3} range_ms={min:.3}..{max:.3} (model built in {built_s:.1} s)", cols * rows);
    }
}

#[test]
fn probe_32090_m2_edit_preview() {
    let mut s = plate(12, 12);
    run(&mut s, "drawing.create", json!({}));
    let view = run(&mut s, "drawing.view.base", json!({"sheet": "Sheet 1", "view": "top", "scale": "1:1", "position_mm": [200, 150]}))["view"].clone();
    // Each hole's rim, 1.5 from its centre along X; then 56 more on the first holes, for 200.
    let rims: Vec<[f64; 3]> = (0..144).map(|k| [11.5 + f64::from(k % 12) * 10.0, 10.0 + f64::from(k / 12) * 10.0, 8.0]).collect();
    let mut ids = Vec::new();
    for rim in rims.iter().chain(rims.iter().take(56)) {
        let added = run(&mut s, "drawing.dimension.add", json!({"view": view, "kind": {"radial": {"edge": rim}}}));
        ids.push(added["dimension"].clone());
    }
    assert_eq!(ids.len(), 200);
    // The page drawn once, so the preview reads the views' boxes as the sheet page has them.
    run(&mut s, "drawing.scene", json!({"sheet": "Sheet 1"}));
    let request = |text: &str, decimals: u8| -> EditParams {
        serde_json::from_value(json!({"dimension": ids[0], "set": {"override_text": text, "decimals": decimals}})).unwrap()
    };
    let drafts = [("without {qty}", "{value} THRU"), ("with {qty}", "{qty}× {value} THRU")];
    let preview = solidcraft_engine::cmd::drawing_dimension_edit_preview;
    for (_, text) in drafts {
        preview(&s, &request(text, 1)).unwrap_or_else(|e| panic!("{text}: {e}"));
    }
    let mut times: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    for round in 0..20u8 {
        // A new draft each time, as typing makes: the decimals change with the round.
        let decimals = round % 4;
        for (i, (_, text)) in drafts.iter().enumerate() {
            let draft = request(text, decimals);
            times[i].push(timed(&mut || drop(std::hint::black_box(preview(&s, &draft)))));
        }
    }
    for (i, (name, _)) in drafts.iter().enumerate() {
        let (median, min, max) = spread(times[i].clone());
        println!("M2 200 dimensions {name}: median_ms={median:.3} range_ms={min:.3}..{max:.3}");
    }
}
