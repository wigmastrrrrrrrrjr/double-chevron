//! wgpu GPU renderer (0.0.2): instanced sprite batch, one draw call.
//!
//! Instances arrive as `dc_render_cpu::batch::SpriteInstance` — the exact
//! list the CPU path draws — and are uploaded to an instanced vertex
//! buffer. The shader reconstructs each quad from corner + instance
//! rects, sampling the single-page atlas built in `scene.rs`.

use std::sync::Arc;

use dc_render_cpu::batch::SpriteInstance;
use dc_render_cpu::Image;
use wgpu::util::DeviceExt;

pub const BACKGROUND: wgpu::Color = wgpu::Color {
    r: 0.003_346_5,
    g: 0.003_346_5,
    b: 0.003_676_5,
    a: 1.0,
};

pub const MAX_INSTANCES: usize = 8192;

const SHADER: &str = r#"
struct Uniforms {
    viewport: vec2<f32>,
    atlas_size: vec2<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
};

@vertex
fn vs(
    @location(0) corner: vec2<f32>,
    @location(1) dst: vec4<f32>,
    @location(2) src: vec4<f32>,
    @location(3) tint: vec4<f32>,
) -> VsOut {
    var o: VsOut;
    let px = dst.xy + corner * dst.zw;
    o.pos = vec4<f32>(px.x / u.viewport.x * 2.0 - 1.0, 1.0 - px.y / u.viewport.y * 2.0, 0.0, 1.0);
    o.uv = (src.xy + corner * src.zw) / u.atlas_size;
    o.tint = tint;
    return o;
}

@fragment
fn fs(i: VsOut) -> @location(0) vec4<f32> {
    return textureSample(tex, samp, i.uv) * i.tint;
}
"#;

const CORNERS: [f32; 12] = [
    0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0,
];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuInstance {
    dst: [f32; 4],
    src: [f32; 4],
    tint: [f32; 4],
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn to_gpu(instances: &[SpriteInstance]) -> Vec<GpuInstance> {
    instances
        .iter()
        .take(MAX_INSTANCES)
        .map(|i| GpuInstance {
            dst: [i.dst.x as f32, i.dst.y as f32, i.dst.w as f32, i.dst.h as f32],
            src: [i.src.x as f32, i.src.y as f32, i.src.w as f32, i.src.h as f32],
            // Tint is applied in linear space on GPU; convert so the result
            // matches the CPU path's byte-space tint after sRGB encoding.
            tint: [
                srgb_to_linear(i.tint[0] as f32 / 255.0),
                srgb_to_linear(i.tint[1] as f32 / 255.0),
                srgb_to_linear(i.tint[2] as f32 / 255.0),
                i.tint[3] as f32 / 255.0,
            ],
        })
        .collect()
}

fn make_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("dc-shader"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("dc-sprite-batch-pipeline"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            buffers: &[
                wgpu::VertexBufferLayout {
                    array_stride: 8,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute {
                        offset: 0,
                        shader_location: 0,
                        format: wgpu::VertexFormat::Float32x2,
                    }],
                },
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GpuInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 16,
                            shader_location: 2,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 32,
                            shader_location: 3,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                    ],
                },
            ],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            polygon_mode: wgpu::PolygonMode::Fill,
            unclipped_depth: false,
            conservative: false,
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: 1,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview: None,
        cache: None,
    })
}

fn atlas_texture(device: &wgpu::Device, queue: &wgpu::Queue, atlas: &Image) -> wgpu::Texture {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("dc-atlas"),
        size: wgpu::Extent3d {
            width: atlas.width,
            height: atlas.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &atlas.pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(atlas.width * 4),
            rows_per_image: Some(atlas.height),
        },
        wgpu::Extent3d {
            width: atlas.width,
            height: atlas.height,
            depth_or_array_layers: 1,
        },
    );
    texture
}

fn make_bind_group(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    uniform: &wgpu::Buffer,
    texture: &wgpu::Texture,
) -> wgpu::BindGroup {
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("dc-sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        mipmap_filter: wgpu::FilterMode::Nearest,
        ..Default::default()
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("dc-bind-group"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    })
}

fn uniform_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("dc-uniforms"),
        size: 16,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn corners_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("dc-corners"),
        contents: bytemuck::cast_slice(&CORNERS),
        usage: wgpu::BufferUsages::VERTEX,
    })
}

