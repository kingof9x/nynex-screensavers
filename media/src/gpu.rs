//! Drawing on the graphics card with **wgpu**, which talks to Direct3D 12, Vulkan or
//! OpenGL for us.
//!
//! * [`Gpu`]: the card itself.
//! * [`Painter`]: the six looks made ready for one kind of screen. Making them takes
//!   the graphics driver a moment, so a background thread does it.
//! * [`Canvas`]: what one window needs of its own: its copy of the picture being shown
//!   and the wet paint's running simulation.
//! * [`WindowTarget`]: a window's drawing surface.
//!
//! Every look covers the whole screen with one triangle, and a small program (the
//! shader) works out the colour of each pixel.

use crate::looks::{Look, LOOKS};
use crate::music::{Motion, BANDS};
use crate::show::{Shot, Show};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The simulation's pictures hold fractions, not just 0 to 255.
const SIM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The uniform block in `head.glsl`, in bytes.
const BLOCK: u64 = 112;
/// Simulation steps to catch up in one frame at most, so a slow frame can't make the next slower.
const MOST_STEPS: u64 = 4;

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    pub fn instance() -> wgpu::Instance {
        // WGPU_BACKEND=vulkan|dx12|gl forces one when looking into a problem.
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
    }

    /// Open a graphics card that can draw into `surface` (or any, for drawing off screen).
    pub async fn new(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Gpu, String> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                // A screensaver should not wake up a power-hungry card.
                power_preference: wgpu::PowerPreference::LowPower,
                force_fallback_adapter: false,
                compatible_surface: surface,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no graphics card found: {e}"))?;
        let limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor { label: Some("rusty media"), required_limits: limits, ..Default::default() })
            .await
            .map_err(|e| format!("could not open the graphics card: {e}"))?;
        Ok(Gpu { instance, adapter, device, queue })
    }
}

/// A look's two programs: the picture, and its simulation if it has one.
struct Made {
    draw: wgpu::RenderPipeline,
    sim: Option<wgpu::RenderPipeline>,
}

type Shelf = Arc<Mutex<HashMap<&'static str, Result<Arc<Made>, String>>>>;

pub struct Painter {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    blank: wgpu::TextureView,
    srgb: bool,
    made: Shelf,
    maker: Option<std::thread::JoinHandle<()>>,
}

const VERTEX: &str = "@vertex fn main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}";

impl Painter {
    /// The colours are ready for the screen as they are, so prefer a format that
    /// doesn't convert them.
    pub fn choose_format(formats: &[wgpu::TextureFormat]) -> wgpu::TextureFormat {
        formats.iter().copied().find(|f| !f.is_srgb()).or(formats.first().copied()).unwrap_or(wgpu::TextureFormat::Bgra8Unorm)
    }

    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Painter {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let picture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("look"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                ),
                entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(2, picture),
                entry(3, picture),
                entry(4, picture),
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("smooth"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let made = Shelf::default();
        let (dev, lay, shelf) = (device.clone(), layout.clone(), made.clone());
        let maker = std::thread::spawn(move || {
            for look in &LOOKS {
                let r = make(&dev, &lay, look, format).map(Arc::new);
                if let Err(e) = &r {
                    crate::live::control::log("crash.log", &format!("the look {} could not be made: {e}", look.key));
                }
                shelf.lock().unwrap().insert(look.key, r);
            }
        });
        let blank = texture(device, 1, 1, wgpu::TextureFormat::Rgba8Unorm, false).create_view(&Default::default());
        Painter { layout, sampler, blank, srgb: format.is_srgb(), made, maker: Some(maker) }
    }

    /// Wait until every look is ready (for still images), or say what went wrong.
    pub fn wait(&mut self) -> Result<(), String> {
        if let Some(m) = self.maker.take() {
            m.join().map_err(|_| "making the looks crashed")?;
        }
        self.made.lock().unwrap().values().find_map(|r| r.as_ref().err()).map_or(Ok(()), |e| Err(e.clone()))
    }

    fn get(&self, look: &Look) -> Option<Arc<Made>> {
        self.made.lock().unwrap().get(look.key)?.as_ref().ok().cloned()
    }
}

fn make(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, look: &Look, format: wgpu::TextureFormat) -> Result<Made, String> {
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let vertex = device
        .create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("full screen"), source: wgpu::ShaderSource::Wgsl(VERTEX.into()) });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("look"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let pipeline = |source: String, format, blend| {
        let fragment = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(look.key),
            source: wgpu::ShaderSource::Glsl { shader: source.into(), stage: wgpu::naga::ShaderStage::Fragment, defines: &[] },
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(look.key),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &vertex, entry_point: Some("main"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &fragment,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    let made = Made {
        draw: pipeline(look.source(), format, Some(wgpu::BlendState::ALPHA_BLENDING)),
        sim: look.sim_source().map(|s| pipeline(s, SIM_FORMAT, None)),
    };
    match pollster::block_on(scope.pop()) {
        Some(e) => Err(e.to_string()),
        None => Ok(made),
    }
}

fn texture(device: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat, drawn: bool) -> wgpu::Texture {
    let extra = if drawn { wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC } else { wgpu::TextureUsages::empty() };
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | extra,
        view_formats: &[],
    })
}

