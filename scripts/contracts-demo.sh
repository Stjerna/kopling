#!/usr/bin/env bash
# Builds four small repos whose API calls link through OpenAPI contracts,
# to try cross-repo links on:
#
#   scripts/contracts-demo.sh DIR
#   kopling -r DIR/web -r DIR/bff -r DIR/orders-contract -r DIR/core
#
# DIR/orders-contract: the core service's contract, orders.yaml.
#   Uncommitted: setStatus, to change an order's status.
# DIR/core: a Kotlin Micronaut service that serves orders.yaml. Its
#   controller serves setStatus already and isn't changed, so it shows as
#   an "Outside the diff" card. Uncommitted: statuses are checked.
# DIR/bff: a Kotlin Micronaut BFF with its own contract, bff.yaml. It
#   calls core through a declarative client. Uncommitted: a status
#   endpoint, and a client call to core's setStatus.
# DIR/web: a TypeScript frontend that calls the BFF with fetch.
#   Uncommitted: a call that marks an order as shipped.
#
# The change reads left to right on the canvas: web → BFF controller →
# BFF client → core controller.
set -euo pipefail

dir=${1:?usage: contracts-demo.sh DIR}
repos=(orders-contract core bff web)
for r in "${repos[@]}"; do
  rm -rf "${dir:?}/$r"
  mkdir -p "$dir/$r"
done

export GIT_AUTHOR_NAME="Demo" GIT_AUTHOR_EMAIL="demo@example.com"
export GIT_COMMITTER_NAME="Demo" GIT_COMMITTER_EMAIL="demo@example.com"
now=$(date +%s)
step=6
commit() {
  step=$((step - 1))
  export GIT_AUTHOR_DATE="$((now - step * 5400)) +0000" GIT_COMMITTER_DATE="$((now - step * 5400)) +0000"
  git add -A
  git commit -q -m "$1"
}

# Writes stdin to the file at $1, making its folder.
put() {
  mkdir -p "$(dirname "$1")"
  cat >"$1"
}

# The contract repo.
cd "$dir/orders-contract"
git init -q -b main

orders_spec() {
  local extra=${1:-}
  cat <<EOF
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
  /orders/{id}:
    get:
      operationId: getOrder
      parameters:
        - name: id
          in: path
          required: true
          schema:
            type: integer
      responses:
        "200":
          description: One order
          content:
            application/json:
              schema:
                \$ref: "#/components/schemas/Order"
$extra
components:
  schemas:
    Order:
      type: object
      properties:
        id:
          type: integer
        status:
          type: string
EOF
}

set_status='  /orders/{id}/status:
    put:
      operationId: setStatus
      parameters:
        - name: id
          in: path
          required: true
          schema:
            type: integer
      responses:
        "200":
          description: The order with its new status'

orders_spec | put orders.yaml
put README.md <<'EOF'
# Orders contract

The core service's API.
EOF
commit "Describe the orders API"

# Uncommitted: change an order's status.
orders_spec "$set_status" | put orders.yaml

# Core: serves the orders contract. Its controller isn't changed.
cd "$dir/core"
git init -q -b main

put src/main/kotlin/shop/core/Order.kt <<'EOF'
package shop.core

data class Order(val id: Long, var status: String)
EOF

put src/main/kotlin/shop/core/OrderService.kt <<'EOF'
package shop.core

import jakarta.inject.Singleton

@Singleton
class OrderService {
    private val orders = mutableMapOf<Long, Order>()

    fun all(): List<Order> = orders.values.sortedBy { it.id }

    fun find(id: Long): Order? = orders[id]

    fun changeStatus(id: Long, status: String): Order? {
        val order = orders[id] ?: return null
        order.status = status
        return order
    }
}
EOF

put src/main/kotlin/shop/core/OrderController.kt <<'EOF'
package shop.core

import io.micronaut.http.annotation.Body
import io.micronaut.http.annotation.Controller
import io.micronaut.http.annotation.Get
import io.micronaut.http.annotation.Put

@Controller("/orders")
class OrderController(private val service: OrderService) {
    @Get
    fun listOrders(): List<Order> = service.all()

    @Get("/{id}")
    fun getOrder(id: Long): Order? = service.find(id)

    @Put("/{id}/status")
    fun setStatus(id: Long, @Body status: String): Order? = service.changeStatus(id, status)
}
EOF
commit "Serve orders"

# Uncommitted: only known statuses.
put src/main/kotlin/shop/core/OrderService.kt <<'EOF'
package shop.core

import jakarta.inject.Singleton

@Singleton
class OrderService {
    private val orders = mutableMapOf<Long, Order>()
    private val statuses = setOf("new", "paid", "shipped")

    fun all(): List<Order> = orders.values.sortedBy { it.id }

    fun find(id: Long): Order? = orders[id]

    fun changeStatus(id: Long, status: String): Order? {
        require(status in statuses) { "Unknown status: $status" }
        val order = orders[id] ?: return null
        order.status = status
        return order
    }
}
EOF

