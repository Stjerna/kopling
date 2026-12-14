//! The server's GitHub answers, in the app's own small types: who is
//! logged in (`/api/github`), a login's code and state, the home
//! screen's lists (`/api/github/home/...`), and a pull request on the
//! canvas: its reviews and the repo's open pull requests. No GPUI.
//!
//! Line comments on a pull request read into `comments::data::Comment`.

use serde::{Deserialize, Serialize};

/// A host `gh` is logged in to.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Account {
    /// Like `github.com` or `github.example.com`.
    pub host: String,
    pub login: String,
}

/// `/api/github`: whether `gh` is there, who it is logged in as, and
/// whether the first "Connect to GitHub" prompt was seen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Status {
    /// False when the `gh` command is missing.
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub asked: bool,
}

impl Status {
    /// The account on `host`, if `gh` is logged in there.
    pub fn account_on(&self, host: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.host == host)
    }
}

/// The code to enter on the website, from `POST /api/github/login`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct LoginCode {
    pub host: String,
    /// Like `F465-FE52`.
    pub code: String,
    /// Where to enter it.
    pub url: String,
}

/// Where a login stands: `GET /api/github/login`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LoginState {
    Waiting,
    Done,
    Failed { message: String },
}

/// A review's verdict, as the server sends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Approved,
    ChangesRequested,
    #[serde(other)]
    Other,
}

/// How the CI checks on a pull request's newest commit stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Checks {
    Running,
    Passing,
    Failing,
    #[default]
    #[serde(other)]
    None,
}

/// One person's latest review of a pull request.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Review {
    #[serde(default)]
    pub author: String,
    pub state: Verdict,
    /// It covers older commits than the newest.
    #[serde(default)]
    pub outdated: bool,
}

/// An open pull request on the home screen, or a merge request.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PullRequest {
    /// The code host it is on.
    #[serde(default)]
    pub kind: crate::hosts::HostKind,
    pub host: String,
    /// Like `owner/repo`.
    pub repo: String,
    pub number: u64,
    pub title: String,
    #[serde(default)]
    pub author: String,
    /// The author is an app, like Dependabot.
    #[serde(default)]
    pub bot: bool,
    #[serde(default)]
    pub draft: bool,
    /// The branch with the changes. Empty when GitHub didn't say.
    #[serde(default)]
    pub head: String,
    pub url: String,
    /// When it was opened, like `2026-10-24T09:30:00Z`. Empty when
    /// GitHub didn't say.
    #[serde(default)]
    pub created_at: String,
    /// When it last changed, like `2026-10-24T09:30:00Z`.
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub reviews: Vec<Review>,
    /// How the CI checks on its newest commit stand.
    #[serde(default)]
    pub checks: Checks,
    /// Its repo's copy on this computer, if one is known.
    #[serde(default)]
    pub local: Option<String>,
}

/// `/api/github/home/filters`: what narrows the pull requests waiting
/// for the user's review, in the list and for notifications. The server
/// keeps them, and refuses a login that isn't one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct PullRequestFilters {
    /// Only ones that asked the user, not a team they are on.
    pub direct_only: bool,
    pub hide_drafts: bool,
    /// Only ones opened by these logins, when there are any.
    pub authors: Vec<String>,
    /// Not ones opened by these logins.
    pub hide_authors: Vec<String>,
}

impl PullRequestFilters {
    /// How many are on, for the Filters button.
    pub fn count(&self) -> usize {
        usize::from(self.direct_only)
            + usize::from(self.hide_drafts)
            + self.authors.len()
            + self.hide_authors.len()
    }
}

/// `/api/github/home/pull-requests`: the user's open pull requests, in
/// two groups, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct MyPullRequests {
    /// Someone asked the user to review these.
    #[serde(default)]
    pub review_requested: Vec<PullRequest>,
    /// The user opened these.
    #[serde(default)]
    pub authored: Vec<PullRequest>,
    /// Everyone with pull requests waiting for the user's review, most
    /// first, whatever the author filters say.
    #[serde(default)]
    pub authors: Vec<Author>,
}

/// Someone with pull requests waiting for the user's review.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Author {
    /// As the filters take it: `app/dependabot` for a bot.
    pub login: String,
    /// How many are waiting.
    #[serde(default)]
    pub count: usize,
}

