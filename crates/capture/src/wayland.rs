//! The compositor's side of capturing: one picture of a screen or a window at a time.
//!
//! This binds no `wl_seat` and never may: Hyprland 0.57.2 ends the session when asked about the
//! pointer of a seat a plugin added. The pointer is left out of the pictures and followed over
//! Hyprland's IPC instead.

use std::collections::HashMap;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_buffer, wl_output, wl_registry, wl_shm, wl_shm_pool};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1, zwp_linux_dmabuf_v1,
};
use wayland_protocols_hyprland::toplevel_export::v1::client::{
    hyprland_toplevel_export_frame_v1 as window_frame,
    hyprland_toplevel_export_manager_v1 as window_manager,
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1 as screen_frame, zwlr_screencopy_manager_v1 as screen_manager,
};

use crate::clock::{self, Nanos};
use crate::gpu::{Gpu, PixelFormat, SharedImage};

/// What is captured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A monitor, by its name.
    Screen(String),
    /// A window, by its address in Hyprland.
    Window(u64),
}

/// How long the compositor may take over what it answers at once. For a window that closed,
/// Hyprland 0.57.2 answers nothing.
const ANSWER: Duration = Duration::from_millis(500);

struct Output {
    proxy: wl_output::WlOutput,
    name: String,
}

/// What the compositor says about the picture being taken.
#[derive(Debug, Default, Clone)]
struct Offer {
    shm: Option<(u32, u32, u32, u32)>,
    dmabuf: Option<(u32, u32, u32)>,
    listed: bool,
    upside_down: bool,
    ready: Option<Nanos>,
    failed: bool,
}

#[derive(Default)]
struct State {
    outputs: Vec<Output>,
    /// The image layouts the compositor takes, by pixel format.
    layouts: HashMap<u32, Vec<u64>>,
    offer: Offer,
    /// Which picture is being taken: what is said about others comes too late.
    current: u64,
}

enum Frame {
    Screen(screen_frame::ZwlrScreencopyFrameV1),
    Window(window_frame::HyprlandToplevelExportFrameV1),
    /// One that failed, or was not answered for. Hyprland has destroyed it by then, and ends the
    /// connection of a program that asks for that again.
    Failed,
}

impl Frame {
    fn copy(&self, buffer: &wl_buffer::WlBuffer, changed: bool) {
        match self {
            Self::Screen(frame) if changed => frame.copy_with_damage(buffer),
            Self::Screen(frame) => frame.copy(buffer),
            Self::Window(frame) => frame.copy(buffer, i32::from(!changed)),
            Self::Failed => {}
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        match self {
            Self::Screen(frame) => frame.destroy(),
            Self::Window(frame) => frame.destroy(),
            Self::Failed => {}
        }
    }
}

/// Lets go of a frame without a word to the compositor.
fn forget(frame: Frame) -> Frame {
    std::mem::forget(frame);
    Frame::Failed
}

/// Where a picture is put.
pub struct Buffer {
    wl: wl_buffer::WlBuffer,
    pub texture: wgpu::Texture,
    pub format: PixelFormat,
    /// Memory the compositor fills and the GPU has yet to be given, when they share no images.
    memory: Option<Memory>,
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.wl.destroy();
    }
}

impl Buffer {
    /// Gives the GPU what the compositor wrote, where it did not write to the GPU itself.
    pub fn upload(&self, gpu: &Gpu) {
        if let Some(memory) = &self.memory {
            gpu.queue.write_texture(
                self.texture.as_image_copy(),
                memory.bytes(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(memory.stride),
                    rows_per_image: None,
                },
                self.texture.size(),
            );
        }
    }

    pub fn size(&self) -> (u32, u32) {
        let size = self.texture.size();
        (size.width, size.height)
    }

    /// Whether pictures reach the GPU without passing through memory.
    pub fn is_shared(&self) -> bool {
        self.memory.is_none()
    }
}

struct Memory {
    address: *mut libc::c_void,
    length: usize,
    stride: u32,
}

// SAFETY: the mapping is this struct's own and is only read through `&self`.
unsafe impl Send for Memory {}
// SAFETY: as above.
unsafe impl Sync for Memory {}

