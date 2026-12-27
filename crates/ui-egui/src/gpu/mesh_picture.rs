//! Egui meshes drawn once into a texture by a second copy of egui-wgpu's own renderer, with the
//! window's pipeline and options, so the picture is what the window would draw of them (#32723). The
//! still drawing sheet paints it as one textured mesh frame after frame, instead of sending every one
//! of its lines to the GPU again. Only egui-wgpu's public API is used: no shader of ours, nothing
//! patched. Where a step can't be done the caller paints its meshes as before.
//!
//! A picture is drawn while the window prepares its frame ([`MeshPictures::draw`]), or on another thread
//! ([`MeshPictures::draw_beside`]) and handed to the window when it is done ([`MeshPictures::take`]).
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use egui::epaint::mutex::RwLock;
use egui::epaint::{ClippedPrimitive, Primitive, Vertex};
use egui_wgpu::wgpu;

/// The format `register_native_texture` takes. Egui's gamma-space pipeline draws into it as it draws
/// into a window whose target is not sRGB, so the two blend alike.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The most pixels a picture starts out allowed: 16 Mpx, 64 MiB.
const MAX_PIXELS: u64 = 1 << 24;

/// The maker, one per window device. A copy of it, for another thread, is the same maker.
#[derive(Clone)]
pub(crate) struct MeshPictures {
    device: wgpu::Device,
    queue: wgpu::Queue,
    window: Arc<RwLock<egui_wgpu::Renderer>>,
    options: egui_wgpu::RendererOptions,
    /// Half the device's largest buffer: egui-wgpu takes all of a picture's vertices, and all its
    /// indices, in one each, and grows a buffer it keeps to twice its size or to what is asked,
    /// whichever is more. Asked for no more than half, it never asks the device for more than all.
    max_buffer: u64,
    shared: Arc<Shared>,
}

/// What a maker, its copies and their draws have in common.
struct Shared {
    /// The most pixels a picture may have: below half of one whose texture or draw the device refused.
    max_pixels: AtomicU64,
    /// The offscreen renderer of pictures drawn beside the window, made at the first one. The window's own
    /// is in its callback resources, within reach only while it prepares a frame.
    beside: Mutex<Option<egui_wgpu::Renderer>>,
    /// How many textures were made and draws asked for, for the tests that count them.
    #[cfg(test)]
    textures_made: AtomicU64,
    #[cfg(test)]
    asks: AtomicU64,
    /// Whether every draw is refused once its texture exists, as a device short of memory refuses it.
    #[cfg(test)]
    refuse_draws: std::sync::atomic::AtomicBool,
}

/// A picture drawn beside the window, which doesn't know it yet: [`MeshPictures::take`] registers it.
pub(crate) struct DrawnPicture {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: [u32; 2],
    window: Weak<RwLock<egui_wgpu::Renderer>>,
}

/// A picture of some meshes: its texture, registered with the window's renderer as `id`, and how far
/// its drawing has got.
pub(crate) struct MeshPicture {
    pub(crate) id: egui::TextureId,
    #[cfg_attr(not(test), allow(dead_code, reason = "held for the picture's life; the tests read it back"))]
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: [u32; 2],
    /// How many draws were asked for, and how many the GPU has done: the picture shows the last one
    /// asked once the two are equal ([`MeshPicture::landed`]).
    asked: u64,
    drawn: Arc<AtomicU64>,
    window: Weak<RwLock<egui_wgpu::Renderer>>,
}

impl MeshPicture {
    /// Whether the last draw asked for is on the texture. A picture that hasn't landed is asked for
    /// again: a frame dropped before the window prepared its callbacks only delays the picture, and a
    /// draw the device refused lowers the pixel cap, so the ask is refused and the caller paints its
    /// meshes.
    pub(crate) fn landed(&self) -> bool {
        self.drawn.load(Ordering::Acquire) >= self.asked
    }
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
    /// The maker for the window `rs` draws, with the window's renderer options. None where the window's
    /// target is sRGB, where egui blends in another space than this picture's, and in a browser, which
    /// says only later whether it made a texture or a draw, so a picture can't fall back in time.
    pub(crate) fn new(rs: &egui_wgpu::RenderState, options: egui_wgpu::RendererOptions) -> Option<Self> {
        Self::from_parts(&rs.device, &rs.queue, &rs.renderer, rs.target_format, options)
    }

