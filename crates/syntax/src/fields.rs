//! The fields of a type: a Rust struct or enum, or a TypeScript interface
//! or class. Other languages and kinds of item have none.

use tree_sitter::Node;

/// One field of a type, or one variant of an enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    /// Its type as written, with runs of whitespace made one space, like
    /// `Vec<u32>`. Optional TypeScript fields start with `optional `. For
    /// an enum variant, what follows its name, like `(u32)`. Empty when
    /// nothing is written.
    pub ty: String,
}

/// The fields of the type at `node`, or `None` when it is not a type
/// whose fields this knows how to read.
pub(crate) fn fields_of(node: Node, source: &[u8]) -> Option<Vec<Field>> {
    let text = |n: Node| n.utf8_text(source).ok().map(one_line);
    match node.kind() {
        "struct_item" => {
            let body = node.child_by_field_name("body")?;
            if body.kind() != "field_declaration_list" {
                return None;
            }
            let fields = named(body, "field_declaration")
                .filter_map(|f| {
                    Some(Field {
                        name: text(f.child_by_field_name("name")?)?,
                        ty: text(f.child_by_field_name("type")?)?,
                    })
                })
                .collect();
            Some(fields)
        }
        "enum_item" => {
            let body = node.child_by_field_name("body")?;
            let fields = named(body, "enum_variant")
                .filter_map(|v| {
                    let name = v.child_by_field_name("name")?;
                    let rest = source.get(name.end_byte()..v.end_byte())?;
                    Some(Field {
                        name: text(name)?,
                        ty: one_line(std::str::from_utf8(rest).ok()?),
                    })
                })
                .collect();
            Some(fields)
        }
        "interface_declaration" => members(node.child_by_field_name("body")?, source),
        "class_declaration" | "abstract_class_declaration" | "class" => {
            members(node.child_by_field_name("body")?, source)
        }
        _ => None,
    }
}

/// The fields in a TypeScript interface or class body.
/// Methods are left out: they are symbols of their own.
fn members(body: Node, source: &[u8]) -> Option<Vec<Field>> {
    let mut cursor = body.walk();
    let fields = body
        .named_children(&mut cursor)
        .filter(|m| matches!(m.kind(), "property_signature" | "public_field_definition"))
        .filter_map(|m| {
            let name = m.child_by_field_name("name")?.utf8_text(source).ok()?;
            let ty = m
                .child_by_field_name("type")
                .and_then(|t| t.utf8_text(source).ok())
                .map(|t| one_line(t.trim_start_matches(':')))
                .unwrap_or_default();
            let mut c = m.walk();
            let optional = m.children(&mut c).any(|c| c.kind() == "?");
            Some(Field {
                name: name.to_string(),
                ty: if optional {
                    format!("optional {ty}")
                } else {
                    ty
                },
            })
        })
        .collect();
    Some(fields)
}

/// The named children of `node` of one kind.
fn named<'t>(node: Node<'t>, kind: &'static str) -> impl Iterator<Item = Node<'t>> {
    let mut cursor = node.walk();
    let all: Vec<Node<'t>> = node.named_children(&mut cursor).collect();
    all.into_iter().filter(move |n| n.kind() == kind)
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
