//! Egui meshes drawn once into a texture by the window's own egui-wgpu renderer, so the picture is what
//! the window would draw of them (#32723). The still drawing sheet paints it as one textured mesh frame
//! after frame, instead of sending every one of its lines to the GPU again. It is drawn while the
//! interface is built, when no frame has the renderer, and submitted at once: the frame's own upload
//! then replaces what it left in the renderer. Only egui-wgpu's public API is used: no shader or
//! pipeline of ours, nothing patched. Where a step can't be done the caller paints its meshes as before.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use egui::epaint::mutex::RwLock;
use egui::epaint::{ClippedPrimitive, Primitive, Vertex};
use egui_wgpu::wgpu;
use solidcraft_viewport_gpu::capture_errors;

/// The most pixels a picture starts out allowed: 16 Mpx, 64 MiB.
const MAX_PIXELS: u64 = 1 << 24;

/// The maker, one per window device.
pub(crate) struct MeshPictures {
    device: wgpu::Device,
    queue: wgpu::Queue,
    window: Arc<RwLock<egui_wgpu::Renderer>>,
    /// The window's own format, which its renderer's pipeline draws into.
    format: wgpu::TextureFormat,
    /// Half the device's largest buffer: egui-wgpu takes all of a picture's vertices, and all its
    /// indices, in one each, and grows a buffer it keeps to twice its size or to what is asked,
    /// whichever is more. Asked for no more than half, it never asks the device for more than all.
    max_buffer: u64,
    /// The most pixels a picture may have: below half of one the device refused.
    max_pixels: AtomicU64,
    /// The most vertex and index bytes a picture has had: the window's buffers hold as much from then on.
    held: [AtomicU64; 2],
    /// How many textures were made and draws asked for, for the tests that count them.
    #[cfg(test)]
    textures_made: AtomicU64,
    #[cfg(test)]
    asks: AtomicU64,
    /// What goes wrong with every picture from now on.
    #[cfg(test)]
    fault: std::sync::Mutex<Option<Fault>>,
}

/// What a device short of memory does to a picture, for the tests.
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    /// It has no room for the window's buffers to grow.
    NoRoom,
    /// It has none for the staging buffer, where egui-wgpu panics.
    NoStaging,
    /// It refuses the draw once the texture exists.
    Refused,
}

/// A picture of some meshes: its texture, registered with the window's renderer as `id`.
pub(crate) struct MeshPicture {
    pub(crate) id: egui::TextureId,
    #[cfg_attr(not(test), allow(dead_code, reason = "held for the picture's life; the tests read it back"))]
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: [u32; 2],
    window: Weak<RwLock<egui_wgpu::Renderer>>,
}

impl Drop for MeshPicture {
    /// The window's renderer forgets the texture with the picture.
    fn drop(&mut self) {
        if let Some(window) = self.window.upgrade() {
            window.write().free_texture(&self.id);
        }
    }
}

impl MeshPictures {
    /// The maker for the window `rs` draws, whose renderer takes one sample and no depth, as a picture
    /// does (both runners make it so; a renderer made otherwise has its first picture refused). None
    /// where the window's target isn't 8-bit gamma space, which a picture is blended in, and in a
    /// browser, which says only later whether it made a texture or a draw, so a picture can't fall back
    /// in time.
    pub(crate) fn new(rs: &egui_wgpu::RenderState) -> Option<Self> {
        Self::from_parts(&rs.device, &rs.queue, &rs.renderer, rs.target_format)
    }

    pub(crate) fn from_parts(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        window: &Arc<RwLock<egui_wgpu::Renderer>>,
        format: wgpu::TextureFormat,
    ) -> Option<Self> {
        if !matches!(format, wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm) || cfg!(target_arch = "wasm32") {
            return None;
        }
        Some(Self {
            device: device.clone(),
            queue: queue.clone(),
            window: Arc::clone(window),
            format,
            max_buffer: device.limits().max_buffer_size / 2,
            max_pixels: AtomicU64::new(MAX_PIXELS),
            held: Default::default(),
            #[cfg(test)]
            textures_made: AtomicU64::new(0),
            #[cfg(test)]
            asks: AtomicU64::new(0),
            #[cfg(test)]
            fault: Default::default(),
        })
    }

