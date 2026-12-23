//! Asks installed language servers where names are used, to confirm or
//! correct the name-based links from Tree-sitter.

mod client;
mod diagnostics;
mod find;
mod install;
mod installed;
mod servers;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::{Value, json};

use client::{Client, Encoding, path_to_uri, uri_to_path};
use servers::{candidates, language_id};

pub use diagnostics::{Diagnostic, Severity};
pub use find::Source;
pub use install::{
    Installed, Plan as InstallPlan, Step as InstallStep, disabled as install_disabled, install,
    installed, plan as install_plan, remove,
};
pub use installed::servers_dir;
pub use kopling_syntax::Language;
pub use servers::FAMILIES;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// How long to wait for a server to push diagnostics for the documents
/// kopling sent, all of them together. Servers that check on save, like
/// rust-analyzer's `cargo check`, push later: those show next time.
const PUSH_WAIT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    /// The language family, like "JavaScript/TypeScript".
    pub language: &'static str,
    /// The server's program name, when one was found.
    pub server: Option<String>,
    /// A newer version to update to, when kopling installed the
    /// server and its pinned version moved on.
    pub update: Option<String>,
    #[serde(flatten)]
    pub state: State,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum State {
    Ready,
    /// Still indexing when we stopped waiting. Links stay unconfirmed.
    Indexing,
    Missing {
        /// A command to install it yourself.
        install: String,
        /// True if kopling can install it.
        can_install: bool,
    },
    Failed {
        error: String,
    },
    /// Not started: the folder is a pull request's worktree, and the user
    /// didn't turn servers on for it. See [`Pool::trust`].
    Untrusted,
}

/// A place in the repo: where a name is used, or defined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// Relative to the repo root.
    pub path: PathBuf,
    /// Starts at 1.
    pub line: u32,
}

struct Session {
    client: Client,
    server: String,
    /// As in [`Status::update`].
    update: Option<String>,
    /// Open documents and their last sent version and contents.
    docs: HashMap<PathBuf, (i32, Vec<u8>)>,
}

enum Slot {
    Running(Session),
    Unavailable(Status),
}

/// Language servers for one repo, one per language family, kept running
/// between requests so they only index once.
pub struct Pool {
    root: PathBuf,
    ready_timeout: Duration,
    slots: HashMap<Language, Slot>,
    states: HashMap<Language, State>,
    /// Servers may start. See [`Pool::trust`].
    trusted: bool,
}

impl Pool {
    pub fn new(root: &Path, ready_timeout: Duration) -> Self {
        Self {
            root: root.to_path_buf(),
            ready_timeout,
            slots: HashMap::new(),
            states: HashMap::new(),
            trusted: !holds_a_pull_request(root),
        }
    }

    /// Lets servers start in a pull request's worktree. They stay off
    /// there until the user asks for them, as a server can run the code it
    /// reads: rust-analyzer runs build scripts, and kopling starts a
    /// project's own `tsc`. Other folders are trusted from the start.
    pub fn trust(&mut self) {
        self.trusted = true;
        self.slots.retain(|_, slot| {
            !matches!(
                slot,
                Slot::Unavailable(Status {
                    state: State::Untrusted,
                    ..
                })
            )
        });
    }

    /// Stops every server, and takes [`Pool::trust`] back: call it before
    /// the worktree gets newer commits, which nobody has looked at.
    pub fn distrust(&mut self) {
        self.slots.clear();
        self.states.clear();
        self.trusted = !holds_a_pull_request(&self.root);
    }

    /// Starts the server for `language` if needed, sends it the current
    /// contents of `files`, and waits for indexing. Returns true when the
    /// server is ready to answer.
    pub fn prepare(&mut self, language: Language, files: &[(&Path, &[u8])]) -> bool {
        self.prepare_docs(language, files, true)
    }

    /// Like [`Pool::prepare`] for one file, but the documents the server
    /// has open stay open: for a lookup between two graph builds.
    pub fn prepare_one(&mut self, language: Language, path: &Path, source: &[u8]) -> bool {
        self.prepare_docs(language, &[(path, source)], false)
    }

