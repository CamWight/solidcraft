//! Edit View's settings beside a view's style, scale and bodies (#38701): how its reference parts
//! look, its line group, whether it follows its parent, its turn on the sheet, its label, a pictorial
//! view's kind, and the configuration and position of the design it draws.
//!
//! The rows edit a copy ([`Fields`]) of what the view had, and Apply sends only what differs, in the
//! panel's one `drawing.view.edit`. So typing never draws a view again. What grows with the design (its
//! joints, its bends, whether it has reference parts) is read when the panel opens and when the design
//! changes ([`Facts`]), not in every frame.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use solidcraft_engine::doc::Document;
use solidcraft_engine::doc::display_units::unit_scale;
use solidcraft_engine::doc::drawing::Drawing;
use solidcraft_engine::doc::drawing::fold::{Axonometry, pictorial_basis};
use solidcraft_engine::doc::drawing::view::{MAX_LETTERS, ResolvedView, VIEW_WORDS, View, ViewKind, ViewLabel};
use solidcraft_engine::doc::drawing_view::{
    Exploded, MAX_OVERLAYS, MAX_POSE_JOINTS, MAX_REFERENCE_MARGIN_MM, Pose, ReferenceLook, ReferenceMargin, ReferenceRoom, ReferenceStyle,
    TangentEdges, ViewConfiguration, ViewDirection, ViewOverrides,
};
use solidcraft_engine::doc::expr::{Kind, round_reported};
use solidcraft_engine::drawing_view::not_drawable_apart;
use solidcraft_engine::geom::cell::{Projection, check_label};
use solidcraft_engine::geom::drawing_view::NamedView;
use solidcraft_engine::geom::paper::line::LineGroup;
use solidcraft_engine::render::VisualStyle;
use solidcraft_theme::Tokens;
use solidcraft_ui_text::tr_by_id;

use super::drawing_settings::{help, pick};
use super::placement::{format_angle_deg, parse_angle_deg};
use crate::ui_kit::{self, BackingTooltipExt as _, Button};
use crate::{SolveApp, length_input};

/// How many settings the link to the parent stands for: the fields of [`Looks`].
const LOOKS: usize = 7;

/// The display settings a view takes from its parent while it is linked to it, as `linked` of
/// `drawing.view.edit` counts them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Looks {
    pub style: VisualStyle,
    pub tangent: TangentEdges,
    reference_look: ReferenceLook,
    reference_style: ReferenceStyle,
    reference_hides: bool,
    reference_room: ReferenceRoom,
    /// None: its parent's, or its sheet's.
    line_group: Option<LineGroup>,
}

impl Looks {
    fn of(view: &ResolvedView, line_group: Option<LineGroup>) -> Self {
        Self {
            style: view.visual_style.value,
            tangent: view.tangent_edges.value,
            reference_look: view.reference_look.value,
            reference_style: view.reference_choice,
            reference_hides: view.reference_hides_model.value,
            reference_room: view.reference_room.value,
            line_group,
        }
    }
}

/// What the drawing saves for the view, read in every frame.
#[derive(Clone)]
pub(super) struct Saved {
    resolved: ResolvedView,
    /// Its parent as it draws; none for a view that has no parent.
    parent: Option<ResolvedView>,
    /// That parent is a base view.
    of_base: bool,
    own: ViewOverrides,
    /// Its label, when the sheet shows one for a view placed as it is. Whether it shows the cutting line
    /// is left out: that tick runs at once, and must not read the other rows again.
    label: Option<ViewLabel>,
    axonometry: Option<Axonometry>,
    section: bool,
    detail: bool,
}

impl Saved {
    pub(super) fn of(drawing: &Drawing, view: &View, resolved: &ResolvedView) -> Self {
        Self {
            resolved: resolved.clone(),
            parent: view.kind.parent().and_then(|parent| drawing.resolve_view(parent).ok()),
            of_base: view.kind.parent().and_then(|parent| drawing.view(parent)).is_some_and(|parent| matches!(parent.kind, ViewKind::Base { .. })),
            own: view.settings.clone(),
            label: view.label.clone().filter(|_| view.needs_letter()).map(|label| ViewLabel { show_cutting_line: true, ..label }),
            axonometry: match view.kind {
                ViewKind::Pictorial { axonometry, .. } => Some(axonometry),
                _ => None,
            },
            section: matches!(view.kind, ViewKind::Section { .. }),
            detail: matches!(view.kind, ViewKind::Detail { .. }),
        }
    }

    /// How many of [`Looks`] the view sets itself: all of them for a view unlinked before the look and the
    /// margin of its reference parts were among them.
    fn own_looks(&self) -> usize {
        let own = &self.own;
        let set = [
            own.visual_style.is_some(),
            own.reference_style.is_some(),
            own.reference_hides_model.is_some(),
            own.tangent_edges.is_some(),
            own.line_group.is_some(),
        ];
        if set == [true; LOOKS - 2] {
            return LOOKS;
        }
        set.into_iter().chain([own.reference_look.is_some(), own.reference_margin_mm.is_some()]).filter(|set| *set).count()
    }

    /// Whether the rows would read the same from `other`.
    fn reads_as(&self, other: &Saved) -> bool {
        let read = |saved: &Saved| {
            let view = &saved.resolved;
            let looks =
                (view.reference_look.value, view.reference_choice, view.reference_hides_model.value, view.reference_room.value, saved.own.line_group);
            (looks, view.rotation, saved.own.configuration, saved.axonometry)
        };
        read(self) == read(other) && self.label == other.label && self.own.pose == other.own.pose && self.own.overlays == other.own.overlays
    }
}

/// How a flat pattern is lined up on its sheet, instead of by an angle.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Align {
    LongestEdge,
    Bend { bend: usize, vertical: bool },
}

impl Align {
    fn given(self) -> Value {
        match self {
            Align::LongestEdge => json!("longest_edge"),
            Align::Bend { bend, vertical } => json!({"bend": bend, "to": if vertical { "vertical" } else { "horizontal" }}),
        }
    }

    fn label(self) -> String {
        match self {
            Align::LongestEdge => tr!("ui.drawing_view_settings.align_longest").to_string(),
            Align::Bend { bend, vertical: false } => tr!("ui.drawing_view_settings.align_bend_horizontal", bend = &bend.to_string()),
            Align::Bend { bend, vertical: true } => tr!("ui.drawing_view_settings.align_bend_vertical", bend = &bend.to_string()),
        }
    }
}

/// The parts of a view's label.
#[derive(Clone, Debug, PartialEq)]
struct LabelFields {
    shown: bool,
    letter: String,
    words: String,
    name: String,
    scale_words: String,
    show_letter: bool,
    show_scale: bool,
    /// It stands above its view, not where someone moved it.
    above: bool,
}

impl LabelFields {
    /// A section's made label prints no words before its letters (`B-B`), so its field is empty.
    fn of(label: &ViewLabel, section: bool) -> Self {
        Self {
            shown: label.shown,
            letter: label.letter.clone(),
            words: if section && label.words == VIEW_WORDS { String::new() } else { label.words.clone() },
            name: label.name.clone(),
            scale_words: label.scale_words.clone(),
            show_letter: label.show_letter,
            show_scale: label.show_scale,
            above: label.offset.is_none(),
        }
    }

