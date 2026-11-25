use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::*;
use crate::schema::tests::conforms;
use crate::tests::Folder;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, p: Value) -> String {
    s.execute(CMD, &p).err().map(|e| e.to_string()).unwrap_or_else(|| panic!("packed: {p}"))
}

/// A box `height` mm high called Plate, saved at `path`.
fn save_box(path: &str, height: f64) {
    let mut part = Session::default();
    run(&mut part, "solid.box", json!({"length": 10, "width": 20, "height": height, "body_name": "Plate"}));
    run(&mut part, "file.save", json!({"path": path}));
}

fn volume(s: &mut Session) -> f64 {
    run(s, "inspect.measure", json!({}))["total"]["volume_mm3"].as_f64().unwrap()
}

/// A design saved at `path` linking each of `parts`.
fn assembly(path: &str, parts: &[&str]) -> Session {
    let mut s = Session::default();
    for part in parts {
        run(&mut s, "component.insert_design", json!({"path": part}));
    }
    run(&mut s, "file.save", json!({"path": path}));
    s
}

/// Each entry of the pack at `path`, by name, unpacked into `into`.
fn unpack(path: &str, into: &Path) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut entries = Vec::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        let name = file.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        let to = into.join(&name);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(&to, &bytes).unwrap();
        entries.push((name, bytes));
    }
    entries
}

/// A pack holds the design at the top level and each design its links name once under
/// `designs/`, byte for byte; unpacked anywhere it opens with every link found and the same
/// model. The design, its file and its links are left as they were.
#[test]
fn a_pack_opens_anywhere_with_every_link_found() {
    let folder = Folder::new("pack-links");
    std::fs::create_dir_all(folder.0.join("parts")).unwrap();
    std::fs::create_dir_all(folder.0.join("asm")).unwrap();
    let plate = folder.path("parts/plate.solidcraft");
    save_box(&plate, 30.0);
    let case = folder.path("asm/case.solidcraft");
    // Two placements of one linked design: one file in the pack.
    let mut s = assembly(&case, &[&plate, &plate]);
    let (before, saved, doc) = (volume(&mut s), std::fs::read(&case).unwrap(), s.doc.clone());
    let zip = folder.path("out.zip");
    let reply = run(&mut s, CMD, json!({"path": zip, "include_outside": true}));
    let schema = output_schema_for::<PackResult>();
    assert!(conforms(schema.as_value(), schema.as_value(), &reply), "{reply}");
    assert_eq!(
        (&reply["design"], &reply["designs"][0]["entry"], &reply["deeper"]),
        (&json!("case.solidcraft"), &json!("designs/plate.solidcraft"), &json!([]))
    );
    assert_eq!(reply["designs"].as_array().map(Vec::len), Some(1), "{reply}");
    assert_eq!(reply["bytes"].as_u64(), Some(std::fs::metadata(&zip).unwrap().len()));
    let elsewhere = Folder::new("pack-links-unpacked");
    let entries = unpack(&zip, &elsewhere.0);
    let names: Vec<&str> = entries.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["designs/plate.solidcraft", "case.solidcraft"]);
    assert_eq!(entries[0].1, std::fs::read(&plate).unwrap(), "byte for byte");
    let mut opened = Session::default();
    run(&mut opened, "doc.open", json!({"path": elsewhere.path("case.solidcraft")}));
    let links = run(&mut opened, "component.links", json!({}));
    for link in links["links"].as_array().unwrap() {
        assert_eq!(link["found"], true, "{links}");
        assert_eq!(super::absolute(Path::new(link["file"].as_str().unwrap())), super::absolute(&elsewhere.0.join("designs/plate.solidcraft")));
    }
    assert!((volume(&mut opened) - before).abs() < 1e-6);
    // Nothing here changed.
    assert_eq!(std::fs::read(&case).unwrap(), saved);
    assert!(std::sync::Arc::ptr_eq(&doc, &s.doc) && !s.is_dirty() && s.path.as_deref() == Some(case.as_str()));
}

