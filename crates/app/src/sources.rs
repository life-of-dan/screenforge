//! What can be recorded: monitors and windows, as Hyprland knows them.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use gtk::prelude::*;
use screenforge_capture::still::{Still, Stills};
use screenforge_capture::wayland::Target;
use screenforge_hypr::{Hyprland, Monitor, Rect, Window};
use serde_json::{Value, json};

use crate::call::Call;
use crate::overlay;
use crate::router::Context;
use crate::state::lock;

const THUMBNAIL: (u32, u32) = (320, 192);
/// Listing must not take long, pictures or not.
const PATIENCE: Duration = Duration::from_millis(1500);

pub fn hyprland() -> Result<Hyprland> {
    Hyprland::current().context("Recording needs Hyprland")
}

/// What a source's id stands for.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub target: Target,
    pub area: Rect,
    /// The monitor it is on.
    pub monitor: Rect,
    pub refresh: f64,
    pub scale: f64,
    pub title: Option<String>,
}

pub fn find(id: &str) -> Result<Source> {
    let hyprland = hyprland()?;
    let monitors = hyprland.monitors()?;
    if let Some(address) = id.strip_prefix("window:") {
        let window = hyprland
            .window(address)?
            .context("The window is not there any more")?;
        return window_source(&window, &monitors);
    }
    let number = id.strip_prefix("screen:").unwrap_or_default();
    let monitor = monitors
        .iter()
        .find(|monitor| monitor.id.to_string() == number)
        // The toolbar's word for a monitor of no account.
        .or_else(|| monitors.iter().find(|monitor| monitor.focused))
        .context("There is no monitor to record")?;
    Ok(screen_source(monitor))
}

pub fn screen_source(monitor: &Monitor) -> Source {
    Source {
        target: Target::Screen(monitor.name.clone()),
        area: monitor.area(),
        monitor: monitor.area(),
        refresh: monitor.refresh_rate,
        scale: monitor.scale,
        title: None,
    }
}

fn window_source(window: &Window, monitors: &[Monitor]) -> Result<Source> {
    let monitor = monitors
        .iter()
        .find(|monitor| monitor.id == window.monitor)
        .or(monitors.first())
        .context("There is no monitor")?;
    Ok(Source {
        target: Target::Window(address(&window.address)?),
        area: window.area(),
        monitor: monitor.area(),
        refresh: monitor.refresh_rate,
        scale: monitor.scale,
        title: Some(window.title.clone()),
    })
}

fn address(text: &str) -> Result<u64> {
    u64::from_str_radix(text.trim_start_matches("0x"), 16).context("that is no window's address")
}

/// A picture of `target`.
pub fn still(context: &Context, target: &Target) -> Result<Still> {
    let mut held = lock(&context.state.stage.stills);
    if held.is_none() {
        *held = Some(Stills::open()?);
    }
    let Some(stills) = held.as_mut() else {
        bail!("pictures cannot be taken");
    };
    let taken = stills.take(target);
    if taken.is_err() {
        // Its connection may be what failed.
        *held = None;
    }
    taken
}

fn data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", BASE64.encode(png))
}

pub fn list(context: &Context, _call: &Call) -> Result<Value> {
    let hyprland = hyprland()?;
    let monitors = hyprland.monitors()?;
    let mut windows = hyprland.windows()?;
    windows.retain(|window| {
        window.mapped
            && !window.hidden
            && window.pid != i64::from(std::process::id())
            && !window.class.eq_ignore_ascii_case("screenforge")
    });
    windows.sort_by_key(|window| window.focus_history);

    let started = Instant::now();
    let picture = |target: &Target| {
        if started.elapsed() > PATIENCE {
            return None;
        }
        let still = still(context, target).ok()?;
        Some(data_url(&still.shrunk(THUMBNAIL).png().ok()?))
    };
    let screens = monitors.iter().map(|monitor| {
        json!({
            "id": format!("screen:{}", monitor.id),
            "name": monitor.label(),
            "thumbnail": null,
            "appIcon": null,
            "displayId": monitor.id.to_string(),
        })
    });
    let mut found: Vec<Value> = screens.collect();
    let classes: Vec<_> = windows.iter().map(|window| window.class.clone()).collect();
    let icons = overlay::on_main(&context.app, move || {
        classes.iter().map(|class| icon(class)).collect::<Vec<_>>()
    })
    .unwrap_or_default();
    for (index, window) in windows.iter().enumerate() {
        let shown = monitors
            .iter()
            .any(|monitor| window.pinned || monitor.shows(&window.workspace));
        // A window no one sees draws nothing new, but its last picture is there.
        let thumbnail = address(&window.address)
            .ok()
            .and_then(|address| picture(&Target::Window(address)));
        found.push(json!({
            "id": format!("window:{}", window.address),
            "name": window.title,
            "thumbnail": thumbnail,
            "appIcon": icons.get(index).cloned().flatten(),
            "appName": app_name(&window.class),
            "windowTitle": window.title,
            "isShown": shown,
        }));
    }
    Ok(Value::Array(found))
}

