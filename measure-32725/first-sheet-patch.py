"""#32725 (22 Dec): the measuring patch for the first sheet shown. NEVER MERGED. Applied the same way to main and to the
PR: with SC_FIRST_SHEET_LOG=<file> the app writes one line per event, else nothing.
  A <unix us> <backend> <device type> <driver> | <adapter>            once
  R <unix us> <total> <shader module> <pipeline>                      each egui renderer made, in us
  P <unix us> <total> <width>x<height>                                each sheet picture drawn (the PR only), in us
  F <unix us> <root> <total> <interface> <tessellate> <paint> <wait> <vertices>   each frame, its END time, in us
<wait> is the part of <paint> spent waiting for the screen (egui's own vsync figure).
usage: python -I first-sheet-patch.py <worktree>
"""
import sys
from pathlib import Path

root = Path(sys.argv[1])


def edit(rel, pairs):
    path = root / rel
    raw = path.read_bytes().decode("utf-8")
    crlf = "\r\n" in raw
    text = raw.replace("\r\n", "\n")
    for old, new in pairs:
        if text.count(old) != 1:
            sys.exit(f"{rel}: {text.count(old)} matches for {old[:70]!r}")
        text = text.replace(old, new)
    path.write_bytes((text.replace("\n", "\r\n") if crlf else text).encode("utf-8"))
    print("patched", rel)


edit("vendor/egui/crates/egui-wgpu/src/lib.rs", [(
    "pub use renderer::*;\n",
    '''pub use renderer::*;

/// Measuring only (#32725), never merged: writes `line` to the file SC_FIRST_SHEET_LOG names.
#[doc(hidden)]
pub fn first_sheet_log(kind: &str, line: &str) {
    use std::io::Write as _;
    static FILE: std::sync::OnceLock<Option<std::sync::Mutex<std::fs::File>>> = std::sync::OnceLock::new();
    let file = FILE.get_or_init(|| {
        let path = std::env::var_os("SC_FIRST_SHEET_LOG")?;
        std::fs::File::create(path).ok().map(std::sync::Mutex::new)
    });
    if let Some(Ok(mut file)) = file.as_ref().map(|file| file.lock()) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros());
        let _ = writeln!(file, "{kind} {now} {line}");
    }
}
''')])

edit("vendor/egui/crates/egui-wgpu/src/renderer.rs", [
    ('''    ) -> Self {
        profiling::function_scope!();

        let shader = wgpu::ShaderModuleDescriptor {
            label: Some("egui"),
''', '''    ) -> Self {
        profiling::function_scope!();

        let measured_from = std::time::Instant::now();
        let shader = wgpu::ShaderModuleDescriptor {
            label: Some("egui"),
'''),
    ('''            device.create_shader_module(shader)
        };
''', '''            device.create_shader_module(shader)
        };
        let measured_shader = measured_from.elapsed().as_micros();
'''),
    ('''        let pipeline = {
            profiling::scope!("create_render_pipeline");
''', '''        let measured_pipeline_from = std::time::Instant::now();
        let pipeline = {
            profiling::scope!("create_render_pipeline");
'''),
    ('''        const VERTEX_BUFFER_START_CAPACITY: wgpu::BufferAddress =
''', '''        let measured_pipeline = measured_pipeline_from.elapsed().as_micros();
        const VERTEX_BUFFER_START_CAPACITY: wgpu::BufferAddress =
'''),
    ('''        Self {
            pipeline,
            vertex_buffer: SlicedBuffer {
''', '''        let made = Self {
            pipeline,
            vertex_buffer: SlicedBuffer {
'''),
    ('''            callback_resources: CallbackResources::default(),
            frame_compositor: None,
        }
    }
''', '''            callback_resources: CallbackResources::default(),
            frame_compositor: None,
        };
        crate::first_sheet_log("R", &format!("{} {measured_shader} {measured_pipeline}", measured_from.elapsed().as_micros()));
        made
    }
'''),
])