    pub(crate) fn from_parts(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        window: &Arc<RwLock<egui_wgpu::Renderer>>,
        target: wgpu::TextureFormat,
        options: egui_wgpu::RendererOptions,
    ) -> Option<Self> {
        if target.is_srgb() || cfg!(target_arch = "wasm32") {
            return None;
        }
        // One sample, no depth: the picture is a plain texture, and egui's pass needs neither.
        let options = egui_wgpu::RendererOptions { msaa_samples: 1, depth_stencil_format: None, ..options };
        Some(Self {
            device: device.clone(),
            queue: queue.clone(),
            window: Arc::clone(window),
            options,
            max_buffer: device.limits().max_buffer_size / 2,
            shared: Arc::new(Shared {
                max_pixels: AtomicU64::new(MAX_PIXELS),
                beside: Mutex::new(None),
                #[cfg(test)]
                textures_made: AtomicU64::new(0),
                #[cfg(test)]
                asks: AtomicU64::new(0),
                #[cfg(test)]
                refuse_draws: Default::default(),
            }),
        })
    }

    /// Whether a picture of `size` pixels is within the device's side and the pixel cap, so it may be
    /// asked for. A caller that gets false paints its meshes.
    pub(crate) fn fits(&self, size: [u32; 2]) -> bool {
        let pixels = u64::from(size[0]) * u64::from(size[1]);
        let side = self.device.limits().max_texture_dimension_2d;
        !size.contains(&0) && size.iter().all(|s| *s <= side) && pixels <= self.shared.max_pixels.load(Ordering::Relaxed)
    }

    /// Whether `picture` is this maker's: its id names a texture in this window's renderer. A picture
    /// kept from a lost device's maker is not, and is drawn again.
    pub(crate) fn owns(&self, picture: &MeshPicture) -> bool {
        // The picture's weak reference keeps the old renderer's allocation, so its address is never
        // reused by a later renderer while the picture lives.
        std::ptr::eq(picture.window.as_ptr(), Arc::as_ptr(&self.window))
    }

