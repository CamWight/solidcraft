//! A drawing's records pasted into another drawing, or into the same one (#13065): each record gets
//! a new id, and every link between them follows it through one old-to-new map
//! ([`Drawing::paste_records`]). What a copy keeps and what it drops is said here once, for every
//! kind of record a sheet holds:
//!
//! - a view keeps its settings and goes on its pasted sheet, or on the sheet pasted onto. A
//!   projected, pictorial or auxiliary view whose parent isn't pasted, or every one when the two
//!   drawings' projection angles differ (each is made from its parent by the angle), becomes a base
//!   view that looks as it did ([`View::as_base`]); so does a view looking along a reference whose
//!   parent isn't pasted, which needs no angle. A section keeps its cut and a detail its region,
//!   which are what they show, in either angle: each is made from its parent's copy, or from its
//!   parent itself in the drawing it came from, and else the paste is refused. A base or flat
//!   pattern view draws this drawing's design;
//! - a view needs a letter only as any view does: it keeps its own when no view of this drawing
//!   holds it, else gets the next free one ([`Drawing::give_letter`]);
//! - a dimension measures in its view's copy and shows no model dimension: the one it was copied
//!   from still does, and each shows once;
//! - a balloon names its parts list's copy when the list is pasted too, the list itself when this
//!   drawing has it (a paste into the drawing it came from), else none, so it reads the lists it
//!   can, as after a delete;
//! - a note, and a placed symbol, goes on its sheet's copy, or on its view's copy;
//! - a manual centre mark or centre line goes on its view's copy;
//! - a placed symbol's definition is one this drawing has with the same name and pieces, else a
//!   copy, named `<name> 2` (or the next free number) when another symbol has its name;
//! - a feature control frame or a datum feature goes on its view's copy, and one on a dimension on
//!   that dimension's copy. A datum keeps its letters when no datum feature of this drawing has
//!   them, else gets the next free ones, and the frames pasted with it name its new letters: as a
//!   view's letter, so a paste never makes two datums of one letter;
//! - an image file with the same bytes as one this drawing has is used again
//!   ([`Drawing::keep_file`]'s rule), for a placement and for a title block's logo alike;
//! - a sketch goes on its sheet's copy, or on its view's copy, and its fills on its copy; a fill's
//!   hatch pattern is one this drawing has that is equal, else a copy;
//! - a sheet keeps its name when no sheet has it, else gets the next free one, and names this
//!   drawing's design; a parts list too;
//! - revision tags are never pasted: each shows a row of its own drawing's revision record;
//! - each kind's copies keep their originals' order, which is their id order: the copies' new ids
//!   are in that order too, so they paint as the originals do.
//!
//! The model references stay as they were: moving them onto another part is the caller's.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use solidcraft_geom::title_block::CellKind;
use solidcraft_kernel::api::record::Vec2;

use super::balloon::Balloon;
use super::centre_line::CentreLine;
use super::centre_mark::CentreMark;
use super::dimension::Dimension;
use super::gdt::{Controls, DatumFeature, FeatureFrame, next_letter};
use super::image::{ImageFile, SheetImage};
use super::note::{Anchor, Note};
use super::symbol::{PlacedSymbol, Symbol};
use super::table::{Kind, SheetTable};
use super::view::{View, ViewKind, shifted};
use super::{Drawing, FillPaint, OnSheet, Owner, PatternSnapshot, Sheet, SheetComponent, SheetSketch, SketchFill};
use crate::ids::IdSource;
use crate::{DocError, Result, ids};

/// Where a paste puts what it copies.
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    /// The sheet the views and tables copied without their sheet go on.
    pub onto: u64,
    /// How far every copied view moves on paper.
    pub by: Vec2,
    /// This drawing's source: the design a pasted base or flat pattern view draws, and a pasted
    /// sheet or parts list names ([`Drawing::design_source`]).
    pub source: u64,
}

