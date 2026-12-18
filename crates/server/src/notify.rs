//! System notifications, when something needs you: an agent says a change
//! is ready for review (`kopling ready`), answered your comment, or saved
//! a summary, or someone asked for your review on GitHub. They come from
//! the server, so they work with the app closed. `notifications` in the
//! settings file turns them off.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kopling_comments::{Comment, Filter, Thread};
use kopling_summary::Summary;
use tokio::sync::broadcast;

// The canvas writes its comments as this author. Its replies are yours,
// so they never notify.
use crate::api::AUTHOR as YOU;
use crate::settings::{self, Notifications};
use crate::state::AppState;
use crate::watch::Change;

/// How long to wait after the comments change for more changes, so an
/// answer and a resolve from one agent call make one notification.
const SETTLE: Duration = Duration::from_millis(500);

/// How many places a notification about several things lists.
const LISTED: usize = 3;

/// The longest line of text a notification shows.
const LINE: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// An agent said its change is ready for review.
    Ready,
    Reply,
    Summary,
    #[cfg_attr(not(any(feature = "github", feature = "gitlab")), allow(dead_code))]
    ReviewRequest,
}

/// One notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Notice {
    pub(crate) kind: Kind,
    pub(crate) title: String,
    pub(crate) body: String,
    /// The repos' roots, for the desktop app: clicking it there shows the
    /// tab that has them together, or opens one. Empty for a repo that
    /// isn't on this computer.
    pub(crate) repos: Vec<PathBuf>,
    /// The pull request it is about, for the desktop app: clicking it
    /// there opens the pull request in a tab, in `repos`' only repo, or
    /// asks to clone it when there is none.
    pub(crate) pull: Option<crate::desktop::Pull>,
}

/// An agent said its change in `repos` on `range` is ready for review:
/// one notification for them all, saying `message`, else the first line
/// of the first repo's summary. Clicking it opens them together. With
/// `ready_opens_tab`, the desktop app opens them in a tab instead. False
/// when the settings turned it off.
pub(crate) fn ready(
    state: &Arc<AppState>,
    repos: &[PathBuf],
    range: &kopling_git::DiffRange,
    message: Option<&str>,
) -> bool {
    let Some(first) = repos.first() else {
        return false;
    };
    let names: Vec<String> = repos.iter().map(|r| repo_name(r)).collect();
    let title = match names.as_slice() {
        [one] => format!("{one} is ready for review"),
        [rest @ .., last] => format!("{} and {last} are ready for review", rest.join(", ")),
        [] => return false,
    };
    let summary = || {
        let repo = kopling_git::open_repo(first).ok()?;
        let key = kopling_summary::Key::read(&repo, range).ok()?;
        let summary = kopling_summary::Store::open().ok()?.get(&key).ok()??;
        let line = first_line(&summary.body);
        let line = line.trim_start_matches('#').trim_start();
        (!line.is_empty()).then(|| line.to_string())
    };
    // The app opens the change in a tab, in place of the notification,
    // when the settings ask and it runs.
    if settings::read().ready_opens_tab == Some(true) && state.desktop.send(Some(repos.to_vec())) {
        return true;
    }
    let body = message
        .map(first_line)
        .filter(|m| !m.is_empty())
        .or_else(summary)
        .unwrap_or_else(|| "Open the canvas to review.".to_string());
    let notice = Notice {
        kind: Kind::Ready,
        title,
        body,
        repos: repos.to_vec(),
        pull: None,
    };
    send(
        &System {
            state: state.clone(),
        },
        notice,
    )
}

/// Shows notifications. Tests swap in one that records them.
pub(crate) trait Show: Send + Sync {
    fn show(&self, notice: Notice);
}

impl Kind {
    /// Whether it's on when the settings leave it out. Review requests
    /// are; replies and summaries come often while an agent works, so
    /// they're off until you turn them on.
    pub(crate) fn on_by_default(self) -> bool {
        match self {
            Kind::Reply | Kind::Summary => false,
            Kind::Ready | Kind::ReviewRequest => true,
        }
    }
}

/// Whether the settings want notifications of this kind.
fn wanted(setting: Option<&Notifications>, kind: Kind) -> bool {
    match setting {
        None => kind.on_by_default(),
        Some(Notifications::All(on)) => *on,
        Some(Notifications::Each(each)) => match kind {
            Kind::Ready => each.ready,
            Kind::Reply => each.reply,
            Kind::Summary => each.summary,
            Kind::ReviewRequest => each.review_request,
        }
        .unwrap_or_else(|| kind.on_by_default()),
    }
}

