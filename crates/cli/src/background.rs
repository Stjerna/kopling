//! Talks to the background server, like a tmux client: finds the running
//! one, or starts it, and hands it the repos to open. The run then exits,
//! and the server keeps the language servers warm for the next one.

use std::fs::File;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use kopling_git::DiffRange;
use kopling_server::ServerInfo;
use serde::Deserialize;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long a new server gets to start up.
const START_TIMEOUT: Duration = Duration::from_secs(15);

/// The server settings a run asks for with its flags.
pub struct Wanted {
    pub lsp: bool,
    pub lsp_timeout: Duration,
    /// The port the user picked, if any. 0 takes any free one.
    pub port: Option<u16>,
}

/// What `GET /api/server` answers.
#[derive(Deserialize)]
struct Status {
    version: String,
    pid: u32,
    tabs: usize,
    repos: Vec<PathBuf>,
}

/// Where a run's repos opened.
pub struct Opened {
    /// The server's address.
    pub url: String,
    /// How the desktop app opened them. None when the run didn't ask.
    pub app: Option<Result<InApp>>,
}

/// How the desktop app opened a run's repos.
pub enum InApp {
    /// The app that runs took them.
    Running,
    /// No app ran, so the run started one on them.
    Started,
}

impl Opened {
    /// What to tell the user, and whether it went wrong.
    pub fn said(&self) -> Option<(String, bool)> {
        Some(match self.app.as_ref()? {
            Ok(InApp::Running) => ("Opened in the desktop app.".to_string(), false),
            Ok(InApp::Started) => ("Started the desktop app.".to_string(), false),
            Err(e) => (format!("Could not start the desktop app: {e:#}"), true),
        })
    }
}

/// What `POST /api/server/open` answers.
#[derive(Deserialize)]
struct Taken {
    app: bool,
}

/// Opens `repos` on `range` in the background server, starting one if
/// none runs. With `app`, the desktop app opens them: the one that runs,
/// or else a new one.
pub fn open(repos: &[PathBuf], range: &DiffRange, wanted: &Wanted, app: bool) -> Result<Opened> {
    let info = running(wanted, true)?;
    let body = serde_json::json!({
        "repos": repos,
        "range": range,
        "app": app,
        "opener": kopling_agents::Opener::here(),
    });
    let answer = request(&info, "POST", "/api/server/open", Some(body.to_string()))?;
    let taken = serde_json::from_str::<Taken>(&answer).is_ok_and(|t| t.app);
    let app = app.then(|| match taken {
        true => Ok(InApp::Running),
        false => crate::app::start(repos).map(|()| InApp::Started),
    });
    Ok(Opened {
        url: kopling_server::server_url(info.port),
        app,
    })
}

/// The background server, started first if none runs, or restarted if
/// it's an older version. With `strict`, one that runs with other
/// settings, like `--no-lsp`, is an error.
fn running(wanted: &Wanted, strict: bool) -> Result<ServerInfo> {
    let _lock = lock()?;
    Ok(match find() {
        Some((old, _)) if old.version != VERSION => restart(&old, wanted)?,
        Some((info, _)) => {
            if strict {
                suits(&info, wanted)?;
            }
            info
        }
        None => start(wanted, None)?,
    })
}

/// What `POST /api/server/ready` answers.
#[derive(Deserialize)]
struct Notified {
    notified: bool,
}

/// `kopling ready`: tells the background server, starting one if none
/// runs, that the change in `repos` on `range` is ready for review. It
/// sends the notification. False when the settings turned those off.
pub fn ready(
    repos: &[PathBuf],
    range: &DiffRange,
    message: Option<&str>,
    wanted: &Wanted,
) -> Result<bool> {
    // Any server will do to notify: how it was started doesn't matter.
    let info = running(wanted, false)?;
    let body = serde_json::json!({
        "repos": repos,
        "range": range,
        "message": message,
        "opener": kopling_agents::Opener::here(),
    });
    let answer = request(&info, "POST", "/api/server/ready", Some(body.to_string()))?;
    Ok(serde_json::from_str::<Notified>(&answer).is_ok_and(|n| n.notified))
}

