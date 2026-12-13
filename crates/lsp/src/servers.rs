//! Which language server to run for each language, how to install it,
//! and the language ids servers expect.

use std::path::Path;

use kopling_syntax::Language;

/// The language families that have servers, in the order `lsp list`
/// shows them.
pub const FAMILIES: [Language; 19] = [
    Language::Rust,
    Language::JavaScript,
    Language::Python,
    Language::Go,
    Language::C,
    Language::Java,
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
];

/// A server program and its arguments.
pub(crate) type Candidate = (&'static str, &'static [&'static str]);

/// Servers to try for a language family, best first, and how to get one.
pub(crate) fn candidates(family: Language) -> (&'static [Candidate], &'static str) {
    match family {
        Language::Rust => (
            &[("rust-analyzer", &[])],
            "rustup component add rust-analyzer",
        ),
        Language::Python => (
            &[
                ("basedpyright-langserver", &["--stdio"]),
                ("pyright-langserver", &["--stdio"]),
                ("pylsp", &[]),
            ],
            "npm install -g pyright",
        ),
        Language::JavaScript => (
            &[("typescript-language-server", &["--stdio"])],
            "npm install -g typescript-language-server typescript",
        ),
        Language::Go => (
            &[("gopls", &[])],
            "go install golang.org/x/tools/gopls@latest",
        ),
        Language::C => (
            &[("clangd", &[])],
            "install clangd from your package manager or LLVM",
        ),
        Language::Java => (
            &[("jdtls", &[])],
            "install Eclipse JDT Language Server (jdtls)",
        ),
        Language::Ruby => (
            &[("ruby-lsp", &[]), ("solargraph", &["stdio"])],
            "gem install ruby-lsp",
        ),
        Language::CSharp => (
            &[("csharp-ls", &[])],
            "dotnet tool install --global csharp-ls",
        ),
        Language::Php => (
            &[("intelephense", &["--stdio"])],
            "npm install -g intelephense",
        ),
        Language::Kotlin => (
            &[
                ("kotlin-lsp", &["--stdio"]),
                ("kotlin-language-server", &[]),
            ],
            "install kotlin-lsp from github.com/Kotlin/kotlin-lsp",
        ),
        Language::Swift => (
            &[("sourcekit-lsp", &[])],
            "install the Swift toolchain from swift.org, which includes sourcekit-lsp",
        ),
        Language::Scala => (&[("metals", &[])], "cs install metals"),
        Language::Lua => (
            &[("lua-language-server", &[])],
            "install lua-language-server from your package manager",
        ),
        Language::Bash => (
            &[("bash-language-server", &["start"])],
            "npm install -g bash-language-server",
        ),
        Language::Elixir => (
            &[
                ("expert", &["--stdio"]),
                ("elixir-ls", &[]),
                ("lexical", &[]),
                ("nextls", &["--stdio"]),
            ],
            "install Expert from github.com/elixir-lang/expert",
        ),
        Language::Zig => (&[("zls", &[])], "install zls from your package manager"),
        Language::Haskell => (
            &[
                ("haskell-language-server-wrapper", &["--lsp"]),
                ("haskell-language-server", &["--lsp"]),
            ],
            "ghcup install hls",
        ),
        Language::Hcl => (
            &[("terraform-ls", &["serve"]), ("tofu-ls", &["serve"])],
            "install terraform-ls from your package manager or releases.hashicorp.com",
        ),
        Language::Sql => (&[("postgres-lsp", &[])], "cargo install postgres-lsp"),
        // Colors only: never asked for links.
        Language::Css | Language::Html | Language::Json | Language::Yaml | Language::Markdown => {
            (&[], "")
        }
        // Only family leaders reach here; the others map onto them.
        Language::TypeScript | Language::Tsx | Language::Cpp => candidates(family.family()),
    }
}

/// The id a server expects for a file's language.
pub(crate) fn language_id(path: &Path) -> &'static str {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    match ext {
        "jsx" => "javascriptreact",
        "tsx" => "typescriptreact",
        "h" | "c" => "c",
        // Both servers accept the Terraform names; tofu-ls prefers its own.
        "tf" => "terraform",
        "tfvars" => "terraform-vars",
        "tofu" => "opentofu",
        _ => match Language::from_path(path) {
            Some(Language::Rust) => "rust",
            Some(Language::Python) => "python",
            Some(Language::JavaScript) => "javascript",
            Some(Language::TypeScript) => "typescript",
            Some(Language::Tsx) => "typescriptreact",
            Some(Language::Go) => "go",
            Some(Language::Java) => "java",
            Some(Language::C) => "c",
            Some(Language::Cpp) => "cpp",
            Some(Language::Ruby) => "ruby",
            Some(Language::CSharp) => "csharp",
            Some(Language::Php) => "php",
            Some(Language::Kotlin) => "kotlin",
            Some(Language::Swift) => "swift",
            Some(Language::Scala) => "scala",
            Some(Language::Lua) => "lua",
            Some(Language::Bash) => "shellscript",
            Some(Language::Elixir) => "elixir",
            Some(Language::Zig) => "zig",
            Some(Language::Haskell) => "haskell",
            Some(Language::Hcl) => "hcl",
            Some(Language::Sql) => "sql",
            Some(Language::Css) => "css",
            Some(Language::Html) => "html",
            Some(Language::Json) => "json",
            Some(Language::Yaml) => "yaml",
            Some(Language::Markdown) => "markdown",
            None => "plaintext",
        },
    }
}
