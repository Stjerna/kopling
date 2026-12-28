//! The Comments panel in a window with no screen, on a real server. See
//! `testing`. Only with the `shot` feature.

// GPUI has a `test` of its own, which the module's names bring.
use std::prelude::rust_2024::test;

use super::data::Thread;
use crate::testing::{Setup, TestServer, Window, repo};
use crate::widgets::spot_at;

#[test]
fn a_click_anywhere_on_a_comment_opens_its_file() {
    let dir = repo(
        &[("a.txt", "one\n"), ("b.txt", "one\n")],
        &[("a.txt", "two\n"), ("b.txt", "two\n")],
    );
    let server = TestServer::with(Setup::seen());
    let mut win = Window::open(&server.server, dir.path());
    let model = win.model();
    win.until_files(&["a.txt", "b.txt"]);
    let thread: Thread = serde_json::from_value(serde_json::json!({ "comments": [{
        "id": 1, "reply_to": null, "range": "Uncommitted changes",
        "path": "b.txt", "line": 1, "side": "new", "body": "Is this right?",
        "author": "you", "created_at": "2026-12-01T12:00:00Z",
        "sent_to": { "host": "rex", "pane": "1", "kind": "codex",
            "at": "2026-12-01T12:00:00Z", "whole": false, "prompt": "" },
    }]}))
    .expect("a thread");
    win.act(|cx| {
        model.update(cx, |m, cx| {
            m.set_standard(false, cx);
            m.agents.available = Some(true);
            let path = m.repos[0].path.clone();
            m.comments.by_repo = vec![(path, vec![thread])];
            m.toggle_comments(cx);
        })
    });
    win.until("the comment shows", |_| spot_at("thread:0").is_some());
    // The middle of the row is its text, not the file's name.
    win.click("thread:0");
    win.until("its file opens", |w| {
        w.read(|cx| model.read(cx).selected.as_deref() == Some("b.txt"))
    });
}
