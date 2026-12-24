//! The still sheet's ink made on a worker thread (#38658). A sheet of tens of thousands of lines takes many
//! frames to stroke, tessellate and draw into the GPU's picture, so once a zoom or a pan rests that is done
//! here while the window goes on showing the last picture, stretched or up to half a pixel off. The frame
//! after it is done shows the sharp one in its place.
//!
//! [`Beside`] is the window's end: at most one thread works for a sheet at a time. A job no longer wanted
//! (the sheet zoomed on, changed, or closed) is told to stop, its answer is dropped, and the next job starts
//! once its thread has ended; nothing waits in a line. The thread holds the marks and the maker it draws
//! with, never a lock the window's thread waits for. Where no thread can be started, [`Beside::ask`] says so
//! and the window makes the ink itself, as it does in a browser, which has no threads and no GPU pictures.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::Rect;
use solidcraft_engine::geom::paper::Scene;

use super::{
    InkKey, InkPicture, KeptInk, Marks, OnScreen, PictureTexture, holds, in_pixels, meshes_of, picture_area, picture_windows, set_ideal_pen,
};
use crate::gpu::mesh_picture::{DrawnPicture, MeshPictures};

/// The window's end of the sheet's worker ([`Marks::beside`]).
#[derive(Default)]
pub(super) struct Beside {
    running: Option<Running>,
    /// The last ink no worker could make, and how fine its curves were to be: the window makes it.
    refused: Option<(InkKey, f64)>,
}

/// A job on its thread. Let go of, it is told to stop.
struct Running {
    key: InkKey,
    tolerance: f64,
    /// When it was asked for, by the window's clock.
    asked: f64,
    stop: Arc<AtomicBool>,
    done: Receiver<Option<Drawn>>,
}