    /// Whether a picture of `size` pixels is within the device's side and the pixel cap, so it may be
    /// asked for. A caller that gets false paints its meshes.
    pub(crate) fn fits(&self, size: [u32; 2]) -> bool {
        let pixels = u64::from(size[0]) * u64::from(size[1]);
        let side = self.device.limits().max_texture_dimension_2d;
        !size.contains(&0) && size.iter().all(|s| *s <= side) && pixels <= self.max_pixels.load(Ordering::Relaxed)
    }

    /// Whether `picture` is this maker's: its id names a texture in this window's renderer. A picture
    /// kept from a lost device's maker is not, and is drawn again.
    pub(crate) fn owns(&self, picture: &MeshPicture) -> bool {
        // The picture's weak reference keeps the old renderer's allocation, so its address is never
        // reused by a later renderer while the picture lives.
        std::ptr::eq(picture.window.as_ptr(), Arc::as_ptr(&self.window))
    }

    /// The picture of `meshes` (in points on screen, `ppp` pixels to the point) over the pixels from
    /// `origin` of `size`, on `old`'s texture while its size stays. They may sample only the white texel
    /// of egui's font atlas. None when the size is over the device's side or the pixel cap, the meshes
    /// over its buffer size, the atlas isn't on the device yet, or the device refuses any of it, which
    /// lowers the cap so that this size isn't asked for again.
    pub(crate) fn draw<'a>(
        &self,
        old: Option<MeshPicture>,
        meshes: impl IntoIterator<Item = &'a egui::Mesh>,
        origin: [i32; 2],
        size: [u32; 2],
        ppp: f32,
    ) -> Option<MeshPicture> {
        if !self.fits(size) || !(ppp.is_finite() && ppp > 0.0) {
            return None;
        }
        let meshes: Vec<&egui::Mesh> = meshes.into_iter().collect();
        // egui-wgpu can't take more than one buffer of each: checked here, before anything is copied.
        let bytes = |each: fn(&egui::Mesh) -> usize| meshes.iter().map(|mesh| each(mesh) as u64).sum::<u64>();
        let asked = [bytes(|mesh| mesh.vertices.len() * size_of::<Vertex>()), bytes(|mesh| mesh.indices.len() * size_of::<u32>())];
        if asked.iter().any(|bytes| *bytes > self.max_buffer) || self.window.read().texture(&egui::TextureId::default()).is_none() {
            return None;
        }
        #[cfg(test)]
        self.asks.fetch_add(1, Ordering::Relaxed);
        let measured_from = std::time::Instant::now();
        let picture = if self.has_room(asked) { self.texture(size, old.filter(|kept| self.owns(kept))) } else { None };
        let Some(picture) = picture else {
            self.refused(size);
            return None;
        };
        let shift = egui::vec2(-(origin[0] as f32), -(origin[1] as f32)) / ppp;
        let clip = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32) / ppp);
        let jobs: Vec<ClippedPrimitive> = meshes
            .into_iter()
            .map(|mesh| {
                let mut moved = mesh.clone();
                moved.translate(shift);
                ClippedPrimitive { clip_rect: clip, primitive: Primitive::Mesh(moved) }
            })
            .collect();
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: ppp };
        // egui-wgpu panics when the device has no memory for a staging buffer, or is lost. Nothing above
        // this catches it as the window's painter does; its next upload fills the buffers again.
        let (drawn, error) = capture_errors(&self.device, || catch_unwind(AssertUnwindSafe(|| self.paint(&jobs, &picture.view, &screen))).is_ok());
        #[cfg(test)]
        let drawn = drawn && !self.has_fault(Fault::Refused);
        if !drawn || error.is_some() {
            log::warn!("graphics: a sheet's picture was refused, so its lines are drawn each frame: {error:?}");
            self.refused(size);
            return None;
        }
        for (held, asked) in self.held.iter().zip(asked) {
            held.fetch_max(asked, Ordering::Relaxed);
        }
        egui_wgpu::first_sheet_log("P", &format!("{} {}x{}", measured_from.elapsed().as_micros(), size[0], size[1]));
        Some(picture)
    }

    /// Whether the device has room for what the window's vertex and index buffers may grow to for `asked`
    /// bytes of each: under twice as much, as they only grow when they hold less. It is asked with
    /// buffers of that size, let go at once, because egui-wgpu takes a buffer for as large as it asked
    /// even when the device refused it: the window would then paint nothing from its next frame on.
    fn has_room(&self, asked: [u64; 2]) -> bool {
        let grows = [(0, wgpu::BufferUsages::VERTEX), (1, wgpu::BufferUsages::INDEX)]
            .map(|(n, usage)| (asked[n] > self.held[n].load(Ordering::Relaxed)).then_some((asked[n] * 2, usage)));
        if grows == [None, None] {
            return true;
        }
        #[cfg(test)]
        if self.has_fault(Fault::NoRoom) {
            return false;
        }
        let (_, refused) = capture_errors(&self.device, || {
            grows.map(|grow| {
                grow.map(|(size, usage)| {
                    let label = Some("room for a mesh picture");
                    self.device.create_buffer(&wgpu::BufferDescriptor {
                        label,
                        size,
                        usage: usage | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                })
            })
        });
        refused.is_none()
    }

    /// Drops the cap below half the pixels of a picture the device refused.
    fn refused(&self, size: [u32; 2]) {
        self.max_pixels.fetch_min(u64::from(size[0]) * u64::from(size[1]) / 2, Ordering::Relaxed);
    }

    /// Draws `jobs` over all of `view` with the window's renderer, and submits them.
    fn paint(&self, jobs: &[ClippedPrimitive], view: &wgpu::TextureView, screen: &egui_wgpu::ScreenDescriptor) {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("mesh picture") });
        let mut window = self.window.write();
        let extra = window.update_buffers(&self.device, &self.queue, &mut encoder, jobs, screen);
        #[cfg(test)]
        assert!(!self.has_fault(Fault::NoStaging), "no staging buffer");
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mesh picture"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        window.render(&mut pass, jobs, screen);
        drop(pass);
        self.queue.submit(extra.into_iter().chain([encoder.finish()]));
    }

    /// A picture of `size` with nothing drawn on it: `old` while its size stays, or else a new texture
    /// under `old`'s id when there is one. None when the device can't make it.
    fn texture(&self, size: [u32; 2], old: Option<MeshPicture>) -> Option<MeshPicture> {
        let old = match old {
            Some(kept) if kept.size == size => return Some(kept),
            old => old,
        };
        let (texture, refused) = capture_errors(&self.device, || {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("mesh picture"),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        });
        if refused.is_some() {
            return None;
        }
        #[cfg(test)]
        self.textures_made.fetch_add(1, Ordering::Relaxed);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut window = self.window.write();
        let id = match old {
            Some(mut old) => {
                window.update_egui_texture_from_wgpu_texture(&self.device, &view, wgpu::FilterMode::Nearest, old.id);
                // The id now names the new texture: the old picture must not free it.
                old.window = Weak::new();
                old.id
            }
            None => window.register_native_texture(&self.device, &view, wgpu::FilterMode::Nearest),
        };
        Some(MeshPicture { id, texture, view, size, window: Arc::downgrade(&self.window) })
    }

    #[cfg(test)]
    pub(crate) fn textures_made(&self) -> u64 {
        self.textures_made.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn asks(&self) -> u64 {
        self.asks.load(Ordering::Relaxed)
    }

    /// Makes the maker refuse every picture after this, as a device short of memory does.
    #[cfg(test)]
    pub(crate) fn refuse_pictures(&self) {
        self.max_pixels.store(0, Ordering::Relaxed);
    }

    /// Makes `fault` happen to every picture after this.
    #[cfg(test)]
    pub(crate) fn set_fault(&self, fault: Fault) {
        *self.fault.lock().unwrap() = Some(fault);
    }

    #[cfg(test)]
    fn has_fault(&self, fault: Fault) -> bool {
        *self.fault.lock().unwrap() == Some(fault)
    }
}

