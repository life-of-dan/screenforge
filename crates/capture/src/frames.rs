//! Pictures of the target, one after another, converted on the GPU as they come.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use screenforge_core::threads::{self, Role};
use screenforge_hypr::Rect;

use crate::clock::{self, Nanos, SECOND};
use crate::gpu::{Converter, Fit, Gpu, Slot, Source};
use crate::wayland::{Buffer, Outcome, Session, Target};

/// Pictures that may wait for the encoder, which takes a while over its first.
const SLOTS: usize = 14;

/// The largest pictures every H.264 decoder of level 5.2 takes.
const LONGEST_SIDE: u32 = 4096;
const MOST_PIXELS: f64 = 36_864.0 * 256.0;

pub struct Picture {
    pub at: Nanos,
    pub slot: Slot,
}

/// Why pictures stopped coming.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// The monitor was unplugged, or the window closed.
    Gone,
    Failed(String),
}

/// The size of the video of a picture: as large, with even sides, and no larger than players take.
pub fn video_size((width, height): (u32, u32)) -> (u32, u32) {
    let (w, h) = (f64::from(width.max(2)), f64::from(height.max(2)));
    let longest = f64::from(LONGEST_SIDE);
    let scale = (longest / w)
        .min(longest / h)
        .min((MOST_PIXELS / (w * h)).sqrt())
        .min(1.0);
    let even = |side: f64| ((side * scale).floor() as u32 & !1).max(2);
    (even(w), even(h))
}

/// An area of a picture that begins and ends on its pixels, as a part of it and in pixels.
/// `area` is in fractions.
pub fn on_pixels(area: [f64; 4], (width, height): (u32, u32)) -> ([f32; 4], (u32, u32)) {
    let side = |from: f64, long: f64, pixels: u32| {
        let pixels = f64::from(pixels);
        let first = (from * pixels).round().clamp(0.0, pixels - 2.0);
        // Even, as video must be.
        let count = ((long * pixels).round() as u32 & !1).max(2);
        let count = f64::from(count).min(((pixels - first) as u32 & !1).into());
        (first / pixels, count / pixels, count as u32)
    };
    let (x, w, across) = side(area[0], area[2], width);
    let (y, h, down) = side(area[1], area[3], height);
    ([x, y, w, h].map(|v| v as f32), (across, down))
}

pub struct Frames {
    stop: Arc<AtomicBool>,
    late: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
    pub pictures: Receiver<Picture>,
    /// Takes back slots that were read.
    pub spent: Sender<Slot>,
    pub ended: Receiver<Ended>,
    pub converter: Converter,
    /// Whether pictures stay on the GPU until they are converted.
    pub shared: bool,
    pub gpu: String,
}

/// What `start` hands over once the first picture can be taken.
struct Ready {
    converter: Converter,
    shared: bool,
    gpu: String,
}

