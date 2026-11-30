//! Windows over everything else: the toolbar, the pickers and the notes.
//!
//! On Wayland they are layer surfaces, which alone can be placed on a monitor, lie over a fullscreen
//! window and let clicks through. Where there are none (X11) they are plain windows kept above.

use std::sync::mpsc::channel;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use gtk::prelude::*;
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use screenforge_hypr::Rect;
use serde::Deserialize;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::state::State;
use crate::windows;

/// How an overlay takes keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    /// Never: the window being recorded keeps them.
    None,
    /// When it is clicked.
    Clicked,
    /// All of them, while it is open.
    All,
}

/// Where an overlay is on its monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// All of it, bars too.
    Everywhere,
    /// Away from the left and top edges.
    At {
        x: f64,
        y: f64,
    },
    /// Away from the right and bottom edges.
    FromEnd {
        x: f64,
        y: f64,
    },
    Middle,
}

pub struct Spec<'a> {
    pub label: &'a str,
    /// The page's `#hash`.
    pub page: &'a str,
    pub title: &'a str,
    /// The monitor it belongs on, as a place on the desktop.
    pub monitor: Option<Rect>,
    pub place: Place,
    pub size: (f64, f64),
    pub keys: Keys,
}

/// Runs `work` on the main thread, where GTK is, and waits for it.
pub fn on_main<T: Send + 'static>(
    app: &AppHandle,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T> {
    let (done, result) = channel();
    app.run_on_main_thread(move || {
        let _ = done.send(work());
    })?;
    result
        .recv_timeout(Duration::from_secs(10))
        .context("the main thread did not answer")
}

/// Opens an overlay, or shows it again. Not on the main thread.
pub fn open(app: &AppHandle, state: &State, spec: &Spec) -> Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(spec.label) {
        show(&window)?;
        return Ok(window);
    }
    let (width, height) = spec.size;
    let url = WebviewUrl::App(format!("index.html#{}", spec.page).into());
    let mut builder = WebviewWindowBuilder::new(app, spec.label, url)
        .title(spec.title)
        .inner_size(width, height)
        .decorations(false)
        .transparent(true)
        .background_color(tauri::window::Color(0, 0, 0, 0))
        .skip_taskbar(true)
        .always_on_top(true)
        .focused(spec.keys == Keys::All)
        .visible(false);
    builder = windows::page_of_the_app(builder, state)?;
    let window = builder.build()?;
    let placed = window.clone();
    let (monitor, place, size, keys) = (spec.monitor, spec.place, spec.size, spec.keys);
    on_main(app, move || settle(&placed, monitor, place, size, keys))??;
    Ok(window)
}

/// Makes a window an overlay and shows it.
fn settle(
    window: &WebviewWindow,
    monitor: Option<Rect>,
    place: Place,
    size: (f64, f64),
    keys: Keys,
) -> Result<()> {
    let gtk = window.gtk_window()?;
    if !gtk_layer_shell::is_supported() {
        if let (Place::Everywhere, Some(area)) = (place, monitor) {
            gtk.move_(area.x as i32, area.y as i32);
            gtk.resize(area.width as i32, area.height as i32);
        }
        gtk.show_all();
        return Ok(());
    }
    // A surface is made a layer before it exists.
    if gtk.is_realized() {
        gtk.unrealize();
    }
    gtk.init_layer_shell();
    gtk.set_namespace("screenforge");
    gtk.set_layer(Layer::Overlay);
    // Over bars too, rather than beside them.
    gtk.set_exclusive_zone(-1);
    gtk.set_keyboard_mode(match keys {
        Keys::None => KeyboardMode::None,
        Keys::Clicked => KeyboardMode::OnDemand,
        Keys::All => KeyboardMode::Exclusive,
    });
    if let Some(monitor) = monitor.and_then(find_monitor) {
        gtk.set_monitor(&monitor);
    }
    if place != Place::Everywhere {
        gtk.set_size_request(size.0 as i32, size.1 as i32);
        gtk.resize(size.0 as i32, size.1 as i32);
    }
    put(&gtk, place);
    gtk.show_all();
    Ok(())
}

fn put(gtk: &gtk::ApplicationWindow, place: Place) {
    let edges = |left, right, top, bottom| {
        for (edge, held) in [
            (Edge::Left, left),
            (Edge::Right, right),
            (Edge::Top, top),
            (Edge::Bottom, bottom),
        ] {
            gtk.set_anchor(edge, held);
        }
    };
    match place {
        Place::Everywhere => edges(true, true, true, true),
        Place::Middle => edges(false, false, false, false),
        Place::At { x, y } => {
            edges(true, false, true, false);
            gtk.set_layer_shell_margin(Edge::Left, x as i32);
            gtk.set_layer_shell_margin(Edge::Top, y as i32);
        }
        Place::FromEnd { x, y } => {
            edges(false, true, false, true);
            gtk.set_layer_shell_margin(Edge::Right, x as i32);
            gtk.set_layer_shell_margin(Edge::Bottom, y as i32);
        }
    }
}

