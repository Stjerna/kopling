//! Runs the real `kopling` binary on small repos, with its own home
//! folder, so your settings and recent repos stay out of the tests.

#![allow(dead_code)]

use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

use git2::Repository;
use tempfile::TempDir;

pub use kopling_test_support::{commit_all, git, write};

/// A repo in a temp folder, next to a home folder for the binary.
pub struct Fixture {
    pub home: TempDir,
    pub dir: TempDir,
    pub repo: Repository,
}

impl Fixture {
    /// A repo with `files` in one commit, on branch `main`.
    pub fn with(files: &[(&str, &str)]) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q", "-b", "main"]);
        let repo = Repository::open(dir.path()).unwrap();
        for (name, body) in files {
            write(dir.path(), name, body);
        }
        commit_all(&repo, "first");
        let fixture = Fixture {
            home: tempfile::tempdir().unwrap(),
            dir,
            repo,
        };
        // Any free port, so tests run side by side, and leave the default
        // one to a canvas you have open.
        fixture.settings(r#"{"port":0}"#);
        fixture
    }

    /// Writes the settings file. An empty `json` removes it.
    pub fn settings(&self, json: &str) {
        let dir = self.home.path().join("config");
        let file = dir.join("kopling/settings.json");
        if json.is_empty() {
            let _ = std::fs::remove_file(file);
        } else {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, json).unwrap();
        }
    }

    /// Writes `body` in the state folder, as the app does between runs.
    pub fn state_file(&self, name: &str, body: &str) -> PathBuf {
        let dir = self.state_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(name);
        std::fs::write(&file, body).unwrap();
        file
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn write(&self, name: &str, body: &str) {
        write(self.root(), name, body);
    }

    /// Where the binary keeps its state, like `server.json`, as
    /// `kopling_dirs::state_dir` picks it: on macOS it ignores
    /// XDG_STATE_HOME.
    pub fn state_dir(&self) -> PathBuf {
        let home = self.home.path();
        if cfg!(target_os = "macos") {
            home.join("Library/Application Support/kopling")
        } else {
            home.join("state/kopling")
        }
    }

    /// The binary, set to run in the repo with its own home folder.
    pub fn command(&self, args: &[&str]) -> Command {
        self.command_of(Path::new(env!("CARGO_BIN_EXE_kopling")), args)
    }

    /// [`Fixture::command`], with the binary at `bin`, like a copy.
    pub fn command_of(&self, bin: &Path, args: &[&str]) -> Command {
        let home = self.home.path();
        let mut command = Command::new(bin);
        command
            .args(args)
            .current_dir(self.root())
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_STATE_HOME", home.join("state"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env("KOPLING_NO_UPDATE", "1")
            .env("KOPLING_NO_NOTIFY", "1")
            .stdin(Stdio::null());
        command
    }

    /// Runs the binary to the end.
    pub fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// Starts the server with `args`, and waits for the link it prints.
    pub fn serve(&self, args: &[&str]) -> Server {
        self.serve_with_env(args, &[])
    }

    /// [`Fixture::serve`], with extra environment variables.
    pub fn serve_with_env(&self, args: &[&str], env: &[(&str, &OsStr)]) -> Server {
        self.serve_lsp(&[&["--no-lsp"], args].concat(), env)
    }

    /// [`Fixture::serve_with_env`], with language servers on.
    pub fn serve_lsp(&self, args: &[&str], env: &[(&str, &OsStr)]) -> Server {
        let mut all = vec!["--no-open", "--foreground"];
        all.extend_from_slice(args);
        let mut child = self
            .command(&all)
            .envs(env.iter().copied())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        let Some(url) = line.trim().strip_prefix("Server running at ") else {
            let _ = child.kill();
            panic!("expected the link, got {line:?}");
        };
        // Keep reading, or the server fails when it prints again.
        std::thread::spawn(move || std::io::copy(&mut stdout, &mut std::io::sink()));
        Server::new(Some(child), url)
    }
}

/// A running server. Stops when dropped.
pub struct Server {
    /// None for the background server: it is not ours to kill.
    child: Option<Child>,
    /// The link the binary printed.
    pub url: String,
    pub port: u16,
    /// A session, as the page starts one.
    pub token: String,
}

impl Server {
    /// The server behind a printed link, for requests.
    pub fn at(url: &str) -> Server {
        Server::new(None, url)
    }

    fn new(child: Option<Child>, url: &str) -> Server {
        let port = url
            .strip_prefix("http://127.0.0.1:")
            .and_then(|rest| rest.split('/').next())
            .and_then(|p| p.parse().ok())
            .unwrap_or_else(|| panic!("no port in {url}"));
        let mut server = Server {
            child,
            url: url.to_string(),
            port,
            token: String::new(),
        };
        server.token = server.session();
        server
    }