    /// The parts that differ from `was`, as `drawing.view.edit` takes its `label`.
    fn change(&self, was: &Self) -> Option<Value> {
        let mut set = Map::new();
        if self.letter != was.letter
            && let Some(letter) = letter_of(&self.letter)
        {
            set.insert("letter".into(), json!(letter));
        }
        for (key, now, was) in
            [("words", &self.words, &was.words), ("name", &self.name, &was.name), ("scale_words", &self.scale_words, &was.scale_words)]
        {
            if now != was {
                set.insert(key.into(), json!(now.trim()));
            }
        }
        for (key, now, was) in
            [("shown", self.shown, was.shown), ("show_letter", self.show_letter, was.show_letter), ("show_scale", self.show_scale, was.show_scale)]
        {
            if now != was {
                set.insert(key.into(), json!(now));
            }
        }
        if self.above && !was.above {
            set.insert("offset".into(), Value::Null);
        }
        (!set.is_empty()).then_some(Value::Object(set))
    }
}

/// A label's letter as typed, in capitals: one to [`MAX_LETTERS`] letters A to Z, or none.
fn letter_of(typed: &str) -> Option<String> {
    let letter = typed.trim().to_ascii_uppercase();
    ((1..=MAX_LETTERS).contains(&letter.len()) && letter.bytes().all(|b| b.is_ascii_uppercase())).then_some(letter)
}

/// A pictorial view's kind as its rows show it, in Edit View and in the Projected View card.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Pictorial {
    kind: PictorialKind,
    /// The scales of its parent's width and height and of its depth, as typed.
    scales: [String; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PictorialKind {
    Isometric,
    Dimetric,
    Scales,
}

impl PictorialKind {
    const ALL: [Self; 3] = [Self::Isometric, Self::Dimetric, Self::Scales];
}

impl Default for Pictorial {
    fn default() -> Self {
        Self::of(Axonometry::Isometric)
    }
}

impl Pictorial {
    fn of(axonometry: Axonometry) -> Self {
        let (kind, scales) = match axonometry {
            Axonometry::Isometric => (PictorialKind::Isometric, [1.0; 3]),
            Axonometry::Dimetric => (PictorialKind::Dimetric, [1.0, 1.0, 0.5]),
            Axonometry::Scales(scales) => (PictorialKind::Scales, scales),
        };
        Self { kind, scales: scales.map(|scale| scale.to_string()) }
    }

    /// The axonometry the rows give; none while a scale doesn't read or no view shows the three.
    pub(super) fn value(&self) -> Option<Axonometry> {
        let axonometry = match self.kind {
            PictorialKind::Isometric => Axonometry::Isometric,
            PictorialKind::Dimetric => Axonometry::Dimetric,
            PictorialKind::Scales => {
                let mut scales = [0.0; 3];
                for (scale, typed) in scales.iter_mut().zip(&self.scales) {
                    *scale = ui_kit::parse_number(typed)?;
                }
                Axonometry::Scales(scales)
            }
        };
        // The rule a saved pictorial view is held to: neither the parent nor the diagonal decides it.
        pictorial_basis(&NamedView::Front.basis(), (1.0, 1.0), Projection::Third, axonometry).ok().map(|_| axonometry)
    }

    pub(super) fn rows(&mut self, ui: &mut egui::Ui, handle: &str) {
        let labels = PictorialKind::ALL.map(|kind| match kind {
            PictorialKind::Isometric => tr!("ui.drawing_view_settings.pictorial_isometric"),
            PictorialKind::Dimetric => tr!("ui.drawing_view_settings.pictorial_dimetric"),
            PictorialKind::Scales => tr!("ui.drawing_view_settings.pictorial_scales"),
        });
        let mut chosen = PictorialKind::ALL.iter().position(|kind| *kind == self.kind).unwrap_or_default();
        let row = ui_kit::choice_row(ui, tr!("ui.drawing_view_settings.pictorial_kind"), handle, &mut chosen, &labels);
        crate::scenario::publish_handle(handle, row.rect.right_center() - egui::vec2(12.0, 0.0));
        if let Some(kind) = PictorialKind::ALL.get(chosen) {
            self.kind = *kind;
        }
        if self.kind == PictorialKind::Scales {
            let labels =
                ["ui.drawing_view_settings.pictorial_width", "ui.drawing_view_settings.pictorial_height", "ui.drawing_view_settings.pictorial_depth"];
            for (label, scale) in labels.map(tr_by_id).into_iter().zip(&mut self.scales) {
                ui_kit::text_row(ui, label, scale, "1");
            }
        }
        if self.value().is_none() {
            ui_kit::text(ui, tr!("ui.drawing_view_settings.pictorial_unread"), ui_kit::Text::Error("ui.drawing_view_settings.pictorial_unread"));
        }
    }
}

/// A position of the design, as its rows show it.
#[derive(Clone, Debug, PartialEq)]
enum Position {
    Designed,
    /// What is typed for a joint's value, by the joint and the value's place in it. A value left empty is
    /// the design's.
    Joints(BTreeMap<(u64, usize), String>),
    Study {
        id: u64,
        step: String,
    },
}

impl Position {
    fn of(pose: &Pose, doc: &Document) -> Self {
        match pose {
            Pose::Designed => Self::Designed,
            Pose::Study(at) => Self::Study { id: at.id, step: at.step.to_string() },
            Pose::Joints(joints) => {
                let mut typed = BTreeMap::new();
                for one in joints.iter() {
                    let joint = doc.assembly.joints.iter().find(|joint| joint.id == one.joint);
                    for (place, value) in one.values.iter().enumerate() {
                        let angle = joint.is_some_and(|joint| joint.kind.is_angle(place));
                        typed.insert((one.joint, place), value_text(doc, angle, *value));
                    }
                }
                Self::Joints(typed)
            }
        }
    }

    /// Whether it is where the design places its parts.
    fn is_designed(&self) -> bool {
        match self {
            Self::Designed => true,
            Self::Joints(typed) => typed.values().all(|text| text.trim().is_empty()),
            Self::Study { .. } => false,
        }
    }

    /// The position as `drawing.view.edit` takes it, or why it can't be read. A joint with a value typed
    /// takes the design's for its others, as the command wants every value of a joint it is given.
    fn given(&self, facts: &Facts, doc: &Document) -> Result<Value, &'static str> {
        match self {
            Self::Designed => Ok(json!("designed")),
            Self::Study { id, step } => {
                let study = doc.assembly.studies.iter().find(|study| study.id == *id).ok_or("ui.drawing_view_settings.study_gone")?;
                let step = step.trim().parse::<u32>().ok().filter(|step| *step <= study.steps).ok_or("ui.drawing_view_settings.step_unread")?;
                Ok(json!({"study": id, "step": step}))
            }
            Self::Joints(typed) => {
                let mut joints = Vec::new();
                for joint in &facts.joints {
                    let typed_at = |place| typed.get(&(joint.id, place)).map(|text| text.trim()).filter(|text| !text.is_empty());
                    if (0..joint.values.len()).all(|place| typed_at(place).is_none()) {
                        continue;
                    }
                    let mut values = Vec::with_capacity(joint.values.len());
                    for (place, value) in joint.values.iter().enumerate() {
                        let text = typed_at(place).unwrap_or(&value.current);
                        let kind = if value.angle { Kind::Angle } else { Kind::Length };
                        let read = length_input::eval(doc, text, kind).is_ok_and(f64::is_finite);
                        if !read {
                            return Err("ui.drawing_view_settings.joint_value_unread");
                        }
                        values.push(length_input::expression(doc, text, kind));
                    }
                    joints.push(json!({"joint": joint.id, "values": values}));
                }
                if joints.len() > MAX_POSE_JOINTS {
                    return Err("ui.drawing_view_settings.too_many_joints");
                }
                Ok(if joints.is_empty() { json!("designed") } else { json!(joints) })
            }
        }
    }
}

/// A joint's saved value (radians or millimetres) as its field shows it.
fn value_text(doc: &Document, angle: bool, value: f64) -> String {
    if angle { format!("{} deg", round_reported(value.to_degrees())) } else { length_input::model(doc, value) }
}

