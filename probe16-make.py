"""Probe 16 (18 Dec, #32725's timing; local only, never committed): the GPU time of the window's egui frame and of
each mesh picture, by encoder timestamps, on any head from main 9ddcd5b4cf on.

Why: `ui.inspect`'s `draw.gpu` is always empty. The window's device has no TIMESTAMP_QUERY since 5d3558c54e, and
`draw.gpu` times only the 3D view's passes anyway: the drawing sheet's GPU work (egui's pass, which on the GPU path
shows the still sheet as one picture and on the fallback draws its every mesh, and #32725's picture pass) had no timer.

What it changes, in the build worktree only:
- crates/viewport-gpu/src/lib.rs: `window_device_request` also asks for TIMESTAMP_QUERY and
  TIMESTAMP_QUERY_INSIDE_ENCODERS where the adapter offers them;
- crates/window-gpu/src/lib.rs: a `probe16` module (a ring of timestamp pairs, resolved into the same encoder, mapped
  after the submit and read on a later frame, so the window never waits for the GPU);
- crates/window-gpu/src/painter.rs: a stamp before and after the frame's egui drawing (the plain pass or the offscreen
  compositor, whichever runs), one `PROBE16 gpu egui_frame us=<n>` stderr line a frame;
- #32725's head only (crates/ui-egui/src/gpu/mesh_picture.rs present): the same around each picture's draw
  (`PROBE16 gpu mesh_picture us=<n>`), and PROBE16_NO_PICTURES=1 starts the app with no picture
  maker, so the sheet takes its mesh fallback (the forced fallback row).
A device without the features prints `PROBE16 off: ...` once and nothing else changes.
Any anchor not found exactly once exits 2 before a file is written. usage: python -I probe16-make.py <build worktree> [--dry]
"""
import sys
from pathlib import Path

wt = Path(sys.argv[1])
dry = "--dry" in sys.argv


def fail(message):
    print(f"PROBE16 ANCHOR FAILED: {message}", file=sys.stderr)
    sys.exit(2)


class Source:
    def __init__(self, path):
        self.path = path
        raw = path.read_bytes().decode("utf-8")
        self.nl = "\r\n" if "\r\n" in raw else "\n"
        self.t = raw.replace("\r\n", "\n")

    def _line(self, anchor):
        lines = self.t.split("\n")
        hits = [i for i, line in enumerate(lines) if line.strip() == anchor]
        if len(hits) != 1:
            fail(f"{self.path.name}: line {anchor[:90]!r} found {len(hits)} times")
        return lines, hits[0]

    def swap(self, old, new):
        n = self.t.count(old)
        if n != 1:
            fail(f"{self.path.name}: text {old[:90]!r} found {n} times")
        self.t = self.t.replace(old, new)

    def before(self, anchor, code):
        lines, i = self._line(anchor)
        pad = lines[i][: len(lines[i]) - len(lines[i].lstrip())]
        lines[i:i] = [pad + c for c in code.split("\n")]
        self.t = "\n".join(lines)

    def after(self, anchor, code):
        lines, i = self._line(anchor)
        pad = lines[i][: len(lines[i]) - len(lines[i].lstrip())]
        lines[i + 1:i + 1] = [pad + c for c in code.split("\n")]
        self.t = "\n".join(lines)

    def append(self, code):
        self.t = self.t.rstrip("\n") + "\n\n" + code.strip("\n") + "\n"

    def write(self):
        if not dry:
            self.path.write_bytes(self.t.replace("\n", self.nl).encode("utf-8"))


