//! Reads OpenAPI contracts: their operations and schemas, and which of
//! them a diff changed. The UI links code to the operations, so a
//! frontend, a BFF and a core service connect through the contracts they
//! share instead of through guesses about each other's code.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use git2::Repository;
use kopling_git::Sides;
use serde::Serialize;
use yaml_rust2::parser::{Event, MarkedEventReceiver, Parser};
use yaml_rust2::scanner::Marker;

use crate::outside::{self, CacheKey};
use crate::{ChangedSymbol, SymbolChange};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Contract {
    pub title: Option<String>,
    pub version: Option<String>,
    /// Paths the operations sit under, from `servers` (OpenAPI 3) or
    /// `basePath` (Swagger 2), like `/api`. Empty when there are none.
    pub base_paths: Vec<String>,
    pub operations: Vec<Operation>,
    pub schemas: Vec<Schema>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Operation {
    /// The `operationId`, as generated code names it: `get-order` becomes
    /// `getOrder`. Without one, the name generators make up from the path
    /// and method, like `ordersIdGet`.
    pub name: String,
    /// Upper case, like `GET`.
    pub method: String,
    /// As written, like `/orders/{id}`.
    pub path: String,
    pub tags: Vec<String>,
    /// Lines of the operation, from its method key. In the old file for
    /// removed operations.
    pub start_line: u32,
    pub end_line: u32,
    /// `None` when the diff left it as it was.
    pub change: Option<SymbolChange>,
    #[serde(skip)]
    fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Schema {
    pub name: String,
    pub start_line: u32,
    pub end_line: u32,
    pub change: Option<SymbolChange>,
    #[serde(skip)]
    fingerprint: String,
}

/// A contract in the repo that the diff didn't touch. Changed code can
/// still call or serve it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutsideContract {
    pub path: PathBuf,
    pub contract: Contract,
}

/// Files bigger than this are not read as contracts.
const MAX_CONTRACT_BYTES: usize = 4 * 1024 * 1024;
/// Candidate files read at most per repo, so huge repos stay quick. Likely
/// names go first: see [`likely_contract`].
const MAX_CANDIDATES: usize = 3000;
/// A contract names itself near the top.
const SNIFF_BYTES: usize = 4096;
/// True for paths that sound like a contract, so they are read first.
fn likely_contract(path: &Path) -> bool {
    let path = path.to_string_lossy().to_lowercase();
    ["openapi", "swagger", "api", "spec", "contract"]
        .iter()
        .any(|w| path.contains(w))
}

/// The contracts in the repo as the range leaves it, except the files in
/// `changed`: those are in the diff already.
pub fn find_unchanged(
    repo: &Repository,
    sides: &Sides,
    changed: &HashSet<&Path>,
) -> Vec<OutsideContract> {
    let spec_like = |name: &str| [".yaml", ".yml", ".json"].iter().any(|e| name.ends_with(e));
    let mut candidates = outside::files(repo, sides, changed, spec_like);
    candidates.sort_by_key(|(path, _)| !likely_contract(path));
    candidates.truncate(MAX_CANDIDATES);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() > MAX_CACHED {
        cache.clear();
    }
    candidates
        .into_iter()
        .filter_map(|(path, key)| {
            let contract = cache
                .entry(key)
                .or_insert_with_key(|key| read_contract(repo, key))
                .clone()?;
            Some(OutsideContract { path, contract })
        })
        .collect()
}

/// Candidate files read before, and the contract in each, if any. Saves
/// reading thousands of files again on every load and live update.
static CACHE: LazyLock<Mutex<HashMap<CacheKey, Option<Contract>>>> =
    LazyLock::new(Default::default);
const MAX_CACHED: usize = 50_000;

fn read_contract(repo: &Repository, key: &CacheKey) -> Option<Contract> {
    let bytes = outside::read(repo, key)?;
    if bytes.len() > MAX_CONTRACT_BYTES {
        return None;
    }
    let head = &bytes[..bytes.len().min(SNIFF_BYTES)];
    let named = |word: &[u8]| head.windows(word.len()).any(|w| w == word);
    if !named(b"openapi") && !named(b"swagger") {
        return None;
    }
    parse(std::str::from_utf8(&bytes).ok()?)
}

const METHODS: &[&str] = &[
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];

/// The contract in a file, if it is an OpenAPI or Swagger document in
/// YAML or JSON. JSON is read as YAML, which it nearly always is.
pub fn parse(source: &str) -> Option<Contract> {
    let root = load(source)?;
    if root.get("openapi").is_none() && root.get("swagger").is_none() {
        return None;
    }
    let info = root.get("info");
    let text = |item: Option<&Item>| item.and_then(Item::text).map(String::from);

    let mut base_paths: Vec<String> = root
        .get("servers")
        .map(Item::list)
        .unwrap_or_default()
        .iter()
        .filter_map(|server| server.get("url")?.text())
        .chain(root.get("basePath").and_then(Item::text))
        .map(url_path)
        .filter(|p| !p.is_empty())
        .collect();
    base_paths.dedup();

    let mut operations = Vec::new();
    for (path_key, path_item) in root.get("paths").map(Item::entries).unwrap_or_default() {
        let Some(path) = path_key.text() else {
            continue;
        };
        for (method_key, op) in path_item.entries() {
            let Some(method) = method_key.text().filter(|m| METHODS.contains(m)) else {
                continue;
            };
            let name = match op.get("operationId").and_then(Item::text) {
                Some(id) => camel(id),
                None => made_up_name(path, method),
            };
            operations.push(Operation {
                name,
                method: method.to_uppercase(),
                path: path.to_string(),
                tags: op
                    .get("tags")
                    .map(Item::list)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|t| t.text().map(String::from))
                    .collect(),
                start_line: method_key.line,
                end_line: op.last.max(method_key.line),
                change: None,
                fingerprint: op.fingerprint(),
            });
        }
    }

    let schemas_at = root
        .get("components")
        .and_then(|c| c.get("schemas"))
        .or_else(|| root.get("definitions"));
    let schemas = schemas_at
        .map(Item::entries)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(key, schema)| {
            Some(Schema {
                name: key.text()?.to_string(),
                start_line: key.line,
                end_line: schema.last.max(key.line),
                change: None,
                fingerprint: schema.fingerprint(),
            })
        })
        .collect();

    Some(Contract {
        title: text(info.and_then(|i| i.get("title"))),
        version: text(info.and_then(|i| i.get("version"))),
        base_paths,
        operations,
        schemas,
    })
}

