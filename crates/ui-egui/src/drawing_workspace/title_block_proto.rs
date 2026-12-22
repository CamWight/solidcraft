//! PROTOTYPE ONLY (never committed or pushed): one Title Block Properties window for every field of
//! a sheet's title block, opened by a click anywhere on the block with the clicked field selected.
//! Three layouts to choose from (A grid, B list and editor, C picture of the block and grid), a
//! linked token such as (Mass) for every value that comes from the model, the drawing or the sheet,
//! and a floating format bar above the field being edited. The format is kept in the window only:
//! the title block has no rich text yet. UI strings are literal here; a real change takes ids.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use solidcraft_engine::doc::ids::encode;
use solidcraft_engine::geom::cell::{Part, Source};
use solidcraft_engine::geom::title_block::CellKind;
use solidcraft_kernel::api::record::Vec2;

use crate::{SolveApp, ui_kit};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Layout {
    A,
    B,
    C,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Align {
    #[default]
    Left,
    Centre,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum List {
    #[default]
    None,
    Bullet,
    Number,
}

/// A field's text format, as the #27221 format bar sets it (kept in the window only).
#[derive(Clone, Copy, PartialEq, Debug)]
struct Fmt {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    sup: bool,
    sub: bool,
    colour: egui::Color32,
    size_mm: f32,
    list: List,
    indent: u8,
    spacing: f32,
    align: Align,
}

impl Default for Fmt {
    fn default() -> Self {
        Fmt {
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            sup: false,
            sub: false,
            colour: egui::Color32::from_gray(20),
            size_mm: 3.5,
            list: List::None,
            indent: 0,
            spacing: 1.0,
            align: Align::Left,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// It reads one drawing property: the window edits the property.
    Property(&'static str),
    /// It reads fields: its text is the template with tokens until text is typed over it.
    Linked,
    /// It has no field: text only.
    Typed,
}

#[derive(Clone, Debug)]
struct Row {
    name: String,
    label: String,
    kind: Kind,
    /// Its content with each field as a token, such as "(Mass)" or "Sheet (Sheet) of (Sheets)".
    template: String,
    /// What it shows now on the sheet.
    shown: String,
    /// The text as edited.
    text: String,
    /// The text as read.
    read: String,
    rect: Option<[f32; 4]>,
}

impl Row {
    fn linked(&self) -> bool {
        self.kind == Kind::Linked && self.text == self.template
    }
}

pub(crate) struct Proto {
    sheet: u64,
    window: solidcraft_views::WindowId,
    pub(crate) layout: Layout,
    rows: Vec<Row>,
    selected: usize,
    focus: bool,
    fmt: BTreeMap<String, Fmt>,
    /// The paper outline of the block, for layout C's picture.
    outline: [f32; 4],
    error: Option<String>,
    /// Where the focused value box is, for the format bar.
    editing_rect: Option<egui::Rect>,
    /// What the Link menu offers, by group: each token and the value it reads now.
    links: Vec<(&'static str, Vec<(String, String)>)>,
    /// The caret in the focused box: row and character, where Link puts its token.
    caret: Option<(usize, usize)>,
    /// Where to put the caret when the box is next focused.
    place_caret: Option<usize>,
    /// Each parameter's group and whether it is a favourite, in the order of the Parameters list.
    param_groups: Vec<(&'static str, bool)>,
    /// Which picker look the prototype shows (round 3).
    picker: Picker,
    /// The search text of each kit dropdown (look A).
    filter_props: String,
    filter_params: String,
    /// Look C: the docked panel open, its search, its keyboard row and whether to focus its search.
    side: Option<Which>,
    side_query: String,
    side_cursor: usize,
    side_focus: bool,
}

/// The prototype's picker looks for Design Properties and Parameters (round 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Picker {
    /// The kit's searchable dropdown: a search box over one filtered list.
    A,
    /// The kit's search picker: a search box over groups that fold.
    B,
    /// A panel docked in the window: the kit's search field, sections and name list.
    C,
}

/// Which list a picker shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Which {
    Props,
    Params,
}

/// The hover and selection colour: the accent the theme sets.
fn accent() -> egui::Color32 {
    solidcraft_theme::Tokens::get().accent
}

/// The value a token reads now, from the Link menu's lists.
fn value_of<'a>(links: &'a [(&'static str, Vec<(String, String)>)], token: &str) -> Option<&'a str> {
    links.iter().flat_map(|(_, items)| items).find(|(t, _)| t == token).map(|(_, v)| v.as_str())
}

/// A number as the parameters dialog shows it: at most 4 decimals, no trailing zeros.
fn number(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".to_owned() } else { s.to_owned() }
}

/// What the Link menu offers: the design's properties, the drawing's and sheet's fields, and the
/// design's parameters, each with the value it reads now.
fn link_lists(app: &mut SolveApp, rows: &[Row]) -> (Vec<(&'static str, Vec<(String, String)>)>, Vec<(&'static str, bool)>) {
    // A cell that reads one field shows that field's value now.
    let shown: BTreeMap<String, String> = rows.iter().filter(|r| r.template.starts_with('(') && r.template.ends_with(')') && !r.template[1..].contains('(')).map(|r| (r.template.clone(), r.shown.clone())).collect();
    let doc = &app.session.doc;
    let meta = |key: &str| doc.metadata.text(key).unwrap_or_default().to_owned();
    let mut design: Vec<(String, String)> = vec![
        ("(Part Name)".to_owned(), shown.get("(Part Name)").cloned().unwrap_or_else(|| doc.name.clone())),
        ("(Part Number)".to_owned(), shown.get("(Part Number)").cloned().unwrap_or_else(|| meta("part_number"))),
        ("(Description)".to_owned(), meta("description")),
        ("(Material)".to_owned(), shown.get("(Material)").cloned().unwrap_or_else(|| meta("material"))),
        ("(Mass)".to_owned(), shown.get("(Mass)").cloned().unwrap_or_default()),
        ("(Finish)".to_owned(), shown.get("(Finish)").cloned().unwrap_or_else(|| meta("finish"))),
        ("(Design Revision)".to_owned(), meta("revision")),
        ("(Project)".to_owned(), meta("project")),
        ("(Designer)".to_owned(), shown.get("(Designer)").cloned().unwrap_or_else(|| meta("author"))),
        ("(Organization)".to_owned(), meta("organization")),
    ];
    let well_known = ["part_number", "description", "material", "finish", "revision", "project", "author", "organization", "name"];
    for (key, value) in &doc.metadata.0 {
        if let Some(text) = value.as_str()
            && !well_known.contains(&key.as_str())
            && !key.contains(':')
        {
            design.push((token(&Source::Component, key), text.to_owned()));
        }
    }
    let drawing: Vec<(String, String)> = all_tokens(rows)
        .into_iter()
        .filter(|t| !design.iter().any(|(d, _)| d == t))
        .map(|t| {
            let v = shown.get(&t).cloned().unwrap_or_default();
            (t, v)
        })
        .collect();
    let list = app.session.execute("parameters.list", &json!({})).unwrap_or_default();
    let taken: Vec<String> = design.iter().chain(&drawing).map(|(t, _)| t.clone()).collect();
    let mut groups = Vec::new();
    let parameters: Vec<(String, String)> = list["parameters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let name = p.get("name")?.as_str()?.to_owned();
            let value = p.get("display_value").and_then(Value::as_f64).or_else(|| p.get("value").and_then(Value::as_f64));
            let unit = p.get("unit").and_then(Value::as_str).unwrap_or_default();
            // A text parameter reads as its text.
            let text = || p.get("value").and_then(Value::as_str).or_else(|| p.get("expression").and_then(Value::as_str)).unwrap_or_default().trim_matches('"').to_owned();
            let shown = match value {
                Some(v) if unit.is_empty() || unit == "text" => number(v),
                Some(v) => format!("{} {unit}", number(v)),
                None => text(),
            };
            let plain = format!("({name})");
            let t = if taken.contains(&plain) { format!("(Parameter {name})") } else { plain };
            let group = match p.get("source").and_then(Value::as_str) {
                Some("sketch") => "Sketch",
                Some("feature") => "Feature",
                Some("driven") => "Driven",
                _ => "User",
            };
            groups.push((group, p.get("favorite").and_then(Value::as_bool).unwrap_or(false)));
            Some((t, shown))
        })
        .collect();
    (vec![("Design", design), ("Drawing and sheet", drawing), ("Parameters", parameters)], groups)
}

/// The token a field shows as: its key in words, as the property panel would name it.
fn token(source: &Source, key: &str) -> String {
    let words = match (source, key) {
        (Source::Component, "name") => "Part Name",
        (Source::Component, "mass") => "Mass",
        (Source::Component, "material") => "Material",
        (Source::Component, "finish") => "Finish",
        (Source::Drawing, "number") => "Part Number",
        (Source::Drawing, "name") => "Drawing Name",
        (Source::Drawing, "language") => "Language",
        (Source::Drawing, "units") => "Units",
        (Source::Sheet, "number") => "Sheet",
        (Source::Sheet, "count") => "Sheets",
        (Source::Sheet, "scale") => "Scale",
        (Source::Revision, "revision") => "Revision",
        (Source::Revision, "date") => "Revision Date",
        _ => "",
    };
    if !words.is_empty() {
        return format!("({words})");
    }
    let key = key.strip_prefix("properties.").unwrap_or(key);
    let mut out = String::new();
    for (i, word) in key.split(['_', '.']).filter(|w| !w.is_empty()).enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    format!("({out})")
}

fn drawing_property(key: &str) -> Option<&'static str> {
    match key {
        "number" => Some("part_number"),
        "organization" => Some("organization"),
        "author" => Some("author"),
        "project" => Some("project"),
        _ => None,
    }
}

/// Every token a field of the block can read, for the Insert menu.
fn all_tokens(rows: &[Row]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for row in rows {
        let mut rest = row.template.as_str();
        while let Some(start) = rest.find('(') {
            let Some(end) = rest[start..].find(')') else { break };
            let t = rest[start..start + end + 1].to_owned();
            if !out.contains(&t) {
                out.push(t);
            }
            rest = &rest[start + end + 1..];
        }
    }
    out
}

impl Proto {
    fn read(app: &mut SolveApp, sheet: u64, layout: Layout) -> Option<Proto> {
        let drawing = app.session.drawing("drawing.inspect").ok()?.clone();
        let record = drawing.sheets.iter().find(|s| s.id == sheet)?;
        let block = record.title_block.clone()?;
        let placed = record.title_block_layout().ok().flatten();
        let shown = super::title_block::shown_cells(app, sheet).ok()?;
        let mut rows = Vec::new();
        for (i, cell) in block.cells.iter().enumerate() {
            let CellKind::Text(text) = &cell.kind else { continue };
            let listed = shown.iter().find(|l| l["name"].as_str() == Some(cell.name.as_str()));
            let shown_text = listed.and_then(|l| l["text"].as_str()).unwrap_or_default().to_owned();
            let mut template = String::new();
            let mut fields = Vec::new();
            for part in &text.content.0 {
                match part {
                    Part::Text(t) => template.push_str(t),
                    Part::Field { source, key, .. } => {
                        template.push_str(&token(source, key));
                        fields.push((source.clone(), key.clone()));
                    }
                }
            }
            let kind = match fields.as_slice() {
                [] => Kind::Typed,
                [(Source::Drawing, key)] if template == token(&Source::Drawing, key) => match drawing_property(key) {
                    Some(p) => Kind::Property(p),
                    None => match key.strip_prefix("properties.") {
                        Some(_) => Kind::Linked,
                        None => Kind::Linked,
                    },
                },
                _ => Kind::Linked,
            };
            let typed_over = record.title_block_overrides.get(&cell.name).cloned();
            let text = match (&kind, typed_over) {
                (Kind::Property(p), _) => drawing.properties.text(p).unwrap_or_default().to_owned(),
                (_, Some(t)) => t,
                (Kind::Linked, None) => template.clone(),
                (Kind::Typed, None) => shown_text.clone(),
            };
            let rect = placed.as_ref().and_then(|p| p.cells.get(i)).map(|c| [c.rect.min.x as f32, c.rect.min.y as f32, c.rect.max.x as f32, c.rect.max.y as f32]);
            rows.push(Row {
                name: cell.name.clone(),
                label: cell.label.as_ref().map_or_else(|| words(&cell.name), |l| l.text.clone()),
                kind,
                template,
                shown: shown_text,
                read: text.clone(),
                text,
                rect,
            });
        }
        let outline = placed.map(|p| [p.outline.min.x as f32, p.outline.min.y as f32, p.outline.max.x as f32, p.outline.max.y as f32]).unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let (links, param_groups) = link_lists(app, &rows);
        Some(Proto {
            links,
            param_groups,
            picker: Picker::B,
            filter_props: String::new(),
            filter_params: String::new(),
            side: None,
            side_query: String::new(),
            side_cursor: 0,
            side_focus: false,
            caret: None,
            place_caret: None,
            sheet,
            window: app.view_windows.current_window(),
            layout,
            rows,
            selected: 0,
            focus: true,
            fmt: BTreeMap::new(),
            outline,
            error: None,
            editing_rect: None,
        })
    }

    fn steps(&self) -> Vec<(&'static str, Value)> {
        let mut steps = Vec::new();
        let props: Map<String, Value> = self
            .rows
            .iter()
            .filter(|r| r.text != r.read)
            .filter_map(|r| if let Kind::Property(p) = r.kind { Some((p.to_owned(), json!(r.text.trim()))) } else { None })
            .collect();
        if !props.is_empty() {
            steps.push(("drawing.properties.set", json!({"values": props})));
        }
        let texts: Map<String, Value> = self
            .rows
            .iter()
            .filter(|r| r.text != r.read)
            .filter(|r| !matches!(r.kind, Kind::Property(_)))
            .map(|r| {
                if r.linked() || r.text.trim().is_empty() {
                    (r.name.clone(), Value::Null)
                } else {
                    // Prototype: a token typed into text reads the value it has now (a sheet's
                    // override is text; a live link inside text needs content overrides).
                    let mut resolved = r.text.clone();
                    let mut tokens: Vec<&(String, String)> = self.links.iter().flat_map(|(_, items)| items).collect();
                    tokens.sort_by_key(|(t, _)| std::cmp::Reverse(t.len()));
                    for (t, v) in tokens {
                        resolved = resolved.replace(t.as_str(), v);
                    }
                    (r.name.clone(), json!(resolved.trim()))
                }
            })
            .collect();
        if !texts.is_empty() {
            steps.push(("drawing.sheet.set", json!({"sheet": encode(self.sheet), "title_block_overrides": texts})));
        }
        steps
    }
}

fn words(name: &str) -> String {
    let t = token(&Source::Prompt, name);
    t.trim_start_matches('(').trim_end_matches(')').to_owned()
}

/// The layout the prototype opens in: SOLIDCRAFT_TB_PROTO=A|B|C, else A.
fn first_layout() -> Layout {
    match std::env::var("SOLIDCRAFT_TB_PROTO").ok().as_deref() {
        Some("B" | "b") => Layout::B,
        Some("C" | "c") => Layout::C,
        _ => Layout::A,
    }
}

/// The cell of sheet `sheet`'s title block at `point`, by name, when `point` is on the block.
pub(crate) fn cell_at(app: &mut SolveApp, sheet: u64, point: Vec2) -> Option<(String, egui::Rect, bool)> {
    let drawing = app.session.drawing("drawing.inspect").ok()?;
    let record = drawing.sheets.iter().find(|s| s.id == sheet)?;
    let block = record.title_block.as_ref()?;
    let placed = record.title_block_layout().ok()??;
    if !placed.outline.contains(point) {
        return None;
    }
    let paper = |r: &solidcraft_engine::geom::Aabb2| {
        egui::Rect::from_min_max(egui::pos2(r.min.x as f32, r.min.y as f32), egui::pos2(r.max.x as f32, r.max.y as f32))
    };
    let found = block.cells.iter().zip(&placed.cells).find(|(cell, c)| matches!(cell.kind, CellKind::Text(_)) && c.rect.contains(point));
    Some(match found {
        Some((cell, c)) => (cell.name.clone(), paper(&c.rect), true),
        None => (String::new(), paper(&placed.outline), false),
    })
}

/// Open the window on sheet `sheet`, the field `cell` selected and its box focused.
pub(crate) fn open(app: &mut SolveApp, sheet: u64, cell: &str) -> bool {
    let layout = app.drawing_workspace.title_block_proto.as_ref().map_or_else(first_layout, |p| p.layout);
    let Some(mut proto) = Proto::read(app, sheet, layout) else { return false };
    proto.selected = proto.rows.iter().position(|r| r.name == cell).unwrap_or(0);
    super::close_panel(app);
    app.drawing_workspace.title_block_proto = Some(proto);
    true
}

/// The hover cue on the sheet: the cell under the pointer outlined, the block tinted, a hand
/// cursor and a tip saying a click edits it.
pub(crate) fn hover_cue(app: &mut SolveApp, ui: &egui::Ui, painter: &egui::Painter, to_screen: impl Fn(egui::Rect) -> egui::Rect, sheet: u64, point: Vec2) -> bool {
    let Some((name, rect, is_cell)) = cell_at(app, sheet, point) else { return false };
    let t = solidcraft_theme::Tokens::get();
    let outline = app
        .session
        .drawing("drawing.inspect")
        .ok()
        .and_then(|d| d.sheets.iter().find(|s| s.id == sheet).and_then(|s| s.title_block_outline().ok().flatten()))
        .map(|o| egui::Rect::from_min_max(egui::pos2(o.min.x as f32, o.min.y as f32), egui::pos2(o.max.x as f32, o.max.y as f32)));
    if let Some(o) = outline {
        painter.rect_filled(to_screen(o), 0.0, accent().gamma_multiply(0.06));
    }
    let r = to_screen(rect);
    if is_cell {
        painter.rect_filled(r, 2.0, accent().gamma_multiply(0.14));
        painter.rect_stroke(r, 2.0, egui::Stroke::new(1.5, accent()), egui::StrokeKind::Inside);
        // A small pencil in the cell's top right corner.
        let c = egui::pos2(r.right() - 9.0, r.top() + 9.0);
        let s = egui::Stroke::new(1.4, accent());
        painter.line_segment([c + egui::vec2(-5.0, 5.0), c + egui::vec2(3.0, -3.0)], s);
        painter.line_segment([c + egui::vec2(-5.0, 5.0), c + egui::vec2(-6.0, 6.5)], s);
    }
    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    let label = app
        .drawing_workspace
        .title_block_proto
        .as_ref()
        .and_then(|p| p.rows.iter().find(|r| r.name == name).map(|r| r.label.clone()))
        .unwrap_or_else(|| words(&name));
    let tip = if is_cell { format!("Click to edit {label}  ·  all title block properties in one window") } else { "Click to edit the title block properties".to_owned() };
    let at = r.left_top() + egui::vec2(0.0, -6.0);
    let galley = painter.layout_no_wrap(tip, egui::FontId::proportional(12.0), t.form_ink);
    let bg = egui::Rect::from_min_size(at - egui::vec2(0.0, galley.size().y + 8.0), galley.size() + egui::vec2(12.0, 8.0));
    painter.rect_filled(bg, 4.0, t.dialog_body);
    painter.rect_stroke(bg, 4.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    painter.galley(bg.min + egui::vec2(6.0, 4.0), galley, t.form_ink);
    let _ = name;
    true
}

/// The window, when open.
pub(crate) fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut proto) = app.drawing_workspace.title_block_proto.take() else { return };
    if proto.window != app.view_windows.current_window() {
        app.drawing_workspace.title_block_proto = Some(proto);
        return;
    }
    if !super::active(app) || app.session.open_drawing.is_none() {
        return;
    }
    let changed = !proto.steps().is_empty();
    let title = "Title Block Properties";
    let cards = match proto.layout {
        Layout::A => 2.2,
        Layout::B => 2.6,
        Layout::C => 2.6,
    } + if docked(&proto) { 1.1 } else { 0.0 };
    proto.editing_rect = None;
    // Round 4: the real UI only, look C with the pickers as dropdowns in the footer.
    proto.layout = Layout::C;
    proto.picker = Picker::A;
    proto.side = None;
    let proto = std::cell::RefCell::new(proto);
    let (closed, action) = ui_kit::Window::new(egui::Id::unique("sc_title_block_proto"), "drawing_edit_table", title)
        .fields()
        .cards(cards)
        .page_rows(22.0)
        .actions("OK", "Cancel", Some("Apply"))
        .apply_enabled(changed)
        .show_with_left(ctx, true, |ui| body(ui, &mut proto.borrow_mut()), |_| {});
    let mut proto = proto.into_inner();
    if closed || action == ui_kit::Action::Cancel {
        return;
    }
    if matches!(action, ui_kit::Action::Ok | ui_kit::Action::Apply) {
        let steps = proto.steps();
        match crate::params_dialog::run_as_one(app, &steps) {
            Ok(()) if action == ui_kit::Action::Ok => return,
            Ok(()) => {
                let (sel, layout, fmt, picker) = (proto.selected, proto.layout, std::mem::take(&mut proto.fmt), proto.picker);
                if let Some(mut fresh) = Proto::read(app, proto.sheet, layout) {
                    fresh.selected = sel;
                    fresh.fmt = fmt;
                    fresh.picker = picker;
                    proto = fresh;
                }
            }
            Err(error) => proto.error = Some(error),
        }
    }
    app.drawing_workspace.title_block_proto = Some(proto);
}

fn layout_switch(ui: &mut egui::Ui, proto: &mut Proto) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Prototype layout").small().weak());
        for (l, name) in [(Layout::A, "A  Grid"), (Layout::B, "B  List + editor"), (Layout::C, "C  Block picture")] {
            let r = ui.selectable_label(proto.layout == l, name);
            crate::scenario::publish_target(&format!("tbproto:layout:{l:?}"), r.rect);
            if r.clicked() {
                proto.layout = l;
                proto.focus = true;
            }
        }
    });
    ui.add_space(4.0);
}

/// Whether look C's docked panel is open beside the block picture.
fn docked(proto: &Proto) -> bool {
    proto.layout == Layout::C && proto.picker == Picker::C && proto.side.is_some()
}

fn body(ui: &mut egui::Ui, proto: &mut Proto) {
    match proto.layout {
        Layout::A => grid(ui, proto),
        Layout::B => list_and_editor(ui, proto),
        Layout::C if docked(proto) => {
            // The docked panel takes the window's right-hand column, the full height of the body,
            // so its list shows many rows; the window widens by the panel while it is open.
            let side_w = 280.0;
            ui.horizontal_top(|ui| {
                let left = (ui.available_width() - side_w - 8.0).max(240.0);
                ui.vertical(|ui| {
                    ui.set_width(left);
                    picture(ui, proto);
                    picker_switch(ui, proto);
                    format_bar(ui, proto);
                    ui.add_space(4.0);
                    editor(ui, proto);
                });
                ui.vertical(|ui| side_panel(ui, proto, side_w));
            });
        }
        Layout::C => {
            picture(ui, proto);
            ui.add_space(6.0);
            format_bar(ui, proto);
            ui.add_space(4.0);
            editor(ui, proto);
            // Design Info's tree ends here, above the footer's buttons.
            let bottom = ui.min_rect().bottom();
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("tbproto_editor_bottom"), bottom));
        }
    }
    if let Some(error) = &proto.error {
        ui_kit::text(ui, error, ui_kit::Text::Report("error", true));
    }
}

