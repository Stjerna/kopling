//! Who approved a pull request, or asked for changes. Asked through
//! GitHub's GraphQL API: `gh pr list` and `gh search prs` leave out the
//! commit each review was on, so they can't tell when one is outdated.

use serde::{Deserialize, Serialize};

/// A reviewer's latest approval or request for changes. Plain comments
/// and dismissed reviews are left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Review {
    pub author: String,
    pub state: ReviewState,
    /// True when commits were pushed after it, so it was on older code.
    pub outdated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewState {
    Approved,
    ChangesRequested,
}

/// How the CI checks on a pull request's newest commit stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Checks {
    /// It has no checks.
    #[default]
    None,
    Running,
    Passing,
    Failing,
}

/// The fields a pull request in a query needs for [`GqlReviews`]: its
/// reviews and its checks.
pub(crate) const REVIEW_FIELDS: &str = "headRefOid latestOpinionatedReviews(first: 20) { nodes { state author { login } commit { oid } } } commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }";

/// A GraphQL answer's `data`.
#[derive(Deserialize)]
pub(crate) struct Data<T> {
    pub data: T,
}

#[derive(Deserialize)]
pub(crate) struct Nodes<T> {
    pub nodes: Vec<T>,
}

/// `Nodes` with nothing in it, for a query that left the field out.
impl<T> Default for Nodes<T> {
    fn default() -> Self {
        Nodes { nodes: Vec::new() }
    }
}

#[derive(Deserialize)]
pub(crate) struct Login {
    pub login: String,
}

/// [`REVIEW_FIELDS`] as GitHub sends them back. Flatten it into a pull
/// request.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GqlReviews {
    pub head_ref_oid: String,
    latest_opinionated_reviews: Nodes<GqlReview>,
    #[serde(default)]
    commits: Nodes<GqlLastCommit>,
}

#[derive(Deserialize)]
struct GqlReview {
    state: String,
    author: Option<Login>,
    commit: Option<GqlCommit>,
}

#[derive(Deserialize)]
struct GqlCommit {
    oid: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GqlLastCommit {
    commit: GqlRollupCommit,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GqlRollupCommit {
    status_check_rollup: Option<GqlRollup>,
}

#[derive(Deserialize)]
struct GqlRollup {
    state: String,
}

impl GqlReviews {
    /// How the checks on the newest commit stand.
    pub(crate) fn checks(&self) -> Checks {
        let last = self.commits.nodes.last();
        match last.map(|c| &c.commit.status_check_rollup) {
            Some(Some(rollup)) => match rollup.state.as_str() {
                "SUCCESS" => Checks::Passing,
                "FAILURE" | "ERROR" => Checks::Failing,
                "PENDING" | "EXPECTED" => Checks::Running,
                _ => Checks::None,
            },
            _ => Checks::None,
        }
    }

    pub(crate) fn reviews(&self) -> Vec<Review> {
        self.latest_opinionated_reviews
            .nodes
            .iter()
            .filter_map(|r| {
                let state = match r.state.as_str() {
                    "APPROVED" => ReviewState::Approved,
                    "CHANGES_REQUESTED" => ReviewState::ChangesRequested,
                    _ => return None,
                };
                Some(Review {
                    author: r
                        .author
                        .as_ref()
                        .map(|a| a.login.clone())
                        .unwrap_or_default(),
                    state,
                    outdated: r
                        .commit
                        .as_ref()
                        .is_some_and(|c| c.oid != self.head_ref_oid),
                })
            })
            .collect()
    }
}

/// The arguments for `gh` to run GraphQL `query` against `host`. `vars`
/// are sent as plain strings, and `numbers` as numbers.
pub(crate) fn graphql_args(
    host: &str,
    query: &str,
    vars: &[(&str, &str)],
    numbers: &[(&str, u64)],
) -> Vec<String> {
    let mut args: Vec<String> = ["api", "graphql", "--hostname", host]
        .map(String::from)
        .into();
    args.extend(["-f".into(), format!("query={query}")]);
    for (name, value) in vars {
        // `-f` sends the value as it is: no `@file` or `-` tricks.
        args.extend(["-f".into(), format!("{name}={value}")]);
    }
    for (name, value) in numbers {
        args.extend(["-F".into(), format!("{name}={value}")]);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_reviews() {
        let json = r#"{"headRefOid":"new","latestOpinionatedReviews":{"nodes":[
            {"state":"APPROVED","author":{"login":"ann"},"commit":{"oid":"new"}},
            {"state":"APPROVED","author":{"login":"bob"},"commit":{"oid":"old"}},
            {"state":"CHANGES_REQUESTED","author":{"login":"cat"},"commit":{"oid":"new"}},
            {"state":"DISMISSED","author":{"login":"dan"},"commit":{"oid":"new"}},
            {"state":"APPROVED","author":null,"commit":null}
        ]}}"#;
        let reviews = serde_json::from_str::<GqlReviews>(json).unwrap().reviews();
        let seen: Vec<_> = reviews
            .iter()
            .map(|r| (r.author.as_str(), r.state, r.outdated))
            .collect();
        assert_eq!(
            seen,
            [
                ("ann", ReviewState::Approved, false),
                ("bob", ReviewState::Approved, true),
                ("cat", ReviewState::ChangesRequested, false),
                ("", ReviewState::Approved, false),
            ]
        );
    }

    #[test]
    fn reads_checks() {
        let json = |state: &str| {
            format!(
                r#"{{"headRefOid":"new","latestOpinionatedReviews":{{"nodes":[]}},
                   "commits":{{"nodes":[{{"commit":{{"statusCheckRollup":{{"state":"{state}"}}}}}}]}}}}"#
            )
        };
        let checks = |state: &str| {
            serde_json::from_str::<GqlReviews>(&json(state))
                .unwrap()
                .checks()
        };
        assert_eq!(checks("SUCCESS"), Checks::Passing);
        assert_eq!(checks("FAILURE"), Checks::Failing);
        assert_eq!(checks("ERROR"), Checks::Failing);
        assert_eq!(checks("PENDING"), Checks::Running);
        assert_eq!(checks("EXPECTED"), Checks::Running);
        assert_eq!(checks("SOMETHING_NEW"), Checks::None);
    }

    #[test]
    fn no_rollup_is_no_checks() {
        let json = r#"{"headRefOid":"new","latestOpinionatedReviews":{"nodes":[]},"commits":{"nodes":[{"commit":{"statusCheckRollup":null}}]}}"#;
        assert_eq!(
            serde_json::from_str::<GqlReviews>(json).unwrap().checks(),
            Checks::None
        );
    }

    #[test]
    fn no_commits_field_is_no_checks() {
        let json = r#"{"headRefOid":"new","latestOpinionatedReviews":{"nodes":[]}}"#;
        assert_eq!(
            serde_json::from_str::<GqlReviews>(json).unwrap().checks(),
            Checks::None
        );
    }
}