/// Linked files of one name are numbered apart, and a linked design's own links are listed, not
/// followed: the pack goes one level deep.
#[test]
fn names_are_numbered_apart_and_deeper_links_listed() {
    let folder = Folder::new("pack-names");
    for dir in ["a", "b"] {
        std::fs::create_dir_all(folder.0.join(dir)).unwrap();
    }
    let (first, second, bolt) = (folder.path("a/plate.solidcraft"), folder.path("b/plate.solidcraft"), folder.path("b/bolt.solidcraft"));
    save_box(&first, 30.0);
    save_box(&bolt, 5.0);
    assembly(&second, &[&bolt]);
    let mut s = assembly(&folder.path("case.solidcraft"), &[&first, &second]);
    let reply = run(&mut s, CMD, json!({"path": folder.path("case.zip")}));
    let entries: Vec<&str> = reply["designs"].as_array().unwrap().iter().map(|d| d["entry"].as_str().unwrap()).collect();
    assert_eq!(entries, ["designs/plate.solidcraft", "designs/plate-2.solidcraft"]);
    // The file the second plate's link names, found from the file that plate was copied from.
    let from = reply["designs"][1]["file"].as_str().unwrap();
    let named = super::absolute(&super::resolve(Some(from), "bolt.solidcraft"));
    assert_eq!(reply["deeper"], json!([{"design": "designs/plate-2.solidcraft", "path": named.to_string_lossy()}]));
    assert_eq!(std::fs::read(&named).unwrap(), std::fs::read(&bolt).unwrap(), "the bolt is the file named");
    let elsewhere = Folder::new("pack-names-unpacked");
    unpack(&folder.path("case.zip"), &elsewhere.0);
    let mut opened = Session::default();
    run(&mut opened, "doc.open", json!({"path": elsewhere.path("case.solidcraft")}));
    let links = run(&mut opened, "component.links", json!({}));
    assert!(links["links"].as_array().unwrap().iter().all(|l| l["found"] == true), "{links}");
}

/// A design with no file or unsaved changes, a path that isn't a .zip, and a link to a file that
/// can't be read, a device, a network location not allowed, the design itself or anything that
/// isn't a design are refused, and nothing is written. A refused link is named by its path, never
/// by what the file holds, and one judged from its text asks nothing of the disk.
#[test]
fn what_cant_be_packed_is_refused_and_nothing_is_written() {
    let folder = Folder::new("pack-refused");
    let zip = folder.path("out.zip");
    let mut s = Session::default();
    assert!(refused(&mut s, json!({"path": zip})).contains("no file yet"));
    let plate = folder.path("plate.solidcraft");
    save_box(&plate, 30.0);
    let case = folder.path("case.solidcraft");
    let mut s = assembly(&case, &[&plate]);
    for (path, why) in [
        (json!(folder.path("out.svg")), "path must be a .zip file"),
        (json!(folder.path("zip")), "path must be a .zip file"),
        (json!(format!("{}.zip", "a".repeat(MAX_PATH_BYTES))), "path must be a .zip file"),
        (json!(5), "path"),
    ] {
        let e = refused(&mut s, json!({"path": path}));
        assert!(e.contains(why), "{path}: {e}");
    }
    assert!(refused(&mut s, json!({})).contains("path"));
    run(&mut s, "solid.box", json!({"length": 1, "width": 1, "height": 1}));
    assert!(refused(&mut s, json!({"path": zip})).contains("unsaved changes"));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "file.save", json!({}));
    // Not a design: refused by its link alone.
    std::fs::write(&plate, "a key that must never be copied").unwrap();
    let e = refused(&mut s, json!({"path": zip}));
    assert!(e.contains("not a design file") && !e.contains("never be copied"), "{e}");
    std::fs::remove_file(&plate).unwrap();
    assert!(refused(&mut s, json!({"path": zip})).contains("plate.solidcraft"));
    // Links judged from their text before the disk is asked.
    for (link, why) in [(r"\\server\share\plate.solidcraft", "network location"), ("NUL", "device"), (case.as_str(), "its own link")] {
        let component = *s.doc.links.keys().next().unwrap();
        s.doc_mut().links.get_mut(&component).unwrap().path = link.to_string();
        run(&mut s, "file.save", json!({}));
        let calls = solidcraft_io::vfs::file_calls();
        let e = refused(&mut s, json!({"path": zip, "include_outside": true}));
        assert!(e.contains(why), "{link}: {e}");
        assert_eq!(solidcraft_io::vfs::file_calls(), calls, "{link}: nothing asked of the disk");
    }
    // More than a pack holds in all: refused from the files' sizes, before any is read.
    let big = folder.path("big.solidcraft");
    std::fs::File::create(&big).unwrap().set_len(solidcraft_io::MAX_PACK_BYTES + 1).unwrap();
    let component = *s.doc.links.keys().next().unwrap();
    s.doc_mut().links.get_mut(&component).unwrap().path = big.clone();
    run(&mut s, "file.save", json!({}));
    let e = refused(&mut s, json!({"path": zip}));
    assert!(e.contains("a pack holds at most 1024 MiB"), "{e}");
    std::fs::remove_file(&big).unwrap();
    assert!(!Path::new(&zip).exists());
}