fn instance_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("dc-instances"),
        size: (MAX_INSTANCES * std::mem::size_of::<GpuInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

pub struct GpuRenderer {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    corners: wgpu::Buffer,
    instances: wgpu::Buffer,
    atlas_size: [f32; 2],
}

impl GpuRenderer {
    pub async fn new(window: Arc<winit::window::Window>, atlas: &Image) -> Result<Self, String> {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance
            .create_surface(window)
            .map_err(|e| format!("create_surface failed: {e:?}"))?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .ok_or_else(|| "no compatible GPU adapter".to_string())?;
        let info = adapter.get_info();
        log::info(&format!("gpu adapter: {} ({:?})", info.name, info.backend));

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("double-chevron-device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: wgpu::MemoryHints::default(),
                },
                None,
            )
            .await
            .map_err(|e| format!("request_device failed: {e:?}"))?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let pipeline = make_pipeline(&device, format);
        let uniform = uniform_buffer(&device);
        let texture = atlas_texture(&device, &queue, atlas);
        let bind_group = make_bind_group(&device, &pipeline, &uniform, &texture);
        let corners = corners_buffer(&device);
        let instances = instance_buffer(&device);

        Ok(Self {
            surface,
            config,
            device,
            queue,
            pipeline,
            bind_group,
            uniform,
            corners,
            instances,
            atlas_size: [atlas.width as f32, atlas.height as f32],
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    /// Draw the whole batch in one instanced draw call.
    pub fn render(&mut self, instances: &[SpriteInstance]) -> Result<(), String> {
        let frame = self
            .surface
            .get_current_texture()
            .map_err(|e| format!("get_current_texture: {e:?}"))?;
        let gpu_instances = to_gpu(instances);
        self.queue.write_buffer(
            &self.instances,
            0,
            bytemuck::cast_slice(&gpu_instances),
        );
        self.queue.write_buffer(
            &self.uniform,
            0,
            bytemuck::cast_slice(&[
                self.config.width as f32,
                self.config.height as f32,
                self.atlas_size[0],
                self.atlas_size[1],
            ]),
        );
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("dc-frame"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("dc-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(BACKGROUND),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_vertex_buffer(0, self.corners.slice(..));
            pass.set_vertex_buffer(1, self.instances.slice(..));
            pass.draw(0..6, 0..gpu_instances.len() as u32);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        frame.present();
        Ok(())
    }
}

/// Render the shared demo scene offscreen and write a PPM.
pub fn render_offscreen_ppm(
    path: &std::path::Path,
    size: u32,
    screen: crate::scene::Screen,
) -> Result<String, String> {
    pollster::block_on(async move {
        let ui = crate::scene::UiState {
            screen,
            ..crate::scene::UiState::default()
        };
        let scene = crate::scene::build_scene(
            size as i32,
            size as i32,
            &dc_core::Camera2D::default(),
            &ui,
        );
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .ok_or_else(|| "no GPU adapter available".to_string())?;
        let info = adapter.get_info();
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("dc-offscreen-device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: wgpu::MemoryHints::default(),
                },
                None,
            )
            .await
            .map_err(|e| format!("request_device failed: {e:?}"))?;

        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let pipeline = make_pipeline(&device, format);
        let uniform = uniform_buffer(&device);
        let texture = atlas_texture(&device, &queue, &scene.atlas.image);
        let bind_group = make_bind_group(&device, &pipeline, &uniform, &texture);
        let corners = corners_buffer(&device);
        let instances_buf = instance_buffer(&device);
        let gpu_instances = to_gpu(&scene.instances);
        queue.write_buffer(&instances_buf, 0, bytemuck::cast_slice(&gpu_instances));
        queue.write_buffer(
            &uniform,
            0,
            bytemuck::cast_slice(&[
                size as f32,
                size as f32,
                scene.atlas.image.width as f32,
                scene.atlas.image.height as f32,
            ]),
        );

        let out = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("dc-offscreen-target"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        let bytes_per_row = align_up(size * 4, 256);
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dc-readback"),
            size: (bytes_per_row * size) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("dc-offscreen-frame"),
        });
        {
            let view = out.create_view(&wgpu::TextureViewDescriptor::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("dc-offscreen-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(BACKGROUND),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.set_vertex_buffer(0, corners.slice(..));
            pass.set_vertex_buffer(1, instances_buf.slice(..));
            pass.draw(0..6, 0..gpu_instances.len() as u32);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &out,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(size),
                },
            },
            wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|_| "readback channel closed".to_string())?
            .map_err(|e| format!("buffer map failed: {e:?}"))?;

        let data = slice.get_mapped_range();
        let mut rgb = Vec::with_capacity((size * size * 3) as usize);
        for row in data.chunks_exact(bytes_per_row as usize) {
            for px in row[..(size * 4) as usize].as_chunks::<4>().0 {
                rgb.extend_from_slice(&px[..3]);
            }
        }
        drop(data);
        readback.unmap();

        use std::io::Write;
        let mut file =
            std::fs::File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
        file.write_all(format!("P6\n{size} {size}\n255\n").as_bytes())
            .map_err(|e| e.to_string())?;
        file.write_all(&rgb).map_err(|e| e.to_string())?;
        Ok(format!(
            "{} ({:?}), {} instances, 1 draw call",
            info.name,
            info.backend,
            gpu_instances.len()
        ))
    })
}

fn align_up(value: u32, align: u32) -> u32 {
    value.div_ceil(align) * align
}

/// Tiny stdout logger so the GPU/CPU choice is visible without a log crate.
pub mod log {
    pub fn info(msg: &str) {
        println!("[double-chevron] {msg}");
    }
}
