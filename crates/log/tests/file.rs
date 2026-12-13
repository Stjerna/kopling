//! `init_file` writes to its log, and keeps the last one. Its own test
//! binary: it sets the state folder and the global logger.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

#[test]
fn init_file_writes_the_log_and_keeps_the_last_one() {
    let state = tempfile::tempdir().unwrap();
    // SAFETY: the only test in this binary, so no other thread reads it.
    unsafe {
        std::env::set_var("XDG_STATE_HOME", state.path());
        std::env::set_var("HOME", state.path());
        std::env::remove_var(kopling_log::ENV);
    }
    let path = kopling_log::path("desktop").unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "the run before\n").unwrap();

    assert_eq!(kopling_log::init_file("desktop"), Some(path.clone()));
    kopling_log::warn!(target: "kopling_desktop", "couldn't save the view");
    kopling_log::debug!(target: "kopling_desktop", "hidden by default");
    kopling_log::info!(target: "kopling_server", "the server stopped");
    kopling_log::warn!(target: "zbus::proxy", "a library's note");
    kopling_log::error!(target: "zbus::proxy", "a library's error");

    let log = std::fs::read_to_string(&path).unwrap();
    assert!(
        log.contains("WARN") && log.contains("couldn't save the view"),
        "{log}"
    );
    assert!(!log.contains("hidden by default"), "{log}");
    assert!(log.contains("the server stopped"), "{log}");
    assert!(!log.contains("a library's note"), "{log}");
    assert!(log.contains("a library's error"), "{log}");
    assert!(!log.contains('\x1b'), "no colours in the file: {log:?}");
    let old = std::fs::read_to_string(kopling_log::old(&path)).unwrap();
    assert_eq!(old, "the run before\n");
}
