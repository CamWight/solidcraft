//! The controls of a formatting bar over a text: flat buttons that show the style they set, and the ground the text
//! stands on. A drawing note's window uses them.

use egui::text::LayoutJob;
use egui::{Rect, Response, Sense, Stroke, TextFormat, Ui, vec2};
use solidcraft_theme::Tokens;

use crate::BackingTooltipExt as _;

/// What a [`FormatButton`] shows. The letters are in the app's language already.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FormatMark<'a> {
    Plain(&'a str),
    Bold(&'a str),
    Italic(&'a str),
    Underlined(&'a str),
    Struck(&'a str),
    /// A letter over a bar in the colour set; none for the text's own.
    Colour(&'a str, Option<[u8; 3]>),
    /// A single-colour icon.
    Icon(&'a str),
    /// Nothing but the arrow: the other choices of the button before it.
    More,
}

/// A flat button of a formatting bar: lit while its style is on, with an arrow when it opens a list.
/// Tokens: `control_height, control_radius, hover, selected_bg/ink, form_ink/dim, font_label, form_icon_inset`.
pub struct FormatButton<'a> {
    mark: FormatMark<'a>,
    name: &'a str,
    tip: Option<&'a str>,
    on: Option<bool>,
    arrow: bool,
    directional: bool,
}

impl<'a> FormatButton<'a> {
    /// A button showing `mark`, called `name` by its tooltip and to a screen reader (already translated).
    pub fn new(mark: FormatMark<'a>, name: &'a str) -> Self {
        Self { mark, name, tip: None, on: None, arrow: mark == FormatMark::More, directional: false }
    }

    /// The width of a button that shows `mark`, with its arrow when it has one.
    pub fn width(ui: &Ui, mark: FormatMark<'a>, arrow: bool) -> f32 {
        let t = Tokens::get();
        let letters = Self::new(mark, "").letters(ui, t.form_ink).map_or(0.0, |letters| letters.size().x.ceil() + t.space_12);
        let body = if mark == FormatMark::More { t.space_2 } else { letters.max(side()) };
        body + if arrow { t.space_12 } else { 0.0 }
    }

    /// It turns something on and off, and this is how it stands.
    pub fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }

    /// It opens a list.
    pub fn arrow(mut self) -> Self {
        self.arrow = true;
        self
    }

    /// Its tooltip, when that says more than its name.
    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = Some(tip);
        self
    }

    /// Its icon follows the reading direction: an indent, a list.
    pub fn directional(mut self) -> Self {
        self.directional = true;
        self
    }

    fn ink(&self) -> egui::Color32 {
        let t = Tokens::get();
        if self.on == Some(true) { t.selected_ink } else { t.form_ink }
    }

    /// Its letters with their style, in `ink`: the line under or through them too.
    fn letters(&self, ui: &Ui, ink: egui::Color32) -> Option<std::sync::Arc<egui::Galley>> {
        let t = Tokens::get();
        let text = match self.mark {
            FormatMark::Plain(text) | FormatMark::Bold(text) | FormatMark::Italic(text) => text,
            FormatMark::Underlined(text) | FormatMark::Struck(text) | FormatMark::Colour(text, _) => text,
            FormatMark::Icon(_) | FormatMark::More => return None,
        };
        let line = |on: bool| if on { Stroke::new(1.0, ink) } else { Stroke::NONE };
        let font_id = match self.mark {
            FormatMark::Bold(_) => crate::type_face::bold(t.font_label),
            FormatMark::Colour(..) => crate::type_face::semibold(t.font_label),
            _ => egui::FontId::proportional(t.font_label),
        };
        let format = TextFormat {
            font_id,
            color: ink,
            italics: matches!(self.mark, FormatMark::Italic(_)),
            underline: line(matches!(self.mark, FormatMark::Underlined(_))),
            strikethrough: line(matches!(self.mark, FormatMark::Struck(_))),
            ..Default::default()
        };
        let job = LayoutJob::single_section(text.to_owned(), format);
        Some(ui.fonts_mut(|fonts| fonts.layout_job(job)))
    }

    /// Draw it.
    pub fn show(self, ui: &mut Ui) -> Response {
        let t = Tokens::get();
        let (rect, response) = ui.allocate_exact_size(vec2(Self::width(ui, self.mark, self.arrow), side()), Sense::click());
        let enabled = ui.is_enabled();
        let rtl = ui.layout().prefer_right_to_left();
        let fill = match (self.on, response.hovered()) {
            (Some(true), _) => Some(t.selected_bg),
            (_, true) => Some(t.hover),
            _ => None,
        };
        if let Some(fill) = fill {
            ui.painter().rect_filled(rect, t.control_radius, fill);
        }
        if response.has_focus() {
            ui.painter().add(super::native_button_focus(ui, &response, rect));
        }
        let ink = if enabled { self.ink() } else { t.form_dim };
        let (mut body, mut arrow) = (rect, None);
        if self.arrow {
            let at = if rtl { rect.left() + t.space_12 } else { rect.right() - t.space_12 };
            let (left, right) = rect.split_left_right_at_x(at);
            (body, arrow) = if rtl { (right, Some(left)) } else { (left, Some(right)) };
        }
        if let Some(letters) = self.letters(ui, ink) {
            let mut at = body.center() - letters.size() / 2.0;
            if let FormatMark::Colour(_, colour) = self.mark {
                at.y -= t.space_2;
                let under = Rect::from_min_size(at, letters.size()).bottom();
                let bar = Rect::from_center_size(egui::pos2(body.center().x, under), vec2(t.space_12, t.space_2 + 1.0));
                let paint = colour.map_or(ink, |rgb| solidcraft_theme::srgb(rgb.map(|c| f32::from(c) / 255.0)));
                ui.painter().rect(bar, 1.0, paint, Stroke::new(0.5, t.form_dim), egui::StrokeKind::Outside);
            }
            ui.painter().galley(at, letters, ink);
        }
        if let FormatMark::Icon(icon) = self.mark {
            let place = body.shrink(t.form_icon_inset.min(body.height() / 4.0));
            if self.directional && rtl {
                crate::icons::paint_ink_mirrored(ui.painter(), place, icon, ink);
            } else {
                crate::icons::paint_ink(ui.painter(), place, icon, ink);
            }
        }
        if let Some(arrow) = arrow {
            let chevron = Rect::from_center_size(arrow.center(), vec2(t.space_8, t.space_8));
            crate::dropdown_indicator(ui.painter(), chevron, if response.hovered() { t.form_ink } else { t.form_dim });
        }
        response.widget_info(|| match self.on {
            Some(on) => egui::WidgetInfo::selected(egui::Role::Button, enabled, on, self.name),
            None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, self.name),
        });
        response.on_hover_cursor(egui::CursorIcon::PointingHand).backing_on_hover_text(self.tip.unwrap_or(self.name))
    }
}

/// The height of a [`FormatButton`], and the least width of its mark.
fn side() -> f32 {
    let t = Tokens::get();
    t.control_height - t.space_2
}

/// The rule between two rows of a formatting bar, `margin` past the rows at both ends: to the window's edges.
/// Tokens: `dialog_rule`.
pub fn format_rule(ui: &mut Ui, margin: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    let t = Tokens::get();
    t.secondary_hline(ui.painter(), rect.x_range().expand(margin), rect.center().y, t.dialog_rule);
}

/// The ground a window's text stands on, `margin` past the text at both sides: to the window's edges, with a rule
/// above and below. Tokens: `input_fill, dialog_rule, space_8`.
pub fn text_ground<R>(ui: &mut Ui, margin: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = Tokens::get();
    let ground = ui.painter().add(egui::Shape::Noop);
    let shown = ui.vertical(|ui| {
        ui.add_space(t.space_8);
        let inner = add(ui);
        ui.add_space(t.space_8);
        inner
    });
    let across = ui.max_rect().x_range().expand(margin);
    let rect = Rect::from_x_y_ranges(across, shown.response.rect.y_range());
    ui.painter().set(ground, egui::Shape::rect_filled(rect, 0.0, t.input_fill()));
    for y in [rect.top(), rect.bottom()] {
        t.secondary_hline(ui.painter(), across, y, t.dialog_rule);
    }
    shown.inner
}

/// The ground of a window's last `rows` rows, with its Cancel and OK, `add` in the middle of it. It is as high as a
/// [`super::Panel::pinned_footer`] of as many rows, which it fills, with a rule to the window's other rows.
/// Tokens: `dialog_footer, dialog_rule, control_height, space_12`.
pub fn footer_ground<R>(ui: &mut Ui, rows: usize, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = Tokens::get();
    let (ground, _) = ui.allocate_exact_size(vec2(ui.available_width(), super::Panel::footer_height(rows)), Sense::hover());
    ui.painter().rect_filled(ground, 0.0, t.dialog_footer);
    let above = super::DialogButtons::current(ui.ctx()) == super::DialogButtons::Top;
    let rule = if above { ground.bottom() } else { ground.top() };
    t.secondary_hline(ui.painter(), ground.x_range(), rule, t.dialog_rule);
    let rows = rows as f32;
    let high = t.control_height * rows + ui.spacing().item_spacing.y * (rows - 1.0);
    let within = Rect::from_center_size(ground.center(), vec2(ground.width() - 2.0 * t.space_12, high));
    add(&mut ui.new_child(egui::UiBuilder::new().max_rect(within)))
}

#[cfg(test)]
#[path = "format_bar_tests.rs"]
mod tests;
