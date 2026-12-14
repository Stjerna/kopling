//! Which repos on a code host (GitHub, GitLab) have a copy on this
//! computer, for the home screen.
//! Every repo a page opens is kept in a list, so it is found again later.
//! Repos still missing are looked for in the home folder.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use kopling_git::remote::main_remote;

/// Repos kept in the list. Old ones drop off.
const MAX: usize = 200;

/// Where repos are cloned: the folder the user picked last, else next to
/// the newest recent repo that isn't a worktree kopling made, else
/// `~/repos`.
pub fn clone_dir() -> Option<PathBuf> {
    if let Some(dir) = crate::settings::read().clone_dir {
        return Some(dir);
    }
    // Not next to a change request's worktree: those live in kopling's
    // own folder.
    let worktrees = kopling_dirs::data_dir().map(|d| d.join("pr-worktrees"));
    let next_to_recent = crate::recent::read()
        .into_iter()
        .filter(|p| !worktrees.as_ref().is_some_and(|w| p.starts_with(w)))
        .find(|p| p.is_dir())
        .and_then(|p| p.parent().map(Path::to_path_buf));
    next_to_recent.or_else(|| Some(std::env::home_dir()?.join("repos")))
}

fn clones_file() -> Option<PathBuf> {
    Some(kopling_dirs::state_dir()?.join("clones.json"))
}

fn read() -> Vec<PathBuf> {
    clones_file()
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Puts `root` at the top of the list. Failing to save is fine: the list
/// is a convenience.
pub fn remember(root: &Path) {
    let mut list = read();
    list.retain(|p| p != root);
    list.insert(0, root.to_path_buf());
    save(list);
}

/// Puts `root` at the bottom of the list, below the repos opened, unless
/// it is there already.
fn remember_found(root: &Path) {
    let mut list = read();
    if !list.iter().any(|p| p == root) {
        list.push(root.to_path_buf());
        save(list);
    }
}

fn save(mut list: Vec<PathBuf>) {
    let Some(file) = clones_file() else { return };
    list.truncate(MAX);
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec_pretty(&list)
        && let Err(e) = std::fs::write(&file, json)
    {
        kopling_log::warn!("couldn't save the cloned repos to {}: {e}", file.display());
    }
}

/// A repo's key, like `github.com/owner/repo`. Lowercase, as GitHub
/// ignores case in names.
pub fn key(host: &str, repo: &str) -> String {
    format!("{host}/{repo}").to_lowercase()
}

/// The key for the repo at `root`, from its main remote.
fn key_of(root: &Path) -> Option<String> {
    let repo = git2::Repository::open(root).ok()?;
    let url = main_remote(&repo).ok()??.web_url?;
    let rest = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
    Some(rest.to_lowercase())
}

/// The copy of `repo` on `host` in `copies`. When none has that host,
/// like a remote on a host alias ssh could not look up, the only copy
/// with the same `owner/repo` on any host.
pub fn find(copies: &HashMap<String, PathBuf>, host: &str, repo: &str) -> Option<PathBuf> {
    if let Some(path) = copies.get(&key(host, repo)) {
        return Some(path.clone());
    }
    let tail = format!("/{}", repo.to_lowercase());
    let mut same = copies.iter().filter(|(k, _)| k.ends_with(&tail));
    match (same.next(), same.next()) {
        (Some((_, path)), None) => Some(path.clone()),
        _ => None,
    }
}

/// Copies on this computer, by [`key`]: the repos opened before, the
/// recent ones, and the folders in `clone_dir`. The newest opened wins.
/// Repos in `wanted`, as `(host, owner/repo)`, still without a copy are
/// looked for in the home folder, and remembered when found.
pub fn local_copies(clone_dir: Option<&Path>, wanted: &[(&str, &str)]) -> HashMap<String, PathBuf> {
    // One home scan at a time. A page asks for repos and pull requests
    // together, and the second one then sees what the first found.
    let mut last_scan = LAST_SCAN.lock().unwrap_or_else(|e| e.into_inner());
    let mut candidates = read();
    candidates.extend(crate::recent::read());
    if let Some(dir) = clone_dir
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        candidates.extend(
            entries
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.join(".git").exists()),
        );
    }
    let mut copies = HashMap::new();
    // Git gives repo roots with a trailing slash; folders come without.
    for root in candidates
        .iter()
        .map(|p| p.components().collect::<PathBuf>())
    {
        if copies.values().any(|p| p == &root) {
            continue;
        }
        if let Some(key) = key_of(&root) {
            copies.entry(key).or_insert(root);
        }
    }

    let mut missing: Vec<(&str, &str)> = wanted
        .iter()
        .copied()
        .filter(|(host, repo)| find(&copies, host, repo).is_none())
        .collect();
    let names: HashSet<String> = missing
        .iter()
        .filter_map(|(_, repo)| repo.rsplit('/').next())
        .map(str::to_lowercase)
        .collect();
    let Some(home) = std::env::home_dir() else {
        return copies;
    };
    if missing.is_empty() || last_scan.as_ref().is_some_and(|last| last.covers(&names)) {
        return copies;
    }
    *last_scan = Some(Scan {
        at: Instant::now(),
        names: names.clone(),
    });
    scan(&home, &names, Instant::now() + SCAN_TIME, |root| {
        let Some(key) = key_of(&root) else {
            return false;
        };
        if copies.values().any(|p| p == &root) {
            return false;
        }
        copies.entry(key).or_insert_with(|| root.clone());
        let before = missing.len();
        missing.retain(|(host, repo)| find(&copies, host, repo).is_none());
        if missing.len() < before {
            remember_found(&root);
        }
        missing.is_empty()
    });
    copies
}

