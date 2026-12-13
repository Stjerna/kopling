//! The languages kopling knows, and the Tree-sitter grammar and
//! tags query for each. Adding a language starts here.

use std::path::Path;
use std::sync::OnceLock;

use anyhow::{Context, Result};
use serde::Serialize;
use tree_sitter_tags::TagsConfiguration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Tsx,
    Go,
    Java,
    C,
    Cpp,
    Ruby,
    CSharp,
    Php,
    Kotlin,
    Swift,
    Scala,
    Lua,
    Bash,
    Elixir,
    Zig,
    Haskell,
    Hcl,
    Sql,
    // Colors only: no definitions or links.
    Css,
    Html,
    Json,
    Yaml,
    Markdown,
}

pub(crate) const ALL: [Language; 27] = [
    Language::Rust,
    Language::Python,
    Language::JavaScript,
    Language::TypeScript,
    Language::Tsx,
    Language::Go,
    Language::Java,
    Language::C,
    Language::Cpp,
    Language::Ruby,
    Language::CSharp,
    Language::Php,
    Language::Kotlin,
    Language::Swift,
    Language::Scala,
    Language::Lua,
    Language::Bash,
    Language::Elixir,
    Language::Zig,
    Language::Haskell,
    Language::Hcl,
    Language::Sql,
    Language::Css,
    Language::Html,
    Language::Json,
    Language::Yaml,
    Language::Markdown,
];

