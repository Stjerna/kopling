//! Installing language servers, from `kopling lsp` and from the
//! page, against a local HTTP server and a made-up list of servers.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output};

use common::{Fixture, encode};

const SERVER: &[u8] = b"#!/bin/sh\necho zls 0.0.1\n";

/// Serves `body` to every request, at any path.
fn serve(body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 2 {
                line.clear();
            }
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    base
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    enc.write_all(bytes).unwrap();
    enc.finish().unwrap()
}

/// A list with only zls 0.0.1, served from here, with `sha256` as its
/// checksum.
fn recipes(fixture: &Fixture, sha256: &str) -> std::path::PathBuf {
    recipes_at(fixture, sha256, "0.0.1")
}

/// [`recipes`], with zls pinned at `version`.
fn recipes_at(fixture: &Fixture, sha256: &str, version: &str) -> std::path::PathBuf {
    let base = serve(gzip(SERVER));
    let target = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let json = format!(
        r#"{{"zls": {{"version": "{version}", "home": "https://example.com",
            "files": {{"{target}": {{"url": "{base}/zls-test.gz", "sha256": "{sha256}", "bin": "zls-test"}}}}}}}}"#
    );
    let path = fixture.home.path().join("servers.json");
    std::fs::write(&path, json).unwrap();
    path
}

