//! The picker in a window with no screen, on a real server with fake
//! terminals: see `testing`. Only with the `shot` feature.

use std::path::Path;
// GPUI has a `test` of its own.
use std::prelude::rust_2024::test;

use super::*;
use crate::testing::{Setup, TestServer, Window, repo, script};
use crate::widgets::spot_at;

/// Opens the picker on a repo, with `herdr` and `tmux` as given. The
/// other terminals are off, so no real one on this computer is asked.
fn picker(herdr: impl Fn(&Path) -> String, tmux: &str) -> (TestServer, tempfile::TempDir, Window) {
    let dir = repo(&[("a.rs", "fn a() {}\n")], &[("a.rs", "fn a() { b() }\n")]);
    let home = tempfile::tempdir().expect("a temp home");
    let bin = home.path().join("bin");
    script(&bin, "herdr", &herdr(dir.path()));
    script(&bin, "tmux", tmux);
    for off in ["rex", "kitty", "wezterm"] {
        script(&bin, off, "#!/bin/sh\necho 'not running' >&2\nexit 1\n");
    }
    let server = TestServer::in_home(home, Setup::seen());
    let mut win = Window::open(&server.server, dir.path());
    let model = win.model();
    let path = win.read(|cx| model.read(cx).repos[0].path.clone());
    win.act(|cx| model.update(cx, |m, cx| m.open_picker(path, For::Comments, None, cx)));
    win.until("the sessions load", |w| {
        w.read(|cx| {
            let p = model.read(cx).agents.picker.as_ref();
            p.is_some_and(|p| p.listed.is_some())
        })
    });
    win.settle(50);
    (server, dir, win)
}

const TMUX_OFF: &str = "#!/bin/sh\necho 'no server running' >&2\nexit 1\n";

#[test]
fn the_picker_lists_every_session_and_connects_to_one_elsewhere() {
    let herdr = |repo: &Path| {
        let agent = |pane: &str, cwd: &str, title: &str| {
            format!(
                r#"{{"agent":"claude","agent_status":"idle","pane_id":"{pane}","cwd":"{cwd}","terminal_title_stripped":"{title}"}}"#
            )
        };
        format!(
            "#!/bin/sh\ncat <<'EOF'\n{{\"result\":{{\"agents\":[{},{}]}}}}\nEOF\n",
            agent("w1:p1", "/usr/lib", "Bump the parser"),
            agent("w1:p2", &repo.display().to_string(), "Fix the login"),
        )
    };
    let (_server, _dir, mut win) = picker(herdr, TMUX_OFF);
    win.shot("picker-elsewhere");
    // The repo's own is first, though its pane comes later.
    let model = win.model();
    let panes = win.read(|cx| {
        let p = model.read(cx).agents.picker.as_ref();
        let listed = p.and_then(|p| p.listed.clone()).expect("listed");
        let agents = listed.expect("the list").agents;
        agents.into_iter().map(|a| a.pane).collect::<Vec<_>>()
    });
    assert_eq!(panes, ["w1:p2", "w1:p1"]);
    win.click("agent:1");
    let to = win.read(|cx| {
        let m = model.read(cx);
        m.agents
            .connection(&m.repos[0].path, For::Comments)
            .cloned()
    });
    let to = to.expect("a connection");
    assert_eq!((to.pane.as_str(), to.elsewhere), ("w1:p1", true));
}

#[test]
fn the_picker_says_when_a_terminal_did_not_answer() {
    let none = |_: &Path| "#!/bin/sh\necho '{\"result\":{\"agents\":[]}}'\n".to_string();
    let (_server, _dir, mut win) = picker(none, "#!/bin/sh\nexec sleep 60\n");
    win.shot("picker-unread");
    let model = win.model();
    let unread = win.read(|cx| {
        let p = model.read(cx).agents.picker.as_ref();
        let listed = p.and_then(|p| p.listed.clone()).expect("listed");
        listed.expect("the list").unread
    });
    assert_eq!(unread, [Host::Tmux]);
    assert!(spot_at("agent:0").is_none());
}

#[test]
fn the_picker_says_when_no_session_is_open() {
    let none = |_: &Path| "#!/bin/sh\necho '{\"result\":{\"agents\":[]}}'\n".to_string();
    let (_server, _dir, mut win) = picker(none, TMUX_OFF);
    win.shot("picker-none");
    assert!(spot_at("agent:0").is_none());
}
