//! Puts frames in the window.
//!
//! egui draws the text to a see-through texture. `screen.wgsl` spreads its glow, puts it over the
//! wallpaper, and shows the result with the bend and the scanlines of an old monitor.

use std::sync::Arc;

use egui::epaint::Primitive;
use egui::{ClippedPrimitive, Color32, TextureId, TexturesDelta};
use egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor, preferred_framebuffer_format};
use wgpu::util::DeviceExt;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

use crate::Error;
use crate::settings::{Effects, Fit};
use crate::wallpaper::Picture;

/// The bend at full curvature.
const MAX_BEND: f32 = 0.2;
/// The glow is faint, and 8 bits per channel would show steps in it.
const BLUR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// How much smaller than the window the frost is.
const FROST_SCALE: u32 = 8;

/// Made here and not by egui-wgpu, which keeps the drivers of all graphics cards loaded.
struct Gpu {
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    format: wgpu::TextureFormat,
}

impl Gpu {
    async fn new(instance: &wgpu::Instance, surface: &wgpu::Surface<'_>) -> Result<Self, Error> {
        let options = wgpu::RequestAdapterOptions {
            // Saves power. Also, on laptops with two GPUs this one usually drives the screen, and
            // Windows can squash frames by a few pixels when it copies them from the other one.
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(surface),
            ..Default::default()
        };
        let adapter = instance.request_adapter(&options).await?;
        let descriptor = wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits {
                max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
                ..Default::default()
            },
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        };
        let (device, queue) = adapter.request_device(&descriptor).await?;
        let format = preferred_framebuffer_format(&surface.get_capabilities(&adapter).formats)?;
        Ok(Self {
            renderer: Renderer::new(&device, format, RendererOptions::default()),
            adapter,
            device,
            queue,
            format,
        })
    }
}

pub struct Screen {
    window: Arc<Window>,
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    look: wgpu::Buffer,
    sampler: wgpu::Sampler,
    bind_layout: wgpu::BindGroupLayout,
    blur_x: wgpu::RenderPipeline,
    blur_y: wgpu::RenderPipeline,
    compose: wgpu::RenderPipeline,
    display: wgpu::RenderPipeline,
    targets: Targets,
    wallpaper: wgpu::TextureView,
    /// None without a wallpaper.
    wallpaper_size: Option<[u32; 2]>,
    /// egui's name for `Targets::frost`.
    frost: TextureId,
}

/// How to draw a frame, apart from what egui draws.
pub struct Look {
    pub effects: Effects,
    /// Opaque. Only light brighter than this glows.
    pub background: Color32,
    /// How much of the background color is under everything else, from 0 to 1.
    pub solid: f32,
    pub fit: Fit,
    pub wallpaper_opacity: f32,
}

type Step<'a> = (
    &'a wgpu::RenderPipeline,
    &'a wgpu::BindGroup,
    &'a wgpu::TextureView,
);

/// The textures between the steps, and what each step reads.
struct Targets {
    image: wgpu::TextureView,
    blurred_x: wgpu::TextureView,
    blurred: wgpu::TextureView,
    scene: wgpu::TextureView,
    frost_x: wgpu::TextureView,
    frost: wgpu::TextureView,
    image_input: wgpu::BindGroup,
    blurred_x_input: wgpu::BindGroup,
    compose_input: wgpu::BindGroup,
    scene_input: wgpu::BindGroup,
    blurred_input: wgpu::BindGroup,
    frost_x_input: wgpu::BindGroup,
}

impl Screen {
    pub fn new(event_loop: &ActiveEventLoop, window: Arc<Window>) -> Result<Self, Error> {
        let mut descriptor = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(
            event_loop.owned_display_handle(),
        ));
        descriptor.backends = wgpu::Backends::DX12;
        // The only kind of swapchain that can be see-through.
        descriptor.backend_options.dx12.presentation_system =
            wgpu::Dx12SwapchainKind::DxgiFromVisual;
        let instance = wgpu::Instance::new(descriptor);
        let surface = instance.create_surface(window.clone())?;
        let mut gpu = pollster::block_on(Gpu::new(&instance, &surface))?;

