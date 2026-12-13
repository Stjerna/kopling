//! The reading order of a change's files: where the change starts
//! first, then the files it uses, as Flow lays them out left to right.
//! A test comes right after the file it tests. No GPUI. Find-a-file lists files in this order; the reading
//! package's **N** and **P** walk it.

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeSet, BinaryHeap, HashMap};

use kopling_canvas::{Edge, File, Repo};

/// The order to read changed files in: a file comes before the files it
/// uses, so the change reads from where it starts, as Flow lays it out
/// left to right. A test comes right after the file it tests. Files with
/// no links at all (docs, config) come last.
pub fn reading_order(files: &[File], edges: &[Edge]) -> Vec<String> {
    let listed: BTreeSet<&str> = files.iter().map(|f| f.path()).collect();
    // A test whose file is on the canvas goes after it, not by its links.
    fn target<'f>(f: &'f File, listed: &BTreeSet<&str>) -> Option<&'f str> {
        f.tests.as_deref().filter(|t| listed.contains(t))
    }
    let target = |f| target(f, &listed);
    let placed: BTreeSet<&str> = files
        .iter()
        .filter(|f| target(f).is_some())
        .map(|f| f.path())
        .collect();
    let rest: Vec<File> = files
        .iter()
        .filter(|f| !placed.contains(f.path()))
        .cloned()
        .collect();
    // Reversed: `uses_first` puts a file after the files that use it.
    let reversed: Vec<Edge> = edges
        .iter()
        .filter(|e| !placed.contains(e.from.as_str()) && !placed.contains(e.to.as_str()))
        .map(|e| Edge {
            from: e.to.clone(),
            to: e.from.clone(),
            uses: Vec::new(),
        })
        .collect();
    // Files with no links go last, after every linked file, even ones in
    // a cycle that waits to be broken.
    let linked: BTreeSet<&str> = reversed
        .iter()
        .flat_map(|e| [e.from.as_str(), e.to.as_str()])
        .collect();
    let (with_links, without): (Vec<File>, Vec<File>) =
        rest.into_iter().partition(|f| linked.contains(f.path()));
    let mut main = uses_first(&with_links, &reversed);
    let mut lone: Vec<String> = without.iter().map(|f| f.path().to_string()).collect();
    lone.sort_by(|a, b| locale_cmp(a, b));
    main.extend(lone);
    let mut tests: HashMap<&str, Vec<&str>> = HashMap::new();
    for f in files {
        if let Some(t) = target(f) {
            tests.entry(t).or_default().push(f.path());
        }
    }
    for list in tests.values_mut() {
        list.sort_by(|a, b| locale_cmp(a, b));
    }
    let mut order = Vec::with_capacity(files.len());
    for path in main {
        let after = tests.remove(path.as_str()).unwrap_or_default();
        order.push(path);
        order.extend(after.into_iter().map(str::to_string));
    }
    order
}

/// Files in the order where a file comes after the files it uses. Cycles
/// are broken at the file with the fewest unread dependencies. Among
/// files that are ready, folders stay together, and files with no links
/// at all (docs, config) come last.
fn uses_first(files: &[File], edges: &[Edge]) -> Vec<String> {
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut paths: Vec<&str> = Vec::new();
    for f in files {
        index.entry(f.path()).or_insert_with(|| {
            paths.push(f.path());
            paths.len() - 1
        });
    }
    let n = paths.len();
    let mut deps: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    let mut users: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    for e in edges {
        let (Some(&from), Some(&to)) = (index.get(e.from.as_str()), index.get(e.to.as_str()))
        else {
            continue;
        };
        if from != to {
            deps[from].insert(to);
            users[to].insert(from);
        }
    }
    // Each file's place when sorted: linked files before unlinked ones,
    // then by path.
    let unlinked = |i: usize| deps[i].is_empty() && users[i].is_empty();
    let mut sorted: Vec<usize> = (0..n).collect();
    sorted.sort_by(|&a, &b| {
        unlinked(a)
            .cmp(&unlinked(b))
            .then_with(|| locale_cmp(paths[a], paths[b]))
    });
    let mut rank = vec![0; n];
    for (r, &p) in sorted.iter().enumerate() {
        rank[p] = r;
    }

    // How many files each still waits for, and the ones ready, by rank.
    let mut waiting: Vec<usize> = deps.iter().map(BTreeSet::len).collect();
    let mut done = vec![false; n];
    let mut ready: BinaryHeap<Reverse<(usize, usize)>> = (0..n)
        .filter(|&i| waiting[i] == 0)
        .map(|i| Reverse((rank[i], i)))
        .collect();
    let mut order = Vec::with_capacity(n);
    for _ in 0..n {
        let next = match ready.pop() {
            Some(Reverse((_, p))) => p,
            // A cycle: start it where the least is still unread.
            None => (0..n)
                .filter(|&i| !done[i])
                .min_by_key(|&i| (waiting[i], rank[i]))
                .expect("a file is left"),
        };
        order.push(paths[next].to_string());
        done[next] = true;
        for &user in &users[next] {
            if done[user] {
                continue;
            }
            waiting[user] -= 1;
            if waiting[user] == 0 {
                ready.push(Reverse((rank[user], user)));
            }
        }
    }
    order
}