/// Sends what the settings want, and says whether it did.
/// KOPLING_NO_NOTIFY turns all off, for tests.
fn send(show: &dyn Show, notice: Notice) -> bool {
    if std::env::var_os("KOPLING_NO_NOTIFY").is_some() {
        return false;
    }
    let on = wanted(settings::read().notifications.as_ref(), notice.kind);
    if on {
        show.show(notice);
    }
    on
}

/// What the notifier has seen, so it only tells you what's new. It starts
/// from what's there when the server starts, and sends nothing for it.
pub(crate) struct Seen {
    /// Folders whose repos never notify, like the tutorial's.
    skip_under: Vec<PathBuf>,
    /// The newest comment id.
    comment: u64,
    /// Threads that were resolved.
    resolved: HashSet<u64>,
    /// Summaries by repo, range, HEAD and when they were written.
    summaries: HashSet<SummaryKey>,
    /// Change requests waiting for your review, by URL, on each code
    /// host. A host is missing until its first check works.
    #[cfg(any(feature = "github", feature = "gitlab"))]
    review_requests: std::collections::HashMap<kopling_hosts::HostKind, HashSet<String>>,
}

type SummaryKey = (PathBuf, String, Option<String>, String);

fn summary_key(summary: &Summary) -> SummaryKey {
    (
        summary.repo.clone(),
        summary.range.clone(),
        summary.head.clone(),
        summary.created_at.clone(),
    )
}

impl Seen {
    pub(crate) fn new(threads: &[Thread], summaries: &[Summary]) -> Self {
        let mut seen = Self {
            skip_under: kopling_dirs::tutorial_dir().into_iter().collect(),
            comment: 0,
            resolved: HashSet::new(),
            summaries: HashSet::new(),
            #[cfg(any(feature = "github", feature = "gitlab"))]
            review_requests: Default::default(),
        };
        seen.comments(threads, &mut HashSet::new());
        seen.summaries(summaries);
        seen
    }

    fn skipped(&self, repo: &Path) -> bool {
        self.skip_under.iter().any(|dir| repo.starts_with(dir))
    }

    /// What's new in `threads`: replies that aren't yours, and threads
    /// resolved somewhere other than the canvas. `by_canvas` holds the
    /// threads the canvas resolved; each leaves it once seen resolved.
    pub(crate) fn comments(
        &mut self,
        threads: &[Thread],
        by_canvas: &mut HashSet<u64>,
    ) -> Vec<Notice> {
        // One line per thread: its newest answer, or that it was resolved.
        let mut answered: Vec<(&Comment, Option<&Comment>)> = Vec::new();
        let mut newest = self.comment;
        let mut resolved = HashSet::new();
        for thread in threads {
            let root = thread.root();
            newest = newest.max(thread.comments.iter().map(|c| c.id).max().unwrap_or(0));
            let mut canvas = false;
            if root.resolved {
                resolved.insert(root.id);
                canvas = by_canvas.remove(&root.id);
            }
            if self.skipped(&root.repo) {
                continue;
            }
            let reply = thread
                .comments
                .iter()
                .rev()
                .find(|c| c.id > self.comment && c.reply_to.is_some() && c.author != YOU);
            let newly_resolved = root.resolved
                && !self.resolved.contains(&root.id)
                && !canvas
                // A thread made since the last look was never seen open.
                && root.id <= self.comment;
            if reply.is_some() || newly_resolved {
                answered.push((root, reply));
            }
        }
        self.comment = newest;
        self.resolved = resolved;
        // One notification per repo, so clicking it opens that repo.
        by_repo(answered, |(root, _)| &*root.repo)
            .into_iter()
            .map(|(repo, answered)| match answered.as_slice() {
                [(root, reply)] => {
                    let place = format!("{}:{}", root.path, root.line);
                    let (title, body) = match reply {
                        Some(reply) => (
                            format!("{} replied on {place}", reply.author),
                            first_line(&reply.body),
                        ),
                        None => (format!("Resolved: {place}"), first_line(&root.body)),
                    };
                    Notice {
                        kind: Kind::Reply,
                        title,
                        body,
                        repos: vec![repo],
                        pull: None,
                    }
                }
                many => Notice {
                    kind: Kind::Reply,
                    title: format!(
                        "{} answers to your comments in {}",
                        many.len(),
                        repo_name(&repo)
                    ),
                    body: listing(
                        many.iter()
                            .map(|(root, _)| format!("{}:{}", root.path, root.line)),
                    ),
                    repos: vec![repo],
                    pull: None,
                },
            })
            .collect()
    }

