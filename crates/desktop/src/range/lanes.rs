//! The branch graph's logic, with no GPUI: the server's commits and
//! branches, the lanes they are drawn in, and the range a click picks.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;

use crate::graph::DiffRange;

/// Id of the "Uncommitted changes" row, drawn above HEAD.
pub const WORKTREE: &str = "worktree";

/// Commits across branches, for drawing a branch graph: `/api/history`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct History {
    /// Newest first, parents always after their children.
    pub commits: Vec<GraphCommit>,
    pub refs: Vec<RefLabel>,
    /// HEAD's commit. `None` before the first commit.
    pub head: Option<String>,
    /// True when older commits were left out because of the limit.
    pub more: bool,
}

/// A commit in the branch graph.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct GraphCommit {
    pub id: String,
    pub short: String,
    /// Full ids, first parent first. Merges have more than one.
    pub parents: Vec<String>,
    pub summary: String,
    pub author: String,
    /// Seconds since the Unix epoch.
    pub time: i64,
    /// False for the first commit in the repository.
    pub has_parent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefKind {
    Branch,
    Remote,
    Tag,
}

/// A branch or tag, drawn as a label on the commit it points at.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RefLabel {
    /// Short name, like `main`, `origin/main` or `v1.0`.
    pub name: String,
    pub kind: RefKind,
    /// The commit it points at.
    pub target: String,
    /// For branches: where it split from the default base, if it did.
    pub fork: Option<String>,
    /// For branches: all its work is in the default base already.
    #[serde(default)]
    pub merged: bool,
    /// For local branches: commits it has that the default base doesn't.
    #[serde(default)]
    pub ahead: Option<u32>,
    /// For local branches: commits the default base has that it doesn't.
    #[serde(default)]
    pub behind: Option<u32>,
    /// When the commit it points at was made, in seconds since the epoch.
    #[serde(default)]
    pub time: i64,
    /// For local branches: the remote branch it tracks, if that is loaded.
    #[serde(default)]
    pub upstream: Option<String>,
}

/// A branch or tag name to draw: its place in the history's refs, and
/// the remote copy it stands for too.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownLabel {
    pub index: usize,
    pub synced: Option<String>,
}

/// The labels to draw, by the commit they sit on. Branches merged into
/// the default base are left out unless `show_merged`, but never
/// `current`. A remote branch that a local one tracks, on the same
/// commit, is drawn as part of the local one.
pub fn shown_labels(
    refs: &[RefLabel],
    current: Option<&str>,
    show_merged: bool,
) -> HashMap<String, Vec<ShownLabel>> {
    let synced = |r: &RefLabel| -> Option<String> {
        let up = r.upstream.as_ref().filter(|_| r.kind == RefKind::Branch)?;
        refs.iter()
            .any(|o| o.kind == RefKind::Remote && &o.name == up && o.target == r.target)
            .then(|| up.clone())
    };
    let folded: HashSet<String> = refs.iter().filter_map(synced).collect();
    let mut out: HashMap<String, Vec<ShownLabel>> = HashMap::new();
    for (index, r) in refs.iter().enumerate() {
        if r.merged && !show_merged && Some(r.name.as_str()) != current {
            continue;
        }
        if r.kind == RefKind::Remote && folded.contains(&r.name) {
            continue;
        }
        out.entry(r.target.clone()).or_default().push(ShownLabel {
            index,
            synced: synced(r),
        });
    }
    out
}

/// Local branches with work the default base doesn't have yet, newest
/// first: places in `refs`.
pub fn open_branches(refs: &[RefLabel]) -> Vec<usize> {
    let mut out: Vec<usize> = (0..refs.len())
        .filter(|&i| {
            let r = &refs[i];
            r.kind == RefKind::Branch && !r.merged && r.ahead.unwrap_or(0) > 0
        })
        .collect();
    out.sort_by_key(|&i| std::cmp::Reverse(refs[i].time));
    out
}

