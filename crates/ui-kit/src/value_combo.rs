//! A number with presets in one box: the number to type or drag, an arrow inside the same frame,
//! one hover and focus ring round both, and the preset list opening under the whole box with the
//! current value highlighted. The title block's and the rich text bar's size and line spacing,
//! and the dimension window's numbers, use it.
//!
//! The list is egui's own popup, opened by the arrow, so its open state lives where egui keeps it:
//! one popup open at a time (opening one list closes another), and a window's Escape check sees
//! it open. While it is shown the list takes Escape, so Escape closes the list and not the window
//! round it, as the kit's dropdowns do. Up and Down move a highlight through the list, from the
//! current value, and Enter picks it. The arrow's name, to screen readers and as its tooltip, is
//! "<hover> presets" ("Presets" with no hover), from the host's catalog.
//!
//! Handles, for tests and scenarios: `<name>` (the whole box), `<name>:arrow`, and while open
//! `<name>:list`, `<name>:own` (the entry of no value), `<name>:preset:<i>` and the row Up and Down have reached, `<name>:highlight`.

use crate::BackingTooltipExt as _;
use egui::{Ui, vec2};
use solidcraft_theme::Tokens;
use solidcraft_ui_registry as registry;

/// The arrow's width inside the box.
const ARROW_WIDTH: f32 = 18.0;
/// A preset row's height.
const ROW_HEIGHT: f32 = 22.0;
/// The tallest the list grows before it scrolls.
const MAX_LIST_HEIGHT: f32 = 260.0;
/// The most decimals a preset list shows.
const MAX_DECIMALS: usize = 6;

/// A number box with an arrow and a list of presets (the module's notes).
pub struct ValueCombo<'a> {
    name: &'a str,
    presets: &'a [f64],
    range: std::ops::RangeInclusive<f64>,
    speed: f64,
    prefix: &'a str,
    suffix: &'a str,
    decimals: Option<usize>,
    width: f32,
    hover: &'a str,
    flat: bool,
    own: Option<(&'a str, &'a mut bool)>,
    mixed: Option<&'a str>,
}

impl<'a> ValueCombo<'a> {
    /// A combo named `name` (its id and its handles' prefix) offering `presets`.
    pub fn new(name: &'a str, presets: &'a [f64]) -> Self {
        Self {
            name,
            presets,
            range: f64::MIN..=f64::MAX,
            speed: 0.05,
            prefix: "",
            suffix: "",
            decimals: None,
            width: 80.0,
            hover: "",
            flat: false,
            own: None,
            mixed: None,
        }
    }

    /// The values the box takes when typed or dragged; a preset outside it is still offered.
    pub fn range(mut self, range: std::ops::RangeInclusive<f64>) -> Self {
        self.range = range;
        self
    }

    /// How fast a drag changes the number.
    pub fn speed(mut self, speed: f64) -> Self {
        self.speed = speed;
        self
    }

    /// Text before the number, in the box and in the list.
    pub fn prefix(mut self, prefix: &'a str) -> Self {
        self.prefix = prefix;
        self
    }

    /// Text after the number (a unit), in the box and in the list.
    pub fn suffix(mut self, suffix: &'a str) -> Self {
        self.suffix = suffix;
        self
    }

