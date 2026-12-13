#!/usr/bin/env bash
# Builds a small repo with files outside the diff, for the file panel:
#
#     crates/desktop/dev/outside-demo.sh DIR
#
# - `charge` in lib.ts changed. report.ts and audit.ts use it and didn't
#   change: a language server finds them, so they show as dashed
#   "Outside the diff" cards. The graph must be asked for with
#   `precise=true`, and "lsp" on in the settings.
# - Orders.kt, a Micronaut client, changed. It calls OrderController.kt,
#   which didn't change: an "Outside the diff · provides" card, found
#   without a language server.
set -euo pipefail
D="$1"; rm -rf "$D"; mkdir -p "$D/src" "$D/api"; cd "$D"
git init -q -b main; git config user.email t@example.com; git config user.name Test

printf '{"name": "outside-demo", "private": true}\n' > package.json
printf '{"compilerOptions": {"strict": true, "target": "es2022", "module": "esnext"}}\n' > tsconfig.json
cat > src/lib.ts <<'T'
export function charge(amount: number): string {
  return `charged ${amount}`;
}

export function refund(amount: number): string {
  return `refunded ${amount}`;
}
T
cat > src/report.ts <<'T'
import { charge, refund } from "./lib";

// The month's report: every charge, and every refund.
export function report(amounts: number[]): string[] {
  const lines: string[] = [];
  for (const a of amounts) {
    lines.push(a < 0 ? refund(-a) : charge(a));
  }
  return lines;
}

export function total(amounts: number[]): number {
  return amounts.reduce((sum, a) => sum + a, 0);
}

export function first(amounts: number[]): string {
  return charge(amounts[0] ?? 0);
}
T
cat > src/audit.ts <<'T'
import { charge } from "./lib";

export function audit(n: number): string {
  return "audit: " + charge(n);
}
T
cat > api/OrderController.kt <<'T'
package shop

import io.micronaut.http.annotation.Controller
import io.micronaut.http.annotation.Get
import io.micronaut.http.annotation.Post

@Controller("/orders")
class OrderController {
    @Get("/{id}")
    fun getOrder(id: Long) = id

    @Post("/")
    fun addOrder(total: Long) = total

    fun helper() = 0
}
T
cat > api/Orders.kt <<'T'
package shop

import io.micronaut.http.annotation.Get
import io.micronaut.http.client.annotation.Client

@Client("/orders")
interface Orders {
    @Get("/{id}")
    fun getOrder(id: Long): Long
}
T
git add -A; git commit -qm "Start"

# The changes.
cat > src/lib.ts <<'T'
export function charge(amount: number, currency = "EUR"): string {
  return `charged ${amount} ${currency}`;
}

export function refund(amount: number): string {
  return `refunded ${amount}`;
}
T
cat > api/Orders.kt <<'T'
package shop

import io.micronaut.http.annotation.Get
import io.micronaut.http.annotation.Post
import io.micronaut.http.client.annotation.Client

@Client("/orders")
interface Orders {
    @Get("/{id}")
    fun getOrder(id: Long): Long

    @Post("/")
    fun addOrder(total: Long): Long
}
T
echo "built: $D"