    /// Starts a new session, and returns its token.
    pub fn session(&self) -> String {
        let session = self.request("POST", "/api/session", &[], "").json();
        session["token"].as_str().unwrap().to_string()
    }

    /// GET `path` with the page's token.
    pub fn get(&self, path: &str) -> Response {
        let token = format!("x-canvas-token: {}", self.token);
        self.request("GET", path, &[&token], "")
    }

    /// POST `body` as JSON to `path`, with the page's token.
    pub fn post(&self, path: &str, body: &str) -> Response {
        let token = format!("x-canvas-token: {}", self.token);
        self.request(
            "POST",
            path,
            &[&token, "content-type: application/json"],
            body,
        )
    }

    /// A raw HTTP/1.1 request, so tests can send any Host or token.
    /// `headers` without a Host get the server's own.
    pub fn request(&self, method: &str, path: &str, headers: &[&str], body: &str) -> Response {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let mut head = format!("{method} {path} HTTP/1.1\r\n");
        if !headers
            .iter()
            .any(|h| h.to_lowercase().starts_with("host:"))
        {
            head += &format!("host: 127.0.0.1:{}\r\n", self.port);
        }
        for header in headers {
            head += &format!("{header}\r\n");
        }
        head += &format!(
            "content-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(head.as_bytes()).unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        Response::parse(&raw)
    }
}

impl Server {
    /// Opens the live event stream for `repo`, as the page does.
    pub fn events(&self, repo: &Path) -> Events {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let path = format!("/api/events?repo={}", encode(&repo.to_string_lossy()));
        // `EventSource` can't send headers: tabs send the cookie.
        let head = format!(
            "GET {path} HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\naccept: text/event-stream\r\n\
             cookie: canvas-session-{port}={}\r\n\r\n",
            self.token,
            port = self.port,
        );
        stream.write_all(head.as_bytes()).unwrap();
        Events(BufReader::new(stream))
    }
}

impl Server {
    /// Listens as the desktop app does, and waits until the server has
    /// the stream, so a run right after finds the app.
    pub fn desktop(&self) -> Events {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let head = format!(
            "GET /api/desktop HTTP/1.1\r\nhost: 127.0.0.1:{}\r\n\
             accept: text/event-stream\r\nx-canvas-token: {}\r\n\r\n",
            self.port, self.token,
        );
        stream.write_all(head.as_bytes()).unwrap();
        let mut reader = BufReader::new(stream);
        let mut status = String::new();
        reader.read_line(&mut status).unwrap();
        assert!(status.contains(" 200 "), "got {status:?}");
        Events(reader)
    }
}

/// A live event stream.
pub struct Events(BufReader<TcpStream>);

impl Events {
    /// Waits for the next event named `name`, and returns its data.
    pub fn next(&mut self, name: &str) -> String {
        let want = format!("event: {name}");
        let mut found = false;
        loop {
            let mut line = String::new();
            let read = self.0.read_line(&mut line).expect("no event in time");
            assert!(read > 0, "the stream ended");
            let line = line.trim_end();
            if line == want {
                found = true;
            } else if found && let Some(data) = line.strip_prefix("data: ") {
                return data.to_string();
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let Some(child) = &mut self.child else {
            return;
        };
        // Asked to stop, it ends as it does for you, and writes what a
        // coverage run measured. A killed one writes nothing.
        let asked = Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .is_ok_and(|s| s.success());
        if asked {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while std::time::Instant::now() < end {
                if let Ok(Some(_)) = child.try_wait() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Response {
    fn parse(raw: &[u8]) -> Response {
        let text = String::from_utf8_lossy(raw);
        let (head, body) = text.split_once("\r\n\r\n").expect("no end of headers");
        let mut lines = head.lines();
        let status = lines
            .next()
            .and_then(|l| l.split(' ').nth(1))
            .and_then(|s| s.parse().ok())
            .expect("no status");
        let headers: Vec<(String, String)> = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string()))
            .collect();
        let chunked = headers
            .iter()
            .any(|(k, v)| k == "transfer-encoding" && v.contains("chunked"));
        let body = if chunked {
            unchunk(body)
        } else {
            body.to_string()
        };
        Response {
            status,
            headers,
            body,
        }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// The body as JSON. Fails the test on any other status than 200.
    pub fn json(&self) -> serde_json::Value {
        assert_eq!(self.status, 200, "body: {}", self.body);
        serde_json::from_str(&self.body).unwrap()
    }
}

fn unchunk(mut body: &str) -> String {
    let mut out = String::new();
    while let Some((size, rest)) = body.split_once("\r\n") {
        let size = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
        if size == 0 {
            break;
        }
        out += &rest[..size];
        body = rest[size..].trim_start_matches("\r\n");
    }
    out
}

/// `text` made safe for a URL query value.
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}
