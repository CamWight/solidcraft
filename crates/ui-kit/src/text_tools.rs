//! The tools over a text box, in one frame with it: quiet buttons that show what is on, the text's colour,
//! and words that act. See `docs/ui-kit.md`.

use egui::{Response, Ui, vec2};
use solidcraft_theme::Tokens;

use crate::BackingTooltipExt as _;

/// How a quiet button is drawn: no border, a fill under the pointer, and the selected fill while it is on.
fn quiet_look(ui: &Ui, response: &Response, on: bool) -> (egui::Color32, egui::Color32) {
    let t = Tokens::get();
    let enabled = ui.is_enabled();
    let fill = if on {
        t.selected_bg
    } else if enabled && (response.hovered() || response.has_focus()) {
        t.hover
    } else {
        egui::Color32::TRANSPARENT
    };
    let ink = if !enabled {
        t.form_dim.gamma_multiply(0.5)
    } else if on {
        t.selected_ink
    } else {
        t.form_ink
    };
    (fill, ink)
}

fn quiet_frame(ui: &Ui, response: &Response, on: bool) -> egui::Color32 {
    let t = Tokens::get();
    let (fill, ink) = quiet_look(ui, response, on);
    ui.painter().rect_filled(response.rect, t.control_radius, fill);
    if response.has_focus() {
        ui.painter().rect_stroke(response.rect, t.control_radius, egui::Stroke::new(1.0, t.form_primary), egui::StrokeKind::Inside);
    }
    if response.enabled() && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ink
}

fn publish(ui: &Ui, response: &Response, name: &str) {
    let key = format!("dialog:button:{}:{name}", super::layout::label(ui));
    solidcraft_ui_registry::publish_handle(&key, response.rect.center());
    solidcraft_ui_registry::publish_rect(&key, response.rect);
}

/// One tool of a text box's row: `icon` painted on a square with no border, lit while `on`. `name`, already in
/// the user's language, is its tip, its accessible label and its handle. Tokens: hover, selected_bg/ink,
/// form_ink, form_primary, control_radius; `control_height` for its side, `space_4` round the picture.
pub fn text_tool(ui: &mut Ui, name: &str, icon: super::SearchIcon<'_>, on: bool) -> Response {
    let t = Tokens::get();
    let (rect, response) = ui.allocate_exact_size(vec2(t.control_height, t.control_height), egui::Sense::click());
    let ink = quiet_frame(ui, &response, on);
    icon(ui.painter(), rect.shrink(t.space_4), ink);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, name));
    publish(ui, &response, name);
    response.backing_on_hover_text(name)
}

/// A word that acts, with no border, after the picture `icon` when it has one: an action beside others that
/// weigh more. `label` is already in the user's language. Tokens: [`text_tool`]'s; font_label, space_6/8/14.
pub fn quiet_button(ui: &mut Ui, label: &str, icon: Option<&str>) -> Response {
    let t = Tokens::get();
    let words = ui.painter().layout_no_wrap(label.to_owned(), egui::FontId::proportional(t.font_label), t.form_ink);
    let before = if icon.is_some() { t.space_14 + t.space_6 } else { 0.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(words.size().x.ceil() + before + 2.0 * t.space_8, t.control_height), egui::Sense::click());
    let ink = quiet_frame(ui, &response, false);
    let mut left = rect.left() + t.space_8;
    if let Some(icon) = icon {
        let at = egui::Rect::from_center_size(egui::pos2(left + t.space_14 / 2.0, rect.center().y), vec2(t.space_14, t.space_14));
        crate::icons::paint_ink(ui.painter(), at, icon, ink);
        left += before;
    }
    let top = in_the_middle(ui, &words, rect.center().y);
    ui.painter().galley_with_override_text_color(egui::pos2(left, top), words, ink);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    publish(ui, &response, label);
    response
}

/// The quiet word before a control or at a row's end, no wider than itself: a `Text::Hint` takes the row's whole
/// width. `text` is already in the user's language. Tokens: font_body, form_dim, control_height.
pub fn quiet_label(ui: &mut Ui, text: &str, key: &str) -> Response {
    let t = Tokens::get();
    row_words(ui, text, key, egui::FontId::proportional(t.font_body), t.form_dim)
}

/// The word that names what a row's controls are for, as `quiet_label` stands in it: in the text's own ink, and
/// `strong` for the name of what is picked. `text` is already in the user's language. Tokens: font_label/button,
/// form_ink, control_height.
pub fn named_label(ui: &mut Ui, text: &str, key: &str, strong: bool) -> Response {
    let t = Tokens::get();
    let font = if strong { crate::type_face::semibold(t.font_button) } else { egui::FontId::proportional(t.font_label) };
    row_words(ui, text, key, font, t.form_ink)
}

/// The top of `words` where their capitals stand in the middle at `y`, as a button's do: a script's own font can
/// have its letters high in their row.
pub(crate) fn in_the_middle(ui: &Ui, words: &egui::Galley, y: f32) -> f32 {
    y - words.size().y / 2.0 - egui::galley_cap_ink_rise(ui.painter(), words)
}

fn row_words(ui: &mut Ui, text: &str, key: &str, font: egui::FontId, ink: egui::Color32) -> Response {
    let words = ui.painter().layout_no_wrap(text.to_owned(), font, ink);
    let (rect, response) = ui.allocate_exact_size(vec2(words.size().x.ceil(), Tokens::get().control_height), egui::Sense::hover());
    let top = in_the_middle(ui, &words, rect.center().y);
    ui.painter().galley(egui::pos2(rect.left(), top), words, ink);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), text));
    solidcraft_ui_registry::publish_target(&format!("dialog:label:{key}"), rect);
    response
}