/// Every row's value.
#[derive(Clone, Debug, PartialEq)]
struct Fields {
    /// What a click on the link's tick chose: follow the parent, or values of its own.
    link: Option<bool>,
    reference_look: ReferenceLook,
    reference_style: ReferenceStyle,
    reference_hides: bool,
    reference_room: ReferenceRoom,
    line_group: Option<LineGroup>,
    turn: String,
    align: Option<Align>,
    label: Option<LabelFields>,
    pictorial: Option<Pictorial>,
    /// None in these three: its parent's.
    configuration: Option<ViewConfiguration>,
    position: Option<Position>,
    overlays: Option<Vec<Position>>,
}

impl Fields {
    fn of(saved: &Saved, doc: &Document) -> Self {
        // A view with no parent follows nothing: it draws the design as it is.
        let follows = saved.parent.is_some();
        let positions = |poses: &[Pose]| poses.iter().map(|pose| Position::of(pose, doc)).collect::<Vec<_>>();
        Self {
            link: None,
            reference_look: saved.resolved.reference_look.value,
            reference_style: saved.resolved.reference_choice,
            reference_hides: saved.resolved.reference_hides_model.value,
            reference_room: saved.resolved.reference_room.value,
            line_group: saved.own.line_group,
            turn: format_angle_deg(saved.resolved.rotation),
            align: None,
            label: saved.label.as_ref().map(|label| LabelFields::of(label, saved.section)),
            pictorial: saved.axonometry.map(Pictorial::of),
            configuration: saved.own.configuration.or((!follows).then_some(ViewConfiguration::Active)),
            position: saved.own.pose.as_ref().map(|pose| Position::of(pose, doc)).or((!follows).then_some(Position::Designed)),
            overlays: saved.own.overlays.as_deref().map(positions).or((!follows).then(Vec::new)),
        }
    }
}

/// The choices of the Reference parts row, in its order.
const REFERENCE_LOOKS: [ReferenceLook; 4] = [ReferenceLook::Dashed, ReferenceLook::Thin, ReferenceLook::LikeOtherParts, ReferenceLook::Hidden];

fn reference_look_label(look: ReferenceLook) -> &'static str {
    match look {
        ReferenceLook::Dashed => tr!("ui.drawing_view_settings.reference_look_dashed"),
        ReferenceLook::Thin => tr!("ui.drawing_view_settings.reference_look_thin"),
        ReferenceLook::LikeOtherParts => tr!("ui.drawing_view_settings.reference_look_like_others"),
        ReferenceLook::Hidden => tr!("ui.drawing_view_settings.reference_look_hidden"),
    }
}

/// The distances the Margin row offers, in `unit`, of which a millimetre is `scale`.
fn margin_presets(scale: f64, unit: &str) -> [f64; 4] {
    match unit {
        "in" => [0.0, 0.25, 0.5, 1.0],
        "ft" => [0.0, 0.02, 0.05, 0.1],
        _ => [0.0, 5.0, 10.0, 20.0].map(|mm| mm * scale),
    }
}

/// What the Reference style row calls `style`.
fn reference_style_label(style: ReferenceStyle) -> &'static str {
    match style {
        ReferenceStyle::SameAsView => tr!("ui.drawing_view_settings.reference_same_as_view"),
        ReferenceStyle::Of(style) => super::panels::visual_style_label(style),
    }
}

/// One value of a joint: its name, whether it is an angle, and what it is in the design now.
struct JointValue {
    label: &'static str,
    angle: bool,
    current: String,
}

struct JointFacts {
    id: u64,
    name: String,
    values: Vec<JointValue>,
}

/// What the rows need of the design and of the drawing's other views, read when either changes.
struct Facts {
    revision: u64,
    has_references: bool,
    /// The bends of a flat pattern view's body, by their numbers.
    bends: Vec<usize>,
    /// Why the view can't be turned, as a text's id.
    fixed: Option<&'static str>,
    /// The letters of the drawing's other views.
    letters: Vec<String>,
    /// The joints that move, and each of their values as a row of the list.
    joints: Vec<JointFacts>,
    joint_rows: Vec<(usize, usize)>,
    /// The design's saved view that a base view looks along.
    looks_along: Option<String>,
}

impl Facts {
    fn read(app: &SolveApp, view: u64) -> Self {
        let doc: &Document = &app.session.doc;
        let drawing = app.session.drawing("drawing.inspect").ok();
        let record = drawing.and_then(|drawing| drawing.view(view));
        let bends = match record.map(|view| &view.kind) {
            Some(ViewKind::Flat { body, .. }) => solidcraft_engine::drawing_view::flat_bends(&app.session, body),
            _ => Vec::new(),
        };
        // The drawing refuses these views of a turned view, so a view that has one already can't be turned.
        let drawn_on = drawing.is_some_and(|drawing| {
            drawing.views.iter().any(|child| {
                child.kind.parent() == Some(view)
                    && matches!(
                        child.kind,
                        ViewKind::Section { .. } | ViewKind::Auxiliary { .. } | ViewKind::Looking { .. } | ViewKind::Detail { .. }
                    )
            })
        });
        let fixed = if record.is_some_and(|view| view.breaks.is_some()) {
            Some("ui.drawing_view_settings.turn_broken")
        } else {
            drawn_on.then_some("ui.drawing_view_settings.turn_parent")
        };
        let letters = drawing.map_or_else(Vec::new, |drawing| {
            drawing.views.iter().filter(|other| other.id != view).filter_map(|other| Some(other.label.as_ref()?.letter.clone())).collect()
        });
        let joints: Vec<JointFacts> = doc
            .assembly
            .joints
            .iter()
            .filter(|joint| !joint.suppressed && !joint.kind.dofs().is_empty())
            .map(|joint| {
                let value = |(place, name): (usize, &&'static str)| {
                    let angle = joint.kind.is_angle(place);
                    let current = joint.values.get(place).copied().unwrap_or_default();
                    JointValue { label: crate::dialogs_capture::dof_label(name), angle, current: value_text(doc, angle, current) }
                };
                JointFacts { id: joint.id, name: joint.name.clone(), values: joint.kind.dofs().iter().enumerate().map(value).collect() }
            })
            .collect();
        let joint_rows = joints.iter().enumerate().flat_map(|(at, joint)| (0..joint.values.len()).map(move |place| (at, place))).collect();
        let looks_along = match record.map(|view| &view.kind) {
            Some(ViewKind::Base { view: direction, .. }) => {
                doc.named_views.iter().find(|saved| super::placement::saved_direction(saved) == Some(*direction)).map(|saved| saved.name.clone())
            }
            _ => None,
        };
        Self {
            revision: app.session.revision,
            has_references: !doc.reference_occurrences().is_empty(),
            bends,
            fixed,
            letters,
            joints,
            joint_rows,
            looks_along,
        }
    }
}

/// The rows, and what they were read from.
pub(super) struct Settings {
    view: u64,
    saved: Saved,
    was: Fields,
    now: Fields,
    /// The design's saved view chosen for a base view, with the way it looks.
    along: Option<(String, ViewDirection)>,
    facts: Facts,
}

/// [`pick`], with the handle a scenario opens the list by.
fn choose(
    ui: &mut egui::Ui,
    handle: &str,
    label: &str,
    current: &str,
    options: impl FnOnce() -> Vec<(String, String)>,
    selected: Option<usize>,
) -> Option<usize> {
    let row = ui.scope(|ui| pick(ui, label, handle, current, options, selected));
    crate::scenario::publish_handle(handle, row.response.rect.right_center() - egui::vec2(12.0, 0.0));
    row.inner
}