    fn prepare_docs(&mut self, language: Language, files: &[(&Path, &[u8])], close: bool) -> bool {
        let family = language.family();
        if !self.slots.contains_key(&family) {
            let slot = match self.start(family, files) {
                Ok(session) => Slot::Running(session),
                Err(status) => Slot::Unavailable(status),
            };
            self.slots.insert(family, slot);
        }
        let Some(Slot::Running(session)) = self.slots.get_mut(&family) else {
            return false;
        };

        let closed = if close {
            close_stale_docs(&self.root, session, files)
        } else {
            Ok(())
        };
        let synced = closed.and_then(|()| {
            files
                .iter()
                .try_for_each(|(path, source)| sync_doc(&self.root, session, path, source))
        });
        let state = match synced {
            Err(e) => State::Failed {
                error: format!("{e:#}"),
            },
            Ok(()) if session.client.wait_until_ready(self.ready_timeout) => State::Ready,
            Ok(()) => State::Indexing,
        };
        let ready = matches!(state, State::Ready);
        if let State::Failed { error } = &state {
            kopling_log::warn!("{} stopped working: {error}", session.server);
            let status = Status {
                language: family.family_name(),
                server: Some(session.server.clone()),
                update: session.update.clone(),
                state: State::Failed {
                    error: error.clone(),
                },
            };
            self.slots.insert(family, Slot::Unavailable(status));
        }
        self.states.insert(family, state);
        ready
    }

    fn start(&self, family: Language, files: &[(&Path, &[u8])]) -> Result<Session, Status> {
        let status = |server: Option<&str>, update: Option<String>, state| Status {
            language: family.family_name(),
            server: server.map(String::from),
            update,
            state,
        };
        // Before looking for a server: that runs the project's own `tsc`.
        if !self.trusted {
            return Err(status(None, None, State::Untrusted));
        }
        let Some((name, program, args)) = self.find_server(family, files) else {
            kopling_log::info!("no {} language server found", family.family_name());
            let install = candidates(family).1.to_string();
            let can_install = install::plan(family).is_some();
            return Err(status(
                None,
                None,
                State::Missing {
                    install,
                    can_install,
                },
            ));
        };
        let update = install::update_for(family, &program);
        // typescript-language-server only looks for TypeScript at the repo
        // root. Point it at a copy in a subfolder, like `frontend/`.
        let options = match local_tsserver(&self.root, files) {
            Some(tsserver) if name == "typescript-language-server" => {
                json!({ "tsserver": { "path": tsserver } })
            }
            _ => Value::Null,
        };
        let started = Client::start(&program, args, &self.root, options);
        match &started {
            Ok(_) => kopling_log::info!(
                "started {name} ({}) for {}",
                program.display(),
                self.root.display()
            ),
            Err(e) => kopling_log::warn!("couldn't start {name} ({}): {e:#}", program.display()),
        }
        match started {
            Ok(client) => Ok(Session {
                client,
                server: name.to_string(),
                update,
                docs: HashMap::new(),
            }),
            Err(e) => Err(status(
                Some(name),
                update,
                State::Failed {
                    error: format!("{e:#}"),
                },
            )),
        }
    }

