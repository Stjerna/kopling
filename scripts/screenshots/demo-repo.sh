#!/usr/bin/env bash
# Builds the demo repos the doc screenshots are taken of.
#
#   scripts/screenshots/demo-repo.sh DIR
#
# DIR/recipes: a small TypeScript app. `main` has the app, and the
# `shopping-list` branch has four commits of new work on top, checked out.
# DIR/pantry-api: a small Python service with uncommitted changes, for the
# several-repos shot.
#
# Names are fixed, and commits land an hour or two apart, ending now, so
# the branch graph reads like fresh work.
set -euo pipefail

dir=${1:?usage: demo-repo.sh DIR}
rm -rf "$dir/recipes" "$dir/pantry-api"
mkdir -p "$dir/recipes" "$dir/pantry-api"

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

cd "$dir/recipes"
git init -q -b main

put package.json <<'EOF'
{
  "name": "recipes",
  "private": true,
  "type": "module",
  "scripts": { "dev": "vite", "test": "vitest" },
  "dependencies": { "react": "^19.0.0", "react-dom": "^19.0.0" },
  "devDependencies": { "typescript": "^5.6.0", "vite": "^6.0.0", "vitest": "^3.0.0" }
}
EOF

put tsconfig.json <<'EOF'
{
  "compilerOptions": {
    "target": "ES2022",
    "module": "ESNext",
    "moduleResolution": "bundler",
    "jsx": "react-jsx",
    "strict": true
  },
  "include": ["src"]
}
EOF

put README.md <<'EOF'
# Recipes

Browse recipes and cook from them.

    npm install
    npm run dev
EOF

put src/lib/units.ts <<'EOF'
export type Unit = "g" | "kg" | "ml" | "l" | "piece";

const GRAMS: Record<Unit, number> = { g: 1, kg: 1000, ml: 1, l: 1000, piece: 0 };

/** The weight of `amount` of `unit`, in grams. Pieces weigh nothing. */
export function toGrams(amount: number, unit: Unit): number {
  return amount * GRAMS[unit];
}

/** An amount ready to show, like "250 g". */
export function formatAmount(amount: number, unit: Unit): string {
  return unit === "piece" ? `${amount}` : `${amount} ${unit}`;
}
EOF

put src/lib/recipes.ts <<'EOF'
import type { Unit } from "./units";

export interface Ingredient {
  name: string;
  amount: number;
  unit: Unit;
}

export interface Recipe {
  id: string;
  title: string;
  serves: number;
  ingredients: Ingredient[];
  steps: string[];
}

export async function loadRecipes(): Promise<Recipe[]> {
  const res = await fetch("/recipes.json");
  return res.json();
}

export function findRecipe(recipes: Recipe[], id: string): Recipe | undefined {
  return recipes.find((r) => r.id === id);
}
EOF

put src/components/Card.tsx <<'EOF'
import type { ReactNode } from "react";

export function Card({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="card">
      <h2>{title}</h2>
      {children}
    </section>
  );
}
EOF

put src/pages/RecipeList.tsx <<'EOF'
import { useEffect, useState } from "react";
import { Card } from "../components/Card";
import { loadRecipes, type Recipe } from "../lib/recipes";
import { formatAmount, toGrams } from "../lib/units";

export function RecipeList() {
  const [recipes, setRecipes] = useState<Recipe[]>([]);
  useEffect(() => {
    loadRecipes().then(setRecipes);
  }, []);
  return (
    <main>
      {recipes.map((r) => {
        const weight = r.ingredients.reduce((sum, i) => sum + toGrams(i.amount, i.unit), 0);
        return (
          <Card key={r.id} title={r.title}>
            <a href={`/recipe/${r.id}`}>Serves {r.serves}, {formatAmount(weight, "g")}</a>
          </Card>
        );
      })}
    </main>
  );
}
EOF

put src/pages/RecipeView.tsx <<'EOF'
import { useEffect, useState } from "react";
import { Card } from "../components/Card";
import { findRecipe, loadRecipes, type Recipe } from "../lib/recipes";
import { formatAmount } from "../lib/units";

