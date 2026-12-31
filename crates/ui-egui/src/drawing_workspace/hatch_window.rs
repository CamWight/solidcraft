//! What the Hatch window shows (#19046): the patterns as pictures to pick from, and the controls along its
//! bottom. What an answer does is [`super::fill`]'s.
use std::cell::RefCell;
use std::collections::HashMap;

use cad_values::{Loop2, Region2, Vec2};
use egui::{Color32, Painter, Rect, Ui};
use solidcraft_engine::doc::drawing::Drawing;
use solidcraft_engine::doc::drawing::hatch::{Pattern, SCALES};
use solidcraft_engine::doc::ids;
use solidcraft_engine::geom::paper::MAX_LINE_MM;
use solidcraft_kernel::hatch::Mark;
use solidcraft_theme::Tokens;

use super::fill::Choice;
use crate::ui_kit::{self, LibraryAnswer, LibrarySection, LibraryTile, TileLibrary};

/// A tile shows black on white paper in every theme, as the sheet prints.
const PAPER: Color32 = Color32::WHITE;
const INK: Color32 = Color32::BLACK;
/// How far apart the finest lines of a pattern are on its tile, in points: a tile shows a pattern's look, not
/// its size.
const FINEST_PT: f64 = 4.5;
/// How much a tile's size may differ from its picture's, in points: scrolling moves its edges by rounding alone.
const SAME_SIZE_PT: f32 = 0.5;
/// The thinnest line that can be set.
const THINNEST_MM: f64 = 0.01;

/// What the window says above the patterns.
pub(crate) enum Note {
    /// What the next click does, or what the hatch needs.
    Hint(String),
    /// The hatch can be seen, but not as a person may expect.
    Warning(String),
    /// The hatch can't be seen on the sheet.
    Unseen(String),
}

/// What was clicked among the patterns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Asked {
    Paint(Choice),
    /// A pattern file to add patterns from.
    File,
    /// Take this pattern out of the drawing.
    Delete(u64),
}

/// The patterns to pick from: the drawing's own first, then the built-in ones.
pub(crate) struct Patterns<'a> {
    pub(super) drawing: &'a Drawing,
    pub(super) picked: Choice,
    pub(super) pictures: &'a Pictures,
}

/// One tile: its paint, its key and its name.
struct Listed<'a>(Choice, String, &'a str);

impl Patterns<'_> {
    pub(crate) fn show(&self, ui: &mut Ui, query: &mut String) -> Option<Asked> {
        // A saved pattern that is one of the built-in ones is that tile, and isn't listed twice.
        let own = self.drawing.patterns.iter().filter(|saved| Choice::built_in(&saved.pattern).is_none());
        let own: Vec<_> = own.map(|saved| Listed(Choice::Saved(saved.id), ids::encode(saved.id), &saved.pattern.name)).collect();
        let basic = vec![
            Listed(Choice::Solid, "solid".into(), tr!("ui.drawing_fill_tool.solid")),
            Listed(Choice::Lines45, "lines_45".into(), tr!("ui.drawing_fill_tool.lines")),
            Listed(Choice::CrossHatch, "cross_hatch".into(), tr!("ui.drawing_fill_tool.crossed")),
        ];
        let (own_pictures, basic_pictures) = (self.pictures_of(&own), self.pictures_of(&basic));
        let sections = [
            LibrarySection { key: "drawing", title: tr!("ui.drawing_fill_tool.in_drawing"), add: None, tiles: self.tiles(&own, &own_pictures, true) },
            LibrarySection {
                key: "basic",
                title: tr!("ui.drawing_fill_tool.basic"),
                add: Some(tr!("ui.drawing_fill_tool.from_file")),
                tiles: self.tiles(&basic, &basic_pictures, false),
            },
        ];
        let library = TileLibrary {
            id: "drawing:fill:pattern",
            search_hint: tr!("ui.drawing_fill_tool.search"),
            nothing_found: tr!("ui.browser_search_none"),
            delete: tr!("ui.delete"),
            sections: &sections,
        };
        let choice = |section: usize, tile: usize| [&own, &basic].get(section)?.get(tile).map(|listed| listed.0);
        match library.show(ui, query)? {
            LibraryAnswer::Picked { section, tile } => choice(section, tile).map(Asked::Paint),
            LibraryAnswer::Add { .. } => Some(Asked::File),
            LibraryAnswer::Delete { section, tile } => match choice(section, tile)? {
                Choice::Saved(pattern) => Some(Asked::Delete(pattern)),
                _ => None,
            },
        }
    }

    fn pictures_of(&self, listed: &[Listed<'_>]) -> Vec<impl Fn(&Painter, Rect)> {
        listed.iter().map(|listed| listed.0).map(|choice| move |painter: &Painter, rect: Rect| self.picture(painter, rect, choice)).collect()
    }

    fn tiles<'b>(&self, listed: &'b [Listed<'b>], pictures: &'b [impl Fn(&Painter, Rect)], deletable: bool) -> Vec<LibraryTile<'b>> {
        let tiles = listed.iter().zip(pictures);
        tiles.map(|(Listed(choice, key, name), picture)| LibraryTile { key, name, picked: *choice == self.picked, deletable, picture }).collect()
    }

    fn picture(&self, painter: &Painter, rect: Rect, choice: Choice) {
        let t = Tokens::get();
        painter.rect_filled(rect, t.radius_sm, PAPER);
        if choice == Choice::Solid {
            painter.rect_filled(rect.shrink(t.space_6), 0.0, INK);
            return;
        }
        let mut kept = self.pictures.0.borrow_mut();
        if kept.get(&choice).is_none_or(|picture| (picture.size - rect.size()).abs().max_elem() > SAME_SIZE_PT) {
            let Some(pattern) = choice.pattern(self.drawing) else { return };
            kept.insert(choice, Picture::of(&pattern, rect.size()));
        }
        for [a, b] in kept.get(&choice).into_iter().flat_map(|picture| &picture.marks) {
            let (a, b) = (rect.left_bottom() + *a, rect.left_bottom() + *b);
            if a == b {
                painter.circle_filled(a, 0.75, INK);
            } else {
                painter.line_segment([a, b], egui::Stroke::new(1.0, INK));
            }
        }
    }
}