    /// Asks for `meshes` (in points on screen, `ppp` pixels to the point) to be drawn into the pixels
    /// from `origin` of `size`, reusing `slot`'s texture while its size stays. The answer is the callback
    /// that draws them, for the caller to add to the frame before the picture's own mesh: the window
    /// prepares it first, so the picture is drawn by then. None, asking nothing, when the size is over
    /// the device's side or the pixel cap, the meshes over its buffer size, or the device refuses the
    /// texture.
    pub(crate) fn draw<'a>(
        &self,
        slot: &mut Option<MeshPicture>,
        meshes: impl IntoIterator<Item = &'a egui::Mesh>,
        origin: [i32; 2],
        size: [u32; 2],
        ppp: f32,
    ) -> Option<egui::Shape> {
        let jobs = self.jobs(meshes, origin, size, ppp)?;
        let mut picture = match slot.take().filter(|kept| self.owns(kept)) {
            Some(kept) if kept.size == size => kept,
            old => self.texture(size, old)?,
        };
        picture.asked += 1;
        #[cfg(test)]
        self.shared.asks.fetch_add(1, Ordering::Relaxed);
        let draw = Draw {
            jobs,
            view: picture.view.clone(),
            size,
            ppp,
            generation: picture.asked,
            drawn: Arc::clone(&picture.drawn),
            shared: Arc::clone(&self.shared),
            options: self.options,
        };
        *slot = Some(picture);
        Some(egui::Shape::Callback(egui_wgpu::Callback::new_paint_callback(egui::Rect::ZERO, draw)))
    }

    /// [`MeshPictures::draw`] done here and now, on a thread beside the window's, with an offscreen renderer
    /// of its own: nothing of the window's is locked or waited for, but the device's own queue. The picture
    /// is drawn when this returns. None when `draw` asks nothing, or the device refuses the draw.
    pub(crate) fn draw_beside<'a>(
        &self,
        meshes: impl IntoIterator<Item = &'a egui::Mesh>,
        origin: [i32; 2],
        size: [u32; 2],
        ppp: f32,
    ) -> Option<DrawnPicture> {
        let jobs = self.jobs(meshes, origin, size, ppp)?;
        let (texture, view) = self.blank(size)?;
        #[cfg(test)]
        self.shared.asks.fetch_add(1, Ordering::Relaxed);
        let mut beside = self.shared.beside.lock().unwrap_or_else(PoisonError::into_inner);
        let renderer = beside.get_or_insert_with(|| offscreen(&self.device, &self.queue, self.options));
        let drawn = draw_jobs(renderer, &self.device, &self.queue, &jobs, &view, size, ppp, &self.shared);
        drawn.then(|| DrawnPicture { texture, view, size, window: Arc::downgrade(&self.window) })
    }

    /// `drawn` as a picture of this window, for the window's thread to show. None when it was drawn for
    /// another device, now lost.
    pub(crate) fn take(&self, drawn: DrawnPicture) -> Option<MeshPicture> {
        let DrawnPicture { texture, view, size, window } = drawn;
        if !std::ptr::eq(window.as_ptr(), Arc::as_ptr(&self.window)) {
            return None;
        }
        let id = self.window.write().register_native_texture(&self.device, &view, wgpu::FilterMode::Linear);
        Some(MeshPicture { id, texture, view, size, asked: 1, drawn: Arc::new(AtomicU64::new(1)), window })
    }

    /// `meshes` moved to the pixels from `origin`, for a picture of `size` to draw. None when the size is
    /// over the device's side or the pixel cap, or the meshes over its buffer size.
    fn jobs<'a>(
        &self,
        meshes: impl IntoIterator<Item = &'a egui::Mesh>,
        origin: [i32; 2],
        size: [u32; 2],
        ppp: f32,
    ) -> Option<Arc<[ClippedPrimitive]>> {
        if !self.fits(size) || !(ppp.is_finite() && ppp > 0.0) {
            return None;
        }
        let meshes: Vec<&egui::Mesh> = meshes.into_iter().collect();
        // egui-wgpu can't take more than one buffer of each: checked here, before anything is copied.
        let bytes = |each: fn(&egui::Mesh) -> usize| meshes.iter().map(|mesh| each(mesh) as u64).sum::<u64>();
        let vertex_bytes = bytes(|mesh| mesh.vertices.len() * size_of::<Vertex>());
        let index_bytes = bytes(|mesh| mesh.indices.len() * size_of::<u32>());
        if vertex_bytes.max(index_bytes) > self.max_buffer {
            return None;
        }
        let shift = egui::vec2(-(origin[0] as f32), -(origin[1] as f32)) / ppp;
        let clip = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32) / ppp);
        let jobs = meshes.into_iter().map(|mesh| {
            let mut moved = mesh.clone();
            moved.translate(shift);
            ClippedPrimitive { clip_rect: clip, primitive: Primitive::Mesh(moved) }
        });
        Some(jobs.collect())
    }

    /// A texture of `size` for a picture, keeping `old`'s id when there is one. None, with the cap
    /// halved, when the device can't make it. It is sampled between its pixels, for a sheet that shows it
    /// stretched while it zooms (#37713); shown pixel for pixel, that is its own pixels.
    fn texture(&self, size: [u32; 2], old: Option<MeshPicture>) -> Option<MeshPicture> {
        let (texture, view) = self.blank(size)?;
        let mut window = self.window.write();
        let id = match old {
            Some(mut old) => {
                window.update_egui_texture_from_wgpu_texture(&self.device, &view, wgpu::FilterMode::Linear, old.id);
                // The id now names the new texture: the old picture must not free it.
                old.window = Weak::new();
                old.id
            }
            None => window.register_native_texture(&self.device, &view, wgpu::FilterMode::Linear),
        };
        Some(MeshPicture { id, texture, view, size, asked: 0, drawn: Arc::new(AtomicU64::new(0)), window: Arc::downgrade(&self.window) })
    }

    /// An empty texture of `size` to draw a picture into. None, with the cap halved, when the device can't
    /// make it.
    fn blank(&self, size: [u32; 2]) -> Option<(wgpu::Texture, wgpu::TextureView)> {
        #[cfg(not(target_arch = "wasm32"))]
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mesh picture"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        #[cfg(not(target_arch = "wasm32"))]
        if pollster::block_on(scope.pop()).is_some() {
            let pixels = u64::from(size[0]) * u64::from(size[1]);
            self.shared.max_pixels.fetch_min(pixels / 2, Ordering::Relaxed);
            return None;
        }
        #[cfg(test)]
        self.shared.textures_made.fetch_add(1, Ordering::Relaxed);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Some((texture, view))
    }

    #[cfg(test)]
    pub(crate) fn textures_made(&self) -> u64 {
        self.shared.textures_made.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn asks(&self) -> u64 {
        self.shared.asks.load(Ordering::Relaxed)
    }

    /// Makes the maker refuse every picture after this, as a device short of memory does.
    #[cfg(test)]
    pub(crate) fn refuse_pictures(&self) {
        self.shared.max_pixels.store(0, Ordering::Relaxed);
    }

    /// Makes the device refuse every draw after this once its texture exists, as one short of memory
    /// for the offscreen renderer's buffers does.
    #[cfg(test)]
    pub(crate) fn refuse_draws(&self) {
        self.shared.refuse_draws.store(true, Ordering::Relaxed);
    }
}

