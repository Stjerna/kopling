//! The connection to kopling's background server, as `kopling` itself
//! makes it: finds it through its `server.json`, gets a session token,
//! and sends the token as a header. GET, POST and event streams. The
//! calls themselves are in `api/`, by area.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// The header programs send their session token in.
const TOKEN_HEADER: &str = "x-canvas-token";

/// The server, as every part of the app shares it. Clones talk to the
/// same one: when the server restarts on a new port, [`Server::follow`]
/// moves them all to it.
#[derive(Clone)]
pub struct Server {
    at: Arc<RwLock<Session>>,
}

#[derive(Clone, Deserialize)]
struct Session {
    #[serde(skip)]
    port: u16,
    token: String,
    /// Its version, from `server.json`. Empty from an old server.
    #[serde(skip)]
    version: String,
}

#[derive(Deserialize)]
struct Info {
    port: u16,
    #[serde(default)]
    version: String,
}

fn agent() -> ureq::Agent {
    // No proxy: the server is on this machine.
    ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .into()
}

/// `value` made safe for a URL's query.
pub fn encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The `kopling` that starts the server: the one in `KOPLING`, else the
/// one next to the app, as a release installs them, else the one on
/// PATH. On macOS the app runs from `Kopling.app`, in `~/Applications`,
/// and `kopling` is in `~/.local/bin`, where the install script puts it.
/// Releases up to 0.28.0 put the bundle next to `kopling`.
fn kopling_bin() -> PathBuf {
    let here = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let home = std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    pick_kopling(
        std::env::var_os("KOPLING"),
        here.as_deref(),
        home.as_deref(),
    )
}

/// [`kopling_bin`], given `KOPLING`, the app's folder and the home folder.
fn pick_kopling(
    env: Option<std::ffi::OsString>,
    here: Option<&Path>,
    home: Option<&Path>,
) -> PathBuf {
    if let Some(bin) = env.filter(|bin| !bin.is_empty()) {
        return bin.into();
    }
    // In a bundle, `here` is Kopling.app/Contents/MacOS.
    let bundled = here.filter(|here| here.ends_with("Contents/MacOS"));
    let beside_bundle = bundled.and_then(|here| here.ancestors().nth(3));
    let installed = bundled.and(home).map(|home| home.join(".local/bin"));
    [
        here.map(Path::to_path_buf),
        beside_bundle.map(Path::to_path_buf),
        installed,
    ]
    .into_iter()
    .flatten()
    .map(|dir| dir.join("kopling"))
    .find(|bin| bin.is_file())
    .unwrap_or_else(|| "kopling".into())
}

