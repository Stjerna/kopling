use std::io::IsTerminal;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{ArgGroup, Parser};
use git2::Repository;
use inquire::Text;
use kopling_git::DiffRange;
use kopling_lsp::Pool;

#[cfg(not(unix))]
compile_error!("kopling runs on Linux and macOS only.");

mod agent;
mod app;
mod background;
mod bundle;
mod findings;
mod help;
mod logs;
mod lsp;
mod mcp;
mod print;
mod ready;
mod summary;
mod update;

use kopling_server::DEFAULT_LSP_TIMEOUT;

/// See what changed in one or more repos, and how the changes connect.
///
/// It opens the repo in the desktop app, in its own tab, and exits. When
/// the app isn't running, it starts it. A server in the background feeds
/// the app, and later runs reuse that server. It keeps running until
/// `kopling stop`, or set it to stop by itself with `kopling
/// idle-timeout`. Live mode is on, so the canvas follows along as files
/// change and commits land.
///
/// Without a range flag, the canvas opens on uncommitted changes, even when
/// there are none yet. You can switch ranges in the app.
///
/// Give --repo more than once to open several repos on one canvas. A range
/// flag then applies to each of them.
///
/// Outside a git repo, the app opens on a repo picker. You can open other
/// repos from the app too.
#[derive(Parser)]
#[command(version)]
#[command(args_conflicts_with_subcommands = true)]
#[command(group(ArgGroup::new("range").args(["uncommitted", "last", "base", "from"])))]
#[command(after_help = "\
It opens the desktop app and exits. A server in the background keeps the canvas
running. See --help for examples, and for running it from a script or an agent.")]
#[command(after_long_help = help::EXAMPLES)]
struct Args {
    /// Repo to inspect: any path inside it. Defaults to the one you are in.
    /// Repeat it to open several repos on one canvas.
    #[arg(long, short)]
    repo: Vec<PathBuf>,

    /// Show uncommitted changes (working tree vs HEAD). This is the default.
    #[arg(long, short)]
    uncommitted: bool,

    /// Bundle the last N commits.
    #[arg(long, short, value_name = "N")]
    last: Option<usize>,

    /// Show everything on HEAD since it split off from this branch.
    #[arg(long, short, value_name = "BRANCH")]
    base: Option<String>,

    /// Compare two refs or commits. Use with --to.
    #[arg(long, requires = "to", value_name = "REF")]
    from: Option<String>,

    /// End of the range for --from.
    #[arg(long, requires = "from", value_name = "REF")]
    to: Option<String>,

    /// Print a list of changed files instead of opening the canvas.
    #[arg(long, short, conflicts_with = "json")]
    print: bool,

    /// Print the changes as JSON instead of opening the canvas.
    #[arg(long)]
    json: bool,

    /// Port for the canvas server. Defaults to `port` in settings.json,
    /// else 4747, or a free one when 4747 is taken. 0 takes a free one.
    #[arg(long)]
    port: Option<u16>,

    /// Don't open the desktop app. Only start the server.
    #[arg(long)]
    no_open: bool,

    /// Don't use language servers; links are Tree-sitter name matches only.
    /// Set `"lsp": false` in settings.json to always skip them.
    #[arg(long)]
    no_lsp: bool,

    /// Seconds to wait for a language server to finish indexing. Defaults
    /// to `lsp_timeout` in settings.json, else 120.
    #[arg(long, value_name = "SECS")]
    lsp_timeout: Option<u64>,

    /// Run the server here, until Ctrl+C, instead of in the background.
    /// The desktop app only finds the background one, so this opens
    /// nothing: it is for working on the server.
    #[arg(long, conflicts_with_all = ["print", "json"])]
    foreground: bool,

    /// Run as the background server. Runs start it themselves.
    #[arg(long, hide = true, conflicts_with_all = ["print", "json", "foreground"])]
    background_server: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(clap::Subcommand)]
