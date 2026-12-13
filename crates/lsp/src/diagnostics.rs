//! Errors and warnings that a language server reports on a file.

use serde::Serialize;
use serde_json::Value;

/// One error or warning, as a language server reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    /// Where it starts, from 1.
    pub line: u32,
    /// Where it ends, from 1. The same as `line` for most.
    pub end_line: u32,
    pub severity: Severity,
    pub message: String,
    /// What found it, like `rustc`, `clippy` or `ts`.
    pub source: Option<String>,
    /// Its code, like `E0308` or `2322`.
    pub code: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

/// The errors and warnings in a list of LSP diagnostics. Information
/// and hints are left out: too many, and seldom worth a look.
pub fn parse(items: &[Value]) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = items.iter().filter_map(parse_one).collect();
    out.sort_by(|a, b| (a.line, a.severity, &a.message).cmp(&(b.line, b.severity, &b.message)));
    out.dedup();
    out
}

fn parse_one(item: &Value) -> Option<Diagnostic> {
    // LSP leaves a missing severity to the client. Editors show it as an
    // error.
    let severity = match item["severity"].as_u64() {
        None | Some(1) => Severity::Error,
        Some(2) => Severity::Warning,
        _ => return None,
    };
    let start = item["range"]["start"]["line"].as_u64()?;
    let end = item["range"]["end"]["line"].as_u64().unwrap_or(start);
    let message = item["message"].as_str()?.trim();
    if message.is_empty() {
        return None;
    }
    let code = match &item["code"] {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    };
    Some(Diagnostic {
        line: start as u32 + 1,
        end_line: end.max(start) as u32 + 1,
        severity,
        message: message.to_string(),
        source: item["source"].as_str().map(str::to_string),
        code,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_errors_and_warnings() {
        let items = [
            json!({
                "range": { "start": { "line": 4, "character": 2 }, "end": { "line": 5, "character": 0 } },
                "severity": 1, "source": "rustc", "code": "E0308",
                "message": "mismatched types",
            }),
            json!({
                "range": { "start": { "line": 1, "character": 0 }, "end": { "line": 1, "character": 3 } },
                "severity": 2, "source": "ts", "code": 6133,
                "message": "'x' is declared but its value is never read.",
            }),
            // A hint and an info: left out.
            json!({ "range": { "start": { "line": 1, "character": 0 } }, "severity": 4, "message": "unused" }),
            json!({ "range": { "start": { "line": 1, "character": 0 } }, "severity": 3, "message": "note" }),
            // No severity: an error.
            json!({ "range": { "start": { "line": 9, "character": 0 } }, "message": "  broken \n" }),
            // No message: skipped.
            json!({ "range": { "start": { "line": 9, "character": 0 } }, "severity": 1 }),
        ];
        let found = parse(&items);
        assert_eq!(
            found,
            [
                Diagnostic {
                    line: 2,
                    end_line: 2,
                    severity: Severity::Warning,
                    message: "'x' is declared but its value is never read.".into(),
                    source: Some("ts".into()),
                    code: Some("6133".into()),
                },
                Diagnostic {
                    line: 5,
                    end_line: 6,
                    severity: Severity::Error,
                    message: "mismatched types".into(),
                    source: Some("rustc".into()),
                    code: Some("E0308".into()),
                },
                Diagnostic {
                    line: 10,
                    end_line: 10,
                    severity: Severity::Error,
                    message: "broken".into(),
                    source: None,
                    code: None,
                },
            ]
        );
    }

    #[test]
    fn drops_the_same_one_twice() {
        let item = json!({
            "range": { "start": { "line": 0, "character": 0 } },
            "severity": 2, "message": "twice",
        });
        assert_eq!(parse(&[item.clone(), item]).len(), 1);
    }
}
