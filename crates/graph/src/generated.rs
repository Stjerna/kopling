//! Files people don't write by hand, which the canvas hides by default.

use std::path::Path;

use git2::Repository;

/// Lock files people never edit by hand.
const LOCK_FILES: &[&str] = &[
    "Cargo.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "bun.lockb",
    "go.sum",
    "poetry.lock",
    "uv.lock",
    "Pipfile.lock",
    "Gemfile.lock",
    "composer.lock",
    "flake.lock",
    "mix.lock",
    "pubspec.lock",
    "Podfile.lock",
    "packages.lock.json",
];

pub(crate) fn is_generated(repo: &Repository, path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if LOCK_FILES.contains(&name)
        || [".min.js", ".min.css", ".map"]
            .iter()
            .any(|s| name.ends_with(s))
    {
        return true;
    }
    // Projects can mark files in .gitattributes, as GitHub's linguist reads.
    let attr = repo.get_attr_bytes(
        path,
        "linguist-generated",
        git2::AttrCheckFlags::FILE_THEN_INDEX,
    );
    match attr {
        Ok(value) => match git2::AttrValue::from_bytes(value) {
            git2::AttrValue::True => true,
            git2::AttrValue::Bytes(b) => b == b"true",
            _ => false,
        },
        Err(_) => false,
    }
}
