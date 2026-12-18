//! What the repo picker lists, with no GPUI: the recent canvases and the
//! folder shown, narrowed by what was typed, in the order the arrow keys
//! go through them.
//!
//! The recent list has every canvas opened before: one repo, or several
//! together. Ones with a folder that is gone show too (greyed, they can't
//! open). A start tab puts the canvas of the tab it came from on top.
//! What was typed narrows it by name or path, and the folder's rows by
//! name.
//!
//! A recent canvas of several repos is one row: its `path` is its repos'
//! paths in one [`key`], and picking it picks them all.

use crate::api::picker::FolderList;
use crate::fuzzy::{fuzzy, fuzzy_filter};

/// Without a trailing slash: git gives repo roots with one, folders come
/// without.
pub fn norm(path: &str) -> &str {
    if path.len() > 1 {
        path.strip_suffix(['/', '\\']).unwrap_or(path)
    } else {
        path
    }
}

/// The last part of a path: its folder's name.
pub fn base_name(path: &str) -> &str {
    match norm(path).rsplit(['/', '\\']).next() {
        Some(name) if !name.is_empty() => name,
        _ => path,
    }
}

/// The folder a path is in.
pub fn parent_of(path: &str) -> &str {
    let trimmed = path.strip_suffix(['/', '\\']).unwrap_or(path);
    match trimmed.rfind(['/', '\\']) {
        Some(cut) if cut > 0 => &trimmed[..cut],
        _ => trimmed,
    }
}

/// Where a row shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Recent,
    /// The folder shown, when it is a repo: "(this folder)".
    Here,
    /// A folder in the folder shown.
    Inside,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub place: Place,
    /// A repo's or a folder's path, or a canvas's [`key`].
    pub path: String,
    /// The repos it opens: none for a folder that isn't a repo.
    pub repos: Vec<String>,
    /// The name to show: the folder's.
    pub name: String,
    /// Where the typed letters landed in `name`.
    pub hits: Vec<usize>,
    /// A repo opens; a folder that isn't one is gone into.
    pub repo: bool,
    /// A recent repo whose folder is gone: it shows greyed, and can't
    /// open.
    pub gone: bool,
}

/// A canvas in the recent list: its repos, and whether a folder of one
/// is gone.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub repos: Vec<String>,
    pub gone: bool,
}

impl Recent {
    /// A canvas on one repo.
    pub fn new(path: impl Into<String>, gone: bool) -> Recent {
        Recent::canvas(vec![path.into()], gone)
    }

    /// A canvas on `repos`, one or several.
    pub fn canvas(repos: Vec<String>, gone: bool) -> Recent {
        let repos = repos.iter().map(|p| norm(p).to_string()).collect();
        Recent { repos, gone }
    }
}

/// What splits a canvas's repos in its [`key`]: no path has it.
const SEP: char = '\n';

/// A canvas's name in the rows and the picks: its repos' paths.
pub fn key(repos: &[String]) -> String {
    repos
        .iter()
        .map(|p| norm(p))
        .collect::<Vec<_>>()
        .join(&SEP.to_string())
}

/// The repos picked, from the rows' paths and keys: each once.
pub fn repos_in(picked: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in picked.iter().flat_map(|k| k.split(SEP)) {
        if !out.iter().any(|o| norm(o) == norm(p)) {
            out.push(norm(p).to_string());
        }
    }
    out
}

/// A canvas's name: its repos' names, `a + b`.
pub fn canvas_name(repos: &[String]) -> String {
    repos
        .iter()
        .map(|p| base_name(p))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// The recent canvases as the list shows them: `first` on top, the
/// canvas of the tab a new tab came from, so it opens again in one
/// click. Then the rest, newest first. Each once.
pub fn recent_order(first: &[String], recent: &[Recent]) -> Vec<Recent> {
    let mut list: Vec<Recent> = Vec::new();
    if !first.is_empty() {
        let gone = recent
            .iter()
            .any(|r| r.gone && super::canvases::same(&r.repos, first));
        list.push(Recent::canvas(first.to_vec(), gone));
    }
    for r in recent {
        if !list
            .iter()
            .any(|l| super::canvases::same(&l.repos, &r.repos))
        {
            list.push(Recent::canvas(r.repos.clone(), r.gone));
        }
    }
    list
}

/// Whether the recent canvas on `repos` fits what was typed: its name
/// has the letters in order, or a repo's path has the text. `Some` with
/// where the letters landed in the name.
pub fn fits(query: &str, repos: &[String]) -> Option<Vec<usize>> {
    let query = query.trim();
    if query.is_empty() {
        return Some(Vec::new());
    }
    if let Some(m) = fuzzy(query, &canvas_name(repos)) {
        return Some(m.hits);
    }
    let lower = query.to_lowercase();
    repos
        .iter()
        .any(|p| p.to_lowercase().contains(&lower))
        .then(Vec::new)
}

/// Every row that shows, in order: recent, this folder, its folders.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    pub recent: Vec<Row>,
    pub here: Option<Row>,
    pub inside: Vec<Row>,
}

