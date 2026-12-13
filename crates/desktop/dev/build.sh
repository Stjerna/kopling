#!/usr/bin/env bash
# Builds the app and `shot` in this checkout's build folder,
# crates/desktop/target, and copies them to $KOPLING_DEV/bin. Run those
# copies: a build folder shared through CARGO_TARGET_DIR holds one
# `shot` and one `kopling-desktop` for every checkout that builds there,
# so another build can swap them under you.
#
#     source dev/env.sh NAME
#     dev/build.sh              # debug
#     dev/build.sh --release    # release, for the speed check
#     $KOPLING_DEV/bin/shot out.png REPO
#
# A lock keeps two builds in one folder apart from the build to the copy.
set -euo pipefail
: "${KOPLING_DEV:?source dev/env.sh NAME first}"
cd "$(dirname "$0")/.."
# This checkout's own build folder, unless CARGO_TARGET_DIR names one.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
profile=debug
[ "${1:-}" = "--release" ] && profile=release
mkdir -p "$KOPLING_DEV/bin" "$CARGO_TARGET_DIR"
# macOS has no flock: there, two builds at once aren't kept apart.
if command -v flock >/dev/null; then
  exec 9>"$CARGO_TARGET_DIR/.build.lock"
  flock 9
fi
# Cargo leaves a binary alone when nothing changed here, even if another
# checkout's build replaced it. A touched file makes it link ours again.
touch src/main.rs src/bin/shot.rs
cargo build --offline "$@"
cp "$CARGO_TARGET_DIR/$profile/kopling-desktop" "$KOPLING_DEV/bin/"
cargo build --offline --features shot --bin shot "$@"
cp "$CARGO_TARGET_DIR/$profile/shot" "$KOPLING_DEV/bin/"
echo "built: $KOPLING_DEV/bin/kopling-desktop and $KOPLING_DEV/bin/shot ($profile)"
