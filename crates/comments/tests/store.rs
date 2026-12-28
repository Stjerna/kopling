#![allow(clippy::unwrap_used)] // Tests may unwrap.
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use kopling_comments::{Filter, NewComment, Source, Store};
use kopling_git::comments::{CommentSide, LineComment};
use tempfile::TempDir;

struct Setup {
    _dir: TempDir,
    store: Store,
    repo_a: PathBuf,
    repo_b: PathBuf,
}

fn setup() -> Setup {
    let dir = TempDir::new().unwrap();
    let repo_a = dir.path().join("a");
    let repo_b = dir.path().join("b");
    std::fs::create_dir(&repo_a).unwrap();
    std::fs::create_dir(&repo_b).unwrap();
    let store = Store::at(dir.path().join("data/comments.json"));
    Setup {
        _dir: dir,
        store,
        repo_a,
        repo_b,
    }
}

fn new(repo: &Path, path: &str, body: &str) -> NewComment {
    NewComment {
        repo: repo.to_path_buf(),
        remote: None,
        range: "uncommitted changes".into(),
        head: None,
        at: LineComment {
            path: path.into(),
            line: 3,
            side: CommentSide::New,
            body: body.into(),
        },
        context: Vec::new(),
        author: "you".into(),
    }
}

fn ids(threads: &[kopling_comments::Thread]) -> Vec<u64> {
    threads.iter().map(|t| t.root().id).collect()
}

#[test]
fn an_empty_store_lists_nothing() {
    let s = setup();
    assert!(s.store.list(&Filter::default()).unwrap().is_empty());
    assert!(s.store.modified().is_none());
}

#[test]
fn ids_count_up_over_all_repos() {
    let s = setup();
    let a = s.store.add(new(&s.repo_a, "x.rs", "one")).unwrap();
    let b = s.store.add(new(&s.repo_b, "y.rs", "two")).unwrap();
    let r = s.store.reply(a.id, "agent", "ok", Source::Cli).unwrap();
    assert_eq!((a.id, b.id, r.id), (1, 2, 3));
}

#[test]
fn take_lists_unread_and_marks_them_read() {
    let s = setup();
    s.store.add(new(&s.repo_a, "x.rs", "one")).unwrap();
    s.store.add(new(&s.repo_a, "y.rs", "two")).unwrap();

    assert_eq!(ids(&s.store.take(&Filter::unread()).unwrap()), [1, 2]);
    assert!(s.store.take(&Filter::unread()).unwrap().is_empty());

    s.store.add(new(&s.repo_a, "z.rs", "three")).unwrap();
    assert_eq!(ids(&s.store.take(&Filter::unread()).unwrap()), [3]);
    assert_eq!(
        ids(&s
            .store
            .list(&Filter {
                read: Some(true),
                ..Filter::default()
            })
            .unwrap()),
        [1, 2, 3]
    );
}

#[test]
fn list_marks_nothing() {
    let s = setup();
    s.store.add(new(&s.repo_a, "x.rs", "one")).unwrap();
    s.store.list(&Filter::unread()).unwrap();
    assert_eq!(ids(&s.store.take(&Filter::unread()).unwrap()), [1]);
}

#[test]
fn a_reply_from_the_canvas_marks_the_thread_unread() {
    let s = setup();
    let c = s.store.add(new(&s.repo_a, "x.rs", "one")).unwrap();
    s.store.take(&Filter::unread()).unwrap();

    s.store.reply(c.id, "agent", "done?", Source::Cli).unwrap();
    assert!(s.store.take(&Filter::unread()).unwrap().is_empty());

    s.store
        .reply(c.id, "you", "not yet", Source::Canvas)
        .unwrap();
    let threads = s.store.take(&Filter::unread()).unwrap();
    assert_eq!(threads.len(), 1);
    let bodies: Vec<_> = threads[0]
        .comments
        .iter()
        .map(|c| c.body.as_str())
        .collect();
    assert_eq!(bodies, ["one", "done?", "not yet"]);
}

#[test]
fn a_reply_to_a_reply_joins_the_same_thread() {
    let s = setup();
    let c = s.store.add(new(&s.repo_a, "x.rs", "one")).unwrap();
    let r = s.store.reply(c.id, "agent", "two", Source::Cli).unwrap();
    let rr = s.store.reply(r.id, "you", "three", Source::Canvas).unwrap();
    assert_eq!(rr.reply_to, Some(c.id));
    assert_eq!(rr.path, "x.rs");
    assert_eq!(
        s.store.list(&Filter::default()).unwrap()[0].comments.len(),
        3
    );
}

#[test]
fn a_thread_is_found_by_any_of_its_comments() {
    let s = setup();
    let c = s.store.add(new(&s.repo_a, "x.rs", "one")).unwrap();
    let r = s.store.reply(c.id, "agent", "two", Source::Cli).unwrap();
    assert_eq!(s.store.thread(r.id).unwrap().comments.len(), 2);
    assert_eq!(s.store.thread(c.id).unwrap().root().body, "one");
    assert!(s.store.thread(99).is_err());
}

