//! Reads both versions of a changed file, finds the symbols the diff
//! touched, and colors the diff lines.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::Result;
use git2::Repository;
use kopling_git::{FileChange, LineKind, NewSide, Side, Sides};
use kopling_syntax::{Definition, Field, FileSymbols, Language, Span, UseKind};

use crate::{ChangedSymbol, Contract, FieldChange, NameAt, Route, SymbolChange, contract, rest};

/// Symbols for both versions of a file.
#[derive(Default)]
pub(crate) struct Parsed {
    pub(crate) old: Option<FileSymbols>,
    pub(crate) new: Option<FileSymbols>,
    /// The contents, kept for highlighting and the language server.
    pub(crate) old_source: Option<Vec<u8>>,
    pub(crate) new_source: Option<Vec<u8>>,
    /// True when the new contents match the file on disk. Language servers
    /// read the disk, so their line numbers only fit when this holds.
    pub(crate) on_disk: bool,
}

pub(crate) fn parse_file(
    repo: &Repository,
    sides: &Sides,
    change: &FileChange,
    root: &Path,
) -> Result<Parsed> {
    if change.binary {
        return Ok(Parsed::default());
    }
    let read = |side, path: &Option<PathBuf>| -> Result<Option<Vec<u8>>> {
        match path {
            Some(path) => kopling_git::read_file(repo, sides, side, path),
            None => Ok(None),
        }
    };
    // A file that fails to parse just gets no symbols.
    let parse = |path: &Option<PathBuf>, source: &Option<Vec<u8>>| {
        let (Some(path), Some(source)) = (path, source) else {
            return None;
        };
        kopling_syntax::extract(path, source).ok().flatten()
    };

    let old_source = read(Side::Old, &change.old_path)?;
    let new_source = read(Side::New, &change.new_path)?;
    let on_disk = match (&change.new_path, &new_source, sides.new) {
        (_, _, NewSide::WorkingTree) => true,
        (Some(path), Some(source), NewSide::Tree(_)) => {
            std::fs::read(root.join(path)).is_ok_and(|disk| &disk == source)
        }
        _ => false,
    };
    Ok(Parsed {
        old: parse(&change.old_path, &old_source),
        new: parse(&change.new_path, &new_source),
        old_source,
        new_source,
        on_disk,
    })
}

pub(crate) fn changed_symbols(change: &FileChange, parsed: &Parsed) -> Vec<ChangedSymbol> {
    let mut added_lines = BTreeSet::new();
    let mut removed_lines = BTreeSet::new();
    for line in change.hunks.iter().flat_map(|h| &h.lines) {
        match line.kind {
            LineKind::Added => added_lines.extend(line.new_no),
            LineKind::Removed => removed_lines.extend(line.old_no),
            LineKind::Context => {}
        }
    }
    let touches = |d: &Definition, lines: &BTreeSet<u32>| {
        lines.range(d.start_line..=d.end_line).next().is_some()
    };
    let key = |d: &Definition| (d.name.clone(), d.kind.clone());

    let old_defs: &[Definition] = parsed.old.as_ref().map_or(&[], |s| &s.definitions);
    let new_defs: &[Definition] = parsed.new.as_ref().map_or(&[], |s| &s.definitions);
    let old_by_key: HashMap<_, _> = old_defs.iter().map(|d| (key(d), d)).collect();
    let new_keys: HashSet<_> = new_defs.iter().map(key).collect();

    let mut symbols = Vec::new();
    let mut seen = HashSet::new();
    for d in new_defs {
        if !touches(d, &added_lines) && !lost_lines_inside(change, d) {
            continue;
        }
        let old = old_by_key.get(&key(d));
        let change = if old.is_some() {
            SymbolChange::Modified
        } else {
            SymbolChange::Added
        };
        if seen.insert((key(d), change)) {
            let mut s = symbol(d, change);
            if let Some(old) = old {
                s.signature_changed = signature_changed(old, d);
                if let (Some(a), Some(b)) = (&old.fields, &d.fields) {
                    s.fields = field_changes(a, b);
                }
            }
            symbols.push(s);
        }
    }
    for d in old_defs {
        if !new_keys.contains(&key(d))
            && touches(d, &removed_lines)
            && seen.insert((key(d), SymbolChange::Removed))
        {
            symbols.push(symbol(d, SymbolChange::Removed));
        }
    }
    symbols
}

/// The fields that differ between a type's old and new version: new ones
/// first, in their order, then removed ones.
fn field_changes(old: &[Field], new: &[Field]) -> Vec<FieldChange> {
    let mut out = Vec::new();
    for f in new {
        match old.iter().find(|o| o.name == f.name) {
            Some(o) if o.ty == f.ty => {}
            Some(o) => out.push(FieldChange {
                name: f.name.clone(),
                change: SymbolChange::Modified,
                old_type: Some(o.ty.clone()),
                new_type: Some(f.ty.clone()),
            }),
            None => out.push(FieldChange {
                name: f.name.clone(),
                change: SymbolChange::Added,
                old_type: None,
                new_type: Some(f.ty.clone()),
            }),
        }
    }
    for o in old {
        if !new.iter().any(|f| f.name == o.name) {
            out.push(FieldChange {
                name: o.name.clone(),
                change: SymbolChange::Removed,
                old_type: Some(o.ty.clone()),
                new_type: None,
            });
        }
    }
    out
}

