//! The page in a window with no screen, on a real server: see
//! `testing`. Only with the `shot` feature.

use std::fmt::Write as _;
// GPUI has a `test` of its own, which the page's names bring.
use std::prelude::rust_2024::test;

use super::*;
use crate::api::view;
use crate::diff::links::{Definition, Jump};
use crate::testing::{TestServer, Window, repo};

/// A change in three folders: a small file that calls a helper, the
/// helper, a note, and a big file that starts folded. `src/util.rs`
/// doesn't change.
fn change() -> tempfile::TempDir {
    let mut big_before = String::new();
    let mut big_after = String::new();
    for i in 0..450 {
        let _ = writeln!(big_before, "pub const OLD_{i}: u32 = {i};");
        let _ = writeln!(big_after, "pub const NEW_{i}: u32 = {i};");
    }
    repo(
        &[
            ("src/main.rs", "fn main() {\n    println!(\"hi\");\n}\n"),
            (
                "src/util.rs",
                "pub fn shout(s: &str) -> String {\n    s.to_uppercase()\n}\n",
            ),
            ("src/big.rs", &big_before),
            ("docs/notes.md", "# Notes\n"),
        ],
        &[
            (
                "src/main.rs",
                "mod help;\nmod util;\n\nfn main() {\n    let s = help::greet(\"you\");\n    println!(\"{}\", util::shout(&s));\n}\n",
            ),
            (
                "src/help/mod.rs",
                "pub fn greet(name: &str) -> String {\n    format!(\"hello {name}\")\n}\n",
            ),
            ("src/big.rs", &big_after),
            ("docs/notes.md", "# Notes\n\nMore notes here.\n"),
        ],
    )
}

/// The app on [`change`], in the Standard view.
fn standard() -> (TestServer, tempfile::TempDir, Window) {
    let server = TestServer::start();
    let dir = change();
    let mut win = Window::open(&server.server, dir.path());
    let model = win.model();
    win.act(|cx| model.update(cx, |m, cx| m.set_standard(true, cx)));
    let page = win.page();
    win.until("the page has its files", |w| {
        w.read(|cx| page.read(cx).blocks.len() == 4)
    });
    (server, dir, win)
}

/// The saved view, as the server keeps it.
fn saved_on_server(win: &mut Window) -> view::SavedView {
    let model = win.model();
    let server = win.read(|cx| model.read(cx).server.clone());
    view::get(&server).expect("the saved view")
}

fn block(win: &mut Window, path: &str) -> usize {
    let page = win.page();
    win.read(|cx| page.read(cx).index(path))
        .unwrap_or_else(|| panic!("no block for {path}"))
}

#[test]
fn the_page_lists_every_file_in_folder_order_and_keeps_the_pick() {
    let (_server, _dir, mut win) = standard();
    let page = win.page();
    let model = win.model();
    let files = win.read(|cx| page.read(cx).files.clone());
    assert_eq!(
        files,
        [
            "docs/notes.md",
            "src/help/mod.rs",
            "src/big.rs",
            "src/main.rs"
        ],
        "folders first, then files, each by name"
    );
    win.until("N and P know the files", |w| {
        w.read(|cx| model.read(cx).standard.files == files)
    });
    // The pick is saved, for new tabs and the next start.
    assert!(win.read(|cx| crate::saved_view::standard(cx)));
    win.until("the server keeps it", |w| {
        saved_on_server(w).standard == Some(true)
    });
}

#[test]
fn a_new_user_starts_on_the_page_and_the_canvas_leaves_it_alone() {
    let server = TestServer::start();
    let dir = change();
    let mut win = Window::open(&server.server, dir.path());
    let model = win.model();
    let page = win.page();
    // A home with no settings is a new user's: the page shows.
    win.until("the page shows", |w| {
        w.read(|cx| model.read(cx).standard.on && page.read(cx).blocks.len() == 4)
    });
    // V shows the canvas; the page doesn't follow changes while hidden.
    win.act(|cx| model.update(cx, |m, cx| m.toggle_standard(cx)));
    assert!(!win.read(|cx| model.read(cx).standard.on));
    let server = win.read(|cx| model.read(cx).server.clone());
    win.act(|cx| crate::standard::set_file_order(&server, logic::Order::Reading, cx));
    win.settle(100);
    assert_eq!(win.read(|cx| page.read(cx).order), logic::Order::Folders);
    // Back on the page, it catches up.
    win.act(|cx| model.update(cx, |m, cx| m.toggle_standard(cx)));
    win.until("the page takes the order", |w| {
        w.read(|cx| page.read(cx).order == logic::Order::Reading)
    });
}

