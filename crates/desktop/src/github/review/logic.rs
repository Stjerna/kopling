//! What a pull request on the canvas says and picks, with no GPUI: which
//! pull requests can be reviewed, the emoji a comment takes, the comments
//! loaded and posted, the review dialog's buttons, and the range
//! drawer's filter.

use super::super::data::{RepoPull, ReviewInfo, ReviewVerdict};
use super::super::logic::host_of;
use crate::comments::data::{Comment, Place, Reaction, ReactionKind};
use crate::comments::place::{PanelThread, threads};
use crate::graph::DiffRange;
use crate::hosts::HostKind;

/// How often the Review button asks GitHub for new reviews, in seconds.
pub const REVIEWS_REFRESH_SECS: u64 = 120;

/// A pull request on the canvas that can be reviewed: opened from a list,
/// on a host the user is logged in to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// Its repo's index in the tab.
    pub index: usize,
    /// The repo, as the tab opened it.
    pub repo: String,
    /// The code host it's on.
    pub host: HostKind,
    pub number: u64,
    /// The repo's folder name, like `app`.
    pub name: String,
    /// Its repo's color on a canvas of several repos, else `None`.
    pub color: Option<usize>,
    /// Who `gh` is logged in as on its host, to say "you".
    pub viewer: String,
}

impl Target {
    /// Its key in the maps of reviews and comments: `repo#7`.
    pub fn key(&self) -> String {
        format!("{}#{}", self.repo, self.number)
    }
}

/// A repo on the canvas, as [`targets`] needs it.
pub struct RepoOn<'a> {
    pub repo: &'a str,
    pub name: &'a str,
    pub range: Option<&'a DiffRange>,
    /// The main remote's page on the web.
    pub web_url: Option<&'a str>,
}

/// The change requests on the canvas that can be reviewed. `login` gives
/// who is logged in on a code host's server, like `github.com`, if anyone. `colors` is how many repo
/// colors there are.
pub fn targets(
    repos: &[RepoOn],
    login: impl Fn(HostKind, &str) -> Option<String>,
    colors: usize,
) -> Vec<Target> {
    let several = repos.len() > 1;
    repos
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let (host, number) = r.range?.change_request()?;
            let viewer = login(host, host_of(r.web_url?)?)?;
            Some(Target {
                index: i,
                repo: r.repo.to_string(),
                host,
                number,
                name: r.name.to_string(),
                color: several.then_some(i % colors.max(1)),
                viewer,
            })
        })
        .collect()
}

/// Each reaction's emoji and name, in the order they show.
pub const REACTIONS: [(ReactionKind, &str, &str); 8] = [
    (ReactionKind::ThumbsUp, "👍", "Thumbs up"),
    (ReactionKind::ThumbsDown, "👎", "Thumbs down"),
    (ReactionKind::Laugh, "😄", "Laugh"),
    (ReactionKind::Hooray, "🎉", "Hooray"),
    (ReactionKind::Confused, "😕", "Confused"),
    (ReactionKind::Heart, "❤️", "Heart"),
    (ReactionKind::Rocket, "🚀", "Rocket"),
    (ReactionKind::Eyes, "👀", "Eyes"),
];

/// A reaction's emoji and name.
pub fn reaction(kind: ReactionKind) -> (&'static str, &'static str) {
    let (_, emoji, name) = REACTIONS
        .iter()
        .find(|(k, _, _)| *k == kind)
        .expect("every kind is listed");
    (emoji, name)
}

fn order(kind: ReactionKind) -> usize {
    REACTIONS
        .iter()
        .position(|(k, _, _)| *k == kind)
        .unwrap_or(0)
}

/// `comment` with the user's `kind` reaction added, or taken back when
/// `on` is false. `None` when it is so already.
pub fn with_reaction(comment: &Comment, kind: ReactionKind, on: bool) -> Option<Comment> {
    let now = comment.reactions.iter().find(|r| r.kind == kind);
    if now.is_some_and(|r| r.mine) == on {
        return None;
    }
    let count = now.map_or(0, |r| r.count) as i64 + if on { 1 } else { -1 };
    let mut reactions: Vec<Reaction> = comment
        .reactions
        .iter()
        .filter(|r| r.kind != kind)
        .cloned()
        .collect();
    if count > 0 {
        reactions.push(Reaction {
            kind,
            count: count as u32,
            mine: on,
        });
    }
    reactions.sort_by_key(|r| order(r.kind));
    Some(Comment {
        reactions,
        ..comment.clone()
    })
}

/// The comments a load brought, with the ones posted here since it
/// started that it doesn't have yet: they don't blink out until the next
/// load.
pub fn merge(loaded: Vec<Comment>, posted_since: &[Comment]) -> Vec<Comment> {
    let mut all = loaded;
    for p in posted_since {
        if !all.iter().any(|c| c.id == p.id) {
            all.push(p.clone());
        }
    }
    all
}

