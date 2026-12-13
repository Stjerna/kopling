//! Syntax highlighting with each grammar's `highlights.scm` query.

use std::sync::OnceLock;

use anyhow::{Context, Result};
use serde::Serialize;
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

use crate::{ALL, Language};

/// Highlight names we color. A capture like `function.method.call` uses
/// the longest name here that it starts with, `function.method`.
pub const HIGHLIGHT_NAMES: &[&str] = &[
    "attribute",
    "boolean",
    "comment",
    "constant",
    "constant.builtin",
    "constructor",
    "escape",
    "function",
    "function.builtin",
    "function.macro",
    "function.method",
    "keyword",
    "label",
    "module",
    "number",
    "operator",
    "property",
    "punctuation",
    "punctuation.bracket",
    "punctuation.delimiter",
    "punctuation.special",
    "string",
    "string.escape",
    "string.special",
    "tag",
    "type",
    "type.builtin",
    "variable",
    "variable.builtin",
    "variable.member",
    "variable.parameter",
    // Markdown's bold and italic.
    "text.emphasis",
    "text.strong",
    // Matched so they don't fall back to the wrong name, then renamed by
    // `canonical`. `keyword.function` would otherwise tie between
    // `keyword` and `function`.
    "keyword.function",
    "keyword.operator",
    "keyword.type",
    "tag.attribute",
    // Older Neovim names that some grammars still use.
    "character",
    "conditional",
    "exception",
    "field",
    "float",
    "include",
    "method",
    "namespace",
    "parameter",
    "preproc",
    "repeat",
    "storageclass",
    // Markdown's names, from Neovim.
    "text.literal",
    "text.reference",
    "text.title",
    "text.uri",
];

/// The name the UI colors, for names that are aliases of another.
fn canonical(name: &'static str) -> &'static str {
    match name {
        "keyword.function" | "keyword.operator" | "keyword.type" => "keyword",
        "conditional" | "exception" | "include" | "preproc" | "repeat" | "storageclass" => {
            "keyword"
        }
        "tag.attribute" => "attribute",
        "character" => "string",
        "field" => "property",
        "float" => "number",
        "method" => "function.method",
        "namespace" => "module",
        "parameter" => "variable.parameter",
        "text.literal" => "string",
        "text.reference" => "property",
        "text.title" => "function",
        "text.uri" => "string.special",
        other => other,
    }
}

/// A colored stretch of one line: start and end column in UTF-16 units
/// (how JavaScript counts string length), and the highlight name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Span(pub u32, pub u32, pub &'static str);

/// Highlights a whole file and returns the spans for each line, so line
/// `n` is at index `n - 1`. Highlighting the whole file, not single lines,
/// keeps multi-line strings and comments right.
pub fn highlight_lines(language: Language, source: &[u8]) -> Result<Vec<Vec<Span>>> {
    let mut highlighter = Highlighter::new();
    // Markdown colors its text and code blocks with other grammars.
    let events =
        highlighter.highlight(config(language)?, source, None, None, |name| match name {
            "markdown_inline" => markdown_inline(),
            _ => Language::from_name(name).and_then(|l| config(l).ok()),
        })?;

    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(memchr_newlines(source).map(|i| i + 1))
        .collect();
    let mut lines: Vec<Vec<Span>> = vec![Vec::new(); line_starts.len()];
    let mut stack: Vec<&'static str> = Vec::new();

    for event in events {
        match event? {
            HighlightEvent::HighlightStart(h) => stack.push(canonical(HIGHLIGHT_NAMES[h.0])),
            HighlightEvent::HighlightEnd => {
                stack.pop();
            }
            HighlightEvent::Source { start, end } => {
                let Some(&name) = stack.last() else { continue };
                // A span can cross lines, like a block comment. Split it.
                let mut line = line_starts.partition_point(|&s| s <= start) - 1;
                let mut from = start;
                while from < end {
                    let line_start = line_starts[line];
                    let line_end = line_starts
                        .get(line + 1)
                        .map_or(source.len(), |&next| next - 1);
                    let to = end.min(line_end);
                    if to > from {
                        lines[line].push(Span(
                            utf16_len(&source[line_start..from]),
                            utf16_len(&source[line_start..to]),
                            name,
                        ));
                    }
                    line += 1;
                    match line_starts.get(line) {
                        Some(&next) => from = next.max(from),
                        None => break,
                    }
                }
            }
        }
    }
    Ok(lines)
}

fn memchr_newlines(source: &[u8]) -> impl Iterator<Item = usize> + '_ {
    source
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .map(|(i, _)| i)
}