/// `kopling status`.
pub fn status() -> Result<()> {
    let Some((info, status)) = find() else {
        println!("No background server is running.");
        return Ok(());
    };
    let url = kopling_server::server_url(info.port);
    println!("Background server running at {url}");
    println!("Version {}, process {}.", status.version, status.pid);
    match status.tabs {
        1 => println!("1 tab open."),
        n => println!("{n} tabs open."),
    }
    println!("{}", idle_line());
    if !status.repos.is_empty() {
        println!("Repos opened:");
        for repo in &status.repos {
            println!("  {}", repo.display());
        }
    }
    Ok(())
}

/// When the background server stops by itself, in words.
pub fn idle_line() -> String {
    match kopling_server::idle_minutes() {
        None => "It keeps running until `kopling stop`.".to_string(),
        Some(1) => "It stops 1 minute after the last tab closes.".to_string(),
        Some(m) => format!("It stops {m} minutes after the last tab closes."),
    }
}

/// `kopling stop`.
pub fn stop() -> Result<()> {
    let Some((info, _)) = find() else {
        println!("No background server is running.");
        return Ok(());
    };
    stop_server(&info, false)?;
    println!("Stopped the background server.");
    Ok(())
}

/// `kopling restart`: a new server with the settings as they are now,
/// on the old one's port, so open tabs reload onto it. Starts one if
/// none runs.
pub fn restart_now(wanted: &Wanted) -> Result<()> {
    let info = {
        let _lock = lock()?;
        match find() {
            Some((old, _)) => replace(&old, wanted)?,
            None => start(wanted, None)?,
        }
    };
    let url = kopling_server::server_url(info.port);
    println!("Restarted the background server at {url}");
    Ok(())
}

/// Replaces a server from another version, after an update. The new one
/// takes the old port, so open tabs reload onto it.
fn restart(old: &ServerInfo, wanted: &Wanted) -> Result<ServerInfo> {
    let info = replace(old, wanted)?;
    eprintln!(
        "Restarted the background server: it ran v{}, this is v{VERSION}.",
        old.version
    );
    Ok(info)
}

/// Stops `old`, its tabs waiting, and starts a new one on its port.
fn replace(old: &ServerInfo, wanted: &Wanted) -> Result<ServerInfo> {
    stop_server(old, true)?;
    match start(wanted, Some(old)) {
        Ok(info) => Ok(info),
        // Something else took the port: the old tabs can't follow.
        Err(_) => start(wanted, None),
    }
}

