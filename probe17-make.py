"""Probe 17 (24 Dec, the sharp redraw plan's timing; local only, never committed). Base: #36458 at a73ff9a0d9.

What it changes, in the build worktree only:
- crates/ui-egui/src/drawing_sheet_page.rs: times the parts of a redraw of the still sheet and counts what they make;
  one line a frame for the highlight; PROBE17_NO_LIT=1 leaves the highlight out; PROBE17_THREADS=1 makes the triangles
  of each redraw again with 1, 2, 4 and 8 threads and says how long each took (its frames are not to be read).
- crates/ui-egui/src/gpu/mesh_picture.rs: times the copy, the upload and the draw, then prints the picture's line.

stderr lines, times in microseconds:
  PROBE17 picture marks= runs= shapes= triangles= clone= upload= draw= | n_runs= n_shapes= vertices= indices= meshes=
  PROBE17 lit us= objects=
  PROBE17 threads n= us=
  PROBE17 frame gap= ui_us=        (PROBE17_SPIN=1: the window draws without a rest)
`marks` is only over 0 when the zoom crossed a doubling. A frame that makes marks without a picture leaves its time for
the next picture's line, so `PROBE17 marks us=` is printed at once too.

Any anchor not found exactly once exits 2 before a file is written.
usage: python -I probe17-make.py <build worktree> [--dry]
"""
import sys
from pathlib import Path

wt = Path(sys.argv[1])
dry = "--dry" in sys.argv


def fail(message):
    print(f"PROBE17 ANCHOR FAILED: {message}", file=sys.stderr)
    sys.exit(2)


class Source:
    def __init__(self, path):
        self.path = path
        raw = path.read_bytes().decode("utf-8")
        self.nl = "\r\n" if "\r\n" in raw else "\n"
        self.t = raw.replace("\r\n", "\n")

    def swap(self, old, new):
        n = self.t.count(old)
        if n != 1:
            fail(f"{self.path.name}: text {old[:90]!r} found {n} times")
        self.t = self.t.replace(old, new)

    def write(self):
        if not dry:
            self.path.write_bytes(self.t.replace("\n", self.nl).encode("utf-8"))


MODULE = r'''
// PROBE 17 (local only, never committed): where a redraw of the still sheet spends its time.
pub(crate) mod probe17 {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::Instant;

    pub(crate) static MARKS: AtomicU64 = AtomicU64::new(0);
    pub(crate) static RUNS: AtomicU64 = AtomicU64::new(0);
    pub(crate) static SHAPES: AtomicU64 = AtomicU64::new(0);
    pub(crate) static TRIANGLES: AtomicU64 = AtomicU64::new(0);
    pub(crate) static CLONE: AtomicU64 = AtomicU64::new(0);
    pub(crate) static N_RUNS: AtomicU64 = AtomicU64::new(0);
    pub(crate) static N_SHAPES: AtomicU64 = AtomicU64::new(0);

    pub(crate) fn add(to: &AtomicU64, since: Instant) {
        to.fetch_add(since.elapsed().as_micros() as u64, Relaxed);
    }

    pub(crate) fn on(name: &str) -> bool {
        std::env::var_os(name).is_some()
    }

    pub(crate) fn picture(upload: u128, draw: u128, vertices: usize, indices: usize, meshes: usize) {
        let take = |from: &AtomicU64| from.swap(0, Relaxed);
        eprintln!(
            "PROBE17 picture marks={} runs={} shapes={} triangles={} clone={} upload={upload} draw={draw} | n_runs={} n_shapes={} vertices={vertices} indices={indices} meshes={meshes}",
            take(&MARKS),
            take(&RUNS),
            take(&SHAPES),
            take(&TRIANGLES),
            take(&CLONE),
            take(&N_RUNS),
            take(&N_SHAPES)
        );
    }

    /// With PROBE17_SPIN=1 the window draws without a rest, so the gap from one frame of the sheet to the next is what
    /// a frame takes in all. `ui_us` is the frame before, as the app times itself: without egui's triangles and the draw.
    pub(crate) fn frame(ctx: &egui::Context, ui_ms: f64) {
        static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
        if !on("PROBE17_SPIN") {
            return;
        }
        if let Ok(mut last) = LAST.lock()
            && let Some(before) = last.replace(Instant::now())
        {
            eprintln!("PROBE17 frame gap={} ui_us={:.0}", before.elapsed().as_micros(), ui_ms * 1000.0);
        }
        ctx.request_repaint();
    }
    /// Makes the triangles of `runs` again with 1, 2, 4 and 8 threads, and says how long each took.
    pub(crate) fn threads(runs: &[Vec<egui::Shape>], clip: egui::Rect, ppp: f32, options: egui::epaint::TessellationOptions) {
        for n in [1usize, 2, 4, 8] {
            let copies: Vec<Vec<egui::Shape>> = runs.to_vec();
            let work: Vec<std::sync::Mutex<Option<Vec<egui::Shape>>>> = copies.into_iter().map(|run| std::sync::Mutex::new(Some(run))).collect();
            let next = std::sync::atomic::AtomicUsize::new(0);
            let made = AtomicU64::new(0);
            let began = Instant::now();
            std::thread::scope(|scope| {
                for _ in 0..n {
                    scope.spawn(|| {
                        while let Some(slot) = work.get(next.fetch_add(1, Relaxed)) {
                            let run = slot.lock().ok().and_then(|mut run| run.take()).unwrap_or_default();
                            made.fetch_add(super::tessellated(run, clip, ppp, options).len() as u64, Relaxed);
                        }
                    });
                }
            });
            eprintln!("PROBE17 threads n={n} us={} meshes={}", began.elapsed().as_micros(), made.load(Relaxed));
        }
    }
}
'''