/// A window renderer and its device for tests: it draws into a non-sRGB target, as egui prefers,
/// with texel (0, 0) of its font texture white, as egui's atlas has it.
#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod test_window {
    use super::super::offscreen_device;
    use super::super::test_support::read_egui_pixels;
    use super::*;

    pub(crate) const OPTIONS: egui_wgpu::RendererOptions = egui_wgpu::RendererOptions::PREDICTABLE;

    pub(crate) struct Window {
        pub(crate) device: wgpu::Device,
        pub(crate) queue: wgpu::Queue,
        pub(crate) renderer: Arc<RwLock<egui_wgpu::Renderer>>,
        pub(crate) format: wgpu::TextureFormat,
    }

    impl Window {
        /// None, the test skipping, on a machine without a GPU adapter.
        pub(crate) fn new() -> Option<Self> {
            Self::on(offscreen_device(), wgpu::TextureFormat::Rgba8Unorm)
        }

        /// The window of `device`, whose target has `format`.
        pub(crate) fn on(device: Option<(wgpu::Adapter, wgpu::Device, wgpu::Queue)>, format: wgpu::TextureFormat) -> Option<Self> {
            let Some((_, device, queue)) = device else {
                assert!(std::env::var_os("SOLIDCRAFT_REQUIRE_GPU").is_none(), "GPU adapter required");
                eprintln!("skipped: no admitted adapter/device");
                return None;
            };
            let mut renderer = egui_wgpu::Renderer::new(&device, format, OPTIONS);
            let white = egui::ImageData::Color(Arc::new(egui::ColorImage::filled([1, 1], egui::Color32::WHITE)));
            renderer.update_texture(
                &device,
                &queue,
                egui::TextureId::default(),
                &egui::epaint::ImageDelta::full(white, egui::TextureOptions::NEAREST),
            );
            Some(Self { device, queue, renderer: Arc::new(RwLock::new(renderer)), format })
        }

        /// Hands the window a frame's texture changes, as a runner does: the sheet's CPU pictures
        /// among them. egui's font atlas stays the white texel these tests draw with.
        pub(crate) fn textures(&self, delta: &egui::TexturesDelta) {
            let mut renderer = self.renderer.write();
            for (id, image) in delta
                .set
                .iter()
                .filter(|(id, _)| **id != egui::TextureId::default())
                .flat_map(|(id, images)| images.iter().map(move |image| (id, image)))
            {
                renderer.update_texture(&self.device, &self.queue, *id, image);
            }
            for id in &delta.free {
                renderer.free_texture(id);
            }
        }

        /// A maker for this window.
        pub(crate) fn pictures(&self) -> Option<MeshPictures> {
            MeshPictures::from_parts(&self.device, &self.queue, &self.renderer, self.format)
        }

        /// `jobs` painted by the window into a fresh target of `size`, cleared to opaque black, its
        /// callbacks prepared first (as the runners do), read back.
        pub(crate) fn paint(&self, jobs: &[ClippedPrimitive], size: [u32; 2], ppp: f32) -> Vec<u8> {
            let target = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("test window"),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: ppp };
            let mut encoder = self.device.create_command_encoder(&Default::default());
            let mut renderer = self.renderer.write();
            let extra = renderer.update_buffers(&self.device, &self.queue, &mut encoder, jobs, &screen);
            let view = target.create_view(&Default::default());
            {
                let mut pass = encoder
                    .begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("test window"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            resolve_target: None,
                            depth_slice: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    })
                    .forget_lifetime();
                renderer.render(&mut pass, jobs, &screen);
            }
            drop(renderer);
            self.queue.submit(extra.into_iter().chain([encoder.finish()]));
            self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            read_egui_pixels(&self.device, &self.queue, &target)
        }
    }
}

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
mod tests {
    use super::super::test_support::read_egui_pixels;
    use super::super::{offscreen_device, offscreen_own_device};
    use super::test_window::Window;
    use super::*;

