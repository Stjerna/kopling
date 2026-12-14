//! Everything kopling does with GitLab, through GitLab's CLI (`glab`):
//! logins, merge requests, their approvals and line comments. Works for
//! gitlab.com and self-hosted servers. The rest of kopling reaches it
//! through [`host::GitLab`], a `CodeHost`.

pub mod discussions;
pub mod home;
pub mod host;
mod lines;
pub mod login;
pub mod merge_requests;
mod project;
