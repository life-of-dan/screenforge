//! The GPU: shaders, textures and the passes that make a frame.
//!
//! Nothing here touches a window or the display server.

use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result, anyhow};
use bytemuck::{Pod, Zeroable};
use screenforge_media::ColorSpace;
use wgpu::util::DeviceExt;

use crate::captions::{Picture, Shown};
use crate::motion::Pointer;
use crate::moves::{self, Matrix};
use crate::scene::{Background, Frame, Look};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// More marks than one frame can have: the cursor, its trail, a fade and click rings.
const MAX_MARKS: u64 = 64;
/// The cursor images, sharpest first: each is drawn at every size, so a small cursor is not a
/// shrunken large one.
const CURSOR_SIZES: [u32; 6] = [512, 256, 128, 64, 32, 16];

const CURSORS: [(Pointer, &str, (f32, f32)); 3] = [
    (
        Pointer::Default,
        include_str!("../../../src/assets/cursors/cursor-default-01.svg"),
        (10.0, 2.0),
    ),
    (
        Pointer::Pointer,
        include_str!("../../../src/assets/cursors/cursor-pointer-01.svg"),
        (10.0, 2.0),
    ),
    (
        Pointer::Text,
        include_str!("../../../src/assets/cursors/cursor-text-01.svg"),
        (13.0, 13.0),
    ),
];

macro_rules! wallpapers {
    ($($number:literal)*) => {
        [$(include_bytes!(concat!("../../../src/assets/wallpapers/wallpaper-", $number, ".webp")).as_slice()),*]
    };
}
const WALLPAPERS: [&[u8]; crate::scene::WALLPAPERS] =
    wallpapers!("02" "03" "04" "05" "06" "07" "08" "09" "10" "11" "12" "13" "14");

#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub name: String,
}