fn stop_server(info: &ServerInfo, restart: bool) -> Result<()> {
    let path = if restart {
        "/api/server/stop?restart=true"
    } else {
        "/api/server/stop"
    };
    request(info, "POST", path, None)?;
    // It removes its file once it has let go of the port.
    let deadline = Instant::now() + START_TIMEOUT;
    while read_info().is_some_and(|i| i.pid == info.pid) {
        if Instant::now() > deadline {
            bail!("the background server (process {}) did not stop", info.pid);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// The server that answers on the port in its file, with a session to
/// talk to it. A file nobody answers for is left from a crash, so it goes.
fn find() -> Option<(ServerInfo, Status)> {
    let mut info = read_info()?;
    if info.token.is_none() {
        info.token = session(info.port).ok();
    }
    let status = request(&info, "GET", "/api/server", None)
        .ok()
        .and_then(|body| serde_json::from_str::<Status>(&body).ok());
    match status {
        Some(status) if status.pid == info.pid => Some((info, status)),
        _ => {
            if let Some(file) = kopling_server::info_file() {
                let _ = std::fs::remove_file(file);
            }
            None
        }
    }
}

fn read_info() -> Option<ServerInfo> {
    let bytes = std::fs::read(kopling_server::info_file()?).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Fails, with what to do, if the running server can't serve this run.
fn suits(info: &ServerInfo, wanted: &Wanted) -> Result<()> {
    let mut differs = Vec::new();
    if info.lsp != wanted.lsp {
        differs.push(if info.lsp {
            "it uses language servers"
        } else {
            "it runs with --no-lsp"
        });
    }
    if info.lsp_timeout_secs != wanted.lsp_timeout.as_secs() {
        differs.push("its --lsp-timeout differs");
    }
    if wanted.port.is_some_and(|p| p != 0 && p != info.port) {
        differs.push("it listens on another port");
    }
    if !differs.is_empty() {
        bail!(
            "the background server runs with other settings: {}. \
             Run `kopling stop` first, or add --foreground.",
            differs.join(", ")
        );
    }
    Ok(())
}

/// Starts a server that outlives this run, and waits until it answers.
/// It takes over the port of `replacing`.
fn start(wanted: &Wanted, replacing: Option<&ServerInfo>) -> Result<ServerInfo> {
    let port = match (wanted.port, replacing) {
        (Some(port), _) if port != 0 => port,
        (_, Some(old)) => old.port,
        (Some(_), None) => 0,
        (None, None) => default_port(),
    };
    let log_path = kopling_log::path("server").context("could not find a state folder")?;
    if let Some(dir) = log_path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let log = kopling_log::create(&log_path)
        .with_context(|| format!("could not write {}", log_path.display()))?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(["--background-server", "--no-open"])
        .args(["--lsp-timeout", &wanted.lsp_timeout.as_secs().to_string()])
        .args(["--port", &port.to_string()])
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    if !wanted.lsp {
        command.arg("--no-lsp");
    }
    detach(&mut command);
    let mut child = command
        .spawn()
        .context("could not start the background server")?;
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        if let Some((info, _)) = find() {
            return Ok(info);
        }
        if let Some(exit) = child.try_wait()? {
            let log = std::fs::read_to_string(&log_path).unwrap_or_default();
            bail!("the background server stopped ({exit}):\n{}", log.trim());
        }
        if Instant::now() > deadline {
            bail!(
                "the background server did not start. See {}",
                log_path.display()
            );
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// [`kopling_server::DEFAULT_PORT`], or any free port when something
/// else has it. Only a port the user picked has to be that one.
pub fn default_port() -> u16 {
    let port = kopling_server::DEFAULT_PORT;
    match std::net::TcpListener::bind(("127.0.0.1", port)) {
        Ok(_) => port,
        Err(_) => 0,
    }
}

/// Cuts the server loose from this terminal, so Ctrl+C here or closing
/// it leaves the server running.
fn detach(command: &mut Command) {
    std::os::unix::process::CommandExt::process_group(command, 0);
}

/// Held while a run looks for a server and starts one, so two runs at
/// once don't start two servers.
fn lock() -> Result<File> {
    let dir = kopling_dirs::state_dir().context("could not find a state folder")?;
    std::fs::create_dir_all(&dir)?;
    let file = File::create(dir.join("server.lock"))?;
    file.lock()?;
    Ok(file)
}

fn agent() -> ureq::Agent {
    // No proxy: the server is on this machine.
    ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .into()
}

/// A session token from the server on `port`. It gives one to programs
/// of the user who started it.
fn session(port: u16) -> Result<String> {
    #[derive(Deserialize)]
    struct Session {
        token: String,
    }
    let url = format!("http://127.0.0.1:{port}/api/session");
    let body = agent()
        .post(&url)
        .send_empty()?
        .body_mut()
        .read_to_string()?;
    Ok(serde_json::from_str::<Session>(&body)?.token)
}

fn request(info: &ServerInfo, method: &str, path: &str, body: Option<String>) -> Result<String> {
    let token = info.token.as_deref().unwrap_or_default();
    let url = format!("http://127.0.0.1:{}{path}", info.port);
    let agent = agent();
    let mut response = match (method, body) {
        ("POST", Some(body)) => agent
            .post(&url)
            .header("x-canvas-token", token)
            .content_type("application/json")
            .send(body)?,
        ("POST", None) => agent
            .post(&url)
            .header("x-canvas-token", token)
            .send_empty()?,
        _ => agent.get(&url).header("x-canvas-token", token).call()?,
    };
    Ok(response.body_mut().read_to_string()?)
}
