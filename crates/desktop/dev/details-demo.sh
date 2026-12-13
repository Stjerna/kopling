#!/usr/bin/env bash
# Builds a small repo with what the file panel shows above the diff and
# on its hunks:
#
#     crates/desktop/dev/details-demo.sh DIR
#
# - A function whose signature changed, `charge`, with one caller the diff
#   updated (shop.ts) and one it didn't (cart.ts).
# - An interface with changed fields, `Order`.
# - Code moved from one file to another, and within a file.
# - A hunk that only changes spacing, and one that only renames.
# - Files that import and export changed names.
# - An OpenAPI contract with a title and a version.
# - `clamp` in util.ts, used by report.ts outside the diff, for a
#   language server to find ("Also referenced in…").
set -euo pipefail
D="$1"; rm -rf "$D"; mkdir -p "$D/src" "$D/api"; cd "$D"
git init -q -b main; git config user.email t@example.com; git config user.name Test

printf '{"name": "details-demo", "private": true}\n' > package.json
printf '{"compilerOptions": {"strict": true, "target": "es2022", "module": "esnext"}}\n' > tsconfig.json
cat > src/types.ts <<'T'
export interface Order {
  id: number;
  total: number;
  legacy: string;
}
T
cat > src/lib.ts <<'T'
import type { Order } from "./types";

export function charge(amount: number): string {
  return `charged ${amount}`;
}

export function refund(order: Order): string {
  return `refunded ${order.total}`;
}
T
cat > src/shop.ts <<'T'
import { charge } from "./lib";
import type { Order } from "./types";

export function buy(order: Order): string {
  return charge(order.total);
}
T
cat > src/cart.ts <<'T'
import { charge } from "./lib";

export function checkout(total: number): string {
  return charge(total);
}

export function empty(): number {
  return 0;
}
T
cat > src/util.ts <<'T'
export function clamp(n: number, lo: number, hi: number): number {
  return Math.min(Math.max(n, lo), hi);
}

export function percent(part: number, whole: number): number {
  const ratio = part / whole;
  const scaled = ratio * 100;
  const rounded = Math.round(scaled);
  return rounded;
}

export function tidy(text: string): string {
  return text.trim();
}
T
cat > src/report.ts <<'T'
import { clamp } from "./util";

export function score(n: number): number {
  return clamp(n, 0, 10);
}
T
cat > src/format.ts <<'T'
export function pad(text: string, width: number): string {
  let out = text;
  while (out.length < width) {
    out = out + " ";
  }
  return out;
}

// Spacing, so each change is a hunk of its own.
//
//
//
//
//
//

export function label(count: number): string {
  const total = count;
  return `${total} items`;
}

// Spacing, so each change is a hunk of its own.
//
//
//
//
//
//

export function shoutAll(words: string[]): string[] {
  return words.map((w) => w.toUpperCase());
}

export function quietAll(words: string[]): string[] {
  return words.map((w) => w.toLowerCase());
}
T
cat > api/orders.yaml <<'Y'
openapi: 3.0.3
info:
  title: Orders
  version: 1.0.0
paths:
  /orders:
    get:
      operationId: listOrders
      responses:
        "200":
          description: All orders
Y
git add -A; git commit -q -m "Start"

# The changes, left uncommitted.
cat > src/types.ts <<'T'
export interface Order {
  id: number;
  total: bigint;
  note: string;
}
T
cat > src/lib.ts <<'T'
import type { Order } from "./types";

export function charge(amount: number, currency: string): string {
  return `charged ${amount} ${currency}`;
}

export function refund(order: Order): string {
  return `refunded ${order.total}`;
}

export function percent(part: number, whole: number): number {
  const ratio = part / whole;
  const scaled = ratio * 100;
  const rounded = Math.round(scaled);
  return rounded;
}
T
cat > src/shop.ts <<'T'
import { charge, percent } from "./lib";
import type { Order } from "./types";

export function buy(order: Order): string {
  return charge(Number(order.total), "EUR") + percent(1, 2);
}
T
cat > src/cart.ts <<'T'
import { charge } from "./lib";

export function checkout(total: number): string {
  return charge(total);
}

export function empty(): number {
  return 0 + 0;
}
T
cat > src/util.ts <<'T'
export function clamp(n: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(n, hi));
}

export function tidy(text: string): string {
  return text.trim();
}
T
# Spacing only in pad, a rename in label, and quietAll moved above
# shoutAll.
cat > src/format.ts <<'T'
export function pad(text: string, width: number): string {
    let out = text;
    while (out.length < width) {
        out = out + " ";
    }
    return out;
}

// Spacing, so each change is a hunk of its own.
//
//
//
//
//
//

export function label(count: number): string {
  const sum = count;
  return `${sum} items`;
}

// Spacing, so each change is a hunk of its own.
//
//
//
//
//
//

export function quietAll(words: string[]): string[] {
  return words.map((w) => w.toLowerCase());
}

export function shoutAll(words: string[]): string[] {
  return words.map((w) => w.toUpperCase());
}
T
cat > api/orders.yaml <<'Y'
openapi: 3.0.3
info:
  title: Orders
  version: 1.1.0
paths:
  /orders:
    get:
      operationId: listOrders
      responses:
        "200":
          description: All orders
  /orders/{id}:
    get:
      operationId: getOrder
      responses:
        "200":
          description: One order
Y
echo "demo at $D"; git status --short
