//! A drawing's views drawn off the window's thread (#4892 B7): working a view's lines out takes long
//! enough on a large design that the window must keep drawing meanwhile. Each view, and each
//! shaded picture's setup, is worked out on a worker from a copy of the session, and taken up only
//! when nothing it was asked from has changed (`drawing_scene::finish`). The drawing page calls
//! [`tick`] each frame. What the sheet lets go of meanwhile is dropped on a worker too.

use solidcraft_engine::drawing_scene::{self, Done};
#[cfg(not(target_arch = "wasm32"))]
use solidcraft_engine::let_go::LetGo;

use crate::SolveApp;

/// A view being drawn on a worker thread.
pub struct Drawing {
    /// The work, and how long the worker took over it.
    done: std::sync::mpsc::Receiver<(Done, std::time::Duration)>,
    /// The view being drawn (none: a picture's setup), and when it was asked for.
    view: Option<u64>,
    asked: web_time::Instant,
    /// A test holds its answer back ([`begin_held`]): waiting for it would never end.
    #[cfg(test)]
    held: bool,
}

/// One line in the log for each view drawn: how long its lines took to work out, how long they
/// then waited for the window to take them, and the two together. A view that takes long says
/// where the time went.
fn log_view(view: u64, worked: std::time::Duration, total: std::time::Duration) {
    let waited = total.saturating_sub(worked);
    log::info!(
        "drawing view {}: worked out in {:.3} s, waited {:.3} s for the window, {:.3} s in all",
        solidcraft_engine::doc::ids::encode(view),
        worked.as_secs_f64(),
        waited.as_secs_f64(),
        total.as_secs_f64()
    );
}

/// Whether no drawing view is being drawn on a worker thread. One a test holds back is not waited for.
pub fn idle(app: &SolveApp) -> bool {
    #[cfg(test)]
    if app.drawing_job.as_ref().is_some_and(|drawing| drawing.held) {
        return true;
    }
    app.drawing_job.is_none()
}

/// Drops `gone` on a worker: a large design's old bodies take long to free. Here when no thread starts.
#[cfg(not(target_arch = "wasm32"))]
fn free(gone: LetGo) {
    if !gone.is_empty() {
        // A refused thread drops what it was given.
        let _ = crate::worker::spawn("drawing cleanup", move || drop(gone));
    }
}

