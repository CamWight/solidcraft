//! Runtime projection of the design's sketch editor onto its owning view.
use crate::SolveApp;
use cad_values::{Plane, Seg2, Vec2, Vec3};
use solidcraft_engine::drawing_scene::sketch::PaperMap;
use solidcraft_engine::geom::prelude::*;
use solidcraft_engine::{ViewContext, ViewDescriptor};
use solidcraft_views::{SketchSession, ViewKind};

/// The view being painted now: a Sheet tile while its page draws, otherwise the active view.
fn painted(app: &SolveApp) -> u64 {
    app.viewport.compass_view.unwrap_or_else(|| app.docs.views.active().id)
}

pub(crate) fn active_sketch(app: &SolveApp) -> Option<u64> {
    (app.session.sketching_view == Some(painted(app))).then_some(app.session.active_sketch).flatten()
}

/// The sketch being edited, as the sketch tools draw on it, snap to it and read it back (#19046):
/// a model sketch as a world solved it, or a sheet's own sketch. One seam for both, so a tool
/// works on whichever is open without knowing which. Its fields are named as a model sketch's
/// solve names them.
#[derive(Clone)]
pub(crate) struct Edited<'w> {
    /// The plane the sketch's coordinates are on. A sheet's own sketch is in paper millimetres,
    /// the plane the page camera looks down on; a drawing view's sketch is on that paper through
    /// its view's map.
    pub(crate) plane: SketchPlane,
    pub(crate) sketch: Solved<'w>,
    /// The model sketch's feature id, which the view's sketch hits carry; None for a sheet's own.
    pub(crate) model: Option<u64>,
    /// The id the picker's hits on this sketch carry (`Hit::SketchCurve { sketch, .. }`): the model
    /// sketch's feature id, or the sheet's own sketch's id.
    pub(crate) id: u64,
}

/// A solved sketch: a model sketch's as its world holds it, or a sheet's own as its drawing stores
/// it (every edit of a sheet sketch writes back its solve, `edit_sheet_sketch`, so a frame never
/// solves it again).
#[derive(Clone)]
pub(crate) enum Solved<'w> {
    Model(&'w solidcraft_engine::sketch::Sketch),
    Sheet(std::sync::Arc<solidcraft_engine::doc::drawing::SheetSketch>),
}

impl std::ops::Deref for Solved<'_> {
    type Target = solidcraft_engine::sketch::Sketch;

    fn deref(&self) -> &Self::Target {
        match self {
            Solved::Model(sketch) => sketch,
            Solved::Sheet(record) => &record.sketch,
        }
    }
}

impl<'w> Edited<'w> {
    pub(crate) fn model_sketch(solved: &'w solidcraft_engine::doc::SolvedSketch) -> Self {
        Edited { plane: SketchPlane::on(solved.plane), sketch: Solved::Model(&solved.sketch), model: Some(solved.feature), id: solved.feature }
    }

    /// A sheet sketch on the paper: a sheet's own (`paper` None, it is in paper millimetres), or a
    /// drawing view's through the map `paper` its view is drawn with.
    fn sheet(record: std::sync::Arc<solidcraft_engine::doc::drawing::SheetSketch>, paper: Option<PaperMap>) -> Self {
        let id = record.id;
        Edited { plane: SketchPlane { plane: Plane::XY, paper }, sketch: Solved::Sheet(record), model: None, id }
    }
}

/// The plane the sketch being edited is drawn on, as the sketch tools see it (#19046): a model
/// sketch's plane, the paper for a sheet's own sketch, or the paper through the map a drawing
/// view's sketch is drawn with (the engine's `drawing_scene::sketch::paper_map`). It maps points
/// as a plane does, through that map when there is one, so a tool that reads and draws through it
/// works in the sketch's own coordinates whoever owns the sketch. It applies the map it is given
/// and works out none of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SketchPlane {
    /// The plane the camera sees the sketch on: the model sketch's, or the paper's.
    pub(crate) plane: Plane,
    /// A drawing view's sketch: its own coordinates to paper and back.
    paper: Option<PaperMap>,
}

impl SketchPlane {
    fn on(plane: Plane) -> Self {
        SketchPlane { plane, paper: None }
    }

    /// The point in space at sketch point `p`.
    pub(crate) fn to_world(&self, p: Vec2) -> Vec3 {
        self.plane.to_world(self.paper.map_or(p, |map| map.to_paper.apply(p)))
    }