/// What [`Drawing::paste_records`] made.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pasted {
    /// Each record copied, by its kind, the id it had and its copy's, in the order they were made.
    pub ids: Vec<(&'static str, u64, u64)>,
    /// The views' copies, in the copy's order.
    pub views: Vec<u64>,
    /// The base views among them, by the ids they were copied from.
    pub old_bases: BTreeSet<u64>,
    /// The same base views, by their own ids.
    pub bases: BTreeSet<u64>,
    /// The new sheets, in the copy's order.
    pub sheets: Vec<u64>,
    /// The new tables, in the copy's order.
    pub tables: Vec<u64>,
    /// How many projected views became base views because the projection angles differ.
    pub based_across: usize,
}

impl Drawing {
    /// Copies of `what` of drawing `from` (which may be this one, as it was), and of the sheets
    /// `sheets` of it whole, put in this drawing as `place` says, each with a new id from
    /// `id_source`: the rules are the module's. Every new id is allocated at once. Refused, with
    /// this drawing unchanged, when the copy names a view `from` doesn't have, a projected view
    /// that can't be resolved, a section or detail view without its parent, or a view of a linked
    /// file other than the one `place.source` names; the caller checks
    /// the drawing's rules after.
    pub fn paste_records(&mut self, from: &Drawing, what: &OnSheet, sheets: &[u64], place: Placement, id_source: &mut IdSource) -> Result<Pasted> {
        // Every kind a sheet holds, with no `..`: a new kind fails to build here until it says how
        // it is pasted. Revision tags show a row of their own drawing's record: never pasted.
        let OnSheet {
            views,
            dimensions,
            balloons,
            images,
            tags: _,
            tables,
            notes,
            centre_marks,
            centre_lines,
            sketches,
            fills,
            placed_symbols,
            feature_frames,
            datum_features,
        } = what;
        let pasted_sheets = || from.sheets.iter().filter(|sheet| sheets.contains(&sheet.id));
        // The image files the copy shows: its placements', and its pasted sheets' logos.
        let logos = pasted_sheets().filter_map(|sheet| sheet.title_block.as_ref()).flat_map(|block| block.logos());
        let files: BTreeSet<u64> = images.iter().filter_map(|id| from.sheet_images.by_id(*id)).map(|image| image.image).chain(logos).collect();
        let mut new: BTreeMap<u64, u64> = BTreeMap::new();
        for file in files.iter().filter_map(|id| from.images.by_id(*id)) {
            if let Some(same) = self.images.iter().find(|x| x.data == file.data) {
                new.insert(file.id, same.id);
            }
        }
        let fresh_files: Vec<u64> = files.iter().filter(|id| !new.contains_key(id)).copied().collect();
        let patterns: BTreeSet<u64> = fills
            .iter()
            .filter_map(|id| from.fills.iter().find(|fill| fill.id == *id))
            .filter_map(|fill| match fill.paint {
                FillPaint::Hatch { pattern, .. } => Some(pattern),
                FillPaint::Solid => None,
            })
            .collect();
        for snapshot in from.patterns.iter().filter(|snapshot| patterns.contains(&snapshot.id)) {
            if let Some(same) = self.patterns.iter().find(|x| x.pattern == snapshot.pattern) {
                new.insert(snapshot.id, same.id);
            }
        }
        let fresh_patterns: Vec<u64> = patterns.iter().filter(|id| !new.contains_key(id)).copied().collect();
        let symbols: BTreeSet<u64> = placed_symbols.iter().filter_map(|id| from.placed_symbols.by_id(*id)).map(|placed| placed.symbol).collect();
        for symbol in symbols.iter().filter_map(|id| from.symbols.by_id(*id)) {
            if let Some(same) = self.symbols.iter().find(|x| x.name == symbol.name && x.pieces == symbol.pieces) {
                new.insert(symbol.id, same.id);
            }
        }
        let fresh_symbols: Vec<u64> = symbols.iter().filter(|id| !new.contains_key(id)).copied().collect();
        let kinds: [(&'static str, &[u64]); 17] = [
            ("sheet", sheets),
            ("view", views),
            ("dimension", dimensions),
            ("balloon", balloons),
            ("note", notes),
            ("centre_mark", centre_marks),
            ("centre_line", centre_lines),
            ("symbol", &fresh_symbols),
            ("placed_symbol", placed_symbols),
            ("feature_frame", feature_frames),
            ("datum_feature", datum_features),
            ("image_file", &fresh_files),
            ("image", images),
            ("table", tables),
            ("sheet_sketch", sketches),
            ("pattern", &fresh_patterns),
            ("fill", fills),
        ];
        let count = kinds.iter().map(|(_, list)| list.len()).sum();
        // Given out in order, and each kind's list is in id order, so the copies keep their
        // originals' order: a drawing keeps its records, and paints them, in id order.
        let mut fresh = self.allocate_ids(count, id_source)?;
        fresh.sort_unstable();
        let mut fresh = fresh.into_iter();
        let mut made = Pasted::default();
        for (kind, old) in kinds.iter().flat_map(|(kind, list)| list.iter().map(move |old| (*kind, *old))) {
            let id = fresh.next().ok_or_else(|| DocError::Invalid("no free id".into()))?;
            new.insert(old, id);
            made.ids.push((kind, old, id));
        }
        let map = |old: u64| new.get(&old).copied();
        let sheet_of = |old: u64| map(old).unwrap_or(place.onto);

        // Views first, as the drawing still is: a refusal leaves it unchanged.
        let across = from.projection != self.projection;
        let same = from.id == self.id;
        let mut copies = Vec::with_capacity(views.len());
        for old in views {
            let missing = || DocError::Invalid(format!("the copy has no view {}", ids::encode(*old)));
            let (original, id) = from.view(*old).zip(map(*old)).ok_or_else(missing)?;
            // A pasted view draws `place.source`: a view of another linked file would silently show
            // something else, so it is refused until linked designs are read (#3890).
            let path_of = |d: &Drawing, source: u64| d.sources.iter().find(|s| s.id == source).and_then(|s| s.path.clone());
            let linked = path_of(from, from.resolve_view(*old)?.source);
            if linked.is_some() && linked != path_of(self, place.source) {
                return Err(DocError::Invalid(format!("view {} draws a linked file, which a paste can't carry yet (#3890)", ids::encode(*old))));
            }
            let mut view = View { id, sheet: sheet_of(original.sheet), place: shifted(original, place.by), ..original.clone() };
            let as_base = |view: View| -> Result<View> {
                let resolved = from.resolve_view(*old)?;
                Ok(view.as_base(&resolved, place.source, from.view_centre(*old)? + place.by))
            };
            // Every kind, with no `_`: a new kind fails to build here until it says how it is pasted.
            match &original.kind {
                ViewKind::Base { view: direction, .. } => view.kind = ViewKind::Base { source: place.source, view: *direction },
                ViewKind::Flat { body, turn, .. } => view.kind = ViewKind::Flat { source: place.source, body: body.clone(), turn: *turn },
                // What it shows is its cut or its region of the parent, in either angle.
                ViewKind::Section { parent, .. } | ViewKind::Detail { parent, .. } => match map(*parent) {
                    Some(copy) => view.kind = original.kind.with_parent(copy),
                    None if same && self.view(*parent).is_some() => {}
                    None => {
                        let (named, kind, parent) = (ids::encode(*old), original.kind.name(), ids::encode(*parent));
                        return Err(DocError::Invalid(format!(
                            "view {named} is a {kind} view of view {parent}, which this drawing hasn't: copy the two together"
                        )));
                    }
                },
                ViewKind::Projected { parent, .. } | ViewKind::Pictorial { parent, .. } | ViewKind::Auxiliary { parent, .. } => {
                    match map(*parent).filter(|_| !across) {
                        Some(copy) => view.kind = original.kind.with_parent(copy),
                        None => {
                            view = as_base(view)?;
                            made.based_across += usize::from(across);
                        }
                    }
                }
                // It looks along a direction of the model, which no projection angle turns.
                ViewKind::Looking { parent, .. } => match map(*parent) {
                    Some(copy) => view.kind = original.kind.with_parent(copy),
                    None => view = as_base(view)?,
                },
            }
            if !view.needs_letter() {
                view.label = None;
            }
            if matches!(view.kind, ViewKind::Base { .. }) {
                made.old_bases.insert(*old);
                made.bases.insert(id);
            }
            made.views.push(id);
            copies.push(Arc::new(view));
        }
        // The parts lists this drawing had before the paste, for the balloons.
        let lists: BTreeSet<u64> = self.tables.iter().filter(|t| matches!(t.kind, Kind::PartsList(_))).map(|t| t.id).collect();
        for original in pasted_sheets() {
            let name = if self.sheets.iter().any(|x| x.name == original.name) { self.free_sheet_name() } else { original.name.clone() };
            let documents = original.documents.map(|c| SheetComponent { source: place.source, ..c });
            let mut title_block = original.title_block.clone();
            for cell in title_block.iter_mut().flat_map(|block| block.cells.iter_mut()) {
                if let CellKind::Text(text) = &mut cell.kind {
                    text.image = text.image.and_then(map);
                }
            }
            let id = sheet_of(original.id);
            self.sheets.push(Arc::new(Sheet { id, name, documents, title_block, ..Sheet::clone(original) }));
            made.sheets.push(id);
        }
        self.add_views(copies);
        for id in &made.views {
            self.give_letter(*id)?;
        }
        self.add_dimensions(dimensions.iter().filter_map(|old| {
            let original = from.dimension(*old)?;
            Some(Arc::new(Dimension { id: map(*old)?, view: map(original.view)?, from_model: None, ..original.clone() }))
        }));
        self.balloons.add(balloons.iter().filter_map(|old| {
            let original = from.balloons.by_id(*old)?;
            let parts_list = original.parts_list.and_then(|list| map(list).or_else(|| lists.contains(&list).then_some(list)));
            Some(Arc::new(Balloon { id: map(*old)?, view: map(original.view)?, parts_list, ..original.clone() }))
        }));
        // A sheet goes to its copy, or to the sheet pasted onto; a view to its copy.
        let anchored = |anchor: &Anchor| match anchor {
            Anchor::Sheet(sheet) => Some(Anchor::Sheet(sheet_of(*sheet))),
            Anchor::View(_) | Anchor::Edge { .. } | Anchor::Corner { .. } => Some(anchor.on_view(map(anchor.view()?)?)),
        };
        self.notes.add(notes.iter().filter_map(|old| {
            let original = from.notes.by_id(*old)?;
            Some(Arc::new(Note { id: map(*old)?, anchor: anchored(&original.anchor)?, ..original.clone() }))
        }));
        self.add_centre_marks(centre_marks.iter().filter_map(|old| {
            let original = from.centre_mark(*old)?;
            Some(Arc::new(CentreMark { id: map(*old)?, view: map(original.view)?, ..original.clone() }))
        }));
        self.add_centre_lines(centre_lines.iter().filter_map(|old| {
            let original = from.centre_line(*old)?;
            Some(Arc::new(CentreLine { id: map(*old)?, view: map(original.view)?, ..original.clone() }))
        }));
        let mut names: BTreeSet<String> = self.symbols.iter().map(|s| s.name.clone()).collect();
        let mut pasted_symbols = Vec::with_capacity(fresh_symbols.len());
        for old in &fresh_symbols {
            let Some((original, id)) = from.symbols.by_id(*old).zip(map(*old)) else { continue };
            let name = if names.contains(&original.name) {
                (2..).map(|n| format!("{} {n}", original.name)).find(|name| !names.contains(name)).unwrap_or_default()
            } else {
                original.name.clone()
            };
            names.insert(name.clone());
            pasted_symbols.push(Arc::new(Symbol { id, name, ..original.clone() }));
        }
        self.symbols.add(pasted_symbols);
        self.placed_symbols.add(placed_symbols.iter().filter_map(|old| {
            let original = from.placed_symbols.by_id(*old)?;
            Some(Arc::new(PlacedSymbol { id: map(*old)?, symbol: map(original.symbol)?, anchor: anchored(&original.anchor)?, ..original.clone() }))
        }));
        let controls = |controls: &Controls| match controls {
            Controls::Dimension(dimension) => Some(Controls::Dimension(map(*dimension)?)),
            Controls::Edge { .. } | Controls::Face { .. } => Some(controls.clone()),
        };
        // The datum letters this drawing has, and those a pasted datum gave up for new ones: a datum
        // keeps its letters when they are free, as a view keeps its letter.
        let mut letters: BTreeSet<String> = self.datum_features.iter().map(|d| d.letters.clone()).collect();
        let mut relettered: BTreeMap<String, String> = BTreeMap::new();
        let mut datums = Vec::with_capacity(datum_features.len());
        for old in datum_features {
            let Some((original, id)) = from.datum_features.by_id(*old).zip(map(*old)) else { continue };
            let (Some(view), Some(on)) = (map(original.view), controls(&original.controls)) else { continue };
            // Every letter taken (past ZZ) keeps its own: the drawing check lists the two.
            let given = if letters.contains(&original.letters) { next_letter(letters.iter().map(String::as_str)) } else { None };
            if let Some(given) = &given {
                relettered.entry(original.letters.clone()).or_insert_with(|| given.clone());
            }
            let now = given.unwrap_or_else(|| original.letters.clone());
            letters.insert(now.clone());
            datums.push(Arc::new(DatumFeature { id, view, controls: on, letters: now, ..original.clone() }));
        }
        self.datum_features.add(datums);
        self.feature_frames.add(feature_frames.iter().filter_map(|old| {
            let original = from.feature_frames.by_id(*old)?;
            let mut datums = original.datums.clone();
            for datum in &mut datums {
                if let Some(letters) = relettered.get(&datum.identifier) {
                    datum.identifier = letters.clone();
                }
            }
            Some(Arc::new(FeatureFrame {
                id: map(*old)?,
                view: map(original.view)?,
                controls: controls(&original.controls)?,
                datums,
                ..original.clone()
            }))
        }));
        self.images.add(fresh_files.iter().filter_map(|old| Some(Arc::new(ImageFile { id: map(*old)?, ..from.images.by_id(*old)?.clone() }))));
        self.sheet_images.add(images.iter().filter_map(|old| {
            let original = from.sheet_images.by_id(*old)?;
            Some(Arc::new(SheetImage { id: map(*old)?, sheet: sheet_of(original.sheet), image: map(original.image)?, ..original.clone() }))
        }));
        let mut pasted_tables = Vec::with_capacity(tables.len());
        for old in tables {
            let Some((original, id)) = from.tables.by_id(*old).zip(map(*old)) else { continue };
            let mut table = SheetTable { id, sheet: sheet_of(original.sheet), ..original.clone() };
            if let Kind::PartsList(list) = &mut table.kind {
                list.of.source = place.source;
            }
            made.tables.push(id);
            pasted_tables.push(Arc::new(table));
        }
        self.tables.add(pasted_tables);
        self.sketches.extend(sketches.iter().filter_map(|old| {
            let original = from.sheet_sketch(*old)?;
            let owner = match original.owner {
                Owner::Sheet(sheet) => Owner::Sheet(sheet_of(sheet)),
                Owner::View(view) => Owner::View(map(view)?),
            };
            Some(Arc::new(SheetSketch { id: map(*old)?, owner, ..SheetSketch::clone(original) }))
        }));
        self.patterns.extend(fresh_patterns.iter().filter_map(|old| {
            let original = from.patterns.iter().find(|snapshot| snapshot.id == *old)?;
            Some(Arc::new(PatternSnapshot { id: map(*old)?, ..PatternSnapshot::clone(original) }))
        }));
        self.fills.extend(fills.iter().filter_map(|old| {
            let original = from.fills.iter().find(|fill| fill.id == *old)?;
            let paint = match original.paint {
                FillPaint::Hatch { pattern, pen_width_mm } => FillPaint::Hatch { pattern: map(pattern)?, pen_width_mm },
                FillPaint::Solid => FillPaint::Solid,
            };
            Some(Arc::new(SketchFill { id: map(*old)?, sketch: map(original.sketch)?, paint, ..SketchFill::clone(original) }))
        }));
        // Kept by id, as a drawing read from its file keeps them.
        self.sketches.sort_by_key(|record| record.id);
        self.patterns.sort_by_key(|record| record.id);
        self.fills.sort_by_key(|record| record.id);
        Ok(made)
    }
}

#[cfg(test)]
#[path = "paste_tests.rs"]
mod tests;
