use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::de::DeserializeOwned;

use crate::model::{Keyboard, Monitor, Point, Window};

const TIMEOUT: Duration = Duration::from_secs(1);
/// Bigger than any answer asked for here; past it the socket is not Hyprland's.
const MAX_ANSWER: u64 = 8 * 1024 * 1024;

/// The running Hyprland session.
#[derive(Debug, Clone)]
pub struct Hyprland {
    dir: PathBuf,
}

/// The folder with the sockets of the session `signature` names.
pub fn socket_dir(runtime_dir: Option<&Path>, signature: &str) -> Option<PathBuf> {
    let signature = signature.trim();
    // It becomes part of a path.
    if signature.is_empty() || signature.contains('/') || signature.contains("..") {
        return None;
    }
    runtime_dir.map(|dir| dir.join("hypr").join(signature))
}

impl Hyprland {
    /// The session this program runs in, or `None` outside Hyprland.
    pub fn current() -> Option<Self> {
        let signature = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
        let dir = socket_dir(runtime.as_deref(), &signature)?;
        dir.join(".socket.sock").exists().then_some(Self { dir })
    }

    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Sends one command (such as `j/cursorpos`). Each is its own connection: write the command,
    /// then read until Hyprland closes it.
    pub(crate) fn request(&self, command: &str) -> Result<String> {
        let path = self.dir.join(".socket.sock");
        let mut socket = UnixStream::connect(&path)
            .with_context(|| format!("Hyprland is not listening at {}", path.display()))?;
        socket.set_read_timeout(Some(TIMEOUT))?;
        socket.set_write_timeout(Some(TIMEOUT))?;
        socket.write_all(command.as_bytes())?;
        let mut answer = String::new();
        socket.take(MAX_ANSWER).read_to_string(&mut answer)?;
        if answer.len() as u64 == MAX_ANSWER {
            bail!("Hyprland's answer to \"{command}\" is too long");
        }
        Ok(answer)
    }

    fn ask<T: DeserializeOwned>(&self, command: &str) -> Result<T> {
        let answer = self.request(command)?;
        serde_json::from_str(&answer)
            .with_context(|| format!("Hyprland's answer to \"{command}\" was not understood"))
    }

    pub fn monitors(&self) -> Result<Vec<Monitor>> {
        self.ask("j/monitors")
    }

    pub fn windows(&self) -> Result<Vec<Window>> {
        self.ask("j/clients")
    }

    /// The window with that address, if it is still there.
    pub fn window(&self, address: &str) -> Result<Option<Window>> {
        Ok(self
            .windows()?
            .into_iter()
            .find(|window| window.address == address))
    }

    /// Brings a window to the front, with the keyboard.
    pub fn focus(&self, address: &str) -> Result<()> {
        let digits = address.strip_prefix("0x").unwrap_or(address);
        // It becomes part of a command.
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            bail!("\"{address}\" is not a window's address");
        }
        // Hyprland 0.55 and later run Lua; those before it, words of their own.
        let ways = [
            format!("dispatch hl.dsp.focus({{window='address:0x{digits}'}})"),
            format!("dispatch focuswindow address:0x{digits}"),
        ];
        for way in ways {
            if self.request(&way)?.trim() == "ok" {
                return Ok(());
            }
        }
        bail!("Hyprland did not focus the window")
    }

    /// The keyboard whose layout counts.
    pub fn keyboard(&self) -> Result<Option<Keyboard>> {
        #[derive(serde::Deserialize)]
        struct Devices {
            keyboards: Vec<Keyboard>,
        }
        let mut keyboards = self.ask::<Devices>("j/devices")?.keyboards;
        keyboards.sort_by_key(|keyboard| !keyboard.main);
        Ok(keyboards.into_iter().next())
    }

    /// Whether a tap on a touchpad is a click.
    pub fn taps(&self) -> Result<bool> {
        let option: serde_json::Value = self.ask("j/getoption input:touchpad:tap-to-click")?;
        // Hyprland before 0.57 answers with a number.
        Ok(option["bool"] != false && option["int"] != 0)
    }

    /// The pointer, in the desktop's logical coordinates.
    pub fn pointer(&self) -> Result<Point> {
        self.ask("j/cursorpos")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    fn answering(answer: &'static str) -> (tempfile::TempDir, Hyprland) {
        let dir = tempfile::tempdir().unwrap();
        let listener = UnixListener::bind(dir.path().join(".socket.sock")).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut buffer = [0; 64];
                let _ = stream.read(&mut buffer);
                let _ = stream.write_all(answer.as_bytes());
            }
        });
        let hyprland = Hyprland::at(dir.path());
        (dir, hyprland)
    }

    #[test]
    fn reads_the_pointer() {
        let (_dir, hyprland) = answering(r#"{"x": 1395, "y": 824}"#);
        assert_eq!(
            hyprland.pointer().unwrap(),
            Point {
                x: 1395.0,
                y: 824.0
            }
        );
    }

    #[test]
    fn the_main_keyboard_is_the_one_that_counts() {
        let (_dir, hyprland) = answering(
            r#"{"mice":[],"keyboards":[{"layout":"us","main":false},
                {"layout":"de","options":"ctrl:nocaps","main":true}]}"#,
        );
        let keyboard = hyprland.keyboard().unwrap().unwrap();
        assert_eq!(
            (keyboard.layout.as_str(), keyboard.options.as_str()),
            ("de", "ctrl:nocaps")
        );
    }

    #[test]
    fn only_an_address_is_put_in_a_command() {
        let (_dir, hyprland) = answering("ok");
        assert!(hyprland.focus("0x56aF").is_ok());
        for bad in ["", "0x", "0x1'})", "1 2", "window"] {
            assert!(hyprland.focus(bad).is_err(), "{bad}");
        }
        let (_dir, hyprland) = answering("error: no");
        assert!(hyprland.focus("0x1").is_err());
    }

    #[test]
    fn taps_are_clicks_unless_turned_off() {
        for (answer, taps) in [
            (r#"{"option":"x","bool":true,"set":false}"#, true),
            (r#"{"option":"x","bool":false,"set":true}"#, false),
            (r#"{"option":"x","int":0,"set":true}"#, false),
            (r#"{"option":"x","int":1,"set":true}"#, true),
        ] {
            let (_dir, hyprland) = answering(answer);
            assert_eq!(hyprland.taps().unwrap(), taps, "{answer}");
        }
    }

    #[test]
    fn an_answer_it_cannot_read_is_an_error() {
        let (_dir, hyprland) = answering("unknown request");
        assert!(hyprland.monitors().is_err());
    }

    #[test]
    fn a_signature_cannot_name_another_folder() {
        let runtime = Path::new("/run/user/1000");
        assert!(socket_dir(Some(runtime), "abc_1_2").is_some());
        for bad in ["", "../x", "a/b", ".."] {
            assert!(socket_dir(Some(runtime), bad).is_none(), "{bad}");
        }
    }
}
