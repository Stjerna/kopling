//! Rust crates, and what each depends on, from their Cargo.toml. A file
//! can only use names from its own crate and the crates it depends on, so
//! a name match into any other crate is not a link. A crate can re-export
//! the names of crates it depends on, so those count too.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use git2::Repository;
use kopling_git::{Side, Sides};

use crate::{FileNode, UseMap};

/// Drops links from one crate into a crate it can't reach through its
/// dependencies. Files not in a crate keep their links.
pub(crate) fn drop_unreachable(
    repo: &Repository,
    sides: &Sides,
    files: &[FileNode],
    uses: &mut UseMap,
) {
    let mut crates = Crates {
        repo,
        sides,
        manifests: HashMap::new(),
    };
    let side = |f: &FileNode| {
        if f.change.new_path.is_some() {
            Side::New
        } else {
            Side::Old
        }
    };
    let home: Vec<Option<PathBuf>> = files
        .iter()
        .map(|f| {
            if f.change.path().extension().is_some_and(|e| e == "rs") {
                crates.home(side(f), f.change.path())
            } else {
                None
            }
        })
        .collect();
    let mut reach: HashMap<(bool, PathBuf), HashSet<PathBuf>> = HashMap::new();
    uses.retain(|&(from, to), _| {
        let (Some(a), Some(b)) = (&home[from], &home[to]) else {
            return true;
        };
        let key = (side(&files[from]) == Side::New, a.clone());
        let reached = reach
            .entry(key)
            .or_insert_with(|| crates.reach(side(&files[from]), a));
        reached.contains(b)
    });
}

/// A crate's Cargo.toml, as far as links go.
struct Manifest {
    name: String,
    /// The folders of the crates it depends on, from the repo root, or
    /// their names when the folder isn't given.
    deps: Vec<Dep>,
}

enum Dep {
    At(PathBuf),
    Named(String),
}

struct Crates<'a> {
    repo: &'a Repository,
    sides: &'a Sides,
    /// By whether it's the new side, and folder. `None` where there's no
    /// Cargo.toml, or one with no `[package]`.
    manifests: HashMap<(bool, PathBuf), Option<Rc<Manifest>>>,
}

impl Crates<'_> {
    /// The folder of the crate `path` is in.
    fn home(&mut self, side: Side, path: &Path) -> Option<PathBuf> {
        path.ancestors()
            .skip(1)
            .find(|dir| self.manifest(side, dir).is_some())
            .map(Path::to_path_buf)
    }

    /// The crates `home` can use: itself, and every crate it depends on,
    /// all the way down.
    fn reach(&mut self, side: Side, home: &Path) -> HashSet<PathBuf> {
        let mut seen = HashSet::from([home.to_path_buf()]);
        let mut todo = vec![home.to_path_buf()];
        // Names are only known for crates already read; read the changed
        // files' crates first, then look names up among them.
        let mut by_name: HashMap<String, PathBuf> = HashMap::new();
        for ((s, dir), m) in &self.manifests {
            if let (true, Some(m)) = (*s == (side == Side::New), m) {
                by_name.insert(m.name.clone(), dir.clone());
            }
        }
        while let Some(dir) = todo.pop() {
            let Some(manifest) = self.manifest(side, &dir) else {
                continue;
            };
            for dep in &manifest.deps {
                let next = match dep {
                    Dep::At(dir) => Some(dir.clone()),
                    Dep::Named(name) => by_name.get(name).cloned(),
                };
                if let Some(next) = next
                    && seen.insert(next.clone())
                {
                    todo.push(next);
                }
            }
        }
        seen
    }

    fn manifest(&mut self, side: Side, dir: &Path) -> Option<Rc<Manifest>> {
        let key = (side == Side::New, dir.to_path_buf());
        if let Some(known) = self.manifests.get(&key) {
            return known.clone();
        }
        let manifest = self.read(side, dir).map(Rc::new);
        self.manifests.insert(key, manifest.clone());
        manifest
    }

    fn read(&self, side: Side, dir: &Path) -> Option<Manifest> {
        let table = self.toml(side, dir)?;
        let name = table.get("package")?.get("name")?.as_str()?.to_string();
        let mut deps = Vec::new();
        let mut lists: Vec<&toml::Table> = Vec::new();
        for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
            lists.extend(table.get(key).and_then(toml::Value::as_table));
        }
        for target in table
            .get("target")
            .and_then(toml::Value::as_table)
            .into_iter()
            .flat_map(|t| t.values())
        {
            for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
                lists.extend(target.get(key).and_then(toml::Value::as_table));
            }
        }
        for (key, value) in lists.into_iter().flatten() {
            let package = value
                .get("package")
                .and_then(toml::Value::as_str)
                .unwrap_or(key);
            if let Some(path) = value.get("path").and_then(toml::Value::as_str) {
                deps.push(Dep::At(normal(&dir.join(path))));
            } else if value.get("workspace").and_then(toml::Value::as_bool) == Some(true) {
                deps.push(
                    self.workspace_dep(side, dir, key)
                        .unwrap_or_else(|| Dep::Named(package.to_string())),
                );
            } else {
                deps.push(Dep::Named(package.to_string()));
            }
        }
        Some(Manifest { name, deps })
    }

    /// A dependency the crate in `dir` takes from its workspace's list.
    fn workspace_dep(&self, side: Side, dir: &Path, key: &str) -> Option<Dep> {
        for root in dir.ancestors().skip(1) {
            let Some(table) = self.toml(side, root) else {
                continue;
            };
            let Some(list) = table.get("workspace").and_then(|w| w.get("dependencies")) else {
                continue;
            };
            let path = list.get(key)?.get("path")?.as_str()?;
            return Some(Dep::At(normal(&root.join(path))));
        }
        None
    }

    fn toml(&self, side: Side, dir: &Path) -> Option<toml::Table> {
        let bytes =
            kopling_git::read_file(self.repo, self.sides, side, &dir.join("Cargo.toml")).ok()??;
        std::str::from_utf8(&bytes).ok()?.parse().ok()
    }
}

/// `path` without `.` and `..`.
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}
