//! wgpu renderer: batched 2D sprites and instanced, lit 3D meshes.

use crate::components::*;
use crate::font::{self, FontAtlas, FontHandle};
use crate::mesh::{MeshData, Vertex};
use crate::text::{self, Text};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, UVec2, Vec2, Vec3, Vec4};
use hecs::World;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::window::Window;

/// Handle to a texture owned by the [`Renderer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureHandle(pub u32);

/// Handle to a mesh owned by the [`Renderer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MeshHandle(pub u32);

/// Texture sampling mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    /// Crisp pixels: use for pixel art.
    Nearest,
    /// Smooth: use for everything else.
    Linear,
}

#[derive(Debug)]
pub enum RenderError {
    NoAdapter,
    Surface(wgpu::CreateSurfaceError),
    Device(wgpu::RequestDeviceError),
}
impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoAdapter => write!(f, "no suitable GPU adapter found"),
            Self::Surface(e) => write!(f, "could not create surface: {e}"),
            Self::Device(e) => write!(f, "could not create device: {e}"),
        }
    }
}
impl std::error::Error for RenderError {}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    light_dir: [f32; 4],
    light_color: [f32; 4],
    ambient: [f32; 4],
    light_view_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SpriteInstance {
    pos: [f32; 3],
    size: [f32; 2],
    rot: f32,
    color: [f32; 4],
    uv_rect: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MeshInstance {
    model: [[f32; 4]; 4],
    color: [f32; 4],
}

struct GpuTexture {
    bind_group: wgpu::BindGroup,
}

struct FontData {
    texture: u32,
    atlas: FontAtlas,
}

struct GpuMesh {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    index_count: u32,
}

/// A growable GPU buffer for per-frame instance data.
struct InstanceBuffer {
    buffer: wgpu::Buffer,
    capacity: u64,
    label: &'static str,
}
impl InstanceBuffer {
    fn new(device: &wgpu::Device, label: &'static str, capacity: u64) -> Self {
        Self { buffer: Self::make(device, label, capacity), capacity, label }
    }
    fn make(device: &wgpu::Device, label: &'static str, size: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }
    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8]) {
        let need = data.len() as u64;
        if need > self.capacity {
            self.capacity = need.next_power_of_two();
            self.buffer = Self::make(device, self.label, self.capacity);
        }
        if !data.is_empty() {
            queue.write_buffer(&self.buffer, 0, data);
        }
    }
}

struct Pass2d {
    pipeline: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    globals_bg: wgpu::BindGroup,
    ui_globals: wgpu::Buffer,
    ui_globals_bg: wgpu::BindGroup,
    instances: InstanceBuffer,
}
struct Pass3d {
    pipeline: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    globals_bg: wgpu::BindGroup,
    instances: InstanceBuffer,
}

/// Everything a GUI layer (such as egui) needs to draw on top of the finished frame.
pub struct OverlayArgs<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub view: &'a wgpu::TextureView,
    /// Surface size in physical pixels.
    pub size: UVec2,
    pub format: wgpu::TextureFormat,
}

/// Contiguous range of instances sharing a texture (and mesh for 3D).
struct Run {
    mesh: u32,
    texture: u32,
    start: u32,
    end: u32,
}

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SHADOW_SIZE: u32 = 2048;

