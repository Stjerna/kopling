//! What the GitHub parts say and pick, with no GPUI: the home lists'
//! filter, the review marks, the host to log in to, and pull request
//! ranges.

use super::data::{Author, PullRequest, PullRequestFilters, Repo, Review, Verdict};
use crate::graph::DiffRange;

/// The host GitHub.com logins go to.
pub const DEFAULT_HOST: &str = "github.com";

/// The typed words, lowercase.
pub fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

fn matches(text: &str, words: &[String]) -> bool {
    let lower = text.to_lowercase();
    words.iter().all(|w| lower.contains(w.as_str()))
}

/// Pull requests with every word in their number, title, repo or author.
pub fn filter_pull_requests<'a>(list: &'a [PullRequest], query: &str) -> Vec<&'a PullRequest> {
    let ws = words(query);
    list.iter()
        .filter(|pr| {
            ws.is_empty()
                || matches(
                    &format!("#{} {} {} {}", pr.number, pr.title, pr.repo, pr.author),
                    &ws,
                )
        })
        .collect()
}

/// Repos with every word in their name or description.
pub fn filter_repos<'a>(list: &'a [Repo], query: &str) -> Vec<&'a Repo> {
    let ws = words(query);
    list.iter()
        .filter(|r| {
            ws.is_empty()
                || matches(
                    &format!("{} {}", r.repo, r.description.as_deref().unwrap_or("")),
                    &ws,
                )
        })
        .collect()
}

/// A review mark's kind, for its colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// Someone asked for changes: red.
    Changes,
    /// Approved: green.
    Approved,
    /// Approved older commits: faded, dashed.
    Outdated,
}

/// One review mark, like **✓ 2**, and who it stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub kind: MarkKind,
    /// Like `✓ 2`.
    pub text: String,
    /// Like `Approved by bob, you`.
    pub label: String,
}

