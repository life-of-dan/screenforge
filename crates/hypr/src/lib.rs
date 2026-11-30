//! What Hyprland knows: monitors, windows and where the pointer is.
//!
//! Everything here goes through Hyprland's IPC socket, and only `focus` changes anything. Nothing
//! speaks a Wayland protocol, so a mistake can give a wrong answer but not end the session.

mod ipc;
mod model;
mod pointer;
mod select;

pub use ipc::{Hyprland, socket_dir};
pub use model::{Keyboard, Monitor, Point, Rect, Window};
pub use pointer::{PointerTracker, Sample};
pub use select::{Target, targets, window_at};