/// `list` with `comment` at the end, unless a load brought it already.
pub fn add(list: &mut Vec<Comment>, comment: Comment) {
    if !list.iter().any(|c| c.id == comment.id) {
        list.push(comment);
    }
}

/// The threads on every pull request, for the Comments panel.
pub fn panel_threads<'a>(
    by_target: impl IntoIterator<Item = (&'a Target, &'a [Comment])>,
) -> Vec<PanelThread> {
    by_target
        .into_iter()
        .flat_map(|(t, comments)| {
            threads(comments)
                .into_iter()
                .map(move |thread| PanelThread {
                    place: Place::Host(t.host).name(),
                    repo: t.repo.clone(),
                    resolved: thread[0].resolved,
                    comments: thread.into_iter().cloned().collect(),
                    range: None,
                })
        })
        .collect()
}

/// One of the review dialog's buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub verdict: ReviewVerdict,
    /// Its words, or what it says while sending.
    pub label: &'static str,
    pub on: bool,
    /// Its note, or why it is off.
    pub title: String,
}

/// The review dialog's buttons, in order: Comment, Request changes,
/// Approve. GitLab has no Request changes. `empty` says no comment is
/// written; `sending` is the one being sent.
pub fn buttons(
    host: HostKind,
    info: &ReviewInfo,
    empty: bool,
    sending: Option<ReviewVerdict>,
) -> Vec<Button> {
    let busy = sending.is_some();
    let why = (info.state != "OPEN").then(|| {
        format!(
            "{} is {}",
            host.mark(info.number),
            info.state.to_lowercase()
        )
    });
    let own = mine(info).then(|| match host {
        HostKind::GitHub => {
            "GitHub does not let you approve or block your own pull request".to_string()
        }
        HostKind::GitLab => "You can't approve your own merge request".to_string(),
    });
    let button = |verdict,
                  label,
                  sending_label,
                  blocked: Option<&String>,
                  empty_why: Option<&str>,
                  title: &str| {
        let off = blocked.cloned().or_else(|| empty_why.map(String::from));
        Button {
            verdict,
            label: if sending == Some(verdict) {
                sending_label
            } else {
                label
            },
            on: !busy && off.is_none(),
            title: off.unwrap_or_else(|| title.to_string()),
        }
    };
    let all = [
        button(
            ReviewVerdict::Comment,
            "Comment",
            "Commenting…",
            why.as_ref(),
            empty.then_some("Write a comment first"),
            "Comment without approving or blocking",
        ),
        button(
            ReviewVerdict::RequestChanges,
            "Request changes",
            "Sending…",
            why.as_ref().or(own.as_ref()),
            empty.then_some("Say what should change first"),
            "Block merging until it changes",
        ),
        button(
            ReviewVerdict::Approve,
            "Approve",
            "Approving…",
            why.as_ref().or(own.as_ref()),
            None,
            "Approve the commits you have seen",
        ),
    ];
    all.into_iter()
        .filter(|b| host == HostKind::GitHub || b.verdict != ReviewVerdict::RequestChanges)
        .collect()
}

/// The pull request is the viewer's own: they can only comment.
pub fn mine(info: &ReviewInfo) -> bool {
    !info.viewer.is_empty() && info.viewer == info.author
}

/// What the review dialog warns of: it is closed, or new commits came.
pub fn warning(host: HostKind, info: &ReviewInfo) -> Option<String> {
    if info.state != "OPEN" {
        return Some(format!(
            "This {} is {}.",
            host.request(),
            info.state.to_lowercase()
        ));
    }
    (!info.up_to_date).then(|| {
        "New commits were pushed since you opened it. Your review only covers what you have \
         seen. The new commits show on the canvas within a minute. Or open it \
         again from the list."
            .to_string()
    })
}

/// The mark after a pull request's reviews: its state when it isn't
/// open, or "new commits" when commits were pushed since it was opened.
/// With its note.
pub fn state_mark(info: &ReviewInfo) -> Option<(String, Option<&'static str>)> {
    if info.state != "OPEN" {
        return Some((info.state.to_lowercase(), None));
    }
    (!info.up_to_date).then(|| {
        (
            "new commits".to_string(),
            Some("Commits were pushed since you opened it"),
        )
    })
}