/// The marks for `reviews`, in order: changes, approved, approved older
/// commits. `viewer` is who is logged in: their own review says "you".
pub fn review_marks(reviews: &[Review], viewer: Option<&str>) -> Vec<Mark> {
    let name = |r: &Review| -> String {
        if viewer.is_some_and(|v| !v.is_empty() && v == r.author) {
            "you".into()
        } else if r.author.is_empty() {
            "someone".into()
        } else {
            r.author.clone()
        }
    };
    let group = |kind: MarkKind, keep: &dyn Fn(&Review) -> bool, sign: &str, what: &str| {
        let list: Vec<&Review> = reviews.iter().filter(|r| keep(r)).collect();
        (!list.is_empty()).then(|| Mark {
            kind,
            text: format!("{sign} {}", list.len()),
            label: format!(
                "{what} {}",
                list.iter().map(|r| name(r)).collect::<Vec<_>>().join(", ")
            ),
        })
    };
    [
        group(
            MarkKind::Changes,
            &|r| r.state == Verdict::ChangesRequested,
            "✗",
            "Changes asked for by",
        ),
        group(
            MarkKind::Approved,
            &|r| r.state == Verdict::Approved && !r.outdated,
            "✓",
            "Approved by",
        ),
        group(
            MarkKind::Outdated,
            &|r| r.state == Verdict::Approved && r.outdated,
            "✓",
            "Approved older commits:",
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The host in a web address, like `github.com` in
/// `https://github.com/me/app/pull/7`.
pub fn host_of(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.is_empty()).then_some(host)
}

/// The host to log in to: GitHub.com, or the Enterprise host as typed,
/// without `https://` or a path. Empty when none was typed.
pub fn login_host(enterprise: bool, typed: &str) -> String {
    if !enterprise {
        return DEFAULT_HOST.into();
    }
    let t = typed.trim();
    let t = t
        .strip_prefix("https://")
        .or_else(|| t.strip_prefix("http://"))
        .unwrap_or(t);
    t.split('/').next().unwrap_or("").to_string()
}

/// The Enterprise host to fill in: the open repo's, when it isn't
/// GitHub.com and isn't logged in yet.
pub fn enterprise_guess(suggested: Option<&str>, connected: &[&str]) -> Option<String> {
    suggested
        .filter(|h| !h.is_empty() && *h != DEFAULT_HOST && !connected.contains(h))
        .map(String::from)
}

/// The pull request a range shows, if it was opened from a list.
pub fn pr_number(range: &DiffRange) -> Option<u64> {
    range.pr_number()
}

/// How often live mode asks the remote about a pull request on the
/// canvas, in seconds.
pub const PR_REFRESH_SECS: u64 = 30;

/// The range to switch to after a pull request was downloaded again, or
/// `None` to keep the current one. New commits on top keep the range: the
/// moved ref reaches the canvas through live mode. A rebase, or the base
/// merged in, moves where it starts, so the range changes.
pub fn range_after_refresh(current: &DiffRange, next: Option<&DiffRange>) -> Option<DiffRange> {
    match (current, next?) {
        (DiffRange::Refs { from, to }, next @ DiffRange::Refs { from: f2, to: t2 }) => {
            (from != f2 || to != t2).then(|| next.clone())
        }
        _ => None,
    }
}

/// "pushed 3 days ago" and the description, as a repo's second line.
pub fn repo_sub(repo: &Repo, now: i64) -> String {
    let pushed = repo
        .pushed_at
        .as_deref()
        .and_then(crate::comments::time::parse)
        .map(|t| format!("pushed {}", crate::comments::time::ago(t, now)));
    match (repo.description.as_deref(), pushed) {
        (Some(d), Some(p)) => format!("{d} · {p}"),
        (Some(d), None) => d.to_string(),
        (None, Some(p)) => p,
        (None, None) => String::new(),
    }
}

/// A pull request's second line: its repo, who opened it, how many days
/// ago, and when it last changed. "not cloned" when it has no copy here.
pub fn pr_meta(pr: &PullRequest, now: i64) -> String {
    use crate::comments::time;
    let mut parts = vec![pr.repo.clone(), pr.author.clone()];
    parts.extend(time::parse(&pr.created_at).map(|t| opened(t, now)));
    parts.extend(time::parse(&pr.updated_at).map(|t| format!("updated {}", time::ago(t, now))));
    if pr.local.is_none() {
        parts.push("not cloned".into());
    }
    parts.retain(|p| !p.is_empty());
    parts.join(" · ")
}

/// "opened 12 days ago", always in days, so ages compare at a glance.
fn opened(at: i64, now: i64) -> String {
    match (now - at).max(0) / 86400 {
        0 => "opened today".into(),
        1 => "opened 1 day ago".into(),
        n => format!("opened {n} days ago"),
    }
}

/// One row of the Authors menu.
#[derive(Debug, PartialEq)]
pub struct AuthorRow {
    pub login: String,
    /// How many wait for review; 0 for one only the filters name.
    pub count: usize,
    pub only: bool,
    pub hidden: bool,
}

/// The Authors menu: everyone the server counted, then ones the filters
/// name that have none waiting, so they can be taken off too.
pub fn author_rows(authors: &[Author], filters: &PullRequestFilters) -> Vec<AuthorRow> {
    let has = |list: &[String], login: &str| list.iter().any(|a| a.eq_ignore_ascii_case(login));
    let mut rows: Vec<AuthorRow> = authors
        .iter()
        .map(|a| AuthorRow {
            login: a.login.clone(),
            count: a.count,
            only: has(&filters.authors, &a.login),
            hidden: has(&filters.hide_authors, &a.login),
        })
        .collect();
    for login in filters.authors.iter().chain(&filters.hide_authors) {
        if !rows.iter().any(|r| r.login.eq_ignore_ascii_case(login)) {
            rows.push(AuthorRow {
                login: login.clone(),
                count: 0,
                only: has(&filters.authors, login),
                hidden: has(&filters.hide_authors, login),
            });
        }
    }
    rows
}

/// For each of `prs`, whether one before it is in the same repo. A repo
/// shows one range at a time on a canvas, so on one canvas those open
/// from a worktree of their own.
pub fn later_of_repo(prs: &[PullRequest]) -> Vec<bool> {
    let mut seen: Vec<(String, String)> = Vec::new();
    prs.iter()
        .map(|pr| {
            let id = (pr.host.to_lowercase(), pr.repo.to_lowercase());
            let later = seen.contains(&id);
            if !later {
                seen.push(id);
            }
            later
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::github::data::Checks;

    #[test]
    fn later_ones_of_a_repo_are_marked() {
        let a = pr(1, "A", "me/app", "ann");
        let b = pr(2, "B", "me/site", "ann");
        let c = pr(3, "C", "Me/App", "bob");
        assert!(later_of_repo(&[]).is_empty());
        assert_eq!(later_of_repo(&[a.clone(), b.clone()]), [false, false]);
        assert_eq!(later_of_repo(&[a, b, c]), [false, false, true]);
    }

    fn pr(number: u64, title: &str, repo: &str, author: &str) -> PullRequest {
        PullRequest {
            host: "github.com".into(),
            repo: repo.into(),
            number,
            title: title.into(),
            author: author.into(),
            bot: false,
            draft: false,
            head: String::new(),
            url: format!("https://github.com/{repo}/pull/{number}"),
            created_at: String::new(),
            updated_at: "2026-10-24T09:30:00Z".into(),
            reviews: vec![],
            checks: Checks::None,
            local: None,
        }
    }

    fn repo(name: &str, description: Option<&str>) -> Repo {
        Repo {
            host: "github.com".into(),
            repo: name.into(),
            description: description.map(String::from),
            private: false,
            fork: false,
            pushed_at: None,
            url: format!("https://github.com/{name}"),
            local: None,
        }
    }

    fn numbers(list: Vec<&PullRequest>) -> Vec<u64> {
        list.iter().map(|p| p.number).collect()
    }

    // home/filter.test.ts

    #[test]
    fn keeps_everything_with_no_words() {
        let prs = [
            pr(7, "Fix the login", "me/app", "ann"),
            pr(12, "Add charts", "org/lib", "bo"),
        ];
        assert_eq!(numbers(filter_pull_requests(&prs, "  ")), vec![7, 12]);
    }

    #[test]
    fn finds_pull_requests_by_title_repo_number_or_author_ignoring_case() {
        let prs = [
            pr(7, "Fix the login", "me/app", "ann"),
            pr(12, "Add charts", "org/lib", "bo"),
        ];
        assert_eq!(numbers(filter_pull_requests(&prs, "LOGIN")), vec![7]);
        assert_eq!(numbers(filter_pull_requests(&prs, "org/lib")), vec![12]);
        assert_eq!(numbers(filter_pull_requests(&prs, "#12")), vec![12]);
        assert_eq!(numbers(filter_pull_requests(&prs, "bo charts")), vec![12]);
        assert!(filter_pull_requests(&prs, "bo login").is_empty());
    }

    #[test]
    fn finds_repos_by_name_or_description() {
        let repos = [repo("me/app", Some("The web app")), repo("org/lib", None)];
        let names = |q| -> Vec<String> {
            filter_repos(&repos, q)
                .iter()
                .map(|r| r.repo.clone())
                .collect()
        };
        assert_eq!(names("web"), vec!["me/app"]);
        assert_eq!(names("lib"), vec!["org/lib"]);
    }

    // prRefresh.test.ts

    fn pr_range(from: &str) -> DiffRange {
        DiffRange::Refs {
            from: from.into(),
            to: "refs/kopling/pr/7".into(),
        }
    }

    #[test]
    fn keeps_the_range_when_nothing_was_downloaded() {
        assert_eq!(range_after_refresh(&pr_range("abc"), None), None);
    }

    #[test]
    fn keeps_the_range_for_new_commits_on_top() {
        assert_eq!(
            range_after_refresh(&pr_range("abc"), Some(&pr_range("abc"))),
            None
        );
    }

    #[test]
    fn switches_when_the_pull_request_starts_somewhere_else() {
        assert_eq!(
            range_after_refresh(&pr_range("abc"), Some(&pr_range("def"))),
            Some(pr_range("def"))
        );
    }

    // range.test.ts

    #[test]
    fn reads_the_number_from_a_pull_request_ref_only() {
        let refs = |to: &str| DiffRange::Refs {
            from: "main".into(),
            to: to.into(),
        };
        assert_eq!(pr_number(&refs("refs/kopling/pr/7")), Some(7));
        assert_eq!(refs("refs/kopling/pr/7").label(), "PR #7");
        assert_eq!(pr_number(&refs("refs/heads/pr/7")), None);
        assert_eq!(pr_number(&refs("refs/kopling/pr/7x")), None);
        assert_eq!(
            pr_number(&DiffRange::Branch {
                base: "main".into()
            }),
            None
        );
    }

    // The review marks.

    fn review(author: &str, state: Verdict, outdated: bool) -> Review {
        Review {
            author: author.into(),
            state,
            outdated,
        }
    }

    #[test]
    fn marks_reviews_in_order_and_says_you() {
        let reviews = [
            review("bob", Verdict::Approved, true),
            review("me", Verdict::Approved, false),
            review("cy", Verdict::Approved, false),
            review("", Verdict::ChangesRequested, false),
            review("dee", Verdict::Other, false),
        ];
        let marks = review_marks(&reviews, Some("me"));
        assert_eq!(
            marks,
            vec![
                Mark {
                    kind: MarkKind::Changes,
                    text: "✗ 1".into(),
                    label: "Changes asked for by someone".into(),
                },
                Mark {
                    kind: MarkKind::Approved,
                    text: "✓ 2".into(),
                    label: "Approved by you, cy".into(),
                },
                Mark {
                    kind: MarkKind::Outdated,
                    text: "✓ 1".into(),
                    label: "Approved older commits: bob".into(),
                },
            ]
        );
        assert!(review_marks(&[], None).is_empty());
    }

    // The host to log in to.

    #[test]
    fn picks_the_host_to_log_in_to() {
        assert_eq!(login_host(false, "anything"), "github.com");
        assert_eq!(
            login_host(true, " https://ghe.example.com/login "),
            "ghe.example.com"
        );
        assert_eq!(
            login_host(true, "ghe.example.com:8443"),
            "ghe.example.com:8443"
        );
        assert_eq!(login_host(true, "  "), "");
    }

    #[test]
    fn guesses_the_enterprise_host() {
        assert_eq!(
            enterprise_guess(Some("ghe.example.com"), &[]).as_deref(),
            Some("ghe.example.com")
        );
        assert_eq!(enterprise_guess(Some("github.com"), &[]), None);
        assert_eq!(
            enterprise_guess(Some("ghe.example.com"), &["ghe.example.com"]),
            None
        );
        assert_eq!(enterprise_guess(None, &[]), None);
    }

    #[test]
    fn finds_the_host_of_a_web_address() {
        assert_eq!(
            host_of("https://ghe.example.com/me/app/pull/7"),
            Some("ghe.example.com")
        );
        assert_eq!(host_of("https://github.com"), Some("github.com"));
        assert_eq!(host_of("nope"), None);
    }

    #[test]
    fn says_how_many_days_ago_it_was_opened() {
        let now = crate::comments::time::parse("2026-10-27T09:30:00Z").unwrap();
        let at = |t: &str| crate::comments::time::parse(t).unwrap();
        assert_eq!(opened(at("2026-10-27T01:00:00Z"), now), "opened today");
        assert_eq!(opened(at("2026-10-26T09:00:00Z"), now), "opened 1 day ago");
        assert_eq!(
            opened(at("2026-08-01T09:00:00Z"), now),
            "opened 87 days ago"
        );
        // A clock behind GitHub's says today, not a negative age.
        assert_eq!(opened(at("2026-10-28T09:00:00Z"), now), "opened today");
    }

    #[test]
    fn lists_every_author_with_what_the_filters_say() {
        let authors = [
            Author {
                login: "ann".into(),
                count: 3,
            },
            Author {
                login: "app/dependabot".into(),
                count: 1,
            },
        ];
        let filters = PullRequestFilters {
            authors: vec!["ANN".into()],
            hide_authors: vec!["app/dependabot".into(), "gone".into()],
            ..Default::default()
        };
        let row = |login: &str, count, only, hidden| AuthorRow {
            login: login.into(),
            count,
            only,
            hidden,
        };
        assert_eq!(
            author_rows(&authors, &filters),
            vec![
                row("ann", 3, true, false),
                row("app/dependabot", 1, false, true),
                // Hidden, with none waiting: still there to take off.
                row("gone", 0, false, true),
            ]
        );
    }

    #[test]
    fn writes_the_second_lines() {
        let now = crate::comments::time::parse("2026-10-27T09:30:00Z").unwrap();
        let mut p = pr(7, "Fix", "me/app", "ann");
        assert_eq!(
            pr_meta(&p, now),
            "me/app · ann · updated 3 days ago · not cloned"
        );
        p.local = Some("/code/app".into());
        assert_eq!(pr_meta(&p, now), "me/app · ann · updated 3 days ago");
        p.created_at = "2026-10-12T08:00:00Z".into();
        assert_eq!(
            pr_meta(&p, now),
            "me/app · ann · opened 15 days ago · updated 3 days ago"
        );
        let mut r = repo("me/app", Some("The app"));
        assert_eq!(repo_sub(&r, now), "The app");
        r.pushed_at = Some("2026-10-24T09:30:00Z".into());
        assert_eq!(repo_sub(&r, now), "The app · pushed 3 days ago");
        r.description = None;
        assert_eq!(repo_sub(&r, now), "pushed 3 days ago");
    }
}
