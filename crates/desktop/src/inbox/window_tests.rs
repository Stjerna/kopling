//! The bell in a window with no screen, on a real server that kept
//! notifications from before. See `testing`. Only with the `shot`
//! feature.

// GPUI has a `test` of its own, which the module's names bring.
use std::prelude::rust_2024::test;

use super::{Inbox, Saved};
use crate::handoff::Asked;
use crate::server::Server;
use crate::testing::{Setup, TestServer, Window, repo, write};
use crate::widgets::spot_at;

const KEPT: &str = r#"[
    {"id": 1766700000001, "title": "Approved: #42 Fix the thing", "body": "me/app by ann", "time": 1766700000, "read": false, "repos": [],
     "pull": {"kind": "github", "host": "github.com", "repo": "me/app", "number": 42}},
    {"id": 1766700000000, "title": "app is ready for review", "body": "Look at helper first", "time": 1766700000, "read": true, "repos": ["/a"]}
]"#;

/// The list the server sends an app that starts to listen.
fn kept(server: &Server) -> Vec<Saved> {
    let mut list = None;
    let _ = crate::api::desktop::listen(server, |event, data| {
        assert_eq!(event, "notifications", "it comes first");
        list = Some(serde_json::from_str(data).expect("the list"));
        false
    });
    list.expect("an event")
}

#[test]
fn the_bell_shows_what_the_server_kept_and_saves_what_you_read() {
    let dir = repo(&[("a.txt", "one\n")], &[("a.txt", "two\n")]);
    let home = tempfile::tempdir().expect("a folder");
    let state = home.path().join("state/kopling");
    write(&state, "notifications.json", KEPT);
    let server = TestServer::in_home(home, Setup::seen());
    let mut win = Window::open(&server.server, dir.path());
    let list = kept(&server.server);
    let s = server.server.clone();
    win.act(|cx| {
        super::use_server(s, cx);
        crate::life::heard(Asked::Bell(list), cx);
    });
    let unread = |cx: &mut gpui_kit::App| cx.default_global::<Inbox>().list.unread();
    assert_eq!(win.read(unread), 1);
    win.until("the bell shows", |_| spot_at("bell").is_some());
    win.click("bell");
    win.shot("bell-kept");

    win.act(super::read_all);
    assert_eq!(win.read(unread), 0);
    let read = |s: &Server| kept(s).iter().map(|n| n.read).collect::<Vec<_>>();
    win.until("the server knows", |_| read(&server.server) == [true, true]);
    win.act(super::clear);
    win.until("the server's list is empty", |_| {
        kept(&server.server).is_empty()
    });
}