/// Runs `kopling ARG` and waits for it. Gives what it printed, or fails
/// with what it said.
fn run_kopling(arg: &str) -> Result<String> {
    let bin = kopling_bin();
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    let out = crate::shell_path::apply(&mut Command::new(&bin))
        .arg(arg)
        .current_dir(home)
        .output()
        .with_context(|| format!("running {} {arg}", bin.display()))?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        bail!("kopling {arg} failed: {}", said.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

impl Server {
    /// The running server, started first if there is none. Blocks for up
    /// to 15 seconds: call it off the main thread.
    pub fn connect() -> Result<Server> {
        if let Some(server) = Self::find() {
            return Ok(server);
        }
        let bin = kopling_bin();
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
        // Outside a repo it starts the server and opens nothing.
        crate::shell_path::apply(&mut Command::new(&bin))
            .arg("--no-open")
            .current_dir(home)
            .status()
            .with_context(|| format!("starting {}", bin.display()))?;
        let until = Instant::now() + Duration::from_secs(15);
        while Instant::now() < until {
            if let Some(server) = Self::find() {
                return Ok(server);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        bail!("kopling's background server didn't start")
    }

    /// Runs `kopling restart`: a new server on the same port, with the
    /// settings as they are now. Blocks: call it off the main thread.
    pub fn restart() -> Result<()> {
        run_kopling("restart").map(drop)
    }

    /// Runs `kopling stop`. Blocks: call it off the main thread.
    pub fn stop() -> Result<()> {
        run_kopling("stop").map(drop)
    }

    /// Runs `kopling update`, and gives what it said, like "kopling
    /// v0.35.0 is up to date." Blocks: call it off the main thread.
    pub fn update() -> Result<String> {
        run_kopling("update")
    }

    /// The port it listens on.
    pub fn port(&self) -> u16 {
        self.session().port
    }

    /// Its version, like `0.27.0`. Empty from an old server.
    pub fn version(&self) -> String {
        self.session().version
    }

    /// The running server, if one answers. Starts none.
    pub fn find() -> Option<Server> {
        let file = kopling_dirs::state_dir()?.join("server.json");
        let info: Info = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        Self::on_port(info.port, info.version)
    }

    /// The server on `port`, with a new session, if one answers there.
    pub(crate) fn on_port(port: u16, version: String) -> Option<Server> {
        let url = format!("http://127.0.0.1:{port}/api/session");
        let body = agent()
            .post(&url)
            .send_empty()
            .ok()?
            .body_mut()
            .read_to_string()
            .ok()?;
        let mut session: Session = serde_json::from_str(&body).ok()?;
        session.port = port;
        session.version = version;
        Some(Server {
            at: Arc::new(RwLock::new(session)),
        })
    }

    /// Talks to `other`'s server from now on, here and in every clone:
    /// the one found again after a restart.
    pub fn follow(&self, other: &Server) {
        if !Arc::ptr_eq(&self.at, &other.at) {
            let new = other.session();
            *self.at.write().unwrap_or_else(|e| e.into_inner()) = new;
        }
    }

    fn session(&self) -> Session {
        self.at.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The URL of `path`, with `repo` and `query` after it. `query` is
    /// like `a=1&b=2`, its values encoded with [`encode`].
    fn url(&self, port: u16, path: &str, repo: Option<&str>, query: &str) -> String {
        let mut url = format!("http://127.0.0.1:{port}{path}?");
        if let Some(repo) = repo {
            url.push_str(&format!("repo={}&", encode(repo)));
        }
        url.push_str(query);
        url
    }

    /// GETs `path` and reads the JSON answer.
    pub fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        repo: Option<&str>,
        query: &str,
    ) -> Result<T> {
        let body = self.text(path, repo, query)?;
        serde_json::from_str(&body).with_context(|| format!("reading {path}"))
    }

    /// What a GET answers, as text. An answer that isn't a success is an
    /// error, in the server's own words when it gave some.
    pub fn text(&self, path: &str, repo: Option<&str>, query: &str) -> Result<String> {
        let session = self.session();
        let url = self.url(session.port, path, repo, query);
        let mut response = agent()
            .get(&url)
            .header(TOKEN_HEADER, &session.token)
            .config()
            .http_status_as_error(false)
            .build()
            .call()?;
        let status = response.status();
        let body = response
            .body_mut()
            .with_config()
            .limit(256 << 20)
            .read_to_string()?;
        if !status.is_success() {
            match body.trim() {
                "" => bail!("{path}: {status}"),
                said => bail!("{said}"),
            }
        }
        Ok(body)
    }

    /// POSTs `body` as JSON to `path`, and reads the answer.
    pub fn post<T: DeserializeOwned>(&self, path: &str, body: &serde_json::Value) -> Result<T> {
        self.post_in(path, None, body)
    }

    /// POSTs `body` as JSON to `path` for `repo`, and reads the answer.
    /// An answer that isn't a success is an error, in the server's own
    /// words when it gave some.
    pub fn post_in<T: DeserializeOwned>(
        &self,
        path: &str,
        repo: Option<&str>,
        body: &serde_json::Value,
    ) -> Result<T> {
        self.post_query(path, repo, "", body)
    }

    /// [`Server::post_in`], with `query` in the address too, like a range.
    pub fn post_query<T: DeserializeOwned>(
        &self,
        path: &str,
        repo: Option<&str>,
        query: &str,
        body: &serde_json::Value,
    ) -> Result<T> {
        let session = self.session();
        let url = self.url(session.port, path, repo, query);
        let mut response = agent()
            .post(&url)
            .header(TOKEN_HEADER, &session.token)
            .content_type("application/json")
            .config()
            .http_status_as_error(false)
            .build()
            .send(body.to_string())?;
        let status = response.status();
        let answer = response.body_mut().read_to_string()?;
        if !status.is_success() {
            match answer.trim() {
                "" => bail!("{path}: {status}"),
                said => bail!("{said}"),
            }
        }
        serde_json::from_str(&answer).with_context(|| format!("reading {path}"))
    }

    /// Reads the events the server sends at `path`, and calls `on_event`
    /// with each one's name and data, until it returns false or the
    /// stream ends. The server's keep-alive, every 15 seconds, comes as
    /// an event named `:`, so a listener can stop even when nothing
    /// happens. Blocks: call it off the main thread.
    pub fn stream(
        &self,
        path: &str,
        repo: Option<&str>,
        on_event: impl FnMut(&str, &str) -> bool,
    ) -> Result<()> {
        let session = self.session();
        let url = self.url(session.port, path, repo, "");
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(None)
            .build()
            .into();
        let mut response = agent
            .get(&url)
            .header(TOKEN_HEADER, &session.token)
            .call()?;
        read_events(BufReader::new(response.body_mut().as_reader()), on_event)
    }

    /// As [`Server::stream`], but [`Hangup::now`], from any thread, ends
    /// it at once, without waiting for the next keep-alive. It reads the
    /// socket itself, over HTTP/1.0, so the body comes plain, until the
    /// server closes it.
    pub fn stream_until(
        &self,
        hangup: &Hangup,
        path: &str,
        repo: Option<&str>,
        on_event: impl FnMut(&str, &str) -> bool,
    ) -> Result<()> {
        let session = self.session();
        let url = self.url(session.port, path, repo, "");
        let target = url
            .strip_prefix(&format!("http://127.0.0.1:{}", session.port))
            .unwrap_or(&url);
        let mut socket = TcpStream::connect(("127.0.0.1", session.port))?;
        if !hangup.hold(socket.try_clone()?) {
            return Ok(());
        }
        write!(
            socket,
            "GET {target} HTTP/1.0\r\nHost: 127.0.0.1:{}\r\n\
             Accept: text/event-stream\r\n{TOKEN_HEADER}: {}\r\n\r\n",
            session.port, session.token
        )?;
        let mut reader = BufReader::new(socket);
        let mut status = String::new();
        reader.read_line(&mut status)?;
        let code = status.split_whitespace().nth(1).unwrap_or_default();
        // The headers, up to the blank line.
        let mut line = String::new();
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
                break;
            }
        }
        if !code.starts_with('2') {
            let mut said = String::new();
            let _ = reader.read_to_string(&mut said);
            match said.trim() {
                "" => bail!("{path}: {}", status.trim()),
                said => bail!("{said}"),
            }
        }
        if hangup.done() {
            return Ok(());
        }
        // A hang-up shuts the socket: the read ends, as an error or EOF.
        match read_events(reader, on_event) {
            Err(_) if hangup.done() => Ok(()),
            done => done,
        }
    }
}

/// Reads server-sent events from `reader`: see [`Server::stream`].
fn read_events(reader: impl BufRead, mut on_event: impl FnMut(&str, &str) -> bool) -> Result<()> {
    let (mut event, mut data) = (String::new(), String::new());
    for line in reader.lines() {
        let line = line?;
        if line.starts_with(':') {
            if !on_event(":", "") {
                return Ok(());
            }
        } else if let Some(name) = line.strip_prefix("event:") {
            event = name.trim().to_string();
        } else if let Some(more) = line.strip_prefix("data:") {
            data.push_str(more.trim());
        } else if line.is_empty() {
            if !event.is_empty() && !on_event(&event, &data) {
                return Ok(());
            }
            event.clear();
            data.clear();
        }
    }
    Ok(())
}

/// Ends an event stream from another thread: see [`Server::stream_until`].
/// Clones share it. A thread that reads streams in a loop also waits on
/// it between tries, with [`Hangup::wait`].
#[derive(Clone, Default)]
pub struct Hangup(Arc<(Mutex<Line>, Condvar)>);

/// What a [`Hangup`] holds: whether it hung up, and the socket to shut.
#[derive(Default)]
struct Line {
    done: bool,
    socket: Option<TcpStream>,
}

impl Hangup {
    fn line(&self) -> std::sync::MutexGuard<'_, Line> {
        self.0.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Hangs up: the stream ends now, and so does any wait.
    pub fn now(&self) {
        let mut line = self.line();
        line.done = true;
        if let Some(socket) = line.socket.take() {
            let _ = socket.shutdown(Shutdown::Both);
        }
        self.0.1.notify_all();
    }

    /// Whether it hung up.
    pub fn done(&self) -> bool {
        self.line().done
    }

    /// Waits `time`, or less if it hangs up meanwhile. True when it did.
    pub fn wait(&self, time: Duration) -> bool {
        let line = self.line();
        let (line, _) = self
            .0
            .1
            .wait_timeout_while(line, time, |l| !l.done)
            .unwrap_or_else(|e| e.into_inner());
        line.done
    }

    /// Keeps `socket` to shut on a hang-up. False if it hung up already.
    fn hold(&self, socket: TcpStream) -> bool {
        let mut line = self.line();
        if line.done {
            return false;
        }
        line.socket = Some(socket);
        true
    }
}

/// Hangs up when it goes: keep it where the stream's reader should live
/// no longer, like a tab's model.
pub struct HangUpOnDrop(pub Hangup);

impl Drop for HangUpOnDrop {
    fn drop(&mut self) {
        self.0.now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_kopling_in_env_then_next_to_the_app_then_on_path() {
        let dir = std::env::temp_dir().join(format!("kopling-bin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Nothing next to the app: PATH.
        assert_eq!(
            pick_kopling(None, Some(&dir), None),
            PathBuf::from("kopling")
        );
        assert_eq!(pick_kopling(None, None, None), PathBuf::from("kopling"));
        std::fs::write(dir.join("kopling"), "").unwrap();
        assert_eq!(pick_kopling(None, Some(&dir), None), dir.join("kopling"));
        // An empty KOPLING counts as unset.
        assert_eq!(
            pick_kopling(Some("".into()), Some(&dir), None),
            dir.join("kopling")
        );
        assert_eq!(
            pick_kopling(Some("/opt/kopling".into()), Some(&dir), None),
            PathBuf::from("/opt/kopling")
        );
        // In Kopling.app: the one next to the bundle.
        let inside = dir.join("Kopling.app/Contents/MacOS");
        std::fs::create_dir_all(&inside).unwrap();
        assert_eq!(pick_kopling(None, Some(&inside), None), dir.join("kopling"));
        // In ~/Applications/Kopling.app: the one in ~/.local/bin.
        let home = dir.join("home");
        let inside = home.join("Applications/Kopling.app/Contents/MacOS");
        std::fs::create_dir_all(&inside).unwrap();
        assert_eq!(
            pick_kopling(None, Some(&inside), Some(&home)),
            PathBuf::from("kopling")
        );
        let installed = home.join(".local/bin");
        std::fs::create_dir_all(&installed).unwrap();
        std::fs::write(installed.join("kopling"), "").unwrap();
        assert_eq!(
            pick_kopling(None, Some(&inside), Some(&home)),
            installed.join("kopling")
        );
        // Not in a bundle: ~/.local/bin isn't looked at, PATH is.
        let plain = dir.join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(
            pick_kopling(None, Some(&plain), Some(&home)),
            PathBuf::from("kopling")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