        let size = window.inner_size();
        let premultiplied = wgpu::CompositeAlphaMode::PreMultiplied;
        let default_config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or("The graphics card can't draw to this window.")?;
        let surface_config = wgpu::SurfaceConfiguration {
            format: gpu.format,
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: if surface
                .get_capabilities(&gpu.adapter)
                .alpha_modes
                .contains(&premultiplied)
            {
                premultiplied
            } else {
                default_config.alpha_mode
            },
            ..default_config
        };
        surface.configure(&gpu.device, &surface_config);

        let device = &gpu.device;
        let look = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("look"),
            contents: &[0; LOOK_SIZE],
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let uniform = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let filtering = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("screen"),
            entries: &[
                entry(0, uniform),
                entry(1, filtering),
                entry(2, texture),
                entry(3, texture),
                entry(4, texture),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("screen"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("screen.wgsl"));
        let pipeline = |entry_point, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry_point),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("corner"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let blur_x = pipeline("blur_x", BLUR_FORMAT);
        let blur_y = pipeline("blur_y", BLUR_FORMAT);
        let compose = pipeline("compose", gpu.format);
        let display = pipeline("display", gpu.format);
        let wallpaper = upload(&gpu, &Picture::empty());
        let targets = Targets::new(
            &gpu,
            &surface_config,
            &bind_layout,
            &look,
            &sampler,
            &wallpaper,
        );
        let frost = gpu.renderer.register_native_texture(
            &gpu.device,
            &targets.frost,
            wgpu::FilterMode::Linear,
        );
        Ok(Self {
            window,
            instance,
            surface,
            surface_config,
            gpu,
            look,
            sampler,
            bind_layout,
            blur_x,
            blur_y,
            compose,
            display,
            targets,
            wallpaper,
            wallpaper_size: None,
            frost,
        })
    }

    pub fn max_texture_side(&self) -> usize {
        self.gpu.device.limits().max_texture_dimension_2d as usize
    }

    /// What is under the shapes that egui draws after this texture, very blurry. It covers the
    /// whole window.
    pub fn frost(&self) -> TextureId {
        self.frost
    }

