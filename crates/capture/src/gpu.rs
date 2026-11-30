//! The GPU: images it shares with the compositor, and their conversion to what encoders take.

use std::os::fd::{FromRawFd, OwnedFd};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use ash::vk;
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

/// DRM's names for pixel formats, four letters each.
const fn fourcc(name: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*name)
}

/// A pixel format the compositor may ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelFormat {
    pub texture: wgpu::TextureFormat,
    vulkan: vk::Format,
    /// The GPU has no name for this one, only for the same with red and blue exchanged.
    pub swapped: bool,
}

impl PixelFormat {
    pub fn of_fourcc(code: u32) -> Option<Self> {
        let names: [(&[&[u8; 4]], _, _, bool); 4] = [
            (
                &[b"XR24", b"AR24"],
                wgpu::TextureFormat::Bgra8Unorm,
                vk::Format::B8G8R8A8_UNORM,
                false,
            ),
            (
                &[b"XB24", b"AB24"],
                wgpu::TextureFormat::Rgba8Unorm,
                vk::Format::R8G8B8A8_UNORM,
                false,
            ),
            (
                &[b"XB30", b"AB30"],
                wgpu::TextureFormat::Rgb10a2Unorm,
                vk::Format::A2B10G10R10_UNORM_PACK32,
                false,
            ),
            (
                &[b"XR30", b"AR30"],
                wgpu::TextureFormat::Rgb10a2Unorm,
                vk::Format::A2B10G10R10_UNORM_PACK32,
                true,
            ),
        ];
        names
            .into_iter()
            .find(|(codes, ..)| codes.iter().any(|name| fourcc(name) == code))
            .map(|(_, texture, vulkan, swapped)| Self {
                texture,
                vulkan,
                swapped,
            })
    }

    /// wl_shm numbers its first two formats its own way.
    pub fn of_shm(code: u32) -> Option<Self> {
        match code {
            0 => Self::of_fourcc(fourcc(b"AR24")),
            1 => Self::of_fourcc(fourcc(b"XR24")),
            code => Self::of_fourcc(code),
        }
    }
}

#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub name: String,
    /// Whether images can be shared with the compositor.
    pub shares: bool,
}

impl Gpu {
    pub fn open() -> Result<Self> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .context("no GPU with Vulkan was found")?;
        let sharing = wgpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF
            | wgpu::Features::VULKAN_EXTERNAL_MEMORY_FD;
        let shares = adapter.features().contains(sharing);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("screenforge capture"),
            required_features: if shares {
                sharing
            } else {
                wgpu::Features::empty()
            },
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .context("the GPU could not be opened")?;
        Ok(Self {
            device,
            queue,
            name: adapter.get_info().name,
            shares,
        })
    }
}

/// An image the compositor draws into and this program reads, without leaving the GPU.
pub struct SharedImage {
    pub texture: wgpu::Texture,
    pub fd: OwnedFd,
    pub modifier: u64,
    pub stride: u32,
    pub offset: u32,
}

