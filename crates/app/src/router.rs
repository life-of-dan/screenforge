//! Which channel does what. The channels are those of `electron/channels.ts`.

use std::sync::Arc;

use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter};

use crate::call::Call;
use crate::state::State;
use crate::{captions, export, files, projects, system, windows};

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
    ("app:focus-window", system::nothing),
    ("app:get-app-version", system::version),
    ("app:get-log-file-path", system::log_path),
    ("app:get-startup-permission-statuses", system::permissions),
    ("app:minimize-to-dock", windows::hide_main),
    ("app:open-external-url", system::open_url),
    // Linux has none of these: they ask macOS and Windows for permissions.
    ("app:open-system-settings", system::nothing),
    ("app:prepare-recording-start-permissions", system::nothing),
    ("app:prepare-screenshot-permissions", system::nothing),
    ("app:quit", system::quit),
    ("app:read-log-file", system::read_log),
    ("app:relaunch", system::relaunch),
    ("app:request-media-access", system::granted),
    ("app:request-screen-access", system::granted),
    ("app:save-screenshot", files::save_screenshot),
    ("app:show-main", windows::show_main),
    ("app:show-toolbar", system::no_recording),
    ("app:system-warning", system::warn),
    ("app:write-diagnostic-log", system::write_log),
    ("capture-shortcuts:get", system::no_shortcuts),
    ("captions:cancel", captions::cancel),
    ("captions:export-srt", captions::export_srt),
    ("captions:model-status", captions::model_status),
    ("captions:transcribe", captions::transcribe),
    ("director:cancel-sign-in", system::nothing),
    ("director:get-account", system::signed_out),
    ("director:sign-out", system::nothing),
    ("export:cancel", export::cancel),
    ("export:file-exists", export::file_exists),
    ("export:get-stats", export::stats),
    ("export:pick-path", export::pick_path),
    // Rendering ahead is for the old exporter, which needs the head start.
    ("export:prerender-pace", system::nothing),
    ("export:prerender-power", system::no),
    ("export:prerender-start", system::no),
    ("export:prerender-stop", system::nothing),
    ("export:probe-source", export::probe),
    ("export:render", export::render),
    ("export:reveal-in-folder", export::reveal),
    ("export:suggest-path", export::suggest_path),
    ("features:get", system::features),
    ("ffmpeg:setup-status", system::ffmpeg_status),
    ("import:pick", files::import),
    ("import:pick-for-insert", files::import),
    ("library:delete", projects::delete),
    ("library:get-all", projects::all),
    ("library:save", projects::save),
    ("music:save", files::save_music),
    ("presets:delete", projects::delete_preset),
    ("presets:get-all", projects::presets),
    ("presets:save", projects::save_preset),
    ("recording:activate-append-mode", system::no_recording),
    ("recording:clear-append-mode", system::nothing),
    ("recording:get-append-mode", system::no),
    ("recording:get-backend", system::no_backend),
    (
        "recording:get-system-audio-support",
        system::no_system_audio,
    ),
    ("screenshot:copy", files::copy_screenshot),
    ("screenshot:take-area", system::no_recording),
    ("settings:get", projects::settings),
    ("settings:save", projects::save_settings),
    ("share:cancel", system::nothing),
    ("share:can-resume", system::no),
    ("share:get-library", system::no_shares),
    ("share:get-state", system::no_share),
    ("share:refresh-library", system::no_shares),
    ("updater:check-now", system::updater),
    ("updater:get-state", system::updater),
    ("whats-new:launch", system::launch),
];

/// What the Electron app does and this one does not yet, by the start of its channels.
pub static NOT_YET: &[(&str, &str)] = &[
    ("app:get-toolbar-layout", "Recording"),
    ("app:set-toolbar-", "Recording"),
    ("area-selector:", "Recording"),
    ("camera-preview:", "Recording"),
    ("capture-shortcuts:toolbar-recording", "Recording"),
    ("director:sign-in", "Sharing"),
    ("display-picker:", "Recording"),
    // The old exporter's, which renders in a page.
    ("export:c", "The old exporter"),
    ("export:init-muxer", "The old exporter"),
    ("export:prerender-status", "The old exporter"),
    ("export:run-capture", "The old exporter"),
    ("export:start", "The old exporter"),
    ("export:write-", "The old exporter"),
    ("ffmpeg:install", "Installing FFmpeg"),
    ("onboarding:", "Onboarding"),
    ("recording:concat", "Adding to a recording"),
    ("recording:reencode", "Adding to a recording"),
    ("recording:", "Recording"),
    ("scene-overlay:", "Recording"),
    ("screenshot:capture", "Recording"),
    ("share:", "Sharing"),
    ("sources:", "Recording"),
    ("teleprompter:", "Recording"),
    ("updater:restart-to-apply-update", "Updating itself"),
    ("whats-new:consume-on-launch", "The main process's decision"),
];

pub fn handler(channel: &str) -> Result<Handler> {
    if let Some((_, handler)) = ROUTES.iter().find(|(name, _)| *name == channel) {
        return Ok(*handler);
    }
    match NOT_YET.iter().find(|(start, _)| channel.starts_with(start)) {
        Some((_, what)) => bail!("{what} is not in the Rust app yet"),
        None => bail!("there is no channel \"{channel}\""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = include_str!("../../../electron/channels.ts");

    /// The channels of `electron/channels.ts`.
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
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../electron/modules");
        let mut bridges = String::new();
        for module in std::fs::read_dir(root).unwrap() {
            let bridge = module.unwrap().path().join("bridge.ts");
            bridges.push_str(&std::fs::read_to_string(bridge).unwrap());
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
    fn every_channel_the_pages_call_is_answered_or_known_to_be_missing() {
        let called = called();
        assert!(called.len() > 100, "{}", called.len());
        for channel in called {
            if let Err(error) = handler(channel) {
                let said = error.to_string();
                assert!(said.ends_with("not in the Rust app yet"), "{said}");
            }
        }
    }

    #[test]
    fn every_route_is_a_channel_and_is_there_once() {
        // Those only this app has.
        let own = ["export:render", "whats-new:launch"];
        let channels = channels();
        let mut seen = std::collections::HashSet::new();
        for (name, _) in ROUTES {
            assert!(channels.contains(name) || own.contains(name), "{name}");
            assert!(seen.insert(name), "{name} is there twice");
        }
        assert!(handler("no:such").is_err());
    }

    #[test]
    fn nothing_is_listed_as_missing_for_no_channel() {
        let channels = channels();
        for (start, _) in NOT_YET {
            assert!(
                channels.iter().any(|name| name.starts_with(start)),
                "{start}"
            );
        }
    }
}
