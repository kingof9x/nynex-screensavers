//! # camo-gpu: drawing the scene on the graphics card
//!
//! The scene engine (`camo-core`) hands us a [`DrawList`]: a background colour
//! and a list of quads ("this part of that picture, placed like so"). This crate
//! paints that list with **wgpu**, a library that talks to the graphics card
//! through Direct3D 12 on Windows and Vulkan on Linux.
//!
//! ## The graphics card in four ideas
//! 1. **Device and queue** - the device creates things on the card; the queue
//!    sends it work. Both live in [`Gpu`], shared by every window.
//! 2. **Textures** - pictures stored on the card. We upload each coloured picture
//!    from the scene once, and again only when it is repainted.
//! 3. **Vertex buffer** - the list of triangle corners for this frame (two
//!    triangles per quad), each with a screen position and a picture position.
//! 4. **Pipeline** - the recipe for turning corners into pixels: which shader
//!    (`shader.wgsl`), which blending, which picture format.
//!
//! [`Painter`] holds 2-4 and [`Painter::paint`] does one frame.

use camo_core::{DrawList, ImageKey, RgbaImage, Scene};
use std::collections::HashMap;

// `pub use` lets the program use the same wgpu version without naming it again.
pub use wgpu;

/// The connection to the graphics card, shared by every window and wallpaper.
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// A new wgpu "instance" (the entry point to wgpu). Create this first, use it
    /// to make window surfaces, then call [`Gpu::new`] with one of them.
    pub fn instance() -> wgpu::Instance {
        // `from_env` lets you force a backend with WGPU_BACKEND=vulkan|dx12|gl
        // when troubleshooting a particular PC.
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
    }

    /// Find a graphics card that can draw into `surface` (or any card, if `None`,
    /// for drawing off-screen) and open it.
    ///
    /// `async fn` means the function can wait for the system without blocking;
    /// callers run it with `pollster::block_on(...)`.
    pub async fn new(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Gpu, String> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                // Screensavers and wallpapers should not wake up a power-hungry card.
                power_preference: wgpu::PowerPreference::LowPower,
                force_fallback_adapter: false,
                compatible_surface: surface,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no graphics card found: {e}"))?;
        // Ask for modest limits, except picture size: the atlas is 4096 wide.
        let limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("camo device"),
                required_features: wgpu::Features::empty(),
                required_limits: limits,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("could not open the graphics card: {e}"))?;
        Ok(Gpu { instance, adapter, device, queue })
    }
}

/// One corner of a triangle, as the shader expects it.
/// `#[repr(C)]` keeps the fields in this exact order in memory, and
/// `bytemuck::Pod` promises the struct is plain numbers, so it can be sent to
/// the card as raw bytes.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 2],
    uv: [f32; 2],
}

/// A picture uploaded to the card.
struct GpuImage {
    revision: u64,
    width: f64,
    height: f64,
    /// The bind group ties the texture and sampler together for the shader.
    bind_group: wgpu::BindGroup,
}

/// Paints draw lists into one kind of target (one pixel format).
pub struct Painter {
    pipeline: wgpu::RenderPipeline,
    image_layout: wgpu::BindGroupLayout,
    screen_buffer: wgpu::Buffer,
    screen_group: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    images: HashMap<ImageKey, GpuImage>,
    vertex_buffer: wgpu::Buffer,
    vertex_capacity: usize,
}

impl Painter {
    /// Pick the best pixel format from what a window surface offers. We want a
    /// *non*-sRGB format: the palette colours are already sRGB values and the
    /// browser blends in sRGB too, so this keeps colours identical to the demo.
    pub fn choose_format(formats: &[wgpu::TextureFormat]) -> wgpu::TextureFormat {
        formats.iter().copied().find(|f| !f.is_srgb()).or(formats.first().copied()).unwrap_or(wgpu::TextureFormat::Bgra8Unorm)
    }