    /// What's new in `summaries`: ones saved since the last look, one
    /// notification per repo.
    pub(crate) fn summaries(&mut self, summaries: &[Summary]) -> Vec<Notice> {
        let new: Vec<&Summary> = summaries
            .iter()
            .filter(|s| !self.summaries.contains(&summary_key(s)) && !self.skipped(&s.repo))
            .collect();
        let notices = by_repo(new, |s| &*s.repo)
            .into_iter()
            .map(|(repo, new)| {
                let body = match new.as_slice() {
                    [summary] => match summary.body.trim() {
                        "" => match summary.flags.len() {
                            1 => "1 file flagged".to_string(),
                            n => format!("{n} files flagged"),
                        },
                        // A heading's marks only get in the way here.
                        body => first_line(body)
                            .trim_start_matches('#')
                            .trim_start()
                            .to_string(),
                    },
                    // Several ranges in one repo, like two branches.
                    many => listing(many.iter().map(|s| s.range.clone())),
                };
                Notice {
                    kind: Kind::Summary,
                    title: format!("{} has a new summary", repo_name(&repo)),
                    body,
                    repos: vec![repo],
                    pull: None,
                }
            })
            .collect();
        self.summaries = summaries.iter().map(summary_key).collect();
        notices
    }

    /// What's new in the change requests waiting for your review on code
    /// host `host`, one notification each. The first list from a host
    /// only says what's there. Clicking one opens it in the desktop app.
    #[cfg(any(feature = "github", feature = "gitlab"))]
    pub(crate) fn review_requests(
        &mut self,
        host: kopling_hosts::HostKind,
        prs: &[kopling_hosts::home::HomePullRequest],
    ) -> Vec<Notice> {
        let now: HashSet<String> = prs.iter().map(|pr| pr.url.clone()).collect();
        let Some(before) = self.review_requests.insert(host, now) else {
            return Vec::new();
        };
        prs.iter()
            .filter(|pr| !before.contains(&pr.url))
            .map(|pr| Notice {
                kind: Kind::ReviewRequest,
                title: format!("Review asked: {} {}", pr.kind.mark(pr.number), pr.title),
                body: format!("{} by {}", pr.repo, pr.author),
                repos: pr.local.clone().into_iter().collect(),
                pull: Some(crate::desktop::Pull {
                    kind: pr.kind,
                    host: pr.host.clone(),
                    repo: pr.repo.clone(),
                    number: pr.number,
                }),
            })
            .collect()
    }
}

/// `items` by repo, in the order each repo first comes.
fn by_repo<T>(items: Vec<T>, repo: impl Fn(&T) -> &Path) -> Vec<(PathBuf, Vec<T>)> {
    let mut groups: Vec<(PathBuf, Vec<T>)> = Vec::new();
    for item in items {
        let key = repo(&item).to_path_buf();
        match groups.iter_mut().find(|(r, _)| *r == key) {
            Some((_, group)) => group.push(item),
            None => groups.push((key, vec![item])),
        }
    }
    groups
}

/// The repo's folder name.
fn repo_name(repo: &Path) -> String {
    repo.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| repo.display().to_string())
}

/// The first line of `text` with something in it, cut to fit.
fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    match line.char_indices().nth(LINE) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_string(),
    }
}

/// The first few lines, one each, and how many more there are.
fn listing(lines: impl Iterator<Item = String>) -> String {
    let lines: Vec<String> = lines.collect();
    let mut out: Vec<String> = lines.iter().take(LISTED).map(|l| first_line(l)).collect();
    if lines.len() > LISTED {
        out.push(format!("and {} more", lines.len() - LISTED));
    }
    out.join("\n")
}

/// Every thread, and every current summary. Empty when a file can't be
/// read, so a bad file never notifies.
fn read_threads() -> Option<Vec<Thread>> {
    kopling_comments::Store::open()
        .ok()?
        .list(&Filter::default())
        .ok()
}

