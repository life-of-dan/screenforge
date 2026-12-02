//! Which channel does what. The channels are those of `bridge/channels.ts`.

use std::sync::Arc;

use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter};

use crate::call::Call;
use crate::state::State;
use crate::{
    captions, export, files, live, notes, onboarding, pickers, previews, projects, recording,
    screenshot, sources, system, toolbar,
};

/// What a handler works with.
pub struct Context {
    pub app: AppHandle,
    /// The page that asks.
    pub window: String,
    pub state: Arc<State>,
}

impl Context {
    /// Tells the page that asked.
    pub fn tell(&self, channel: &str, payload: impl Serialize + Clone) {
        let _ = self.app.emit_to(self.window.as_str(), channel, payload);
    }
}

type Handler = fn(&Context, &Call) -> Result<Value>;

/// Handlers run on threads of their own, so they may block.
pub static ROUTES: &[(&str, Handler)] = &[
    ("app:drag-window", notes::drag),
    ("app:focus-window", sources::focus),
    ("app:get-app-version", system::version),
    ("app:minimize-to-dock", toolbar::put_away),
    ("app:open-external-url", system::open_url),
    ("app:save-screenshot", files::save_screenshot),
    (
        "app:set-toolbar-mouse-interactivity",
        toolbar::set_interactive,
    ),
    ("app:set-toolbar-shape", toolbar::set_shape),
    ("app:show-main", toolbar::show_main),
    ("app:show-toolbar", toolbar::show),
    ("app:system-warning", system::warn),
    ("app:write-diagnostic-log", system::write_log),
    ("area-selector:cancel", pickers::cancel),
    ("area-selector:confirm", pickers::confirm_area),
    ("area-selector:open", pickers::area),
    ("camera-preview:close", notes::close_camera),
    ("camera-preview:picture", notes::camera_picture),
    ("capture-shortcuts:get", system::no_shortcuts),
    ("capture-shortcuts:toolbar-recording", toolbar::set_busy),
    ("captions:cancel", captions::cancel),
    ("captions:model-status", captions::model_status),
    ("captions:transcribe", captions::transcribe),
    ("devices:cameras", recording::cameras),
    ("devices:close-camera", recording::close_camera),
    ("devices:close-microphone", recording::close_microphone),
    ("devices:microphones", recording::microphones),
    ("devices:open-camera", recording::open_camera),
    ("devices:open-microphone", recording::open_microphone),
    ("display-picker:cancel", pickers::cancel),
    ("display-picker:confirm", pickers::confirm_display),
    ("display-picker:get-target", pickers::display_target),
    ("display-picker:open", pickers::display),
    ("export:cancel", export::cancel),
    ("export:file-exists", export::file_exists),
    ("export:get-stats", export::stats),
    ("export:pick-path", export::pick_path),
    ("export:probe-source", export::probe),
    ("export:render", export::render),
    ("export:reveal-in-folder", export::reveal),
    ("export:suggest-path", export::suggest_path),
    ("ffmpeg:setup-status", system::ffmpeg_status),
    ("import:pick", files::import),
    ("import:pick-for-insert", files::import),
    ("library:delete", projects::delete),
    ("library:get-all", projects::all),
    ("library:save", projects::save),
    ("live:answer", live::answered),
    ("live:apply", live::apply),
    ("live:ready", live::ready),
    ("live:save", live::save),
    ("live:undo", live::undo),
    ("music:save", files::save_music),
    ("onboarding:finish", onboarding::finish),
    ("onboarding:resize", onboarding::resize),
    ("presets:delete", projects::delete_preset),
    ("presets:get-all", projects::presets),
    ("presets:save", projects::save_preset),
    ("preview:frame", export::frame),
    ("preview:source", previews::source),
    ("recording:activate-append-mode", recording::activate_append),
    ("recording:clear-append-mode", recording::clear_append),
    ("recording:concat", recording::concat),
    ("recording:discard", recording::discard),
    ("recording:failed", recording::failed),
    ("recording:finished", recording::finished),
    ("recording:get-append-mode", recording::append),
    (
        "recording:get-system-audio-support",
        recording::system_audio,
    ),
    ("recording:hide-toolbar", recording::under_way),
    ("recording:pause", recording::pause),
    ("recording:processing", recording::processing),
    ("recording:reencode", recording::reencode),
    ("recording:resume", recording::resume),
    ("recording:start", recording::start),
    ("recording:stop", recording::stop),
    ("scene-overlay:close", notes::scenes_close),
    ("scene-overlay:open", notes::scenes_open),
    (
        "scene-overlay:open-teleprompter-below",
        notes::teleprompter_below,
    ),
    ("scene-overlay:resize", notes::scenes_resize),
    ("scene-overlay:update-scene", notes::scene_changed),
    ("screenshot:capture", screenshot::capture),
    ("screenshot:copy", screenshot::copy),
    ("screenshot:read", screenshot::read),
    ("screenshot:take-area", screenshot::take_area_call),
    ("settings:get", projects::settings),
    ("settings:save", projects::save_settings),
    ("sources:displays", sources::displays),
    ("sources:get", sources::list),
    ("sources:source-for-display", sources::for_display),
    ("teleprompter:close", notes::teleprompter_close),
    ("teleprompter:toggle", notes::toggle_teleprompter),
    ("whats-new:launch", system::launch),
    ("window-picker:cancel", pickers::cancel),
    ("window-picker:confirm", pickers::confirm_window),
    ("window-picker:open", pickers::window),
    ("window-picker:windows", pickers::windows_under),
];