/// The contract as the diff leaves it, with each operation and schema
/// marked added or modified, plus the removed ones from the old version.
/// `None` when neither version is a contract.
pub fn compare(old: Option<Contract>, new: Option<Contract>) -> Option<Contract> {
    let (old, mut new) = match (old, new) {
        (None, None) => return None,
        (Some(old), None) => {
            let mut gone = old;
            gone.operations
                .iter_mut()
                .for_each(|o| o.change = Some(SymbolChange::Removed));
            gone.schemas
                .iter_mut()
                .for_each(|s| s.change = Some(SymbolChange::Removed));
            return Some(gone);
        }
        (old, Some(new)) => (old, new),
    };
    let old_ops: HashMap<(&str, &str), &Operation> = old
        .iter()
        .flat_map(|c| &c.operations)
        .map(|o| ((o.method.as_str(), o.path.as_str()), o))
        .collect();
    let old_schemas: HashMap<&str, &Schema> = old
        .iter()
        .flat_map(|c| &c.schemas)
        .map(|s| (s.name.as_str(), s))
        .collect();
    let change = |before: Option<&str>, now: &str| match before {
        None => Some(SymbolChange::Added),
        Some(before) if before != now => Some(SymbolChange::Modified),
        Some(_) => None,
    };

    for op in &mut new.operations {
        let before = old_ops.get(&(op.method.as_str(), op.path.as_str()));
        op.change = change(before.map(|o| o.fingerprint.as_str()), &op.fingerprint);
    }
    for schema in &mut new.schemas {
        let before = old_schemas.get(schema.name.as_str());
        schema.change = change(before.map(|s| s.fingerprint.as_str()), &schema.fingerprint);
    }
    if let Some(old) = &old {
        let removed_ops: Vec<Operation> = old
            .operations
            .iter()
            .filter(|o| {
                !new.operations
                    .iter()
                    .any(|n| n.method == o.method && n.path == o.path)
            })
            .map(|o| Operation {
                change: Some(SymbolChange::Removed),
                ..o.clone()
            })
            .collect();
        let removed_schemas: Vec<Schema> = old
            .schemas
            .iter()
            .filter(|s| !new.schemas.iter().any(|n| n.name == s.name))
            .map(|s| Schema {
                change: Some(SymbolChange::Removed),
                ..s.clone()
            })
            .collect();
        new.operations.extend(removed_ops);
        new.schemas.extend(removed_schemas);
    }
    Some(new)
}

