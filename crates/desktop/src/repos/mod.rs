//! Several repos on one canvas: each repo gets a key in front of its
//! paths, a box on the canvas and a chip in the top bar, each with its
//! own range. API calls link code across them.
//!
//! - [`workspace`]: keys, paths, and the graphs in one. No GPUI.
//! - [`contracts`]: API calls linked to the code that serves them. No GPUI.
//! - [`strip`]: the repo chips in the top bar, and **+ Add repo**.
//!
//! The model's part is here too: which repo a canvas path is in, where
//! to read it from, and adding or taking off a repo.

pub mod contracts;
pub mod strip;
pub mod workspace;

use gpui_kit::*;

use crate::graph::DiffRange;
use crate::repo::model::{Model, Source};

/// Where to read a canvas path from: its repo, its path there, and the
/// range that shows for it.
#[derive(Clone, Debug, PartialEq)]
pub struct At {
    /// The repo's index in the tab.
    pub index: usize,
    /// The repo's folder, as it was opened: the `repo` of a request.
    pub repo: String,
    /// The path in that repo.
    pub path: String,
    pub range: DiffRange,
}

impl Model {
    /// Each repo's path and the range asked for it, for a load.
    pub(crate) fn sources(&self) -> Vec<(String, Option<DiffRange>)> {
        self.repos
            .iter()
            .map(|r| (r.path.clone(), r.asked.clone()))
            .collect()
    }

    /// Whether the tab shows more than one repo.
    pub fn several(&self) -> bool {
        self.repos.len() > 1
    }

    /// The index of the repo `path`, a canvas path, is in.
    pub fn part_of(&self, path: &str) -> Option<usize> {
        let keys: Vec<&str> = self.repos.iter().map(|r| r.key.as_str()).collect();
        workspace::part_of(&keys, path)
    }

    /// Where to read the canvas path `path` from.
    pub fn at(&self, path: &str) -> Option<At> {
        let index = self.part_of(path)?;
        let repo = &self.repos[index];
        Some(At {
            index,
            repo: repo.path.clone(),
            path: workspace::own(&repo.key, path).to_string(),
            range: repo.range.clone().unwrap_or_default(),
        })
    }

    /// The repo the selected file is in, or the first one.
    pub fn active_repo(&self) -> usize {
        self.selected
            .as_deref()
            .and_then(|p| self.part_of(p))
            .unwrap_or(0)
    }

    /// The repo at `index`, or the first one.
    pub fn repo_at(&self, index: usize) -> &Source {
        self.repos.get(index).unwrap_or(&self.repos[0])
    }

    /// The name the tab shows: the repos' names, joined with " + ".
    pub fn tab_name(&self) -> SharedString {
        let names: Vec<&str> = self.repos.iter().map(|r| r.name.as_ref()).collect();
        names.join(" + ").into()
    }

    /// Adds repos to this canvas. One that shows already stays as it is.
    /// The others keep the range they show.
    pub fn add_repos(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let mut added = false;
        for path in paths {
            if self.repos.iter().any(|r| r.path == path) {
                continue;
            }
            self.keep_ranges();
            self.repos.push(Source::new(path, None));
            added = true;
        }
        if added {
            self.after_repos_changed(cx);
        }
    }

    /// Takes repo `index` off the canvas. The last one stays.
    pub fn remove_repo(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.repos.len() < 2 || index >= self.repos.len() {
            return;
        }
        self.keep_ranges();
        self.repos.remove(index);
        self.after_repos_changed(cx);
    }

    /// Each repo's range stays as it shows now, through the next load.
    pub(crate) fn keep_ranges(&mut self) {
        for r in &mut self.repos {
            if r.asked.is_none() {
                r.asked = r.range.clone();
            }
        }
    }

    fn after_repos_changed(&mut self, cx: &mut Context<Self>) {
        // Keys change with the set: the selection and the open files'
        // paths no longer hold.
        self.selected = None;
        self.opened.clear();
        self.expanded.clear();
        self.close_range(cx);
        self.steps.reset();
        self.filters.refits += 1;
        self.reload(cx);
        self.remember_canvas(cx);
        cx.notify();
    }
}

/// The repo whose box title is at `(x, y)` on the canvas, if any: a
/// click there opens its range drawer.
pub fn title_at(world: &crate::world::World, x: f32, y: f32) -> Option<usize> {
    world.nodes.iter().find_map(|n| match n.kind {
        kopling_canvas::NodeKind::Repo { index } => {
            let title = crate::world::Rect {
                h: crate::world::BOX_TITLE * 1.4,
                ..n.at
            };
            title.contains(x, y).then_some(index)
        }
        _ => None,
    })
}
