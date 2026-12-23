//! The file panel on the canvas, in a window with no screen, on a real
//! server: see `testing`. Only with the `shot` feature.

use std::fmt::Write as _;
// GPUI has a `test` of its own, which the panel's names bring.
use std::prelude::rust_2024::test;

use super::*;
use crate::testing::{Setup, TestServer, repo};

/// The panel, on a change to two ends of `src/a.rs`, a new `src/b.rs`,
/// and `src/util.rs`, which didn't change.
struct Panel {
    win: crate::testing::Window,
    panel: Entity<DiffPanel>,
    server: TestServer,
    dir: tempfile::TempDir,
}

const A: &str = "src/a.rs";
const B: &str = "src/b.rs";
const UTIL: &str = "src/util.rs";

fn opened() -> Panel {
    let lines = |first: &str, last: &str| {
        let mut out = format!("pub const FIRST: u32 = {first};\n");
        for i in 0..80 {
            let _ = writeln!(out, "pub const C{i}: u32 = {i};");
        }
        let _ = writeln!(out, "pub const LAST: u32 = {last};");
        out
    };
    let dir = repo(
        &[
            (A, &lines("1", "1")),
            (
                UTIL,
                "pub fn shout(s: &str) -> String {\n    s.to_uppercase()\n}\n",
            ),
        ],
        &[
            (A, &lines("2", "2")),
            (B, "pub fn greet() -> u32 {\n    1\n}\n"),
        ],
    );
    let server = TestServer::with(Setup::seen());
    let mut win = crate::testing::Window::open(&server.server, dir.path());
    let tab = win.tab();
    let panel = win.read(|cx| tab.read(cx).files());
    let mut p = Panel {
        win,
        panel,
        server,
        dir,
    };
    p.pick(Some(A));
    p
}

impl Panel {
    /// Picks a file on the canvas, or none.
    fn pick(&mut self, path: Option<&str>) {
        let model = self.win.model();
        let path = path.map(String::from);
        self.win
            .act(|cx| model.update(cx, |m, cx| m.select(path, cx)));
        self.win.settle(50);
    }

    fn act<R>(&mut self, f: impl FnOnce(&mut DiffPanel, &mut Context<DiffPanel>) -> R) -> R {
        let panel = self.panel.clone();
        self.win.act(|cx| panel.update(cx, f))
    }

    fn path(&mut self) -> Option<String> {
        let panel = self.panel.clone();
        self.win
            .read(|cx| panel.read(cx).path().map(str::to_string))
    }

    /// Where the "← Back to…" button goes, when it shows.
    fn back(&mut self) -> Option<String> {
        let panel = self.panel.clone();
        self.win
            .read(|cx| panel.read(cx).jumps.back.as_ref().map(|b| b.path.clone()))
    }

    /// Reads from the frame it draws now.
    fn frame<R>(&mut self, f: impl FnOnce(&Frame) -> R) -> R {
        let (panel, window) = (self.panel.clone(), self.win.window);
        let frame = self
            .win
            .cx
            .update_window(window, |_, window, cx| {
                panel.update(cx, |p, cx| p.prepare(window, cx))
            })
            .expect("the window");
        f(&frame.expect("a file shows"))
    }

    /// How many lines of code show.
    fn lines(&mut self) -> usize {
        self.frame(|f| {
            let code = |r: &&Row| matches!(r, Row::Code(_));
            f.rows.iter().filter(code).count()
        })
    }

    /// The text of the rows that flash.
    fn flashing(&mut self) -> Vec<String> {
        self.frame(|f| {
            let Some((rows, _)) = &f.look.flash else {
                return Vec::new();
            };
            let mut at: Vec<usize> = rows.iter().map(|i| i - f.above).collect();
            at.sort_unstable();
            at.iter()
                .filter_map(|&i| match f.rows.get(i)? {
                    Row::Code(c) => Some(c.text.trim().to_string()),
                    _ => None,
                })
                .collect()
        })
    }

    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Panel) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(self) {
            assert!(Instant::now() < end, "timed out: {what}");
            self.win.settle(20);
        }
    }
}

fn jump(path: &str, line: u32) -> Jump {
    Jump {
        path: path.into(),
        lines: vec![line],
        side: Some(Side::New),
    }
}

fn shout() -> Definition {
    Definition {
        path: UTIL.into(),
        name: "shout".into(),
        line: Some(2),
        confirmed: true,
        operation: None,
    }
}

#[test]
fn a_jump_flashes_its_lines_and_back_returns() {
    let mut p = opened();
    p.act(|p, cx| p.jump_to(jump(B, 2), cx));
    p.until("the lines flash", |p| p.flashing() == ["1"]);
    assert_eq!(p.path().as_deref(), Some(B));
    assert_eq!(p.back().as_deref(), Some(A));
    // It fades.
    p.win.pass(1700);
    assert!(p.flashing().is_empty());
    p.win.click("back");
    assert_eq!(p.path().as_deref(), Some(A));
    assert_eq!(p.back(), None);
}

#[test]
fn a_file_picked_by_hand_has_no_way_back() {
    let mut p = opened();
    p.act(|p, cx| p.jump_to(jump(B, 2), cx));
    p.until("the lines flash", |p| !p.flashing().is_empty());
    p.pick(Some(A));
    assert_eq!(p.path().as_deref(), Some(A));
    assert_eq!(p.back(), None);
    assert!(p.flashing().is_empty(), "nor the jump's flash");
    // A jump, and then nothing picked: closed, and no way back after.
    p.act(|p, cx| p.jump_to(jump(B, 2), cx));
    p.pick(None);
    assert_eq!(p.path(), None);
    p.pick(Some(B));
    assert_eq!(p.back(), None);
}

