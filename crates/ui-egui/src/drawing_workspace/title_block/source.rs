//! Where the Title Block window's linked values come from, and the way there (#19012): a double-click on a green value,
//! or the button under it, opens the window that value is changed in, over this one, which stays as it is and shows the
//! new value once that window has saved it.
//!
//! - **A name or a text of the design**, or of the component the sheet documents: its properties window, the field ready
//!   to type in. It is a step of the design, which its own undo takes back: a drawing's undo goes through the drawing's
//!   steps alone.
//! - **A parameter, the scale, the units, the language, a revision's row**: their own windows.
//! - **The material and the mass** are the bodies', picked in the design: going there leaves this window waiting for when
//!   the drawing is in front again.
//! - **A property of the drawing** is typed over the cell and given to the whole drawing with the button there.
//! - **A design in another file** is named, never changed.

use serde_json::{Value, json};
use solidcraft_engine::doc::Document;
use solidcraft_engine::doc::drawing::Drawing;
use solidcraft_engine::doc::drawing::rich_content::RichContent;
use solidcraft_engine::doc::metadata::{Owner, keys};
use solidcraft_engine::geom::cell::{Part, Source};

use super::{Draft, property, property_label};
use crate::{SolveApp, ui_kit};

/// What the sheet documents.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shows {
    /// Its component; 0: the design.
    pub component: u64,
    pub name: String,
    /// How many placements it has: a component's rename is every one's.
    copies: usize,
    /// The file it is in, when that isn't this design.
    pub file: Option<String>,
}

impl Shows {
    /// What sheet `sheet` of `drawing` documents: none for a sheet that documents nothing, or something gone.
    pub fn read(doc: &Document, drawing: &Drawing, sheet: u64) -> Option<Shows> {
        let shows = drawing.sheets.iter().find(|record| record.id == sheet)?.documents.as_ref()?;
        let file = drawing.sources.iter().find(|source| source.id == shows.source)?.path.clone();
        let component = shows.component;
        if file.is_some() || component == 0 {
            return Some(Shows { component, name: doc.name.clone(), copies: 1, file });
        }
        let record = doc.components.iter().find(|record| record.id == component)?;
        let copies = doc.occurrences.iter().filter(|placed| placed.component == component).count();
        Some(Shows { component, name: record.name.clone(), copies, file })
    }

    /// The line that says it will be called `name` with OK, and how many placements that is.
    fn will_be(&self, name: &str) -> String {
        match (self.component, self.copies) {
            (0, _) => tr!("ui.drawing_title_source.design_will_be", name = name),
            (_, copies) if copies > 1 => tr!("ui.drawing_title_source.copies_will_be", name = name, count = &copies.to_string()),
            _ => tr!("ui.drawing_title_source.component_will_be", name = name),
        }
    }
}

