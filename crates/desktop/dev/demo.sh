#!/usr/bin/env bash
# Builds a small repo with every kind of change the diff panel must show:
#
#     crates/desktop/dev/demo.sh DIR
#
# A link between two files, the same rename in four files, letters outside
# ASCII, tabs, a long line, a binary file, a deleted file, a pure rename,
# a new file, a file type with no grammar, and 5,000 changed lines.
set -euo pipefail
D="$1"; rm -rf "$D"; mkdir -p "$D/src/noise" "$D/assets"; cd "$D"
git init -q -b main; git config user.email t@example.com; git config user.name Test
user() { printf 'import { %s } from "./lib";\n\nexport function %s() {\n  return %s(1);\n}\n' "$1" "$2" "$1"; }
for p in "a useA" "b useB" "c useC"; do set -- $p; user oldName "$2" > "src/noise/$1.ts"; done
printf 'export function oldName(n: number): number {\n  return n + 1;\n}\n' > src/noise/lib.ts
cat > src/math.ts <<'T'
export function double(n: number): number {
  return n * 2;
}

// Spacing, so the next change is a hunk of its own.
//
//
//
//
//
//
export function triple(n: number): number {
  const twice = n * 2;
  const thrice = twice + n;
  return thrice;
}
T
cat > src/text.ts <<'T'
import { double } from "./math";

// Words with letters outside ASCII.
export const greeting = "héllo wörld";
export const arrow = "a → b";
export function shout(text: string): string {
  return text.toUpperCase() + "!".repeat(double(1));
}
T
printf 'package main\n\nimport "fmt"\n\nfunc main() {\n\tfmt.Println("one")\n\tif true {\n\t\tfmt.Println("two")\n\t}\n}\n' > src/tabs.go
printf 'export const gone = 1;\nexport function leaving() {\n  return gone;\n}\n' > src/gone.ts
printf 'export function moved(): string {\n  return "same";\n}\n' > src/before.ts
head -c 2000 /dev/urandom > assets/logo.bin
python3 - <<'P'
lines = [f"export const v{i} = {i};" for i in range(6000)]
open("src/big.ts", "w").write("\n".join(lines) + "\n")
P
printf 'notes\n' > NOTES.unknownext
git add -A; git commit -q -m "Start"

# The changes, left uncommitted.
for p in "a useA" "b useB" "c useC"; do set -- $p; user newName "$2" > "src/noise/$1.ts"; done
printf 'export function newName(n: number): number {\n  return n + 1;\n}\n' > src/noise/lib.ts
cat > src/math.ts <<'T'
export function double(n: number): number {
  return n + n;
}

// Spacing, so the next change is a hunk of its own.
//
//
//
//
//
//
export function triple(n: number): number {
  const twice = double(n);
  const thrice = twice + n;
  return thrice;
}

export function quadruple(n: number): number {
  return double(double(n));
}
T
cat > src/text.ts <<'T'
import { double, quadruple } from "./math";

// Words with letters outside ASCII: é, ö, 日本語 and 👍.
export const greeting = "héllo wörld 👍 done";
export const arrow = "a → b → c";
export const kanji = "日本語のテキスト"; // 日本語
export function shout(text: string): string {
  return text.toUpperCase() + "!".repeat(quadruple(1)) + " and a very long line that goes on and on, far past the right edge of the panel, so it has to scroll sideways instead of wrapping around to the next line";
}
T
printf 'package main\n\nimport "fmt"\n\nfunc main() {\n\tfmt.Println("one")\n\tif true {\n\t\tfmt.Println("two")\n\t\tfmt.Println("three")\n\t}\n\tx := 1\t// tab in the middle\n\t_ = x\n}\n' > src/tabs.go
git rm -q src/gone.ts
git mv src/before.ts src/after.ts
head -c 2000 /dev/urandom > assets/logo.bin
python3 - <<'P'
lines = [f"export const v{i} = {i * 2 if i % 1 == 0 and i < 5200 else i};" for i in range(6000)]
open("src/big.ts", "w").write("\n".join(lines) + "\n")
P
printf 'notes\nmore notes\n' > NOTES.unknownext
printf 'export const fresh = "new file";\n' > src/fresh.ts
git add -A -N .
echo "demo at $D"; git status --short | head -30
