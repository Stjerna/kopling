//! The setup's accounts' step in a window with no screen, on a real
//! server. See `testing`. Only with the `shot` feature.

// GPUI has a `test` of its own, which the module's names bring.
use std::prelude::rust_2024::test;

use super::accounts::{Login, login};
use crate::hosts::HostKind;
use crate::settings::Section;
use crate::testing::{Setup, TestServer, Window, repo};
use crate::widgets::spot_at;

/// A `gh` logged in as `me`.
const GH: &str = r#"#!/bin/sh
case "$*" in
  --version) echo "gh version 2.0.0" ;;
  "auth status "*) echo '{"hosts":{"github.com":[{"state":"success","active":true,"login":"me"}]}}' ;;
  *) exit 1 ;;
esac
"#;

#[test]
fn the_accounts_step_shows_who_is_logged_in_and_connects_the_rest() {
    let dir = repo(&[("a.txt", "one\n")], &[("a.txt", "two\n")]);
    let server = TestServer::with(Setup {
        gh: Some(GH.to_string()),
        ..Setup::default()
    });
    let mut win = Window::open(&server.server, dir.path());
    win.until("the setup shows", |_| spot_at("onboarding-next").is_some());
    win.click("onboarding-next");
    win.click("onboarding-next");
    win.until("both logins are known", |w| {
        w.read(|cx| {
            HostKind::ALL
                .iter()
                .all(|&h| login(h, cx) != Login::Checking)
        })
    });
    win.shot("onboarding-accounts");
    let me = Login::In(vec![("me".into(), "github.com".into())]);
    assert_eq!(win.read(|cx| login(HostKind::GitHub, cx)), me);
    assert!(spot_at("onboarding-github").is_none());
    // Nobody is logged in to GitLab: its button opens the login dialog.
    assert_eq!(win.read(|cx| login(HostKind::GitLab, cx)), Login::Out);
    win.click("onboarding-gitlab");
    assert!(win.read(|cx| crate::github::showing(cx)));
    win.shot("onboarding-gitlab-connect");
}

#[test]
fn run_setup_again_in_settings_shows_it_and_keeps_the_view() {
    let dir = repo(&[("a.txt", "one\n")], &[("a.txt", "two\n")]);
    let server = TestServer::with(Setup::seen());
    let mut win = Window::open(&server.server, dir.path());
    let model = win.model();
    win.act(|cx| model.update(cx, |m, cx| m.set_standard(false, cx)));
    assert!(spot_at("onboarding-next").is_none());
    let (app, window) = (win.app.clone(), win.window);
    win.cx
        .update_window(window, |_, window, cx| {
            app.update(cx, |k, cx| k.open_settings(Section::Tutorial, window, cx))
        })
        .expect("the window");
    win.until("Settings shows", |_| spot_at("run-setup").is_some());
    win.shot("settings-run-setup");
    win.click("run-setup");
    win.until("the setup shows", |_| spot_at("onboarding-next").is_some());
    assert!(win.read(|cx| model.read(cx).settings.dialog.is_none()));
    assert!(!win.read(|cx| model.read(cx).standard.on));
    win.shot("setup-again");
    // Enter goes on, so the setup has the focus. Esc ends it.
    win.key("enter");
    assert!(spot_at("onboarding-back").is_some());
    win.key("escape");
    let app = win.app.clone();
    win.until("the setup is gone", |w| {
        w.read(|cx| app.read(cx).onboarding.is_none())
    });
}