/// An open branch's tooltip: what it has that `base` doesn't, and what
/// `base` has that it doesn't, when anything.
pub fn ahead_behind_tip(name: &str, ahead: u32, behind: u32, base: &str) -> String {
    let commits = |n: u32| if n == 1 { "commit" } else { "commits" };
    let mut tip = format!("{name}: {ahead} {} not on {base}", commits(ahead));
    if behind > 0 {
        tip += &format!(", {behind} {} on {base} not on it", commits(behind));
    }
    tip
}

/// One checkout of the repo: `/api/git/worktrees`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Worktree {
    pub path: String,
    /// The checked-out branch. `None` for a detached HEAD.
    pub branch: Option<String>,
    /// The short id of the checked-out commit.
    pub head: Option<String>,
    /// When the checked-out commit was made, in seconds since the epoch.
    pub time: Option<i64>,
    pub dirty: bool,
    /// Its folder is gone. `git worktree prune` forgets it.
    pub missing: bool,
    /// The checkout the repo was opened from.
    pub current: bool,
}

/// A line in one row of the graph, between two lanes. `y` is 0 at the
/// top of the row, 1 at the commit dot, 2 at the bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneLine {
    pub from: usize,
    pub to: usize,
    pub y1: u8,
    pub y2: u8,
    pub color: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphRow {
    pub id: String,
    /// The lane the dot sits in.
    pub col: usize,
    pub color: usize,
    pub lines: Vec<LaneLine>,
}

/// A commit to lay out: its id and its parents.
pub struct Node<'a> {
    pub id: &'a str,
    pub parents: &'a [String],
}

/// Lanes like `git log --graph`. Each lane waits for one commit; a commit
/// takes the lane waiting for it and hands it on to its first parent.
/// Other parents get lanes of their own. Lanes never move sideways, so
/// lines only bend where branches split or join. Gives the rows and the
/// number of lanes.
pub fn layout_lanes(nodes: &[Node]) -> (Vec<GraphRow>, usize) {
    let mut lanes: Vec<Option<&str>> = Vec::new();
    let mut colors: Vec<usize> = Vec::new();
    let mut next_color = 0;
    let mut width = 0;
    // The first free lane, not `skip`; or a new one.
    fn free(list: &[Option<&str>], skip: Option<usize>) -> usize {
        match list
            .iter()
            .enumerate()
            .position(|(j, id)| id.is_none() && Some(j) != skip)
        {
            Some(i) => i,
            None => list.len().max(skip.map_or(0, |s| s + 1)),
        }
    }
    fn set_color(colors: &mut Vec<usize>, i: usize, color: usize) {
        if colors.len() <= i {
            colors.resize(i + 1, 0);
        }
        colors[i] = color;
    }
    fn set_lane<'a>(list: &mut Vec<Option<&'a str>>, i: usize, id: &'a str) {
        if list.len() <= i {
            list.resize(i + 1, None);
        }
        list[i] = Some(id);
    }

    let rows = nodes
        .iter()
        .map(|node| {
            let mut lines = Vec::new();
            let col = match lanes.iter().position(|id| *id == Some(node.id)) {
                Some(col) => {
                    for (i, id) in lanes.iter().enumerate() {
                        if *id == Some(node.id) {
                            lines.push(LaneLine {
                                from: i,
                                to: col,
                                y1: 0,
                                y2: 1,
                                color: colors[i],
                            });
                        }
                    }
                    col
                }
                None => {
                    // Nothing above leads here: a branch tip.
                    let col = free(&lanes, None);
                    set_lane(&mut lanes, col, node.id);
                    set_color(&mut colors, col, next_color);
                    next_color += 1;
                    col
                }
            };
            let color = colors[col];

            // Lanes that end here, and lanes passing by.
            let mut next: Vec<Option<&str>> = lanes
                .iter()
                .map(|id| id.filter(|id| *id != node.id))
                .collect();
            for (i, id) in next.iter().enumerate() {
                if id.is_some() {
                    lines.push(LaneLine {
                        from: i,
                        to: i,
                        y1: 0,
                        y2: 2,
                        color: colors[i],
                    });
                }
            }

            if let Some((first, others)) = node.parents.split_first() {
                set_lane(&mut next, col, first);
                lines.push(LaneLine {
                    from: col,
                    to: col,
                    y1: 1,
                    y2: 2,
                    color,
                });
                for parent in others {
                    let k = match next.iter().position(|id| *id == Some(parent.as_str())) {
                        Some(k) => k,
                        None => {
                            let k = free(&next, Some(col));
                            set_lane(&mut next, k, parent);
                            set_color(&mut colors, k, next_color);
                            next_color += 1;
                            k
                        }
                    };
                    lines.push(LaneLine {
                        from: col,
                        to: k,
                        y1: 1,
                        y2: 2,
                        color: colors[k],
                    });
                }
            }

            while next.last() == Some(&None) {
                next.pop();
            }
            width = width.max(lanes.len()).max(next.len()).max(col + 1);
            lanes = next;
            GraphRow {
                id: node.id.to_string(),
                col,
                color,
                lines,
            }
        })
        .collect();
    (rows, width)
}