/// The value's text laid out as the field's format says, each token a tinted chip.
fn job(ui: &egui::Ui, text: &str, fmt: &Fmt, tokens: &[String], wrap: f32) -> egui::text::LayoutJob {
    let t = solidcraft_theme::Tokens::get();
    let size = (fmt.size_mm / 3.5 * 14.0).clamp(9.0, 28.0) * if fmt.sup || fmt.sub { 0.75 } else { 1.0 };
    let font = if fmt.bold { solidcraft_ui_kit::type_face::bold(size) } else { egui::FontId::proportional(size) };
    // The sheet's default ink is near-black; on the dark field it is shown in the field's own text colour.
    let colour = if fmt.colour == Fmt::default().colour { ui.visuals().text_color() } else { fmt.colour };
    let base = egui::text::TextFormat {
        font_id: font,
        color: colour,
        italics: fmt.italic,
        underline: if fmt.underline { egui::Stroke::new(1.0, colour) } else { egui::Stroke::NONE },
        strikethrough: if fmt.strike { egui::Stroke::new(1.0, colour) } else { egui::Stroke::NONE },
        valign: if fmt.sup { egui::Align::TOP } else if fmt.sub { egui::Align::BOTTOM } else { egui::Align::Center },
        line_height: Some(size * 1.25 * fmt.spacing),
        ..Default::default()
    };
    let token_fmt = egui::text::TextFormat { color: t.sketch_accent, background: t.sketch_accent.gamma_multiply(0.15), ..base.clone() };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap;
    job.halign = match fmt.align {
        Align::Left => egui::Align::LEFT,
        Align::Centre => egui::Align::Center,
        Align::Right => egui::Align::RIGHT,
    };
    let mut rest = text;
    while !rest.is_empty() {
        let next = tokens.iter().filter_map(|tk| rest.find(tk.as_str()).map(|i| (i, tk.len()))).min_by_key(|(i, _)| *i);
        match next {
            Some((i, len)) => {
                if i > 0 {
                    job.append(&rest[..i], 0.0, base.clone());
                }
                job.append(&rest[i..i + len], 0.0, token_fmt.clone());
                rest = &rest[i + len..];
            }
            None => {
                job.append(rest, 0.0, base.clone());
                break;
            }
        }
    }
    job
}

