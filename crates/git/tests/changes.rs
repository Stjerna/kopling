#![allow(clippy::unwrap_used)] // Tests may unwrap.
use std::fs;
use std::path::Path;

use git2::Repository;
use kopling_git::{
    ChangeStatus, DiffRange, LineKind, RefKind, Side, changes, fingerprint, head_branch, history,
    is_dirty, open_repo, range_commits, read_file, recent_commits, resolve, search_history,
    step_sides, suggested_range,
};
use kopling_test_support::{commit_all, write};

fn setup() -> (tempfile::TempDir, Repository) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    write(dir.path(), "a.txt", "one\ntwo\nthree\n");
    write(dir.path(), "b.txt", "keep\n");
    commit_all(&repo, "first");
    (dir, repo)
}

#[test]
fn uncommitted_includes_modified_untracked_and_deleted() {
    let (dir, repo) = setup();
    write(dir.path(), "a.txt", "one\nTWO\nthree\nfour\n");
    write(dir.path(), "new.txt", "hello\n");
    fs::remove_file(dir.path().join("b.txt")).unwrap();

    let set = changes(&repo, &DiffRange::Uncommitted).unwrap();
    let find = |p: &str| set.files.iter().find(|f| f.path() == Path::new(p)).unwrap();

    let a = find("a.txt");
    assert_eq!(a.status, ChangeStatus::Modified);
    assert_eq!((a.additions, a.deletions), (2, 1));
    // Both edits fall inside the context window, so they share one hunk.
    assert_eq!(a.hunks.len(), 1);
    let kinds: Vec<_> = a.hunks[0]
        .lines
        .iter()
        .map(|l| (l.kind, l.old_no, l.new_no, l.content.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            (LineKind::Context, Some(1), Some(1), "one"),
            (LineKind::Removed, Some(2), None, "two"),
            (LineKind::Added, None, Some(2), "TWO"),
            (LineKind::Context, Some(3), Some(3), "three"),
            (LineKind::Added, None, Some(4), "four"),
        ]
    );

    assert_eq!(find("new.txt").status, ChangeStatus::Added);
    assert_eq!(find("b.txt").status, ChangeStatus::Deleted);
    assert!(find("b.txt").new_path.is_none());
}

#[test]
fn last_commits_bundles_history() {
    let (dir, repo) = setup();
    write(dir.path(), "c.txt", "c\n");
    commit_all(&repo, "second");
    write(dir.path(), "d.txt", "d\n");
    commit_all(&repo, "third");

    let one = changes(&repo, &DiffRange::LastCommits { n: 1 }).unwrap();
    assert_eq!(one.files.len(), 1);

    let two = changes(&repo, &DiffRange::LastCommits { n: 2 }).unwrap();
    assert_eq!(two.files.len(), 2);

    // Asking for more commits than exist diffs from an empty tree.
    let all = changes(&repo, &DiffRange::LastCommits { n: 50 }).unwrap();
    assert_eq!(all.files.len(), 4);
}

#[test]
fn branch_compares_against_fork_point() {
    let (dir, repo) = setup();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("base", &head, false).unwrap();
    write(dir.path(), "feature.txt", "f\n");
    commit_all(&repo, "feature");

    let set = changes(
        &repo,
        &DiffRange::Branch {
            base: "base".into(),
        },
    )
    .unwrap();
    assert_eq!(set.files.len(), 1);
    assert_eq!(set.files[0].path(), Path::new("feature.txt"));
}

#[test]
fn renames_are_detected() {
    let (dir, repo) = setup();
    fs::rename(dir.path().join("a.txt"), dir.path().join("moved.txt")).unwrap();
    commit_all(&repo, "move");

    let set = changes(&repo, &DiffRange::LastCommits { n: 1 }).unwrap();
    assert_eq!(set.files.len(), 1);
    assert_eq!(set.files[0].status, ChangeStatus::Renamed);
    assert_eq!(set.files[0].old_path.as_deref(), Some(Path::new("a.txt")));
}

