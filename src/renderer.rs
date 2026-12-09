//! Pure-Rust `wgpu` 3D / HD-2D Renderer for Chip's Challenge.
//! Builds 3D extruded architecture, hydraulic doors/toggle walls, recessed 3D shallow-water ripple
//! meshes, scrolling conveyors, projected surface decals, 2.5D normal-mapped HD sprites, 3D rigid-body
//! debris, dynamic point-light clustering, volumetric fog, and instanced fire/smoke/spark particles.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use crate::assets::{GeneratedAtlas, LAYER_BASIN_SIDE, LAYER_WALL_SIDE};
use crate::dat_parser::BOARD_SIZE;
use crate::mscc::MsccGame;
use crate::physics_fx::{
    FIRE_PROTO_FLAMES, FIRE_PROTO_SPARKS, FIRE_PROTOTYPE_COUNT, FLUID_SUB, FUSE_PROTOTYPE_COUNT,
    MAX_PARTICLES, PORTAL_PROTOTYPE_COUNT, Particle, ParticleKind, PhysicsFxWorld,
};
use crate::tiles::{
    Dir, MonsterKind, is_boot, is_chip, is_key, is_monster, is_swimming_chip, monster_kind, tile,
};
use crate::win95_res::{
    LAYER_AMIGA_BLOCK_TRANS, LAYER_AMIGA_EXIT_F1, LAYER_AMIGA_FIRE_F1, LAYER_AMIGA_FIRE_F2,
    LAYER_AMIGA_FIRE_F3, LAYER_AMIGA_SWIM_E, LAYER_AMIGA_SWIM_N, LAYER_AMIGA_SWIM_S,
    LAYER_AMIGA_SWIM_W, LAYER_AMIGA_TELE_F1, LAYER_AMIGA_WATER_F1, LAYER_AMIGA_WATER_F2,
    LAYER_AMIGA_WATER_F3, generate_amiga_ocs_atlas, generate_cleanroom_win95_atlas,
};
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec4};

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const MAX_WORLD_VERTS: usize = 131_072;
const MAX_LIGHTS: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EditionMode {
    Modern3D = 0,
    Win95 = 1,
    Amiga = 2,
}

impl EditionMode {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => EditionMode::Win95,
            2 => EditionMode::Amiga,
            _ => EditionMode::Modern3D,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CameraMode {
    Diorama = 0,
    TopDown2D = 1,
    Chase3D = 2,
    FirstPerson3D = 3,
}

impl CameraMode {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => CameraMode::TopDown2D,
            2 => CameraMode::Chase3D,
            3 => CameraMode::FirstPerson3D,
            _ => CameraMode::Diorama,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RenderSettings {
    pub edition: EditionMode,
    pub camera_mode: CameraMode,
    pub zoom: f32,        // 0.5 .. 2.2
    pub orbit_yaw: f32,   // radians offset in Diorama / Chase
    pub pitch_bias: f32,  // radians pitch tweak
    pub fog_enabled: bool,
    pub particles_enabled: bool,
    pub liquids_enabled: bool,
    pub decals_enabled: bool,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            edition: EditionMode::Modern3D,
            camera_mode: CameraMode::Diorama,
            zoom: 1.0,
            orbit_yaw: 0.0,
            pitch_bias: 0.0,
            fog_enabled: true,
            particles_enabled: true,
            liquids_enabled: true,
            decals_enabled: true,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct SceneUniforms {
    pub view_proj: [[f32; 4]; 4],
    pub cam_pos: [f32; 4],
    pub cam_right: [f32; 4],
    pub cam_up: [f32; 4],
    pub sun_dir: [f32; 4],
    pub fog_color: [f32; 4],
    pub lights_pos_rad: [[f32; 4]; MAX_LIGHTS],
    pub lights_col_int: [[f32; 4]; MAX_LIGHTS],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct WorldVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub layer: u32,
    pub flags: u32,
}

impl WorldVertex {
    const ATTRS: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x3,
        2 => Float32x2,
        3 => Float32x4,
        4 => Uint32,
        5 => Uint32,
    ];

    fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<WorldVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRS,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct ParticleGpuInstance {
    pub center: [f32; 3],
    pub size: f32,
    pub color: [f32; 4],
    pub life_ratio: f32,
    pub kind: u32,
    pub seed: f32,
}

impl ParticleGpuInstance {
    const ATTRS: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32,
        2 => Float32x4,
        3 => Float32,
        4 => Uint32,
        5 => Float32,
    ];

    fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<ParticleGpuInstance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &Self::ATTRS,
        }
    }
}

pub struct WgpuRenderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth_view: wgpu::TextureView,

    scene_buf: wgpu::Buffer,
    scene_bind_group: wgpu::BindGroup,
    win95_albedo_tex: wgpu::Texture,
    win95_bind_group: wgpu::BindGroup,
    amiga_bind_group: wgpu::BindGroup,
    pub win95_has_authentic_assets: bool,

    opaque_pipeline: wgpu::RenderPipeline,
    water_pipeline: wgpu::RenderPipeline,
    sprite_pipeline: wgpu::RenderPipeline,
    decal_pipeline: wgpu::RenderPipeline,
    retro_2d_pipeline: wgpu::RenderPipeline,
    smoke_particle_pipeline: wgpu::RenderPipeline,
    glow_particle_pipeline: wgpu::RenderPipeline,

    world_vbuf: wgpu::Buffer,
    particle_ibuf: wgpu::Buffer,

    // Scratch CPU batching & upload buffers (reused every frame with ZERO heap allocations)
    opaque_verts: Vec<WorldVertex>,
    water_verts: Vec<WorldVertex>,
    sprite_verts: Vec<WorldVertex>,
    decal_verts: Vec<WorldVertex>,
    upload_verts: Vec<WorldVertex>,
    smoke_insts: Vec<ParticleGpuInstance>,
    glow_insts: Vec<ParticleGpuInstance>,
    upload_parts: Vec<ParticleGpuInstance>,
    light_candidates: Vec<(f32, [f32; 4], [f32; 4])>,

    pub last_particle_instances: usize,
    pub last_cloned_plumes: usize,

    pub settings: RenderSettings,
    smooth_focus: Vec3,
    smooth_cam_pos: Vec3,
    last_inv_view_proj: Mat4,
    pub width: u32,
    pub height: u32,
}

