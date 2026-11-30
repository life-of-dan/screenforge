//! What a Screenforge project is and how it changes, with no screen, GPU or window involved.
//!
//! The app, the exporter and the MCP server all go through this crate, so an edit means the same
//! thing whoever makes it.

pub mod edit;
pub mod library;
pub mod live;
pub mod paths;
pub mod project;
pub mod settings;
pub mod threads;
pub mod timeline;

pub use edit::{EditError, EditOperation, apply_edits};
pub use library::{Edited, Library};
pub use project::Project;
pub use settings::{Presets, Settings};