impl Memory {
    fn new(length: usize, stride: u32) -> Result<(OwnedFd, Self)> {
        // SAFETY: the name is a valid C string; the descriptor returned is new and owned here.
        let fd = unsafe {
            let fd = libc::memfd_create(c"screenforge".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            OwnedFd::from_raw_fd(fd)
        };
        // SAFETY: the file is made as long as the mapping before it is mapped, and stays mapped
        // until it is dropped.
        let address = unsafe {
            if libc::ftruncate(fd.as_raw_fd(), length as libc::off_t) != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if address == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok((
            fd,
            Self {
                address,
                length,
                stride,
            },
        ))
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: mapped for reading with this length. The compositor may write while this reads
        // only if it is asked for another picture meanwhile, which `Session` does not do.
        unsafe { std::slice::from_raw_parts(self.address.cast(), self.length) }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: the mapping made in `new`, unmapped once.
        unsafe { libc::munmap(self.address, self.length) };
    }
}

/// What a picture came out as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Taken at this time.
    Taken { at: Nanos, upside_down: bool },
    /// Nothing changed in time, or it was called off.
    Unchanged,
    /// The buffer no longer fits: the target changed size.
    Resized,
    /// There is nothing to take a picture of.
    Gone,
}

/// A connection to the compositor, for capturing.
pub struct Session {
    connection: Connection,
    queue: EventQueue<State>,
    state: State,
    shm: wl_shm::WlShm,
    dmabuf: Option<zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1>,
    screens: screen_manager::ZwlrScreencopyManagerV1,
    windows: Option<window_manager::HyprlandToplevelExportManagerV1>,
}

impl Session {
    pub fn open() -> Result<Self> {
        let connection =
            Connection::connect_to_env().context("there is no Wayland session to capture")?;
        let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
        let handle = queue.handle();
        let shm = globals.bind(&handle, 1..=1, ())?;
        // Version 3 lists the layouts as events; later ones in shared memory.
        let dmabuf = globals.bind(&handle, 3..=3, ()).ok();
        let screens = globals
            .bind(&handle, 3..=3, ())
            .context("the compositor does not let screens be captured (wlr-screencopy)")?;
        let windows = globals.bind(&handle, 1..=1, ()).ok();
        let mut state = State::default();
        for global in globals.contents().clone_list() {
            if global.interface == wl_output::WlOutput::interface().name && global.version >= 4 {
                let proxy = globals.registry().bind::<wl_output::WlOutput, _, _>(
                    global.name,
                    4,
                    &handle,
                    (),
                );
                state.outputs.push(Output {
                    proxy,
                    name: String::new(),
                });
            }
        }
        // Once for what is bound here to say what it is, and once for what that leads to.
        queue.roundtrip(&mut state)?;
        queue.roundtrip(&mut state)?;
        Ok(Self {
            connection,
            queue,
            state,
            shm,
            dmabuf,
            screens,
            windows,
        })
    }

    pub fn screens(&self) -> impl Iterator<Item = &str> {
        self.state.outputs.iter().map(|output| output.name.as_str())
    }

    pub fn captures_windows(&self) -> bool {
        self.windows.is_some()
    }

    /// Starts taking a picture. None when there is nothing to take one of.
    fn ask(&mut self, target: &Target) -> Result<Option<Frame>> {
        self.state.current += 1;
        self.state.offer = Offer::default();
        let handle = self.queue.handle();
        let id = self.state.current;
        // The pointer is never painted in: the editor draws it.
        let mut frame = match target {
            Target::Screen(name) => {
                let Some(output) = self
                    .state
                    .outputs
                    .iter()
                    .find(|output| output.name == *name && output.proxy.is_alive())
                else {
                    return Ok(None);
                };
                Frame::Screen(self.screens.capture_output(0, &output.proxy, &handle, id))
            }
            Target::Window(address) => {
                let windows = self
                    .windows
                    .as_ref()
                    .context("the compositor does not let windows be captured")?;
                // The protocol has room for half an address, and Hyprland matches that half.
                Frame::Window(windows.capture_toplevel(0, *address as u32, &handle, id))
            }
        };
        self.wait(ANSWER, None, |offer| offer.listed || offer.failed)?;
        if self.state.offer.failed || !self.state.offer.listed {
            frame = forget(frame);
        }
        Ok((!matches!(frame, Frame::Failed)).then_some(frame))
    }

    /// Handles what the compositor says until `done`, a time limit, or `stop`.
    fn wait(
        &mut self,
        limit: Duration,
        stop: Option<&AtomicBool>,
        done: impl Fn(&Offer) -> bool,
    ) -> Result<bool> {
        let until = clock::now() + limit.as_nanos() as Nanos;
        loop {
            self.queue.dispatch_pending(&mut self.state)?;
            if done(&self.state.offer) {
                return Ok(true);
            }
            let left = until.saturating_sub(clock::now());
            if left == 0 || stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
                return Ok(false);
            }
            // It may go away mid-sentence, which the next dispatch reports.
            let _ = self.connection.flush();
            let Some(guard) = self.queue.prepare_read() else {
                continue;
            };
            let mut poll = libc::pollfd {
                fd: self.connection.as_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // In pieces, so that `stop` is seen.
            let pause = Duration::from_nanos(left).min(Duration::from_millis(50));
            // SAFETY: one valid pollfd.
            let count =
                unsafe { libc::poll(&mut poll, 1, pause.as_millis().max(1) as libc::c_int) };
            if count > 0 {
                guard
                    .read()
                    .map_err(|error| anyhow!("the compositor: {error}"))?;
            }
        }
    }

