//! What the home screen lists, on every code host: the user's repos,
//! their open change requests, and who asks them for reviews.

use std::path::PathBuf;

use serde::Serialize;

use crate::{Checks, HostKind, Review};

/// A repo the user owns, or works on with others.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HomeRepo {
    /// The code host it is on.
    pub kind: HostKind,
    /// Like `github.com`.
    pub host: String,
    /// Like `owner/repo`.
    pub repo: String,
    pub description: Option<String>,
    pub private: bool,
    pub fork: bool,
    /// When it was last pushed to, like `2026-10-24T09:30:00Z`.
    pub pushed_at: Option<String>,
    pub url: String,
    /// Its copy on this computer, if one is known.
    pub local: Option<PathBuf>,
}

/// An open change request somewhere on a host: a pull request or a
/// merge request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HomePullRequest {
    /// The code host it is on: a pull request or a merge request.
    pub kind: HostKind,
    pub host: String,
    /// Like `owner/repo`, or `group/sub/app` on GitLab.
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub author: String,
    /// The author is an app, like Dependabot. Search finds its pull
    /// requests as `author:app/dependabot`.
    pub bot: bool,
    pub draft: bool,
    /// The branch with the changes. Empty when GitHub didn't say.
    pub head: String,
    pub url: String,
    /// When it was opened, like `2026-10-24T09:30:00Z`. Empty when
    /// GitHub didn't say.
    pub created_at: String,
    /// When it last changed, like `2026-10-24T09:30:00Z`.
    pub updated_at: String,
    pub reviews: Vec<Review>,
    /// How the CI checks on its newest commit stand.
    pub checks: Checks,
    /// Its repo's copy on this computer, if one is known.
    pub local: Option<PathBuf>,
}

/// The user's open pull requests, in two groups.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct MyPullRequests {
    /// Someone asked the user to review these.
    pub review_requested: Vec<HomePullRequest>,
    /// The user opened these.
    pub authored: Vec<HomePullRequest>,
    /// Everyone with pull requests waiting for the user's review, most
    /// first, whatever the author filters say: to pick from.
    pub authors: Vec<PullRequestAuthor>,
}

/// Someone with pull requests waiting for the user's review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PullRequestAuthor {
    /// As the filters take it: `app/dependabot` for a bot.
    pub login: String,
    /// How many are waiting.
    pub count: usize,
}

/// Adds the authors of `prs` to `into`, one each (logins ignore case),
/// then puts the ones with most first.
pub fn count_authors(into: &mut Vec<PullRequestAuthor>, prs: &[HomePullRequest]) {
    for pr in prs.iter().filter(|pr| !pr.author.is_empty()) {
        let login = if pr.bot {
            format!("app/{}", pr.author)
        } else {
            pr.author.clone()
        };
        match into
            .iter_mut()
            .find(|a| a.login.eq_ignore_ascii_case(&login))
        {
            Some(a) => a.count += 1,
            None => into.push(PullRequestAuthor { login, count: 1 }),
        }
    }
    into.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.login.to_lowercase().cmp(&b.login.to_lowercase()))
    });
}

/// Adds `more` to `into`, as [`count_authors`] does: across hosts.
pub fn add_authors(into: &mut Vec<PullRequestAuthor>, more: Vec<PullRequestAuthor>) {
    for m in more {
        match into
            .iter_mut()
            .find(|a| a.login.eq_ignore_ascii_case(&m.login))
        {
            Some(a) => a.count += m.count,
            None => into.push(m),
        }
    }
    count_authors(into, &[]);
}

/// What narrows the change requests waiting for the user's review, on a
/// host whose search can't: checked on each one after.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Narrow {
    pub hide_drafts: bool,
    /// Only ones opened by these logins, when there are any. A bot is
    /// `app/name`.
    pub authors: Vec<String>,
    /// Not ones opened by these logins.
    pub hide_authors: Vec<String>,
}

impl Narrow {
    /// Whether `pr` stays.
    pub fn keeps(&self, pr: &HomePullRequest) -> bool {
        let login = if pr.bot {
            format!("app/{}", pr.author)
        } else {
            pr.author.clone()
        };
        let is = |l: &String| l.eq_ignore_ascii_case(&login);
        !(self.hide_drafts && pr.draft)
            && (self.authors.is_empty() || self.authors.iter().any(is))
            && !self.hide_authors.iter().any(is)
    }

    /// These, with no author filters: for the list of authors to pick from.
    pub fn without_authors(&self) -> Narrow {
        Narrow {
            hide_drafts: self.hide_drafts,
            ..Narrow::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(author: &str, bot: bool, draft: bool) -> HomePullRequest {
        HomePullRequest {
            kind: HostKind::GitLab,
            host: "gitlab.com".into(),
            repo: "g/app".into(),
            number: 1,
            title: "t".into(),
            author: author.into(),
            bot,
            draft,
            head: String::new(),
            url: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            reviews: Vec::new(),
            checks: Checks::None,
            local: None,
        }
    }

    #[test]
    fn narrows_by_draft_and_author() {
        let all = Narrow::default();
        assert!(all.keeps(&pr("ann", false, true)));
        let no_drafts = Narrow {
            hide_drafts: true,
            ..Narrow::default()
        };
        assert!(!no_drafts.keeps(&pr("ann", false, true)));
        let only_ann = Narrow {
            authors: vec!["Ann".into()],
            ..Narrow::default()
        };
        assert!(only_ann.keeps(&pr("ann", false, false)));
        assert!(!only_ann.keeps(&pr("bo", false, false)));
        let no_bot = Narrow {
            hide_authors: vec!["app/renovate".into()],
            ..Narrow::default()
        };
        assert!(!no_bot.keeps(&pr("renovate", true, false)));
        assert!(no_bot.keeps(&pr("renovate", false, false)));
        assert_eq!(only_ann.without_authors(), Narrow::default());
    }
}