/// Calls the file makes to its own changed symbols, from inside its
/// changed symbols, with the lines of each call.
pub(crate) fn calls_inside(symbols: &[ChangedSymbol], parsed: &Parsed) -> Vec<NameAt> {
    let Some(new) = &parsed.new else {
        return Vec::new();
    };
    let live: Vec<&ChangedSymbol> = symbols
        .iter()
        .filter(|s| s.change != SymbolChange::Removed)
        .collect();
    let mut calls: Vec<NameAt> = Vec::new();
    for r in &new.references {
        let inside = live
            .iter()
            .any(|s| (s.start_line..=s.end_line).contains(&r.line));
        if r.kind != UseKind::Call || !inside || !live.iter().any(|s| s.name == r.name) {
            continue;
        }
        match calls.iter_mut().find(|c| c.name == r.name) {
            Some(c) if !c.lines.contains(&r.line) => c.lines.push(r.line),
            Some(_) => {}
            None => calls.push(NameAt {
                name: r.name.clone(),
                lines: vec![r.line],
            }),
        }
    }
    calls
}

/// The file's routes, with the ones on lines the diff touched marked.
pub(crate) fn file_routes(change: &FileChange, parsed: &Parsed) -> Vec<Route> {
    let deleted = change.new_path.is_none();
    let (path, source) = if deleted {
        (&change.old_path, &parsed.old_source)
    } else {
        (&change.new_path, &parsed.new_source)
    };
    let (Some(language), Some(source)) = (
        path.as_deref().and_then(Language::from_path),
        source.as_deref().and_then(|s| std::str::from_utf8(s).ok()),
    ) else {
        return Vec::new();
    };
    let touched: HashSet<u32> = change
        .hunks
        .iter()
        .flat_map(|h| &h.lines)
        .filter_map(|l| match l.kind {
            LineKind::Added => l.new_no,
            LineKind::Removed if deleted => l.old_no,
            _ => None,
        })
        .collect();
    let mut routes = rest::routes(language, source);
    for r in &mut routes {
        r.changed = touched.contains(&r.line);
    }
    routes
}

/// The contract in a YAML or JSON file, compared with its old version.
pub(crate) fn file_contract(change: &FileChange, parsed: &Parsed) -> Option<Contract> {
    let is_spec_file = |path: &Option<PathBuf>| {
        path.as_deref()
            .and_then(Path::extension)
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e, "yaml" | "yml" | "json"))
    };
    if !is_spec_file(&change.old_path) && !is_spec_file(&change.new_path) {
        return None;
    }
    let read = |path: &Option<PathBuf>, source: &Option<Vec<u8>>| {
        if !is_spec_file(path) {
            return None;
        }
        contract::parse(std::str::from_utf8(source.as_deref()?).ok()?)
    };
    contract::compare(
        read(&change.old_path, &parsed.old_source),
        read(&change.new_path, &parsed.new_source),
    )
}

/// Colors each diff line from a highlight of the whole file it belongs
/// to: removed lines from the old file, the others from the new one.
pub(crate) fn highlight_hunks(change: &FileChange, parsed: &Parsed) -> Vec<Vec<Vec<Span>>> {
    let highlight = |path: &Option<PathBuf>, source: &Option<Vec<u8>>| {
        let language = Language::from_path(path.as_deref()?)?;
        kopling_syntax::highlight_lines(language, source.as_deref()?).ok()
    };
    let old = highlight(&change.old_path, &parsed.old_source);
    let new = highlight(&change.new_path, &parsed.new_source);
    if old.is_none() && new.is_none() {
        return Vec::new();
    }
    let spans = |lines: &Option<Vec<Vec<Span>>>, no: Option<u32>| {
        let (lines, no) = (lines.as_ref()?, no?);
        lines.get(no as usize - 1).cloned()
    };
    change
        .hunks
        .iter()
        .map(|hunk| {
            hunk.lines
                .iter()
                .map(|line| match line.kind {
                    LineKind::Removed => spans(&old, line.old_no),
                    LineKind::Added | LineKind::Context => spans(&new, line.new_no),
                })
                .map(Option::unwrap_or_default)
                .collect()
        })
        .collect()
}

/// A definition whose body only lost lines has no added lines in it. This
/// checks for removed lines that sat between its first and last line.
fn lost_lines_inside(change: &FileChange, d: &Definition) -> bool {
    change.hunks.iter().any(|hunk| {
        // The new-file line just before the current position.
        let mut last_new = hunk.new_start.saturating_sub(1);
        hunk.lines.iter().any(|line| {
            if line.kind != LineKind::Removed {
                last_new = line.new_no.unwrap_or(last_new);
                return false;
            }
            last_new >= d.start_line && last_new < d.end_line
        })
    })
}

/// True when the heads differ by more than layout: spaces, line breaks
/// and trailing commas don't count.
fn signature_changed(old: &Definition, new: &Definition) -> bool {
    let shape = |s: &str| {
        let mut out = String::with_capacity(s.len());
        for c in s.chars().filter(|c| !c.is_whitespace()) {
            if matches!(c, ')' | ']' | '>' | '}') && out.ends_with(',') {
                out.pop();
            }
            out.push(c);
        }
        out
    };
    match (&old.signature, &new.signature) {
        (Some(a), Some(b)) => shape(a) != shape(b),
        _ => false,
    }
}

fn symbol(d: &Definition, change: SymbolChange) -> ChangedSymbol {
    ChangedSymbol {
        name: d.name.clone(),
        kind: d.kind.clone(),
        change,
        start_line: d.start_line,
        end_line: d.end_line,
        used_elsewhere: Vec::new(),
        unused: false,
        signature_changed: false,
        fields: Vec::new(),
    }
}