    /// Neither side of `size` may be zero.
    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        self.surface_config.width = size.width;
        self.surface_config.height = size.height;
        self.surface
            .configure(&self.gpu.device, &self.surface_config);
        self.make_targets();
    }

    /// The picture may be no larger than `max_texture_side`.
    pub fn set_wallpaper(&mut self, picture: Option<&Picture>) {
        self.wallpaper_size = picture.map(|picture| picture.size);
        self.wallpaper = match picture {
            Some(picture) => upload(&self.gpu, picture),
            None => upload(&self.gpu, &Picture::empty()),
        };
        self.make_targets();
    }

    fn make_targets(&mut self) {
        self.targets = Targets::new(
            &self.gpu,
            &self.surface_config,
            &self.bind_layout,
            &self.look,
            &self.sampler,
            &self.wallpaper,
        );
        self.gpu.renderer.update_egui_texture_from_wgpu_texture(
            &self.gpu.device,
            &self.targets.frost,
            wgpu::FilterMode::Linear,
            self.frost,
        );
    }

    /// Draws one frame.
    pub fn paint(
        &mut self,
        primitives: &[ClippedPrimitive],
        textures: &mut TexturesDelta,
        pixels_per_point: f32,
        look: &Look,
    ) -> Result<(), Error> {
        let frame = self.next_frame()?;
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let renderer = &mut self.gpu.renderer;
        // Later frames rely on these textures, even if this one can't be shown.
        for (id, deltas) in textures.set.drain() {
            for delta in deltas {
                renderer.update_texture(device, queue, id, &delta);
            }
        }
        if let Some(frame) = frame {
            let size = [self.surface_config.width, self.surface_config.height];
            let bytes = look_bytes(look, pixels_per_point, size, self.wallpaper_size);
            queue.write_buffer(&self.look, 0, &bytes);
            let screen = ScreenDescriptor {
                size_in_pixels: size,
                pixels_per_point,
            };
            // Whatever has frost behind it goes on top of the finished rest.
            let uses_frost = |primitive: &ClippedPrimitive| matches!(&primitive.primitive, Primitive::Mesh(mesh) if mesh.texture_id == self.frost);
            let first_on_frost = primitives.iter().position(uses_frost);
            let (below, above) = primitives.split_at(first_on_frost.unwrap_or(primitives.len()));

            let targets = &self.targets;
            let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
            let mut encoder = device.create_command_encoder(&Default::default());
            let mut commands = renderer.update_buffers(device, queue, &mut encoder, below, &screen);
            let mut pass = begin_pass(&mut encoder, &targets.image, clear).forget_lifetime();
            renderer.render(&mut pass, below, &screen);
            drop(pass);
            let run = |encoder: &mut _, steps: &[Step]| {
                for (pipeline, input, target) in steps {
                    let mut pass = begin_pass(encoder, target, clear);
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, *input, &[]);
                    pass.draw(0..3, 0..1);
                }
            };
            if look.effects.glow > 0.0 {
                let glow = [
                    (&self.blur_x, &targets.image_input, &targets.blurred_x),
                    (&self.blur_y, &targets.blurred_x_input, &targets.blurred),
                ];
                run(&mut encoder, &glow);
            }
            let compose = [(&self.compose, &targets.compose_input, &targets.scene)];
            run(&mut encoder, &compose);

            if !above.is_empty() {
                // Halfway first, or thin text would flicker in and out of the small texture.
                let frost = [
                    (&self.blur_x, &targets.scene_input, &targets.blurred_x),
                    (&self.blur_y, &targets.blurred_x_input, &targets.blurred),
                    (&self.blur_x, &targets.blurred_input, &targets.frost_x),
                    (&self.blur_y, &targets.frost_x_input, &targets.frost),
                ];
                run(&mut encoder, &frost);
                // The renderer has one set of buffers, so the first part has to be on its way.
                commands.push(encoder.finish());
                queue.submit(commands);
                encoder = device.create_command_encoder(&Default::default());
                commands = renderer.update_buffers(device, queue, &mut encoder, above, &screen);
                let load = wgpu::LoadOp::Load;
                let mut pass = begin_pass(&mut encoder, &targets.scene, load).forget_lifetime();
                renderer.render(&mut pass, above, &screen);
            }

            let output = frame.texture.create_view(&Default::default());
            let display = [(&self.display, &targets.scene_input, &output)];
            run(&mut encoder, &display);
            commands.push(encoder.finish());
            queue.submit(commands);
            self.window.pre_present_notify();
            queue.present(frame);
        }
        for id in textures.free.drain() {
            renderer.free_texture(&id);
        }
        Ok(())
    }

    /// None if the window can't be drawn to right now.
    fn next_frame(&mut self) -> Result<Option<wgpu::SurfaceTexture>, Error> {
        use wgpu::CurrentSurfaceTexture as Frame;
        match self.surface.get_current_texture() {
            Frame::Success(frame) | Frame::Suboptimal(frame) => return Ok(Some(frame)),
            Frame::Occluded | Frame::Validation => return Ok(None),
            Frame::Timeout => {}
            Frame::Lost => self.surface = self.instance.create_surface(self.window.clone())?,
            Frame::Outdated => {}
        }
        self.surface
            .configure(&self.gpu.device, &self.surface_config);
        self.window.request_redraw();
        Ok(None)
    }

    /// Where the image has what the screen shows at `position`.
    pub fn unbend(&self, position: PhysicalPosition<f64>, curvature: f32) -> PhysicalPosition<f64> {
        let size = (self.surface_config.width, self.surface_config.height);
        let (width, height) = (f64::from(size.0) / 2.0, f64::from(size.1) / 2.0);
        let flat = (position.x / width - 1.0, position.y / height - 1.0);
        let (x, y) = bend(flat, curvature);
        PhysicalPosition::new((x + 1.0) * width, (y + 1.0) * height)
    }
}

/// Maps a screen position to the image, both from -1 to 1. `display` in screen.wgsl does the same.
fn bend((x, y): (f64, f64), curvature: f32) -> (f64, f64) {
    let bend = f64::from(curvature * MAX_BEND);
    (x + x * y * y * bend, y + y * x * x * bend)
}

/// The size of the window, as a part of the size of the picture in it. More than 1 on an axis
/// where the picture leaves room.
fn wallpaper_scale(fit: Fit, screen: [u32; 2], picture: [u32; 2]) -> [f32; 2] {
    let ratio = |axis: usize| screen[axis] as f32 / picture[axis] as f32;
    let (x, y) = (ratio(0), ratio(1));
    let zoom = match fit {
        Fit::Cover => x.max(y),
        Fit::Contain => x.min(y),
        Fit::Stretch => return [1.0, 1.0],
        Fit::Center | Fit::Tile => 1.0,
    };
    [x / zoom, y / zoom]
}