enum Command {
    /// See which language servers are found, and install missing ones.
    #[command(subcommand)]
    Lsp(LspCommand),
    /// Write the summary of a change, for the canvas to show and link to
    /// the files.
    #[command(long_about = help::SUMMARY_HELP, after_long_help = help::SUMMARY_FORMAT)]
    Summary(Box<SummaryArgs>),
    /// List the errors and warnings language servers report on the lines
    /// a change added.
    #[command(long_about = help::FINDINGS_HELP)]
    Findings(Box<FindingsArgs>),
    /// Tell the reviewer the change you worked on is ready for review: a
    /// notification, that opens the canvas.
    #[command(long_about = help::READY_HELP)]
    Ready(Box<ready::ReadyArgs>),
    /// Tell your coding agents about kopling, once: Claude Code, Codex,
    /// opencode and pi.
    #[command(subcommand)]
    Agent(AgentCommand),
    /// Run an MCP server over stdio, for agents: the summary, the comments
    /// and the canvas as tools.
    #[command(long_about = help::MCP_HELP)]
    Mcp,
    /// Start the desktop app, on the repos you give it.
    #[command(long_about = help::APP_HELP)]
    App {
        /// Repos to open, each in a tab of its own: any path inside one.
        /// Leave out to start on a repo picker.
        paths: Vec<PathBuf>,
    },
    /// Update kopling to the newest release now. It also checks by
    /// itself once a day.
    Update,
    /// Show whether the background server runs, and what it has open.
    Status,
    /// Stop the background server. Open tabs close.
    Stop,
    /// Restart the background server, with the settings as they are now.
    /// Open tabs reload. Starts one if none runs.
    Restart,
    /// Show where the background server and the desktop app keep their
    /// logs. Set KOPLING_LOG=debug for more in them.
    Logs {
        /// Open the folder too.
        #[arg(long)]
        open: bool,
    },
    /// Show or set how long the background server runs with no tab open.
    /// By default it keeps running until `kopling stop`.
    IdleTimeout {
        /// Minutes to wait after the last tab closes, or `off` to keep it
        /// running. Leave out to show the current one.
        #[arg(value_parser = parse_idle)]
        minutes: Option<Idle>,
    },
}

#[derive(Clone, Copy)]
enum Idle {
    Off,
    Minutes(u64),
}

fn parse_idle(value: &str) -> Result<Idle, String> {
    match value {
        "off" | "0" => Ok(Idle::Off),
        _ => match value.parse::<u64>() {
            Ok(minutes) => Ok(Idle::Minutes(minutes)),
            Err(_) => Err("give a number of minutes, or `off`".to_string()),
        },
    }
}

#[derive(clap::Args)]
#[command(args_conflicts_with_subcommands = true)]
struct SummaryArgs {
    #[command(flatten)]
    target: SummaryTarget,
    /// Print JSON instead of text, with `out_of_date` and `not_mentioned`.
    #[arg(long)]
    json: bool,
    #[command(subcommand)]
    command: Option<SummaryCommand>,
}

#[derive(clap::Args)]
struct FindingsArgs {
    #[command(flatten)]
    target: SummaryTarget,
    /// Print JSON: a list of path, line, severity, message, source, code.
    #[arg(long)]
    json: bool,
}

/// Which change the summary is of. Without a range flag: uncommitted
/// changes.
#[derive(clap::Args)]
#[command(group(ArgGroup::new("range").args(["uncommitted", "last", "base", "from"])))]
struct SummaryTarget {
    /// Repo: any path inside it. Defaults to the one you are in.
    #[arg(long, short)]
    repo: Option<PathBuf>,
    /// Uncommitted changes. This is the default.
    #[arg(long, short)]
    uncommitted: bool,
    /// The last N commits.
    #[arg(long, short, value_name = "N")]
    last: Option<usize>,
    /// Everything on HEAD since it split off from this branch.
    #[arg(long, short, value_name = "BRANCH")]
    base: Option<String>,
    /// From this ref or commit. Use with --to.
    #[arg(long, requires = "to", value_name = "REF")]
    from: Option<String>,
    /// To this ref or commit, for --from.
    #[arg(long, requires = "from", value_name = "REF")]
    to: Option<String>,
}

#[derive(clap::Subcommand)]
enum AgentCommand {
    /// Register kopling's MCP server with each tool, for every project,
    /// and add instructions it reads in every session: when the work is
    /// ready for review, always say so with kopling.
    #[command(long_about = help::AGENT_SETUP_HELP)]
    Setup(agent::SetupArgs),
}