export function RecipeView({ id }: { id: string }) {
  const [recipe, setRecipe] = useState<Recipe>();
  useEffect(() => {
    loadRecipes().then((all) => setRecipe(findRecipe(all, id)));
  }, [id]);
  if (!recipe) return <p>Loading…</p>;
  return (
    <Card title={recipe.title}>
      <ul>
        {recipe.ingredients.map((i) => (
          <li key={i.name}>
            {formatAmount(i.amount, i.unit)} {i.name}
          </li>
        ))}
      </ul>
      <ol>
        {recipe.steps.map((s) => (
          <li key={s}>{s}</li>
        ))}
      </ol>
    </Card>
  );
}
EOF

put src/pages/About.tsx <<'EOF'
export function About() {
  return <p>Recipes from friends and family.</p>;
}
EOF

put src/main.tsx <<'EOF'
import { createRoot } from "react-dom/client";
import { About } from "./pages/About";
import { RecipeList } from "./pages/RecipeList";
import { RecipeView } from "./pages/RecipeView";

function App() {
  const path = location.pathname;
  if (path === "/about") return <About />;
  if (path.startsWith("/recipe/")) return <RecipeView id={path.slice(8)} />;
  return <RecipeList />;
}

createRoot(document.getElementById("root")!).render(<App />);
EOF

commit "Start the recipe app"

git checkout -q -b shopping-list

# 1. Scale a recipe to more or fewer people.
put src/lib/scale.ts <<'EOF'
import type { Recipe } from "./recipes";

/** Rounds to a step that still reads well in a kitchen. */
export function roundAmount(amount: number): number {
  if (amount < 10) return Math.round(amount * 2) / 2;
  if (amount < 100) return Math.round(amount);
  return Math.round(amount / 5) * 5;
}

/** `recipe` with every amount changed to serve `people`. */
export function scaleRecipe(recipe: Recipe, people: number): Recipe {
  const factor = people / recipe.serves;
  return {
    ...recipe,
    serves: people,
    ingredients: recipe.ingredients.map((i) => ({ ...i, amount: roundAmount(i.amount * factor) })),
  };
}
EOF

put src/components/ServingsPicker.tsx <<'EOF'
export function ServingsPicker({ value, onChange }: { value: number; onChange: (n: number) => void }) {
  return (
    <label>
      Serves
      <input type="number" min={1} max={24} value={value} onChange={(e) => onChange(Number(e.target.value))} />
    </label>
  );
}
EOF

put src/pages/RecipeView.tsx <<'EOF'
import { useEffect, useState } from "react";
import { Card } from "../components/Card";
import { ServingsPicker } from "../components/ServingsPicker";
import { findRecipe, loadRecipes, type Recipe } from "../lib/recipes";
import { scaleRecipe } from "../lib/scale";
import { formatAmount } from "../lib/units";

export function RecipeView({ id }: { id: string }) {
  const [recipe, setRecipe] = useState<Recipe>();
  const [people, setPeople] = useState(2);
  useEffect(() => {
    loadRecipes().then((all) => setRecipe(findRecipe(all, id)));
  }, [id]);
  if (!recipe) return <p>Loading…</p>;
  const scaled = scaleRecipe(recipe, people);
  return (
    <Card title={recipe.title}>
      <ServingsPicker value={people} onChange={setPeople} />
      <ul>
        {scaled.ingredients.map((i) => (
          <li key={i.name}>
            {formatAmount(i.amount, i.unit)} {i.name}
          </li>
        ))}
      </ul>
      <ol>
        {recipe.steps.map((s) => (
          <li key={s}>{s}</li>
        ))}
      </ol>
    </Card>
  );
}
EOF

commit "Scale recipes to any number of people"

# 2. A shopping list built from the recipes you pick.
put src/lib/shopping.ts <<'EOF'
import type { Ingredient, Recipe } from "./recipes";
import { scaleRecipe } from "./scale";
import type { Unit } from "./units";