fn upload(queue: &wgpu::Queue, to: &wgpu::Texture, bytes: &[u8], bytes_per_pixel: u32) {
    queue.write_texture(
        to.as_image_copy(),
        bytes,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(to.width() * bytes_per_pixel), rows_per_image: Some(to.height()) },
        to.size(),
    );
}

/// The wet paint's two pictures: each step reads one and writes the other.
struct Sim {
    pictures: [wgpu::TextureView; 2],
    size: [u32; 2],
    /// Which picture is newest, and up to which of the show's steps it has got.
    newest: usize,
    done: u64,
}

/// One layer's things on the card.
struct Held {
    draw_block: wgpu::Buffer,
    sim_block: wgpu::Buffer,
    picture: wgpu::Texture,
    picture_id: u64,
    sim: Option<Sim>,
}

pub struct Canvas {
    bands: wgpu::Texture,
    layers: HashMap<u64, Held>,
}

impl Canvas {
    pub fn new(device: &wgpu::Device) -> Canvas {
        Canvas { bands: texture(device, BANDS as u32, 1, wgpu::TextureFormat::R8Unorm, false), layers: HashMap::new() }
    }

    /// Draw the show's frame into `target`, of the given width and height.
    pub fn paint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        p: &Painter,
        show: &Show,
        target: &wgpu::TextureView,
        [w, h]: [u32; 2],
    ) {
        let shots = show.shots();
        let motion = show.motion();
        // Forget layers that have gone.
        self.layers.retain(|id, _| shots.iter().any(|s| s.layer == *id));
        let bands = motion.bands.map(|b| (b.clamp(0.0, 1.0) * 255.0) as u8);
        upload(queue, &self.bands, &bands, 1);
        let bands = self.bands.create_view(&Default::default());

        let mut commands = device.create_command_encoder(&Default::default());
        let mut draws = vec![];
        for shot in &shots {
            let Some(made) = p.get(shot.look) else { continue };
            let held = self.layers.entry(shot.layer).or_insert_with(|| {
                let block = || {
                    device.create_buffer(&wgpu::BufferDescriptor {
                        label: None,
                        size: BLOCK,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                };
                Held { draw_block: block(), sim_block: block(), picture: picture_texture(device, shot), picture_id: 0, sim: None }
            });
            if held.picture_id != shot.picture.id {
                if [held.picture.width(), held.picture.height()] != [shot.picture.w, shot.picture.h] {
                    held.picture = picture_texture(device, shot);
                }
                upload(queue, &held.picture, &shot.picture.rgba, 4);
                held.picture_id = shot.picture.id;
            }
            let picture = held.picture.create_view(&Default::default());
            let bind = |block: &wgpu::Buffer, sim: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &p.layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: block.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&p.sampler) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&bands) },
                        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(sim) },
                        wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&picture) },
                    ],
                })
            };

            if let Some(step) = &made.sim {
                // Half the screen's size: paint is soft, and it's a quarter of the work.
                let size = [(w / 2).max(480), (h / 2).max(270)];
                let mut fresh = false;
                if held.sim.as_ref().is_none_or(|s| s.size != size) {
                    let new = || texture(device, size[0], size[1], SIM_FORMAT, true).create_view(&Default::default());
                    held.sim = Some(Sim { pictures: [new(), new()], size, newest: 0, done: show.steps });
                    fresh = true;
                }
                if let Some(sim) = held.sim.as_mut() {
                    // The first step only copies the picture in.
                    let steps = if fresh { 1 } else { show.steps.saturating_sub(sim.done).min(MOST_STEPS) };
                    sim.done = show.steps;
                    if steps > 0 {
                        let block = block(shot, motion, [size[0], size[1]], [w, h], Pass::Sim { fresh });
                        queue.write_buffer(&held.sim_block, 0, &block);
                    }
                    for _ in 0..steps {
                        let (from, to) = (sim.newest, 1 - sim.newest);
                        let group = bind(&held.sim_block, &sim.pictures[from]);
                        let mut pass = begin(&mut commands, &sim.pictures[to]);
                        pass.set_pipeline(step);
                        pass.set_bind_group(0, &group, &[]);
                        pass.draw(0..3, 0..1);
                        drop(pass);
                        sim.newest = to;
                    }
                }
            }
            queue.write_buffer(&held.draw_block, 0, &block(shot, motion, [w, h], [w, h], Pass::Screen { srgb: p.srgb }));
            let sim = held.sim.as_ref().map_or(&p.blank, |s| &s.pictures[s.newest]);
            draws.push((bind(&held.draw_block, sim), made));
        }

        let mut pass = begin(&mut commands, target);
        for (group, made) in &draws {
            pass.set_pipeline(&made.draw);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
        drop(pass);
        queue.submit(Some(commands.finish()));
    }
}