/// A design saved as JSON goes in the pack as JSON, its link pointing into the pack.
#[test]
fn a_json_design_is_packed_as_json() {
    let folder = Folder::new("pack-json");
    let plate = folder.path("plate.solidcraft");
    save_box(&plate, 30.0);
    let case = folder.path("case.json");
    let mut s = assembly(&case, &[&plate]);
    let zip = folder.path("out.zip");
    assert_eq!(run(&mut s, CMD, json!({"path": zip}))["design"], json!("case.json"));
    let elsewhere = Folder::new("pack-json-unpacked");
    let entries = unpack(&zip, &elsewhere.0);
    let top = entries.iter().find(|(name, _)| name == "case.json").map(|(_, bytes)| bytes).unwrap();
    let top: Value = serde_json::from_slice(top).unwrap();
    assert!(top.to_string().contains("designs/plate.solidcraft"), "{top}");
}

/// A pack carries at most `MAX_PACK_DESIGNS` linked files: one more is refused from the links alone.
#[test]
fn a_pack_carries_at_most_its_designs() {
    let folder = Folder::new("pack-cap");
    let plate = folder.path("plate.solidcraft");
    save_box(&plate, 30.0);
    let case = folder.path("case.solidcraft");
    let mut s = assembly(&case, &[&plate]);
    let link = s.doc.links.values().next().cloned().unwrap();
    let mut files = |n: usize| {
        s.doc_mut().links = (1..=n as u64)
            .map(|i| {
                let mut link = link.clone();
                link.path = folder.path(&format!("part-{i}.solidcraft"));
                (i, link)
            })
            .collect();
        packed_files(&s, &case, false).map(|(files, _)| files.len()).map_err(|e| e.to_string())
    };
    assert_eq!(files(MAX_PACK_DESIGNS), Ok(MAX_PACK_DESIGNS));
    let e = files(MAX_PACK_DESIGNS + 1).unwrap_err();
    assert!(e.contains("a pack holds at most 256"), "{e}");
}

/// A drawing's source is packed as a link's file is: the design's links and drawings all point
/// into the pack, and unpacked anywhere the design opens with its part, its drawings and the
/// file a drawing draws. A drawing of the design itself names no file, and stays so.
#[test]
fn a_pack_carries_the_files_its_drawings_draw() {
    let folder = Folder::new("pack-drawings");
    std::fs::create_dir_all(folder.0.join("parts")).unwrap();
    std::fs::create_dir_all(folder.0.join("asm")).unwrap();
    let (plate, block) = (folder.path("parts/plate.solidcraft"), folder.path("parts/block.solidcraft"));
    save_box(&plate, 30.0);
    save_box(&block, 5.0);
    let case = folder.path("asm/case.solidcraft");
    let mut s = assembly(&case, &[&plate]);
    for p in [json!({}), json!({"source": block})] {
        run(&mut s, "drawing.create", p);
        run(&mut s, "drawing.close", json!({}));
    }
    run(&mut s, "file.save", json!({}));
    let zip = folder.path("out.zip");
    let reply = run(&mut s, CMD, json!({"path": zip, "include_outside": true}));
    let entries: Vec<&str> = reply["designs"].as_array().unwrap().iter().map(|d| d["entry"].as_str().unwrap()).collect();
    assert_eq!(entries, ["designs/plate.solidcraft", "designs/block.solidcraft"], "{reply}");
    let elsewhere = Folder::new("pack-drawings-unpacked");
    let unpacked = unpack(&zip, &elsewhere.0);
    let entry = |name: &str| unpacked.iter().find(|(n, _)| n == name).map(|(_, bytes)| bytes.clone()).unwrap();
    assert_eq!(entry("designs/block.solidcraft"), std::fs::read(&block).unwrap(), "byte for byte");
    // The design in the pack names the entries.
    let top = solidcraft_io::read_design(&entry("case.solidcraft")).unwrap();
    assert!(top.links.values().all(|l| l.path == "designs/plate.solidcraft"), "{:?}", top.links);
    let mut sources: Vec<Option<String>> = top.drawings.iter().flat_map(|d| d.sources.iter().map(|s| s.path.clone())).collect();
    sources.sort();
    assert_eq!(sources, [None, Some("designs/block.solidcraft".to_string())]);
    // Unpacked elsewhere: the part found, both drawings, and the drawn file beside it.
    let mut opened = Session::default();
    run(&mut opened, "doc.open", json!({"path": elsewhere.path("case.solidcraft")}));
    let links = run(&mut opened, "component.links", json!({}));
    assert!(links["links"].as_array().unwrap().iter().all(|l| l["found"] == true), "{links}");
    assert_eq!(opened.doc.drawings.len(), 2);
    let drawn: Vec<PathBuf> =
        opened.doc.drawings.iter().flat_map(|d| d.sources.iter().filter_map(|s| s.path.as_deref().map(|p| super::absolute(Path::new(p))))).collect();
    assert_eq!(drawn, [super::absolute(&elsewhere.0.join("designs/block.solidcraft"))]);
    assert!((volume(&mut opened) - volume(&mut s)).abs() < 1e-6);
}

