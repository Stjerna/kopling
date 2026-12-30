<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/kopling-logo-dark.svg">
    <img src="docs/kopling-logo-light.svg" alt="kopling" width="300">
  </picture>
</p>

<h3 align="center">Review code changes</h3>
<p align="center">A desktop app for reading and approving code changes. It shows why a change was made, how the files connect, and what the code does.</p>
<p align="center"><b>Open beta:</b> expect bugs and changes. <a href="https://github.com/Stjerna/kopling/issues">Report a bug</a>.</p>

<p align="center">
  <a href="https://kopling.dev">Website</a> · <a href="#install"><b>Install</b></a> · <a href="#use">Use</a> ·
  <a href="#source">Source</a> · <a href="https://buymeacoffee.com/stjerna">Buy me a coffee</a>
</p>

## Install

Linux and macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/Stjerna/kopling/main/install.sh | sh
```

It installs `kopling` and the desktop app, `kopling-desktop`, to
`~/.local/bin`. On Linux the app also shows in your app launcher. On a
Mac it installs the app as `Kopling.app` in `~/Applications`, so
Spotlight, Launchpad and Finder find it, and `kopling app` starts it
too. The app shows kopling's notifications, and macOS asks once whether
it may. Both update themselves once a day. Run `kopling update` to
update now.

## Requirements

Needed:

- git
- Linux x86_64 or an Apple Silicon Mac. On Linux the app needs X11 or
  Wayland, and a graphics driver with Vulkan.

Optional, each adds a feature:

- **GitHub CLI (`gh`)**, logged in: your pull requests, review
  comments and approvals.
- **GitLab CLI (`glab`)**, logged in: the same for your merge requests,
  on GitLab.com or your own server.
- **A coding agent**: Claude Code, Codex, opencode or pi. It writes
  the summary and tells kopling when work is ready.
- **A terminal kopling can type into**: Rex, Herdr, tmux, WezTerm or
  kitty. Your comments go straight to the agent running there. Only
  Rex and Herdr show whether the agent is busy.
- **Language servers**, like rust-analyzer, pyright,
  typescript-language-server, gopls or clangd: more exact links
  between files, and errors on the changed lines.
- **An OpenAPI file** (OpenAPI 3 or Swagger 2, YAML or JSON) in the
  repo that serves the API: with several repos on one canvas, an API
  call links to the code that handles it.

## Use

Run it inside a git repo:

```sh
kopling
```

It opens the repo in the desktop app, on your uncommitted changes, so an
agent's edits show up as it works. Use `-b main` for your branch's work,
or `-l 1` for the last commit. Run `kopling --help` for more.

You can also start the app on its own, and pick a repo there:

```sh
kopling app
```

Each repo opens in a tab of its own. `kopling app ~/code/web` starts it
on a repo.

## What it does

Two ways to look at a change. Switch in the top bar, or press V:

- **Standard**: every changed file on one long page, with a file tree.
  New users start here.
- **Canvas**: each changed file is a card. Arrows join a file to the
  code it uses. Group the cards by folder, or show the diffs on them.

In both:

- Get a notification when a teammate asks for your review, when someone
  approves your change or asks for changes, or when your coding agent
  says its change is done.
- A summary, written by your coding agent, says why the change was made.
  It can split the change into steps, each linked to its files.
- Follow a name to where it is defined, and see who last changed a line.
- Live mode follows along while an agent works.
- Open your GitHub pull requests and GitLab merge requests, comment on
  lines, and approve, without leaving the app.
- Send a comment to your coding agent. Its answer shows up under your
  comment.
- Open a file in your editor, and commit or discard from the app.

On the canvas:

- Click a file to see its diff, its changed functions, and what it uses
  and what uses it.
- Files are numbered in reading order: where the change starts comes
  first, then the code it uses.
- Filters narrow the canvas by folder, language, dead code and more.
- Put several repos on one canvas. An API call links to the code that
  handles it in another repo, through your OpenAPI files.
- Language servers check the links, when you have them installed.

## Privacy

kopling runs on your machine. The app talks to a local server, at
`http://localhost:4747` by default. Only programs run by your user can
use it, not websites or other users on the computer.

kopling goes online to check for updates, to reach GitHub or GitLab if
you are logged in, and to install a language server when you ask for it.

## Source

Each release's source is in this repo, from v0.50.0 on. It is source
available under the [Functional Source License](LICENSE.md)
(FSL-1.1-ALv2). You may read, use and change it, but not use it to make
a product that competes with kopling. Two years after a release, its
code becomes Apache-2.0.

To build `kopling`, with Rust 1.88 or newer:

```sh
cargo build --release -p kopling
```

To build the desktop app, see
[crates/desktop/README.md](crates/desktop/README.md).

The libraries kopling is built with, and their licenses, are in
[THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt).

Much of kopling's code is written with AI.

Issues are welcome. Pull requests are not taken.