impl Rows {
    /// The rows for `query`, from the recent canvases and the folder
    /// shown. A recent canvas fits by name or path, and keeps its place
    /// in the list; the folder's rows fit by name, best first.
    pub fn new(recent: &[Recent], folder: Option<&FolderList>, query: &str) -> Rows {
        let recent = recent
            .iter()
            .filter(|r| !r.repos.is_empty())
            .filter_map(|r| {
                let hits = fits(query, &r.repos)?;
                Some(Row {
                    place: Place::Recent,
                    name: canvas_name(&r.repos),
                    hits,
                    path: key(&r.repos),
                    repos: r.repos.clone(),
                    repo: true,
                    gone: r.gone,
                })
            })
            .collect();
        let here = folder.filter(|f| f.repo).and_then(|f| {
            let name = base_name(&f.path).to_string();
            let m = fuzzy(query, &name)?;
            Some(Row {
                place: Place::Here,
                path: f.path.clone(),
                repos: vec![f.path.clone()],
                name,
                hits: m.hits,
                repo: true,
                gone: false,
            })
        });
        let inside = folder.map_or(Vec::new(), |f| {
            fuzzy_filter(&f.folders, query, |f| &f.name)
                .into_iter()
                .map(|f| Row {
                    place: Place::Inside,
                    repos: match f.item.repo {
                        true => vec![f.item.path.clone()],
                        false => Vec::new(),
                    },
                    path: f.item.path,
                    name: f.item.name,
                    hits: f.hits,
                    repo: f.item.repo,
                    gone: false,
                })
                .collect()
        });
        Rows {
            recent,
            here,
            inside,
        }
    }

    pub fn len(&self) -> usize {
        self.recent.len() + usize::from(self.here.is_some()) + self.inside.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The row at `i`, counting through them all in order.
    pub fn get(&self, i: usize) -> Option<&Row> {
        self.recent
            .iter()
            .chain(self.here.iter())
            .chain(self.inside.iter())
            .nth(i)
    }

    /// The rows in the folder's list: this folder, then its folders.
    pub fn in_folder(&self) -> impl Iterator<Item = &Row> {
        self.here.iter().chain(self.inside.iter())
    }

    /// Where the folder's list starts, counting through them all.
    pub fn folder_start(&self) -> usize {
        self.recent.len()
    }
}

/// The row the arrows moved to, kept inside the rows there are.
pub fn at(at: Option<usize>, len: usize) -> Option<usize> {
    at.filter(|_| len > 0).map(|i| i.min(len - 1))
}

/// Where a press of ↓ (`down`) or ↑ moves from `now`, among `len` rows.
/// The first press lights the first row.
pub fn step(now: Option<usize>, down: bool, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match (at(now, len), down) {
        (None, _) => 0,
        (Some(i), true) => (i + 1).min(len - 1),
        (Some(i), false) => i.saturating_sub(1),
    })
}

/// The repos picked, in the order they were clicked, and where the
/// last plain or Ctrl (or Cmd) click landed: Shift+click picks from there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picks {
    pub picked: Vec<String>,
    pub anchor: Option<String>,
}