#[test]
fn unborn_repo_shows_all_files_as_added() {
    let dir = tempfile::tempdir().unwrap();
    Repository::init(dir.path()).unwrap();
    write(dir.path(), "first.txt", "x\n");

    let repo = open_repo(dir.path()).unwrap();
    let set = changes(&repo, &DiffRange::Uncommitted).unwrap();
    assert_eq!(set.files.len(), 1);
    assert_eq!(set.files[0].status, ChangeStatus::Added);
}

#[test]
fn read_file_reads_both_sides() {
    let (dir, repo) = setup();
    write(dir.path(), "a.txt", "changed\n");

    let sides = resolve(&repo, &DiffRange::Uncommitted).unwrap();
    let read = |side, path: &str| read_file(&repo, &sides, side, Path::new(path)).unwrap();

    assert_eq!(read(Side::Old, "a.txt").unwrap(), b"one\ntwo\nthree\n");
    assert_eq!(read(Side::New, "a.txt").unwrap(), b"changed\n");
    assert!(read(Side::Old, "missing.txt").is_none());
    assert!(read(Side::New, "missing.txt").is_none());
}

#[test]
fn recent_commits_walk_first_parents_newest_first() {
    let (dir, repo) = setup();
    write(dir.path(), "a.txt", "changed\n");
    commit_all(&repo, "second\n\nwith a body");

    let commits = recent_commits(&repo, 10).unwrap();
    let summaries: Vec<_> = commits.iter().map(|c| c.summary.as_str()).collect();
    assert_eq!(summaries, ["second", "first"]);
    assert!(commits[0].has_parent);
    assert!(!commits[1].has_parent);
    assert_eq!(commits[0].short.len(), 7);
    assert_eq!(recent_commits(&repo, 1).unwrap().len(), 1);
}

#[test]
fn suggested_range_prefers_uncommitted_then_branch_then_last_commit() {
    let (dir, repo) = setup();
    // `main` or `master`, depending on the git config.
    let base = head_branch(&repo).unwrap();
    assert_eq!(
        suggested_range(&repo).unwrap(),
        DiffRange::LastCommits { n: 1 }
    );

    let head = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("feature", &head, false).unwrap();
    repo.set_head("refs/heads/feature").unwrap();
    write(dir.path(), "a.txt", "feature work\n");
    commit_all(&repo, "feature");
    assert_eq!(suggested_range(&repo).unwrap(), DiffRange::Branch { base });

    write(dir.path(), "a.txt", "not committed\n");
    assert_eq!(suggested_range(&repo).unwrap(), DiffRange::Uncommitted);
}

#[test]
fn fingerprint_notices_edits_commits_and_branches() {
    let (dir, repo) = setup();
    let clean = fingerprint(&repo).unwrap();
    assert_eq!(fingerprint(&repo).unwrap(), clean);

    write(dir.path(), "a.txt", "edit one\n");
    let edited = fingerprint(&repo).unwrap();
    assert_ne!(edited.worktree, clean.worktree);
    assert_eq!(edited.head, clean.head);

    // A second edit to the same, already modified file, with a new size.
    write(dir.path(), "a.txt", "edit number two\n");
    assert_ne!(fingerprint(&repo).unwrap().worktree, edited.worktree);

    commit_all(&repo, "second");
    let committed = fingerprint(&repo).unwrap();
    assert_ne!(committed.head, clean.head);
    assert_ne!(committed.refs, clean.refs);

    let head = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("other", &head, false).unwrap();
    let branched = fingerprint(&repo).unwrap();
    assert_ne!(branched.refs, committed.refs);
    assert_eq!(branched.head, committed.head);
}