/// Takes up what a worker has done, then starts on the next view out of date or picture to set up,
/// and says whether any work is still waiting. In the browser, or when no thread can start, it does
/// that work here.
pub fn tick(app: &mut SolveApp) -> bool {
    if let Some(drawing) = &app.drawing_job {
        match drawing.done.try_recv() {
            Ok((done, worked)) => {
                if let Some(view) = drawing.view {
                    log_view(view, worked, drawing.asked.elapsed());
                }
                drawing_scene::finish(&mut app.session, done);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => return true,
            // The worker stopped without lines: the view is asked for again below.
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
        }
        app.drawing_job = None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let job = drawing_scene::begin(&mut app.session);
        free(drawing_scene::take_let_go(&mut app.session));
        // Nothing long waiting: the dimensions out of date are read here (they are quick), and a
        // picture set up draws its bands for a few milliseconds, as `step` does.
        let Some(job) = job else { return drawing_scene::step(&mut app.session) };
        let (tx, rx) = std::sync::mpsc::channel();
        let (view, asked) = (job.view(), web_time::Instant::now());
        let worker = std::thread::Builder::new().name("drawing view".into()).spawn(move || {
            let began = web_time::Instant::now();
            let done = job.run();
            let _ = tx.send((done, began.elapsed()));
        });
        if worker.is_ok() {
            app.drawing_job = Some(Drawing {
                done: rx,
                view,
                asked,
                #[cfg(test)]
                held: false,
            });
            return true;
        }
        // No thread to draw on: draw here, as before.
        drawing_scene::cancel(&mut app.session);
    }
    drawing_scene::step(&mut app.session)
}

/// Starts the next view's work as [`tick`] does, done only when what this returns is called: a test
/// then sees the window while that view is being drawn.
#[cfg(test)]
pub(crate) fn begin_held(app: &mut SolveApp) -> impl FnOnce() + use<> {
    let job = drawing_scene::begin(&mut app.session).unwrap();
    let (tx, done) = std::sync::mpsc::channel();
    app.drawing_job = Some(Drawing { done, view: job.view(), asked: web_time::Instant::now(), held: true });
    move || tx.send((job.run(), std::time::Duration::ZERO)).unwrap()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use solidcraft_engine::doc::drawing::view::{View, ViewKind, ViewPlace};
    use solidcraft_engine::doc::drawing_view::{ViewDirection, ViewOverrides};
    use solidcraft_engine::drawing_scene;
    use solidcraft_engine::geom::drawing_view::NamedView;
    use solidcraft_engine::let_go::LetGo;

    /// Sends the thread it is dropped on.
    struct Mark(std::sync::mpsc::Sender<std::thread::ThreadId>);

    impl Drop for Mark {
        fn drop(&mut self) {
            let _ = self.0.send(std::thread::current().id());
        }
    }

    /// What the sheet lets go of is dropped off the window's thread, and on it only when the operating
    /// system gives no other (#35960).
    #[test]
    fn what_is_let_go_of_is_dropped_on_a_worker() {
        let freed_on = |free: &dyn Fn(LetGo)| {
            let (tx, freed) = std::sync::mpsc::channel();
            let mut gone = LetGo::default();
            gone.hold([Mark(tx)]);
            free(gone);
            freed.recv_timeout(std::time::Duration::from_secs(10)).unwrap()
        };
        let window = std::thread::current().id();
        assert_ne!(freed_on(&super::free), window);
        assert_eq!(freed_on(&|gone| crate::worker::refused(|| super::free(gone))), window);
    }

    /// A section's line moved three times, each new cut drawn on a worker, then the drawing closed
    /// while a fourth is drawn: no tick leaves anything let go of behind (#35960).
    #[test]
    fn ticks_leave_nothing_let_go_of_behind() {
        let mut h = crate::scenario::Harness::new();
        h.app.run("solid.box", json!({"length": 100, "width": 80, "height": 20, "body_name": "Plate"})).unwrap();
        h.app.run("drawing.create", json!({})).unwrap();
        let front = h.app.run("drawing.view.base", json!({"sheet": "Sheet 1", "scale": "1:2", "position_mm": [140, 180]})).unwrap()["view"].clone();
        let line = |x: f64| json!({"kind": "full", "points": [[x, -10.0], [x, 30.0]], "arrows": "left"});
        let section = h.app.run("drawing.view.section", json!({"parent": front, "line": line(50.0)})).unwrap()["view"].clone();
        let sheet = h.app.session.drawing("test").unwrap().sheets[0].id;
        let tick = |h: &mut crate::scenario::Harness| {
            let more = super::tick(&mut h.app);
            assert!(drawing_scene::take_let_go(&mut h.app.session).is_empty(), "a tick has what was let go of dropped");
            std::thread::sleep(std::time::Duration::from_millis(1));
            more
        };
        let settle = |h: &mut crate::scenario::Harness| {
            drawing_scene::extract(&mut h.app.session, sheet).unwrap();
            assert!((0..10_000).any(|_| !tick(h)), "the sheet never settled");
        };
        settle(&mut h);
        let move_to = |h: &mut crate::scenario::Harness, x: f64| {
            h.app.run("drawing.view.edit", json!({"view": section, "set": {"line": line(x)}})).unwrap();
        };
        for x in [40.0, 45.0, 60.0] {
            move_to(&mut h, x);
            settle(&mut h);
        }
        move_to(&mut h, 65.0);
        drawing_scene::extract(&mut h.app.session, sheet).unwrap();
        assert!(tick(&mut h) && h.app.drawing_job.is_some());
        h.app.run("drawing.close", json!({})).unwrap();
        assert!((0..10_000).any(|_| !tick(&mut h)), "the closed drawing never settled");
        assert!(h.app.drawing_job.is_none());
    }

    /// Ticked until nothing is being drawn, the window ends at the sheet built at once, byte for
    /// byte, its dimension read too, with the design and its undo steps as they were.
    #[test]
    fn ticks_draw_the_sheet_beside_the_window() {
        let mut h = crate::scenario::Harness::new();
        h.app.run("solid.box", json!({"length": 100, "width": 80, "height": 20, "body_name": "Plate"})).unwrap();
        h.app.run("drawing.create", json!({})).unwrap();
        let mut d = (**h.app.session.drawing("test").unwrap()).clone();
        let mut ids = solidcraft_engine::doc::ids::IdSource::seeded(4892);
        let (sheet, source) = (d.sheets[0].id, d.sources[0].id);
        let mut front = 0;
        for (at, view) in [([120.0, 150.0], NamedView::Front), ([280.0, 150.0], NamedView::Right)] {
            let id = d.allocate_id(&mut ids).unwrap();
            if view == NamedView::Front {
                front = id;
            }
            let kind = ViewKind::Base { source, view: ViewDirection::Named(view) };
            d.add_views([Arc::new(View {
                id,
                sheet,
                kind,
                place: ViewPlace::At(at),
                settings: ViewOverrides { scale: Some("1:2".parse().unwrap()), ..ViewOverrides::default() },
                reference_shown_percent: 0.0,
                centre_marks: None,
                breaks: None,
                label: None,
                rotation: 0.0,
                name: String::new(),
            })]);
        }
        h.app.session.doc_mut().put_drawing(Arc::new(d));
        // The plate's top front edge, read once no view is waiting.
        let view = solidcraft_engine::doc::ids::encode(front);
        h.app.run("drawing.dimension.add", json!({"view": view, "kind": {"length": {"edge": [50, 0, 20]}}})).unwrap();
        let (doc, undo) = (h.app.session.doc.to_json(), h.app.session.undo.len());
        drawing_scene::extract(&mut h.app.session, sheet).unwrap();
        for _ in 0..10_000 {
            if !super::tick(&mut h.app) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let shown = drawing_scene::extract(&mut h.app.session, sheet).unwrap();
        let d = h.app.session.drawing("test").unwrap().clone();
        let built = drawing_scene::build(&h.app.session, &d, sheet).unwrap();
        assert!(shown.stale.is_empty() && shown.stale_dimensions.is_empty() && h.app.drawing_job.is_none());
        assert_eq!(serde_json::to_string(&*shown.scene).unwrap(), serde_json::to_string(&built.scene).unwrap());
        assert_eq!((h.app.session.doc.to_json(), h.app.session.undo.len()), (doc, undo));
    }
}
