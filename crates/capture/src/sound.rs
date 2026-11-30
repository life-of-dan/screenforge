//! Sound: what a microphone hears and what the computer plays, through PulseAudio's programs,
//! which PipeWire answers too.

use std::collections::VecDeque;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use anyhow::{Context, Result, bail};
use screenforge_core::threads::{self, Role};
use serde::{Deserialize, Serialize};

use crate::clock::{self, Nanos, SECOND};

pub const RATE: u64 = 48_000;
pub const CHANNELS: u64 = 2;

/// What is playing, whichever device plays it.
pub const PLAYING: &str = "@DEFAULT_MONITOR@";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Microphone {
    pub id: String,
    pub label: String,
}

/// The microphones, the usual one first.
pub fn microphones() -> Result<Vec<Microphone>> {
    let usual = pactl(&["get-default-source"]).unwrap_or_default();
    let mut found = parse(&pactl(&["-f", "json", "list", "sources"])?)?;
    found.sort_by_key(|microphone| microphone.id != usual.trim());
    Ok(found)
}

fn pactl(arguments: &[&str]) -> Result<String> {
    let output = Command::new("pactl")
        .args(arguments)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .output()
        .context("pactl did not start (libpulse)")?;
    if !output.status.success() {
        bail!("there is no sound server");
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[derive(Deserialize)]
struct Listed {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    monitor_source: String,
    #[serde(default)]
    properties: serde_json::Value,
}

fn parse(listed: &str) -> Result<Vec<Microphone>> {
    let listed: Vec<Listed> = serde_json::from_str(listed).context("what pactl said")?;
    Ok(listed
        .into_iter()
        .filter(|source| {
            // What a device plays is listed too, as a source of its own.
            source.properties["device.class"] != "monitor" && source.monitor_source.is_empty()
        })
        .map(|source| Microphone {
            label: if source.description.is_empty() {
                source.name.clone()
            } else {
                source.description
            },
            id: source.name,
        })
        .collect())
}

/// How far apart the clocks of a device and this computer may drift before it is made up for.
const DRIFT: i64 = 60_000_000;
/// What is kept that no one has asked for.
const KEPT: usize = 4 * (RATE * CHANNELS) as usize;
/// How late what is heard arrives. With it, sound and picture were within 25 ms of each other.
const LATENCY: Nanos = 10_000_000;

/// Samples and when the first of them was heard.
#[derive(Default)]
struct Heard {
    from: Nanos,
    samples: VecDeque<f32>,
}

impl Heard {
    fn until(&self) -> Nanos {
        self.from + length(self.samples.len())
    }

    /// Takes what was heard until `now`.
    fn add(&mut self, new: &[f32], now: Nanos) {
        let began = now.saturating_sub(length(new.len()));
        if self.samples.is_empty() {
            self.from = began;
        } else {
            let off = began as i64 - self.until() as i64;
            if off > DRIFT {
                // A device that slept or was swapped: quiet for as long as it said nothing.
                let quiet = count(off as Nanos).min(KEPT);
                self.samples.extend(std::iter::repeat_n(0.0, quiet));
            } else if off < -DRIFT {
                // More than time has passed for: skip what is too much.
                let surplus = count(off.unsigned_abs()).min(new.len());
                return self.push(&new[surplus..]);
            }
        }
        self.push(new);
    }

    fn push(&mut self, new: &[f32]) {
        self.samples.extend(new);
        if self.samples.len() > KEPT {
            let spare = self.samples.len() - KEPT;
            self.samples.drain(..spare);
            self.from += length(spare);
        }
    }

    /// Adds what was heard from `at` on to `mix`, and forgets what was before.
    fn mix(&mut self, at: Nanos, mix: &mut [f32]) {
        if at > self.from {
            let passed = count(at - self.from).min(self.samples.len());
            self.samples.drain(..passed);
            self.from += length(passed);
        }
        // What was asked for may have begun before this was listening.
        let late = count(self.from.saturating_sub(at)).min(mix.len());
        for (mixed, sample) in mix[late..].iter_mut().zip(&self.samples) {
            *mixed += sample;
        }
    }
}

/// How long so many samples are, of both channels.
pub fn length(samples: usize) -> Nanos {
    samples as Nanos / CHANNELS * SECOND / RATE
}

/// How many samples a time is, of both channels.
pub fn count(time: Nanos) -> usize {
    ((time as u128 * u128::from(RATE) / u128::from(SECOND)) as u64 * CHANNELS) as usize
}

/// Listens until dropped.
pub struct Listener {
    child: Child,
    thread: Option<JoinHandle<()>>,
    heard: Arc<Mutex<Heard>>,
    level: Arc<AtomicU32>,
}

impl Listener {
    /// `device` is a microphone's id, or [`PLAYING`].
    pub fn start(device: &str) -> Result<Self> {
        let mut child = Command::new("parec")
            .args(["--raw", "--format=float32le", "--client-name=Screenforge"])
            .args(["--rate", &RATE.to_string(), "--channels", "2"])
            .args(["--latency-msec=20", "--process-time-msec=10"])
            .arg(format!("--device={device}"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("parec did not start (libpulse)")?;
        let mut output = child.stdout.take().context("parec has no output")?;
        let heard = Arc::new(Mutex::new(Heard::default()));
        let level = Arc::new(AtomicU32::new(0));
        let (hears, levels) = (Arc::clone(&heard), Arc::clone(&level));
        let thread = threads::spawn("sf-sound", Role::Realtime, move || {
            let mut bytes = vec![0; 16 * 1024];
            let mut whole = Vec::new();
            let mut kept = 0;
            while let Ok(count @ 1..) = output.read(&mut bytes[kept..]) {
                let now = clock::now().saturating_sub(LATENCY);
                let filled = kept + count;
                // Both channels or neither.
                let usable = filled - filled % 8;
                whole.clear();
                whole.extend(
                    bytes[..usable]
                        .as_chunks()
                        .0
                        .iter()
                        .map(|sample| f32::from_le_bytes(*sample)),
                );
                bytes.copy_within(usable..filled, 0);
                kept = filled - usable;
                levels.store(loudness(&whole).to_bits(), Ordering::Relaxed);
                lock(&hears).add(&whole, now);
            }
            levels.store(0, Ordering::Relaxed);
        })?;
        Ok(Self {
            child,
            thread: Some(thread),
            heard,
            level,
        })
    }

    /// How loud it is now, from 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    /// Whether the device is still there.
    pub fn is_listening(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Adds what was heard from `at` on to `mix`.
    pub fn mix(&self, at: Nanos, mix: &mut [f32]) {
        lock(&self.heard).mix(at, mix);
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn lock(heard: &Mutex<Heard>) -> MutexGuard<'_, Heard> {
    heard.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How loud samples are, on a scale that ears would agree with: -60 dB is 0 and full is 1.
fn loudness(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f32 = samples.iter().map(|sample| sample * sample).sum();
    let power = sum / samples.len() as f32;
    (1.0 + 10.0 * power.max(1e-12).log10() / 60.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Nanos = 1_000_000;

    fn mixed(heard: &mut Heard, at: Nanos, time: Nanos) -> Vec<f32> {
        let mut mix = vec![0.0; count(time)];
        heard.mix(at, &mut mix);
        mix
    }

    #[test]
    fn what_devices_play_is_not_a_microphone() {
        let listed = r#"[
            {"name":"out.monitor","description":"Monitor of Out","monitor_source":"out",
             "properties":{"device.class":"monitor"}},
            {"name":"mic","description":"A Microphone","monitor_source":"",
             "properties":{"device.class":"sound"}},
            {"name":"plain"}]"#;
        let found = parse(listed).unwrap();
        assert_eq!(
            found,
            [("mic", "A Microphone"), ("plain", "plain")].map(|(id, label)| Microphone {
                id: id.into(),
                label: label.into()
            })
        );
    }

    #[test]
    fn samples_come_out_when_they_were_heard() {
        let mut heard = Heard::default();
        let ten = count(10 * MS);
        heard.add(&vec![0.5; ten], 110 * MS);
        heard.add(&vec![0.25; ten], 120 * MS);
        assert!(
            mixed(&mut heard, 100 * MS, 10 * MS)
                .iter()
                .all(|s| *s == 0.5)
        );
        assert!(
            mixed(&mut heard, 110 * MS, 10 * MS)
                .iter()
                .all(|s| *s == 0.25)
        );
        // Nothing yet.
        assert!(
            mixed(&mut heard, 120 * MS, 10 * MS)
                .iter()
                .all(|s| *s == 0.0)
        );
    }

    #[test]
    fn it_is_quiet_before_listening_began() {
        let mut heard = Heard::default();
        heard.add(&vec![0.5; count(10 * MS)], 110 * MS);
        let mix = mixed(&mut heard, 95 * MS, 10 * MS);
        assert_eq!(mix.iter().filter(|s| **s == 0.5).count(), count(5 * MS));
        assert_eq!(mix[0], 0.0);
        assert_eq!(*mix.last().unwrap(), 0.5);
    }

    #[test]
    fn jitter_is_not_heard_but_a_gap_is_quiet() {
        let mut heard = Heard::default();
        let ten = count(10 * MS);
        heard.add(&vec![0.5; ten], 10 * MS);
        // 30 ms late in arriving, which is how pipes are.
        heard.add(&vec![0.5; ten], 50 * MS);
        assert_eq!(heard.until(), 20 * MS);
        // A second late.
        heard.add(&vec![0.5; ten], 1050 * MS);
        assert!(heard.until().abs_diff(1050 * MS) < MS);
        assert!(
            mixed(&mut heard, 500 * MS, 10 * MS)
                .iter()
                .all(|s| *s == 0.0)
        );
    }

    #[test]
    fn a_device_that_runs_fast_is_held_back() {
        let mut heard = Heard::default();
        for _ in 0..100 {
            heard.add(&vec![0.5; count(10 * MS)], 1000 * MS);
        }
        assert!(heard.until() < 1000 * MS + DRIFT as Nanos + 20 * MS);
    }

    #[test]
    fn what_no_one_asks_for_is_forgotten() {
        let mut heard = Heard::default();
        for second in 1..=10 {
            heard.add(&vec![0.5; count(SECOND)], second * SECOND);
        }
        assert_eq!(heard.samples.len(), KEPT);
        assert_eq!(heard.until(), 10 * SECOND);
    }

    #[test]
    fn loudness_is_between_silence_and_full() {
        assert_eq!(loudness(&[]), 0.0);
        assert_eq!(loudness(&[0.0; 4]), 0.0);
        assert_eq!(loudness(&[1.0; 4]), 1.0);
        assert!((loudness(&[0.001; 4]) - 0.0).abs() < 0.01);
        assert!((loudness(&[0.1; 4]) - 0.666).abs() < 0.01);
    }
}
