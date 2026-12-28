//! The page in a window with no screen, on a real server: see
//! `testing`. Only with the `shot` feature.

use std::fmt::Write as _;
// GPUI has a `test` of its own, which the page's names bring.
use std::prelude::rust_2024::test;

use super::*;
use crate::api::view;
use crate::diff::links::{Definition, Jump};
use crate::testing::{Setup, TestServer, Window, repo};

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
    standard_on(TestServer::start())
}

/// [`standard`], with no first-run setup over it: the keys reach it.
fn standard_with_keys() -> (TestServer, tempfile::TempDir, Window) {
    standard_on(TestServer::with(Setup::seen()))
}

fn standard_on(server: TestServer) -> (TestServer, tempfile::TempDir, Window) {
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
    assert_eq!(count(&mut win), logic::HELD, "900 changed lines: folded");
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
        direction: Some(kopling_canvas::Direction::Down),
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
            && saved.direction == Some(kopling_canvas::Direction::Down)
    });
}

/// How far down the page is, in pixels.
fn scrolled(win: &mut Window) -> f32 {
    let page = win.page();
    win.read(|cx| {
        -page
            .read(cx)
            .scroll
            .0
            .borrow()
            .base_handle
            .offset()
            .y
            .as_f32()
    })
}

/// Scrolls `path`'s header to the top, and `below` rows under it.
fn read_at(win: &mut Window, path: &str, below: usize) {
    let page = win.page();
    let b = block(win, path);
    win.act(|cx| {
        page.update(cx, |p, cx| {
            let y = -px((p.layout.starts[b] + below) as f32 * row_height());
            p.scroll
                .0
                .borrow()
                .base_handle
                .set_offset(point(px(0.0), y));
            cx.notify();
        })
    });
    win.settle(100);
}

/// The file at the top, and how many rows of it are above.
fn reading(win: &mut Window) -> (String, usize) {
    let page = win.page();
    win.read(|cx| {
        let p = page.read(cx);
        let b = p.top_block().expect("a file at the top");
        (p.blocks[b].path.clone(), p.top_slot() - p.layout.starts[b])
    })
}

/// Opens `path`, a file outside the change, as ⌘+click does.
fn open_outside(win: &mut Window, path: &str) {
    let page = win.page();
    let jump = Jump {
        path: path.into(),
        lines: vec![1],
        side: None,
    };
    win.act(|cx| page.update(cx, |p, cx| p.go(Go::Jump(jump), cx)));
    win.settle(200);
}

/// The page's files, in order, with `*` on those outside the change.
fn on_page(win: &mut Window) -> Vec<String> {
    let page = win.page();
    win.read(|cx| {
        let blocks = &page.read(cx).blocks;
        blocks
            .iter()
            .map(|b| format!("{}{}", b.path, if b.visit { "*" } else { "" }))
            .collect()
    })
}

#[test]
fn keys_scroll_with_a_folded_file_at_the_top() {
    let (_server, _dir, mut win) = standard_with_keys();
    let page = win.page();
    let model = win.model();
    let big = block(&mut win, "src/big.rs");
    // As N does: to its header, still folded.
    win.act(|cx| model.update(cx, |m, cx| m.select(Some("src/big.rs".into()), cx)));
    win.settle(200);
    assert_eq!(win.read(|cx| page.read(cx).top_block()), Some(big));
    assert!(
        win.read(|cx| page.read(cx).blocks[big].panel.is_none()),
        "never opened"
    );
    let before = scrolled(&mut win);
    win.key("j");
    win.settle(600);
    let after = scrolled(&mut win);
    assert!((after - before - STEP).abs() < 1.0, "{before} to {after}");
    win.key("k");
    win.settle(600);
    assert!((scrolled(&mut win) - before).abs() < 1.0);
}

#[test]
fn a_key_scrolls_its_whole_way_past_the_ends_of_files() {
    let (_server, _dir, mut win) = standard_with_keys();
    let page = win.page();
    let start = reading(&mut win).0;
    let step = win.read(|cx| page_height(&page.read(cx).scroll));
    let room = win.read(|cx| {
        let base = page.read(cx).scroll.0.borrow().base_handle.clone();
        base.max_offset().y.as_f32()
    });
    win.key("pagedown");
    win.settle(800);
    let went = scrolled(&mut win);
    let want = step.min(room);
    assert!((went - want).abs() < 1.0, "{went} of {want}");
    assert_ne!(reading(&mut win).0, start, "into another file");
}