# The BFF: serves its own contract to the web, and calls core.
cd "$dir/bff"
git init -q -b main

bff_spec() {
  local extra=${1:-}
  cat <<EOF
openapi: 3.0.3
info:
  title: Shop BFF
  version: 1.0.0
servers:
  - url: /api
paths:
  /order-views/{id}:
    get:
      operationId: getOrderView
      parameters:
        - name: id
          in: path
          required: true
          schema:
            type: integer
      responses:
        "200":
          description: An order, ready to show
$extra
EOF
}

update_status='  /order-views/{id}/status:
    put:
      operationId: updateOrderStatus
      parameters:
        - name: id
          in: path
          required: true
          schema:
            type: integer
      responses:
        "200":
          description: The order view with its new status'

bff_spec | put src/main/resources/openapi/bff.yaml

put src/main/kotlin/shop/bff/OrderView.kt <<'EOF'
package shop.bff

data class CoreOrder(val id: Long, val status: String)

data class OrderView(val id: Long, val label: String)

fun toView(order: CoreOrder) = OrderView(order.id, "Order ${order.id}: ${order.status}")
EOF

put src/main/kotlin/shop/bff/CoreOrders.kt <<'EOF'
package shop.bff

import io.micronaut.http.annotation.Get
import io.micronaut.http.client.annotation.Client

@Client(id = "core", path = "/orders")
interface CoreOrders {
    @Get("/{id}")
    fun getOrder(id: Long): CoreOrder?
}
EOF

put src/main/kotlin/shop/bff/OrderViewController.kt <<'EOF'
package shop.bff

import io.micronaut.http.annotation.Controller
import io.micronaut.http.annotation.Get

@Controller("/order-views")
class OrderViewController(private val core: CoreOrders) {
    @Get("/{id}")
    fun getOrderView(id: Long): OrderView? = core.getOrder(id)?.let(::toView)
}
EOF
commit "Show orders to the web"

# Uncommitted: change an order's status.
bff_spec "$update_status" | put src/main/resources/openapi/bff.yaml

put src/main/kotlin/shop/bff/CoreOrders.kt <<'EOF'
package shop.bff

import io.micronaut.http.annotation.Body
import io.micronaut.http.annotation.Get
import io.micronaut.http.annotation.Put
import io.micronaut.http.client.annotation.Client

@Client(id = "core", path = "/orders")
interface CoreOrders {
    @Get("/{id}")
    fun getOrder(id: Long): CoreOrder?

    @Put("/{id}/status")
    fun setStatus(id: Long, @Body status: String): CoreOrder?
}
EOF

put src/main/kotlin/shop/bff/OrderViewController.kt <<'EOF'
package shop.bff

import io.micronaut.http.annotation.Body
import io.micronaut.http.annotation.Controller
import io.micronaut.http.annotation.Get
import io.micronaut.http.annotation.Put

@Controller("/order-views")
class OrderViewController(private val core: CoreOrders) {
    @Get("/{id}")
    fun getOrderView(id: Long): OrderView? = core.getOrder(id)?.let(::toView)

    @Put("/{id}/status")
    fun updateOrderStatus(id: Long, @Body status: String): OrderView? =
        core.setStatus(id, status)?.let(::toView)
}
EOF

# The web: calls the BFF.
cd "$dir/web"
git init -q -b main

put package.json <<'EOF'
{
  "name": "shop-web",
  "private": true,
  "type": "module",
  "dependencies": { "react": "^19.0.0" }
}
EOF

put src/orders.ts <<'EOF'
export interface OrderView {
  id: number;
  label: string;
}

export async function loadOrder(id: number): Promise<OrderView> {
  const res = await fetch(`/api/order-views/${id}`);
  return res.json();
}
EOF

put src/OrderPage.tsx <<'EOF'
import { loadOrder, type OrderView } from "./orders";

export async function renderOrder(id: number): Promise<string> {
  const order: OrderView = await loadOrder(id);
  return order.label;
}
EOF
commit "Show an order"

# Uncommitted: mark an order as shipped.
put src/orders.ts <<'EOF'
export interface OrderView {
  id: number;
  label: string;
}

export async function loadOrder(id: number): Promise<OrderView> {
  const res = await fetch(`/api/order-views/${id}`);
  return res.json();
}

export async function markShipped(id: number): Promise<OrderView> {
  const res = await fetch(`/api/order-views/${id}/status`, { method: "PUT", body: "shipped" });
  return res.json();
}
EOF

put src/OrderPage.tsx <<'EOF'
import { loadOrder, markShipped, type OrderView } from "./orders";

export async function renderOrder(id: number): Promise<string> {
  const order: OrderView = await loadOrder(id);
  return order.label;
}

export async function ship(id: number): Promise<string> {
  const order = await markShipped(id);
  return order.label;
}
EOF

echo "Built ${repos[*]} in $dir. Open them with:"
echo "  kopling -r $dir/web -r $dir/bff -r $dir/orders-contract -r $dir/core"