fn utf16_len(bytes: &[u8]) -> u32 {
    String::from_utf8_lossy(bytes).encode_utf16().count() as u32
}

/// Compiled once per language and shared, since query compilation is slow.
fn config(language: Language) -> Result<&'static HighlightConfiguration> {
    static CONFIGS: [OnceLock<Option<HighlightConfiguration>>; ALL.len()] =
        [const { OnceLock::new() }; ALL.len()];
    CONFIGS[language.index()]
        .get_or_init(|| build_config(language).ok())
        .as_ref()
        .with_context(|| format!("highlight query for {language:?} failed to compile"))
}

/// Markdown's second grammar, for the text inside each block.
fn markdown_inline() -> Option<&'static HighlightConfiguration> {
    static CONFIG: OnceLock<Option<HighlightConfiguration>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            configure(
                tree_sitter_md::INLINE_LANGUAGE.into(),
                "markdown_inline",
                tree_sitter_md::HIGHLIGHT_QUERY_INLINE,
                tree_sitter_md::INJECTION_QUERY_INLINE,
                "",
            )
            .ok()
        })
        .as_ref()
}

fn build_config(language: Language) -> Result<HighlightConfiguration> {
    use Language::*;
    // Some queries build on another: TypeScript on JavaScript, C++ on C.
    let js = tree_sitter_javascript::HIGHLIGHT_QUERY;
    let jsx = tree_sitter_javascript::JSX_HIGHLIGHT_QUERY;
    let ts = tree_sitter_typescript::HIGHLIGHTS_QUERY;
    let (lang, highlights, locals): (tree_sitter::Language, String, &str) = match language {
        Rust => (
            tree_sitter_rust::LANGUAGE.into(),
            tree_sitter_rust::HIGHLIGHTS_QUERY.into(),
            "",
        ),
        Python => (
            tree_sitter_python::LANGUAGE.into(),
            tree_sitter_python::HIGHLIGHTS_QUERY.into(),
            "",
        ),
        JavaScript => (
            tree_sitter_javascript::LANGUAGE.into(),
            format!("{jsx}\n{js}"),
            tree_sitter_javascript::LOCALS_QUERY,
        ),
        TypeScript => (
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            format!("{ts}\n{js}"),
            tree_sitter_typescript::LOCALS_QUERY,
        ),
        Tsx => (
            tree_sitter_typescript::LANGUAGE_TSX.into(),
            format!("{ts}\n{jsx}\n{js}"),
            tree_sitter_typescript::LOCALS_QUERY,
        ),
        Go => (
            tree_sitter_go::LANGUAGE.into(),
            tree_sitter_go::HIGHLIGHTS_QUERY.into(),
            "",
        ),
        Java => (
            tree_sitter_java::LANGUAGE.into(),
            tree_sitter_java::HIGHLIGHTS_QUERY.into(),
            "",
        ),
        C => (
            tree_sitter_c::LANGUAGE.into(),
            tree_sitter_c::HIGHLIGHT_QUERY.into(),
            "",
        ),
        Cpp => (
            tree_sitter_cpp::LANGUAGE.into(),
            format!(
                "{}\n{}",
                tree_sitter_cpp::HIGHLIGHT_QUERY,
                tree_sitter_c::HIGHLIGHT_QUERY
            ),
            "",
        ),
        Ruby => (
            tree_sitter_ruby::LANGUAGE.into(),
            tree_sitter_ruby::HIGHLIGHTS_QUERY.into(),
            tree_sitter_ruby::LOCALS_QUERY,
        ),
        CSharp => (
            tree_sitter_c_sharp::LANGUAGE.into(),
            tree_sitter_c_sharp::HIGHLIGHTS_QUERY.into(),
            // Its locals query sits behind a build flag in this crate version.
            "",
        ),
        Php => (
            tree_sitter_php::LANGUAGE_PHP.into(),
            tree_sitter_php::HIGHLIGHTS_QUERY.into(),
            "",
        ),
        Kotlin => (
            tree_sitter_kotlin_ng::LANGUAGE.into(),
            include_str!("../queries/kotlin/highlights.scm").into(),
            "",
        ),
        Swift => (
            tree_sitter_swift::LANGUAGE.into(),
            tree_sitter_swift::HIGHLIGHTS_QUERY.into(),
            tree_sitter_swift::LOCALS_QUERY,
        ),
        Scala => (
            tree_sitter_scala::LANGUAGE.into(),
            tree_sitter_scala::HIGHLIGHTS_QUERY.into(),
            tree_sitter_scala::LOCALS_QUERY,
        ),
        Lua => (
            tree_sitter_lua::LANGUAGE.into(),
            tree_sitter_lua::HIGHLIGHTS_QUERY.into(),
            tree_sitter_lua::LOCALS_QUERY,
        ),
        Bash => (
            tree_sitter_bash::LANGUAGE.into(),
            tree_sitter_bash::HIGHLIGHT_QUERY.into(),
            "",
        ),
        Elixir => (
            tree_sitter_elixir::LANGUAGE.into(),
            tree_sitter_elixir::HIGHLIGHTS_QUERY.into(),
            "",
        ),
        Zig => (
            tree_sitter_zig::LANGUAGE.into(),
            tree_sitter_zig::HIGHLIGHTS_QUERY.into(),
            "",
        ),
        Haskell => (
            tree_sitter_haskell::LANGUAGE.into(),
            include_str!("../queries/haskell/highlights.scm").into(),
            "",
        ),
        Hcl => (
            tree_sitter_hcl::LANGUAGE.into(),
            include_str!("../queries/hcl/highlights.scm").into(),
            "",
        ),
        Sql => (
            tree_sitter_sequel::LANGUAGE.into(),
            tree_sitter_sequel::HIGHLIGHTS_QUERY.into(),
            "",
        ),
        Css => (
            tree_sitter_css::LANGUAGE.into(),
            tree_sitter_css::HIGHLIGHTS_QUERY.into(),
            "",
        ),
        Html => (
            tree_sitter_html::LANGUAGE.into(),
            tree_sitter_html::HIGHLIGHTS_QUERY.into(),
            "",
        ),
        Json => (
            tree_sitter_json::LANGUAGE.into(),
            tree_sitter_json::HIGHLIGHTS_QUERY.into(),
            "",
        ),
        Yaml => (
            tree_sitter_yaml::LANGUAGE.into(),
            tree_sitter_yaml::HIGHLIGHTS_QUERY.into(),
            "",
        ),
        // Fenced code is left uncolored for its own language to color.
        // Upstream colors it as text and resets the inside with `@none`,
        // which tree-sitter-highlight doesn't support.
        Markdown => (
            tree_sitter_md::LANGUAGE.into(),
            tree_sitter_md::HIGHLIGHT_QUERY_BLOCK
                .replace("(fenced_code_block)\n", "")
                .replace("(code_fence_content) @none", ""),
            "",
        ),
    };
    let injections = match language {
        // Markdown's text is in unnamed children of `inline`, which
        // injections skip unless told otherwise.
        Markdown => tree_sitter_md::INJECTION_QUERY_BLOCK.replace(
            "(#set! injection.language \"markdown_inline\")",
            "(#set! injection.language \"markdown_inline\")\n  (#set! injection.include-children)",
        ),
        _ => String::new(),
    };
    configure(
        lang,
        &format!("{language:?}"),
        &highlights,
        &injections,
        locals,
    )
}

