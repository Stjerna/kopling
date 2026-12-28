//! Checks Tree-sitter links with language servers, and takes the errors
//! and warnings they report on the changed lines.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use kopling_git::{FileChange, LineKind};
use kopling_lsp::{Diagnostic, Pool};
use kopling_syntax::Language;

use crate::parse::Parsed;
use crate::{FileNode, OutsideUse, SymbolChange, UseMap};

/// For every changed file a server can read, asks where its changed
/// symbols and its linked names are used. Then:
/// - links the server confirms are marked confirmed,
/// - links it does not find are dropped,
/// - links it finds that Tree-sitter missed are added,
/// - uses in files outside the diff go into `used_elsewhere`.
///
/// Names the server was not asked about keep their Tree-sitter links.
pub(crate) fn refine(
    pool: &mut Pool,
    files: &mut [FileNode],
    parsed: &[Parsed],
    uses: &mut UseMap,
) {
    let by_path: HashMap<&Path, usize> = files
        .iter()
        .enumerate()
        .filter_map(|(i, f)| Some((f.change.new_path.as_deref()?, i)))
        .collect();

    let mut groups: HashMap<Language, Vec<usize>> = HashMap::new();
    for (i, f) in files.iter().enumerate() {
        if let Some(language) = f.language.filter(|l| l.has_symbols())
            && parsed[i].on_disk
            && parsed[i].new_source.is_some()
            && kopling_lsp::serves(f.change.path())
        {
            groups.entry(language.family()).or_default().push(i);
        }
    }

    // (to, name) pairs the server answered for.
    let mut checked: HashSet<(usize, String)> = HashSet::new();
    let mut found: UseMap = UseMap::new();
    let mut elsewhere: HashMap<(usize, String), BTreeMap<PathBuf, BTreeSet<u32>>> = HashMap::new();
    // (file, name) -> whether the server found any use of it, anywhere.
    let mut used: HashMap<(usize, String), bool> = HashMap::new();
    // (file, its findings on added lines).
    let mut findings: Vec<(usize, Vec<Diagnostic>)> = Vec::new();

    for (&family, members) in &groups {
        let docs: Vec<(&Path, &[u8])> = members
            .iter()
            .map(|&i| {
                (
                    files[i].change.path(),
                    parsed[i].new_source.as_deref().unwrap_or_default(),
                )
            })
            .collect();
        if !pool.prepare(family, &docs) {
            continue;
        }

        let paths: Vec<&Path> = docs.iter().map(|(path, _)| *path).collect();
        let mut reported = pool.diagnostics(family, &paths);
        for &i in members {
            if let Some(list) = reported.remove(files[i].change.path()) {
                findings.push((i, on_added_lines(&files[i].change, list)));
            }
        }

        for &to in members {
            let mut names: HashSet<&str> = files[to]
                .symbols
                .iter()
                .filter(|s| s.change != SymbolChange::Removed)
                .map(|s| s.name.as_str())
                .collect();
            for ((_, target), linked) in uses.iter() {
                if *target == to {
                    names.extend(linked.keys().map(String::as_str));
                }
            }

            let path = files[to].change.path();
            let source = parsed[to].new_source.as_deref().unwrap_or_default();
            let defs = parsed[to].new.iter().flat_map(|s| &s.definitions);
            for def in defs.filter(|d| names.contains(d.name.as_str())) {
                let language = files[to].language.unwrap_or(family);
                let Ok(refs) =
                    pool.references(language, path, source, def.name_line, def.name_column)
                else {
                    continue;
                };
                checked.insert((to, def.name.clone()));
                // Some servers list the definition itself; it is no use.
                let any = refs
                    .iter()
                    .any(|loc| loc.path != path || loc.line != def.name_line);
                *used.entry((to, def.name.clone())).or_default() |= any;
                for loc in refs {
                    match by_path.get(loc.path.as_path()) {
                        Some(&from) if from == to => {}
                        // A changed file whose disk copy matches the diff.
                        Some(&from) if parsed[from].on_disk => {
                            let info = found
                                .entry((from, to))
                                .or_default()
                                .entry(def.name.clone())
                                .or_default();
                            info.lines.insert(loc.line);
                            info.confirmed = true;
                        }
                        Some(_) => {}
                        None => {
                            elsewhere
                                .entry((to, def.name.clone()))
                                .or_default()
                                .entry(loc.path)
                                .or_default()
                                .insert(loc.line);
                        }
                    }
                }
            }
        }
    }

    for (file, list) in findings {
        files[file].findings = list;
    }

    // Drop Tree-sitter guesses the server checked and did not confirm.
    for ((_, to), names) in uses.iter_mut() {
        names.retain(|name, _| !checked.contains(&(*to, name.clone())));
    }
    for (key, names) in found {
        uses.entry(key).or_default().extend(names);
    }

    for ((file, name), any) in used {
        for symbol in files[file].symbols.iter_mut().filter(|s| s.name == name) {
            symbol.unused = !any;
        }
    }

    for ((file, name), paths) in elsewhere {
        let outside: Vec<OutsideUse> = paths
            .into_iter()
            .map(|(path, lines)| OutsideUse {
                path,
                lines: lines.into_iter().collect(),
            })
            .collect();
        for symbol in files[file].symbols.iter_mut().filter(|s| s.name == name) {
            symbol.used_elsewhere = outside.clone();
        }
    }
}

/// The diagnostics that start on a line the diff added. The rest were
/// there before, or are about code the change didn't touch.
fn on_added_lines(change: &FileChange, list: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let added: HashSet<u32> = change
        .hunks
        .iter()
        .flat_map(|h| &h.lines)
        .filter(|l| l.kind == LineKind::Added)
        .filter_map(|l| l.new_no)
        .collect();
    list.into_iter()
        .filter(|d| added.contains(&d.line))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kopling_git::{ChangeStatus, DiffLine, Hunk};
    use kopling_lsp::Severity;

    fn line(kind: LineKind, old_no: Option<u32>, new_no: Option<u32>) -> DiffLine {
        DiffLine {
            kind,
            old_no,
            new_no,
            content: String::new(),
        }
    }

    fn at(line: u32) -> Diagnostic {
        Diagnostic {
            line,
            end_line: line,
            severity: Severity::Error,
            message: format!("on {line}"),
            source: None,
            code: None,
        }
    }

    #[test]
    fn keeps_only_findings_on_added_lines() {
        let change = FileChange {
            status: ChangeStatus::Modified,
            old_path: Some("a.rs".into()),
            new_path: Some("a.rs".into()),
            binary: false,
            whitespace_only: false,
            additions: 1,
            deletions: 1,
            hunks: vec![Hunk {
                old_start: 4,
                old_lines: 2,
                new_start: 4,
                new_lines: 2,
                lines: vec![
                    line(LineKind::Context, Some(4), Some(4)),
                    line(LineKind::Removed, Some(5), None),
                    line(LineKind::Added, None, Some(5)),
                ],
            }],
        };
        let kept = on_added_lines(&change, vec![at(1), at(4), at(5), at(9)]);
        assert_eq!(kept, [at(5)]);
    }
}
