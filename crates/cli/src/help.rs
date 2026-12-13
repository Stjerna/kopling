//! The long help texts for `--help` and the commands'.

pub const EXAMPLES: &str = "\
Examples:
  kopling                      Uncommitted changes in the repo you are in
  kopling -l 3                 The last 3 commits
  kopling -b main              This branch's work since it left main
  kopling -r ../web -r ../api -r ../core
                                     Three repos on one canvas, each on
                                     uncommitted changes

Running it from a script or an agent:
  - It opens the repo in the desktop app, starting it when it isn't
    running, and exits. A server in the background keeps the canvas
    running until `kopling stop`.
  - To let someone watch edits as they happen, open every repo that will
    be edited, before the first edit. It opens on uncommitted changes, and
    live mode adds each change to the canvas. Open it once; it does not
    need to be run again.
  - Commits leave the uncommitted range. To see them, pick them in the
    app (press G), or open with -b or -l.
  - A wrong path or ref stops it right away, with an error. Nothing opens.
  - --print or --json give the changes in the terminal instead, for one
    repo, and exit.
  - When the work you were asked to do is ready for review, write the
    summary (`kopling summary --help`), then run `kopling ready` with
    each repo you changed. See `kopling ready --help`.
  - The reviewer's comments come to the agent as prompts, in its Rex or
    Herdr pane, and its answers show on the comments.
  - `kopling app` starts the desktop app on its own.";

pub const APP_HELP: &str = "\
Start the desktop app, on the repos you give it.

The app shows the canvas in a window of its own. It runs in the
background: close the terminal and it keeps running. While it runs,
`kopling` opens repos there, each in a tab. `kopling` also starts it
when it isn't running.

A release installs the app, `kopling-desktop`, next to `kopling`, and
updates both together. A build from source has no app: see
crates/desktop/README.md to build it.

Examples:
  kopling app                   Start on a repo picker
  kopling app . ../api          Open this repo and ../api, each in a tab";

pub const SUMMARY_HELP: &str = "\
Write the summary of a change, for the canvas to show next to the files.

`kopling summary` prints the summary of the uncommitted changes in the repo
you are in. Range flags pick another change, like --last 3 or --base main.
It says when the changes moved on since it was written, and which changed
files it never mentions.

Write the summary when you are done with a change, for the person who
reviews it. Keep it short: they skim it.
- One line: what changed. Then a few bullets, one short line each: only
  what they must look at, like changed behavior, risky spots, or what
  you are unsure of. No paragraphs. Leave out small or obvious changes.
- Plain English: sentences of at most 20 words, common words with one
  meaning each, active voice, present tense, lists for sequences.
- Link files from the repo root, like [the setting](src/settings.rs) or
  [the check](src/settings.rs#L42-L50). The canvas makes each link jump
  to the file.
- Flag the files the reviewer should look at, and say why. Use --must for
  the ones they have to check: risky logic, security, data, anything you
  are unsure of.
- A step can have 0 to 5 notes, each on one changed line, like
  {\"at\": \"src/net.rs:42\", \"text\": \"Fails on port 0.\"}. Add
  \"old\": true for a removed line. At most 180 characters. Not on comments.
- On a change of more than 4 files, add steps with --json: the change in
  3 to 7 steps, in the order the reviewer should read them. Each has a
  title of at most 6 words, one line on why, and its files. A file can be
  in more than one step, with the lines that belong to each:
    {\"body\": \"Adds a port setting.\",
     \"flags\": [{\"path\": \"src/net.rs\", \"line\": 42, \"reason\": \"New check\", \"level\": \"must\"}],
     \"steps\": [{\"title\": \"The setting\", \"why\": \"Reads the port.\",
                \"files\": [\"src/settings.rs\", \"src/net.rs:30-50\"],
                \"notes\": [{\"at\": \"src/net.rs:42\", \"text\": \"Fails on port 0.\"}]}]}

Examples:
  kopling summary set < summary.md        The summary, in markdown
  kopling summary set --json < s.json     All of it at once
  kopling summary flag src/auth.rs:42 --must Tokens are now checked here
  kopling summary --last 1                The summary of the last commit
  kopling summary clear";

pub const READY_HELP: &str = "\
Tell the reviewer the change you worked on is ready for review. kopling
sends one notification for all the repos you name. Clicking it opens them
together on one canvas: the desktop app's tab that has them, or a new one.

Run it every time the work you were asked to do is ready for the user to
review, as the last thing you do. Write the summary first, with `kopling
summary set`, and flag the files they must check. Not for a question
answered or a step half done.

Examples:
  kopling ready                                 The repo you are in
  kopling ready -r ../web -r ../api             Several repos, one canvas
  kopling ready -m \"Login works; check the token expiry\"
  kopling ready -b main                         This branch's work
  kopling ready --open                          And open the canvas now

The notification says -m, else the first line of the summary. It does
not open the canvas by itself, so the reviewer isn't pulled away: they
click it when they are free. Their comments come to the agent as
prompts.";

pub const AGENT_SETUP_HELP: &str = "\
Tell your coding agents about kopling, once, for every project. For each
tool it:

- registers kopling's MCP server, with the tool's own `mcp add`;
- adds instructions to the file the tool reads in every session: every
  time the work it was asked to do is ready for review, save a summary and
  say so with kopling (ready_for_review, or `kopling ready`).

  Claude Code   claude mcp add --scope user    ~/.claude/CLAUDE.md
  Codex         codex mcp add                  ~/.codex/AGENTS.md
  opencode      opencode mcp add --global      ~/.config/opencode/AGENTS.md
  pi            pi mcp add                     ~/.pi/agent/AGENTS.md

It shows what it will change, and asks first. kopling's instructions sit
between marker lines, so running it again brings them up to date, and
--remove takes them out. The rest of each file stays as it was.

Examples:
  kopling agent setup                   Each tool on your PATH
  kopling agent setup claude-code       Only Claude Code
  kopling agent setup --print           What it would change
  kopling agent setup --remove          Take kopling out again";

pub const MCP_HELP: &str = "\
Run an MCP server over stdio, for agents that use MCP tools instead of
commands. Add it to your agent once, for example:

  claude mcp add kopling -- kopling mcp

Its tools write the summary of a change (set_summary, flag_file, get_summary,
clear_summary), list the errors and warnings on the changed lines
(list_findings), open the canvas (open_canvas), and say a change is ready
for review (ready_for_review). They do what `kopling summary`, `kopling
findings` and `kopling ready` do. Summaries show with the agent's name.";

pub const FINDINGS_HELP: &str = "\
List the errors and warnings language servers report on the lines a change
added, like a type error or an unused variable. The canvas shows the same
ones on the cards and under the lines.

Only added lines count: problems in code the change didn't touch are left
out. So are hints. Range flags pick another change, like --last 3 or
--base main.

None found does not mean the change is right. It says which language
servers could not look. Servers that check on save, like rust-analyzer's
`cargo check`, may report more on the next run.";

pub const SUMMARY_FORMAT: &str = r#"JSON for `set --json`. Only body is needed:

  {
    "body": "Adds a port setting.\n\n- Port is read from [the settings](src/settings.rs#L10)",
    "flags": [
      { "path": "src/server.rs", "line": 42, "level": "must",
        "reason": "Falls back to 4747 when the port is taken." }
    ]
  }

level is "look" (the default) or "must". line can be left out."#;
