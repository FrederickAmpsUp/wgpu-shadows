// TODO: web fullscreen resizing

use std::f32::consts::PI;

use winit::{
    event::*,
    event_loop::EventLoop,
    keyboard::{KeyCode, PhysicalKey},
    window::WindowBuilder
};

use anyhow::{
    Result,
    Context
};

use instant::Instant;

#[cfg(target_arch = "wasm32")]
use web_sys::js_sys;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

pub mod render {

    pub struct Camera {
        eye: glam::Vec3,
        forward: glam::Vec3,
        right: glam::Vec3,
        up: glam::Vec3,

        fovy: f32,

        aspect: f32,

        z_range: (f32, f32)
    }

    #[repr(C)]
    #[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
    pub struct CameraUniform {
        viewproj_mtx: [[f32; 4]; 4]
    }

    impl CameraUniform {
        pub fn update(&mut self, cam: &Camera) {
            self.viewproj_mtx = cam.viewproj_mtx().to_cols_array_2d();
        }
    }

    impl Camera {
        pub fn new() -> Self {
            Self {
                eye: glam::Vec3::ZERO,
                forward: glam::Vec3::Z,
                right: glam::Vec3::X,
                up: glam::Vec3::Y,

                fovy: 45.0,
                aspect: 1.0,
                z_range: (0.01, 100.0)
            }
        }

        pub fn look_at(&mut self, eye: glam::Vec3, target: glam::Vec3, up: glam::Vec3) {
            self.eye = eye;

            self.forward = (target - eye).normalize();
            self.right = glam::Vec3::cross(up, self.forward).normalize();
            self.up = glam::Vec3::cross(self.forward, self.right);
        }

        pub fn fov(&mut self, fovy: f32) {
            self.fovy = fovy;
        }

        pub fn viewport_size(&mut self, w: f32, h: f32) {
            self.aspect = w / h;
        }

        pub fn z_range(&mut self, znear: f32, zfar: f32) {
            self.z_range = (znear, zfar);
        }

        pub fn view_mtx(&self) -> glam::Mat4 {
            glam::Mat4::from_mat3_translation(glam::Mat3 { x_axis: self.right, y_axis: self.up, z_axis: self.forward }, self.eye).inverse()
        }

        pub fn proj_mtx(&self) -> glam::Mat4 {
            glam::Mat4::perspective_lh(f32::to_radians(self.fovy), self.aspect, self.z_range.0, self.z_range.1)
        }

        pub fn viewproj_mtx(&self) -> glam::Mat4 {
            self.proj_mtx() * self.view_mtx()
        }
    }

    pub mod mesh_3d {
        pub use meshutils::*;

