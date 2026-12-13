//! What an agent is sent when the desktop app asks it for a summary: it
//! writes one with `kopling summary set`, as for any review.

use std::path::Path;

use kopling_comments::prompts::fill;
use kopling_git::DiffRange;

/// The prompt that asks for a summary of `range` in `repo`, written as
/// `author`, with `template` (a [`Kind::Summary`] one).
///
/// [`Kind::Summary`]: kopling_comments::prompts::Kind::Summary
pub fn prompt(repo: &Path, range: &DiffRange, author: &str, template: &str) -> String {
    let repo = repo.display().to_string();
    let command = format!(
        "kopling summary set --repo {repo}{} --as {} < summary.md",
        flags(range),
        shell_word(author),
    );
    fill(
        template.trim_end(),
        &[
            ("repo", &repo),
            ("range", &range.label()),
            ("command", &command),
        ],
    )
}

/// The range, as `kopling summary` takes it.
fn flags(range: &DiffRange) -> String {
    match range {
        DiffRange::Uncommitted => String::new(),
        DiffRange::LastCommits { n } => format!(" --last {n}"),
        DiffRange::Branch { base } => format!(" --base {}", shell_word(base)),
        DiffRange::Refs { from, to } => {
            format!(" --from {} --to {}", shell_word(from), shell_word(to))
        }
    }
}

/// `word`, quoted for a shell when it needs it.
fn shell_word(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:@".contains(c));
    if plain {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kopling_comments::prompts::Kind;

    #[test]
    fn it_names_the_repo_the_range_and_who_writes() {
        let p = prompt(
            Path::new("/code/app"),
            &DiffRange::Uncommitted,
            "Claude Code",
            Kind::Summary.builtin(),
        );
        assert!(p.contains("/code/app (uncommitted changes)"));
        assert!(p.starts_with("kopling asks for a summary of the changes in"));
        assert!(p.ends_with("When it's saved, say so in one line."));
        assert!(
            p.contains("`kopling summary set --repo /code/app --as 'Claude Code' < summary.md`")
        );
    }

    #[test]
    fn each_range_has_its_flags() {
        assert_eq!(flags(&DiffRange::LastCommits { n: 3 }), " --last 3");
        assert_eq!(
            flags(&DiffRange::Branch {
                base: "main".into()
            }),
            " --base main"
        );
        assert_eq!(
            flags(&DiffRange::Refs {
                from: "v1".into(),
                to: "it's".into()
            }),
            r" --from v1 --to 'it'\''s'"
        );
    }

    #[test]
    fn your_template_gets_the_command() {
        let p = prompt(
            Path::new("/code/app"),
            &DiffRange::LastCommits { n: 2 },
            "pi",
            "Summarize {repo}, {range}:\n{command}\n",
        );
        assert_eq!(
            p,
            "Summarize /code/app, last 2 commits:\n\
             kopling summary set --repo /code/app --last 2 --as pi < summary.md"
        );
    }
}
