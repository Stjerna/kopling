//! GitHub as a [`CodeHost`], for the shared layer.

use anyhow::Result;
use git2::Repository;
use kopling_git::DiffRange;
use kopling_git::actions::Outcome;
use kopling_git::comments::{LineComment, PostedComment, ReactionKind};
use kopling_hosts::{ChangeRequest, CodeHost, HostKind, ReviewInfo, ReviewVerdict};

use crate::{comments, pulls};

/// GitHub, through `gh`.
pub struct GitHub;

impl CodeHost for GitHub {
    fn kind(&self) -> HostKind {
        HostKind::GitHub
    }

    fn change_requests(&self, repo: &Repository) -> Result<Vec<ChangeRequest>> {
        pulls::pull_requests(repo)
    }

    fn base(&self, repo: &Repository, number: u64) -> Result<String> {
        pulls::pull_request_base(repo, number)
    }

    fn open(&self, repo: &Repository, number: u64, base: &str) -> Result<DiffRange> {
        pulls::open_pull_request(repo, number, base)
    }

    fn refresh(&self, repo: &Repository, number: u64) -> Result<Option<DiffRange>> {
        pulls::refresh_pull_request(repo, number)
    }

    fn review_info(&self, repo: &Repository, number: u64) -> Result<ReviewInfo> {
        pulls::pull_request_review_info(repo, number)
    }

    fn review(
        &self,
        repo: &Repository,
        number: u64,
        verdict: ReviewVerdict,
        body: &str,
    ) -> Result<Outcome> {
        pulls::review_pull_request(repo, number, verdict, body)
    }

    fn comments(&self, repo: &Repository, number: u64) -> Result<Vec<PostedComment>> {
        comments::pull_request_comments(repo, number)
    }

    fn comment_on_line(
        &self,
        repo: &Repository,
        number: u64,
        comment: &LineComment,
    ) -> Result<PostedComment> {
        comments::comment_on_line(repo, number, comment)
    }

    fn reply(&self, repo: &Repository, number: u64, to: u64, body: &str) -> Result<PostedComment> {
        comments::reply_to_comment(repo, number, to, body)
    }

    fn react(
        &self,
        repo: &Repository,
        _number: u64,
        comment: u64,
        kind: ReactionKind,
        on: bool,
    ) -> Result<()> {
        comments::react_to_comment(repo, comment, kind, on)
    }

    fn resolve(&self, repo: &Repository, number: u64, comment: u64, on: bool) -> Result<()> {
        comments::resolve_thread(repo, number, comment, on)
    }
}