impl Running {
    /// Whether what it makes is the sheet as `key` asks for it now, but for its place within a pixel, which a
    /// pan may have changed meanwhile and [`super::PHASE_REST`] sees to.
    fn serves(&self, key: &InkKey, tolerance: f64) -> bool {
        self.tolerance == tolerance && !self.stop.load(Ordering::Relaxed) && same_but_place(&self.key, key)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// What a job made: the sheet's ink, the picture of it, and its marks when the job cut its curves anew.
struct Drawn {
    ink: KeptInk,
    picture: Option<([i32; 2], [usize; 2], DrawnPicture)>,
    marks: Option<Marks>,
}

/// What the thread needs of the window's frame.
struct Job {
    /// The sheet's marks as they are, their geometry shared.
    marks: Marks,
    /// The sheet to cut into marks first, when the zoom asks for finer or coarser curves than `marks` has.
    scene: Option<Arc<Scene>>,
    tolerance: f64,
    key: InkKey,
    at: OnScreen,
    clip: Rect,
    max_side: usize,
    gpu: MeshPictures,
}

/// Asks the window it was made in for a frame when the thread ends, whether or not the job came to its end.
struct Wake {
    ctx: egui::Context,
    window: egui::ViewportId,
}

impl Drop for Wake {
    fn drop(&mut self) {
        self.ctx.request_repaint_of(self.window);
    }
}

impl Beside {
    /// Whether a worker makes `key`'s ink of `marks`, at the fineness they are wanted at, for the sheet at
    /// `at` in `painter`'s clip: one is asked for unless one is at it. While the last job ends, none starts;
    /// its end asks for the frame that asks again. False when no worker can: the window makes it.
    pub(super) fn ask(&mut self, marks: &Marks, painter: &egui::Painter, at: &OnScreen, key: &InkKey, gpu: &MeshPictures) -> bool {
        self.keep_only(key, marks.wanted);
        if self.refuses(key, marks.wanted) {
            return false;
        }
        if self.running.is_some() {
            return true;
        }
        let cut_anew = marks.tolerance != marks.wanted;
        let scene = marks.source.clone().filter(|_| cut_anew);
        if cut_anew && scene.is_none() {
            return false;
        }
        let ctx = painter.ctx();
        let (asked, max_side) = ctx.input(|i| (i.time, i.max_texture_side));
        let job = Job {
            marks: marks.shared(),
            scene,
            tolerance: marks.wanted,
            key: key.clone(),
            at: *at,
            clip: painter.clip_rect(),
            max_side,
            gpu: gpu.clone(),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let (send, done) = channel();
        let (theirs, wake) = (Arc::clone(&stop), Wake { ctx: ctx.clone(), window: ctx.viewport_id() });
        let started = crate::worker::spawn("sheet ink", move || {
            // Let go of last, a panic included: when the window wakes, the answer is there or the channel closed.
            let _wake = wake;
            let answer = send;
            let _ = answer.send(job.run(&theirs));
        });
        if started.is_err() {
            self.refused = Some((key.clone(), marks.wanted));
            return false;
        }
        self.running = Some(Running { key: key.clone(), tolerance: marks.wanted, asked, stop, done });
        true
    }

    /// Whether no worker could make `key`'s ink at `tolerance`.
    pub(super) fn refuses(&self, key: &InkKey, tolerance: f64) -> bool {
        self.refused.as_ref().is_some_and(|(refused, at)| *at == tolerance && same_but_place(refused, key))
    }

    /// The ink a worker has made for `key` at `tolerance`, to show at `at` in `painter`'s clip, and its marks
    /// when their curves were cut anew. None while there is none, and when its picture doesn't hold what the
    /// clip shows now, as after a pan: a new one is asked for.
    pub(super) fn take(
        &mut self,
        painter: &egui::Painter,
        at: &OnScreen,
        key: &InkKey,
        tolerance: f64,
        gpu: &MeshPictures,
    ) -> Option<(KeptInk, Option<Marks>)> {
        self.keep_only(key, tolerance);
        let running = self.running.as_ref().filter(|running| running.serves(key, tolerance))?;
        let answer = match running.done.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Ok(answer) => answer,
            // The thread ended without one: it panicked.
            Err(TryRecvError::Disconnected) => None,
        };
        let (made_for, asked) = (running.key.clone(), running.asked);
        self.running = None;
        let Some(Drawn { mut ink, picture, marks }) = answer else {
            self.refused = Some((made_for, tolerance));
            return None;
        };
        let (now, max_side) = painter.ctx().input(|i| (i.time, i.max_texture_side));
        log::debug!("sheet ink: taken {:.0} ms after it was asked for", (now - asked) * 1e3);
        let ppp = f32::from_bits(key.ppp);
        if let (Some((origin, size, _)), Some(bounds)) = (&picture, ink.bounds()) {
            let clip = painter.clip_rect().translate(-ink.way(at, ppp));
            let needed = picture_windows(bounds, clip, ppp, max_side).map(|(needed, _)| needed);
            if bounds.intersect(clip).is_positive() && needed.is_none_or(|needed| !holds(*origin, *size, needed)) {
                return None;
            }
        }
        ink.picture = picture.and_then(|(origin, size, drawn)| Some(InkPicture { origin, size, texture: PictureTexture::Gpu(gpu.take(drawn)?) }));
        ink.first_shown(at, now, painter.clip_rect().size());
        Some((ink, marks))
    }

    /// Tells the running job to stop unless it makes `key`'s ink at `tolerance`, and lets go of one told to
    /// stop that has ended.
    fn keep_only(&mut self, key: &InkKey, tolerance: f64) {
        if self.running.as_ref().is_some_and(|running| !running.serves(key, tolerance)) {
            self.stop();
        }
    }

    /// Tells the running job to stop. Its answer is never shown.
    pub(super) fn stop(&mut self) {
        let Some(running) = &self.running else { return };
        running.stop.store(true, Ordering::Relaxed);
        let ended = !matches!(running.done.try_recv(), Err(TryRecvError::Empty));
        if ended {
            self.running = None;
        }
    }

    /// The window's end for the marks that come after these: the job told to stop goes over, so the next one
    /// still waits for its thread.
    pub(super) fn handed_on(&mut self) -> Beside {
        self.stop();
        Beside { running: self.running.take(), refused: None }
    }

    /// Waits for the running job's answer, and leaves it to be taken.
    #[cfg(test)]
    pub(super) fn wait(&mut self) {
        if let Some(running) = &mut self.running {
            let (send, done) = channel();
            if let Ok(answer) = running.done.recv() {
                let _ = send.send(answer);
            }
            running.done = done;
        }
    }

    /// The running job's scale, and its stop flag, to read also once the job is let go of.
    #[cfg(test)]
    pub(super) fn running(&self) -> Option<(f64, Arc<AtomicBool>)> {
        self.running.as_ref().map(|running| (f64::from_bits(running.key.scale), Arc::clone(&running.stop)))
    }

    /// A job for `key` at `tolerance` that never ends by itself, for a test of the window's end alone: its
    /// thread is the sender's holder.
    #[cfg(test)]
    pub(super) fn endless(key: &InkKey, tolerance: f64) -> (Beside, impl FnOnce() + use<>) {
        let (send, done) = channel();
        let running = Running { key: key.clone(), tolerance, asked: 0.0, stop: Default::default(), done };
        (Beside { running: Some(running), refused: None }, move || drop(send))
    }
}

/// Whether the two are one ink but for the sheet's place within a pixel.
fn same_but_place(a: &InkKey, b: &InkKey) -> bool {
    a == b || a.moved_from(b)
}

impl Job {
    /// Makes the ink the window's thread would make in a frame ([`Marks::paint_kept`]), by the same steps:
    /// its runs, tessellated over the clip grown for a small pan, and the picture of them. None when the job
    /// was told to stop, or the sheet can't be cut as finely as asked.
    fn run(self, stop: &AtomicBool) -> Option<Drawn> {
        let Job { marks: shown, scene, tolerance, key, at, clip, max_side, gpu } = self;
        let began = web_time::Instant::now();
        // The strokes' width is this thread's own setting, as it is the window's.
        set_ideal_pen((key.pen != 0).then(|| f64::from_bits(key.pen)));
        let marks = scene.map(|scene| Marks::for_sheet(&scene, shown.generation, tolerance, shown.detail, None));
        if marks.as_ref().is_some_and(|marks| marks.error.is_some()) {
            return None;
        }
        let of = marks.as_ref().unwrap_or(&shown);
        let cut = began.elapsed();
        let ppp = f32::from_bits(key.ppp);
        let runs = of.ink_runs(Vec::new(), &at, ppp, None, &key.except, false);
        let mut ink = KeptInk::new(key, at, runs, 0.0, clip.size());
        let window =
            ink.bounds().filter(|bounds| bounds.intersect(clip).is_positive()).and_then(|bounds| picture_windows(bounds, clip, ppp, max_side));
        let (mut picture, mut stroked) = (None, cut);
        if let Some((_, (origin, size))) = window {
            let area = picture_area(origin, size, ppp);
            let made = of.made_runs(&mut ink, area, area, Some(stop));
            stroked = began.elapsed();
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            // Refused, the ink goes without: the window then paints its meshes.
            picture = gpu.draw_beside(meshes_of(&ink.meshes, &made), origin, in_pixels(size), ppp).map(|drawn| (origin, size, drawn));
        }
        let ms = |time: std::time::Duration| time.as_secs_f64() * 1e3;
        log::debug!(
            "sheet ink beside the window: curves {:.1} ms, lines {:.1} ms, picture {:.1} ms, {} runs in {} meshes",
            ms(cut),
            ms(stroked.saturating_sub(cut)),
            ms(began.elapsed().saturating_sub(stroked)),
            ink.runs.len(),
            ink.meshes.len(),
        );
        (!stop.load(Ordering::Relaxed)).then_some(Drawn { ink, picture, marks })
    }
}