    /// Feathered lines, round ends and filled triangles, as a drawing sheet's kept ink is made: with a
    /// 1×1 atlas, so they sample only its white texel.
    fn ink(ppp: f32) -> Vec<egui::Mesh> {
        use egui::{Color32, Pos2, Shape, Stroke, pos2};
        let shapes = vec![
            Shape::line_segment([pos2(3.3, 4.1), pos2(61.7, 37.2)], Stroke::new(1.0, Color32::from_rgb(20, 30, 200))),
            Shape::line(vec![pos2(8.0, 50.0), pos2(30.5, 12.25), pos2(58.0, 52.0)], Stroke::new(0.35, Color32::BLACK)),
            Shape::circle_stroke(pos2(40.0, 30.0), 9.5, Stroke::new(0.7, Color32::from_rgb(200, 40, 40))),
            Shape::convex_polygon(vec![pos2(12.0, 20.0), pos2(22.0, 21.5), Pos2::new(15.0, 33.0)], Color32::from_rgb(0, 120, 60), Stroke::NONE),
        ];
        let clip = egui::Rect::EVERYTHING;
        let mut tessellator = egui::epaint::Tessellator::new(ppp, egui::epaint::TessellationOptions::default(), [1, 1], Vec::new());
        let clipped = shapes.into_iter().map(|shape| egui::epaint::ClippedShape::new(clip, shape)).collect();
        tessellator
            .tessellate_shapes(clipped)
            .into_iter()
            .filter_map(|job| match job.primitive {
                Primitive::Mesh(mesh) => Some(mesh),
                Primitive::Callback(_) => None,
            })
            .collect()
    }