fn picture_texture(device: &wgpu::Device, shot: &Shot) -> wgpu::Texture {
    texture(device, shot.picture.w, shot.picture.h, wgpu::TextureFormat::Rgba8Unorm, false)
}

/// Start drawing into `target`, black to begin with.
fn begin<'a>(commands: &'a mut wgpu::CommandEncoder, target: &wgpu::TextureView) -> wgpu::RenderPass<'a> {
    commands.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
        })],
        ..Default::default()
    })
}

enum Pass {
    Sim { fresh: bool },
    Screen { srgb: bool },
}

/// Which part of a `w` by `h` picture covers the screen, its middle kept: where it starts
/// and how far it goes, counting up from the picture's bottom as the shaders do.
fn cover(w: u32, h: u32, screen: [u32; 2]) -> [f32; 4] {
    let (a, s) = (w as f32 / h.max(1) as f32, screen[0] as f32 / screen[1].max(1) as f32);
    let (sx, sy) = if a > s { (s / a, 1.0) } else { (1.0, a / s) };
    [(1.0 - sx) / 2.0, (1.0 + sy) / 2.0, sx, -sy]
}

/// The bytes of the uniform block in `head.glsl`, in its order.
fn block(shot: &Shot, m: &Motion, size: [u32; 2], screen: [u32; 2], pass: Pass) -> Vec<u8> {
    let [w, h] = size.map(|x| x as f32);
    let mut k = cover(shot.picture.w, shot.picture.h, screen);
    if shot.look.key == "plain" {
        // The slow drift: a little closer in, wandering about the middle.
        let t = shot.age as f32;
        let part = 1.0 - 0.07 * shot.knobs[0];
        let room = (1.0 - part) / 2.0;
        let start = shot.layer as f32 * 2.4;
        for (i, at) in [(0, (t * 0.061 + start).sin()), (1, (t * 0.043 + start * 1.7).cos())] {
            k[i] += k[i + 2] * room * (1.0 + 0.95 * at);
            k[i + 2] *= part;
        }
    }
    let (reset, flip, lin) = match pass {
        Pass::Sim { fresh } => (fresh as u32 as f32, 0.0, 0.0),
        Pass::Screen { srgb } => (0.0, 1.0, srgb as u32 as f32),
    };
    let mut v: Vec<f32> = vec![w, h, 0.0, 0.0];
    v.extend(m.hits);
    v.extend([m.level, m.energy, 0.0, 0.0]);
    v.extend(k);
    v.extend(shot.knobs);
    v.extend([(m.t % 7200.0) as f32, (m.t / 2.0 % 25.0) as f32, reset, shot.fade]);
    // The last number is the whole number LZ: zero is the same bytes either way.
    v.extend([if w / h >= 1.2 { h } else { w / 1.2 }, flip, lin, 0.0]);
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}

