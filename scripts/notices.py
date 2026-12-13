#!/usr/bin/env python3
"""Make THIRD_PARTY_LICENSES.txt: every library kopling's binaries are
built from, with its license text.

    scripts/notices.py           # write the file
    scripts/notices.py --check   # stop if the file is out of date

Runs cargo-about (settings in about.toml) on both workspaces, the CLI's
and the desktop app's, and merges them: each license text once, with
the libraries that use it. Also takes any NOTICE file a library has, as
Apache-2.0 asks. Offline, so the same lock files give the same file:
run `cargo fetch` first if a library is missing.
"""

import json
import os
import subprocess
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD_PARTY_LICENSES.txt"
MANIFESTS = [ROOT / "Cargo.toml", ROOT / "crates/desktop/Cargo.toml"]

HEADER = """\
Third-party licenses
====================

kopling is built with the libraries below. Each license text follows,
with the libraries that use it.

kopling's own code is under FSL-1.1-ALv2: see LICENSE.md.

Made by scripts/notices.py from Cargo.lock and crates/desktop/Cargo.lock.
Don't edit by hand.
"""


def about(manifest: Path) -> dict[str, Any]:
    run = subprocess.run(
        ["cargo", "about", "generate", "--format", "json", "--workspace",
         "--fail", "--frozen", "-c", str(ROOT / "about.toml"),
         "-m", str(manifest)],
        capture_output=True, text=True,
    )
    if run.returncode != 0:
        _ = sys.stderr.write(run.stderr)
        sys.exit(f"cargo about failed for {manifest.relative_to(ROOT)}")
    data: dict[str, Any] = json.loads(run.stdout)
    return data


def norm(text: str) -> str:
    return "\n".join(line.rstrip() for line in text.strip().splitlines())


def build() -> str:
    # text -> (license name, set of "name version")
    texts: dict[str, tuple[str, set[str]]] = {}
    crates: dict[str, set[str]] = {}  # "name version" -> license ids
    notices: dict[str, str] = {}  # "name version" -> NOTICE text
    for manifest in MANIFESTS:
        data = about(manifest)
        for lic in data["licenses"]:
            text = norm(str(lic["text"]))
            _, users = texts.setdefault(text, (str(lic["name"]), set()))
            for use in lic["used_by"]:
                c = use["crate"]
                key = f"{c['name']} {c['version']}"
                users.add(key)
                crates.setdefault(key, set()).add(lic["id"])
        for c in data["crates"]:
            p = c["package"]
            key = f"{p['name']} {p['version']}"
            folder = Path(p["manifest_path"]).parent
            for f in sorted(os.listdir(folder)):
                if f.upper().startswith("NOTICE") and (folder / f).is_file():
                    notices[key] = norm((folder / f).read_text(errors="replace"))

    out: list[str] = [HEADER]
    out.append(f"\nLibraries ({len(crates)})\n{'-' * 40}\n")
    width = max(len(k) for k in crates)
    for key in sorted(crates):
        out.append(f"{key.ljust(width)}  {' AND '.join(sorted(crates[key]))}\n")

    if notices:
        out.append(f"\n\nNOTICE files\n{'-' * 40}\n")
        for key in sorted(notices):
            out.append(f"\n--- {key} ---\n\n{notices[key]}\n")

    out.append(f"\n\nLicense texts ({len(texts)})\n{'-' * 40}\n")
    order = sorted(texts.items(), key=lambda t: (t[1][0], sorted(t[1][1]), t[0]))
    for text, (name, users) in order:
        out.append(f"\n{'=' * 72}\n{name}\n\nUsed by: {', '.join(sorted(users))}\n{'=' * 72}\n\n{text}\n")
    return "".join(out)


def main() -> None:
    text = build()
    if "--check" in sys.argv[1:]:
        if not OUT.exists() or OUT.read_text() != text:
            sys.exit("THIRD_PARTY_LICENSES.txt is out of date: run scripts/notices.py and commit it")
        print("THIRD_PARTY_LICENSES.txt is up to date")
        return
    _ = OUT.write_text(text)
    print(f"wrote {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