#[test]
fn a_folded_file_opens_from_the_tree() {
    let (_server, _dir, mut win) = standard();
    let page = win.page();
    let big = block(&mut win, "src/big.rs");
    assert_eq!(win.read(|cx| page.read(cx).layout.counts[big]), logic::HELD);
    win.act(|cx| page.update(cx, |p, cx| p.go_to_file("src/big.rs", cx)));
    win.settle(200);
    assert!(win.read(|cx| page.read(cx).layout.counts[big]) > 0);
    assert_eq!(reading(&mut win), ("src/big.rs".into(), 0));
    // One that isn't folded has nothing kept, so Reviewed still folds it.
    win.act(|cx| page.update(cx, |p, cx| p.go_to_file("src/main.rs", cx)));
    assert!(win.read(|cx| !page.read(cx).folds.contains_key("src/main.rs")));
}

#[test]
fn back_finds_its_line_after_files_above_folded() {
    let (_server, _dir, mut win) = standard();
    let page = win.page();
    let jump = |path: &str| {
        Go::Jump(Jump {
            path: path.into(),
            lines: Vec::new(),
            side: None,
        })
    };
    read_at(&mut win, "src/main.rs", 4);
    assert_eq!(reading(&mut win), ("src/main.rs".into(), 4));
    let before = scrolled(&mut win);
    win.act(|cx| page.update(cx, |p, cx| p.go(jump("docs/notes.md"), cx)));
    win.settle(200);
    win.act(|cx| page.update(cx, |p, cx| p.toggle_fold(0, cx)));
    assert!(win.act(|cx| page.update(cx, |p, cx| p.back(cx))));
    win.settle(100);
    assert_eq!(reading(&mut win), ("src/main.rs".into(), 4));
    assert!(scrolled(&mut win) < before, "the file above got shorter");

    // The file itself folded: its header, also from its first row.
    read_at(&mut win, "src/main.rs", HEAD);
    win.act(|cx| page.update(cx, |p, cx| p.go(jump("docs/notes.md"), cx)));
    win.settle(200);
    let main = block(&mut win, "src/main.rs");
    win.act(|cx| page.update(cx, |p, cx| p.toggle_fold(main, cx)));
    assert!(win.act(|cx| page.update(cx, |p, cx| p.back(cx))));
    win.settle(100);
    assert_eq!(reading(&mut win), ("src/main.rs".into(), 0));
}

#[test]
fn back_skips_a_file_that_was_closed() {
    let (_server, _dir, mut win) = standard();
    let page = win.page();
    read_at(&mut win, "src/main.rs", 3);
    open_outside(&mut win, "src/util.rs");
    let util = block(&mut win, "src/util.rs");
    read_at(&mut win, "src/util.rs", 1);
    let notes = Jump {
        path: "docs/notes.md".into(),
        lines: Vec::new(),
        side: None,
    };
    win.act(|cx| page.update(cx, |p, cx| p.go(Go::Jump(notes), cx)));
    win.settle(200);
    win.act(|cx| page.update(cx, |p, cx| p.close_visit(util, cx)));
    assert!(win.act(|cx| page.update(cx, |p, cx| p.back(cx))));
    win.settle(100);
    assert_eq!(reading(&mut win), ("src/main.rs".into(), 3));
    assert!(!win.act(|cx| page.update(cx, |p, cx| p.back(cx))));
}

#[test]
fn a_file_outside_the_change_stays_when_the_changed_files_change() {
    let (_server, dir, mut win) = standard();
    let page = win.page();
    let model = win.model();
    read_at(&mut win, "src/help/mod.rs", 0);
    open_outside(&mut win, "src/util.rs");
    let before = [
        "docs/notes.md",
        "src/help/mod.rs",
        "src/util.rs*",
        "src/big.rs",
        "src/main.rs",
    ];
    assert_eq!(on_page(&mut win), before);
    let at = block(&mut win, "src/util.rs");
    let panel = win.read(|cx| page.read(cx).blocks[at].panel.clone());

    // An agent adds a file.
    crate::testing::write(dir.path(), "docs/more.md", "# More\n");
    win.act(|cx| model.update(cx, |m, cx| m.reload(cx)));
    win.until("the new file shows", |w| on_page(w).len() == 6);
    let mut after = before.to_vec();
    after.insert(0, "docs/more.md");
    assert_eq!(on_page(&mut win), after);
    let at = block(&mut win, "src/util.rs");
    assert!(
        win.read(|cx| page.read(cx).blocks[at].panel == panel),
        "the same panel"
    );

    // It changes the file that was opened: the page has it once.
    crate::testing::write(dir.path(), "src/util.rs", "pub fn shout() {}\n");
    win.act(|cx| model.update(cx, |m, cx| m.reload(cx)));
    win.until("the file is in the change", |w| {
        on_page(w).contains(&"src/util.rs".to_string())
    });
    assert!(!on_page(&mut win).contains(&"src/util.rs*".to_string()));
}

