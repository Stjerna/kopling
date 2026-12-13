//! Asking an agent for a summary: each repo's ask, and what its button
//! and notes say. The agent is the summary's, from the agent picker, and
//! it writes the summary with `kopling summary`, which arrives like any
//! other. No GPUI.

use crate::agents::data::{Delivery, Status};

/// A repo's ask, before the server has it: sending, or why it failed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ask {
    pub sending: bool,
    pub error: Option<String>,
}

/// The button's words: beside a repo's name (`compact`), or for a repo
/// that has a summary already (`again`) or not.
pub fn label(compact: bool, again: bool) -> &'static str {
    if compact {
        "Ask…"
    } else if again {
        "Ask for a new summary"
    } else {
        "Ask for a summary"
    }
}

/// The button's note: who it asks, when the tab knows.
pub fn title(to: Option<&str>) -> String {
    match to {
        Some(to) => format!("Asks {to} to write it with kopling summary."),
        None => "Asks an agent to write it with kopling summary. You choose which first.".into(),
    }
}

/// The progress card's words, while the agent of `d` is at it.
pub fn writing(d: &Delivery) -> String {
    if d.status == Status::Blocked {
        format!("{} waits for you in {}.", d.kind.name(), d.host.name())
    } else {
        format!("{} writes the summary…", d.kind.name())
    }
}

/// What a repo with no summary says.
pub const EMPTY: &str = "No summary";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::data::{About, Host, Kind};

    #[test]
    fn the_buttons_say_what_they_ask() {
        assert_eq!(label(true, true), "Ask…");
        assert_eq!(label(false, true), "Ask for a new summary");
        assert_eq!(label(false, false), "Ask for a summary");
        assert_eq!(
            title(Some("Claude Code · Rex")),
            "Asks Claude Code · Rex to write it with kopling summary."
        );
        assert!(title(None).contains("You choose which first"));
    }

    #[test]
    fn the_card_says_who_writes_and_who_waits() {
        let mut d = Delivery {
            id: 1,
            about: About::Summary,
            host: Host::Rex,
            pane: "block:1".into(),
            kind: Kind::ClaudeCode,
            status: Status::Working,
            why: None,
            stopped: false,
        };
        assert_eq!(writing(&d), "Claude Code writes the summary…");
        d.status = Status::Blocked;
        assert_eq!(writing(&d), "Claude Code waits for you in Rex.");
    }
}