/// A link to a design that came from the session names no file (#16829): the pack keeps it as it
/// is and packs the file the other link names, rather than refusing the design.
#[test]
fn a_link_to_a_design_from_the_session_is_packed_as_it_is() {
    let folder = Folder::new("pack-session-link");
    let plate = folder.path("plate.solidcraft");
    save_box(&plate, 30.0);
    let mut held = Session::default();
    run(&mut held, "solid.box", json!({"length": 10, "width": 10, "height": 10, "body_name": "Cube"}));
    let mut s = Session::default();
    run(&mut s, "component.insert_design", json!({"document": held.doc.to_json()}));
    run(&mut s, "component.insert_design", json!({"path": plate}));
    run(&mut s, "file.save", json!({"path": folder.path("case.solidcraft")}));
    let before = volume(&mut s);
    let zip = folder.path("out.zip");
    let reply = run(&mut s, CMD, json!({"path": zip}));
    let entries: Vec<&str> = reply["designs"].as_array().unwrap().iter().map(|d| d["entry"].as_str().unwrap()).collect();
    assert_eq!(entries, ["designs/plate.solidcraft"], "{reply}");
    let elsewhere = Folder::new("pack-session-link-unpacked");
    let unpacked = unpack(&zip, &elsewhere.0);
    let top = unpacked.iter().find(|(n, _)| n == "case.solidcraft").map(|(_, bytes)| solidcraft_io::read_design(bytes).unwrap()).unwrap();
    let mut paths: Vec<&str> = top.links.values().map(|l| l.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["", "designs/plate.solidcraft"]);
    let mut opened = Session::default();
    run(&mut opened, "doc.open", json!({"path": elsewhere.path("case.solidcraft")}));
    assert!((volume(&mut opened) - before).abs() < 1e-6);
}