/// The graph's nodes: "Uncommitted changes" over HEAD, then the commits.
pub fn nodes(history: &History) -> Vec<Node<'_>> {
    let mut nodes = Vec::with_capacity(history.commits.len() + 1);
    if let Some(head) = &history.head {
        nodes.push(Node {
            id: WORKTREE,
            parents: std::slice::from_ref(head),
        });
    }
    nodes.extend(history.commits.iter().map(|c| Node {
        id: &c.id,
        parents: &c.parents,
    }));
    nodes
}

/// Commits by id, with helpers to walk them. Only knows the loaded ones.
pub struct CommitIndex<'a> {
    pub history: &'a History,
    pub by_id: HashMap<&'a str, &'a GraphCommit>,
}

impl<'a> CommitIndex<'a> {
    pub fn new(history: &'a History) -> Self {
        let by_id = history.commits.iter().map(|c| (c.id.as_str(), c)).collect();
        CommitIndex { history, by_id }
    }

    fn first_parent(&self, id: &str) -> Option<&'a str> {
        self.by_id
            .get(id)
            .and_then(|c| c.parents.first())
            .map(String::as_str)
    }

    /// A ref we or the user wrote: `HEAD`, a branch, an id, maybe with
    /// `^` or `~n`.
    pub fn resolve(&self, spec: &str) -> Option<&'a str> {
        let spec = spec.trim();
        // The steps back at the end, read from the end.
        let mut base = spec;
        let mut back = 0usize;
        loop {
            if let Some(rest) = base.strip_suffix('^') {
                back += 1;
                base = rest;
                continue;
            }
            let digits = base.len() - base.trim_end_matches(|c: char| c.is_ascii_digit()).len();
            let (rest, n) = base.split_at(base.len() - digits);
            if let Some(rest) = rest.strip_suffix('~') {
                back += if n.is_empty() { 1 } else { n.parse().ok()? };
                base = rest;
                continue;
            }
            break;
        }
        let mut id = self.base(base)?;
        for _ in 0..back {
            id = self.first_parent(id)?;
        }
        Some(id)
    }

    fn base(&self, name: &str) -> Option<&'a str> {
        let h = self.history;
        if name == "HEAD" {
            return h.head.as_deref();
        }
        if let Some(label) = h.refs.iter().find(|r| r.name == name) {
            return Some(&label.target);
        }
        if name.len() < 4 {
            return None;
        }
        h.commits
            .iter()
            .find(|c| c.id.starts_with(name))
            .map(|c| c.id.as_str())
    }

    /// `id` and every loaded commit it comes from.
    pub fn ancestors(&self, id: &str) -> HashSet<&'a str> {
        let mut seen = HashSet::new();
        let mut todo: Vec<&'a str> = Vec::new();
        match self.by_id.get(id) {
            Some(c) => todo.push(&c.id),
            // Not loaded: only itself.
            None => return HashSet::new(),
        }
        while let Some(next) = todo.pop() {
            if !seen.insert(next) {
                continue;
            }
            if let Some(c) = self.by_id.get(next) {
                todo.extend(c.parents.iter().map(String::as_str));
            }
        }
        seen
    }

    /// Commits in `newer` that `older` doesn't have. `older` `None` means
    /// all.
    fn between(&self, newer: Option<&str>, older: Option<&str>) -> HashSet<String> {
        let Some(newer) = newer else {
            return HashSet::new();
        };
        let mut all = self.ancestors(newer);
        if let Some(older) = older {
            for id in self.ancestors(older) {
                all.remove(id);
            }
        }
        all.into_iter().map(String::from).collect()
    }

    /// The rows a range covers, to light them up. Empty if it can't tell.
    pub fn covered(&self, range: &DiffRange, default_base: Option<&str>) -> HashSet<String> {
        let head = self.history.head.as_deref();
        match range {
            DiffRange::Uncommitted => HashSet::from([WORKTREE.to_string()]),
            DiffRange::LastCommits { n } => {
                // Past the first commit means everything.
                let older = head.and_then(|_| self.resolve(&format!("HEAD~{n}")));
                self.between(head, older)
            }
            DiffRange::Branch { base } => {
                let base = self
                    .resolve(base)
                    .or_else(|| default_base.and_then(|b| self.resolve(b)));
                match base {
                    Some(base) => self.between(head, Some(base)),
                    None => HashSet::new(),
                }
            }
            DiffRange::Refs { from, to } => match self.resolve(from) {
                Some(older) => self.between(self.resolve(to), Some(older)),
                None => HashSet::new(),
            },
        }
    }

    /// Just commit `id`, compared with its first parent. `None` for the
    /// first commit.
    pub fn single(&self, id: &str) -> Option<DiffRange> {
        let c = self.by_id.get(id)?;
        // On HEAD this follows new commits in live mode.
        if Some(id) == self.history.head.as_deref() {
            return Some(DiffRange::LastCommits { n: 1 });
        }
        if !c.has_parent {
            return None;
        }
        Some(DiffRange::Refs {
            from: format!("{}^", c.short),
            to: c.short.clone(),
        })
    }

    /// Everything from `a` to `b`, both included, in either order.
    /// Commits on different branches are compared directly, older one
    /// first.
    pub fn span(&self, a: &str, b: &str) -> Option<DiffRange> {
        if a == b {
            return self.single(a);
        }
        let (older, newer) = if self.ancestors(a).contains(b) {
            (b, a)
        } else if self.ancestors(b).contains(a) {
            (a, b)
        } else {
            let (ca, cb) = (self.by_id.get(a)?, self.by_id.get(b)?);
            let (older, newer) = if ca.time <= cb.time {
                (ca, cb)
            } else {
                (cb, ca)
            };
            return Some(DiffRange::Refs {
                from: older.short.clone(),
                to: newer.short.clone(),
            });
        };
        // From HEAD along first parents: counting keeps following new
        // commits.
        if Some(newer) == self.history.head.as_deref() {
            let mut id = Some(newer);
            let mut n = 1;
            while let Some(at) = id {
                if at == older {
                    return Some(DiffRange::LastCommits { n });
                }
                id = self.first_parent(at);
                n += 1;
            }
        }
        let o = self.by_id.get(older)?;
        if !o.has_parent {
            return None;
        }
        Some(DiffRange::Refs {
            from: format!("{}^", o.short),
            to: self.by_id.get(newer)?.short.clone(),
        })
    }

    /// A label's range: a branch's work since it split off, or the commit
    /// it points at.
    pub fn label(
        &self,
        r: &RefLabel,
        current: Option<&str>,
        default_base: Option<&str>,
    ) -> Option<DiffRange> {
        if r.kind != RefKind::Tag
            && let Some(fork) = &r.fork
        {
            if Some(r.name.as_str()) == current
                && let Some(base) = default_base
            {
                return Some(DiffRange::Branch { base: base.into() });
            }
            return Some(DiffRange::Refs {
                from: fork.chars().take(7).collect(),
                to: r.name.clone(),
            });
        }
        self.single(&r.target)
    }
}