impl SharedImage {
    /// Makes one in one of the `accepted` layouts, which the compositor named.
    pub fn new(
        gpu: &Gpu,
        format: PixelFormat,
        (width, height): (u32, u32),
        accepted: &[u64],
    ) -> Result<Self> {
        if !gpu.shares {
            bail!("this GPU's driver shares no images");
        }
        let descriptor = wgpu::TextureDescriptor {
            label: Some("shared"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: format.texture,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        };
        // SAFETY: the raw handles below come from this device and are used only while it lives:
        // the texture made of them holds it. Every structure given to Vulkan outlives its call,
        // and what is made is freed on every path that does not hand it to the texture.
        unsafe {
            let hal = gpu
                .device
                .as_hal::<wgpu::hal::api::Vulkan>()
                .context("the GPU is not driven with Vulkan")?;
            let raw = hal.raw_device();
            let instance = hal.shared_instance().raw_instance();
            let physical = hal.raw_physical_device();

            let modifiers = usable_modifiers(instance, physical, format.vulkan, accepted);
            if modifiers.is_empty() {
                bail!("the compositor and the GPU share no image layout");
            }
            let mut external = vk::ExternalMemoryImageCreateInfo::default()
                .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
            let mut list = vk::ImageDrmFormatModifierListCreateInfoEXT::default()
                .drm_format_modifiers(&modifiers);
            let image = raw.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format.vulkan)
                    .extent(vk::Extent3D {
                        width,
                        height,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
                    .usage(
                        vk::ImageUsageFlags::COLOR_ATTACHMENT
                            | vk::ImageUsageFlags::SAMPLED
                            | vk::ImageUsageFlags::TRANSFER_SRC,
                    )
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED)
                    .push_next(&mut external)
                    .push_next(&mut list),
                None,
            )?;
            let free_image = |error: anyhow::Error| {
                raw.destroy_image(image, None);
                error
            };

            let needs = raw.get_image_memory_requirements(image);
            let kinds = instance.get_physical_device_memory_properties(physical);
            let kind = kinds
                .memory_types_as_slice()
                .iter()
                .enumerate()
                .filter(|(at, _)| needs.memory_type_bits & (1 << at) != 0)
                .max_by_key(|(_, kind)| {
                    kind.property_flags
                        .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
                })
                .map(|(at, _)| at as u32)
                .context("the GPU has no memory for shared images")
                .map_err(free_image)?;
            let mut exported = vk::ExportMemoryAllocateInfo::default()
                .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
            let memory = raw
                .allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(needs.size)
                        .memory_type_index(kind)
                        .push_next(&mut exported)
                        .push_next(&mut dedicated),
                    None,
                )
                .map_err(|error| free_image(error.into()))?;
            let free = |error: vk::Result| {
                raw.free_memory(memory, None);
                free_image(error.into())
            };
            raw.bind_image_memory(image, memory, 0).map_err(free)?;

            let fd = ash::khr::external_memory_fd::Device::new(instance, raw)
                .get_memory_fd(
                    &vk::MemoryGetFdInfoKHR::default()
                        .memory(memory)
                        .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT),
                )
                .map_err(free)?;
            let fd = OwnedFd::from_raw_fd(fd);
            let mut chosen = vk::ImageDrmFormatModifierPropertiesEXT::default();
            ash::ext::image_drm_format_modifier::Device::new(instance, raw)
                .get_image_drm_format_modifier_properties(image, &mut chosen)
                .map_err(free)?;
            let layout = raw.get_image_subresource_layout(
                image,
                vk::ImageSubresource::default()
                    .aspect_mask(vk::ImageAspectFlags::MEMORY_PLANE_0_EXT),
            );

            let hal_texture = hal.texture_from_raw(
                image,
                &wgpu::hal::TextureDescriptor {
                    label: descriptor.label,
                    size: descriptor.size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: descriptor.dimension,
                    format: descriptor.format,
                    usage: wgpu::TextureUses::RESOURCE | wgpu::TextureUses::COPY_SRC,
                    memory_flags: wgpu::hal::MemoryFlags::empty(),
                    view_formats: Vec::new(),
                },
                None,
                wgpu::hal::vulkan::TextureMemory::Dedicated(memory),
            );
            let texture = gpu
                .device
                .create_texture_from_hal::<wgpu::hal::api::Vulkan>(
                    hal_texture,
                    &descriptor,
                    wgpu::TextureUses::UNINITIALIZED,
                );
            Ok(Self {
                texture,
                fd,
                modifier: chosen.drm_format_modifier,
                stride: u32::try_from(layout.row_pitch)?,
                offset: u32::try_from(layout.offset)?,
            })
        }
    }
}