/// Two buttons in one frame, an arrow up and an arrow down: what is moved or made larger that way. Each is given
/// as its tip and whether it can be used, and the tip then says why it can't. Which was clicked: true for up.
/// Tokens: input fill, hover, form_ink/dim, control_border, control_radius, control_height, space_4/8.
pub fn arrow_pair(ui: &mut Ui, target: &str, [up, down]: [(&str, bool); 2]) -> Option<bool> {
    let t = Tokens::get();
    let side = t.control_height;
    let (rect, _) = ui.allocate_exact_size(vec2(2.0 * side, side), egui::Sense::hover());
    ui.painter().rect_filled(rect, t.control_radius, t.input_fill());
    let mut clicked = None;
    for (is_up, (tip, enabled)) in [(true, up), (false, down)] {
        let half = egui::Rect::from_min_size(rect.min + vec2(if is_up { 0.0 } else { side }, 0.0), vec2(side, side));
        let mut one = ui.new_child(egui::UiBuilder::new().id_salt((target, is_up)).max_rect(half));
        if !enabled {
            one.disable();
        }
        let response = one.allocate_rect(half, egui::Sense::click());
        let ink = quiet_frame(&one, &response, false);
        let (middle, reach, wing) = (half.center(), t.space_4 + 1.0, t.space_4);
        let to = if is_up { -reach } else { reach };
        let stroke = egui::Stroke::new(1.5, ink);
        let tip_at = middle + vec2(0.0, to);
        one.painter().line_segment([middle - vec2(0.0, to), tip_at], stroke);
        for across in [-wing, wing] {
            one.painter().line_segment([tip_at, tip_at + vec2(across, -to.signum() * wing)], stroke);
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
        solidcraft_ui_registry::publish_target(&format!("{target}:{}", if is_up { "up" } else { "down" }), half);
        if response.clicked() {
            clicked = Some(is_up);
        }
        response.backing_on_hover_text(tip).backing_on_disabled_hover_text(tip);
    }
    ui.painter().vline(rect.center().x, rect.y_range(), egui::Stroke::new(1.0, t.control_border));
    ui.painter().rect_stroke(rect, t.control_radius, t.control_border_stroke(t.control_border), egui::StrokeKind::Inside);
    clicked
}

/// The tools of a text over the text, in one frame: `tools` on a strip of their own, a line, then `content`. A
/// text box in `content` takes the frame for its own and draws none. Tokens: border, control_fill, input fill,
/// radius_lg, space_4/8/14.
pub fn tool_box<A, B>(ui: &mut Ui, tools: impl FnOnce(&mut Ui) -> A, content: impl FnOnce(&mut Ui) -> B) -> (A, B) {
    let t = Tokens::get();
    let line = t.container_border(t.border);
    let frame = egui::Frame::NONE.fill(t.input_fill()).stroke(line).corner_radius(t.radius_lg);
    crate::Container::show_backing(ui, frame, |ui| {
        ui.set_min_width(ui.available_width().max(0.0));
        ui.spacing_mut().item_spacing.y = 0.0;
        let above = egui::CornerRadius { nw: t.radius_lg, ne: t.radius_lg, sw: 0, se: 0 };
        let strip = egui::Frame::NONE.fill(t.hover.gamma_multiply(0.5)).corner_radius(above).inner_margin(t.space_4);
        let tools = strip
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width().max(0.0));
                tools(ui)
            })
            .inner;
        let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter().hline(rule.x_range(), rule.center().y, line);
        let margin = egui::Margin::symmetric(t.space_8 as i8, t.space_8 as i8);
        let content = egui::Frame::NONE
            .inner_margin(margin)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width().max(0.0));
                ui.spacing_mut().item_spacing.y = t.space_4;
                let visuals = ui.visuals_mut();
                visuals.text_edit_bg_color = Some(egui::Color32::TRANSPARENT);
                // Its width alone: the colour is the ink of the letters picked.
                visuals.selection.stroke.width = 0.0;
                for state in [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered, &mut visuals.widgets.active, &mut visuals.widgets.open] {
                    state.bg_stroke = egui::Stroke::NONE;
                }
                content(ui)
            })
            .inner;
        (tools, content)
    })
    .inner
}

/// A bed under a picture as wide as its column, with a fine line round it: in a light theme it is as white as paper.
/// Tokens: input fill, border, radius_lg, space_14.
pub fn picture_bed<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = Tokens::get();
    let frame = egui::Frame::NONE.fill(t.input_fill()).stroke(t.container_border(t.border)).corner_radius(t.radius_lg).inner_margin(t.space_14);
    crate::Container::show_backing(ui, frame, |ui| {
        ui.set_min_width(ui.available_width().max(0.0));
        add(ui)
    })
    .inner
}

/// How wide `add` was the last time it was drawn here under `key`: what decides, before it is drawn, whether it
/// stands beside something or on a row of its own. The first time it is drawn, the frame is drawn once more.
pub fn width_kept<R>(ui: &mut Ui, key: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = width_id(key);
    let drawn = ui.scope(add);
    let wide = drawn.response.rect.width();
    let was = ui.data_mut(|data| {
        let was = data.get_temp::<f32>(id);
        data.insert_temp(id, wide);
        was
    });
    if was.is_none_or(|was| (was - wide).abs() > 0.5) {
        ui.ctx().request_discard("a row's width changed");
    }
    drawn.inner
}

/// What [`width_kept`] kept under `key`: 0 before it was drawn.
pub fn kept_width(ui: &Ui, key: &str) -> f32 {
    ui.data(|data| data.get_temp(width_id(key))).unwrap_or(0.0)
}

fn width_id(key: &str) -> egui::Id {
    egui::Id::unique(("kept_width", key))
}
