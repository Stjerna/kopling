//! The drawer in a window with no screen, on a real server: see
//! `testing`. Only with the `shot` feature.

use std::path::Path;
// GPUI has a `test` of its own, which the drawer's names bring.
use std::prelude::rust_2024::test;

use super::*;
use crate::testing::{Setup, TestServer, commit_all, git, repo, write};

/// `main` with four commits, one file each; `feature`, off the second,
/// with one of its own; and a change to `a.txt`, not committed.
fn history() -> tempfile::TempDir {
    let dir = repo(&[("a.txt", "one\n")], &[]);
    let commit = |dir: &Path, file: &str, message: &str| {
        write(dir, file, "text\n");
        commit_all(dir, message);
    };
    let d = dir.path();
    commit(d, "b.txt", "second");
    git(d, &["checkout", "-q", "-b", "feature"]);
    commit(d, "feature.txt", "try it");
    git(d, &["checkout", "-q", "main"]);
    commit(d, "c.txt", "third");
    commit(d, "d.txt", "fourth");
    write(d, "a.txt", "one\ntwo\n");
    dir
}

/// The app on [`history`], with the drawer open and its graph loaded.
fn opened() -> (TestServer, tempfile::TempDir, crate::testing::Window) {
    let server = TestServer::with(Setup::seen());
    let dir = history();
    let mut win = crate::testing::Window::open(&server.server, dir.path());
    win.until_files(&["a.txt"]);
    open(&mut win);
    (server, dir, win)
}

/// Opens the drawer from the top bar, and waits for its graph.
fn open(win: &mut crate::testing::Window) {
    win.click("range");
    let d = drawer(win).expect("the drawer opens");
    win.until("the graph loads", |w| {
        w.read(|cx| d.read(cx).graph.is_some())
    });
}

fn drawer(win: &mut crate::testing::Window) -> Option<Entity<Drawer>> {
    let model = win.model();
    win.read(|cx| {
        let m = model.read(cx);
        m.range.drawer.clone().filter(|_| m.range_open())
    })
}

/// The spot of the row with the commit called `summary`, among those that
/// show.
fn row(win: &mut crate::testing::Window, summary: &str) -> String {
    let d = drawer(win).expect("the drawer is open");
    let at = win.read(|cx| {
        let shown = d.read(cx).shown().expect("rows");
        let commit = shown.history.commits.iter().find(|c| c.summary == summary);
        let id = &commit.expect("the commit").id;
        shown.rows.iter().position(|r| r.id == *id)
    });
    format!("commit:{}", at.expect("its row"))
}

const SHIFT: Modifiers = Modifiers {
    shift: true,
    control: false,
    alt: false,
    platform: false,
    function: false,
};

#[test]
fn a_click_shows_a_commit_and_a_shift_click_a_range() {
    let (_server, _dir, mut win) = opened();
    win.shot("range-drawer");
    let second = row(&mut win, "second");
    win.click(&second);
    win.until_files(&["b.txt"]);
    // The drawer stays, for the other end.
    assert!(drawer(&mut win).is_some());
    let fourth = row(&mut win, "fourth");
    win.click_holding(&fourth, SHIFT);
    win.until_files(&["b.txt", "c.txt", "d.txt"]);
    assert!(drawer(&mut win).is_none(), "a range closes it");
    // The first row is what isn't committed.
    open(&mut win);
    win.click("commit:0");
    win.until_files(&["a.txt"]);
    assert!(drawer(&mut win).is_none());
}

#[test]
fn a_shift_click_first_marks_the_start_and_esc_drops_it() {
    let (_server, _dir, mut win) = opened();
    let third = row(&mut win, "third");
    win.click_holding(&third, SHIFT);
    let d = drawer(&mut win).expect("it stays open");
    assert!(win.read(|cx| d.read(cx).pending().is_some()));
    // Esc drops the mark, and only then closes the drawer.
    win.key("escape");
    let d = drawer(&mut win).expect("still open");
    assert!(win.read(|cx| d.read(cx).pending().is_none()));
    win.key("escape");
    assert!(drawer(&mut win).is_none());
    assert_eq!(win.files(), ["a.txt"], "nothing was picked");
    // A second shift-click picks from the mark, whichever end is first.
    open(&mut win);
    let fourth = row(&mut win, "fourth");
    win.click_holding(&fourth, SHIFT);
    win.click_holding(&third, SHIFT);
    win.until_files(&["c.txt", "d.txt"]);
}