/// Where a linked value is changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// The properties window of what the sheet documents, by its field: the name's, or a text's key.
    Properties(&'static str),
    Parameters,
    Material,
    /// Sheet Settings, Drawing Settings, the revision table's window.
    Sheet,
    Drawings,
    Revisions,
    /// Typed over the cell, then given to the whole drawing.
    Typed,
    /// Nowhere: the line that says what it is.
    Says(&'static str),
}

/// Where the value of field `key` of `source` is changed: none for one that is nobody's.
pub(super) fn place(source: Source, key: &str) -> Option<Place> {
    let text = |key: &str| keys(Owner::Component).find(|known| known.name == key).map(|known| Place::Properties(known.name));
    Some(match (source, key) {
        (Source::Component, "name") => Place::Properties(crate::design_properties::NAME),
        (Source::Component, "material" | "mass") => Place::Material,
        (Source::Component, key) => text(key.strip_prefix("properties.").unwrap_or(key)).unwrap_or(Place::Says("ui.drawing_title_source.in_design")),
        (Source::Drawing, "language" | "units" | "name") => Place::Drawings,
        (Source::Drawing, "file_name") => Place::Says("ui.drawing_title_source.file_name"),
        (Source::Drawing, key) => property(key).and_then(property_label).map(|_| Place::Typed)?,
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

impl Draft {
    fn picked_place(&self) -> Option<Place> {
        self.cells.get(self.picked).and_then(|cell| first_place(&cell.content()))
    }

    /// A double-click on a linked value of the picked cell, or its button: where to go once this frame is drawn, or the
    /// line that says what it is.
    pub(super) fn go_to_source(&mut self) {
        let Some(place) = self.picked_place() else { return };
        let elsewhere = self.shows.as_ref().is_some_and(|shows| shows.file.is_some());
        match place {
            Place::Typed => {
                // All of it picked: what is typed next takes its place.
                if let Some(cell) = self.cells.get_mut(self.picked) {
                    cell.styled.selection = 0..cell.styled.text.chars().count();
                    self.select = true;
                }
                (self.focus, self.saying) = (true, Some(place));
            }
            Place::Says(_) => self.saying = Some(place),
            Place::Properties(_) | Place::Parameters | Place::Material if elsewhere => self.saying = Some(place),
            _ => self.going = Some(place),
        }
    }

    /// The lines under the picked cell's text about where its value comes from.
    pub(super) fn source_lines(&mut self, ui: &mut egui::Ui) {
        if let (Some(name), Some(shows)) = (&self.rename, &self.shows)
            && self.picked_place() == Some(Place::Properties(crate::design_properties::NAME))
        {
            ui_kit::text(ui, &shows.will_be(name), ui_kit::Text::Note("drawing_title_source_rename"));
        }
        let Some(place) = self.saying else { return };
        if self.picked_place().is_some_and(|now| now != place) || (self.picked_place().is_none() && place != Place::Typed) {
            // Another cell, or its link is gone.
            self.saying = None;
            return;
        }
        let file = self.shows.as_ref().and_then(|shows| shows.file.as_deref());
        let says = match (place, file) {
            (Place::Says(id), _) => solidcraft_ui_text::tr_by_id(id).to_owned(),
            (Place::Typed, _) => tr!("ui.drawing_title_source.type_here").to_owned(),
            (_, Some(file)) => tr!("ui.drawing_title_source.other_file", file = file),
            _ => return,
        };
        ui_kit::text(ui, &says, ui_kit::Text::Note("drawing_title_source"));
    }

    /// Gives what the sheet documents the name typed over the cell ([`Draft::rename`]), once the drawing has the rest: a
    /// step of the design.
    pub(super) fn send_rename(&self, app: &mut SolveApp) -> Result<(), String> {
        let (Some(name), Some(shows)) = (&self.rename, &self.shows) else { return Ok(()) };
        let name = crate::context_menu::component_name(&app.session.doc, shows.component, name);
        app.run("component.rename", json!({"component": shows.component, "name": name})).map(drop)
    }

    /// What the picture shows for field `key` of `source` when OK would change it.
    pub(super) fn changed_to(&self, source: Source, key: &str) -> Option<&str> {
        self.rename.as_deref().filter(|_| matches!((source, key), (Source::Component, "name")))
    }
}

/// Opens where the window's draft asked to go, once its frame is drawn.
pub(super) fn go(app: &mut SolveApp, place: Place) {
    let component = app.drawing_workspace.title_block.as_ref().and_then(|draft| draft.shows.as_ref()).map_or(0, |shows| shows.component);
    match place {
        Place::Properties(key) => crate::design_properties::open_at(app, component, key),
        Place::Parameters => crate::params_dialog::open(app),
        Place::Sheet => app.drawing_workspace.settings_open = true,
        Place::Drawings => app.drawing_workspace.drawing_settings = super::super::drawing_settings::open(app),
        Place::Revisions => {
            let table = app.session.drawing("drawing.inspect").ok().and_then(|drawing| {
                let mut tables = drawing.tables.iter().map(|table| table.id);
                tables.find(|table| super::super::table_window::is_revision_table(app, *table))
            });
            match table {
                Some(table) => super::super::table_window::open(app, table),
                None => crate::revision_dialog::open(app),
            }
        }
        Place::Material => {
            if let Some(draft) = app.drawing_workspace.title_block.as_mut() {
                draft.away = true;
            }
            if let Err(why) = super::super::enter(app, false) {
                app.set_status(why, true);
                return;
            }
            // Its own bodies picked for the material.
            let state = app.session.model.state();
            let owners = app.session.doc.model_body_components(&state);
            let of_it = state.bodies.iter().zip(owners).filter(|(_, owner)| component == 0 || component == *owner);
            let items: Vec<Value> = of_it.map(|(body, _)| json!({"type": "body", "name": body.name})).collect();
            if let Err(why) = app.run("select.set", json!({"items": items})) {
                app.set_status(why, true);
            }
            app.start("material.assign");
        }
        Place::Typed | Place::Says(_) => {}
    }
}
