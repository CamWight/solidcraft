//! A drawing's views drawn off the window's thread (#4892 B7): working a view's lines out takes long
//! enough on a large design that the window must keep drawing meanwhile. Each view, and each
//! shaded picture's setup, is worked out on a worker from a copy of the session, and taken up only
//! when nothing it was asked from has changed (`drawing_scene::finish`). The drawing page calls
//! [`tick`] each frame.

use solidcraft_engine::drawing_scene::{self, Done};

use crate::SolveApp;

/// A view being drawn on a worker thread.
pub struct Drawing {
    /// The work, and how long the worker took over it.
    done: std::sync::mpsc::Receiver<(Done, std::time::Duration)>,
    /// The view being drawn (none: a picture's setup), and when it was asked for.
    view: Option<u64>,
    asked: web_time::Instant,
}

/// One line in the log for each view drawn: how long its lines took to work out, how long they
/// then waited for the window to take them, and the two together. A view that takes long says
/// where the time went.
fn log_view(view: u64, worked: std::time::Duration, total: std::time::Duration) {
    crate::sheet_time::view(worked, total);
    let waited = total.saturating_sub(worked);
    log::info!(
        "drawing view {}: worked out in {:.3} s, waited {:.3} s for the window, {:.3} s in all",
        solidcraft_engine::doc::ids::encode(view),
        worked.as_secs_f64(),
        waited.as_secs_f64(),
        total.as_secs_f64()
    );
}

/// Whether no drawing view is being drawn on a worker thread.
pub fn idle(app: &SolveApp) -> bool {
    app.drawing_job.is_none()
}

/// What a sheet not finished yet waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waiting {
    Nothing,
    /// A worker, which asks for a frame when it is done.
    Worker,
    /// The window: its next frame does the next piece of the work, or starts a worker on it.
    Window,
}

impl Waiting {
    /// After a piece of work done here: the window goes on with the next one, if there is `more`.
    fn after_step(more: bool) -> Self {
        if more { Self::Window } else { Self::Nothing }
    }
}

