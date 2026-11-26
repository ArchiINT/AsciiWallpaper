//! GPU-рендер (wgpu → Vulkan): стопка слоёв символов разного размера
//! плюс пиксельный слой, смешиваются с премультиплицированной альфой.
//! Цель — окно/обои (surface) или текстура в памяти (снимок в файл).

use crate::atlas::Atlas;
use crate::grid::Cell;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GlyphU {
    grid_w: u32,
    grid_h: u32,
    cell_w: u32,
    cell_h: u32,
    atlas_cols: u32,
    srgb: u32,
    _pad: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PixU {
    w: u32,
    h: u32,
    srgb: u32,
    _p: u32,
    size: f32,
    _pad: [f32; 3],
}

struct GlyphLayer {
    atlas_view: wgpu::TextureView,
    cell_w: u32,
    cell_h: u32,
    cols: u32,
    uni: wgpu::Buffer,
    cells: wgpu::Buffer,
    cap: u64,
    bind: wgpu::BindGroup,
}

struct PixelLayer {
    after: usize,
    size: f32,
    w: u32,
    h: u32,
    view: Option<wgpu::TextureView>,
    tex: Option<wgpu::Texture>,
    uni: wgpu::Buffer,
    bind: Option<wgpu::BindGroup>,
}

enum Target {
    Surface(wgpu::Surface<'static>),
    Offscreen(wgpu::Texture),
}

pub struct Renderer {
    target: Target,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    glyph_pipe: wgpu::RenderPipeline,
    glyph_bgl: wgpu::BindGroupLayout,
    pix_pipe: wgpu::RenderPipeline,
    pix_bgl: wgpu::BindGroupLayout,
    layers: Vec<GlyphLayer>,
    pixel: Option<PixelLayer>,
    srgb: bool,
}

fn make_atlas(device: &wgpu::Device, queue: &wgpu::Queue, atlas: &Atlas) -> wgpu::TextureView {
    let size = wgpu::Extent3d { width: atlas.width, height: atlas.height, depth_or_array_layers: 1 };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("atlas"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::ImageCopyTexture { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        &atlas.pixels,
        wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(atlas.width), rows_per_image: Some(atlas.height) },
        size,
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn buffer(device: &wgpu::Device, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size.max(16), usage, mapped_at_creation: false })
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn pipeline(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    src: &str,
    label: &str,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(src.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[bgl],
        push_constant_ranges: &[],
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: "vs_main",
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: "fs_main",
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

impl Renderer {
    /// surface = None → рендер в текстуру в памяти (для снимков).
    pub fn new(instance: &wgpu::Instance, surface: Option<wgpu::Surface<'static>>, width: u32, height: u32, vsync: bool) -> Renderer {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: surface.as_ref(),
            force_fallback_adapter: false,
        }))
        .expect("не найден GPU-адаптер");
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("asciiscape"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .expect("не удалось открыть устройство");

        let (width, height) = (width.max(1), height.max(1));
        let (target, config) = match surface {
            Some(surface) => {
                let caps = surface.get_capabilities(&adapter);
                let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]);
                let config = wgpu::SurfaceConfiguration {
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    format,
                    width,
                    height,
                    present_mode: if vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync },
                    desired_maximum_frame_latency: 2,
                    alpha_mode: caps.alpha_modes[0],
                    view_formats: vec![],
                };
                surface.configure(&device, &config);
                (Target::Surface(surface), config)
            }
            None => {
                let format = wgpu::TextureFormat::Rgba8Unorm;
                let config = wgpu::SurfaceConfiguration {
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    format,
                    width,
                    height,
                    present_mode: wgpu::PresentMode::Fifo,
                    desired_maximum_frame_latency: 2,
                    alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                    view_formats: vec![],
                };
                let tex = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("offscreen"),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                (Target::Offscreen(tex), config)
            }
        };

        let glyph_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glyph"),
            entries: &[
                uniform_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(2),
            ],
        });
        let pix_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pixels"),
            entries: &[uniform_entry(0), texture_entry(1)],
        });
        let glyph_pipe = pipeline(&device, &glyph_bgl, include_str!("grid.wgsl"), "glyph", config.format);
        let pix_pipe = pipeline(&device, &pix_bgl, include_str!("pixels.wgsl"), "pixels", config.format);

        Renderer {
            srgb: config.format.is_srgb(),
            target,
            device,
            queue,
            config,
            glyph_pipe,
            glyph_bgl,
            pix_pipe,
            pix_bgl,
            layers: Vec::new(),
            pixel: None,
        }
    }

    /// Задать стопку слоёв: атлас на каждый слой и, если нужен, пиксельный слой
    /// (рисуется поверх слоя `after`, сторона пикселя `size` экранных пикселей).
    pub fn set_layers(&mut self, atlases: &[&Atlas], pixel: Option<(usize, f32)>) {
        self.layers = atlases
            .iter()
            .map(|a| {
                let uni = buffer(&self.device, "glyph-u", 32, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
                let cap = 12 * 64 * 1024;
                let cells = buffer(&self.device, "cells", cap, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
                let atlas_view = make_atlas(&self.device, &self.queue, a);
                let bind = self.glyph_bind(&uni, &cells, &atlas_view);
                GlyphLayer { atlas_view, cell_w: a.cell_w, cell_h: a.cell_h, cols: a.cols, uni, cells, cap, bind }
            })
            .collect();
        self.pixel = pixel.map(|(after, size)| PixelLayer {
            after,
            size: size.max(1.0),
            w: 0,
            h: 0,
            view: None,
            tex: None,
            uni: buffer(&self.device, "pix-u", 32, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST),
            bind: None,
        });
    }

    fn glyph_bind(&self, uni: &wgpu::Buffer, cells: &wgpu::Buffer, atlas: &wgpu::TextureView) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glyph"),
            layout: &self.glyph_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uni.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: cells.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(atlas) },
            ],
        })
    }

    pub fn layer_count(&self) -> usize {
        self.layers.len()
    }

    /// Размер клетки слоя в экранных пикселях.
    pub fn cell(&self, i: usize) -> (u32, u32) {
        (self.layers[i].cell_w, self.layers[i].cell_h)
    }

    /// Сколько клеток слоя помещается на экран (крайние могут быть обрезаны).
    pub fn grid_size(&self, i: usize) -> (usize, usize) {
        let l = &self.layers[i];
        (self.config.width.div_ceil(l.cell_w) as usize, self.config.height.div_ceil(l.cell_h) as usize)
    }

    /// Размер пиксельного слоя: (ширина, высота, сторона пикселя).
    pub fn pixel_size(&self) -> Option<(usize, usize, f32)> {
        self.pixel.as_ref().map(|p| {
            (
                (self.config.width as f32 / p.size).ceil() as usize,
                (self.config.height as f32 / p.size).ceil() as usize,
                p.size,
            )
        })
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if w > 0 && h > 0 {
            self.config.width = w;
            self.config.height = h;
            self.reconfigure();
        }
    }

    pub fn reconfigure(&mut self) {
        if let Target::Surface(s) = &self.target {
            s.configure(&self.device, &self.config);
        }
    }

    /// layers[i] = (клетки, ширина, высота); pixels — RGBA8 премультиплированные.
    pub fn render(&mut self, layers: &[(&[Cell], u32, u32)], pixels: Option<&[u32]>) -> Result<(), wgpu::SurfaceError> {
        let srgb = self.srgb as u32;
        for (k, &(cells, gw, gh)) in layers.iter().enumerate().take(self.layers.len()) {
            let bytes = std::mem::size_of_val(cells) as u64;
            if bytes > self.layers[k].cap {
                let cap = bytes * 3 / 2;
                let buf = buffer(&self.device, "cells", cap, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
                let bind = self.glyph_bind(&self.layers[k].uni, &buf, &self.layers[k].atlas_view);
                let l = &mut self.layers[k];
                l.cap = cap;
                l.cells = buf;
                l.bind = bind;
            }
            let l = &self.layers[k];
            if !cells.is_empty() {
                self.queue.write_buffer(&l.cells, 0, bytemuck::cast_slice(cells));
            }
            let u = GlyphU { grid_w: gw, grid_h: gh, cell_w: l.cell_w, cell_h: l.cell_h, atlas_cols: l.cols, srgb, _pad: [0; 2] };
            self.queue.write_buffer(&l.uni, 0, bytemuck::bytes_of(&u));
        }
        let pix_dims = self.pixel_size();
        if let (Some(px), Some(data), Some((pw, ph, size))) = (self.pixel.as_mut(), pixels, pix_dims) {
            let (pw, ph) = (pw as u32, ph as u32);
            if px.w != pw || px.h != ph || px.tex.is_none() {
                let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("pixels"),
                    size: wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                px.bind = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("pixels"),
                    layout: &self.pix_bgl,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: px.uni.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                    ],
                }));
                px.tex = Some(tex);
                px.view = Some(view);
                px.w = pw;
                px.h = ph;
            }
            if data.len() as u32 == pw * ph {
                self.queue.write_texture(
                    wgpu::ImageCopyTexture {
                        texture: px.tex.as_ref().unwrap(),
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytemuck::cast_slice(data),
                    wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(pw * 4), rows_per_image: Some(ph) },
                    wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
                );
            }
            let u = PixU { w: pw, h: ph, srgb, _p: 0, size, _pad: [0.0; 3] };
            self.queue.write_buffer(&px.uni, 0, bytemuck::bytes_of(&u));
        }

        let (frame, view) = match &self.target {
            Target::Surface(s) => {
                let f = s.get_current_texture()?;
                let v = f.texture.create_view(&wgpu::TextureViewDescriptor::default());
                (Some(f), v)
            }
            Target::Offscreen(t) => (None, t.create_view(&wgpu::TextureViewDescriptor::default())),
        };
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("layers"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            let n = layers.len().min(self.layers.len());
            for k in 0..n {
                rp.set_pipeline(&self.glyph_pipe);
                rp.set_bind_group(0, &self.layers[k].bind, &[]);
                rp.draw(0..3, 0..1);
                if let Some(px) = &self.pixel {
                    if px.after == k && pixels.is_some() {
                        if let Some(b) = &px.bind {
                            rp.set_pipeline(&self.pix_pipe);
                            rp.set_bind_group(0, b, &[]);
                            rp.draw(0..3, 0..1);
                        }
                    }
                }
            }
        }
        self.queue.submit(Some(enc.finish()));
        if let Some(f) = frame {
            f.present();
        }
        Ok(())
    }

    /// Только для рендера в память: прочитать кадр как RGB.
    pub fn read_rgb(&self) -> Option<(u32, u32, Vec<u8>)> {
        let Target::Offscreen(tex) = &self.target else { return None };
        let (w, h) = (self.config.width, self.config.height);
        let row = (w * 4).div_ceil(256) * 256;
        let buf = buffer(&self.device, "readback", (row * h) as u64, wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("readback") });
        enc.copy_texture_to_buffer(
            wgpu::ImageCopyTexture { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::ImageCopyBuffer {
                buffer: &buf,
                layout: wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit(Some(enc.finish()));
        let slice = buf.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::Maintain::Wait);
        let data = slice.get_mapped_range();
        let mut out = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            let r = &data[(y * row) as usize..(y * row + w * 4) as usize];
            for px in r.chunks_exact(4) {
                out.extend_from_slice(&px[..3]);
            }
        }
        Some((w, h, out))
    }
}
