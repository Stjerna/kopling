//! The server's API, one file per area. Each call is a plain function
//! that takes the [`Server`] and blocks: call it off the main thread,
//! with `cx.background_spawn`.
//!
//! A feature with calls of its own adds a file here, and a line below.
//!
//! [`Server`]: crate::server::Server

pub mod agents;
pub mod blame;
pub mod comments;
pub mod desktop;
pub mod editor;
pub mod git;
pub mod github;
pub mod gitlab;
pub mod graph;
pub mod history;
pub mod host;
pub mod live;
pub mod lsp;
pub mod onboarding;
pub mod picker;
pub mod prompts;
pub mod repo;
pub mod reviewed;
pub mod settings;
pub mod steps;
pub mod summary;
pub mod theme;
pub mod tutorial;
pub mod view;
pub mod whats_new;
