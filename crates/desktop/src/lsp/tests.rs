//! The list of language servers, in a window with no screen, on a real
//! server: see `testing`.

use std::prelude::rust_2024::test;

use crate::graph::LspState;
use crate::testing::{Setup, TestServer, Window, repo_in, script};

/// A pull request's worktree shows its servers as off, says why, and
/// starts them on **Turn on**: here its own `tsc`, which leaves a mark.
#[test]
fn servers_stay_off_in_a_pull_requests_worktree_until_you_turn_them_on() {
    let home = tempfile::tempdir().expect("a temp home");
    let ran = home.path().join("ran");
    let worktrees = home.path().join("data/kopling/pr-worktrees");
    let dir = worktrees.join("github.com/owner/app-pr-7");
    repo_in(
        &dir,
        &[("a.ts", "export const a = 1;\n")],
        &[("a.ts", "export const a = 2;\n")],
    );
    let tsc = format!("#!/bin/sh\ntouch '{}'\n", ran.display());
    script(&dir.join("node_modules/.bin"), "tsc", &tsc);
    let setup = Setup {
        lsp: true,
        ..Setup::seen()
    };
    let server = TestServer::in_home(home, setup);
    let mut win = Window::open(&server.server, &dir);
    let model = win.model();
    let states = |w: &mut Window| -> Vec<LspState> {
        w.read(|cx| {
            let graph = model.read(cx).graph.clone().expect("a graph");
            graph.lsp.iter().map(|s| s.state.clone()).collect()
        })
    };
    win.until("the servers say they are off", |w| {
        states(w).contains(&LspState::Untrusted)
    });
    assert!(!ran.exists(), "its own tsc ran");

    win.click("lsp");
    assert!(win.read(|cx| model.read(cx).lsp.open));
    win.shot("untrusted");
    win.click("trust:app-pr-7");
    win.until("they start", |w| {
        let states = states(w);
        !states.is_empty() && !states.contains(&LspState::Untrusted)
    });
    assert!(ran.exists());
}
