//! Puts frames in the window: egui draws to a texture, and `retro.wgsl` draws that on the screen.

use std::sync::Arc;

use egui::{ClippedPrimitive, Color32, TexturesDelta};
use egui_wgpu::wgpu;
use egui_wgpu::{
    RenderState, RendererOptions, ScreenDescriptor, WgpuConfiguration, WgpuSetup,
    WgpuSetupCreateNew,
};
use wgpu::util::DeviceExt;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

use crate::Error;
use crate::settings::Effects;

/// The bend at full curvature.
const MAX_BEND: f32 = 0.2;
/// The glow is faint, and 8 bits per channel would show steps in it.
const BLUR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

pub struct Screen {
    window: Arc<Window>,
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    gpu: RenderState,
    look: wgpu::Buffer,
    sampler: wgpu::Sampler,
    bind_layout: wgpu::BindGroupLayout,
    blur_x: wgpu::RenderPipeline,
    blur_y: wgpu::RenderPipeline,
    display: wgpu::RenderPipeline,
    targets: Targets,
}

/// The textures between the steps, and what each step reads.
struct Targets {
    image: wgpu::TextureView,
    blurred_x: wgpu::TextureView,
    blurred: wgpu::TextureView,
    blur_x_input: wgpu::BindGroup,
    blur_y_input: wgpu::BindGroup,
    display_input: wgpu::BindGroup,
}

impl Screen {
    pub fn new(event_loop: &ActiveEventLoop, window: Arc<Window>) -> Result<Self, Error> {
        let setup = WgpuSetupCreateNew {
            // Saves power. Also, on laptops with two GPUs this one usually drives the screen, and
            // Windows can squash frames by a few pixels when it copies them from the other one.
            power_preference: wgpu::PowerPreference::LowPower,
            ..WgpuSetupCreateNew::from_display_handle(event_loop.owned_display_handle())
        };
        let config = WgpuConfiguration {
            wgpu_setup: WgpuSetup::CreateNew(setup),
            ..Default::default()
        };
        let instance = pollster::block_on(config.wgpu_setup.new_instance());
        let surface = instance.create_surface(window.clone())?;
        let gpu = pollster::block_on(RenderState::create(
            &config,
            &instance,
            Some(&surface),
            RendererOptions::default(),
        ))?;

        let size = window.inner_size();
        let surface_config = wgpu::SurfaceConfiguration {
            format: gpu.target_format,
            present_mode: wgpu::PresentMode::AutoVsync,
            ..surface
                .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
                .ok_or("The graphics card can't draw to this window.")?
        };
        surface.configure(&gpu.device, &surface_config);

        let device = &gpu.device;
        let look = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("look"),
            contents: &look_bytes(Effects::default(), Color32::BLACK, 1.0),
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
            label: Some("retro"),
            entries: &[
                entry(0, uniform),
                entry(1, filtering),
                entry(2, texture),
                entry(3, texture),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("retro"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("retro.wgsl"));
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
        let display = pipeline("display", gpu.target_format);
        let targets = Targets::new(&gpu, &surface_config, &bind_layout, &look, &sampler);
        Ok(Self {
            window,
            instance,
            surface,
            surface_config,
            look,
            sampler,
            bind_layout,
            blur_x,
            blur_y,
            display,
            targets,
            gpu,
        })
    }

    pub fn max_texture_side(&self) -> usize {
        self.gpu.device.limits().max_texture_dimension_2d as usize
    }

    /// Neither side of `size` may be zero.
    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        self.surface_config.width = size.width;
        self.surface_config.height = size.height;
        self.surface
            .configure(&self.gpu.device, &self.surface_config);
        self.targets = Targets::new(
            &self.gpu,
            &self.surface_config,
            &self.bind_layout,
            &self.look,
            &self.sampler,
        );
    }