/// The binary with the made-up list, and nothing on PATH, so no real zls
/// is found.
fn lsp(fixture: &Fixture, recipes: &Path, args: &[&str]) -> Command {
    let mut command = fixture.command(&[&["lsp"], args].concat());
    command
        .env("KOPLING_SERVERS_JSON", recipes)
        .env("KOPLING_SERVERS_DIR", fixture.home.path().join("servers"))
        .env("PATH", fixture.home.path().join("empty"))
        .env_remove("KOPLING_NO_LSP_INSTALL");
    command
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn sha256(bytes: &[u8]) -> String {
    kopling_fetch::sha256(bytes)
}

#[test]
fn installs_a_server_and_lists_it() {
    let fixture = Fixture::with(&[]);
    let recipes = recipes(&fixture, &sha256(&gzip(SERVER)));

    let out = lsp(&fixture, &recipes, &["list"]).output().unwrap();
    let list = text(&out);
    assert!(out.status.success(), "{list}");
    assert!(
        list.contains("Zig") && list.contains("kopling lsp install zig (zls 0.0.1)"),
        "{list}"
    );

    let out = lsp(&fixture, &recipes, &["install", "zig", "--yes"])
        .output()
        .unwrap();
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    assert!(said.contains("Installed zls 0.0.1."), "{said}");

    let installed = fixture.home.path().join("servers/zls/0.0.1/zls-test");
    assert_eq!(std::fs::read(&installed).unwrap(), SERVER);

    let list = text(&lsp(&fixture, &recipes, &["list"]).output().unwrap());
    assert!(list.contains("zls, 0.0.1 installed by kopling"), "{list}");
}

#[test]
fn a_wrong_checksum_installs_nothing() {
    let fixture = Fixture::with(&[]);
    let recipes = recipes(&fixture, &"0".repeat(64));
    let out = lsp(&fixture, &recipes, &["install", "zig", "--yes"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(text(&out).contains("checksum mismatch"), "{}", text(&out));
    assert!(!fixture.home.path().join("servers/zls").exists());
    assert!(!fixture.home.path().join("servers/installed.json").exists());
}

#[test]
fn asks_first_unless_yes() {
    let fixture = Fixture::with(&[]);
    let recipes = recipes(&fixture, &sha256(&gzip(SERVER)));
    let out = lsp(&fixture, &recipes, &["install", "zig"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(text(&out).contains("add --yes"), "{}", text(&out));
    assert!(!fixture.home.path().join("servers").exists());
}

#[test]
fn says_when_it_cant_install() {
    let fixture = Fixture::with(&[]);
    let recipes = recipes(&fixture, &sha256(&gzip(SERVER)));

    let out = lsp(&fixture, &recipes, &["install", "go", "--yes"])
        .output()
        .unwrap();
    assert!(
        text(&out).contains("go install golang.org/x/tools/gopls"),
        "{}",
        text(&out)
    );

    let out = lsp(&fixture, &recipes, &["install", "cobol"])
        .output()
        .unwrap();
    assert!(
        text(&out).contains("no language server for \"cobol\""),
        "{}",
        text(&out)
    );

    let out = lsp(&fixture, &recipes, &["install", "zig", "--yes"])
        .env("KOPLING_NO_LSP_INSTALL", "1")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(text(&out).contains("turned off"), "{}", text(&out));
}

#[test]
fn the_page_installs_a_missing_server() {
    let fixture = Fixture::with(&[
        ("util.zig", "pub fn helper() u32 {\n    return 1;\n}\n"),
        (
            "main.zig",
            "const u = @import(\"util.zig\");\npub fn main() void {\n    _ = u.helper();\n}\n",
        ),
    ]);
    fixture.write("util.zig", "pub fn helper() u32 {\n    return 2;\n}\n");
    let recipes = recipes(&fixture, &sha256(&gzip(SERVER)));
    let servers = fixture.home.path().join("servers");
    let empty = fixture.home.path().join("empty");
    let server = fixture.serve_lsp(
        &["--lsp-timeout", "5"],
        &[
            ("KOPLING_SERVERS_JSON", recipes.as_os_str()),
            ("KOPLING_SERVERS_DIR", servers.as_os_str()),
            ("PATH", empty.as_os_str()),
        ],
    );
    let repo = encode(&fixture.root().to_string_lossy());
    let graph = format!("/api/graph?repo={repo}&kind=uncommitted&precise=true");
    let zig = |graph: &serde_json::Value| {
        graph["lsp"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["language"] == "Zig")
            .cloned()
            .unwrap_or_else(|| panic!("no Zig status in {graph}"))
    };

    let before = zig(&server.get(&graph).json());
    assert_eq!(before["state"], "missing", "{before}");
    assert_eq!(before["can_install"], true, "{before}");

    let plan = server.get("/api/lsp/plan?language=Zig").json();
    assert_eq!(plan["server"], "zls", "{plan}");
    assert_eq!(plan["version"], "0.0.1", "{plan}");
    assert_eq!(server.get("/api/lsp/plan?language=Go").status, 404);

    let started = server.post("/api/lsp/install", r#"{"language": "Zig"}"#);
    assert_eq!(started.status, 200, "{}", started.body);
    let mut last = serde_json::Value::Null;
    for _ in 0..100 {
        last = server.get("/api/lsp/installs").json();
        if last[0]["state"] != "running" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(last[0]["language"], "Zig", "{last}");
    assert_eq!(last[0]["state"], "done", "{last}");

    // The made-up server isn't a real one, so it fails to start. That it
    // was found shows the repo looked again.
    let after = zig(&server.get(&graph).json());
    assert_eq!(after["server"], "zls", "{after}");
    assert_ne!(after["state"], "missing", "{after}");
}

/// Runs `lsp args` and returns what it printed, failing if it failed.
fn ok(fixture: &Fixture, recipes: &Path, args: &[&str]) -> String {
    let out = lsp(fixture, recipes, args).output().unwrap();
    let said = text(&out);
    assert!(out.status.success(), "lsp {args:?}: {said}");
    said
}

#[test]
fn updates_and_removes_an_installed_server() {
    let fixture = Fixture::with(&[]);
    let sum = sha256(&gzip(SERVER));
    let servers = fixture.home.path().join("servers");
    let old = recipes(&fixture, &sum);
    ok(&fixture, &old, &["install", "zig", "--yes"]);
    assert!(ok(&fixture, &old, &["update"]).contains("are up to date"));
    assert!(ok(&fixture, &old, &["update", "zig"]).contains("zls 0.0.1 is up to date"));

    // A newer kopling pins a newer zls.
    let new = recipes_at(&fixture, &sum, "0.0.2");
    let list = ok(&fixture, &new, &["list"]);
    assert!(list.contains("zls, 0.0.1 installed by kopling"), "{list}");
    assert!(
        list.contains("0.0.2 is out. Run: kopling lsp update zig"),
        "{list}"
    );

    let out = lsp(&fixture, &new, &["update"]).output().unwrap();
    assert!(!out.status.success(), "asks first");
    let said = ok(&fixture, &new, &["update", "--yes"]);
    assert!(said.contains("zls 0.0.1 → 0.0.2"), "{said}");
    assert!(said.contains("Updated zls to 0.0.2."), "{said}");
    assert!(servers.join("zls/0.0.2/zls-test").is_file());
    assert!(!servers.join("zls/0.0.1").exists());
    assert!(ok(&fixture, &new, &["list"]).contains("zls, 0.0.2 installed by kopling"));

    let said = ok(&fixture, &new, &["remove", "zig"]);
    assert!(said.contains("Removed zls 0.0.2."), "{said}");
    assert!(!servers.join("zls").exists());
    assert!(ok(&fixture, &new, &["list"]).contains("kopling lsp install zig"));

    let out = lsp(&fixture, &new, &["remove", "zig"]).output().unwrap();
    assert!(!out.status.success());
    assert!(
        text(&out).contains("kopling didn't install a Zig server"),
        "{}",
        text(&out)
    );
    let out = lsp(&fixture, &new, &["update", "zig"]).output().unwrap();
    assert!(
        text(&out).contains("didn't install a Zig server"),
        "{}",
        text(&out)
    );
}
