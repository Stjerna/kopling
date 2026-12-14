//! GitLab as a [`CodeHost`], for the shared layer.

use anyhow::Result;
use git2::Repository;
use kopling_git::DiffRange;
use kopling_git::actions::Outcome;
use kopling_git::comments::{LineComment, PostedComment, ReactionKind};
use kopling_hosts::{ChangeRequest, CodeHost, HostKind, ReviewInfo, ReviewVerdict};

use crate::{discussions, merge_requests};

/// GitLab, through `glab`.
pub struct GitLab;

impl CodeHost for GitLab {
    fn kind(&self) -> HostKind {
        HostKind::GitLab
    }

    fn change_requests(&self, repo: &Repository) -> Result<Vec<ChangeRequest>> {
        merge_requests::merge_requests(repo)
    }

    fn base(&self, repo: &Repository, number: u64) -> Result<String> {
        merge_requests::target_branch(repo, number)
    }

    fn open(&self, repo: &Repository, number: u64, base: &str) -> Result<DiffRange> {
        merge_requests::open(repo, number, base)
    }

    fn refresh(&self, repo: &Repository, number: u64) -> Result<Option<DiffRange>> {
        merge_requests::refresh(repo, number)
    }

    fn review_info(&self, repo: &Repository, number: u64) -> Result<ReviewInfo> {
        merge_requests::review_info(repo, number)
    }

    fn review(
        &self,
        repo: &Repository,
        number: u64,
        verdict: ReviewVerdict,
        body: &str,
    ) -> Result<Outcome> {
        merge_requests::review(repo, number, verdict, body)
    }

    fn comments(&self, repo: &Repository, number: u64) -> Result<Vec<PostedComment>> {
        discussions::comments(repo, number)
    }

    fn comment_on_line(
        &self,
        repo: &Repository,
        number: u64,
        comment: &LineComment,
    ) -> Result<PostedComment> {
        discussions::comment_on_line(repo, number, comment)
    }

    fn reply(&self, repo: &Repository, number: u64, to: u64, body: &str) -> Result<PostedComment> {
        discussions::reply(repo, number, to, body)
    }

    fn react(
        &self,
        repo: &Repository,
        number: u64,
        comment: u64,
        kind: ReactionKind,
        on: bool,
    ) -> Result<()> {
        discussions::react(repo, number, comment, kind, on)
    }

    fn resolve(&self, repo: &Repository, number: u64, comment: u64, on: bool) -> Result<()> {
        discussions::resolve(repo, number, comment, on)
    }
}