/// Owns the GPU device and every texture/mesh. Create assets through it.
pub struct Renderer {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    surface: Option<wgpu::Surface<'static>>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth_view: wgpu::TextureView,
    texture_layout: wgpu::BindGroupLayout,
    pass2d: Pass2d,
    pass3d: Pass3d,
    textures: Vec<GpuTexture>,
    meshes: Vec<GpuMesh>,
    fonts: Vec<FontData>,
    /// Background colour (sRGB RGBA, 0..1), like every other colour in the engine.
    pub clear_color: [f64; 4],
    /// Light used when the world contains no [`DirectionalLight`].
    pub default_light: DirectionalLight,
    /// 1x1 white texture, useful for solid-colour sprites and meshes.
    pub white: TextureHandle,
    /// Draw the scene only inside this rectangle `[x, y, width, height]` (physical pixels,
    /// origin top-left). `None` uses the whole window. The editor uses it to leave room for panels.
    pub viewport: Option<[f32; 4]>,
    /// Cast and receive directional-light shadows on 3D meshes.
    pub shadows: bool,
    /// Half-size in world units of the area around the camera focus covered by shadows.
    pub shadow_extent: f32,
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_view: wgpu::TextureView,
    shadow_bg: wgpu::BindGroup,
    /// Built-in 8x8 pixel font atlas used by [`Text`].
    pub font: TextureHandle,
    pub cube: MeshHandle,
    pub plane: MeshHandle,
    pub sphere: MeshHandle,
    // Scratch buffers reused every frame to avoid allocation.
    sprite_items: Vec<(f32, u32, SpriteInstance)>,
    sprite_data: Vec<SpriteInstance>,
    mesh_items: Vec<(u32, u32, MeshInstance)>,
    mesh_data: Vec<MeshInstance>,
    runs: Vec<Run>,
}