/// What an app calls itself, from what its windows do: "org.kde.dolphin" is Dolphin.
fn app_name(class: &str) -> String {
    let last = class.rsplit('.').next().unwrap_or(class);
    let last = last.split_whitespace().next().unwrap_or(last);
    let mut letters = last.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => class.to_owned(),
    }
}

/// An app's icon, as the desktop's theme has it.
fn icon(class: &str) -> Option<String> {
    let theme = gtk::IconTheme::default()?;
    let lower = class.to_lowercase();
    let names = [class.to_owned(), lower.clone(), desktop_icon(&lower)?];
    let pixbuf = names
        .iter()
        .find_map(|name| {
            theme
                .load_icon(name, 64, gtk::IconLookupFlags::FORCE_SIZE)
                .ok()
                .flatten()
        })
        .or_else(|| {
            let path = PathBuf::from(&names[2]);
            path.is_absolute()
                .then(|| gtk::gdk_pixbuf::Pixbuf::from_file_at_size(path, 64, 64).ok())
                .flatten()
        })?;
    Some(data_url(&pixbuf.save_to_bufferv("png", &[]).ok()?))
}

/// The icon that an app's menu entry names, or an empty name.
fn desktop_icon(class: &str) -> Option<String> {
    let home = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"));
    let system = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/share".to_owned());
    let folders = home
        .into_iter()
        .chain(system.split(':').map(PathBuf::from))
        .map(|folder| folder.join("applications"));
    for entry in folders
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let Some(name) = name.strip_suffix(".desktop") else {
            continue;
        };
        let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
        if name == class || entry_value(&text, "StartupWMClass").to_lowercase() == class {
            return Some(entry_value(&text, "Icon").to_owned());
        }
    }
    Some(String::new())
}

fn entry_value<'a>(text: &'a str, key: &str) -> &'a str {
    text.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
        .unwrap_or_default()
        .trim()
}

pub fn displays(_context: &Context, _call: &Call) -> Result<Value> {
    let Some(hyprland) = Hyprland::current() else {
        return Ok(json!([]));
    };
    Ok(hyprland.monitors()?.iter().map(describe).collect())
}

pub fn describe(monitor: &Monitor) -> Value {
    let area = monitor.area();
    json!({
        "id": monitor.id,
        "label": monitor.label(),
        "width": area.width.round(),
        "height": area.height.round(),
        "isPrimary": false,
    })
}

pub fn for_display(_context: &Context, call: &Call) -> Result<Value> {
    let id: i64 = call.get(0)?;
    let there = hyprland()?
        .monitors()?
        .iter()
        .any(|monitor| monitor.id == id);
    Ok(json!(there.then(|| format!("screen:{id}"))))
}

/// Brings the window to record to the front.
pub fn focus(_context: &Context, call: &Call) -> Result<Value> {
    let wanted: Value = call.get(0)?;
    if let Some(address) = wanted["sourceId"]
        .as_str()
        .and_then(|id| id.strip_prefix("window:"))
    {
        hyprland()?.focus(address)?;
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_have_a_name_to_show() {
        assert_eq!(app_name("org.kde.dolphin"), "Dolphin");
        assert_eq!(app_name("firefox"), "Firefox");
        assert_eq!(app_name(""), "");
    }

    #[test]
    fn menu_entries_are_read() {
        let text = "[Desktop Entry]\nName=X\nIcon=some-icon \nStartupWMClass=Some\n";
        assert_eq!(entry_value(text, "Icon"), "some-icon");
        assert_eq!(entry_value(text, "Exec"), "");
    }

    #[test]
    fn addresses_are_hexadecimal() {
        assert_eq!(address("0x10").unwrap(), 16);
        assert!(address("window").is_err());
    }
}
