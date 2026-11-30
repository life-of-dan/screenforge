//! A recording: pictures, sound and input on one clock, into a video file and a list of events.

use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use screenforge_core::threads::{self, Role};
use screenforge_hypr::{Hyprland, Point, PointerTracker, Rect};
use screenforge_media::{Ffmpeg, RecordPlan, Recorder, Samples};
use serde::Serialize;

use crate::camera::{self, Camera};
use crate::clock::{self, Nanos, SECOND, Timeline};
use crate::frames::{Ended, Frames, Picture};
use crate::gpu::{Converter, Slot};
use crate::input::{Happening, Watcher, What};
use crate::keys::{Category, Keyboard, Modifiers};
use crate::sound::{self, Listener};
use crate::wayland::Target;

/// How long after its time a picture is written: what was on screen then has arrived by now.
const PICTURE_DELAY: Nanos = 60_000_000;
/// How long after its time sound is written.
const SOUND_DELAY: Nanos = 150_000_000;
/// The sound written at once.
const BLOCK: Nanos = 20_000_000;
/// How often the pointer is asked for. Displays and editors show at most 120 places a second.
const POINTER_RATE: f64 = 120.0;
/// How often a recorded window's place is looked at.
const WINDOW_CHECK: Duration = Duration::from_millis(50);
/// F9, in evdev.
const STOP_KEY: u32 = 67;
/// What memory allows: some hours of constant moving.
const MOST_EVENTS: usize = 1_000_000;

pub struct Plan {
    pub target: Target,
    /// Where the target is on the desktop, in logical coordinates.
    pub place: Rect,
    /// The area of it to record, in fractions of it.
    pub part: Option<Rect>,
    pub fps: f64,
    /// How many pictures a second the target's monitor shows.
    pub refresh: f64,
    pub output: PathBuf,
    /// Already listening, as the toolbar shows how loud it is.
    pub microphone: Option<Arc<Mutex<Listener>>>,
    /// Whether to record what the computer plays.
    pub playing: bool,
    /// A camera to record too, and where to.
    pub camera: Option<(Arc<Camera>, PathBuf)>,
}

/// What happened, as projects keep it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    #[serde(rename = "type")]
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<u32>,
    /// Milliseconds since 1970, on a clock that stops in pauses.
    pub timestamp: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_category: Option<Category>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modifiers: Option<Modifiers>,
}

impl Event {
    fn new(kind: &'static str) -> Self {
        Self {
            kind,
            x: None,
            y: None,
            delta_x: None,
            delta_y: None,
            button: None,
            timestamp: 0.0,
            key_category: None,
            key_label: None,
            modifiers: None,
        }
    }

    fn at(mut self, place: Point) -> Self {
        self.x = Some(place.x);
        self.y = Some(place.y);
        self
    }
}

/// Where a recorded window was from a time on.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Bounds {
    #[serde(flatten)]
    pub area: Rect,
    pub timestamp: f64,
}

#[derive(Debug)]
pub struct Finished {
    pub file: PathBuf,
    /// In seconds.
    pub duration: f64,
    /// Milliseconds since 1970.
    pub started: f64,
    pub events: Vec<Event>,
    pub place: Rect,
    /// Where the window was, when it was a window.
    pub bounds: Option<Vec<Bounds>>,
    pub has_sound: bool,
    pub camera: Option<PathBuf>,
    pub pictures: u64,
    /// How many pictures were skipped for lack of time.
    pub late: u64,
    /// Why clicks and keys are missing, if they are.
    pub blind: Option<String>,
}

type Shared<T> = Arc<Mutex<T>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Times still in nanoseconds, until the recording's length is known.
struct Noted {
    at: Nanos,
    event: Event,
}

pub struct Recording {
    timeline: Shared<Timeline>,
    /// When it ends, once it does.
    end: Shared<Option<Nanos>>,
    frames: Frames,
    encoder: Option<Recorder>,
    encode: Option<JoinHandle<Result<u64>>>,
    listen: Option<JoinHandle<Result<()>>>,
    film: Option<JoinHandle<Result<()>>>,
    noted: Receiver<Noted>,
    moved: Receiver<(Nanos, Rect)>,
    follow_stop: Arc<AtomicBool>,
    followers: Vec<JoinHandle<()>>,
    watcher: Option<Watcher>,
    stop_pressed: Arc<AtomicBool>,
    started: f64,
    plan: Outline,
    blind: Option<String>,
}