#[test]
fn the_reading_order_setting_reorders_the_page() {
    let (_server, _dir, mut win) = standard();
    let page = win.page();
    let model = win.model();
    let server = win.read(|cx| model.read(cx).server.clone());
    win.act(|cx| crate::standard::set_file_order(&server, logic::Order::Reading, cx));
    win.until("the page takes the order", |w| {
        w.read(|cx| page.read(cx).order == logic::Order::Reading)
    });
    let (files, walk) = win.read(|cx| (page.read(cx).files.clone(), model.read(cx).walk()));
    assert_eq!(
        files,
        logic::page_order(&walk, logic::Order::Reading, &walk)
    );
    win.until("the server keeps it", |w| {
        saved_on_server(w).file_order.as_deref() == Some("reading")
    });
}

#[test]
fn a_big_file_starts_folded_and_opens_when_asked() {
    let (_server, _dir, mut win) = standard();
    let page = win.page();
    let big = block(&mut win, "src/big.rs");
    let count = |w: &mut Window| w.read(|cx| page.read(cx).layout.counts[big]);
    assert_eq!(count(&mut win), 0, "900 changed lines: folded");
    win.act(|cx| page.update(cx, |p, cx| p.toggle_fold(big, cx)));
    assert!(count(&mut win) > 0, "opened by hand");
    win.act(|cx| page.update(cx, |p, cx| p.toggle_fold(big, cx)));
    assert_eq!(count(&mut win), 0, "and folded again");
}

#[test]
fn a_reviewed_file_folds() {
    let (_server, _dir, mut win) = standard();
    let page = win.page();
    let model = win.model();
    let main = block(&mut win, "src/main.rs");
    assert!(win.read(|cx| page.read(cx).layout.counts[main] > 0));
    win.act(|cx| page.update(cx, |p, cx| p.set_reviewed("src/main.rs", true, cx)));
    assert!(win.read(|cx| model.read(cx).reviewed_set().contains("src/main.rs")));
    assert_eq!(win.read(|cx| page.read(cx).layout.counts[main]), 0);
    let heads = win.read(|cx| page.read(cx).heads(cx));
    assert!(heads[main].reviewed && heads[main].folded);
}

#[test]
fn a_file_of_the_tree_comes_to_the_top_and_is_selected() {
    let (_server, _dir, mut win) = standard();
    let page = win.page();
    let model = win.model();
    let main = block(&mut win, "src/main.rs");
    win.act(|cx| page.update(cx, |p, cx| p.go_to_file("src/main.rs", cx)));
    win.settle(100);
    assert_eq!(win.read(|cx| page.read(cx).top_block()), Some(main));
    assert_eq!(
        win.read(|cx| model.read(cx).selected.clone()).as_deref(),
        Some("src/main.rs")
    );
    // Picked elsewhere, like on N: the page scrolls to it.
    win.act(|cx| model.update(cx, |m, cx| m.select(Some("docs/notes.md".into()), cx)));
    win.settle(100);
    assert_eq!(win.read(|cx| page.read(cx).top_block()), Some(0));
}

#[test]
fn a_jump_goes_to_the_file_and_back_returns() {
    let (_server, _dir, mut win) = standard();
    let page = win.page();
    let help = block(&mut win, "src/help/mod.rs");
    let offset =
        |w: &mut Window| w.read(|cx| page.read(cx).scroll.0.borrow().base_handle.offset().y);
    let before = offset(&mut win);
    let jump = Jump {
        path: "src/help/mod.rs".into(),
        lines: vec![2],
        side: None,
    };
    win.act(|cx| page.update(cx, |p, cx| p.go(Go::Jump(jump), cx)));
    win.settle(200);
    assert_eq!(win.read(|cx| page.read(cx).trail.len()), 1);
    assert!(win.read(|cx| page.read(cx).blocks[help].panel.is_some()));
    // A jump to a file's top: its header.
    let top = Jump {
        path: "src/main.rs".into(),
        lines: Vec::new(),
        side: None,
    };
    win.act(|cx| page.update(cx, |p, cx| p.go(Go::Jump(top), cx)));
    win.settle(200);
    let main = block(&mut win, "src/main.rs");
    assert_eq!(win.read(|cx| page.read(cx).top_block()), Some(main));
    // Back twice: where it started.
    assert!(win.act(|cx| page.update(cx, |p, cx| p.back(cx))));
    assert!(win.act(|cx| page.update(cx, |p, cx| p.back(cx))));
    assert_eq!(offset(&mut win), before);
    assert!(
        !win.act(|cx| page.update(cx, |p, cx| p.back(cx))),
        "no more"
    );
}

