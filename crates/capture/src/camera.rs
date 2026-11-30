//! A camera: its pictures for the recording, and small ones to show who is in it.
//!
//! One FFmpeg reads it all the while, as a camera can be open only once.

use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use screenforge_core::threads::{self, Role};
use screenforge_media::{CameraReader, Ffmpeg};
use serde::Serialize;

use crate::clock::{self, Nanos};

pub const FPS: f64 = 30.0;
pub const SIZE: (u32, u32) = (1280, 720);
/// Pictures kept for a recorder that is a little behind.
const KEPT: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    pub id: String,
    pub label: String,
}

/// The cameras there are.
pub fn cameras() -> Vec<Found> {
    // For trying this without one.
    if let Some(pretend) = std::env::var_os("SCREENFORGE_CAMERA") {
        return vec![Found {
            id: pretend.to_string_lossy().into_owned(),
            label: "Test camera".to_owned(),
        }];
    }
    list(Path::new("/sys/class/video4linux"))
}

fn list(devices: &Path) -> Vec<Found> {
    let Ok(entries) = std::fs::read_dir(devices) else {
        return Vec::new();
    };
    let read = |path: PathBuf| {
        std::fs::read_to_string(path)
            .map(|text| text.trim().to_owned())
            .unwrap_or_default()
    };
    let mut found: Vec<_> = entries
        .flatten()
        // A camera has several devices; the first gives pictures and the others describe them.
        .filter(|entry| read(entry.path().join("index")) == "0")
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let label = read(entry.path().join("name"));
            Found {
                label: if label.is_empty() {
                    name.clone()
                } else {
                    label
                },
                id: format!("/dev/{name}"),
            }
        })
        .collect();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found
}

#[derive(Default)]
struct Seen {
    pictures: VecDeque<(Nanos, Arc<Vec<u8>>)>,
    /// The last small one, as JPEG, and how many there have been.
    small: Option<Arc<Vec<u8>>>,
    count: u64,
    ended: bool,
}

pub struct Camera {
    pub id: String,
    reader: Mutex<CameraReader>,
    seen: Arc<(Mutex<Seen>, Condvar)>,
    threads: Vec<JoinHandle<()>>,
}

impl Camera {
    /// Opens one. It has sent a picture once this returns.
    pub fn open(id: &str) -> Result<Self> {
        let known = cameras();
        if !known.iter().any(|camera| camera.id == id) {
            bail!("there is no such camera");
        }
        let mut reader = Ffmpeg::find()?.read_camera(id, SIZE, FPS)?;
        let mut full = reader.pictures.take().context("the camera has no output")?;
        let mut small = reader.small.take().context("the camera has no preview")?;
        let seen: Arc<(Mutex<Seen>, Condvar)> = Arc::default();
        let (fulls, smalls) = (Arc::clone(&seen), Arc::clone(&seen));
        let threads = vec![
            threads::spawn("sf-camera", Role::Realtime, move || {
                let size = (SIZE.0 * SIZE.1 * 3 / 2) as usize;
                loop {
                    let mut picture = vec![0; size];
                    if full.read_exact(&mut picture).is_err() {
                        break;
                    }
                    let mut seen = lock(&fulls.0);
                    seen.pictures.push_back((clock::now(), Arc::new(picture)));
                    while seen.pictures.len() > KEPT {
                        seen.pictures.pop_front();
                    }
                    fulls.1.notify_all();
                }
                lock(&fulls.0).ended = true;
                fulls.1.notify_all();
            })?,
            threads::spawn("sf-camera-small", Role::Pipeline, move || {
                let mut bytes = Vec::new();
                let mut piece = vec![0; 64 * 1024];
                while let Ok(count @ 1..) = small.read(&mut piece) {
                    bytes.extend_from_slice(&piece[..count]);
                    while let Some(jpeg) = take_jpeg(&mut bytes) {
                        let mut seen = lock(&smalls.0);
                        seen.small = Some(Arc::new(jpeg));
                        seen.count += 1;
                        smalls.1.notify_all();
                    }
                }
            })?,
        ];
        let camera = Self {
            id: id.to_owned(),
            reader: Mutex::new(reader),
            seen,
            threads,
        };
        let first = camera.wait(Duration::from_secs(8), |seen| {
            !seen.pictures.is_empty() || seen.ended
        });
        if !first || camera.is_gone() {
            let said = lock_reader(&camera.reader).failure();
            bail!("the camera sends no pictures: {said}");
        }
        Ok(camera)
    }

