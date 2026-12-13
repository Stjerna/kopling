//! Settings › Prompts: the prompts kopling sends to agents, as
//! templates you can change.
//!
//! - `mod.rs`: the server's answer, and the edit logic (no GPUI).
//! - `panel.rs`: the section's view.

pub mod panel;

use serde::{Deserialize, Serialize};

use crate::settings::data::ConfigFile;

/// Which prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PromptKind {
    Summary,
    Comment,
    Reply,
}

impl PromptKind {
    /// Its name in the routes.
    pub fn id(self) -> &'static str {
        match self {
            PromptKind::Summary => "summary",
            PromptKind::Comment => "comment",
            PromptKind::Reply => "reply",
        }
    }

    /// Its file, to open in the editor.
    pub fn file(self) -> ConfigFile {
        match self {
            PromptKind::Summary => ConfigFile::SummaryPrompt,
            PromptKind::Comment => ConfigFile::CommentPrompt,
            PromptKind::Reply => ConfigFile::ReplyPrompt,
        }
    }

    /// Its name and what it's for.
    pub fn about(self) -> (&'static str, &'static str) {
        match self {
            PromptKind::Summary => ("Summary", "What Ask for a summary sends."),
            PromptKind::Comment => (
                "Comment",
                "What a comment sends to an agent that doesn't have its thread yet.",
            ),
            PromptKind::Reply => (
                "Reply",
                "What a reply sends to an agent that already has the thread.",
            ),
        }
    }
}

/// A placeholder a prompt fills in.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Placeholder {
    pub name: String,
    pub about: String,
}

/// A prompt, yours or kopling's own, from `/api/agent-prompts`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Prompt {
    pub kind: PromptKind,
    /// The template in use.
    pub text: String,
    /// kopling's own.
    #[serde(default)]
    pub builtin: String,
    /// Your file, whether it is there or not.
    #[serde(default)]
    pub path: Option<String>,
    /// Your file is used.
    #[serde(default)]
    pub yours: bool,
    /// What may go wrong with it.
    #[serde(default)]
    pub warning: Option<String>,
    #[serde(default)]
    pub placeholders: Vec<Placeholder>,
}

/// The intro over the prompts.
pub const INTRO: &str = "Change what kopling sends to your agent. kopling fills in each \
     {name} when it sends. A file of yours replaces kopling's own.";

/// One prompt's text as edited, against the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptEdit {
    /// The prompt as the server last sent it.
    pub prompt: Prompt,
    /// What the file said when the text was last in step with it.
    pub base: String,
}

impl PromptEdit {
    pub fn new(prompt: Prompt) -> PromptEdit {
        PromptEdit {
            base: prompt.text.clone(),
            prompt,
        }
    }

    /// The text was edited since it was in step with the file.
    pub fn edited(&self, text: &str) -> bool {
        text != self.base
    }

    /// The text differs from the file: Save and Undo changes show.
    pub fn changed(&self, text: &str) -> bool {
        text != self.prompt.text
    }

    /// The file changed by hand while the text was edited.
    pub fn moved(&self, text: &str) -> bool {
        self.edited(text) && self.base != self.prompt.text
    }

    /// A new answer from the server. Returns the text to show when it
    /// should replace what is typed: only when nothing was edited.
    pub fn take(&mut self, prompt: Prompt, text: &str) -> Option<String> {
        let edited = self.edited(text);
        self.prompt = prompt;
        (!edited).then(|| {
            self.base = self.prompt.text.clone();
            self.base.clone()
        })
    }

    /// Back in step with the file, as after Save or Undo changes.
    pub fn sync(&mut self) -> String {
        self.base = self.prompt.text.clone();
        self.base.clone()
    }

    /// The warning shows only while the text is the file's.
    pub fn warning(&self, text: &str) -> Option<&str> {
        self.prompt
            .warning
            .as_deref()
            .filter(|_| !self.changed(text))
    }

    /// "Saved in" for your file, else where yours would go.
    pub fn file_label(&self) -> &'static str {
        if self.prompt.yours {
            "Saved in"
        } else {
            "Yours would go in"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt(text: &str, warning: Option<&str>) -> Prompt {
        Prompt {
            kind: PromptKind::Summary,
            text: text.into(),
            builtin: "own".into(),
            path: None,
            yours: false,
            warning: warning.map(str::to_string),
            placeholders: Vec::new(),
        }
    }

    #[test]
    fn a_new_file_shows_unless_the_text_was_edited() {
        let mut edit = PromptEdit::new(prompt("a", None));
        assert!(!edit.changed("a"));
        // Nothing typed: the new file shows.
        assert_eq!(edit.take(prompt("b", None), "a"), Some("b".into()));
        // Typed: it waits, and says the file moved.
        assert_eq!(edit.take(prompt("c", None), "mine"), None);
        assert!(edit.moved("mine"));
        assert!(edit.changed("mine"));
        assert_eq!(edit.sync(), "c");
        assert!(!edit.moved("c"));
    }

    #[test]
    fn the_warning_shows_only_for_the_files_text() {
        let edit = PromptEdit::new(prompt("a", Some("no {comment}")));
        assert_eq!(edit.warning("a"), Some("no {comment}"));
        assert_eq!(edit.warning("b"), None);
        assert_eq!(edit.file_label(), "Yours would go in");
    }

    #[test]
    fn the_servers_answer_reads() {
        let json = r#"[{"kind":"reply","text":"t","builtin":"b","path":"/c/reply.md",
            "yours":true,"warning":null,
            "placeholders":[{"name":"comment","about":"Your reply"}]}]"#;
        let all: Vec<Prompt> = serde_json::from_str(json).unwrap();
        assert_eq!(all[0].kind, PromptKind::Reply);
        assert_eq!(all[0].placeholders[0].name, "comment");
    }
}
