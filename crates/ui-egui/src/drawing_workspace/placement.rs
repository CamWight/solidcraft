use cad_values::Vec2;
use egui::{Stroke, vec2};
use serde_json::{Value, json};
use solidcraft_engine::doc::Document;
use solidcraft_engine::doc::NamedView as SavedView;
use solidcraft_engine::doc::drawing::{
    Drawing,
    fold::Axonometry,
    view::{Beside, kept_turn},
};
use solidcraft_engine::doc::drawing_view::{Looking, ViewDirection};
use solidcraft_engine::doc::ids::encode;
use solidcraft_engine::geom::Vec3Geom;
use solidcraft_engine::geom::drawing_view::{NamedView, ProjectedSide, Scale};
#[cfg(not(target_arch = "wasm32"))]
use solidcraft_engine::geom::paper::Scene;
use solidcraft_engine::render::VisualStyle;
use solidcraft_theme::Tokens;
use solidcraft_ui_text::tr_by_id;

use super::view_settings::Pictorial;
use crate::ui_kit::{self, BackingTooltipExt as _};
use crate::{SolveApp, drawing_sheet_page::Marks};

pub(super) const PRINCIPAL_ORIENTATIONS: [(NamedView, &str, &str); 6] = [
    (NamedView::Front, "front", "ui.front"),
    (NamedView::Top, "top", "ui.top"),
    (NamedView::Right, "right", "ui.right"),
    (NamedView::Left, "left", "ui.drawing_panel.left"),
    (NamedView::Bottom, "bottom", "ui.bottom"),
    (NamedView::Back, "back", "ui.back"),
];

pub(super) const ISOMETRIC_ORIENTATIONS: [(NamedView, &str, &str); 4] = [
    (NamedView::IsoFrontRight, "iso_front_right", "ui.drawing_panel.iso_front_right"),
    (NamedView::IsoFrontLeft, "iso_front_left", "ui.drawing_panel.iso_front_left"),
    (NamedView::IsoBackRight, "iso_back_right", "ui.drawing_panel.iso_back_right"),
    (NamedView::IsoBackLeft, "iso_back_left", "ui.drawing_panel.iso_back_left"),
];

const QUARTER_TURNS: [(f64, &str); 4] = [(0.0, "0°"), (90.0, "90°"), (180.0, "180°"), (270.0, "270°")];
/// The reductions and enlargements of ISO 5455, with 1:4 and 4:1 (#32932). After them the list
/// has one more entry, for a scale typed in.
const SCALES: [&str; 15] = ["1:200", "1:100", "1:50", "1:20", "1:10", "1:5", "1:4", "1:2", "1:1", "2:1", "4:1", "5:1", "10:1", "20:1", "50:1"];
/// Where the panel starts: 1:1.
const FULL_SIZE: usize = 8;
const STYLES: [VisualStyle; 2] = [VisualStyle::Visible, VisualStyle::VisibleHidden];

/// Parse an angle typed in degrees (with an optional `°` or `deg` suffix), normalized to
/// `0..360°` in steps of `0.01°` via [`kept_turn`].
pub(super) fn parse_angle_deg(typed: &str) -> Option<f64> {
    let stripped = typed.trim().trim_end_matches('°').trim().trim_end_matches("deg").trim();
    ui_kit::parse_number(stripped).map(kept_turn)
}