/// The changed operations and schemas, as the canvas shows changed
/// functions: so a contract opens up like any other file.
pub fn changed_symbols(contract: &Contract) -> Vec<ChangedSymbol> {
    let ops = contract.operations.iter().filter_map(|o| {
        Some(ChangedSymbol {
            name: o.name.clone(),
            kind: "operation".into(),
            change: o.change?,
            start_line: o.start_line,
            end_line: o.end_line,
            used_elsewhere: Vec::new(),
            unused: false,
            signature_changed: false,
            fields: Vec::new(),
        })
    });
    let schemas = contract.schemas.iter().filter_map(|s| {
        Some(ChangedSymbol {
            name: s.name.clone(),
            kind: "schema".into(),
            change: s.change?,
            start_line: s.start_line,
            end_line: s.end_line,
            used_elsewhere: Vec::new(),
            unused: false,
            signature_changed: false,
            fields: Vec::new(),
        })
    });
    ops.chain(schemas).collect()
}

/// The path of a server URL: `https://host/api/` and `/api` both give
/// `/api`. Variables like `{basePath}` stay.
fn url_path(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let path = if url.contains("://") {
        rest.find('/').map_or("", |i| &rest[i..])
    } else {
        rest
    };
    path.trim_end_matches('/').to_string()
}

/// `get-order` and `get_order` to `getOrder`, as code generators do.
fn camel(id: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for c in id.chars() {
        if c.is_alphanumeric() {
            if upper && !out.is_empty() {
                out.extend(c.to_uppercase());
            } else {
                out.push(c);
            }
            upper = false;
        } else {
            upper = true;
        }
    }
    out
}