/// The window's offscreen renderer, kept in its own renderer's callback resources: made on the first
/// picture ([`offscreen`]).
struct Offscreen(egui_wgpu::Renderer);

/// A renderer that draws pictures, with texel (0, 0) of its first texture white, the only texel the
/// pictured meshes sample.
fn offscreen(device: &wgpu::Device, queue: &wgpu::Queue, options: egui_wgpu::RendererOptions) -> egui_wgpu::Renderer {
    let mut renderer = egui_wgpu::Renderer::new(device, FORMAT, options);
    let white = egui::ImageData::Color(Arc::new(egui::ColorImage::filled([1, 1], egui::Color32::WHITE)));
    renderer.update_texture(device, queue, egui::TextureId::default(), &egui::epaint::ImageDelta::full(white, egui::TextureOptions::NEAREST));
    renderer
}

/// Draws `jobs` over the cleared `view` of `size` pixels, on an encoder of its own submitted at once.
/// False when the device refused the draw: the pixel cap then drops below half its pixels, as for a
/// refused texture, so the next ask for a picture that size is refused and the sheet paints its meshes
/// rather than this texture as wgpu left it.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(target_arch = "wasm32", allow(unused_variables, reason = "a browser says only later whether it drew, and gets no maker"))]
fn draw_jobs(
    renderer: &mut egui_wgpu::Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    jobs: &[ClippedPrimitive],
    view: &wgpu::TextureView,
    size: [u32; 2],
    ppp: f32,
    shared: &Shared,
) -> bool {
    // The device's answer to the draw, for this thread's calls alone: popped in the opposite order.
    #[cfg(not(target_arch = "wasm32"))]
    let (memory, validation) = (device.push_error_scope(wgpu::ErrorFilter::OutOfMemory), device.push_error_scope(wgpu::ErrorFilter::Validation));
    let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: ppp };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("mesh picture") });
    let extra = renderer.update_buffers(device, queue, &mut encoder, jobs, &screen);
    {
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
        renderer.render(&mut pass, jobs, &screen);
    }
    queue.submit(extra.into_iter().chain([encoder.finish()]));
    #[cfg(not(target_arch = "wasm32"))]
    {
        let invalid = pollster::block_on(validation.pop()).is_some();
        let short = pollster::block_on(memory.pop()).is_some();
        #[cfg(test)]
        let short = short || shared.refuse_draws.load(Ordering::Relaxed);
        if short || invalid {
            let pixels = u64::from(size[0]) * u64::from(size[1]);
            shared.max_pixels.fetch_min(pixels / 2, Ordering::Relaxed);
            return false;
        }
    }
    true
}