/// Takes up what a worker has done, then starts on the next view out of date or picture to set up,
/// and says what the sheet still waits for. In the browser, or when no thread can start, it does
/// that work here.
pub fn tick(app: &mut SolveApp, ctx: &egui::Context) -> Waiting {
    if let Some(drawing) = &app.drawing_job {
        let answer = drawing.done.try_recv();
        if let Err(std::sync::mpsc::TryRecvError::Empty) = answer {
            return Waiting::Worker;
        }
        let (view, asked) = (drawing.view, drawing.asked);
        app.drawing_job = None;
        // The worker stopped without lines: the next frame asks for the view again.
        let Ok((done, worked)) = answer else { return Waiting::Window };
        if let Some(view) = view {
            log_view(view, worked, asked.elapsed());
        }
        drawing_scene::finish(&mut app.session, done);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Nothing long waiting: the dimensions out of date are read here (they are quick), and a
        // picture set up draws its bands for a few milliseconds, as `step` does.
        let Some(job) = drawing_scene::begin(&mut app.session) else {
            return Waiting::after_step(drawing_scene::step(&mut app.session));
        };
        app.drawing_job = beside(ctx, job.view(), move || job.run());
        if app.drawing_job.is_some() {
            return Waiting::Worker;
        }
        // No thread to draw on: draw here, as before.
        drawing_scene::cancel(&mut app.session);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = ctx;
    Waiting::after_step(drawing_scene::step(&mut app.session))
}

/// `work` for `view` on a worker, which asks for a frame when it ends, also when it panics. None when
/// no thread can start. It wakes the main window: the sheet's own may be drawn within its frame.
#[cfg(not(target_arch = "wasm32"))]
fn beside(ctx: &egui::Context, view: Option<u64>, work: impl FnOnce() -> Done + Send + 'static) -> Option<Drawing> {
    let (send, done) = std::sync::mpsc::channel();
    let (asked, ctx) = (web_time::Instant::now(), ctx.clone());
    let started = crate::worker::spawn("drawing view", move || {
        // Let go of last: when the window wakes, the answer is there or the channel closed.
        let _wake = (!crate::sheet_time::no_e2()).then(|| crate::worker::Wake::new(&ctx, egui::ViewportId::ROOT));
        let answer = send;
        let began = web_time::Instant::now();
        let done = work();
        let _ = answer.send((done, began.elapsed()));
    });
    started.is_ok().then_some(Drawing { done, view, asked })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use solidcraft_engine::doc::drawing::view::{View, ViewKind, ViewPlace};
    use solidcraft_engine::doc::drawing_view::{ViewDirection, ViewOverrides};
    use solidcraft_engine::drawing_scene;
    use solidcraft_engine::geom::drawing_view::NamedView;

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
            if super::tick(&mut h.app, &h.ctx) == super::Waiting::Nothing {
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

    /// A plate's drawing open in the window with its front view drawn, then two more views added that no
    /// frame has seen; the sheet, and how many frames two seconds at rest took before that.
    fn two_views_waiting() -> (crate::scenario::Harness, u64, usize) {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length": 100, "width": 80, "height": 20, "body_name": "Plate"})).unwrap();
        h.app.run("drawing.create", json!({})).unwrap();
        let base = |view: &str, at: [i32; 2]| json!({"sheet": "Sheet 1", "view": view, "scale": "1:2", "position_mm": at});
        h.app.run("drawing.view.base", base("front", [100, 180])).unwrap();
        crate::drawing_workspace::enter(&mut h.app, true).unwrap();
        h.settle();
        h.frames_at_rest(2.0, 0.016);
        let rest = h.frames_at_rest(2.0, 0.016);
        h.app.run("drawing.view.base", base("top", [100, 90])).unwrap();
        h.app.run("drawing.view.base", base("right", [250, 180])).unwrap();
        let sheet = h.app.session.drawing("test").unwrap().sheets[0].id;
        assert_eq!(drawing_scene::extract(&mut h.app.session, sheet).unwrap().stale.len(), 2);
        (h, sheet, rest)
    }

    /// Whether something beside the window asks it for a frame within ten seconds.
    fn woken(h: &crate::scenario::Harness) -> bool {
        (0..10_000).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(1));
            h.ctx.has_requested_repaint()
        })
    }

    /// While a worker is at a view the window draws no frames for it, however long it takes (#36447): it
    /// looked every 16 ms before. The worker's end asks for the frame that shows the view.
    #[test]
    fn a_worker_asks_for_the_frame_that_shows_its_view() {
        let (mut h, sheet, rest) = two_views_waiting();
        let job = drawing_scene::begin(&mut h.app.session).expect("a view to draw");
        let (release, held) = std::sync::mpsc::channel::<()>();
        h.app.drawing_job = super::beside(&h.ctx, job.view(), move || {
            let _ = held.recv();
            job.run()
        });
        let waiting = h.frames_at_rest(2.0, 0.016);
        assert!(waiting <= rest + 5, "{waiting} frames while the worker is at it, {rest} with nothing to draw");
        assert!(!h.ctx.has_requested_repaint(), "nothing asks for a frame yet");
        release.send(()).unwrap();
        assert!(woken(&h), "the worker's end asks for a frame");
        h.frame();
        assert_eq!(drawing_scene::extract(&mut h.app.session, sheet).unwrap().stale.len(), 1, "that frame takes the view");
        assert!(h.app.drawing_job.is_some(), "and starts on the next");
    }

    /// A worker that panics wakes the window too. That frame starts no other: the next one does, so a view
    /// whose worker panics each time is tried again no faster than the window's 16 ms.
    #[test]
    fn a_worker_that_panics_wakes_the_window_and_the_next_frame_tries_again() {
        let (mut h, sheet, _) = two_views_waiting();
        let job = drawing_scene::begin(&mut h.app.session).expect("a view to draw");
        h.frames_at_rest(1.0, 0.016);
        h.app.drawing_job = super::beside(&h.ctx, job.view(), || std::panic::resume_unwind(Box::new("a planted panic")));
        assert!(woken(&h), "its end asks for a frame");
        assert_eq!(super::tick(&mut h.app, &h.ctx), super::Waiting::Window);
        assert!(h.app.drawing_job.is_none(), "no other worker in the same frame");
        assert_eq!(super::tick(&mut h.app, &h.ctx), super::Waiting::Worker, "the next frame asks again");
        h.settle();
        assert!(drawing_scene::extract(&mut h.app.session, sheet).unwrap().stale.is_empty(), "every view is drawn");
    }

    /// When no thread can start, the window draws a view a frame and says after each that more is waiting.
    #[test]
    fn with_no_thread_to_start_the_window_draws_the_views_itself() {
        let (mut h, sheet, _) = two_views_waiting();
        let mut waiting = Vec::new();
        for _ in 0..50 {
            waiting.push(crate::worker::refused(|| super::tick(&mut h.app, &h.ctx)));
            assert!(h.app.drawing_job.is_none());
            if waiting.last() == Some(&super::Waiting::Nothing) {
                break;
            }
        }
        assert_eq!((waiting.first(), waiting.last()), (Some(&super::Waiting::Window), Some(&super::Waiting::Nothing)), "{waiting:?}");
        assert!(!waiting.contains(&super::Waiting::Worker));
        assert!(drawing_scene::extract(&mut h.app.session, sheet).unwrap().stale.is_empty());
    }
}