    /// Decimals to show; by default as many as the presets need ([`preset_decimals`]).
    pub fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = Some(decimals);
        self
    }

    /// The whole box's width, arrow included.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// The box's tooltip (already translated).
    pub fn hover(mut self, hover: &'a str) -> Self {
        self.hover = hover;
        self
    }

    /// Drawn as a flat button of a formatting bar: no frame until the pointer or the keyboard is on it.
    pub fn flat(mut self) -> Self {
        self.flat = true;
        self
    }

    /// A first entry, `label`, for no value of its own (the drawing's text height, say): picking it sets `taken` and
    /// leaves the value as it is. The response is marked changed, so ask `taken` first.
    pub fn own(mut self, label: &'a str, taken: &'a mut bool) -> Self {
        self.own = Some((label, taken));
        self
    }

    /// What the box says in place of a number while what it stands for has several (already translated). No preset is
    /// highlighted then, and a number typed or picked is one for all of them.
    pub fn mixed(mut self, label: Option<&'a str>) -> Self {
        self.mixed = label;
        self
    }

    /// Draw it. The response is the number's, marked changed when a preset was picked too.
    pub fn show(self, ui: &mut Ui, value: &mut f64) -> egui::Response {
        let t = Tokens::get();
        let decimals = self.decimals.unwrap_or_else(|| preset_decimals(self.presets));
        let (rect, _) = ui.allocate_exact_size(vec2(self.width, t.control_height), egui::Sense::hover());
        let radius = f32::from(t.control_radius);
        if !self.flat {
            ui.painter().rect_filled(rect, radius, t.input_fill());
        } else if ui.rect_contains_pointer(rect) {
            ui.painter().rect_filled(rect, radius, t.hover);
        }
        let number = egui::Rect::from_min_max(rect.min + vec2(2.0, 1.0), egui::pos2(rect.right() - ARROW_WIDTH, rect.bottom() - 1.0));
        let arrow_rect = egui::Rect::from_min_max(egui::pos2(rect.right() - ARROW_WIDTH, rect.top()), rect.max);
        let id = ui.make_persistent_id(egui::IdSalt::new(self.name));

        // The arrow first: while its list is open, the keys the list takes are taken before the
        // number could read them (an arrow key would otherwise also step the number).
        let enabled = ui.is_enabled();
        let named = if self.hover.is_empty() {
            solidcraft_ui_text::tr_by_id("ui.value_combo.presets_plain").to_owned()
        } else {
            solidcraft_ui_text::format("ui.value_combo.presets", &[("name", self.hover)])
        };
        let arrow = ui.interact(arrow_rect, id.with("arrow"), egui::Sense::click());
        arrow.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, enabled, &named));
        let arrow = arrow.backing_on_hover_text(named.as_str());
        let popup_id = egui::Popup::default_response_id(&arrow);
        let was_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
        let cursor_id = popup_id.with("cursor");
        let (presets, prefix, suffix, name) = (self.presets, self.prefix, self.suffix, self.name);
        let current = *value;
        let own = self.own.as_ref().map(|(label, _)| *label);
        // The list's rows: the entry of no value when there is one, then the presets.
        let first = usize::from(own.is_some());
        let rows = first + presets.len();
        let is_current = |preset: &f64| self.mixed.is_none() && (current - preset).abs() < 1e-9;
        // Up and Down move the list's highlight, from the current value; Enter picks it.
        let (mut cursor, mut moved, mut chosen) = (None, false, None);
        if was_open && let Some(last) = rows.checked_sub(1) {
            let (up, down, enter) = ui.input_mut(|input| {
                let mut take = |key| input.consume_key(egui::Modifiers::NONE, key);
                (take(egui::Key::ArrowUp), take(egui::Key::ArrowDown), take(egui::Key::Enter))
            });
            cursor = ui.data(|d| d.get_temp::<usize>(cursor_id)).or_else(|| presets.iter().position(is_current).map(|at| at + first));
            if down {
                cursor = Some(cursor.map_or(0, |at| (at + 1).min(last)));
            }
            if up {
                cursor = Some(cursor.map_or(last, |at| at.saturating_sub(1)));
            }
            moved = up || down;
            if enter {
                chosen = cursor;
            }
        }
        if chosen.is_some() {
            egui::Popup::close_id(ui.ctx(), popup_id);
        }

        // The number in a child of the box's own rect: a child leaves the row's cursor where the
        // whole box ends, so the next widget never covers the arrow.
        let mut inside =
            ui.new_child(egui::UiBuilder::new().id_salt(id.with("number")).max_rect(number).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let visuals = inside.visuals_mut();
        for w in [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered, &mut visuals.widgets.active, &mut visuals.widgets.open] {
            w.bg_fill = egui::Color32::TRANSPARENT;
            w.weak_bg_fill = egui::Color32::TRANSPARENT;
            w.bg_stroke = egui::Stroke::NONE;
        }
        // A value outside the range is shown as it is, and only an edit changes it; "2,5" is 2.5.
        let drag = egui::DragValue::new(value)
            .range(self.range)
            .clamp_existing_to_range(false)
            .speed(self.speed)
            .prefix(if self.mixed.is_some() { "" } else { self.prefix })
            .suffix(if self.mixed.is_some() { "" } else { self.suffix })
            .fixed_decimals(decimals);
        let typed = std::cell::Cell::new(false);
        let parse = |text: &str| {
            let number = crate::parse_number(text);
            typed.set(number.is_some());
            number
        };
        let mixed = self.mixed;
        let mut field = inside
            .allocate_ui_with_layout(number.size(), egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| match mixed {
                Some(mixed) => crate::value_focus::add_number(ui, drag, move |_, _| mixed.to_owned(), parse),
                None => crate::value_focus::add_plain_number(ui, drag, parse),
            })
            .inner;
        // The number held behind the word is one of the several: typed, it is set for all of them all the same.
        if mixed.is_some() && typed.get() {
            field.mark_changed();
        }
        if !self.hover.is_empty() {
            field = field.backing_on_hover_text(self.hover);
        }

        let frame = crate::Menu::frame();
        // As wide as the box, and as its entry of no value needs.
        let own_width = own.map_or(0.0, |label| {
            let font = egui::TextStyle::Button.resolve(ui.style());
            (ui.painter().layout_no_wrap(label.to_owned(), font, t.form_ink).size() + 2.0 * ui.spacing().button_padding).x.ceil()
        });
        let list_width = rect.width().max(own_width + frame.total_margin().sum().x);
        let inner_width = (list_width - frame.total_margin().sum().x).max(0.0);
        // egui keeps the popup open from frame to frame while it is shown this way, and drops it
        // otherwise: the open state is egui's, never a flag of ours that could go stale.
        let shown = crate::Container::new(ui.ctx(), crate::Surface::Popup)
            .menu(&arrow)
            .anchor(rect)
            .align(if self.flat { egui::RectAlign::BOTTOM_END } else { egui::RectAlign::BOTTOM_START })
            .gap(2.0)
            .width(list_width)
            .frame(frame)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
            .show(|ui| {
                ui.set_min_width(inner_width);
                ui.set_max_width(inner_width);
                // Tall enough for every preset, so no row shows half.
                let height = rows as f32 * (ROW_HEIGHT + ui.spacing().item_spacing.y);
                let mut picked = None;
                egui::ScrollArea::vertical().id_salt(id.with("presets")).max_height(height.min(MAX_LIST_HEIGHT)).show(ui, |ui| {
                    let numbers = presets
                        .iter()
                        .enumerate()
                        .map(|(at, preset)| (is_current(preset), format!("{prefix}{preset:.decimals$}{suffix}"), format!("{name}:preset:{at}")));
                    let entries = own.map(|label| (false, label.to_owned(), format!("{name}:own"))).into_iter().chain(numbers);
                    for (at, (on, label, handle)) in entries.enumerate() {
                        let mut row = ui.add(egui::Button::selectable(on, label).min_size(vec2(ui.available_width(), ROW_HEIGHT)));
                        registry::publish_target(&handle, row.rect);
                        if cursor == Some(at) {
                            registry::publish_target(&format!("{name}:highlight"), row.rect);
                            row = row.highlight();
                            if moved {
                                row.scroll_to_me(None);
                            }
                        }
                        if on && !was_open {
                            row.scroll_to_me(Some(egui::Align::Center));
                        }
                        if row.clicked() {
                            picked = Some(at);
                        }
                    }
                });
                picked
            });
        let open = shown.is_some();
        if let Some(shown) = &shown {
            registry::publish_target(&format!("{name}:list"), shown.response.rect);
            // The list owns Escape while it shows: egui closes it on the key, and taking the key
            // keeps it from also closing the window round the box.
            ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        }
        // The highlight lasts while the list is open; a list opened again starts from the value.
        if let Some(at) = cursor.filter(|_| open) {
            ui.data_mut(|d| d.insert_temp(cursor_id, at));
        } else {
            ui.data_mut(|d| d.remove::<usize>(cursor_id));
        }
        if let Some(row) = shown.and_then(|shown| shown.inner).or(chosen) {
            match row.checked_sub(first).and_then(|at| presets.get(at)) {
                Some(preset) => *value = *preset,
                None => {
                    if let Some((_, taken)) = self.own {
                        *taken = true;
                    }
                }
            }
            field.mark_changed();
        }

        let ring = if field.has_focus() || open || ui.rect_contains_pointer(rect) { t.accent } else { t.control_border };
        if !self.flat || field.has_focus() || open {
            ui.painter().rect_stroke(rect, radius, egui::Stroke::new(1.0, ring), egui::StrokeKind::Inside);
        }
        let ink = if arrow.hovered() || open { t.accent } else { t.text_dim };
        let chevron = egui::Rect::from_center_size(arrow_rect.center(), vec2(10.0, 10.0));
        crate::dropdown_indicator(ui.painter(), chevron, ink);
        registry::publish_target(name, rect);
        registry::publish_target(&format!("{name}:arrow"), arrow_rect);
        field
    }
}

/// The decimals a list of presets needs: the most any preset has, up to 6. Whole numbers need
/// none ("2", not "2.0").
pub fn preset_decimals(presets: &[f64]) -> usize {
    presets
        .iter()
        .map(|preset| {
            let mut scaled = preset.abs();
            let mut decimals = 0;
            while decimals < MAX_DECIMALS && (scaled - scaled.round()).abs() > 1e-9 * scaled.max(1.0) {
                scaled *= 10.0;
                decimals += 1;
            }
            decimals
        })
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "value_combo_tests.rs"]
mod tests;
