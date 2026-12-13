//! Everything kopling does with GitHub, through the GitHub CLI (`gh`):
//! logins, pull requests, their reviews and line comments, and the home
//! screen's repos. The rest of kopling does not need it.

pub mod comments;
pub mod home;
pub mod login;
pub mod pulls;
pub mod reviews;
pub mod worktrees;