#[test]
fn a_file_outside_the_change_goes_with_another_range() {
    let (_server, _dir, mut win) = standard();
    let model = win.model();
    open_outside(&mut win, "src/util.rs");
    assert!(on_page(&mut win).contains(&"src/util.rs*".to_string()));
    let range = DiffRange::LastCommits { n: 1 };
    win.act(|cx| model.update(cx, |m, cx| m.pick_range(range, cx)));
    win.until("the file is gone", |w| {
        !on_page(w).contains(&"src/util.rs*".to_string())
    });
}

#[test]
fn a_files_header_is_as_wide_as_its_code() {
    let (_server, _dir, mut win) = standard_with_keys();
    let page = win.page();
    win.settle(300);
    let head = crate::widgets::spot_at("standard-head:0").expect("the first header");
    // The rows are as wide as the list, and cut off at its edges.
    let list = win.read(|cx| page.read(cx).scroll.0.borrow().base_handle.bounds());
    // The spot is inside the header's border, one pixel wide.
    assert_eq!(head.left() - px(1.0), list.left());
    assert_eq!(head.right() + px(1.0), list.right());
    win.shot("standard-card");
    read_at(&mut win, "src/main.rs", 4);
    win.shot("standard-card-sticky");
}

/// A change with a removed line beside two added ones, one of them long,
/// and a new file.
fn sided() -> (TestServer, tempfile::TempDir, Window) {
    let server = TestServer::with(Setup::seen());
    let long = format!("    let total = sum(&[{}]);\n", "12345, ".repeat(40));
    let after = format!("fn main() {{\n{long}    show(total);\n}}\n\nfn end() {{}}\n");
    let dir = repo(
        &[(
            "a.rs",
            "fn main() {\n    let total = count(&[1]);\n}\n\nfn end() {}\n",
        )],
        &[("a.rs", &after), ("b.rs", "fn new() {}\n")],
    );
    let mut win = Window::open(&server.server, dir.path());
    let model = win.model();
    win.act(|cx| model.update(cx, |m, cx| m.set_standard(true, cx)));
    let page = win.page();
    win.until("the page has its files", |w| {
        w.read(|cx| page.read(cx).blocks.len() == 2)
    });
    win.settle(300);
    (server, dir, win)
}

fn counts(win: &mut Window) -> Vec<usize> {
    let page = win.page();
    win.read(|cx| page.read(cx).layout.counts.clone())
}

#[test]
fn side_by_side_pairs_the_lines_up_and_is_kept() {
    let (_server, _dir, mut win) = sided();
    let page = win.page();
    let unified = counts(&mut win);
    win.shot("sides-unified");
    win.key("b");
    win.settle(300);
    assert!(win.read(|cx| page.read(cx).split.get()));
    // B leaves the canvas as it was: it doesn't show.
    let model = win.model();
    let grouping = win.read(|cx| model.read(cx).options.grouping);
    assert_eq!(grouping, kopling_canvas::Grouping::default());
    let split = counts(&mut win);
    // The removed line shares its line with an added one. The new file
    // has nothing to put beside it: as before.
    assert_eq!(split, [unified[0] - 1, unified[1]]);
    win.shot("sides-split");
    win.until("the server keeps it", |w| {
        saved_on_server(w).side_by_side == Some(true)
    });
    win.click("side-by-side:0");
    win.settle(100);
    assert_eq!(counts(&mut win), unified);
    assert!(!win.read(|cx| crate::saved_view::side_by_side(cx)));
}