/// What openapi-generator calls an operation without an `operationId`:
/// the path's words in camel case, then the method, like `ordersIdGet`.
fn made_up_name(path: &str, method: &str) -> String {
    let words: String = path
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(capitalize)
        .collect();
    let mut name = if words.is_empty() {
        "Root".to_string()
    } else {
        words
    };
    name.push_str(&capitalize(method));
    let mut chars = name.chars();
    chars
        .next()
        .map(|c| c.to_lowercase().chain(chars).collect())
        .unwrap_or_default()
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// A YAML value with the lines it covers.
#[derive(Debug, Clone)]
struct Item {
    node: Node,
    /// Where it starts, from 1.
    line: u32,
    /// The last line any value inside it starts on.
    last: u32,
}

#[derive(Debug, Clone)]
enum Node {
    Scalar(String),
    List(Vec<Item>),
    Map(Vec<(Item, Item)>),
    Alias,
}

impl Item {
    fn text(&self) -> Option<&str> {
        match &self.node {
            Node::Scalar(s) => Some(s),
            _ => None,
        }
    }

    fn get(&self, key: &str) -> Option<&Item> {
        match &self.node {
            Node::Map(entries) => entries
                .iter()
                .find(|(k, _)| k.text() == Some(key))
                .map(|(_, v)| v),
            _ => None,
        }
    }

    fn entries(&self) -> Vec<(&Item, &Item)> {
        match &self.node {
            Node::Map(entries) => entries.iter().map(|(k, v)| (k, v)).collect(),
            _ => Vec::new(),
        }
    }

    fn list(&self) -> Vec<&Item> {
        match &self.node {
            Node::List(items) => items.iter().collect(),
            _ => Vec::new(),
        }
    }

    /// The value written out in one form, to tell whether it changed.
    /// Lines and formatting don't count.
    fn fingerprint(&self) -> String {
        match &self.node {
            Node::Scalar(s) => format!("{s:?}"),
            Node::Alias => "*".into(),
            Node::List(items) => {
                let inner: Vec<String> = items.iter().map(Item::fingerprint).collect();
                format!("[{}]", inner.join(","))
            }
            Node::Map(entries) => {
                let inner: Vec<String> = entries
                    .iter()
                    .map(|(k, v)| format!("{}:{}", k.fingerprint(), v.fingerprint()))
                    .collect();
                format!("{{{}}}", inner.join(","))
            }
        }
    }
}

/// Builds [`Item`]s from the parser's events.
#[derive(Default)]
struct Builder {
    stack: Vec<Frame>,
    root: Option<Item>,
}

enum Frame {
    List(Vec<Item>, u32),
    /// Entries so far, a key waiting for its value, and the start line.
    Map(Vec<(Item, Item)>, Option<Item>, u32),
}

impl Builder {
    fn add(&mut self, item: Item) {
        match self.stack.last_mut() {
            None => {
                // Only the first document counts.
                if self.root.is_none() {
                    self.root = Some(item);
                }
            }
            Some(Frame::List(items, _)) => items.push(item),
            Some(Frame::Map(entries, key, _)) => match key.take() {
                None => *key = Some(item),
                Some(k) => entries.push((k, item)),
            },
        }
    }
}

impl MarkedEventReceiver for Builder {
    fn on_event(&mut self, event: Event, mark: Marker) {
        // From 1.
        let line = mark.line() as u32;
        match event {
            Event::Scalar(value, ..) => self.add(Item {
                node: Node::Scalar(value),
                line,
                last: line,
            }),
            Event::Alias(_) => self.add(Item {
                node: Node::Alias,
                line,
                last: line,
            }),
            Event::SequenceStart(..) => self.stack.push(Frame::List(Vec::new(), line)),
            Event::MappingStart(..) => self.stack.push(Frame::Map(Vec::new(), None, line)),
            Event::SequenceEnd => {
                if let Some(Frame::List(items, start)) = self.stack.pop() {
                    let last = items.iter().map(|i| i.last).max().unwrap_or(start);
                    self.add(Item {
                        node: Node::List(items),
                        line: start,
                        last,
                    });
                }
            }
            Event::MappingEnd => {
                if let Some(Frame::Map(entries, _, start)) = self.stack.pop() {
                    let last = entries.iter().map(|(_, v)| v.last).max().unwrap_or(start);
                    self.add(Item {
                        node: Node::Map(entries),
                        line: start,
                        last,
                    });
                }
            }
            _ => {}
        }
    }
}

/// The first YAML document in `source`. `None` when it doesn't parse.
fn load(source: &str) -> Option<Item> {
    let mut builder = Builder::default();
    Parser::new_from_str(source)
        .load(&mut builder, false)
        .ok()?;
    builder.root
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &str = r#"openapi: 3.0.3
info:
  title: Orders
  version: 1.4.0
servers:
  - url: https://core.example.com/api/
paths:
  /orders/{id}:
    get:
      operationId: get-order
      tags: [Orders]
      responses:
        "200":
          description: ok
    put:
      responses:
        "204":
          description: done
components:
  schemas:
    Order:
      type: object
      properties:
        id:
          type: string
"#;

    #[test]
    fn reads_operations_schemas_and_lines() {
        let c = parse(SPEC).unwrap();
        assert_eq!(c.title.as_deref(), Some("Orders"));
        assert_eq!(c.version.as_deref(), Some("1.4.0"));
        assert_eq!(c.base_paths, ["/api"]);
        let ops: Vec<_> = c
            .operations
            .iter()
            .map(|o| (o.name.as_str(), o.method.as_str(), o.start_line, o.end_line))
            .collect();
        assert_eq!(
            ops,
            [("getOrder", "GET", 9, 14), ("ordersIdPut", "PUT", 15, 18)]
        );
        assert_eq!(c.operations[0].tags, ["Orders"]);
        let schemas: Vec<_> = c
            .schemas
            .iter()
            .map(|s| (s.name.as_str(), s.start_line, s.end_line))
            .collect();
        assert_eq!(schemas, [("Order", 21, 25)]);
    }

    #[test]
    fn json_and_swagger_2_work_too() {
        let json = r#"{"swagger": "2.0", "basePath": "/v1",
          "paths": {"/items": {"post": {"operationId": "add_item"}}},
          "definitions": {"Item": {"type": "object"}}}"#;
        let c = parse(json).unwrap();
        assert_eq!(c.base_paths, ["/v1"]);
        assert_eq!(c.operations[0].name, "addItem");
        assert_eq!(c.schemas[0].name, "Item");
    }

    #[test]
    fn other_yaml_is_not_a_contract() {
        assert!(parse("name: build\non: push\n").is_none());
        assert!(parse("not: [valid").is_none());
    }

    #[test]
    fn compares_two_versions() {
        let new = SPEC
            .replace("description: done", "description: changed")
            .replace(
                "    Order:\n",
                "    Status:\n      type: string\n    Order:\n",
            )
            .replace(
                "      operationId: get-order\n",
                "      operationId: get-order\n      deprecated: true\n",
            );
        let old = SPEC.replace(
            "components:",
            "  /health:\n    get:\n      operationId: health\ncomponents:",
        );
        let c = compare(parse(&old), parse(&new)).unwrap();
        let changes: Vec<_> = changed_symbols(&c)
            .into_iter()
            .map(|s| (s.name, s.change))
            .collect();
        assert_eq!(
            changes,
            [
                ("getOrder".to_string(), SymbolChange::Modified),
                ("ordersIdPut".to_string(), SymbolChange::Modified),
                ("health".to_string(), SymbolChange::Removed),
                ("Status".to_string(), SymbolChange::Added),
            ]
        );
    }

    #[test]
    fn an_unchanged_contract_has_no_changes() {
        let c = compare(
            parse(SPEC),
            parse(&SPEC.replace("  title: Orders", "  title:   Orders")),
        )
        .unwrap();
        assert!(changed_symbols(&c).is_empty());
    }
}
