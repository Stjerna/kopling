//! What the git menu and its dialogs say, and which files they act on.
//! No GPUI.

use std::collections::HashSet;

use crate::api::repo::RepoInfo;
use crate::graph::{DiffRange, FileNode};

/// How long a note stays up. Errors stay until closed.
pub const NOTE_MS: u64 = 6000;
/// Longer when it offers Undo, so there is time to take it.
pub const UNDO_MS: u64 = 15000;

/// The actions that talk to a remote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Fetch,
    Pull,
    Push,
}

impl Action {
    /// Its name in the address, like `/api/git/fetch`.
    pub fn id(self) -> &'static str {
        match self {
            Action::Fetch => "fetch",
            Action::Pull => "pull",
            Action::Push => "push",
        }
    }

    /// What the button says while it runs.
    pub fn verb(self) -> &'static str {
        match self {
            Action::Fetch => "Fetching…",
            Action::Pull => "Pulling…",
            Action::Push => "Pushing…",
        }
    }
}

/// A changed file in the repo, as the git menu needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct RepoFile {
    /// On the canvas.
    pub canvas_path: String,
    /// Inside the repo: the new path, and the old one for renames and
    /// deletes.
    pub paths: Vec<String>,
    pub status: String,
    pub reviewed: bool,
}

/// The repo's uncommitted files, for commit and discard. `None` unless
/// the range is uncommitted changes. `key` is the repo's key in front of
/// canvas paths: the paths git gets go without it, as `repoFiles` does.
pub fn repo_files<'a>(
    key: &str,
    range: Option<&DiffRange>,
    files: impl IntoIterator<Item = &'a FileNode>,
    reviewed: &HashSet<String>,
) -> Option<Vec<RepoFile>> {
    if range != Some(&DiffRange::Uncommitted) {
        return None;
    }
    Some(
        files
            .into_iter()
            .map(|f| {
                let mut paths: Vec<String> = Vec::new();
                for p in [&f.new_path, &f.old_path].into_iter().flatten() {
                    let own = crate::repos::workspace::own(key, p).to_string();
                    if !paths.contains(&own) {
                        paths.push(own);
                    }
                }
                RepoFile {
                    canvas_path: f.path().to_string(),
                    paths,
                    status: f.status.clone(),
                    reviewed: reviewed.contains(f.path()),
                }
            })
            .collect(),
    )
}

/// Why commit and discard can't run now, or `None` when they can.
pub fn no_uncommitted(files: Option<&[RepoFile]>) -> Option<&'static str> {
    match files {
        None => Some("Pick “Uncommitted changes” in the branch graph first"),
        Some([]) => Some("No uncommitted changes"),
        Some(_) => None,
    }
}

/// One of Fetch, Pull and Push in the menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub action: Action,
    pub label: &'static str,
    /// Like `↓2` after Pull: commits to pull or push.
    pub count: Option<String>,
    /// What it does, on hover.
    pub title: String,
    /// Why it can't run, when it can't.
    pub disabled: Option<String>,
}

/// Fetch, Pull and Push, with what each does or why it can't.
pub fn items(info: Option<&RepoInfo>) -> Vec<Item> {
    let sync = info.and_then(|i| i.sync.clone()).unwrap_or_default();
    let branch = info.and_then(|i| i.branch.clone());
    let no_remote = (!sync.has_remote).then(|| "This repo has no remotes".to_string());
    let count = |arrow: &str, n: usize| (n > 0).then(|| format!("{arrow}{n}"));
    vec![
        Item {
            action: Action::Fetch,
            label: "Fetch",
            count: None,
            title: "Download new commits from the remotes. Your files stay as they are.".into(),
            disabled: no_remote.clone(),
        },
        Item {
            action: Action::Pull,
            label: "Pull",
            count: count("↓", sync.behind),
            title: sync
                .upstream
                .as_ref()
                .map(|u| format!("Bring in new commits from {u}. Only fast-forwards."))
                .unwrap_or_default(),
            disabled: match (&sync.upstream, &branch) {
                (Some(_), _) => None,
                (None, Some(b)) => Some(format!("{b} does not track a remote branch")),
                (None, None) => Some("Not on a branch".into()),
            },
        },
        Item {
            action: Action::Push,
            label: "Push",
            count: count("↑", sync.ahead),
            title: match (&sync.upstream, &branch) {
                (Some(u), _) => format!("Send your commits to {u}"),
                (None, Some(b)) => format!("Send {b} to the remote, and track it there"),
                (None, None) => String::new(),
            },
            disabled: no_remote.or_else(|| branch.is_none().then(|| "Not on a branch".into())),
        },
    ]
}

/// The Git button's hover text.
pub fn button_title(info: Option<&RepoInfo>) -> String {
    let sync = info.and_then(|i| i.sync.as_ref());
    match (sync.and_then(|s| s.upstream.as_ref()), info) {
        (Some(up), Some(info)) => {
            let sync = sync.cloned().unwrap_or_default();
            format!(
                "{} vs {up}: {} to pull, {} to push",
                info.branch.as_deref().unwrap_or("HEAD"),
                sync.behind,
                sync.ahead
            )
        }
        _ => "Fetch, pull, push, commit or discard".into(),
    }
}