#[test]
fn a_jump_to_a_hidden_line_shows_the_whole_file() {
    let mut p = opened();
    let few = p.lines();
    assert!(few < 20, "only the hunks: {few}");
    // Within the file: no way back.
    p.act(|p, cx| p.jump_to(jump(A, 40), cx));
    p.until("the line flashes", |p| {
        p.flashing() == ["pub const C38: u32 = 38;"]
    });
    assert_eq!(p.back(), None);
    // The new side has 82 lines, and two removed ones show too.
    assert_eq!(p.lines(), 84);
    // Only for this visit: the diff again next time.
    p.pick(Some(B));
    p.pick(Some(A));
    assert_eq!(p.lines(), few);
}

#[test]
fn a_file_outside_the_change_opens_and_back_and_forward_work() {
    let mut p = opened();
    p.act(|p, cx| p.visit(shout(), cx));
    p.until("it loads", |p| p.lines() == 3);
    assert_eq!(p.path().as_deref(), Some(UTIL));
    assert_eq!(p.back().as_deref(), Some(A));
    assert_eq!(p.flashing(), ["s.to_uppercase()"]);
    assert!(p.frame(|f| f.look.excerpts.is_some()));
    // The canvas still has the file it came from picked.
    let model = p.win.model();
    let picked = p.win.read(|cx| model.read(cx).selected.clone());
    assert_eq!(picked.as_deref(), Some(A));

    assert!(p.act(|p, cx| p.leave_visit(cx)));
    assert_eq!(p.path().as_deref(), Some(A));
    assert!(p.frame(|f| f.look.excerpts.is_none()));
    assert!(!p.act(|p, cx| p.leave_visit(cx)), "no visit to leave");
    assert!(p.act(|p, cx| p.revisit(cx)));
    p.until("it loads again", |p| p.lines() == 3);
    assert_eq!(p.path().as_deref(), Some(UTIL));

    // Another file ends it: nothing to go forward to.
    assert!(p.act(|p, cx| p.leave_visit(cx)));
    p.pick(Some(B));
    assert!(!p.act(|p, cx| p.revisit(cx)));
    assert_eq!(p.path().as_deref(), Some(B));
}

#[test]
fn the_lines_between_hunks_open_until_another_file_shows() {
    let mut p = opened();
    let few = p.lines();
    p.act(|p, cx| p.show_hidden(Some(0), Some(1), expand::Way::Down, cx));
    p.until("some more show", |p| p.lines() > few);
    let some = p.lines();
    assert!(some < 84, "{some}");
    p.act(|p, cx| p.show_hidden(Some(0), Some(1), expand::Way::All, cx));
    p.until("all of them show", |p| p.lines() == 84);
    p.pick(Some(B));
    p.pick(Some(A));
    assert_eq!(p.lines(), few);
}

#[test]
fn blame_stays_on_from_file_to_file() {
    let mut p = opened();
    let blamed = |p: &mut Panel| p.frame(|f| f.look.blame.is_some());
    assert!(!blamed(&mut p));
    p.act(|p, cx| p.toggle_blame(cx));
    p.until("the blame loads", blamed);
    p.pick(Some(B));
    p.until("the other file's loads", blamed);
    p.act(|p, cx| p.toggle_blame(cx));
    assert!(!blamed(&mut p));
    assert!(!p.panel_blame_on());
}

impl Panel {
    fn panel_blame_on(&mut self) -> bool {
        let panel = self.panel.clone();
        self.win.read(|cx| panel.read(cx).blame_on())
    }
}

#[test]
fn a_steps_notes_show_fold_and_hide() {
    let mut p = opened();
    let shown = |p: &mut Panel| {
        p.frame(|f| {
            let parts: Vec<usize> = f.look.notes.iter().map(|n| n.parts.len()).collect();
            parts
        })
    };
    assert!(shown(&mut p).is_empty());
    let long = "This says why the number moved, over and over. ".repeat(12);
    let summary = format!(
        r#"{{"body": "All of it.", "steps": [{{"title": "The number", "why": "", "files": ["{A}"],
            "notes": [{{"at": "{A}:1", "text": "{}"}}]}}]}}"#,
        long.trim()
    );
    p.server
        .run(p.dir.path(), &["summary", "set", "--json"], &summary);
    // The app looks for a new summary on a timer.
    p.until("the note shows", |p| {
        p.win.pass(250);
        shown(p).len() == 1
    });
    let open = shown(&mut p)[0];
    assert!(open > 2, "{open} rows");
    p.act(|p, cx| p.toggle_fold("1.1", cx));
    let folded = shown(&mut p)[0];
    assert!(folded < open, "{folded} of {open} rows");
    // Another file has none of its own. It stays folded after.
    p.pick(Some(B));
    assert!(shown(&mut p).is_empty());
    p.pick(Some(A));
    assert_eq!(shown(&mut p), [folded]);
    p.act(|p, cx| p.toggle_notes(cx));
    assert!(shown(&mut p).is_empty());
    assert!(p.frame(|f| f.look.has_notes && !f.look.notes_on));
}
