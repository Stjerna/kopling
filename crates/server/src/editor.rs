//! Opens files in the editor the user picked.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::settings;

/// How an editor's command line takes a line number.
#[derive(Clone, Copy)]
enum LineArg {
    /// `--goto file:line:column`, like VS Code.
    Goto,
    /// `file:line:column`.
    Suffix,
    /// `--line line file`, like Kate.
    LineFlag,
    /// `root --line line --column column file`, like JetBrains IDEs. With
    /// the repo first, the file opens in its project, not on its own.
    Project,
    /// `+line file`, like Emacs.
    Plus,
}

/// Terminals to run terminal editors in, best first, with the arguments
/// that come before the command to run.
const TERMINALS: &[(&str, &[&str])] = &[
    ("kitty", &[]),
    ("wezterm", &["start", "--"]),
    ("ghostty", &["-e"]),
    ("alacritty", &["-e"]),
    ("foot", &[]),
    ("konsole", &["-e"]),
    ("gnome-terminal", &["--"]),
    ("xfce4-terminal", &["-x"]),
    ("xterm", &["-e"]),
];

/// A terminal to open terminal editors in: `$TERMINAL`, else the first one
/// installed.
fn terminal() -> Option<(PathBuf, Vec<String>)> {
    let prefix = |name: &str| -> Vec<String> {
        let known = TERMINALS.iter().find(|(t, _)| *t == name);
        // Most terminals take `-e` before the command.
        known.map_or(vec!["-e".into()], |(_, args)| {
            args.iter().map(|a| a.to_string()).collect()
        })
    };
    if let Some(chosen) = std::env::var_os("TERMINAL")
        && let Some(path) = which(&chosen.to_string_lossy())
    {
        let name = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Some((path, prefix(&name)));
    }
    TERMINALS
        .iter()
        .find_map(|(name, _)| Some((which(name)?, prefix(name))))
}

struct Known {
    id: &'static str,
    name: &'static str,
    /// Commands to look for on PATH, best first.
    commands: &'static [&'static str],
    /// Full paths to try on macOS, where apps often don't add a command.
    mac: &'static [&'static str],
    goto: LineArg,
    /// Runs inside a terminal, so it opens in a new terminal window.
    terminal: bool,
}

/// Editors to pick from. Terminal editors open in a new terminal window;
/// to open them elsewhere, like a tmux window, use a custom command.
const KNOWN: &[Known] = &[
    Known {
        id: "vscode",
        name: "VS Code",
        commands: &["code"],
        mac: &["/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code"],
        goto: LineArg::Goto,
        terminal: false,
    },
    Known {
        id: "cursor",
        name: "Cursor",
        commands: &["cursor"],
        mac: &["/Applications/Cursor.app/Contents/Resources/app/bin/cursor"],
        goto: LineArg::Goto,
        terminal: false,
    },
    Known {
        id: "windsurf",
        name: "Windsurf",
        commands: &["windsurf"],
        mac: &["/Applications/Windsurf.app/Contents/Resources/app/bin/windsurf"],
        goto: LineArg::Goto,
        terminal: false,
    },
    Known {
        id: "vscodium",
        name: "VSCodium",
        commands: &["codium", "vscodium"],
        mac: &["/Applications/VSCodium.app/Contents/Resources/app/bin/codium"],
        goto: LineArg::Goto,
        terminal: false,
    },
    Known {
        id: "zed",
        name: "Zed",
        commands: &["zed", "zeditor"],
        mac: &["/Applications/Zed.app/Contents/MacOS/cli"],
        goto: LineArg::Suffix,
        terminal: false,
    },
    Known {
        id: "sublime",
        name: "Sublime Text",
        commands: &["subl"],
        mac: &["/Applications/Sublime Text.app/Contents/SharedSupport/bin/subl"],
        goto: LineArg::Suffix,
        terminal: false,
    },
    Known {
        id: "intellij",
        name: "IntelliJ IDEA",
        commands: &["idea", "idea-ultimate", "idea-community"],
        mac: &[],
        goto: LineArg::Project,
        terminal: false,
    },
    Known {
        id: "rustrover",
        name: "RustRover",
        commands: &["rustrover"],
        mac: &[],
        goto: LineArg::Project,
        terminal: false,
    },
    Known {
        id: "pycharm",
        name: "PyCharm",
        commands: &[
            "pycharm",
            "charm",
            "pycharm-professional",
            "pycharm-community",
        ],
        mac: &[],
        goto: LineArg::Project,
        terminal: false,
    },
    Known {
        id: "webstorm",
        name: "WebStorm",
        commands: &["webstorm"],
        mac: &[],
        goto: LineArg::Project,
        terminal: false,
    },
    Known {
        id: "goland",
        name: "GoLand",
        commands: &["goland"],
        mac: &[],
        goto: LineArg::Project,
        terminal: false,
    },
    Known {
        id: "clion",
        name: "CLion",
        commands: &["clion"],
        mac: &[],
        goto: LineArg::Project,
        terminal: false,
    },
    Known {
        id: "kate",
        name: "Kate",
        commands: &["kate"],
        mac: &[],
        goto: LineArg::LineFlag,
        terminal: false,
    },
    Known {
        id: "gnome-text-editor",
        name: "GNOME Text Editor",
        commands: &["gnome-text-editor"],
        mac: &[],
        goto: LineArg::Plus,
        terminal: false,
    },
    Known {
        id: "emacs",
        name: "Emacs",
        commands: &["emacs"],
        mac: &["/Applications/Emacs.app/Contents/MacOS/Emacs"],
        goto: LineArg::Plus,
        terminal: false,
    },
    Known {
        id: "neovim",
        name: "Neovim",
        commands: &["nvim"],
        mac: &[],
        goto: LineArg::Plus,
        terminal: true,
    },
    Known {
        id: "helix",
        name: "Helix",
        commands: &["hx", "helix"],
        mac: &[],
        goto: LineArg::Suffix,
        terminal: true,
    },
    Known {
        id: "vim",
        name: "Vim",
        commands: &["vim"],
        mac: &[],
        goto: LineArg::Plus,
        terminal: true,
    },
];