/// One draw of a picture, done while the window prepares its callbacks.
struct Draw {
    jobs: Arc<[ClippedPrimitive]>,
    view: wgpu::TextureView,
    size: [u32; 2],
    ppp: f32,
    generation: u64,
    drawn: Arc<AtomicU64>,
    shared: Arc<Shared>,
    options: egui_wgpu::RendererOptions,
}

impl egui_wgpu::CallbackTrait for Draw {
    /// Draws the meshes on its own encoder and submits them at once, so the picture lands even when the
    /// window's frame is dropped after this.
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if resources.get::<Offscreen>().is_none() {
            resources.insert(Offscreen(offscreen(device, queue, self.options)));
        }
        let Some(Offscreen(renderer)) = resources.get_mut::<Offscreen>() else { return Vec::new() };
        if draw_jobs(renderer, device, queue, &self.jobs, &self.view, self.size, self.ppp, &self.shared) {
            self.drawn.fetch_max(self.generation, Ordering::Release);
        }
        Vec::new()
    }

    fn paint(&self, _info: egui::epaint::PaintCallbackInfo, _pass: &mut wgpu::RenderPass<'static>, _resources: &egui_wgpu::CallbackResources) {}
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
    }

    impl Window {
        /// None, the test skipping, on a machine without a GPU adapter.
        pub(crate) fn new() -> Option<Self> {
            let Some((_, device, queue)) = offscreen_device() else {
                assert!(std::env::var_os("SOLIDCRAFT_REQUIRE_GPU").is_none(), "GPU adapter required");
                eprintln!("skipped: no admitted adapter/device");
                return None;
            };
            let renderer = offscreen(&device, &queue, OPTIONS);
            Some(Self { device, queue, renderer: Arc::new(RwLock::new(renderer)) })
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
            MeshPictures::from_parts(&self.device, &self.queue, &self.renderer, FORMAT, OPTIONS)
        }

        /// `jobs` painted by the window into a fresh target of `size`, cleared to opaque black, its
        /// callbacks prepared first (as the runners do), read back. `submit` false drops the frame's
        /// encoder unsubmitted after the callbacks were prepared.
        pub(crate) fn paint(&self, jobs: &[ClippedPrimitive], size: [u32; 2], ppp: f32, submit: bool) -> Vec<u8> {
            let target = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("test window"),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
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
            if submit {
                self.queue.submit(extra.into_iter().chain([encoder.finish()]));
            }
            self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            read_egui_pixels(&self.device, &self.queue, &target)
        }
    }
}

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
mod tests {
    use super::super::test_support::read_egui_pixels;
    use super::test_window::{OPTIONS, Window};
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
                Primitive::Callback(_) | Primitive::Clear(_) => None,
            })
            .collect()
    }

    fn mesh_job(mesh: egui::Mesh) -> ClippedPrimitive {
        ClippedPrimitive { clip_rect: egui::Rect::EVERYTHING, primitive: Primitive::Mesh(mesh) }
    }

    fn callback_job(shape: egui::Shape) -> ClippedPrimitive {
        let egui::Shape::Callback(callback) = shape else { panic!("a draw is a callback") };
        ClippedPrimitive { clip_rect: egui::Rect::EVERYTHING, primitive: Primitive::Callback(callback) }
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

    /// The picture is what egui draws of the same meshes (#32723), within one 8-bit step, at 1, 1.25
    /// and 2 pixels to the point, with the picture at the corner, at an odd offset, and starting before
    /// the screen (part of the meshes off it).
    #[test]
    fn a_mesh_picture_is_what_egui_draws_of_the_same_meshes() {
        let Some(window) = Window::new() else { return };
        let pictures = window.pictures().unwrap();
        for ppp in [1.0, 1.25, 2.0] {
            let screen = [160u32, 120];
            let meshes = ink(ppp);
            let direct = window.paint(&meshes.iter().cloned().map(mesh_job).collect::<Vec<_>>(), screen, ppp, true);
            for origin in [[0, 0], [3, 5], [-7, -4]] {
                let mut slot = None;
                let size = [(screen[0] as i32 - origin[0]) as u32, (screen[1] as i32 - origin[1]) as u32];
                let draw = pictures.draw(&mut slot, &meshes, origin, size, ppp).expect("drawn");
                window.paint(&[callback_job(draw)], screen, ppp, true);
                let picture = slot.as_ref().unwrap();
                assert!(picture.landed(), "the picture landed");
                let shown = window.paint(&[mesh_job(picture_mesh(picture, origin, ppp))], screen, ppp, true);
                let difference = max_difference(&direct, &shown, screen[0], origin);
                assert!(difference <= 1, "ppp {ppp}, origin {origin:?}: {difference}");
            }
        }
    }

    /// A picture drawn on another thread is, pixel for pixel, the one the window draws while it prepares a
    /// frame, at the corner, at an odd offset and starting before the screen (#38658). It is drawn while the
    /// window's renderer is locked, as it is through a frame: the thread doesn't wait for it. The window
    /// takes it under an id of its own, and lets the texture go with it.
    #[test]
    fn a_picture_drawn_beside_the_window_is_the_one_the_window_draws() {
        let Some(window) = Window::new() else { return };
        let pictures = window.pictures().unwrap();
        for (ppp, origin) in [(1.0, [0, 0]), (1.25, [3, 5]), (2.0, [-7, -4])] {
            let mut slot = None;
            let draw = pictures.draw(&mut slot, &ink(ppp), origin, [150, 110], ppp).unwrap();
            window.paint(&[callback_job(draw)], [160, 120], ppp, true);
            let theirs = pictures.clone();
            let locked = window.renderer.write();
            let drawn = std::thread::spawn(move || theirs.draw_beside(&ink(ppp), origin, [150, 110], ppp)).join().unwrap().expect("drawn");
            drop(locked);
            let beside = pictures.take(drawn).expect("this window's");
            assert!(beside.landed() && pictures.owns(&beside));
            let read = |picture: &MeshPicture| read_egui_pixels(&window.device, &window.queue, &picture.texture);
            let (here, there) = (read(slot.as_ref().unwrap()), read(&beside));
            assert!(here.as_chunks::<4>().0.iter().any(|p| p[3] > 0), "something was drawn");
            assert!(here == there, "ppp {ppp}, origin {origin:?}: the two pictures differ");
            let id = beside.id;
            assert!(window.renderer.read().texture(&id).is_some());
            drop(beside);
            assert!(window.renderer.read().texture(&id).is_none(), "a dropped picture frees its texture");
        }
    }

    /// Beside the window too, a picture past the device or of a refused draw isn't made, and the refusal
    /// holds for the window's own; one drawn for a device since lost is not taken for the new one's.
    #[test]
    fn a_refused_or_lost_picture_drawn_beside_the_window_is_not_taken() {
        let (Some(window), Some(other)) = (Window::new(), Window::new()) else { return };
        let pictures = window.pictures().unwrap();
        assert!(pictures.draw_beside(&ink(1.0), [0, 0], [5000, 5000], 1.0).is_none(), "over the pixel cap");
        assert_eq!(pictures.textures_made(), 0);
        let drawn = pictures.draw_beside(&ink(1.0), [0, 0], [64, 64], 1.0).unwrap();
        assert!(other.pictures().unwrap().take(drawn).is_none(), "another window's");
        pictures.clone().refuse_draws();
        assert!(pictures.draw_beside(&ink(1.0), [0, 0], [64, 64], 1.0).is_none());
        assert!(!pictures.fits([64, 64]) && pictures.fits([32, 32]), "nor is that size asked for in the window");
    }

    /// The picture is submitted on its own, so it lands even when the window's frame is dropped after
    /// its callbacks were prepared.
    #[test]
    fn a_mesh_picture_lands_even_when_the_frame_is_dropped() {
        let Some(window) = Window::new() else { return };
        let pictures = window.pictures().unwrap();
        let mut slot = None;
        let draw = pictures.draw(&mut slot, &ink(1.0), [0, 0], [64, 64], 1.0).unwrap();
        window.paint(&[callback_job(draw)], [64, 64], 1.0, false);
        let picture = slot.as_ref().unwrap();
        assert!(picture.landed());
        let pixels = read_egui_pixels(&window.device, &window.queue, &picture.texture);
        assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0), "something was drawn on the picture");
    }

    /// A picture wider or taller than the device's side, over the pixel cap, or of meshes past the
    /// device's buffer size is refused: nothing is asked, nothing panics, and the slot stays empty.
    #[test]
    fn a_mesh_picture_too_large_for_the_device_is_refused() {
        let Some(window) = Window::new() else { return };
        let pictures = window.pictures().unwrap();
        let side = window.device.limits().max_texture_dimension_2d;
        let mut slot = None;
        for size in [[side + 1, 4], [4, side + 1], [0, 10], [5000, 5000]] {
            assert!(pictures.draw(&mut slot, &ink(1.0), [0, 0], size, 1.0).is_none(), "{size:?}");
        }
        assert!(pictures.draw(&mut slot, &ink(1.0), [0, 0], [8, 8], f32::NAN).is_none(), "a pixel scale that isn't a number");
        // A small buffer limit stands in for a device's: a real one would need gigabytes of vertices.
        let mut small = window.pictures().unwrap();
        small.max_buffer = 10 * size_of::<Vertex>() as u64;
        let vertex = Vertex { pos: egui::Pos2::ZERO, uv: egui::Pos2::ZERO, color: egui::Color32::WHITE };
        let eleven = egui::Mesh { vertices: vec![vertex; 11], ..Default::default() };
        assert!(small.draw(&mut slot, [&eleven], [0, 0], [8, 8], 1.0).is_none(), "meshes past the buffer size");
        assert!(slot.is_none());
        assert_eq!(pictures.textures_made() + small.textures_made(), 0);
        // egui-wgpu doubles a buffer it keeps: meshes up to half the device's limit never grow it past.
        assert_eq!(pictures.max_buffer, window.device.limits().max_buffer_size / 2);
    }

    /// A draw the device refuses never lands, and lowers the cap below half its pixels, so the sheet
    /// paints its meshes: here a target the device can't draw into.
    #[test]
    fn a_refused_draw_never_lands() {
        let Some(window) = Window::new() else { return };
        let pictures = window.pictures().unwrap();
        let mut slot = None;
        let _ = pictures.draw(&mut slot, &ink(1.0), [0, 0], [64, 64], 1.0).unwrap();
        let picture = slot.as_ref().unwrap();
        let unusable = window.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("not a render target"),
            size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let draw = Draw {
            jobs: ink(1.0).into_iter().map(mesh_job).collect(),
            view: unusable.create_view(&wgpu::TextureViewDescriptor::default()),
            size: [64, 64],
            ppp: 1.0,
            generation: picture.asked,
            drawn: Arc::clone(&picture.drawn),
            shared: Arc::clone(&pictures.shared),
            options: OPTIONS,
        };
        let shape = egui::Shape::Callback(egui_wgpu::Callback::new_paint_callback(egui::Rect::ZERO, draw));
        window.paint(&[callback_job(shape)], [64, 64], 1.0, true);
        assert!(!picture.landed());
        // Nor is a picture that size asked for again.
        assert!(!pictures.fits([64, 64]) && pictures.fits([32, 32]));
    }

    /// A window whose target is sRGB gets no pictures: egui blends there in another space.
    #[test]
    fn an_srgb_window_gets_no_mesh_pictures() {
        let Some(window) = Window::new() else { return };
        let maker = MeshPictures::from_parts(&window.device, &window.queue, &window.renderer, wgpu::TextureFormat::Rgba8UnormSrgb, OPTIONS);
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
            let _ = pictures.draw(&mut slot, &ink(1.0), [0, 0], [64, 48], 1.0).unwrap();
        }
        let id = slot.as_ref().unwrap().id;
        assert_eq!(pictures.textures_made(), 1);
        let _ = pictures.draw(&mut slot, &ink(1.0), [0, 0], [80, 48], 1.0).unwrap();
        assert_eq!((pictures.textures_made(), slot.as_ref().unwrap().id), (2, id));
        assert!(window.renderer.read().texture(&id).is_some(), "the id still names a texture");
        drop(slot.take());
        assert!(window.renderer.read().texture(&id).is_none(), "a dropped picture frees its texture");
    }
}