    /// The server to run: its display name, program and arguments.
    fn find_server(
        &self,
        family: Language,
        files: &[(&Path, &[u8])],
    ) -> Option<(&'static str, PathBuf, &'static [&'static str])> {
        // TypeScript 7 has a built-in server. Prefer the project's own copy,
        // since it matches the project's TypeScript version.
        if family == Language::JavaScript {
            if let Some(tsc) = local_tsc(&self.root, files) {
                return Some(("tsc --lsp", tsc, &["--lsp", "--stdio"]));
            }
            // typescript-language-server needs a `tsserver.js`, which
            // TypeScript 7 lacks. Without a project copy of TypeScript, it
            // would use the global one, so try the global `tsc` first.
            if local_tsserver(&self.root, files).is_none()
                && let Some(tsc) = find::lookup("tsc")
                && tsc_has_lsp(&tsc)
            {
                return Some(("tsc --lsp", tsc, &["--lsp", "--stdio"]));
            }
        }
        // terraform-ls doesn't read OpenTofu's `.tofu` files.
        if family == Language::Hcl
            && files.iter().any(|(path, _)| has_extension(path, "tofu"))
            && let Some(path) = find::lookup("tofu-ls")
        {
            return Some(("tofu-ls", path, &["serve"]));
        }
        find_candidate(family).map(|(program, path, args, _)| (program, path, args))
    }

    /// Stops the language's server, or forgets that it was missing, so
    /// the next request looks for it again. Call it after installing or
    /// updating one.
    pub fn forget(&mut self, language: Language) {
        let family = language.family();
        self.slots.remove(&family);
        self.states.remove(&family);
    }

    /// Where the name at `line` (from 1) and byte `column` in `path` is
    /// used, not counting its definition. Call [`Pool::prepare`] first.
    pub fn references(
        &mut self,
        language: Language,
        path: &Path,
        source: &[u8],
        line: u32,
        column: u32,
    ) -> Result<Vec<Location>> {
        let Some(Slot::Running(session)) = self.slots.get_mut(&language.family()) else {
            bail!("no language server running for {language:?}");
        };
        let character = encode_column(source, line, column, session.client.encoding);
        let params = json!({
            "textDocument": { "uri": path_to_uri(&self.root.join(path))? },
            "position": { "line": line - 1, "character": character },
            "context": { "includeDeclaration": false },
        });
        let result =
            session
                .client
                .request_retrying("textDocument/references", params, REQUEST_TIMEOUT)?;
        Ok(locations_in(&self.root, &result))
    }

    /// Where the name at `line` (from 1) and byte `column` in `path` is
    /// defined, inside the repo. Call [`Pool::prepare`] first.
    pub fn definition(
        &mut self,
        language: Language,
        path: &Path,
        source: &[u8],
        line: u32,
        column: u32,
    ) -> Result<Vec<Location>> {
        let Some(Slot::Running(session)) = self.slots.get_mut(&language.family()) else {
            bail!("no language server running for {language:?}");
        };
        let character = encode_column(source, line, column, session.client.encoding);
        let params = json!({
            "textDocument": { "uri": path_to_uri(&self.root.join(path))? },
            "position": { "line": line - 1, "character": character },
        });
        let result =
            session
                .client
                .request_retrying("textDocument/definition", params, REQUEST_TIMEOUT)?;
        Ok(locations_in(&self.root, &result))
    }

    /// The errors and warnings the server reports on each of `paths`, by
    /// path. Call [`Pool::prepare`] with them first. A path the server
    /// said nothing about is left out.
    pub fn diagnostics(
        &mut self,
        language: Language,
        paths: &[&Path],
    ) -> HashMap<PathBuf, Vec<Diagnostic>> {
        let mut out = HashMap::new();
        let Some(Slot::Running(session)) = self.slots.get(&language.family()) else {
            return out;
        };
        let deadline = Instant::now() + PUSH_WAIT;
        for &path in paths {
            let Some(&(version, _)) = session.docs.get(path) else {
                continue;
            };
            let Ok(uri) = path_to_uri(&self.root.join(path)) else {
                continue;
            };
            let mut items = Vec::new();
            let mut answered = false;
            if session.client.pulls_diagnostics {
                let params = json!({ "textDocument": { "uri": uri } });
                match session.client.request_retrying(
                    "textDocument/diagnostic",
                    params,
                    REQUEST_TIMEOUT,
                ) {
                    Ok(result) => {
                        items.extend(result["items"].as_array().cloned().unwrap_or_default());
                        answered = true;
                    }
                    Err(e) => kopling_log::warn!(
                        "{} gave no findings for {}: {e:#}",
                        session.server,
                        path.display()
                    ),
                }
            }
            // A server that answers pulls may still push some, like
            // rust-analyzer's `cargo check`. Don't wait for those.
            let wait_until = if answered { Instant::now() } else { deadline };
            if let Some(pushed) =
                session
                    .client
                    .pushed_diagnostics(&uri, i64::from(version), wait_until)
            {
                items.extend(pushed);
                answered = true;
            }
            if answered {
                out.insert(path.to_path_buf(), diagnostics::parse(&items));
            }
        }
        out
    }

    /// One entry per language family that was asked for.
    pub fn statuses(&self) -> Vec<Status> {
        let mut out: Vec<Status> = self
            .slots
            .iter()
            .map(|(&language, slot)| match slot {
                Slot::Unavailable(status) => status.clone(),
                Slot::Running(session) => Status {
                    language: language.family_name(),
                    server: Some(session.server.clone()),
                    update: session.update.clone(),
                    state: self
                        .states
                        .get(&language)
                        .cloned()
                        .unwrap_or(State::Indexing),
                },
            })
            .collect();
        out.sort_by_key(|s| s.language);
        out
    }
}

/// Whether `root` is in the folder where kopling checks out pull and merge
/// requests.
fn holds_a_pull_request(root: &Path) -> bool {
    kopling_dirs::pr_worktrees_dir().is_some_and(|dir| is_inside(root, &dir))
}

/// Whether `path` is in `dir`, past any links on the way to either.
fn is_inside(path: &Path, dir: &Path) -> bool {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    path.starts_with(dir) || real(path).starts_with(real(dir))
}

/// The first of the family's servers that is installed.
fn find_candidate(
    family: Language,
) -> Option<(&'static str, PathBuf, &'static [&'static str], Source)> {
    let places = find::Places::current();
    candidates(family).0.iter().find_map(|&(program, args)| {
        let (path, source) = places.find(program)?;
        usable(&path).then_some((program, path, args, source))
    })
}

/// The server kopling would use for `family` outside any project:
/// its name, path and where it was found.
pub fn locate(family: Language) -> Option<(&'static str, PathBuf, Source)> {
    if family == Language::JavaScript
        && let Some((tsc, source)) = find::Places::current().find("tsc")
        && tsc_has_lsp(&tsc)
    {
        return Some(("tsc --lsp", tsc, source));
    }
    find_candidate(family).map(|(program, path, _, source)| (program, path, source))
}

/// A command to install the family's server yourself.
pub fn install_hint(family: Language) -> &'static str {
    candidates(family).1
}

/// The language family for a name like `python`, `ts` or "C/C++".
pub fn find_language(name: &str) -> Option<Language> {
    FAMILIES
        .iter()
        .copied()
        .find(|family| family.family_name().eq_ignore_ascii_case(name))
        .or_else(|| Language::from_name(name).map(Language::family))
        .filter(|family| FAMILIES.contains(family))
}

/// False for files of a supported language that its servers can't read:
/// HCL outside Terraform and OpenTofu, like Packer or Nomad files.
pub fn serves(path: &Path) -> bool {
    Language::from_path(path) != Some(Language::Hcl)
        || ["tf", "tfvars", "tofu"]
            .iter()
            .any(|ext| has_extension(path, ext))
}

fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// Finds `node_modules/.bin/tsc` next to a changed file or in a folder
/// above it, inside the repo, if it is TypeScript 7 or later.
fn local_tsc(root: &Path, files: &[(&Path, &[u8])]) -> Option<PathBuf> {
    find_local(root, files, "node_modules/.bin/tsc", tsc_has_lsp)
}

/// The project's own `tsserver.js`, for typescript-language-server.
fn local_tsserver(root: &Path, files: &[(&Path, &[u8])]) -> Option<PathBuf> {
    find_local(
        root,
        files,
        "node_modules/typescript/lib/tsserver.js",
        |_| true,
    )
}

/// The first `rel` file in a folder above one of `files`, within `root`,
/// that passes `accept`.
fn find_local(
    root: &Path,
    files: &[(&Path, &[u8])],
    rel: &str,
    accept: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let mut tried = std::collections::HashSet::new();
    for (path, _) in files {
        let start = root.join(path);
        for dir in start
            .ancestors()
            .skip(1)
            .take_while(|d| d.starts_with(root))
        {
            let file = dir.join(rel);
            if tried.insert(file.clone()) && file.is_file() && accept(&file) {
                return Some(file);
            }
        }
    }
    None
}

/// Older `tsc` versions have no `--lsp` mode.
fn tsc_has_lsp(tsc: &Path) -> bool {
    std::process::Command::new(tsc)
        .args(["--lsp", "--help"])
        .output()
        .is_ok_and(|out| {
            let text = [out.stdout, out.stderr].concat();
            String::from_utf8_lossy(&text).contains("-stdio")
        })
}

/// rustup installs a `rust-analyzer` stub that fails until the component
/// is added. Treat it as missing instead of failing later.
fn usable(path: &Path) -> bool {
    if path.file_name().and_then(|n| n.to_str()) != Some("rust-analyzer") {
        return true;
    }
    std::process::Command::new(path)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Closes open documents that left the diff, so the server reads them from
/// disk again, and tells it about the ones that were deleted. Otherwise it
/// keeps reporting uses in files that are gone.
fn close_stale_docs(root: &Path, session: &mut Session, files: &[(&Path, &[u8])]) -> Result<()> {
    let keep: HashSet<&Path> = files.iter().map(|(path, _)| *path).collect();
    let stale: Vec<PathBuf> = session
        .docs
        .keys()
        .filter(|path| !keep.contains(path.as_path()))
        .cloned()
        .collect();
    let mut deleted = Vec::new();
    for path in stale {
        session.docs.remove(&path);
        let abs = root.join(&path);
        let uri = path_to_uri(&abs)?;
        session.client.notify(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": uri } }),
        )?;
        if !abs.exists() {
            // 3 is "deleted".
            deleted.push(json!({ "uri": uri, "type": 3 }));
        }
    }
    if deleted.is_empty() {
        return Ok(());
    }
    session.client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": deleted }),
    )
}

fn sync_doc(root: &Path, session: &mut Session, path: &Path, source: &[u8]) -> Result<()> {
    let uri = path_to_uri(&root.join(path))?;
    let text = String::from_utf8_lossy(source);
    match session.docs.get_mut(path) {
        Some((_, old)) if old.as_slice() == source => Ok(()),
        Some((version, old)) => {
            *version += 1;
            *old = source.to_vec();
            session.client.notify(
                "textDocument/didChange",
                json!({
                    "textDocument": { "uri": uri, "version": *version },
                    "contentChanges": [{ "text": text }],
                }),
            )
        }
        None => {
            session
                .docs
                .insert(path.to_path_buf(), (1, source.to_vec()));
            session.client.notify(
                "textDocument/didOpen",
                json!({
                    "textDocument": {
                        "uri": uri,
                        "languageId": language_id(path),
                        "version": 1,
                        "text": text,
                    },
                }),
            )
        }
    }
}

/// Converts a byte column into the unit the server counts in.
fn encode_column(source: &[u8], line: u32, column: u32, encoding: Encoding) -> u32 {
    if encoding == Encoding::Utf8 {
        return column;
    }
    let Some(text) = source.split(|b| *b == b'\n').nth(line as usize - 1) else {
        return column;
    };
    let prefix = &text[..(column as usize).min(text.len())];
    String::from_utf8_lossy(prefix).encode_utf16().count() as u32
}

/// The places in an answer inside `root`: a `Location`, a list of them,
/// or `LocationLink`s. The standard library, dependencies outside the
/// repo, and files deleted since the server last looked are left out.
fn locations_in(root: &Path, result: &Value) -> Vec<Location> {
    let one = [result.clone()];
    let all = match result {
        Value::Array(list) => list.as_slice(),
        Value::Object(_) => &one[..],
        _ => &[],
    };
    let mut locations = Vec::new();
    for loc in all {
        // A link has its own names: where the name itself is, not the
        // whole definition.
        let (uri, range) = match loc.get("targetUri") {
            Some(uri) => (uri, &loc["targetSelectionRange"]),
            None => (&loc["uri"], &loc["range"]),
        };
        let Some(abs) = uri.as_str().and_then(uri_to_path) else {
            continue;
        };
        let Ok(rel) = abs.strip_prefix(root) else {
            continue;
        };
        if !abs.exists() {
            continue;
        }
        let Some(line) = range["start"]["line"].as_u64() else {
            continue;
        };
        locations.push(Location {
            path: rel.to_path_buf(),
            line: line as u32 + 1,
        });
    }
    locations
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_terraform_hcl_goes_to_servers() {
        assert!(serves(Path::new("infra/main.tf")));
        assert!(serves(Path::new("prod.tfvars")));
        assert!(serves(Path::new("main.tofu")));
        assert!(!serves(Path::new("build.pkr.hcl")));
        assert!(serves(Path::new("src/lib.rs")));
        assert_eq!(language_id(Path::new("main.tf")), "terraform");
        assert_eq!(language_id(Path::new("prod.tfvars")), "terraform-vars");
    }

    #[test]
    fn a_link_into_the_worktrees_is_still_inside() {
        let tmp = tempfile::tempdir().unwrap();
        let worktrees = tmp.path().join("pr-worktrees");
        let one = worktrees.join("github.com/owner/app-pr-7");
        std::fs::create_dir_all(&one).unwrap();
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&one, &link).unwrap();
        assert!(is_inside(&one, &worktrees));
        assert!(is_inside(&link, &worktrees));
        assert!(!is_inside(tmp.path(), &worktrees));
        // No worktree made yet.
        assert!(!is_inside(tmp.path(), &tmp.path().join("none")));
    }

