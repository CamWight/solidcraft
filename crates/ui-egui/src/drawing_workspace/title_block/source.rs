//! The Title Block window's linked values, changed where they come from (#19012).
//!
//! - **A name or a text of the design** (or of the component the sheet documents) and **a property of the drawing**
//!   are changed in a row under the cell's text. Nothing is sent before the window's OK: the picture shows the new
//!   value, and one undo in the drawing takes it back with the rest ([`Words`], `drawing.source.set`).
//! - **The scale, the units, the language and a revision's row** have windows of the drawing's own, which open beside
//!   this one.
//! - **What rebuilds the part** (a body's material, a parameter) is the model's to change. Going there leaves this
//!   window as it is, for when the drawing is in front again.
//! - **A design in another file** is named, never changed.

use serde_json::{Value, json};
use solidcraft_engine::doc::Document;
use solidcraft_engine::doc::drawing::Drawing;
use solidcraft_engine::doc::drawing::rich_content::RichContent;
use solidcraft_engine::doc::ids::encode;
use solidcraft_engine::doc::metadata::{DESCRIPTION, FINISH, Metadata, Owner, keys};
use solidcraft_engine::geom::cell::{Part, Source};

use super::{Cell, Draft, property, property_label};
use crate::{SolveApp, ui_kit};

/// What the sheet documents.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shows {
    /// Its component; 0: the design.
    component: u64,
    name: String,
    /// How many placements it has: a component's rename is every one's.
    copies: usize,
    /// The file it is in, when that isn't this design.
    file: Option<String>,
    metadata: Metadata,
}

impl Shows {
    /// What sheet `sheet` of `drawing` documents: none for a sheet that documents nothing, or something gone.
    pub fn read(doc: &Document, drawing: &Drawing, sheet: u64) -> Option<Shows> {
        let shows = drawing.sheets.iter().find(|record| record.id == sheet)?.documents.as_ref()?;
        let file = drawing.sources.iter().find(|source| source.id == shows.source)?.path.clone();
        let component = shows.component;
        if file.is_some() || component == 0 {
            return Some(Shows { component, name: doc.name.clone(), copies: 1, file, metadata: doc.metadata.clone() });
        }
        let record = doc.components.iter().find(|record| record.id == component)?;
        let copies = doc.occurrences.iter().filter(|placed| placed.component == component).count();
        Some(Shows { component, name: record.name.clone(), copies, file, metadata: record.metadata.clone() })
    }

    /// Whether it is in this design's file, where it can be changed.
    pub fn is_here(&self) -> bool {
        self.file.is_none()
    }

    /// Whether it is the design itself.
    pub fn is_design(&self) -> bool {
        self.component == 0
    }

    /// What its row is called for `key`; none: its name.
    fn row(&self, key: Option<&str>) -> String {
        let what = key.and_then(property_label).map_or_else(|| tr!("ui.drawing_title_source.name"), |(_, label)| solidcraft_ui_text::tr_by_id(label));
        if self.component == 0 {
            tr!("ui.drawing_title_source.of_design", what = what)
        } else {
            tr!("ui.drawing_title_source.of_component", what = what, name = &self.name)
        }
    }

    /// Its text for `key`, or its name, as it is saved.
    pub fn saved(&self, key: Option<&str>) -> &str {
        key.map_or(self.name.as_str(), |key| self.metadata.text(key).unwrap_or_default())
    }
}

