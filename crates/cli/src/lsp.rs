//! `kopling lsp`: see which language servers are found, and
//! install, update or remove the ones kopling can download.

use std::io::IsTerminal;

use anyhow::{Context, Result, bail};
use kopling_lsp::{FAMILIES, InstallPlan, InstallStep, Language, Source};

use crate::LspCommand;

pub fn run(command: LspCommand) -> Result<()> {
    match command {
        LspCommand::List => {
            list();
            Ok(())
        }
        LspCommand::Install { language, yes } => install(&language, yes),
        LspCommand::Update { language, yes } => update(language.as_deref(), yes),
        LspCommand::Remove { language } => remove(&language),
    }
}

fn list() {
    let width = FAMILIES
        .iter()
        .map(|family| family.family_name().len())
        .max()
        .unwrap_or(0);
    for family in FAMILIES {
        let name = family.family_name();
        let line = match kopling_lsp::locate(family) {
            Some((server, path, source)) => {
                let ours = kopling_lsp::installed(family);
                let from = match (source, &ours) {
                    (Source::Installed, Some(ours)) if ours.server == server => {
                        format!("{} installed by kopling", ours.version)
                    }
                    (Source::Installed, _) => "installed by kopling".into(),
                    (Source::Path, _) => "on PATH".into(),
                    (Source::Mason, _) => "from Mason".into(),
                };
                let mut line = format!("{server}, {from}: {}", path.display());
                if source == Source::Installed
                    && let Some(version) = ours.and_then(|ours| ours.update)
                {
                    line += &format!(
                        "\n{:width$}  {version} is out. Run: kopling lsp update {}",
                        "",
                        command_name(name)
                    );
                }
                line
            }
            None => match kopling_lsp::install_plan(family) {
                Some(plan) => format!(
                    "not installed. Run: kopling lsp install {} ({} {})",
                    command_name(name),
                    plan.server,
                    plan.version
                ),
                None => format!(
                    "not installed. Install with: {}",
                    kopling_lsp::install_hint(family)
                ),
            },
        };
        println!("{name:width$}  {line}");
    }
    if let Some(dir) = kopling_lsp::servers_dir() {
        println!("\nServers kopling installs go in {}", dir.display());
    }
}

/// A name the `install` command accepts, without characters a shell would
/// trip over.
pub fn command_name(family_name: &str) -> String {
    let name = family_name.to_lowercase();
    match name.as_str() {
        "javascript/typescript" => "typescript".into(),
        "c/c++" => "c".into(),
        "c#" => "csharp".into(),
        "hcl" => "terraform".into(),
        _ => name,
    }
}

fn install(language: &str, yes: bool) -> Result<()> {
    let family = self::language(language)?;
    if kopling_lsp::install_disabled() {
        bail!("installing language servers is turned off by KOPLING_NO_LSP_INSTALL");
    }
    let Some(plan) = kopling_lsp::install_plan(family) else {
        bail!(
            "kopling can't install a {} server here. Install with: {}",
            family.family_name(),
            kopling_lsp::install_hint(family)
        );
    };
    if let Some((server, path, _)) = kopling_lsp::locate(family) {
        println!("{server} is already installed at {}.", path.display());
        println!("kopling uses that one. Installing anyway.");
    }

    show(&plan);
    if !confirm(yes, "Install it?")? {
        return Ok(());
    }
    run_install(family)?;
    println!("Installed {} {}.", plan.server, plan.version);
    Ok(())
}

fn show(plan: &InstallPlan) {
    println!("This downloads {} {}:", plan.server, plan.version);
    println!("  from {}", plan.source);
    println!("  into {}", plan.folder);
    println!("  project: {}", plan.home);
}

/// True if `yes`, or the user says yes. Fails when it can't ask.
fn confirm(yes: bool, question: &str) -> Result<bool> {
    if yes {
        return Ok(true);
    }
    if !std::io::stdin().is_terminal() {
        bail!("add --yes to go ahead without asking");
    }
    Ok(inquire::Confirm::new(question)
        .with_default(true)
        .prompt()?)
}

fn run_install(family: Language) -> Result<()> {
    kopling_lsp::install(family, |step| {
        let text = match step {
            InstallStep::Downloading => "Downloading…",
            InstallStep::Unpacking => "Unpacking…",
            InstallStep::Npm => "Installing with npm…",
        };
        eprintln!("{text}");
    })?;
    Ok(())
}

fn language(name: &str) -> Result<Language> {
    kopling_lsp::find_language(name).with_context(|| format!("no language server for {name:?}"))
}

/// Updates one language's server, or every out-of-date one kopling
/// installed.
fn update(name: Option<&str>, yes: bool) -> Result<()> {
    if kopling_lsp::install_disabled() {
        bail!("installing language servers is turned off by KOPLING_NO_LSP_INSTALL");
    }
    let families = match name {
        Some(name) => {
            let family = language(name)?;
            let Some(ours) = kopling_lsp::installed(family) else {
                bail!(
                    "kopling didn't install a {} server. Install one with: kopling lsp install {}",
                    family.family_name(),
                    command_name(family.family_name())
                );
            };
            if ours.update.is_none() {
                println!("{} {} is up to date.", ours.server, ours.version);
                return Ok(());
            }
            vec![family]
        }
        None => FAMILIES
            .into_iter()
            .filter(|&family| {
                kopling_lsp::installed(family).is_some_and(|ours| ours.update.is_some())
            })
            .collect(),
    };
    if families.is_empty() {
        println!("The servers kopling installed are up to date.");
        return Ok(());
    }

    let mut plans = Vec::new();
    for &family in &families {
        let ours = kopling_lsp::installed(family).context("not installed")?;
        let plan = kopling_lsp::install_plan(family)
            .with_context(|| format!("kopling can't update {} here", ours.server))?;
        if ours.version == plan.version {
            println!("{} {}: newer packages it needs", ours.server, ours.version);
        } else {
            println!("{} {} → {}", ours.server, ours.version, plan.version);
        }
        plans.push((family, plan));
    }
    println!();
    for (_, plan) in &plans {
        show(plan);
    }
    let question = if plans.len() == 1 {
        "Update it?"
    } else {
        "Update them?"
    };
    if !confirm(yes, question)? {
        return Ok(());
    }
    for (family, plan) in plans {
        run_install(family)?;
        println!("Updated {} to {}.", plan.server, plan.version);
    }
    Ok(())
}

fn remove(name: &str) -> Result<()> {
    let family = language(name)?;
    let removed = kopling_lsp::remove(family)?;
    println!("Removed {} {}.", removed.server, removed.version);
    Ok(())
}