/// "3 hours ago", rounded down to the biggest whole unit. `now` and
/// `seconds` are seconds since the epoch.
pub fn ago(seconds: i64, now: i64) -> String {
    let diff = (now - seconds).max(0);
    const UNITS: [(i64, &str); 6] = [
        (365 * 86400, "year"),
        (30 * 86400, "month"),
        (7 * 86400, "week"),
        (86400, "day"),
        (3600, "hour"),
        (60, "minute"),
    ];
    for (size, name) in UNITS {
        let n = diff / size;
        if n >= 1 {
            let s = if n == 1 { "" } else { "s" };
            return format!("{n} {name}{s} ago");
        }
    }
    "just now".into()
}

/// A worktree's path, from the main checkout when it sits inside it.
pub fn short_path<'p>(path: &'p str, main: &str) -> &'p str {
    let prefix = format!("{}/", main.trim_end_matches(['/', '\\']));
    path.strip_prefix(prefix.as_str()).unwrap_or(path)
}

/// The worktrees whose branch, commit or path has every word of `filter`.
pub fn filter_worktrees<'w>(list: &'w [Worktree], filter: &str) -> Vec<&'w Worktree> {
    let filter = filter.to_lowercase();
    let words: Vec<&str> = filter.split_whitespace().collect();
    let main = list.first().map(|w| w.path.as_str()).unwrap_or("");
    list.iter()
        .filter(|wt| {
            let text = format!(
                "{} {} {}",
                wt.branch.as_deref().unwrap_or(""),
                wt.head.as_deref().unwrap_or(""),
                short_path(&wt.path, main)
            )
            .to_lowercase();
            words.iter().all(|w| text.contains(w))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(list: &[(&str, &[&str])]) -> (Vec<GraphRow>, usize) {
        let parents: Vec<Vec<String>> = list
            .iter()
            .map(|(_, p)| p.iter().map(|s| s.to_string()).collect())
            .collect();
        let nodes: Vec<Node> = list
            .iter()
            .zip(&parents)
            .map(|((id, _), parents)| Node { id, parents })
            .collect();
        layout_lanes(&nodes)
    }

    #[test]
    fn keeps_a_straight_history_in_one_lane() {
        let (rows, width) = layout(&[("c", &["b"]), ("b", &["a"]), ("a", &[])]);
        assert_eq!(width, 1);
        assert_eq!(rows.iter().map(|r| r.col).collect::<Vec<_>>(), [0, 0, 0]);
    }

    #[test]
    fn gives_a_merged_branch_its_own_lane_which_joins_back() {
        // m merges f into main; f and b both come from a.
        let (rows, width) = layout(&[("m", &["b", "f"]), ("f", &["a"]), ("b", &["a"]), ("a", &[])]);
        assert_eq!(width, 2);
        assert_eq!(rows.iter().map(|r| r.col).collect::<Vec<_>>(), [0, 1, 0, 0]);
        // The lane f was in ends at a: a line comes in from lane 1.
        assert!(rows[3].lines.iter().any(|l| l.from == 1 && l.to == 0));
        assert_ne!(rows[1].color, rows[0].color);
    }

    fn commit(id: &str, parents: &[&str], time: i64) -> GraphCommit {
        GraphCommit {
            id: id.repeat(8),
            short: id.repeat(7),
            parents: parents.iter().map(|p| p.repeat(8)).collect(),
            summary: id.into(),
            author: "Test".into(),
            time,
            has_parent: !parents.is_empty(),
        }
    }

    fn id(x: &str) -> String {
        x.repeat(8)
    }

    // main: a - b - c (HEAD). feature: b - f.
    fn history() -> History {
        History {
            commits: vec![
                commit("c", &["b"], 3),
                commit("f", &["b"], 4),
                commit("b", &["a"], 2),
                commit("a", &[], 1),
            ],
            refs: vec![
                RefLabel {
                    target: id("c"),
                    ..branch("main")
                },
                RefLabel {
                    target: id("f"),
                    fork: Some(id("b")),
                    ..branch("feature")
                },
            ],
            head: Some(id("c")),
            more: false,
        }
    }

    /// A local branch, with nothing else set.
    fn branch(name: &str) -> RefLabel {
        RefLabel {
            name: name.into(),
            kind: RefKind::Branch,
            target: String::new(),
            fork: None,
            merged: false,
            ahead: None,
            behind: None,
            time: 0,
            upstream: None,
        }
    }

    fn shown_names(refs: &[RefLabel], current: Option<&str>, merged: bool) -> Vec<String> {
        let shown = shown_labels(refs, current, merged);
        let mut all: Vec<&ShownLabel> = shown.values().flatten().collect();
        all.sort_by_key(|l| l.index);
        all.iter()
            .map(|l| match &l.synced {
                Some(up) => format!("{}+{up}", refs[l.index].name),
                None => refs[l.index].name.clone(),
            })
            .collect()
    }

    #[test]
    fn leaves_out_merged_branches_unless_asked_or_checked_out() {
        let refs = [
            branch("main"),
            RefLabel {
                merged: true,
                ..branch("old")
            },
            RefLabel {
                merged: true,
                ..branch("here")
            },
        ];
        assert_eq!(shown_names(&refs, Some("here"), false), ["main", "here"]);
        assert_eq!(
            shown_names(&refs, Some("here"), true),
            ["main", "old", "here"]
        );
    }

    #[test]
    fn draws_a_tracked_remote_on_the_same_commit_as_part_of_the_local_branch() {
        let remote = |name: &str, target: &str| RefLabel {
            kind: RefKind::Remote,
            target: target.into(),
            ..branch(name)
        };
        let refs = [
            RefLabel {
                target: "a".into(),
                upstream: Some("origin/main".into()),
                ..branch("main")
            },
            RefLabel {
                target: "b".into(),
                upstream: Some("origin/f".into()),
                ..branch("f")
            },
            remote("origin/main", "a"),
            remote("origin/f", "c"),
        ];
        assert_eq!(
            shown_names(&refs, None, false),
            ["main+origin/main", "f", "origin/f"]
        );
    }

    #[test]
    fn tells_ahead_and_behind() {
        assert_eq!(
            ahead_behind_tip("work", 1, 0, "main"),
            "work: 1 commit not on main"
        );
        assert_eq!(
            ahead_behind_tip("work", 2, 3, "main"),
            "work: 2 commits not on main, 3 commits on main not on it"
        );
    }

    #[test]
    fn lists_open_branches_newest_first() {
        let at = |name: &str, ahead: u32, time: i64| RefLabel {
            ahead: Some(ahead),
            time,
            ..branch(name)
        };
        let refs = [
            at("main", 0, 9),
            at("old", 2, 1),
            at("new", 1, 5),
            RefLabel {
                merged: true,
                ..at("gone", 0, 7)
            },
            RefLabel {
                kind: RefKind::Remote,
                ..at("origin/x", 3, 8)
            },
        ];
        let names: Vec<&str> = open_branches(&refs)
            .into_iter()
            .map(|i| refs[i].name.as_str())
            .collect();
        assert_eq!(names, ["new", "old"]);
    }

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|x| id(x)).collect()
    }

    fn refs(from: &str, to: &str) -> Option<DiffRange> {
        Some(DiffRange::Refs {
            from: from.into(),
            to: to.into(),
        })
    }

    #[test]
    fn resolves_head_branches_short_ids_carets_and_tildes() {
        let h = history();
        let index = CommitIndex::new(&h);
        let r = |s: &str| index.resolve(s).map(String::from);
        assert_eq!(r("HEAD"), Some(id("c")));
        assert_eq!(r("feature"), Some(id("f")));
        assert_eq!(r("bbbb"), Some(id("b")));
        assert_eq!(r("HEAD^"), Some(id("b")));
        assert_eq!(r("HEAD~2"), Some(id("a")));
        assert_eq!(r("HEAD~"), Some(id("b")));
        assert_eq!(r("HEAD^^^"), None);
        // Too short to be sure.
        assert_eq!(r("bb"), None);
    }

    #[test]
    fn lights_up_the_rows_a_range_covers() {
        let h = history();
        let index = CommitIndex::new(&h);
        assert_eq!(
            index.covered(&DiffRange::Uncommitted, None),
            HashSet::from([WORKTREE.to_string()])
        );
        assert_eq!(
            index.covered(&DiffRange::LastCommits { n: 2 }, None),
            set(&["c", "b"])
        );
        // Past the first commit means everything.
        assert_eq!(
            index.covered(&DiffRange::LastCommits { n: 9 }, None).len(),
            3
        );
        let branch = |base: &str| DiffRange::Branch { base: base.into() };
        assert_eq!(index.covered(&branch("feature"), None), set(&["c"]));
        assert_eq!(
            index.covered(&refs("bbbbbbb", "feature").unwrap(), None),
            set(&["f"])
        );
        assert_eq!(index.covered(&branch("nope"), None), HashSet::new());
        // An unknown base falls back to the default one.
        assert_eq!(index.covered(&branch("nope"), Some("feature")), set(&["c"]));
    }

    #[test]
    fn makes_a_range_of_one_commit() {
        let h = history();
        let index = CommitIndex::new(&h);
        assert_eq!(
            index.single(&id("c")),
            Some(DiffRange::LastCommits { n: 1 })
        );
        assert_eq!(index.single(&id("b")), refs("bbbbbbb^", "bbbbbbb"));
        assert_eq!(index.single(&id("a")), None);
    }

    #[test]
    fn makes_a_range_from_one_commit_to_another_in_either_order() {
        let h = history();
        let index = CommitIndex::new(&h);
        let two = Some(DiffRange::LastCommits { n: 2 });
        assert_eq!(index.span(&id("b"), &id("c")), two);
        assert_eq!(index.span(&id("c"), &id("b")), two);
        // On different branches: the older one first.
        assert_eq!(index.span(&id("f"), &id("c")), refs("ccccccc", "fffffff"));
    }

    #[test]
    fn gives_a_branch_label_its_work_since_it_split_off() {
        let h = history();
        let index = CommitIndex::new(&h);
        let (main, feature) = (&h.refs[0], &h.refs[1]);
        assert_eq!(
            index.label(feature, Some("main"), Some("main")),
            refs("bbbbbbb", "feature")
        );
        assert_eq!(
            index.label(feature, Some("feature"), Some("main")),
            Some(DiffRange::Branch {
                base: "main".into()
            })
        );
        assert_eq!(
            index.label(main, Some("main"), Some("main")),
            Some(DiffRange::LastCommits { n: 1 })
        );
    }

    #[test]
    fn puts_uncommitted_changes_over_head() {
        let h = history();
        let (rows, _) = layout_lanes(&nodes(&h));
        assert_eq!(rows[0].id, WORKTREE);
        assert_eq!(rows[1].id, id("c"));
        assert_eq!(rows[0].col, rows[1].col);
        let empty = History::default();
        assert!(nodes(&empty).is_empty());
    }

    #[test]
    fn says_how_long_ago() {
        assert_eq!(ago(100, 100), "just now");
        assert_eq!(ago(0, 60), "1 minute ago");
        assert_eq!(ago(0, 3 * 3600 + 5), "3 hours ago");
        assert_eq!(ago(0, 400 * 86400), "1 year ago");
        // A clock behind the commit.
        assert_eq!(ago(100, 0), "just now");
    }

    fn worktree(path: &str, branch: Option<&str>) -> Worktree {
        Worktree {
            path: path.into(),
            branch: branch.map(String::from),
            head: Some("abc1234".into()),
            time: None,
            dirty: false,
            missing: false,
            current: false,
        }
    }

    #[test]
    fn filters_worktrees_by_every_word() {
        let list = vec![
            worktree("/r", Some("main")),
            worktree("/r/.claude/worktrees/x", Some("fix-login")),
            worktree("/elsewhere/y", None),
        ];
        assert_eq!(
            short_path("/r/.claude/worktrees/x", "/r/"),
            ".claude/worktrees/x"
        );
        assert_eq!(short_path("/elsewhere/y", "/r"), "/elsewhere/y");
        let names = |f: &str| {
            filter_worktrees(&list, f)
                .iter()
                .map(|w| w.path.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names("").len(), 3);
        assert_eq!(names("FIX claude"), ["/r/.claude/worktrees/x"]);
        assert_eq!(names("abc1234 elsewhere"), ["/elsewhere/y"]);
        assert!(names("nothing").is_empty());
    }
}