#[test]
fn range_commits_list_each_step_oldest_first() {
    let (dir, repo) = setup();
    for (i, msg) in ["two", "three", "four"].iter().enumerate() {
        write(dir.path(), "a.txt", &format!("version {i}\n"));
        commit_all(&repo, msg);
    }
    let summaries = |range: &DiffRange| -> Vec<String> {
        range_commits(&repo, range)
            .unwrap()
            .into_iter()
            .map(|c| c.summary)
            .collect()
    };
    assert_eq!(
        summaries(&DiffRange::LastCommits { n: 2 }),
        ["three", "four"]
    );
    // Running past the first commit includes it.
    assert_eq!(
        summaries(&DiffRange::LastCommits { n: 9 }),
        ["first", "two", "three", "four"]
    );
    assert_eq!(
        summaries(&DiffRange::Refs {
            from: "HEAD~3".into(),
            to: "HEAD~1".into()
        }),
        ["two", "three"]
    );
    assert!(summaries(&DiffRange::Uncommitted).is_empty());

    // Step 1 of the last two commits: from HEAD~2 to the end of "three".
    let range = DiffRange::LastCommits { n: 2 };
    let three = &range_commits(&repo, &range).unwrap()[0];
    let sides = step_sides(&repo, &range, &three.id, false).unwrap();
    let lines = |sides: &kopling_git::Sides, kind: LineKind| -> Vec<String> {
        let set = kopling_git::changes_between(&repo, &range, sides).unwrap();
        set.files[0].hunks[0]
            .lines
            .iter()
            .filter(|l| l.kind == kind)
            .map(|l| l.content.clone())
            .collect()
    };
    assert_eq!(lines(&sides, LineKind::Added), ["version 1"]);

    // Step 2 builds on step 1: from HEAD~2 to the end of "four".
    let four = &range_commits(&repo, &range).unwrap()[1];
    let sides = step_sides(&repo, &range, &four.id, false).unwrap();
    assert_eq!(lines(&sides, LineKind::Removed), ["version 0"]);
    // Alone, it shows only what "four" changed.
    let sides = step_sides(&repo, &range, &four.id, true).unwrap();
    assert_eq!(lines(&sides, LineKind::Removed), ["version 1"]);
    assert_eq!(lines(&sides, LineKind::Added), ["version 2"]);
}

#[test]
fn history_spans_branches_with_labels() {
    let (dir, repo) = setup();
    let base = head_branch(&repo).unwrap();
    let first = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("feature", &first, false).unwrap();
    write(dir.path(), "a.txt", "on base\n");
    commit_all(&repo, "base work");

    repo.set_head("refs/heads/feature").unwrap();
    write(dir.path(), "a.txt", "on feature\n");
    commit_all(&repo, "feature work");
    repo.tag_lightweight("v1", first.as_object(), false)
        .unwrap();

    let h = history(&repo, 10, false).unwrap();
    let summaries: Vec<_> = h.commits.iter().map(|c| c.info.summary.as_str()).collect();
    assert_eq!(summaries.len(), 3);
    assert_eq!(summaries.last(), Some(&"first"));
    assert!(summaries.contains(&"base work") && summaries.contains(&"feature work"));
    assert!(!h.more);
    let head = h.head.as_deref().unwrap();
    assert!(
        h.commits
            .iter()
            .any(|c| c.info.id == head && c.info.summary == "feature work")
    );
    assert!(
        h.commits
            .iter()
            .all(|c| c.parents.len() == usize::from(c.info.has_parent))
    );

    let label = |name: &str| h.refs.iter().find(|r| r.name == name).unwrap();
    assert_eq!(label("feature").kind, RefKind::Branch);
    assert_eq!(
        label("feature").fork.as_deref(),
        Some(first.id().to_string().as_str())
    );
    assert_eq!(label(&base).fork, None);
    assert_eq!(label("v1").kind, RefKind::Tag);
    assert_eq!(label("v1").target, first.id().to_string());

    let short = history(&repo, 2, false).unwrap();
    assert_eq!(short.commits.len(), 2);
    assert!(short.more);
}