/// Where a linked value is changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// The name of what the sheet documents (none), or one of its texts by its key.
    Word(Option<&'static str>),
    /// A property of the drawing.
    Drawing(&'static str),
    Sheet,
    Drawings,
    Revisions,
    /// In the model: the material of its bodies, or its parameters.
    Material,
    Parameters,
    /// Nowhere: the line that says what it is.
    Says(&'static str),
}

/// Where the value of field `key` of `source` is changed: none for one that is nobody's.
pub(super) fn place(source: Source, key: &str) -> Option<Place> {
    let text = |key: &str| keys(Owner::Component).find(|known| known.name == key).map(|known| Place::Word(Some(known.name)));
    Some(match (source, key) {
        (Source::Component, "name") => Place::Word(None),
        (Source::Component, "material" | "mass") => Place::Material,
        (Source::Component, key) => text(key.strip_prefix("properties.").unwrap_or(key)).unwrap_or(Place::Says("ui.drawing_title_source.in_design")),
        (Source::Drawing, "language" | "units" | "name") => Place::Drawings,
        (Source::Drawing, "file_name") => Place::Says("ui.drawing_title_source.file_name"),
        (Source::Drawing, key) => Place::Drawing(property(key).and_then(property_label)?.0),
        (Source::Sheet, "scale" | "name") => Place::Sheet,
        (Source::Sheet, _) => Place::Says("ui.drawing_title_source.sheet_number"),
        (Source::Revision, _) => Place::Revisions,
        (Source::Parameter, _) => Place::Parameters,
        (Source::Prompt | Source::Row, _) => return None,
    })
}

/// Where the first linked value of `content` that has a place is changed.
pub(super) fn first_place(content: &RichContent) -> Option<Place> {
    let of = |part: Part| if let Part::Field { source, key, .. } = part { place(source, &key) } else { None };
    content.parts().0.into_iter().find_map(of)
}

fn of_cell(cell: &Cell) -> Option<Place> {
    first_place(&cell.content())
}

/// The names and texts of what the sheet documents, as this window changes them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Words(Vec<(Option<&'static str>, String)>);

impl Words {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What it now is for `key`, when it was changed here.
    pub fn get(&self, key: Option<&str>) -> Option<&str> {
        self.0.iter().find(|(known, _)| *known == key).map(|(_, text)| text.as_str())
    }

    /// `text` for `key`; the same text as `saved` is no change.
    pub fn set(&mut self, key: Option<&'static str>, text: &str, saved: &str) {
        self.0.retain(|(known, _)| *known != key);
        if text != saved {
            self.0.push((key, text.to_owned()));
        }
    }

    /// The command that makes them so: none when nothing changed. A name another component has gets a number, as in the
    /// Browser.
    pub fn step(&self, doc: &Document, shows: Option<&Shows>) -> Option<(&'static str, Value)> {
        let shows = shows.filter(|shows| shows.file.is_none() && !self.is_empty())?;
        let mut to = json!({"component": shows.component});
        let texts: serde_json::Map<String, Value> = self.0.iter().filter_map(|(key, text)| Some(((*key)?.to_owned(), json!(text.trim())))).collect();
        if !texts.is_empty() {
            to["values"] = texts.into();
        }
        if let Some(name) = self.get(None).map(str::trim) {
            let taken = |name: &str| shows.component != 0 && doc.components.iter().any(|other| other.id != shows.component && other.name == name);
            to["name"] = json!(if taken(name) { solidcraft_engine::doc::copy_name(name, taken) } else { name.to_owned() });
        }
        Some(("drawing.source.set", to))
    }

    /// Whether OK can take them: a name isn't empty and has at most 128 characters.
    pub fn stands(&self) -> bool {
        self.get(None).is_none_or(|name| (1..=128).contains(&name.trim().chars().count()))
    }
}

impl Draft {
    /// A double-click on a linked value of the picked cell, or its button: its row under the text, or where to go once
    /// this frame is drawn.
    pub(super) fn go_to_source(&mut self) {
        let Some(place) = self.cells.get(self.picked).and_then(of_cell) else { return };
        match place {
            Place::Word(_) | Place::Drawing(_) | Place::Says(_) => {
                self.source = Some((place, true));
            }
            _ if self.shows_file().is_some() && matches!(place, Place::Material | Place::Parameters) => self.source = Some((place, true)),
            _ => self.going = Some(place),
        }
    }

    /// The other file the sheet's design is in.
    pub(super) fn shows_file(&self) -> Option<&str> {
        self.shows.as_ref().and_then(|shows| shows.file.as_deref())
    }

    /// The row that changes the picked cell's linked value, while it is open; Esc closes it and gives back what it was.
    pub(super) fn source_row(&mut self, ui: &mut egui::Ui) {
        let Some((place, first)) = self.source else { return };
        if self.cells.get(self.picked).and_then(of_cell) != Some(place) {
            // Another cell, or its link is gone.
            self.source = None;
            return;
        }
        if let (Place::Word(_) | Place::Material | Place::Parameters, Some(file)) = (place, self.shows_file()) {
            ui_kit::text(ui, &tr!("ui.drawing_title_source.other_file", file = file), ui_kit::Text::Note("drawing_title_source"));
            return;
        }
        let (label, saved, mut text) = match place {
            Place::Word(key) => {
                let Some(shows) = &self.shows else { return };
                let saved = shows.saved(key).to_owned();
                (shows.row(key), saved.clone(), self.words.get(key).map_or(saved, str::to_owned))
            }
            Place::Drawing(key) => {
                let Some((_, label)) = property_label(key) else { return };
                let saved = self.properties.text(key).unwrap_or_default().to_owned();
                let now = self.whole.iter().find(|(set, _)| *set == key).map_or_else(|| saved.clone(), |(_, text)| text.clone());
                (tr!("ui.drawing_title_source.of_drawing", what = solidcraft_ui_text::tr_by_id(label)), saved, now)
            }
            Place::Says(id) => {
                ui_kit::text(ui, solidcraft_ui_text::tr_by_id(id), ui_kit::Text::Note("drawing_title_source"));
                return;
            }
            _ => return,
        };
        let before = text.clone();
        let mut field = None;
        if matches!(place, Place::Word(Some(DESCRIPTION)) | Place::Drawing(DESCRIPTION)) {
            field = Some(ui_kit::multiline_text_field(ui, &label, egui::Id::unique("title_block_source"), &mut text));
        } else {
            let one = |ui: &mut egui::Ui, value: &mut String, hint: &str| {
                let (enter, response) = ui_kit::text_field_reserving(ui, value, hint, 0.0);
                let changed = response.changed();
                field = Some(response);
                (enter, changed)
            };
            ui_kit::row(ui, &label, |ui| {
                if matches!(place, Place::Word(Some(FINISH)) | Place::Drawing(FINISH)) {
                    crate::finish_field::editor(ui, "title_block", &mut text, one);
                } else {
                    one(ui, &mut text, "");
                }
            });
        }
        let Some(field) = field else { return };
        crate::scenario::publish_target("drawing:title_block:source", field.rect);
        if first {
            // Opened now: it takes the keyboard, with all of it picked.
            field.request_focus();
            let mut state = egui::TextEdit::load_state(ui.ctx(), field.id).unwrap_or_default();
            let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
            state.cursor.set_char_range(Some(all));
            egui::TextEdit::store_state(ui.ctx(), field.id, state);
            self.source = Some((place, false));
        }
        if let (Place::Word(None), Some(shows)) = (place, &self.shows) {
            let says = if shows.copies > 1 {
                tr!("ui.drawing_title_source.copies", count = &shows.copies.to_string())
            } else {
                tr!("ui.drawing_title_source.file_stays").to_owned()
            };
            ui_kit::text(ui, &says, ui_kit::Text::Note("drawing_title_source"));
        }
        if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            text = saved.clone();
            self.source = None;
        }
        if text == before {
            return;
        }
        match place {
            Place::Word(key) => self.words.set(key, &text, &saved),
            Place::Drawing(key) => {
                self.whole.retain(|(set, _)| *set != key);
                if text != saved {
                    self.whole.push((key, text));
                }
            }
            _ => {}
        }
        self.asked = None;
    }

    /// What the picture shows for field `key` of `source` when a row here changed it.
    pub(super) fn changed_to(&self, source: Source, key: &str) -> Option<&str> {
        match place(source, key)? {
            Place::Word(key) => self.words.get(key),
            Place::Drawing(key) => self.whole.iter().find(|(set, _)| *set == key).map(|(_, text)| text.as_str()),
            _ => None,
        }
    }
}

/// Opens where the window's draft asked to go, once its frame is drawn.
pub(super) fn go(app: &mut SolveApp, place: Place) {
    match place {
        Place::Sheet => app.drawing_workspace.settings_open = true,
        Place::Drawings => app.drawing_workspace.drawing_settings = super::super::drawing_settings::open(app),
        Place::Revisions => {
            let table = app.session.drawing("drawing.inspect").ok().and_then(|drawing| {
                let tables = drawing.tables.iter();
                tables.map(|table| table.id).find(|table| super::super::table_window::is_revision_table(app, *table))
            });
            match table {
                Some(table) => super::super::table_window::open(app, table),
                None => crate::revision_dialog::open(app),
            }
        }
        Place::Material | Place::Parameters => {
            let component = app.drawing_workspace.title_block.as_mut().map(|draft| {
                draft.away = true;
                draft.shows.as_ref().map_or(0, |shows| shows.component)
            });
            if let Err(why) = super::super::enter(app, false) {
                app.set_status(why, true);
                return;
            }
            if place == Place::Parameters {
                crate::params_dialog::open(app);
                return;
            }
            // Its own bodies picked for the material.
            let state = app.session.model.state();
            let owners = app.session.doc.model_body_components(&state);
            let of_it = state.bodies.iter().zip(owners).filter(|(_, owner)| component.is_some_and(|component| component == 0 || component == *owner));
            let items: Vec<Value> = of_it.map(|(body, _)| json!({"type": "body", "name": body.name})).collect();
            if let Err(why) = app.run("select.set", json!({"items": items})) {
                app.set_status(why, true);
            }
            app.start("material.assign");
        }
        Place::Word(_) | Place::Drawing(_) | Place::Says(_) => {}
    }
}