    fn wait(&self, limit: Duration, done: impl Fn(&Seen) -> bool) -> bool {
        let (seen, changed) = &*self.seen;
        let (held, _) = changed
            .wait_timeout_while(lock(seen), limit, |seen| !done(seen))
            .unwrap_or_else(PoisonError::into_inner);
        done(&held)
    }

    /// Whether it stopped, as when it is unplugged.
    pub fn is_gone(&self) -> bool {
        lock(&self.seen.0).ended
    }

    /// The last picture that had arrived at `at`.
    pub fn at(&self, at: Nanos) -> Option<Arc<Vec<u8>>> {
        let seen = lock(&self.seen.0);
        seen.pictures
            .iter()
            .rev()
            .find(|(arrived, _)| *arrived <= at)
            .or(seen.pictures.front())
            .map(|(_, picture)| Arc::clone(picture))
    }

    /// The small picture after number `seen`, waiting for it, with its number. None at the end.
    pub fn small_after(&self, number: u64) -> Option<(u64, Arc<Vec<u8>>)> {
        self.wait(Duration::from_secs(2), |seen| {
            seen.count > number || seen.ended
        });
        let seen = lock(&self.seen.0);
        if seen.count <= number {
            return None;
        }
        Some((seen.count, Arc::clone(seen.small.as_ref()?)))
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        lock_reader(&self.reader).stop();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn lock(seen: &Mutex<Seen>) -> MutexGuard<'_, Seen> {
    seen.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lock_reader(reader: &Mutex<CameraReader>) -> MutexGuard<'_, CameraReader> {
    reader.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes the first whole JPEG off a stream of them.
fn take_jpeg(bytes: &mut Vec<u8>) -> Option<Vec<u8>> {
    let find = |from: usize, mark: [u8; 2]| {
        bytes[from..]
            .windows(2)
            .position(|pair| pair == mark)
            .map(|at| at + from)
    };
    let start = find(0, [0xFF, 0xD8])?;
    let end = find(start + 2, [0xFF, 0xD9])? + 2;
    let jpeg = bytes[start..end].to_vec();
    bytes.drain(..end);
    Some(jpeg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_is_listed_once() {
        let dir = tempfile::tempdir().unwrap();
        for (name, index, label) in [
            ("video1", "1", "Camera"),
            ("video0", "0", "Camera"),
            ("video2", "0", ""),
        ] {
            let device = dir.path().join(name);
            std::fs::create_dir(&device).unwrap();
            std::fs::write(device.join("index"), format!("{index}\n")).unwrap();
            std::fs::write(device.join("name"), format!("{label}\n")).unwrap();
        }
        let found = list(dir.path());
        assert_eq!(
            found,
            [("/dev/video0", "Camera"), ("/dev/video2", "video2")].map(|(id, label)| Found {
                id: id.into(),
                label: label.into()
            })
        );
        assert!(list(Path::new("/no/such/place")).is_empty());
    }

    #[test]
    fn pictures_are_told_apart() {
        let mut bytes = vec![1, 2, 0xFF, 0xD8, 7, 0xFF, 0xD9, 0xFF, 0xD8, 8];
        assert_eq!(take_jpeg(&mut bytes).unwrap(), [0xFF, 0xD8, 7, 0xFF, 0xD9]);
        assert_eq!(take_jpeg(&mut bytes), None);
        bytes.extend([0xFF, 0xD9]);
        assert_eq!(take_jpeg(&mut bytes).unwrap(), [0xFF, 0xD8, 8, 0xFF, 0xD9]);
        assert!(bytes.is_empty());
    }
}
