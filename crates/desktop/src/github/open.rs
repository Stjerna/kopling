//! Where a pull request picked in a list goes to open on the canvas. The
//! home lists call [`pull_request`]. A click on the notification that
//! asks for your review of one goes through `Kopling::open_pull`, which
//! uses [`download`] and [`clone_then`] too, but opens it in a tab of its
//! own.
//!
//! Today it downloads the pull request into its repo's copy
//! (`/api/github/open-pull-request`, which fetches `refs/pull/N/head` to
//! `refs/kopling/pr/N`), and opens that repo on the range it gives. The
//! top bar then says "PR #7" (`DiffRange::change_request`).
//!
//! For `github-review`: the canvas side of a pull request (the Review
//! button, line comments, live refresh with `logic::range_after_refresh`
//! and `api::host::refresh`) starts from a tab whose range
//! has a `change_number()`. The range drawer's Pull requests tab can call
//! [`pull_request`] too.

use gpui_kit::*;

use super::{OnCloned, hub, lists, open_in_window};
use crate::api;
use crate::graph::DiffRange;
use crate::server::Server;

/// Downloads pull request `number` into the repo at `local`, off the
/// main thread. Gives its range, or why it failed.
pub fn download(
    server: &Server,
    local: &str,
    number: u64,
    cx: &App,
) -> Task<anyhow::Result<DiffRange>> {
    let (server, local) = (server.clone(), local.to_string());
    cx.background_spawn(async move { api::host::open(&server, &local, number) })
}

/// Downloads pull request `number` into the repo at `local` and checks
/// it out in a worktree of its own, off the main thread. Gives the
/// worktree's folder and the range, or why it failed.
pub fn download_worktree(
    server: &Server,
    local: &str,
    number: u64,
    cx: &App,
) -> Task<anyhow::Result<(String, DiffRange)>> {
    let (server, local) = (server.clone(), local.to_string());
    cx.background_spawn(async move {
        api::host::worktree(&server, &local, number).map(|w| (w.path, w.range))
    })
}

/// Opens the repo at `local` on `range`, a downloaded pull request, in
/// place of the tab in front, or in the first tab.
pub fn pull_request(local: String, range: DiffRange, window: &mut Window, cx: &mut App) {
    open_in_window(local, Some(range), window, cx);
}

/// Opens the repo at `local` as it opens from the picker.
pub fn repo(local: String, window: &mut Window, cx: &mut App) {
    open_in_window(local, None, window, cx);
}

/// Asks to clone `repo` from `host`, for a pull request with no copy
/// here, then runs `then` with the clone's folder. The lists load again
/// after it, as after a clone from them: they say it is cloned now.
pub fn clone_then(
    kind: crate::hosts::HostKind,
    host: String,
    repo: String,
    then: OnCloned,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(hub) = hub(cx) else {
        return;
    };
    let then: OnCloned = std::rc::Rc::new(move |path, window, cx| {
        if let Some(lists) = lists(cx) {
            lists.update(cx, |l, cx| l.load(cx));
        }
        then(path, window, cx);
    });
    hub.update(cx, |h, cx| h.show_clone(kind, host, repo, then, window, cx));
}