#[test]
fn history_tells_merged_branches_and_work_ahead() {
    let (dir, repo) = setup();
    let base = head_branch(&repo).unwrap();
    let first = repo.head().unwrap().peel_to_commit().unwrap();
    // `old` stays behind on the base: everything on it is in the base.
    repo.branch("old", &first, false).unwrap();
    write(dir.path(), "a.txt", "on base\n");
    commit_all(&repo, "base work");
    let tip = repo.head().unwrap().peel_to_commit().unwrap();
    // `feature` has two commits of its own.
    repo.branch("feature", &tip, false).unwrap();
    repo.set_head("refs/heads/feature").unwrap();
    write(dir.path(), "a.txt", "feature 1\n");
    commit_all(&repo, "feature 1");
    write(dir.path(), "a.txt", "feature 2\n");
    commit_all(&repo, "feature 2");
    // The base on a remote, and tracked.
    repo.remote("origin", "https://example.invalid/repo.git")
        .unwrap();
    repo.reference(
        &format!("refs/remotes/origin/{base}"),
        tip.id(),
        false,
        "test",
    )
    .unwrap();
    repo.find_branch(&base, git2::BranchType::Local)
        .unwrap()
        .set_upstream(Some(&format!("origin/{base}")))
        .unwrap();

    let h = history(&repo, 10, true).unwrap();
    let label = |name: &str| h.refs.iter().find(|r| r.name == name).unwrap();
    assert!(label("old").merged);
    assert!(!label("feature").merged);
    assert!(!label(&base).merged);
    assert!(!label(&format!("origin/{base}")).merged);

    assert_eq!(label("feature").ahead, Some(2));
    assert_eq!(label("old").ahead, Some(0));
    assert_eq!(label(&format!("origin/{base}")).ahead, None);
    // And how far the base went on without it.
    assert_eq!(label("feature").behind, Some(0));
    assert_eq!(label("old").behind, Some(1));
    assert_eq!(label(&format!("origin/{base}")).behind, None);

    assert_eq!(
        label(&base).upstream.as_deref(),
        Some(format!("origin/{base}").as_str())
    );
    assert_eq!(label("feature").upstream, None);
    assert!(label("feature").time >= label("old").time);

    // Without remote branches, there is no upstream to point at.
    let local = history(&repo, 10, false).unwrap();
    let main = local.refs.iter().find(|r| r.name == base).unwrap();
    assert_eq!(main.upstream, None);
}

#[test]
fn worktrees_open_and_nested_ones_are_skipped() {
    let (dir, repo) = setup();
    // Some tools put worktrees in an untracked folder inside the main checkout.
    fs::create_dir_all(dir.path().join(".claude/worktrees")).unwrap();
    let wt_path = dir.path().join(".claude/worktrees/feature");
    repo.worktree("feature", &wt_path, None).unwrap();
    write(dir.path(), "a.txt", "one\nTWO\nthree\n");

    let paths = |repo: &Repository| -> Vec<_> {
        let set = changes(repo, &DiffRange::Uncommitted).unwrap();
        set.files.iter().map(|f| f.path().to_path_buf()).collect()
    };
    assert_eq!(paths(&repo), [Path::new("a.txt")]);
    fingerprint(&repo).unwrap();
    assert_eq!(suggested_range(&repo).unwrap(), DiffRange::Uncommitted);

    // The worktree opens on its own files and branch.
    let wt = open_repo(&wt_path).unwrap();
    assert_eq!(
        kopling_git::repo_root(&wt).unwrap().canonicalize().unwrap(),
        wt_path.canonicalize().unwrap()
    );
    assert_eq!(head_branch(&wt).as_deref(), Some("feature"));
    write(&wt_path, "b.txt", "changed\n");
    assert_eq!(paths(&wt), [Path::new("b.txt")]);
    let sides = resolve(&wt, &DiffRange::Uncommitted).unwrap();
    let body = read_file(&wt, &sides, Side::New, Path::new("b.txt")).unwrap();
    assert_eq!(body.as_deref(), Some(&b"changed\n"[..]));
}