        pub trait VertexFns {
            fn buffer_layout() -> wgpu::VertexBufferLayout<'static>;
            const ATTRIBS: [wgpu::VertexAttribute; 2];
        }
        impl VertexFns for Vertex {
            fn buffer_layout() -> wgpu::VertexBufferLayout<'static> {
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &Self::ATTRIBS
                }
            }
            const ATTRIBS: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
        }


        pub struct RenderableMesh3d {
            vertex_buffer: wgpu::Buffer,
            num_verts: u32,
            index_buffer: wgpu::Buffer,
            num_indices: u32
        }

        impl super::Renderable for RenderableMesh3d {
            fn draw(&self, render_pass: &mut wgpu::RenderPass) {
                render_pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
                render_pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..self.num_indices, 0, 0..1);
            }
        }

        impl RenderableMesh3d {
            pub fn from_vertex_array(device: &wgpu::Device, vertex_array: &[Vertex]) -> Self {
                let indices: Vec<u32> = (0..vertex_array.len()).map(|x| x as u32).collect();

                use wgpu::util::DeviceExt;

                let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("RenderableMesh3d vertex buffer"),
                    contents: bytemuck::cast_slice(vertex_array),
                    usage: wgpu::BufferUsages::VERTEX
                });
       
                let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("RenderableMesh3d index buffer"),
                    contents: bytemuck::cast_slice(&indices),
                    usage: wgpu::BufferUsages::INDEX
                });

                Self {
                    vertex_buffer,
                    num_verts: vertex_array.len() as u32,
                    index_buffer,
                    num_indices: indices.len() as u32
                }
            }

            pub fn from_serial(device: &wgpu::Device, serial: &SerialMesh3d) -> Self {
                use wgpu::util::DeviceExt;

                let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("RenderableMesh3d vertex buffer"),
                    contents: bytemuck::cast_slice(&serial.vertices),
                    usage: wgpu::BufferUsages::VERTEX
                });
       
                let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("RenderableMesh3d index buffer"),
                    contents: bytemuck::cast_slice(&serial.indices),
                    usage: wgpu::BufferUsages::INDEX
                });

                Self {
                    vertex_buffer,
                    num_verts: serial.vertices.len() as u32,
                    index_buffer,
                    num_indices: serial.indices.len() as u32
                } 
            }
        }
    }

    pub trait Renderable {
        fn draw(&self, render_pass: &mut wgpu::RenderPass);
    }

    struct GBuffer {
        pub albedo: wgpu::TextureView,
        pub normal: wgpu::TextureView,
        pub position: wgpu::TextureView,
        pub depth_stencil: wgpu::TextureView,
    }

    impl GBuffer {
        const ALBEDO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
        const NORMAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
        const POSITION_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;

        const DEPTH_STENCIL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

        fn create_texture(device: &wgpu::Device, dimensions: (u32, u32), format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::Texture {
            let size = wgpu::Extent3d {
                width: dimensions.0,
                height: dimensions.1,
                depth_or_array_layers: 1
            };
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("g-buffer texture"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[]
            })
        }

        pub fn new(device: &wgpu::Device, dimensions: (u32, u32)) -> Self {
            let albedo = Self::create_texture(device, dimensions, Self::ALBEDO_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING).create_view(&Default::default());
            let normal = Self::create_texture(device, dimensions, Self::NORMAL_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING).create_view(&Default::default());
            let position = Self::create_texture(device, dimensions, Self::POSITION_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING).create_view(&Default::default());
            let depth_stencil = Self::create_texture(device, dimensions, Self::DEPTH_STENCIL_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING).create_view(&Default::default());

            Self {
                albedo, normal, position,
                depth_stencil
            }
        }

        pub fn recreate(&self, _device: &wgpu::Device, _dimensions: (u32, u32)) {
            todo!()
        }
    }

    pub struct Renderer<'a> {
        device: wgpu::Device,
        queue: wgpu::Queue,

        window_surface: wgpu::Surface<'a>,
        window_surface_configured: bool,
        window_surface_config: wgpu::SurfaceConfiguration,
        window_size: winit::dpi::PhysicalSize<u32>,

        camera_uniform: CameraUniform,
        shadow_uniform: CameraUniform,
        deferred_uniform: DeferredUniforms,

        g_buffer: GBuffer,
        shadow_tex: wgpu::Texture,
        shadow_view_depth: wgpu::TextureView,
        shadow_view_all: wgpu::TextureView,
        shadow_sampler: wgpu::Sampler,

        gbuffer_pipeline: wgpu::RenderPipeline,
        shadow_pipeline: wgpu::RenderPipeline,
        deferred_pipeline: wgpu::RenderPipeline,

        gb_uniform_buffer: wgpu::Buffer,
        gb_uniform_bind_group: wgpu::BindGroup,
        shadow_uniform_buffer: wgpu::Buffer,
        shadow_uniform_bind_group: wgpu::BindGroup,

        gbuffer_bind_group_layout: wgpu::BindGroupLayout,
        gbuffer_bind_group: wgpu::BindGroup,

        deferred_uniform_buffer: wgpu::Buffer,
        deferred_uniform_bind_group: wgpu::BindGroup,

        solid_objects: Vec<Box<dyn Renderable>>
    }

    #[repr(C)]
    #[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
    struct DeferredUniforms {
        sun_dir: [f32; 4],
        sun_intensity: [f32; 4],
        do_srgb_conversion: u32,
        _padding0: [u32; 3]
    }


    impl<'a> Renderer<'a> {
        const SHADOW_TEX_FMT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
        const SHADOW_TEX_DIM: u32 = 1024;

        pub fn new(device: wgpu::Device, queue: wgpu::Queue, window_surface: wgpu::Surface<'a>, window_surface_config: wgpu::SurfaceConfiguration, window_size: winit::dpi::PhysicalSize<u32>) -> Self {
            use mesh_3d::VertexFns;
            let camera_uniform = CameraUniform { viewproj_mtx: [[0.0; 4]; 4] };
            let shadow_uniform = camera_uniform.clone();

            use wgpu::util::DeviceExt;

            let gb_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("G-Buffer Uniform buffer"),
                contents: bytemuck::cast_slice(&[camera_uniform]),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST
            });

            let shadow_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Shadow uniform buffer"),
                contents: bytemuck::cast_slice(&[shadow_uniform]),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST
            });

            let gb_uniform_bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("G-Buffer Uniform bind group layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None
                        },
                        count: None
                    }
                ]
            });

            let gb_uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("G-Buffer Uniform bind group"),
                layout: &gb_uniform_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: gb_uniform_buffer.as_entire_binding()
                    }
                ]
            });

            let shadow_uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Shadow uniform bind group"),
                layout: &gb_uniform_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: shadow_uniform_buffer.as_entire_binding()
                    }
                ]
            });

            let gbuffer_shader = device.create_shader_module(wgpu::include_wgsl!("shaders/gbuffer_solid.wgsl"));

            let gbuffer_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("G-Buffer pipeline layout"),
                bind_group_layouts: &[
                    &gb_uniform_bind_group_layout
                ],
                push_constant_ranges: &[]
            });

            let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Shadow pipeline"),
                layout: Some(&gbuffer_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &gbuffer_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[mesh_3d::Vertex::buffer_layout()],
                    compilation_options: Default::default()
                },
                fragment: None,
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Cw,
                    cull_mode: Some(wgpu::Face::Back),
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: Self::SHADOW_TEX_FMT,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default()
                }),
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false
                },

                multiview: None,
                cache: None
            });

            let gbuffer_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("G-Buffer pipeline"),
                layout: Some(&gbuffer_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &gbuffer_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[mesh_3d::Vertex::buffer_layout()],
                    compilation_options: Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &gbuffer_shader,
                    entry_point: Some("fs_main"),
                    targets: &[
                        Some(wgpu::ColorTargetState {
                            format: GBuffer::ALBEDO_FORMAT,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL
                        }),
                        Some(wgpu::ColorTargetState {
                            format: GBuffer::NORMAL_FORMAT,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL
                        }),
                        Some(wgpu::ColorTargetState {
                            format: GBuffer::POSITION_FORMAT,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL
                        })
                    ],
                    compilation_options: Default::default()
                }),

                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Cw,
                    cull_mode: Some(wgpu::Face::Back),
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false
                },

                depth_stencil: Some(wgpu::DepthStencilState {
                    format: GBuffer::DEPTH_STENCIL_FORMAT,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default()
                }),
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false
                },

                multiview: None,
                cache: None
            });

            let gbuffer_bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            sample_type: wgpu::TextureSampleType::Float { filterable: false }
                        },
                        count: None
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                         ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            sample_type: wgpu::TextureSampleType::Float { filterable: false }
                        },
                        count: None
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            sample_type: wgpu::TextureSampleType::Float { filterable: false }
                        },
                        count: None
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            sample_type: wgpu::TextureSampleType::Depth
                        },
                        count: None
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                        count: None
                    }
                ],
                label: Some("G-Buffer bind group layout")
            });

            let g_buffer = GBuffer::new(&device, (window_size.width, window_size.height));

            let shadow_tex_extent = wgpu::Extent3d {
                width: Self::SHADOW_TEX_DIM,
                height: Self::SHADOW_TEX_DIM,
                depth_or_array_layers: 1
            };

            let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Shadow texture"),
                size: shadow_tex_extent,
                dimension: wgpu::TextureDimension::D2,
                format: Self::SHADOW_TEX_FMT,
                mip_level_count: 1,
                sample_count: 1,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[]
            });

            let shadow_view_depth = shadow_tex.create_view(&wgpu::TextureViewDescriptor {
                label: Some("Shadow texture depth component view"),
                aspect: wgpu::TextureAspect::DepthOnly,
                ..Default::default()
            });

            let shadow_view_all = shadow_tex.create_view(&Default::default());

            let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Shadow sampler"),
                compare: Some(wgpu::CompareFunction::LessEqual),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });

            let gbuffer_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                layout: &gbuffer_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&g_buffer.albedo)
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&g_buffer.normal)
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&g_buffer.position)
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&shadow_view_depth)
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&shadow_sampler)
                    }
                ],
                label: Some("G-Buffer bind group")
            });

            let deferred_shader = device.create_shader_module(wgpu::include_wgsl!("shaders/deferred.wgsl"));
   
            let deferred_uniform = DeferredUniforms {
                sun_dir: [ 1.0, 1.0, 1.0, 0.0 ],
                sun_intensity: [ 0.9*10.0, 0.9*10.0, 0.1*10.0, 0.0 ],
                do_srgb_conversion: if !window_surface_config.format.is_srgb() { 1 } else { 0 },
                _padding0: [0; 3]
            };

            let deferred_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Deferred uniform buffer"),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                contents: bytemuck::cast_slice(&[deferred_uniform])
            });

            let deferred_uniform_bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None
                        },
                        count: None
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None
                        },
                        count: None
                    }
                ],
                label: Some("Deferred uniform bind group layout")
            });

            let deferred_uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                layout: &deferred_uniform_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: deferred_uniform_buffer.as_entire_binding()
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: shadow_uniform_buffer.as_entire_binding()
                    }
                ],
                label: Some("Deferred uniform bind group")
            });

            let deferred_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Deferred pipeline layout"),
                bind_group_layouts: &[
                    &gbuffer_bind_group_layout,
                    &deferred_uniform_bind_group_layout
                ],
                push_constant_ranges: &[] 
            });

            let deferred_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Deferred pipeline"),
                layout: Some(&deferred_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &deferred_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &deferred_shader,
                    entry_point: Some("fs_main"),
                    targets: &[
                        Some(wgpu::ColorTargetState {
                            format: window_surface_config.format,
                            blend: Some(wgpu::BlendState::REPLACE),
                            write_mask: wgpu::ColorWrites::ALL
                        }),
                    ],
                    compilation_options: Default::default()
                }),

                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false
                },

                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false
                },

                multiview: None,
                cache: None
            });

            let test_mesh_data = mesh_3d::SerialMesh3d::from_bin_slice(include_bytes!("../models/cow.mdl.bin")).expect("Failed to load mesh data");

            let test_mesh = mesh_3d::RenderableMesh3d::from_serial(&device, &test_mesh_data);

            Self {
                device, queue,

                window_surface,
                window_surface_config,
                window_surface_configured: false,
                window_size,
               
                camera_uniform,
                gb_uniform_buffer,
                gb_uniform_bind_group,
                shadow_uniform,
                shadow_uniform_buffer,
                shadow_uniform_bind_group,

                gbuffer_bind_group_layout,
                gbuffer_bind_group,
                deferred_uniform,
                deferred_uniform_buffer,
                deferred_uniform_bind_group,

                g_buffer,
                shadow_tex,
                shadow_view_depth,
                shadow_view_all,
                shadow_sampler,

                gbuffer_pipeline, shadow_pipeline, deferred_pipeline,

                solid_objects: vec![Box::new(test_mesh)],
            }
        }

        pub fn resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) {
            log::info!("Resizing to {}x{}.", new_size.width, new_size.height);

            if new_size.width > 0 && new_size.height > 0 {
                self.window_surface_config.width = new_size.width;
                self.window_surface_config.height = new_size.height;

                self.window_size = new_size;

                self.window_surface_configured = false;
            }
        }

        pub fn reconfigure(&mut self) {
            self.window_surface_configured = false;
        }

        pub fn set_camera(&mut self, cam: &Camera) {
            self.camera_uniform.update(cam);

            self.queue.write_buffer(&self.gb_uniform_buffer, 0, bytemuck::cast_slice(&[self.camera_uniform]));
        }

        pub fn set_sun(&mut self, dir: glam::Vec3, intensity: glam::Vec3) {
            self.deferred_uniform.sun_dir = glam::Vec4::new(dir.x, dir.y, dir.z, 0.0).to_array();
            self.deferred_uniform.sun_intensity = glam::Vec4::new(intensity.x, intensity.y, intensity.z, 0.0).to_array();

            self.queue.write_buffer(&self.deferred_uniform_buffer, 0, bytemuck::cast_slice(&[self.deferred_uniform]));

            let shadow_proj_mtx = glam::Mat4::orthographic_lh(-20.0, 20.0, -20.0, 20.0, -20.0, 20.0);

            let shadow_view_mtx = glam::Mat4::look_to_lh(glam::Vec3::ZERO, -dir, glam::Vec3::Y);

            let shadow_viewproj = shadow_proj_mtx * shadow_view_mtx;

            self.shadow_uniform.viewproj_mtx = shadow_viewproj.to_cols_array_2d();

            self.queue.write_buffer(&self.shadow_uniform_buffer, 0, bytemuck::cast_slice(&[self.shadow_uniform]));
        }

        pub fn render(&mut self) -> Result<(), wgpu::SurfaceError> {
            if self.window_size.width == 0 || self.window_size.height == 0 {
                return Ok(());
            }

            if !self.window_surface_configured {
                self.window_surface.configure(&self.device, &self.window_surface_config);
                self.window_surface_configured = true;
                self.g_buffer = GBuffer::new(&self.device, (self.window_size.width, self.window_size.height));
                self.gbuffer_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    layout: &self.gbuffer_bind_group_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&self.g_buffer.albedo)
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&self.g_buffer.normal)
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&self.g_buffer.position)
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&self.shadow_view_depth)
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Sampler(&self.shadow_sampler)
                        }
                    ],
                    label: Some("G-Buffer bind group")
                });
            }

            let target = self.window_surface.get_current_texture()?;

            let target_view = target.texture.create_view(&wgpu::TextureViewDescriptor::default());

            let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Render encoder")
            });

            {
                let mut gbuffer_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("G-buffer pass"),
                    color_attachments: &[
                        Some(wgpu::RenderPassColorAttachment {
                            view: &self.g_buffer.albedo,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color {
                                    r: 0.0,
                                    g: 0.0,
                                    b: 0.0,
                                    a: 0.0
                                }),
                                store: wgpu::StoreOp::Store
                            }
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &self.g_buffer.normal,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color {
                                    r: 0.0,
                                    g: 0.0,
                                    b: 0.0,
                                    a: 1.0
                                }),
                                store: wgpu::StoreOp::Store
                            }
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &self.g_buffer.position,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color {
                                    r: 0.0,
                                    g: 0.0,
                                    b: 0.0,
                                    a: 1.0
                                }),
                                store: wgpu::StoreOp::Store
                            }
                        }),
                    ],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.g_buffer.depth_stencil,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0),
                            store: wgpu::StoreOp::Store
                        })
                    }),
                    occlusion_query_set: None,
                    timestamp_writes: None
                });

                gbuffer_pass.set_pipeline(&self.gbuffer_pipeline);

                gbuffer_pass.set_bind_group(0, &self.gb_uniform_bind_group, &[]);
            
                for object in &self.solid_objects {
                    object.draw(&mut gbuffer_pass);
                }
            }

            {
                let mut shadow_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Shadow pass"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.shadow_view_all,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0),
                            store: wgpu::StoreOp::Discard
                        })
                    }),
                    occlusion_query_set: None,
                    timestamp_writes: None
                });

                shadow_pass.set_pipeline(&self.shadow_pipeline);

                shadow_pass.set_bind_group(0, &self.shadow_uniform_bind_group, &[]);

                for object in &self.solid_objects {
                    object.draw(&mut shadow_pass);
                }
            }

            {
                let mut deferred_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Deferred pass"),
                    color_attachments: &[
                        Some(wgpu::RenderPassColorAttachment {
                            view: &target_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color {
                                    r: 0.0,
                                    g: 0.0,
                                    b: 0.0,
                                    a: 1.0
                                }),
                                store: wgpu::StoreOp::Store
                            }
                        }),
                    ],
                    depth_stencil_attachment: None,
                    occlusion_query_set: None,
                    timestamp_writes: None
                });

                deferred_pass.set_pipeline(&self.deferred_pipeline);

                deferred_pass.set_bind_group(0, &self.gbuffer_bind_group, &[]);
                deferred_pass.set_bind_group(1, &self.deferred_uniform_bind_group, &[]);

                deferred_pass.draw(0..6, 0..1);
            }

            self.queue.submit(std::iter::once(encoder.finish()));

            target.present();

            Ok(())
        }
    }
}