/// The id of a [`Choice`] that runs the user's own command.
const CUSTOM: &str = "custom";

/// The editor the user picked. Kept in the settings file.
#[derive(Clone, Serialize, Deserialize)]
pub struct Choice {
    /// A known editor's id, or `custom`.
    pub id: String,
    /// For `custom`: the command line, with `{file}`, `{line}`,
    /// `{column}` and `{root}` where those go. Without `{file}`, the file goes last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

#[derive(Serialize)]
pub struct EditorInfo {
    id: &'static str,
    name: &'static str,
    /// True when it is installed here.
    found: bool,
    /// Opens in a new terminal window.
    terminal: bool,
}

#[derive(Serialize)]
pub struct Editors {
    /// Known editors, installed ones first.
    editors: Vec<EditorInfo>,
    /// `None` until the user picks one.
    chosen: Option<Choice>,
    /// The chosen editor's name, for the open button. `None` for a
    /// custom command.
    chosen_name: Option<String>,
}

/// The known editors, which are installed, and which one is picked.
pub fn list() -> Editors {
    let mut editors: Vec<EditorInfo> = KNOWN
        .iter()
        .map(|k| EditorInfo {
            id: k.id,
            name: k.name,
            found: find(k).is_some(),
            terminal: k.terminal,
        })
        .collect();
    editors.sort_by_key(|e| !e.found);
    let chosen = settings::read().editor;
    Editors {
        chosen_name: chosen.as_ref().and_then(name_of),
        editors,
        chosen,
    }
}

/// `None` for a custom command.
fn name_of(choice: &Choice) -> Option<String> {
    KNOWN
        .iter()
        .find(|k| k.id == choice.id)
        .map(|k| k.name.to_string())
}

/// Saves the user's pick, after checking it can run.
pub fn choose(choice: Choice) -> Result<Editors> {
    if choice.id == CUSTOM {
        let command = choice.command.as_deref().unwrap_or("").trim();
        let words = shell_words::split(command).context("the command has an unclosed quote")?;
        if words.is_empty() {
            bail!("type the command that opens your editor");
        }
    } else {
        let Some(known) = KNOWN.iter().find(|k| k.id == choice.id) else {
            bail!("unknown editor {}", choice.id);
        };
        if find(known).is_none() {
            bail!(
                "{} is not installed, or its command is not on your PATH",
                known.name
            );
        }
    }
    let mut settings = settings::read();
    settings.editor = Some(choice);
    settings::write(&settings)?;
    Ok(list())
}

/// How long to watch the editor's command for a quick failure. Most
/// commands hand the file to a running editor and exit at once.
const WATCH: Duration = Duration::from_millis(1500);

/// Opens `path`, inside `root`, at `line` and `column` (from 1) in the
/// chosen editor.
pub fn open(root: &Path, path: &Path, line: u32, column: u32) -> Result<()> {
    let file = inside(root, path)?;
    let Some(choice) = settings::read().editor else {
        bail!("pick an editor first");
    };
    let root = std::fs::canonicalize(root)?;
    let (program, args) = command_line(&choice, &root, &file, line.max(1), column.max(1))?;
    let mut child = Command::new(&program)
        .args(&args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("could not start {}", program.display()))?;
    let start = Instant::now();
    while start.elapsed() < WATCH {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                bail!("{} stopped with {status}", program.display());
            }
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // Still running, like an editor that stays in the foreground. Reap it
    // when it ends.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The program and arguments that open `file`, in the repo at `root`, at
/// `line` and `column`.
fn command_line(
    choice: &Choice,
    root: &Path,
    file: &Path,
    line: u32,
    column: u32,
) -> Result<(PathBuf, Vec<String>)> {
    let file_arg = file.to_string_lossy().into_owned();
    let root_arg = root.to_string_lossy().into_owned();
    if choice.id == CUSTOM {
        let mut words = shell_words::split(choice.command.as_deref().unwrap_or(""))
            .context("the editor command has an unclosed quote")?;
        if words.is_empty() {
            bail!("the editor command is empty");
        }
        if !words.iter().any(|w| w.contains("{file}")) {
            words.push("{file}".into());
        }
        let words: Vec<String> = words
            .iter()
            .map(|w| {
                w.replace("{file}", &file_arg)
                    .replace("{line}", &line.to_string())
                    .replace("{column}", &column.to_string())
                    .replace("{root}", &root_arg)
            })
            .collect();
        let program = which(&words[0]).unwrap_or_else(|| PathBuf::from(&words[0]));
        return Ok((program, words[1..].to_vec()));
    }
    let Some(known) = KNOWN.iter().find(|k| k.id == choice.id) else {
        bail!("unknown editor {}", choice.id);
    };
    let Some(program) = find(known) else {
        bail!(
            "{} is not installed, or its command is not on your PATH",
            known.name
        );
    };
    let args = arguments(known.goto, &root_arg, &file_arg, line, column);
    if !known.terminal {
        return Ok((program, args));
    }
    let Some((terminal, mut prefix)) = terminal() else {
        bail!(
            "found no terminal to run {} in. Set $TERMINAL, or use your own command",
            known.name
        );
    };
    prefix.push(program.to_string_lossy().into_owned());
    prefix.extend(args);
    Ok((terminal, prefix))
}

/// A known editor's arguments for `file` at `line` and `column`.
fn arguments(goto: LineArg, root: &str, file: &str, line: u32, column: u32) -> Vec<String> {
    match goto {
        LineArg::Goto => vec!["--goto".into(), format!("{file}:{line}:{column}")],
        LineArg::Suffix => vec![format!("{file}:{line}:{column}")],
        LineArg::LineFlag => vec!["--line".into(), line.to_string(), file.into()],
        LineArg::Project => vec![
            root.into(),
            "--line".into(),
            line.to_string(),
            "--column".into(),
            column.to_string(),
            file.into(),
        ],
        LineArg::Plus => vec![format!("+{line}"), file.into()],
    }
}

/// The full path of `relative` in `root`. It must be a file on disk and
/// stay inside the repo.
fn inside(root: &Path, relative: &Path) -> Result<PathBuf> {
    if relative.is_absolute() {
        bail!("the path must be inside the repo");
    }
    let root = std::fs::canonicalize(root)?;
    let file = std::fs::canonicalize(root.join(relative))
        .map_err(|_| anyhow::anyhow!("{} is not on disk now", relative.display()))?;
    if !file.starts_with(&root) {
        bail!("the path must be inside the repo");
    }
    if !file.is_file() {
        bail!("{} is not a file", relative.display());
    }
    Ok(file)
}

fn find(known: &Known) -> Option<PathBuf> {
    if known.terminal && terminal().is_none() {
        return None;
    }
    known.commands.iter().find_map(|c| which(c)).or_else(|| {
        cfg!(target_os = "macos")
            .then(|| known.mac.iter().map(PathBuf::from).find(|p| p.is_file()))
            .flatten()
    })
}

/// Where `command` is on PATH. A path with a slash is used as it is.
fn which(command: &str) -> Option<PathBuf> {
    let given = Path::new(command);
    if given.components().count() > 1 {
        return given.is_file().then(|| given.to_path_buf());
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(command))
        .find(|p| is_program(p))
}

fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom(command: &str) -> Choice {
        Choice {
            id: CUSTOM.into(),
            command: Some(command.into()),
        }
    }

    #[test]
    fn custom_command_fills_in_placeholders() {
        let (program, args) = command_line(
            &custom("my-editor --at {line}:{column} -p {root} '{file}'"),
            Path::new("/r"),
            Path::new("/r/a b.rs"),
            7,
            3,
        )
        .unwrap();
        assert_eq!(program, PathBuf::from("my-editor"));
        assert_eq!(args, ["--at", "7:3", "-p", "/r", "/r/a b.rs"]);
    }

    #[test]
    fn custom_command_without_file_puts_it_last() {
        let (_, args) = command_line(
            &custom("kitty nvim +{line}"),
            Path::new("/r"),
            Path::new("/r/x.rs"),
            12,
            1,
        )
        .unwrap();
        assert_eq!(args, ["nvim", "+12", "/r/x.rs"]);
    }

    #[test]
    fn jetbrains_opens_the_file_in_its_project() {
        let args = arguments(LineArg::Project, "/r", "/r/src/a.rs", 7, 3);
        assert_eq!(args, ["/r", "--line", "7", "--column", "3", "/r/src/a.rs"]);
    }

    #[test]
    fn paths_must_stay_inside_the_repo() {
        let dir = std::env::temp_dir().join(format!("kopling-editor-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("repo/src")).unwrap();
        std::fs::write(dir.join("repo/src/a.rs"), "").unwrap();
        std::fs::write(dir.join("outside.rs"), "").unwrap();
        let root = dir.join("repo");
        assert!(inside(&root, Path::new("src/a.rs")).is_ok());
        assert!(inside(&root, Path::new("../outside.rs")).is_err());
        assert!(inside(&root, &dir.join("outside.rs")).is_err());
        assert!(inside(&root, Path::new("src")).is_err());
        assert!(inside(&root, Path::new("gone.rs")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