/// A design saved without the bodies of its linked files (`linked_bodies: false`) is packed
/// without them too, its linked STEP file packed beside its linked design, and opens anywhere
/// with the bodies read from the files in the pack. Saved with them again, the next pack has them.
#[test]
fn a_pack_keeps_the_linked_bodies_choice() {
    let folder = Folder::new("pack-linked-bodies");
    let plate = folder.path("plate.solidcraft");
    save_box(&plate, 30.0);
    let step = folder.path("block.step");
    let mut block = Session::default();
    run(&mut block, "solid.box", json!({"length": 10, "width": 10, "height": 10, "corner": [100, 0, 0]}));
    run(&mut block, "file.export", json!({"path": step}));
    let mut s = Session::default();
    run(&mut s, "component.insert_design", json!({"path": plate}));
    run(&mut s, "file.insert_step", json!({"path": step}));
    run(&mut s, "file.save", json!({"path": folder.path("case.solidcraft"), "linked_bodies": false}));
    // The 10 x 20 x 30 plate and the 10 mm cube: 6000 + 1000 mm3.
    let before = volume(&mut s);
    assert!((before - 7000.0).abs() < 1e-5, "{before}");
    // The pack written as `name`.zip, unpacked: its entries, whether its design says the linked
    // bodies are left out, and whether each link's Import feature keeps its bodies.
    let packed = |s: &mut Session, name: &str| {
        let zip = folder.path(&format!("{name}.zip"));
        let reply = run(s, CMD, json!({"path": zip}));
        let entries: Vec<String> = reply["designs"].as_array().unwrap().iter().map(|d| d["entry"].as_str().unwrap().to_string()).collect();
        let elsewhere = Folder::new(&format!("pack-linked-bodies-{name}"));
        let unpacked = unpack(&zip, &elsewhere.0);
        let top = unpacked.iter().find(|(n, _)| n == "case.solidcraft").map(|(_, bytes)| solidcraft_io::read_design(bytes).unwrap()).unwrap();
        let kept: Vec<bool> = top
            .links
            .values()
            .map(|link| match &top.feature(link.feature).unwrap().kind {
                solidcraft_doc::FeatureKind::Import { step, records, .. } => !step.is_empty() || records.is_some(),
                _ => panic!("a link's feature is an Import"),
            })
            .collect();
        (entries, top.linked_bodies_left_out, kept, elsewhere)
    };
    let (entries, left_out, kept, elsewhere) = packed(&mut s, "without");
    assert_eq!(entries, ["designs/plate.solidcraft", "designs/block.step"]);
    assert!(left_out && kept == [false, false], "{kept:?}");
    let mut opened = Session::default();
    run(&mut opened, "doc.open", json!({"path": elsewhere.path("case.solidcraft")}));
    assert!((volume(&mut opened) - before).abs() < 1e-6, "the bodies are read from the files in the pack");
    run(&mut s, "file.save", json!({"linked_bodies": true}));
    let (_, left_out, kept, _) = packed(&mut s, "with");
    assert!(!left_out && kept == [true, true], "{kept:?}");
}

/// The entries of a pack's reply, by their names in the pack.
fn entries(reply: &Value) -> Vec<&str> {
    reply["designs"].as_array().unwrap().iter().map(|d| d["entry"].as_str().unwrap()).collect()
}

/// A part in `parts/` beside the design's own folder `asm/`, and a part in `asm/sub/` below it,
/// both linked from `asm/case.solidcraft`.
fn outside_and_inside(folder: &Folder) -> (Session, String) {
    for dir in ["parts", "asm/sub"] {
        std::fs::create_dir_all(folder.0.join(dir)).unwrap();
    }
    let (outside, inside) = (folder.path("parts/plate.solidcraft"), folder.path("asm/sub/bolt.solidcraft"));
    save_box(&outside, 30.0);
    save_box(&inside, 5.0);
    (assembly(&folder.path("asm/case.solidcraft"), &[&outside, &inside]), outside)
}

/// By default a pack takes the files in the design's folder and the folders below it. A file
/// elsewhere is listed in `left_out`, by its whole path, and the design's link to it is kept as
/// its file keeps it.
#[test]
fn a_file_outside_the_designs_folder_is_listed_not_packed() {
    let folder = Folder::new("pack-outside");
    let (mut s, outside) = outside_and_inside(&folder);
    let zip = folder.path("out.zip");
    let reply = run(&mut s, CMD, json!({"path": zip}));
    let schema = output_schema_for::<PackResult>();
    assert!(conforms(schema.as_value(), schema.as_value(), &reply), "{reply}");
    assert_eq!(entries(&reply), ["designs/bolt.solidcraft"], "the file inside is packed as before");
    let whole = super::absolute(Path::new(&outside));
    assert_eq!(reply["left_out"], json!([{"path": whole.to_string_lossy(), "reason": "outside_folder"}]));
    let unpacked = unpack(&zip, &Folder::new("pack-outside-unpacked").0);
    let names: Vec<&str> = unpacked.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["designs/bolt.solidcraft", "case.solidcraft"]);
    let top = solidcraft_io::read_design(&unpacked[1].1).unwrap();
    let mut paths: Vec<&str> = top.links.values().map(|l| l.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["../parts/plate.solidcraft", "designs/bolt.solidcraft"]);
}

