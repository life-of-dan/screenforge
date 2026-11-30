//! What the app holds to record with.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use screenforge_capture::camera::Camera;
use screenforge_capture::record::Recording;
use screenforge_capture::sound::Listener;
use screenforge_capture::still::Stills;
use screenforge_hypr::Rect;

#[derive(Default)]
pub struct Stage {
    pub active: Mutex<Option<Active>>,
    /// The toolbar is counting down, recording or saving, so nothing may take its place.
    pub busy: AtomicBool,
    /// The next recording is added to the open project.
    pub append: AtomicBool,
    pub microphone: Mutex<Option<Arc<Mutex<Listener>>>>,
    pub camera: Mutex<Option<Arc<Camera>>>,
    /// Opened once, as that takes longer than a still does.
    pub stills: Mutex<Option<Stills>>,
    pub pick: Mutex<Option<Pick>>,
    /// Where the toolbar is.
    pub toolbar_on: Mutex<Option<Rect>>,
    /// The parts of the toolbar's window that take clicks, unless all of it does.
    pub toolbar_parts: Mutex<(Vec<crate::overlay::Part>, bool)>,
}

pub struct Active {
    pub recording: Recording,
    pub files: Vec<PathBuf>,
}

/// Something being picked on overlays.
pub struct Pick {
    /// What each overlay covers, by its window's label.
    pub shown: Vec<(String, Shown)>,
    pub purpose: String,
    pub answer: Sender<Option<Picked>>,
}

#[derive(Debug, Clone)]
pub struct Shown {
    pub id: i64,
    pub area: Rect,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Picked {
    Display(i64),
    Area(serde_json::Value),
    Window(String),
}