    /// The sketch point under `p`, projected along the plane's normal.
    pub(crate) fn to_local(&self, p: Vec3) -> Vec2 {
        self.to_sketch(self.plane.to_local(p))
    }

    /// The sketch point at `on_plane`, a point in the plane's own coordinates.
    pub(crate) fn to_sketch(&self, on_plane: Vec2) -> Vec2 {
        self.paper.map_or(on_plane, |map| map.to_sketch.apply(on_plane))
    }

    /// Where the ray `o + t·dir` meets the plane, in space.
    pub(crate) fn intersect_ray(&self, o: Vec3, dir: Vec3) -> Option<Vec3> {
        self.plane.intersect_ray(o, dir)
    }

    /// The sketch's piece `piece` (in its own coordinates) where it lies on the plane.
    pub(crate) fn placed(&self, piece: Seg2) -> Seg2 {
        self.paper.map_or(piece, |map| piece.similar(&map.to_paper))
    }

    /// A length on the plane, as long in the sketch's own millimetres.
    pub(crate) fn sketch_length(&self, length: f64) -> f64 {
        self.paper.map_or(length, |map| length * map.to_sketch.scale())
    }

    /// The plane, when the sketch's coordinates are the plane's own (no view's map between them):
    /// for what only a plane answers, such as where a point cloud's sample projects onto it.
    pub(crate) fn unmapped(&self) -> Option<&Plane> {
        self.paper.is_none().then_some(&self.plane)
    }
}

/// A model sketch's plane, or any plane a sketch's coordinates are the plane's own on.
impl From<&Plane> for SketchPlane {
    fn from(plane: &Plane) -> Self {
        SketchPlane::on(*plane)
    }
}

impl From<&SketchPlane> for SketchPlane {
    fn from(plane: &SketchPlane) -> Self {
        *plane
    }
}

/// The sketch is drawn on exactly `plane`, through no view's map.
impl PartialEq<Plane> for SketchPlane {
    fn eq(&self, plane: &Plane) -> bool {
        self.paper.is_none() && self.plane == *plane
    }
}

/// The sketch being edited: the model sketch as `world` solved it, or the sheet sketch edited in
/// the Sheet view being painted ([`sheet_edited_here`]). A drawing view's sketch is None while its
/// view has no frame for its map to paper.
pub(crate) fn edited<'w>(app: &SolveApp, world: &'w solidcraft_engine::doc::ModelState) -> Option<Edited<'w>> {
    match app.session.active_sketch {
        Some(sketch) => world.sketch(sketch).map(Edited::model_sketch),
        None => sheet_edited_here(app),
    }
}

/// [`edited`], with a model sketch only in the view that edits it ([`active_sketch`]).
pub(crate) fn edited_here<'w>(app: &SolveApp, world: &'w solidcraft_engine::doc::ModelState) -> Option<Edited<'w>> {
    match app.session.active_sketch {
        Some(_) => active_sketch(app).and_then(|sketch| world.sketch(sketch)).map(Edited::model_sketch),
        None => sheet_edited_here(app),
    }
}

/// The sheet sketch edited in the view being painted, when no model sketch is, as the tools work
/// on it (#19046): a sheet's own sketch on the paper, or a drawing view's through the map its view
/// is drawn with. None for a view's sketch while its view has no frame to map it through
/// ([`on_paper_here`] still says it is edited here). The picker takes its points and curves from
/// it, as from a model sketch's solve.
pub(crate) fn sheet_edited_here(app: &SolveApp) -> Option<Edited<'static>> {
    if app.session.active_sketch.is_some() {
        return None;
    }
    // A sheet's own sketch is in paper millimetres already: the identity `paper_map` gives it.
    if let Some(own) = sheet_sketch_here(app) {
        return Some(Edited::sheet(own, None));
    }
    let record = sheet_record(app, painted(app))?;
    let drawing = app.session.active_sheet_sketch.as_ref()?.drawing;
    let map = solidcraft_engine::drawing_scene::sketch::paper_map(&app.session, drawing, record.id).ok()?;
    Some(Edited::sheet(record, Some(map)))
}

/// The id the picker's hits carry for the sketch [`edited`] finds: the model sketch's feature id,
/// or the sheet sketch's id while its Sheet view is painted. The pick tools tell the edited
/// sketch's own curves and points from anything else's by it.
pub(crate) fn edited_id(app: &SolveApp) -> Option<u64> {
    match app.session.active_sketch {
        Some(sketch) => Some(sketch),
        None => sheet_edited_here(app).map(|edited| edited.id),
    }
}

