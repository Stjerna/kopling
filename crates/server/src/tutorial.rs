//! The tutorial: a guided tour of the canvas on demo repos.
//!
//! The demos are the same scripts the screenshots and end-to-end tests
//! use, built into the binary. Each start builds them afresh in
//! [`kopling_dirs::tutorial_dir`], and drops comments and summaries left there before.
//! The recipes demo gets a summary, as an agent would write it, for the
//! tour's Summary step.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use kopling_git::DiffRange;
use kopling_summary::{Change, Flag, Input, Level, Step, StepFile};
use serde::Deserialize;

const RECIPES: &str = include_str!("../../../scripts/screenshots/demo-repo.sh");
const CONTRACTS: &str = include_str!("../../../scripts/contracts-demo.sh");

/// The file the live step changes, in the recipes demo.
const TOUCHED: &str = "recipes/src/lib/scale.ts";

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Demo {
    /// A TypeScript app, on a branch of four commits. Part 1 of the tour.
    Recipes,
    /// Four repos whose API calls link through OpenAPI contracts. Part 2.
    Contracts,
}

impl Demo {
    fn script(self) -> &'static str {
        match self {
            Self::Recipes => RECIPES,
            Self::Contracts => CONTRACTS,
        }
    }

    /// The repos the tour opens, in canvas order.
    fn repos(self) -> &'static [&'static str] {
        match self {
            Self::Recipes => &["recipes"],
            Self::Contracts => &["web", "bff", "orders-contract", "core"],
        }
    }
}

/// Builds `demo` afresh and returns its repos.
pub fn build(demo: Demo) -> Result<Vec<PathBuf>> {
    let dir = kopling_dirs::tutorial_dir().context("could not find a data folder")?;
    build_in(&dir, demo)?;
    if let Ok(store) = kopling_comments::Store::open() {
        store.delete_under(&dir)?;
    }
    if let Ok(store) = kopling_summary::Store::open() {
        store.delete_under(&dir)?;
        if demo == Demo::Recipes {
            write_summary(&store, &dir.join("recipes"))?;
        }
    }
    Ok(demo.repos().iter().map(|r| dir.join(r)).collect())
}

/// The summary of the recipes branch, with a file to check.
fn write_summary(store: &kopling_summary::Store, repo: &Path) -> Result<()> {
    let change = Change::read(
        repo,
        &DiffRange::Branch {
            base: "main".into(),
        },
    )?;
    let input = Input {
        body: "Adds a **shopping list**: pick recipes and how many people, and it adds up what to buy.\n\n\
               - [scaleRecipe](src/lib/scale.ts#L11-L18) scales a recipe to the number of people.\n\
               - [buildList](src/lib/shopping.ts#L25-L27) adds up the same ingredient across recipes.\n\
               - [ShoppingList](src/pages/ShoppingList.tsx) shows the list, with a box to tick per item.\n\
               - [formatAmount](src/lib/units.ts#L11-L14) takes a locale now."
            .into(),
        flags: vec![
            Flag {
                path: "src/lib/scale.ts".into(),
                line: Some(4),
                reason: "roundAmount rounds anything under 0.25 down to 0, so a pinch of salt can drop off the list."
                    .into(),
                level: Level::Must,
            },
            Flag {
                path: "src/lib/units.ts".into(),
                line: Some(11),
                reason: "formatAmount's signature changed. I didn't check every caller.".into(),
                level: Level::Look,
            },
        ],
        steps: vec![
            step(
                "Scale a recipe",
                "Amounts follow the number of people.",
                &["src/lib/scale.ts", "src/components/ServingsPicker.tsx", "src/pages/RecipeView.tsx"],
            ),
            step(
                "Build the list",
                "Adds up the same ingredient across recipes, and keeps the ticks.",
                &["src/lib/shopping.ts", "src/lib/listStore.ts", "src/lib/recipes.ts"],
            ),
            step(
                "Show the list",
                "A page with a box to tick per item.",
                &["src/pages/ShoppingList.tsx", "src/components/Checkbox.tsx", "src/main.tsx"],
            ),
            step(
                "Amounts in your language",
                "formatAmount takes a locale.",
                &["src/lib/units.ts", "README.md"],
            ),
            step(
                "Tests",
                "Scaling and adding up.",
                &["src/lib/scale.test.ts", "src/lib/shopping.test.ts"],
            ),
        ],
    };
    store.set(&change.key, &change.writer("the tour"), input)?;
    Ok(())
}