/// The menu's first line: the branch, and what it tracks.
#[derive(Clone, Debug, PartialEq)]
pub struct BranchLine {
    /// `None` when HEAD is detached.
    pub branch: Option<String>,
    /// Like `tracks origin/main`, in the muted color, after the branch.
    pub upstream: Option<String>,
    /// The branch tracks nothing.
    pub untracked: bool,
}

pub fn branch_line(info: Option<&RepoInfo>) -> BranchLine {
    let branch = info.and_then(|i| i.branch.clone());
    let upstream = info
        .and_then(|i| i.sync.as_ref())
        .and_then(|s| s.upstream.clone());
    BranchLine {
        untracked: branch.is_some() && upstream.is_none(),
        branch,
        upstream,
    }
}

/// A file's status in a list, like `type changed`.
pub fn status_label(status: &str) -> String {
    status.replace('_', " ")
}

/// The discard dialog's title.
pub fn discard_title(n: usize) -> String {
    if n == 1 {
        "Discard changes to this file?".into()
    } else {
        format!("Discard changes to {n} files?")
    }
}

/// What the discard dialog says it does.
pub const DISCARD_EXPLAIN: [&str; 3] = [
    "Changed and deleted files go back to the last commit.",
    "New files are deleted.",
    "You can undo right after, until kopling stops.",
];

/// The files picked in the commit dialog, by canvas path. All at first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picks {
    pub picked: HashSet<String>,
}

impl Picks {
    pub fn all(files: &[RepoFile]) -> Self {
        Picks {
            picked: files.iter().map(|f| f.canvas_path.clone()).collect(),
        }
    }

    pub fn reviewed(files: &[RepoFile]) -> Self {
        Picks {
            picked: files
                .iter()
                .filter(|f| f.reviewed)
                .map(|f| f.canvas_path.clone())
                .collect(),
        }
    }

    pub fn toggle(&mut self, path: &str) {
        if !self.picked.remove(path) {
            self.picked.insert(path.to_string());
        }
    }

    pub fn has(&self, path: &str) -> bool {
        self.picked.contains(path)
    }

    /// The picked files, in the list's order.
    pub fn chosen<'a>(&self, files: &'a [RepoFile]) -> Vec<&'a RepoFile> {
        files.iter().filter(|f| self.has(&f.canvas_path)).collect()
    }
}

/// Every path inside the repo that `files` name, for the server.
pub fn paths_of<'a>(files: impl IntoIterator<Item = &'a RepoFile>) -> Vec<String> {
    files.into_iter().flat_map(|f| f.paths.clone()).collect()
}

/// Whether the commit can be sent: a message, a file, and not sending.
pub fn ready(message: &str, chosen: usize, busy: bool) -> bool {
    !message.trim().is_empty() && chosen > 0 && !busy
}