#[test]
fn nested_worktrees_leave_the_repo_clean() {
    // Regression: a worktree in `.claude/worktrees/` made the main
    // checkout look like it had uncommitted changes.
    let (dir, repo) = setup();
    fs::create_dir_all(dir.path().join(".claude/worktrees")).unwrap();
    repo.worktree(
        "feature",
        &dir.path().join(".claude/worktrees/feature"),
        None,
    )
    .unwrap();
    assert!(!is_dirty(&repo).unwrap());

    // An untracked folder of plain files still counts.
    fs::create_dir_all(dir.path().join("notes")).unwrap();
    write(dir.path(), "notes/todo.txt", "x\n");
    assert!(is_dirty(&repo).unwrap());
}

#[test]
fn search_history_finds_by_message_author_hash_and_branch() {
    let (dir, repo) = setup();
    let first = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("feature-login", &first, false).unwrap();
    write(dir.path(), "a.txt", "two\n");
    commit_all(&repo, "Fix the parser\n\nIt dropped the last token.");
    write(dir.path(), "a.txt", "three\n");
    commit_all(&repo, "Add a button");

    let found = |q: &str| -> Vec<String> {
        search_history(&repo, q, 10, false)
            .unwrap()
            .commits
            .into_iter()
            .map(|c| c.info.summary)
            .collect()
    };
    assert_eq!(found("parser"), ["Fix the parser"]);
    // The body counts, and case doesn't.
    assert_eq!(found("LAST TOKEN"), ["Fix the parser"]);
    // Every word must match.
    assert!(found("parser button").is_empty());
    assert_eq!(found("button add"), ["Add a button"]);
    // The author's name and email.
    assert_eq!(found("test@example").len(), 3);
    // The start of the hash, not the middle.
    let id = first.id().to_string();
    assert_eq!(found(&id[..6]), ["first"]);
    assert!(found(&id[10..20]).is_empty());
    // A branch on the commit.
    assert_eq!(found("login"), ["first"]);
    // No words: the whole history.
    assert_eq!(found("  ").len(), 3);
    assert!(found("nothing-like-this").is_empty());

    let page = search_history(&repo, "test", 2, false).unwrap();
    assert_eq!(page.commits.len(), 2);
    assert!(page.more);
    assert!(page.refs.iter().any(|r| r.name == "feature-login"));
}

#[test]
fn whitespace_can_be_left_out() {
    let (dir, repo) = setup();
    write(dir.path(), "a.txt", "one\n    two\nTHREE\n");
    write(dir.path(), "b.txt", "  keep\n");
    let range = DiffRange::Uncommitted;
    let sides = resolve(&repo, &range).unwrap();

    let all = kopling_git::changes_between(&repo, &range, &sides).unwrap();
    assert!(all.files.iter().all(|f| !f.hunks.is_empty()));
    assert!(all.files.iter().all(|f| !f.whitespace_only));

    let set = kopling_git::changes_with(&repo, &range, &sides, true).unwrap();
    let find = |p: &str| set.files.iter().find(|f| f.path() == Path::new(p)).unwrap();
    let a = find("a.txt");
    assert_eq!((a.additions, a.deletions), (1, 1));
    // The line that only moved in is context, as it is now.
    let two = &a.hunks[0].lines[1];
    assert_eq!(
        (two.kind, two.content.as_str()),
        (LineKind::Context, "    two")
    );
    assert!(!a.whitespace_only);
    // It has nothing else, but it stays in the list, and says why.
    let b = find("b.txt");
    assert!(b.whitespace_only && b.hunks.is_empty());
}
