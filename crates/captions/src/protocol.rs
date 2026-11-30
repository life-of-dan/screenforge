//! What the engine prints, one JSON object a line. Its input is 16 kHz mono samples on stdin.

use serde::{Deserialize, Serialize};

/// Samples a second, everywhere.
pub const RATE: usize = 16_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum Event {
    /// The model is loaded, on this device.
    Ready {
        device: String,
    },
    /// How much is done, 0 to 1.
    Progress {
        value: f32,
    },
    Segment(Segment),
    Done {
        language: String,
    },
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub tokens: Vec<Token>,
}

/// A piece of a word. A character can be split over two, so these are bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Token {
    pub bytes: Vec<u8>,
    /// When it ends, in seconds: the engine aligns ends, not starts.
    pub end: f64,
}
