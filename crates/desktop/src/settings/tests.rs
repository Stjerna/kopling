//! Settings in a window with no screen, on a real server. See `testing`.
//! Only with the `shot` feature.

// GPUI has a `test` of its own, which the module's names bring.
use std::prelude::rust_2024::test;

use super::Section;
use crate::testing::{Setup, TestServer, Window, repo};
use crate::widgets::spot_at;

/// A `gh` with nobody logged in.
const GH: &str = r#"#!/bin/sh
case "$*" in
  --version) echo "gh version 2.0.0" ;;
  "auth status "*) echo '{"hosts":{}}' ;;
  *) exit 1 ;;
esac
"#;

#[test]
fn connect_takes_the_place_of_settings_and_goes_back_to_it() {
    let dir = repo(&[("a.txt", "one\n")], &[("a.txt", "two\n")]);
    let server = TestServer::with(Setup {
        gh: Some(GH.to_string()),
        ..Setup::seen()
    });
    let mut win = Window::open(&server.server, dir.path());
    let model = win.model();
    let window = win.window;
    win.cx
        .update_window(window, |_, window, cx| {
            model.update(cx, |m, cx| m.open_settings(Section::Accounts, window, cx))
        })
        .expect("the window");
    let shows = |w: &mut Window| w.read(|cx| super::dialog_of(&model, cx).is_some());
    win.until("the button shows", |_| {
        spot_at("github-connect-settings").is_some()
    });
    assert!(shows(&mut win));
    win.click("github-connect-settings");
    win.until("Connect shows", |w| w.read(|cx| crate::github::showing(cx)));
    assert!(!shows(&mut win), "one dialog at a time");
    win.click("github-cancel");
    win.until("Connect goes", |w| !w.read(|cx| crate::github::showing(cx)));
    assert!(shows(&mut win), "back to Settings");
}
