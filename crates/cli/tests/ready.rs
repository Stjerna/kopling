//! `kopling ready`: the agent says its change is ready for review, and
//! the background server notifies. On macOS the desktop app shows it, so
//! each test listens as the app does.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

mod common;

use std::process::Output;

use common::{Fixture, Server};

/// Stops the fixture's background server when the test ends.
struct Stopper<'a>(&'a Fixture);

impl Drop for Stopper<'_> {
    fn drop(&mut self) {
        let _ = self.0.run(&["stop"]);
    }
}

fn stdout(out: &Output) -> String {
    assert!(
        out.status.success(),
        "failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

/// Runs `kopling` with notifications on, unlike the other tests.
fn run(fixture: &Fixture, args: &[&str]) -> String {
    stdout(
        &fixture
            .command(args)
            .env_remove("KOPLING_NO_NOTIFY")
            .output()
            .unwrap(),
    )
}

/// The background server, started with --no-lsp: `ready` takes it as it is.
fn start(fixture: &Fixture) -> Server {
    let out = run(fixture, &["--no-open", "--no-lsp"]);
    let link = out
        .lines()
        .find_map(|line| line.strip_prefix("Server running at "))
        .unwrap_or_else(|| panic!("no link in {out:?}"));
    Server::at(link)
}

#[test]
fn ready_notifies_with_the_message_else_the_summary() {
    let fixture = Fixture::with(&[("lib.rs", "pub fn helper() {}\n")]);
    fixture.write("lib.rs", "pub fn helper() -> u8 { 1 }\n");
    let _stop = Stopper(&fixture);
    let server = start(&fixture);
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables, unused_mut))]
    let mut app = server.desktop();

    let said = run(&fixture, &["ready", "-m", "Look at helper first"]);
    assert!(said.starts_with("Told the reviewer"), "{said}");
    #[cfg(target_os = "macos")]
    {
        let notify: serde_json::Value = serde_json::from_str(&app.next("notify")).unwrap();
        let name = fixture.root().file_name().unwrap().to_string_lossy();
        assert_eq!(notify["title"], format!("{name} is ready for review"));
        assert_eq!(notify["body"], "Look at helper first");
        assert_eq!(notify["repos"].as_array().unwrap().len(), 1);
    }

    // No message: the summary's first line.
    let out = fixture
        .command(&["summary", "set"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child
                .stdin
                .take()
                .unwrap()
                .write_all(b"# Helper returns one\n\nMore.\n")?;
            child.wait_with_output()
        })
        .unwrap();
    stdout(&out);
    run(&fixture, &["ready"]);
    #[cfg(target_os = "macos")]
    {
        let notify: serde_json::Value = serde_json::from_str(&app.next("notify")).unwrap();
        assert_eq!(notify["body"], "Helper returns one");
    }
}

#[test]
fn ready_says_when_the_reviewer_turned_it_off() {
    let fixture = Fixture::with(&[("lib.rs", "pub fn helper() {}\n")]);
    fixture.settings(r#"{"port":0,"notifications":{"ready":false}}"#);
    let _stop = Stopper(&fixture);
    start(&fixture);
    let said = run(&fixture, &["ready"]);
    assert!(said.contains("turned these notifications off"), "{said}");
}

#[test]
fn ready_opens_a_tab_in_the_app_when_the_settings_ask() {
    let fixture = Fixture::with(&[("lib.rs", "pub fn helper() {}\n")]);
    fixture.settings(r#"{"port":0,"ready_opens_tab":true}"#);
    let _stop = Stopper(&fixture);
    let server = start(&fixture);
    let mut app = server.desktop();

    let said = run(&fixture, &["ready", "-m", "Look at helper first"]);
    assert!(said.starts_with("Told the reviewer"), "{said}");
    let open: serde_json::Value = serde_json::from_str(&app.next("open")).unwrap();
    let repos = open["repos"].as_array().unwrap();
    assert_eq!(repos.len(), 1);
    assert!(!open["pick"].as_bool().unwrap());
}