pub struct Engine<'a> {
        // Renderer
    renderer: render::Renderer<'a>,

    player_camera: render::Camera,

    start: Instant, // TODO: better time system
        // Window must be at the end for lifetime reasons
    window: &'a winit::window::Window
}

pub enum FullscreenState {
    Fullscreen,
    Windowed(winit::dpi::PhysicalSize<u32>)
}

impl<'a> Engine<'a> {
    pub async fn run_app() {
        log::info!("Running app 'portals'.");

        let event_loop = EventLoop::new().context("Failed to create event loop!").unwrap();

        let window = WindowBuilder::new().build(&event_loop).context("Failed to build window!").unwrap();

        log::info!("Created window.");

        let app = Engine::new(&window, &FullscreenState::Fullscreen).await.unwrap();
       
        app.run(event_loop);
    }

    pub async fn new(window: &'a winit::window::Window, fullscreen: &FullscreenState) -> Result<Self> {

        let mut window_size = if let FullscreenState::Windowed(sz) = fullscreen {
            *sz
        } else {
            winit::dpi::PhysicalSize::new(0,0)
        };

        #[cfg(target_arch = "wasm32")]
        {
            use winit::platform::web::WindowExtWebSys;

            let _ = web_sys::window()
                .and_then(|win| win.document())
                .and_then(|doc| {
                    let dst = doc.get_element_by_id("window-canvas-container")?;
                    let canvas = web_sys::HtmlCanvasElement::from(window.canvas()?);
                    dst.append_child(&canvas).ok()?;

                    let (width, height) = if let FullscreenState::Windowed(sz) = fullscreen {
                        (sz.width, sz.height)
                    } else {
                        (canvas.client_width() as u32, canvas.client_height() as u32)
                    };

                    canvas.set_width(width);
                    canvas.set_height(height);

                    canvas.style().set_property("width", "50%").ok()?;//&format!("{}px", width)).ok()?;
                    canvas.style().set_property("height", &format!("{}px", height)).ok()?;

                    window_size = winit::dpi::PhysicalSize::new(width, height);

                    let _ = window.request_inner_size(window_size);

                    Some(())
                }).context("Failed to create window canvas!");
            log::info!("Created canvas for window.");
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            window_size = if let FullscreenState::Windowed(sz) = fullscreen {
                let _ = window.request_inner_size(window_size);

                *sz
            } else {
                let mon = window.current_monitor();
                window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(mon)));

                window.inner_size()
            }
        }
   
        log::info!("Window size {}x{}.", window_size.width, window_size.height);

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: if cfg!(target_arch = "wasm32") {
                wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL
            } else {
                wgpu::Backends::PRIMARY
            },

            ..Default::default()
        });

        log::info!("Created WGPU instance.");

        let window_surface = instance.create_surface(window).context("Failed to create window surface!")?;

        log::info!("Created window surface.");

        let adapter = instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&window_surface),
            force_fallback_adapter: false
        }).await.context("Failed to retrieve adapter!")?;

        log::info!("Acquired WGPU adapter.");

        let info = adapter.get_info();

        log::info!("Using GPU '{}' with {} backend.", info.name, info.backend);

        let (device, queue) = adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: wgpu::Features::empty(),
            required_limits: if cfg!(target_arch = "wasm32") {
                wgpu::Limits::downlevel_webgl2_defaults()
            } else {
                wgpu::Limits::default()
            },
            label: None,
            memory_hints: Default::default(),
            trace: wgpu::Trace::Off
        }).await.context("Failed to retrieve device!")?;

        log::info!("Acquired WGPU device and queue.");

        let surface_caps = window_surface.get_capabilities(&adapter);

        let surface_format = surface_caps.formats.iter()
            .find(|f| f.is_srgb())
            .copied().unwrap_or(surface_caps.formats[0]);

        let window_surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: window_size.width,
            height: window_size.height,
            present_mode: surface_caps.present_modes[0],
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2
        };

        let renderer = render::Renderer::new(device, queue, window_surface, window_surface_config, window_size);

        log::info!("Renderer created.");

        let mut player_camera = render::Camera::new();

        player_camera.fov(90.0);
        player_camera.viewport_size(window_size.width as f32, window_size.height as f32);
        player_camera.z_range(0.01, 100.0);

        log::info!("Setup done.");

        Ok(Self {
            renderer,
            player_camera,
            start: Instant::now(),
            window})
    }

    pub fn frame(&mut self, _dt: f32) {
        let time = self.start.elapsed().as_secs_f32();

        self.player_camera.look_at(glam::Vec3::new(f32::cos(time/PI) * 5.0, 5.0, f32::sin(time/PI) * 5.0), glam::Vec3::new(0.0, 0.0, 0.0), glam::Vec3::Y);

        self.renderer.set_sun(glam::Vec3::new(f32::cos(time),1.0,f32::sin(time)).normalize(), glam::Vec3::new(2.0, 2.0, 2.0));

        self.renderer.set_camera(&self.player_camera);
    }

    pub fn run(mut self, event_loop: winit::event_loop::EventLoop<()>) {
        let _ = event_loop.run(move |event, control_flow| match event {
            Event::WindowEvent {
                ref event,
                window_id
            } if window_id == self.window.id() => match event {
                WindowEvent::CloseRequested |
                WindowEvent::KeyboardInput {
                    event: KeyEvent {
                        state: ElementState::Pressed,
                        physical_key: PhysicalKey::Code(KeyCode::Escape),
                        ..
                    },
                    ..
                } => control_flow.exit(),
                WindowEvent::Resized(new_size) => {
                    self.resize(*new_size);
                },
                WindowEvent::RedrawRequested => {
                    self.window.request_redraw();

                    self.frame(0.016); // TODO: find real dt

                    match self.renderer.render() {
                        Ok(_) => {},

                        Err(
                            wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated
                        ) => {
                            log::warn!("Surface lost or outdated!");
                            self.renderer.reconfigure();
                        },

                        Err(
                            wgpu::SurfaceError::Timeout
                        ) => {
                            log::warn!("Frame took too long to present!");
                        }

                        _ => {
                            log::error!("Rendering error!");
                            control_flow.exit();
                        }
                    }
                }
                _ => {}
            },

            _ => {}
        });
    }

    pub fn resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) {
        self.renderer.resize(new_size);
    }

    #[cfg(target_arch = "wasm32")]
    pub fn on_canvas_resize(&mut self, entries: &js_sys::Array) {
        for entry in entries.iter() {
            let entry = entry.unchecked_into::<web_sys::ResizeObserverEntry>();
            let content_rect = entry.content_rect();

            log::info!("Canvas resized to {}x{}.", content_rect.width(), content_rect.height());

            self.resize(winit::dpi::PhysicalSize::new(content_rect.width() as u32, content_rect.height() as u32));
        }
    }
}

impl Engine<'static> {
    #[cfg(target_arch = "wasm32")]
    pub fn config_canvas_resize_listener(&'static mut self) {
        let canvas = self.window.canvas().expect("Failed to get window canvas for resize observer!");

        let closure = Closure::wrap(Box::new(move |entries: js_sys::Array, _| {
            self.on_canvas_resize(&entries);
        }) as Box<dyn FnMut(js_sys::Array, web_sys::ResizeObserver)>);

        let observer = web_sys::ResizeObserver::new(closure.as_ref().unchecked_ref()).expect("Failed to create resize observer!");

        use winit::platform::web::WindowExtWebSys;

        observer.observe(&canvas);

        closure.forget();
    }
}
