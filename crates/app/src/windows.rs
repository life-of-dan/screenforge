//! The app's windows. Each is the same page with another `#hash`, as in the Electron app.

use anyhow::Result;
use serde_json::Value;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::call::Call;
use crate::router::Context;
use crate::state::State;

pub const MAIN: &str = "main";

pub fn open_main(app: &AppHandle, state: &State) -> Result<WebviewWindow> {
    // Hyprland draws its own borders, and a title bar inside them would be a second frame.
    let tiled = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some();
    let address = serde_json::to_string(&state.media.base())?;
    let window = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("Screenforge")
        .inner_size(1536.0, 960.0)
        .min_inner_size(960.0, 600.0)
        .decorations(!tiled)
        .background_color(tauri::window::Color(5, 5, 7, 255))
        // Dropped files go to the page, which asks for their bytes.
        .disable_drag_drop_handler()
        .initialization_script(format!("window.__SCREENFORGE_MEDIA__ = {address};"))
        .on_navigation(is_own_page)
        .build()?;
    Ok(window)
}

/// The windows show the app's pages and nothing else.
fn is_own_page(url: &tauri::Url) -> bool {
    match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        // Vite's server, in development.
        "http" => {
            cfg!(not(feature = "bundled"))
                && url.host_str() == Some("127.0.0.1")
                && url.port() == Some(5183)
        }
        _ => false,
    }
}

/// The desktop's font, as GTK has it. Only on the main thread.
#[cfg(target_os = "linux")]
pub fn ui_font() -> Option<String> {
    use gtk::prelude::GtkSettingsExt;
    let described = gtk::Settings::default()?.gtk_font_name()?;
    let family = gtk::pango::FontDescription::from_string(&described).family()?;
    Some(family.split(',').next()?.trim().to_owned())
}

#[cfg(not(target_os = "linux"))]
pub fn ui_font() -> Option<String> {
    None
}

pub fn raise(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn show_main(context: &Context, _call: &Call) -> Result<Value> {
    raise(&context.app);
    Ok(Value::Null)
}

pub fn hide_main(context: &Context, _call: &Call) -> Result<Value> {
    if let Some(window) = context.app.get_webview_window(MAIN) {
        window.minimize()?;
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_go_nowhere_else() {
        let own = |url: &str| is_own_page(&url.parse().unwrap());
        assert!(own("tauri://localhost/index.html#toolbar"));
        for url in [
            "https://example.com/",
            "file:///etc/passwd",
            "http://127.0.0.1:80/",
            "tauri://x/",
        ] {
            assert!(!own(url), "{url}");
        }
    }
}
