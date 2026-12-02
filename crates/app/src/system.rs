//! The app itself: its version, log, notices, and answers for what this app does not have.

use anyhow::{Result, bail};
use screenforge_media::Ffmpeg;
use serde_json::{Value, json};

use crate::call::Call;
use crate::projects;
use crate::router::Context;

pub fn no_shortcuts(_context: &Context, _call: &Call) -> Result<Value> {
    Ok(json!({}))
}

pub fn ffmpeg_status(_context: &Context, _call: &Call) -> Result<Value> {
    Ok(json!({ "available": Ffmpeg::find().is_ok() }))
}

pub fn version(_context: &Context, _call: &Call) -> Result<Value> {
    Ok(json!(env!("CARGO_PKG_VERSION")))
}

pub fn launch(context: &Context, _call: &Call) -> Result<Value> {
    Ok(projects::launch(context))
}

pub fn write_log(context: &Context, call: &Call) -> Result<Value> {
    let scope: String = call.get(0)?;
    let text = match call.get::<Option<Value>>(1)? {
        Some(payload) => format!("[page] {scope} {payload}"),
        None => format!("[page] {scope}"),
    };
    context.state.log.info(&text);
    Ok(Value::Null)
}

pub fn warn(context: &Context, call: &Call) -> Result<Value> {
    notify(context, &call.get::<String>(0)?);
    Ok(Value::Null)
}

pub fn notify(context: &Context, message: &str) {
    context.state.log.info(&format!("[notice] {message}"));
    let shown = notify_rust::Notification::new()
        .appname("Screenforge")
        .summary("Screenforge")
        .body(&plain(message))
        .icon("screenforge")
        .show();
    if let Err(error) = shown {
        context
            .state
            .log
            .error(&format!("no notice could be shown: {error}"));
    }
}

/// Notification bodies may hold markup; messages do not.
fn plain(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Web and mail links only: never a file or a program.
pub fn open_url(context: &Context, call: &Call) -> Result<Value> {
    let url: String = call.get(0)?;
    if !is_web_or_mail(&url) {
        context.state.log.info("refused to open a link");
        bail!("that link is not a web or mail address");
    }
    tauri_plugin_opener::open_url(&url, None::<&str>)?;
    Ok(Value::Null)
}

fn is_web_or_mail(url: &str) -> bool {
    tauri::Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "https" | "http" | "mailto"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_mail_links_are_opened() {
        for url in [
            "https://example.com/a?b",
            "HTTP://example.com",
            "mailto:a@b.c",
        ] {
            assert!(is_web_or_mail(url), "{url}");
        }
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "/bin/sh",
            "smb://x",
            "",
        ] {
            assert!(!is_web_or_mail(url), "{url}");
        }
    }

    #[test]
    fn notices_hold_no_markup() {
        assert_eq!(plain("a <b> & c"), "a &lt;b&gt; &amp; c");
    }
}
