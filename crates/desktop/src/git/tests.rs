//! The Git menu, the commit form and the discard dialog in a window with
//! no screen, on a real server: see `testing`. Only with the `shot`
//! feature.

use std::path::Path;
// GPUI has a `test` of its own, which the module's names bring.
use std::prelude::rust_2024::test;

use super::*;
use crate::testing::{Setup, TestServer, git, git_out, repo, script, write};

type Win = crate::testing::Window;

/// Two changed files and a new one, in a repo git can commit in.
fn changed() -> tempfile::TempDir {
    let dir = repo(
        &[("a.txt", "one\n"), ("b.txt", "one\n")],
        &[
            ("a.txt", "one\ntwo\n"),
            ("b.txt", "one\nmore\n"),
            ("new.txt", "new\n"),
        ],
    );
    let d = dir.path();
    git(d, &["config", "user.name", "Test"]);
    git(d, &["config", "user.email", "test@example.com"]);
    dir
}

fn opened(dir: &Path) -> (TestServer, Win) {
    let server = TestServer::with(Setup::seen());
    let win = Win::open(&server.server, dir);
    (server, win)
}

/// Opens the drawer and its Git menu.
fn menu(win: &mut Win) {
    win.click("range");
    win.click("git");
    let model = win.model();
    assert!(win.read(|cx| model.read(cx).git.menu_open));
}

fn has_dialog(win: &mut Win) -> bool {
    let model = win.model();
    win.read(|cx| {
        let m = model.read(cx);
        m.dialog == Some(Dialog::Git) && m.git.dialog.is_some()
    })
}

#[test]
fn commits_the_picked_files() {
    let dir = changed();
    let d = dir.path();
    let (_server, mut win) = opened(d);
    win.until_files(&["a.txt", "b.txt", "new.txt"]);
    menu(&mut win);
    win.shot("git-menu");
    win.click("git-commit");
    assert!(has_dialog(&mut win));
    // With no message, the button does nothing.
    win.click("git-commit-now");
    assert_eq!(git_out(d, &["log", "--format=%s"]), "first");
    // The message has the keys. The second file stays out.
    win.type_text("Add a line");
    win.click("git-file:1");
    win.shot("git-commit");
    win.click("git-commit-now");
    let n = win.until_note("Committed 2 files as ");
    assert!(!n.error && !n.undo);
    assert!(!has_dialog(&mut win));
    assert_eq!(git_out(d, &["log", "--format=%s"]), "Add a line\nfirst");
    assert_eq!(
        git_out(d, &["show", "--name-only", "--format=", "HEAD"]),
        "a.txt\nnew.txt"
    );
    // The canvas has what is left, and the note goes by itself.
    win.until_files(&["b.txt"]);
    win.pass(logic::NOTE_MS);
    let model = win.model();
    assert!(win.read(|cx| model.read(cx).git.note.is_none()));
}

#[test]
fn a_commit_that_fails_keeps_the_form_and_says_why() {
    let dir = changed();
    let d = dir.path();
    script(
        &d.join(".git/hooks"),
        "pre-commit",
        "#!/bin/sh\necho 'the hook says no' >&2\nexit 1\n",
    );
    let (_server, mut win) = opened(d);
    menu(&mut win);
    win.click("git-commit");
    win.type_text("Try");
    win.click("git-commit-now");
    let model = win.model();
    let form = win.read(|cx| match &model.read(cx).git.dialog {
        Some(GitDialog::Commit(form)) => form.clone(),
        _ => panic!("no commit form"),
    });
    win.until("the error shows", |w| {
        w.read(|cx| form.read(cx).error.is_some())
    });
    let why = win.read(|cx| form.read(cx).error.clone().unwrap_or_default());
    assert!(why.contains("the hook says no"), "{why}");
    assert!(has_dialog(&mut win));
    assert_eq!(git_out(d, &["log", "--format=%s"]), "first");
    // Esc closes it, and nothing is lost.
    win.key("escape");
    assert!(!has_dialog(&mut win));
    assert_eq!(win.files(), ["a.txt", "b.txt", "new.txt"]);
}