fn read_summaries() -> Option<Vec<Summary>> {
    kopling_summary::Store::open().ok()?.all().ok()
}

/// Listens to [`crate::watch`] until the server stops, and notifies.
pub(crate) async fn run(state: Arc<AppState>, show: Arc<dyn Show>) {
    let mut changes = state.changes.subscribe();
    let Ok(seen) = tokio::task::spawn_blocking(move || {
        Seen::new(
            &read_threads().unwrap_or_default(),
            &read_summaries().unwrap_or_default(),
        )
    })
    .await
    else {
        return;
    };
    let seen = Arc::new(Mutex::new(seen));
    #[cfg(any(feature = "github", feature = "gitlab"))]
    tokio::spawn(review_requests(state.clone(), seen.clone(), show.clone()));
    let mut shutdown = state.shutdown.clone();
    loop {
        let change = tokio::select! {
            change = changes.recv() => change,
            _ = shutdown.wait_for(|stop| *stop) => return,
        };
        let mut wanted = Wanted::default();
        wanted.note(change);
        if wanted.comments {
            tokio::time::sleep(SETTLE).await;
        }
        loop {
            match changes.try_recv() {
                Ok(change) => wanted.note(Ok(change)),
                Err(broadcast::error::TryRecvError::Lagged(n)) => {
                    wanted.note(Err(broadcast::error::RecvError::Lagged(n)))
                }
                Err(broadcast::error::TryRecvError::Empty) => break,
                Err(broadcast::error::TryRecvError::Closed) => return,
            }
        }
        let Wanted {
            comments,
            summaries,
        } = wanted;
        let seen = seen.clone();
        let show = show.clone();
        let state = state.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let mut seen = lock(&seen);
            let mut notices = Vec::new();
            if comments && let Some(threads) = read_threads() {
                let mut by_canvas = lock(&state.canvas_resolved);
                notices.extend(seen.comments(&threads, &mut by_canvas));
            }
            if summaries && let Some(list) = read_summaries() {
                notices.extend(seen.summaries(&list));
            }
            drop(seen);
            for notice in notices {
                send(&*show, notice);
            }
        })
        .await;
    }
}

/// Which files to read again.
#[derive(Default)]
struct Wanted {
    comments: bool,
    summaries: bool,
}

impl Wanted {
    fn note(&mut self, change: Result<Change, broadcast::error::RecvError>) {
        match change {
            Ok(Change::Comments) => self.comments = true,
            Ok(Change::Summary) => self.summaries = true,
            Ok(Change::Settings | Change::Agents) | Err(broadcast::error::RecvError::Closed) => {}
            // Some were missed: read both.
            Err(broadcast::error::RecvError::Lagged(_)) => {
                self.comments = true;
                self.summaries = true;
            }
        }
    }
}

/// How often to ask the code hosts for review requests, in minutes, unless the
/// settings say: `notifications.review_request_minutes`. Slow, for its
/// rate limits.
pub(crate) const REVIEW_MINUTES: u64 = 5;

/// How often to ask the code hosts for review requests. 0 can't be set; it would
/// ask without a pause.
#[cfg_attr(not(any(feature = "github", feature = "gitlab")), allow(dead_code))]
fn review_interval(setting: Option<&Notifications>) -> Duration {
    let minutes = match setting {
        Some(Notifications::Each(each)) => each.review_request_minutes,
        _ => None,
    };
    Duration::from_secs(60 * minutes.filter(|m| *m > 0).unwrap_or(REVIEW_MINUTES))
}