impl Gpu {
    /// Opens the fastest GPU.
    pub fn open() -> Result<Self> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .context("no GPU with Vulkan was found")?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("screenforge"),
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .context("the GPU could not be opened")?;
        Ok(Self {
            device,
            queue,
            name: adapter.get_info().name,
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LookUniform {
    media: [f32; 4],
    crop: [f32; 4],
    camera: [f32; 4],
    back: [[f32; 4]; 3],
    shadow: [f32; 4],
    canvas: [f32; 4],
    gradient: [f32; 4],
    stops: [[f32; 4]; 4],
    yuv: [[f32; 4]; 3],
    yuv_offset: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Mark {
    at: [f32; 2],
    size: [f32; 2],
    look: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Label {
    area: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
    corner: [f32; 2],
}

/// A finished frame on its way out of the GPU.
pub struct Slot {
    buffer: wgpu::Buffer,
}

pub struct Painter {
    gpu: Gpu,
    look: Look,
    base: LookUniform,
    source: (u32, u32),
    luma: wgpu::Texture,
    chroma: wgpu::Texture,
    uniform: wgpu::Buffer,
    placed: wgpu::Buffer,
    marks: wgpu::Buffer,
    picture: wgpu::Texture,
    spare: [wgpu::Texture; 2],
    compose: wgpu::RenderPipeline,
    compose_group: wgpu::BindGroup,
    mark: wgpu::RenderPipeline,
    mark_group: wgpu::BindGroup,
    label: wgpu::RenderPipeline,
    /// The letters last drawn, which the next frame mostly draws again.
    letters: Mutex<Option<(Arc<Picture>, wgpu::BindGroup)>>,
    cover: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    sharpen: wgpu::RenderPipeline,
    to_luma: wgpu::ComputePipeline,
    to_chroma: wgpu::ComputePipeline,
    nv12: wgpu::Buffer,
    nv12_size: wgpu::Buffer,
    sampler: wgpu::Sampler,
    stride: u32,
}

impl Painter {
    pub fn new(gpu: &Gpu, look: &Look, source: (u32, u32), color: ColorSpace) -> Result<Self> {
        let device = &gpu.device;
        let limit = device.limits().max_texture_dimension_2d;
        let largest = [look.width, look.height, source.0, source.1]
            .into_iter()
            .max()
            .unwrap_or(0);
        if largest > limit {
            return Err(anyhow!(
                "{largest} pixels is more than this GPU's limit of {limit}"
            ));
        }
        let shader = device.create_shader_module(wgpu::include_wgsl!("shaders/scene.wgsl"));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let texture = |label, size: (u32, u32), format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent(size.0, size.1, 1),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let upload = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let half = (source.0.div_ceil(2), source.1.div_ceil(2));
        let luma = texture("luma", source, wgpu::TextureFormat::R8Unorm, upload);
        let chroma = texture("chroma", half, wgpu::TextureFormat::Rg8Unorm, upload);
        let drawn = wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC;
        let canvas = |label| texture(label, (look.width, look.height), FORMAT, drawn);

        let pipeline =
            |label, vertex, fragment, blend, buffers: &[Option<wgpu::VertexBufferLayout>]| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: None,
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some(vertex),
                        compilation_options: Default::default(),
                        buffers,
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: if vertex == "full" {
                            wgpu::PrimitiveTopology::TriangleList
                        } else {
                            wgpu::PrimitiveTopology::TriangleStrip
                        },
                        ..Default::default()
                    },
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(fragment),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: FORMAT,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
        let compute = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4];
        let mark_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<Mark>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &attributes,
        };
        let label_attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x2
        ];
        let label_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<Label>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &label_attributes,
        };
        let compose = pipeline("compose", "full", "compose", None, &[]);
        let mark = pipeline(
            "mark",
            "mark",
            "mark_pixel",
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            &[Some(mark_layout)],
        );

        let wallpaper = wallpaper(gpu, &look.background)?;
        let cursors = cursor_images(gpu)?;
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("look"),
            size: size_of::<LookUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let placed = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("placed"),
            size: size_of::<[[f32; 4]; 4]>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let compose_group = group(
            device,
            &compose.get_bind_group_layout(0),
            &[
                uniform.as_entire_binding(),
                wgpu::BindingResource::Sampler(&sampler),
                wgpu::BindingResource::TextureView(&luma.create_view(&Default::default())),
                wgpu::BindingResource::TextureView(&chroma.create_view(&Default::default())),
                wgpu::BindingResource::TextureView(&wallpaper.create_view(&Default::default())),
            ],
        );
        let mark_group = group(
            device,
            &mark.get_bind_group_layout(0),
            &[
                placed.as_entire_binding(),
                wgpu::BindingResource::Sampler(&sampler),
                wgpu::BindingResource::TextureView(&cursors.create_view(
                    &wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2Array),
                        ..Default::default()
                    },
                )),
            ],
        );
        let stride = look.width.next_multiple_of(4);
        Ok(Self {
            marks: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("marks"),
                size: MAX_MARKS * size_of::<Mark>() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            nv12: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("nv12"),
                size: u64::from(stride * look.height * 3 / 2),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            nv12_size: uniform_buffer(device, &[look.width, look.height, stride, 0]),
            picture: canvas("picture"),
            spare: [canvas("spare 1"), canvas("spare 2")],
            label: pipeline(
                "label",
                "label",
                "label_pixel",
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                &[Some(label_layout)],
            ),
            letters: Mutex::new(None),
            cover: pipeline(
                "cover",
                "cover_corner",
                "cover_pixel",
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                &[],
            ),
            blur: pipeline("blur", "full", "blur", None, &[]),
            sharpen: pipeline("sharpen", "full", "sharpen", None, &[]),
            to_luma: compute("to_luma"),
            to_chroma: compute("to_chroma"),
            base: base_uniform(look, source, color),
            gpu: gpu.clone(),
            look: look.clone(),
            source,
            luma,
            chroma,
            uniform,
            placed,
            compose,
            compose_group,
            mark,
            mark_group,
            sampler,
            stride,
        })
    }

    /// A buffer for one finished frame. Several let the GPU work ahead of the encoder.
    pub fn slot(&self) -> Slot {
        Slot {
            buffer: self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("slot"),
                size: self.nv12.size(),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
        }
    }

    /// Draws a frame and converts it to NV12 in `slot`. `video` is the recording's frame, NV12.
    pub fn draw(&self, frame: &Frame, video: Option<&[u8]>, slot: &Slot) -> Result<()> {
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let picture = self.paint(&mut encoder, frame, video)?;
        let view = picture.create_view(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            for pipeline in [&self.to_luma, &self.to_chroma] {
                let group = group(
                    &self.gpu.device,
                    &pipeline.get_bind_group_layout(0),
                    &[
                        self.nv12_size.as_entire_binding(),
                        wgpu::BindingResource::TextureView(&view),
                        self.nv12.as_entire_binding(),
                    ],
                );
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups(
                    (self.stride / 4).div_ceil(8),
                    self.look.height.div_ceil(8),
                    1,
                );
            }
        }
        encoder.copy_buffer_to_buffer(&self.nv12, 0, &slot.buffer, 0, Some(self.nv12.size()));
        self.gpu.queue.submit([encoder.finish()]);
        Ok(())
    }

    /// Waits for `slot` and hands its frame to `use_frame`, in pieces without padding.
    pub fn read(
        &self,
        slot: &Slot,
        mut use_frame: impl FnMut(&[u8]) -> std::io::Result<()>,
    ) -> Result<()> {
        map(&self.gpu.device, &slot.buffer)?;
        {
            let bytes = slot
                .buffer
                .get_mapped_range(..)
                .map_err(|e| anyhow!("{e:?}"))?;
            if self.stride == self.look.width {
                use_frame(&bytes)?;
            } else {
                for row in bytes.chunks_exact(self.stride as usize) {
                    use_frame(&row[..self.look.width as usize])?;
                }
            }
        }
        slot.buffer.unmap();
        Ok(())
    }

    /// Draws a frame and reads it back as RGBA.
    pub fn still(&self, frame: &Frame, video: Option<&[u8]>) -> Result<Vec<u8>> {
        let (width, height) = (self.look.width, self.look.height);
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("still"),
            size: u64::from(stride * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let picture = self.paint(&mut encoder, frame, video)?;
        encoder.copy_texture_to_buffer(
            picture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            extent(width, height, 1),
        );
        self.gpu.queue.submit([encoder.finish()]);
        map(&self.gpu.device, &buffer)?;
        let bytes = buffer.get_mapped_range(..).map_err(|e| anyhow!("{e:?}"))?;
        Ok(bytes
            .chunks_exact(stride as usize)
            .flat_map(|row| &row[..width as usize * 4])
            .copied()
            .collect())
    }

    /// Records the passes of a frame and says which texture ends up with it.
    fn paint(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        video: Option<&[u8]>,
    ) -> Result<&wgpu::Texture> {
        let shown = frame.source.is_some() && video.is_some();
        if let Some(video) = video.filter(|_| shown) {
            self.upload(video)?;
        }
        let mut look = self.base;
        let camera = frame.camera;
        let zoom = [
            [camera.scale, 0.0, camera.offset.0],
            [0.0, camera.scale, camera.offset.1],
            [0.0, 0.0, 1.0],
        ];
        // Flat on its edge it cannot be seen, so there is nothing to go back to.
        let back = moves::inverse(&moves::multiply(&frame.place, &zoom));
        look.camera[0] = back.map_or(0.0, |_| frame.opacity as f32);
        look.back = rows(&back.unwrap_or(moves::IDENTITY));
        let canvas = [
            self.look.width as f32,
            self.look.height as f32,
            frame.opacity as f32,
            0.0,
        ];
        let place = rows(&frame.place);
        self.gpu.queue.write_buffer(
            &self.placed,
            0,
            bytemuck::cast_slice(&[canvas, place[0], place[1], place[2]]),
        );
        look.canvas[2] = f32::from(shown);
        self.gpu
            .queue
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&look));

        let picture = self.picture.create_view(&Default::default());
        let spare = [0, 1].map(|at: usize| self.spare[at].create_view(&Default::default()));
        let device = &self.gpu.device;
        pass(encoder, &picture, true, |pass| {
            pass.set_pipeline(&self.compose);
            pass.set_bind_group(0, &self.compose_group, &[]);
            pass.draw(0..3, 0..1);
        });

        let over_all = |encoder: &mut wgpu::CommandEncoder,
                        pipeline: &wgpu::RenderPipeline,
                        from: &wgpu::TextureView,
                        to: &wgpu::TextureView,
                        values: [f32; 4]| {
            let group = group(
                device,
                &pipeline.get_bind_group_layout(0),
                &[
                    uniform_buffer(device, &values).as_entire_binding(),
                    wgpu::BindingResource::TextureView(from),
                ],
            );
            pass(encoder, to, true, |pass| {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.draw(0..3, 0..1);
            });
        };

        let sigma = frame
            .covers
            .iter()
            .filter(|cover| cover.color.is_none())
            .map(|cover| cover.sigma)
            .fold(0.0, f64::max) as f32;
        if sigma > 0.0 {
            // What masks blur is the picture without the cursor, so it cannot give away a place.
            over_all(
                encoder,
                &self.blur,
                &picture,
                &spare[0],
                [1.0, 0.0, sigma, 0.0],
            );
            over_all(
                encoder,
                &self.blur,
                &spare[0],
                &spare[1],
                [0.0, 1.0, sigma, 0.0],
            );
        }

        let marks = marks(frame);
        if !marks.is_empty() {
            self.gpu
                .queue
                .write_buffer(&self.marks, 0, bytemuck::cast_slice(&marks));
            pass(encoder, &picture, false, |pass| {
                pass.set_pipeline(&self.mark);
                pass.set_bind_group(0, &self.mark_group, &[]);
                pass.set_vertex_buffer(0, self.marks.slice(..));
                pass.draw(0..4, 0..marks.len() as u32);
            });
        }

        for cover in &frame.covers {
            let color = cover.color.map_or([0.0; 4], |[r, g, b]| [r, g, b, 1.0]);
            let area = cover.area;
            let values: [[f32; 4]; 6] = [
                [
                    area.x as f32,
                    area.y as f32,
                    area.width as f32,
                    area.height as f32,
                ],
                color,
                canvas,
                place[0],
                place[1],
                place[2],
            ];
            let group = group(
                device,
                &self.cover.get_bind_group_layout(0),
                &[
                    uniform_buffer(device, &values).as_entire_binding(),
                    wgpu::BindingResource::Sampler(&self.sampler),
                    wgpu::BindingResource::TextureView(&spare[1]),
                ],
            );
            pass(encoder, &picture, false, |pass| {
                pass.set_pipeline(&self.cover);
                pass.set_bind_group(0, &group, &[]);
                pass.draw(0..4, 0..1);
            });
        }

        if frame.sharpen > 0.001 {
            let strength = [0.0, 0.0, frame.sharpen as f32, 0.0];
            over_all(encoder, &self.sharpen, &picture, &spare[0], strength);
            self.caption(encoder, frame, &spare[0]);
            return Ok(&self.spare[0]);
        }
        self.caption(encoder, frame, &picture);
        Ok(&self.picture)
    }

    /// Draws the caption over the finished picture.
    fn caption(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        picture: &wgpu::TextureView,
    ) {
        let Some(shown) = &frame.caption else {
            return;
        };
        let letters = &shown.picture;
        let device = &self.gpu.device;
        let mut held = self.letters.lock().unwrap_or_else(PoisonError::into_inner);
        if held.as_ref().is_none_or(|(drawn, _)| drawn != letters) {
            let texture = device.create_texture_with_data(
                &self.gpu.queue,
                &wgpu::TextureDescriptor {
                    label: Some("letters"),
                    size: extent(letters.width, letters.height, 1),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: FORMAT,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &letters.pixels,
            );
            let group = group(
                device,
                &self.label.get_bind_group_layout(0),
                &[
                    self.placed.as_entire_binding(),
                    wgpu::BindingResource::Sampler(&self.sampler),
                    wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
                ],
            );
            *held = Some((Arc::clone(letters), group));
        }
        let Some((_, group)) = held.as_ref() else {
            return;
        };
        let labels = labels(shown);
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("labels"),
            contents: bytemuck::cast_slice(&labels),
            usage: wgpu::BufferUsages::VERTEX,
        });
        pass(encoder, picture, false, |pass| {
            pass.set_pipeline(&self.label);
            pass.set_bind_group(0, group, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..4, 0..labels.len() as u32);
        });
    }

    fn upload(&self, video: &[u8]) -> Result<()> {
        let (width, height) = self.source;
        let (half_w, half_h) = (width.div_ceil(2), height.div_ceil(2));
        let luma = (width * height) as usize;
        if video.len() != luma + (half_w * half_h * 2) as usize {
            return Err(anyhow!("a video frame has the wrong size"));
        }
        for (texture, bytes, row, size) in [
            (&self.luma, &video[..luma], width, (width, height)),
            (&self.chroma, &video[luma..], half_w * 2, (half_w, half_h)),
        ] {
            self.gpu.queue.write_texture(
                texture.as_image_copy(),
                bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
                extent(size.0, size.1, 1),
            );
        }
        Ok(())
    }
}