/// The layouts of `accepted` that the GPU can share, read and have drawn into.
///
/// # Safety
///
/// `physical` must be one of `instance`'s.
unsafe fn usable_modifiers(
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
    format: vk::Format,
    accepted: &[u64],
) -> Vec<u64> {
    let mut list = vk::DrmFormatModifierPropertiesListEXT::default();
    let mut properties = vk::FormatProperties2::default().push_next(&mut list);
    // SAFETY: the caller's promise; the structures are valid, and the second call has room for
    // as many as the first one counted.
    let known = unsafe {
        instance.get_physical_device_format_properties2(physical, format, &mut properties);
        let count = list.drm_format_modifier_count as usize;
        let mut known = vec![vk::DrmFormatModifierPropertiesEXT::default(); count];
        let mut list = vk::DrmFormatModifierPropertiesListEXT::default()
            .drm_format_modifier_properties(&mut known);
        let mut properties = vk::FormatProperties2::default().push_next(&mut list);
        instance.get_physical_device_format_properties2(physical, format, &mut properties);
        known
    };
    let needed = vk::FormatFeatureFlags::SAMPLED_IMAGE | vk::FormatFeatureFlags::COLOR_ATTACHMENT;
    known
        .iter()
        .filter(|layout| {
            // Layouts in several planes are compressed ones, which need more care to share.
            layout.drm_format_modifier_plane_count == 1
                && layout.drm_format_modifier_tiling_features.contains(needed)
                && accepted.contains(&layout.drm_format_modifier)
        })
        .map(|layout| layout.drm_format_modifier)
        .collect()
}

/// What part of a picture goes where in the output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// As fractions of the picture.
    pub part: [f32; 4],
    /// In the output's pixels.
    pub place: [f32; 4],
}

impl Fit {
    /// All of a picture of `source` pixels, as large as it fits in `output`, in its middle.
    pub fn whole(source: (u32, u32), output: (u32, u32)) -> Self {
        Self::of([0.0, 0.0, 1.0, 1.0], source, output)
    }