#[test]
fn a_file_outside_the_change_opens_on_the_page_and_closes() {
    let (_server, dir, mut win) = standard();
    let page = win.page();
    let model = win.model();
    let (key, range) = win.read(|cx| {
        let m = model.read(cx);
        (
            m.repo().key.clone(),
            m.repo().range.clone().unwrap_or_default(),
        )
    });
    let def = Definition {
        path: "src/util.rs".into(),
        name: "shout".into(),
        line: Some(1),
        confirmed: true,
        operation: None,
    };
    let go = Go::Visit {
        def: def.clone(),
        repo: dir.path().display().to_string(),
        key: key.clone(),
        range: range.clone(),
    };
    win.act(|cx| page.update(cx, |p, cx| p.go(go, cx)));
    win.until("the file loads", |w| {
        w.read(|cx| {
            let p = page.read(cx);
            p.blocks.iter().any(|b| b.visit && b.path == "src/util.rs")
        })
    });
    let at = block(&mut win, "src/util.rs");
    let heads = win.read(|cx| page.read(cx).heads(cx));
    assert_eq!(heads[at].status, "Outside the change");
    assert!(!heads[at].folded && !heads[at].can_review);
    // The same file again: still one.
    let again = Go::Visit {
        def,
        repo: dir.path().display().to_string(),
        key,
        range,
    };
    win.act(|cx| page.update(cx, |p, cx| p.go(again, cx)));
    assert_eq!(win.read(|cx| page.read(cx).blocks.len()), 5);
    win.act(|cx| page.update(cx, |p, cx| p.close_visit(at, cx)));
    assert_eq!(win.read(|cx| page.read(cx).blocks.len()), 4);
    // A file that changed can't be closed so.
    win.act(|cx| page.update(cx, |p, cx| p.close_visit(0, cx)));
    assert_eq!(win.read(|cx| page.read(cx).blocks.len()), 4);
}

#[test]
fn a_jump_to_a_file_outside_the_change_opens_it() {
    let (_server, _dir, mut win) = standard();
    let page = win.page();
    let jump = Jump {
        path: "src/util.rs".into(),
        lines: vec![1],
        side: None,
    };
    win.act(|cx| page.update(cx, |p, cx| p.go(Go::Jump(jump), cx)));
    win.until("the file opens", |w| {
        w.read(|cx| page.read(cx).blocks.iter().any(|b| b.visit))
    });
}

#[test]
fn folders_fold_in_the_tree() {
    let (_server, _dir, mut win) = standard();
    let page = win.page();
    win.act(|cx| page.update(cx, |p, cx| p.toggle_dir("src", cx)));
    assert!(win.read(|cx| page.read(cx).folded_dirs.contains("src")));
    win.act(|cx| page.update(cx, |p, cx| p.toggle_dir("src", cx)));
    assert!(win.read(|cx| page.read(cx).folded_dirs.is_empty()));
}

#[test]
fn the_tree_keeps_its_dragged_width() {
    let (_server, _dir, mut win) = standard();
    let model = win.model();
    let server = win.read(|cx| model.read(cx).server.clone());
    assert_eq!(win.read(|cx| tree_width(cx)), TREE_W);
    win.act(|cx| {
        crate::saved_view::set_width("tree", 333.4, cx);
        crate::saved_view::save_width(&server, "tree", cx);
    });
    assert_eq!(win.read(|cx| tree_width(cx)), 333.0);
    win.until("the server keeps it", |w| {
        saved_on_server(w).widths.get("tree") == Some(&333)
    });
    // Too wide, or too narrow: kept in bounds.
    win.act(|cx| crate::saved_view::set_width("tree", 5000.0, cx));
    assert_eq!(win.read(|cx| tree_width(cx)), TREE_MAX);
    win.act(|cx| crate::saved_view::set_width("tree", 10.0, cx));
    assert_eq!(win.read(|cx| tree_width(cx)), TREE_MIN);
    // A double-click on the edge puts it back.
    win.act(|cx| crate::saved_view::reset_width(&server, "tree", cx));
    assert_eq!(win.read(|cx| tree_width(cx)), TREE_W);
    win.until("the server forgets it", |w| {
        !saved_on_server(w).widths.contains_key("tree")
    });
}

#[test]
fn the_other_switches_are_kept_too() {
    let (_server, _dir, mut win) = standard();
    let model = win.model();
    let server = win.read(|cx| model.read(cx).server.clone());
    let change = view::SavedView {
        findings: Some(true),
        outside: Some(true),
        unchanged_links: Some(true),
        line_names: Some("all".into()),
        ..view::SavedView::default()
    };
    win.act(|cx| crate::saved_view::save_flag(&server, change, cx));
    assert!(win.read(|cx| crate::saved_view::findings(cx)));
    assert!(win.read(|cx| crate::saved_view::outside(cx)));
    assert!(win.read(|cx| crate::saved_view::unchanged_links(cx)));
    win.until("the server keeps them", |w| {
        let saved = saved_on_server(w);
        saved.findings == Some(true)
            && saved.outside == Some(true)
            && saved.unchanged_links == Some(true)
            && saved.line_names.as_deref() == Some("all")
    });
}