/// The pill, then each word in its color.
fn labels(shown: &Shown) -> Vec<Label> {
    let picture = &shown.picture;
    let pill = picture.pill.map(|pill| {
        let area = pill.area;
        Label {
            area: [area.x, area.y, area.width, area.height].map(|v| v as f32),
            uv: [0.0; 4],
            color: pill.color,
            corner: [pill.radius as f32, 0.0],
        }
    });
    let words = picture.words.iter().zip(&shown.colors);
    let words = words.map(|((from, to), color)| {
        let (from, to) = (*from as f32, (*to as f32).min(picture.width as f32));
        let width = picture.width as f32;
        Label {
            area: [
                picture.x as f32 + from,
                picture.y as f32,
                to - from,
                picture.height as f32,
            ],
            uv: [from / width, 0.0, (to - from) / width, 1.0],
            color: *color,
            corner: [0.0, 1.0],
        }
    });
    pill.into_iter().chain(words).collect()
}

/// A matrix as a shader has it.
fn rows(matrix: &Matrix) -> [[f32; 4]; 3] {
    matrix.map(|[a, b, c]| [a as f32, b as f32, c as f32, 0.0])
}

fn marks(frame: &Frame) -> Vec<Mark> {
    let rings = frame.rings.iter().map(|ring| Mark {
        at: [ring.at.0 as f32, ring.at.1 as f32],
        size: [ring.radius as f32, ring.width as f32],
        look: [ring.alpha as f32, -1.0, 0.0, 0.0],
    });
    let sprites = frame.sprites.iter().map(|sprite| {
        let layer = CURSORS
            .iter()
            .position(|image| image.0 == sprite.shape)
            .unwrap_or(0);
        let hotspot = CURSORS[layer].2;
        Mark {
            at: [sprite.at.0 as f32, sprite.at.1 as f32],
            size: [sprite.size as f32, sprite.rotation as f32],
            look: [
                sprite.alpha as f32,
                layer as f32,
                hotspot.0 / 32.0,
                hotspot.1 / 32.0,
            ],
        }
    });
    // The trail is under the rings, the cursor itself over them.
    let trail = frame
        .sprites
        .iter()
        .filter(|sprite| sprite.alpha < 0.18)
        .count();
    let sprites: Vec<_> = sprites.collect();
    let mut all: Vec<_> = sprites[..trail.min(sprites.len())].to_vec();
    all.extend(rings);
    all.extend_from_slice(&sprites[trail.min(sprites.len())..]);
    all.truncate(MAX_MARKS as usize);
    all
}