    /// Draws one frame. Only light brighter than `background` glows.
    pub fn paint(
        &mut self,
        primitives: &[ClippedPrimitive],
        textures: &mut TexturesDelta,
        pixels_per_point: f32,
        effects: Effects,
        background: Color32,
    ) -> Result<(), Error> {
        let frame = self.next_frame()?;
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let mut renderer = self.gpu.renderer.write();
        // Later frames rely on these textures, even if this one can't be shown.
        for (id, deltas) in textures.set.drain() {
            for delta in deltas {
                renderer.update_texture(device, queue, id, &delta);
            }
        }
        if let Some(frame) = frame {
            let look = look_bytes(effects, background, pixels_per_point);
            queue.write_buffer(&self.look, 0, &look);
            let mut encoder = device.create_command_encoder(&Default::default());
            let screen = ScreenDescriptor {
                size_in_pixels: [self.surface_config.width, self.surface_config.height],
                pixels_per_point,
            };
            let mut commands =
                renderer.update_buffers(device, queue, &mut encoder, primitives, &screen);
            let mut pass = begin_pass(&mut encoder, &self.targets.image).forget_lifetime();
            renderer.render(&mut pass, primitives, &screen);
            drop(pass);

            let output = frame.texture.create_view(&Default::default());
            let targets = &self.targets;
            for (pipeline, input, target) in [
                (&self.blur_x, &targets.blur_x_input, &targets.blurred_x),
                (&self.blur_y, &targets.blur_y_input, &targets.blurred),
                (&self.display, &targets.display_input, &output),
            ] {
                let mut pass = begin_pass(&mut encoder, target);
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, input, &[]);
                pass.draw(0..3, 0..1);
            }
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

/// Maps a screen position to the image, both from -1 to 1. `display` in retro.wgsl does the same.
fn bend((x, y): (f64, f64), curvature: f32) -> (f64, f64) {
    let bend = f64::from(curvature * MAX_BEND);
    (x + x * y * y * bend, y + y * x * x * bend)
}

/// The `Look` struct in retro.wgsl, which is padded to a multiple of 16 bytes.
fn look_bytes(effects: Effects, background: Color32, pixels_per_point: f32) -> Vec<u8> {
    let channel = |value: u8| f32::from(value) / 255.0;
    [
        channel(background.r()),
        channel(background.g()),
        channel(background.b()),
        effects.glow,
        effects.scanlines,
        effects.curvature * MAX_BEND,
        pixels_per_point,
        0.0,
    ]
    .into_iter()
    .flat_map(f32::to_ne_bytes)
    .collect()
}

fn begin_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    })
}

impl Targets {
    fn new(
        gpu: &RenderState,
        screen: &wgpu::SurfaceConfiguration,
        layout: &wgpu::BindGroupLayout,
        look: &wgpu::Buffer,
        sampler: &wgpu::Sampler,
    ) -> Self {
        let texture = |width: u32, height: u32, format| {
            gpu.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("retro"),
                    size: wgpu::Extent3d {
                        width,
                        height,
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
        let half = (screen.width.div_ceil(2), screen.height.div_ceil(2));
        let image = texture(screen.width, screen.height, gpu.target_format);
        let blurred_x = texture(half.0, half.1, BLUR_FORMAT);
        let blurred = texture(half.0, half.1, BLUR_FORMAT);

        let input = |image: &wgpu::TextureView, blurred: &wgpu::TextureView| {
            let resources = [
                look.as_entire_binding(),
                wgpu::BindingResource::Sampler(sampler),
                wgpu::BindingResource::TextureView(image),
                wgpu::BindingResource::TextureView(blurred),
            ];
            let entries: Vec<_> = (0..)
                .zip(resources)
                .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
                .collect();
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("retro"),
                layout,
                entries: &entries,
            })
        };
        Self {
            // The blur steps don't use the second texture, which must not be their own target.
            blur_x_input: input(&image, &image),
            blur_y_input: input(&blurred_x, &blurred_x),
            display_input: input(&image, &blurred),
            image,
            blurred_x,
            blurred,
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
}
