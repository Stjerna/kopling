//! `/api/settings`: the plain settings the Settings dialog changes, saved
//! to settings.json with the rest of the file kept.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

mod common;

use common::{Fixture, encode};
use serde_json::{Value, json};

fn file(fixture: &Fixture) -> Value {
    let dir = fixture.home.path().join("config");
    serde_json::from_str(&std::fs::read_to_string(dir.join("kopling/settings.json")).unwrap())
        .unwrap()
}

fn setting<'a>(status: &'a Value, key: &str) -> &'a Value {
    status["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == key)
        .unwrap()
}

#[test]
fn a_setting_is_set_and_reset_and_the_rest_kept() {
    let fixture = Fixture::with(&[("a.rs", "fn a() {}\n")]);
    fixture.settings(r#"{"port":0,"lsp_timeout":"300","my_note":"hi"}"#);
    let server = fixture.serve(&[]);

    let status: Value = server.get("/api/settings").json();
    assert_eq!(setting(&status, "idle_minutes")["value"], Value::Null);
    assert_eq!(setting(&status, "idle_minutes")["default"], 0);
    assert_eq!(setting(&status, "lsp_timeout")["value"], Value::Null);
    assert_eq!(setting(&status, "lsp_timeout")["default"], 120);
    assert_eq!(setting(&status, "port")["restart"], true);
    assert!(status["problems"].to_string().contains("lsp_timeout"));

    let response = server.post("/api/settings", r#"{"key":"idle_minutes","value":15}"#);
    assert_eq!(response.status, 200, "{}", response.body);
    assert_eq!(
        file(&fixture),
        json!({"port": 0, "lsp_timeout": "300", "my_note": "hi", "idle_minutes": 15})
    );

    // Reset takes away even a value with a mistake.
    server.post("/api/settings", r#"{"key":"lsp_timeout","value":null}"#);
    assert_eq!(
        file(&fixture),
        json!({"port": 0, "my_note": "hi", "idle_minutes": 15})
    );
}

#[test]
fn a_wrong_value_or_key_is_refused() {
    let fixture = Fixture::with(&[("a.rs", "fn a() {}\n")]);
    let server = fixture.serve(&[]);
    let wrong = server.post("/api/settings", r#"{"key":"lsp","value":"yes"}"#);
    assert_eq!(wrong.status, 400);
    assert!(wrong.body.contains("`lsp`"), "{}", wrong.body);
    let unknown = server.post("/api/settings", r#"{"key":"view","value":{}}"#);
    assert_eq!(unknown.status, 400);
    assert_eq!(file(&fixture), json!({"port": 0}));
}

#[test]
fn the_clone_folder_must_be_a_full_path_and_takes_home() {
    let fixture = Fixture::with(&[("a.rs", "fn a() {}\n")]);
    let server = fixture.serve(&[]);
    let relative = server.post("/api/settings", r#"{"key":"clone_dir","value":"code"}"#);
    assert_eq!(relative.status, 400, "{}", relative.body);
    assert!(relative.body.contains("full path"), "{}", relative.body);
    let home = server.post("/api/settings", r#"{"key":"clone_dir","value":"~/code"}"#);
    assert_eq!(home.status, 200, "{}", home.body);
    let saved = file(&fixture)["clone_dir"].as_str().unwrap().to_string();
    assert!(
        saved.ends_with("/code") && !saved.starts_with('~'),
        "{saved}"
    );
}

#[test]
fn notifications_are_set_one_at_a_time_inside_their_object() {
    let fixture = Fixture::with(&[("a.rs", "fn a() {}\n")]);
    let server = fixture.serve(&[]);
    let status: Value = server.get("/api/settings").json();
    assert_eq!(setting(&status, "notifications.reply")["default"], false);
    assert_eq!(setting(&status, "notifications.summary")["default"], false);
    assert_eq!(
        setting(&status, "notifications.reply")["value"],
        Value::Null
    );

    let on = server.post(
        "/api/settings",
        r#"{"key":"notifications.reply","value":true}"#,
    );
    assert_eq!(on.status, 200, "{}", on.body);
    assert_eq!(
        file(&fixture),
        json!({"port": 0, "notifications": {"reply": true}})
    );
    assert_eq!(setting(&on.json(), "notifications.reply")["value"], true);

    let wrong = server.post(
        "/api/settings",
        r#"{"key":"notifications.summary","value":"yes"}"#,
    );
    assert_eq!(wrong.status, 400, "{}", wrong.body);

    // Reset of the last one takes the object away.
    server.post(
        "/api/settings",
        r#"{"key":"notifications.reply","value":null}"#,
    );
    assert_eq!(file(&fixture), json!({"port": 0}));
}

#[test]
fn notifications_off_for_all_keeps_the_others_off_when_one_is_turned_on() {
    let fixture = Fixture::with(&[("a.rs", "fn a() {}\n")]);
    fixture.settings(r#"{"port":0,"notifications":false}"#);
    let server = fixture.serve(&[]);
    let status: Value = server.get("/api/settings").json();
    assert_eq!(setting(&status, "notifications.summary")["value"], false);

    server.post(
        "/api/settings",
        r#"{"key":"notifications.summary","value":true}"#,
    );
    let notifications = &file(&fixture)["notifications"];
    assert_eq!(notifications["summary"], true);
    assert_eq!(notifications["reply"], false);
}

#[cfg(feature = "github")]
#[test]
fn review_requests_are_on_by_default_and_checked_as_often_as_set() {
    let fixture = Fixture::with(&[("a.rs", "fn a() {}\n")]);
    fixture.settings(r#"{"port":0,"notifications":false}"#);
    let server = fixture.serve(&[]);
    let status: Value = server.get("/api/settings").json();
    assert_eq!(
        setting(&status, "notifications.review_request")["default"],
        true
    );
    assert_eq!(setting(&status, "notifications.reviewed")["default"], true);
    let minutes = "notifications.review_request_minutes";
    assert_eq!(setting(&status, minutes)["default"], 5);
    // `false` turns boxes off; it says nothing of the interval.
    assert_eq!(setting(&status, minutes)["value"], Value::Null);

    let zero = server.post(
        "/api/settings",
        &json!({"key": minutes, "value": 0}).to_string(),
    );
    assert_eq!(zero.status, 400, "{}", zero.body);
    assert!(zero.body.contains("1 or more"), "{}", zero.body);
    let set = server.post(
        "/api/settings",
        &json!({"key": minutes, "value": 15}).to_string(),
    );
    assert_eq!(set.status, 200, "{}", set.body);
    assert_eq!(
        file(&fixture)["notifications"],
        json!({"ready": false, "reply": false, "summary": false, "review_request": false, "reviewed": false, "review_request_minutes": 15})
    );
}

#[test]
fn how_code_shows_is_set_within_limits() {
    let fixture = Fixture::with(&[("a.rs", "fn a() {}\n")]);
    let server = fixture.serve(&[]);
    let set = |body: &str| server.post("/api/settings", body).status;
    assert_eq!(set(r#"{"key":"code_font","value":" Fira Code "}"#), 200);
    assert_eq!(set(r#"{"key":"code_size","value":16}"#), 200);
    assert_eq!(set(r#"{"key":"tab_width","value":4}"#), 200);
    assert_eq!(set(r#"{"key":"fold_lines","value":0}"#), 200);
    assert_ne!(set(r#"{"key":"code_font","value":" "}"#), 200);
    assert_ne!(set(r#"{"key":"code_size","value":9}"#), 200);
    assert_ne!(set(r#"{"key":"tab_width","value":0}"#), 200);
    assert_eq!(
        file(&fixture),
        json!({"port": 0, "code_font": "Fira Code", "code_size": 16, "tab_width": 4, "fold_lines": 0})
    );
}

#[test]
fn the_canvas_leaves_out_whitespace_when_asked() {
    let fixture = Fixture::with(&[("a.ts", "export const a = 1;\n")]);
    fixture.write("a.ts", "  export const a = 1;\n");
    let server = fixture.serve(&[]);
    let graph = format!(
        "/api/graph?repo={}&kind=uncommitted",
        encode(&fixture.root().to_string_lossy())
    );
    let spaces = || {
        let graph: Value = server.get(&graph).json();
        assert_eq!(graph["files"].as_array().unwrap().len(), 1, "{graph}");
        graph["files"][0].clone()
    };
    assert_eq!(spaces()["additions"], 1);
    server.post(
        "/api/settings",
        r#"{"key":"ignore_whitespace","value":true}"#,
    );
    assert_eq!(spaces()["additions"], 0);
    assert_eq!(spaces()["whitespace_only"], true);
}