/// The tiles' pictures, each worked out once.
#[derive(Default)]
pub(crate) struct Pictures(RefCell<HashMap<Choice, Picture>>);

struct Picture {
    size: egui::Vec2,
    /// Each line from end to end, in points from the lower left corner; a dot starts where it ends.
    marks: Vec<[egui::Vec2; 2]>,
}

impl Picture {
    /// `pattern` on a tile of `size`. One that can't be drawn at that size leaves its paper empty.
    fn of(pattern: &Pattern, size: egui::Vec2) -> Self {
        let points_per_mm = FINEST_PT / finest_mm(pattern);
        let (width, height) = (f64::from(size.x) / points_per_mm, f64::from(size.y) / points_per_mm);
        let corners = [Vec2::ZERO, Vec2::new(width, 0.0), Vec2::new(width, height), Vec2::new(0.0, height)];
        let paper = Region2 { outer: Loop2::polygon(&corners), holes: Vec::new() };
        let at = |p: Vec2| egui::vec2((p.x * points_per_mm) as f32, (-p.y * points_per_mm) as f32);
        let marks = pattern.marks(&paper).unwrap_or_default().into_iter();
        let marks = marks.map(|mark| match mark {
            Mark::Line { a, b } => [at(a), at(b)],
            Mark::Dot { at: dot } => [at(dot), at(dot)],
        });
        Self { size, marks: marks.collect() }
    }
}

/// The smallest distance that makes `pattern`'s look: between two lines, or along a dash. Dashes far shorter
/// than the lines are apart are dots, and don't count.
fn finest_mm(pattern: &Pattern) -> f64 {
    let distances = pattern.families.iter().flat_map(|family| {
        let apart = family.delta_y.abs();
        family.dashes.iter().map(|dash| dash.abs()).filter(move |dash| *dash > apart / 8.0).chain([apart])
    });
    distances.fold(f64::INFINITY, f64::min)
}

/// The controls along the window's bottom, and what became of them this frame.
pub(super) struct Controls {
    pub(super) width_mm: f64,
    pub(super) scale: f64,
    pub(super) angle_deg: f64,
    /// Whether the paint has lines: a solid hatch has nothing of these to set.
    pub(super) lines: bool,
    /// Whether there is a hatch to delete.
    pub(super) deletes: bool,
    /// The one of them that is still being typed or dragged. A press anywhere else ends that.
    pub(super) setting: Option<&'static str>,
    /// Whether that one is dragged.
    pub(super) dragging: bool,
    pub(super) delete: bool,
}