/// One value box: tokens shown as chips, the field's format applied, focus when asked.
fn value_box(ui: &mut egui::Ui, proto: &mut Proto, i: usize, multiline: bool, width: f32) -> egui::Response {
    let mut tokens = all_tokens(&proto.rows);
    tokens.extend(proto.links.iter().flat_map(|(_, items)| items).map(|(t, _)| t.clone()));
    let name = proto.rows[i].name.clone();
    let fmt = *proto.fmt.entry(name.clone()).or_default();
    let hint = match &proto.rows[i].kind {
        Kind::Property(p) => format!("({})", words(p)),
        _ => String::new(),
    };
    let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| {
        let job = job(ui, text.as_str(), &fmt, &tokens, if multiline { wrap } else { f32::INFINITY });
        ui.ctx().fonts_mut(|f| f.layout_job(job))
    };
    let id = egui::Id::unique(("tbproto_value", &name, multiline));
    let row = &mut proto.rows[i];
    let edit = if multiline {
        egui::TextEdit::multiline(&mut row.text).desired_rows(6)
    } else {
        egui::TextEdit::singleline(&mut row.text)
    };
    let response = ui.add_sized(
        [width, if multiline { 160.0 } else { 26.0 }],
        edit.id(id).hint_text(egui::RichText::new(hint).color(solidcraft_theme::Tokens::get().sketch_accent.gamma_multiply(0.7))).layouter(&mut layouter),
    );
    crate::scenario::publish_target(&format!("tbproto:value:{name}"), response.rect);
    if proto.focus && proto.selected == i {
        response.request_focus();
        response.scroll_to_me(Some(egui::Align::Center));
        if let Some(at) = proto.place_caret.take()
            && let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id)
        {
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(egui::text::CharIndex(at)))));
            state.store(ui.ctx(), id);
        }
        proto.focus = false;
    }
    if response.has_focus()
        && let Some(range) = egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range())
    {
        proto.caret = Some((i, range.primary.index.0));
    }
    if response.has_focus() || response.gained_focus() {
        proto.selected = i;
    }
    if proto.selected == i {
        // The bar follows the field only while the field can be seen.
        proto.editing_rect = ui.clip_rect().intersects(response.rect).then_some(response.rect);
    }
    response
}

/// The link chip of a row: linked (click to type over) or typed over (click to put the link back).
fn link_chip(ui: &mut egui::Ui, proto: &mut Proto, i: usize) {
    let t = solidcraft_theme::Tokens::get();
    let row = &proto.rows[i];
    match row.kind {
        Kind::Linked => {
            let linked = row.linked();
            let (text, tip) = if linked {
                ("⛓ linked", "This value comes from the model, the drawing or the sheet. Type over it to replace it with your own text.".to_owned())
            } else {
                ("↺ relink", format!("Typed over. Click to put the link back: {}", row.template))
            };
            let colour = if linked { t.sketch_accent } else { t.form_ink };
            let r = ui.add(egui::Button::new(egui::RichText::new(text).small().color(colour)).frame(!linked).min_size(egui::vec2(64.0, 22.0)));
            let name = row.name.clone();
            crate::scenario::publish_target(&format!("tbproto:link:{name}"), r.rect);
            if r.on_hover_text(tip).clicked() && !linked {
                let row = &mut proto.rows[i];
                row.text = row.template.clone();
            }
        }
        Kind::Property(_) => {
            ui.add_sized([64.0, 22.0], egui::Label::new(egui::RichText::new("property").small().weak())).on_hover_text("A drawing property: every sheet's block that reads it shows it.");
        }
        Kind::Typed => {
            ui.add_sized([64.0, 22.0], egui::Label::new(egui::RichText::new("text").small().weak()));
        }
    }
}

/// Put `token` into row `i` at its caret (else at the end), a space either side where needed,
/// and focus the box with the caret after it.
fn insert_token(proto: &mut Proto, i: usize, token: &str) {
    let at_char = proto.caret.filter(|(row, _)| *row == i).map(|(_, c)| c);
    let row = &mut proto.rows[i];
    let chars = row.text.chars().count();
    let at_char = at_char.unwrap_or(chars).min(chars);
    let at = row.text.char_indices().nth(at_char).map_or(row.text.len(), |(b, _)| b);
    let before = row.text[..at].chars().last();
    let after = row.text[at..].chars().next();
    let mut piece = String::new();
    if before.is_some_and(|c| !c.is_whitespace() && c != '/') {
        piece.push(' ');
    }
    piece.push_str(token);
    if after.is_some_and(|c| !c.is_whitespace() && c != '/') {
        piece.push(' ');
    }
    row.text.insert_str(at, &piece);
    proto.place_caret = Some(at_char + piece.chars().count());
    proto.caret = None;
    proto.focus = true;
    proto.selected = i;
}

