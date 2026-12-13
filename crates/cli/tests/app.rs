//! `kopling app` starts the desktop app next to `kopling`. Each test runs
//! a copy of `kopling` in a folder of its own, with a stand-in app.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use common::Fixture;
use tempfile::TempDir;

/// A folder with a copy of `kopling` in it, as a release installs it.
fn install() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("kopling");
    std::fs::copy(env!("CARGO_BIN_EXE_kopling"), &bin).unwrap();
    (dir, bin)
}

/// Runs `command`, a copy of `kopling` from [`install`]. Right after the
/// copy, Linux may refuse to run it, as "Text file busy": a process
/// another test started at that moment holds it open for writing, for a
/// moment. So it tries again, for a while.
fn run(command: &mut Command) -> Output {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        match command.output() {
            Err(e)
                if e.kind() == std::io::ErrorKind::ExecutableFileBusy && Instant::now() < until =>
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            out => return out.unwrap(),
        }
    }
}

/// A stand-in app in `dir` that runs `body`.
///
/// It runs once here, doing nothing: macOS checks a new program the first
/// time it runs, and while other tests start their copies of `kopling`
/// that can take seconds, longer than `kopling app` watches the app.
fn fake_app(dir: &Path, body: &str) {
    let app = dir.join("kopling-desktop");
    std::fs::write(
        &app,
        format!("#!/bin/sh\n[ -n \"$WARM_UP\" ] && exit 0\n{body}\n"),
    )
    .unwrap();
    std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
    let warm = run(Command::new(&app).env("WARM_UP", "1"));
    assert!(warm.status.success());
}

#[test]
fn says_how_to_get_the_app_when_it_is_missing() {
    let fixture = Fixture::with(&[("a.txt", "a\n")]);
    let (dir, bin) = install();
    let out = run(&mut fixture.command_of(&bin, &["app"]));
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("isn't installed with this kopling"), "{err}");
    assert!(err.contains("install.sh"), "{err}");
    assert!(err.contains("crates/desktop/README.md"), "{err}");
    let canonical = std::fs::canonicalize(dir.path()).unwrap();
    assert!(err.contains(&canonical.display().to_string()), "{err}");
}

#[test]
fn starts_the_app_with_full_paths() {
    let fixture = Fixture::with(&[("a.txt", "a\n")]);
    std::fs::create_dir(fixture.root().join("sub")).unwrap();
    let (dir, bin) = install();
    let log = dir.path().join("args.txt");
    // Writes the file in one go, so the test never reads half of it.
    fake_app(
        dir.path(),
        &format!(
            "printf '%s\\n' \"$@\" > '{0}.tmp' && mv '{0}.tmp' '{0}'",
            log.display()
        ),
    );
    let out = run(&mut fixture.command_of(&bin, &["app", ".", "sub"]));
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("Started the kopling app"));
    let until = Instant::now() + Duration::from_secs(10);
    while !log.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    let root = std::fs::canonicalize(fixture.root()).unwrap();
    let args = std::fs::read_to_string(&log).unwrap();
    assert_eq!(
        args,
        format!("{}\n{}\n", root.display(), root.join("sub").display())
    );
}

#[test]
fn says_when_the_app_stops_right_away() {
    let fixture = Fixture::with(&[("a.txt", "a\n")]);
    let (dir, bin) = install();
    fake_app(dir.path(), "exit 3");
    let out = run(&mut fixture.command_of(&bin, &["app"]));
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("stopped right away"), "{err}");
}

#[test]
fn refuses_a_folder_that_is_not_there() {
    let fixture = Fixture::with(&[("a.txt", "a\n")]);
    let (dir, bin) = install();
    fake_app(dir.path(), "exit 0");
    let out = run(&mut fixture.command_of(&bin, &["app", "no-such-folder"]));
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("no such folder: no-such-folder"), "{err}");
}