    /// A buffer for pictures of `target`. None when there is nothing to take pictures of.
    pub fn buffer(&mut self, gpu: &Gpu, target: &Target) -> Result<Option<Buffer>> {
        let Some(frame) = self.ask(target)? else {
            return Ok(None);
        };
        let offer = self.state.offer.clone();
        drop(frame);
        // For trying what computers do whose GPU shares no images.
        let sharing = std::env::var_os("SCREENFORGE_CAPTURE").is_none_or(|how| how != "memory");
        if sharing
            && let Some((code, width, height)) = offer.dmabuf
            && let Some(dmabuf) = self.dmabuf.clone()
            && let Some(format) = PixelFormat::of_fourcc(code)
            && let Some(layouts) = self.state.layouts.get(&code)
            && let Ok(image) = SharedImage::new(gpu, format, (width, height), layouts)
        {
            return Ok(Some(self.shared(&dmabuf, code, format, image)));
        }
        let (code, width, height, stride) = offer
            .shm
            .context("the compositor offered no way to take a picture")?;
        let format = PixelFormat::of_shm(code)
            .with_context(|| format!("pictures in format {code:#x} cannot be read"))?;
        let length = stride as usize * height as usize;
        let (fd, memory) = Memory::new(length, stride)?;
        let handle = self.queue.handle();
        let pool = self.shm.create_pool(fd.as_fd(), length as i32, &handle, ());
        let shm_format = wl_shm::Format::try_from(code)
            .map_err(|_| anyhow!("pictures in format {code:#x} cannot be read"))?;
        let wl = pool.create_buffer(
            0,
            width as i32,
            height as i32,
            stride as i32,
            shm_format,
            &handle,
            (),
        );
        pool.destroy();
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("uploaded"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: format.texture,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Ok(Some(Buffer {
            wl,
            texture,
            format,
            memory: Some(memory),
        }))
    }

    fn shared(
        &self,
        dmabuf: &zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
        code: u32,
        format: PixelFormat,
        image: SharedImage,
    ) -> Buffer {
        let handle = self.queue.handle();
        let params = dmabuf.create_params(&handle, ());
        params.add(
            image.fd.as_fd(),
            0,
            image.offset,
            image.stride,
            (image.modifier >> 32) as u32,
            image.modifier as u32,
        );
        let size = image.texture.size();
        let wl = params.create_immed(
            size.width as i32,
            size.height as i32,
            code,
            zwp_linux_buffer_params_v1::Flags::empty(),
            &handle,
            (),
        );
        params.destroy();
        Buffer {
            wl,
            texture: image.texture,
            format,
            memory: None,
        }
    }

    /// Takes a picture into `buffer`: now, or once something has `changed`.
    pub fn take(
        &mut self,
        target: &Target,
        buffer: &Buffer,
        changed: bool,
        limit: Duration,
        stop: &AtomicBool,
    ) -> Result<Outcome> {
        let Some(frame) = self.ask(target)? else {
            return Ok(Outcome::Gone);
        };
        let wanted = match (&buffer.memory, &self.state.offer) {
            (Some(_), offer) => offer.shm.map(|(_, width, height, _)| (width, height)),
            (None, offer) => offer.dmabuf.map(|(_, width, height)| (width, height)),
        };
        if wanted != Some(buffer.size()) {
            return Ok(Outcome::Resized);
        }
        frame.copy(&buffer.wl, changed);
        let answered = self.wait(limit, Some(stop), |offer| {
            offer.ready.is_some() || offer.failed
        })?;
        let offer = &self.state.offer;
        if offer.failed {
            forget(frame);
            return Ok(Outcome::Gone);
        }
        match offer.ready {
            Some(at) if answered => Ok(Outcome::Taken {
                at,
                upside_down: offer.upside_down,
            }),
            _ => {
                // Called off: the compositor lets go of the buffer before it is used again.
                drop(frame);
                self.queue
                    .roundtrip(&mut self.state)
                    .context("the compositor")?;
                Ok(Outcome::Unchanged)
            }
        }
    }

    /// Fails when the compositor has refused something.
    pub fn check(&self) -> Result<()> {
        if let Some(error) = self.connection.protocol_error() {
            bail!("the compositor refused: {error}");
        }
        Ok(())
    }
}

/// When a picture was taken. The protocols leave the clock open; Hyprland uses the monotonic one,
/// and a time far from now is another's.
fn taken_at(high: u32, low: u32, nanos: u32) -> Nanos {
    let at = ((u64::from(high) << 32) | u64::from(low)) * clock::SECOND + u64::from(nanos);
    let now = clock::now();
    if at > now || now - at > clock::SECOND {
        now
    } else {
        at
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Turned monitors are captured upright, so how they are turned does not matter.
        if let wl_output::Event::Name { name } = event
            && let Some(output) = state
                .outputs
                .iter_mut()
                .find(|output| output.proxy == *proxy)
        {
            output.name = name;
        }
    }
}

impl Dispatch<zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
        event: zwp_linux_dmabuf_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_linux_dmabuf_v1::Event::Modifier {
            format,
            modifier_hi,
            modifier_lo,
        } = event
        {
            let modifier = (u64::from(modifier_hi) << 32) | u64::from(modifier_lo);
            state.layouts.entry(format).or_default().push(modifier);
        }
    }
}