/// The reading order with several repos: one repo after the other, each
/// in its own reading order.
pub fn workspace_order(repos: &[Repo], files: &[File], edges: &[Edge]) -> Vec<String> {
    if repos.len() < 2 {
        return reading_order(files, edges);
    }
    let in_repo = |r: &Repo, path: &str| {
        path.strip_prefix(r.key.as_str())
            .is_some_and(|rest| rest.starts_with('/'))
    };
    repos
        .iter()
        .flat_map(|r| {
            let files: Vec<File> = files
                .iter()
                .filter(|f| in_repo(r, f.path()))
                .cloned()
                .collect();
            let edges: Vec<Edge> = edges
                .iter()
                .filter(|e| in_repo(r, &e.from) && in_repo(r, &e.to))
                .cloned()
                .collect();
            reading_order(&files, &edges)
        })
        .collect()
}

/// Paths in about the order JavaScript's `localeCompare` puts them:
/// case comes second, and then small letters first.
fn locale_cmp(a: &str, b: &str) -> Ordering {
    let fold = |s: &str| s.to_lowercase();
    fold(a).cmp(&fold(b)).then_with(|| b.cmp(a))
}

#[cfg(test)]
mod tests {
    use super::{locale_cmp, reading_order, uses_first, workspace_order};
    use kopling_canvas::{Edge, File, Repo};
    use std::collections::{BTreeSet, HashMap};

    /// `uses_first` as it was before it was made fast: what it must
    /// still give.
    fn slow_reading_order(files: &[File], edges: &[Edge]) -> Vec<String> {
        let paths: Vec<&str> = files.iter().map(|f| f.path()).collect();
        let mut deps: HashMap<&str, BTreeSet<&str>> =
            paths.iter().map(|&p| (p, BTreeSet::new())).collect();
        let mut users = deps.clone();
        for e in edges {
            let (from, to) = (e.from.as_str(), e.to.as_str());
            if from == to || !deps.contains_key(from) || !deps.contains_key(to) {
                continue;
            }
            deps.get_mut(from).unwrap().insert(to);
            users.get_mut(to).unwrap().insert(from);
        }
        let linked = |p: &str| deps[p].len() + users[p].len() > 0;
        // Linked files before unlinked ones, then by path.
        let before =
            |a: &str, b: &str| (!linked(a)).cmp(&!linked(b)).then_with(|| locale_cmp(a, b));

        let mut waiting: HashMap<&str, usize> = paths.iter().map(|&p| (p, deps[p].len())).collect();
        let mut order = Vec::with_capacity(paths.len());
        while !waiting.is_empty() {
            let ready = waiting
                .iter()
                .filter(|(_, n)| **n == 0)
                .map(|(p, _)| *p)
                .min_by(|a, b| before(a, b));
            // A cycle: start it where the least is still unread.
            let next = ready.unwrap_or_else(|| {
                waiting
                    .iter()
                    .min_by(|(a, na), (b, nb)| na.cmp(nb).then_with(|| before(a, b)))
                    .map(|(p, _)| *p)
                    .unwrap()
            });
            order.push(next.to_string());
            waiting.remove(next);
            for user in &users[next] {
                if let Some(n) = waiting.get_mut(user) {
                    *n = n.saturating_sub(1);
                }
            }
        }
        order
    }