MODULE = r'''
// PROBE 16 (local only, never committed): GPU time by encoder timestamps, one stderr line per timed piece.
pub mod probe16 {
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::sync::{Arc, Mutex};

    const RING: u32 = 8;
    const FREE: u8 = 0;
    const COPIED: u8 = 1;
    const MAPPING: u8 = 2;
    const MAPPED: u8 = 3;

    struct Slot {
        buf: wgpu::Buffer,
        state: Arc<AtomicU8>,
        label: &'static str,
    }

    struct Stamps {
        set: wgpu::QuerySet,
        resolve: wgpu::Buffer,
        slots: Vec<Slot>,
        period_ns: f64,
    }

    static STAMPS: Mutex<Option<Stamps>> = Mutex::new(None);
    static SAID_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    fn wanted() -> wgpu::Features {
        wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS
    }

    /// A stamp now in `encoder`; the slot to end it with, or None (no features, or every slot still in flight).
    pub fn begin(device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, label: &'static str) -> Option<u32> {
        if !device.features().contains(wanted()) {
            if !SAID_OFF.swap(true, Ordering::Relaxed) {
                eprintln!("PROBE16 off: the device lacks {:?} (has {:?})", wanted().difference(device.features()), device.features() & wanted());
            }
            return None;
        }
        let mut guard = STAMPS.lock().ok()?;
        let stamps = guard.get_or_insert_with(|| Stamps {
            set: device.create_query_set(&wgpu::QuerySetDescriptor { label: Some("probe16"), ty: wgpu::QueryType::Timestamp, count: 2 * RING }),
            resolve: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("probe16 resolve"),
                size: 256 * u64::from(RING),
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            slots: (0..RING)
                .map(|_| Slot {
                    buf: device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("probe16 read"),
                        size: 16,
                        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }),
                    state: Arc::new(AtomicU8::new(FREE)),
                    label: "",
                })
                .collect(),
            period_ns: f64::from(queue.get_timestamp_period()),
        });
        let i = stamps.slots.iter().position(|s| s.state.load(Ordering::Acquire) == FREE)?;
        let slot = stamps.slots.get_mut(i)?;
        slot.label = label;
        slot.state.store(COPIED, Ordering::Release);
        let i = i as u32;
        encoder.write_timestamp(&stamps.set, 2 * i);
        Some(i)
    }

    /// The closing stamp of slot `i`, resolved and copied for reading in the same encoder.
    pub fn end(encoder: &mut wgpu::CommandEncoder, i: u32) {
        let Ok(guard) = STAMPS.lock() else { return };
        let Some(stamps) = guard.as_ref() else { return };
        let Some(slot) = stamps.slots.get(i as usize) else { return };
        encoder.write_timestamp(&stamps.set, 2 * i + 1);
        encoder.resolve_query_set(&stamps.set, 2 * i..2 * i + 2, &stamps.resolve, 256 * u64::from(i)); // QUERY_RESOLVE_BUFFER_ALIGNMENT
        encoder.copy_buffer_to_buffer(&stamps.resolve, 256 * u64::from(i), &slot.buf, 0, 16);
    }

    /// After the submit that carries them: every copied slot starts mapping.
    pub fn submitted() {
        let Ok(guard) = STAMPS.lock() else { return };
        let Some(stamps) = guard.as_ref() else { return };
        for slot in &stamps.slots {
            if slot.state.compare_exchange(COPIED, MAPPING, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                let state = slot.state.clone();
                slot.buf.slice(..).map_async(wgpu::MapMode::Read, move |result| {
                    state.store(if result.is_ok() { MAPPED } else { FREE }, Ordering::Release);
                });
            }
        }
    }

    /// Prints each slot read back since, and frees it.
    pub fn read(device: &wgpu::Device) {
        let _ = device.poll(wgpu::PollType::Poll);
        let Ok(guard) = STAMPS.lock() else { return };
        let Some(stamps) = guard.as_ref() else { return };
        for slot in &stamps.slots {
            if slot.state.load(Ordering::Acquire) != MAPPED {
                continue;
            }
            let ticks = match slot.buf.slice(..).get_mapped_range() {
                Ok(view) => {
                    let word = |at: usize| view.get(at..at + 8).and_then(|b| <[u8; 8]>::try_from(b).ok()).map(u64::from_le_bytes);
                    word(0).zip(word(8))
                }
                Err(_) => None,
            };
            slot.buf.unmap();
            slot.state.store(FREE, Ordering::Release);
            if let Some((a, b)) = ticks.filter(|(a, b)| b >= a && *a > 0) {
                eprintln!("PROBE16 gpu {} us={:.1}", slot.label, (b - a) as f64 * stamps.period_ns / 1000.0);
            }
        }
    }
}
'''

vp = Source(wt / "crates/viewport-gpu/src/lib.rs")
vp.swap("base.required_features | (adapter.features() & (wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES | FLOAT_DEPTH_STENCIL));",
        "base.required_features | (adapter.features() & (wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES | FLOAT_DEPTH_STENCIL "
        "| wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS)); // PROBE 16")

wl = Source(wt / "crates/window-gpu/src/lib.rs")
wl.append(MODULE)

pt = Source(wt / "crates/window-gpu/src/painter.rs")
pt.after("let device = self.render_state.as_ref().map(|rs| (rs.device.clone(), rs.queue.clone()));",
         "if let Some((d, _)) = &device { crate::probe16::read(d); } // PROBE 16")
pt.before("let composed = self.options.msaa_samples == 1",
          'let p16 = crate::probe16::begin(&render_state.device, &render_state.queue, &mut encoder, "egui_frame"); // PROBE 16')
pt.before("if capture && let Some(capture_state) = &mut self.screen_capture_state {",
          "if let Some(i) = p16 { crate::probe16::end(&mut encoder, i); } // PROBE 16")
pt.after("render_state.queue.submit(core::iter::chain(user_cmd_bufs, [encoded]));", "crate::probe16::submitted(); // PROBE 16")

sources = [vp, wl, pt]
mp_path = wt / "crates/ui-egui/src/gpu/mesh_picture.rs"
if mp_path.exists():
    mp = Source(mp_path)
    mp.after('let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("mesh picture") });',
             'let p16 = solidcraft_window_gpu::probe16::begin(&device, &queue, &mut encoder, "mesh_picture"); // PROBE 16')
    mp.before("queue.submit(extra.into_iter().chain([encoder.finish()]));",
              "if let Some(i) = p16 { solidcraft_window_gpu::probe16::end(&mut encoder, i); } // PROBE 16")
    mp.after("queue.submit(extra.into_iter().chain([encoder.finish()]));", "solidcraft_window_gpu::probe16::submitted(); // PROBE 16")
    ul = Source(wt / "crates/ui-egui/src/lib.rs")
    ul.swap("self.mesh_pictures = gpu::mesh_picture::MeshPictures::new(rs, egui_wgpu::RendererOptions::default());",
            "self.mesh_pictures = if std::env::var_os(\"PROBE16_NO_PICTURES\").is_some() { None } else { "
            "gpu::mesh_picture::MeshPictures::new(rs, egui_wgpu::RendererOptions::default()) }; // PROBE 16")
    sources += [mp, ul]

for s in sources:
    s.write()
print(f"PROBE16 {'checked' if dry else 'applied'}: {', '.join(str(s.path.relative_to(wt)) for s in sources)}")