/// [`edited_id`], with a model sketch only in the view that edits it ([`active_sketch`]).
pub(crate) fn edited_id_here(app: &SolveApp) -> Option<u64> {
    match app.session.active_sketch {
        Some(_) => active_sketch(app),
        None => sheet_edited_here(app).map(|edited| edited.id),
    }
}

/// The sheet's own sketch edited in the view being painted.
pub(crate) fn sheet_sketch_here(app: &SolveApp) -> Option<std::sync::Arc<solidcraft_engine::doc::drawing::SheetSketch>> {
    sheet_record(app, painted(app)).filter(|record| matches!(record.owner, solidcraft_engine::doc::drawing::Owner::Sheet(_)))
}

/// Whether a sheet sketch, a sheet's own or a drawing view's, is edited in the view being painted:
/// the paper is what the tools work on there, whether or not a view's sketch can be mapped yet.
pub(crate) fn on_paper_here(app: &SolveApp) -> bool {
    sheet_record(app, painted(app)).is_some()
}

/// The sheet sketch edited in the Sheet view `view`.
fn sheet_record(app: &SolveApp, view: u64) -> Option<std::sync::Arc<solidcraft_engine::doc::drawing::SheetSketch>> {
    let entry = app.session.active_sheet_sketch.as_ref().filter(|entry| entry.view == Some(view))?;
    app.session.doc.drawing(entry.drawing)?.sheet_sketch(entry.sketch).cloned()
}

pub(crate) fn name(app: &SolveApp, view: u64) -> Option<String> {
    if app.session.active_sheet_sketch.as_ref().is_some_and(|entry| entry.view == Some(view)) {
        return sheet_record(app, view).map(|record| record.name.clone());
    }
    (app.session.sketching_view == Some(view))
        .then_some(app.session.active_sketch)
        .flatten()
        .and_then(|sketch| app.session.doc.feature(sketch).map(|feature| feature.name.clone()))
}

pub(crate) fn owner_label(app: &SolveApp, view: u64) -> Option<String> {
    use solidcraft_engine::doc::drawing::Owner;
    let entry = app.session.active_sheet_sketch.as_ref().filter(|entry| entry.view == Some(view))?;
    match entry.owner {
        Owner::Sheet(_) => Some(tr!(app, "sketch_sheet.on_sheet").to_string()),
        Owner::View(id) => {
            let drawing = app.session.doc.drawing(entry.drawing)?;
            let view = drawing.view(id)?;
            let number =
                drawing.views.iter().filter(|candidate| candidate.sheet == view.sheet).position(|candidate| candidate.id == id)?.saturating_add(1);
            let name = crate::drawing_workspace::browser::view_name(app, drawing, view, number);
            Some(tr!("sketch_sheet.on_view", view = &name))
        }
    }
}

pub(crate) fn sync(app: &mut SolveApp) -> Result<(), String> {
    let open: Vec<_> = crate::view_windows::layout_views(app)
        .into_iter()
        .map(|(window, view)| ViewDescriptor { id: view.id, kind: view.kind, window: u64::from(window), subject: view.subject.clone() })
        .collect();
    let focused = crate::view_windows::focused_view(app);
    let mut recent = vec![focused];
    recent.extend(app.session.view_context.recent().iter().copied().filter(|id| *id != focused && open.iter().any(|view| view.id == *id)));
    app.session.set_view_context(ViewContext::new(open, focused, recent)?)?;
    project(app);
    Ok(())
}

pub(crate) fn prepare_start(app: &mut SolveApp, explicit: Option<u64>) -> Result<u64, String> {
    sync(app)?;
    if explicit.is_none() && !app.session.view_context.descriptors().iter().any(|view| view.kind == ViewKind::Model) {
        if !app.docs.views.active().kind.can_tile() {
            return Err(tr!(app, "sketch_mode.model_card_unavailable").into());
        }
        let mut next = app.docs.views.clone();
        let previous = next.active().id;
        let id = next.open(ViewKind::Model, None, false);
        next.activate(previous);
        if !next.get(id).is_some_and(|view| view.kind == ViewKind::Model) {
            return Err(tr!(app, "sketch_mode.model_card_unavailable").into());
        }
        let placed = next.fill_empty(0, id) || next.show_beside(id, solidcraft_views::Edge::Right);
        let placed = placed || {
            let park = next
                .tiles()
                .filter(|tiles| tiles.len() >= solidcraft_views::MAX_TILES)
                .and_then(|tiles| tiles.views().into_iter().rev().find(|other| *other != previous && *other != solidcraft_views::EMPTY));
            park.is_some_and(|park| next.unshow(park) && next.show_beside(id, solidcraft_views::Edge::Right))
        };
        if !placed {
            return Err(tr!(app, "sketch_mode.model_card_unavailable").into());
        }
        crate::documents::change_views(app, |views| *views = next);
        sync(app)?;
    }
    app.session.view_context.resolve_sketch_target(explicit)
}

