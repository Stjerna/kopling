//! `kopling summary`: the summary of a change, for the canvas to show.
//! An agent writes it here; the canvas links it to the files.

use std::io::Read;

use anyhow::{Context, Result, bail};
use kopling_git::DiffRange;
use kopling_summary::{Change, Flag, Input, Level, Location, Store, Summary, report};

use crate::{SummaryArgs, SummaryCommand, SummaryTarget};

pub fn run(args: SummaryArgs) -> Result<()> {
    let store = Store::open()?;
    match args.command {
        None => show(&store, &change(&args.target)?, args.json),
        Some(SummaryCommand::Set {
            target,
            json,
            author,
        }) => {
            let target = change(&target)?;
            let mut text = String::new();
            std::io::stdin()
                .read_to_string(&mut text)
                .context("could not read stdin")?;
            if text.trim().is_empty() {
                bail!(
                    "nothing came on stdin. Pipe the summary in, like `kopling summary set < summary.md`"
                );
            }
            let mut input: Input = if json {
                serde_json::from_str(&text)
                    .context("the JSON doesn't fit; see `kopling summary --help`")?
            } else {
                Input {
                    body: text.trim_end().to_string(),
                    ..Input::default()
                }
            };
            target.anchor_notes(&mut input.steps);
            let saved = store.set(&target.key, &target.writer(author), input)?;
            println!("Saved the summary of {}.", target.key.range);
            // What in it does not fit the changes goes to stderr, after the
            // save, so piping stdout stays quiet and the writer sees why.
            let said = report(
                &target.check(&saved.flags, &saved.steps),
                "Fix them and run kopling summary set again.",
            );
            if !said.is_empty() {
                eprintln!("{said}");
            }
            Ok(())
        }
        Some(SummaryCommand::Flag {
            target,
            at,
            reason,
            must,
            author,
        }) => {
            let target = change(&target)?;
            let at = Location::parse(&at);
            let flag = Flag {
                path: at.path,
                line: at.lines.map(|l| l.start),
                reason: reason.join(" "),
                level: if must { Level::Must } else { Level::Look },
            };
            let summary = store.flag(&target.key, &target.writer(author), flag)?;
            let flag = summary.flags.last().expect("just flagged");
            warn_unchanged(&target, [flag.path.as_str()]);
            println!("Flagged {}.", flag.path);
            Ok(())
        }
        Some(SummaryCommand::Clear { target }) => {
            let target = change(&target)?;
            match store.clear(&target.key)? {
                Some(_) => println!("Cleared the summary of {}.", target.key.range),
                None => println!("There was no summary of {}.", target.key.range),
            }
            Ok(())
        }
    }
}

/// The change a command works on: `--repo`, or the one you are in.
fn change(args: &SummaryTarget) -> Result<Change> {
    let start = match &args.repo {
        Some(path) => path.clone(),
        None => std::env::current_dir()?,
    };
    Change::read(&start, &range(args))
}

pub(crate) fn range(args: &SummaryTarget) -> DiffRange {
    if let Some(n) = args.last {
        DiffRange::LastCommits { n }
    } else if let Some(base) = &args.base {
        DiffRange::Branch { base: base.clone() }
    } else if let (Some(from), Some(to)) = (&args.from, &args.to) {
        DiffRange::Refs {
            from: from.clone(),
            to: to.clone(),
        }
    } else {
        DiffRange::Uncommitted
    }
}

/// Says when a path isn't in the changes, as it's likely a typo.
fn warn_unchanged<'a>(target: &Change, paths: impl IntoIterator<Item = &'a str>) {
    for path in target.unchanged(paths) {
        eprintln!("Note: {path} has no changes in {}.", target.key.range);
    }
}

fn show(store: &Store, target: &Change, json: bool) -> Result<()> {
    let summary = store.get(&target.key)?;
    if json {
        let view = summary.map(|s| target.view(s));
        println!("{}", serde_json::to_string_pretty(&view)?);
        return Ok(());
    }
    let Some(s) = summary else {
        println!(
            "No summary of {} in {}.",
            target.key.range,
            target.key.repo.display()
        );
        println!("\nWrite one: kopling summary set < summary.md");
        println!("More:      kopling summary --help");
        return Ok(());
    };
    print!("{}", text(&s, target));
    Ok(())
}

fn text(s: &Summary, target: &Change) -> String {
    let mut out = format!(
        "Summary of {} in {}, by {}, {}\n",
        s.range,
        s.repo.display(),
        s.author,
        s.created_at
    );
    if s.out_of_date(&target.diff) {
        out += "Out of date: the changes moved on since it was written.\n";
    }
    if !s.body.is_empty() {
        out += &format!("\n{}\n", s.body);
    }
    if !s.flags.is_empty() {
        out += "\nFlagged:\n";
        let mut flags: Vec<&Flag> = s.flags.iter().collect();
        flags.sort_by_key(|f| std::cmp::Reverse(f.level));
        for f in flags {
            let level = match f.level {
                Level::Must => "must",
                Level::Look => "look",
            };
            let at = match f.line {
                Some(line) => format!("{}:{line}", f.path),
                None => f.path.clone(),
            };
            out += &format!("  {level}  {at}  {}\n", f.reason);
        }
    }
    if !s.steps.is_empty() {
        out += "\nSteps:\n";
        for (i, step) in s.steps.iter().enumerate() {
            out += &format!("  {}. {}", i + 1, step.title);
            if !step.why.is_empty() {
                out += &format!(": {}", step.why);
            }
            out += "\n";
            for f in &step.files {
                match f.lines {
                    Some(l) if l.start == l.end => out += &format!("     {}:{}\n", f.path, l.start),
                    Some(l) => out += &format!("     {}:{}-{}\n", f.path, l.start, l.end),
                    None => out += &format!("     {}\n", f.path),
                }
            }
            for (j, n) in step.notes.iter().enumerate() {
                let side = if n.old { " (removed)" } else { "" };
                out += &format!(
                    "     {}.{} {}:{}{side}: {}\n",
                    i + 1,
                    j + 1,
                    n.path,
                    n.line,
                    n.text
                );
            }
        }
    }
    let missing = s.not_mentioned(target.changed.iter().map(String::as_str));
    if !missing.is_empty() {
        out += "\nNot in the summary:\n";
        for path in missing {
            out += &format!("  {path}\n");
        }
    }
    out
}
