//! How another program reaches the running app: over a socket in the data folder, which only this
//! user can open. What is open in the app has changes that are not on disk, so its edits go through
//! it.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::edit::EditOperation;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Request {
    /// Saves what is open and not saved yet, so that what is on disk is what is seen.
    Flush { project: String },
    Edit {
        project: String,
        revision: String,
        operations: Vec<EditOperation>,
    },
    /// Takes the last edit back.
    Undo { project: String },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reply {
    Done(Value),
    Refused(String),
}

/// More than any request is.
const LONGEST: u64 = 16 * 1024 * 1024;

pub fn socket(data_dir: &Path) -> PathBuf {
    data_dir.join("app.sock")
}

#[cfg(unix)]
mod unix {
    use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::Arc;
    use std::time::Duration;

    use anyhow::{Context, bail};

    use super::*;
    use crate::threads::{self, Role};

    /// Asks the app. None when it is not running.
    pub fn ask(data_dir: &Path, request: &Request) -> Result<Option<Value>> {
        let mut stream = match UnixStream::connect(socket(data_dir)) {
            Ok(stream) => stream,
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::NotFound | ErrorKind::ConnectionRefused
                ) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error).context("reaching the app"),
        };
        stream.set_read_timeout(Some(Duration::from_secs(30)))?;
        serde_json::to_writer(&mut stream, request)?;
        stream.write_all(b"\n")?;
        let mut line = String::new();
        BufReader::new(stream.take(LONGEST))
            .read_line(&mut line)
            .context("the app does not answer")?;
        match serde_json::from_str(&line).context("the app did not answer")? {
            Reply::Done(value) => Ok(Some(value)),
            Reply::Refused(why) => bail!(why),
        }
    }

    type Answer = dyn Fn(Request) -> Result<Value> + Send + Sync;

    /// Answers requests, each on a thread of its own, for as long as the program runs.
    pub fn listen(
        data_dir: &Path,
        answer: impl Fn(Request) -> Result<Value> + Send + Sync + 'static,
    ) -> Result<()> {
        let path = socket(data_dir);
        if UnixStream::connect(&path).is_ok() {
            bail!("another Screenforge uses {}", data_dir.display());
        }
        // Left over from one that did not end well.
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)
            .with_context(|| format!("listening at {}", path.display()))?;
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        let answer: Arc<Answer> = Arc::new(answer);
        threads::spawn("sf-live", Role::Background, move || {
            for stream in listener.incoming().flatten() {
                let answer = Arc::clone(&answer);
                let _ = threads::spawn("sf-live-ask", Role::Background, move || {
                    let _ = serve(stream, &*answer);
                });
            }
        })?;
        Ok(())
    }

    fn serve(stream: UnixStream, answer: &Answer) -> Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut line = String::new();
        BufReader::new((&stream).take(LONGEST)).read_line(&mut line)?;
        let answered = serde_json::from_str(&line)
            .context("that is no request")
            .and_then(answer);
        let reply = match answered {
            Ok(value) => Reply::Done(value),
            Err(error) => Reply::Refused(format!("{error:#}")),
        };
        serde_json::to_writer(&stream, &reply)?;
        (&stream).write_all(b"\n")?;
        Ok(())
    }
}

#[cfg(unix)]
pub use unix::{ask, listen};

#[cfg(not(unix))]
pub fn ask(_data_dir: &Path, _request: &Request) -> Result<Option<Value>> {
    Ok(None)
}

#[cfg(not(unix))]
pub fn listen(
    _data_dir: &Path,
    _answer: impl Fn(Request) -> Result<Value> + Send + Sync + 'static,
) -> Result<()> {
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use anyhow::bail;
    use serde_json::json;

    fn flush(project: &str) -> Request {
        Request::Flush {
            project: project.into(),
        }
    }

    #[test]
    fn the_app_is_asked_and_answers() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(ask(dir.path(), &flush("a")).unwrap(), None);
        // One that crashed leaves its socket.
        drop(std::os::unix::net::UnixListener::bind(socket(dir.path())).unwrap());
        assert_eq!(ask(dir.path(), &flush("a")).unwrap(), None);

        listen(dir.path(), |request| match request {
            Request::Flush { project } if project == "a" => Ok(json!({ "open": true })),
            _ => bail!("it is not there"),
        })
        .unwrap();
        let answer = ask(dir.path(), &flush("a")).unwrap();
        assert_eq!(answer, Some(json!({ "open": true })));
        let refused = ask(dir.path(), &flush("b")).unwrap_err();
        assert_eq!(refused.to_string(), "it is not there");
        assert!(listen(dir.path(), |_| Ok(Value::Null)).is_err());
    }

    #[test]
    fn only_the_user_can_reach_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        listen(dir.path(), |_| Ok(Value::Null)).unwrap();
        let mode = std::fs::metadata(socket(dir.path()))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
