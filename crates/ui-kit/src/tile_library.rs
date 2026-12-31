//! A library of pictures to pick from: headings that fold, each over a grid of tiles, with a search on top.
//! It knows nothing of what the tiles are. The host says what is listed and gets one answer a frame.
use crate::file_view::grid_geometry;
use crate::{BackingTooltipExt as _, Item, Menu, dimension};
use egui::{Id, Key, Modifiers, Painter, Rect, Response, Sense, Ui, pos2, vec2};
use solidcraft_theme::{TabAccent, Tokens};

/// The narrowest a tile gets before a row holds one fewer.
const TILE_MIN_WIDTH: f32 = 64.0;
const PICTURE_HEIGHT: f32 = 30.0;

pub struct LibraryTile<'a> {
    /// Its own among its section's tiles.
    pub key: &'a str,
    pub name: &'a str,
    pub picked: bool,
    /// Del and its right-click menu ask to delete it.
    pub deletable: bool,
    /// Called only while the tile is in view.
    pub picture: &'a dyn Fn(&Painter, Rect),
}

/// A heading and its tiles. One without tiles is left out, unless it can add one.
pub struct LibrarySection<'a> {
    /// Its own among the library's sections.
    pub key: &'a str,
    pub title: &'a str,
    /// The tile after its last one that adds another.
    pub add: Option<&'a str>,
    pub tiles: Vec<LibraryTile<'a>>,
}

/// Sections and tiles by their place in what the host gave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LibraryAnswer {
    Picked { section: usize, tile: usize },
    Add { section: usize },
    Delete { section: usize, tile: usize },
}

pub struct TileLibrary<'a> {
    pub id: &'a str,
    pub search_hint: &'a str,
    /// What it says when the search finds nothing.
    pub nothing_found: &'a str,
    /// The words of the right-click menu's one row.
    pub delete: &'a str,
    pub sections: &'a [LibrarySection<'a>],
}

/// The tile last asked to be deleted, and its place among its section's.
#[derive(Clone)]
struct Asked {
    id: Id,
    key: String,
    section: usize,
    number: usize,
}

