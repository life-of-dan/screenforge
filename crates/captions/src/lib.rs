//! Speech to captions, on this machine.
//!
//! whisper.cpp runs in a process of its own, `screenforge-captions engine`: it ends the process it
//! runs in when the GPU driver or its memory fails, and stopping it is ending it. Everything else,
//! from the model files to where each word starts, is here and needs no engine.

pub mod models;
pub mod protocol;
pub mod transcribe;
pub mod words;

#[cfg(feature = "whisper")]
pub mod engine;

pub use models::Model;
pub use transcribe::{Device, Request, Stage, Transcript, transcribe};
pub use words::{Caption, Word};