export interface ShoppingItem {
  name: string;
  amount: number;
  unit: Unit;
  done: boolean;
}

/** Adds up ingredients with the same name and unit. */
export function mergeItems(ingredients: Ingredient[]): ShoppingItem[] {
  const items = new Map<string, ShoppingItem>();
  for (const i of ingredients) {
    const key = `${i.name}/${i.unit}`;
    const item = items.get(key) ?? { name: i.name, amount: 0, unit: i.unit, done: false };
    item.amount += i.amount;
    items.set(key, item);
  }
  return [...items.values()].sort((a, b) => a.name.localeCompare(b.name));
}

/** Everything to buy to cook each recipe for `people`. */
export function buildList(recipes: Recipe[], people: number): ShoppingItem[] {
  return mergeItems(recipes.flatMap((r) => scaleRecipe(r, people).ingredients));
}
EOF

put src/lib/listStore.ts <<'EOF'
import { useSyncExternalStore } from "react";
import type { Recipe } from "./recipes";

let picked: Recipe[] = [];
const listeners = new Set<() => void>();

export function addRecipe(recipe: Recipe) {
  if (picked.some((r) => r.id === recipe.id)) return;
  picked = [...picked, recipe];
  listeners.forEach((l) => l());
}

export function usePicked(): Recipe[] {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => picked,
  );
}
EOF

put src/components/Checkbox.tsx <<'EOF'
export function Checkbox({ checked, label, onChange }: { checked: boolean; label: string; onChange: () => void }) {
  return (
    <label className={checked ? "done" : undefined}>
      <input type="checkbox" checked={checked} onChange={onChange} />
      {label}
    </label>
  );
}
EOF

put src/pages/ShoppingList.tsx <<'EOF'
import { useState } from "react";
import { Card } from "../components/Card";
import { Checkbox } from "../components/Checkbox";
import { ServingsPicker } from "../components/ServingsPicker";
import { usePicked } from "../lib/listStore";
import { buildList } from "../lib/shopping";
import { formatAmount } from "../lib/units";

export function ShoppingList() {
  const recipes = usePicked();
  const [people, setPeople] = useState(2);
  const [done, setDone] = useState(new Set<string>());
  const toggle = (name: string) =>
    setDone((d) => {
      const next = new Set(d);
      next.has(name) ? next.delete(name) : next.add(name);
      return next;
    });
  return (
    <Card title="Shopping list">
      <ServingsPicker value={people} onChange={setPeople} />
      {buildList(recipes, people).map((item) => (
        <Checkbox
          key={item.name}
          checked={done.has(item.name)}
          label={`${formatAmount(item.amount, item.unit)} ${item.name}`}
          onChange={() => toggle(item.name)}
        />
      ))}
    </Card>
  );
}
EOF

cat >>src/lib/recipes.ts <<'EOF'

/** Recipes sorted by title, for menus. */
export function byTitle(recipes: Recipe[]): Recipe[] {
  return [...recipes].sort((a, b) => a.title.localeCompare(b.title));
}
EOF

perl -0pi -e 's|import \{ scaleRecipe \} from "../lib/scale";|import { addRecipe } from "../lib/listStore";\nimport { scaleRecipe } from "../lib/scale";|; s|      <ServingsPicker value=\{people\} onChange=\{setPeople\} />|      <ServingsPicker value={people} onChange={setPeople} />\n      <button onClick={() => addRecipe(recipe)}>Add to shopping list</button>|' src/pages/RecipeView.tsx

put src/main.tsx <<'EOF'
import { createRoot } from "react-dom/client";
import { About } from "./pages/About";
import { RecipeList } from "./pages/RecipeList";
import { RecipeView } from "./pages/RecipeView";
import { ShoppingList } from "./pages/ShoppingList";