/// How deep the home scan looks for any repo, like `~/work/org/app`.
const ANY_DEPTH: usize = 3;
/// How deep it looks for a folder named like a repo that is missing.
const NAMED_DEPTH: usize = 5;
/// The home scan stops after this long.
const SCAN_TIME: Duration = Duration::from_secs(2);
/// A scan for the same names isn't repeated before this.
const RESCAN_AFTER: Duration = Duration::from_secs(10 * 60);

/// Folders the home scan skips: too big, or not where repos are cloned.
/// Folders starting with `.` are skipped too.
const SKIP: &[&str] = &[
    "node_modules",
    "target",
    "vendor",
    "venv",
    "__pycache__",
    "Library",
    // macOS asks the user before an app reads these.
    #[cfg(target_os = "macos")]
    "Desktop",
    #[cfg(target_os = "macos")]
    "Documents",
    #[cfg(target_os = "macos")]
    "Downloads",
    #[cfg(target_os = "macos")]
    "Movies",
    #[cfg(target_os = "macos")]
    "Music",
    #[cfg(target_os = "macos")]
    "Pictures",
];

struct Scan {
    at: Instant,
    names: HashSet<String>,
}

impl Scan {
    /// Whether this scan was recent and looked for all of `names`.
    fn covers(&self, names: &HashSet<String>) -> bool {
        self.at.elapsed() < RESCAN_AFTER && names.is_subset(&self.names)
    }
}

static LAST_SCAN: Mutex<Option<Scan>> = Mutex::new(None);

/// Walks `home` breadth first and gives `found` each repo: any within
/// [`ANY_DEPTH`] levels, and those named like one in `names` (lowercase)
/// within [`NAMED_DEPTH`]. Stops when `found` returns true, or at
/// `deadline`. Reads folder names only, never goes into a repo, and
/// doesn't follow links.
fn scan(
    home: &Path,
    names: &HashSet<String>,
    deadline: Instant,
    mut found: impl FnMut(PathBuf) -> bool,
) {
    let max_depth = if names.is_empty() {
        ANY_DEPTH
    } else {
        NAMED_DEPTH
    };
    let mut queue = VecDeque::from([(home.to_path_buf(), 0)]);
    while let Some((dir, depth)) = queue.pop_front() {
        if Instant::now() > deadline {
            return;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let depth = depth + 1;
        for entry in entries.filter_map(|e| e.ok()) {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if name.starts_with('.') || SKIP.contains(&name) {
                continue;
            }
            let path = entry.path();
            if path.join(".git").exists() {
                if (depth <= ANY_DEPTH || names.contains(&name.to_lowercase())) && found(path) {
                    return;
                }
            } else if depth < max_depth {
                queue.push_back((path, depth));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_owner_and_repo_when_the_host_differs() {
        let mut copies = HashMap::new();
        copies.insert("github-work/org/app".to_string(), PathBuf::from("/a"));
        copies.insert("github.com/me/tool".to_string(), PathBuf::from("/b"));
        assert_eq!(find(&copies, "github.com", "Org/App"), Some("/a".into()));
        assert_eq!(find(&copies, "github.com", "me/tool"), Some("/b".into()));
        assert_eq!(find(&copies, "github.com", "rg/app"), None);

        // Two hosts with the same name: no guessing.
        copies.insert("ghe.corp/org/app".to_string(), PathBuf::from("/c"));
        assert_eq!(find(&copies, "github.com", "org/app"), None);
        assert_eq!(find(&copies, "ghe.corp", "org/app"), Some("/c".into()));
    }

    /// Makes `path` inside `home` a repo, as far as the scan can tell.
    fn repo(home: &Path, path: &str) {
        std::fs::create_dir_all(home.join(path).join(".git")).unwrap();
    }

    fn scanned(home: &Path, names: &[&str]) -> Vec<String> {
        let names = names.iter().map(|n| n.to_string()).collect();
        let mut found = Vec::new();
        scan(home, &names, Instant::now() + SCAN_TIME, |p| {
            found.push(p.strip_prefix(home).unwrap().display().to_string());
            false
        });
        found.sort();
        found
    }

    #[test]
    fn scans_home_for_repos() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        repo(home, "repos/app");
        repo(home, "work/org/api");
        repo(home, "repos/app/sub");
        repo(home, "a/b/c/tool");
        repo(home, "a/b/c/d/e/deep");
        repo(home, ".cache/hidden");
        repo(home, "code/node_modules/dep");

        assert_eq!(scanned(home, &[]), ["repos/app", "work/org/api"]);
        // Deeper only when the name matches, and never past five levels.
        assert_eq!(
            scanned(home, &["tool", "deep", "hidden", "dep", "sub"]),
            ["a/b/c/tool", "repos/app", "work/org/api"]
        );
    }

    #[test]
    fn scan_stops_once_everything_is_found() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        repo(home, "one");
        repo(home, "two");
        let mut calls = 0;
        scan(home, &HashSet::new(), Instant::now() + SCAN_TIME, |_| {
            calls += 1;
            true
        });
        assert_eq!(calls, 1);
    }
}