    /// Set up everything that does not change from frame to frame.
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Painter {
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));

        // Group 0: the screen size, one small "uniform" buffer.
        let screen_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("screen layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let screen_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screen size"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let screen_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("screen group"),
            layout: &screen_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: screen_buffer.as_entire_binding() }],
        });

        // Group 1: one picture and how to sample it.
        let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("image layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        // Smooth ("linear") sampling, with smaller copies (mipmaps) used when a
        // picture is drawn small, so edges don't shimmer.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("smooth sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("camo pipeline layout"),
            bind_group_layouts: &[Some(&screen_layout), Some(&image_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("camo pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2],
                })],
            },
            primitive: wgpu::PrimitiveState::default(), // plain triangles, no culling
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // "Premultiplied alpha" blending: new = src + old * (1 - src.alpha).
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let vertex_capacity = 6 * 512;
        let vertex_buffer = Self::make_vertex_buffer(device, vertex_capacity);
        Painter { pipeline, image_layout, screen_buffer, screen_group, sampler, images: HashMap::new(), vertex_buffer, vertex_capacity }
    }

    fn make_vertex_buffer(device: &wgpu::Device, vertices: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camo vertices"),
            size: (vertices * std::mem::size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Upload any picture the draw list uses that is new or has been repainted.
    fn sync_images(&mut self, gpu: &Gpu, scene: &Scene, list: &DrawList) {
        for quad in &list.quads {
            let Some(shared) = scene.image(&quad.image) else { continue };
            if self.images.get(&quad.image).map(|g| g.revision) == Some(shared.revision) {
                continue; // already up to date
            }
            let bind_group = self.upload(gpu, &shared.image);
            self.images.insert(
                quad.image,
                GpuImage { revision: shared.revision, width: shared.image.width as f64, height: shared.image.height as f64, bind_group },
            );
        }
        // Forget pictures the scene no longer has (e.g. after a palette change).
        self.images.retain(|key, _| scene.image(key).is_some());
    }

    /// Copy one picture (and its smaller mipmap copies) to the card.
    fn upload(&self, gpu: &Gpu, img: &RgbaImage) -> wgpu::BindGroup {
        let levels = mip_chain(img);
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("camo picture"),
            size: wgpu::Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, pic) in levels.iter().enumerate() {
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &pic.pixels,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * pic.width), rows_per_image: Some(pic.height) },
                wgpu::Extent3d { width: pic.width, height: pic.height, depth_or_array_layers: 1 },
            );
        }
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camo picture group"),
            layout: &self.image_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        })
    }

    /// Paint one frame into `target` (a window's current frame, or an off-screen
    /// texture).
    pub fn paint(&mut self, gpu: &Gpu, scene: &Scene, list: &DrawList, target: &wgpu::TextureView) {
        self.sync_images(gpu, scene, list);

        // Build the triangle corners, and group consecutive quads that use the
        // same picture into one "batch" (fewer, bigger draw calls are faster).
        let mut vertices: Vec<Vertex> = Vec::with_capacity(list.quads.len() * 6);
        let mut batches: Vec<(ImageKey, u32, u32)> = Vec::new(); // (picture, first, count)
        for quad in &list.quads {
            let Some(img) = self.images.get(&quad.image) else { continue };
            let [sx, sy, sw, sh] = quad.src;
            let corner = |u: f64, v: f64| {
                let (x, y) = quad.transform.apply(u, v);
                Vertex { pos: [x as f32, y as f32], uv: [((sx + u) / img.width) as f32, ((sy + v) / img.height) as f32] }
            };
            let (a, b, c, d) = (corner(0.0, 0.0), corner(sw, 0.0), corner(sw, sh), corner(0.0, sh));
            let first = vertices.len() as u32;
            vertices.extend_from_slice(&[a, b, c, a, c, d]);
            match batches.last_mut() {
                Some((key, _, count)) if *key == quad.image => *count += 6,
                _ => batches.push((quad.image, first, 6)),
            }
        }

        // Grow the vertex buffer if this frame has more corners than ever before.
        if vertices.len() > self.vertex_capacity {
            self.vertex_capacity = vertices.len().next_power_of_two();
            self.vertex_buffer = Self::make_vertex_buffer(&gpu.device, self.vertex_capacity);
        }
        gpu.queue.write_buffer(&self.vertex_buffer, 0, bytemuck::cast_slice(&vertices));
        let screen = [list.width as f32, list.height as f32, 0.0, 0.0];
        gpu.queue.write_buffer(&self.screen_buffer, 0, bytemuck::cast_slice(&screen));

        // Record the drawing commands, then send them to the card.
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("camo frame") });
        {
            // The braces end the render pass before `encoder.finish()` below.
            let [r, g, b] = list.clear;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("camo pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: r as f64 / 255.0, g: g as f64 / 255.0, b: b as f64 / 255.0, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.screen_group, &[]);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            for (key, first, count) in batches {
                pass.set_bind_group(1, &self.images[&key].bind_group, &[]);
                pass.draw(first..first + count, 0..1);
            }
        }
        gpu.queue.submit(Some(encoder.finish()));
    }
}