impl Dispatch<screen_frame::ZwlrScreencopyFrameV1, u64> for State {
    fn event(
        state: &mut Self,
        _: &screen_frame::ZwlrScreencopyFrameV1,
        event: screen_frame::Event,
        id: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if *id != state.current {
            return;
        }
        let offer = &mut state.offer;
        match event {
            screen_frame::Event::Buffer {
                format,
                width,
                height,
                stride,
            } => offer.shm = Some((code(format), width, height, stride)),
            screen_frame::Event::LinuxDmabuf {
                format,
                width,
                height,
            } => offer.dmabuf = Some((format, width, height)),
            screen_frame::Event::BufferDone => offer.listed = true,
            screen_frame::Event::Flags {
                flags: WEnum::Value(flags),
            } => offer.upside_down = flags.contains(screen_frame::Flags::YInvert),
            screen_frame::Event::Ready {
                tv_sec_hi,
                tv_sec_lo,
                tv_nsec,
            } => offer.ready = Some(taken_at(tv_sec_hi, tv_sec_lo, tv_nsec)),
            screen_frame::Event::Failed => offer.failed = true,
            _ => {}
        }
    }
}

impl Dispatch<window_frame::HyprlandToplevelExportFrameV1, u64> for State {
    fn event(
        state: &mut Self,
        _: &window_frame::HyprlandToplevelExportFrameV1,
        event: window_frame::Event,
        id: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if *id != state.current {
            return;
        }
        let offer = &mut state.offer;
        match event {
            window_frame::Event::Buffer {
                format,
                width,
                height,
                stride,
            } => offer.shm = Some((code(format), width, height, stride)),
            window_frame::Event::LinuxDmabuf {
                format,
                width,
                height,
            } => offer.dmabuf = Some((format, width, height)),
            window_frame::Event::BufferDone => offer.listed = true,
            window_frame::Event::Flags {
                flags: WEnum::Value(flags),
            } => offer.upside_down = flags.contains(window_frame::Flags::YInvert),
            window_frame::Event::Ready {
                tv_sec_hi,
                tv_sec_lo,
                tv_nsec,
            } => offer.ready = Some(taken_at(tv_sec_hi, tv_sec_lo, tv_nsec)),
            window_frame::Event::Failed => offer.failed = true,
            _ => {}
        }
    }
}

fn code(format: WEnum<wl_shm::Format>) -> u32 {
    match format {
        WEnum::Value(format) => format as u32,
        WEnum::Unknown(code) => code,
    }
}

macro_rules! says_nothing {
    ($($interface:ty),*) => {$(
        impl Dispatch<$interface, ()> for State {
            fn event(
                _: &mut Self,
                _: &$interface,
                _: <$interface as Proxy>::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {}
        }
    )*};
}

says_nothing!(
    wl_shm::WlShm,
    wl_shm_pool::WlShmPool,
    wl_buffer::WlBuffer,
    screen_manager::ZwlrScreencopyManagerV1,
    window_manager::HyprlandToplevelExportManagerV1,
    zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_of_another_clock_is_not_taken() {
        let now = clock::now();
        let parts = |at: Nanos| {
            let seconds = at / clock::SECOND;
            (
                (seconds >> 32) as u32,
                seconds as u32,
                (at % clock::SECOND) as u32,
            )
        };
        let (high, low, nanos) = parts(now - 1000);
        assert_eq!(taken_at(high, low, nanos), now - 1000);
        assert!(taken_at(0, 5, 0).abs_diff(now) < clock::SECOND);
        let (high, low, nanos) = parts(now + 3600 * clock::SECOND);
        assert!(taken_at(high, low, nanos).abs_diff(now) < clock::SECOND);
    }

    #[test]
    fn this_never_asks_for_a_seat() {
        let source = include_str!("wayland.rs");
        // The word in the note at the top, and here, but no binding of one.
        assert!(!source.contains(concat!("protocol::wl_", "seat")));
        assert!(!source.contains(concat!("ext_image_", "copy")));
    }
}
