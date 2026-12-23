# kopling-desktop: the desktop app

A native app, all Rust, with GPUI and gpui-component (through `gpui-kit`).
No JS engine, no webview.

- **Its own Cargo workspace**, left out of the main one. GPUI's large
  dependency tree stays out of `Cargo.lock` and `cargo test
  --workspace`. The release builds it in jobs of its own, beside
  `kopling`, and packs both in one archive.
- **Talks to the background server's API only**: `server.json` for the
  port, `POST /api/session` for a token, sent as `x-canvas-token`.
- **Lays out the canvas itself** with `crates/canvas`, which places the
  cards with `crates/layout`.
- **Tests:** `cargo test --lib --locked --features shot` in this folder.
  The `shot` feature adds the tests that draw the app in a window with no
  screen, on a real server: build the main workspace first (`cargo build`),
  or set `KOPLING`. See `src/testing.rs`.

## Run it

### From a release

A release has the app, for Linux x86_64 and Apple Silicon Macs. The
install script puts `kopling-desktop` next to `kopling`, and on Linux
adds it to the app launcher. Start it with:

```sh
kopling app                # on a start tab, to pick a repo
kopling app ~/code/web     # on a repo, in a tab
```

`kopling update` updates both. The app starts the `kopling` next to it.

### From source

A step-by-step guide to build and run the app on your own computer. The
commands are for `bash`. In another shell, like fish, type `bash` first.

### What you need

- **Rust** 1.88 or newer. `rustup update` gets it.
- **Linux or macOS.** Releases are built for Linux x86_64 and Apple
  Silicon Macs.
- **On Linux:** a graphics driver with Vulkan, and the xcb and
  xkbcommon libraries. Most desktops have them. To build, you need
  their dev packages too:
  - Debian or Ubuntu: `sudo apt install libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev`
  - Fedora: `sudo dnf install libxcb-devel libxkbcommon-devel libxkbcommon-x11-devel`
  - Arch: `sudo pacman -S libxcb libxkbcommon-x11`
- **kopling's server, from this checkout.** The app talks to it. A
  released `kopling` may not have every route the app uses yet.

### Build it

In the repo's folder (the one with `crates/` in it):

```sh
cargo build -p kopling      # the server, in target/debug/kopling
```

Then build the app. The first build takes a while: GPUI is big. After
that it is quick.

```sh
cd crates/desktop
cargo build                 # debug: builds faster, runs slower
cargo build --release       # release: for daily use, and to judge speed
cd ../..
```

The app is then `crates/desktop/target/debug/kopling-desktop`, or
`crates/desktop/target/release/kopling-desktop`.

To start it with `kopling app`, copy it next to the `kopling` you run.
`icon/kopling.png` is its icon: the release packs it, and the install
script puts it in the launcher on Linux.

### Start it on a repo

```sh
export KOPLING="$PWD/target/debug/kopling"
crates/desktop/target/release/kopling-desktop ~/code/my-repo
```

- Give it one repo or more. Each opens in a tab of its own.
- Give it none, and it opens on a start tab, to pick a repo.
- The window shows at once. It finds the server in the background, or
  starts one: the one in `KOPLING`, else the `kopling` next to the app
  (as a release installs them), else `kopling` on your `PATH`.
- On macOS it starts that `kopling` with your login shell's `PATH`, so
  the server finds `gh`, Homebrew and your language servers even when
  the app opens from Finder, Spotlight or the Dock.

This uses your own kopling: your settings, your saved views and your
server. To try the app away from all that, use the test setup below.

**On macOS, for notifications:** the app shows the server's
notifications there, and a click shows the repo's tab. macOS allows
that only from an app bundle, so wrap the build in `Kopling.app` first,
and start it with `open`, so macOS knows it and asks once whether it may
send them:

```sh
crates/desktop/dev/bundle.sh
open crates/desktop/target/Kopling.app --args ~/code/my-repo
```

Run as a bare binary, the app works, but shows no notifications.

### A test setup of its own

`dev/env.sh` gives the app its own settings, state and server, away
from yours. `NAME` keeps two test setups apart; pick any word, like `me`.

```sh
bash
cd path/to/kopling
source crates/desktop/dev/env.sh me
crates/desktop/dev/build.sh --release
$KOPLING_DEV/bin/kopling-desktop ~/code/my-repo
```

- `build.sh` builds the app and `shot`, and copies them to
  `$KOPLING_DEV/bin`. Leave out `--release` for a debug build.
- `env.sh` uses the server this checkout built (`cargo build -p
  kopling`), unless `KOPLING` names another one.
- `crates/desktop/dev/demo.sh "$KOPLING_DEV/demo"` makes a small repo
  with every kind of change, to try things on.
- In a new shell, run the `source` line again before you start the app.

On macOS it sets `KOPLING_XDG=1`: kopling then keeps its state and
downloads in the XDG folders it names, not in `~/Library/Application
Support`, so the test setup starts a server of its own.

Where its state lives: `~/.cache/kopling-desktop-dev/NAME`. Set
`KOPLING_DEV_HOME` before `source` to put it somewhere else.

| Folder | What is in it |
| --- | --- |
| `config/kopling/settings.json` | Its settings. Language servers are off, so it loads fast. |
| `state/kopling/` | Its server's state, like recent repos, and its log, `server.log`. |
| `data/`, `cache/` | What the server keeps and caches. |
| `bin/` | The app and `shot`, from `build.sh`. |
| `demo/` | The demo repo, if you made one. |

Delete the folder to start over.

### Stop it

Close the window. The server keeps running in the background, as with
`kopling`, so the next start is quick. To stop it too:

```sh
kopling stop
```

Run it in the shell where you ran `source crates/desktop/dev/env.sh`.
There it stops the test server. In any other shell it stops your own.

### Common problems

- **"No kopling server" on a start tab:** the app can't find or
  start `kopling`. Build it with `cargo build -p kopling`, and set
  `KOPLING` to it, or run `source crates/desktop/dev/env.sh NAME` again.
- **Errors like "not found" when a repo loads:** an older `kopling`
  runs, like a released one. Stop it with `kopling stop`, then start
  the app again: it starts the one you built.
- **You see your own repos and settings in the test setup:** the shell
  that started the app didn't run `source crates/desktop/dev/env.sh`.
- **`source: not found`, or odd errors from `env.sh`:** the shell isn't
  bash. Type `bash` first.
- **The build stops at xcb or xkbcommon:** install their dev packages:
  see "What you need".
- **Something else goes wrong:** the server's log may say why:
  `state/kopling/server.log` in the test setup's folder.
- **It feels slow:** a debug build is. Build with `--release`.
- **The window doesn't come to the front** when `kopling` opens a repo
  in it: on Wayland the desktop decides that. Hyprland lets it.

