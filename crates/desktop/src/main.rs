//! kopling's desktop app.
//!
//!     kopling-desktop [REPO]...
//!
//! When an app runs already, it hands the repos to that one and quits.
//! On a Mac it runs on with no window, in the menu bar: see `life`.

use kopling_desktop::handoff;
use kopling_desktop::life;
use kopling_desktop::notifications;
use kopling_desktop::server::Server;
use kopling_desktop::status;

fn main() {
    let repos: Vec<String> = std::env::args().skip(1).collect();
    // Only a server that runs can know of an app that runs: no need to
    // start one, or wait, before the window shows.
    if let Some(server) = Server::find()
        && handoff::hand_over(&server, &repos)
    {
        println!("Opened in the kopling app that runs already.");
        return;
    }
    // After the hand-over: a second app must not wipe the first one's log.
    kopling_log::init_file("desktop");
    kopling_log::started("kopling app");
    let (tx, opens) = std::sync::mpsc::channel();
    let clicks = tx.clone();
    handoff::listen(tx);
    let app = gpui_kit::application().with_assets(kopling_desktop::icons::Assets);
    // The Dock icon, clicked with no window: open one.
    app.on_reopen(|cx| {
        if life::kopling(cx).is_none() {
            life::show(cx);
        }
    });
    app.run(move |cx| {
        gpui_kit::init(cx);
        life::init(cx);
        notifications::start(clicks, cx);
        status::start(cx);
        // Each repo in a tab of its own.
        let tabs = repos.into_iter().map(|r| vec![r]).collect();
        life::open_window(tabs, cx);
        cx.activate(true);
        life::follow(opens, cx);
    });
}