impl Picks {
    /// A click on `path`, like in a file manager: a plain click picks
    /// one repo, `add` (Ctrl or Cmd) adds or drops one, `shift` picks
    /// the run from the last click. `rows` are the repos in the order
    /// they show.
    pub fn click(&mut self, path: &str, add: bool, shift: bool, rows: &[String]) {
        let p = norm(path).to_string();
        let index = |q: &str| rows.iter().position(|r| norm(r) == q);
        if shift
            && let Some(a) = self.anchor.as_deref().and_then(index)
            && let Some(b) = index(&p)
        {
            let mut run: Vec<String> = rows[a.min(b)..=a.max(b)]
                .iter()
                .map(|r| norm(r).to_string())
                .collect();
            // The anchor first, so the run reads in click order.
            if b < a {
                run.reverse();
            }
            self.picked = match add {
                true => {
                    let mut now: Vec<String> = self
                        .picked
                        .iter()
                        .filter(|q| !run.contains(q))
                        .cloned()
                        .collect();
                    now.extend(run);
                    now
                }
                false => run,
            };
            return;
        }
        self.anchor = Some(p.clone());
        if !add {
            self.picked = vec![p];
        } else if let Some(i) = self.picked.iter().position(|q| *q == p) {
            self.picked.remove(i);
        } else {
            self.picked.push(p);
        }
    }

    /// Whether `path` is picked.
    pub fn has(&self, path: &str) -> bool {
        self.picked.iter().any(|p| p == norm(path))
    }
}

/// Of `picked`, the repos not open in `open` yet: what Add to this
/// canvas adds.
pub fn to_add(picked: &[String], open: &[String]) -> Vec<String> {
    repos_in(picked)
        .iter()
        .filter(|p| !open.iter().any(|o| norm(o) == norm(p)))
        .cloned()
        .collect()
}