    /// `n` files in 40 folders and `m` edges, made the same way every
    /// time.
    fn random_change(n: u32, m: u32) -> (Vec<File>, Vec<Edge>) {
        let mut seed: u32 = 1;
        let mut next = |below: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % below
        };
        let path = |i: u32| format!("d{}/f{i}.ts", i % 40);
        let files = (0..n).map(|i| file(&path(i))).collect();
        let edges = (0..m)
            .map(|_| {
                let a = next(n);
                let b = if next(10) < 8 {
                    (a + 40 * (1 + next(n / 40 - 1))) % n
                } else {
                    next(n)
                };
                edge(&path(a), &path(b))
            })
            .collect();
        (files, edges)
    }

    #[test]
    fn gives_what_it_gave_before_it_was_made_fast_on_big_changes() {
        #[derive(serde::Deserialize)]
        struct Change {
            files: Vec<File>,
            edges: Vec<Edge>,
        }
        let big: Change = serde_json::from_str(include_str!("big-change.json")).unwrap();
        for (files, edges) in [
            (big.files, big.edges),
            random_change(2000, 15000),
            random_change(400, 600),
        ] {
            assert_eq!(
                uses_first(&files, &edges),
                slow_reading_order(&files, &edges)
            );
        }
    }

    #[test]
    fn orders_2000_files_and_15000_edges_fast() {
        let (files, edges) = random_change(2000, 15000);
        let start = std::time::Instant::now();
        assert_eq!(reading_order(&files, &edges).len(), 2000);
        assert!(start.elapsed().as_millis() < 100);
    }

    fn file(path: &str) -> File {
        File {
            new_path: Some(path.into()),
            status: "modified".into(),
            ..Default::default()
        }
    }

    fn edge(from: &str, to: &str) -> Edge {
        Edge {
            from: from.into(),
            to: to.into(),
            uses: Vec::new(),
        }
    }

    fn test_of(path: &str, tests: &str) -> File {
        File {
            test: true,
            tests: Some(tests.into()),
            ..file(path)
        }
    }

    #[test]
    fn starts_where_the_change_starts_and_reads_on_into_what_it_uses() {
        let files = [file("app.ts"), file("db.ts"), file("api.ts")];
        let edges = [edge("app.ts", "api.ts"), edge("api.ts", "db.ts")];
        assert_eq!(reading_order(&files, &edges), ["app.ts", "api.ts", "db.ts"]);
    }

    #[test]
    fn puts_files_with_no_links_last() {
        let files = [file("0-notes.md"), file("b.ts"), file("a.ts")];
        assert_eq!(
            reading_order(&files, &[edge("b.ts", "a.ts")]),
            ["b.ts", "a.ts", "0-notes.md"]
        );
    }

    #[test]
    fn puts_a_test_right_after_the_file_it_tests() {
        let files = [
            file("app.ts"),
            file("api.ts"),
            test_of("api.test.ts", "api.ts"),
            file("README.md"),
        ];
        // The test uses api.ts, which would put it first: it doesn't.
        let edges = [edge("app.ts", "api.ts"), edge("api.test.ts", "api.ts")];
        assert_eq!(
            reading_order(&files, &edges),
            ["app.ts", "api.ts", "api.test.ts", "README.md"]
        );
    }

    #[test]
    fn reads_a_test_whose_file_is_not_listed_by_its_links() {
        let files = [file("app.ts"), test_of("gone.test.ts", "gone.ts")];
        let edges = [edge("gone.test.ts", "app.ts")];
        assert_eq!(reading_order(&files, &edges), ["gone.test.ts", "app.ts"]);
    }

    #[test]
    fn breaks_cycles_and_still_lists_every_file_once() {
        let files = [file("a.ts"), file("b.ts"), file("c.ts")];
        let edges = [
            edge("a.ts", "b.ts"),
            edge("b.ts", "a.ts"),
            edge("c.ts", "a.ts"),
        ];
        let order = reading_order(&files, &edges);
        let mut sorted = order.clone();
        sorted.sort();
        assert_eq!(sorted, ["a.ts", "b.ts", "c.ts"]);
        let at = |p: &str| order.iter().position(|q| q == p).unwrap();
        assert!(at("c.ts") < at("a.ts"));
    }

    #[test]
    fn skips_links_to_itself_and_to_files_not_listed() {
        let files = [file("a.ts")];
        let edges = [edge("a.ts", "a.ts"), edge("a.ts", "gone.ts")];
        assert_eq!(reading_order(&files, &edges), ["a.ts"]);
    }

    #[test]
    fn reads_one_repo_after_the_other() {
        let repos = [
            Repo {
                repo: "/web".into(),
                root: "/web".into(),
                key: "web".into(),
            },
            Repo {
                repo: "/api".into(),
                root: "/api".into(),
                key: "api".into(),
            },
        ];
        let files = [file("api/x.ts"), file("web/y.ts")];
        assert_eq!(
            workspace_order(&repos, &files, &[]),
            ["web/y.ts", "api/x.ts"]
        );
    }

    #[test]
    fn case_comes_second_in_the_order() {
        let mut paths = vec!["b.ts", "B.ts", "a.ts", "C.ts"];
        paths.sort_by(|a, b| locale_cmp(a, b));
        assert_eq!(paths, ["a.ts", "b.ts", "B.ts", "C.ts"]);
    }

    #[test]
    fn puts_files_with_no_links_after_a_cycle() {
        let files = [file("a.ts"), file("b.ts"), file("0-notes.md")];
        let edges = [edge("a.ts", "b.ts"), edge("b.ts", "a.ts")];
        let order = reading_order(&files, &edges);
        assert_eq!(order.last().map(String::as_str), Some("0-notes.md"));
    }
}