#[test]
fn an_edit_marks_the_thread_unread() {
    let s = setup();
    let c = s.store.add(new(&s.repo_a, "x.rs", "one")).unwrap();
    s.store.take(&Filter::unread()).unwrap();
    s.store.edit(c.id, "one, better").unwrap();
    let threads = s.store.take(&Filter::unread()).unwrap();
    assert_eq!(threads[0].root().body, "one, better");
}

#[test]
fn resolve_and_open_again() {
    let s = setup();
    let c = s.store.add(new(&s.repo_a, "x.rs", "one")).unwrap();
    let r = s.store.reply(c.id, "agent", "fixed", Source::Cli).unwrap();
    s.store.take(&Filter::unread()).unwrap();

    s.store.resolve(r.id, true, Source::Cli).unwrap();
    let resolved = Filter {
        resolved: Some(true),
        ..Filter::default()
    };
    assert_eq!(ids(&s.store.list(&resolved).unwrap()), [c.id]);

    s.store.resolve(c.id, false, Source::Canvas).unwrap();
    assert!(s.store.list(&resolved).unwrap().is_empty());
    assert_eq!(ids(&s.store.list(&Filter::unread()).unwrap()), [c.id]);
}

#[test]
fn deleting_a_first_comment_deletes_its_thread() {
    let s = setup();
    let c = s.store.add(new(&s.repo_a, "x.rs", "one")).unwrap();
    let r = s.store.reply(c.id, "agent", "two", Source::Cli).unwrap();
    s.store.add(new(&s.repo_a, "y.rs", "three")).unwrap();

    s.store.delete(r.id).unwrap();
    assert_eq!(
        s.store.list(&Filter::default()).unwrap()[0].comments.len(),
        1
    );
    s.store.delete(c.id).unwrap();
    assert_eq!(ids(&s.store.list(&Filter::default()).unwrap()), [3]);
}

#[test]
fn unknown_ids_fail() {
    let s = setup();
    let err = s.store.reply(9, "agent", "hi", Source::Cli).unwrap_err();
    assert_eq!(err.to_string(), "there is no comment #9");
    assert!(s.store.resolve(9, true, Source::Cli).is_err());
    assert!(s.store.delete(9).is_err());
}

#[test]
fn filters_by_repo_path_range_and_ids() {
    let s = setup();
    s.store.add(new(&s.repo_a, "src/x.rs", "one")).unwrap();
    s.store.add(new(&s.repo_b, "src/y.ts", "two")).unwrap();
    let mut pr = new(&s.repo_b, "README.md", "three");
    pr.range = "Pull request #7".into();
    s.store.add(pr).unwrap();

    let by = |f: Filter| ids(&s.store.list(&f).unwrap());
    // The same repo, named another way.
    let a_again = s.repo_a.join("../a");
    assert_eq!(
        by(Filter {
            repos: vec![a_again],
            ..Filter::default()
        }),
        [1]
    );
    assert_eq!(
        by(Filter {
            repos: vec![s.repo_b.clone()],
            ..Filter::default()
        }),
        [2, 3]
    );
    assert_eq!(
        by(Filter {
            path: Some("src/**".into()),
            ..Filter::default()
        }),
        [1, 2]
    );
    assert_eq!(
        by(Filter {
            path: Some("**/*.ts".into()),
            ..Filter::default()
        }),
        [2]
    );
    assert_eq!(
        by(Filter {
            range: Some("pull request".into()),
            ..Filter::default()
        }),
        [3]
    );
    assert_eq!(
        by(Filter {
            ids: vec![1, 3],
            ..Filter::default()
        }),
        [1, 3]
    );
    assert_eq!(
        by(Filter {
            after: Some(1),
            ..Filter::default()
        }),
        [2, 3]
    );
}

#[test]
fn after_and_since_count_replies() {
    let s = setup();
    let c = s.store.add(new(&s.repo_a, "x.rs", "one")).unwrap();
    s.store.add(new(&s.repo_a, "y.rs", "two")).unwrap();
    s.store.reply(c.id, "you", "three", Source::Canvas).unwrap();

    let after = Filter {
        after: Some(2),
        ..Filter::default()
    };
    assert_eq!(ids(&s.store.list(&after).unwrap()), [1]);

    let future = SystemTime::now() + Duration::from_secs(3600);
    let since = Filter {
        since: Some(future),
        ..Filter::default()
    };
    assert!(s.store.list(&since).unwrap().is_empty());
    let past = SystemTime::now() - Duration::from_secs(3600);
    let since = Filter {
        since: Some(past),
        ..Filter::default()
    };
    assert_eq!(ids(&s.store.list(&since).unwrap()), [1, 2]);
}

#[test]
fn a_bad_glob_fails() {
    let s = setup();
    let err = s
        .store
        .list(&Filter {
            path: Some("src/[".into()),
            ..Filter::default()
        })
        .unwrap_err();
    assert!(err.to_string().contains("not a file pattern"), "{err}");
}

