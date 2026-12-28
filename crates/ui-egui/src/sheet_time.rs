//! PRIVATE MEASURING BUILD for #38659, never for a pull request. The same file in both builds that are
//! compared. With `SHEETTIME_LOG=<file>` it writes when each frame of a sheet begins, what it made and how
//! long that took, on the window's thread only. `SHEETTIME_SPIN=1` draws without a rest once the sheet has
//! been complete for [`QUIET`], so the gap between two frames is what a frame costs, the graphics included.
use std::cell::Cell;
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use web_time::Instant;

/// How long a complete sheet rests before `SHEETTIME_SPIN` draws it again and again.
const QUIET: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Default)]
struct Counts {
    marks_us: u64,
    strokes_us: u64,
    picture_us: u64,
    runs: u32,
    pictures: u32,
    taken: u32,
    made: u32,
    kept: u32,
}

/// What a [`Span`] times.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The scene's groups cut into marks.
    Marks,
    /// One run of marks stroked and made into triangles.
    Strokes,
    /// A picture of the ink drawn, the strokes made for it included.
    Picture,
}

thread_local! {
    static COUNTS: Cell<Counts> = Cell::new(Counts::default());
    static FRAME: Cell<u64> = const { Cell::new(0) };
    static GPU_WANTED: Cell<bool> = const { Cell::new(false) };
    static BUSY: Cell<Option<Instant>> = const { Cell::new(None) };
}

struct Log {
    began: Instant,
    file: Mutex<std::fs::File>,
}

fn log() -> Option<&'static Log> {
    static LOG: OnceLock<Option<Log>> = OnceLock::new();
    let open = || {
        let file = std::fs::File::create(std::env::var_os("SHEETTIME_LOG")?).ok()?;
        Some(Log { began: Instant::now(), file: Mutex::new(file) })
    };
    LOG.get_or_init(open).as_ref()
}

fn line(text: &str) {
    let Some(log) = log() else { return };
    let line = format!("t_us={} {text}\n", log.began.elapsed().as_micros());
    if let Ok(mut file) = log.file.lock() {
        let _ = file.write_all(line.as_bytes());
    }
}

fn set(name: &'static str) -> bool {
    std::env::var_os(name).is_some_and(|value| value == "1")
}

/// Whether the sheet keeps by place in the list, as before F.
pub fn no_f() -> bool {
    static OFF: OnceLock<bool> = OnceLock::new();
    *OFF.get_or_init(|| set("SHEETTIME_NO_F"))
}

/// Whether the window looks every 16 ms for a worker's answer, as before E2.
pub fn no_e2() -> bool {
    static OFF: OnceLock<bool> = OnceLock::new();
    *OFF.get_or_init(|| set("SHEETTIME_NO_E2"))
}

fn spins() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| set("SHEETTIME_SPIN"))
}

fn count(change: impl FnOnce(&mut Counts)) {
    let mut counts = COUNTS.get();
    change(&mut counts);
    COUNTS.set(counts);
}

/// Times a [`Part`] until it is let go of.
pub struct Span {
    part: Part,
    began: Instant,
}

impl Span {
    pub fn of(part: Part) -> Self {
        Self { part, began: Instant::now() }
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        let us = u64::try_from(self.began.elapsed().as_micros()).unwrap_or(u64::MAX);
        count(|counts| match self.part {
            Part::Marks => counts.marks_us += us,
            Part::Strokes => {
                counts.strokes_us += us;
                counts.runs += 1;
            }
            Part::Picture => {
                counts.picture_us += us;
                counts.pictures += 1;
            }
        });
    }
}

/// One group's marks: kept from the scene before, or made.
pub fn group(kept: bool) {
    count(|counts| if kept { counts.kept += 1 } else { counts.made += 1 });
}

/// Ink a worker made is shown.
pub fn taken() {
    count(|counts| counts.taken += 1);
}

/// A view's lines are there: the worker's time, and how long they waited for the window.
pub fn view(worked: Duration, total: Duration) {
    line(&format!("view worked_us={} waited_us={}", worked.as_micros(), total.saturating_sub(worked).as_micros()));
}

/// A frame of the window begins. `whole_s` is what the window's thread took for the frame before, as eframe
/// counts it: triangles and painting included, waiting for the screen left out. After the frame that completed
/// a sheet, `wait_for_gpu` ends when the graphics have drawn it.
pub fn begin(ctx: &egui::Context, whole_s: Option<f32>, wait_for_gpu: impl FnOnce()) {
    if log().is_none() {
        return;
    }
    let now = ctx.cumulative_frame_nr();
    let before = FRAME.replace(now);
    if before == now {
        return;
    }
    line(&format!("begin n={now} before={before} whole_us={:.0}", f64::from(whole_s.unwrap_or(0.0)) * 1e6));
    if GPU_WANTED.take() {
        wait_for_gpu();
        line(&format!("gpu_done n={before}"));
    }
}

/// The sheet's own part of a frame begins.
pub fn start() -> Instant {
    COUNTS.set(Counts::default());
    solidcraft_engine::private_parts::take();
    Instant::now()
}

/// The sheet's own part of a frame ends: `waiting` views and dimensions are out of date, `first` views have
/// no lines at all yet, and `working` says whether work is left.
pub fn frame(ctx: &egui::Context, began: Instant, waiting: usize, first: usize, working: bool) {
    if log().is_none() {
        return;
    }
    let c = COUNTS.take();
    let ui_us = began.elapsed().as_micros();
    let parts = solidcraft_engine::private_parts::NAMES.iter().zip(solidcraft_engine::private_parts::take());
    let parts: String = parts.map(|(name, us)| format!(" p_{name}={us}")).collect();
    let new_ink = c.runs + c.pictures + c.taken > 0;
    let unfinished = working || waiting > 0;
    let now = Instant::now();
    if unfinished || new_ink || BUSY.get().is_none() {
        BUSY.set(Some(now));
    }
    let rested = BUSY.get().map_or(Duration::ZERO, |busy| now.duration_since(busy));
    let spin = spins() && !unfinished && rested >= QUIET;
    line(&format!(
        "frame n={} ui_us={} waiting={waiting} first={first} working={} marks_us={} strokes_us={} picture_us={} runs={} pictures={} taken={} made={} kept={} spin={}{parts}",
        ctx.cumulative_frame_nr(),
        ui_us,
        u8::from(working),
        c.marks_us,
        c.strokes_us,
        c.picture_us,
        c.runs,
        c.pictures,
        c.taken,
        c.made,
        c.kept,
        u8::from(spin),
    ));
    if new_ink && !unfinished {
        GPU_WANTED.set(true);
        ctx.request_repaint();
    }
    if spin {
        ctx.request_repaint();
    } else if spins() && !unfinished {
        ctx.request_repaint_after(QUIET.saturating_sub(rested));
    }
}
