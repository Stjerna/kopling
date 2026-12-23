//! For tests that draw the app: a real `kopling` server in a home of its
//! own, a small repo, and the app in a window with no screen, as `shot`
//! draws it. Only with the `shot` feature:
//!
//!     cargo test --lib --features shot
//!
//! The server is `KOPLING`, else the main workspace's debug build: run
//! `cargo build` (or its tests) there first.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::*;
use tempfile::TempDir;

use crate::app::Kopling;
use crate::repo::model::Model;
use crate::repo::tab::Tab;
use crate::server::Server;

/// The `kopling` the tests start.
fn kopling() -> PathBuf {
    if let Some(bin) = std::env::var_os("KOPLING").filter(|b| !b.is_empty()) {
        return bin.into();
    }
    let bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/kopling");
    assert!(
        bin.is_file(),
        "no kopling at {}: run `cargo build` in the main workspace first",
        bin.display()
    );
    bin
}

/// What `git args` prints in `dir`, trimmed.
pub fn git_out(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("running git");
    assert!(out.status.success(), "git {args:?} failed");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Commits everything in `dir`, as `message`.
pub fn commit_all(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
}

pub fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(args)
        .current_dir(dir)
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "git {args:?} failed");
}

/// Writes `body` to `name` in `dir`, and makes the folders on the way.
pub fn write(dir: &Path, name: &str, body: &str) {
    let file = dir.join(name);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).expect("making the folder");
    }
    std::fs::write(file, body).expect("writing the file");
}

/// A script called `name` in `dir`, that can run.
pub fn script(dir: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    write(dir, name, body);
    std::fs::set_permissions(dir.join(name), std::fs::Permissions::from_mode(0o755))
        .expect("making it runnable");
}

/// A repo with `first` in one commit on `main`, then `after` written
/// over it, not committed: the change the app shows.
pub fn repo(first: &[(&str, &str)], after: &[(&str, &str)]) -> TempDir {
    let dir = tempfile::tempdir().expect("a temp folder");
    repo_in(dir.path(), first, after);
    dir
}

/// [`repo`], in the folder `dir`.
pub fn repo_in(dir: &Path, first: &[(&str, &str)], after: &[(&str, &str)]) {
    std::fs::create_dir_all(dir).expect("making the folder");
    git(dir, &["init", "-q", "-b", "main"]);
    for (name, body) in first {
        write(dir, name, body);
    }
    git(dir, &["add", "-A", "-f"]);
    git(dir, &["commit", "-q", "-m", "first"]);
    for (name, body) in after {
        write(dir, name, body);
    }
}

/// How a [`TestServer`] differs from a new user's.
#[derive(Default)]
pub struct Setup {
    /// Language servers are on.
    pub lsp: bool,
    /// The first-run setup and its prompts are done, so nothing covers
    /// the window: for tests that click.
    pub seen: bool,
    /// A `gh` script, in place of the one that says no one is logged in.
    pub gh: Option<String>,
    /// More of the server's environment.
    pub env: Vec<(String, String)>,
}

impl Setup {
    /// For tests that click.
    pub fn seen() -> Setup {
        Setup {
            seen: true,
            ..Setup::default()
        }
    }
}

/// `kopling`, with `home` for its home, and nothing of the real one.
fn at_home(home: &Path) -> Command {
    let mut path = std::ffi::OsString::from(home.join("bin"));
    path.push(":/usr/bin:/bin");
    let mut command = Command::new(kopling());
    command
        .env("HOME", home)
        .env("PATH", path)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_STATE_HOME", home.join("state"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("XDG_DATA_HOME", home.join("data"))
        // On macOS too.
        .env("KOPLING_XDG", "1")
        .env("KOPLING_NO_UPDATE", "1")
        .env("KOPLING_NO_NOTIFY", "1");
    command
}

/// Files in the state folder that say a prompt was seen.
const SEEN: [&str; 4] = [
    "onboarding-seen",
    "agents-offered",
    "tutorial-asked",
    "github-asked",
];

/// A `kopling` server of its own, in a home of its own. Stops when
/// dropped.
pub struct TestServer {
    child: Child,
    pub server: Server,
    home: TempDir,
}

impl TestServer {
    pub fn start() -> TestServer {
        TestServer::with(Setup::default())
    }

    /// Its home folder. kopling's own are `config`, `state`, `cache` and
    /// `data` in it.
    pub fn home(&self) -> &Path {
        self.home.path()
    }

    pub fn with(setup: Setup) -> TestServer {
        TestServer::in_home(tempfile::tempdir().expect("a temp home"), setup)
    }