    fn mesh_job(mesh: egui::Mesh) -> ClippedPrimitive {
        ClippedPrimitive { clip_rect: egui::Rect::EVERYTHING, primitive: Primitive::Mesh(mesh) }
    }

    /// The picture's one textured mesh, where its pixels go on screen.
    fn picture_mesh(picture: &MeshPicture, origin: [i32; 2], ppp: f32) -> egui::Mesh {
        let min = egui::pos2(origin[0] as f32, origin[1] as f32) / ppp;
        let rect = egui::Rect::from_min_size(min, egui::vec2(picture.size[0] as f32, picture.size[1] as f32) / ppp);
        let mut mesh = egui::Mesh::with_texture(picture.id);
        mesh.add_rect_with_uv(rect, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        mesh
    }

    /// The largest difference between two `width`-wide RGBA pictures in the pixels from `from` on:
    /// a picture from an origin holds only what is right of and below it.
    fn max_difference(a: &[u8], b: &[u8], width: u32, from: [i32; 2]) -> u8 {
        assert_eq!(a.len(), b.len());
        let [x0, y0] = from.map(|v| v.max(0) as usize);
        let row = width as usize * 4;
        a.chunks_exact(row)
            .zip(b.chunks_exact(row))
            .skip(y0)
            .flat_map(|(a, b)| a[x0 * 4..].iter().zip(&b[x0 * 4..]))
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0)
    }

    /// `meshes` painted by the window itself.
    fn painted(window: &Window, meshes: &[egui::Mesh], screen: [u32; 2], ppp: f32) -> Vec<u8> {
        window.paint(&meshes.iter().cloned().map(mesh_job).collect::<Vec<_>>(), screen, ppp)
    }