/// Lifecycle transitions do not participate in linked navigation. Once the user moves the
/// owner camera away from this target, normal camera linking resumes.
pub(crate) fn camera_transition(app: &mut SolveApp, source: u64, camera: solidcraft_viewport::Camera) -> bool {
    let painted = app.viewport.compass_view.unwrap_or_else(|| app.docs.views.active().id);
    if painted != source {
        return false;
    }
    let transition = app.sketch_camera_target.is_some_and(|target| target == camera || app.cam_anim.is_some_and(|animation| animation.to == target));
    if !transition {
        app.sketch_camera_target = None;
    }
    transition
}

pub(crate) fn before_close(app: &mut SolveApp, closing: &[u64]) -> bool {
    if !app.session.editing_view().is_some_and(|view| closing.contains(&view)) {
        return true;
    }
    let Some(view) = app.session.editing_view() else { return true };
    app.sketch_notices.dismiss(app.session.uid);
    app.stopped_sketch_refreshes.remove(&app.session.uid);
    let result = app.session.prepare_view_close(view).map_err(|error| error.to_string());
    consume_finishes(app);
    if let Err(error) = result {
        app.set_status(error, true);
        return false;
    }
    true
}

/// Passive painting updates presentation only; it never records focus or changes the MRU.
pub(crate) fn project(app: &mut SolveApp) {
    let sketch = app.session.active_sketch.or_else(|| app.session.active_sheet_sketch.as_ref().map(|entry| entry.sketch));
    let editing = app.session.editing_view().zip(sketch).map(|(view, sketch)| (view, SketchSession { sketch }));
    let local = editing.filter(|(id, _)| app.docs.views.window_of(*id).is_some());
    app.docs.views.set_editing(local);
    crate::view_windows::sync_sketch_editing(app, editing);
}

/// Prepare an independently authoring command before either JSON validation or a UI form.
/// The engine owns the transition; the UI consumes its event even when the new command fails.
pub(crate) fn prepare_edit(
    app: &mut SolveApp,
    command: &str,
    params: &serde_json::Value,
) -> Result<Option<solidcraft_engine::SketchFinishEvent>, String> {
    let starts = solidcraft_engine::find_command(command).is_some_and(|spec| app.session.command_starts_edit(spec, params));
    let applying_same_dialog = app.dialog.as_ref().is_some_and(|dialog| dialog.command() == Some(command));
    if !starts {
        return Ok(None);
    }
    app.stopped_sketch_refreshes.remove(&app.session.uid);
    // A Cancel Sketch still computing stays a cancel when another edit starts: the new edit must
    // not commit the sketch the person walked away from.
    if app.session.active_sketch.is_some() && app.deferred.as_ref().is_some_and(|deferred| deferred.command.0 == "sketch.cancel") {
        app.deferred = None;
        let _ = app.run("sketch.cancel", serde_json::json!({}));
    }
    let already_prepared = app.prepared_edit_starts.get(&app.session.uid).is_some_and(|id| id == command);
    let result = app.session.prepare_edit_start(command, params).map_err(|error| error.to_string());
    if result.is_ok() {
        if !already_prepared && !applying_same_dialog {
            app.sketch_notices.dismiss(app.session.uid);
        }
        app.prepared_edit_starts.remove(&app.session.uid);
        if applying_same_dialog {
            app.sketch_edit_sequences.insert(app.session.uid, app.session.edit_start_sequence());
        }
    }
    consume_finishes(app);
    result
}

