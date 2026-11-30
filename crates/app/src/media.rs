//! Serves recordings to the app's pages.
//!
//! WebKitGTK plays video only over HTTP: it refuses Tauri's own schemes. So this listens on the
//! loopback interface, where any program on the machine can knock, and answers only those that
//! know a secret made at start-up, with only media files, read-only.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use percent_encoding::percent_decode_str;

/// The pages' own origins. The second is Vite's server, in development.
const ORIGINS: &[&str] = if cfg!(feature = "bundled") {
    &["tauri://localhost"]
} else {
    &["tauri://localhost", "http://127.0.0.1:5183"]
};

pub struct MediaServer {
    address: SocketAddr,
    secret: String,
}

impl MediaServer {
    pub fn start() -> Result<Self> {
        let mut random = [0_u8; 24];
        getrandom::fill(&mut random).map_err(|error| anyhow!("no randomness: {error}"))?;
        let secret: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let server = Self {
            address: listener.local_addr()?,
            secret,
        };
        let gate = Arc::new(Gate {
            host: server.address.to_string(),
            prefix: format!("/{}/", server.secret),
        });
        std::thread::Builder::new()
            .name("sf-media".into())
            .spawn(move || {
                for connection in listener.incoming().flatten() {
                    let gate = Arc::clone(&gate);
                    // A thread each: a player keeps few connections and reads at its own pace.
                    let _ = std::thread::Builder::new()
                        .name("sf-media-file".into())
                        // An error is it going away, as players do when they seek.
                        .spawn(move || gate.answer(connection));
                }
            })?;
        Ok(server)
    }

    /// What a file's percent-encoded path is put after.
    pub fn base(&self) -> String {
        format!("http://{}/{}/", self.address, self.secret)
    }
}

struct Gate {
    host: String,
    prefix: String,
}

#[derive(Debug, Default, PartialEq)]
struct Request {
    method: String,
    path: String,
    host: String,
    origin: Option<String>,
    range: Option<String>,
}

impl Request {
    fn read(from: impl Read) -> Option<Self> {
        // Enough for any path a file can have, encoded.
        let mut lines = BufReader::new(from.take(32 * 1024)).lines();
        let first = lines.next()?.ok()?;
        let mut words = first.split(' ');
        let mut request = Self {
            method: words.next()?.to_owned(),
            path: words.next()?.to_owned(),
            ..Self::default()
        };
        for line in lines {
            let line = line.ok()?;
            if line.is_empty() {
                return Some(request);
            }
            let (name, value) = line.split_once(':')?;
            let value = value.trim().to_owned();
            match name.to_ascii_lowercase().as_str() {
                "host" => request.host = value,
                "origin" => request.origin = Some(value),
                "range" => request.range = Some(value),
                _ => {}
            }
        }
        None
    }
}

impl Gate {
    fn answer(&self, mut connection: TcpStream) -> Result<()> {
        connection.set_read_timeout(Some(Duration::from_secs(10)))?;
        let Some(request) = Request::read(&connection) else {
            return Ok(());
        };
        let file = match self.admit(&request) {
            Ok(file) => file,
            Err(status) => {
                write!(
                    connection,
                    "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )?;
                return Ok(());
            }
        };
        let cors = match &request.origin {
            Some(origin) => format!(
                "Access-Control-Allow-Origin: {origin}\r\n\
                 Access-Control-Allow-Headers: Range\r\n\
                 Access-Control-Expose-Headers: Accept-Ranges, Content-Length, Content-Range\r\n"
            ),
            None => String::new(),
        };
        let common = format!(
            "{cors}Vary: Origin\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
             Connection: close\r\n"
        );
        if request.method == "OPTIONS" {
            write!(connection, "HTTP/1.1 204 No Content\r\n{common}\r\n")?;
            return Ok(());
        }
        let mut open = File::open(&file)?;
        let size = open.metadata()?.len();
        let kind = kind(&file).unwrap_or("application/octet-stream");
        let common = format!("{common}Accept-Ranges: bytes\r\nContent-Type: {kind}\r\n");
        let (start, length) = match request.range.as_deref().map(|text| range(text, size)) {
            None => {
                write!(
                    connection,
                    "HTTP/1.1 200 OK\r\n{common}Content-Length: {size}\r\n\r\n"
                )?;
                (0, size)
            }
            Some(Some((start, end))) => {
                let length = end - start + 1;
                write!(
                    connection,
                    "HTTP/1.1 206 Partial Content\r\n{common}Content-Length: {length}\r\n\
                     Content-Range: bytes {start}-{end}/{size}\r\n\r\n"
                )?;
                (start, length)
            }
            Some(None) => {
                write!(
                    connection,
                    "HTTP/1.1 416 Range Not Satisfiable\r\n{common}Content-Length: 0\r\n\
                     Content-Range: bytes */{size}\r\n\r\n"
                )?;
                return Ok(());
            }
        };
        if request.method == "GET" {
            open.seek(SeekFrom::Start(start))?;
            std::io::copy(&mut open.take(length), &mut connection)?;
        }
        connection.flush()?;
        Ok(())
    }

    /// The file asked for, or the status to refuse with.
    fn admit(&self, request: &Request) -> Result<PathBuf, &'static str> {
        // A page elsewhere that had its name point here would still say its own name.
        if request.host != self.host {
            return Err("421 Misdirected Request");
        }
        let Some(encoded) = request.path.strip_prefix(&self.prefix) else {
            return Err("404 Not Found");
        };
        if let Some(origin) = &request.origin
            && !ORIGINS.contains(&origin.as_str())
        {
            return Err("403 Forbidden");
        }
        if !matches!(request.method.as_str(), "GET" | "HEAD" | "OPTIONS") {
            return Err("405 Method Not Allowed");
        }
        let encoded = encoded.split(['?', '#']).next().unwrap_or_default();
        let path = percent_decode_str(encoded)
            .decode_utf8()
            .map_err(|_| "400 Bad Request")?;
        // Links are followed first, so a name cannot pass for another kind of file.
        let path = Path::new(path.as_ref())
            .canonicalize()
            .map_err(|_| "404 Not Found")?;
        if kind(&path).is_none() || !path.is_file() {
            return Err("403 Forbidden");
        }
        Ok(path)
    }
}