    #[test]
    fn an_untrusted_pool_starts_nothing_until_told_to() {
        let tmp = tempfile::tempdir().unwrap();
        let mut pool = Pool::new(tmp.path(), Duration::from_secs(1));
        assert!(pool.trusted, "a folder of your own");
        pool.trusted = false;
        let file: (&Path, &[u8]) = (Path::new("a.rs"), b"fn a() {}");
        assert!(!pool.prepare(Language::Rust, &[file]));
        assert!(matches!(pool.statuses()[0].state, State::Untrusted));
        pool.trust();
        assert!(pool.statuses().is_empty(), "looks for a server next time");
    }

    #[test]
    fn finds_languages_by_name() {
        assert_eq!(find_language("python"), Some(Language::Python));
        assert_eq!(find_language("TypeScript"), Some(Language::JavaScript));
        assert_eq!(
            find_language("javascript/typescript"),
            Some(Language::JavaScript)
        );
        assert_eq!(find_language("c++"), Some(Language::C));
        assert_eq!(find_language("C/C++"), Some(Language::C));
        assert_eq!(find_language("terraform"), Some(Language::Hcl));
        assert_eq!(find_language("css"), None);
        assert_eq!(find_language("cobol"), None);
    }

    #[test]
    fn columns_convert_to_utf16() {
        let src = "a\nlet é = foo;\n".as_bytes();
        // `foo` starts at byte 11 on line 2; `é` is 2 bytes but 1 UTF-16 unit.
        assert_eq!(encode_column(src, 2, 11, Encoding::Utf16), 10);
        assert_eq!(encode_column(src, 2, 11, Encoding::Utf8), 11);
    }

    #[test]
    fn locations_come_from_lists_single_answers_and_links() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        std::fs::create_dir(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "").unwrap();
        let uri = path_to_uri(&dir.join("src/a.rs")).unwrap();
        let at = |line: u64| json!({ "start": { "line": line, "character": 0 } });
        let want = |line| {
            vec![Location {
                path: "src/a.rs".into(),
                line,
            }]
        };

        let single = json!({ "uri": uri, "range": at(4) });
        assert_eq!(locations_in(&dir, &single), want(5));
        assert_eq!(locations_in(&dir, &json!([single])), want(5));
        let link =
            json!([{ "targetUri": uri, "targetRange": at(1), "targetSelectionRange": at(2) }]);
        assert_eq!(locations_in(&dir, &link), want(3));
        // Outside the repo, missing, or no answer.
        let far = json!({ "uri": "file:///usr/lib/x.rs", "range": at(0) });
        let gone = json!({ "uri": path_to_uri(&dir.join("src/b.rs")).unwrap(), "range": at(0) });
        assert!(locations_in(&dir, &json!([far, gone])).is_empty());
        assert!(locations_in(&dir, &Value::Null).is_empty());
    }
}