s = Source(wt / "crates/ui-egui/src/drawing_sheet_page.rs")
s.swap("        page.marks = Some(Marks::for_sheet(&view.scene, view.generation, tolerance, detail, page.marks.take()));\n",
       "        let p17 = std::time::Instant::now(); // PROBE 17\n"
       "        page.marks = Some(Marks::for_sheet(&view.scene, view.generation, tolerance, detail, page.marks.take()));\n"
       "        probe17::add(&probe17::MARKS, p17);\n"
       "        eprintln!(\"PROBE17 marks us={}\", p17.elapsed().as_micros());\n")
s.swap("            let runs = self.ink_runs(Vec::new(), at, ppp, only, except, skip_callouts);\n",
       "            let p17 = std::time::Instant::now(); // PROBE 17\n"
       "            let runs = self.ink_runs(Vec::new(), at, ppp, only, except, skip_callouts);\n"
       "            if kept_as == KeptAs::Meshes { probe17::add(&probe17::RUNS, p17); }\n")
s.swap("        let mut shown = Vec::new();\n        for run in &mut ink.runs {\n",
       "        let mut shown = Vec::new();\n"
       "        let p17_threads = tessellate && probe17::on(\"PROBE17_THREADS\"); // PROBE 17\n"
       "        let mut p17_runs: Vec<Vec<egui::Shape>> = Vec::new();\n"
       "        for run in &mut ink.runs {\n")
s.swap("                    let (shapes, mesh) = self.shapes_of(&run.marks, &ink.made_at, ALL_PAPER, colours, hair, &mut dash_budget);\n",
       "                    let p17 = std::time::Instant::now(); // PROBE 17\n"
       "                    let (shapes, mesh) = self.shapes_of(&run.marks, &ink.made_at, ALL_PAPER, colours, hair, &mut dash_budget);\n"
       "                    if tessellate {\n"
       "                        probe17::add(&probe17::SHAPES, p17);\n"
       "                        probe17::N_RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);\n"
       "                        probe17::N_SHAPES.fetch_add(shapes.len() as u64, std::sync::atomic::Ordering::Relaxed);\n"
       "                    }\n"
       "                    if p17_threads { p17_runs.push(shapes.clone()); }\n")