    /// Runs `kopling args` in `repo`, as an agent does, with `input` for
    /// it to read.
    pub fn run(&self, repo: &Path, args: &[&str], input: &str) {
        let mut child = at_home(self.home())
            .args(args)
            .current_dir(repo)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("starting kopling");
        let mut stdin = child.stdin.take().expect("its input");
        stdin.write_all(input.as_bytes()).expect("writing to it");
        drop(stdin);
        assert!(child.wait().is_ok_and(|s| s.success()), "kopling {args:?}");
    }

    /// In `home`, with what the test put there.
    pub fn in_home(home: TempDir, setup: Setup) -> TestServer {
        let h = home.path();
        if setup.seen {
            for name in SEEN {
                write(&h.join("state/kopling"), name, "");
            }
        }
        // Any free port, so tests run side by side.
        write(&h.join("config"), "kopling/settings.json", r#"{"port":0}"#);
        // `gh` and `glab` that say no one is logged in, at once: the real
        // ones may ask the network, and wait.
        for name in ["gh", "glab"] {
            let no_one = "#!/bin/sh\necho 'not logged in' >&2\nexit 1\n";
            let body = match &setup.gh {
                Some(gh) if name == "gh" => gh,
                _ => no_one,
            };
            script(&h.join("bin"), name, body);
        }
        let mut child = at_home(h)
            .args(["--no-open", "--foreground"])
            .args((!setup.lsp).then_some("--no-lsp"))
            .current_dir(h)
            .envs(setup.env)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("starting kopling");
        let mut stdout = BufReader::new(child.stdout.take().expect("its output"));
        let mut line = String::new();
        stdout.read_line(&mut line).expect("reading its link");
        let port = line
            .trim()
            .strip_prefix("Server running at http://127.0.0.1:")
            .and_then(|rest| rest.split('/').next())
            .and_then(|p| p.parse().ok());
        let Some(port) = port else {
            let _ = child.kill();
            panic!("expected the link, got {line:?}");
        };
        // Keep reading, or the server fails when it prints again.
        std::thread::spawn(move || std::io::copy(&mut stdout, &mut std::io::sink()));
        let server = Server::on_port(port, String::new()).expect("a session");
        TestServer {
            child,
            server,
            home,
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        // Asked to stop, it writes what a coverage run measured.
        let _ = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status();
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The app in a window with no screen, on one repo.
pub struct Window {
    pub cx: HeadlessAppContext,
    pub window: AnyWindowHandle,
    pub app: Entity<Kopling>,
}

impl Window {
    /// Opens `repo`, and waits until its files are loaded.
    pub fn open(server: &Server, repo: &Path) -> Window {
        let text = Arc::new(gpui_wgpu::CosmicTextSystem::new("DejaVu Sans"));
        let mut cx =
            HeadlessAppContext::with_platform(text, Arc::new(crate::icons::Assets), || {
                gpui_kit::platform::current_headless_renderer()
            });
        cx.update(gpui_kit::init);
        let repos = vec![vec![repo.display().to_string()]];
        let mut app = None;
        let server = server.clone();
        let window = cx
            .open_window(size(px(1200.0), px(800.0)), |window, cx| {
                let view = cx.new(|cx| Kopling::new(Some(server), repos, window, cx));
                app = Some(view.clone());
                cx.new(|cx| gpui_kit::base::Root::new(view, window, cx))
            })
            .expect("opening the window");
        let mut win = Window {
            cx,
            window: window.into(),
            app: app.expect("the app"),
        };
        win.until("the files load", |w| {
            let app = w.app.clone();
            w.cx.update(|cx| {
                app.read(cx).active().is_some_and(|t| {
                    let m = t.read(cx).model.read(cx);
                    m.graph.as_ref().is_some_and(|g| !g.files.is_empty())
                })
            })
        });
        win
    }

    /// Draws a frame, as a window does.
    pub fn draw(&mut self) {
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx)
            })
            .expect("drawing");
    }

    /// Runs what is waiting, and draws, for `ms` milliseconds.
    pub fn settle(&mut self, ms: u64) {
        let until = Instant::now() + Duration::from_millis(ms);
        loop {
            self.cx.run_until_parked();
            self.draw();
            if Instant::now() >= until {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Moves the app's clock `ms` milliseconds on. It stands still
    /// otherwise: what waits on a timer, like a search for typing to
    /// pause, runs only here.
    pub fn pass(&mut self, ms: u64) {
        self.settle(0);
        self.cx.advance_clock(Duration::from_millis(ms));
        self.settle(0);
    }

    /// Draws until `done`, for up to 20 seconds.
    pub fn until(&mut self, what: &str, mut done: impl FnMut(&mut Window) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            self.settle(0);
            if done(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("timed out: {what}");
    }

    /// Clicks the spot a view named with `widgets::spot`.
    pub fn click(&mut self, spot: &str) {
        self.click_holding(spot, Modifiers::default());
    }

    /// [`Window::click`], with `modifiers` held.
    pub fn click_holding(&mut self, spot: &str, modifiers: Modifiers) {
        self.settle(0);
        let at = crate::widgets::spot_at(spot)
            .unwrap_or_else(|| panic!("no spot called {spot} was drawn"))
            .center();
        let button = MouseButton::Left;
        self.send(PlatformInput::MouseMove(MouseMoveEvent {
            position: at,
            modifiers,
            ..Default::default()
        }));
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: at,
            modifiers,
            click_count: 1,
            ..Default::default()
        }));
        self.send(PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: at,
            modifiers,
            click_count: 1,
        }));
        self.settle(0);
    }