/// The Link menu's items: the design's properties, the drawing's and sheet's fields, and the
/// design's parameters, each with its value now. Returns the token picked.
fn link_items(ui: &mut egui::Ui, links: &[(&'static str, Vec<(String, String)>)]) -> Option<String> {
    let t = solidcraft_theme::Tokens::get();
    let mut picked = None;
    ui.label(egui::RichText::new("Link to a value: it follows the design").small().weak());
    ui.add_space(2.0);
    // One column per group, side by side, so every group shows without scrolling past the others.
    ui.horizontal_top(|ui| {
        for (n, (group, items)) in links.iter().enumerate() {
            if n > 0 {
                ui.separator();
            }
            ui.vertical(|ui| {
                ui.set_width(190.0);
                ui.label(egui::RichText::new(*group).small().strong());
                if items.is_empty() {
                    ui.label(egui::RichText::new(if *group == "Parameters" { "This design has no parameters" } else { "None" }).small().weak());
                }
                egui::ScrollArea::vertical().id_salt(("tbproto_link_items", n)).max_height(300.0).show(ui, |ui| {
                    egui::Grid::new(("tbproto_link_grid", n)).num_columns(2).spacing(egui::vec2(8.0, 2.0)).show(ui, |ui| {
                        for (token, value) in items {
                            let r = ui.add(egui::Button::new(egui::RichText::new(token).color(t.sketch_accent)).frame(false));
                            ui.label(egui::RichText::new(if value.is_empty() { "—" } else { value.as_str() }).small().weak());
                            ui.end_row();
                            crate::scenario::publish_target(&format!("tbproto:linkitem:{token}"), r.rect);
                            if r.clicked() {
                                picked = Some(token.clone());
                                ui.close();
                            }
                        }
                    });
                });
            });
        }
    });
    picked
}

/// The Link button of row `i`: link the field to a design property, a drawing field or a parameter.
fn insert_menu(ui: &mut egui::Ui, proto: &mut Proto, i: usize) {
    let links = proto.links.clone();
    let r = ui.menu_button("🔗 Link", |ui| link_items(ui, &links));
    crate::scenario::publish_target(&format!("tbproto:linkbtn:{}", proto.rows[i].name), r.response.rect);
    r.response.on_hover_text("Link to a design property, a drawing field or a parameter, such as (Mass) or (length)");
    if let Some(Some(token)) = r.inner {
        insert_token(proto, i, &token);
    }
}

/// A: Property | Value | link, each value edited where it is.
fn grid(ui: &mut egui::Ui, proto: &mut Proto) {
    let t = solidcraft_theme::Tokens::get();
    let width = ui.available_width();
    let label_w = 150.0;
    let value_w = (width - label_w - 24.0).max(160.0);
    ui.horizontal(|ui| {
        ui.add_sized([label_w, 18.0], egui::Label::new(egui::RichText::new("Property").small().strong()));
        ui.add_sized([value_w, 18.0], egui::Label::new(egui::RichText::new("Value").small().strong()));
    });
    ui.separator();
    egui::ScrollArea::vertical().id_salt("tbproto_grid").max_height(if proto.layout == Layout::C { 250.0 } else { 440.0 }).show(ui, |ui| {
        for i in 0..proto.rows.len() {
            let selected = proto.selected == i;
            let frame = egui::Frame::new()
                .fill(if selected { accent().gamma_multiply(0.08) } else { egui::Color32::TRANSPARENT })
                .corner_radius(4.0)
                .inner_margin(egui::Margin::symmetric(4, 2));
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    let label = proto.rows[i].label.clone();
                    let l = ui.add_sized([label_w, 26.0], egui::Label::new(egui::RichText::new(label).color(t.form_ink)).sense(egui::Sense::click()));
                    if l.clicked() {
                        proto.selected = i;
                        proto.focus = true;
                    }
                    value_box(ui, proto, i, false, value_w);
                });
            });
        }
    });
}

/// B: the fields on the left, the selected one's full editor on the right.
fn list_and_editor(ui: &mut egui::Ui, proto: &mut Proto) {
    let t = solidcraft_theme::Tokens::get();
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(230.0);
            egui::ScrollArea::vertical().id_salt("tbproto_list").max_height(440.0).show(ui, |ui| {
                for i in 0..proto.rows.len() {
                    let row = &proto.rows[i];
                    let selected = proto.selected == i;
                    let preview = if row.text.is_empty() { "—".to_owned() } else { row.text.clone() };
                    let linked = row.linked();
                    let r = ui
                        .scope(|ui| {
                            let frame = egui::Frame::new()
                                .fill(if selected { accent().gamma_multiply(0.14) } else { egui::Color32::TRANSPARENT })
                                .corner_radius(4.0)
                                .inner_margin(egui::Margin::symmetric(6, 3));
                            frame
                                .show(ui, |ui| {
                                    ui.set_width(214.0);
                                    ui.label(egui::RichText::new(&row.label).color(t.form_ink));
                                    let c = if linked { t.sketch_accent } else { t.form_ink.gamma_multiply(0.7) };
                                    ui.label(egui::RichText::new(preview).small().color(c));
                                })
                                .response
                        })
                        .inner
                        .interact(egui::Sense::click());
                    crate::scenario::publish_target(&format!("tbproto:row:{}", proto.rows[i].name), r.rect);
                    if r.clicked() {
                        proto.selected = i;
                        proto.focus = true;
                    }
                }
            });
        });
        ui.separator();
        ui.vertical(|ui| {
            let i = proto.selected.min(proto.rows.len().saturating_sub(1));
            if proto.rows.is_empty() {
                return;
            }
            let row = proto.rows[i].clone();
            ui.label(egui::RichText::new(&row.label).size(16.0).strong().color(t.form_ink));
            let from = match &row.kind {
                Kind::Property(_) => "A drawing property",
                Kind::Linked => "Linked to the model, the drawing or the sheet",
                Kind::Typed => "Text",
            };
            ui.label(egui::RichText::new(from).small().weak());
            ui.add_space(40.0);
            let w = ui.available_width().max(260.0);
            value_box(ui, proto, i, true, w);
            ui.horizontal(|ui| {
                link_chip(ui, proto, i);
                insert_menu(ui, proto, i);
            });
            if row.kind == Kind::Linked {
                ui.label(egui::RichText::new(format!("On the sheet now: {}", if row.shown.is_empty() { "—" } else { &row.shown })).small().weak());
            }
        });
    });
}

/// C: a picture of the block: each cell where it is, its label and value; a click selects it.
fn picture(ui: &mut egui::Ui, proto: &mut Proto) {
    let t = solidcraft_theme::Tokens::get();
    let [x0, y0, x1, y1] = proto.outline;
    let w = ui.available_width();
    let scale = (w / (x1 - x0)).min(220.0 / (y1 - y0));
    let size = egui::vec2((x1 - x0) * scale, (y1 - y0) * scale);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, egui::Color32::WHITE);
    let to = |r: [f32; 4]| egui::Rect::from_min_max(egui::pos2(rect.left() + (r[0] - x0) * scale, rect.bottom() - (r[3] - y0) * scale), egui::pos2(rect.left() + (r[2] - x0) * scale, rect.bottom() - (r[1] - y0) * scale));
    let ink = egui::Color32::from_gray(30);
    let hover = response.hover_pos();
    let mut clicked = None;
    for (i, row) in proto.rows.iter().enumerate() {
        let Some(r) = row.rect else { continue };
        let cell = to(r);
        let selected = proto.selected == i;
        if selected {
            painter.rect_filled(cell, 0.0, accent().gamma_multiply(0.18));
        } else if hover.is_some_and(|p| cell.contains(p)) {
            painter.rect_filled(cell, 0.0, accent().gamma_multiply(0.08));
        }
        painter.rect_stroke(cell, 0.0, egui::Stroke::new(if selected { 2.0 } else { 0.7 }, if selected { accent() } else { ink }), egui::StrokeKind::Inside);
        painter.text(cell.left_top() + egui::vec2(3.0, 2.0), egui::Align2::LEFT_TOP, &row.label, egui::FontId::proportional(9.0), egui::Color32::from_gray(110));
        let linked = row.linked();
        let shown = if row.text.is_empty() { String::new() } else { row.text.clone() };
        let colour = if linked { t.sketch_accent } else { ink };
        painter.with_clip_rect(cell.shrink(2.0)).text(cell.left_bottom() + egui::vec2(3.0, -3.0), egui::Align2::LEFT_BOTTOM, shown, egui::FontId::proportional(12.0), colour);
        if response.clicked() && response.interact_pointer_pos().is_some_and(|p| cell.contains(p)) {
            clicked = Some(i);
        }
    }
    painter.rect_stroke(rect, 2.0, egui::Stroke::new(1.5, ink), egui::StrokeKind::Inside);
    crate::scenario::publish_rect("tbproto:picture", rect);
    if let Some(i) = clicked {
        proto.selected = i;
        proto.focus = true;
    }
    ui.label(egui::RichText::new("Click a cell to edit it. Green values are linked.").small().weak());
}