#[test]
fn a_broken_file_is_left_alone() {
    let s = setup();
    std::fs::create_dir_all(s.store.path().parent().unwrap()).unwrap();
    std::fs::write(s.store.path(), "not json").unwrap();
    assert!(s.store.add(new(&s.repo_a, "x.rs", "one")).is_err());
    assert_eq!(std::fs::read_to_string(s.store.path()).unwrap(), "not json");
}

#[test]
fn many_writers_at_once_lose_nothing() {
    let s = setup();
    let handles: Vec<_> = (0..8)
        .map(|i| {
            let store = s.store.clone();
            let repo = s.repo_a.clone();
            std::thread::spawn(move || {
                for j in 0..10 {
                    store.add(new(&repo, "x.rs", &format!("{i}-{j}"))).unwrap();
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let mut got = ids(&s.store.list(&Filter::default()).unwrap());
    got.sort();
    assert_eq!(got, (1..=80).collect::<Vec<u64>>());
}

#[test]
fn two_takes_at_once_never_share_a_thread() {
    let s = setup();
    for i in 0..20 {
        s.store.add(new(&s.repo_a, "x.rs", &i.to_string())).unwrap();
    }
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let store = s.store.clone();
            std::thread::spawn(move || ids(&store.take(&Filter::unread()).unwrap()))
        })
        .collect();
    let mut got: Vec<u64> = handles
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect();
    got.sort();
    assert_eq!(got, (1..=20).collect::<Vec<u64>>());
}

#[test]
fn skip_under_leaves_out_repos_in_a_folder() {
    let s = setup();
    s.store.add(new(&s.repo_a, "x.rs", "one")).unwrap();
    s.store.add(new(&s.repo_b, "y.rs", "two")).unwrap();
    let filter = Filter {
        skip_under: vec![s.repo_b.clone()],
        ..Filter::default()
    };
    assert_eq!(ids(&s.store.list(&filter).unwrap()), [1]);
}

#[test]
fn delete_under_drops_threads_in_a_folder() {
    let s = setup();
    let a = s.store.add(new(&s.repo_a, "x.rs", "one")).unwrap();
    let b = s.store.add(new(&s.repo_b, "y.rs", "two")).unwrap();
    s.store.reply(b.id, "agent", "ok", Source::Cli).unwrap();

    s.store.delete_under(&s.repo_b).unwrap();

    let left = s.store.list(&Filter::default()).unwrap();
    assert_eq!(ids(&left), [a.id]);
    assert_eq!(left[0].comments.len(), 1);
}

fn sent_to(pane: &str) -> kopling_comments::SentTo {
    kopling_comments::SentTo {
        host: "rex".into(),
        pane: pane.into(),
        kind: "claude_code".into(),
        session: Some("s1".into()),
        elsewhere: false,
        at: "2026-11-29T12:00:00Z".into(),
        whole: true,
        prompt: "the prompt".into(),
    }
}

#[test]
fn a_comment_sent_to_an_agent_keeps_where_it_went() {
    use kopling_comments::Scope;
    let s = setup();
    let root = s
        .store
        .add_sent(
            new(&s.repo_a, "", "split it up"),
            Scope::Change,
            Some(sent_to("block:1")),
        )
        .unwrap();
    let answer = s
        .store
        .reply(root.id, "Claude Code", "done", Source::Cli)
        .unwrap();
    let mine = s
        .store
        .reply_to_agent(root.id, "you", "and the tests", sent_to("block:2"))
        .unwrap();
    let t = s.store.thread(root.id).unwrap();
    assert_eq!(t.root().scope, Scope::Change);
    assert_eq!(t.root().sent_to.as_ref().unwrap().pane, "block:1");
    // An answer doesn't take the first comment's.
    assert_eq!(t.comments[1].id, answer.id);
    assert_eq!(t.comments[1].sent_to, None);
    assert_eq!(t.comments[1].scope, Scope::Change);
    assert_eq!(t.comments[2].id, mine.id);
    assert_eq!(t.comments[2].sent_to.as_ref().unwrap().pane, "block:2");
}

#[test]
fn a_file_from_before_reads_as_line_comments_never_sent() {
    let s = setup();
    std::fs::create_dir_all(s.store.path().parent().unwrap()).unwrap();
    std::fs::write(
        s.store.path(),
        r#"{"next_id":2,"comments":[{"id":1,"reply_to":null,"repo":"/r","remote":null,
        "range":"uncommitted changes","path":"a.rs","line":3,"side":"new","context":[],
        "body":"why?","author":"you","created_at":"2026-11-01T12:00:00Z","read":false,
        "resolved":false}]}"#,
    )
    .unwrap();
    let t = s.store.thread(1).unwrap();
    assert_eq!(t.root().scope, kopling_comments::Scope::Line);
    assert_eq!(t.root().sent_to, None);
}