#[test]
fn side_by_side_scrolls_sideways_as_far_as_the_longest_line() {
    let (_server, _dir, mut win) = sided();
    let page = win.page();
    win.key("b");
    win.settle(300);
    let base = win.read(|cx| page.read(cx).scroll.0.borrow().base_handle.clone());
    // 280 characters in about half of 900 pixels.
    let room = base.max_offset().x.as_f32();
    assert!((1000.0..2600.0).contains(&room), "{room}");
    win.act(|cx| {
        page.update(cx, |_, cx| {
            base.set_offset(point(px(-room), px(0.0)));
            cx.notify();
        })
    });
    win.settle(100);
    win.shot("sides-scrolled");
}

#[test]
fn a_selection_stays_in_its_half() {
    use crate::diff::data::Side;
    let (_server, _dir, mut win) = sided();
    let page = win.page();
    win.key("b");
    win.settle(300);
    let panel = win
        .read(|cx| page.read(cx).blocks[0].panel.clone())
        .expect("the first file's panel");
    // From the first line of code, down past the change.
    let (list, start) = win.read(|cx| {
        let p = page.read(cx);
        let list = p.scroll.0.borrow().base_handle.bounds();
        (list, p.layout.body_start(0))
    });
    let mut pick = |side: Side| {
        let window = win.window;
        let half = list.size.width / 2.0;
        let x = match side {
            Side::Old => list.left() + half - px(4.0),
            Side::New => list.right() - px(4.0),
        };
        // Its header is the first line.
        let y = |line: usize| {
            list.top() + px((start + line) as f32 * row_height() + row_height() / 2.0)
        };
        let left = match side {
            Side::Old => list.left() + px(80.0),
            Side::New => list.left() + half + px(80.0),
        };
        win.cx
            .update_window(window, |_, window, cx| {
                panel.update(cx, |p, cx| {
                    let down = MouseDownEvent {
                        button: MouseButton::Left,
                        position: point(left, y(1)),
                        click_count: 3,
                        ..Default::default()
                    };
                    p.press(&down, window, cx);
                    p.drag_to(point(x, y(4)), window, cx);
                    p.let_go(cx);
                });
            })
            .expect("the window");
        win.settle(50);
        win.shot(match side {
            Side::Old => "sides-picked-old",
            Side::New => "sides-picked-new",
        });
        win.read(|cx| panel.read(cx).selected_code())
    };
    let old = pick(Side::Old);
    assert_eq!(old, "fn main() {\n    let total = count(&[1]);\n}");
    let new = pick(Side::New);
    assert!(new.contains("sum(") && new.contains("show(total)"), "{new}");
    assert!(!new.contains("count("), "{new}");
}

#[test]
fn switching_sides_keeps_the_line_at_the_top() {
    let (_server, _dir, mut win) = sided();
    let page = win.page();
    // The empty line under the change: one line higher side by side.
    read_at(&mut win, "a.rs", HEAD + 6);
    let line = |w: &mut Window| {
        w.read(|cx| {
            let pilot = page.read(cx).pilot().expect("a file at the top");
            pilot.read(cx).place().map(|p| (p.0, p.1))
        })
    };
    let before = line(&mut win);
    assert_eq!(before, Some((Some(4), Some(5))));
    win.key("b");
    win.settle(200);
    assert!(win.read(|cx| page.read(cx).split.get()));
    assert_eq!(line(&mut win), before);
    assert_eq!(reading(&mut win), ("a.rs".into(), HEAD + 5));
    win.key("b");
    win.settle(200);
    assert_eq!(line(&mut win), before);
    assert_eq!(reading(&mut win), ("a.rs".into(), HEAD + 6));
}

#[test]
fn a_comment_goes_under_the_pair_of_its_line() {
    let server = TestServer::with(Setup::seen());
    let dir = repo(
        &[(
            "a.rs",
            "fn main() {\n    let total = count(&items);\n    print(total, 1);\n}\n",
        )],
        &[(
            "a.rs",
            "fn main() {\n    let total = sum(&items);\n    print(total, 2, true);\n}\n",
        )],
    );
    let mut win = Window::open(&server.server, dir.path());
    let model = win.model();
    win.act(|cx| model.update(cx, |m, cx| m.set_standard(true, cx)));
    win.key("b");
    win.settle(300);
    let before = counts(&mut win)[0];
    // On the first removed line, in the left half.
    win.click("add-comment:2-");
    win.settle(300);
    let page = win.page();
    let panel = win
        .read(|cx| page.read(cx).blocks[0].panel.clone())
        .expect("the file's panel");
    let lines = win.read(|cx| panel.read(cx).lines());
    let form = counts(&mut win)[0] - before;
    assert!(form > 1, "the form takes rows of its own");
    // Header, the unchanged line, the first pair, the form, the second.
    let kinds: Vec<bool> = (0..lines.len())
        .map(|i| lines.of(lines.row(i)) == i && !lines.is_pair(i))
        .collect();
    assert_eq!(&kinds[..4], [true, false, false, true]);
    assert!(!kinds[3 + form], "the second pair is under the form");
    win.act(|cx| panel.update(cx, |p, cx| p.toggle_blame(cx)));
    win.settle(500);
    win.shot("sides-comment");
}