/// The #27221 format bar, docked in the window above the fields: it acts on the field being edited
/// (named at its start), wraps rather than leave the window, and holds the window's one Link button.
fn format_bar(ui: &mut egui::Ui, proto: &mut Proto) {
    let Some(row) = proto.rows.get(proto.selected) else { return };
    let (name, label) = (row.name.clone(), row.label.clone());
    let _ = &label;
    let mut fmt = *proto.fmt.entry(name.clone()).or_default();
    let links = proto.links.clone();
    let groups = proto.param_groups.clone();
    let mut picks = Picks { picker: proto.picker, filter_props: std::mem::take(&mut proto.filter_props), filter_params: std::mem::take(&mut proto.filter_params), side: proto.side };
    let selected = proto.selected;
    let t = solidcraft_theme::Tokens::get();
    let frame = egui::Frame::new().fill(t.form_ink.gamma_multiply(0.04)).stroke(egui::Stroke::new(1.0, t.border)).corner_radius(6.0).inner_margin(egui::Margin::symmetric(6, 4));
    let inner = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(2.0, 4.0);
            // Round 6: the arrows inside their value boxes. A: two rows, an always-on Design Info
            // search filling row 1's free width. B: one row, Design Info an icon.
            let picked: Option<Pick> = None;
            let _ = (&mut picks, &links, &groups);
            let one_row = r6() == 'B';
            let emphasis = |ui: &mut egui::Ui, fmt: &mut Fmt| {
                let mut bold = fmt.bold;
                let mut italic = fmt.italic;
                solidcraft_ui_kit::text_emphasis(ui, &mut bold, &mut italic, true, &solidcraft_ui_kit::EmphasisLabels { bold: "Bold", italic: "Italic", no_bold: "" });
                fmt.bold = bold;
                fmt.italic = italic;
                toggle(ui, &mut fmt.underline, Glyph::Underline, "Underline");
                toggle(ui, &mut fmt.strike, Glyph::Strike, "Strikethrough");
                if toggle(ui, &mut fmt.sup, Glyph::Sup, "Superscript") && fmt.sup {
                    fmt.sub = false;
                }
                if toggle(ui, &mut fmt.sub, Glyph::Sub, "Subscript") && fmt.sub {
                    fmt.sup = false;
                }
                sep(ui);
                ui.color_edit_button_srgba(&mut fmt.colour).on_hover_text("Text Colour");
                sep(ui);
                arrow_box(ui, "size", &mut fmt.size_mm, &[1.8, 2.5, 3.5, 5.0, 7.0, 10.0, 14.0, 20.0], 1.0..=20.0, 0.05, " mm", "", "Size", 82.0);
            };
            let paragraph = |ui: &mut egui::Ui, fmt: &mut Fmt| {
                let mut b = fmt.list == List::Bullet;
                if toggle(ui, &mut b, Glyph::Bullets, "Bulleted List") {
                    fmt.list = if b { List::Bullet } else { List::None };
                }
                let mut n = fmt.list == List::Number;
                if toggle(ui, &mut n, Glyph::Numbers, "Numbered List") {
                    fmt.list = if n { List::Number } else { List::None };
                }
                let mut off = false;
                if toggle(ui, &mut off, Glyph::Outdent, "Decrease Indent") {
                    fmt.indent = fmt.indent.saturating_sub(1);
                }
                let mut off = false;
                if toggle(ui, &mut off, Glyph::Indent, "Increase Indent") {
                    fmt.indent = (fmt.indent + 1).min(6);
                }
                sep(ui);
                arrow_box(ui, "spacing", &mut fmt.spacing, &[1.0, 1.15, 1.25, 1.5, 2.0, 2.5, 3.0], 0.8..=3.0, 0.01, "", "↕ ", "Line Spacing", 76.0);
                sep(ui);
                for (a, g, label) in [(Align::Left, Glyph::Left, "Align Left"), (Align::Centre, Glyph::Centre, "Align Centre"), (Align::Right, Glyph::Right, "Align Right")] {
                    let mut on = fmt.align == a;
                    if toggle(ui, &mut on, g, label) && on {
                        fmt.align = a;
                    }
                }
            };
            if one_row {
                ui.horizontal(|ui| {
                    emphasis(ui, &mut fmt);
                    sep(ui);
                    paragraph(ui, &mut fmt);
                    let tools_end = ui.min_rect().right();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // The room left between the last tool and the icon (the icon's own width
                        // taken out once): negative when the one row overlaps.
                        let icon = solidcraft_theme::Tokens::get().control_height;
                        let free = ui.available_rect_before_wrap().right() - tools_end - icon;
                        say_fit(ui, free);
                        design_icon(ui, proto);
                    });
                });
            } else {
                ui.horizontal(|ui| {
                    emphasis(ui, &mut fmt);
                    sep(ui);
                    let w = ui.available_width();
                    design_search(ui, proto, w);
                });
                ui.horizontal(|ui| paragraph(ui, &mut fmt));
            }
            picked
        })
        .inner
    });
    crate::scenario::publish_target("tbproto:format_bar", inner.response.rect);
    proto.fmt.insert(name, fmt);
    proto.filter_props = picks.filter_props;
    proto.filter_params = picks.filter_params;
    if picks.side != proto.side {
        proto.side = picks.side;
        proto.side_query.clear();
        proto.side_cursor = 0;
        proto.side_focus = picks.side.is_some();
    }
    match inner.inner {
        Some(Pick::Token(token)) => insert_token(proto, selected, &token),
        Some(Pick::Relink) => {
            let row = &mut proto.rows[selected];
            row.text = row.template.clone();
            proto.focus = true;
        }
        None => {}
    }
}

/// Round 6's layout: A (two rows, search always on) or B (one row, Design Info an icon).
fn r6() -> char {
    match std::env::var("SOLIDCRAFT_TB_R6").ok().as_deref() {
        Some("B") => 'B',
        _ => 'A',
    }
}

/// Publishes how much room one row B leaves before its Design Info icon (negative: it overlaps).
fn say_fit(ui: &egui::Ui, free: f32) {
    crate::scenario::publish_target("tbproto:fit", egui::Rect::from_min_size(egui::pos2(free, 0.0), egui::vec2(1.0, 1.0)));
    let _ = ui;
}

/// A number with typed input and a list of presets in ONE box: the number, then the arrow inside
/// the same frame, one hover and focus ring round both, and the list opening under the whole box
/// with the current value highlighted.
#[allow(clippy::too_many_arguments)]
fn arrow_box(ui: &mut egui::Ui, key: &str, value: &mut f32, presets: &[f32], range: std::ops::RangeInclusive<f32>, speed: f64, suffix: &str, prefix: &str, hover: &str, width: f32) {
    let t = solidcraft_theme::Tokens::get();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, t.control_height), egui::Sense::hover());
    let radius = ui_kit::CommandSearch::field_radius(0.0, false);
    ui.painter().rect_filled(rect, radius, t.input_fill());
    let arrow_w = 18.0;
    let number = egui::Rect::from_min_max(rect.min + egui::vec2(2.0, 1.0), egui::pos2(rect.right() - arrow_w, rect.bottom() - 1.0));
    let arrow_rect = egui::Rect::from_min_max(egui::pos2(rect.right() - arrow_w, rect.top()), rect.max);
    let open_id = egui::Id::new(("tbproto_value_open", key));
    // Open is egui's popup state, not a flag of our own: the window's Escape check (the Modal's
    // `any_popup_open`) then sees the list and leaves Escape to it. egui drops a popup not opened
    // again each frame, so the list opens it on every frame it shows.
    let popup_id = open_id.with("popup");
    let was_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let mut open = was_open;
    let decimals = if presets.iter().any(|p| (p * 10.0).fract().abs() > 1e-3) { 2 } else { 1 };
    // The number in a child of the box's own rect: a child leaves the row's cursor where the whole
    // box ends (a scope would move it back to the number's end, under the arrow).
    let mut inside = ui.new_child(egui::UiBuilder::new().id_salt(("tbproto_value_number", key)).max_rect(number).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let v = inside.visuals_mut();
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.bg_fill = egui::Color32::TRANSPARENT;
        w.weak_bg_fill = egui::Color32::TRANSPARENT;
        w.bg_stroke = egui::Stroke::NONE;
    }
    let field = inside.add_sized(number.size(), egui::DragValue::new(value).range(range).speed(speed).suffix(suffix).prefix(prefix).fixed_decimals(decimals)).on_hover_text(hover);
    let arrow = ui.interact(arrow_rect, open_id.with("arrow"), egui::Sense::click()).on_hover_text(format!("{hover} presets"));
    if arrow.clicked() {
        open = !open;
    }
    let hovered = ui.rect_contains_pointer(rect);
    let ring = if field.has_focus() || open || hovered { accent() } else { t.control_border };
    ui.painter().rect_stroke(rect, radius, egui::Stroke::new(1.0, ring), egui::StrokeKind::Inside);
    // The arrow: a chevron in the box's own ink.
    let c = arrow_rect.center();
    let ink = if arrow.hovered() || open { accent() } else { ui.visuals().text_color() };
    let pts = [c + egui::vec2(-4.0, -2.0), c + egui::vec2(0.0, 2.0), c + egui::vec2(4.0, -2.0)];
    ui.painter().add(egui::Shape::line(pts.to_vec(), egui::Stroke::new(1.5, ink)));
    crate::scenario::publish_target(&format!("tbproto:{key}:field"), rect);
    crate::scenario::publish_target(&format!("tbproto:{key}:list"), arrow_rect);
    if open {
        let scrolled = open_id.with("scrolled");
        let shown = egui::Area::new(open_id.with("list")).order(egui::Order::Foreground).fixed_pos(rect.left_bottom() + egui::vec2(0.0, 2.0)).show(ui.ctx(), |ui| {
            solidcraft_ui_kit::Menu::frame().show(ui, |ui| {
                ui.set_width(rect.width() - 12.0);
                // Tall enough for every preset: no row half shown.
                let rows = presets.len() as f32 * (22.0 + ui.spacing().item_spacing.y);
                egui::ScrollArea::vertical().id_salt(open_id.with("scroll")).max_height(rows.min(260.0)).show(ui, |ui| {
                    for p in presets {
                        let label = format!("{prefix}{}{suffix}", if decimals == 2 { format!("{p:.2}") } else { format!("{p:.1}") });
                        let on = (*value - *p).abs() < 1e-3;
                        let r = ui.add(egui::Button::selectable(on, label).min_size(egui::vec2(ui.available_width(), 22.0)));
                        if on && ui.ctx().data(|d| d.get_temp::<bool>(scrolled)).is_none() {
                            r.scroll_to_me(Some(egui::Align::Center));
                            ui.ctx().data_mut(|d| d.insert_temp(scrolled, true));
                        }
                        if r.clicked() {
                            *value = *p;
                            open = false;
                        }
                    }
                });
            });
        });
        crate::scenario::publish_target(&format!("tbproto:{key}:open_list"), shown.response.rect);
        let outside = ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !shown.response.rect.contains(p) && !rect.contains(p));
        // An open list takes Escape first, like the kit's popups: the window's footer reads Escape
        // after its body, and would otherwise close the whole window.
        let escape = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if outside || escape {
            open = false;
        }
    }
    // Closed by any route (a pick, Escape, a click outside, another list opening): the next open
    // scrolls to the current value again.
    if !open {
        ui.ctx().data_mut(|d| d.remove::<bool>(open_id.with("scrolled")));
    }
    if open {
        egui::Popup::open_id(ui.ctx(), popup_id);
    } else if was_open {
        egui::Popup::close_id(ui.ctx(), popup_id);
    }
}