/// Format a normalized angle (`0..360°`, `0.01°` precision) without trailing decimal zeros.
pub(super) fn format_angle_deg(degrees: f64) -> String {
    let kept = kept_turn(degrees);
    let formatted = format!("{kept:.2}");
    formatted.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Result of [`orientation_picker`]: whether the angle can be used, and whether a chip, quarter-turn
/// or Enter in the angle field should apply the orientation now.
pub(super) struct OrientationPick {
    pub valid: bool,
    pub apply: bool,
}

/// Orientation chips (all six principal views and all four isometric corners) and in-plane
/// rotation controls (`0°`, `90°`, `180°`, `270°` quick buttons plus a custom angle in degrees),
/// shared between the Base View placement panel and the Edit View panel.
pub(super) fn orientation_picker(ui: &mut egui::Ui, prefix: &str, selected: &mut Option<NamedView>, angle: &mut String) -> OrientationPick {
    let mut apply = false;
    let mut chip_group = |ui: &mut egui::Ui, items: &[(NamedView, &str, &str)]| {
        ui.horizontal_wrapped(|ui| {
            for &(view, slug, label) in items {
                let style = if *selected == Some(view) { ui_kit::Button::SmallSelected } else { ui_kit::Button::Small };
                let response = ui_kit::button(ui, tr_by_id(label), style);
                crate::scenario::publish_target(&format!("{prefix}:orientation:{slug}"), response.rect);
                if response.clicked() {
                    *selected = Some(view);
                    apply = true;
                }
            }
        });
    };
    chip_group(ui, &PRINCIPAL_ORIENTATIONS);
    chip_group(ui, &ISOMETRIC_ORIENTATIONS);
    if selected.is_none() {
        ui_kit::text(ui, tr!("ui.drawing_panel.custom_orientation"), ui_kit::Text::Note("base_view_custom_orientation"));
        return OrientationPick { valid: true, apply: false };
    }
    let parsed = parse_angle_deg(angle);
    ui.horizontal_wrapped(|ui| {
        for &(deg, label) in &QUARTER_TURNS {
            let style = if parsed == Some(deg) { ui_kit::Button::SmallSelected } else { ui_kit::Button::Small };
            let response = ui_kit::button(ui, label, style);
            crate::scenario::publish_target(&format!("{prefix}:angle:{}", deg as i32), response.rect);
            if response.clicked() {
                *angle = format_angle_deg(deg);
                apply = true;
            }
        }
    });
    let angle_row = ui.scope(|ui| ui_kit::text_row(ui, tr!("ui.drawing_panel.angle"), angle, "0°"));
    crate::scenario::publish_handle(&format!("{prefix}:angle"), angle_row.response.rect.right_center() - vec2(12.0, 0.0));
    let (enter, _) = angle_row.inner;
    let valid = parse_angle_deg(angle).is_some();
    if !valid {
        ui_kit::text(ui, tr!("ui.drawing_panel.angle_invalid"), ui_kit::Text::Error("base_view_angle_invalid"));
    }
    if enter && valid {
        apply = true;
    }
    OrientationPick { valid, apply: apply && valid }
}

/// Writes a base view's direction through `drawing.view.edit`. One undo step.
pub(super) fn apply_orientation(app: &mut SolveApp, view: u64, named: NamedView, degrees: f64) -> bool {
    match app.run("drawing.view.edit", json!({"view": encode(view), "set": {"view": ViewDirection::rotated(named, degrees)}})) {
        Ok(_) => true,
        Err(error) => {
            super::say_refused(app, "drawing.view.edit", &error);
            false
        }
    }
}

/// The way a drawing view looks to show the design as its saved view does: a named view when it is one,
/// so views made from it line up as usual. None for a saved view with no direction.
pub(super) fn saved_direction(saved: &SavedView) -> Option<ViewDirection> {
    let (_, up, back) = solidcraft_engine::named_view_camera(saved).basis();
    let direction = ViewDirection::Looking(Looking { direction: [-back.x, -back.y, -back.z], up: [up.x, up.y, up.z], origin: [0.0; 3] });
    direction.basis().ok()?;
    Some(match direction.named_and_angle() {
        Some((named, 0.0)) => ViewDirection::Named(named),
        _ => direction,
    })
}

/// The Saved view row of the Base View and Edit View panels: the design's saved views by name, after
/// None when `none` offers it. What was picked, with the way it looks; Some(None) for None. The list
/// is made only while it is open.
pub(super) fn saved_view_row(
    ui: &mut egui::Ui,
    handle: &str,
    doc: &Document,
    current: Option<&str>,
    none: bool,
) -> Option<Option<(String, ViewDirection)>> {
    let first = usize::from(none);
    let label = tr!("ui.drawing_panel.saved_view");
    let shown = current.unwrap_or(tr!("ui.drawing_panel.none"));
    let selected = match current {
        Some(name) => doc.named_views.iter().position(|saved| saved.name == name).map(|at| at + first),
        None => none.then_some(0),
    };
    let options = || {
        let none = none.then(|| ("none".to_string(), tr!("ui.drawing_panel.none").to_string()));
        none.into_iter().chain(doc.named_views.iter().enumerate().map(|(at, saved)| (at.to_string(), saved.name.clone()))).collect()
    };
    let some = !doc.named_views.is_empty();
    let rows = |ui: &mut egui::Ui| {
        let row = ui.add_enabled_ui(some, |ui| super::drawing_settings::pick(ui, label, handle, shown, options, selected));
        crate::scenario::publish_handle(handle, row.response.rect.right_center() - vec2(12.0, 0.0));
        if !some {
            super::drawing_settings::help(ui, label, "ui.drawing_view_settings.no_saved_views");
        }
        row.inner
    };
    // A name too long for the column the panel's rows share (German's) gets a column of its own width.
    let (t, wide) = (Tokens::get(), ui_kit::ContentWidth::label(ui, label));
    let index = if wide > t.form_label_width + t.space_24 { ui_kit::settings_form(ui, wide, rows) } else { rows(ui) }?;
    match index.checked_sub(first) {
        None => Some(None),
        Some(at) => doc.named_views.get(at).and_then(|saved| Some(Some((saved.name.clone(), saved_direction(saved)?)))),
    }
}

/// What a base view can draw: the whole design, then every component occurrence nested ones
/// included, parents before their children, each with the occurrence path `drawing.view.base`
/// takes as `source.occurrences`.
pub(super) fn sources(doc: &Document) -> Vec<(String, Option<Vec<u64>>)> {
    let mut found: Vec<(Vec<u64>, String)> =
        doc.occurrences.iter().filter_map(|occurrence| Some((doc.occurrence_path(occurrence.id)?, occurrence.name.clone()))).collect();
    found.sort();
    let mut list = vec![(doc.name.clone(), None)];
    list.extend(found.into_iter().map(|(path, name)| (name, Some(path))));
    list
}

/// The most paper gap `drawing.view.standard` takes round its views, in millimetres.
const MAX_GAP_MM: f64 = 1000.0;

/// Whether a view that `reply` of `drawing.view.standard` names lies over one its sheet had before. The command
/// places them by the sheet's room alone, so a second set lands on the first and nothing seems to have happened.
fn lie_over_others(app: &mut SolveApp, reply: &Value) -> bool {
    let made: Vec<&str> = ["view", "top", "right", "iso"].iter().filter_map(|part| reply[part].as_str()).collect();
    let sheet = reply["sheet"].as_str().and_then(solidcraft_engine::doc::ids::decode);
    let Ok(drawing) = app.session.drawing("drawing.inspect") else { return false };
    let had: Vec<String> =
        drawing.views.iter().filter(|view| Some(view.sheet) == sheet).map(|view| encode(view.id)).filter(|id| !made.contains(&id.as_str())).collect();
    let mut boundary = |id: &str| {
        let read = app.session.execute("drawing.view.inspect", &json!({"view": id})).ok()?;
        let corner = |end: &str| Some([read["boundary_mm"][end][0].as_f64()?, read["boundary_mm"][end][1].as_f64()?]);
        corner("min").zip(corner("max"))
    };
    let made: Vec<_> = made.into_iter().filter_map(&mut boundary).collect();
    had.iter()
        .filter_map(|id| boundary(id))
        .any(|(low, high)| made.iter().any(|(from, to)| (0..2).all(|axis| from[axis] < high[axis] && low[axis] < to[axis])))
}

/// What Place standard views asks for besides the panel's own rows (#38701).
struct StandardViews {
    /// The largest scale at which they fit, rather than the panel's Scale.
    fit: bool,
    /// The least gap round each view, in millimetres on paper; empty: the command's own.
    gap: String,
    iso: bool,
    /// The button was clicked this frame.
    asked: bool,
}

impl Default for StandardViews {
    fn default() -> Self {
        Self { fit: true, gap: String::new(), iso: true, asked: false }
    }
}

/// The gap typed in `text`: none while it is empty, `Err` when it isn't one the command takes.
fn standard_gap(text: &str) -> Result<Option<f64>, ()> {
    let typed = text.trim().trim_end_matches("mm").trim();
    if typed.is_empty() {
        return if text.trim().is_empty() { Ok(None) } else { Err(()) };
    }
    ui_kit::parse_number(typed).filter(|gap| (0.0..=MAX_GAP_MM).contains(gap)).map(Some).ok_or(())
}

pub(super) struct Placement {
    owner: (u64, u64, u64),
    orientation: NamedView,
    angle: String,
    /// The design's named view a base view looks along, by name, in place of `orientation` and `angle`.
    saved: Option<String>,
    /// The kind of a pictorial view placed on a diagonal of its parent.
    pictorial: Pictorial,
    scale: usize,
    /// The scale typed in, used when `scale` is the entry after [`SCALES`].
    typed_scale: String,
    /// Whether a base view follows its sheet's scale, when the sheet has one; `scale` otherwise.
    as_sheet: bool,
    style: usize,
    parent: Option<u64>,
    /// Whether the Orientation buttons can act: on the base view being placed, or on a parent that
    /// is a base view. A projected parent looks from its side of its own parent, and the command
    /// refuses to turn it (#31852).
    orientable: bool,
    /// The occurrence path a base view draws (`None`: the whole design).
    source: Option<Vec<u64>>,
    standard: StandardViews,
    key: Option<(u64, Value)>,
    preview: Option<Marks>,
    #[cfg(not(target_arch = "wasm32"))]
    worker: Option<std::sync::mpsc::Receiver<Option<Marks>>>,
}

impl Placement {
    pub(super) fn new(app: &SolveApp) -> Option<Self> {
        Some(Self {
            owner: (app.session.uid, app.session.drawing("drawing.view.base").ok()?.id, super::active_sheet(app)?),
            orientation: NamedView::Front,
            angle: "0".into(),
            saved: None,
            pictorial: Pictorial::default(),
            scale: FULL_SIZE,
            typed_scale: String::new(),
            as_sheet: true,
            style: 0,
            parent: None,
            orientable: true,
            source: None,
            standard: StandardViews::default(),
            key: None,
            preview: None,
            #[cfg(not(target_arch = "wasm32"))]
            worker: None,
        })
    }

    pub(super) fn from_parent(app: &SolveApp, parent: u64) -> Option<Self> {
        let mut placement = Self::new(app)?;
        let drawing = app.session.drawing("drawing.view.projected").ok()?;
        if drawing.view(parent)?.sheet != placement.owner.2 {
            return None;
        }
        drawing.can_project_from(parent).ok()?;
        placement.parent = Some(parent);
        placement.orientable = matches!(drawing.view(parent)?.kind, solidcraft_engine::doc::drawing::view::ViewKind::Base { .. });
        Some(placement)
    }

    /// The named view the Orientation buttons show as chosen.
    #[cfg(test)]
    pub(super) fn orientation(&self) -> NamedView {
        self.orientation
    }

    /// Draw the whole design (`None`) or one occurrence path, as the model drop-down does.
    #[cfg(test)]
    pub(super) fn choose_source(&mut self, path: Option<Vec<u64>>) {
        self.source = path;
    }

    #[cfg(test)]
    pub(super) fn request(&self, drawing: &Drawing) -> Option<Value> {
        self.request_at(drawing, Vec2::new(0.0, 0.0))
    }

    /// The request the preview snapshots with the pointer at `cursor` on the sheet.
    #[cfg(test)]
    pub(super) fn request_at(&self, drawing: &Drawing, cursor: Vec2) -> Option<Value> {
        self.target(drawing, cursor).map(|(_, _, request)| request)
    }

    /// Base View's placement looking isometric from the front right: the ribbon's Pictorial View (#18995).
    pub(super) fn pictorial(app: &SolveApp) -> Option<Self> {
        let mut placement = Self::new(app)?;
        placement.orientation = NamedView::IsoFrontRight;
        Some(placement)
    }

    /// The `view` the commands take: the named view chosen, or the orientation at its angle.
    fn direction(&self) -> Option<Value> {
        if let Some(name) = &self.saved {
            return Some(json!({"saved": name}));
        }
        let degrees = parse_angle_deg(&self.angle)?;
        Some(json!(ViewDirection::rotated(self.orientation, degrees)))
    }

    /// The scale of the sheet it places on.
    pub(super) fn sheet_scale(&self, drawing: &Drawing) -> Option<Scale> {
        drawing.own_scale(self.owner.2)
    }

    /// The scale of its sheet that the view being placed follows.
    fn followed(&self, drawing: &Drawing) -> Option<Scale> {
        self.sheet_scale(drawing).filter(|_| self.as_sheet && self.parent.is_none())
    }

    /// The scale chosen in the list when the view does not follow its sheet's: the listed one, or
    /// the one typed in when it reads as a scale (`None` when it does not).
    fn own_scale(&self) -> Option<String> {
        match SCALES.get(self.scale) {
            Some(listed) => Some((*listed).to_owned()),
            None => super::panels::typed_scale(&self.typed_scale).map(|scale| scale.to_string()),
        }
    }

    /// The scale a base view is placed at: its sheet's when it follows that, else its own (`None`
    /// when a typed scale does not read as one: nothing is previewed or placed until it does).
    fn scale(&self, drawing: &Drawing) -> Option<String> {
        match self.followed(drawing) {
            Some(scale) => Some(scale.to_string()),
            None => self.own_scale(),
        }
    }

    /// Stop following the sheet's scale, choose the list's last entry and type `text` as the scale.
    #[cfg(test)]
    pub(super) fn type_scale(&mut self, text: &str) {
        self.as_sheet = false;
        self.scale = SCALES.len();
        self.typed_scale = text.to_owned();
    }

    /// Stop following the sheet's scale and choose a listed scale by its text.
    #[cfg(test)]
    pub(super) fn choose_scale(&mut self, listed: &str) -> bool {
        let found = SCALES.iter().position(|scale| *scale == listed);
        self.as_sheet = false;
        self.scale = found.unwrap_or(self.scale);
        found.is_some()
    }

    /// The Scale choice: on a sheet with a scale, following it comes first; after the listed
    /// scales comes one more entry, for a scale typed in (#32932).
    fn scale_field(&mut self, ui: &mut egui::Ui, sheet: Option<Scale>) {
        let as_sheet = sheet.map(|scale| tr!("ui.drawing_panel.scale_as_sheet", scale = &scale.to_string()));
        let first = usize::from(as_sheet.is_some());
        let other = tr!("ui.drawing_panel.scale_other");
        let labels: Vec<&str> = as_sheet.as_deref().into_iter().chain(SCALES).chain(std::iter::once(other)).collect();
        let mut chosen = if first == 1 && self.as_sheet { 0 } else { self.scale + first };
        let row = ui_kit::choice_row(ui, tr!("ui.scale"), "base_view_scale", &mut chosen, &labels);
        crate::scenario::publish_handle("drawing:placement:scale", row.rect.right_center() - vec2(12.0, 0.0));
        if first == 1 {
            self.as_sheet = chosen == 0;
        }
        if let Some(scale) = chosen.checked_sub(first) {
            self.scale = scale;
        }
        let follows = first == 1 && self.as_sheet;
        if !follows && self.scale >= SCALES.len() {
            ui_kit::text_row(ui, tr!("ui.drawing_panel.scale_typed"), &mut self.typed_scale, "1:50");
            if self.own_scale().is_none() && !self.typed_scale.trim().is_empty() {
                ui_kit::text(ui, tr!("ui.drawing_panel.scale_unread"), ui_kit::Text::Error("ui.drawing_panel.scale_unread"));
            }
        }
    }

    /// The Saved view choice: none, or one of the design's named views. With none saved there is
    /// nothing to choose. Until the view is placed, one deleted or renamed since it was chosen is no
    /// longer chosen.
    fn saved_field(&mut self, ui: &mut egui::Ui, doc: &Document) {
        // A placed view keeps the direction it copied, whatever becomes of the named view.
        let free = self.parent.is_none();
        self.saved.take_if(|name| free && !doc.named_views.iter().any(|view| view.name == *name));
        if let Some(chosen) = saved_view_row(ui, "drawing:placement:saved_view", doc, self.saved.as_deref(), true)
            && free
        {
            self.saved = chosen.map(|(name, _)| name);
        }
    }

    fn style(&self) -> VisualStyle {
        STYLES.get(self.style).copied().unwrap_or_default()
    }

    fn target(&self, drawing: &Drawing, cursor: Vec2) -> Option<(Vec2, Option<Beside>, Value)> {
        let Some(parent) = self.parent else {
            let direction = self.direction()?;
            let mut request = json!({"view":direction,"scale":self.scale(drawing)?,"visual_style":self.style()});
            if let Some(path) = &self.source {
                request["source"] = json!({"occurrences":[path]});
            }
            return Some((cursor, None, request));
        };
        let centre = drawing.view_centre(parent).ok()?;
        let beside = Beside::of_offset(cursor - centre)?;
        drawing.can_project_from(parent).ok()?;
        let resolved = drawing.resolve_view(parent).ok()?;
        // A side's view has no kind. Nothing is previewed or placed on a diagonal while the kind's scales don't read.
        let axonometry = match beside {
            Beside::Side(_) => Axonometry::Isometric,
            Beside::Diagonal(_) => self.pictorial.value()?,
        };
        let basis = beside.basis(&resolved.basis, drawing.projection, axonometry).ok()?;
        let at = match beside {
            Beside::Side(ProjectedSide::Left | ProjectedSide::Right) => Vec2::new(cursor.x, centre.y),
            Beside::Side(ProjectedSide::Above | ProjectedSide::Below) => Vec2::new(centre.x, cursor.y),
            Beside::Diagonal(_) => cursor,
        };
        let direction = basis.y.cross(basis.x);
        let request = json!({
            "view":{"direction":[direction.x,direction.y,direction.z],"up":[basis.y.x,basis.y.y,basis.y.z]},
            "scale":resolved.scale.value.to_string(),
            "visual_style":resolved.visual_style.value
        });
        Some((at, Some(beside), request))
    }

    /// Draws the Base View fields. When a chip, quarter-turn or committed angle should take effect
    /// now, returns the placed base view (if any) with that named view and in-plane turn.
    pub(super) fn fields(&mut self, ui: &mut egui::Ui, doc: &Document, sheet_scale: Option<Scale>) -> Option<(Option<u64>, NamedView, f64)> {
        ui_kit::section_heading(ui, tr!("ui.drawing_panel.orientation"));
        ui_kit::text(
            ui,
            tr_by_id(if self.parent.is_some() { "ui.drawing_placement.projected" } else { "ui.drawing_placement.base" }),
            ui_kit::Text::Note("drawing_placement"),
        );
        if self.parent.is_none() {
            ui_kit::text(ui, tr!("ui.drawing_panel.face_pick"), ui_kit::Text::Note("base_view_face_pick"));
        }
        // A named view looks its own way: no button shows as chosen, and there is no angle to give.
        let mut selected = self.saved.is_none().then_some(self.orientation);
        let pick = ui.add_enabled_ui(self.orientable, |ui| orientation_picker(ui, "drawing:placement", &mut selected, &mut self.angle)).inner;
        if let Some(chosen) = selected {
            self.orientation = chosen;
            self.saved = None;
        }
        if self.parent.is_some() {
            self.pictorial.rows(ui, "drawing:placement:pictorial");
            super::drawing_settings::help(ui, tr!("ui.drawing_view_settings.pictorial_kind"), "ui.drawing_view_settings.pictorial_help");
        }
        ui.add_enabled_ui(self.parent.is_none(), |ui| {
            self.saved_field(ui, doc);
            ui_kit::section_heading(ui, tr!("ui.drawing_panel.view"));
            let choices = sources(doc);
            let mut chosen = choices.iter().position(|(_, path)| *path == self.source).unwrap_or(0);
            let labels: Vec<String> = choices
                .iter()
                .enumerate()
                .map(|(index, (name, path))| {
                    let depth = path.as_ref().map_or(0, Vec::len);
                    let name = if index == 0 { doc.name.as_str() } else { name.as_str() };
                    format!("{}{name}", "    ".repeat(depth))
                })
                .collect();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            ui_kit::choice_row(ui, tr!("ui.drawing_panel.model"), "base_view_model", &mut chosen, &labels);
            self.source = choices.get(chosen).and_then(|(_, path)| path.clone());
            self.scale_field(ui, sheet_scale);
            let styles = ["ui.drawing_panel.visible", "ui.drawing_panel.hidden"].map(tr_by_id);
            ui_kit::choice_row(ui, tr!("ui.drawing_panel.visual_style"), "base_view_style", &mut self.style, &styles);
        });
        if self.parent.is_none() {
            self.standard_fields(ui, sheet_scale);
        }
        if pick.apply { parse_angle_deg(&self.angle).map(|degrees| (self.parent, self.orientation, degrees)) } else { None }
    }

    /// The Standard Views rows and their button: the scale that fits or the one above, the gap round
    /// the views and the isometric view. The main view looks as Orientation says, and all draw the
    /// Model and Visual style above.
    fn standard_fields(&mut self, ui: &mut egui::Ui, sheet_scale: Option<Scale>) {
        ui_kit::section_heading(ui, tr!("cmd.drawing_view_standard"));
        let fit = ui_kit::checkbox(ui, tr!("ui.drawing_standard.fit"), &mut self.standard.fit);
        crate::scenario::publish_target("drawing:placement:standard:fit", fit.rect);
        let iso = ui_kit::checkbox(ui, tr!("ui.drawing_standard.iso"), &mut self.standard.iso);
        crate::scenario::publish_target("drawing:placement:standard:iso", iso.rect);
        let gap = tr!("ui.drawing_standard.gap");
        let (_, field) = ui_kit::row(ui, gap, |ui| ui_kit::text_field_reserving(ui, &mut self.standard.gap, tr!("ui.drawing_panel.auto"), 0.0));
        crate::scenario::publish_target("drawing:placement:standard:gap", field.rect);
        if standard_gap(&self.standard.gap).is_err() {
            ui_kit::text(ui, tr!("ui.drawing_standard.gap_unread"), ui_kit::Text::Error("ui.drawing_standard.gap_unread"));
        }
        let ready = self.standard_params(sheet_scale).is_some();
        let place = ui_kit::button(ui, tr!("ui.drawing_panel.standard_views"), ui_kit::Button::Enabled(ready))
            .backing_on_disabled_hover_text(tr!("ui.drawing_standard.fix_first"));
        crate::scenario::publish_target("drawing:placement:standard", place.rect);
        self.standard.asked = place.clicked();
    }

    /// The `drawing.view.standard` parameters the panel's rows give; none while one of them can't be read.
    fn standard_params(&self, sheet_scale: Option<Scale>) -> Option<Value> {
        let mut params = json!({"sheet": encode(self.owner.2), "view": self.direction()?, "iso": self.standard.iso, "visual_style": self.style()});
        if !self.standard.fit {
            params["scale"] = match sheet_scale.filter(|_| self.as_sheet) {
                Some(scale) => json!(scale.to_string()),
                None => json!(self.own_scale()?),
            };
        }
        if let Some(gap) = standard_gap(&self.standard.gap).ok()? {
            params["gap_mm"] = json!(gap);
        }
        if let Some(path) = &self.source {
            params["source"] = json!({"occurrences": [path]});
        }
        Some(params)
    }

    /// Places the standard views when their button was clicked, in one undo step: whether it did, so
    /// the tool is done. The status line says how many lie outside the drawing area at a scale that
    /// doesn't fit, or that they lie over views the sheet had, or why they were refused, which keeps the panel.
    pub(super) fn place_standard(&mut self, app: &mut SolveApp, sheet_scale: Option<Scale>) -> bool {
        if !std::mem::take(&mut self.standard.asked) {
            return false;
        }
        let Some(params) = self.standard_params(sheet_scale) else { return false };
        match app.run("drawing.view.standard", params) {
            Ok(reply) => {
                let outside = reply["outside"].as_array().map_or(0, Vec::len);
                if outside > 0 {
                    app.set_status(tr!("ui.drawing_settings.outside", count = &outside.to_string()), false);
                } else if lie_over_others(app, &reply) {
                    app.set_status(tr!("ui.drawing_standard.over_others"), false);
                }
                true
            }
            Err(error) => {
                super::say_refused(app, "drawing.view.standard", &error);
                false
            }
        }
    }

    fn update_preview(&mut self, app: &SolveApp, ctx: &egui::Context, mut params: Value) {
        params["position_mm"] = json!([0.0, 0.0]);
        params["scene"] = json!(true);
        params["chord_mm"] = json!(0.1);
        let key = (app.session.revision, params);
        let changed = self.key.as_ref() != Some(&key);
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(receiver) = &self.worker {
                match receiver.try_recv() {
                    Ok(preview) if !changed => self.preview = preview,
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(std::time::Duration::from_millis(16));
                        if changed {
                            self.preview = None;
                        }
                        return;
                    }
                    _ => {}
                }
                self.worker = None;
            }
            if changed {
                let session = app.session.scratch();
                let request = key.1.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                let repaint = ctx.clone();
                if std::thread::Builder::new()
                    .name("drawing placement preview".into())
                    .spawn(move || {
                        let preview = snapshot_marks(session, &request);
                        let _ = tx.send(preview);
                        repaint.request_repaint();
                    })
                    .is_ok()
                {
                    self.worker = Some(rx);
                }
                self.preview = None;
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (ctx, changed);
        self.key = Some(key);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn snapshot_marks(mut session: solidcraft_engine::Session, request: &Value) -> Option<Marks> {
    // The transient snapshot reads the model. Only the scratch session leaves the drawing.
    session.open_drawing = None;
    let mut reply = session.execute("drawing.view.snapshot", request).ok()?;
    let scene = serde_json::from_value::<Scene>(reply["scene"].take()).ok()?;
    Some(Marks::of(&scene, 0, 0.1))
}

pub(crate) fn on_sheet(
    app: &mut SolveApp,
    painter: &egui::Painter,
    screen: crate::drawing_sheet_page::OnScreen,
    drawing: &Drawing,
    sheet: u64,
    cursor: Option<Vec2>,
    clicked: bool,
) -> bool {
    let Some(mut placement) = app.drawing_workspace.placement.take() else { return false };
    if placement.owner != (app.session.uid, drawing.id, sheet) || placement.parent.is_some_and(|id| drawing.view(id).is_none()) {
        super::close_panel(app);
        return false;
    }
    if let Some((at, beside, request)) = cursor.and_then(|cursor| placement.target(drawing, cursor)) {
        placement.update_preview(app, painter.ctx(), request.clone());
        let t = Tokens::get();
        let point = screen.screen(at);
        if let Some(parent) = placement.parent.and_then(|id| drawing.view_centre(id).ok()) {
            painter.line_segment([screen.screen(parent), point], Stroke::new(1.0, t.accent.gamma_multiply(0.45)));
        }
        if let Some(preview) = &placement.preview {
            screen.paint_preview(painter, preview, at, t.accent);
        }
        let radius = t.space_6;
        for axis in [vec2(radius, 0.0), vec2(0.0, radius)] {
            painter.line_segment([point - axis, point + axis], Stroke::new(1.0, t.accent));
        }
        if clicked {
            let (command, params) = if let (Some(parent), Some(beside)) = (placement.parent, beside) {
                let place = match beside {
                    Beside::Side(side) => json!({"aligned":side.along(at)}),
                    Beside::Diagonal(_) => json!({"at":[at.x,at.y]}),
                };
                let mut params = json!({"parent":encode(parent),"side":beside,"place":place});
                if matches!(beside, Beside::Diagonal(_))
                    && let Some(axonometry) = placement.pictorial.value().filter(|kind| !kind.is_isometric())
                {
                    params["axonometry"] = json!(axonometry);
                }
                ("drawing.view.projected", params)
            } else {
                let mut request = request;
                // Given no scale, the view follows its sheet's.
                if placement.followed(drawing).is_some()
                    && let Some(request) = request.as_object_mut()
                {
                    request.remove("scale");
                }
                request["sheet"] = json!(encode(sheet));
                request["position_mm"] = json!([at.x, at.y]);
                ("drawing.view.base", request)
            };
            match app.run(command, params) {
                Ok(reply) if placement.parent.is_none() => {
                    placement.parent = reply["view"].as_str().and_then(solidcraft_engine::doc::ids::decode);
                    if placement.parent.is_none() {
                        super::close_panel(app);
                        return true;
                    }
                }
                Ok(_) => {}
                Err(error) => super::say_refused(app, command, &error),
            }
            painter.ctx().request_repaint();
        }
    }
    app.drawing_workspace.placement = Some(placement);
    true
}

/// What each number field here reads `typed` as, for `typed_number_tests`.
#[cfg(test)]
pub(super) fn typed_numbers(typed: &str) -> Vec<(&'static str, Option<f64>)> {
    vec![("angle", parse_angle_deg(typed)), ("gap", standard_gap(typed).ok().flatten())]
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    /// Any text in the gap field reads as nothing, a gap the command takes, or an error: never a
    /// panic, and never a number the command refuses.
    #[test]
    fn any_gap_typed_is_one_the_command_takes_or_an_error() {
        assert_eq!(standard_gap(""), Ok(None));
        assert_eq!(standard_gap("  "), Ok(None));
        assert_eq!((standard_gap("12.5"), standard_gap(" 0 mm "), standard_gap("1000")), (Ok(Some(12.5)), Ok(Some(0.0)), Ok(Some(1000.0))));
        assert_eq!(standard_gap("1,5"), Ok(Some(1.5)), "a decimal comma");
        for bad in ["-1", "1000.1", "NaN", "inf", "mm", "ten", "1e400", "1,5,5"] {
            assert_eq!(standard_gap(bad), Err(()), "{bad}");
        }
        let letters: Vec<char> = "0123456789.-+eE mM∞N".chars().collect();
        let mut state = 38701u64;
        for _ in 0..20_000 {
            let mut text = String::new();
            for _ in 0..8 {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text.push(letters[(state >> 33) as usize % letters.len()]);
            }
            if let Ok(Some(gap)) = standard_gap(&text) {
                assert!((0.0..=MAX_GAP_MM).contains(&gap), "{text}: {gap}");
            }
        }
    }

    #[test]
    fn the_scale_list_starts_at_full_size_and_the_command_takes_every_entry() {
        assert_eq!(SCALES.get(FULL_SIZE), Some(&"1:1"));
        let mut h = crate::scenario::Harness::new();
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        h.app.run("drawing.create", json!({})).unwrap();
        for scale in SCALES {
            h.app.run("drawing.view.base", json!({"sheet": "Sheet 1", "view": "front", "scale": scale, "position_mm": [200, 150]})).unwrap();
        }
    }
}
