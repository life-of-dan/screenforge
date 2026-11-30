//! What Hyprland knows: monitors, windows and where the pointer is.
//!
//! Everything here reads Hyprland's IPC socket. Nothing speaks a Wayland protocol or changes the
//! session, so a mistake can give a wrong answer but not end the session.

mod ipc;
mod model;
mod pointer;
mod select;

pub use ipc::{Hyprland, socket_dir};
pub use model::{Keyboard, Monitor, Point, Rect, Window};
pub use pointer::{PointerTracker, Sample};
pub use select::{Target, targets, window_at};