/// Design Info's grouped tree, below `anchor` (its right edge on the anchor's), `width` wide, no
/// lower than `floor`. Returns the token picked and where the tree is.
fn info_tree(ui: &egui::Ui, proto: &Proto, query: &str, anchor: egui::Pos2, width: f32, floor: f32) -> (Option<String>, egui::Rect) {
    let id = egui::Id::new("tbproto_design_info");
    let groups = info_groups(proto, query);
    let mut picked = None;
    let shown = egui::Area::new(id.with("tree")).order(egui::Order::Foreground).pivot(egui::Align2::RIGHT_TOP).fixed_pos(anchor + egui::vec2(0.0, 4.0)).show(ui.ctx(), |ui| {
        solidcraft_ui_kit::Menu::frame().show(ui, |ui| {
            ui.set_width(width - 16.0);
            let total: usize = groups.iter().map(|(_, rows, _)| *rows).sum();
            ui.label(egui::RichText::new(format!("{} of {}", groups.iter().map(|(_, _, r)| r.len()).sum::<usize>(), total)).small().weak());
            let room = (floor - anchor.y - 44.0).max(80.0);
            egui::ScrollArea::vertical().id_salt(id.with("scroll")).max_height(room).show(ui, |ui| {
                for (group, _, rows) in groups.iter().filter(|(_, _, rows)| query.is_empty() || !rows.is_empty()) {
                    ui_kit::section_count(ui, ("tbproto_info_group", *group, query.is_empty()), group, !rows.is_empty(), Some(rows.len()), |ui| {
                        for (token, value) in rows {
                            let r = ui.add(egui::Button::selectable(false, row_label(token, value)).min_size(egui::vec2(ui.available_width(), 24.0)));
                            crate::scenario::publish_target(&format!("tbproto:info:{token}"), r.rect);
                            if r.clicked() {
                                picked = Some(token.clone());
                            }
                        }
                    });
                }
            });
        });
    });
    (picked, shown.response.rect)
}

/// The bottom the tree stays above: the editor's bottom edge, inside the window.
fn info_floor(ui: &egui::Ui) -> f32 {
    ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::new("tbproto_editor_bottom"))).unwrap_or(ui.clip_rect().bottom()).min(ui.clip_rect().bottom()) - 2.0
}

/// 6A: Design Info as a kit search field, always there, `width` wide (all the row's free width);
/// the tree drops from it while it is in use.
fn design_search(ui: &mut egui::Ui, proto: &mut Proto, width: f32) {
    let id = egui::Id::new("tbproto_design_info");
    let mut info: Info = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let floor = info_floor(ui);
    let search = ui.scope(|ui| {
        ui.set_width(width);
        ui_kit::search_field(ui, id.with("query"), &mut info.query, "Search design info…")
    }).inner;
    crate::scenario::publish_target("tbproto:info:search", search.rect);
    crate::scenario::publish_target("tbproto:info", search.rect);
    if search.gained_focus() || (search.has_focus() && search.changed()) {
        info.open = true;
    }
    // Open, Design Info takes Escape first and closes only itself (the window's footer reads Escape
    // after the body). Closed, Escape is the window's.
    let mut close = info.open && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if info.open {
        let (picked, tree) = info_tree(ui, proto, &info.query, search.rect.right_bottom(), search.rect.width().max(260.0), floor);
        if ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !search.rect.contains(p) && !tree.contains(p)) {
            close = true;
        }
        if let Some(token) = picked {
            let selected = proto.selected;
            insert_token(proto, selected, &token);
            close = true;
        }
    }
    if close {
        info.open = false;
        info.query.clear();
        search.surrender_focus();
    }
    ui.data_mut(|d| d.insert_temp(id, info));
}

/// 6B: Design Info as an icon (the magnifier, "Design Info" on hover): a click drops a search field
/// with the tree under it, below the row, so it covers no tool.
fn design_icon(ui: &mut egui::Ui, proto: &mut Proto) {
    let t = solidcraft_theme::Tokens::get();
    let id = egui::Id::new("tbproto_design_info");
    let mut info: Info = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let floor = info_floor(ui);
    let (slot, response) = ui.allocate_exact_size(egui::vec2(t.control_height, t.control_height), egui::Sense::click());
    let response = response.on_hover_text("Design Info");
    let radius = ui_kit::CommandSearch::field_radius(0.0, false);
    let lit = response.hovered() || info.open;
    ui.painter().rect(slot, radius, if lit { accent().gamma_multiply(0.12) } else { egui::Color32::TRANSPARENT }, egui::Stroke::new(1.0, if lit { accent() } else { egui::Color32::TRANSPARENT }), egui::StrokeKind::Inside);
    solidcraft_ui_kit::icons::paint_icon(ui.painter(), egui::Rect::from_center_size(slot.center(), egui::vec2(t.space_16, t.space_16)), "zoom", 1.0);
    crate::scenario::publish_target("tbproto:info", slot);
    if response.clicked() {
        info.open = !info.open;
        info.focus = info.open;
        info.query.clear();
    }
    if info.open {
        let w = 300.0;
        let field_at = slot.right_bottom() + egui::vec2(0.0, 4.0);
        let area = egui::Area::new(id.with("field")).order(egui::Order::Foreground).pivot(egui::Align2::RIGHT_TOP).fixed_pos(field_at).show(ui.ctx(), |ui| {
            ui.set_width(w);
            let search = ui_kit::search_field(ui, id.with("query"), &mut info.query, "Search design info…");
            crate::scenario::publish_target("tbproto:info:search", search.rect);
            if info.focus {
                search.request_focus();
                info.focus = false;
            }
            (search.rect, ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        });
        let (field_rect, esc) = area.inner;
        let (picked, tree) = info_tree(ui, proto, &info.query, field_rect.right_bottom(), w, floor);
        let outside = ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !field_rect.contains(p) && !tree.contains(p) && !slot.contains(p));
        let took = picked.is_some();
        if let Some(token) = picked {
            let selected = proto.selected;
            insert_token(proto, selected, &token);
        }
        if esc || outside || took {
            info.open = false;
            info.query.clear();
        }
    }
    ui.data_mut(|d| d.insert_temp(id, info));
}

/// Round 4: Design Properties and Parameters in the footer's left slot, beside Cancel/Apply/OK.
/// Each puts its pick at the caret of the field being edited.
fn footer_pickers(ui: &mut egui::Ui, proto: &mut Proto) {
    let links = proto.links.clone();
    let groups = proto.param_groups.clone();
    let mut picks = Picks { picker: proto.picker, filter_props: std::mem::take(&mut proto.filter_props), filter_params: std::mem::take(&mut proto.filter_params), side: proto.side };
    let picked = ui.horizontal(|ui| pickers(ui, &mut picks, &links, &groups)).inner;
    proto.filter_props = picks.filter_props;
    proto.filter_params = picks.filter_params;
    if let Some(token) = picked {
        let selected = proto.selected;
        insert_token(proto, selected, &token);
    }
}

/// A number with typed input and a scrollable list of presets, the current one highlighted:
/// the kit's drag-value field plus a combo arrow. One composition for size and line spacing.
#[allow(clippy::too_many_arguments)]
fn value_combo(ui: &mut egui::Ui, key: &str, value: &mut f32, presets: &[f32], range: std::ops::RangeInclusive<f32>, speed: f64, suffix: &str, prefix: &str, hover: &str) {
    let decimals = if presets.iter().any(|p| (p * 10.0).fract().abs() > 1e-3) { 2 } else { 1 };
    let field = ui.add(egui::DragValue::new(value).range(range).speed(speed).suffix(suffix).prefix(prefix).fixed_decimals(decimals)).on_hover_text(hover);
    crate::scenario::publish_target(&format!("tbproto:{key}:field"), field.rect);
    let combo = egui::ComboBox::from_id_salt(("tbproto_value_combo", key)).width(14.0).height(170.0).selected_text("").show_ui(ui, |ui| {
        ui.set_min_width(field.rect.width() + 20.0);
        for p in presets {
            let label = format!("{prefix}{}{suffix}", if decimals == 2 { format!("{p:.2}") } else { format!("{p:.1}") });
            let on = (*value - *p).abs() < 1e-3;
            let r = ui.selectable_label(on, label);
            if on && ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::new(("tbproto_combo_scrolled", key)))).is_none() {
                r.scroll_to_me(Some(egui::Align::Center));
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("tbproto_combo_scrolled", key)), true));
            }
            if r.clicked() {
                *value = *p;
            }
        }
    });
    if combo.inner.is_none() {
        ui.ctx().data_mut(|d| d.remove::<bool>(egui::Id::new(("tbproto_combo_scrolled", key))));
    }
    crate::scenario::publish_target(&format!("tbproto:{key}:list"), combo.response.rect);
    combo.response.on_hover_text(format!("{hover} presets"));
}

/// Design Info's open state, kept in egui memory.
#[derive(Clone, Default)]
struct Info {
    open: bool,
    query: String,
    focus: bool,
}