impl Renderer {
    /// Create the renderer for a window. Blocks while the GPU is initialised.
    pub fn new(window: Arc<Window>, vsync: bool) -> Result<Self, RenderError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window.clone()).map_err(RenderError::Surface)?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .ok_or(RenderError::NoAdapter)?;
        log::info!("GPU: {:?}", adapter.get_info());

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("brutal_device"),
                required_features: wgpu::Features::empty(),
                // Downlevel limits keep old phones and GL drivers working.
                required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::default(),
            },
            None,
        ))
        .map_err(RenderError::Device)?;

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| f.is_srgb()).unwrap_or(caps.formats[0]);
        let present_mode = if vsync {
            wgpu::PresentMode::Fifo
        } else {
            [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate]
                .into_iter()
                .find(|m| caps.present_modes.contains(m))
                .unwrap_or(wgpu::PresentMode::Fifo)
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let depth_view = create_depth(&device, config.width, config.height);

        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture_layout"),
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pipeline_layout"),
            bind_group_layouts: &[&globals_layout, &texture_layout],
            push_constant_ranges: &[],
        });

        let make_globals = |label: &str| {
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: std::mem::size_of::<Globals>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &globals_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() }],
            });
            (buf, bg)
        };

        // ---- 2D sprite pipeline ----
        let sprite_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sprite"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/sprite.wgsl").into()),
        });
        let sprite_attrs = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x2, 2 => Float32, 3 => Float32x4, 4 => Float32x4
        ];
        let sprite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sprite_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &sprite_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<SpriteInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &sprite_attrs,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &sprite_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let (g2, g2_bg) = make_globals("globals_2d");
        let (gui, gui_bg) = make_globals("globals_ui");

        // ---- 3D mesh pipeline ----
        let mesh_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mesh.wgsl").into()),
        });
        // ---- shadow map ----
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow_map"),
            size: wgpu::Extent3d { width: SHADOW_SIZE, height: SHADOW_SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let shadow_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow_bg"),
            layout: &shadow_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&shadow_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&shadow_sampler) },
            ],
        });
        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh_layout"),
            bind_group_layouts: &[&globals_layout, &texture_layout, &shadow_layout],
            push_constant_ranges: &[],
        });
        let shadow_only_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow_only_layout"),
            bind_group_layouts: &[&globals_layout],
            push_constant_ranges: &[],
        });
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/shadow.wgsl").into()),
        });
        let vertex_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];
        let inst_attrs = wgpu::vertex_attr_array![
            3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4
        ];
        let mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh_pipeline"),
            layout: Some(&mesh_layout),
            vertex: wgpu::VertexState {
                module: &mesh_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &vertex_attrs,
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<MeshInstance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &inst_attrs,
                    },
                ],
            },
            fragment: Some(wgpu::FragmentState {
                module: &mesh_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow_pipeline"),
            layout: Some(&shadow_only_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &vertex_attrs,
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<MeshInstance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &inst_attrs,
                    },
                ],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let (g3, g3_bg) = make_globals("globals_3d");

        let mut r = Self {
            pass2d: Pass2d {
                pipeline: sprite_pipeline,
                globals: g2,
                globals_bg: g2_bg,
                ui_globals: gui,
                ui_globals_bg: gui_bg,
                instances: InstanceBuffer::new(&device, "sprite_instances", 64 * 1024),
            },
            pass3d: Pass3d {
                pipeline: mesh_pipeline,
                globals: g3,
                globals_bg: g3_bg,
                instances: InstanceBuffer::new(&device, "mesh_instances", 64 * 1024),
            },
            instance,
            adapter,
            surface: Some(surface),
            device,
            queue,
            config,
            depth_view,
            texture_layout,
            textures: Vec::new(),
            meshes: Vec::new(),
            fonts: Vec::new(),
            clear_color: [0.05, 0.06, 0.09, 1.0],
            default_light: DirectionalLight::default(),
            white: TextureHandle(0),
            viewport: None,
            shadows: true,
            shadow_extent: 25.0,
            shadow_pipeline,
            shadow_view,
            shadow_bg,
            font: TextureHandle(0),
            cube: MeshHandle(0),
            plane: MeshHandle(0),
            sphere: MeshHandle(0),
            sprite_items: Vec::new(),
            sprite_data: Vec::new(),
            mesh_items: Vec::new(),
            mesh_data: Vec::new(),
            runs: Vec::new(),
        };
        r.white = r.create_texture_rgba(1, 1, &[255, 255, 255, 255], Filter::Nearest);
        r.font = r.create_texture_rgba(text::ATLAS_W, text::ATLAS_H, &text::build_atlas(), Filter::Nearest);
        r.cube = r.create_mesh(&MeshData::cube(1.0));
        r.plane = r.create_mesh(&MeshData::plane(1.0));
        r.sphere = r.create_mesh(&MeshData::uv_sphere(0.5, 32, 16));
        Ok(r)
    }

    // ------------------------------------------------------------------ assets

    /// Upload raw RGBA8 pixels (sRGB) as a texture.
    pub fn create_texture_rgba(&mut self, width: u32, height: u32, rgba: &[u8], filter: Filter) -> TextureHandle {
        assert_eq!(rgba.len(), (width * height * 4) as usize, "pixel data size mismatch");
        let tex = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some("texture"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            rgba,
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let mode = match filter {
            Filter::Nearest => wgpu::FilterMode::Nearest,
            Filter::Linear => wgpu::FilterMode::Linear,
        };
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: mode,
            min_filter: mode,
            ..Default::default()
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("texture_bg"),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        self.textures.push(GpuTexture { bind_group });
        TextureHandle(self.textures.len() as u32 - 1)
    }

    /// Decode a PNG/JPEG from memory (e.g. from `include_bytes!`) into a texture.
    pub fn load_texture_bytes(&mut self, bytes: &[u8], filter: Filter) -> Result<TextureHandle, image::ImageError> {
        let img = image::load_from_memory(bytes)?.to_rgba8();
        let (w, h) = img.dimensions();
        Ok(self.create_texture_rgba(w, h, &img, filter))
    }

    /// Load an image file from disk. On Android embed assets with
    /// `include_bytes!` and use [`Renderer::load_texture_bytes`] instead.
    pub fn load_texture_file(
        &mut self,
        path: impl AsRef<std::path::Path>,
        filter: Filter,
    ) -> Result<TextureHandle, Box<dyn std::error::Error>> {
        let bytes = std::fs::read(path)?;
        Ok(self.load_texture_bytes(&bytes, filter)?)
    }

    /// Rasterise a TTF/OTF font (ASCII, Latin-1 and Cyrillic) at `px` pixels per em.
    /// Pick `px` close to the size you draw at for the sharpest result.
    pub fn load_font(&mut self, ttf: &[u8], px: f32) -> Result<FontHandle, &'static str> {
        self.load_font_with_chars(ttf, px, &font::default_charset())
    }

    /// Like [`Renderer::load_font`] with an explicit character set.
    pub fn load_font_with_chars(&mut self, ttf: &[u8], px: f32, chars: &[char]) -> Result<FontHandle, &'static str> {
        let atlas = font::build_atlas(ttf, px, chars)?;
        let texture = self.create_texture_rgba(atlas.width, atlas.height, &atlas.rgba, Filter::Linear).0;
        self.fonts.push(FontData { texture, atlas });
        Ok(FontHandle(self.fonts.len() as u32 - 1))
    }

    /// Size in world units/pixels that `text` will occupy (widest line, total height).
    pub fn measure_text(&self, text: &Text) -> Vec2 {
        match text.font.and_then(|h| self.fonts.get(h.0 as usize)) {
            Some(f) => font::measure(&f.atlas, &text.content, text.size),
            None => text::measure(&text.content, text.size),
        }
    }

    /// Upload a mesh to the GPU.
    pub fn create_mesh(&mut self, data: &MeshData) -> MeshHandle {
        let vertex = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh_vertices"),
            contents: bytemuck::cast_slice(&data.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh_indices"),
            contents: bytemuck::cast_slice(&data.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        self.meshes.push(GpuMesh { vertex, index, index_count: data.indices.len() as u32 });
        MeshHandle(self.meshes.len() as u32 - 1)
    }

    // ------------------------------------------------------------------ surface

    /// Current drawable size in physical pixels.
    pub fn size(&self) -> UVec2 {
        UVec2::new(self.config.width, self.config.height)
    }

    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        if let Some(s) = &self.surface {
            s.configure(&self.device, &self.config);
        }
        self.depth_view = create_depth(&self.device, width, height);
    }

    /// Drop the surface (Android destroys the native window on suspend).
    pub(crate) fn suspend(&mut self) {
        self.surface = None;
    }

    /// Recreate the surface for a (new) window after suspend.
    pub(crate) fn resume(&mut self, window: Arc<Window>) -> Result<(), RenderError> {
        let surface = self.instance.create_surface(window.clone()).map_err(RenderError::Surface)?;
        let size = window.inner_size();
        self.config.width = size.width.max(1);
        self.config.height = size.height.max(1);
        surface.configure(&self.device, &self.config);
        self.depth_view = create_depth(&self.device, self.config.width, self.config.height);
        self.surface = Some(surface);
        let _ = &self.adapter;
        Ok(())
    }

    // ------------------------------------------------------------------ drawing

    /// Draw every renderable entity in `world` and present the frame.
    pub fn render(&mut self, world: &World) {
        self.render_with(world, None);
    }

    /// Like [`Renderer::render`], but lets `overlay` draw a GUI over the finished scene.
    pub fn render_with(&mut self, world: &World, mut overlay: Option<&mut dyn FnMut(&mut OverlayArgs)>) {
        let Some(surface) = &self.surface else { return };
        let frame = match surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                surface.configure(&self.device, &self.config);
                return;
            }
            Err(wgpu::SurfaceError::Timeout) => return,
            Err(e) => {
                log::error!("surface error: {e}");
                return;
            }
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());

        let (surf_w, surf_h) = (self.config.width as f32, self.config.height as f32);
        let [vx, vy, vw, vh] = match self.viewport {
            Some([x, y, w, h]) => {
                let x = x.clamp(0.0, surf_w - 1.0).floor();
                let y = y.clamp(0.0, surf_h - 1.0).floor();
                [x, y, w.clamp(1.0, surf_w - x).floor(), h.clamp(1.0, surf_h - y).floor()]
            }
            None => [0.0, 0.0, surf_w, surf_h],
        };
        let (w, h) = (vw, vh);
        let light = world
            .query::<&DirectionalLight>()
            .iter()
            .next()
            .map(|(_, l)| *l)
            .unwrap_or(self.default_light);
        let dir = light.direction.normalize_or_zero();

        // ---- 3D ----
        let cam3d = world
            .query::<(&Transform, &Camera3D)>()
            .iter()
            .find(|(_, (_, c))| c.active)
            .map(|(_, (t, c))| (*t, *c));
        self.mesh_items.clear();
        if let Some((t, c)) = cam3d {
            let view_m = Mat4::from_rotation_translation(t.rotation, t.translation).inverse();
            let proj = Mat4::perspective_rh(c.fov_y, w / h, c.near, c.far);
            let dir = if dir == Vec3::ZERO { Vec3::NEG_Y } else { dir };
            let extent = self.shadow_extent.max(1.0);
            let focus = t.translation + t.forward() * extent * 0.5;
            let eye = focus - dir * extent * 2.0;
            let up = if dir.y.abs() > 0.99 { Vec3::X } else { Vec3::Y };
            let light_vp = Mat4::orthographic_rh(-extent, extent, -extent, extent, 0.1, extent * 4.5)
                * Mat4::look_at_rh(eye, focus, up);
            let g = Globals {
                view_proj: (proj * view_m).to_cols_array_2d(),
                camera_pos: t.translation.extend(1.0).to_array(),
                light_dir: dir.extend(0.0).to_array(),
                light_color: light.color.extend(1.0).to_array(),
                ambient: light.ambient.extend(1.0).to_array(),
                light_view_proj: light_vp.to_cols_array_2d(),
            };
            self.queue.write_buffer(&self.pass3d.globals, 0, bytemuck::bytes_of(&g));
            for (_, (t, g, m)) in world.query::<(&Transform, Option<&GlobalTransform>, &MeshRenderer)>().iter() {
                let model = g.map(|g| g.0).unwrap_or_else(|| t.matrix());
                self.mesh_items.push((
                    m.mesh.0,
                    m.texture.0,
                    MeshInstance { model: model.to_cols_array_2d(), color: m.color.to_array() },
                ));
            }
            self.mesh_items.sort_by_key(|(mesh, tex, _)| (*mesh, *tex));
        }
        self.mesh_data.clear();
        self.runs.clear();
        for (i, (mesh, tex, inst)) in self.mesh_items.iter().enumerate() {
            self.mesh_data.push(*inst);
            match self.runs.last_mut() {
                Some(r) if r.mesh == *mesh && r.texture == *tex => r.end = i as u32 + 1,
                _ => self.runs.push(Run { mesh: *mesh, texture: *tex, start: i as u32, end: i as u32 + 1 }),
            }
        }
        self.pass3d.instances.upload(&self.device, &self.queue, bytemuck::cast_slice(&self.mesh_data));
        let mesh_runs = std::mem::take(&mut self.runs);

        // ---- 2D ----
        let (cam_pos, zoom) = world
            .query::<(&Transform, &Camera2D)>()
            .iter()
            .find(|(_, (_, c))| c.active)
            .map(|(_, (t, c))| (t.translation, c.zoom.max(1e-4)))
            .unwrap_or((Vec3::ZERO, 1.0));
        let (hw, hh) = (w * 0.5 / zoom, h * 0.5 / zoom);
        let proj2d = Mat4::orthographic_rh(-hw, hw, -hh, hh, -1000.0, 1000.0);
        let view2d = Mat4::from_translation(Vec3::new(-cam_pos.x, -cam_pos.y, 0.0));
        let g2 = Globals {
            view_proj: (proj2d * view2d).to_cols_array_2d(),
            camera_pos: [0.0; 4],
            light_dir: [0.0; 4],
            light_color: [1.0; 4],
            ambient: [1.0; 4],
            light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        };
        self.queue.write_buffer(&self.pass2d.globals, 0, bytemuck::bytes_of(&g2));

        self.sprite_items.clear();
        for (_, (t, g, s)) in world.query::<(&Transform, Option<&GlobalTransform>, &Sprite)>().without::<&ScreenSpace>().iter() {
            // Children use their propagated world transform.
            let t = &g.map(|g| {
                let (scale, rotation, translation) = g.0.to_scale_rotation_translation();
                Transform { translation, rotation, scale }
            }).unwrap_or(*t);
            let size = s.size * t.scale.truncate();
            self.sprite_items.push((
                t.translation.z,
                s.texture.0,
                SpriteInstance {
                    pos: t.translation.to_array(),
                    size: size.to_array(),
                    rot: t.angle(),
                    color: s.color.to_array(),
                    uv_rect: s.uv_rect.to_array(),
                },
            ));
        }
        for (_, (t, tx)) in world.query::<(&Transform, &Text)>().iter() {
            if tx.screen_space {
                continue;
            }
            let items = &mut self.sprite_items;
            glyph_quads(&self.fonts, self.font.0, tx, |center, size, uv, tex| {
                items.push((
                    t.translation.z,
                    tex,
                    SpriteInstance {
                        pos: [t.translation.x + center.x, t.translation.y + center.y, t.translation.z],
                        size: size.to_array(),
                        rot: 0.0,
                        color: tx.color.to_array(),
                        uv_rect: uv.to_array(),
                    },
                ));
            });
        }
        // Back to front for correct alpha blending; group by texture within a layer.
        self.sprite_items.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        self.sprite_data.clear();
        let mut sprite_runs: Vec<Run> = Vec::new();
        for (i, (_, tex, inst)) in self.sprite_items.iter().enumerate() {
            self.sprite_data.push(*inst);
            match sprite_runs.last_mut() {
                Some(r) if r.texture == *tex => r.end = i as u32 + 1,
                _ => sprite_runs.push(Run { mesh: 0, texture: *tex, start: i as u32, end: i as u32 + 1 }),
            }
        }
        let world_run_count = sprite_runs.len();

        // HUD text: drawn last with a pixel-space projection (origin top-left, Y down).
        let ui_start = self.sprite_data.len() as u32;
        let mut ui_items: Vec<(f32, u32, SpriteInstance)> = Vec::new();
        for (_, (t, s, _)) in world.query::<(&Transform, &Sprite, &ScreenSpace)>().iter() {
            let size = s.size * t.scale.truncate();
            ui_items.push((
                t.translation.z,
                s.texture.0,
                SpriteInstance {
                    pos: [t.translation.x, -t.translation.y, 0.0],
                    size: size.to_array(),
                    rot: -t.angle(),
                    color: s.color.to_array(),
                    uv_rect: s.uv_rect.to_array(),
                },
            ));
        }
        for (_, (t, tx)) in world.query::<(&Transform, &Text)>().iter() {
            if !tx.screen_space {
                continue;
            }
            let origin = Vec2::new(t.translation.x, -t.translation.y);
            glyph_quads(&self.fonts, self.font.0, tx, |center, size, uv, tex| {
                ui_items.push((
                    t.translation.z,
                    tex,
                    SpriteInstance {
                        pos: [origin.x + center.x, origin.y + center.y, 0.0],
                        size: size.to_array(),
                        rot: 0.0,
                        color: tx.color.to_array(),
                        uv_rect: uv.to_array(),
                    },
                ));
            });
        }
        // Back to front by z, then grouped by texture; stable otherwise.
        ui_items.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut ui_runs: Vec<Run> = Vec::new();
        for (i, (_, tex, inst)) in ui_items.iter().enumerate() {
            self.sprite_data.push(*inst);
            let idx = ui_start + i as u32;
            match ui_runs.last_mut() {
                Some(r) if r.texture == *tex => r.end = idx + 1,
                _ => ui_runs.push(Run { mesh: 0, texture: *tex, start: idx, end: idx + 1 }),
            }
        }
        let ui_end = self.sprite_data.len() as u32;
        let ui_proj = Mat4::orthographic_rh(0.0, w, -h, 0.0, -1000.0, 1000.0);
        let gui = Globals { view_proj: ui_proj.to_cols_array_2d(), ..g2 };
        self.queue.write_buffer(&self.pass2d.ui_globals, 0, bytemuck::bytes_of(&gui));
        self.pass2d.instances.upload(&self.device, &self.queue, bytemuck::cast_slice(&self.sprite_data));

        // ---- encode ----
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        {
            // Depth-only pass from the light. Always cleared so the map is valid even with shadows off.
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow_pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if self.shadows && !mesh_runs.is_empty() {
                pass.set_pipeline(&self.shadow_pipeline);
                pass.set_bind_group(0, &self.pass3d.globals_bg, &[]);
                pass.set_vertex_buffer(1, self.pass3d.instances.buffer.slice(..));
                for r in &mesh_runs {
                    let Some(mesh) = self.meshes.get(r.mesh as usize) else { continue };
                    pass.set_vertex_buffer(0, mesh.vertex.slice(..));
                    pass.set_index_buffer(mesh.index.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..mesh.index_count, 0, r.start..r.end);
                }
            }
        }
        {
            let c = self.clear_color.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("3d_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: c[0], g: c[1], b: c[2], a: self.clear_color[3] }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_viewport(vx, vy, vw, vh, 0.0, 1.0);
            pass.set_scissor_rect(vx as u32, vy as u32, vw as u32, vh as u32);
            if !mesh_runs.is_empty() {
                pass.set_pipeline(&self.pass3d.pipeline);
                pass.set_bind_group(0, &self.pass3d.globals_bg, &[]);
                pass.set_bind_group(2, &self.shadow_bg, &[]);
                pass.set_vertex_buffer(1, self.pass3d.instances.buffer.slice(..));
                for r in &mesh_runs {
                    let Some(mesh) = self.meshes.get(r.mesh as usize) else { continue };
                    let Some(tex) = self.textures.get(r.texture as usize) else { continue };
                    pass.set_bind_group(1, &tex.bind_group, &[]);
                    pass.set_vertex_buffer(0, mesh.vertex.slice(..));
                    pass.set_index_buffer(mesh.index.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..mesh.index_count, 0, r.start..r.end);
                }
            }
        }
        if !sprite_runs.is_empty() || ui_end > ui_start {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("2d_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_viewport(vx, vy, vw, vh, 0.0, 1.0);
            pass.set_scissor_rect(vx as u32, vy as u32, vw as u32, vh as u32);
            pass.set_pipeline(&self.pass2d.pipeline);
            pass.set_bind_group(0, &self.pass2d.globals_bg, &[]);
            pass.set_vertex_buffer(0, self.pass2d.instances.buffer.slice(..));
            for r in &sprite_runs[..world_run_count] {
                let Some(tex) = self.textures.get(r.texture as usize) else { continue };
                pass.set_bind_group(1, &tex.bind_group, &[]);
                pass.draw(0..6, r.start..r.end);
            }
            if ui_end > ui_start {
                pass.set_bind_group(0, &self.pass2d.ui_globals_bg, &[]);
                for r in &ui_runs {
                    let Some(tex) = self.textures.get(r.texture as usize) else { continue };
                    pass.set_bind_group(1, &tex.bind_group, &[]);
                    pass.draw(0..6, r.start..r.end);
                }
            }
        }
        if let Some(f) = overlay.as_mut() {
            f(&mut OverlayArgs {
                device: &self.device,
                queue: &self.queue,
                encoder: &mut encoder,
                view: &view,
                size: UVec2::new(self.config.width, self.config.height),
                format: self.config.format,
            });
        }
        self.queue.submit(Some(encoder.finish()));
        frame.present();
        self.runs = mesh_runs; // give the allocation back
    }
}