/// What a file is, for the kinds that are served.
fn kind(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => return None,
    })
}

/// The first and last byte a range names in a file of `size`. None when there are none.
fn range(text: &str, size: u64) -> Option<(u64, u64)> {
    let (from, to) = text.trim().strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let number = |digits: &str| {
        digits
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| digits.parse::<u64>().ok())
            .flatten()
    };
    match (from, to) {
        ("", "") => None,
        ("", suffix) => {
            let count = number(suffix).filter(|count| *count > 0)?;
            Some((size.saturating_sub(count), last))
        }
        (from, "") => Some((number(from).filter(|from| *from <= last)?, last)),
        (from, to) => {
            let (from, to) = (number(from)?, number(to)?);
            (from <= last && from <= to).then(|| (from, to.min(last)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

    fn ask(server: &MediaServer, method: &str, path: &str, headers: &str) -> (String, Vec<u8>) {
        let mut stream = TcpStream::connect(server.address).unwrap();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: {}\r\n{headers}\r\n",
            server.address
        )
        .unwrap();
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).unwrap();
        let split = reply.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8(reply[..split].to_vec()).unwrap();
        (head, reply[split + 4..].to_vec())
    }

    fn fixture() -> (tempfile::TempDir, MediaServer) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a clip.mp4"), b"0123456789").unwrap();
        std::fs::write(dir.path().join("secret.txt"), b"secret").unwrap();
        (dir, MediaServer::start().unwrap())
    }

    fn url(server: &MediaServer, file: &Path) -> String {
        let file = file.to_str().unwrap();
        format!(
            "/{}/{}",
            server.secret,
            utf8_percent_encode(file, NON_ALPHANUMERIC)
        )
    }

    #[test]
    fn serves_a_file_whole_and_in_parts() {
        let (dir, server) = fixture();
        let path = url(&server, &dir.path().join("a clip.mp4"));
        let (head, body) = ask(&server, "GET", &path, "");
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        assert!(head.contains("Content-Type: video/mp4"));
        assert_eq!(body, b"0123456789");
        let (head, body) = ask(&server, "GET", &path, "Range: bytes=2-4\r\n");
        assert!(head.starts_with("HTTP/1.1 206"));
        assert!(head.contains("Content-Range: bytes 2-4/10"));
        assert_eq!(body, b"234");
        let (head, body) = ask(&server, "HEAD", &path, "");
        assert!(head.contains("Content-Length: 10") && body.is_empty());
        let (head, _) = ask(&server, "GET", &path, "Range: bytes=10-\r\n");
        assert!(head.starts_with("HTTP/1.1 416"));
    }

    #[test]
    fn answers_only_those_who_know_the_secret() {
        let (dir, server) = fixture();
        let file = dir.path().join("a clip.mp4");
        let good = url(&server, &file);
        let wrong = good.replace(&server.secret, &"0".repeat(server.secret.len()));
        for path in [wrong.as_str(), "/", "//", file.to_str().unwrap()] {
            let (head, body) = ask(&server, "GET", path, "");
            assert!(head.starts_with("HTTP/1.1 404"), "{path}: {head}");
            assert!(body.is_empty());
        }
    }

    #[test]
    fn serves_only_media_whatever_it_is_called() {
        let (dir, server) = fixture();
        let secret = dir.path().join("secret.txt");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&secret, dir.path().join("link.mp4")).unwrap();
        for file in [secret, dir.path().join("link.mp4"), dir.path().to_owned()] {
            let (head, body) = ask(&server, "GET", &url(&server, &file), "");
            assert!(head.starts_with("HTTP/1.1 403"), "{file:?}: {head}");
            assert!(body.is_empty());
        }
    }

    #[test]
    fn other_pages_and_other_names_are_refused() {
        let (dir, server) = fixture();
        let path = url(&server, &dir.path().join("a clip.mp4"));
        let (head, _) = ask(&server, "GET", &path, "Origin: https://example.com\r\n");
        assert!(head.starts_with("HTTP/1.1 403"));
        let (head, _) = ask(&server, "GET", &path, "Origin: tauri://localhost\r\n");
        assert!(head.contains("Access-Control-Allow-Origin: tauri://localhost"));
        let (head, _) = ask(&server, "GET", &path, "Host: example.com\r\n");
        assert!(head.starts_with("HTTP/1.1 421"), "{head}");
        let (head, _) = ask(&server, "POST", &path, "");
        assert!(head.starts_with("HTTP/1.1 405"));
    }

    #[test]
    fn ranges_are_read_as_the_standard_says() {
        assert_eq!(range("bytes=0-", 10), Some((0, 9)));
        assert_eq!(range("bytes=5-100", 10), Some((5, 9)));
        assert_eq!(range("bytes=-3", 10), Some((7, 9)));
        assert_eq!(range("bytes=-30", 10), Some((0, 9)));
        for bad in [
            "bytes=-",
            "bytes=10-",
            "bytes=4-2",
            "bytes=-0",
            "bytes=a-b",
            "0-1",
        ] {
            assert_eq!(range(bad, 10), None, "{bad}");
        }
        assert_eq!(range("bytes=0-0", 0), None);
    }
}