/// Events from accepted workers and live commands share one FIFO. A refused scratch transaction
/// never reaches this session's queue, and draining twice can never restore a camera twice.
pub(crate) fn consume_finishes(app: &mut SolveApp) {
    if app.sketch_finish_processing {
        return;
    }
    app.sketch_finish_processing = true;
    let sequence = app.session.edit_start_sequence();
    if app.sketch_edit_sequences.insert(app.session.uid, sequence).is_some_and(|before| before != sequence) {
        app.sketch_notices.dismiss(app.session.uid);
        app.prepared_edit_starts.remove(&app.session.uid);
        app.start_after_roll = None;
        app.stopped_sketch_refreshes.remove(&app.session.uid);
    }
    while let Some(event) = app.session.take_sketch_finish_event() {
        if matches!(event.domain, solidcraft_engine::SketchDomain::Model) {
            app.sketch_closed_in(Some(event.sketch), event.view);
        } else {
            app.tool = None;
            crate::dim_view::cancel();
        }
        let window = event
            .view
            .and_then(|owner| crate::view_windows::layout_views(app).into_iter().find(|(_, view)| view.id == owner).map(|(window, _)| window))
            .unwrap_or_else(|| app.view_windows.current_window());
        let exists = match event.domain {
            solidcraft_engine::SketchDomain::Model => app.session.doc.feature(event.sketch).is_some(),
            solidcraft_engine::SketchDomain::Sheet { drawing, .. } => {
                app.session.doc.drawing(drawing).is_some_and(|drawing| drawing.sheet_sketch(event.sketch).is_some())
            }
        };
        if exists {
            app.sketch_notices.enqueue(app.session.uid, window, event);
        }
    }
    app.sketch_finish_processing = false;
    project(app);
    refresh_model(app);
}

pub(crate) fn show_notice(app: &mut SolveApp, ui: &egui::Ui) {
    let window = app.view_windows.current_window();
    if !app.sketch_notices.has_for(app.session.uid, window) {
        return;
    }
    // This overlay belongs to the window host, not whichever tile painted last.
    let t = solidcraft_theme::Tokens::get();
    let mut rect = crate::shell::bottom_readout_rect(app, ui.max_rect());
    // Reserve the shared bottom navigation row even when the last painted tile hides it.
    if app.preferences.navigation_bar.edge == crate::ui_kit::NavigationEdge::Bottom {
        rect.max.y -=
            crate::ui_kit::NavigationMetrics::for_size(app.preferences.navigation_bar.size).height() + crate::ui_kit::NAV_BOTTOM + t.space_8;
    }
    let free = rect.shrink(t.space_8);
    app.record_viewport_module(ui.ctx(), "notices");
    let obstacles = app.viewport.host_windows.as_deref().unwrap_or_default();
    if let Some(module) = app.ui_runtime.placement(app, "notices", None)
        && app.sketch_notices.show(ui, free, obstacles, (app.session.uid, window), &module, &app.ui_runtime.post())
    {
        app.apply_module_intents(ui.ctx());
    }
}

pub(crate) fn reopen_finished(app: &mut SolveApp, event: solidcraft_engine::SketchFinishEvent) {
    match event.domain {
        solidcraft_engine::SketchDomain::Model => {
            if !app
                .session
                .doc
                .feature(event.sketch)
                .is_some_and(|feature| matches!(feature.kind, solidcraft_engine::doc::FeatureKind::Sketch { .. }))
            {
                return;
            }
            let owner = event.view.filter(|id| crate::view_windows::layout_views(app).into_iter().any(|(_, view)| view.id == *id));
            if let Some(view) = owner
                && let Err(error) = crate::view_windows::focus_view(app, view, None)
            {
                app.set_status(error, true);
                return;
            }
            app.edit_sketch_at_view(event.sketch, None, owner);
        }
        solidcraft_engine::SketchDomain::Sheet { drawing, sheet } => {
            if !app.session.doc.drawing(drawing).is_some_and(|drawing| drawing.sheet_sketch(event.sketch).is_some()) {
                return;
            }
            let owner = event.view.filter(|id| {
                crate::view_windows::layout_views(app)
                    .into_iter()
                    .any(|(_, view)| view.id == *id && crate::sheet_views::resolve(app, view.subject.as_deref()) == Ok((drawing, sheet)))
            });
            if let Some(view) = owner
                && let Err(error) = crate::view_windows::focus_view(app, view, None)
            {
                app.set_status(error, true);
                return;
            }
            let result = if let Some(view) = owner {
                let descriptor = crate::view_windows::layout_views(app)
                    .into_iter()
                    .find(|(_, descriptor)| descriptor.id == view)
                    .map(|(_, descriptor)| descriptor.clone());
                descriptor.ok_or_else(|| tr!(app, "sketch_sheet.invalid_view").to_string()).and_then(|view| crate::sheet_views::bind(app, &view))
            } else {
                // The notice is already an exact drawing/sheet receiver. A closed host is
                // resolved by prepare_sheet_start; public drawing.open would create an unrelated view.
                app.session.open_drawing = Some(drawing);
                crate::drawing_sheet_page::select_sheet(app, sheet);
                Ok(())
            }
            .and_then(|()| {
                app.run("drawing.sketch.edit", serde_json::json!({"sketch":solidcraft_engine::doc::ids::encode(event.sketch),"view":owner}))
            });

            if let Err(error) = result {
                app.set_status(error, true);
            }
        }
    }
}