fn note(ui: &mut egui::Ui, id: &'static str) {
    ui_kit::text(ui, tr_by_id(id), ui_kit::Text::Note(id));
}

impl Settings {
    pub(super) fn new(app: &SolveApp, view: u64, saved: Saved) -> Self {
        let was = Fields::of(&saved, &app.session.doc);
        Self { view, now: was.clone(), was, saved, along: None, facts: Facts::read(app, view) }
    }

    /// Whether the rows still show what the drawing saves: an undo or another command that changes it
    /// has them read again, so Apply never writes back a value the view no longer has.
    pub(super) fn reads_as(&self, saved: &Saved) -> bool {
        self.saved.reads_as(saved)
    }

    /// Brings what the rows need of the design up to date.
    pub(super) fn refresh(&mut self, app: &SolveApp, saved: Saved) {
        self.saved = saved;
        if self.facts.revision != app.session.revision {
            self.facts = Facts::read(app, self.view);
        }
    }

    /// What the link's tick changes: none when the view already is as the click left it.
    fn link(&self) -> Option<bool> {
        let own = self.saved.own_looks();
        self.now.link.filter(|link| if *link { own > 0 } else { own < LOOKS })
    }

    /// The parent's display settings, as the view takes them. A percentage of its own stays: it follows none.
    fn followed(&self) -> Option<Looks> {
        let parent = self.saved.parent.as_ref()?;
        let own = self.saved.resolved.reference_room.value;
        let theirs = ReferenceRoom::Margin(parent.reference_room.value.margin().unwrap_or_default());
        Some(Looks { reference_room: if own.margin().is_none() { own } else { theirs }, ..Looks::of(parent, None) })
    }

    /// The display settings a row's change is measured from: the view's, or its parent's when this
    /// Apply makes it follow.
    pub(super) fn base(&self) -> Looks {
        let resolved = &self.saved.resolved;
        match (self.link(), self.followed()) {
            (Some(true), Some(theirs)) => theirs,
            (Some(false), _) => Looks::of(resolved, Some(resolved.line_group.value)),
            _ => Looks::of(resolved, self.saved.own.line_group),
        }
    }

    /// Saved view: a base view looks along one of the design's saved views. An orientation button
    /// chosen after it takes its place.
    pub(super) fn saved_view_row(&mut self, ui: &mut egui::Ui, doc: &Document, orientation: &mut Option<NamedView>) {
        if orientation.is_some() {
            self.along = None;
        }
        let current = self.along.as_ref().map(|(name, _)| name).or(self.facts.looks_along.as_ref());
        if let Some(chosen) = super::placement::saved_view_row(ui, "drawing:edit:saved_view", doc, current.map(String::as_str), false).flatten() {
            self.along = Some(chosen);
            *orientation = None;
        }
    }

    pub(super) fn pictorial_rows(&mut self, ui: &mut egui::Ui) {
        if let Some(pictorial) = self.now.pictorial.as_mut() {
            ui_kit::section_heading(ui, tr!("ui.drawing_panel.orientation"));
            pictorial.rows(ui, "drawing:edit:pictorial");
        }
    }

    /// Line group: the first choice follows the parent, or the sheet for a view without one.
    pub(super) fn line_group_row(&mut self, ui: &mut egui::Ui, linked: bool) {
        let follow = if self.saved.parent.is_some() { tr!("ui.drawing_panel.same_as_parent") } else { tr!("ui.drawing_panel.as_sheet") };
        let name = |group: LineGroup| serde_json::to_value(group).ok().and_then(|name| name.as_str().map(str::to_owned)).unwrap_or_default();
        let current = match self.now.line_group {
            Some(group) => format!("{} mm", name(group)),
            // What it follows is known while it follows it.
            None if self.saved.own.line_group.is_none() => format!("{} mm · {follow}", name(self.saved.resolved.line_group.value)),
            None => follow.to_string(),
        };
        let options = || {
            let groups = LineGroup::NAMES.iter().map(|name| (name.to_string(), format!("{name} mm")));
            std::iter::once(("follow".to_string(), follow.to_string())).chain(groups).collect()
        };
        let selected = self.now.line_group.map_or(Some(0), |group| LineGroup::NAMES.iter().position(|one| *one == name(group)).map(|at| at + 1));
        let label = tr!("ui.drawing_settings.line_group");
        if let Some(index) = self.held(ui, linked, |ui| choose(ui, "drawing:edit:line_group", label, &current, options, selected)) {
            let named = index.checked_sub(1).and_then(|at| LineGroup::NAMES.get(at));
            self.now.line_group = named.and_then(|name| serde_json::from_value(json!(name)).ok());
        }
    }

