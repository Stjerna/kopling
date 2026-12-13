//! kopling's logs: what the server and the desktop app write down, so an
//! error is still there after the page or window that showed it is gone.
//!
//! Logs stay on the machine, in [`dir`]. Never log diff contents, comment
//! text, summaries, request bodies or tokens: log what failed and where.
//!
//! `KOPLING_LOG` picks what is written, like `debug` or
//! `kopling_server=debug,info`. Without it, or when it makes no sense:
//! kopling's own `info` and up, and only errors from the libraries it
//! uses, whose notes are noise to someone looking for what went wrong.
//!
//! The filter is `tracing`'s `Targets`, not `EnvFilter`: that one turns on
//! regex's `dfa-build` for the whole build, which made building kopling's
//! regexes slower.

use std::fs::File;
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tracing::Level;
pub use tracing::{debug, error, info, warn};
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// The variable that picks what is logged.
pub const ENV: &str = "KOPLING_LOG";

/// The folder the logs are in.
pub fn dir() -> Option<PathBuf> {
    kopling_dirs::state_dir()
}

/// The log file called `name`, like `server` for `server.log`.
pub fn path(name: &str) -> Option<PathBuf> {
    Some(dir()?.join(format!("{name}.log")))
}

/// Logs to stderr. For the CLI: the background server's stderr is
/// `server.log` already.
pub fn init() {
    let _ = tracing_subscriber::registry()
        .with(filter())
        .with(stderr())
        .try_init();
}

/// Logs to stderr and to the log file `name`, after keeping the last one
/// with [`rotate`]. Returns the file's path, or `None` when it couldn't
/// be made: then only stderr gets the logs.
pub fn init_file(name: &str) -> Option<PathBuf> {
    let file = path(name).and_then(|path| {
        std::fs::create_dir_all(path.parent()?).ok()?;
        Some((create(&path).ok()?, path))
    });
    let (file, path) = file.unzip();
    let to_file = file.map(|file| {
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(Mutex::new(file))
    });
    let _ = tracing_subscriber::registry()
        .with(filter())
        .with(stderr())
        .with(to_file)
        .try_init();
    log_panics();
    path
}

/// Logs to stderr and to the end of the log file `name`. For a log that
/// many processes write at once, like the MCP servers that each agent
/// starts: making a new log would wipe the others' lines. Once the log is
/// bigger than [`MAX_SHARED`], it starts over, after [`rotate`].
pub fn init_shared(name: &str) -> Option<PathBuf> {
    let file = path(name).and_then(|path| {
        std::fs::create_dir_all(path.parent()?).ok()?;
        Some((open_shared(&path).ok()?, path))
    });
    let (file, path) = file.unzip();
    let to_file = file.map(|file| {
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(Mutex::new(file))
    });
    let _ = tracing_subscriber::registry()
        .with(filter())
        .with(stderr())
        .with(to_file)
        .try_init();
    log_panics();
    path
}

/// How big a shared log gets before it starts over.
pub const MAX_SHARED: u64 = 1024 * 1024;

/// Opens the log at `path` to add to its end, after keeping it with
/// [`rotate`] if it is bigger than [`MAX_SHARED`].
pub fn open_shared(path: &Path) -> io::Result<File> {
    let big = std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_SHARED);
    if big {
        rotate(path);
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
}

/// Writes a panic to the log too, not only to stderr: an app opened from
/// the Dock or a launcher has a stderr that nobody sees.
fn log_panics() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("unnamed");
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("no message");
        let place = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        tracing::error!(target: "kopling", "panic in thread {thread} at {place}: {message}");
        before(info);
    }));
}

/// A line for the top of the log: what runs, its version, and where.
pub fn started(what: &str) {
    info!(
        target: "kopling",
        "{what} {} started on {} {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
}

/// Makes a new, empty log at `path`, after keeping the old one with
/// [`rotate`].
pub fn create(path: &Path) -> io::Result<File> {
    rotate(path);
    File::create(path)
}

/// Keeps the log at `path` as `path.1`, in place of the one before it.
/// So a restart doesn't erase the log of the crash before it.
pub fn rotate(path: &Path) {
    if path.exists() {
        let _ = std::fs::rename(path, old(path));
    }
}

/// `server.log` → `server.log.1`.
pub fn old(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".1");
    name.into()
}

fn filter() -> Targets {
    std::env::var(ENV)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| {
            // A prefix: `kopling` is every kopling crate.
            Targets::new()
                .with_target("kopling", Level::INFO)
                .with_default(Level::ERROR)
        })
}

fn stderr<S>() -> impl tracing_subscriber::Layer<S>
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    // No colours when stderr is a file, like the background server's
    // server.log.
    tracing_subscriber::fmt::layer()
        .with_ansi(io::stderr().is_terminal())
        .with_writer(io::stderr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_keeps_exactly_one_old_log() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("server.log");
        for run in ["first", "second", "third"] {
            let mut file = create(&log).unwrap();
            io::Write::write_all(&mut file, run.as_bytes()).unwrap();
        }
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "third");
        assert_eq!(std::fs::read_to_string(old(&log)).unwrap(), "second");
        let files = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(files, 2);
    }

    #[test]
    fn shared_log_adds_to_its_end() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("mcp.log");
        for run in ["first ", "second"] {
            let mut file = open_shared(&log).unwrap();
            io::Write::write_all(&mut file, run.as_bytes()).unwrap();
        }
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "first second");
        assert!(!old(&log).exists());
    }

    #[test]
    fn shared_log_starts_over_when_big() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("mcp.log");
        std::fs::write(&log, vec![b'x'; MAX_SHARED as usize + 1]).unwrap();
        let mut file = open_shared(&log).unwrap();
        io::Write::write_all(&mut file, b"new").unwrap();
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "new");
        assert!(old(&log).exists());
    }

    #[test]
    fn create_without_an_old_log() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("desktop.log");
        create(&log).unwrap();
        assert!(log.exists());
        assert!(!old(&log).exists());
    }
}