fn base_uniform(look: &Look, source: (u32, u32), color: ColorSpace) -> LookUniform {
    let g = look.geometry;
    let mut uniform = LookUniform::zeroed();
    uniform.media = [g.media.x, g.media.y, g.media.width, g.media.height].map(|v| v as f32);
    // The crop is in the recording scaled to the canvas; as fractions it is the same.
    let scaled = (g.crop.width, g.crop.height);
    let total = look.scaled_source;
    uniform.crop = [
        g.crop.x / total.0,
        g.crop.y / total.1,
        scaled.0 / total.0,
        scaled.1 / total.1,
    ]
    .map(|v| v as f32);
    let shown = f64::from(source.0) * scaled.0 / total.0;
    uniform.camera = [1.0, 0.0, 0.0, (shown / g.media.width.max(1.0)) as f32];
    uniform.shadow = [
        look.shadow_sigma,
        look.shadow_offset,
        look.shadow_opacity,
        look.radius,
    ]
    .map(|v| v as f32);
    uniform.canvas = [look.width as f32, look.height as f32, 1.0, 0.0];
    match &look.background {
        Background::Solid([r, g, b]) => uniform.stops[0] = [*r, *g, *b, 0.0],
        Background::Gradient { angle, stops } => {
            uniform.canvas[3] = 1.0;
            let angle = angle.to_radians();
            let half = f64::from(look.width).hypot(f64::from(look.height)) / 2.0;
            uniform.gradient = [
                angle.cos() as f32,
                angle.sin() as f32,
                half as f32,
                stops.len().min(4) as f32,
            ];
            for (slot, (at, [r, g, b])) in uniform.stops.iter_mut().zip(stops) {
                *slot = [*r, *g, *b, *at];
            }
        }
        Background::Wallpaper(_) => uniform.canvas[3] = 2.0,
    }
    // YUV to RGB, for BT.709 or BT.601.
    let (kr, kb) = if color.hd {
        (0.2126, 0.0722)
    } else {
        (0.299, 0.114)
    };
    let kg = 1.0 - kr - kb;
    let (y, c, black) = if color.full_range {
        (1.0, 1.0, 0.0)
    } else {
        (255.0 / 219.0, 255.0 / 224.0, 16.0 / 255.0)
    };
    let red: f32 = 2.0 * (1.0 - kr) * c;
    let blue: f32 = 2.0 * (1.0 - kb) * c;
    uniform.yuv = [
        [y, 0.0, red, 0.0],
        [y, -blue * kb / kg, -red * kr / kg, 0.0],
        [y, blue, 0.0, 0.0],
    ];
    uniform.yuv_offset = [black, 128.0 / 255.0, 128.0 / 255.0, 0.0];
    uniform
}