impl WgpuRenderer {
    #[cfg(target_arch = "wasm32")]
    pub async fn create_from_canvas(
        canvas: web_sys::HtmlCanvasElement,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });

        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|e| format!("Failed to create WebGPU surface: {e:?}"))?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("No compatible WebGPU adapter found: {e:?}"))?;

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("chips3d-device"),
                required_limits: adapter.limits(),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("Failed to request WebGPU device: {e:?}"))?;

        device.on_uncaptured_error(std::sync::Arc::new(|err: wgpu::Error| {
            web_sys::console::error_1(&format!("[WebGPU Validation] {err}").into());
        }));

        let w = width.max(64);
        let h = height.max(64);
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .first()
            .copied()
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: w,
            height: h,
            desired_maximum_frame_latency: 2,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
        };
        surface.configure(&device, &config);

        Ok(Self::init_pipelines(surface, device, queue, config))
    }

    fn init_pipelines(
        surface: wgpu::Surface<'static>,
        device: wgpu::Device,
        queue: wgpu::Queue,
        config: wgpu::SurfaceConfiguration,
    ) -> Self {
        let depth_view = create_depth_view(&device, config.width, config.height);

        // Generate procedural 128x128 x 128-layer HD Albedo + PBR Normal/Roughness/Emissive Texture Arrays
        let atlas = GeneratedAtlas::generate();
        let tex_extent = wgpu::Extent3d {
            width: atlas.width,
            height: atlas.height,
            depth_or_array_layers: atlas.layers,
        };

        let albedo_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("chips-albedo-array"),
            size: tex_extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            texture_binding_view_dimension: None,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &albedo_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &atlas.albedo,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(atlas.width * 4),
                rows_per_image: Some(atlas.height),
            },
            tex_extent,
        );

        let material_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("chips-material-array"),
            size: tex_extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            texture_binding_view_dimension: None,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &material_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &atlas.material,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(atlas.width * 4),
                rows_per_image: Some(atlas.height),
            },
            tex_extent,
        );

        let array_view_desc = wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        };
        let albedo_view = albedo_tex.create_view(&array_view_desc);
        let material_view = material_tex.create_view(&array_view_desc);

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("chips-hd-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let nearest_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("chips-retro-nearest-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        // Clean-room Win95 32x32 VGA & Amiga 32x32 OCS/ECS pixel atlases (Win95 hot-swappable with CHIPS.EXE!)
        let win95_atlas = generate_cleanroom_win95_atlas();
        let amiga_atlas = generate_amiga_ocs_atlas();

        let create_albedo_array = |label: &str, data: &[u8]| -> wgpu::Texture {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: tex_extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                texture_binding_view_dimension: None,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(atlas.width * 4),
                    rows_per_image: Some(atlas.height),
                },
                tex_extent,
            );
            tex
        };

        let win95_albedo_tex = create_albedo_array("chips-win95-albedo-array", &win95_atlas.albedo);
        let win95_albedo_view = win95_albedo_tex.create_view(&array_view_desc);
        let amiga_albedo_tex = create_albedo_array("chips-amiga-albedo-array", &amiga_atlas.albedo);
        let amiga_albedo_view = amiga_albedo_tex.create_view(&array_view_desc);

        let scene_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene-uniform-buf"),
            size: std::mem::size_of::<SceneUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let scene_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene-bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&albedo_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&material_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let win95_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("win95-bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&win95_albedo_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&material_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&nearest_sampler),
                },
            ],
        });

        let amiga_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("amiga-bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&amiga_albedo_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&material_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&nearest_sampler),
                },
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("chips3d-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("chips3d-pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });

        let make_world_pipeline = |label: &str,
                                   fs_entry: &str,
                                   blend: Option<wgpu::BlendState>,
                                   depth_write: bool,
                                   cull: Option<wgpu::Face>,
                                   depth_bias: i32| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_world"),
                    compilation_options: Default::default(),
                    buffers: &[Some(WorldVertex::layout())],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: cull,
                    front_face: wgpu::FrontFace::Ccw,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState {
                        constant: depth_bias,
                        slope_scale: if depth_bias != 0 { -1.0 } else { 0.0 },
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs_entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config.format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let opaque_pipeline =
            make_world_pipeline("opaque-world", "fs_world", None, true, None, 0);
        let water_pipeline = make_world_pipeline(
            "water-liquid",
            "fs_world",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
            None,
            0,
        );
        let sprite_pipeline = make_world_pipeline(
            "hd2d-sprites",
            "fs_sprite_cutout",
            None,
            true,
            None,
            0,
        );
        let decal_pipeline = make_world_pipeline(
            "surface-decals",
            "fs_alpha_decal",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
            None,
            -2,
        );
        let retro_2d_pipeline = make_world_pipeline(
            "retro-2d-pixel-exact",
            "fs_retro_2d",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
            None,
            0,
        );

        let make_particle_pipeline = |label: &str, fs_entry: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_particle"),
                    compilation_options: Default::default(),
                    buffers: &[Some(ParticleGpuInstance::layout())],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs_entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config.format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let smoke_particle_pipeline = make_particle_pipeline(
            "smoke-particles",
            "fs_particle_smoke",
            wgpu::BlendState::ALPHA_BLENDING,
        );
        let premul_glow_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let glow_particle_pipeline = make_particle_pipeline(
            "glow-flame-particles",
            "fs_particle_glow",
            premul_glow_blend,
        );

        let world_vbuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("world-dynamic-vbuf"),
            size: (MAX_WORLD_VERTS * std::mem::size_of::<WorldVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let particle_ibuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle-dynamic-ibuf"),
            size: (MAX_PARTICLES * std::mem::size_of::<ParticleGpuInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let w = config.width;
        let h = config.height;
        Self {
            surface,
            device,
            queue,
            config,
            depth_view,
            scene_buf,
            scene_bind_group,
            win95_albedo_tex,
            win95_bind_group,
            amiga_bind_group,
            win95_has_authentic_assets: false,
            opaque_pipeline,
            water_pipeline,
            sprite_pipeline,
            decal_pipeline,
            retro_2d_pipeline,
            smoke_particle_pipeline,
            glow_particle_pipeline,
            world_vbuf,
            particle_ibuf,
            opaque_verts: Vec::with_capacity(32_768),
            water_verts: Vec::with_capacity(16_384),
            sprite_verts: Vec::with_capacity(8_192),
            decal_verts: Vec::with_capacity(8_192),
            upload_verts: Vec::with_capacity(49_152),
            smoke_insts: Vec::with_capacity(2_048),
            glow_insts: Vec::with_capacity(4_096),
            upload_parts: Vec::with_capacity(MAX_PARTICLES),
            light_candidates: Vec::with_capacity(96),
            last_particle_instances: 0,
            last_cloned_plumes: 0,
            settings: RenderSettings::default(),
            smooth_focus: Vec3::new(16.5, 0.2, 16.5),
            smooth_cam_pos: Vec3::new(16.5, 9.0, 23.5),
            last_inv_view_proj: Mat4::IDENTITY,
            width: w,
            height: h,
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let w = width.max(64);
        let h = height.max(64);
        if self.width == w && self.height == h {
            return;
        }
        self.width = w;
        self.height = h;
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(&self.device, &self.config);
        self.depth_view = create_depth_view(&self.device, w, h);
    }

    pub fn snap_camera_to_chip(&mut self, fx: &PhysicsFxWorld) {
        let (cx, cz, _) = fx.chip_move.current_pos();
        self.smooth_focus = Vec3::new(cx, 0.25, cz);
        self.smooth_cam_pos = Vec3::new(cx, 8.5, cz + 6.5);
    }

    /// Hot-swap the `Win95` 128-layer GPU texture array in-place with extracted `CHIPS.EXE` (`OBJ32_4`)
    /// or standalone `OBJ32_4.BMP` bitmaps (or restore clean-room Win95 VGA fallback).
    pub fn upload_win95_atlas(&mut self, atlas: &GeneratedAtlas, authentic: bool) {
        let tex_extent = wgpu::Extent3d {
            width: atlas.width,
            height: atlas.height,
            depth_or_array_layers: atlas.layers,
        };
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.win95_albedo_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &atlas.albedo,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(atlas.width * 4),
                rows_per_image: Some(atlas.height),
            },
            tex_extent,
        );
        self.win95_has_authentic_assets = authentic;
    }

    /// Unproject normalized canvas coordinates `ndc_x, ndc_y in [-1..1]` onto the `y = 0` board plane.
    pub fn pick_board_tile(&self, ndc_x: f32, ndc_y: f32) -> Option<(i32, i32)> {
        let near = self.last_inv_view_proj * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
        let far = self.last_inv_view_proj * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
        if near.w.abs() < 1e-6 || far.w.abs() < 1e-6 {
            return None;
        }
        let p0 = near.truncate() / near.w;
        let p1 = far.truncate() / far.w;
        let dir = p1 - p0;
        if dir.y.abs() < 1e-5 {
            return None;
        }
        let t = -p0.y / dir.y;
        if t < 0.0 {
            return None;
        }
        let hit = p0 + dir * t;
        let tx = hit.x.floor() as i32;
        let ty = hit.z.floor() as i32;
        if (0..BOARD_SIZE as i32).contains(&tx) && (0..BOARD_SIZE as i32).contains(&ty) {
            Some((tx, ty))
        } else {
            None
        }
    }

    pub fn render(&mut self, dt: f32, game: &MsccGame, fx: &PhysicsFxWorld) {
        if self.settings.edition != EditionMode::Modern3D {
            self.render_retro_2d(game, fx);
            return;
        }

        let surface_tex = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex) => tex,
            wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            _ => return,
        };

        let frame_view = surface_tex
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        // 1. Update Camera & Gather Dynamic Point Lights
        let (chip_wx, chip_wz, chip_hop) = fx.chip_move.current_pos();
        let chip_pos = Vec3::new(chip_wx, 0.25 + chip_hop * 0.14, chip_wz) + fx.bump_offset;
        let follow_lerp = 1.0 - (-dt.clamp(0.001, 0.05) * 12.0).exp();
        self.smooth_focus = self.smooth_focus.lerp(chip_pos, follow_lerp);

        let aspect = (self.width as f32 / self.height.max(1) as f32).max(0.25);
        // Adapt camera distance gently on narrow portrait mobile screens so >=9 tiles stay visible!
        let portrait_scale = if aspect < 1.0 {
            (1.0 / aspect).powf(0.42)
        } else {
            1.0
        };
        let zoom = self.settings.zoom.clamp(0.45, 2.4);

        let shake = if fx.camera_shake > 0.001 {
            Vec3::new(
                (fx.time * 47.0).sin() * fx.camera_shake * 0.18,
                (fx.time * 59.0).cos() * fx.camera_shake * 0.12,
                (fx.time * 53.0).sin() * fx.camera_shake * 0.18,
            )
        } else {
            Vec3::ZERO
        };

        let (cam_eye, cam_target, cam_up_hint, fov_y) = match self.settings.camera_mode {
            CameraMode::Diorama => {
                let dist = 9.2 * zoom * portrait_scale;
                let pitch = (0.94 + self.settings.pitch_bias).clamp(0.45, 1.42);
                let yaw = self.settings.orbit_yaw;
                let offset = Vec3::new(
                    yaw.sin() * pitch.cos() * dist,
                    pitch.sin() * dist,
                    yaw.cos() * pitch.cos() * dist,
                );
                let target = self.smooth_focus + shake;
                self.smooth_cam_pos = self.smooth_cam_pos.lerp(target + offset, follow_lerp);
                (self.smooth_cam_pos, target, Vec3::Y, 45.0f32.to_radians())
            }
            CameraMode::TopDown2D => {
                let dist = 16.5 * zoom * portrait_scale;
                // Clamp center so 9x9..11x11 stays framed inside 32x32 board like MSCC
                let fx_clamped = self.smooth_focus.x.clamp(4.5, 27.5);
                let fz_clamped = self.smooth_focus.z.clamp(4.5, 27.5);
                let target = Vec3::new(fx_clamped, 0.0, fz_clamped) + shake;
                let eye = target + Vec3::new(0.0, dist, 0.001);
                self.smooth_cam_pos = eye;
                (eye, target, Vec3::NEG_Z, 32.0f32.to_radians())
            }
            CameraMode::Chase3D => {
                let yaw = fx.chip_yaw + self.settings.orbit_yaw;
                let forward = Vec3::new(yaw.sin(), 0.0, -yaw.cos());
                let dist = 3.8 * zoom;
                let height = (2.25 + self.settings.pitch_bias * 1.4).clamp(1.1, 4.5) * zoom;
                let desired_eye = chip_pos - forward * dist + Vec3::new(0.0, height, 0.0);
                self.smooth_cam_pos = self.smooth_cam_pos.lerp(desired_eye, follow_lerp);
                let target = chip_pos + forward * 2.2 + Vec3::new(0.0, 0.35, 0.0) + shake;
                (self.smooth_cam_pos + shake, target, Vec3::Y, 56.0f32.to_radians())
            }
            CameraMode::FirstPerson3D => {
                let yaw = fx.chip_yaw + self.settings.orbit_yaw;
                let pitch = (-0.08 - self.settings.pitch_bias * 0.5).clamp(-0.75, 0.55);
                let forward = Vec3::new(
                    yaw.sin() * pitch.cos(),
                    pitch.sin(),
                    -yaw.cos() * pitch.cos(),
                );
                let eye = Vec3::new(chip_pos.x, 0.62 + chip_hop * 0.06, chip_pos.z) + shake;
                self.smooth_cam_pos = eye;
                (eye, eye + forward * 4.0, Vec3::Y, 68.0f32.to_radians())
            }
        };

        let view = mat4_look_at_rh(cam_eye, cam_target, cam_up_hint);
        let proj = mat4_perspective_wgpu_rh(fov_y, aspect, 0.12, 90.0);
        let view_proj = proj * view;
        self.last_inv_view_proj = view_proj.inverse();

        let forward_dir = (cam_target - cam_eye).normalize_or_zero();
        let cam_right = forward_dir.cross(cam_up_hint).normalize_or_zero();
        let cam_up = cam_right.cross(forward_dir).normalize_or_zero();

        let fog_density = if !self.settings.fog_enabled
            || self.settings.camera_mode == CameraMode::TopDown2D
        {
            0.0
        } else {
            match self.settings.camera_mode {
                CameraMode::Diorama => 0.030,
                CameraMode::Chase3D => 0.045,
                CameraMode::FirstPerson3D => 0.058,
                CameraMode::TopDown2D => 0.0,
            }
        };

        let (lights_pos_rad, lights_col_int, light_count) = gather_dynamic_lights(
            game,
            fx,
            chip_pos,
            self.settings.camera_mode,
            &mut self.light_candidates,
        );

        let uniforms = SceneUniforms {
            view_proj: view_proj.to_cols_array_2d(),
            cam_pos: [cam_eye.x, cam_eye.y, cam_eye.z, fx.time],
            cam_right: [
                cam_right.x,
                cam_right.y,
                cam_right.z,
                self.settings.camera_mode as u8 as f32,
            ],
            cam_up: [cam_up.x, cam_up.y, cam_up.z, fog_density],
            sun_dir: [0.42, 0.84, 0.34, 1.0],
            fog_color: [0.06, 0.08, 0.13, light_count as f32],
            lights_pos_rad,
            lights_col_int,
        };
        self.queue
            .write_buffer(&self.scene_buf, 0, bytemuck::bytes_of(&uniforms));

        // 2. Build Frustum-Culled Scene Geometry & Cloned Prototype Particle Batches
        let frustum = ViewFrustum::from_view_proj(view_proj);
        self.build_scene_batches(game, fx, cam_eye, &frustum);

        // Concatenate world vertex streams into persistent `upload_verts` (zero per-frame heap alloc!)
        let o_start = 0usize;
        let o_len = self.opaque_verts.len();
        let w_start = o_start + o_len;
        let w_len = self.water_verts.len();
        let s_start = w_start + w_len;
        let s_len = self.sprite_verts.len();
        let d_start = s_start + s_len;
        let d_len = self.decal_verts.len();
        let total_verts = (d_start + d_len).min(MAX_WORLD_VERTS);

        if total_verts > 0 {
            self.upload_verts.clear();
            self.upload_verts.extend_from_slice(&self.opaque_verts);
            self.upload_verts.extend_from_slice(&self.water_verts);
            self.upload_verts.extend_from_slice(&self.sprite_verts);
            self.upload_verts.extend_from_slice(&self.decal_verts);
            self.upload_verts.truncate(MAX_WORLD_VERTS);
            self.queue.write_buffer(
                &self.world_vbuf,
                0,
                bytemuck::cast_slice(&self.upload_verts),
            );
        }

        let sm_start = 0usize;
        let sm_len = self.smoke_insts.len();
        let gl_start = sm_start + sm_len;
        let gl_len = self.glow_insts.len();
        let total_parts = (gl_start + gl_len).min(MAX_PARTICLES);
        self.last_particle_instances = total_parts;

        if total_parts > 0 {
            self.upload_parts.clear();
            self.upload_parts.extend_from_slice(&self.smoke_insts);
            self.upload_parts.extend_from_slice(&self.glow_insts);
            self.upload_parts.truncate(MAX_PARTICLES);
            self.queue.write_buffer(
                &self.particle_ibuf,
                0,
                bytemuck::cast_slice(&self.upload_parts),
            );
        }

        // 3. Encode & Submit WebGPU RenderPass
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("chips3d-frame-encoder"),
            });

        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("chips3d-main-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &frame_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.035,
                            g: 0.048,
                            b: 0.082,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            rpass.set_bind_group(0, &self.scene_bind_group, &[]);

            if total_verts > 0 {
                rpass.set_vertex_buffer(0, self.world_vbuf.slice(..));

                if o_len > 0 && o_start + o_len <= total_verts {
                    rpass.set_pipeline(&self.opaque_pipeline);
                    rpass.draw(o_start as u32..(o_start + o_len) as u32, 0..1);
                }

                if s_len > 0 && s_start + s_len <= total_verts {
                    rpass.set_pipeline(&self.sprite_pipeline);
                    rpass.draw(s_start as u32..(s_start + s_len) as u32, 0..1);
                }

                if w_len > 0 && w_start + w_len <= total_verts {
                    rpass.set_pipeline(&self.water_pipeline);
                    rpass.draw(w_start as u32..(w_start + w_len) as u32, 0..1);
                }

                if d_len > 0 && d_start + d_len <= total_verts {
                    rpass.set_pipeline(&self.decal_pipeline);
                    rpass.draw(d_start as u32..(d_start + d_len) as u32, 0..1);
                }
            }

            if total_parts > 0 && self.settings.particles_enabled {
                rpass.set_vertex_buffer(0, self.particle_ibuf.slice(..));

                if sm_len > 0 && sm_start + sm_len <= total_parts {
                    rpass.set_pipeline(&self.smoke_particle_pipeline);
                    rpass.draw(0..6, sm_start as u32..(sm_start + sm_len) as u32);
                }

                if gl_len > 0 && gl_start + gl_len <= total_parts {
                    rpass.set_pipeline(&self.glow_particle_pipeline);
                    rpass.draw(0..6, gl_start as u32..(gl_start + gl_len) as u32);
                }
            }
        }

        self.queue.submit([encoder.finish()]);
        self.queue.present(surface_tex);
    }

    /// Dedicated pixel-exact 2D `9x9` viewport render path for `EditionMode::Win95` (discrete 1:1 `CHIPS.EXE`)
    /// and `EditionMode::Amiga` (smooth continuous pixel scrolling, linear sub-tile actor gliding,
    /// multi-frame animated Amiga OCS/ECS tiles, and copper-bar level wipe).
    fn render_retro_2d(&mut self, game: &MsccGame, fx: &PhysicsFxWorld) {
        self.last_particle_instances = 0;
        self.last_cloned_plumes = 0;
        let surface_tex = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex) => tex,
            wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            _ => return,
        };
        let frame_view = surface_tex
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let is_amiga = self.settings.edition == EditionMode::Amiga;
        let max_vp = (BOARD_SIZE - 9) as f32;

        // Win95: discrete integer 9x9 viewport (`seg4.asm:484-530`).
        // Amiga: continuous sub-tile scrolling 9x9 viewport tracking Chip's linear glide!
        let (vp_x, vp_y) = if is_amiga {
            let (cx, cz) = fx.chip_move.linear_pos();
            (
                (cx - 0.5 - 4.0).clamp(0.0, max_vp),
                (cz - 0.5 - 4.0).clamp(0.0, max_vp),
            )
        } else {
            (
                (game.chip_x - 4).clamp(0, BOARD_SIZE as i32 - 9) as f32,
                (game.chip_y - 4).clamp(0, BOARD_SIZE as i32 - 9) as f32,
            )
        };

        let aspect = (self.width as f32 / self.height.max(1) as f32).max(0.25);
        let (half_w, half_h) = if aspect >= 1.0 {
            (4.5 * aspect, 4.5)
        } else {
            (4.5, 4.5 / aspect)
        };
        let center_x = vp_x + 4.5;
        let center_z = vp_y + 4.5;

        // Top-down 2D orthographic matrix mapping [vp_x..vp_x+9] x [vp_y..vp_y+9] to NDC [-1..1]
        // while keeping y=0 unprojection identical for `pick_board_tile(ndc_x, ndc_y)`!
        let view_proj = Mat4::from_cols(
            Vec4::new(1.0 / half_w, 0.0, 0.0, 0.0),
            Vec4::new(0.0, 0.0, -0.25, 0.0),
            Vec4::new(0.0, -1.0 / half_h, 0.0, 0.0),
            Vec4::new(-center_x / half_w, center_z / half_h, 0.5, 1.0),
        );
        self.last_inv_view_proj = view_proj.inverse();

        let is_srgb_surface = matches!(
            self.config.format,
            wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        let needs_srgb_encode = if is_srgb_surface { 0.0 } else { 1.0 };

        let uniforms = SceneUniforms {
            view_proj: view_proj.to_cols_array_2d(),
            cam_pos: [center_x, 4.0, center_z, fx.time],
            cam_right: [1.0, 0.0, 0.0, 1.0],
            cam_up: [0.0, 0.0, -1.0, 0.0],
            sun_dir: [vp_x, vp_y, 9.0, needs_srgb_encode],
            fog_color: [0.0, 0.0, 0.0, 0.0],
            lights_pos_rad: [[0.0; 4]; MAX_LIGHTS],
            lights_col_int: [[0.0; 4]; MAX_LIGHTS],
        };
        self.queue
            .write_buffer(&self.scene_buf, 0, bytemuck::bytes_of(&uniforms));

        self.opaque_verts.clear();
        if is_amiga {
            self.build_amiga_2d_verts(game, fx, vp_x, vp_y);
        } else {
            self.build_win95_2d_verts(game, vp_x as usize, vp_y as usize);
        }

        let vert_count = self.opaque_verts.len().min(MAX_WORLD_VERTS);
        if vert_count > 0 {
            self.queue.write_buffer(
                &self.world_vbuf,
                0,
                bytemuck::cast_slice(&self.opaque_verts[..vert_count]),
            );
        }

        let clear_color = if is_amiga {
            wgpu::Color {
                r: 0.055,
                g: 0.075,
                b: 0.125,
                a: 1.0,
            }
        } else {
            // Win95 sunken viewport border dark gray
            wgpu::Color {
                r: 0.502,
                g: 0.502,
                b: 0.502,
                a: 1.0,
            }
        };

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("retro-2d-encoder"),
            });

        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("retro-2d-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &frame_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            let bg = if is_amiga {
                &self.amiga_bind_group
            } else {
                &self.win95_bind_group
            };
            rpass.set_bind_group(0, bg, &[]);
            if vert_count > 0 {
                rpass.set_pipeline(&self.retro_2d_pipeline);
                rpass.set_vertex_buffer(0, self.world_vbuf.slice(..));
                rpass.draw(0..vert_count as u32, 0..1);
            }
        }

        self.queue.submit([encoder.finish()]);
        self.queue.present(surface_tex);
    }

    /// Exact `seg2.asm:DrawTile` 1:1 discrete Win95 9x9 tile compositor.
    fn build_win95_2d_verts(&mut self, game: &MsccGame, vp_x: usize, vp_y: usize) {
        let white = [1.0, 1.0, 1.0, 1.0];
        let end_x = (vp_x + 9).min(BOARD_SIZE);
        let end_y = (vp_y + 9).min(BOARD_SIZE);

        for ty in vp_y..end_y {
            for tx in vp_x..end_x {
                let idx = ty * BOARD_SIZE + tx;
                let u = game.upper[idx];
                let l = game.lower[idx];
                let x0 = tx as f32;
                let z0 = ty as f32;

                if (tile::FIRST_TRANSPARENT..=tile::LAST_TRANSPARENT).contains(&u) {
                    push_retro_quad(&mut self.opaque_verts, x0, z0, 1.0, 1.0, 0.0, l as u32, 0, white);
                    push_retro_quad(&mut self.opaque_verts, x0, z0, 1.0, 1.0, 0.2, u as u32, 0, white);
                } else {
                    push_retro_quad(&mut self.opaque_verts, x0, z0, 1.0, 1.0, 0.0, u as u32, 0, white);
                }
            }
        }
    }

    /// Smooth-scrolling 9x9 Amiga OCS/ECS compositor with sub-tile actor gliding,
    /// multi-frame animated water/fire/exit/teleport tiles, and copper-blind level wipe.
    fn build_amiga_2d_verts(&mut self, game: &MsccGame, fx: &PhysicsFxWorld, vp_x: f32, vp_y: f32) {
        let white = [1.0, 1.0, 1.0, 1.0];
        let anim_tick = (fx.time * 7.5) as usize;

        let min_tx = (vp_x.floor() as i32 - 1).max(0) as usize;
        let max_tx = ((vp_x + 9.0).ceil() as i32).min(BOARD_SIZE as i32 - 1) as usize;
        let min_ty = (vp_y.floor() as i32 - 1).max(0) as usize;
        let max_ty = ((vp_y + 9.0).ceil() as i32).min(BOARD_SIZE as i32 - 1) as usize;

        // 1. Static Board & Animated Environment Tiles
        for ty in min_ty..=max_ty {
            for tx in min_tx..=max_tx {
                let idx = ty * BOARD_SIZE + tx;
                let u = game.upper[idx];
                let l = game.lower[idx];
                let x0 = tx as f32;
                let z0 = ty as f32;

                if is_chip(u) {
                    let fl = amiga_anim_layer(l, anim_tick, tx, ty);
                    push_retro_quad(&mut self.opaque_verts, x0, z0, 1.0, 1.0, 0.0, fl, 0, white);
                } else if is_monster(u) {
                    let fl = amiga_anim_layer(l, anim_tick, tx, ty);
                    push_retro_quad(&mut self.opaque_verts, x0, z0, 1.0, 1.0, 0.0, fl, 0, white);
                    let is_active = game
                        .monsters
                        .iter()
                        .any(|m| m.x == tx as i32 && m.y == ty as i32);
                    if !is_active {
                        // Inert template monster inside a Clone Machine
                        push_retro_quad(
                            &mut self.opaque_verts,
                            x0,
                            z0,
                            1.0,
                            1.0,
                            0.15,
                            u as u32,
                            0,
                            white,
                        );
                    }
                } else if u == tile::BLOCK {
                    let fl = amiga_anim_layer(l, anim_tick, tx, ty);
                    push_retro_quad(&mut self.opaque_verts, x0, z0, 1.0, 1.0, 0.0, fl, 0, white);
                    let is_gliding = fx.block_anims.iter().any(|b| {
                        b.dest_x == tx as i32 && b.dest_y == ty as i32 && b.mv.progress < 1.0
                    });
                    if !is_gliding {
                        push_retro_quad(
                            &mut self.opaque_verts,
                            x0,
                            z0,
                            1.0,
                            1.0,
                            0.20,
                            LAYER_AMIGA_BLOCK_TRANS as u32,
                            0,
                            white,
                        );
                    }
                } else if (tile::FIRST_TRANSPARENT..=tile::LAST_TRANSPARENT).contains(&u) {
                    let fl = amiga_anim_layer(l, anim_tick, tx, ty);
                    push_retro_quad(&mut self.opaque_verts, x0, z0, 1.0, 1.0, 0.0, fl, 0, white);
                    push_retro_quad(
                        &mut self.opaque_verts,
                        x0,
                        z0,
                        1.0,
                        1.0,
                        0.15,
                        u as u32,
                        0,
                        white,
                    );
                } else {
                    let ul = amiga_anim_layer(u, anim_tick, tx, ty);
                    push_retro_quad(&mut self.opaque_verts, x0, z0, 1.0, 1.0, 0.0, ul, 0, white);
                }
            }
        }

        // 2. Gliding Blocks (`0.0 -> 1.0` linear constant-speed sub-tile push/slide)
        for b in &fx.block_anims {
            if b.mv.progress < 1.0
                && (0..BOARD_SIZE as i32).contains(&b.dest_x)
                && (0..BOARD_SIZE as i32).contains(&b.dest_y)
            {
                let didx = b.dest_y as usize * BOARD_SIZE + b.dest_x as usize;
                if game.upper[didx] == tile::BLOCK {
                    let (bx, bz) = b.mv.linear_pos();
                    push_retro_quad(
                        &mut self.opaque_verts,
                        bx - 0.5,
                        bz - 0.5,
                        1.0,
                        1.0,
                        0.25,
                        LAYER_AMIGA_BLOCK_TRANS as u32,
                        0,
                        white,
                    );
                }
            }
        }

        // 3. Gliding Monsters
        for m in &game.monsters {
            let (mx, mz) = fx
                .monster_moves
                .iter()
                .find(|(id, _)| *id == m.id)
                .map(|(_, mv)| mv.linear_pos())
                .unwrap_or((m.x as f32 + 0.5, m.y as f32 + 0.5));
            if mx + 0.6 >= vp_x
                && mx - 0.6 <= vp_x + 9.0
                && mz + 0.6 >= vp_y
                && mz - 0.6 <= vp_y + 9.0
            {
                push_retro_quad(
                    &mut self.opaque_verts,
                    mx - 0.5,
                    mz - 0.5,
                    1.0,
                    1.0,
                    0.35,
                    m.tile as u32,
                    0,
                    white,
                );
            }
        }

        // 4. Gliding Hero (Chip)
        if (0..BOARD_SIZE as i32).contains(&game.chip_x)
            && (0..BOARD_SIZE as i32).contains(&game.chip_y)
        {
            let chip_u = game.upper[game.chip_y as usize * BOARD_SIZE + game.chip_x as usize];
            if is_chip(chip_u) {
                let (cx, cz) = fx.chip_move.linear_pos();
                let layer = if is_swimming_chip(chip_u) {
                    match Dir::from_low_bits(chip_u) {
                        Dir::North => LAYER_AMIGA_SWIM_N,
                        Dir::West => LAYER_AMIGA_SWIM_W,
                        Dir::South => LAYER_AMIGA_SWIM_S,
                        Dir::East => LAYER_AMIGA_SWIM_E,
                    }
                } else {
                    chip_u
                };
                push_retro_quad(
                    &mut self.opaque_verts,
                    cx - 0.5,
                    cz - 0.5,
                    1.0,
                    1.0,
                    0.45,
                    layer as u32,
                    0,
                    white,
                );
            }
        }

        // 5. Amiga OCS Copper-Blind Horizontal Level Wipe (`0.0 -> 1.0` over 0.32s)
        if fx.wipe_progress < 1.0 {
            let open = fx.wipe_progress.clamp(0.0, 1.0);
            for row in 0..9 {
                let stagger = (row as f32) * 0.035;
                let slat_h = (1.0 - ((open - stagger) / (1.0 - 0.28)).clamp(0.0, 1.0)).clamp(0.0, 1.0);
                if slat_h > 0.01 {
                    let y0 = vp_y + row as f32;
                    push_retro_quad(
                        &mut self.opaque_verts,
                        vp_x,
                        y0,
                        9.0,
                        slat_h,
                        0.72,
                        0,
                        10,
                        [0.06, 0.09, 0.17, 1.0],
                    );
                    let bar_h = slat_h.min(0.11);
                    push_retro_quad(
                        &mut self.opaque_verts,
                        vp_x,
                        y0 + slat_h - bar_h,
                        9.0,
                        bar_h,
                        0.76,
                        0,
                        10,
                        [0.86, 0.54, 0.22, 1.0],
                    );
                }
            }
        }
    }

    fn build_scene_batches(
        &mut self,
        game: &MsccGame,
        fx: &PhysicsFxWorld,
        cam_eye: Vec3,
        frustum: &ViewFrustum,
    ) {
        self.opaque_verts.clear();
        self.water_verts.clear();
        self.sprite_verts.clear();
        self.decal_verts.clear();
        self.smoke_insts.clear();
        self.glow_insts.clear();
        self.last_cloned_plumes = 0;

        let is_2d = self.settings.camera_mode == CameraMode::TopDown2D;
        let particles_on = self.settings.particles_enabled;

        // 0. Prioritize transient event particles (explosions, splashes, pickups, footsteps) first
        if particles_on {
            for p in &fx.particles {
                if !frustum.intersects_sphere(p.pos, 0.95) {
                    continue;
                }
                push_particle_instance(&mut self.smoke_insts, &mut self.glow_insts, *p, Vec3::ZERO, 0, 1.0, 0.0);
            }
        }

        let focus = self.smooth_focus;
        let cull_rad = match self.settings.camera_mode {
            CameraMode::TopDown2D => 24.0 * self.settings.zoom,
            _ => 22.0,
        };
        let min_tx = ((focus.x - cull_rad).floor() as i32).max(0) as usize;
        let max_tx = ((focus.x + cull_rad).ceil() as i32).min(BOARD_SIZE as i32 - 1) as usize;
        let min_ty = ((focus.z - cull_rad).floor() as i32).max(0) as usize;
        let max_ty = ((focus.z + cull_rad).ceil() as i32).min(BOARD_SIZE as i32 - 1) as usize;

        for ty in min_ty..=max_ty {
            for tx in min_tx..=max_tx {
                let x0 = tx as f32;
                let z0 = ty as f32;

                // True 3D camera view-frustum culling (with generous bounds for 1.8m flames & bevels)
                if !frustum.intersects_aabb(
                    Vec3::new(x0 - 0.55, -0.45, z0 - 0.55),
                    Vec3::new(x0 + 1.55, 1.95, z0 + 1.55),
                ) {
                    continue;
                }

                let idx = ty * BOARD_SIZE + tx;
                let u = game.upper[idx];
                let l = game.lower[idx];
                let top_is_overlay = is_overlay_tile(u);
                let base_tile = if top_is_overlay { l } else { u };

                // 1. Render Base Tile / Neighbor-Culled Recessed Liquid Basin / Neighbor-Culled Architecture
                let dyn_h = fx.wall_heights[idx];
                if is_recessed_water(base_tile) {
                    let mut side_mask = 0u8;
                    if ty == 0 || !is_recessed_water(resolved_base_tile(game, tx, ty - 1)) {
                        side_mask |= SIDE_NORTH;
                    }
                    if ty + 1 >= BOARD_SIZE || !is_recessed_water(resolved_base_tile(game, tx, ty + 1)) {
                        side_mask |= SIDE_SOUTH;
                    }
                    if tx == 0 || !is_recessed_water(resolved_base_tile(game, tx - 1, ty)) {
                        side_mask |= SIDE_WEST;
                    }
                    if tx + 1 >= BOARD_SIZE || !is_recessed_water(resolved_base_tile(game, tx + 1, ty)) {
                        side_mask |= SIDE_EAST;
                    }
                    push_recessed_basin_culled(
                        &mut self.opaque_verts,
                        x0,
                        z0,
                        tile::WATER,
                        0,
                        is_2d,
                        side_mask,
                    );
                    if self.settings.liquids_enabled && !is_2d {
                        push_animated_water_patch(&mut self.water_verts, tx, ty, &fx.fluid);
                    } else {
                        push_flat_quad(
                            &mut self.opaque_verts,
                            x0,
                            z0,
                            -0.04,
                            tile::WATER as u32,
                            1,
                            [1.0, 1.0, 1.0, 1.0],
                        );
                    }
                } else if base_tile == tile::FIRE {
                    let n_fire = ty > 0 && resolved_base_tile(game, tx, ty - 1) == tile::FIRE;
                    let s_fire = ty + 1 < BOARD_SIZE && resolved_base_tile(game, tx, ty + 1) == tile::FIRE;
                    let w_fire = tx > 0 && resolved_base_tile(game, tx - 1, ty) == tile::FIRE;
                    let e_fire = tx + 1 < BOARD_SIZE && resolved_base_tile(game, tx + 1, ty) == tile::FIRE;
                    let mut side_mask = 0u8;
                    if !n_fire {
                        side_mask |= SIDE_NORTH;
                    }
                    if !s_fire {
                        side_mask |= SIDE_SOUTH;
                    }
                    if !w_fire {
                        side_mask |= SIDE_WEST;
                    }
                    if !e_fire {
                        side_mask |= SIDE_EAST;
                    }
                    push_recessed_basin_culled(
                        &mut self.opaque_verts,
                        x0,
                        z0,
                        tile::FIRE,
                        2,
                        is_2d,
                        side_mask,
                    );

                    // Clone-stamp O(1) canonical prototype fire physics onto this visible fire tile!
                    if particles_on && !is_2d {
                        let interior_fire = n_fire && s_fire && w_fire && e_fire;
                        let wx = x0 + 0.5;
                        let wz = z0 + 0.5;
                        let d2 = (wx - focus.x).powi(2) + (wz - focus.z).powi(2);
                        if stamp_fire_prototype(
                            &mut self.smoke_insts,
                            &mut self.glow_insts,
                            &fx.prototypes,
                            tile_coord_hash(tx, ty),
                            Vec3::new(wx, 0.0, wz),
                            d2,
                            interior_fire && ((tx ^ ty) & 3) != 0,
                        ) {
                            self.last_cloned_plumes += 1;
                        }
                    }
                } else if dyn_h > 0.02 && !top_is_overlay {
                    let h = if is_2d { 0.14 * dyn_h } else { 0.96 * dyn_h };
                    let side_layer = match base_tile {
                        tile::WALL | tile::HIDDEN_WALL => LAYER_WALL_SIDE,
                        _ => base_tile,
                    };
                    let side_mask = if dyn_h >= 0.98 && !is_2d {
                        let mut m = 0u8;
                        if ty == 0 || !is_settled_full_wall(game, fx, tx, ty - 1) {
                            m |= SIDE_NORTH;
                        }
                        if ty + 1 >= BOARD_SIZE || !is_settled_full_wall(game, fx, tx, ty + 1) {
                            m |= SIDE_SOUTH;
                        }
                        if tx == 0 || !is_settled_full_wall(game, fx, tx - 1, ty) {
                            m |= SIDE_WEST;
                        }
                        if tx + 1 >= BOARD_SIZE || !is_settled_full_wall(game, fx, tx + 1, ty) {
                            m |= SIDE_EAST;
                        }
                        m
                    } else {
                        SIDE_ALL
                    };
                    push_bevel_box_culled(
                        &mut self.opaque_verts,
                        x0,
                        0.0,
                        z0,
                        1.0,
                        h,
                        1.0,
                        base_tile as u32,
                        side_layer as u32,
                        [1.0, 1.0, 1.0, 1.0],
                        side_mask,
                    );
                } else {
                    let floor_layer = match base_tile {
                        tile::INVISIBLE_WALL | tile::POPUP_WALL => tile::FLOOR,
                        _ => base_tile,
                    };
                    let flag = match base_tile {
                        tile::FORCE_N => 3,
                        tile::FORCE_S => 4,
                        tile::FORCE_E => 5,
                        tile::FORCE_W => 6,
                        _ => 0,
                    };
                    let y_elev = match base_tile {
                        tile::DIRT => 0.14,
                        tile::GRAVEL => 0.04,
                        _ => 0.0,
                    };
                    if y_elev > 0.01 && !is_2d {
                        push_bevel_box(
                            &mut self.opaque_verts,
                            x0,
                            0.0,
                            z0,
                            1.0,
                            y_elev,
                            1.0,
                            floor_layer as u32,
                            floor_layer as u32,
                            [1.0, 1.0, 1.0, 1.0],
                        );
                    } else {
                        push_flat_quad(
                            &mut self.opaque_verts,
                            x0,
                            z0,
                            0.0,
                            floor_layer as u32,
                            flag,
                            [1.0, 1.0, 1.0, 1.0],
                        );
                    }

                    // 3D Raised Ice Corner Bumpers
                    if !is_2d
                        && matches!(
                            base_tile,
                            tile::ICE_WALL_NW
                                | tile::ICE_WALL_NE
                                | tile::ICE_WALL_SE
                                | tile::ICE_WALL_SW
                        )
                    {
                        push_ice_corner_bumper(&mut self.opaque_verts, x0, z0, base_tile);
                    }

                    // 3D Translucent Energy Panels
                    if !is_2d && is_panel_tile(base_tile) {
                        push_panel_shields(&mut self.decal_verts, x0, z0, base_tile);
                    }

                    // Clone-stamp O(1) portal vortex motes onto visible Exits & Teleporters!
                    if particles_on
                        && !is_2d
                        && (base_tile == tile::EXIT || base_tile == tile::TELEPORT)
                    {
                        let wx = x0 + 0.5;
                        let wz = z0 + 0.5;
                        let d2 = (wx - focus.x).powi(2) + (wz - focus.z).powi(2);
                        if d2 < 160.0
                            && stamp_portal_prototype(
                                &mut self.smoke_insts,
                                &mut self.glow_insts,
                                &fx.prototypes,
                                tile_coord_hash(tx, ty),
                                Vec3::new(wx, 0.0, wz),
                                d2,
                            )
                        {
                            self.last_cloned_plumes += 1;
                        }
                    }
                }

                // If CloneMachine is in Lower under a template Block or Monster, render the pedestal!
                if top_is_overlay && l == tile::CLONE_MACHINE {
                    push_bevel_box(
                        &mut self.opaque_verts,
                        x0,
                        0.0,
                        z0,
                        1.0,
                        if is_2d { 0.08 } else { 0.28 },
                        1.0,
                        tile::CLONE_MACHINE as u32,
                        tile::CLONE_MACHINE as u32,
                        [1.0, 1.0, 1.0, 1.0],
                    );
                }

                // 2. Render Movable Blocks (with smooth slide interpolation!)
                if u == tile::BLOCK || (tile::BLOCK_N..=tile::BLOCK_E).contains(&u) {
                    let (bx, bz) = if let Some(anim) = fx
                        .block_anims
                        .iter()
                        .find(|b| b.dest_x == tx as i32 && b.dest_y == ty as i32)
                    {
                        let (px, pz, _) = anim.mv.current_pos();
                        (px - 0.5, pz - 0.5)
                    } else {
                        (x0, z0)
                    };
                    let base_y = if l == tile::CLONE_MACHINE && !is_2d {
                        0.28
                    } else {
                        0.0
                    };
                    let bh = if is_2d { 0.12 } else { 0.84 };
                    push_bevel_box(
                        &mut self.opaque_verts,
                        bx + 0.06,
                        base_y,
                        bz + 0.06,
                        0.88,
                        bh,
                        0.88,
                        u as u32,
                        u as u32,
                        [1.0, 1.0, 1.0, 1.0],
                    );
                }

                // 3. Render Collectible Items, Bomb (with cloned fuse sparks!), Thief, or Death Poses
                if is_key(u)
                    || is_boot(u)
                    || matches!(u, tile::IC_CHIP | tile::BOMB | tile::THIEF)
                {
                    let bob = if is_2d {
                        0.0
                    } else {
                        ((fx.time * 3.4 + (tx * 7 + ty * 13) as f32).sin() * 0.06) + 0.06
                    };
                    let spin = if !is_2d && (is_key(u) || u == tile::IC_CHIP) {
                        (fx.time * 2.2 + tx as f32).sin() * 0.25
                    } else {
                        0.0
                    };
                    self.push_hd_sprite(
                        Vec3::new(x0 + 0.5, bob, z0 + 0.5),
                        0.82,
                        0.82,
                        u as u32,
                        spin,
                        cam_eye,
                        true,
                    );
                    if particles_on && !is_2d && u == tile::BOMB {
                        let wx = x0 + 0.5;
                        let wz = z0 + 0.5;
                        let d2 = (wx - focus.x).powi(2) + (wz - focus.z).powi(2);
                        if d2 < 140.0
                            && stamp_fuse_prototype(
                                &mut self.smoke_insts,
                                &mut self.glow_insts,
                                &fx.prototypes,
                                tile_coord_hash(tx, ty),
                                Vec3::new(wx, bob, wz),
                                d2,
                            )
                        {
                            self.last_cloned_plumes += 1;
                        }
                    }
                } else if matches!(
                    u,
                    tile::CHIP_SPLASH | tile::CHIP_BURNED | tile::CHIP_BOMBED | tile::CHIP_EXIT
                ) {
                    self.push_hd_sprite(
                        Vec3::new(x0 + 0.5, 0.04, z0 + 0.5),
                        0.96,
                        0.96,
                        u as u32,
                        0.0,
                        cam_eye,
                        false,
                    );
                }
            }
        }

        // 4. Render Active Monsters with smooth tick interpolation & species animations!
        for m in &game.monsters {
            let (mx, mz, mhop) = if let Some((_, mv)) =
                fx.monster_moves.iter().find(|(id, _)| *id == m.id)
            {
                mv.current_pos()
            } else {
                (m.x as f32 + 0.5, m.y as f32 + 0.5, 0.0)
            };
            if !frustum.intersects_sphere(Vec3::new(mx, 0.55, mz), 1.15) {
                continue;
            }
            let kind = monster_kind(m.tile);
            let (y_off, sx, sy) = match kind {
                Some(MonsterKind::Ball) => (mhop * 0.28, 0.90 - mhop * 0.08, 0.90 + mhop * 0.12),
                Some(MonsterKind::Blob) => {
                    let pulse = (fx.time * 5.5 + m.id as f32).sin() * 0.10;
                    (0.02, 0.94 + pulse, 0.88 - pulse)
                }
                Some(MonsterKind::Glider) => {
                    let hover = (fx.time * 4.2 + m.id as f32).sin() * 0.07 + 0.14;
                    (hover, 0.95, 0.95)
                }
                Some(MonsterKind::Teeth) => (mhop * 0.22, 0.94, 0.94 + mhop * 0.08),
                Some(MonsterKind::Fireball) => (0.10, 0.92, 0.96),
                _ => (mhop * 0.08, 0.92, 0.92),
            };
            let base_y = if game.lower[(m.y as usize) * BOARD_SIZE + (m.x as usize)]
                == tile::CLONE_MACHINE
                && !is_2d
            {
                0.28
            } else {
                0.0
            };
            self.push_hd_sprite(
                Vec3::new(mx, base_y + y_off, mz),
                sx,
                sy,
                m.tile as u32,
                0.0,
                cam_eye,
                true,
            );
            if particles_on && !is_2d && kind == Some(MonsterKind::Fireball) {
                let d2 = (mx - focus.x).powi(2) + (mz - focus.z).powi(2);
                if stamp_fire_prototype(
                    &mut self.smoke_insts,
                    &mut self.glow_insts,
                    &fx.prototypes,
                    m.id.wrapping_mul(0x9E37_79B9),
                    Vec3::new(mx, base_y + 0.24, mz),
                    d2,
                    true,
                ) {
                    self.last_cloned_plumes += 1;
                }
            }
        }

        // 5. Render Chip Hero Sprite (hidden only in 1st-Person eye camera, and when replaced by Splash/Burned/Exit tile)
        let chip_cell_tile = game.upper[(game.chip_y as usize) * BOARD_SIZE + (game.chip_x as usize)];
        if self.settings.camera_mode != CameraMode::FirstPerson3D && is_chip(chip_cell_tile) {
            let (cx, cz, chop) = fx.chip_move.current_pos();
            let swim = is_swimming_chip(chip_cell_tile);
            let y_base = if swim && !is_2d {
                fx.fluid.sample_height(cx, cz) - 0.12
            } else {
                chop * 0.16
            };
            let pos = Vec3::new(cx, y_base, cz) + fx.bump_offset;
            self.push_hd_sprite(
                pos,
                0.95 - chop * 0.05,
                0.98 + chop * 0.06,
                chip_cell_tile as u32,
                0.0,
                cam_eye,
                !swim,
            );
        }

        // 6. Render 3D Tumbling Rigid-Body Debris Shards
        for d in &fx.debris {
            if !frustum.intersects_sphere(d.pos, 0.35) {
                continue;
            }
            let fade = (1.0 - (d.age / d.life).powi(3)).clamp(0.0, 1.0);
            push_oriented_shard(
                &mut self.opaque_verts,
                d.pos,
                d.scale * fade.max(0.25),
                Quat::from_axis_angle(d.rot_axis, d.angle),
                [d.color[0], d.color[1], d.color[2], 1.0],
            );
        }

        // 7. Render Frustum-Culled Persistent Projected Surface Decals
        if self.settings.decals_enabled {
            for dec in &fx.decals {
                if !frustum.intersects_sphere(Vec3::new(dec.x, 0.02, dec.z), dec.radius + 0.25) {
                    continue;
                }
                push_decal_quad(
                    &mut self.decal_verts,
                    dec.x,
                    dec.z,
                    dec.radius,
                    dec.rotation,
                    dec.layer as u32,
                    dec.alpha,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_hd_sprite(
        &mut self,
        foot_pos: Vec3,
        width: f32,
        height: f32,
        layer: u32,
        yaw_spin: f32,
        cam_eye: Vec3,
        cast_shadow: bool,
    ) {
        if self.settings.camera_mode == CameraMode::TopDown2D {
            push_flat_quad(
                &mut self.sprite_verts,
                foot_pos.x - width * 0.5,
                foot_pos.z - height * 0.5,
                0.04,
                layer,
                0,
                [1.0, 1.0, 1.0, 1.0],
            );
            return;
        }

        if cast_shadow {
            push_decal_quad(
                &mut self.decal_verts,
                foot_pos.x,
                foot_pos.z,
                width * 0.38,
                0.0,
                0,
                0.42,
            );
            // Tag last 6 vertices as soft procedural shadow disc (flag = 8)
            let len = self.decal_verts.len();
            for v in &mut self.decal_verts[len - 6..len] {
                v.flags = 8;
            }
        }

        // Cylindrical Y-billboard facing camera horizontally + subtle diorama backward tilt
        let to_cam = Vec2::new(cam_eye.x - foot_pos.x, cam_eye.z - foot_pos.z);
        let base_yaw = if to_cam.length_squared() > 1e-4 {
            to_cam.x.atan2(to_cam.y)
        } else {
            0.0
        } + yaw_spin;

        let right = Vec3::new(base_yaw.cos(), 0.0, -base_yaw.sin());
        let forward = Vec3::new(base_yaw.sin(), 0.0, base_yaw.cos());
        let tilt = if self.settings.camera_mode == CameraMode::Diorama {
            0.22
        } else {
            0.05
        };
        let up = (Vec3::Y - forward * tilt).normalize();
        let normal = right.cross(up).normalize();

        let hw = width * 0.5;
        let p_bl = foot_pos - right * hw;
        let p_br = foot_pos + right * hw;
        let p_tr = p_br + up * height;
        let p_tl = p_bl + up * height;

        let col = [1.0, 1.0, 1.0, 1.0];
        let n = normal.to_array();
        self.sprite_verts.extend_from_slice(&[
            WorldVertex {
                pos: p_bl.to_array(),
                normal: n,
                uv: [0.0, 1.0],
                color: col,
                layer,
                flags: 0,
            },
            WorldVertex {
                pos: p_br.to_array(),
                normal: n,
                uv: [1.0, 1.0],
                color: col,
                layer,
                flags: 0,
            },
            WorldVertex {
                pos: p_tr.to_array(),
                normal: n,
                uv: [1.0, 0.0],
                color: col,
                layer,
                flags: 0,
            },
            WorldVertex {
                pos: p_bl.to_array(),
                normal: n,
                uv: [0.0, 1.0],
                color: col,
                layer,
                flags: 0,
            },
            WorldVertex {
                pos: p_tr.to_array(),
                normal: n,
                uv: [1.0, 0.0],
                color: col,
                layer,
                flags: 0,
            },
            WorldVertex {
                pos: p_tl.to_array(),
                normal: n,
                uv: [0.0, 0.0],
                color: col,
                layer,
                flags: 0,
            },
        ]);
    }
}

fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("chips3d-depth"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        texture_binding_view_dimension: None,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn is_recessed_water(t: u8) -> bool {
    t == tile::WATER
}

fn is_panel_tile(t: u8) -> bool {
    (tile::PANEL_N..=tile::PANEL_E).contains(&t) || t == tile::PANEL_SE
}

fn push_flat_quad(
    verts: &mut Vec<WorldVertex>,
    x0: f32,
    z0: f32,
    y: f32,
    layer: u32,
    flags: u32,
    color: [f32; 4],
) {
    let x1 = x0 + 1.0;
    let z1 = z0 + 1.0;
    let n = [0.0, 1.0, 0.0];
    verts.extend_from_slice(&[
        WorldVertex {
            pos: [x0, y, z1],
            normal: n,
            uv: [0.0, 1.0],
            color,
            layer,
            flags,
        },
        WorldVertex {
            pos: [x1, y, z1],
            normal: n,
            uv: [1.0, 1.0],
            color,
            layer,
            flags,
        },
        WorldVertex {
            pos: [x1, y, z0],
            normal: n,
            uv: [1.0, 0.0],
            color,
            layer,
            flags,
        },
        WorldVertex {
            pos: [x0, y, z1],
            normal: n,
            uv: [0.0, 1.0],
            color,
            layer,
            flags,
        },
        WorldVertex {
            pos: [x1, y, z0],
            normal: n,
            uv: [1.0, 0.0],
            color,
            layer,
            flags,
        },
        WorldVertex {
            pos: [x0, y, z0],
            normal: n,
            uv: [0.0, 0.0],
            color,
            layer,
            flags,
        },
    ]);
}

fn push_decal_quad(
    verts: &mut Vec<WorldVertex>,
    cx: f32,
    cz: f32,
    rad: f32,
    rot: f32,
    layer: u32,
    alpha: f32,
) {
    let c = rot.cos() * rad;
    let s = rot.sin() * rad;
    let p0 = [cx - c + s, 0.014, cz - s - c];
    let p1 = [cx + c + s, 0.014, cz + s - c];
    let p2 = [cx + c - s, 0.014, cz + s + c];
    let p3 = [cx - c - s, 0.014, cz - s + c];
    let n = [0.0, 1.0, 0.0];
    let col = [1.0, 1.0, 1.0, alpha];
    verts.extend_from_slice(&[
        WorldVertex {
            pos: p3,
            normal: n,
            uv: [0.0, 1.0],
            color: col,
            layer,
            flags: 0,
        },
        WorldVertex {
            pos: p2,
            normal: n,
            uv: [1.0, 1.0],
            color: col,
            layer,
            flags: 0,
        },
        WorldVertex {
            pos: p1,
            normal: n,
            uv: [1.0, 0.0],
            color: col,
            layer,
            flags: 0,
        },
        WorldVertex {
            pos: p3,
            normal: n,
            uv: [0.0, 1.0],
            color: col,
            layer,
            flags: 0,
        },
        WorldVertex {
            pos: p1,
            normal: n,
            uv: [1.0, 0.0],
            color: col,
            layer,
            flags: 0,
        },
        WorldVertex {
            pos: p0,
            normal: n,
            uv: [0.0, 0.0],
            color: col,
            layer,
            flags: 0,
        },
    ]);
}

const SIDE_NORTH: u8 = 1;
const SIDE_SOUTH: u8 = 2;
const SIDE_WEST: u8 = 4;
const SIDE_EAST: u8 = 8;
const SIDE_ALL: u8 = SIDE_NORTH | SIDE_SOUTH | SIDE_WEST | SIDE_EAST;

/// Exact 6-plane Gribb-Hartmann world-space camera frustum for WebGPU `[0..1]` depth clip space.
pub struct ViewFrustum {
    planes: [Vec4; 6],
}

impl ViewFrustum {
    pub fn from_view_proj(m: Mat4) -> Self {
        let r0 = m.row(0);
        let r1 = m.row(1);
        let r2 = m.row(2);
        let r3 = m.row(3);
        let raw = [
            r3 + r0, // Left
            r3 - r0, // Right
            r3 + r1, // Bottom
            r3 - r1, // Top
            r2,      // Near (wgpu z >= 0)
            r3 - r2, // Far
        ];
        let mut planes = [Vec4::ZERO; 6];
        for (i, p) in raw.into_iter().enumerate() {
            let len = p.truncate().length();
            planes[i] = if len > 1e-6 { p / len } else { p };
        }
        Self { planes }
    }

    #[inline]
    pub fn intersects_aabb(&self, min: Vec3, max: Vec3) -> bool {
        for p in &self.planes {
            let px = if p.x >= 0.0 { max.x } else { min.x };
            let py = if p.y >= 0.0 { max.y } else { min.y };
            let pz = if p.z >= 0.0 { max.z } else { min.z };
            if p.x * px + p.y * py + p.z * pz + p.w < 0.0 {
                return false;
            }
        }
        true
    }

    #[inline]
    pub fn intersects_sphere(&self, center: Vec3, radius: f32) -> bool {
        for p in &self.planes {
            if p.x * center.x + p.y * center.y + p.z * center.z + p.w < -radius {
                return false;
            }
        }
        true
    }
}

#[inline]
fn is_overlay_tile(u: u8) -> bool {
    is_monster(u)
        || is_chip(u)
        || is_key(u)
        || is_boot(u)
        || matches!(
            u,
            tile::IC_CHIP
                | tile::BOMB
                | tile::THIEF
                | tile::BLOCK
                | tile::BLOCK_N
                | tile::BLOCK_W
                | tile::BLOCK_S
                | tile::BLOCK_E
                | tile::CHIP_SPLASH
                | tile::CHIP_BURNED
                | tile::CHIP_BOMBED
                | tile::CHIP_EXIT
        )
}

#[inline]
fn resolved_base_tile(game: &MsccGame, tx: usize, ty: usize) -> u8 {
    let idx = ty * BOARD_SIZE + tx;
    let u = game.upper[idx];
    if is_overlay_tile(u) {
        game.lower[idx]
    } else {
        u
    }
}

#[inline]
fn is_settled_full_wall(game: &MsccGame, fx: &PhysicsFxWorld, tx: usize, ty: usize) -> bool {
    let idx = ty * BOARD_SIZE + tx;
    !is_overlay_tile(game.upper[idx]) && fx.wall_heights[idx] >= 0.98
}

#[inline]
fn tile_coord_hash(tx: usize, ty: usize) -> u32 {
    let mut h = (tx as u32).wrapping_mul(0x9E37_79B9) ^ (ty as u32).wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 12)
}

/// 8-way dihedral symmetry transform (`0°/90°/180°/270°` × mirror) for non-repeating cloned physics!
#[inline]
fn dihedral_xz(lx: f32, lz: f32, sym: u32) -> (f32, f32) {
    let mx = if (sym & 4) != 0 { -lx } else { lx };
    match sym & 3 {
        0 => (mx, lz),
        1 => (-lz, mx),
        2 => (-mx, -lz),
        _ => (lz, -mx),
    }
}

#[inline]
fn push_particle_instance(
    smoke_insts: &mut Vec<ParticleGpuInstance>,
    glow_insts: &mut Vec<ParticleGpuInstance>,
    p: Particle,
    origin: Vec3,
    sym: u32,
    scale: f32,
    seed_offset: f32,
) -> bool {
    if smoke_insts.len() + glow_insts.len() >= MAX_PARTICLES {
        return false;
    }
    let ratio = (p.age / p.life).clamp(0.0, 1.0);
    let size = (p.size_start + (p.size_end - p.size_start) * ratio) * scale;
    let (rx, rz) = dihedral_xz(p.pos.x, p.pos.z, sym);
    let inst = ParticleGpuInstance {
        center: [
            origin.x + rx * scale,
            origin.y + p.pos.y * scale,
            origin.z + rz * scale,
        ],
        size,
        color: p.color,
        life_ratio: ratio,
        kind: p.kind as u32,
        seed: p.seed + seed_offset,
    };
    match p.kind {
        ParticleKind::Smoke | ParticleKind::Dust => smoke_insts.push(inst),
        _ => glow_insts.push(inst),
    }
    true
}

fn stamp_fire_prototype(
    smoke_insts: &mut Vec<ParticleGpuInstance>,
    glow_insts: &mut Vec<ParticleGpuInstance>,
    bank: &crate::physics_fx::PrototypeFxBank,
    hash: u32,
    origin: Vec3,
    dist2: f32,
    suppress_smoke: bool,
) -> bool {
    if smoke_insts.len() + glow_insts.len() >= MAX_PARTICLES {
        return false;
    }
    let proto = &bank.fire[(hash as usize) & (FIRE_PROTOTYPE_COUNT - 1)];
    let sym = (hash >> 3) & 7;
    let base_scale = 0.90 + ((hash >> 6) & 15) as f32 * (0.22 / 15.0);
    let seed_off = ((hash >> 10) & 63) as f32 * 0.73;

    // Distance LOD prevents 20x billboard overdraw on massive 300-tile fire lakes while keeping close-up fires lush!
    let (flame_count, spark_count, emit_smoke, lod_scale) = if dist2 < 42.0 {
        (FIRE_PROTO_FLAMES, FIRE_PROTO_SPARKS, !suppress_smoke, base_scale)
    } else if dist2 < 125.0 {
        (4usize, 1usize, false, base_scale * 1.04)
    } else {
        (2usize, 0usize, false, base_scale * 1.18)
    };

    for p in proto.iter().take(flame_count) {
        if !push_particle_instance(smoke_insts, glow_insts, *p, origin, sym, lod_scale, seed_off) {
            return true;
        }
    }
    for p in proto.iter().skip(FIRE_PROTO_FLAMES).take(spark_count) {
        if !push_particle_instance(smoke_insts, glow_insts, *p, origin, sym, base_scale, seed_off) {
            return true;
        }
    }
    if emit_smoke {
        let smoke_p = proto[FIRE_PROTO_FLAMES + FIRE_PROTO_SPARKS];
        let _ = push_particle_instance(
            smoke_insts,
            glow_insts,
            smoke_p,
            origin,
            sym,
            base_scale,
            seed_off,
        );
    }
    true
}

fn stamp_portal_prototype(
    smoke_insts: &mut Vec<ParticleGpuInstance>,
    glow_insts: &mut Vec<ParticleGpuInstance>,
    bank: &crate::physics_fx::PrototypeFxBank,
    hash: u32,
    origin: Vec3,
    dist2: f32,
) -> bool {
    let proto = &bank.portal[(hash as usize) & (PORTAL_PROTOTYPE_COUNT - 1)];
    let sym = (hash >> 2) & 7;
    let seed_off = ((hash >> 8) & 31) as f32 * 1.1;
    let count = if dist2 < 64.0 { proto.len() } else { 3 };
    for p in proto.iter().take(count) {
        if !push_particle_instance(smoke_insts, glow_insts, *p, origin, sym, 1.0, seed_off) {
            break;
        }
    }
    true
}

fn stamp_fuse_prototype(
    smoke_insts: &mut Vec<ParticleGpuInstance>,
    glow_insts: &mut Vec<ParticleGpuInstance>,
    bank: &crate::physics_fx::PrototypeFxBank,
    hash: u32,
    origin: Vec3,
    dist2: f32,
) -> bool {
    let proto = &bank.fuse[(hash as usize) & (FUSE_PROTOTYPE_COUNT - 1)];
    let seed_off = ((hash >> 5) & 31) as f32 * 0.9;
    let count = if dist2 < 64.0 { proto.len() } else { 2 };
    // Keep fuse tip anchored at bomb's top-right fuse `(0.16, 0.68, -0.04)` (`sym = 0`)
    for p in proto.iter().take(count) {
        if !push_particle_instance(smoke_insts, glow_insts, *p, origin, 0, 1.0, seed_off) {
            break;
        }
    }
    true
}

fn push_recessed_basin_culled(
    verts: &mut Vec<WorldVertex>,
    x0: f32,
    z0: f32,
    bottom_tile: u8,
    bottom_flag: u32,
    is_2d: bool,
    side_mask: u8,
) {
    if is_2d {
        push_flat_quad(
            verts,
            x0,
            z0,
            0.0,
            bottom_tile as u32,
            bottom_flag,
            [1.0, 1.0, 1.0, 1.0],
        );
        return;
    }
    let depth = -0.36f32;
    let tint = if bottom_tile == tile::WATER {
        [0.45, 0.65, 0.85, 0.75]
    } else {
        [1.0, 1.0, 1.0, 1.0]
    };
    push_flat_quad(
        verts,
        x0,
        z0,
        depth,
        bottom_tile as u32,
        bottom_flag,
        tint,
    );

    if side_mask == 0 {
        return;
    }

    let x1 = x0 + 1.0;
    let z1 = z0 + 1.0;
    let side = LAYER_BASIN_SIDE as u32;
    let c_top = [0.85, 0.88, 0.94, 0.9];
    let c_bot = [0.45, 0.48, 0.54, 0.5];
    if (side_mask & SIDE_NORTH) != 0 {
        push_quad_4(
            verts,
            [x0, depth, z0],
            [x1, depth, z0],
            [x1, 0.0, z0],
            [x0, 0.0, z0],
            [0.0, 0.0, 1.0],
            c_bot,
            c_top,
            side,
            0,
        );
    }
    if (side_mask & SIDE_SOUTH) != 0 {
        push_quad_4(
            verts,
            [x1, depth, z1],
            [x0, depth, z1],
            [x0, 0.0, z1],
            [x1, 0.0, z1],
            [0.0, 0.0, -1.0],
            c_bot,
            c_top,
            side,
            0,
        );
    }
    if (side_mask & SIDE_WEST) != 0 {
        push_quad_4(
            verts,
            [x0, depth, z1],
            [x0, depth, z0],
            [x0, 0.0, z0],
            [x0, 0.0, z1],
            [1.0, 0.0, 0.0],
            c_bot,
            c_top,
            side,
            0,
        );
    }
    if (side_mask & SIDE_EAST) != 0 {
        push_quad_4(
            verts,
            [x1, depth, z0],
            [x1, depth, z1],
            [x1, 0.0, z1],
            [x1, 0.0, z0],
            [-1.0, 0.0, 0.0],
            c_bot,
            c_top,
            side,
            0,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn push_quad_4(
    verts: &mut Vec<WorldVertex>,
    bl: [f32; 3],
    br: [f32; 3],
    tr: [f32; 3],
    tl: [f32; 3],
    normal: [f32; 3],
    col_bot: [f32; 4],
    col_top: [f32; 4],
    layer: u32,
    flags: u32,
) {
    verts.extend_from_slice(&[
        WorldVertex {
            pos: bl,
            normal,
            uv: [0.0, 1.0],
            color: col_bot,
            layer,
            flags,
        },
        WorldVertex {
            pos: br,
            normal,
            uv: [1.0, 1.0],
            color: col_bot,
            layer,
            flags,
        },
        WorldVertex {
            pos: tr,
            normal,
            uv: [1.0, 0.0],
            color: col_top,
            layer,
            flags,
        },
        WorldVertex {
            pos: bl,
            normal,
            uv: [0.0, 1.0],
            color: col_bot,
            layer,
            flags,
        },
        WorldVertex {
            pos: tr,
            normal,
            uv: [1.0, 0.0],
            color: col_top,
            layer,
            flags,
        },
        WorldVertex {
            pos: tl,
            normal,
            uv: [0.0, 0.0],
            color: col_top,
            layer,
            flags,
        },
    ]);
}

#[allow(clippy::too_many_arguments)]
fn push_bevel_box(
    verts: &mut Vec<WorldVertex>,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
    h: f32,
    d: f32,
    top_layer: u32,
    side_layer: u32,
    color: [f32; 4],
) {
    push_bevel_box_culled(
        verts, x, y, z, w, h, d, top_layer, side_layer, color, SIDE_ALL,
    );
}

#[allow(clippy::too_many_arguments)]
fn push_bevel_box_culled(
    verts: &mut Vec<WorldVertex>,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
    h: f32,
    d: f32,
    top_layer: u32,
    side_layer: u32,
    color: [f32; 4],
    side_mask: u8,
) {
    let x1 = x + w;
    let y1 = y + h;
    let z1 = z + d;
    let col_bot = [color[0], color[1], color[2], 0.58]; // Base contact AO!
    // Top face
    push_quad_4(
        verts,
        [x, y1, z1],
        [x1, y1, z1],
        [x1, y1, z],
        [x, y1, z],
        [0.0, 1.0, 0.0],
        color,
        color,
        top_layer,
        0,
    );
    if (side_mask & SIDE_SOUTH) != 0 {
        push_quad_4(
            verts,
            [x, y, z1],
            [x1, y, z1],
            [x1, y1, z1],
            [x, y1, z1],
            [0.0, 0.0, 1.0],
            col_bot,
            color,
            side_layer,
            0,
        );
    }
    if (side_mask & SIDE_NORTH) != 0 {
        push_quad_4(
            verts,
            [x1, y, z],
            [x, y, z],
            [x, y1, z],
            [x1, y1, z],
            [0.0, 0.0, -1.0],
            col_bot,
            color,
            side_layer,
            0,
        );
    }
    if (side_mask & SIDE_EAST) != 0 {
        push_quad_4(
            verts,
            [x1, y, z1],
            [x1, y, z],
            [x1, y1, z],
            [x1, y1, z1],
            [1.0, 0.0, 0.0],
            col_bot,
            color,
            side_layer,
            0,
        );
    }
    if (side_mask & SIDE_WEST) != 0 {
        push_quad_4(
            verts,
            [x, y, z],
            [x, y, z1],
            [x, y1, z1],
            [x, y1, z],
            [-1.0, 0.0, 0.0],
            col_bot,
            color,
            side_layer,
            0,
        );
    }
}

fn push_ice_corner_bumper(verts: &mut Vec<WorldVertex>, x0: f32, z0: f32, t: u8) {
    let h = 0.56f32;
    let col = [0.85, 0.95, 1.0, 1.0];
    if matches!(t, tile::ICE_WALL_NW | tile::ICE_WALL_NE) {
        push_bevel_box(verts, x0, 0.0, z0, 1.0, h, 0.14, tile::ICE as u32, tile::ICE as u32, col);
    }
    if matches!(t, tile::ICE_WALL_SW | tile::ICE_WALL_SE) {
        push_bevel_box(
            verts,
            x0,
            0.0,
            z0 + 0.86,
            1.0,
            h,
            0.14,
            tile::ICE as u32,
            tile::ICE as u32,
            col,
        );
    }
    if matches!(t, tile::ICE_WALL_NW | tile::ICE_WALL_SW) {
        push_bevel_box(verts, x0, 0.0, z0, 0.14, h, 1.0, tile::ICE as u32, tile::ICE as u32, col);
    }
    if matches!(t, tile::ICE_WALL_NE | tile::ICE_WALL_SE) {
        push_bevel_box(
            verts,
            x0 + 0.86,
            0.0,
            z0,
            0.14,
            h,
            1.0,
            tile::ICE as u32,
            tile::ICE as u32,
            col,
        );
    }
}

fn push_panel_shields(verts: &mut Vec<WorldVertex>, x0: f32, z0: f32, t: u8) {
    let h = 0.78f32;
    let c = [1.0, 1.0, 1.0, 1.0];
    if t == tile::PANEL_N {
        push_quad_4(
            verts,
            [x0, 0.0, z0 + 0.04],
            [x0 + 1.0, 0.0, z0 + 0.04],
            [x0 + 1.0, h, z0 + 0.04],
            [x0, h, z0 + 0.04],
            [0.0, 0.0, 1.0],
            c,
            c,
            0,
            9,
        );
    }
    if matches!(t, tile::PANEL_S | tile::PANEL_SE) {
        push_quad_4(
            verts,
            [x0, 0.0, z0 + 0.96],
            [x0 + 1.0, 0.0, z0 + 0.96],
            [x0 + 1.0, h, z0 + 0.96],
            [x0, h, z0 + 0.96],
            [0.0, 0.0, 1.0],
            c,
            c,
            0,
            9,
        );
    }
    if t == tile::PANEL_W {
        push_quad_4(
            verts,
            [x0 + 0.04, 0.0, z0],
            [x0 + 0.04, 0.0, z0 + 1.0],
            [x0 + 0.04, h, z0 + 1.0],
            [x0 + 0.04, h, z0],
            [1.0, 0.0, 0.0],
            c,
            c,
            0,
            9,
        );
    }
    if matches!(t, tile::PANEL_E | tile::PANEL_SE) {
        push_quad_4(
            verts,
            [x0 + 0.96, 0.0, z0],
            [x0 + 0.96, 0.0, z0 + 1.0],
            [x0 + 0.96, h, z0 + 1.0],
            [x0 + 0.96, h, z0],
            [1.0, 0.0, 0.0],
            c,
            c,
            0,
            9,
        );
    }
}

fn push_animated_water_patch(
    verts: &mut Vec<WorldVertex>,
    tx: usize,
    ty: usize,
    fluid: &crate::physics_fx::FluidField,
) {
    let sub = FLUID_SUB;
    let step = 1.0 / sub as f32;
    let base_y = -0.11f32;
    let layer = tile::WATER as u32;

    let sample_vert = |wx: f32, wz: f32| -> ([f32; 3], [f32; 3], f32) {
        let h = fluid.sample_height(wx, wz);
        let hx = fluid.sample_height(wx + 0.22, wz) - fluid.sample_height(wx - 0.22, wz);
        let hz = fluid.sample_height(wx, wz + 0.22) - fluid.sample_height(wx, wz - 0.22);
        let n = Vec3::new(-hx * 1.9, 1.0, -hz * 1.9).normalize();
        let foam = (h.abs() * 3.4).clamp(0.0, 1.0);
        ([wx, base_y + h * 0.45, wz], n.to_array(), foam)
    };

    for sy in 0..sub {
        for sx in 0..sub {
            let wx0 = tx as f32 + sx as f32 * step;
            let wz0 = ty as f32 + sy as f32 * step;
            let wx1 = wx0 + step;
            let wz1 = wz0 + step;

            let (p00, n00, f00) = sample_vert(wx0, wz0);
            let (p10, n10, f10) = sample_vert(wx1, wz0);
            let (p01, n01, f01) = sample_vert(wx0, wz1);
            let (p11, n11, f11) = sample_vert(wx1, wz1);

            let v00 = WorldVertex {
                pos: p00,
                normal: n00,
                uv: [sx as f32 * step, sy as f32 * step],
                color: [1.0, 1.0, 1.0, f00],
                layer,
                flags: 1,
            };
            let v10 = WorldVertex {
                pos: p10,
                normal: n10,
                uv: [(sx + 1) as f32 * step, sy as f32 * step],
                color: [1.0, 1.0, 1.0, f10],
                layer,
                flags: 1,
            };
            let v01 = WorldVertex {
                pos: p01,
                normal: n01,
                uv: [sx as f32 * step, (sy + 1) as f32 * step],
                color: [1.0, 1.0, 1.0, f01],
                layer,
                flags: 1,
            };
            let v11 = WorldVertex {
                pos: p11,
                normal: n11,
                uv: [(sx + 1) as f32 * step, (sy + 1) as f32 * step],
                color: [1.0, 1.0, 1.0, f11],
                layer,
                flags: 1,
            };

            verts.extend_from_slice(&[v01, v11, v10, v01, v10, v00]);
        }
    }
}

fn push_oriented_shard(
    verts: &mut Vec<WorldVertex>,
    center: Vec3,
    half_extents: Vec3,
    rot: Quat,
    color: [f32; 4],
) {
    let m = Mat3::from_quat(rot);
    let corners = |sx: f32, sy: f32, sz: f32| -> [f32; 3] {
        (center + m * (half_extents * Vec3::new(sx, sy, sz))).to_array()
    };
    let faces: [([f32; 3], [(f32, f32, f32); 4]); 6] = [
        (
            (m * Vec3::Y).to_array(),
            [(-1.0, 1.0, 1.0), (1.0, 1.0, 1.0), (1.0, 1.0, -1.0), (-1.0, 1.0, -1.0)],
        ),
        (
            (m * Vec3::NEG_Y).to_array(),
            [(-1.0, -1.0, -1.0), (1.0, -1.0, -1.0), (1.0, -1.0, 1.0), (-1.0, -1.0, 1.0)],
        ),
        (
            (m * Vec3::Z).to_array(),
            [(-1.0, -1.0, 1.0), (1.0, -1.0, 1.0), (1.0, 1.0, 1.0), (-1.0, 1.0, 1.0)],
        ),
        (
            (m * Vec3::NEG_Z).to_array(),
            [(1.0, -1.0, -1.0), (-1.0, -1.0, -1.0), (-1.0, 1.0, -1.0), (1.0, 1.0, -1.0)],
        ),
        (
            (m * Vec3::X).to_array(),
            [(1.0, -1.0, 1.0), (1.0, -1.0, -1.0), (1.0, 1.0, -1.0), (1.0, 1.0, 1.0)],
        ),
        (
            (m * Vec3::NEG_X).to_array(),
            [(-1.0, -1.0, -1.0), (-1.0, -1.0, 1.0), (-1.0, 1.0, 1.0), (-1.0, 1.0, -1.0)],
        ),
    ];
    for (n, c) in faces {
        push_quad_4(
            verts,
            corners(c[0].0, c[0].1, c[0].2),
            corners(c[1].0, c[1].1, c[1].2),
            corners(c[2].0, c[2].1, c[2].2),
            corners(c[3].0, c[3].1, c[3].2),
            n,
            color,
            color,
            0,
            7,
        );
    }
}

fn gather_dynamic_lights(
    game: &MsccGame,
    fx: &PhysicsFxWorld,
    chip_pos: Vec3,
    mode: CameraMode,
    candidates: &mut Vec<(f32, [f32; 4], [f32; 4])>,
) -> ([[f32; 4]; MAX_LIGHTS], [[f32; 4]; MAX_LIGHTS], usize) {
    let mut pos_rad = [[0.0f32; 4]; MAX_LIGHTS];
    let mut col_int = [[0.0f32; 4]; MAX_LIGHTS];
    candidates.clear();

    // 1. Chip's Visor / Adventure Lantern (stronger in 3D Chase & First-Person Dungeon modes!)
    let lantern_int = match mode {
        CameraMode::FirstPerson3D => 1.35,
        CameraMode::Chase3D => 0.95,
        _ => 0.45,
    };
    candidates.push((
        0.0,
        [chip_pos.x, 0.85, chip_pos.z, 5.2],
        [0.72, 0.90, 1.0, lantern_int],
    ));

    // 2. Transient explosion / chip-collect flash light
    if let Some((fpos, fcol, fint)) = fx.flash_light {
        candidates.push((
            0.0,
            [fpos.x, fpos.y, fpos.z, 7.5],
            [fcol[0], fcol[1], fcol[2], fint * 2.6],
        ));
    }

    // 3. Spatial 3x3-tile Fire Cluster Buckets (11x11 stack grid = zero heap alloc!)
    // Merges contiguous fire lakes so a 100-tile fire room emits ~9 rich area lights instead of 100 redundant point lights!
    const FIRE_GRID: usize = 11; // ceil(32 / 3)
    let mut fire_sectors = [(0u8, 0.0f32, 0.0f32); FIRE_GRID * FIRE_GRID];

    for y in 0..BOARD_SIZE {
        for x in 0..BOARD_SIZE {
            let idx = y * BOARD_SIZE + x;
            let u = game.upper[idx];
            let l = game.lower[idx];
            let wx = x as f32 + 0.5;
            let wz = y as f32 + 0.5;
            let dist2 = (wx - chip_pos.x).powi(2) + (wz - chip_pos.z).powi(2);
            if dist2 > 260.0 {
                continue;
            }

            if u == tile::FIRE || l == tile::FIRE {
                let sidx = (y / 3) * FIRE_GRID + (x / 3);
                let slot = &mut fire_sectors[sidx];
                slot.0 = slot.0.saturating_add(1);
                slot.1 += wx;
                slot.2 += wz;
            } else if (tile::FIREBALL_N..=tile::FIREBALL_E).contains(&u) {
                let flicker = 0.86 + 0.14 * (fx.time * 11.0 + (x * 5 + y * 9) as f32).sin();
                candidates.push((
                    dist2,
                    [wx, 0.65, wz, 4.2],
                    [1.0, 0.46, 0.10, 1.30 * flicker],
                ));
            } else if u == tile::EXIT || l == tile::EXIT || u == tile::TELEPORT || l == tile::TELEPORT {
                candidates.push((
                    dist2,
                    [wx, 0.55, wz, 3.6],
                    [0.24, 0.86, 1.0, 0.95],
                ));
            } else if u == tile::IC_CHIP {
                candidates.push((
                    dist2 + 12.0,
                    [wx, 0.45, wz, 2.2],
                    [0.20, 1.0, 0.72, 0.55],
                ));
            }
        }
    }

    for (sidx, &(cnt, sum_x, sum_z)) in fire_sectors.iter().enumerate() {
        if cnt == 0 {
            continue;
        }
        let inv = 1.0 / cnt as f32;
        let cx = sum_x * inv;
        let cz = sum_z * inv;
        let dist2 = (cx - chip_pos.x).powi(2) + (cz - chip_pos.z).powi(2);
        let capped = (cnt.min(9) - 1) as f32;
        let flicker = 0.88 + 0.12 * (fx.time * 10.5 + (sidx as f32) * 2.3).sin();
        let radius = 4.4 + capped * 0.34;
        let intensity = (1.35 + capped * 0.12) * flicker;
        candidates.push((dist2, [cx, 0.72, cz, radius], [1.0, 0.46, 0.10, intensity]));
    }

    candidates.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let count = candidates.len().min(MAX_LIGHTS);
    for i in 0..count {
        pos_rad[i] = candidates[i].1;
        col_int[i] = candidates[i].2;
    }
    (pos_rad, col_int, count)
}

fn mat4_look_at_rh(eye: Vec3, center: Vec3, up: Vec3) -> Mat4 {
    let f = (center - eye).normalize_or_zero();
    let s = f.cross(up).normalize_or_zero();
    let u = s.cross(f);
    Mat4::from_cols(
        Vec4::new(s.x, u.x, -f.x, 0.0),
        Vec4::new(s.y, u.y, -f.y, 0.0),
        Vec4::new(s.z, u.z, -f.z, 0.0),
        Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}

fn mat4_perspective_wgpu_rh(fov_y_radians: f32, aspect: f32, z_near: f32, z_far: f32) -> Mat4 {
    let inv_tan = 1.0 / (0.5 * fov_y_radians).tan();
    let r = z_far / (z_near - z_far);
    Mat4::from_cols(
        Vec4::new(inv_tan / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, inv_tan, 0.0, 0.0),
        Vec4::new(0.0, 0.0, r, -1.0),
        Vec4::new(0.0, 0.0, r * z_near, 0.0),
    )
}

fn amiga_anim_layer(tile_id: u8, anim_tick: usize, tx: usize, ty: usize) -> u32 {
    match tile_id {
        tile::WATER => match (anim_tick + ((tx + ty) & 1)) & 3 {
            0 => tile::WATER as u32,
            1 => LAYER_AMIGA_WATER_F1 as u32,
            2 => LAYER_AMIGA_WATER_F2 as u32,
            _ => LAYER_AMIGA_WATER_F3 as u32,
        },
        tile::FIRE => match (anim_tick + tx * 3 + ty * 5) & 3 {
            0 => tile::FIRE as u32,
            1 => LAYER_AMIGA_FIRE_F1 as u32,
            2 => LAYER_AMIGA_FIRE_F2 as u32,
            _ => LAYER_AMIGA_FIRE_F3 as u32,
        },
        tile::EXIT => {
            if (anim_tick / 2) & 1 == 0 {
                tile::EXIT as u32
            } else {
                LAYER_AMIGA_EXIT_F1 as u32
            }
        }
        tile::TELEPORT => {
            if anim_tick & 1 == 0 {
                tile::TELEPORT as u32
            } else {
                LAYER_AMIGA_TELE_F1 as u32
            }
        }
        _ => tile_id as u32,
    }
}

#[allow(clippy::too_many_arguments)]
fn push_retro_quad(
    verts: &mut Vec<WorldVertex>,
    x0: f32,
    z0: f32,
    w: f32,
    h: f32,
    y_elev: f32,
    layer: u32,
    flags: u32,
    color: [f32; 4],
) {
    let x1 = x0 + w;
    let z1 = z0 + h;
    let n = [0.0, 1.0, 0.0];
    let tl = WorldVertex {
        pos: [x0, y_elev, z0],
        normal: n,
        uv: [0.0, 0.0],
        color,
        layer,
        flags,
    };
    let tr = WorldVertex {
        pos: [x1, y_elev, z0],
        normal: n,
        uv: [1.0, 0.0],
        color,
        layer,
        flags,
    };
    let br = WorldVertex {
        pos: [x1, y_elev, z1],
        normal: n,
        uv: [1.0, 1.0],
        color,
        layer,
        flags,
    };
    let bl = WorldVertex {
        pos: [x0, y_elev, z1],
        normal: n,
        uv: [0.0, 1.0],
        color,
        layer,
        flags,
    };
    verts.extend_from_slice(&[bl, br, tr, bl, tr, tl]);
}

#[allow(dead_code)]
fn _dir_unused(d: Dir) -> Dir {
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wgsl_shader_compiles_with_naga() {
        let instance = wgpu::Instance::default();
        let adapter = std::pin::pin!(instance.request_adapter(&wgpu::RequestAdapterOptions::default()));
        // Poll blocking using simple spin waker on Metal
        fn block_on<F: std::future::Future>(mut fut: std::pin::Pin<&mut F>) -> F::Output {
            let waker = std::task::Waker::noop();
            let mut ctx = std::task::Context::from_waker(waker);
            loop {
                if let std::task::Poll::Ready(val) = fut.as_mut().poll(&mut ctx) {
                    return val;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }

        let Ok(adapter) = block_on(adapter) else {
            return;
        };
        let dev_fut = std::pin::pin!(adapter.request_device(&wgpu::DeviceDescriptor::default()));
        let (device, _queue) = block_on(dev_fut).expect("Metal device request");

        // Validates full Naga WGSL parsing, typechecking, and WebGPU uniformity rules!
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("test-wgsl-validation"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders.wgsl").into()),
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("test-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("test-pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });

        for fs in ["fs_world", "fs_sprite_cutout", "fs_alpha_decal", "fs_retro_2d"] {
            let _ = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_world"),
                    compilation_options: Default::default(),
                    buffers: &[Some(WorldVertex::layout())],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        }

        for fs in ["fs_particle_smoke", "fs_particle_glow"] {
            let _ = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_particle"),
                    compilation_options: Default::default(),
                    buffers: &[Some(ParticleGpuInstance::layout())],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        }
    }

    #[test]
    fn test_view_frustum_culling_and_fire_light_clustering() {
        let eye = Vec3::new(16.5, 8.2, 22.8);
        let target = Vec3::new(16.5, 0.25, 16.5);
        let view = mat4_look_at_rh(eye, target, Vec3::Y);
        let proj = mat4_perspective_wgpu_rh(45.0f32.to_radians(), 1.6, 0.12, 90.0);
        let frustum = ViewFrustum::from_view_proj(proj * view);

        // Center tile (16, 16) is visible; far corner tiles (0, 0) and (31, 31) are culled!
        assert!(frustum.intersects_aabb(Vec3::new(15.45, -0.45, 15.45), Vec3::new(17.55, 1.95, 17.55)));
        assert!(!frustum.intersects_aabb(Vec3::new(-0.55, -0.45, -0.55), Vec3::new(1.55, 1.95, 1.55)));
        assert!(!frustum.intersects_aabb(Vec3::new(30.45, -0.45, 30.45), Vec3::new(32.55, 1.95, 32.55)));

        // Verify a 9x9 (81-tile) fire lake clusters down to <= 10 Lights (1 visor + 9 3x3 sectors) instead of saturating all 24!
        let mut game = MsccGame::new(0x1234);
        for y in 12..21 {
            for x in 12..21 {
                game.upper[y * BOARD_SIZE + x] = tile::FIRE;
            }
        }
        let fx = PhysicsFxWorld::new();
        let mut scratch = Vec::new();
        let (_pos, _col, count) =
            gather_dynamic_lights(&game, &fx, Vec3::new(16.5, 0.25, 16.5), CameraMode::Diorama, &mut scratch);
        assert_eq!(count, 10, "81-tile 9x9 fire lake should cluster into 1 visor + 9 area lights");
    }
}