    fn send(&mut self, input: PlatformInput) {
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.dispatch_event(input, cx);
            })
            .expect("the window");
        self.draw();
    }

    /// Presses a key, like `g`, `escape` or `ctrl-enter`.
    pub fn key(&mut self, key: &'static str) {
        let key = Keystroke::parse(key).expect("a key");
        self.press(key);
        self.settle(0);
    }

    /// Types `text` into the field with the focus.
    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            let key = match c {
                ' ' => "space".to_string(),
                c => c.to_lowercase().to_string(),
            };
            self.press(Keystroke {
                modifiers: Modifiers {
                    shift: c.is_uppercase(),
                    ..Modifiers::default()
                },
                key,
                key_char: Some(c.to_string()),
            });
        }
        self.settle(0);
    }

    fn press(&mut self, key: Keystroke) {
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.dispatch_keystroke(key, cx);
            })
            .expect("the window");
        self.draw();
    }

    /// Saves what shows as a PNG in the folder `KOPLING_SHOTS`, when it is
    /// set: to look at what a test sees.
    pub fn shot(&mut self, name: &str) {
        let Some(dir) = std::env::var_os("KOPLING_SHOTS") else {
            return;
        };
        self.draw();
        let image = self
            .cx
            .capture_screenshot(self.window)
            .expect("a screenshot");
        image
            .save(Path::new(&dir).join(format!("{name}.png")))
            .expect("saving it");
    }

    pub fn tab(&mut self) -> Entity<Tab> {
        let app = self.app.clone();
        self.cx
            .update(|cx| app.read(cx).active())
            .expect("a repo tab")
    }

    pub fn model(&mut self) -> Entity<Model> {
        let tab = self.tab();
        self.cx.update(|cx| tab.read(cx).model.clone())
    }

    /// The changed files the canvas has, by path, in order.
    pub fn files(&mut self) -> Vec<String> {
        let model = self.model();
        self.read(|cx| {
            let m = model.read(cx);
            let files = m.graph.as_ref().map(|g| &g.files[..]).unwrap_or(&[]);
            let mut paths: Vec<String> = files.iter().map(|f| f.path().to_string()).collect();
            paths.sort();
            paths
        })
    }

    /// Waits until the canvas has just the changed files `paths`.
    pub fn until_files(&mut self, paths: &[&str]) {
        let end = Instant::now() + Duration::from_secs(20);
        let mut now = self.files();
        while now != paths {
            assert!(
                Instant::now() < end,
                "wanted {paths:?}, the canvas has {now:?}"
            );
            self.settle(20);
            now = self.files();
        }
    }

    /// Waits for the note at the bottom that starts with `starts`.
    pub fn until_note(&mut self, starts: &str) -> crate::git::Note {
        let model = self.model();
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            self.settle(20);
            let note = self.read(|cx| model.read(cx).git.note.clone());
            match note {
                Some(note) if note.message.starts_with(starts) => return note,
                other => assert!(
                    Instant::now() < end,
                    "wanted a note like {starts:?}, got {other:?}"
                ),
            }
        }
    }

    pub fn page(&mut self) -> Entity<crate::standard::page::Page> {
        let tab = self.tab();
        self.cx.update(|cx| tab.read(cx).page())
    }

    /// Runs `f` in the app, then lets what it started run and draw.
    pub fn act<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        let r = self.cx.update(f);
        self.settle(0);
        r
    }

    /// Reads from the app.
    pub fn read<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        self.cx.update(f)
    }
}