fn extent(width: u32, height: u32, depth_or_array_layers: u32) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers,
    }
}

fn uniform_buffer<T: Pod>(device: &wgpu::Device, values: &[T]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(values),
        usage: wgpu::BufferUsages::UNIFORM,
    })
}

fn group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resources: &[wgpu::BindingResource],
) -> wgpu::BindGroup {
    let entries: Vec<_> = resources
        .iter()
        .enumerate()
        .map(|(at, resource)| wgpu::BindGroupEntry {
            binding: at as u32,
            resource: resource.clone(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &entries,
    })
}

fn pass(
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    clear: bool,
    record: impl FnOnce(&mut wgpu::RenderPass),
) {
    let load = if clear {
        wgpu::LoadOp::Clear(wgpu::Color::BLACK)
    } else {
        wgpu::LoadOp::Load
    };
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    record(&mut pass);
}

fn map(device: &wgpu::Device, buffer: &wgpu::Buffer) -> Result<()> {
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .context("the GPU stopped answering")?;
    receiver
        .recv()?
        .context("a frame could not be read from the GPU")
}

/// One texture the shader can always bind: the wallpaper, or a single pixel.
fn wallpaper(gpu: &Gpu, background: &Background) -> Result<wgpu::Texture> {
    let (size, pixels) = match background {
        Background::Wallpaper(index) => {
            let image = image::load_from_memory_with_format(
                WALLPAPERS[*index % WALLPAPERS.len()],
                image::ImageFormat::WebP,
            )?
            .to_rgba8();
            (image.dimensions(), image.into_raw())
        }
        _ => ((1, 1), vec![0, 0, 0, 255]),
    };
    Ok(gpu.device.create_texture_with_data(
        &gpu.queue,
        &wgpu::TextureDescriptor {
            label: Some("wallpaper"),
            size: extent(size.0, size.1, 1),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &pixels,
    ))
}

/// The cursor images as a texture array, each size drawn from the SVG.
fn cursor_images(gpu: &Gpu) -> Result<wgpu::Texture> {
    let mut pixels = Vec::new();
    for (_, svg, _) in CURSORS {
        let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default())?;
        for size in CURSOR_SIZES {
            let mut map = resvg::tiny_skia::Pixmap::new(size, size).context("empty cursor")?;
            let scale = size as f32 / tree.size().width();
            let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
            resvg::render(&tree, transform, &mut map.as_mut());
            pixels.extend_from_slice(map.data());
        }
    }
    Ok(gpu.device.create_texture_with_data(
        &gpu.queue,
        &wgpu::TextureDescriptor {
            label: Some("cursors"),
            size: extent(CURSOR_SIZES[0], CURSOR_SIZES[0], CURSORS.len() as u32),
            mip_level_count: CURSOR_SIZES.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &pixels,
    ))
}