/// The captions of the three fields and each field's width, in `room` points together, for these numbers. As the
/// numbers grow the space round them goes first, then the end of the longest caption.
fn fitted(ui: &Ui, room: f32, captions: [&str; 3], numbers: [String; 3]) -> [(String, f32); 3] {
    let font = ui.style().drag_value_text_style.resolve(ui.style());
    let wide = |text: &str| ui.painter().layout_no_wrap(text.to_owned(), font.clone(), INK).size().x.ceil();
    let numbers = numbers.map(|number| wide(&format!(" {number}")));
    let mut captions = captions.map(str::to_owned);
    let taken = |captions: &[String; 3]| captions.iter().map(|caption| wide(caption)).chain(numbers).sum::<f32>();
    let least = Tokens::get().space_2;
    while taken(&captions) + 6.0 * least > room {
        let longest = captions.iter_mut().filter(|caption| caption.chars().count() > 2).max_by(|a, b| wide(a).total_cmp(&wide(b)));
        let Some(longest) = longest else { break };
        let kept = longest.trim_end_matches('…').chars().count().saturating_sub(1);
        *longest = longest.chars().take(kept).chain(['…']).collect();
    }
    let most = ui.spacing().button_padding.x.max(least);
    let padding = ((room - taken(&captions)) / 6.0).clamp(least, most);
    let [first, second, third] = numbers.map(|number| number + 2.0 * padding);
    let [line, scale, angle] = captions;
    [(line, first), (scale, second), (angle, third)].map(|(caption, width)| {
        let width = width + wide(&caption);
        (caption, width)
    })
}

pub(super) fn controls(ui: &mut Ui, controls: &mut Controls) {
    let t = Tokens::get();
    let band = ui.max_rect();
    ui.add_enabled_ui(controls.lines, |ui| {
        let names = [tr!("ui.drawing_fill_tool.pen"), tr!("ui.drawing_fill_tool.scale"), tr!("ui.drawing_fill_tool.angle")];
        // Two places, as line widths are written, and a third only where a width has one.
        let hundredths = controls.width_mm * 100.0;
        let decimals = if (hundredths - hundredths.round()).abs() < 0.05 { 2 } else { 3 };
        let numbers = [
            format!("{:.*} mm", usize::from(decimals), controls.width_mm),
            ui_kit::scale_text(controls.scale),
            format!("{}°", (controls.angle_deg * 100.0).round() / 100.0),
        ];
        // The bin keeps its place at the right, and a gap before it.
        let room = band.width() - t.control_height - 3.0 * ui.spacing().item_spacing.x;
        let fields = fitted(ui, room, names, numbers);
        let pressed = ui.input(|input| input.pointer.interact_pos().filter(|_| input.pointer.any_pressed()));
        for ((key, name), (caption, width)) in ["pen", "scale", "angle"].into_iter().zip(names).zip(fields) {
            ui.spacing_mut().interact_size.x = width;
            ui.spacing_mut().button_padding.x = t.space_2;
            let field = match key {
                "pen" => ui_kit::captioned_length_field(ui, &caption, &mut controls.width_mm, "mm", decimals, THINNEST_MM..=MAX_LINE_MM, 0.01),
                "scale" => ui_kit::captioned_scale_field(ui, &caption, &mut controls.scale, SCALES),
                _ => ui_kit::captioned_angle_field(ui, &caption, &mut controls.angle_deg),
            };
            let field = if caption == name { field } else { field.on_hover_text(name) };
            solidcraft_ui_registry::publish_target(&format!("drawing:fill:{key}"), field.rect);
            let elsewhere = pressed.is_some_and(|at| !field.rect.contains(at));
            if (field.has_focus() || field.dragged()) && !elsewhere {
                controls.setting = Some(key);
                controls.dragging = field.dragged();
            }
        }
    });
    if controls.deletes {
        let size = egui::Vec2::splat(t.control_height);
        let bin = Rect::from_center_size(egui::pos2(band.right() - size.x / 2.0, band.center().y), size);
        let button = ui_kit::quiet_icon_button_at(ui, bin, "delete", tr!("cmd.drawing_fill_delete"));
        solidcraft_ui_registry::publish_target("drawing:fill:delete", button.rect);
        controls.delete = button.clicked();
    }
}
