# An isolated kopling to try the desktop app against: its own settings,
# state and background server, away from your own.
#
#     source crates/desktop/dev/env.sh [NAME]
#
# NAME keeps two of them apart, like two checkouts at work. The app, or
# `shot`, starts the server on its first run. Stop it with `kopling stop`
# in the same shell. Language servers are off, so graphs load fast: set
# "lsp" to true in $XDG_CONFIG_HOME/kopling/settings.json to try them.

export KOPLING_DEV="${KOPLING_DEV_HOME:-$HOME/.cache/kopling-desktop-dev}/${1:-default}"
# The server this checkout builds, not the released one in PATH: the
# app may use routes the release doesn't have yet. Build it with
# `cargo build -p kopling` in this checkout first. To try another
# server, build it and set KOPLING to it before this.
here="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")/../../.." && pwd)/target/debug"
if [ -z "${KOPLING:-}" ] && [ -x "$here/kopling" ]; then
  export KOPLING="$here/kopling"
fi
# `kopling` in this shell is that server too.
[ -n "${KOPLING:-}" ] && export PATH="$(dirname "$KOPLING"):$PATH"
# On macOS kopling keeps its state, and where its server is, in
# ~/Library/Application Support: this keeps it in the folders below too.
export KOPLING_XDG=1
export XDG_STATE_HOME="$KOPLING_DEV/state"
export XDG_CONFIG_HOME="$KOPLING_DEV/config"
export XDG_DATA_HOME="$KOPLING_DEV/data"
export XDG_CACHE_HOME="$KOPLING_DEV/cache"
# No desktop notifications from the test server.
export KOPLING_NO_NOTIFY=1
mkdir -p "$XDG_STATE_HOME" "$XDG_CONFIG_HOME/kopling" "$XDG_DATA_HOME" "$XDG_CACHE_HOME"
[ -f "$XDG_CONFIG_HOME/kopling/settings.json" ] ||
  echo '{"port": 0, "lsp": false}' > "$XDG_CONFIG_HOME/kopling/settings.json"
# The first-run setup and its prompts would cover every shot: they count
# as seen, as Skip setup leaves them. Delete these files to see them.
mkdir -p "$XDG_STATE_HOME/kopling"
for seen in onboarding-seen agents-offered tutorial-asked github-asked; do
  touch "$XDG_STATE_HOME/kopling/$seen"
done