/// Asks each code host for the change requests waiting for your review,
/// now and then, until the server stops. Quiet for a host whose CLI is
/// missing or logged out.
#[cfg(any(feature = "github", feature = "gitlab"))]
async fn review_requests(state: Arc<AppState>, seen: Arc<Mutex<Seen>>, show: Arc<dyn Show>) {
    let mut shutdown = state.shutdown.clone();
    // A changed interval counts at once, not after the old one ran out.
    let mut changes = state.changes.subscribe();
    let mut last: Option<std::time::Instant> = None;
    loop {
        let setting = settings::read().notifications;
        let interval = review_interval(setting.as_ref());
        if let Some(last) = last
            && last.elapsed() < interval
        {
            let closed = tokio::select! {
                _ = tokio::time::sleep(interval.saturating_sub(last.elapsed())) => false,
                change = changes.recv() => {
                    matches!(change, Err(broadcast::error::RecvError::Closed))
                }
                _ = shutdown.wait_for(|stop| *stop) => return,
            };
            if closed {
                // No more changes: wait out this interval.
                tokio::time::sleep(interval.saturating_sub(last.elapsed())).await;
            }
            continue;
        }
        last = Some(std::time::Instant::now());
        let off = !wanted(setting.as_ref(), Kind::ReviewRequest)
            || std::env::var_os("KOPLING_NO_NOTIFY").is_some();
        if !off {
            let seen = seen.clone();
            let show = show.clone();
            let state = state.clone();
            let _ = tokio::task::spawn_blocking(move || {
                for (host, prs) in crate::api::review_requested() {
                    let Ok(prs) = prs else {
                        continue;
                    };
                    let notices = lock(&seen).review_requests(host, &prs);
                    for notice in notices {
                        // A tab shows it already: you know.
                        if notice.pull.as_ref().is_some_and(|p| state.desktop.shows(p)) {
                            continue;
                        }
                        send(&*show, notice);
                    }
                }
            })
            .await;
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Shows notifications. On macOS the desktop app shows them: a click
/// only comes back to a real app, which the server isn't. With no app
/// running there, none show. Elsewhere the server shows them with the
/// system's own, D-Bus on Linux, and a click shows the repo in the app,
/// starting it when it isn't running. There the app hears of each one
/// too, for the list under its bell.
pub(crate) struct System {
    pub(crate) state: Arc<AppState>,
}

impl Show for System {
    #[cfg(target_os = "macos")]
    fn show(&self, notice: Notice) {
        if !self.state.desktop.notify(&notice) {
            kopling_log::debug!("no desktop app runs, so no notification: {}", notice.title);
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn show(&self, notice: Notice) {
        self.state.desktop.notify(&notice);
        let mut notification = notify_rust::Notification::new();
        notification
            .appname("kopling")
            .summary(&notice.title)
            .body(&notice.body);
        #[cfg(unix)]
        {
            if notice.repos.is_empty() && notice.pull.is_none() {
                let _ = notification.show();
                return;
            }
            notification.action("default", "Open");
            let Ok(handle) = notification.show() else {
                return;
            };
            let state = self.state.clone();
            std::thread::spawn(move || {
                handle.wait_for_action(|action| {
                    if action == "default" {
                        click(&state, &notice);
                    }
                })
            });
        }
        #[cfg(not(unix))]
        {
            let _ = notification.show();
        }
    }
}

/// A click: the pull request, or the repo's tab, in the desktop app when
/// it runs. Else it starts the app on the repos, with `kopling app`.
#[cfg(all(unix, not(target_os = "macos")))]
fn click(state: &AppState, notice: &Notice) {
    if let Some(pull) = &notice.pull
        && state
            .desktop
            .open_pull(notice.repos.first().cloned(), pull.clone())
    {
        return;
    }
    if !notice.repos.is_empty() && state.desktop.send(Some(notice.repos.clone())) {
        return;
    }
    let _ = start_app(&notice.repos);
}

/// Starts the desktop app on `repos`, through the `kopling` that runs
/// this server.
#[cfg(all(unix, not(target_os = "macos")))]
fn start_app(repos: &[PathBuf]) -> std::io::Result<()> {
    std::process::Command::new(std::env::current_exe()?)
        .arg("app")
        .args(repos)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use kopling_git::comments::CommentSide;

    use super::*;
    use crate::settings::EachNotification;

    const REPO: &str = "/home/me/app";

    fn comment(id: u64, reply_to: Option<u64>, author: &str, body: &str) -> Comment {
        Comment {
            id,
            reply_to,
            repo: PathBuf::from(REPO),
            remote: None,
            range: "uncommitted changes".into(),
            head: None,
            path: "src/main.rs".into(),
            line: 12,
            side: CommentSide::New,
            context: Vec::new(),
            body: body.into(),
            author: author.into(),
            created_at: "2026-11-11T12:00:00Z".into(),
            read: false,
            resolved: false,
            scope: Default::default(),
            sent_to: None,
        }
    }

    fn thread(comments: Vec<Comment>) -> Thread {
        Thread { comments }
    }

    fn summary(repo: &str, at: &str, body: &str) -> Summary {
        Summary {
            repo: PathBuf::from(repo),
            range: "uncommitted changes".into(),
            diff: String::new(),
            head: None,
            author: "agent".into(),
            created_at: at.into(),
            body: body.into(),
            flags: Vec::new(),
            steps: Vec::new(),
        }
    }

    /// The only notice in `notices`.
    fn one(mut notices: Vec<Notice>) -> Notice {
        assert_eq!(notices.len(), 1, "{notices:?}");
        notices.pop().unwrap()
    }

    fn seen(threads: &[Thread], summaries: &[Summary]) -> Seen {
        let mut seen = Seen::new(threads, summaries);
        seen.skip_under = vec![PathBuf::from("/tmp/tutorial")];
        seen
    }

    #[test]
    fn what_is_there_at_start_never_notifies() {
        let threads = [thread(vec![
            comment(1, None, YOU, "why?"),
            comment(2, Some(1), "agent", "because"),
        ])];
        let summaries = [summary(REPO, "2026-11-11T12:00:00Z", "Done")];
        let mut seen = seen(&threads, &summaries);
        assert!(seen.comments(&threads, &mut HashSet::new()).is_empty());
        assert!(seen.summaries(&summaries).is_empty());
    }

    #[test]
    fn an_agent_reply_notifies_and_yours_does_not() {
        let mut threads = vec![thread(vec![comment(1, None, YOU, "why?")])];
        let mut seen = seen(&threads, &[]);
        threads[0]
            .comments
            .push(comment(2, Some(1), YOU, "also this"));
        assert!(seen.comments(&threads, &mut HashSet::new()).is_empty());
        threads[0]
            .comments
            .push(comment(3, Some(1), "agent", "Because of the cache.\nMore."));
        let notice = one(seen.comments(&threads, &mut HashSet::new()));
        assert_eq!(notice.kind, Kind::Reply);
        assert_eq!(notice.title, "agent replied on src/main.rs:12");
        assert_eq!(notice.body, "Because of the cache.");
        assert_eq!(notice.repos, [PathBuf::from("/home/me/app")]);
        assert!(seen.comments(&threads, &mut HashSet::new()).is_empty());
    }

    #[test]
    fn a_resolve_notifies_unless_the_canvas_did_it() {
        let mut threads = vec![
            thread(vec![comment(1, None, YOU, "fix this")]),
            thread(vec![comment(2, None, YOU, "and this")]),
        ];
        let mut seen = seen(&threads, &[]);
        threads[0].comments[0].resolved = true;
        threads[1].comments[0].resolved = true;
        let notice = one(seen.comments(&threads, &mut HashSet::from([2])));
        assert_eq!(notice.title, "Resolved: src/main.rs:12");
        assert_eq!(notice.body, "fix this");
    }

    #[test]
    fn a_reply_and_resolve_together_make_one_line() {
        let mut threads = vec![thread(vec![comment(1, None, YOU, "fix this")])];
        let mut seen = seen(&threads, &[]);
        threads[0].comments[0].resolved = true;
        threads[0]
            .comments
            .push(comment(2, Some(1), "agent", "Fixed."));
        let notice = one(seen.comments(&threads, &mut HashSet::new()));
        assert_eq!(notice.title, "agent replied on src/main.rs:12");
    }

    #[test]
    fn several_answers_make_one_notification() {
        let mut threads: Vec<Thread> = (1..=5)
            .map(|id| thread(vec![comment(id, None, YOU, "?")]))
            .collect();
        let mut seen = seen(&threads, &[]);
        for (i, t) in threads.iter_mut().enumerate() {
            t.comments
                .push(comment(10 + i as u64, Some(i as u64 + 1), "agent", "ok"));
        }
        let notice = one(seen.comments(&threads, &mut HashSet::new()));
        assert_eq!(notice.title, "5 answers to your comments in app");
        assert_eq!(notice.body.lines().count(), 4);
        assert!(notice.body.ends_with("and 2 more"), "{}", notice.body);
        assert_eq!(notice.repos, [PathBuf::from("/home/me/app")]);
    }

    #[test]
    fn the_tutorial_never_notifies() {
        let mut threads = vec![thread(vec![comment(1, None, YOU, "?")])];
        threads[0].comments[0].repo = PathBuf::from("/tmp/tutorial/demo");
        let mut seen = seen(&threads, &[]);
        let mut reply = comment(2, Some(1), "agent", "ok");
        reply.repo = threads[0].comments[0].repo.clone();
        threads[0].comments.push(reply);
        assert!(seen.comments(&threads, &mut HashSet::new()).is_empty());
        let summaries = [summary("/tmp/tutorial/demo", "2026-11-11T12:00:00Z", "x")];
        assert!(seen.summaries(&summaries).is_empty());
    }

    #[test]
    fn a_new_summary_says_the_change_is_ready() {
        let old = summary(REPO, "2026-11-11T12:00:00Z", "Old");
        let mut seen = seen(&[], std::slice::from_ref(&old));
        let new = summary(REPO, "2026-11-11T12:05:00Z", "## Adds a cache\n\nMore.");
        let notice = one(seen.summaries(std::slice::from_ref(&new)));
        assert_eq!(notice.kind, Kind::Summary);
        assert_eq!(notice.title, "app has a new summary");
        assert_eq!(notice.body, "Adds a cache");
        assert!(seen.summaries(&[new]).is_empty());
    }

    #[test]
    fn flags_alone_say_how_many() {
        let mut seen = seen(&[], &[]);
        let mut new = summary(REPO, "2026-11-11T12:00:00Z", "");
        new.flags = vec![
            kopling_summary::Flag {
                path: "a.rs".into(),
                line: None,
                reason: "check".into(),
                level: kopling_summary::Level::Must,
            };
            2
        ];
        assert_eq!(one(seen.summaries(&[new])).body, "2 files flagged");
    }

    #[test]
    fn each_repo_gets_its_own_notification() {
        let mut seen = seen(&[], &[]);
        let list = [
            summary(REPO, "2026-11-11T12:00:00Z", "a"),
            summary("/home/me/api", "2026-11-11T12:00:00Z", "b"),
        ];
        let notices = seen.summaries(&list);
        let titles: Vec<_> = notices.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, ["app has a new summary", "api has a new summary"]);
        assert_eq!(notices[1].repos, [PathBuf::from("/home/me/api")]);
    }

    #[test]
    fn answers_in_two_repos_come_apart() {
        let mut threads = vec![
            thread(vec![comment(1, None, YOU, "?")]),
            thread(vec![comment(2, None, YOU, "?")]),
        ];
        threads[1].comments[0].repo = PathBuf::from("/home/me/api");
        let mut seen = seen(&threads, &[]);
        threads[0].comments.push(comment(3, Some(1), "agent", "ok"));
        let mut reply = comment(4, Some(2), "agent", "ok");
        reply.repo = PathBuf::from("/home/me/api");
        threads[1].comments.push(reply);
        let notices = seen.comments(&threads, &mut HashSet::new());
        let repos: Vec<_> = notices.iter().map(|n| n.repos.clone()).collect();
        assert_eq!(
            repos,
            [
                [PathBuf::from("/home/me/app")],
                [PathBuf::from("/home/me/api")]
            ]
        );
    }

    #[cfg(any(feature = "github", feature = "gitlab"))]
    fn request(kind: kopling_hosts::HostKind, number: u64) -> kopling_hosts::home::HomePullRequest {
        let url = match kind {
            kopling_hosts::HostKind::GitHub => format!("https://github.com/me/app/pull/{number}"),
            kopling_hosts::HostKind::GitLab => {
                format!("https://gitlab.com/me/app/-/merge_requests/{number}")
            }
        };
        kopling_hosts::home::HomePullRequest {
            kind,
            host: match kind {
                kopling_hosts::HostKind::GitHub => "github.com".into(),
                kopling_hosts::HostKind::GitLab => "gitlab.com".into(),
            },
            repo: "me/app".into(),
            number,
            title: "Fix the thing".into(),
            author: "sam".into(),
            bot: false,
            draft: false,
            head: String::new(),
            url,
            created_at: String::new(),
            updated_at: String::new(),
            reviews: Vec::new(),
            checks: kopling_hosts::Checks::None,
            local: None,
        }
    }

    #[cfg(any(feature = "github", feature = "gitlab"))]
    #[test]
    fn a_new_review_request_notifies_after_the_first_look() {
        use kopling_hosts::HostKind::GitHub;
        let pr = |n| request(GitHub, n);
        let mut seen = seen(&[], &[]);
        assert!(seen.review_requests(GitHub, &[pr(1)]).is_empty());
        assert!(seen.review_requests(GitHub, &[pr(1)]).is_empty());
        let notice = one(seen.review_requests(GitHub, &[pr(1), pr(42)]));
        assert_eq!(notice.kind, Kind::ReviewRequest);
        assert_eq!(notice.title, "Review asked: #42 Fix the thing");
        assert_eq!(notice.body, "me/app by sam");
        // Not on this computer: the app can clone it and open the pull
        // request.
        assert!(notice.repos.is_empty());
        assert_eq!(
            notice.pull,
            Some(crate::desktop::Pull {
                kind: GitHub,
                host: "github.com".into(),
                repo: "me/app".into(),
                number: 42,
            })
        );
        let mut cloned = pr(43);
        cloned.local = Some(PathBuf::from(REPO));
        let notice = one(seen.review_requests(GitHub, &[pr(1), pr(42), cloned]));
        assert_eq!(notice.repos, [PathBuf::from(REPO)]);
        assert_eq!(notice.pull.map(|p| p.number), Some(43));
    }

    #[cfg(any(feature = "github", feature = "gitlab"))]
    #[test]
    fn each_host_has_its_own_first_look() {
        use kopling_hosts::HostKind::{GitHub, GitLab};
        let mut seen = seen(&[], &[]);
        assert!(
            seen.review_requests(GitHub, &[request(GitHub, 1)])
                .is_empty()
        );
        // GitLab's first list only says what's there, too.
        assert!(
            seen.review_requests(GitLab, &[request(GitLab, 7)])
                .is_empty()
        );
        let notice = one(seen.review_requests(GitLab, &[request(GitLab, 7), request(GitLab, 8)]));
        assert_eq!(notice.title, "Review asked: !8 Fix the thing");
        assert_eq!(notice.pull.map(|p| p.kind), Some(GitLab));
        // GitHub's list stays as it was: GitLab's doesn't touch it.
        assert!(
            seen.review_requests(GitHub, &[request(GitHub, 1)])
                .is_empty()
        );
    }

    #[test]
    fn settings_turn_kinds_on_and_off() {
        // Left out: only review requests.
        assert!(!wanted(None, Kind::Reply));
        assert!(!wanted(None, Kind::Summary));
        assert!(wanted(None, Kind::ReviewRequest));
        assert!(!wanted(
            Some(&Notifications::All(false)),
            Kind::ReviewRequest
        ));
        assert!(wanted(Some(&Notifications::All(true)), Kind::Summary));
        let each = Notifications::Each(EachNotification {
            reply: Some(true),
            review_request: Some(false),
            ..Default::default()
        });
        assert!(wanted(Some(&each), Kind::Reply));
        // Ones left out take their default.
        assert!(!wanted(Some(&each), Kind::Summary));
        assert!(!wanted(Some(&each), Kind::ReviewRequest));
    }

    #[test]
    fn review_requests_are_checked_as_often_as_the_settings_say() {
        let five = Duration::from_secs(5 * 60);
        assert_eq!(review_interval(None), five);
        assert_eq!(review_interval(Some(&Notifications::All(true))), five);
        let each = |minutes| {
            Notifications::Each(EachNotification {
                review_request_minutes: Some(minutes),
                ..Default::default()
            })
        };
        assert_eq!(
            review_interval(Some(&each(15))),
            Duration::from_secs(15 * 60)
        );
        assert_eq!(review_interval(Some(&each(0))), five);
    }

    #[test]
    fn the_settings_file_reads_both_forms() {
        let all: Notifications = serde_json::from_str("false").unwrap();
        assert_eq!(all, Notifications::All(false));
        let each: Notifications = serde_json::from_str(r#"{"reply": false}"#).unwrap();
        assert_eq!(
            each,
            Notifications::Each(EachNotification {
                reply: Some(false),
                ..Default::default()
            })
        );
        assert!(serde_json::from_str::<Notifications>(r#"{"replies": false}"#).is_err());
    }

    #[test]
    fn long_lines_are_cut() {
        let long = "x".repeat(150);
        assert_eq!(first_line(&long).chars().count(), LINE + 1);
        assert_eq!(first_line("\n\n  hi  \nthere"), "hi");
    }
}