/// Expand a [`Text`] into glyph quads `(centre relative to anchor, size, uv, texture)`.
fn glyph_quads(fonts: &[FontData], builtin: u32, tx: &Text, mut emit: impl FnMut(Vec2, Vec2, Vec4, u32)) {
    match tx.font.and_then(|h| fonts.get(h.0 as usize)) {
        Some(f) => {
            for g in font::layout(&f.atlas, &tx.content, tx.size) {
                emit(g.center, g.size, g.uv, f.texture);
            }
        }
        None => {
            for (center, uv) in text::layout(&tx.content, tx.size) {
                emit(center, Vec2::splat(tx.size), uv, builtin);
            }
        }
    }
}

fn create_depth(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

#[cfg(test)]
mod tests {
    use naga::{front::wgsl, valid::{Capabilities, ValidationFlags, Validator}};

    fn validate(src: &str) {
        let module = wgsl::parse_str(src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
        Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("validation failed: {e:?}"));
    }

    #[test]
    fn sprite_shader_is_valid() {
        validate(include_str!("shaders/sprite.wgsl"));
    }

    #[test]
    fn shadow_shader_is_valid() {
        validate(include_str!("shaders/shadow.wgsl"));
    }

    #[test]
    fn mesh_shader_is_valid() {
        validate(include_str!("shaders/mesh.wgsl"));
    }
}