fn configure(
    lang: tree_sitter::Language,
    name: &str,
    highlights: &str,
    injections: &str,
    locals: &str,
) -> Result<HighlightConfiguration> {
    // Neovim's `#lua-match?` is unknown here and would match everything.
    // The patterns in use are also valid regexes.
    let highlights = highlights.replace("#lua-match?", "#match?");
    let mut config = HighlightConfiguration::new(lang, name, &highlights, injections, locals)
        .with_context(|| format!("highlight query for {name}"))?;
    config.configure(HIGHLIGHT_NAMES);
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_query_compiles() {
        for language in ALL {
            build_config(language).unwrap();
        }
    }

    #[test]
    fn rust_lines_get_spans() {
        let src = "fn add(a: u32) -> u32 {\n    // sum\n    a + 1\n}\n";
        let lines = highlight_lines(Language::Rust, src.as_bytes()).unwrap();
        let kinds = |line: usize| -> Vec<(&str, &str)> {
            let text = src.lines().nth(line).unwrap();
            lines[line]
                .iter()
                .map(|Span(s, e, k)| (&text[*s as usize..*e as usize], *k))
                .collect()
        };
        let first = kinds(0);
        assert!(first.contains(&("fn", "keyword")), "{first:?}");
        assert!(first.contains(&("add", "function")), "{first:?}");
        assert!(first.contains(&("u32", "type.builtin")), "{first:?}");
        assert_eq!(kinds(1), [("// sum", "comment")]);
        assert!(
            kinds(2).contains(&("1", "constant.builtin")),
            "{:?}",
            kinds(2)
        );
    }

    #[test]
    fn newer_languages_color_keywords_and_functions() {
        let cases = [
            (Language::Kotlin, "fun run() { helper() }", "fun", "helper"),
            (Language::Swift, "func run() { helper() }", "func", "helper"),
            (Language::Scala, "def run() = helper()", "def", "helper"),
            (
                Language::Lua,
                "local function run() helper() end",
                "local",
                "helper",
            ),
            (
                Language::Bash,
                "run() { if true; then helper; fi; }",
                "if",
                "helper",
            ),
            (Language::Elixir, "def run, do: helper()", "def", "helper"),
            (Language::Zig, "fn run() void { helper(); }", "fn", "helper"),
            (
                Language::Haskell,
                "run = let x = 1 in helper x",
                "let",
                "helper",
            ),
            (
                Language::Hcl,
                "resource \"a\" \"b\" { x = helper(var.y) }",
                "resource",
                "helper",
            ),
            (
                Language::Sql,
                "SELECT helper(id) FROM users",
                "SELECT",
                "helper",
            ),
        ];
        for (language, src, keyword, function) in cases {
            let lines = highlight_lines(language, src.as_bytes()).unwrap();
            let kinds: Vec<(&str, &str)> = lines[0]
                .iter()
                .map(|Span(s, e, k)| (&src[*s as usize..*e as usize], *k))
                .collect();
            assert!(
                kinds.contains(&(keyword, "keyword")),
                "{language:?}: {kinds:?}"
            );
            assert!(
                kinds
                    .iter()
                    .any(|(t, k)| *t == function && k.starts_with("function")),
                "{language:?}: {kinds:?}"
            );
        }
    }

    /// Each line's colored text and highlight name.
    fn kinds(language: Language, src: &str) -> Vec<Vec<(&str, &'static str)>> {
        let lines = highlight_lines(language, src.as_bytes()).unwrap();
        src.lines()
            .zip(lines)
            .map(|(text, spans)| {
                spans
                    .iter()
                    .map(|Span(s, e, k)| (&text[*s as usize..*e as usize], *k))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn yaml_colors_keys_and_values() {
        let lines = kinds(Language::Yaml, "name: test # note\nport: 8080\n");
        assert!(lines[0].contains(&("name", "property")), "{lines:?}");
        assert!(lines[0].contains(&("test", "string")), "{lines:?}");
        assert!(lines[0].contains(&("# note", "comment")), "{lines:?}");
        assert!(lines[1].contains(&("8080", "number")), "{lines:?}");
    }

    #[test]
    fn markdown_colors_text_and_code_blocks() {
        let src =
            "---\ntitle: Hi\n---\n# Intro\nRun `make` and **go**.\n```rust\nfn main() {}\n```\n";
        let lines = kinds(Language::Markdown, src);
        // Front matter is YAML.
        assert!(lines[1].contains(&("title", "property")), "{lines:?}");
        assert!(lines[3].contains(&("Intro", "function")), "{lines:?}");
        assert!(lines[4].contains(&("make", "string")), "{lines:?}");
        assert!(lines[4].contains(&("go", "text.strong")), "{lines:?}");
        // The code block is colored as Rust.
        assert!(lines[6].contains(&("fn", "keyword")), "{lines:?}");
    }

    #[test]
    fn multi_line_comment_is_split_per_line_in_utf16() {
        let src = "/* é\nabc */\nx";
        let lines = highlight_lines(Language::JavaScript, src.as_bytes()).unwrap();
        // `é` is 2 bytes but 1 UTF-16 unit, so line 1 is 4 units long.
        assert_eq!(lines[0], [Span(0, 4, "comment")]);
        assert_eq!(lines[1], [Span(0, 6, "comment")]);
    }
}
