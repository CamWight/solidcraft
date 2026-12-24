//! The open drawing's fill patterns (#38701): what the Fill Patterns window lists and does. A built-in
//! pattern or a pattern file (.pat) is added, and one no fill uses is deleted, each by its own command
//! and so in one undo step. The window reads the drawing every frame, so an undo shows at once.
// The window comes next; until then only the tests call this.
#![allow(dead_code)]

use serde_json::{Value, json};
use solidcraft_engine::doc::drawing::hatch::Pattern;
use solidcraft_engine::doc::drawing::{Drawing, FillPaint};
use solidcraft_engine::doc::ids;

use crate::SolveApp;

const IMPORT: &str = "drawing.pattern.import";
const DELETE: &str = "drawing.pattern.delete";
/// The most of a pattern file that is read: as much as the command's reader takes.
const MAX_FILE_BYTES: usize = 1 << 20;

/// The patterns the app brings, as the command names them, with their names on screen.
pub(super) const BUILT_IN: [(&str, &str); 2] = [("lines_45", "ui.drawing_patterns.lines_45"), ("cross_hatch", "ui.drawing_patterns.cross_hatch")];

/// One pattern of the drawing.
#[derive(Debug, PartialEq)]
pub(super) struct Listed {
    pub(super) id: u64,
    /// Its name in the file it came from, or a built-in's own in the app's language.
    pub(super) name: String,
    /// How many fills use it: it can be deleted only when none does.
    pub(super) fills: usize,
}

/// The drawing's patterns by name: it keeps them by id, which says nothing to a person.
pub(super) fn listed(drawing: &Drawing) -> Vec<Listed> {
    let mut fills = std::collections::HashMap::<u64, usize>::new();
    for fill in &drawing.fills {
        if let FillPaint::Hatch { pattern, .. } = fill.paint {
            *fills.entry(pattern).or_default() += 1;
        }
    }
    let used = |id: u64| fills.get(&id).copied().unwrap_or_default();
    let mut list: Vec<Listed> =
        drawing.patterns.iter().map(|record| Listed { id: record.id, name: title(&record.pattern), fills: used(record.id) }).collect();
    list.sort_by_cached_key(|one| (one.name.to_lowercase(), one.id));
    list
}

fn title(pattern: &Pattern) -> String {
    let [(_, lines), (_, cross)] = BUILT_IN;
    if *pattern == Pattern::lines_45() {
        solidcraft_ui_text::tr_by_id(lines).to_owned()
    } else if *pattern == Pattern::cross_hatch() {
        solidcraft_ui_text::tr_by_id(cross).to_owned()
    } else {
        pattern.name.clone()
    }
}

/// The scale typed for a pattern file: 1 while the field is empty, none when it isn't above 0.
pub(super) fn file_scale(typed: &str) -> Option<f64> {
    if typed.trim().is_empty() {
        return Some(1.0);
    }
    typed.trim().parse::<f64>().ok().filter(|scale| scale.is_finite() && *scale > 0.0)
}

/// Adds built-in `name` ([`BUILT_IN`]) to the open drawing: its new id, or why it was refused.
pub(super) fn add_built_in(app: &mut SolveApp, name: &str) -> Result<Vec<u64>, String> {
    app.run(IMPORT, json!({"kind": "builtin", "pattern": name})).map(|reply| added(&reply))
}

/// Adds every pattern of the file at `path`, its lengths read in inches or millimetres and multiplied
/// by `scale`: all of them or none. Their new ids, or why the file was refused.
pub(super) fn add_file(app: &mut SolveApp, path: &str, inches: bool, scale: f64) -> Result<Vec<u64>, String> {
    let bytes = solidcraft_engine::io::vfs::read(path, MAX_FILE_BYTES).map_err(|error| format!("{path}: {error}"))?;
    // Names and numbers are plain ASCII, so a letter the file wrote another way can only be in a
    // description or a comment: it is replaced there, not a reason to refuse the file.
    let source = String::from_utf8_lossy(&bytes);
    let units = if inches { "inches" } else { "mm" };
    app.run(IMPORT, json!({"kind": "pat", "source": source, "units": units, "scale": scale})).map(|reply| added(&reply))
}