/// The sheet sketch a pick of `object` on a sheet opens: a sketch itself, or a fill its sketch. A
/// sketch of the sheet's format opens nothing: it is locked with the format
/// ([`solidcraft_engine::doc::drawing::Drawing::picks_sketch`]).
pub(crate) fn sketch_opened_by(drawing: &solidcraft_engine::doc::drawing::Drawing, object: u64) -> Option<u64> {
    drawing.picks_sketch(object).then(|| drawing.sheet_fill(object).map_or(object, |fill| fill.sketch))
}

/// Opens sheet sketch `sketch` for editing from the sheet (its double-click, menu entry and Browser
/// row), in Sheet view `view` when one hosts the page, else as `drawing.sketch.edit` chooses one.
/// A refusal is shown on the status line.
pub(crate) fn edit_sheet_sketch(app: &mut SolveApp, sketch: u64, view: Option<u64>) {
    let params = serde_json::json!({"sketch": solidcraft_engine::doc::ids::encode(sketch), "view": view});
    if let Err(error) = app.run("drawing.sketch.edit", params) {
        app.set_status(error, true);
    }
}

/// Cache-only work has no command authorization or editor/history side effects.
pub(crate) struct ModelRefresh {
    pub(crate) started: f64,
    pub(crate) progress: std::sync::Arc<solidcraft_engine::doc::progress::Progress>,
    done: std::sync::mpsc::Receiver<Result<solidcraft_engine::RefreshedSketchModel, String>>,
}

