//! Which changed files are tests, and the code each test is for.
//!
//! A test is known by its path, like `tests/**` or `*_test.*`. It finds
//! its code by name: `invoice_test.go` tests `invoice.go`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

use globset::{GlobBuilder, GlobMatcher};

/// Paths of tests. Fixtures, mocks and stories count as tests too.
///
/// A pattern in lower case ignores case: `*.test.*` matches `App.TEST.ts`.
/// One with a capital letter matches case exactly: `*Test.*` matches
/// `UserTest.java`, but not `latest.js`. A pattern with no slash matches
/// the file name, in any folder.
const PATTERNS: &[&str] = &[
    "**/test/**",
    "**/tests/**",
    "**/__tests__/**",
    "**/spec/**",
    "**/testing/**",
    "**/testdata/**",
    "**/fixtures/**",
    "**/__mocks__/**",
    "test_*.*",
    "*_test.*",
    "*.test.*",
    "*_spec.*",
    "*.spec.*",
    "*Test.*",
    "*Tests.*",
    "*Spec.*",
    "*IT.java",
    "*.mock.*",
    "*.stories.*",
    "conftest.py",
];

/// Names too common to pair a test by: `index.test.ts` tests no one file.
const GENERIC_STEMS: &[&str] = &[
    "index", "mod", "lib", "main", "__init__", "init", "app", "conftest", "test", "tests", "spec",
    "setup", "helpers", "utils", "common", "fixtures", "support",
];

/// Folder names that say nothing about what code is about. Pairing by name
/// ignores them when it compares folders.
const PLAIN_DIRS: &[&str] = &[
    "src",
    "lib",
    "test",
    "tests",
    "spec",
    "__tests__",
    "testing",
    "main",
    "java",
    "kotlin",
    "scala",
];

struct Rule {
    glob: GlobMatcher,
    name_only: bool,
}

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    PATTERNS
        .iter()
        .map(|pattern| Rule {
            glob: GlobBuilder::new(pattern)
                .literal_separator(true)
                .case_insensitive(!pattern.chars().any(char::is_uppercase))
                .build()
                .expect("the test patterns are valid")
                .compile_matcher(),
            name_only: !pattern.contains('/'),
        })
        .collect()
});

/// Whether `path`, relative to the repo root, is a test.
pub fn is_test(path: &Path) -> bool {
    let full = path.to_string_lossy();
    let name = file_name(&full);
    RULES.iter().any(|rule| {
        rule.glob
            .is_match(if rule.name_only { name } else { &full })
    })
}

/// For each path, the index of the code it tests, among `paths`. `None`
/// for code, and for tests with no code that matches their name.
pub fn pair(paths: &[&Path]) -> Vec<Option<usize>> {
    let full: Vec<String> = paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let test: Vec<bool> = paths.iter().map(|p| is_test(p)).collect();
    // Code files by their name up to the first dot, in lower case.
    let mut by_base: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, path) in full.iter().enumerate().filter(|&(i, _)| !test[i]) {
        by_base
            .entry(base(path).to_lowercase())
            .or_default()
            .push(i);
    }
    (0..paths.len())
        .map(|i| {
            if !test[i] {
                return None;
            }
            let stem = test_stem(&full[i])?;
            let candidates = by_base.get(&stem.to_lowercase())?;
            closest(&full[i], candidates, &full)
        })
        .collect()
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The file name up to its first dot: `invoice` for `invoice.test.ts`.
fn base(path: &str) -> &str {
    let name = file_name(path);
    name.split('.').next().unwrap_or(name)
}

/// The name of the code a test is for: its name without the test marks.
/// `None` when that is too common to tell one file.
fn test_stem(path: &str) -> Option<&str> {
    let mut stem = base(path);
    stem = stem.strip_prefix("test_").unwrap_or(stem);
    for suffix in ["_test", "_tests", "_spec", "Tests", "Test", "Spec", "IT"] {
        if let Some(s) = stem.strip_suffix(suffix).filter(|s| !s.is_empty()) {
            stem = s;
            break;
        }
    }
    let generic = GENERIC_STEMS.iter().any(|g| g.eq_ignore_ascii_case(stem));
    (!stem.is_empty() && !generic).then_some(stem)
}

/// The candidate that sits closest to `test`: most folder names in common,
/// then the same extension, then the shortest path between them.
fn closest(test: &str, candidates: &[usize], paths: &[String]) -> Option<usize> {
    let dirs = |path: &str| -> Vec<String> {
        let mut parts: Vec<&str> = path.split('/').collect();
        parts.pop();
        parts
            .into_iter()
            .filter(|d| !PLAIN_DIRS.contains(d))
            .map(str::to_string)
            .collect()
    };
    let ext = |path: &str| file_name(path).rsplit('.').next().map(str::to_string);
    let test_dirs = dirs(test);
    let test_parts: Vec<&str> = test.split('/').collect();
    candidates.iter().copied().max_by_key(|&i| {
        let path = &paths[i];
        let shared = dirs(path).iter().filter(|d| test_dirs.contains(d)).count();
        let parts: Vec<&str> = path.split('/').collect();
        let common = test_parts
            .iter()
            .zip(&parts)
            .take_while(|(a, b)| a == b)
            .count();
        let distance = test_parts.len() + parts.len() - 2 * common;
        // Ties go to the first candidate, so negate the order key.
        (
            shared,
            ext(path) == ext(test),
            std::cmp::Reverse(distance),
            std::cmp::Reverse(i),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs<'a>(paths: &[&'a str]) -> Vec<Option<&'a str>> {
        let refs: Vec<&Path> = paths.iter().map(Path::new).collect();
        pair(&refs)
            .into_iter()
            .map(|p| p.map(|i| paths[i]))
            .collect()
    }

    #[test]
    fn knows_tests_by_their_path() {
        let cases = [
            ("src/test/java/com/acme/UserControllerTest.java", true),
            ("internal/billing/invoice_test.go", true),
            ("ui/src/App.test.tsx", true),
            ("tests/test_invoice.py", true),
            ("crates/git/tests/actions.rs", true),
            ("spec/fixtures/orders.json", true),
            ("src/Button.stories.tsx", true),
            ("conftest.py", true),
            ("src/lib.rs", false),
            ("ui/src/App.tsx", false),
            // A capital letter matches exactly.
            ("src/latest.js", false),
            ("src/Tests.rs", true),
            ("src/keyboard.ts", false),
        ];
        for (path, want) in cases {
            assert_eq!(is_test(Path::new(path)), want, "{path}");
        }
    }

    #[test]
    fn pairs_tests_by_name() {
        let got = pairs(&[
            "internal/billing/invoice_test.go",
            "internal/billing/invoice.go",
            "tests/acme/test_cart.py",
            "src/acme/cart.py",
            "src/other/cart.py",
            "src/test/java/com/acme/UserServiceTest.java",
            "src/main/java/com/acme/UserService.java",
            "ui/src/index.test.ts",
            "ui/src/index.ts",
        ]);
        assert_eq!(got[0], Some("internal/billing/invoice.go"));
        assert_eq!(got[1], None);
        assert_eq!(got[2], Some("src/acme/cart.py"));
        assert_eq!(got[5], Some("src/main/java/com/acme/UserService.java"));
        // `index` is too common a name to pair by.
        assert_eq!(got[7], None);
    }

    #[test]
    fn pairs_rust_integration_tests() {
        let got = pairs(&["crates/git/tests/actions.rs", "crates/git/src/actions.rs"]);
        assert_eq!(got[0], Some("crates/git/src/actions.rs"));
    }
}