/// Asks for a pattern file, then adds it ([`add_file`]). `then` hears the answer, only when a file was
/// picked and the same drawing is still open.
pub(super) fn pick_file(app: &mut SolveApp, inches: bool, scale: f64, then: impl FnOnce(&mut SolveApp, Result<Vec<u64>, String>) + 'static) {
    let owner = (app.session.uid, app.session.open_drawing);
    app.pick_open_for(&["pat"], move |app, path| {
        if let Some(path) = path.filter(|_| super::active(app) && owner == (app.session.uid, app.session.open_drawing)) {
            let answer = add_file(app, &path, inches, scale);
            then(app, answer);
        }
    });
}

/// Deletes pattern `id`; the drawing refuses while a fill uses it.
pub(super) fn delete(app: &mut SolveApp, id: u64) -> Result<(), String> {
    app.run(DELETE, json!({"pattern": ids::encode(id)})).map(drop)
}

/// The ids a `drawing.pattern.import` reply names.
fn added(reply: &Value) -> Vec<u64> {
    reply["patterns"].as_array().into_iter().flatten().filter_map(|pattern| ids::decode(pattern["id"].as_str()?)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::Harness;

    fn drawing_open() -> Harness {
        let mut h = Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        super::super::enter(&mut h.app, true).unwrap();
        h.app.run("drawing.create", json!({})).unwrap();
        h.frames(4);
        h
    }

    fn patterns(h: &Harness) -> Vec<(String, usize)> {
        listed(h.app.session.drawing("test").unwrap()).into_iter().map(|one| (one.name, one.fills)).collect()
    }

    /// Built-ins and a file's patterns are listed by name, each addition one undo step; inches and the
    /// scale count for the file's lengths; a file that can't be read adds nothing and says why.
    #[test]
    fn patterns_are_added_from_the_app_and_from_a_file() {
        let mut h = drawing_open();
        assert!(patterns(&h).is_empty());
        for (name, _) in BUILT_IN {
            let steps = h.app.session.undo.len();
            assert_eq!(add_built_in(&mut h.app, name).unwrap().len(), 1);
            assert_eq!(h.app.session.undo.len(), steps + 1);
        }
        assert_eq!(patterns(&h), [("45° lines".to_owned(), 0), ("Cross hatch".to_owned(), 0)]);

        let file = h.dir.join("shop.pat").to_string_lossy().into_owned();
        // A description in Latin-1 (0xE9) and two patterns, as a shop's own file may have.
        std::fs::write(&file, b"*STEEL, acier tremp\xE9\r\n45, 0,0, 0,2\r\n*RUBBER\r\n45, 0,0, 0,1, 3,-1\r\n\r\n").unwrap();
        let steps = h.app.session.undo.len();
        let made = add_file(&mut h.app, &file, true, 2.0).unwrap();
        assert_eq!((made.len(), h.app.session.undo.len()), (2, steps + 1), "the whole file in one undo step");
        let drawing = h.app.session.drawing("test").unwrap().clone();
        let steel = &drawing.hatch_pattern(made[0]).unwrap().pattern;
        assert_eq!((steel.name.as_str(), steel.families[0].delta_y), ("STEEL", 2.0 * 25.4 * 2.0));
        assert!(patterns(&h).contains(&("RUBBER".to_owned(), 0)));
        h.app.run("edit.undo", json!({})).unwrap();
        assert_eq!(patterns(&h).len(), 2, "one Undo takes both away");

        std::fs::write(&file, "*BROKEN\n45, 0,0\n\n").unwrap();
        let steps = h.app.session.undo.len();
        assert!(add_file(&mut h.app, &file, false, 1.0).unwrap_err().contains("line 2"));
        assert!(add_file(&mut h.app, &h.dir.join("none.pat").to_string_lossy(), false, 1.0).unwrap_err().contains("none.pat"));
        assert_eq!((patterns(&h).len(), h.app.session.undo.len()), (2, steps), "nothing changes");
    }

    /// A pattern counts the fills that use it and stays while one does; one nobody uses goes, in one
    /// undo step.
    #[test]
    fn a_pattern_in_use_is_kept() {
        let mut h = drawing_open();
        let lines = add_built_in(&mut h.app, "lines_45").unwrap()[0];
        let cross = add_built_in(&mut h.app, "cross_hatch").unwrap()[0];
        let sheet = ids::encode(h.app.session.drawing("test").unwrap().sheets[0].id);
        let sketch = h.app.run("drawing.sketch.create", json!({"owner": sheet})).unwrap()["sketch"].clone();
        h.app.run("sketch.rectangle.two_point", json!({"p0": [15, 10], "p1": [55, 30]})).unwrap();
        h.app.run("sketch.finish", json!({})).unwrap();
        let read = h.app.run("drawing.fill.profiles", json!({"sketch": sketch})).unwrap();
        let boundary = read["fill_profiles"]["boundaries"][0].clone();
        let paint = json!({"kind": "hatch", "pattern": ids::encode(lines), "pen_width_mm": 0.25});
        h.app.run("drawing.sketch.fill", json!({"sketch": sketch, "boundary": boundary, "paint": paint})).unwrap();
        assert_eq!(patterns(&h), [("45° lines".to_owned(), 1), ("Cross hatch".to_owned(), 0)]);

        let steps = h.app.session.undo.len();
        assert!(delete(&mut h.app, lines).unwrap_err().contains("still referenced"));
        assert_eq!(h.app.session.undo.len(), steps);
        delete(&mut h.app, cross).unwrap();
        assert_eq!((patterns(&h), h.app.session.undo.len()), (vec![("45° lines".to_owned(), 1)], steps + 1));
        h.app.run("edit.undo", json!({})).unwrap();
        assert_eq!(patterns(&h).len(), 2);
    }

    /// The pattern file picker offers `.pat` files and adds the one picked; a cancel adds nothing.
    #[test]
    fn the_picker_adds_the_file_picked() {
        let mut h = drawing_open();
        let file = h.dir.join("shop.pat").to_string_lossy().into_owned();
        std::fs::write(&file, "*STEEL\n45, 0,0, 0,2\n\n").unwrap();
        for (answer, want) in [(None, 0), (Some(file), 1)] {
            h.app.services.pick_open = Some(Box::new(move |filters| {
                assert_eq!(filters[0].extensions, ["pat"]);
                Box::pin(std::future::ready(answer.clone()))
            }));
            pick_file(&mut h.app, false, 1.0, |_, answer| assert_eq!(answer.map(|ids| ids.len()), Ok(1)));
            h.frames(4);
            assert_eq!(patterns(&h).len(), want);
        }
    }

    /// Any text in the scale field is a scale the command takes, or none: never a panic.
    #[test]
    fn any_scale_typed_is_one_the_command_takes_or_none() {
        assert_eq!((file_scale(""), file_scale(" 2.5 "), file_scale("1e-3")), (Some(1.0), Some(2.5), Some(0.001)));
        for bad in ["0", "-1", "-0", "NaN", "inf", "1e999", "two", "1,5"] {
            assert_eq!(file_scale(bad), None, "{bad}");
        }
        let letters: Vec<char> = "0123456789.-+eE infa∞".chars().collect();
        let mut state = 7u64;
        for _ in 0..20_000 {
            let mut text = String::new();
            for _ in 0..8 {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text.push(letters[(state >> 33) as usize % letters.len()]);
            }
            if let Some(scale) = file_scale(&text) {
                assert!(scale.is_finite() && scale > 0.0, "{text}: {scale}");
            }
        }
    }
}