impl TileLibrary<'_> {
    /// Tokens: input_fill, control_border, radius_md, font_label/small, form_ink/dim and the host's accent.
    /// Handles: `{id}:search`, `{id}:{section}` a heading, `{id}:{section}:add` and `{id}:{section}:tile:{key}`.
    pub fn show(&self, ui: &mut Ui, query: &mut String) -> Option<LibraryAnswer> {
        let search = crate::search_field(ui, self.state("search"), query, self.search_hint);
        solidcraft_ui_registry::publish_target(&format!("{}:search", self.id), search.rect);
        let query = query.trim();
        let t = Tokens::get();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(t.space_6, t.space_4);
            let mut answer = None;
            let mut found = false;
            let mut gone = self.gone(ui);
            for (index, section) in self.sections.iter().enumerate() {
                let tiles: Vec<usize> = (0..).zip(&section.tiles).filter(|(_, tile)| finds(query, tile.name)).map(|(at, _)| at).collect();
                // A search leaves out the tile that adds another as well.
                let add = section.add.filter(|_| query.is_empty());
                if tiles.is_empty() && add.is_none() {
                    continue;
                }
                found = true;
                if self.heading(ui, section, !query.is_empty()) {
                    answer = answer.or(self.tiles(ui, (index, section), &tiles, add, &mut gone));
                }
            }
            if !found {
                crate::text(ui, self.nothing_found, crate::Text::Inline);
            }
            if gone.is_some() {
                search.request_focus();
            }
            answer
        })
        .inner
    }

    fn state(&self, what: &str) -> Id {
        Id::unique(("tile_library", self.id, what))
    }

    fn tile_id(&self, section: &str, tile: &str) -> Id {
        self.state(&format!("{}:{section}:tile:{tile}", self.id))
    }

    /// The section and place of the tile that had the keyboard until it was deleted. A deletion that the host
    /// refused leaves its tile listed, and the keyboard on it. The next tile takes the keyboard, or the one
    /// before it, or the first of a later section, or else the search: with none, the host's own keys would act
    /// on what lies behind.
    fn gone(&self, ui: &Ui) -> Option<(usize, usize)> {
        let asked = ui.data(|data| data.get_temp::<Asked>(self.state("asked")))?;
        let listed = self.sections.get(asked.section).is_some_and(|section| section.tiles.iter().any(|tile| tile.key == asked.key));
        (!listed && ui.memory(|memory| memory.has_focus(asked.id))).then_some((asked.section, asked.number))
    }

    /// A section's heading, and whether it is open. A search opens every one, and what was folded is folded
    /// again after it.
    fn heading(&self, ui: &mut Ui, section: &LibrarySection<'_>, searching: bool) -> bool {
        let t = Tokens::get();
        let handle = format!("{}:{}", self.id, section.key);
        let id = self.state(&handle);
        let mut open = ui.data_mut(|data| data.get_persisted::<bool>(id)).unwrap_or(true);
        let (rect, _) = ui.allocate_exact_size(vec2(dimension(ui.available_width()), t.control_height), Sense::hover());
        let fold = ui.interact(rect, id.with("fold"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if fold.clicked() && !searching {
            open = !open;
            fold.request_focus();
            ui.data_mut(|data| data.insert_persisted(id, open));
        }
        let open = open || searching;
        if fold.hovered() || fold.has_focus() {
            ui.painter().rect_filled(rect, t.radius_sm, t.hover);
        }
        let size = t.form_section_icon_size;
        let chevron = self.side(rect, Rect::from_center_size(pos2(rect.left() + size / 2.0, rect.center().y), egui::Vec2::splat(size)));
        if self.right_to_left() && !open {
            crate::icons::paint_ink_mirrored(ui.painter(), chevron, "chevron_right", t.form_dim);
        } else {
            crate::disclosure(ui.painter(), chevron.center(), open, t.form_dim);
        }
        let from = rect.left() + size + t.space_6;
        let title = line(ui, section.title, crate::type_face::semibold(t.font_label), t.form_ink, rect.right() - from);
        let cut = title.elided;
        let at = self.side(rect, Rect::from_min_size(pos2(from, rect.top()), vec2(title.size().x, rect.height())));
        ui.painter().galley(crate::text::centred_in(ui.painter(), &title, at.center()), title, t.form_ink);
        fold.widget_info(|| egui::WidgetInfo::selected(egui::Role::DisclosureTriangle, ui.is_enabled(), open, section.title));
        ui.ctx().accesskit_node_builder(fold.id, |node| node.set_expanded(open));
        solidcraft_ui_registry::publish_target(&handle, rect);
        if cut {
            fold.backing_on_hover_text(section.title);
        }
        open
    }

    /// A section's tiles, in as many columns as fit. Every tile takes the keyboard, so the arrow keys reach
    /// those out of view too, but only those in view are drawn.
    fn tiles(
        &self,
        ui: &mut Ui,
        (index, section): (usize, &LibrarySection<'_>),
        shown: &[usize],
        add: Option<&str>,
        gone: &mut Option<(usize, usize)>,
    ) -> Option<LibraryAnswer> {
        if let Some((from, number)) = gone.filter(|(from, _)| index >= *from) {
            let number = if index == from { number } else { 0 };
            let next = shown.iter().find(|at| **at >= number).or(shown.last());
            if let Some(tile) = next.and_then(|at| section.tiles.get(*at)) {
                ui.memory_mut(|memory| memory.request_focus(self.tile_id(section.key, tile.key)));
                *gone = None;
            }
        }
        let t = Tokens::get();
        let gap = t.space_6;
        let room = dimension(ui.available_width());
        let (columns, width) = grid_geometry(room, TILE_MIN_WIDTH, gap, usize::MAX);
        let size = vec2(width, t.space_6 + PICTURE_HEIGHT + t.space_24);
        let rows = (shown.len() + usize::from(add.is_some())).div_ceil(columns);
        let height = (rows as f32 * (size.y + gap) - gap).max(0.0);
        let (grid, _) = ui.allocate_exact_size(vec2(room, height), Sense::hover());
        let place = |at: usize| {
            let corner = vec2((at % columns) as f32 * (size.x + gap), (at / columns) as f32 * (size.y + gap));
            self.side(grid, Rect::from_min_size(grid.min + corner, size))
        };
        let mut answer = None;
        for (at, number) in shown.iter().enumerate() {
            if let Some(tile) = section.tiles.get(*number) {
                answer = answer.or(self.tile(ui, place(at), (index, section.key), (*number, tile)));
            }
        }
        if let Some(label) = add {
            let rect = place(shown.len());
            let handle = format!("{}:{}:add", self.id, section.key);
            let response = ui.interact(rect, self.state(&handle), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let ink = if response.hovered() || response.has_focus() { t.form_ink } else { t.form_dim };
            ui.painter().rect_stroke(rect, t.radius_md, t.control_border_stroke(t.control_border), egui::StrokeKind::Inside);
            crate::icons::paint_ink(ui.painter(), Rect::from_center_size(picture(rect).center(), egui::Vec2::splat(t.space_12)), "plus", ink);
            if name(ui, rect, label, ink, response, &handle, false) {
                answer = Some(LibraryAnswer::Add { section: index });
            }
        }
        answer
    }

    fn tile(&self, ui: &mut Ui, rect: Rect, (section, key): (usize, &str), (number, tile): (usize, &LibraryTile<'_>)) -> Option<LibraryAnswer> {
        let handle = format!("{}:{key}:tile:{}", self.id, tile.key);
        let id = self.tile_id(key, tile.key);
        let response = ui.interact(rect, id, Sense::click());
        if response.gained_focus() {
            ui.scroll_to_rect(rect, None);
        }
        if response.clicked() || response.secondary_clicked() {
            response.request_focus();
        }
        let mut delete = tile.deletable && response.has_focus() && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Delete));
        let mut picked = false;
        if ui.is_rect_visible(rect) {
            let menu_open = tile.deletable && Menu::context_active(&response);
            delete |= menu_open && Menu::context_items(&response, &[Item::action("delete", self.delete, "")]).is_some();
            let t = Tokens::get();
            let accent = TabAccent::current(ui.ctx());
            let lit = tile.picked || menu_open;
            ui.painter().rect_filled(rect, t.radius_md, if lit { accent.soft } else { t.input_fill() });
            if lit || response.has_focus() {
                ui.painter().rect_stroke(rect, t.radius_md, t.primary_border(accent.ink), egui::StrokeKind::Inside);
            } else if response.hovered() {
                ui.painter().rect_stroke(rect, t.radius_md, t.control_border_stroke(t.control_border), egui::StrokeKind::Inside);
            }
            (tile.picture)(&ui.painter().with_clip_rect(ui.clip_rect().intersect(rect)), picture(rect));
            picked = name(ui, rect, tile.name, t.form_ink, response, &handle, tile.picked);
        }
        if delete {
            // The menu had the keyboard.
            ui.memory_mut(|memory| memory.request_focus(id));
            ui.data_mut(|data| data.insert_temp(self.state("asked"), Asked { id, key: tile.key.to_owned(), section, number }));
            return Some(LibraryAnswer::Delete { section, tile: number });
        }
        picked.then_some(LibraryAnswer::Picked { section, tile: number })
    }

    /// The interface's own words say which way it reads; a name someone typed doesn't turn it round.
    fn right_to_left(&self) -> bool {
        solidcraft_ui_text::bidi::has_rtl(self.search_hint)
    }

    /// `rect`, laid out from the left of `area`, on the side of it that the interface reads from.
    fn side(&self, area: Rect, rect: Rect) -> Rect {
        if !self.right_to_left() {
            return rect;
        }
        let left = area.left() + (area.right() - rect.right());
        Rect::from_min_size(pos2(left, rect.top()), rect.size())
    }
}

/// What a tile and the tile that adds one share: the name on one line under the picture, whole on hover
/// when it is cut, and what a screen reader says. Returns whether it was clicked.
fn name(ui: &Ui, rect: Rect, name: &str, ink: egui::Color32, response: Response, handle: &str, picked: bool) -> bool {
    let t = Tokens::get();
    let text = line(ui, name, egui::FontId::proportional(t.font_small), ink, rect.width() - t.space_8);
    let cut = text.elided;
    let area = Rect::from_min_max(pos2(rect.left(), picture(rect).bottom()), rect.max);
    ui.painter().galley(crate::text::centred_in(ui.painter(), &text, area.center()), text, ink);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), picked, name));
    solidcraft_ui_registry::publish_target(handle, rect);
    let clicked = response.clicked();
    if cut {
        response.backing_on_hover_text(name);
    }
    clicked
}

/// Any part of a name finds it. The settings' search adds accents, but needs two characters, and one is a
/// whole word in Chinese or Japanese.
fn finds(query: &str, name: &str) -> bool {
    crate::settings_search::matches_text(query, &[name]) || name.to_lowercase().contains(&query.to_lowercase())
}

fn picture(tile: Rect) -> Rect {
    let inset = Tokens::get().space_6;
    Rect::from_min_size(tile.min + vec2(inset, inset), vec2((tile.width() - 2.0 * inset).max(0.0), PICTURE_HEIGHT))
}

/// `text` on one line, cut with an ellipsis at `width`.
fn line(ui: &Ui, text: &str, font: egui::FontId, ink: egui::Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    ui.painter().layout_job(job)
}

#[cfg(test)]
#[path = "tile_library_tests.rs"]
mod tests;