/// A window (or wallpaper layer) that the painter draws into.
pub struct WindowTarget<'w> {
    pub surface: wgpu::Surface<'w>,
    pub config: wgpu::SurfaceConfiguration,
}

impl<'w> WindowTarget<'w> {
    /// Configure `surface` for drawing at `width x height`. `vsync` waits for the
    /// screen's refresh, which keeps animation smooth and saves power.
    pub fn new(gpu: &Gpu, surface: wgpu::Surface<'w>, width: u32, height: u32, vsync: bool) -> WindowTarget<'w> {
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = Painter::choose_format(&caps.formats);
        let present_mode = if vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync };
        let alpha_mode = caps.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Auto);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&gpu.device, &config);
        WindowTarget { surface, config }
    }

    /// The window changed size.
    pub fn resize(&mut self, gpu: &Gpu, width: u32, height: u32) {
        if width == 0 || height == 0 || (width == self.config.width && height == self.config.height) {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&gpu.device, &self.config);
    }

    /// Draw the scene's next frame into this window and show it.
    pub fn draw(&mut self, gpu: &Gpu, painter: &mut Painter, scene: &mut Scene) {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                // The window changed under us: set it up again and skip this frame.
                self.surface.configure(&gpu.device, &self.config);
                return;
            }
            _ => return, // hidden, busy or timed out: just skip this frame
        };
        let list = scene.frame(self.config.width, self.config.height);
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        painter.paint(gpu, scene, &list, &view);
        gpu.queue.present(frame);
    }
}

/// Premultiply a picture and build its mipmap chain: the picture, then copies at
/// half size, quarter size, ... down to 1 pixel. Each smaller copy averages 2x2
/// pixels of the one before.
fn mip_chain(img: &RgbaImage) -> Vec<RgbaImage> {
    let mut first = img.clone();
    for px in first.pixels.chunks_exact_mut(4) {
        let a = px[3] as u32;
        for c in &mut px[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
    let mut levels = vec![first];
    loop {
        let prev = levels.last().expect("there is always a first level");
        if prev.width == 1 && prev.height == 1 {
            break;
        }
        let (w, h) = ((prev.width / 2).max(1), (prev.height / 2).max(1));
        let mut next = RgbaImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0u32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let px = prev.get((2 * x + dx).min(prev.width - 1), (2 * y + dy).min(prev.height - 1));
                    // `zip` walks the two lists side by side.
                    for (total, value) in sum.iter_mut().zip(px) {
                        *total += value as u32;
                    }
                }
                let i = next.index(x, y);
                for (c, total) in sum.iter().enumerate() {
                    next.pixels[i + c] = ((total + 2) / 4) as u8;
                }
            }
        }
        levels.push(next);
    }
    levels
}

/// Paint one frame off-screen and read it back (used by the tests, and handy for
/// checking a PC's graphics card from the command line).
pub fn render_offscreen(gpu: &Gpu, scene: &mut Scene, width: u32, height: u32) -> RgbaImage {
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut painter = Painter::new(gpu, format);
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let list = scene.frame(width, height);
    painter.paint(gpu, scene, &list, &texture.create_view(&Default::default()));

    // Copy the picture into a buffer the CPU can read. Rows must be padded to a
    // multiple of 256 bytes for this copy.
    let row = (width * 4).div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(height) },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    gpu.queue.submit(Some(encoder.finish()));
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let data = buffer.slice(..).get_mapped_range().expect("the read-back buffer is mapped");
    let mut out = RgbaImage::new(width, height);
    for y in 0..height as usize {
        let src = &data[y * row as usize..y * row as usize + width as usize * 4];
        out.pixels[y * width as usize * 4..(y + 1) * width as usize * 4].copy_from_slice(src);
    }
    out
}
