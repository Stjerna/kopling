//! Which identifiers count as uses of a name, and how each one is used:
//! called, imported, or something else.

use tree_sitter::Node;

use crate::UseKind;

/// Identifier leaves, minus member names like `x.foo`: those depend on the
/// type of `x`, so matching them by name alone links unrelated code.
pub(crate) fn is_reference(node: &Node) -> bool {
    if node.child_count() != 0 || !node.is_named() {
        return false;
    }
    let kind = node.kind();
    // Bash commands are plain words: `helper arg` calls the function `helper`.
    if kind == "word" {
        return node.parent().is_some_and(|p| p.kind() == "command_name");
    }
    let identifier = kind.ends_with("identifier")
        // Ruby and Haskell use these for names.
        || matches!(kind, "constant" | "name" | "variable" | "constructor");
    identifier && !kind.contains("field") && !kind.contains("property")
}

/// HCL names that say what something is, not what it uses: block types
/// like `resource`, and keys like `region` in `region = var.region`.
pub(crate) fn is_hcl_key(node: &Node) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        "block" | "attribute" => parent.named_child(0) == Some(*node),
        // `{ Name = "web" }`: the key is a bare variable in the `key` slot.
        "variable_expr" => parent
            .parent()
            .and_then(|expr| expr.parent().map(|elem| (expr, elem)))
            .is_some_and(|(expr, elem)| {
                elem.kind() == "object_elem" && elem.child_by_field_name("key") == Some(expr)
            }),
        _ => false,
    }
}

/// SQL names of tables, views, functions and types, like `users` in
/// `public.users`. Columns and aliases are left out: names like `id` are
/// in every table, so matching them by name links unrelated queries.
pub(crate) fn is_sql_object(node: &Node) -> bool {
    node.parent().is_some_and(|parent| {
        parent.kind() == "object_reference" && parent.child_by_field_name("name") == Some(*node)
    })
}

/// Field names that grammars use for the callee of a call node.
const CALLEE_FIELDS: [&str; 5] = ["function", "name", "method", "macro", "target"];

/// Field names that grammars use for the left side of `a::b` or `a.b`.
const QUALIFIER_FIELDS: [&str; 5] = ["path", "object", "scope", "operand", "receiver"];

/// Field names that mean the left side only inside a path-like node:
/// elsewhere `value` or `target` mean other things.
const PATH_QUALIFIER_FIELDS: [&str; 4] = ["value", "table", "target", "left"];

fn is_call(kind: &str) -> bool {
    kind.contains("call")
        || kind.contains("invocation")
        // Haskell's `f x`, and Bash's `f x` via its `command_name` wrapper.
        || matches!(kind, "apply" | "command" | "command_name")
        // A JSX tag calls its component, with its props as the arguments.
        || matches!(kind, "jsx_opening_element" | "jsx_self_closing_element")
}

/// The callee of a call node: its callee field, or else its first named
/// child, for grammars like Kotlin and Swift that don't name it.
fn callee(call: Node) -> Option<Node> {
    CALLEE_FIELDS
        .iter()
        .find_map(|field| call.child_by_field_name(field))
        .or_else(|| call.named_child(0))
}

/// The call that `node` is the callee of, if any.
pub(crate) fn call_of(node: Node) -> Option<Node> {
    // `std` and `path` in `use std::path::Path` or `std::path::join()` are
    // module names, not the thing being imported or called.
    if is_qualifier(node) {
        return None;
    }
    // Climb through qualified names like `a::b` or `a.b` to see whether
    // the whole path sits in a call's callee slot.
    let mut current = node;
    while let Some(parent) = current.parent() {
        if is_call(parent.kind()) {
            return (callee(parent) == Some(current)).then_some(parent);
        }
        if !is_path_like(parent.kind()) {
            return None;
        }
        current = parent;
    }
    None
}

pub(crate) fn use_kind(node: Node) -> UseKind {
    if is_qualifier(node) {
        return UseKind::Other;
    }
    if call_of(node).is_some() {
        return UseKind::Call;
    }

    let mut ancestor = node.parent();
    while let Some(n) = ancestor {
        let kind = n.kind();
        if kind.contains("import")
            || kind.contains("use_")
            || kind.contains("using")
            || kind.contains("include")
        {
            return UseKind::Import;
        }
        ancestor = n.parent();
    }
    UseKind::Other
}

/// True when `node` is, or sits inside, the left side of `a::b` or `a.b`.
fn is_qualifier(node: Node) -> bool {
    let mut current = node;
    while let Some(parent) = current.parent() {
        let in_slot = |fields: &[&str]| {
            fields
                .iter()
                .any(|field| parent.child_by_field_name(field) == Some(current))
        };
        if in_slot(&QUALIFIER_FIELDS) {
            return true;
        }
        if !is_path_like(parent.kind()) {
            return false;
        }
        if in_slot(&PATH_QUALIFIER_FIELDS) || is_unnamed_prefix(parent, current) {
            return true;
        }
        current = parent;
    }
    false
}

/// For path nodes without field names, like Kotlin's `a.b.c`: every part
/// but the last is a qualifier.
fn is_unnamed_prefix(path: Node, child: Node) -> bool {
    let mut cursor = path.walk();
    let mut named = Vec::new();
    for (i, c) in path.children(&mut cursor).enumerate() {
        if c == child && path.field_name_for_child(i as u32).is_some() {
            return false;
        }
        if c.is_named() && !c.is_extra() {
            named.push(c);
        }
    }
    named.last() != Some(&child) && named.contains(&child)
}

fn is_path_like(kind: &str) -> bool {
    [
        "scoped",
        "qualified",
        "path",
        "attribute",
        "member",
        "selector",
        "generic",
        // Kotlin and Swift `a.b`, Elixir and Lua `a.b`, Lua `a:b`, Scala and Zig `a.b`.
        "navigation",
        "dot",
        "index_expression",
        "field_expression",
        // SQL `schema.name`, so `count(*)` is seen as a call.
        "object_reference",
    ]
    .iter()
    .any(|p| kind.contains(p))
}