#[test]
fn side_by_side_waits_for_room() {
    let (_server, _dir, mut win) = sided();
    let page = win.page();
    let model = win.model();
    win.key("b");
    win.settle(100);
    let split = |w: &mut Window| w.read(|cx| page.read(cx).split.get());
    assert!(split(&mut win));
    // The tree takes the room: one column, and the pick stays.
    win.act(|cx| crate::saved_view::set_width("tree", TREE_MAX, cx));
    win.act(|cx| page.update(cx, |_, cx| cx.notify()));
    win.settle(200);
    assert!(!split(&mut win));
    assert!(win.read(|cx| model.read(cx).standard.side_by_side));
    win.act(|cx| crate::saved_view::set_width("tree", TREE_W, cx));
    win.act(|cx| page.update(cx, |_, cx| cx.notify()));
    win.settle(200);
    assert!(split(&mut win));
}

#[test]
fn a_big_file_says_why_it_is_folded() {
    let (_server, _dir, mut win) = standard_with_keys();
    let page = win.page();
    let big = block(&mut win, "src/big.rs");
    assert_eq!(counts(&mut win)[big], logic::HELD);
    // The tree has marks for new files.
    win.shot("standard-held");
    win.click(&format!("standard-show:{big}"));
    win.settle(200);
    assert!(counts(&mut win)[big] >= 900, "its diff shows");
    // Folded by hand, it is only its header.
    win.act(|cx| page.update(cx, |p, cx| p.toggle_fold(big, cx)));
    assert_eq!(counts(&mut win)[big], 0);
}

#[test]
fn fold_all_and_open_all() {
    let (_server, _dir, mut win) = standard_with_keys();
    read_at(&mut win, "src/main.rs", 3);
    win.click("standard-fold-all");
    win.settle(200);
    assert_eq!(counts(&mut win), [0; 4]);
    assert_eq!(reading(&mut win), ("src/main.rs".into(), 0));
    win.click("standard-fold-all");
    win.settle(200);
    assert!(counts(&mut win).iter().all(|&n| n > 0));
    assert_eq!(reading(&mut win), ("src/main.rs".into(), 0));
}

#[test]
fn r_folds_a_file_opened_by_hand() {
    let (_server, _dir, mut win) = standard_with_keys();
    let page = win.page();
    let b = block(&mut win, "src/main.rs");
    win.act(|cx| page.update(cx, |p, cx| p.fold_all(false, cx)));
    read_at(&mut win, "src/main.rs", 0);
    win.key("r");
    win.settle(200);
    assert_eq!(counts(&mut win)[b], 0, "reviewed, it folds");
}

/// The find bar's match, how many there are, and in how many files.
fn finding(win: &mut Window) -> (usize, usize, usize) {
    let page = win.page();
    win.read(|cx| page.read(cx).find_label())
}

