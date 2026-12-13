//! What an agent answered a prompt, from its session's transcript.
//!
//! The prompt is found by its text, the last time it shows. Its answer is
//! the agent's last message before the next prompt: agents narrate while
//! they work, and end with what they did.

use std::path::Path;

use serde_json::Value;

use crate::kind::Kind;

/// One thing said, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    /// A prompt: typed, pasted, or sent by kopling.
    Prompt(String),
    /// The agent's text. Not its tool calls.
    Agent(String),
}

/// What the agent answered `prompt`, in the transcript at `path`. `None`
/// while it hasn't said anything after it, or the prompt isn't there.
pub fn read(kind: Kind, path: &Path, prompt: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    answer(&said(kind, &text), prompt)
}

/// Whether `prompt` shows in the transcript at `path` yet.
pub fn arrived(kind: Kind, path: &Path, prompt: &str) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| {
        said(kind, &text)
            .iter()
            .any(|s| matches!(s, Said::Prompt(p) if same(p, prompt)))
    })
}

/// The answer to the last prompt that is `prompt`.
pub fn answer(said: &[Said], prompt: &str) -> Option<String> {
    let at = said
        .iter()
        .rposition(|s| matches!(s, Said::Prompt(p) if same(p, prompt)))?;
    said[at + 1..]
        .iter()
        .take_while(|s| matches!(s, Said::Agent(_)))
        .filter_map(|s| match s {
            Said::Agent(t) if !t.trim().is_empty() => Some(t.trim().to_string()),
            _ => None,
        })
        .last()
}

/// Whether a prompt in the transcript is the one sent. Agents may trim
/// it, turn line ends into `\n`, or wrap a paste: Claude Code keeps a
/// long one as `<pasted_content id="…">…</pasted_content …>`.
fn same(seen: &str, sent: &str) -> bool {
    let norm = |s: &str| s.replace("\r\n", "\n").trim().to_string();
    let (seen, sent) = (norm(seen), norm(sent));
    !sent.is_empty() && seen.contains(&sent)
}

/// What's said in a transcript, by the kind of agent that wrote it.
/// opencode's is one JSON document, an export; the others' are a JSON
/// line for each thing.
pub fn said(kind: Kind, text: &str) -> Vec<Said> {
    let read: fn(&Value) -> Option<Said> = match kind {
        Kind::ClaudeCode => claude,
        Kind::Codex => codex,
        Kind::Pi => pi,
        Kind::Opencode => return crate::opencode::said(text),
    };
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| read(&v))
        .collect()
}

/// Brings the transcript at `path` up to date, before it's read. Only
/// opencode's needs it: it's an export, made again now and then.
pub fn refresh(kind: Kind, path: &Path) {
    if kind == Kind::Opencode {
        crate::opencode::refresh(path);
    }
}

/// The text parts of a message's content: a string, or a list of parts
/// with `text`, of the types given.
fn texts(content: &Value, types: &[&str]) -> Option<String> {
    if let Some(s) = content.as_str() {
        return Some(s.to_string());
    }
    let parts: Vec<&str> = content
        .as_array()?
        .iter()
        .filter(|p| p["type"].as_str().is_some_and(|t| types.contains(&t)))
        .filter_map(|p| p["text"].as_str())
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// Claude Code: `user` and `assistant` lines. A tool's result comes as a
/// `user` line too, with no text: skipped. So are subagents' lines
/// (`isSidechain`), and what Claude Code adds itself (`isMeta`).
fn claude(v: &Value) -> Option<Said> {
    if v["isSidechain"].as_bool() == Some(true) || v["isMeta"].as_bool() == Some(true) {
        return None;
    }
    let content = &v["message"]["content"];
    match v["type"].as_str()? {
        "user" => texts(content, &["text"]).map(Said::Prompt),
        "assistant" => texts(content, &["text"]).map(Said::Agent),
        _ => None,
    }
}

/// Codex: its rollout file's `event_msg` lines, `user_message` and
/// `agent_message`.
fn codex(v: &Value) -> Option<Said> {
    if v["type"].as_str()? != "event_msg" {
        return None;
    }
    let p = &v["payload"];
    let message = p["message"].as_str()?.to_string();
    match p["type"].as_str()? {
        "user_message" => Some(Said::Prompt(message)),
        "agent_message" => Some(Said::Agent(message)),
        _ => None,
    }
}

/// pi: `message` lines, with the `user` or `assistant` role.
fn pi(v: &Value) -> Option<Said> {
    if v["type"].as_str()? != "message" {
        return None;
    }
    let m = &v["message"];
    let text = texts(&m["content"], &["text"])?;
    match m["role"].as_str()? {
        "user" => Some(Said::Prompt(text)),
        "assistant" => Some(Said::Agent(text)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{}/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    const SENT: &str = "Review comment from kopling.\nSecond line.";

    #[test]
    fn claude_codes_last_message_after_the_prompt_is_the_answer() {
        let said = said(Kind::ClaudeCode, &fixture("claude-transcript.jsonl"));
        assert_eq!(
            answer(&said, SENT).as_deref(),
            Some("Done: it parses the file first now.")
        );
    }

    #[test]
    fn a_prompt_typed_after_it_isnt_its_answer() {
        let said = said(Kind::ClaudeCode, &fixture("claude-transcript.jsonl"));
        assert_eq!(answer(&said, "yes hello").as_deref(), Some("Hello!"));
        assert_eq!(answer(&said, "never sent"), None);
    }

    #[test]
    fn no_answer_while_it_has_said_nothing_yet() {
        let said = vec![Said::Prompt(SENT.into())];
        assert_eq!(answer(&said, SENT), None);
        let said = vec![Said::Prompt(SENT.into()), Said::Agent("  ".into())];
        assert_eq!(answer(&said, SENT), None);
    }

    #[test]
    fn the_last_time_the_prompt_was_sent_counts() {
        let said = vec![
            Said::Prompt("p".into()),
            Said::Agent("old".into()),
            Said::Prompt("p".into()),
            Said::Agent("new".into()),
        ];
        assert_eq!(answer(&said, "p\r\n").as_deref(), Some("new"));
    }

    #[test]
    fn a_paste_claude_code_wrapped_is_found() {
        // As Claude Code 2.1.332 kept a 13-line prompt pasted in Rex.
        let line = serde_json::json!({
            "type": "user",
            "message": {"role": "user", "content": format!(
                "\n\n<pasted_content id=\"0b9d\">\n{SENT}\n</pasted_content id=\"0b9d\">\n"
            )}
        });
        let reply =
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Port 9090."}]}}"#;
        let said = said(Kind::ClaudeCode, &format!("{line}\n{reply}"));
        assert_eq!(answer(&said, SENT).as_deref(), Some("Port 9090."));
    }

    #[test]
    fn codex_and_pi_say_it_their_way() {
        let codex = r#"{"type":"event_msg","payload":{"type":"user_message","message":"p"}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[]}}
{"type":"event_msg","payload":{"type":"agent_message","message":"fixed"}}"#;
        assert_eq!(
            answer(&said(Kind::Codex, codex), "p").as_deref(),
            Some("fixed")
        );
        let pi = r#"{"type":"message","message":{"role":"user","content":[{"type":"text","text":"p"}]}}
{"type":"message","message":{"role":"assistant","content":[{"type":"thinking","thinking":"hm"},{"type":"text","text":"fixed"}]}}"#;
        assert_eq!(answer(&said(Kind::Pi, pi), "p").as_deref(), Some("fixed"));
    }
}