fn begin_refresh(
    session: &solidcraft_engine::Session,
    quality: solidcraft_engine::doc::display_quality::DisplayQuality,
) -> Result<ModelRefresh, String> {
    let ahead = session.ahead();
    let (tx, done) = std::sync::mpsc::channel();
    let progress = std::sync::Arc::new(solidcraft_engine::doc::progress::Progress::default());
    let watching = progress.clone();
    let compute = move || {
        let result = solidcraft_engine::doc::progress::watch(watching, || ahead.refresh_sketch_model(quality));
        let _ = tx.send(result.map_err(|error| error.to_string()));
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::Builder::new().name("sketch model".into()).spawn(compute).map_err(|error| error.to_string())?;
    #[cfg(target_arch = "wasm32")]
    compute();
    Ok(ModelRefresh { done, started: crate::now_ms(), progress })
}

/// The refresh's result if it comes within `wait`. In the browser the refresh ran on this
/// thread ([`begin_refresh`]), so its result is in already, and `recv_timeout` must not be used
/// there: it reads `std::time::Instant`, which panics on wasm32 (#24836).
fn receive_within<T>(done: &std::sync::mpsc::Receiver<T>, wait: std::time::Duration) -> Result<T, std::sync::mpsc::RecvTimeoutError> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = wait;
        done.try_recv().map_err(|error| match error {
            std::sync::mpsc::TryRecvError::Empty => std::sync::mpsc::RecvTimeoutError::Timeout,
            std::sync::mpsc::TryRecvError::Disconnected => std::sync::mpsc::RecvTimeoutError::Disconnected,
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    done.recv_timeout(wait)
}

/// A small global cap bounds native rebuild memory even with many open designs.
const MAX_REFRESHES: usize = 2;

pub(crate) fn refresh_model(app: &mut SolveApp) {
    // An opening feature editor evaluates the finished sketch itself; if it is cancelled or
    // refused, the design still needs the refresh and the next poll starts it.
    if !app.session.needs_sketch_finish_evaluation()
        || app.pending_feature_edit.is_some()
        || app.sketch_refreshes.contains_key(&app.session.uid)
        || app.stopped_sketch_refreshes.contains(&app.session.uid)
        || app.sketch_refreshes.len() >= MAX_REFRESHES
    {
        return;
    }
    let quality = solidcraft_engine::doc::display_quality::DisplayQuality::parse(&app.preferences.display_quality).unwrap_or_default();
    match begin_refresh(&app.session, quality) {
        Ok(job) => {
            let wait = app.apply_off_thread.unwrap_or(crate::dialogs::APPLY_AT_ONCE);
            if !wait.is_zero() {
                match receive_within(&job.done, wait) {
                    Ok(Ok(prepared)) => {
                        let _ = app.session.accept_refreshed_sketch_model(prepared);
                        return;
                    }
                    Ok(Err(error)) => {
                        app.set_status(error, true);
                        return;
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
            app.sketch_refreshes.insert(app.session.uid, job);
        }
        Err(error) => app.set_status(error, true),
    }
}

pub(crate) fn poll_refreshes(app: &mut SolveApp, ctx: &egui::Context) {
    let mut completed = Vec::new();
    for (uid, job) in &app.sketch_refreshes {
        match job.done.try_recv() {
            Ok(result) => completed.push((*uid, Some(result))),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => completed.push((*uid, None)),
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
    let mut finished_background = false;
    for (uid, result) in completed {
        let cancelled = app.sketch_refreshes.remove(&uid).is_some_and(|job| job.progress.is_cancelled());
        if cancelled {
            continue;
        }
        match result {
            // A feature editor opening meanwhile evaluates the finished sketch itself, against the
            // design as it was when it started: adopting the refresh first would change that design
            // under it, and the editor would refuse to open.
            Some(Ok(_)) if uid == app.session.uid && app.pending_feature_edit.is_some() => {}
            Some(Ok(prepared)) if uid == app.session.uid => {
                let _ = app.session.accept_refreshed_sketch_model(prepared);
            }
            Some(Ok(prepared)) => {
                if let Some(slot) = app.docs.background_slot_mut(uid)
                    && slot.session.accept_refreshed_sketch_model(prepared)
                {
                    finished_background = true;
                }
            }
            Some(Err(error)) if uid == app.session.uid => app.set_status(error, true),
            _ => {}
        }
    }
    refresh_model(app);
    let quality = solidcraft_engine::doc::display_quality::DisplayQuality::parse(&app.preferences.display_quality).unwrap_or_default();
    for session in app.docs.background() {
        if app.sketch_refreshes.len() >= MAX_REFRESHES {
            break;
        }
        if session.needs_sketch_finish_evaluation()
            && !app.sketch_refreshes.contains_key(&session.uid)
            && !app.stopped_sketch_refreshes.contains(&session.uid)
            && let Ok(job) = begin_refresh(session, quality)
        {
            app.sketch_refreshes.insert(session.uid, job);
        }
    }
    if finished_background {
        crate::documents::release_idle_background_forms(app);
    }
    if !app.sketch_refreshes.is_empty()
        || (app.session.needs_sketch_finish_evaluation() && !app.stopped_sketch_refreshes.contains(&app.session.uid))
        || app.docs.background().any(|session| session.needs_sketch_finish_evaluation() && !app.stopped_sketch_refreshes.contains(&session.uid))
    {
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
}

#[cfg(test)]
impl ModelRefresh {
    pub(crate) fn held() -> (Self, std::sync::mpsc::Sender<Result<solidcraft_engine::RefreshedSketchModel, String>>) {
        let (tx, done) = std::sync::mpsc::channel();
        (Self { done, started: crate::now_ms(), progress: Default::default() }, tx)
    }

    /// Wait for real worker completion, then leave its result for the normal polling path.
    pub(crate) fn completed(mut self) -> Self {
        let result = self.done.recv().unwrap();
        let (tx, done) = std::sync::mpsc::channel();
        tx.send(result).unwrap();
        self.done = done;
        self
    }
}

impl Drop for ModelRefresh {
    fn drop(&mut self) {
        self.progress.cancel();
    }
}

pub(crate) fn cancel_refresh(app: &mut SolveApp) {
    if let Some(job) = app.sketch_refreshes.get(&app.session.uid) {
        job.progress.cancel();
    }
    app.stopped_sketch_refreshes.insert(app.session.uid);
    app.start_after_roll = None;
    app.prepared_edit_starts.remove(&app.session.uid);
    app.session.cancel_prepared_edit_start();
}

pub(crate) fn prepare_sheet_start(app: &mut SolveApp, command: &str, params: &mut serde_json::Value) -> Result<u64, String> {
    let explicit = match params.get("view") {
        None | Some(serde_json::Value::Null) => None,
        Some(value) => Some(value.as_u64().ok_or_else(|| tr!(app, "sketch_sheet.invalid_view").to_string())?),
    };
    if let Some(view) = explicit {
        let descriptor = crate::view_windows::layout_views(app)
            .into_iter()
            .find(|(_, descriptor)| descriptor.id == view && descriptor.kind == ViewKind::Sheet)
            .map(|(_, descriptor)| descriptor.clone())
            .ok_or_else(|| tr!(app, "sketch_sheet.invalid_view").to_string())?;
        crate::sheet_views::bind(app, &descriptor)?;
    }
    let drawing = app.session.open_drawing.ok_or_else(|| tr!(app, "sketch_sheet.no_sheet").to_string())?;
    let record = app.session.doc.drawing(drawing).ok_or_else(|| tr!(app, "sketch_sheet.no_sheet").to_string())?;
    let decode = |key| params.get(key).and_then(serde_json::Value::as_str).and_then(solidcraft_engine::doc::ids::decode);
    let sheet = if command == "drawing.sketch.edit" {
        decode("sketch").and_then(|id| record.sheet_sketch(id)).and_then(|sketch| record.sketch_sheet(sketch))
    } else {
        decode("owner").and_then(|owner| {
            record.sheets.iter().any(|sheet| sheet.id == owner).then_some(owner).or_else(|| record.view(owner).map(|view| view.sheet))
        })
    }
    .ok_or_else(|| tr!(app, "sketch_sheet.no_sheet").to_string())?;
    let matches = |id| {
        app.session
            .view_context
            .descriptors()
            .iter()
            .find(|view| view.id == id && view.kind == ViewKind::Sheet)
            .is_some_and(|view| crate::sheet_views::resolve(app, view.subject.as_deref()) == Ok((drawing, sheet)))
    };
    let target = if let Some(view) = explicit {
        if !matches(view) {
            return Err(tr!(app, "sketch_sheet.invalid_view").into());
        }
        Some(view)
    } else {
        std::iter::once(app.session.view_context.focused())
            .chain(app.session.view_context.recent().iter().copied())
            .chain(app.session.view_context.descriptors().iter().map(|view| view.id))
            .find(|view| matches(*view))
    };
    let target = match target {
        Some(view) => view,
        None => crate::sheet_views::open_beside(app, drawing, sheet)?,
    };
    let descriptor = crate::view_windows::layout_views(app)
        .into_iter()
        .find(|(_, descriptor)| descriptor.id == target && descriptor.kind == ViewKind::Sheet)
        .map(|(_, descriptor)| descriptor.clone())
        .ok_or_else(|| tr!(app, "sketch_sheet.invalid_view").to_string())?;
    crate::sheet_views::bind(app, &descriptor)?;
    if let Some(params) = params.as_object_mut() {
        params.insert("view".into(), serde_json::json!(target));
    }
    Ok(target)
}

/// Generic entry for the existing Sheet Sketch ribbon slot; pointer sketch authoring stays in its frontend.
pub(crate) fn start_sheet(app: &mut SolveApp) -> Result<(), String> {
    sync(app)?;
    let focused = crate::view_windows::focused_view(app);
    let view = crate::view_windows::layout_views(app)
        .into_iter()
        .find(|(_, view)| view.id == focused)
        .map(|(_, view)| view.clone())
        .filter(|view| view.kind == ViewKind::Sheet)
        .ok_or_else(|| tr!(app, "sketch_sheet.no_sheet").to_string())?;
    let (drawing, sheet) = crate::sheet_views::resolve(app, view.subject.as_deref())?;
    crate::sheet_views::bind(app, &view)?;
    let record = app.session.doc.drawing(drawing).ok_or_else(|| tr!(app, "sketch_sheet.no_sheet").to_string())?;
    let selected = crate::drawing_sheet_page::selected_drawing_view(app).filter(|view| record.view(*view).is_some_and(|view| view.sheet == sheet));
    let owner = selected
        .or_else(|| {
            app.session.selection.iter().find_map(|item| match item {
                solidcraft_engine::Sel::Drawing { drawing: selected, object } if *selected == drawing => {
                    record.view(*object).filter(|view| view.sheet == sheet).map(|view| view.id)
                }
                _ => None,
            })
        })
        .unwrap_or(sheet);
    app.run("drawing.sketch.create", serde_json::json!({"owner":solidcraft_engine::doc::ids::encode(owner),"view":focused}))?;
    Ok(())
}