    /// References: how the design's reference parts draw in the view. Folded unless the view changes
    /// something there. `linked`: the parent sets their look ([`Self::link_row`]). `units`: the design's.
    pub(super) fn reference_section(&mut self, ui: &mut egui::Ui, linked: bool, units: &str) {
        let own = &self.saved.own;
        let set = own.reference_look.is_some()
            || own.reference_style.is_some()
            || own.reference_hides_model.is_some()
            || own.reference_margin_mm.is_some()
            || self.saved.resolved.reference_room.value.margin().is_none();
        ui_kit::section(ui, ("drawing:edit:references", self.view), tr!("ui.drawing_panel.references"), set, |ui| {
            if !self.facts.has_references {
                note(ui, "ui.drawing_view_settings.no_references");
            }
            let mut chosen = REFERENCE_LOOKS.iter().position(|look| *look == self.now.reference_look).unwrap_or_default();
            let labels = REFERENCE_LOOKS.map(reference_look_label);
            let label = tr!("ui.drawing_view_settings.reference_look");
            let row = self.held(ui, linked, |ui| ui_kit::choice_row(ui, label, "drawing:edit:reference_look", &mut chosen, &labels));
            crate::scenario::publish_handle("drawing:edit:reference_look", row.rect.right_center() - egui::vec2(12.0, 0.0));
            if let Some(look) = REFERENCE_LOOKS.get(chosen) {
                self.now.reference_look = *look;
            }
            self.margin_row(ui, linked, units);
            let styles = [ReferenceStyle::SameAsView].into_iter().chain(VisualStyle::ALL.map(ReferenceStyle::Of));
            let mut chosen = styles.clone().position(|style| style == self.now.reference_style).unwrap_or_default();
            let labels: Vec<&str> = styles.clone().map(reference_style_label).collect();
            let label = tr!("ui.drawing_panel.reference_style");
            let row = self.used_apart(ui, linked, |ui| ui_kit::choice_row(ui, label, "drawing:edit:reference_style", &mut chosen, &labels));
            crate::scenario::publish_handle("drawing:edit:reference_style", row.rect.right_center() - egui::vec2(12.0, 0.0));
            if let Some(style) = styles.clone().nth(chosen) {
                self.now.reference_style = style;
            }
            let mut hides = self.now.reference_hides;
            self.used_apart(ui, linked, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui_kit::checkbox(ui, tr!("ui.drawing_view_settings.reference_hides"), &mut hides);
            });
            self.now.reference_hides = hides;
        });
    }

    /// Margin: how far the view reaches past its model to show its reference parts. A view that shows a percentage of
    /// them, as older drawings do, says so until a margin is chosen. A detail view shows its parent's.
    fn margin_row(&mut self, ui: &mut egui::Ui, linked: bool, units: &str) {
        if self.saved.detail {
            return;
        }
        let (scale, unit) = unit_scale(units);
        let presets = margin_presets(scale, unit);
        let (room, look) = (self.now.reference_room, self.now.reference_look);
        let every = tr!("ui.drawing_view_settings.reference_margin_all");
        let (mut value, word) = match room {
            ReferenceRoom::Percent(percent) => (0.0, Some(format!("{}%", egui::emath::format_with_decimals_in_range(percent, 0..=2)))),
            ReferenceRoom::Margin(ReferenceMargin::All) => (0.0, Some(every.to_owned())),
            ReferenceRoom::Margin(ReferenceMargin::Mm(mm)) => (mm * scale, None),
        };
        let decimals = ui_kit::preset_decimals(&presets).max(ui_kit::preset_decimals(&[value]));
        let (suffix, label) = (format!(" {unit}"), tr!("ui.drawing_view_settings.reference_margin"));
        let (follows, hidden, mut all) = (linked && room.margin().is_some(), look == ReferenceLook::Hidden, false);
        let changed = self.held(ui, follows, |ui| {
            let shown = ui.add_enabled_ui(!hidden, |ui| {
                ui_kit::row(ui, label, |ui| {
                    ui_kit::ValueCombo::new("drawing:edit:reference_margin", &presets)
                        .range(0.0..=MAX_REFERENCE_MARGIN_MM * scale)
                        .speed(0.5 * scale)
                        .suffix(&suffix)
                        .decimals(decimals)
                        .width(Tokens::get().form_card_width * 0.5)
                        .hover(label)
                        .own(every, &mut all)
                        .mixed(word.as_deref())
                        .show(ui, &mut value)
                        .changed()
                })
            });
            if hidden && !follows {
                shown.response.backing_on_hover_text_at_pointer(tr!(
                    "ui.drawing_view_settings.reference_margin_hidden",
                    row = tr!("ui.drawing_view_settings.reference_look"),
                    look = reference_look_label(look)
                ));
            }
            shown.inner
        });
        if changed {
            let mm = ReferenceMargin::Mm((value / scale).clamp(0.0, MAX_REFERENCE_MARGIN_MM));
            self.now.reference_room = ReferenceRoom::Margin(if all { ReferenceMargin::All } else { mm });
        }
        help(ui, label, "ui.drawing_view_settings.reference_margin_help");
    }

    /// Placement: the view's turn on its sheet, and how a flat pattern is lined up. A `base` view's Rotation is the
    /// one beside its orientation, which the views made from it follow, so its turn on the sheet says so.
    pub(super) fn placement_rows(&mut self, ui: &mut egui::Ui, base: bool) {
        let flat = self.saved.resolved.flat.is_some();
        // A detail view's region is saved on its parent as it stands, so it never turns.
        if !self.saved.detail {
            ui_kit::section_heading(ui, tr!("ui.drawing_panel.placement"));
            let fixed = self.facts.fixed;
            let label = if base { tr!("ui.drawing_view_settings.turn_on_sheet") } else { tr!("ui.properties.rotation") };
            ui.add_enabled_ui(fixed.is_none(), |ui| {
                if flat {
                    self.align_row(ui);
                }
                ui.add_enabled_ui(self.now.align.is_none(), |ui| {
                    let row = ui.scope(|ui| ui_kit::text_row(ui, label, &mut self.now.turn, "0°"));
                    crate::scenario::publish_handle("drawing:edit:turn", row.response.rect.right_center() - egui::vec2(12.0, 0.0));
                });
            });
            help(ui, label, fixed.unwrap_or("ui.drawing_view_settings.turn_help"));
        }
    }

    fn align_row(&mut self, ui: &mut egui::Ui) {
        let bends = self.facts.bends.iter().flat_map(|bend| [false, true].map(|vertical| Align::Bend { bend: *bend, vertical }));
        let ways: Vec<Option<Align>> = [None, Some(Align::LongestEdge)].into_iter().chain(bends.map(Some)).collect();
        let text = |way: Option<Align>| way.map_or_else(|| tr!("ui.drawing_view_settings.align_none").to_string(), Align::label);
        let options = || ways.iter().enumerate().map(|(index, way)| (index.to_string(), text(*way))).collect();
        let selected = ways.iter().position(|way| *way == self.now.align);
        if let Some(way) = choose(ui, "drawing:edit:align", tr!("ui.drawing_view_settings.align"), &text(self.now.align), options, selected)
            .and_then(|index| ways.get(index))
        {
            self.now.align = *way;
        }
    }

    /// The tick that links the display settings to the parent's (decision D23): on, they are the parent's; off, each
    /// is the view's own. Mixed while only some are its own; a click on it then follows the parent in all of them.
    /// `style` and `tangent` are the panel's own rows, which the tick stands for too. Whether the parent now sets
    /// every one of them, so that their rows are greyed out ([`Self::held`]).
    pub(super) fn link_row(&mut self, ui: &mut egui::Ui, style: &mut VisualStyle, tangent: &mut TangentEdges) -> bool {
        let Some(theirs) = self.followed() else { return false };
        let own = self.saved.own_looks();
        let shown = Looks {
            style: *style,
            tangent: *tangent,
            reference_look: self.now.reference_look,
            reference_style: self.now.reference_style,
            reference_hides: self.now.reference_hides,
            reference_room: self.now.reference_room,
            line_group: self.now.line_group,
        };
        let mut on = self.now.link.unwrap_or(own < LOOKS);
        let partly = on && ((self.link().is_none() && own > 0) || shown != self.base());
        let label = self.link_label();
        let tick = ui.scope(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            ui_kit::checkbox_indeterminate(ui, label, &mut on, partly)
        });
        if tick.inner.changed() {
            self.now.link = Some(on);
            if on {
                (*style, *tangent) = (theirs.style, theirs.tangent);
                (self.now.reference_look, self.now.reference_room) = (theirs.reference_look, theirs.reference_room);
                (self.now.reference_style, self.now.reference_hides, self.now.line_group) =
                    (theirs.reference_style, theirs.reference_hides, theirs.line_group);
            } else {
                self.now.line_group = Some(shown.line_group.unwrap_or(self.saved.resolved.line_group.value));
            }
            return on;
        }
        if partly {
            note(ui, "ui.drawing_view_settings.link_partly");
        }
        on && !partly
    }

    fn link_label(&self) -> &'static str {
        if self.saved.of_base { tr!("ui.drawing_view_settings.link_base") } else { tr!("ui.drawing_panel.link") }
    }

    /// Rows that only reference parts drawn apart from the view's other parts use, as [`Self::held`]:
    /// greyed out for the other looks too, and pointing at them says why.
    fn used_apart<R>(&self, ui: &mut egui::Ui, linked: bool, rows: impl FnOnce(&mut egui::Ui) -> R) -> R {
        let look = self.now.reference_look;
        self.held(ui, linked, |ui| {
            let shown = ui.add_enabled_ui(look.draws_apart(), rows);
            if !linked && !look.draws_apart() {
                shown.response.backing_on_hover_text_at_pointer(tr!(
                    "ui.drawing_view_settings.reference_look_unused",
                    row = tr!("ui.drawing_view_settings.reference_look"),
                    look = reference_look_label(look),
                    dashed = reference_look_label(ReferenceLook::Dashed),
                    thin = reference_look_label(ReferenceLook::Thin)
                ));
            }
            shown.inner
        })
    }

    /// Rows the parent sets while `linked` ([`Self::link_row`]): greyed out, and pointing at them says why.
    pub(super) fn held<R>(&self, ui: &mut egui::Ui, linked: bool, rows: impl FnOnce(&mut egui::Ui) -> R) -> R {
        let shown = ui.add_enabled_ui(!linked, rows);
        if linked {
            shown.response.backing_on_hover_text_at_pointer(tr!("ui.drawing_view_settings.link_held", row = self.link_label()));
        }
        shown.inner
    }

    /// Label: the parts of the view's label, while the sheet shows one for it.
    pub(super) fn label_rows(&mut self, ui: &mut egui::Ui, view_name: &str) {
        let Some(label) = self.now.label.as_mut() else { return };
        ui_kit::section_heading(ui, tr!("ui.drawing_view_settings.label"));
        ui_kit::checkbox(ui, tr!("ui.drawing_view_settings.show_label"), &mut label.shown);
        if self.saved.section {
            note(ui, "ui.drawing_view_settings.show_label_section");
        }
        let letter = ui.scope(|ui| ui_kit::text_row(ui, tr!("ui.drawing_panel.letter"), &mut label.letter, "A"));
        crate::scenario::publish_handle("drawing:edit:letter", letter.response.rect.right_center() - egui::vec2(12.0, 0.0));
        ui.add_enabled_ui(label.shown, |ui| {
            ui_kit::text_row(ui, tr!("ui.drawing_view_settings.label_words"), &mut label.words, "");
            ui_kit::text_row(ui, tr!("ui.drawing_view_settings.label_name"), &mut label.name, view_name);
            ui_kit::text_row(ui, tr!("ui.drawing_view_settings.label_scale_words"), &mut label.scale_words, "");
            ui_kit::checkbox(ui, tr!("ui.drawing_view_settings.show_letter"), &mut label.show_letter);
            ui_kit::checkbox(ui, tr!("ui.drawing_view_settings.show_scale"), &mut label.show_scale);
            if !label.above && ui_kit::button(ui, tr!("ui.drawing_view_settings.label_above"), Button::Normal).clicked() {
                label.above = true;
            }
        });
    }

    /// Configuration and position: which of the design's configurations and positions the view draws,
    /// and the other positions it draws over its own. Not shown when the design has none of them.
    pub(super) fn configuration_section(&mut self, ui: &mut egui::Ui, doc: &Document) {
        let own = &self.saved.own;
        let sets = own.configuration.is_some_and(|one| one != ViewConfiguration::Active)
            || own.pose.as_ref().is_some_and(|pose| *pose != Pose::Designed)
            || own.overlays.as_deref().is_some_and(|overlays| !overlays.is_empty());
        let moves = !self.facts.joints.is_empty() || !doc.assembly.studies.is_empty();
        let offered = moves || !doc.configs.rows.is_empty() || sets;
        if self.saved.resolved.flat.is_some() || !offered {
            return;
        }
        let title = tr!("ui.drawing_view_settings.configuration_position");
        ui_kit::section(ui, ("drawing:edit:configuration", self.view), title, sets, |ui| {
            if !doc.configs.rows.is_empty() || sets {
                self.configuration_row(ui, doc);
            }
            if moves || sets {
                let label = tr!("ui.drawing_view_settings.position");
                let follows = self.saved.parent.is_some();
                position_rows(ui, "drawing:edit:position", label, &mut self.now.position, follows, &self.facts, doc);
                self.overlay_rows(ui, doc);
            }
            note(ui, "ui.drawing_view_settings.apart_note");
        });
    }

    fn configuration_row(&mut self, ui: &mut egui::Ui, doc: &Document) {
        let follow = self.saved.parent.is_some();
        let first = usize::from(follow);
        let rows = &doc.configs.rows;
        let (selected, current) = match self.now.configuration {
            None => (Some(0), tr!("ui.drawing_panel.same_as_parent").to_string()),
            Some(ViewConfiguration::Active) => (Some(first), tr!("ui.drawing_view_settings.active_configuration").to_string()),
            // A row the design no longer has stays shown, as missing, until another is picked.
            Some(ViewConfiguration::Row(id)) => match rows.iter().enumerate().find(|(_, row)| row.id == id) {
                Some((at, row)) => (Some(first + 1 + at), row.name.clone()),
                None => (None, tr!("ui.drawing_view_settings.configuration_gone").to_string()),
            },
        };
        let options = || {
            let follow = follow.then(|| ("follow".to_string(), tr!("ui.drawing_panel.same_as_parent").to_string()));
            let active = ("active".to_string(), tr!("ui.drawing_view_settings.active_configuration").to_string());
            let rows = rows.iter().map(|row| (row.id.to_string(), row.name.clone()));
            follow.into_iter().chain(std::iter::once(active)).chain(rows).collect()
        };
        let label = tr!("ui.drawing_view_settings.configuration");
        if let Some(index) = choose(ui, "drawing:edit:configuration", label, &current, options, selected) {
            self.now.configuration = match index.checked_sub(first) {
                None => None,
                Some(0) => Some(ViewConfiguration::Active),
                Some(at) => rows.get(at - 1).map_or(self.now.configuration, |row| Some(ViewConfiguration::Row(row.id))),
            };
        }
    }

    fn overlay_rows(&mut self, ui: &mut egui::Ui, doc: &Document) {
        let broken = self.saved.resolved.breaks.is_some();
        if broken {
            note(ui, "ui.drawing_view_settings.overlays_broken");
        }
        ui.add_enabled_ui(!broken, |ui| {
            if self.saved.parent.is_some() {
                let mut follows = self.now.overlays.is_none();
                if ui_kit::checkbox(ui, tr!("ui.drawing_view_settings.overlays_follow"), &mut follows).changed() {
                    let shown = || self.saved.resolved.overlays.value.iter().map(|pose| Position::of(pose, doc)).collect();
                    self.now.overlays = (!follows).then(shown);
                }
            }
            let Some(overlays) = self.now.overlays.as_mut() else { return };
            let mut removed = None;
            for (index, overlay) in overlays.iter_mut().enumerate() {
                ui.push_id(("overlay", index), |ui| {
                    let label = tr!("ui.drawing_view_settings.overlay", number = &(index + 1).to_string());
                    let mut position = Some(std::mem::replace(overlay, Position::Designed));
                    position_rows(ui, &format!("drawing:edit:overlay:{index}"), &label, &mut position, false, &self.facts, doc);
                    if let Some(position) = position {
                        *overlay = position;
                    }
                    if ui_kit::button(ui, tr!("ui.drawing_view_settings.overlay_remove"), Button::Small).clicked() {
                        removed = Some(index);
                    }
                });
            }
            if let Some(index) = removed {
                overlays.remove(index);
            }
            let room = overlays.len() < MAX_OVERLAYS;
            if ui_kit::button(ui, tr!("ui.drawing_view_settings.overlay_add"), ui_kit::Button::Enabled(room)).clicked() && room {
                overlays.push(match doc.assembly.studies.first() {
                    Some(study) if self.facts.joints.is_empty() => Position::Study { id: study.id, step: "0".into() },
                    _ => Position::Joints(BTreeMap::new()),
                });
            }
        });
    }

    /// Why Apply can't run with the rows as they are, for the line above it: the first text that
    /// doesn't read, or a mix of settings no view draws yet. `style`, `exploded` and `marks` are the
    /// panel's own rows: the view's style, the exploded view it sets, and its automatic centre marks.
    pub(super) fn problem(&self, doc: &Document, style: VisualStyle, exploded: Option<Exploded>, marks: bool) -> Option<String> {
        let (was, now) = (&self.was, &self.now);
        if now.align.is_none() && parse_angle_deg(&now.turn).is_none() {
            return Some(tr!("ui.drawing_view_settings.turn_unread").to_string());
        }
        if let Some(label) = now.label.as_ref().filter(|_| now.label != was.label) {
            let Some(letter) = letter_of(&label.letter) else { return Some(tr!("ui.drawing_view_settings.letter_unread").to_string()) };
            if self.facts.letters.contains(&letter) {
                return Some(tr!("ui.drawing_view_settings.letter_taken", letter = &letter));
            }
            if [&label.words, &label.name, &label.scale_words].into_iter().any(|text| check_label(text).is_err()) {
                return Some(tr!("ui.drawing_view_settings.label_unread").to_string());
            }
        }
        // Its own rows say so too, beside the scales.
        if now.pictorial.as_ref().is_some_and(|pictorial| pictorial.value().is_none()) {
            return Some(tr!("ui.drawing_view_settings.pictorial_unread").to_string());
        }
        let position = now.position.iter().filter(|_| now.position != was.position);
        let overlays = now.overlays.iter().flatten().filter(|_| now.overlays != was.overlays);
        if let Some(why) = position.chain(overlays).find_map(|one| one.given(&self.facts, doc).err()) {
            return Some(tr_by_id(why).to_string());
        }
        self.not_drawn(style, exploded, marks)
    }

    /// Why the view can't draw its parts apart as the rows say, by the engine's own rule.
    fn not_drawn(&self, style: VisualStyle, exploded: Option<Exploded>, marks: bool) -> Option<String> {
        let parent = self.saved.parent.as_ref();
        let mut drawn = self.saved.resolved.clone();
        drawn.visual_style.value = style;
        drawn.reference_style.value = if self.now.reference_look.draws_apart() { self.now.reference_style.in_view(style) } else { style };
        drawn.exploded.value = exploded.or(parent.map(|parent| parent.exploded.value)).unwrap_or_default();
        drawn.configuration.value = self.now.configuration.or(parent.map(|parent| parent.configuration.value)).unwrap_or_default();
        let designed = match &self.now.position {
            Some(position) => position.is_designed(),
            None => parent.is_none_or(|parent| parent.pose.value == Pose::Designed),
        };
        // The rule asks only whether the view has a position of its own, and whether it has overlays.
        drawn.pose.value = if designed { Pose::Designed } else { Pose::Joints([].into()) };
        let overlaid = match &self.now.overlays {
            Some(overlays) => !overlays.is_empty(),
            None => parent.is_some_and(|parent| !parent.overlays.value.is_empty()),
        };
        drawn.overlays.value = if overlaid { [Pose::Designed].into() } else { [].into() };
        if let Some(why) = not_drawable_apart(&drawn) {
            // The rule names no row. When the reference parts' style alone shades the view, the view's own style is
            // not the one to change.
            drawn.reference_style.value = style;
            return Some(match not_drawable_apart(&drawn) {
                Some(_) => crate::i18n::tr_engine_error(why),
                None => tr!("ui.drawing_view_settings.reference_shaded", row = tr!("ui.drawing_panel.reference_style")),
            });
        }
        let apart = !designed || drawn.exploded.value != Exploded::Assembled || drawn.configuration.value != ViewConfiguration::Active;
        (marks && apart).then(|| tr!("ui.drawing_view_settings.marks_with_apart").to_string())
    }

    /// Puts what the rows change into `set`, as `drawing.view.edit` takes it.
    pub(super) fn change(&self, doc: &Document, set: &mut Map<String, Value>) {
        let (was, now, base) = (&self.was, &self.now, self.base());
        if let Some(link) = self.link() {
            set.insert("linked".into(), json!(link));
        }
        if now.reference_look != base.reference_look {
            set.insert("reference_look".into(), json!(now.reference_look));
        }
        if now.reference_style != base.reference_style {
            set.insert("reference_style".into(), json!(now.reference_style));
        }
        if now.reference_hides != base.reference_hides {
            set.insert("reference_hides_model".into(), json!(now.reference_hides));
        }
        if now.line_group != base.line_group {
            set.insert("line_group".into(), json!(now.line_group));
        }
        if let Some(margin) = now.reference_room.margin().filter(|_| now.reference_room != base.reference_room) {
            set.insert("reference_margin_mm".into(), json!(margin));
        }
        if let Some(align) = now.align {
            set.insert("align".into(), align.given());
        } else if now.turn != was.turn
            // The field shows a saved turn rounded: only a turn typed in it is a change.
            && let Some(turn) = parse_angle_deg(&now.turn).filter(|turn| *turn != self.saved.resolved.rotation)
        {
            set.insert("rotation".into(), json!(turn));
        }
        if let Some(label) = now.label.as_ref().zip(was.label.as_ref()).and_then(|(now, was)| now.change(was)) {
            set.insert("label".into(), label);
        }
        if let Some(axonometry) = now.pictorial.as_ref().and_then(Pictorial::value).filter(|value| Some(*value) != self.saved.axonometry) {
            set.insert("axonometry".into(), json!(axonometry));
        }
        if now.configuration != was.configuration {
            let given = match now.configuration {
                None => Value::Null,
                Some(ViewConfiguration::Active) => json!("active"),
                Some(ViewConfiguration::Row(id)) => json!(id),
            };
            set.insert("configuration".into(), given);
        }
        let given = |position: &Position| position.given(&self.facts, doc).ok();
        if now.position != was.position
            && let Some(pose) = now.position.as_ref().map_or(Some(Value::Null), given)
        {
            set.insert("pose".into(), pose);
        }
        if now.overlays != was.overlays
            && let Some(overlays) =
                now.overlays.as_ref().map_or(Some(Value::Null), |list| list.iter().map(given).collect::<Option<Vec<_>>>().map(Value::Array))
        {
            set.insert("overlays".into(), overlays);
        }
        if let Some((_, direction)) = &self.along {
            set.insert("view".into(), json!(direction));
        }
    }
}