function App() {
  const path = location.pathname;
  if (path === "/about") return <About />;
  if (path === "/list") return <ShoppingList />;
  if (path.startsWith("/recipe/")) return <RecipeView id={path.slice(8)} />;
  return <RecipeList />;
}

createRoot(document.getElementById("root")!).render(<App />);
EOF

commit "Add a shopping list"

# 3. Tests.
put src/lib/scale.test.ts <<'EOF'
import { expect, test } from "vitest";
import { roundAmount, scaleRecipe } from "./scale";

test("rounds small amounts to halves", () => {
  expect(roundAmount(2.3)).toBe(2.5);
});

test("scales every ingredient", () => {
  const recipe = { id: "a", title: "A", serves: 2, steps: [], ingredients: [{ name: "rice", amount: 200, unit: "g" as const }] };
  expect(scaleRecipe(recipe, 4).ingredients[0].amount).toBe(400);
});
EOF

put src/lib/shopping.test.ts <<'EOF'
import { expect, test } from "vitest";
import { mergeItems } from "./shopping";

test("adds up the same ingredient", () => {
  const items = mergeItems([
    { name: "rice", amount: 200, unit: "g" },
    { name: "rice", amount: 100, unit: "g" },
  ]);
  expect(items).toEqual([{ name: "rice", amount: 300, unit: "g", done: false }]);
});
EOF

commit "Test the shopping list"

# 4. A changed function that a file outside the diff still uses.
put src/lib/units.ts <<'EOF'
export type Unit = "g" | "kg" | "ml" | "l" | "piece";

const GRAMS: Record<Unit, number> = { g: 1, kg: 1000, ml: 1, l: 1000, piece: 0 };

/** The weight of `amount` of `unit`, in grams. Pieces weigh nothing. */
export function toGrams(amount: number, unit: Unit): number {
  return amount * GRAMS[unit];
}

/** An amount ready to show, like "1,250 g", in the reader's language. */
export function formatAmount(amount: number, unit: Unit, locale = navigator.language): string {
  const n = amount.toLocaleString(locale);
  return unit === "piece" ? n : `${n} ${unit}`;
}
EOF

put README.md <<'EOF'
# Recipes

Browse recipes, scale them to any number of people, and build a
shopping list from the ones you pick.

    npm install
    npm run dev
EOF

commit "Show amounts in the reader's language"

# The second repo: a small service the app could call.
cd "$dir/pantry-api"
git init -q -b main

put app/models.py <<'EOF'
from dataclasses import dataclass


@dataclass
class Item:
    name: str
    amount: float
    unit: str
EOF

put app/store.py <<'EOF'
from app.models import Item

_items: dict[str, Item] = {}


def add_item(item: Item) -> None:
    _items[item.name] = item


def list_items() -> list[Item]:
    return sorted(_items.values(), key=lambda i: i.name)
EOF

put app/routes.py <<'EOF'
from app.models import Item
from app.store import add_item, list_items


def get_pantry():
    return [vars(i) for i in list_items()]


def post_pantry(body: dict):
    add_item(Item(**body))
    return {"ok": True}
EOF

commit "Start the pantry service"

# Uncommitted: items run out.
put app/store.py <<'EOF'
from app.models import Item

_items: dict[str, Item] = {}


def add_item(item: Item) -> None:
    _items[item.name] = item


def use_item(name: str, amount: float) -> Item | None:
    """Takes `amount` of `name` out of the pantry. Drops it once it runs out."""
    item = _items.get(name)
    if item is None:
        return None
    item.amount -= amount
    if item.amount <= 0:
        del _items[name]
    return item


def list_items() -> list[Item]:
    return sorted(_items.values(), key=lambda i: i.name)
EOF

put app/routes.py <<'EOF'
from app.models import Item
from app.store import add_item, list_items, use_item


def get_pantry():
    return [vars(i) for i in list_items()]


def post_pantry(body: dict):
    add_item(Item(**body))
    return {"ok": True}


def post_use(body: dict):
    item = use_item(body["name"], body["amount"])
    return {"left": item.amount if item else 0}
EOF