impl Frames {
    /// Starts taking up to `fps` pictures a second of `target`, or of the `part` of it, which is
    /// in fractions. The monitor shows `refresh` a second.
    pub fn start(target: Target, part: Option<Rect>, fps: f64, refresh: f64) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let late = Arc::new(AtomicU64::new(0));
        let (picture_in, pictures) = channel();
        let (spent, free) = channel();
        let (ended_in, ended) = channel();
        let (ready_in, ready) = channel();
        let (stopped, lates, free_in) = (Arc::clone(&stop), Arc::clone(&late), spent.clone());
        let thread = threads::spawn("sf-capture", Role::Realtime, move || {
            let opened = (|| -> Result<_> {
                let gpu = Gpu::open()?;
                let mut session = Session::open()?;
                let buffer = session
                    .buffer(&gpu, &target)?
                    .context("there is nothing to record: it is gone")?;
                let seen = buffer.size();
                let (part, wanted) = match part {
                    Some(area) => on_pixels([area.x, area.y, area.width, area.height], seen),
                    None => ([0.0, 0.0, 1.0, 1.0], seen),
                };
                let converter = Converter::new(&gpu, video_size(wanted))?;
                for _ in 0..SLOTS {
                    let _ = free_in.send(converter.slot());
                }
                drop(free_in);
                Ok((gpu, session, buffer, converter, part))
            })();
            let (gpu, session, buffer, converter, part) = match opened {
                Ok(opened) => opened,
                Err(error) => {
                    let _ = ready_in.send(Err(error));
                    return;
                }
            };
            let _ = ready_in.send(Ok(Ready {
                converter: converter.clone(),
                shared: buffer.is_shared(),
                gpu: gpu.name.clone(),
            }));
            let mut taker = Taker {
                gpu,
                session,
                target,
                converter,
                part,
                wait: pause_between(fps, refresh),
            };
            let result = taker.run(buffer, &stopped, &lates, &free, &picture_in);
            let _ = match result {
                Ok(()) => ended_in.send(Ended::Gone),
                Err(error) => ended_in.send(Ended::Failed(format!("{error:#}"))),
            };
        })?;
        let Ready {
            converter,
            shared,
            gpu,
        } = ready
            .recv()
            .context("the capture thread stopped")
            .flatten()?;
        Ok(Self {
            stop,
            late,
            thread: Some(thread),
            pictures,
            spent,
            ended,
            converter,
            shared,
            gpu,
        })
    }

    /// How many pictures were skipped because the encoder had not kept up.
    pub fn late(&self) -> u64 {
        self.late.load(Ordering::Relaxed)
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Taker {
    gpu: Gpu,
    session: Session,
    target: Target,
    converter: Converter,
    part: [f32; 4],
    /// How long after a picture the next one is asked for.
    wait: Nanos,
}

/// The compositor answers with the first picture it shows after being asked. Asking early enough
/// for the one that is due, and too late for any before, gets just that one.
fn pause_between(fps: f64, refresh: f64) -> Nanos {
    let refresh = if refresh > 1.0 { refresh } else { 60.0 };
    ((1.0 / fps - 0.6 / refresh).max(0.0) * SECOND as f64) as Nanos
}

impl Taker {
    /// Until stopped or `Ok` when the target is gone.
    fn run(
        &mut self,
        mut buffer: Buffer,
        stop: &AtomicBool,
        late: &AtomicU64,
        free: &Receiver<Slot>,
        pictures: &Sender<Picture>,
    ) -> Result<()> {
        let mut slot = None;
        let mut next = clock::now();
        let mut first = true;
        let mut resized = 0;
        let mut reopened = 0;
        while !stop.load(Ordering::Relaxed) {
            clock::sleep_until(next);
            let outcome = self.session.take(
                &self.target,
                &buffer,
                !first,
                Duration::from_millis(500),
                stop,
            );
            let outcome = match outcome.and_then(|outcome| {
                self.session.check()?;
                Ok(outcome)
            }) {
                Ok(outcome) => outcome,
                Err(error) => {
                    // Hyprland ends the connection when a window closes at the wrong moment.
                    reopened += 1;
                    if reopened > 3 {
                        return Err(error);
                    }
                    self.session = Session::open()?;
                    let Some(other) = self.session.buffer(&self.gpu, &self.target)? else {
                        return Ok(());
                    };
                    buffer = other;
                    first = true;
                    continue;
                }
            };
            match outcome {
                Outcome::Taken { at, upside_down } => {
                    next = at + self.wait;
                    first = false;
                    resized = 0;
                    let Some(free) = slot.take().or_else(|| free.try_recv().ok()) else {
                        late.fetch_add(1, Ordering::Relaxed);
                        continue;
                    };
                    buffer.upload(&self.gpu);
                    let done = self.converter.convert(
                        &Source {
                            texture: &buffer.texture,
                            format: buffer.format,
                            upside_down,
                            fit: Fit::of(self.part, buffer.size(), self.converter.size()),
                        },
                        &free,
                    );
                    // Until the GPU has read the picture, another must not be taken over it.
                    self.converter.wait(done)?;
                    if pictures.send(Picture { at, slot: free }).is_err() {
                        return Ok(());
                    }
                }
                Outcome::Unchanged => {}
                Outcome::Resized => {
                    resized += 1;
                    if resized > 100 {
                        bail!("its size does not settle");
                    }
                    let Some(other) = self.session.buffer(&self.gpu, &self.target)? else {
                        return Ok(());
                    };
                    buffer = other;
                    first = true;
                }
                Outcome::Gone => {
                    // Once may be a window between two states, such as going fullscreen.
                    if self.is_gone()? {
                        return Ok(());
                    }
                    first = true;
                }
            }
        }
        Ok(())
    }

    fn is_gone(&mut self) -> Result<bool> {
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(40));
            if self.session.buffer(&self.gpu, &self.target)?.is_some() {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_is_even_and_no_larger_than_players_take() {
        assert_eq!(video_size((1920, 1080)), (1920, 1080));
        assert_eq!(video_size((3840, 2160)), (3840, 2160));
        assert_eq!(video_size((1365, 767)), (1364, 766));
        assert_eq!(video_size((1, 1)), (2, 2));
        let (w, h) = video_size((5120, 1440));
        assert_eq!((w, h), (4096, 1152));
        let (w, h) = video_size((3840, 3840));
        assert!(f64::from(w * h) <= MOST_PIXELS && w == h && w > 3000);
    }

    #[test]
    fn asking_is_timed_for_the_picture_that_is_due() {
        let ms = |fps, refresh| pause_between(fps, refresh) as f64 / 1e6;
        assert!((ms(60.0, 60.0) - 6.67).abs() < 0.01);
        assert!((ms(60.0, 160.0) - 12.92).abs() < 0.01);
        assert_eq!(ms(60.0, 30.0), 0.0);
        assert_eq!(pause_between(60.0, 0.0), pause_between(60.0, 60.0));
    }

    #[test]
    fn areas_begin_and_end_on_pixels() {
        let (part, size) = on_pixels([0.1001, 0.2, 0.5, 0.5], (1000, 500));
        assert_eq!(size, (500, 250));
        assert!((part[0] - 0.1).abs() < 1e-6);
        // One that reaches over the edge is cut there.
        let (part, size) = on_pixels([0.9, 0.0, 0.5, 1.0], (1000, 500));
        assert_eq!(size, (100, 500));
        assert!((part[2] - 0.1).abs() < 1e-6);
        // Odd ones lose a pixel, and none vanishes.
        assert_eq!(on_pixels([0.0, 0.0, 0.0151, 0.0], (1000, 500)).1, (14, 2));
        assert_eq!(on_pixels([1.0, 1.0, 0.0, 0.0], (1000, 500)).1, (2, 2));
    }
}