#[test]
fn a_branch_shows_its_own_work() {
    let (_server, _dir, mut win) = opened();
    win.click("open-branch:feature");
    win.until_files(&["feature.txt"]);
    assert!(drawer(&mut win).is_none());
    // Its name in the graph does the same.
    open(&mut win);
    win.click("commit:0");
    win.until_files(&["a.txt"]);
    open(&mut win);
    win.click("ref:feature");
    win.until_files(&["feature.txt"]);
}

#[test]
fn the_search_finds_a_commit_and_enter_picks_it() {
    let (_server, _dir, mut win) = opened();
    let d = drawer(&mut win).expect("the drawer");
    // A letter of a shortcut too: they all go in the box.
    win.key("/");
    win.type_text("third");
    win.pass(SEARCH_WAIT.as_millis() as u64);
    win.until("the match shows", |w| {
        w.read(|cx| d.read(cx).found.as_ref().is_some_and(|f| f.rows.len() == 1))
    });
    win.shot("range-search");
    win.key("enter");
    win.until_files(&["c.txt"]);
    // Esc empties the box, and the graph is back.
    win.key("escape");
    let d = drawer(&mut win).expect("still open");
    assert!(win.read(|cx| {
        let d = d.read(cx);
        !d.is_searching() && d.shown().is_some_and(|g| g.rows.len() == 6)
    }));
}

#[test]
fn a_search_with_no_match_says_so() {
    let (_server, _dir, mut win) = opened();
    let d = drawer(&mut win).expect("the drawer");
    win.key("/");
    win.type_text("nothing like it");
    win.pass(SEARCH_WAIT.as_millis() as u64);
    win.until("the search ends", |w| {
        w.read(|cx| d.read(cx).found.as_ref().is_some_and(|f| f.rows.is_empty()))
    });
    // Enter has nothing to pick.
    win.key("enter");
    assert!(drawer(&mut win).is_some());
    assert_eq!(win.files(), ["a.txt"]);
}

#[test]
fn the_arrows_move_through_the_commits() {
    let (_server, _dir, mut win) = opened();
    let d = drawer(&mut win).expect("the drawer");
    // They start on what shows: the first row, not committed.
    assert_eq!(win.read(|cx| d.read(cx).cursor), Some(0));
    win.key("down");
    assert_eq!(win.read(|cx| d.read(cx).cursor), Some(1));
    win.key("enter");
    win.until_files(&["d.txt"]);
    win.key("end");
    assert_eq!(win.read(|cx| d.read(cx).cursor), Some(5));
    win.key("up");
    assert_eq!(win.read(|cx| d.read(cx).cursor), Some(4));
}

#[test]
fn a_new_commit_shows_up_in_the_open_drawer() {
    let (_server, dir, mut win) = opened();
    let d = drawer(&mut win).expect("the drawer");
    commit_all(dir.path(), "fifth");
    let model = win.model();
    win.act(|cx| model.update(cx, |m, cx| m.reload(cx)));
    win.until("the graph has it", |w| {
        w.read(|cx| {
            let d = d.read(cx);
            let commits = d.graph.as_ref().map(|g| &g.history.commits[..]);
            commits.is_some_and(|c| c.iter().any(|c| c.summary == "fifth"))
        })
    });
}

#[test]
fn the_worktrees_tab_lists_them() {
    let (_server, dir, mut win) = opened();
    let d = drawer(&mut win).expect("the drawer");
    let other = dir.path().join("other tree");
    git(
        dir.path(),
        &["worktree", "add", "-q", &other.to_string_lossy(), "feature"],
    );
    win.click("worktrees");
    win.until("they load", |w| {
        w.read(|cx| matches!(&d.read(cx).worktrees, Some(Ok(list)) if list.len() == 2))
    });
    // The filter has the keys.
    win.type_text("feature");
    win.settle(50);
    win.shot("range-worktrees");
    let filter = win.read(|cx| {
        let filter = d.read(cx).filter.clone().expect("the filter");
        filter.read(cx).value().to_string()
    });
    assert_eq!(filter, "feature");
}