#[derive(clap::Subcommand)]
enum SummaryCommand {
    /// Save a new summary from stdin: markdown, or JSON with --json. It
    /// replaces the one there was.
    Set {
        #[command(flatten)]
        target: SummaryTarget,
        /// Read JSON with a body and flags. See --help.
        #[arg(long)]
        json: bool,
        /// The name it shows with.
        #[arg(long = "as", value_name = "NAME", default_value = "agent")]
        author: String,
    },
    /// Flag a file the reviewer should look at, and say why. Replaces a
    /// flag on the same file and line.
    Flag {
        #[command(flatten)]
        target: SummaryTarget,
        /// The file from the repo root, with a line if you like:
        /// src/a.rs or src/a.rs:42.
        #[arg(value_name = "PATH[:LINE]")]
        at: String,
        /// Why to look at it.
        #[arg(required = true, num_args = 1..)]
        reason: Vec<String>,
        /// The reviewer must check it. Without it: worth a look.
        #[arg(long)]
        must: bool,
        /// The name it shows with, on a new summary.
        #[arg(long = "as", value_name = "NAME", default_value = "agent")]
        author: String,
    },
    /// Remove the summary.
    Clear {
        #[command(flatten)]
        target: SummaryTarget,
    },
}

#[derive(clap::Subcommand)]
enum LspCommand {
    /// Show each language's server, and where it was found.
    List,
    /// Download and install a language's server, like `python`.
    Install {
        /// The language, like rust, python, typescript, c or lua.
        language: String,
        /// Don't ask first.
        #[arg(long, short)]
        yes: bool,
    },
    /// Update the servers kopling installed to their newest pinned
    /// version. Without a language, updates every out-of-date one.
    Update {
        /// The language, like python. Leave out for all.
        language: Option<String>,
        /// Don't ask first.
        #[arg(long, short)]
        yes: bool,
    },
    /// Remove a server kopling installed.
    Remove {
        /// The language, like python.
        language: String,
    },
}

fn main() -> Result<()> {
    let args = Args::parse();
    // Every agent starts its own `kopling mcp`, and its stderr goes to
    // the agent: so a log of their own, that they share.
    if matches!(args.command, Some(Command::Mcp)) {
        kopling_log::init_shared("mcp");
        kopling_log::started("kopling mcp");
    } else {
        kopling_log::init();
    }
    kopling_dirs::move_old_config();
    bundle::move_old();
    match args.command {
        Some(Command::Lsp(command)) => return lsp::run(command),
        Some(Command::Summary(args)) => return summary::run(*args),
        Some(Command::Mcp) => return mcp::run(),
        Some(Command::Ready(args)) => return ready::run(*args),
        Some(Command::Agent(AgentCommand::Setup(args))) => return agent::setup(args),
        Some(Command::Findings(args)) => return findings::run(*args),
        Some(Command::App { paths }) => return app::run(&paths),
        Some(Command::Update) => return update::run(),
        Some(Command::Status) => return background::status(),
        Some(Command::Stop) => return background::stop(),
        Some(Command::Restart) => return background::restart_now(&settings_wanted()),
        Some(Command::IdleTimeout { minutes }) => return idle_timeout(minutes),
        Some(Command::Logs { open }) => return logs::run(open),
        None => {}
    }
    if args.background_server {
        // Runs hand it their repos, so it opens none itself. They pass
        // every setting as a flag too.
        let config = kopling_server::Config {
            repo_roots: Vec::new(),
            range: None,
            port: args.port.unwrap_or(0),
            lsp: !args.no_lsp,
            lsp_timeout: Duration::from_secs(args.lsp_timeout.unwrap_or(DEFAULT_LSP_TIMEOUT)),
            background: true,
        };
        return tokio::runtime::Runtime::new()?.block_on(kopling_server::run(config, |url| {
            println!("Background server running at {url}")
        }));
    }
    for problem in kopling_server::settings_problems() {
        eprintln!("Warning: settings.json: {problem}");
    }
    update::spawn();
    // Flags win over the settings file.
    let lsp = !args.no_lsp && kopling_server::lsp_setting();
    let lsp_timeout = Duration::from_secs(
        args.lsp_timeout
            .or_else(kopling_server::lsp_timeout_setting)
            .unwrap_or(DEFAULT_LSP_TIMEOUT),
    );
    let interactive = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();

    // Uncommitted changes unless a flag says otherwise, so edits show up live.
    let flag_range = range_from_args(&args);
    let range = flag_range.clone().unwrap_or(DiffRange::Uncommitted);

    if args.json || args.print {
        if args.repo.len() > 1 {
            bail!("--print and --json take one repo");
        }
        let repo = pick_repo(args.repo.first().cloned(), interactive)?;
        let graph = if !lsp {
            kopling_graph::build(&repo, &range, None)?
        } else {
            eprintln!("Checking links with language servers. The first run can take a while…");
            let mut pool = Pool::new(&kopling_git::repo_root(&repo)?, lsp_timeout);
            kopling_graph::build(&repo, &range, Some(&mut pool))?
        };
        if args.json {
            println!("{}", serde_json::to_string_pretty(&graph)?);
        } else {
            print::summary(&graph);
        }
        return Ok(());
    }

    // A repo you name, or a range, must work. Otherwise, outside a repo
    // the app asks for one.
    let mut repo_roots = Vec::new();
    if args.repo.is_empty() {
        match kopling_git::open_repo(&std::env::current_dir()?) {
            Ok(repo) => repo_roots.push(open_root(&repo, &range)?),
            Err(e) if flag_range.is_some() => return Err(e),
            Err(_) => {}
        }
    }
    for path in &args.repo {
        let repo = kopling_git::open_repo(path)?;
        let root = open_root(&repo, &range)?;
        if !repo_roots.contains(&root) {
            repo_roots.push(root);
        }
    }
    let open = !args.no_open;
    if !args.foreground {
        let wanted = background::Wanted {
            lsp,
            lsp_timeout,
            port: chosen_port(args.port),
        };
        let opened = background::open(&repo_roots, &range, &wanted, open)?;
        println!("Server running at {}", opened.url);
        println!("It runs in the background. Stop it with `kopling stop`.");
        match opened.said() {
            Some((said, true)) => eprintln!("{said}"),
            Some((said, false)) => println!("{said}"),
            None => {}
        }
        return Ok(());
    }
    let config = kopling_server::Config {
        repo_roots,
        range: Some(range),
        port: chosen_port(args.port).unwrap_or_else(background::default_port),
        lsp,
        lsp_timeout,
        background: false,
    };
    tokio::runtime::Runtime::new()?.block_on(kopling_server::run(config, |url| {
        println!("Server running at {url}");
        println!("Press Ctrl+C to stop.");
    }))
}