/// The monitor at a place on the desktop. GTK does not know Hyprland's names for them.
fn find_monitor(area: Rect) -> Option<gtk::gdk::Monitor> {
    let display = gtk::gdk::Display::default()?;
    let (x, y) = (area.x + area.width / 2.0, area.y + area.height / 2.0);
    (0..display.n_monitors())
        .filter_map(|index| display.monitor(index))
        .min_by_key(|monitor| {
            let found = monitor.geometry();
            let (fx, fy) = (
                f64::from(found.x()) + f64::from(found.width()) / 2.0,
                f64::from(found.y()) + f64::from(found.height()) / 2.0,
            );
            (fx - x).hypot(fy - y) as i64
        })
}

pub fn show(window: &WebviewWindow) -> Result<()> {
    let shown = window.clone();
    on_main(window.app_handle(), move || -> Result<()> {
        shown.gtk_window()?.show_all();
        Ok(())
    })?
}

pub fn hide(window: &WebviewWindow) -> Result<()> {
    let hidden = window.clone();
    on_main(window.app_handle(), move || -> Result<()> {
        hidden.gtk_window()?.hide();
        Ok(())
    })?
}

/// Moves a shown overlay to another monitor.
pub fn move_to(window: &WebviewWindow, monitor: Rect) -> Result<()> {
    let moved = window.clone();
    on_main(window.app_handle(), move || -> Result<()> {
        let gtk = moved.gtk_window()?;
        if !gtk_layer_shell::is_supported() {
            return Ok(());
        }
        let monitor = find_monitor(monitor).ok_or_else(|| anyhow!("that monitor is gone"))?;
        gtk.set_monitor(&monitor);
        Ok(())
    })?
}

/// How tall a placed overlay is.
pub fn resize(window: &WebviewWindow, width: f64, height: f64) -> Result<()> {
    let resized = window.clone();
    on_main(window.app_handle(), move || -> Result<()> {
        let gtk = resized.gtk_window()?;
        gtk.set_size_request(width as i32, height as i32);
        gtk.resize(width as i32, height as i32);
        Ok(())
    })?
}

pub fn close(app: &AppHandle, label: &str) {
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.destroy();
    }
}

/// A part of a window, in its own coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Part {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Lets clicks through everywhere but the parts. None is nowhere.
pub fn set_input(window: &WebviewWindow, parts: Option<Vec<Part>>) -> Result<()> {
    let shaped = window.clone();
    on_main(window.app_handle(), move || -> Result<()> {
        let gtk = shaped.gtk_window()?;
        let region = parts.map(|parts| {
            let region = gtk::cairo::Region::create();
            for part in parts {
                let _ = region.union_rectangle(&gtk::cairo::RectangleInt::new(
                    part.x.floor() as i32,
                    part.y.floor() as i32,
                    part.width.ceil() as i32,
                    part.height.ceil() as i32,
                ));
            }
            region
        });
        gtk.input_shape_combine_region(region.as_ref());
        Ok(())
    })?
}

/// Moves a placed overlay by as much as it was dragged.
pub fn drag(window: &WebviewWindow, x: f64, y: f64) -> Result<()> {
    let dragged = window.clone();
    on_main(window.app_handle(), move || -> Result<()> {
        let gtk = dragged.gtk_window()?;
        if !gtk_layer_shell::is_supported() {
            let (left, top) = gtk.position();
            gtk.move_(left + x as i32, top + y as i32);
            return Ok(());
        }
        for (first, last, by) in [(Edge::Left, Edge::Right, x), (Edge::Top, Edge::Bottom, y)] {
            let (edge, by) = if gtk.is_anchor(last) && !gtk.is_anchor(first) {
                (last, -by)
            } else {
                (first, by)
            };
            // What was in the middle is from now on where it was put.
            if !gtk.is_anchor(edge) {
                let free = match (
                    edge,
                    gtk.window()
                        .and_then(|shown| gtk.display().monitor_at_window(&shown)),
                ) {
                    (Edge::Left, Some(monitor)) => {
                        (monitor.geometry().width() - gtk.allocated_width()) / 2
                    }
                    (_, Some(monitor)) => {
                        (monitor.geometry().height() - gtk.allocated_height()) / 2
                    }
                    (_, None) => 0,
                };
                gtk.set_anchor(edge, true);
                gtk.set_layer_shell_margin(edge, free);
            }
            let margin = gtk.layer_shell_margin(edge) + by.round() as i32;
            gtk.set_layer_shell_margin(edge, margin.max(0));
        }
        Ok(())
    })?
}