const LOOK_SIZE: usize = 12 * size_of::<f32>();

/// The `Look` struct in screen.wgsl.
fn look_bytes(
    look: &Look,
    pixels_per_point: f32,
    screen: [u32; 2],
    wallpaper: Option<[u32; 2]>,
) -> Vec<u8> {
    let [r, g, b, _] = look
        .background
        .to_array()
        .map(|value| f32::from(value) / 255.0);
    let [scale_x, scale_y] = match wallpaper {
        Some(picture) => wallpaper_scale(look.fit, screen, picture),
        None => [1.0, 1.0],
    };
    let bytes: Vec<u8> = [
        r,
        g,
        b,
        look.solid,
        scale_x,
        scale_y,
        wallpaper.map_or(0.0, |_| look.wallpaper_opacity),
        f32::from(u8::from(look.fit == Fit::Tile)),
        look.effects.glow,
        look.effects.scanlines,
        look.effects.curvature * MAX_BEND,
        pixels_per_point,
    ]
    .into_iter()
    .flat_map(f32::to_ne_bytes)
    .collect();
    debug_assert_eq!(bytes.len(), LOOK_SIZE);
    bytes
}

fn upload(gpu: &Gpu, picture: &Picture) -> wgpu::TextureView {
    let [width, height] = picture.stored;
    let descriptor = wgpu::TextureDescriptor {
        label: Some("wallpaper"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        // Not the sRGB kind, because egui mixes colors as they are stored too.
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    };
    gpu.device
        .create_texture_with_data(&gpu.queue, &descriptor, Default::default(), &picture.rgba)
        .create_view(&Default::default())
}

fn begin_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    })
}

impl Targets {
    fn new(
        gpu: &Gpu,
        screen: &wgpu::SurfaceConfiguration,
        layout: &wgpu::BindGroupLayout,
        look: &wgpu::Buffer,
        sampler: &wgpu::Sampler,
        wallpaper: &wgpu::TextureView,
    ) -> Self {
        let texture = |scale: u32, format| {
            gpu.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("screen"),
                    size: wgpu::Extent3d {
                        width: screen.width.div_ceil(scale),
                        height: screen.height.div_ceil(scale),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let image = texture(1, gpu.format);
        let scene = texture(1, gpu.format);
        let blurred_x = texture(2, BLUR_FORMAT);
        let blurred = texture(2, BLUR_FORMAT);
        let frost_x = texture(FROST_SCALE, BLUR_FORMAT);
        let frost = texture(FROST_SCALE, BLUR_FORMAT);

        let input = |image: &wgpu::TextureView, blurred: &wgpu::TextureView| {
            let resources = [
                look.as_entire_binding(),
                wgpu::BindingResource::Sampler(sampler),
                wgpu::BindingResource::TextureView(image),
                wgpu::BindingResource::TextureView(blurred),
                wgpu::BindingResource::TextureView(wallpaper),
            ];
            let entries: Vec<_> = (0..)
                .zip(resources)
                .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
                .collect();
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("screen"),
                layout,
                entries: &entries,
            })
        };
        // Only `compose` uses the second texture, and no step may read its own target.
        let single = |image| input(image, wallpaper);
        Self {
            image_input: single(&image),
            blurred_x_input: single(&blurred_x),
            compose_input: input(&image, &blurred),
            scene_input: single(&scene),
            blurred_input: single(&blurred),
            frost_x_input: single(&frost_x),
            image,
            blurred_x,
            blurred,
            scene,
            frost_x,
            frost,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bends_the_corners_only() {
        assert_eq!(bend((0.3, -0.7), 0.0), (0.3, -0.7));
        for still in [(0.0, 0.0), (1.0, 0.0), (0.0, -1.0)] {
            assert_eq!(bend(still, 1.0), still);
        }
        // The image ends before the corner of the window.
        let (x, y) = bend((1.0, -1.0), 1.0);
        assert!(x > 1.1 && y < -1.1);
    }

    #[test]
    fn fits_the_wallpaper() {
        let scale = |fit| wallpaper_scale(fit, [1000, 500], [400, 400]);
        assert_eq!(scale(Fit::Cover), [1.0, 0.5]);
        assert_eq!(scale(Fit::Contain), [2.0, 1.0]);
        assert_eq!(scale(Fit::Stretch), [1.0, 1.0]);
        assert_eq!(scale(Fit::Center), [2.5, 1.25]);
    }
}