/// With `include_outside: true` the pack takes the files outside the design's folder too, and
/// lists nothing as left out.
#[test]
fn include_outside_packs_the_files_outside_the_designs_folder() {
    let folder = Folder::new("pack-include-outside");
    let (mut s, outside) = outside_and_inside(&folder);
    let zip = folder.path("out.zip");
    let reply = run(&mut s, CMD, json!({"path": zip, "include_outside": true}));
    assert_eq!(entries(&reply), ["designs/plate.solidcraft", "designs/bolt.solidcraft"], "{reply}");
    assert_eq!(reply["left_out"], json!([]));
    let elsewhere = Folder::new("pack-include-outside-unpacked");
    let unpacked = unpack(&zip, &elsewhere.0);
    assert_eq!(unpacked[0].1, std::fs::read(&outside).unwrap(), "byte for byte");
    let mut opened = Session::default();
    run(&mut opened, "doc.open", json!({"path": elsewhere.path("case.solidcraft")}));
    let links = run(&mut opened, "component.links", json!({}));
    assert!(links["links"].as_array().unwrap().iter().all(|l| l["found"] == true), "{links}");
}

/// A linked STEP file is packed only when its text starts as STEP text does (`ISO-10303-21;`,
/// after a byte order mark or blank space, as the STEP reader takes it). Another file behind a
/// STEP link is listed in `left_out` by its path, never by what it holds, and the rest is packed.
#[test]
fn a_file_behind_a_step_link_that_isnt_step_is_listed_not_packed() {
    let folder = Folder::new("pack-not-step");
    let plate = folder.path("plate.solidcraft");
    save_box(&plate, 30.0);
    let step = folder.path("block.step");
    let mut block = Session::default();
    run(&mut block, "solid.box", json!({"length": 10, "width": 10, "height": 10}));
    run(&mut block, "file.export", json!({"path": step}));
    let mut s = Session::default();
    run(&mut s, "component.insert_design", json!({"path": plate}));
    run(&mut s, "file.insert_step", json!({"path": step}));
    run(&mut s, "file.save", json!({"path": folder.path("case.solidcraft")}));
    let text = std::fs::read(&step).unwrap();
    std::fs::write(&step, "a note that must never be copied").unwrap();
    let zip = folder.path("out.zip");
    let reply = run(&mut s, CMD, json!({"path": zip}));
    assert_eq!(entries(&reply), ["designs/plate.solidcraft"], "{reply}");
    let whole = super::absolute(Path::new(&step));
    assert_eq!(reply["left_out"], json!([{"path": whole.to_string_lossy(), "reason": "not_step"}]));
    assert!(!reply.to_string().contains("never be copied"), "{reply}");
    let unpacked = unpack(&zip, &Folder::new("pack-not-step-unpacked").0);
    assert!(unpacked.iter().all(|(name, _)| name != "designs/block.step"));
    // The same STEP text after a byte order mark and a line break is packed.
    std::fs::write(&step, [&b"\xEF\xBB\xBF\r\n"[..], &text].concat()).unwrap();
    let reply = run(&mut s, CMD, json!({"path": zip}));
    assert_eq!(entries(&reply), ["designs/plate.solidcraft", "designs/block.step"], "{reply}");
    assert_eq!(reply["left_out"], json!([]));
}

/// A STEP file is packed whatever the STEP reader skips or reads past before its header: a
/// `/* */` comment, blank space, the keyword in lower case, a comment before its `;`. The reader
/// opens the same file.
#[test]
fn a_step_file_with_a_comment_before_its_header_is_packed() {
    let folder = Folder::new("pack-step-comment");
    let step = folder.path("block.step");
    let mut block = Session::default();
    run(&mut block, "solid.box", json!({"length": 10, "width": 10, "height": 10}));
    run(&mut block, "file.export", json!({"path": step}));
    let mut s = Session::default();
    run(&mut s, "file.insert_step", json!({"path": step}));
    run(&mut s, "file.save", json!({"path": folder.path("case.solidcraft")}));
    let text = std::fs::read(&step).unwrap();
    let body = text.strip_prefix(&b"ISO-10303-21;"[..]).unwrap();
    std::fs::write(&step, [&b"/* written by hand */\n iso-10303-21 /* the header */ ;"[..], body].concat()).unwrap();
    run(&mut Session::default(), "file.insert_step", json!({"path": step}));
    let reply = run(&mut s, CMD, json!({"path": folder.path("out.zip")}));
    assert_eq!(entries(&reply), ["designs/block.step"], "{reply}");
    assert_eq!(reply["left_out"], json!([]));
}