#[test]
fn find_goes_through_every_file() {
    let (_server, _dir, mut win) = standard_with_keys();
    let page = win.page();
    let big = block(&mut win, "src/big.rs");
    win.key("ctrl-f");
    // In the note, the helper, and main twice: "help" and "hello".
    win.type_text("hel");
    win.settle(300);
    assert_eq!(finding(&mut win), (0, 3, 2));
    win.key("enter");
    win.settle(300);
    assert_eq!(finding(&mut win), (1, 3, 2));
    win.shot("standard-find");
    win.key("shift-enter");
    win.key("shift-enter");
    win.settle(200);
    assert_eq!(finding(&mut win), (2, 3, 2), "round the start");
    win.key("escape");
    win.settle(100);
    assert!(win.read(|cx| page.read(cx).find.is_none()));

    // A match in the big folded file opens it, and moving on folds it.
    win.key("ctrl-f");
    win.type_text("new_44");
    win.settle(300);
    // 44, and 440 to 449.
    assert_eq!(finding(&mut win), (0, 11, 1));
    assert!(counts(&mut win)[big] >= 900);
    assert_eq!(reading(&mut win).0, "src/big.rs");
    win.shot("standard-find-big");
    // Side by side, the marks stay on their lines.
    win.act(|cx| {
        page.update(cx, |p, cx| {
            p.model.update(cx, |m, cx| m.set_side_by_side(true, cx))
        })
    });
    win.settle(300);
    win.key("down");
    win.settle(300);
    assert_eq!(finding(&mut win), (1, 11, 1));
    win.shot("standard-find-sides");
    win.act(|cx| {
        page.update(cx, |p, cx| {
            p.model.update(cx, |m, cx| m.set_side_by_side(false, cx))
        })
    });
    win.key("ctrl-a");
    win.type_text("greet");
    win.settle(300);
    assert_eq!(counts(&mut win)[big], logic::HELD);
    assert_eq!(finding(&mut win).1, 2);
}

#[test]
fn a_renamed_file_names_the_old_one() {
    assert_eq!(old_name("src/a.rs", "src/b.rs"), "a.rs");
    assert_eq!(old_name("lib/a.rs", "src/a.rs"), "lib/a.rs");
    // The repo's key is in front of the new path only.
    assert_eq!(old_name("src/a.rs", "web/src/b.rs"), "a.rs");
}

#[test]
fn a_file_counts_its_open_comments() {
    let (_server, _dir, mut win) = standard_with_keys();
    let page = win.page();
    let model = win.model();
    let label = win.read(|cx| {
        let range = model.read(cx).repo().range.clone();
        range.unwrap_or_default().label()
    });
    let thread = |id: u64, range: &str, resolved: bool| {
        serde_json::from_value(serde_json::json!({ "comments": [{
            "id": id, "reply_to": null, "range": range, "path": "src/main.rs",
            "line": 1, "side": "new", "body": "Why?", "author": "you",
            "created_at": "2026-12-26T09:00:00Z", "resolved": resolved,
        }]}))
        .expect("a thread")
    };
    let threads = vec![
        thread(1, &label, false),
        thread(2, &label, false),
        thread(3, &label, true),
        thread(4, "another range", false),
    ];
    win.act(|cx| {
        model.update(cx, |m, cx| {
            m.comments.threads = Rc::new(threads);
            m.comments.version += 1;
            cx.notify();
        })
    });
    win.settle(200);
    let counted = win.read(|cx| page.read(cx).threads.clone());
    assert_eq!(counted, HashMap::from([("src/main.rs".to_string(), 2)]));
    win.shot("standard-threads");
}

#[test]
fn settings_change_the_open_page() {
    let server = TestServer::with(Setup::seen());
    let dir = repo(
        &[("a.rs", "fn a() {}\nfn b() {}\n"), ("b.rs", "fn c() {}\n")],
        &[
            ("a.rs", "fn a() {}\n  fn b() {}\n"),
            ("b.rs", "fn d() {}\n"),
        ],
    );
    let mut win = Window::open(&server.server, dir.path());
    let model = win.model();
    win.act(|cx| model.update(cx, |m, cx| m.set_standard(true, cx)));
    let page = win.page();
    let b = block(&mut win, "b.rs");
    let set = |win: &mut Window, key: &str, value: serde_json::Value| {
        let status = crate::api::settings::set(&server.server, key, Some(value)).unwrap();
        win.act(|cx| crate::settings::apply(&status, cx));
    };

    set(&mut win, "fold_lines", 1.into());
    win.until("two changed lines fold", |w| {
        w.read(|cx| {
            let p = page.read(cx);
            p.held(&p.blocks[b], cx)
        })
    });
    set(&mut win, "fold_lines", 0.into());
    win.until("0 folds none", |w| {
        w.read(|cx| {
            let p = page.read(cx);
            !p.held(&p.blocks[b], cx)
        })
    });

    set(&mut win, "ignore_whitespace", true.into());
    win.until("only the other file has lines", |w| {
        w.read(|cx| {
            let m = model.read(cx);
            m.file("a.rs").and_then(|f| f.note()) == Some("Only whitespace changed")
                && m.file("b.rs").is_some_and(|f| f.additions == 1)
        })
    });
}