/// The commit button's words.
pub fn commit_label(chosen: usize, busy: bool) -> String {
    if busy {
        "Committing…".into()
    } else if chosen == 1 {
        "Commit 1 file".into()
    } else {
        format!("Commit {chosen} files")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::data::SyncState;

    fn info(branch: Option<&str>, sync: SyncState) -> RepoInfo {
        serde_json::from_value(serde_json::json!({
            "repo_root": "/r",
            "branch": branch,
            "dirty": true,
            "range": { "kind": "uncommitted" },
            "sync": {
                "upstream": sync.upstream,
                "ahead": sync.ahead,
                "behind": sync.behind,
                "has_remote": sync.has_remote,
            },
        }))
        .unwrap()
    }

    fn tracking(ahead: usize, behind: usize) -> SyncState {
        SyncState {
            upstream: Some("origin/main".into()),
            ahead,
            behind,
            has_remote: true,
        }
    }

    fn file(status: &str, old: Option<&str>, new: Option<&str>) -> FileNode {
        FileNode {
            status: status.into(),
            old_path: old.map(String::from),
            new_path: new.map(String::from),
            ..FileNode::default()
        }
    }

    #[test]
    fn files_need_the_uncommitted_range() {
        let files = [file("modified", Some("a.ts"), Some("a.ts"))];
        let none = HashSet::new();
        assert_eq!(
            repo_files("", Some(&DiffRange::LastCommits { n: 1 }), &files, &none),
            None
        );
        assert_eq!(repo_files("", None, &files, &none), None);
        let got = repo_files("", Some(&DiffRange::Uncommitted), &files, &none).unwrap();
        assert_eq!(got[0].paths, vec!["a.ts"]);
    }

    #[test]
    fn a_rename_names_both_paths_and_a_delete_its_old_one() {
        let files = [
            file("renamed", Some("old.ts"), Some("new.ts")),
            file("deleted", Some("gone.ts"), None),
        ];
        let reviewed = HashSet::from(["new.ts".to_string()]);
        let got = repo_files("", Some(&DiffRange::Uncommitted), &files, &reviewed).unwrap();
        assert_eq!(got[0].paths, vec!["new.ts", "old.ts"]);
        assert!(got[0].reviewed);
        assert_eq!(got[1].paths, vec!["gone.ts"]);
        assert_eq!(got[1].canvas_path, "gone.ts");
        assert!(!got[1].reviewed);
        assert_eq!(paths_of(&got), vec!["new.ts", "old.ts", "gone.ts"]);
    }

    #[test]
    fn paths_lose_the_repo_key_but_canvas_paths_keep_it() {
        let files = [file("renamed", Some("api/old.rs"), Some("api/new.rs"))];
        let none = HashSet::new();
        let got = repo_files("api", Some(&DiffRange::Uncommitted), &files, &none).unwrap();
        assert_eq!(got[0].paths, vec!["new.rs", "old.rs"]);
        assert_eq!(got[0].canvas_path, "api/new.rs");
    }

    #[test]
    fn commit_and_discard_say_why_they_cant_run() {
        assert_eq!(
            no_uncommitted(None),
            Some("Pick “Uncommitted changes” in the branch graph first")
        );
        assert_eq!(no_uncommitted(Some(&[])), Some("No uncommitted changes"));
        let f = RepoFile {
            canvas_path: "a".into(),
            paths: vec!["a".into()],
            status: "added".into(),
            reviewed: false,
        };
        assert_eq!(no_uncommitted(Some(&[f])), None);
    }

    #[test]
    fn a_tracked_branch_can_do_all_three_with_counts() {
        let i = info(Some("main"), tracking(1, 2));
        let items = items(Some(&i));
        assert!(items.iter().all(|i| i.disabled.is_none()));
        assert_eq!(items[1].count.as_deref(), Some("↓2"));
        assert_eq!(items[2].count.as_deref(), Some("↑1"));
        assert_eq!(
            items[1].title,
            "Bring in new commits from origin/main. Only fast-forwards."
        );
        assert_eq!(items[2].title, "Send your commits to origin/main");
        assert_eq!(
            button_title(Some(&i)),
            "main vs origin/main: 2 to pull, 1 to push"
        );
    }

    #[test]
    fn no_remote_and_no_branch_say_why() {
        let lone = info(Some("main"), SyncState::default());
        let items_lone = items(Some(&lone));
        assert_eq!(
            items_lone[0].disabled.as_deref(),
            Some("This repo has no remotes")
        );
        assert_eq!(
            items_lone[1].disabled.as_deref(),
            Some("main does not track a remote branch")
        );
        assert_eq!(
            items_lone[2].disabled.as_deref(),
            Some("This repo has no remotes")
        );
        assert_eq!(
            button_title(Some(&lone)),
            "Fetch, pull, push, commit or discard"
        );

        let new_branch = SyncState {
            has_remote: true,
            ..SyncState::default()
        };
        let fresh = info(Some("topic"), new_branch.clone());
        let push = &items(Some(&fresh))[2];
        assert_eq!(push.disabled, None);
        assert_eq!(push.title, "Send topic to the remote, and track it there");

        let detached = info(None, new_branch);
        let got = items(Some(&detached));
        assert_eq!(got[1].disabled.as_deref(), Some("Not on a branch"));
        assert_eq!(got[2].disabled.as_deref(), Some("Not on a branch"));
        assert_eq!(
            branch_line(Some(&detached)),
            BranchLine {
                branch: None,
                upstream: None,
                untracked: false
            }
        );
        assert!(branch_line(Some(&fresh)).untracked);
    }

    #[test]
    fn picks_start_with_all_and_follow_clicks() {
        let f = |p: &str, reviewed| RepoFile {
            canvas_path: p.into(),
            paths: vec![p.into()],
            status: "modified".into(),
            reviewed,
        };
        let files = [f("a", true), f("b", false), f("c", true)];
        let mut picks = Picks::all(&files);
        assert_eq!(picks.chosen(&files).len(), 3);
        picks.toggle("b");
        assert_eq!(picks, Picks::reviewed(&files));
        picks.toggle("b");
        assert!(picks.has("b"));
        assert_eq!(paths_of(Picks::reviewed(&files).chosen(&files)), ["a", "c"]);
    }

    #[test]
    fn the_commit_button_needs_a_message_and_a_file() {
        assert!(!ready("  ", 2, false));
        assert!(!ready("Fix", 0, false));
        assert!(!ready("Fix", 2, true));
        assert!(ready("Fix", 2, false));
        assert_eq!(commit_label(1, false), "Commit 1 file");
        assert_eq!(commit_label(3, false), "Commit 3 files");
        assert_eq!(commit_label(3, true), "Committing…");
        assert_eq!(discard_title(1), "Discard changes to this file?");
        assert_eq!(discard_title(4), "Discard changes to 4 files?");
        assert_eq!(status_label("type_changed"), "type changed");
    }
}