/// What the footer says of the picked repos: nothing when none is.
pub fn picked_note(picked: &[String]) -> String {
    match repos_in(picked).as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        many => format!(
            "{} repos picked: {}",
            many.len(),
            many.iter()
                .map(|p| base_name(p))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Why `path` didn't open, in plain words. `found` says what
/// `/api/browse` found there: `None` when nothing is there any more,
/// `Some(true)` for the top of a repo. `error` is the server's own
/// words, for what is left.
pub fn why_not(path: &str, found: Option<bool>, error: &str) -> String {
    match found {
        None => format!("{path} is gone. It was moved or deleted."),
        Some(false) => format!("{path} is not a git repo."),
        Some(true) => format!("Couldn't open {path}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Place, Recent, Rows, at, base_name, fits, norm, parent_of, picked_note, recent_order, step,
        why_not,
    };
    use crate::api::picker::{Folder, FolderList};

    fn recent_of(paths: &[&str]) -> Vec<Recent> {
        paths.iter().map(|p| Recent::new(*p, false)).collect()
    }

    fn folder(path: &str, repo: bool, names: &[(&str, bool)]) -> FolderList {
        FolderList {
            path: path.to_string(),
            parent: Some(parent_of(path).to_string()),
            repo,
            folders: names
                .iter()
                .map(|(name, repo)| Folder {
                    name: name.to_string(),
                    path: format!("{path}/{name}"),
                    repo: *repo,
                })
                .collect(),
        }
    }

    #[test]
    fn paths() {
        assert_eq!(norm("/a/b/"), "/a/b");
        assert_eq!(norm("/"), "/");
        assert_eq!(base_name("/a/repo/"), "repo");
        assert_eq!(base_name("/"), "/");
        assert_eq!(parent_of("/a/b/repo"), "/a/b");
        assert_eq!(parent_of("/a/b/repo/"), "/a/b");
        assert_eq!(parent_of("/repo"), "/repo");
        assert_eq!(base_name("C:\\code\\app"), "app");
    }

    #[test]
    fn with_no_query_everything_shows_in_order() {
        let recent = recent_of(&["/r/kopling/", "/r/web"]);
        let here = folder("/r", false, &[("api", true), ("docs", false)]);
        let rows = Rows::new(&recent, Some(&here), "");
        assert_eq!(rows.len(), 4);
        assert_eq!(rows.get(0).unwrap().path, "/r/kopling");
        assert_eq!(rows.get(0).unwrap().name, "kopling");
        assert_eq!(rows.get(2).unwrap().name, "api");
        assert_eq!(rows.get(3).unwrap().place, Place::Inside);
        assert!(!rows.get(3).unwrap().repo);
        assert!(rows.here.is_none());
        assert_eq!(rows.folder_start(), 2);
    }

    #[test]
    fn a_query_narrows_recent_and_the_folder() {
        let recent = recent_of(&["/r/kopling", "/r/web"]);
        let here = folder("/r", false, &[("api", true), ("kopdocs", false)]);
        let rows = Rows::new(&recent, Some(&here), "kp");
        let names: Vec<_> = (0..rows.len())
            .map(|i| rows.get(i).unwrap().name.clone())
            .collect();
        assert_eq!(names, ["kopling", "kopdocs"]);
        assert_eq!(rows.get(0).unwrap().hits, vec![0, 2]);
    }

    #[test]
    fn a_folder_that_is_a_repo_shows_itself_first() {
        let here = folder("/r/app", true, &[("src", false)]);
        let rows = Rows::new(&[], Some(&here), "");
        let first = rows.get(0).unwrap();
        assert_eq!((first.place, first.name.as_str()), (Place::Here, "app"));
        // Only while the query fits its name.
        assert!(Rows::new(&[], Some(&here), "src").here.is_none());
        assert!(Rows::new(&[], Some(&here), "ap").here.is_some());
    }

    #[test]
    fn the_recent_list_has_no_cap() {
        let paths: Vec<String> = (0..60).map(|i| format!("/r/repo{i}")).collect();
        let recent: Vec<Recent> = paths.iter().map(|p| Recent::new(p, false)).collect();
        let rows = Rows::new(&recent, None, "");
        assert_eq!(rows.recent.len(), 60);
        assert_eq!(rows.folder_start(), 60);
    }

    #[test]
    fn the_tab_it_came_from_goes_on_top_once() {
        let recent = vec![
            Recent::new("/r/a", false),
            Recent::new("/r/b/", false),
            Recent::new("/r/c", true),
        ];
        let order = recent_order(&["/r/b".to_string()], &recent);
        let paths: Vec<_> = order.iter().map(|r| r.repos[0].as_str()).collect();
        assert_eq!(paths, ["/r/b", "/r/a", "/r/c"]);
        assert!(order[2].gone);
        // A repo not in the list yet goes on top too.
        let order = recent_order(&["/r/new".to_string()], &recent);
        assert_eq!(order[0], Recent::new("/r/new", false));
        assert_eq!(order.len(), 4);
        // With none, the list as it was.
        assert_eq!(recent_order(&[], &recent).len(), 3);
    }

    #[test]
    fn a_query_narrows_recent_by_name_or_path() {
        let recent = recent_of(&["/home/me/code/kopling", "/home/me/work/web", "/srv/api"]);
        let here = folder("/r", false, &[("kopdocs", false)]);
        let names = |query: &str| -> Vec<String> {
            Rows::new(&recent, Some(&here), query)
                .recent
                .iter()
                .map(|r| r.name.clone())
                .collect()
        };
        assert_eq!(names(""), ["kopling", "web", "api"]);
        // By name, letters in order, newest first still.
        assert_eq!(names("kpl"), ["kopling"]);
        // By path: a folder above it.
        assert_eq!(names("work"), ["web"]);
        assert_eq!(names("/HOME/me"), ["kopling", "web"]);
        assert!(names("zzz").is_empty());
        // The folder's rows go by name only.
        assert_eq!(Rows::new(&recent, Some(&here), "kpd").inside.len(), 1);
        assert!(Rows::new(&recent, Some(&here), "work").inside.is_empty());
        // The letters it found light up in the name.
        let k = vec!["/x/kopling".to_string()];
        assert_eq!(fits("kpl", &k), Some(vec![0, 2, 3]));
        assert_eq!(fits("x/k", &k), Some(vec![]));
        assert_eq!(fits("q", &k), None);
    }

    #[test]
    fn a_canvas_of_several_repos_is_one_row() {
        let both = vec!["/r/api/".to_string(), "/r/web".to_string()];
        let recent = vec![
            Recent::canvas(both.clone(), false),
            Recent::new("/r/api", false),
        ];
        let rows = Rows::new(&recent, None, "");
        assert_eq!(rows.recent.len(), 2);
        let row = &rows.recent[0];
        assert_eq!(row.name, "api + web");
        assert_eq!(row.repos, ["/r/api", "/r/web"]);
        // Found by either repo's name or path.
        assert_eq!(Rows::new(&recent, None, "web").recent.len(), 1);
        assert_eq!(Rows::new(&recent, None, "/r/api").recent.len(), 2);
        // Picking it picks both repos, each once.
        let picked = vec![row.path.clone(), "/r/api".to_string()];
        assert_eq!(super::repos_in(&picked), ["/r/api", "/r/web"]);
        assert_eq!(picked_note(&picked), "2 repos picked: api, web");
        assert_eq!(super::to_add(&picked, &["/r/web".to_string()]), ["/r/api"]);
        // The tab it came from tops the list once, in any order.
        let order = recent_order(&["/r/web".into(), "/r/api".into()], &recent);
        assert_eq!(order.len(), 2);
        assert_eq!(order[0].repos, ["/r/web", "/r/api"]);
    }

    #[test]
    fn a_gone_repo_stays_in_the_list_marked() {
        let recent = vec![Recent::new("/r/old", true), Recent::new("/r/new", false)];
        let rows = Rows::new(&recent, None, "");
        assert!(rows.get(0).unwrap().gone);
        assert!(!rows.get(1).unwrap().gone);
        assert!(rows.get(0).unwrap().repo);
    }

    #[test]
    fn arrows_stay_inside_the_rows() {
        assert_eq!(step(None, true, 3), Some(0));
        assert_eq!(step(None, false, 3), Some(0));
        assert_eq!(step(Some(0), true, 3), Some(1));
        assert_eq!(step(Some(2), true, 3), Some(2));
        assert_eq!(step(Some(0), false, 3), Some(0));
        assert_eq!(step(Some(9), false, 3), Some(1));
        assert_eq!(step(Some(1), true, 0), None);
        assert_eq!(at(Some(5), 2), Some(1));
        assert_eq!(at(Some(5), 0), None);
    }

    fn list_of(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn clicks_pick_like_a_file_manager() {
        let rows = list_of(&["/r/a", "/r/b", "/r/c", "/r/d"]);
        let mut p = super::Picks::default();
        p.click("/r/b", false, false, &rows);
        assert_eq!(p.picked, ["/r/b"]);
        // Ctrl adds, and drops one picked already.
        p.click("/r/d/", true, false, &rows);
        assert_eq!(p.picked, ["/r/b", "/r/d"]);
        p.click("/r/b", true, false, &rows);
        assert_eq!(p.picked, ["/r/d"]);
        // Shift picks the run from the last click, that one first.
        p.click("/r/a", false, true, &rows);
        assert_eq!(p.picked, ["/r/b", "/r/a"]);
        // A plain click picks one again.
        p.click("/r/c", false, false, &rows);
        assert_eq!(p.picked, ["/r/c"]);
        p.click("/r/d", false, true, &rows);
        assert_eq!(p.picked, ["/r/c", "/r/d"]);
        assert!(p.has("/r/d/"));
    }

    #[test]
    fn ctrl_shift_adds_the_run_to_what_is_picked() {
        let rows = list_of(&["/r/a", "/r/b", "/r/c", "/r/d"]);
        let mut p = super::Picks::default();
        p.click("/r/a", false, false, &rows);
        p.click("/r/c", true, false, &rows);
        p.click("/r/d", true, true, &rows);
        assert_eq!(p.picked, ["/r/a", "/r/c", "/r/d"]);
    }

    #[test]
    fn add_leaves_out_repos_open_now() {
        let picked = list_of(&["/r/a", "/r/b"]);
        assert_eq!(super::to_add(&picked, &list_of(&["/r/a/"])), ["/r/b"]);
    }

    #[test]
    fn the_footer_says_what_is_picked() {
        assert_eq!(picked_note(&[]), "");
        assert_eq!(picked_note(&["/r/app".into()]), "/r/app");
        assert_eq!(
            picked_note(&["/r/app".into(), "/r/web/".into()]),
            "2 repos picked: app, web"
        );
    }

    #[test]
    fn errors_are_plain() {
        assert_eq!(
            why_not("/r/old", None, "x"),
            "/r/old is gone. It was moved or deleted."
        );
        assert_eq!(why_not("/tmp", Some(false), "x"), "/tmp is not a git repo.");
        assert_eq!(
            why_not("/r/bare", Some(true), "bare repositories are not supported"),
            "Couldn't open /r/bare: bare repositories are not supported"
        );
    }
}