/// A position's rows: what it is, then the step of a motion study or the joints' values. The list of
/// joints scrolls in about six rows, and only the rows in sight are laid out.
fn position_rows(ui: &mut egui::Ui, handle: &str, label: &str, position: &mut Option<Position>, follows: bool, facts: &Facts, doc: &Document) {
    let first = usize::from(follows);
    let studies = &doc.assembly.studies;
    let (selected, current) = match position {
        None => (Some(0), tr!("ui.drawing_panel.same_as_parent").to_string()),
        Some(Position::Designed) => (Some(first), tr!("ui.drawing_view_settings.as_designed").to_string()),
        Some(Position::Joints(_)) => (Some(first + 1), tr!("ui.drawing_view_settings.joint_values").to_string()),
        Some(Position::Study { id, .. }) => match studies.iter().enumerate().find(|(_, study)| study.id == *id) {
            Some((at, study)) => (Some(first + 2 + at), study.name.clone()),
            None => (None, tr!("ui.drawing_view_settings.study_gone_short").to_string()),
        },
    };
    let options = || {
        let follow = follows.then(|| ("follow".to_string(), tr!("ui.drawing_panel.same_as_parent").to_string()));
        let fixed = [
            ("designed".to_string(), tr!("ui.drawing_view_settings.as_designed").to_string()),
            ("joints".to_string(), tr!("ui.drawing_view_settings.joint_values").to_string()),
        ];
        let studies = studies.iter().map(|study| (study.id.to_string(), study.name.clone()));
        follow.into_iter().chain(fixed).chain(studies).collect()
    };
    if let Some(index) = choose(ui, handle, label, &current, options, selected) {
        *position = match index.checked_sub(first) {
            None => None,
            Some(0) => Some(Position::Designed),
            Some(1) => Some(Position::Joints(BTreeMap::new())),
            Some(at) => studies.get(at - 2).map(|study| Position::Study { id: study.id, step: "0".into() }),
        };
    }
    match position {
        None | Some(Position::Designed) => {}
        Some(Position::Study { id, step }) => {
            let label = tr!("ui.drawing_view_settings.study_step");
            let row = ui.scope(|ui| ui_kit::text_row(ui, label, step, "0"));
            crate::scenario::publish_handle(&format!("{handle}:step"), row.response.rect.right_center() - egui::vec2(12.0, 0.0));
            if let Some(study) = studies.iter().find(|study| study.id == *id) {
                ui_kit::caption(ui, label, &tr!("ui.drawing_view_settings.study_steps", last = &study.steps.to_string()));
            }
        }
        Some(Position::Joints(typed)) => joint_rows(ui, handle, typed, facts),
    }
}