/// One Design Info button: small when closed (the kit's command-search magnifier and rounding),
/// it eases open into a search field drawn over its row, and a grouped tree drops from it as an
/// overlay. Nothing it draws when open takes layout room, so the window never grows.
/// `grow_left`: the field opens leftward from the button's right edge. `drop_up`: the tree opens
/// above the field (for the bottom row).
fn design_info(ui: &mut egui::Ui, proto: &mut Proto, free: f32) {
    let (grow_left, drop_up) = (true, false);
    let t = solidcraft_theme::Tokens::get();
    let id = egui::Id::new("tbproto_design_info");
    let mut info: Info = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let h = t.control_height;
    let closed_w = 118.0;
    // Open, the field never covers a tool: at most the free space left of the button.
    // `free` already holds the button's own width: the room from the last tool's gap to the row's end.
    let open_w = free.clamp(closed_w, 300.0);
    // The tree stays inside the window: no lower than the window body's bottom edge.
    let floor = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::new("tbproto_editor_bottom"))).unwrap_or(ui.clip_rect().bottom()).min(ui.clip_rect().bottom()) - 2.0;
    let progress = ui.ctx().animate_bool_with_time(id.with("anim"), info.open, 0.18);
    let (slot, response) = ui.allocate_exact_size(egui::vec2(closed_w, h), egui::Sense::click());
    crate::scenario::publish_target("tbproto:info", slot);
    if !info.open && progress <= 0.0 {
        let radius = ui_kit::CommandSearch::field_radius(0.0, false);
        let fill = if response.hovered() { accent().gamma_multiply(0.12) } else { t.input_fill() };
        ui.painter().rect(slot, radius, fill, egui::Stroke::new(1.0, if response.hovered() { accent() } else { t.control_border }), egui::StrokeKind::Inside);
        let icon = egui::Rect::from_center_size(slot.left_center() + egui::vec2(8.0 + t.space_16 / 2.0, 0.0), egui::vec2(t.space_16, t.space_16));
        solidcraft_ui_kit::icons::paint_icon(ui.painter(), icon, "zoom", 1.0);
        ui.painter().text(icon.right_center() + egui::vec2(6.0, 0.0), egui::Align2::LEFT_CENTER, "Design Info", egui::FontId::proportional(t.font_button), ui.visuals().text_color());
        if response.on_hover_text("Search design properties and parameters to insert at the cursor").clicked() {
            info.open = true;
            info.focus = true;
            info.query.clear();
        }
        ui.data_mut(|d| d.insert_temp(id, info));
        return;
    }
    let w = egui::lerp(closed_w..=open_w, progress);
    let field = if grow_left { egui::Rect::from_min_max(egui::pos2(slot.right() - w, slot.top()), slot.right_bottom()) } else { egui::Rect::from_min_size(slot.min, egui::vec2(w, h)) };
    let mut picked = None;
    let mut close = false;
    let area = egui::Area::new(id.with("field")).order(egui::Order::Foreground).fixed_pos(field.min).show(ui.ctx(), |ui| {
        ui.set_width(field.width());
        ui.set_max_width(field.width());
        let search = ui_kit::search_field(ui, id.with("query"), &mut info.query, "Design Info: search");
        crate::scenario::publish_target("tbproto:info:search", search.rect);
        if info.focus {
            search.request_focus();
            info.focus = false;
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            close = true;
        }
        search.rect
    });
    let field_rect = area.inner;
    // The tree, once the field is open: an overlay below the field (or above it in the bottom row).
    let mut tree_rect = egui::Rect::NOTHING;
    if progress >= 1.0 {
        let groups = info_groups(proto, &info.query);
        let (pivot, at) = if drop_up {
            (if grow_left { egui::Align2::RIGHT_BOTTOM } else { egui::Align2::LEFT_BOTTOM }, if grow_left { field_rect.right_top() } else { field_rect.left_top() } - egui::vec2(0.0, 4.0))
        } else {
            (if grow_left { egui::Align2::RIGHT_TOP } else { egui::Align2::LEFT_TOP }, if grow_left { field_rect.right_bottom() } else { field_rect.left_bottom() } + egui::vec2(0.0, 4.0))
        };
        let shown = egui::Area::new(id.with("tree")).order(egui::Order::Foreground).pivot(pivot).fixed_pos(at).show(ui.ctx(), |ui| {
            solidcraft_ui_kit::Menu::frame().show(ui, |ui| {
                ui.set_width((open_w - 16.0).max(200.0));
                let total: usize = groups.iter().map(|(_, rows, _)| *rows).sum();
                ui.label(egui::RichText::new(format!("{} of {}", groups.iter().map(|(_, _, r)| r.len()).sum::<usize>(), total)).small().weak());
                let room = (floor - at.y - 40.0).max(80.0);
                egui::ScrollArea::vertical().id_salt(id.with("scroll")).max_height(room).show(ui, |ui| {
                    // While searching, only the groups with matches show.
                    for (group, _, rows) in groups.iter().filter(|(_, _, rows)| info.query.is_empty() || !rows.is_empty()) {
                        let open_default = !rows.is_empty();
                        ui_kit::section_count(ui, ("tbproto_info_group", *group, info.query.is_empty()), group, open_default, Some(rows.len()), |ui| {
                            for (token, value) in rows {
                                let r = ui.add(egui::Button::selectable(false, row_label(token, value)).min_size(egui::vec2(ui.available_width(), 24.0)));
                                crate::scenario::publish_target(&format!("tbproto:info:{token}"), r.rect);
                                if r.clicked() {
                                    picked = Some(token.clone());
                                }
                            }
                        });
                    }
                });
            });
        });
        tree_rect = shown.response.rect;
    }
    // A click outside the field and the tree closes it.
    if ui.input(|i| i.pointer.any_pressed()) && let Some(p) = ui.input(|i| i.pointer.interact_pos()) && !field_rect.contains(p) && !tree_rect.contains(p) && !slot.contains(p) {
        close = true;
    }
    if let Some(token) = picked {
        let selected = proto.selected;
        insert_token(proto, selected, &token);
        close = true;
    }
    if close {
        info.open = false;
        info.query.clear();
    }
    ui.data_mut(|d| d.insert_temp(id, info));
}

/// Design Info's tree: each group, its full size and the rows matching the search.
fn info_groups(proto: &Proto, query: &str) -> Vec<(&'static str, usize, Vec<(String, String)>)> {
    let q = query.to_lowercase();
    let hit = |t: &str, v: &str| q.is_empty() || t.to_lowercase().contains(&q) || v.to_lowercase().contains(&q);
    let mut out: Vec<(&'static str, usize, Vec<(String, String)>)> =
        ["Design Properties", "Drawing and sheet", "Model", "Sketch", "Feature", "User"].iter().map(|g| (*g, 0, Vec::new())).collect();
    let mut push = |group: &str, t: &str, v: &str| {
        if let Some(slot) = out.iter_mut().find(|(g, _, _)| *g == group) {
            slot.1 += 1;
            if hit(t, v) {
                slot.2.push((t.to_owned(), v.to_owned()));
            }
        }
    };
    for (g, items) in &proto.links {
        if *g == "Parameters" {
            for (n, (t, v)) in items.iter().enumerate() {
                let group = match proto.param_groups.get(n).map(|(g, _)| *g) {
                    Some("Driven") => "Model",
                    Some("Sketch") => "Sketch",
                    Some("Feature") => "Feature",
                    _ => "User",
                };
                push(group, t, v);
            }
        } else {
            for (t, v) in items {
                push(if *g == "Design" { "Design Properties" } else { "Drawing and sheet" }, t, v);
            }
        }
    }
    out
}

/// What the bar's Link menu was used for.
enum Pick {
    Token(String),
    Relink,
}

#[derive(Clone, Copy)]
enum Glyph {
    Underline,
    Strike,
    Sup,
    Sub,
    Bullets,
    Numbers,
    Outdent,
    Indent,
    Left,
    Centre,
    Right,
}

fn sep(ui: &mut egui::Ui) {
    ui.add_space(3.0);
    let (r, _) = ui.allocate_exact_size(egui::vec2(1.0, 20.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 0.0, solidcraft_theme::Tokens::get().border);
    ui.add_space(3.0);
}

/// A 26 pt toggle with its icon painted in code (placeholder icons, prototype only).
fn toggle(ui: &mut egui::Ui, on: &mut bool, glyph: Glyph, label: &str) -> bool {
    let t = solidcraft_theme::Tokens::get();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::click());
    let p = ui.painter();
    if *on {
        p.rect_filled(rect, 5.0, accent().gamma_multiply(0.22));
    } else if response.hovered() {
        p.rect_filled(rect, 5.0, t.hover);
    }
    let ink = if *on { accent() } else { t.form_ink };
    let s = egui::Stroke::new(1.4, ink);
    let c = rect.center();
    let font = |size: f32| egui::FontId::proportional(size);
    match glyph {
        Glyph::Underline => {
            p.text(c - egui::vec2(0.0, 2.0), egui::Align2::CENTER_CENTER, "U", font(14.0), ink);
            p.line_segment([c + egui::vec2(-5.0, 7.0), c + egui::vec2(5.0, 7.0)], s);
        }
        Glyph::Strike => {
            p.text(c, egui::Align2::CENTER_CENTER, "S", font(14.0), ink);
            p.line_segment([c + egui::vec2(-6.0, 0.5), c + egui::vec2(6.0, 0.5)], s);
        }
        Glyph::Sup => {
            p.text(c + egui::vec2(-3.0, 2.0), egui::Align2::CENTER_CENTER, "x", font(14.0), ink);
            p.text(c + egui::vec2(5.0, -5.0), egui::Align2::CENTER_CENTER, "2", font(9.0), ink);
        }
        Glyph::Sub => {
            p.text(c + egui::vec2(-3.0, -1.0), egui::Align2::CENTER_CENTER, "x", font(14.0), ink);
            p.text(c + egui::vec2(5.0, 5.0), egui::Align2::CENTER_CENTER, "2", font(9.0), ink);
        }
        Glyph::Bullets | Glyph::Numbers => {
            for k in 0..3 {
                let y = c.y - 6.0 + k as f32 * 6.0;
                if matches!(glyph, Glyph::Bullets) {
                    p.circle_filled(egui::pos2(c.x - 6.0, y), 1.6, ink);
                } else {
                    p.text(egui::pos2(c.x - 6.0, y), egui::Align2::CENTER_CENTER, format!("{}", k + 1), font(8.0), ink);
                }
                p.line_segment([egui::pos2(c.x - 2.0, y), egui::pos2(c.x + 7.0, y)], s);
            }
        }
        Glyph::Outdent | Glyph::Indent => {
            for k in 0..4 {
                let y = c.y - 6.0 + k as f32 * 4.0;
                let x0 = if (1..3).contains(&k) { c.x - 1.0 } else { c.x - 7.0 };
                p.line_segment([egui::pos2(x0, y), egui::pos2(c.x + 7.0, y)], s);
            }
            let (a, b) = if matches!(glyph, Glyph::Indent) { (c.x - 7.0, c.x - 3.0) } else { (c.x - 3.0, c.x - 7.0) };
            p.line_segment([egui::pos2(a, c.y - 3.0), egui::pos2(b, c.y)], s);
            p.line_segment([egui::pos2(b, c.y), egui::pos2(a, c.y + 3.0)], s);
        }
        Glyph::Left | Glyph::Centre | Glyph::Right => {
            for (k, w) in [14.0_f32, 9.0, 14.0, 9.0].iter().enumerate() {
                let y = c.y - 6.0 + k as f32 * 4.0;
                let x0 = match glyph {
                    Glyph::Left => c.x - 7.0,
                    Glyph::Centre => c.x - w / 2.0,
                    _ => c.x + 7.0 - w,
                };
                p.line_segment([egui::pos2(x0, y), egui::pos2(x0 + w, y)], s);
            }
        }
    }
    let clicked = response.clicked();
    if clicked {
        *on = !*on;
    }
    let _ = response.on_hover_text(label);
    clicked
}

/// Round 3: which picker look the prototype shows.
fn picker_switch(ui: &mut egui::Ui, proto: &mut Proto) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Prototype picker").small().weak());
        for (p, name) in [(Picker::A, "A  Dropdown"), (Picker::B, "B  Grouped"), (Picker::C, "C  Docked panel")] {
            let r = ui.selectable_label(proto.picker == p, name);
            crate::scenario::publish_target(&format!("tbproto:picker:{p:?}"), r.rect);
            if r.clicked() {
                proto.picker = p;
                proto.side = None;
            }
        }
    });
}

