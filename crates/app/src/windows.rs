//! The app's windows. Each is the same page with another `#hash`, as in the Electron app.

use anyhow::Result;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};

use crate::onboarding::ONBOARDING;
use crate::state::State;

pub const MAIN: &str = "main";

pub fn open_main(app: &AppHandle, state: &State) -> Result<WebviewWindow> {
    // Hyprland draws its own borders, and a title bar inside them would be a second frame.
    let tiled = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some();
    let builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("Screenforge")
        .inner_size(1536.0, 960.0)
        .min_inner_size(960.0, 600.0)
        .decorations(!tiled)
        .background_color(tauri::window::Color(5, 5, 7, 255));
    Ok(page_of_the_app(builder, state)?.build()?)
}

/// What every window of the app has in common.
pub fn page_of_the_app<'a>(
    builder: WebviewWindowBuilder<'a, Wry, AppHandle>,
    state: &State,
) -> Result<WebviewWindowBuilder<'a, Wry, AppHandle>> {
    let address = serde_json::to_string(&state.media.base())?;
    Ok(builder
        // Dropped files go to the page, which asks for their bytes.
        .disable_drag_drop_handler()
        .initialization_script(format!("window.__SCREENFORGE_MEDIA__ = {address};"))
        .on_navigation(is_own_page))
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
    // Before the first use is over there is no main window.
    let window = app
        .get_webview_window(MAIN)
        .or_else(|| app.get_webview_window(ONBOARDING));
    if let Some(window) = window {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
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