edit("crates/window-gpu/src/runner.rs", [
    ('''                let clipped = self.ctx.tessellate(shapes, pixels_per_point);
''', '''                let measured_from = Instant::now();
                let clipped = self.ctx.tessellate(shapes, pixels_per_point);
                let measured_tessellate = measured_from.elapsed().as_micros();
'''),
    ('''                self.painter.paint_and_update_textures(id, pixels_per_point, clear, &clipped, &mut viewport.pending_delta, screenshots, &window);
''', '''                let measured_paint_from = Instant::now();
                let measured_wait =
                    self.painter.paint_and_update_textures(id, pixels_per_point, clear, &clipped, &mut viewport.pending_delta, screenshots, &window);
                if event_loop.is_some() {
                    let vertices: usize = clipped
                        .iter()
                        .map(|job| match &job.primitive {
                            egui::epaint::Primitive::Mesh(mesh) => mesh.vertices.len(),
                            egui::epaint::Primitive::Callback(_) => 0,
                        })
                        .sum();
                    let paint = measured_paint_from.elapsed().as_micros();
                    MEASURED.set((measured_tessellate, paint, (f64::from(measured_wait) * 1e6) as u128, vertices));
                }
'''),
    ('''        // No borrow is held here: immediate viewports shown by this pass take it.
        let root = id == ViewportId::ROOT;
''', '''        // No borrow is held here: immediate viewports shown by this pass take it.
        let root = id == ViewportId::ROOT;
        let measured_from = Instant::now();
        MEASURED.set((0, 0, 0, 0));
        static ADAPTER: std::sync::Once = std::sync::Once::new();
        if let Some(rs) = &render_state {
            ADAPTER.call_once(|| {
                let info = rs.adapter.get_info();
                let line = format!("{:?} {:?} {} {} | {}", info.backend, info.device_type, info.driver, info.driver_info, info.name);
                egui_wgpu::first_sheet_log("A", &line);
            });
        }
'''),
    ('''        let clear = if root { app.clear_color(&ctx.global_style().visuals) } else { [0.0; 4] };
        self.shared.borrow_mut().finish(id, output, clear, Some(event_loop));
''', '''        let clear = if root { app.clear_color(&ctx.global_style().visuals) } else { [0.0; 4] };
        let measured_interface = measured_from.elapsed().as_micros();
        self.shared.borrow_mut().finish(id, output, clear, Some(event_loop));
        let (tessellate, paint, wait, vertices) = MEASURED.get();
        let total = measured_from.elapsed().as_micros();
        egui_wgpu::first_sheet_log("F", &format!("{} {total} {measured_interface} {tessellate} {paint} {wait} {vertices}", u8::from(root)));
'''),
    ('''impl ApplicationHandler<UserEvent> for Runner<'_> {
''', '''thread_local! {
    /// Measuring only (#32725), never merged: the last pass's tessellation, paint and wait, in us, and its vertices.
    static MEASURED: std::cell::Cell<(u128, u128, u128, usize)> = const { std::cell::Cell::new((0, 0, 0, 0)) };
}

impl ApplicationHandler<UserEvent> for Runner<'_> {
'''),
])

picture = root / "crates/ui-egui/src/gpu/mesh_picture.rs"
if not picture.exists():
    print("no mesh_picture.rs: this is main")
elif "struct Offscreen" in picture.read_text(encoding="utf-8"):
    edit("crates/ui-egui/src/gpu/mesh_picture.rs", [
        ('''        if resources.get::<Offscreen>().is_none() {
''', '''        let measured_from = std::time::Instant::now();
        if resources.get::<Offscreen>().is_none() {
'''),
        ('''        self.drawn.fetch_max(self.generation, Ordering::Release);
        Vec::new()
''', '''        self.drawn.fetch_max(self.generation, Ordering::Release);
        egui_wgpu::first_sheet_log("P", &format!("{} {}x{}", measured_from.elapsed().as_micros(), self.size[0], self.size[1]));
        Vec::new()
'''),
    ])
else:
    # The window's own renderer draws the picture: its time also has the texture, the room check and the copied meshes.
    edit("crates/ui-egui/src/gpu/mesh_picture.rs", [
        ('''        #[cfg(test)]
        self.asks.fetch_add(1, Ordering::Relaxed);
''', '''        #[cfg(test)]
        self.asks.fetch_add(1, Ordering::Relaxed);
        let measured_from = std::time::Instant::now();
'''),
        ('''        Some(picture)
    }

    /// Whether the device has room for''', '''        egui_wgpu::first_sheet_log("P", &format!("{} {}x{}", measured_from.elapsed().as_micros(), size[0], size[1]));
        Some(picture)
    }

    /// Whether the device has room for'''),
    ])