impl Language {
    /// Picks a language from the file extension.
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "rs" => Self::Rust,
            "py" | "pyi" => Self::Python,
            "js" | "mjs" | "cjs" | "jsx" => Self::JavaScript,
            "ts" | "mts" | "cts" => Self::TypeScript,
            "tsx" => Self::Tsx,
            "go" => Self::Go,
            "java" => Self::Java,
            // Headers are parsed as C++, which also accepts most C.
            "c" => Self::C,
            "h" | "hh" | "hpp" | "hxx" | "cc" | "cpp" | "cxx" => Self::Cpp,
            "rb" => Self::Ruby,
            "cs" => Self::CSharp,
            "php" => Self::Php,
            "kt" | "kts" => Self::Kotlin,
            "swift" => Self::Swift,
            "scala" | "sc" | "sbt" => Self::Scala,
            "lua" => Self::Lua,
            "sh" | "bash" => Self::Bash,
            "ex" | "exs" => Self::Elixir,
            "zig" | "zon" => Self::Zig,
            "hs" => Self::Haskell,
            // Terraform and OpenTofu are HCL with their own block types.
            "tf" | "tfvars" | "hcl" | "tofu" => Self::Hcl,
            "sql" => Self::Sql,
            "css" => Self::Css,
            "html" | "htm" => Self::Html,
            "json" | "jsonc" => Self::Json,
            "yaml" | "yml" => Self::Yaml,
            "md" | "markdown" => Self::Markdown,
            _ => return None,
        })
    }

    /// Picks a language from a name like the `rust` or `py` after a
    /// Markdown code fence.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        Some(match name.as_str() {
            "rust" => Self::Rust,
            "python" => Self::Python,
            "javascript" | "node" => Self::JavaScript,
            "typescript" => Self::TypeScript,
            "golang" => Self::Go,
            "c++" => Self::Cpp,
            "ruby" => Self::Ruby,
            "csharp" | "c#" => Self::CSharp,
            "kotlin" => Self::Kotlin,
            "elixir" => Self::Elixir,
            "haskell" => Self::Haskell,
            "shell" | "zsh" => Self::Bash,
            "terraform" => Self::Hcl,
            _ => return Self::from_path(Path::new(&format!("x.{name}"))),
        })
    }

    /// Languages that can use each other's names directly: JavaScript and
    /// TypeScript, and C and C++. Each is represented by one member.
    pub fn family(self) -> Self {
        match self {
            Self::TypeScript | Self::Tsx => Self::JavaScript,
            Self::Cpp => Self::C,
            other => other,
        }
    }

    /// A readable name for the language's family, like "C/C++".
    pub fn family_name(self) -> &'static str {
        match self.family() {
            Self::Rust => "Rust",
            Self::Python => "Python",
            Self::JavaScript => "JavaScript/TypeScript",
            Self::Go => "Go",
            Self::Java => "Java",
            Self::C => "C/C++",
            Self::Ruby => "Ruby",
            Self::CSharp => "C#",
            Self::Php => "PHP",
            Self::Kotlin => "Kotlin",
            Self::Swift => "Swift",
            Self::Scala => "Scala",
            Self::Lua => "Lua",
            Self::Bash => "Bash",
            Self::Elixir => "Elixir",
            Self::Zig => "Zig",
            Self::Haskell => "Haskell",
            Self::Hcl => "HCL",
            Self::Sql => "SQL",
            Self::Css => "CSS",
            Self::Html => "HTML",
            Self::Json => "JSON",
            Self::Yaml => "YAML",
            Self::Markdown => "Markdown",
            Self::TypeScript | Self::Tsx | Self::Cpp => unreachable!("not a family leader"),
        }
    }

    /// False for languages that only get colors, like CSS and JSON.
    pub fn has_symbols(self) -> bool {
        !matches!(
            self,
            Self::Css | Self::Html | Self::Json | Self::Yaml | Self::Markdown
        )
    }

    pub(crate) fn index(self) -> usize {
        ALL.iter().position(|l| *l == self).expect("listed in ALL")
    }

    fn build_config(self) -> Result<TagsConfiguration> {
        let (language, query): (tree_sitter::Language, String) = match self {
            Self::Rust => (
                tree_sitter_rust::LANGUAGE.into(),
                tree_sitter_rust::TAGS_QUERY.to_string(),
            ),
            Self::Python => (
                tree_sitter_python::LANGUAGE.into(),
                tree_sitter_python::TAGS_QUERY.to_string(),
            ),
            Self::JavaScript => (
                tree_sitter_javascript::LANGUAGE.into(),
                tree_sitter_javascript::TAGS_QUERY.to_string(),
            ),
            // The TypeScript grammar extends JavaScript, and so does its tags query.
            Self::TypeScript => (
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                format!(
                    "{}\n{}",
                    tree_sitter_javascript::TAGS_QUERY,
                    tree_sitter_typescript::TAGS_QUERY
                ),
            ),
            Self::Tsx => (
                tree_sitter_typescript::LANGUAGE_TSX.into(),
                format!(
                    "{}\n{}",
                    tree_sitter_javascript::TAGS_QUERY,
                    tree_sitter_typescript::TAGS_QUERY
                ),
            ),
            Self::Go => (
                tree_sitter_go::LANGUAGE.into(),
                tree_sitter_go::TAGS_QUERY.to_string(),
            ),
            Self::Java => (
                tree_sitter_java::LANGUAGE.into(),
                tree_sitter_java::TAGS_QUERY.to_string(),
            ),
            Self::C => (
                tree_sitter_c::LANGUAGE.into(),
                tree_sitter_c::TAGS_QUERY.to_string(),
            ),
            Self::Cpp => (
                tree_sitter_cpp::LANGUAGE.into(),
                tree_sitter_cpp::TAGS_QUERY.to_string(),
            ),
            Self::Ruby => (
                tree_sitter_ruby::LANGUAGE.into(),
                tree_sitter_ruby::TAGS_QUERY.to_string(),
            ),
            Self::CSharp => (
                tree_sitter_c_sharp::LANGUAGE.into(),
                // Upstream ends with a pattern captured as `@module`, which
                // tree-sitter-tags rejects. Drop it.
                tree_sitter_c_sharp::TAGS_QUERY
                    .lines()
                    .filter(|line| !line.trim_end().ends_with("@module"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            Self::Php => (
                tree_sitter_php::LANGUAGE_PHP.into(),
                tree_sitter_php::TAGS_QUERY.to_string(),
            ),
            // Our own queries, for grammars that ship none or don't export it.
            Self::Kotlin => (
                tree_sitter_kotlin_ng::LANGUAGE.into(),
                include_str!("../queries/kotlin/tags.scm").into(),
            ),
            Self::Swift => (
                tree_sitter_swift::LANGUAGE.into(),
                tree_sitter_swift::TAGS_QUERY.into(),
            ),
            Self::Scala => (
                tree_sitter_scala::LANGUAGE.into(),
                include_str!("../queries/scala/tags.scm").into(),
            ),
            Self::Lua => (
                tree_sitter_lua::LANGUAGE.into(),
                tree_sitter_lua::TAGS_QUERY.into(),
            ),
            Self::Bash => (
                tree_sitter_bash::LANGUAGE.into(),
                include_str!("../queries/bash/tags.scm").into(),
            ),
            Self::Elixir => (
                tree_sitter_elixir::LANGUAGE.into(),
                tree_sitter_elixir::TAGS_QUERY.into(),
            ),
            Self::Zig => (
                tree_sitter_zig::LANGUAGE.into(),
                include_str!("../queries/zig/tags.scm").into(),
            ),
            Self::Haskell => (
                tree_sitter_haskell::LANGUAGE.into(),
                include_str!("../queries/haskell/tags.scm").into(),
            ),
            Self::Hcl => (
                tree_sitter_hcl::LANGUAGE.into(),
                include_str!("../queries/hcl/tags.scm").into(),
            ),
            Self::Sql => (
                tree_sitter_sequel::LANGUAGE.into(),
                include_str!("../queries/sql/tags.scm").into(),
            ),
            Self::Css | Self::Html | Self::Json | Self::Yaml | Self::Markdown => {
                anyhow::bail!("{self:?} has no definitions to find")
            }
        };
        TagsConfiguration::new(language, &query, "")
            .with_context(|| format!("tags query for {self:?}"))
    }

    /// Compiled once per language and shared, since query compilation is slow.
    pub(crate) fn config(self) -> Result<&'static TagsConfiguration> {
        static CONFIGS: [OnceLock<Option<TagsConfiguration>>; ALL.len()] =
            [const { OnceLock::new() }; ALL.len()];
        CONFIGS[self.index()]
            .get_or_init(|| self.build_config().ok())
            .as_ref()
            .with_context(|| format!("tags query for {self:?} failed to compile"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_query_compiles() {
        for language in ALL.into_iter().filter(|l| l.has_symbols()) {
            language.build_config().unwrap();
        }
    }
}