fn joint_rows(ui: &mut egui::Ui, handle: &str, typed: &mut BTreeMap<(u64, usize), String>, facts: &Facts) {
    if facts.joints.is_empty() {
        return note(ui, "ui.drawing_view_settings.no_joints");
    }
    note(ui, "ui.drawing_view_settings.joint_values_help");
    let height = Tokens::get().control_height;
    let list = egui::ScrollArea::vertical().id_salt((handle, "joints")).max_height(height * 6.0);
    list.show_rows(ui, height, facts.joint_rows.len(), |ui, range| {
        for (at, place) in facts.joint_rows.get(range).unwrap_or_default() {
            let Some((joint, value)) = facts.joints.get(*at).and_then(|joint| Some((joint, joint.values.get(*place)?))) else { continue };
            let label = if joint.values.len() > 1 { format!("{} · {}", joint.name, tr_by_id(value.label)) } else { joint.name.clone() };
            let key = (joint.id, *place);
            let mut text = typed.get(&key).cloned().unwrap_or_default();
            let row = ui.push_id(key, |ui| ui_kit::text_row(ui, &label, &mut text, &value.current).1);
            crate::scenario::publish_handle(&format!("{handle}:{}:{place}", joint.id), row.response.rect.right_center() - egui::vec2(12.0, 0.0));
            let changed = row.inner;
            if changed && text.trim().is_empty() {
                typed.remove(&key);
            } else if changed {
                typed.insert(key, text);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Texts of random pieces of what these fields take and of what they don't: no text panics, and one
    /// that reads gives a value its command takes.
    fn texts(pieces: &[&str], seed: u64, count: usize) -> Vec<String> {
        let mut state = seed;
        let mut next = |below: usize| {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) as usize % below
        };
        (0..count).map(|_| (0..next(5)).map(|_| pieces[next(pieces.len())]).collect()).collect()
    }

    /// A view that can't draw its parts apart while it is shaded says which row shades it: the reference parts'
    /// style, when that one alone does (#38701).
    #[test]
    fn a_shaded_reference_style_is_named_as_what_keeps_a_view_from_being_drawn_apart() {
        let mut h = crate::scenario::Harness::new();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("drawing.create", json!({})).unwrap();
        let made = h.app.run("drawing.view.base", json!({"sheet": "Sheet 1", "view": "top"})).unwrap();
        let id = solidcraft_engine::doc::ids::decode(made["view"].as_str().unwrap()).unwrap();
        let drawing = h.app.session.drawing("drawing.inspect").unwrap();
        let saved = Saved::of(drawing, drawing.view(id).unwrap(), &drawing.resolve_view(id).unwrap());
        let mut settings = Settings::new(&h.app, id, saved);
        let style = |shaded: bool| VisualStyle::ALL.into_iter().find(|style| style.is_shaded() == shaded).unwrap();
        let mut said = |own: bool, reference: bool| {
            settings.now.reference_style = ReferenceStyle::Of(style(reference));
            settings.problem(&h.app.session.doc, style(own), Some(Exploded::View(1)), false)
        };
        assert_eq!(said(false, false), None, "lines alone draw apart");
        let of_view = said(true, false).unwrap();
        assert!(of_view.contains("visual style"), "{of_view}");
        assert_eq!(said(true, true).as_ref(), Some(&of_view), "both: the view's own is named first");
        let of_reference = said(false, true).unwrap();
        assert!(of_reference.contains("Reference style"), "{of_reference}");
        // Drawn as the view, they are never what shades it.
        settings.now.reference_style = ReferenceStyle::SameAsView;
        let as_the_view = |own: bool| settings.problem(&h.app.session.doc, style(own), Some(Exploded::View(1)), false);
        assert_eq!((as_the_view(false), as_the_view(true)), (None, Some(of_view)));
    }

    #[test]
    fn a_typed_letter_reads_as_one_to_three_capitals_or_not_at_all() {
        assert_eq!(letter_of(" b "), Some("B".to_string()));
        assert_eq!(letter_of("aBc"), Some("ABC".to_string()));
        for refused in ["", "  ", "ABCD", "É", "A1", "A B", "ß"] {
            assert_eq!(letter_of(refused), None, "{refused:?}");
        }
        for text in texts(&["a", "Z", " ", "é", "7", "ß", "\u{202e}", "字"], 7, 2000) {
            if let Some(letter) = letter_of(&text) {
                assert!((1..=MAX_LETTERS).contains(&letter.len()) && letter.bytes().all(|b| b.is_ascii_uppercase()), "{text:?}");
            }
        }
    }

    #[test]
    fn a_pictorial_kind_reads_back_and_refuses_scales_no_view_shows() {
        for axonometry in [Axonometry::Isometric, Axonometry::Dimetric, Axonometry::Scales([1.0, 0.9, 0.6])] {
            assert_eq!(Pictorial::of(axonometry).value(), Some(axonometry));
        }
        let scales = |x: &str, y: &str, depth: &str| Pictorial { kind: PictorialKind::Scales, scales: [x, y, depth].map(str::to_owned) };
        assert_eq!(scales("1", "1", "5").value(), None, "the depth is more than the other two allow");
        assert_eq!(scales("1", "", "1").value(), None);
        assert_eq!(scales("1", "0,9", "0,6").value(), Some(Axonometry::Scales([1.0, 0.9, 0.6])), "a decimal comma reads as a point");
        assert_eq!(parse_angle_deg("22,5°"), Some(22.5));
        let typed = texts(&["1", "0", ".", "-", "e", "9", "inf", "NaN", " "], 11, 3000);
        for [x, y, depth] in typed.as_chunks::<3>().0 {
            if let Some(Axonometry::Scales(read)) = scales(x, y, depth).value() {
                assert!(read.iter().all(|scale| scale.is_finite() && *scale > 0.0), "{x:?} {y:?} {depth:?}");
            }
        }
    }

    #[test]
    fn a_joint_value_is_read_or_refused_and_never_sent_unread() {
        let doc = Document::default();
        let value = |angle, current: &str| JointValue { label: "ui.angle", angle, current: current.into() };
        let facts = Facts {
            revision: 0,
            has_references: false,
            bends: Vec::new(),
            fixed: None,
            letters: Vec::new(),
            joints: vec![JointFacts { id: 5, name: "Hinge".into(), values: vec![value(true, "10 deg"), value(false, "3 mm")] }],
            joint_rows: vec![(0, 0), (0, 1)],
            looks_along: None,
        };
        let given = |text: &str| Position::Joints(BTreeMap::from([((5, 0), text.to_string())])).given(&facts, &doc);
        assert_eq!(given("  "), Ok(json!("designed")), "nothing typed is the design's position");
        // The joint's other value is the design's.
        let sent = given("30 deg").unwrap();
        assert_eq!((&sent[0]["joint"], &sent[0]["values"][1]), (&json!(5), &json!("3 mm")), "{sent}");
        assert_eq!(given("30 +"), Err("ui.drawing_view_settings.joint_value_unread"));
        for text in texts(&["3", "0", "deg", " ", "mm", "/", "(", "sqrt", "-", "x"], 13, 1500) {
            if let Ok(Value::Array(joints)) = given(&text) {
                let typed = joints[0]["values"][0].as_str().unwrap();
                assert!(length_input::eval(&doc, typed, Kind::Angle).is_ok_and(f64::is_finite), "{text:?}");
            }
        }
    }
}