pub fn handler(channel: &str) -> Result<Handler> {
    if let Some((_, handler)) = ROUTES.iter().find(|(name, _)| *name == channel) {
        return Ok(*handler);
    }
    bail!("there is no channel \"{channel}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = include_str!("../bridge/channels.ts");

    /// The channels of `bridge/channels.ts`.
    fn channels() -> Vec<&'static str> {
        SOURCE
            .lines()
            .filter_map(|line| {
                let (_, quoted) = line.trim().split_once(": '")?;
                quoted.strip_suffix("',")
            })
            .filter(|name| name.contains(':'))
            .collect()
    }

    /// Those the pages call, rather than hear on.
    fn called() -> Vec<&'static str> {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/bridge/modules");
        let mut bridges = String::new();
        for module in std::fs::read_dir(root).unwrap() {
            bridges.push_str(&std::fs::read_to_string(module.unwrap().path()).unwrap());
        }
        // A bridge names a channel as CH.module.NAME; the list of them as NAME: 'module:name'.
        let mut called = Vec::new();
        let mut module = "";
        for line in SOURCE.lines().map(str::trim) {
            if let Some(name) = line.strip_suffix(": {") {
                module = name;
            } else if let Some((name, quoted)) = line.split_once(": '") {
                let spelled = format!("CH.{module}.{name}");
                let calls = bridges
                    .match_indices(&spelled)
                    .filter(|(at, _)| {
                        // Not the start of a longer name.
                        !bridges[at + spelled.len()..]
                            .starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
                    })
                    .any(|(at, _)| {
                        let before = &bridges[..at];
                        let of = |kind: &str| before.rfind(kind).unwrap_or(0);
                        of("createInvokeBridge").max(of("createSendBridge"))
                            > of("createSubscription").max(of("createVoidSubscription"))
                    });
                if calls {
                    called.extend(quoted.strip_suffix("',"));
                }
            }
        }
        called
    }

    #[test]
    fn every_channel_the_pages_call_is_answered() {
        let called = called();
        assert!(called.len() > 60, "{}", called.len());
        for channel in called {
            assert!(handler(channel).is_ok(), "{channel}");
        }
    }

    #[test]
    fn every_route_is_a_channel_and_is_there_once() {
        // Those that `main.ts` calls by name.
        let own = [
            "app:drag-window",
            "camera-preview:picture",
            "devices:",
            "export:render",
            "live:",
            "preview:",
            "screenshot:read",
            "whats-new:launch",
            "window-picker:",
        ];
        let channels = channels();
        let mut seen = std::collections::HashSet::new();
        for (name, _) in ROUTES {
            let ours = own.iter().any(|start| name.starts_with(start));
            assert!(channels.contains(name) || ours, "{name}");
            assert!(seen.insert(name), "{name} is there twice");
        }
        assert!(handler("no:such").is_err());
    }
}