/// Ends the threads that follow things when a recording does not start after all.
struct StopOnDrop(Option<Arc<AtomicBool>>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        if let Some(stop) = &self.0 {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

/// What of the plan the end needs.
struct Outline {
    output: PathBuf,
    place: Rect,
    is_window: bool,
    has_sound: bool,
    filmed: Option<PathBuf>,
}

impl Recording {
    /// Whether clicks and keys are read, and F9 stops it.
    pub fn sees_keys(&self) -> bool {
        self.watcher.is_some()
    }

    /// Starts. It has begun once this returns.
    pub fn start(plan: Plan, hyprland: Option<Hyprland>) -> Result<Self> {
        let ffmpeg = Ffmpeg::find()?;
        let encoder = ffmpeg.encoder()?;

        // Everything that takes a while to start comes first, so that little happens between the
        // first picture and the recording being under way.
        let mut ears = Vec::new();
        ears.extend(plan.microphone.clone());
        if plan.playing {
            ears.push(Arc::new(Mutex::new(Listener::start(sound::PLAYING)?)));
        }
        let has_sound = !ears.is_empty();
        let (note, noted) = channel();
        let (moves, moved) = channel();
        let follow_stop = Arc::new(AtomicBool::new(false));
        let mut stopping = StopOnDrop(Some(Arc::clone(&follow_stop)));
        let mut followers = Vec::new();
        let mut watcher = None;
        let stop_pressed = Arc::new(AtomicBool::new(false));
        let mut blind = None;
        if let Some(hyprland) = hyprland {
            let window = match &plan.target {
                Target::Window(address) => Some(format!("{address:#x}")),
                Target::Screen(_) => None,
            };
            followers = follow(&hyprland, window, &note, moves, &follow_stop)?;
            match watch(&hyprland, note, &stop_pressed) {
                Ok(watching) => watcher = Some(watching),
                Err(error) => blind = Some(format!("{error:#}")),
            }
        } else {
            blind = Some("Hyprland is not running, so there is no pointer to follow".to_owned());
        }

        let mut frames = Frames::start(plan.target.clone(), plan.part, plan.fps, plan.refresh)?;
        let (width, height) = frames.converter.size();
        let mut recorder = ffmpeg.record(&RecordPlan {
            output: plan.output.clone(),
            width,
            height,
            fps: plan.fps,
            encoder,
            sound: has_sound.then_some(Samples {
                rate: sound::RATE,
                channels: sound::CHANNELS,
            }),
        })?;

        // The recording begins with its first picture.
        let first = match frames.pictures.recv_timeout(Duration::from_secs(5)) {
            Ok(first) => first,
            Err(RecvTimeoutError::Timeout) => {
                return Err(anyhow!("the compositor sends no pictures"));
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(match frames.ended.try_recv() {
                    Ok(Ended::Failed(error)) => anyhow!("{error}"),
                    _ => anyhow!("there is nothing to record: it is gone"),
                });
            }
        };
        let start = first.at;
        let timeline = Arc::new(Mutex::new(Timeline::starting(start)));
        let end = Arc::new(Mutex::new(None));

        // The frames' channel is handed to the encoder's thread; what is left keeps the rest.
        let (none, empty) = channel();
        drop(none);
        let pictures = std::mem::replace(&mut frames.pictures, empty);
        let pipe = recorder
            .pictures
            .take()
            .context("FFmpeg takes no pictures")?;
        let feed = Feed {
            converter: frames.converter.clone(),
            spent: frames.spent.clone(),
            pictures,
            waiting: VecDeque::from([first]),
            timeline: Arc::clone(&timeline),
            end: Arc::clone(&end),
            fps: plan.fps,
        };
        let encode = threads::spawn("sf-encode", Role::Pipeline, move || feed.run(pipe))?;
        let listen = match recorder.sound.take() {
            Some(pipe) => {
                let (timeline, end) = (Arc::clone(&timeline), Arc::clone(&end));
                Some(threads::spawn("sf-mix", Role::Realtime, move || {
                    mix(&ears, pipe, &timeline, &end)
                })?)
            }
            None => None,
        };
        let filmed = plan.camera.as_ref().map(|(_, output)| output.clone());
        let film = match plan.camera {
            Some((camera, output)) => {
                let (timeline, end) = (Arc::clone(&timeline), Arc::clone(&end));
                Some(threads::spawn("sf-film", Role::Pipeline, move || {
                    let recorder = ffmpeg.record(&RecordPlan {
                        output,
                        width: camera::SIZE.0,
                        height: camera::SIZE.1,
                        fps: camera::FPS,
                        encoder,
                        sound: None,
                    })?;
                    film(&camera, recorder, &timeline, &end)
                })?)
            }
            None => None,
        };
        stopping.0 = None;

        Ok(Self {
            started: clock::wall(start),
            timeline,
            end,
            frames,
            encoder: Some(recorder),
            encode: Some(encode),
            listen,
            film,
            noted,
            moved,
            follow_stop,
            followers,
            watcher,
            stop_pressed,
            plan: Outline {
                output: plan.output,
                place: plan.place,
                is_window: matches!(plan.target, Target::Window(_)),
                has_sound,
                filmed,
            },
            blind,
        })
    }

    pub fn pause(&self) {
        lock(&self.timeline).pause(clock::now());
    }

    pub fn resume(&self) {
        lock(&self.timeline).resume(clock::now());
    }

    /// Whether the key that stops recordings was pressed, since this was last asked.
    pub fn stop_pressed(&self) -> bool {
        self.stop_pressed.swap(false, Ordering::Relaxed)
    }

    /// Why it can go on no longer, once it cannot.
    pub fn ended(&self) -> Option<Ended> {
        if let Ok(ended) = self.frames.ended.try_recv() {
            return Some(ended);
        }
        let stopped = self.encode.as_ref().is_some_and(JoinHandle::is_finished);
        stopped.then(|| Ended::Failed("the encoder stopped".to_owned()))
    }

    /// What it is drawn and encoded with, for the log.
    pub fn describe(&self) -> String {
        let (width, height) = self.frames.converter.size();
        let path = if self.frames.shared {
            "shared images"
        } else {
            "memory"
        };
        format!("{width}x{height} through {path}, {}", self.frames.gpu)
    }

    /// Ends it now and waits for the file.
    pub fn stop(mut self) -> Result<Finished> {
        let written = self.end_now();
        // A camera that failed is not worth the recording.
        let filmed = match self.film.take().map(JoinHandle::join) {
            Some(Ok(Ok(()))) => self.plan.filmed.clone(),
            _ => None,
        };
        let events = self.events();
        let late = self.frames.late();
        let pictures = match written {
            Ok(pictures) => pictures,
            Err(error) => {
                // What was written may still be worth keeping.
                let length = Ffmpeg::find()?.duration(&self.plan.output).ok().flatten();
                if length.is_none_or(|length| length < 0.1) {
                    return Err(error);
                }
                0
            }
        };
        let file = self.plan.output.clone();
        let duration = Ffmpeg::find()?
            .probe(&file)?
            .duration
            .context("the recording has no length")?;
        let last = self.started + duration * 1000.0;
        let (mut events, bounds) = events;
        events.retain(|event| event.timestamp <= last);
        Ok(Finished {
            file,
            duration,
            started: self.started,
            events,
            place: self.plan.place,
            bounds,
            has_sound: self.plan.has_sound,
            camera: filmed,
            pictures,
            late,
            blind: self.blind.take(),
        })
    }

    /// Ends it and removes the file.
    pub fn discard(mut self) {
        let _ = self.end_now();
        let _ = self.film.take().map(JoinHandle::join);
        let files = [Some(&self.plan.output), self.plan.filmed.as_ref()];
        for file in files.into_iter().flatten() {
            let _ = std::fs::remove_file(file);
        }
    }

    /// Ends every thread and waits for the encoder.
    fn end_now(&mut self) -> Result<u64> {
        *lock(&self.end) = Some(clock::now());
        self.follow_stop.store(true, Ordering::Relaxed);
        self.watcher = None;
        let encoded = match self.encode.take() {
            Some(thread) => thread
                .join()
                .map_err(|_| anyhow!("the encoder's thread failed"))
                .flatten(),
            None => Ok(0),
        };
        let mixed = match self.listen.take() {
            Some(thread) => thread
                .join()
                .map_err(|_| anyhow!("the sound's thread failed"))
                .flatten(),
            None => Ok(()),
        };
        for follower in self.followers.drain(..) {
            let _ = follower.join();
        }
        // FFmpeg's own words say more than that its pipe closed.
        let finished = match self.encoder.take() {
            Some(encoder) => encoder.finish(),
            None => Ok(()),
        };
        finished?;
        mixed?;
        encoded
    }

    /// What was noted, in the recording's time.
    fn events(&mut self) -> (Vec<Event>, Option<Vec<Bounds>>) {
        let timeline = lock(&self.timeline);
        let stamp = |at| {
            timeline
                .place(at)
                .map(|place| self.started + place as f64 / 1e6)
        };
        let mut bounds: Vec<_> = self.moved.try_iter().collect();
        bounds.sort_by_key(|(at, _)| *at);
        let mut noted: Vec<_> = self.noted.try_iter().take(MOST_EVENTS).collect();
        noted.sort_by_key(|noted| noted.at);
        // A pointer that holds still sends nothing: it starts from where it was last.
        let before = noted
            .iter()
            .rposition(|noted| noted.at < timeline.start() && noted.event.kind == "move");
        if let Some(last) = before {
            noted[last].at = timeline.start();
        }
        let place = self.plan.place;
        let area = |at| {
            bounds
                .iter()
                .rev()
                .find(|(from, _)| *from <= at)
                .or(bounds.first())
                .map_or(place, |(_, area)| *area)
        };
        let events = noted
            .into_iter()
            .filter_map(|mut noted| {
                noted.event.timestamp = stamp(noted.at)?;
                // What happens elsewhere is not in the picture.
                if let (Some(x), Some(y)) = (noted.event.x, noted.event.y)
                    && !area(noted.at).contains(Point { x, y })
                {
                    return None;
                }
                Some(noted.event)
            })
            .collect();
        let bounds = self.plan.is_window.then(|| {
            let mut kept: Vec<Bounds> = Vec::new();
            // Moved before it began or in a pause: it is there from then on.
            for (at, area) in &bounds {
                let timestamp = stamp(*at)
                    .unwrap_or_else(|| kept.last().map_or(self.started, |last| last.timestamp));
                kept.push(Bounds {
                    area: *area,
                    timestamp,
                });
            }
            if kept.is_empty() {
                kept.push(Bounds {
                    area: place,
                    timestamp: self.started,
                });
            }
            kept
        });
        (events, bounds)
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        if self.encode.is_some() {
            let _ = self.end_now();
        }
    }
}

/// Hands the encoder a picture for each step of time: the last one taken by then.
struct Feed {
    converter: Converter,
    spent: Sender<Slot>,
    pictures: Receiver<Picture>,
    waiting: VecDeque<Picture>,
    timeline: Shared<Timeline>,
    end: Shared<Option<Nanos>>,
    fps: f64,
}

impl Feed {
    fn run(mut self, mut pipe: impl Write) -> Result<u64> {
        let mut bytes = Vec::new();
        let mut written = 0;
        while let Some(due) = self.due(written) {
            while let Some(left) = (due + PICTURE_DELAY).checked_sub(clock::now()) {
                match self.pictures.recv_timeout(Duration::from_nanos(left)) {
                    Ok(picture) => self.waiting.push_back(picture),
                    Err(RecvTimeoutError::Timeout) => break,
                    // The target is gone: the last picture stays until the recording ends.
                    Err(RecvTimeoutError::Disconnected) => {
                        clock::sleep_until(due + PICTURE_DELAY);
                        break;
                    }
                }
            }
            self.waiting.extend(self.pictures.try_iter());
            let shown = self.shown(due);
            for picture in self.waiting.drain(..shown.saturating_sub(1)) {
                let _ = self.spent.send(picture.slot);
            }
            if shown > 0
                && let Some(picture) = self.waiting.pop_front()
            {
                self.converter.read(&picture.slot, &mut bytes)?;
                let _ = self.spent.send(picture.slot);
            }
            pipe.write_all(&bytes)
                .context("the encoder stopped taking pictures")?;
            written += 1;
        }
        Ok(written)
    }

    /// Keeps the newest picture alone: the others' time has passed.
    fn keep_up(&mut self) {
        self.waiting.extend(self.pictures.try_iter());
        let old = self.waiting.len().saturating_sub(1);
        for picture in self.waiting.drain(..old) {
            let _ = self.spent.send(picture.slot);
        }
    }

    /// How many of the waiting pictures were taken by `due`, or as near to it as to the next step.
    fn shown(&self, due: Nanos) -> usize {
        let half = (SECOND as f64 / self.fps / 2.0) as Nanos;
        self.waiting
            .iter()
            .take_while(|picture| picture.at <= due + half)
            .count()
    }

    /// When a picture's time comes, waiting out pauses. None when the recording ended before.
    fn due(&mut self, index: u64) -> Option<Nanos> {
        let place = (index as f64 * SECOND as f64 / self.fps) as Nanos;
        loop {
            let end = *lock(&self.end);
            let due = lock(&self.timeline).when(place);
            match (due, end) {
                // The first one is always written, so there is a file.
                (Some(due), Some(end)) if due > end && index > 0 => return None,
                (Some(due), _) => {
                    // It may end while its time has not come.
                    let now = clock::now();
                    if end.is_none() && due > now + SECOND / 10 {
                        std::thread::sleep(Duration::from_millis(20));
                        continue;
                    }
                    return Some(due);
                }
                (None, Some(_)) => return None,
                (None, None) => {
                    self.keep_up();
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }
}

/// Hands the encoder sound for every moment of the recording, silence where there was none.
fn mix(
    ears: &[Arc<Mutex<Listener>>],
    mut pipe: impl Write,
    timeline: &Mutex<Timeline>,
    end: &Mutex<Option<Nanos>>,
) -> Result<()> {
    let mut block = vec![0.0_f32; sound::count(BLOCK)];
    let mut bytes = Vec::with_capacity(block.len() * 4);
    for index in 0.. {
        let place = index * BLOCK;
        let at = loop {
            let ended = *lock(end);
            let at = lock(timeline).when(place);
            match (at, ended) {
                (Some(at), Some(end)) if at > end => return Ok(()),
                (Some(at), _) => break at,
                (None, Some(_)) => return Ok(()),
                (None, None) => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        clock::sleep_until(at + BLOCK + SOUND_DELAY);
        block.fill(0.0);
        for ear in ears {
            lock(ear).mix(at, &mut block);
        }
        bytes.clear();
        for sample in &block {
            bytes.extend_from_slice(&sample.clamp(-1.0, 1.0).to_le_bytes());
        }
        pipe.write_all(&bytes)
            .context("the encoder stopped taking sound")?;
    }
    Ok(())
}

/// Hands an encoder the camera's picture for each step of time.
fn film(
    camera: &Camera,
    mut recorder: Recorder,
    timeline: &Mutex<Timeline>,
    end: &Mutex<Option<Nanos>>,
) -> Result<()> {
    let mut pipe = recorder
        .pictures
        .take()
        .context("FFmpeg takes no pictures")?;
    for index in 0_u64.. {
        let place = (index as f64 * SECOND as f64 / camera::FPS) as Nanos;
        let at = loop {
            let ended = *lock(end);
            let at = lock(timeline).when(place);
            match (at, ended) {
                (Some(at), Some(end)) if at > end => break None,
                (Some(at), _) => break Some(at),
                (None, Some(_)) => break None,
                (None, None) => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        let Some(at) = at else { break };
        clock::sleep_until(at);
        if let Some(picture) = camera.at(clock::now()) {
            pipe.write_all(&picture)
                .context("the camera's encoder stopped")?;
        }
    }
    drop(pipe);
    recorder.finish()
}

/// Follows the pointer and, when a window is recorded, where that is.
fn follow(
    hyprland: &Hyprland,
    window: Option<String>,
    note: &Sender<Noted>,
    moves: Sender<(Nanos, Rect)>,
    stop: &Arc<AtomicBool>,
) -> Result<Vec<JoinHandle<()>>> {
    let everywhere = Rect {
        x: -1e9,
        y: -1e9,
        width: 2e9,
        height: 2e9,
    };
    let topology = threads::Topology::detect();
    let tracker = PointerTracker::start(hyprland.clone(), everywhere, POINTER_RATE, move || {
        threads::settle(&topology, Role::Realtime);
    })?;
    let (stopped, note) = (Arc::clone(stop), note.clone());
    let mut threads = vec![threads::spawn("sf-moves", Role::Pipeline, move || {
        while !stopped.load(Ordering::Relaxed) {
            if let Ok(sample) = tracker.samples().recv_timeout(Duration::from_millis(50)) {
                let _ = note.send(Noted {
                    at: clock::of(sample.at),
                    event: Event::new("move").at(sample.position),
                });
            }
        }
    })?];
    if let Some(address) = window {
        let (stopped, hyprland) = (Arc::clone(stop), hyprland.clone());
        threads.push(threads::spawn("sf-window", Role::Pipeline, move || {
            let mut last = None;
            while !stopped.load(Ordering::Relaxed) {
                let at = clock::now();
                if let Ok(Some(window)) = hyprland.window(&address) {
                    let area = window.area();
                    if last != Some(area) {
                        last = Some(area);
                        let _ = moves.send((at, area));
                    }
                }
                std::thread::sleep(WINDOW_CHECK);
            }
        })?);
    }
    Ok(threads)
}

/// Notes clicks, scrolls and keys.
fn watch(
    hyprland: &Hyprland,
    note: Sender<Noted>,
    stop_pressed: &Arc<AtomicBool>,
) -> Result<Watcher> {
    let layout = hyprland.keyboard().ok().flatten().unwrap_or_default();
    let taps = hyprland.taps().unwrap_or(true);
    let hyprland = hyprland.clone();
    let stop_pressed = Arc::clone(stop_pressed);
    // Made on the thread that uses it.
    let mut keyboard = None;
    Watcher::start(taps, move |Happening { at, what }| {
        let place = || hyprland.pointer().ok();
        let event = match what {
            What::Button { number, down } => {
                let Some(place) = place() else { return };
                let mut event = Event::new(if down { "mousedown" } else { "mouseup" }).at(place);
                event.button = Some(number);
                event
            }
            What::Scroll { x, y } => {
                let Some(place) = place() else { return };
                let mut event = Event::new("scroll").at(place);
                (event.delta_x, event.delta_y) = (Some(x), Some(y));
                event
            }
            What::Key {
                code: STOP_KEY,
                down,
            } => {
                if down {
                    stop_pressed.store(true, Ordering::Relaxed);
                }
                return;
            }
            What::Key { code, down } => {
                let Some(keyboard) = keyboard
                    .get_or_insert_with(|| Keys(Keyboard::new(&layout)))
                    .0
                    .as_mut()
                else {
                    return;
                };
                let press = keyboard.press(code, down);
                let mut event = Event::new(if down { "keydown" } else { "keyup" });
                event.key_category = Some(press.category);
                event.key_label = press.label;
                event.modifiers = Some(press.modifiers);
                event
            }
        };
        let _ = note.send(Noted { at, event });
    })
}

/// xkb's state, which stays on the thread that made it.
struct Keys(Option<Keyboard>);

// SAFETY: it is empty when it is sent to the watching thread, which alone fills and uses it.
unsafe impl Send for Keys {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_written_as_the_editor_reads_them() {
        let mut click = Event::new("mousedown").at(Point { x: 1.0, y: 2.0 });
        click.button = Some(1);
        click.timestamp = 5.0;
        assert_eq!(
            serde_json::to_value(&click).unwrap(),
            serde_json::json!({
                "type": "mousedown", "x": 1.0, "y": 2.0, "button": 1, "timestamp": 5.0
            })
        );
        let mut key = Event::new("keydown");
        key.key_category = Some(Category::Character);
        key.modifiers = Some(Modifiers::default());
        assert_eq!(
            serde_json::to_value(&key).unwrap(),
            serde_json::json!({
                "type": "keydown", "timestamp": 0.0, "keyCategory": "character",
                "modifiers": { "meta": false, "ctrl": false, "alt": false, "shift": false }
            })
        );
        let bounds = Bounds {
            area: Rect {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
            },
            timestamp: 5.0,
        };
        assert_eq!(
            serde_json::to_value(bounds).unwrap(),
            serde_json::json!({
                "x": 1.0, "y": 2.0, "width": 3.0, "height": 4.0, "timestamp": 5.0
            })
        );
    }
}