s.swap("                        ink.meshes.extend(tessellated(shapes, clip, ppp, options));\n",
       "                        let p17 = std::time::Instant::now(); // PROBE 17\n"
       "                        ink.meshes.extend(tessellated(shapes, clip, ppp, options));\n"
       "                        probe17::add(&probe17::TRIANGLES, p17);\n")
s.swap("            shown.push(made);\n        }\n        shown\n",
       "            shown.push(made);\n        }\n"
       "        if !p17_runs.is_empty() { probe17::threads(&p17_runs, clip, ppp, options); } // PROBE 17\n"
       "        shown\n")
s.swap("    if !lit.is_empty()\n        && let Some(marks) = &app.drawing_workspace.page.marks\n    {\n",
       "    if !lit.is_empty()\n        && !probe17::on(\"PROBE17_NO_LIT\") // PROBE 17\n"
       "        && let Some(marks) = &app.drawing_workspace.page.marks\n    {\n"
       "        let p17 = std::time::Instant::now();\n")
s.swap("        marks.paint_lit(&painter, &at, visible, ppp as f32, &app.drawing_workspace.page.pictures, &view.objects, &lit, t.accent);\n",
       "        marks.paint_lit(&painter, &at, visible, ppp as f32, &app.drawing_workspace.page.pictures, &view.objects, &lit, t.accent);\n"
       "        eprintln!(\"PROBE17 lit us={} objects={}\", p17.elapsed().as_micros(), lit.len()); // PROBE 17\n")
s.swap("    app.drawing_workspace.page.shown = None;\n    let Ok(drawing) = app.session.drawing(drawing_scene::CMD).cloned() else {\n",
       "    probe17::frame(ui.ctx(), app.frame_ms); // PROBE 17\n"
       "    app.drawing_workspace.page.shown = None;\n    let Ok(drawing) = app.session.drawing(drawing_scene::CMD).cloned() else {\n")
s.t = s.t.rstrip("\n") + "\n" + MODULE

m = Source(wt / "crates/ui-egui/src/gpu/mesh_picture.rs")
m.swap("        let jobs: Arc<[ClippedPrimitive]> = meshes\n",
       "        let p17 = std::time::Instant::now(); // PROBE 17\n        let jobs: Arc<[ClippedPrimitive]> = meshes\n")
m.swap("        let mut picture = match slot.take().filter(|kept| self.owns(kept)) {\n",
       "        crate::drawing_sheet_page::probe17::add(&crate::drawing_sheet_page::probe17::CLONE, p17); // PROBE 17\n"
       "        let mut picture = match slot.take().filter(|kept| self.owns(kept)) {\n")
m.swap("        let extra = renderer.update_buffers(device, queue, &mut encoder, &self.jobs, &screen);\n",
       "        let p17 = std::time::Instant::now(); // PROBE 17\n"
       "        let extra = renderer.update_buffers(device, queue, &mut encoder, &self.jobs, &screen);\n"
       "        let p17_upload = p17.elapsed().as_micros();\n"
       "        let p17 = std::time::Instant::now();\n")
m.swap("        self.drawn.fetch_max(self.generation, Ordering::Release);\n",
       "        // PROBE 17\n"
       "        let (p17_v, p17_i) = self.jobs.iter().fold((0, 0), |(v, i), job| match &job.primitive {\n"
       "            Primitive::Mesh(mesh) => (v + mesh.vertices.len(), i + mesh.indices.len()),\n"
       "            _ => (v, i),\n"
       "        });\n"
       "        crate::drawing_sheet_page::probe17::picture(p17_upload, p17.elapsed().as_micros(), p17_v, p17_i, self.jobs.len());\n"
       "        self.drawn.fetch_max(self.generation, Ordering::Release);\n")

for each in (s, m):
    each.write()
print(f"PROBE17 {'checked' if dry else 'applied'}: {', '.join(x.path.name for x in (s, m))}")