/// `kopling idle-timeout`.
fn idle_timeout(minutes: Option<Idle>) -> Result<()> {
    if let Some(minutes) = minutes {
        kopling_server::set_idle_minutes(match minutes {
            Idle::Off => None,
            Idle::Minutes(m) => Some(m),
        })?;
    }
    println!("{}", background::idle_line());
    Ok(())
}

/// The server settings.json asks for, as a run with no flags would.
fn settings_wanted() -> background::Wanted {
    background::Wanted {
        lsp: kopling_server::lsp_setting(),
        lsp_timeout: Duration::from_secs(
            kopling_server::lsp_timeout_setting().unwrap_or(DEFAULT_LSP_TIMEOUT),
        ),
        port: chosen_port(None),
    }
}

/// The port the user picked: `--port`, else `port` in settings.json.
fn chosen_port(flag: Option<u16>) -> Option<u16> {
    flag.or_else(kopling_server::port_setting)
}

/// The root of `repo`. Checks the range here, so a bad ref fails now and
/// not in the app.
fn open_root(repo: &Repository, range: &DiffRange) -> Result<PathBuf> {
    let root = kopling_git::repo_root(repo)?;
    kopling_git::resolve(repo, range)
        .with_context(|| format!("bad range for {}", root.display()))?;
    Ok(root)
}

fn range_from_args(args: &Args) -> Option<DiffRange> {
    if args.uncommitted {
        Some(DiffRange::Uncommitted)
    } else if let Some(n) = args.last {
        Some(DiffRange::LastCommits { n })
    } else if let Some(base) = &args.base {
        Some(DiffRange::Branch { base: base.clone() })
    } else if let (Some(from), Some(to)) = (&args.from, &args.to) {
        Some(DiffRange::Refs {
            from: from.clone(),
            to: to.clone(),
        })
    } else {
        None
    }
}

fn pick_repo(path: Option<PathBuf>, interactive: bool) -> Result<Repository> {
    let start = match path {
        Some(path) => path,
        None => std::env::current_dir()?,
    };
    let mut err = match kopling_git::open_repo(&start) {
        Ok(repo) => return Ok(repo),
        Err(e) => e,
    };
    if !interactive {
        return Err(err);
    }
    loop {
        eprintln!("{err:#}");
        let answer = Text::new("Path to a git repository:").prompt()?;
        match kopling_git::open_repo(&expand_home(answer.trim())) {
            Ok(repo) => return Ok(repo),
            Err(e) => err = e,
        }
    }
}

fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(path),
    }
}