/// A step of the tour's summary, with whole files.
fn step(title: &str, why: &str, files: &[&str]) -> Step {
    Step {
        title: title.into(),
        why: why.into(),
        files: files
            .iter()
            .map(|p| StepFile {
                path: (*p).into(),
                lines: None,
            })
            .collect(),
        notes: Vec::new(),
    }
}

fn build_in(dir: &Path, demo: Demo) -> Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("could not create {}", dir.display()))?;
    let mut child = Command::new("bash")
        .args(["-s", "--"])
        .arg(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not run bash to build the demo")?;
    child
        .stdin
        .take()
        .context("could not write to bash")?
        .write_all(demo.script().as_bytes())?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        bail!(
            "could not build the demo: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

/// Changes a file in the recipes demo, so live mode has something to show.
pub fn touch() -> Result<()> {
    let dir = kopling_dirs::tutorial_dir().context("could not find a data folder")?;
    let file = dir.join(TOUCHED);
    let mut text = std::fs::read_to_string(&file)
        .with_context(|| format!("could not read {}", file.display()))?;
    text.push_str("\n// Amounts round to the nearest quarter.\n");
    std::fs::write(&file, text).with_context(|| format!("could not write {}", file.display()))
}

// Whether the user was offered the tour. Kept next to the recent repos, so
// the offer shows once, like the GitHub prompt.

fn asked_file(state_dir: &Path) -> PathBuf {
    state_dir.join("tutorial-asked")
}

pub fn asked(state_dir: &Path) -> bool {
    asked_file(state_dir).exists()
}

pub fn mark_asked(state_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(state_dir)?;
    std::fs::write(asked_file(state_dir), "")?;
    Ok(())
}

/// Offers the tour only on a fresh install: someone who has opened a repo
/// before knows their way around. Call it when the server starts, before
/// a repo lands in the recent list.
pub fn start(state_dir: &Path) -> Result<()> {
    if state_dir.join("recent.json").exists() && !asked(state_dir) {
        mark_asked(state_dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(repo: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(args)
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    fn builds_the_recipes_demo_on_a_branch() {
        let dir = tempfile::tempdir().unwrap();
        build_in(dir.path(), Demo::Recipes).unwrap();
        let repo = dir.path().join("recipes");
        assert_eq!(
            git(&repo, &["branch", "--show-current"]).trim(),
            "shopping-list"
        );
        let changed = git(&repo, &["diff", "--name-only", "main...HEAD"]);
        // The parts bar needs 6 or more files.
        assert!(changed.lines().count() >= 6, "{changed}");
    }

    #[test]
    fn the_recipes_demo_gets_a_summary_that_flags_a_file() {
        let dir = tempfile::tempdir().unwrap();
        build_in(dir.path(), Demo::Recipes).unwrap();
        let repo = dir.path().join("recipes");
        let store = kopling_summary::Store::at(dir.path().join("summaries.json"));
        write_summary(&store, &repo).unwrap();
        let change = Change::read(
            &repo,
            &DiffRange::Branch {
                base: "main".into(),
            },
        )
        .unwrap();
        let summary = store.get(&change.key).unwrap().unwrap();
        // Every link and flag names a file the branch changed.
        assert!(
            change
                .unchanged(summary.flags.iter().map(|f| f.path.as_str()))
                .is_empty()
        );
        assert!(
            change
                .unchanged(summary.mentioned().iter().map(String::as_str))
                .is_empty()
        );
        assert_eq!(summary.flags[0].level, Level::Must);
    }

    #[test]
    fn builds_the_contracts_demo_with_uncommitted_changes() {
        let dir = tempfile::tempdir().unwrap();
        build_in(dir.path(), Demo::Contracts).unwrap();
        for repo in Demo::Contracts.repos() {
            let status = git(&dir.path().join(repo), &["status", "--porcelain"]);
            assert!(!status.is_empty(), "{repo} has no changes");
        }
    }

    #[test]
    fn a_fresh_install_is_offered_the_tour() {
        let dir = tempfile::tempdir().unwrap();
        start(dir.path()).unwrap();
        assert!(!asked(dir.path()));
    }

    #[test]
    fn someone_who_used_kopling_before_is_not() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("recent.json"), "[]").unwrap();
        start(dir.path()).unwrap();
        assert!(asked(dir.path()));
    }
}