/// The repo's pull requests with every word in their number, title,
/// author or branches.
pub fn filter_pulls<'a>(list: &'a [RepoPull], query: &str) -> Vec<&'a RepoPull> {
    let words = super::super::logic::words(query);
    list.iter()
        .filter(|pr| {
            let text = format!(
                "#{0} !{0} {1} {2} {3} {4}",
                pr.number, pr.title, pr.author, pr.head, pr.base
            )
            .to_lowercase();
            words.iter().all(|w| text.contains(w.as_str()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::data::CommentSide;
    use crate::github::data::Checks;
    use crate::github::data::{Review, Verdict};

    fn comment(id: u64, reactions: Vec<Reaction>) -> Comment {
        Comment {
            id,
            reply_to: None,
            range: String::new(),
            path: "a.ts".into(),
            line: 1,
            side: CommentSide::New,
            body: "Why?".into(),
            author: "them".into(),
            created_at: "2026-10-27T10:00:00Z".into(),
            resolved: false,
            url: "u".into(),
            reactions,
            scope: Default::default(),
            sent_to: None,
            place: Place::Host(HostKind::GitHub),
        }
    }

    fn r(kind: ReactionKind, count: u32, mine: bool) -> Reaction {
        Reaction { kind, count, mine }
    }

    // reactions.test.ts

    #[test]
    fn adds_the_users_reaction_in_githubs_order() {
        let c = comment(1, vec![r(ReactionKind::Heart, 1, false)]);
        assert_eq!(
            with_reaction(&c, ReactionKind::ThumbsUp, true)
                .unwrap()
                .reactions,
            [
                r(ReactionKind::ThumbsUp, 1, true),
                r(ReactionKind::Heart, 1, false)
            ]
        );
        assert_eq!(
            with_reaction(&c, ReactionKind::Heart, true)
                .unwrap()
                .reactions,
            [r(ReactionKind::Heart, 2, true)]
        );
    }

    #[test]
    fn takes_it_back_and_drops_an_emoji_nobody_uses() {
        let c = comment(1, vec![r(ReactionKind::Heart, 1, false)]);
        let mine = with_reaction(&c, ReactionKind::Rocket, true).unwrap();
        assert_eq!(
            with_reaction(&mine, ReactionKind::Rocket, false)
                .unwrap()
                .reactions,
            c.reactions
        );
    }

    #[test]
    fn leaves_a_reaction_that_is_already_so() {
        let c = comment(1, vec![r(ReactionKind::Heart, 1, false)]);
        assert_eq!(with_reaction(&c, ReactionKind::Heart, false), None);
    }

    // Which pull requests can be reviewed.

    fn pr(n: u64) -> DiffRange {
        DiffRange::Refs {
            from: "abc".into(),
            to: format!("refs/kopling/pr/{n}"),
        }
    }

    #[test]
    fn reviews_pull_requests_on_hosts_with_a_login() {
        let (seven, three) = (pr(7), pr(3));
        let uncommitted = DiffRange::Uncommitted;
        let repos = [
            RepoOn {
                repo: "/a",
                name: "a",
                range: Some(&seven),
                web_url: Some("https://ghe.example.com/me/a"),
            },
            RepoOn {
                repo: "/b",
                name: "b",
                range: Some(&uncommitted),
                web_url: Some("https://ghe.example.com/me/b"),
            },
            RepoOn {
                repo: "/c",
                name: "c",
                range: Some(&three),
                web_url: Some("https://github.com/me/c"),
            },
        ];
        let login = |_: HostKind, host: &str| (host == "ghe.example.com").then(|| "me".to_string());
        let got = targets(&repos, login, 6);
        assert_eq!(got.len(), 1);
        assert_eq!(
            (got[0].index, got[0].number, got[0].color, got[0].key()),
            (0, 7, Some(0), "/a#7".to_string())
        );
        // One repo has no color.
        let one = targets(&repos[..1], |_, _| Some("me".into()), 6);
        assert_eq!(one[0].color, None);
        assert_eq!(one[0].viewer, "me");
    }

    // usePostedComments.ts

    #[test]
    fn a_load_keeps_what_was_posted_since_it_started() {
        let loaded = vec![comment(1, vec![])];
        let since = [comment(1, vec![]), comment(2, vec![])];
        let ids: Vec<u64> = merge(loaded, &since).iter().map(|c| c.id).collect();
        assert_eq!(ids, [1, 2]);
        let mut list = vec![comment(1, vec![])];
        add(&mut list, comment(1, vec![]));
        add(&mut list, comment(3, vec![]));
        assert_eq!(list.iter().map(|c| c.id).collect::<Vec<_>>(), [1, 3]);
    }

    #[test]
    fn panel_threads_are_githubs_and_on_the_range_shown() {
        let t = targets(
            &[RepoOn {
                repo: "/a",
                name: "a",
                range: Some(&pr(7)),
                web_url: Some("https://github.com/me/a"),
            }],
            |_, _| Some("me".into()),
            6,
        );
        let mut root = comment(1, vec![]);
        root.resolved = true;
        let mut answer = comment(2, vec![]);
        answer.reply_to = Some(1);
        let comments = vec![root, answer, comment(3, vec![])];
        let threads = panel_threads([(&t[0], comments.as_slice())]);
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0].place, "GitHub");
        assert_eq!(threads[0].comments.len(), 2);
        assert!(threads[0].resolved);
        assert!(!threads[1].resolved);
        assert_eq!(threads[0].range, None);
    }

    // The review dialog.

    fn info(state: &str, viewer: &str, up_to_date: bool) -> ReviewInfo {
        ReviewInfo {
            number: 7,
            title: "Fix".into(),
            url: "u".into(),
            author: "ann".into(),
            head: "fix".into(),
            base: "main".into(),
            state: state.into(),
            draft: false,
            viewer: viewer.into(),
            up_to_date,
            reviews: vec![Review {
                author: "bob".into(),
                state: Verdict::Approved,
                outdated: false,
            }],
            checks: Checks::None,
            body: String::new(),
        }
    }

    fn ons(b: &[Button]) -> Vec<bool> {
        b.iter().map(|b| b.on).collect()
    }

    #[test]
    fn approve_needs_no_comment_but_the_others_do() {
        let i = info("OPEN", "me", true);
        let empty = buttons(HostKind::GitHub, &i, true, None);
        assert_eq!(ons(&empty), [false, false, true]);
        assert_eq!(empty[0].title, "Write a comment first");
        assert_eq!(empty[1].title, "Say what should change first");
        assert_eq!(
            ons(&buttons(HostKind::GitHub, &i, false, None)),
            [true, true, true]
        );
    }

    #[test]
    fn your_own_pull_request_takes_only_comments() {
        let i = info("OPEN", "ann", true);
        assert!(mine(&i));
        let b = buttons(HostKind::GitHub, &i, false, None);
        assert_eq!(ons(&b), [true, false, false]);
        assert_eq!(
            b[2].title,
            "GitHub does not let you approve or block your own pull request"
        );
    }

    #[test]
    fn a_closed_pull_request_takes_no_review() {
        let i = info("MERGED", "me", true);
        let b = buttons(HostKind::GitHub, &i, false, None);
        assert_eq!(ons(&b), [false, false, false]);
        assert_eq!(b[0].title, "#7 is merged");
        assert_eq!(
            warning(HostKind::GitHub, &i).as_deref(),
            Some("This pull request is merged.")
        );
        assert_eq!(state_mark(&i).unwrap().0, "merged");
    }

    #[test]
    fn sending_turns_every_button_off_and_says_so() {
        let i = info("OPEN", "me", true);
        let b = buttons(HostKind::GitHub, &i, false, Some(ReviewVerdict::Approve));
        assert_eq!(ons(&b), [false, false, false]);
        assert_eq!(b[2].label, "Approving…");
        assert_eq!(b[0].label, "Comment");
    }

    #[test]
    fn gitlab_has_no_request_changes() {
        let i = info("OPEN", "me", true);
        let b = buttons(HostKind::GitLab, &i, false, None);
        let verdicts: Vec<_> = b.iter().map(|b| b.verdict).collect();
        assert_eq!(verdicts, [ReviewVerdict::Comment, ReviewVerdict::Approve]);
        let merged = info("MERGED", "me", true);
        assert_eq!(
            warning(HostKind::GitLab, &merged).as_deref(),
            Some("This merge request is merged.")
        );
        assert_eq!(
            buttons(HostKind::GitLab, &merged, false, None)[0].title,
            "!7 is merged"
        );
    }

    #[test]
    fn new_commits_warn_and_mark() {
        let i = info("OPEN", "me", false);
        assert!(
            warning(HostKind::GitHub, &i)
                .unwrap()
                .starts_with("New commits were pushed")
        );
        assert_eq!(state_mark(&i).unwrap().0, "new commits");
        assert_eq!(state_mark(&info("OPEN", "me", true)), None);
    }

    // The range drawer's pull requests.

    #[test]
    fn filters_the_repos_pull_requests_by_branch_too() {
        let pull = |number, title: &str, head: &str| RepoPull {
            number,
            title: title.into(),
            author: "ann".into(),
            head: head.into(),
            base: "main".into(),
            draft: false,
            url: "u".into(),
            updated_at: String::new(),
            reviews: vec![],
            checks: Checks::None,
        };
        let list = [pull(7, "Fix login", "fix"), pull(3, "Home page", "home")];
        let numbers =
            |q: &str| -> Vec<u64> { filter_pulls(&list, q).iter().map(|p| p.number).collect() };
        assert_eq!(numbers(""), [7, 3]);
        assert_eq!(numbers("HOME"), [3]);
        assert_eq!(numbers("#7"), [7]);
        assert_eq!(numbers("ann main fix"), [7]);
        assert!(numbers("nope").is_empty());
    }
}
