//! What the language server pill says, with no GPUI.

use super::data::InstallStep;
use crate::graph::{LspState, LspStatus};

/// "1 dependency", "18 dependencies".
pub fn links_label(n: usize) -> String {
    format!("{n} {}", if n == 1 { "dependency" } else { "dependencies" })
}

/// How one language's server did, in words.
pub fn describe(s: &LspStatus) -> String {
    match &s.state {
        LspState::Ready => "ready".into(),
        LspState::Indexing => "still indexing. Refresh in a moment".into(),
        LspState::Missing { install, .. } => format!("not installed. Install with: {install}"),
        LspState::Failed { error } => format!("failed: {error}"),
        LspState::Untrusted => "off".into(),
    }
}

/// Why the servers are off for a repo that holds change request
/// `request`, like "PR #7".
pub fn untrusted(request: Option<&str>) -> String {
    let what = request.unwrap_or("a pull request");
    format!("off. This is the code of {what}, and language servers can run it.")
}

/// How the pill looks.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// Language servers are checking the links: a spinner.
    Checking,
    /// The check failed: `!`, with the error in its note.
    Failed(String),
    /// No language server checked them: plain.
    Plain,
    /// Checked: `✓` when every server is ready, `!` when not. It opens
    /// the list of servers.
    Checked {
        all_ready: bool,
        /// Its note, like "Checked by rust-analyzer".
        note: String,
    },
}

impl Pill {
    pub fn of(checking: bool, error: Option<&str>, statuses: &[LspStatus]) -> Pill {
        if checking {
            return Pill::Checking;
        }
        if let Some(e) = error {
            return Pill::Failed(e.to_string());
        }
        if statuses.is_empty() {
            return Pill::Plain;
        }
        let ready: Vec<&LspStatus> = statuses
            .iter()
            .filter(|s| s.state == LspState::Ready)
            .collect();
        let all_ready = ready.len() == statuses.len();
        let mut servers: Vec<&str> = Vec::new();
        for s in &ready {
            if let Some(name) = s.server.as_deref()
                && !servers.contains(&name)
            {
                servers.push(name);
            }
        }
        let off = statuses.iter().any(|s| s.state == LspState::Untrusted);
        let note = if all_ready {
            format!("Checked by {}", servers.join(", "))
        } else if off {
            "Language servers are off for a pull request. Click to turn them on".into()
        } else if ready.is_empty() {
            "Not checked by a language server".into()
        } else {
            "Some dependencies not checked".into()
        };
        Pill::Checked { all_ready, note }
    }

    /// The note on hover.
    pub fn note(&self) -> String {
        match self {
            Pill::Checking => "Language servers are checking the dependencies".into(),
            Pill::Failed(e) => format!("Dependency check failed: {e}"),
            Pill::Plain => {
                "Unresolved: dependencies are name matches. No language server checked them.".into()
            }
            Pill::Checked { note, .. } => note.clone(),
        }
    }
}

/// What a running install says it does.
pub fn step_text(step: Option<InstallStep>) -> &'static str {
    match step {
        Some(InstallStep::Downloading) => "Downloading…",
        Some(InstallStep::Unpacking) => "Unpacking…",
        Some(InstallStep::Npm) => "Installing with npm…",
        None => "Starting…",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(server: Option<&str>, state: LspState) -> LspStatus {
        LspStatus {
            language: "Rust".into(),
            server: server.map(String::from),
            update: None,
            state,
        }
    }

    #[test]
    fn counts_its_links() {
        assert_eq!(links_label(1), "1 dependency");
        assert_eq!(links_label(0), "0 dependencies");
        assert_eq!(links_label(18), "18 dependencies");
    }

    #[test]
    fn checking_and_failing_come_first() {
        let ready = [status(Some("rust-analyzer"), LspState::Ready)];
        assert_eq!(Pill::of(true, Some("x"), &ready), Pill::Checking);
        assert_eq!(Pill::of(false, Some("x"), &ready), Pill::Failed("x".into()));
        assert_eq!(Pill::of(false, None, &[]), Pill::Plain);
    }

    #[test]
    fn names_the_servers_that_checked() {
        let ready = status(Some("rust-analyzer"), LspState::Ready);
        let pill = Pill::of(false, None, &[ready.clone(), ready.clone()]);
        assert_eq!(
            pill,
            Pill::Checked {
                all_ready: true,
                note: "Checked by rust-analyzer".into()
            }
        );
        let missing = status(
            None,
            LspState::Missing {
                install: "rustup component add rust-analyzer".into(),
                can_install: true,
            },
        );
        let some = Pill::of(false, None, &[ready, missing.clone()]);
        assert_eq!(some.note(), "Some dependencies not checked");
        let none = Pill::of(false, None, &[missing]);
        assert_eq!(none.note(), "Not checked by a language server");
        let off = Pill::of(false, None, &[status(None, LspState::Untrusted)]);
        assert_eq!(
            off,
            Pill::Checked {
                all_ready: false,
                note: "Language servers are off for a pull request. Click to turn them on".into()
            }
        );
    }

    #[test]
    fn says_how_each_server_did() {
        let failed = status(
            None,
            LspState::Failed {
                error: "crashed".into(),
            },
        );
        assert_eq!(describe(&failed), "failed: crashed");
        let missing = status(
            None,
            LspState::Missing {
                install: "npm i".into(),
                can_install: false,
            },
        );
        assert_eq!(describe(&missing), "not installed. Install with: npm i");
        assert_eq!(
            describe(&status(None, LspState::Indexing)),
            "still indexing. Refresh in a moment"
        );
        assert_eq!(
            untrusted(Some("PR #7")),
            "off. This is the code of PR #7, and language servers can run it."
        );
        assert_eq!(step_text(Some(InstallStep::Npm)), "Installing with npm…");
        assert_eq!(step_text(None), "Starting…");
    }
}