/// Round 3: the selected cell's one editor, its name over it; the docked picker beside it (look C).
fn editor(ui: &mut egui::Ui, proto: &mut Proto) {
    let i = proto.selected.min(proto.rows.len().saturating_sub(1));
    let Some(row) = proto.rows.get(i) else { return };
    let (label, relink) = (row.label.clone(), (row.kind == Kind::Linked && !row.linked()).then(|| row.template.clone()));
    ui.horizontal_top(|ui| {
        let w = ui.available_width().max(200.0);
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&label).strong());
                if let Some(template) = &relink
                    && ui_kit::text_button(ui, &format!("Put the link back: {template}"), true).clicked()
                {
                    let row = &mut proto.rows[i];
                    row.text = row.template.clone();
                    proto.focus = true;
                }
            });
            value_box(ui, proto, i, true, w);
        });
    });
}

/// What the bar's pickers read and change while the bar is drawn.
struct Picks {
    picker: Picker,
    filter_props: String,
    filter_params: String,
    side: Option<Which>,
}

/// A list's rows: (group, token, value), the favourites first for Parameters.
fn picker_rows<'a>(which: Which, links: &'a [(&'static str, Vec<(String, String)>)], groups: &[(&'static str, bool)]) -> Vec<(&'static str, &'a str, &'a str)> {
    match which {
        Which::Props => links.iter().filter(|(g, _)| *g != "Parameters").flat_map(|(g, items)| items.iter().map(move |(t, v)| (*g, t.as_str(), v.as_str()))).collect(),
        Which::Params => {
            let items = links.iter().find(|(g, _)| *g == "Parameters").map(|(_, items)| items.as_slice()).unwrap_or_default();
            let mut rows: Vec<(&'static str, &str, &str)> = Vec::new();
            for (n, (t, v)) in items.iter().enumerate() {
                if groups.get(n).is_some_and(|(_, fav)| *fav) {
                    rows.push(("Favourites", t, v));
                }
            }
            rows.extend(items.iter().enumerate().map(|(n, (t, v))| (groups.get(n).map_or("User", |(g, _)| *g), t.as_str(), v.as_str())));
            rows
        }
    }
}

/// The row's words in a picker: its token and the value it reads now.
fn row_label(token: &str, value: &str) -> String {
    if value.is_empty() { token.to_owned() } else { format!("{token}  ·  {value}") }
}

/// The bar's two pickers, in the look the prototype shows. Returns the token picked.
fn pickers(ui: &mut egui::Ui, picks: &mut Picks, links: &[(&'static str, Vec<(String, String)>)], groups: &[(&'static str, bool)]) -> Option<String> {
    let mut picked = None;
    for (which, title, width) in [(Which::Props, "Design Properties", 150.0), (Which::Params, "Parameters", 120.0)] {
        let rows = picker_rows(which, links, groups);
        let handle = match which {
            Which::Props => "tbproto:props",
            Which::Params => "tbproto:params",
        };
        match picks.picker {
            // A: the kit's searchable dropdown, one filtered list, Up/Down and Enter.
            Picker::A => {
                let labels: Vec<String> = rows.iter().map(|(_, t, v)| row_label(t, v)).collect();
                let mut seen = std::collections::BTreeSet::new();
                let options: Vec<ui_kit::SearchOption<'_>> = rows
                    .iter()
                    .zip(&labels)
                    .filter(|((g, t, _), _)| *g != "Favourites" || seen.insert(*t))
                    .map(|((_, t, _), l)| ui_kit::SearchOption { value: t, label: l, handle: None })
                    .collect();
                let filter = match which {
                    Which::Props => &mut picks.filter_props,
                    Which::Params => &mut picks.filter_params,
                };
                let r = ui.allocate_ui(egui::vec2(width, 26.0), |ui| ui_kit::searchable_dropdown_fitting(ui, handle, title, filter, &options, None, true));
                crate::scenario::publish_target(handle, r.response.rect);
                picked = picked.or(r.inner);
            }
            // B: the kit's search picker, groups that fold under their headers.
            Picker::B => {
                let labels: Vec<String> = rows.iter().map(|(_, t, v)| row_label(t, v)).collect();
                let choices: Vec<ui_kit::SearchChoice<'_>> = rows
                    .iter()
                    .zip(&labels)
                    .map(|((g, t, v), l)| ui_kit::SearchChoice { value: t, label: l, tip: v, group: Some(g), aliases: &[], icon: None, disabled: None })
                    .collect();
                let (hint, open) = match which {
                    Which::Props => ("Search design properties", "Design"),
                    Which::Params => ("Search parameters", "User"),
                };
                let r = ui.allocate_ui(egui::vec2(width, 26.0), |ui| {
                    ui_kit::search_picker(
                        ui,
                        ui_kit::SearchPicker { id: handle, handles: handle, current: title, current_value: "", hint, choices: &choices, open_group: Some(open), heading: Some(title), ..Default::default() },
                    )
                });
                crate::scenario::publish_target(handle, r.response.rect);
                if let Some(ui_kit::Picked::Listed(t)) = r.inner.inner {
                    picked = Some(t);
                }
            }
            // C: a button that docks its panel in the window, beside the editor.
            Picker::C => {
                let open = picks.side == Some(which);
                let r = ui_kit::icon_label_action(ui, title, None, true, open);
                crate::scenario::publish_target(handle, r.rect);
                if r.clicked() {
                    picks.side = if open { None } else { Some(which) };
                }
            }
        }
    }
    picked
}

/// Look C: the panel docked beside the editor. The kit's panel header, search field, sections (a
/// count each) and name list; Up/Down move a highlight through the matches and Enter puts it in.
fn side_panel(ui: &mut egui::Ui, proto: &mut Proto, width: f32) {
    let Some(which) = proto.side else { return };
    let t = solidcraft_theme::Tokens::get();
    let links = proto.links.clone();
    let rows: Vec<(&'static str, String, String)> = picker_rows(which, &links, &proto.param_groups).into_iter().map(|(g, t, v)| (g, t.to_owned(), v.to_owned())).collect();
    let query = proto.side_query.to_lowercase();
    let matches: Vec<&(&'static str, String, String)> = rows.iter().filter(|(_, t, v)| query.is_empty() || t.to_lowercase().contains(&query) || v.to_lowercase().contains(&query)).collect();
    let (title, hint) = match which {
        Which::Props => ("Design Properties", "Search design properties"),
        Which::Params => ("Parameters", "Search parameters"),
    };
    let mut picked = None;
    let mut close = false;
    let frame = egui::Frame::new().fill(t.form_ink.gamma_multiply(0.03)).stroke(egui::Stroke::new(1.0, t.border)).corner_radius(6.0).inner_margin(egui::Margin::same(6));
    let shown = frame.show(ui, |ui| {
        ui.set_width(width - 12.0);
        ui.horizontal(|ui| {
            ui_kit::section_heading(ui, title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui_kit::text_button(ui, "Close", true).clicked() {
                    close = true;
                }
            });
        });
        let id = egui::Id::new(("tbproto_side_search", which));
        let search = ui_kit::search_field(ui, id, &mut proto.side_query, hint);
        crate::scenario::publish_target("tbproto:side:search", search.rect);
        if proto.side_focus {
            search.request_focus();
            proto.side_focus = false;
        }
        if search.changed() {
            proto.side_cursor = 0;
        }
        // Up/Down and Enter while the search has focus.
        let mut enter = false;
        if search.has_focus() || search.lost_focus() {
            ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                    proto.side_cursor = (proto.side_cursor + 1).min(matches.len().saturating_sub(1));
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                    proto.side_cursor = proto.side_cursor.saturating_sub(1);
                }
                enter = i.key_pressed(egui::Key::Enter);
            });
        }
        if enter && let Some((_, token, _)) = matches.get(proto.side_cursor) {
            picked = Some(token.clone());
        }
        ui.label(egui::RichText::new(format!("{} of {}", matches.len(), rows.len())).small().weak());
        let cursor = proto.side_cursor;
        egui::ScrollArea::vertical().id_salt(("tbproto_side_scroll", which)).max_height(400.0).auto_shrink([false, false]).show(ui, |ui| {
            let mut at = 0usize;
            let mut order: Vec<&'static str> = Vec::new();
            for (g, _, _) in &matches {
                if !order.contains(g) {
                    order.push(g);
                }
            }
            for group in order {
                let in_group: Vec<&&(&'static str, String, String)> = matches.iter().filter(|(g, _, _)| *g == group).collect();
                let start = at;
                at += in_group.len();
                ui_kit::section_count(ui, ("tbproto_side_group", which, group), group, true, Some(in_group.len()), |ui| {
                    let mut hot = None;
                    ui_kit::name_list(ui, &format!("tbproto_side_list_{group}"), &["Name", "Value"], "No matches", |list| {
                        for (k, (_, token, value)) in in_group.iter().map(|r| &***r).enumerate() {
                            let mut name = None;
                            let row = list.row(token, |row| {
                                name = Some(row.name(token));
                                row.cell(|ui| ui.label(egui::RichText::new(value).small().weak()));
                            });
                            let row = name.map_or(row.clone(), |n| row.union(n));
                            if start + k == cursor {
                                hot = Some(row.rect);
                                if !query.is_empty() || cursor > 0 {
                                    row.scroll_to_me(None);
                                }
                            }
                            crate::scenario::publish_target(&format!("tbproto:side:{token}"), row.rect);
                            if row.clicked() {
                                picked = Some(token.clone());
                            }
                        }
                    });
                    if let Some(rect) = hot {
                        ui.painter().rect_filled(rect, 3.0, accent().gamma_multiply(0.16));
                    }
                });
            }
        });
    });
    crate::scenario::publish_target("tbproto:side", shown.response.rect);
    if close {
        proto.side = None;
    }
    if let Some(token) = picked {
        let i = proto.selected;
        insert_token(proto, i, &token);
    }
}
