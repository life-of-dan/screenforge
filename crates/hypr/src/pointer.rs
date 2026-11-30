//! Follows the pointer while recording.
//!
//! Hyprland does not push pointer moves over IPC, so it is asked, at a steady rate. The wait
//! between questions counts from a fixed schedule: a slow answer does not push later ones back.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::ipc::Hyprland;
use crate::model::{Point, Rect};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// When the pointer was there: half way through the question, not when the answer arrived.
    pub at: Instant,
    pub position: Point,
}

/// Samples wait here if the recording is busy. Half a second at 120 a second; past that the
/// oldest positions matter least, so new ones are dropped instead of blocking.
const WAITING: usize = 64;

pub struct PointerTracker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    samples: Receiver<Sample>,
}

impl PointerTracker {
    /// Starts asking `rate` times a second. Only moves inside `area` are reported.
    ///
    /// `settle` runs first on the tracking thread, to place it on a core.
    pub fn start(
        hyprland: Hyprland,
        area: Rect,
        rate: f64,
        settle: impl FnOnce() + Send + 'static,
    ) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, samples) = sync_channel(WAITING);
        let stopped = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("sf-pointer".into())
            .spawn(move || {
                settle();
                follow(&stopped, &sender, rate, || hyprland.pointer().ok(), area);
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
            samples,
        })
    }

    pub fn samples(&self) -> &Receiver<Sample> {
        &self.samples
    }
}

impl Drop for PointerTracker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn follow(
    stop: &AtomicBool,
    sender: &SyncSender<Sample>,
    rate: f64,
    mut ask: impl FnMut() -> Option<Point>,
    area: Rect,
) {
    let step = Duration::from_secs_f64(1.0 / rate.clamp(1.0, 1000.0));
    let mut next = Instant::now();
    let mut last = None;
    while !stop.load(Ordering::Relaxed) {
        let before = Instant::now();
        if let Some(position) = ask() {
            let at = before + before.elapsed() / 2;
            if last != Some(position) && area.contains(position) {
                match sender.try_send(Sample { at, position }) {
                    Err(TrySendError::Disconnected(_)) => return,
                    Ok(()) | Err(TrySendError::Full(_)) => last = Some(position),
                }
            }
        }
        next += step;
        match next.checked_duration_since(Instant::now()) {
            Some(wait) => std::thread::sleep(wait),
            // Too far behind to catch up (a suspended laptop): start a new schedule.
            None => next = Instant::now(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 100.0,
    };

    fn run(answers: Vec<Option<(f64, f64)>>) -> Vec<(f64, f64)> {
        let stop = AtomicBool::new(false);
        let (sender, samples) = sync_channel(WAITING);
        let mut answers = answers.into_iter();
        follow(
            &stop,
            &sender,
            1000.0,
            || match answers.next() {
                Some(answer) => answer.map(|(x, y)| Point { x, y }),
                None => {
                    stop.store(true, Ordering::Relaxed);
                    None
                }
            },
            AREA,
        );
        samples
            .try_iter()
            .map(|sample| (sample.position.x, sample.position.y))
            .collect()
    }

    #[test]
    fn reports_each_place_once() {
        assert_eq!(
            run(vec![Some((1.0, 1.0)), Some((1.0, 1.0)), Some((2.0, 1.0))]),
            [(1.0, 1.0), (2.0, 1.0)]
        );
    }

    #[test]
    fn leaves_out_other_monitors_and_missed_answers() {
        assert_eq!(
            run(vec![
                Some((1.0, 1.0)),
                None,
                Some((500.0, 1.0)),
                Some((3.0, 3.0))
            ]),
            [(1.0, 1.0), (3.0, 3.0)]
        );
    }

    #[test]
    fn keeps_its_rate_when_answers_are_slow() {
        let stop = AtomicBool::new(false);
        let (sender, _samples) = sync_channel(WAITING);
        let started = Instant::now();
        let mut asked = 0;
        follow(
            &stop,
            &sender,
            200.0,
            || {
                asked += 1;
                std::thread::sleep(Duration::from_millis(3));
                if asked == 40 {
                    stop.store(true, Ordering::Relaxed);
                }
                None
            },
            AREA,
        );
        // 40 questions at 200 a second are 0.2 s. Waiting 5 ms after each answer would be 0.32 s.
        assert!(
            started.elapsed() < Duration::from_millis(290),
            "{:?}",
            started.elapsed()
        );
    }
}