/// A window (or wallpaper layer) to draw into.
pub struct WindowTarget<'w> {
    surface: wgpu::Surface<'w>,
    pub config: wgpu::SurfaceConfiguration,
    canvas: Canvas,
}

impl<'w> WindowTarget<'w> {
    pub fn new(gpu: &Gpu, surface: wgpu::Surface<'w>, width: u32, height: u32) -> WindowTarget<'w> {
        let caps = surface.get_capabilities(&gpu.adapter);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: Painter::choose_format(&caps.formats),
            width: width.max(1),
            height: height.max(1),
            // Keep in step with the screen's refresh: smooth, and no wasted power.
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&gpu.device, &config);
        WindowTarget { surface, config, canvas: Canvas::new(&gpu.device) }
    }

    pub fn resize(&mut self, gpu: &Gpu, width: u32, height: u32) {
        if width == 0 || height == 0 || (width == self.config.width && height == self.config.height) {
            return;
        }
        (self.config.width, self.config.height) = (width, height);
        self.surface.configure(&gpu.device, &self.config);
    }

    /// Draw the show's frame and put it on the screen.
    pub fn draw(&mut self, gpu: &Gpu, painter: &Painter, show: &Show) {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                // The window changed under us: set it up again and skip this frame.
                self.surface.configure(&gpu.device, &self.config);
                return;
            }
            _ => return, // hidden or busy: skip this frame
        };
        let view = frame.texture.create_view(&Default::default());
        self.canvas.paint(&gpu.device, &gpu.queue, painter, show, &view, [self.config.width, self.config.height]);
        gpu.queue.present(frame);
    }
}

/// A picture to draw into that isn't a window (the settings preview, still images).
pub fn off_screen(device: &wgpu::Device, w: u32, h: u32) -> wgpu::Texture {
    texture(device, w, h, wgpu::TextureFormat::Rgba8Unorm, true)
}

/// Read an off-screen picture back from the card.
pub fn read_back(gpu: &Gpu, from: &wgpu::Texture) -> Result<image::RgbaImage, String> {
    let (w, h) = (from.width(), from.height());
    // The card wants each row to be a multiple of 256 bytes.
    let row = (w * 4).div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut commands = gpu.device.create_command_encoder(&Default::default());
    commands.copy_texture_to_buffer(
        from.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
        },
        from.size(),
    );
    gpu.queue.submit(Some(commands.finish()));
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
    let data = buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
    let pixels: Vec<u8> = data.chunks(row as usize).flat_map(|r| &r[..w as usize * 4]).copied().collect();
    let mut img = image::RgbaImage::from_raw(w, h, pixels).ok_or("the picture came back short")?;
    img.pixels_mut().for_each(|p| p[3] = 255);
    Ok(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_cover_the_screen_with_their_middle() {
        // A wide picture on a square screen: its middle half, all its height, bottom up.
        assert_eq!(cover(200, 100, [100, 100]), [0.25, 1.0, 0.5, -1.0]);
        // An upright picture on an upright screen of the same shape: all of it.
        assert_eq!(cover(90, 160, [1080, 1920]), [0.0, 1.0, 1.0, -1.0]);
        assert_eq!(cover(100, 200, [100, 100]), [0.0, 0.75, 1.0, -0.5]);
    }
}
