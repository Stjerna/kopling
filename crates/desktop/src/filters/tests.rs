//! The filter panel's **Direction**, on a real server: see `testing`.
//! Only with the `shot` feature.

use std::prelude::rust_2024::test;

use kopling_canvas::{Direction, Grouping};

use crate::api::view;
use crate::testing::{Setup, TestServer, Window, repo};
use crate::world::Rect;

fn card(win: &mut Window, name: &str) -> Rect {
    let model = win.model();
    win.read(|cx| {
        let world = model.read(cx).world.clone().expect("a canvas");
        let id = format!("file:{name}");
        world
            .nodes
            .iter()
            .find(|n| n.id == id)
            .expect("the card")
            .at
    })
}

fn runs(win: &mut Window, direction: Direction) {
    let model = win.model();
    win.until("the canvas is laid out that way", |w| {
        w.read(|cx| {
            let world = &model.read(cx).world;
            world.as_ref().is_some_and(|w| w.direction == direction)
        })
    });
}

#[test]
fn direction_turns_the_canvas_and_is_kept_but_not_in_diff() {
    let server = TestServer::with(Setup::seen());
    let dir = repo(
        &[("a.txt", "a\n")],
        &[
            (
                "src/main.rs",
                "mod help;\n\nfn main() {\n    help::greet();\n}\n",
            ),
            ("src/help.rs", "pub fn greet() {}\n"),
        ],
    );
    let mut win = Window::open(&server.server, dir.path());
    runs(&mut win, Direction::Right);
    let (main, help) = (card(&mut win, "src/main.rs"), card(&mut win, "src/help.rs"));
    assert!(help.x >= main.x + main.w, "left to right at first");

    let model = win.model();
    win.act(|cx| model.update(cx, |m, cx| m.set_direction(Direction::Down, cx)));
    runs(&mut win, Direction::Down);
    let (main, help) = (card(&mut win, "src/main.rs"), card(&mut win, "src/help.rs"));
    assert!(help.y >= main.y + main.h, "then top to bottom");
    win.until("the server keeps it", |w| {
        let model = w.model();
        let server = w.read(|cx| model.read(cx).server.clone());
        view::get(&server).is_ok_and(|v| v.direction == Some(Direction::Down))
    });

    win.act(|cx| model.update(cx, |m, cx| m.set_grouping(Grouping::Diff, cx)));
    runs(&mut win, Direction::Right);
    win.act(|cx| model.update(cx, |m, cx| m.set_grouping(Grouping::Folder, cx)));
    runs(&mut win, Direction::Down);

    // Picked in Settings, which only saves it.
    win.act(|cx| {
        let change = view::SavedView {
            direction: Some(Direction::Right),
            ..Default::default()
        };
        crate::saved_view::save_flag(&server.server, change, cx);
    });
    runs(&mut win, Direction::Right);
}