/// A repo on GitHub, from `/api/github/home/repos`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Repo {
    /// The code host it is on.
    #[serde(default)]
    pub kind: crate::hosts::HostKind,
    pub host: String,
    /// Like `owner/repo`.
    pub repo: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub fork: bool,
    /// When it was last pushed to.
    #[serde(default)]
    pub pushed_at: Option<String>,
    pub url: String,
    /// Its copy on this computer, if one is known.
    #[serde(default)]
    pub local: Option<String>,
}

/// `/api/github/home/clone-dir`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct CloneDir {
    #[serde(default)]
    pub path: Option<String>,
}

/// An open pull request of the repo, from `/api/github/pull-requests`,
/// for the range drawer's Pull requests tab.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RepoPull {
    pub number: u64,
    pub title: String,
    #[serde(default)]
    pub author: String,
    /// The branch with the changes.
    pub head: String,
    /// The branch it would merge into.
    pub base: String,
    #[serde(default)]
    pub draft: bool,
    pub url: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub reviews: Vec<Review>,
    /// How the CI checks on its newest commit stand.
    #[serde(default)]
    pub checks: Checks,
}

/// A pull request as a review needs it, from
/// `/api/github/pull-request-review-info`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReviewInfo {
    pub number: u64,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub author: String,
    /// The branch with the changes.
    pub head: String,
    /// The branch it would merge into.
    pub base: String,
    /// `OPEN`, `CLOSED` or `MERGED`.
    pub state: String,
    #[serde(default)]
    pub draft: bool,
    /// Who `gh` is logged in as.
    #[serde(default)]
    pub viewer: String,
    /// The downloaded commits are still its newest, so a review covers
    /// all of it.
    pub up_to_date: bool,
    #[serde(default)]
    pub reviews: Vec<Review>,
    /// How the CI checks on its newest commit stand.
    #[serde(default)]
    pub checks: Checks,
    /// Its description, in markdown, without the notes templates leave.
    /// Empty when it has none.
    #[serde(default)]
    pub body: String,
}

/// What a review says, as `/api/github/review-pull-request` takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewVerdict {
    Approve,
    RequestChanges,
    Comment,
}

/// What the server says after a review was sent, like "Approved #7.".
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Done {
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_status_and_a_login() {
        let s: Status = serde_json::from_str(
            r#"{"installed":true,"accounts":[{"host":"ghe.example.com","login":"me"}],"asked":false}"#,
        )
        .unwrap();
        assert_eq!(s.account_on("ghe.example.com").unwrap().login, "me");
        assert!(s.account_on("github.com").is_none());
        let w: LoginState = serde_json::from_str(r#"{"state":"waiting"}"#).unwrap();
        assert_eq!(w, LoginState::Waiting);
        let f: LoginState = serde_json::from_str(r#"{"state":"failed","message":"no"}"#).unwrap();
        assert_eq!(
            f,
            LoginState::Failed {
                message: "no".into()
            }
        );
    }

    #[test]
    fn reads_reviews_it_does_not_know() {
        let r: Review =
            serde_json::from_str(r#"{"author":"a","state":"dismissed","outdated":false}"#).unwrap();
        assert_eq!(r.state, Verdict::Other);
    }

    #[test]
    fn reads_checks_it_does_not_know() {
        let info = |checks: &str| {
            let json = format!(
                r#"{{"number":7,"title":"Fix","url":"u","author":"ann","head":"fix","base":"main",
                    "state":"OPEN","draft":false,"viewer":"me","up_to_date":false,{checks}"reviews":[]}}"#,
            );
            serde_json::from_str::<ReviewInfo>(&json).unwrap()
        };
        assert_eq!(info("\"checks\":\"failing\",").checks, Checks::Failing);
        assert_eq!(info("\"checks\":\"skipped\",").checks, Checks::None);
        assert_eq!(info("").checks, Checks::None);
    }

    #[test]
    fn reads_a_review_info_and_writes_a_verdict() {
        let i: ReviewInfo = serde_json::from_str(
            r#"{"number":7,"title":"Fix","url":"u","author":"ann","head":"fix","base":"main",
                "state":"OPEN","draft":false,"viewer":"me","up_to_date":false,
                "reviews":[{"author":"cy","state":"changes_requested","outdated":false}]}"#,
        )
        .unwrap();
        assert_eq!((i.viewer.as_str(), i.up_to_date), ("me", false));
        assert_eq!(i.reviews[0].state, Verdict::ChangesRequested);
        assert_eq!(
            serde_json::to_string(&ReviewVerdict::RequestChanges).unwrap(),
            r#""request_changes""#
        );
    }
}