    /// The `part` of it.
    pub fn of(part: [f32; 4], source: (u32, u32), output: (u32, u32)) -> Self {
        let (width, height) = (
            (source.0 as f32 * part[2]).max(1.0),
            (source.1 as f32 * part[3]).max(1.0),
        );
        let (across, down) = (output.0 as f32, output.1 as f32);
        let scale = (across / width).min(down / height);
        // A pixel of rounding is not worth scaling the picture for.
        let side = |length: f32, room: f32| {
            let fitted = length * scale;
            if room - fitted < 2.0 {
                room
            } else {
                fitted.round()
            }
        };
        let size = (side(width, across), side(height, down));
        Self {
            part,
            place: [
                ((across - size.0) / 2.0).floor(),
                ((down - size.1) / 2.0).floor(),
                size.0,
                size.1,
            ],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Plan {
    size: [u32; 2],
    stride: u32,
    swap: u32,
    place: [f32; 4],
    part: [f32; 4],
    upside_down: u32,
    pad: [u32; 7],
}

/// A picture to convert.
pub struct Source<'a> {
    pub texture: &'a wgpu::Texture,
    pub format: PixelFormat,
    pub upside_down: bool,
    pub fit: Fit,
}

/// A converted picture on its way out of the GPU.
pub struct Slot {
    buffer: wgpu::Buffer,
}

/// Turns pictures into NV12.
#[derive(Clone)]
pub struct Converter {
    inner: Arc<Inner>,
}

struct Inner {
    gpu: Gpu,
    size: (u32, u32),
    stride: u32,
    sampler: wgpu::Sampler,
    to_luma: wgpu::ComputePipeline,
    to_chroma: wgpu::ComputePipeline,
    bytes: wgpu::Buffer,
}

impl Converter {
    /// For pictures of `size`, whose sides must be even.
    pub fn new(gpu: &Gpu, size: (u32, u32)) -> Result<Self> {
        if size.0 < 2 || size.1 < 2 || !size.0.is_multiple_of(2) || !size.1.is_multiple_of(2) {
            bail!("{} by {} is not a size video can have", size.0, size.1);
        }
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::include_wgsl!("shaders/nv12.wgsl"));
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
        let stride = size.0.next_multiple_of(4);
        Ok(Self {
            inner: Arc::new(Inner {
                size,
                stride,
                sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    ..Default::default()
                }),
                to_luma: compute("to_luma"),
                to_chroma: compute("to_chroma"),
                bytes: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("nv12"),
                    size: u64::from(stride) * u64::from(size.1) * 3 / 2,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                }),
                gpu: gpu.clone(),
            }),
        })
    }

    pub fn size(&self) -> (u32, u32) {
        self.inner.size
    }

    pub fn slot(&self) -> Slot {
        Slot {
            buffer: self
                .inner
                .gpu
                .device
                .create_buffer(&wgpu::BufferDescriptor {
                    label: Some("slot"),
                    size: self.inner.bytes.size(),
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
        }
    }

    /// Starts converting into `slot`. What is returned is done once the source may change.
    pub fn convert(&self, source: &Source, slot: &Slot) -> wgpu::SubmissionIndex {
        let Inner {
            gpu,
            size,
            stride,
            sampler,
            to_luma,
            to_chroma,
            bytes,
        } = &*self.inner;
        let device = &gpu.device;
        let plan = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::bytes_of(&Plan {
                size: [size.0, size.1],
                stride: *stride,
                swap: u32::from(source.format.swapped),
                place: source.fit.place,
                part: source.fit.part,
                upside_down: u32::from(source.upside_down),
                pad: [0; 7],
            }),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let view = source.texture.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            for pipeline in [to_luma, to_chroma] {
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: plan.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: bytes.as_entire_binding(),
                        },
                    ],
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups((stride / 4).div_ceil(8), size.1.div_ceil(8), 1);
            }
        }
        encoder.copy_buffer_to_buffer(bytes, 0, &slot.buffer, 0, Some(bytes.size()));
        gpu.queue.submit([encoder.finish()])
    }

    /// Waits for the GPU to be done with a conversion.
    pub fn wait(&self, done: wgpu::SubmissionIndex) -> Result<()> {
        self.inner
            .gpu
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(done),
                timeout: None,
            })
            .context("the GPU stopped answering")?;
        Ok(())
    }

    /// Waits for `slot` and copies its picture out, without padding.
    pub fn read(&self, slot: &Slot, into: &mut Vec<u8>) -> Result<()> {
        let device = &self.inner.gpu.device;
        let (sender, receiver) = std::sync::mpsc::channel();
        slot.buffer
            .map_async(wgpu::MapMode::Read, .., move |result| {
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
            .context("a picture could not be read from the GPU")?;
        into.clear();
        {
            let bytes = slot
                .buffer
                .get_mapped_range(..)
                .map_err(|error| anyhow!("{error:?}"))?;
            let (width, stride) = (self.inner.size.0 as usize, self.inner.stride as usize);
            if width == stride {
                into.extend_from_slice(&bytes);
            } else {
                for row in bytes.chunks_exact(stride) {
                    into.extend_from_slice(&row[..width]);
                }
            }
        }
        slot.buffer.unmap();
        Ok(())
    }
}

/// Reads a whole picture as RGBA.
pub fn read_rgba(gpu: &Gpu, source: &Source) -> Result<Vec<u8>> {
    let size = source.texture.size();
    let stride = (size.width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("still"),
        size: u64::from(stride) * u64::from(size.height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        source.texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
        },
        size,
    );
    gpu.queue.submit([encoder.finish()]);
    buffer.map_async(wgpu::MapMode::Read, .., |_| {});
    gpu.device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .context("the GPU stopped answering")?;
    let bytes = buffer
        .get_mapped_range(..)
        .map_err(|error| anyhow!("{error:?}"))?;
    Ok(upright(
        &bytes,
        stride as usize,
        size.width as usize * 4,
        source.format,
        source.upside_down,
    ))
}

/// Rows of pixels as RGBA, from the top.
fn upright(
    bytes: &[u8],
    stride: usize,
    row: usize,
    format: PixelFormat,
    upside_down: bool,
) -> Vec<u8> {
    let mut rows: Vec<_> = bytes.chunks(stride).map(|padded| &padded[..row]).collect();
    if upside_down {
        rows.reverse();
    }
    rows.into_iter()
        .flat_map(|row| row.as_chunks().0)
        .flat_map(|pixel| rgba(*pixel, format))
        .collect()
}

fn rgba([a, b, c, d]: [u8; 4], format: PixelFormat) -> [u8; 4] {
    let [r, g, b] = match format.texture {
        wgpu::TextureFormat::Bgra8Unorm => [c, b, a],
        wgpu::TextureFormat::Rgb10a2Unorm => {
            let word = u32::from_le_bytes([a, b, c, d]);
            [0, 10, 20].map(|shift| ((word >> shift & 1023) * 255 / 1023) as u8)
        }
        _ => [a, b, c],
    };
    if format.swapped {
        [b, g, r, 255]
    } else {
        [r, g, b, 255]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_are_known_by_either_name() {
        assert_eq!(PixelFormat::of_shm(1), PixelFormat::of_fourcc(0x3432_5258));
        assert_eq!(
            PixelFormat::of_fourcc(fourcc(b"XB30")).unwrap().texture,
            wgpu::TextureFormat::Rgb10a2Unorm
        );
        assert!(PixelFormat::of_fourcc(fourcc(b"XR30")).unwrap().swapped);
        assert!(PixelFormat::of_fourcc(fourcc(b"NV12")).is_none());
    }

    #[test]
    fn pixels_come_out_as_rgba() {
        let bgrx = PixelFormat::of_fourcc(fourcc(b"XR24")).unwrap();
        assert_eq!(rgba([1, 2, 3, 0], bgrx), [3, 2, 1, 255]);
        let deep = PixelFormat::of_fourcc(fourcc(b"XB30")).unwrap();
        let word = 1023_u32 | 512 << 10;
        assert_eq!(rgba(word.to_le_bytes(), deep), [255, 127, 0, 255]);
        let other = PixelFormat::of_fourcc(fourcc(b"XR30")).unwrap();
        assert_eq!(rgba(word.to_le_bytes(), other), [0, 127, 255, 255]);
    }

    #[test]
    fn a_picture_fits_in_the_middle() {
        let fit = Fit::whole((1920, 1080), (1920, 1080));
        assert_eq!(fit.place, [0.0, 0.0, 1920.0, 1080.0]);
        // An odd side is not scaled for the pixel it loses.
        let fit = Fit::whole((1921, 1081), (1920, 1080));
        assert_eq!(fit.place, [0.0, 0.0, 1920.0, 1080.0]);
        let fit = Fit::whole((1080, 1080), (1920, 1080));
        assert_eq!(fit.place, [420.0, 0.0, 1080.0, 1080.0]);
        let fit = Fit::of([0.5, 0.0, 0.5, 1.0], (1920, 1080), (960, 1080));
        assert_eq!(fit.place, [0.0, 0.0, 960.0, 1080.0]);
    }

    #[test]
    fn rows_run_down_and_lose_their_padding() {
        let format = PixelFormat::of_fourcc(fourcc(b"XB24")).unwrap();
        let bytes = [1, 0, 0, 0, 9, 9, 9, 9, 2, 0, 0, 0, 9, 9, 9, 9];
        let reds = |upside_down| {
            let pixels = upright(&bytes, 8, 4, format, upside_down);
            [pixels[0], pixels[4]]
        };
        assert_eq!(reds(false), [1, 2]);
        assert_eq!(reds(true), [2, 1]);
    }
}