#[test]
fn discards_every_change_and_undo_puts_them_back() {
    let dir = changed();
    let d = dir.path();
    let read = |name: &str| std::fs::read_to_string(d.join(name)).ok();
    let (_server, mut win) = opened(d);
    menu(&mut win);
    win.click("git-discard");
    assert!(has_dialog(&mut win));
    win.shot("git-discard");
    // Cancel changes nothing.
    win.click("git-cancel");
    assert!(!has_dialog(&mut win));
    assert_eq!(read("a.txt").as_deref(), Some("one\ntwo\n"));

    win.click("range");
    menu(&mut win);
    win.click("git-discard");
    win.click("git-discard-now");
    let n = win.until_note("Discarded changes to 3 files.");
    assert!(n.undo && !n.error);
    assert_eq!(read("a.txt").as_deref(), Some("one\n"));
    assert_eq!(read("b.txt").as_deref(), Some("one\n"));
    assert_eq!(read("new.txt"), None, "a new file goes");
    win.until_files(&[]);

    win.click("git-undo");
    win.until_note("Put back 3 files.");
    assert_eq!(read("a.txt").as_deref(), Some("one\ntwo\n"));
    assert_eq!(read("b.txt").as_deref(), Some("one\nmore\n"));
    assert_eq!(read("new.txt").as_deref(), Some("new\n"));
    win.until_files(&["a.txt", "b.txt", "new.txt"]);
}

#[test]
fn discards_one_file_and_leaves_the_rest() {
    let dir = changed();
    let d = dir.path();
    let (_server, mut win) = opened(d);
    let model = win.model();
    win.act(|cx| model.update(cx, |m, cx| m.discard_file("b.txt", cx)));
    assert!(has_dialog(&mut win));
    // Enter presses Discard, as a focused button does.
    win.key("enter");
    win.until_note("Discarded changes to 1 file.");
    win.until_files(&["a.txt", "new.txt"]);
    assert_eq!(
        git_out(d, &["status", "--porcelain"]),
        "M a.txt\n?? new.txt"
    );
}

#[test]
fn pushes_and_pulls() {
    let dir = changed();
    let d = dir.path();
    let away = tempfile::tempdir().expect("a temp folder");
    let remote = away.path().join("remote.git");
    let there = remote.to_string_lossy().into_owned();
    git(d, &["clone", "-q", "--bare", ".", &there]);
    git(d, &["remote", "add", "origin", &there]);
    git(d, &["fetch", "-q"]);
    git(d, &["branch", "-q", "-u", "origin/main"]);
    git(d, &["commit", "-q", "-m", "mine", "a.txt"]);
    let (_server, mut win) = opened(d);
    let mine = git_out(d, &["rev-parse", "HEAD"]);
    menu(&mut win);
    win.click("git-push");
    assert!(!win.until_note("Pushed").error);
    assert_eq!(git_out(&remote, &["rev-parse", "main"]), mine);

    // Someone else pushes, and it comes with a pull.
    let theirs = away.path().join("theirs");
    git(away.path(), &["clone", "-q", &there, "theirs"]);
    write(&theirs, "theirs.txt", "text\n");
    crate::testing::commit_all(&theirs, "theirs");
    git(&theirs, &["push", "-q"]);
    win.click("git");
    win.click("git-pull");
    assert!(!win.until_note("Pulled").error);
    assert!(d.join("theirs.txt").is_file());
}

#[test]
fn the_keys_walk_the_menu() {
    let dir = changed();
    let (_server, mut win) = opened(dir.path());
    let model = win.model();
    menu(&mut win);
    // Esc closes the menu, not the drawer under it.
    win.key("escape");
    assert!(!win.read(|cx| model.read(cx).git.menu_open));
    assert!(win.read(|cx| model.read(cx).range_open()));
    // Up from the first row goes to the last: Discard.
    win.click("git");
    win.key("up");
    win.key("enter");
    assert!(win.read(|cx| matches!(model.read(cx).git.dialog, Some(GitDialog::Discard(_)))));
}

#[test]
fn a_repo_with_no_changes_has_nothing_to_commit() {
    let dir = repo(&[("a.txt", "one\n")], &[]);
    let (_server, mut win) = opened(dir.path());
    menu(&mut win);
    win.click("git-commit");
    win.click("git-discard");
    assert!(!has_dialog(&mut win));
}