    /// The picture is what egui draws of the same meshes (#32723), within one 8-bit step, in either
    /// format a window has, at 1, 1.25 and 2 pixels to the point, with the picture at the corner, at an
    /// odd offset, and starting before the screen (part of the meshes off it).
    #[test]
    fn a_mesh_picture_is_what_egui_draws_of_the_same_meshes() {
        for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Bgra8Unorm] {
            let Some(window) = Window::on(offscreen_device(), format) else { return };
            let pictures = window.pictures().unwrap();
            for ppp in [1.0, 1.25, 2.0] {
                let screen = [160u32, 120];
                let meshes = ink(ppp);
                let direct = painted(&window, &meshes, screen, ppp);
                for origin in [[0, 0], [3, 5], [-7, -4]] {
                    let size = [(screen[0] as i32 - origin[0]) as u32, (screen[1] as i32 - origin[1]) as u32];
                    let picture = pictures.draw(None, &meshes, origin, size, ppp).unwrap();
                    let shown = painted(&window, &[picture_mesh(&picture, origin, ppp)], screen, ppp);
                    let difference = max_difference(&direct, &shown, screen[0], origin);
                    assert!(difference <= 1, "{format:?}, ppp {ppp}, origin {origin:?}: {difference}");
                }
            }
        }
    }

    /// The picture is submitted on its own, before the frame it was asked for in: it is there with no
    /// frame painted, and one painted after it shows its own meshes alone.
    #[test]
    fn a_mesh_picture_is_there_before_the_frame_and_leaves_the_frame_alone() {
        let Some(window) = Window::new() else { return };
        let (pictures, screen) = (window.pictures().unwrap(), [64, 64]);
        let mut frame = ink(1.0);
        frame.iter_mut().for_each(|mesh| mesh.translate(egui::vec2(0.0, 9.0)));
        let want = painted(&window, &frame, screen, 1.0);
        let picture = pictures.draw(None, &ink(1.0), [0, 0], [48, 40], 1.0).unwrap();
        let pixels = read_egui_pixels(&window.device, &window.queue, &picture.texture);
        assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0), "something was drawn on the picture");
        assert!(painted(&window, &frame, screen, 1.0) == want, "the frame after it is as it was before");
    }

    /// Before the font atlas is on the device the meshes have no white texel to sample: no picture is
    /// made, and the size may be asked for again.
    #[test]
    fn a_mesh_picture_waits_for_the_font_atlas() {
        let Some(window) = Window::new() else { return };
        let pictures = window.pictures().unwrap();
        window.renderer.write().free_texture(&egui::TextureId::default());
        assert!(pictures.draw(None, &ink(1.0), [0, 0], [64, 64], 1.0).is_none());
        assert!(pictures.fits([64, 64]));
        assert_eq!((pictures.asks(), pictures.textures_made()), (0, 0));
    }

    /// A picture wider or taller than the device's side, over the pixel cap, or of meshes past the
    /// device's buffer size is refused: nothing is asked, nothing panics, and there is no picture.
    #[test]
    fn a_mesh_picture_too_large_for_the_device_is_refused() {
        let Some(window) = Window::new() else { return };
        let pictures = window.pictures().unwrap();
        let side = window.device.limits().max_texture_dimension_2d;
        for size in [[side + 1, 4], [4, side + 1], [0, 10], [5000, 5000]] {
            assert!(pictures.draw(None, &ink(1.0), [0, 0], size, 1.0).is_none(), "{size:?}");
        }
        assert!(pictures.draw(None, &ink(1.0), [0, 0], [8, 8], f32::NAN).is_none(), "a pixel scale that isn't a number");
        // A small buffer limit stands in for a device's: a real one would need gigabytes of vertices.
        let mut small = window.pictures().unwrap();
        small.max_buffer = 10 * size_of::<Vertex>() as u64;
        let vertex = Vertex { pos: egui::Pos2::ZERO, uv: egui::Pos2::ZERO, color: egui::Color32::WHITE };
        let eleven = egui::Mesh { vertices: vec![vertex; 11], ..Default::default() };
        assert!(small.draw(None, [&eleven], [0, 0], [8, 8], 1.0).is_none(), "meshes past the buffer size");
        assert_eq!(pictures.textures_made() + small.textures_made(), 0);
        // egui-wgpu doubles a buffer it keeps: meshes up to half the device's limit never grow it past.
        assert_eq!(pictures.max_buffer, window.device.limits().max_buffer_size / 2);
    }

    /// `fault` on a picture that needs larger buffers than the window has: there is no picture, a size
    /// half as large may still be asked for, and the window's own renderer paints the next frames as it
    /// did, small and larger than any before. Answers how many textures were made for it.
    fn refused_by(fault: Fault) -> Option<u64> {
        let window = Window::new()?;
        let (pictures, screen) = (window.pictures().unwrap(), [160, 120]);
        let small = ink(1.0);
        let large: Vec<egui::Mesh> = (0..400).flat_map(|_| ink(1.0)).collect();
        let fresh = Window::new()?;
        let (want_small, want_large) = (painted(&fresh, &small, screen, 1.0), painted(&fresh, &large, screen, 1.0));
        assert!(painted(&window, &small, screen, 1.0) == want_small);
        pictures.set_fault(fault);
        assert!(pictures.draw(None, &large, [0, 0], [64, 64], 1.0).is_none(), "no picture to show");
        assert!(!pictures.fits([64, 64]) && pictures.fits([32, 32]));
        for frame in 0..3 {
            assert!(painted(&window, &small, screen, 1.0) == want_small, "frame {frame}");
            assert!(painted(&window, &large, screen, 1.0) == want_large, "larger, frame {frame}");
        }
        assert_eq!(window.renderer.read().texture(&egui::TextureId::User(0)).map(|_| ()), None, "nothing is left registered");
        Some(pictures.textures_made())
    }

    /// With no room for the window's buffers to grow, they aren't asked to: not even a texture is made.
    #[test]
    fn a_mesh_picture_with_no_room_for_its_buffers_leaves_the_window_painting() {
        assert!(refused_by(Fault::NoRoom).is_none_or(|made| made == 0));
    }

    /// egui-wgpu's panic without a staging buffer is caught, and the window paints on.
    #[test]
    fn a_mesh_picture_whose_upload_panics_leaves_the_window_painting() {
        assert!(refused_by(Fault::NoStaging).is_none_or(|made| made == 1));
    }

    #[test]
    fn a_mesh_picture_the_device_refuses_leaves_the_window_painting() {
        assert!(refused_by(Fault::Refused).is_none_or(|made| made == 1));
    }

    /// Room is asked for only for more vertices or indices than any picture before had: with none left, a
    /// picture of no more is still drawn, and a larger one isn't.
    #[test]
    fn a_mesh_picture_asks_for_room_only_when_it_is_larger() {
        let Some(window) = Window::new() else { return };
        let pictures = window.pictures().unwrap();
        let drawn = |times: usize| pictures.draw(None, &vec![ink(1.0); times].concat(), [0, 0], [64, 64], 1.0).is_some();
        assert!(drawn(2));
        pictures.set_fault(Fault::NoRoom);
        assert!(drawn(1) && drawn(2));
        assert!(!drawn(3));
    }

    /// A device lost while the interface is built ends no picture in a panic: there may be one or not,
    /// and its window is made again either way.
    #[test]
    fn a_mesh_picture_on_a_lost_device_does_not_panic() {
        let Some(window) = Window::on(offscreen_own_device(), wgpu::TextureFormat::Rgba8Unorm) else { return };
        let pictures = window.pictures().unwrap();
        window.device.destroy();
        let _ = pictures.draw(None, &ink(1.0), [0, 0], [64, 64], 1.0);
    }

    /// A window whose target is sRGB gets no pictures: egui blends there in another space.
    #[test]
    fn an_srgb_window_gets_no_mesh_pictures() {
        let Some(window) = Window::new() else { return };
        let maker = MeshPictures::from_parts(&window.device, &window.queue, &window.renderer, wgpu::TextureFormat::Rgba8UnormSrgb);
        assert!(maker.is_none());
    }

    /// A picture drawn again keeps its texture and its id while its size stays, and gets one new
    /// texture, under the same id, when its size changes.
    #[test]
    fn a_mesh_picture_drawn_again_keeps_its_texture_while_its_size_stays() {
        let Some(window) = Window::new() else { return };
        let pictures = window.pictures().unwrap();
        let mut slot = None;
        for _ in 0..3 {
            slot = pictures.draw(slot, &ink(1.0), [0, 0], [64, 48], 1.0);
            assert!(slot.is_some());
        }
        let id = slot.as_ref().unwrap().id;
        assert_eq!(pictures.textures_made(), 1);
        slot = pictures.draw(slot, &ink(1.0), [0, 0], [80, 48], 1.0);
        assert_eq!((pictures.textures_made(), slot.as_ref().unwrap().id), (2, id));
        assert!(window.renderer.read().texture(&id).is_some(), "the id still names a texture");
        drop(slot.take());
        assert!(window.renderer.read().texture(&id).is_none(), "a dropped picture frees its texture");
    }
}
