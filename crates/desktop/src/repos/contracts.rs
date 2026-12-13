//! Links code that calls an API to the code that serves it, in any repo
//! on the canvas: frontend → BFF controller → core controller. No GPUI.
//!
//! Contracts are the go-between: a call and a controller link when they
//! fit the same operation in an OpenAPI contract. Without a contract
//! there is no link, so a shared path end alone never links two services.
//!
//! Evidence, strongest first:
//! - A route that fits an operation's path and method, with the
//!   contract's base paths taken into account.
//! - A method named like the operation (generated code uses the
//!   operationId), together with a type from the contract, like the
//!   generated `OrdersApi` or a schema name.
//! - A call to a method named like the operation, alone. Drawn dashed.
//!   A method defined with that name alone doesn't count: frontends wrap
//!   calls in functions named like the operation, and generated servers
//!   always implement the contract's interface, which is a type.
//!
//! A link is confirmed (solid) when the evidence on both ends is strong
//! and only one contract fits.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::graph::{
    CodeNames, Contract, Edge, FileNode, Operation, OutsideEndpoints, Route, RouteRole, Use,
};

/// A file on the canvas, as contract matching sees it.
#[derive(Clone, Debug)]
pub struct ContractFile<'a> {
    /// Canvas path, with its repo key.
    pub path: String,
    pub repo: String,
    pub contract: Option<&'a Contract>,
    pub names: Option<&'a CodeNames>,
    pub routes: &'a [Route],
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Call,
    Serve,
}

#[derive(Clone)]
struct Evidence<'a> {
    /// Index into the specs.
    spec: usize,
    op: &'a Operation,
    role: Role,
    /// Lines in the code file.
    lines: Vec<u32>,
    /// True when the diff touched the route it comes from.
    changed: bool,
    strong: bool,
    /// The piece of code it comes from: a route, or a name.
    source: String,
}

fn segments(path: &str) -> Vec<&str> {
    path.split('/').filter(|s| !s.is_empty()).collect()
}

fn is_param(segment: &str) -> bool {
    segment.starts_with('{')
}

fn fits(a: &[&str], b: &[&str]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(s, t)| is_param(s) || is_param(t) || s == t)
}

/// Whether a route in code is this operation. The path may carry one of
/// the contract's base paths, or not: a server's own context path is
/// often set outside the code. A route behind an unknown base, like
/// `${API_URL}/orders`, may fit the end of the path.
pub fn route_fits(route: &Route, op: &Operation, base_paths: &[String]) -> bool {
    if route.method.as_ref().is_some_and(|m| *m != op.method) {
        return false;
    }
    let r = segments(&route.path);
    let op_segs = segments(&op.path);
    let mut fulls = vec![op_segs.clone()];
    for b in base_paths {
        let mut full = segments(b);
        full.extend(op_segs.iter().copied());
        fulls.push(full);
    }
    for full in &fulls {
        if fits(&r, full) {
            return true;
        }
        if route.open_prefix
            && r.len() < full.len()
            && r.iter().any(|s| !is_param(s))
            && fits(&r, &full[full.len() - r.len()..])
        {
            return true;
        }
    }
    false
}

/// Type names generated from a contract: `OrdersApi`, `OrdersClient`, and
/// its schemas.
fn contract_types(contract: &Contract) -> HashSet<String> {
    let pascal = |s: &str| -> String {
        s.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut chars = w.chars();
                let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
                first.unwrap_or_default() + chars.as_str()
            })
            .collect()
    };
    let mut names = HashSet::new();
    let title = contract.title.clone().unwrap_or_default();
    let bases = contract
        .operations
        .iter()
        .flat_map(|o| o.tags.iter().map(String::as_str))
        .chain([title.as_str()])
        .map(pascal)
        .filter(|b| !b.is_empty());
    for base in bases {
        for suffix in ["Api", "Client", "ApiClient", "Operations"] {
            names.insert(format!("{base}{suffix}"));
        }
    }
    // Short schema names like `Id` or `Error` say little.
    for s in &contract.schemas {
        if s.name.chars().count() >= 5 {
            names.insert(s.name.clone());
        }
    }
    names
}

fn evidence_for<'a>(file: &ContractFile<'a>, specs: &[&ContractFile<'a>]) -> Vec<Evidence<'a>> {
    let mut found = Vec::new();
    let types: HashSet<&str> = file
        .names
        .map(|n| n.types.iter().map(|t| t.name.as_str()).collect())
        .unwrap_or_default();
    for (i, spec) in specs.iter().enumerate() {
        let Some(contract) = spec.contract else {
            continue;
        };
        let typed = contract_types(contract)
            .iter()
            .any(|t| types.contains(t.as_str()));
        for op in &contract.operations {
            for route in file.routes {
                if route_fits(route, op, &contract.base_paths) {
                    let role = match route.role {
                        RouteRole::Endpoint => Role::Serve,
                        RouteRole::Call => Role::Call,
                    };
                    let method = route.method.as_deref().unwrap_or("null");
                    found.push(Evidence {
                        spec: i,
                        op,
                        role,
                        lines: vec![route.line],
                        changed: route.changed,
                        strong: true,
                        source: format!("route {} {method} {}", route.line, route.path),
                    });
                }
            }
            let names = file.names;
            let defined = names.and_then(|n| n.defines.iter().find(|d| d.name == op.name));
            if typed && let Some(d) = defined {
                found.push(Evidence {
                    spec: i,
                    op,
                    role: Role::Serve,
                    lines: d.lines.clone(),
                    changed: false,
                    strong: typed,
                    source: format!("defines {}", op.name),
                });
            }
            if let Some(c) = names.and_then(|n| n.calls.iter().find(|c| c.name == op.name)) {
                found.push(Evidence {
                    spec: i,
                    op,
                    role: Role::Call,
                    lines: c.lines.clone(),
                    changed: false,
                    strong: typed,
                    source: format!("calls {}", op.name),
                });
            }
        }
    }
    found
}

/// The evidence grouped by the piece of code it comes from: one call or
/// method can fit operations in several contracts. In the order found.
fn groups<'a>(found: &[Evidence<'a>]) -> Vec<Vec<Evidence<'a>>> {
    let mut order: Vec<Vec<Evidence<'a>>> = Vec::new();
    let mut at: HashMap<&str, usize> = HashMap::new();
    for e in found {
        match at.get(e.source.as_str()) {
            Some(&i) => order[i].push(e.clone()),
            None => {
                at.insert(e.source.as_str(), order.len());
                order.push(vec![e.clone()]);
            }
        }
    }
    order
}

/// Keeps the contracts a role most likely means, among several that fit.
/// `affinity` holds the contracts the file's repo is known to use, from
/// evidence that fits only one; it settles the rest.
fn narrow<'a>(
    group: &[Evidence<'a>],
    file: &ContractFile,
    specs: &[&ContractFile],
    served_at_home: &HashSet<usize>,
    affinity: Option<&HashSet<usize>>,
) -> Vec<Evidence<'a>> {
    let mut keep: Vec<Evidence<'a>> = group.to_vec();
    if group[0].role == Role::Serve {
        // A service serves its own contract; a contract served in its own
        // repo isn't served from elsewhere too.
        let home: Vec<_> = keep
            .iter()
            .filter(|e| specs[e.spec].repo == file.repo)
            .cloned()
            .collect();
        keep = if !home.is_empty() {
            home
        } else {
            keep.into_iter()
                .filter(|e| !served_at_home.contains(&e.spec))
                .collect()
        };
    } else {
        // A service rarely calls itself.
        let away: Vec<_> = keep
            .iter()
            .filter(|e| specs[e.spec].repo != file.repo)
            .cloned()
            .collect();
        if !away.is_empty() {
            keep = away;
        }
    }
    let strong: Vec<_> = keep.iter().filter(|e| e.strong).cloned().collect();
    if !strong.is_empty() {
        keep = strong;
    }
    if let Some(affinity) = affinity {
        let known: Vec<_> = keep
            .iter()
            .filter(|e| affinity.contains(&e.spec))
            .cloned()
            .collect();
        if !known.is_empty() {
            keep = known;
        }
    }
    let count = keep.iter().map(|e| e.spec).collect::<HashSet<_>>().len();
    // Too many contracts fit: it says nothing.
    if count > 2 {
        return Vec::new();
    }
    for e in &mut keep {
        e.strong = e.strong && count == 1;
    }
    keep
}

/// Code files that call or serve one operation, by path, in the order
/// found.
#[derive(Default)]
struct Ends {
    order: Vec<String>,
    by: HashMap<String, End>,
}

#[derive(Default)]
struct End {
    lines: BTreeSet<u32>,
    changed: bool,
    strong: bool,
}

impl Ends {
    fn add(&mut self, path: &str, e: &Evidence) {
        let end = self.by.entry(path.to_string()).or_insert_with(|| {
            self.order.push(path.to_string());
            End::default()
        });
        end.lines.extend(e.lines.iter().copied());
        end.changed |= e.changed;
        end.strong |= e.strong;
    }

    fn iter(&self) -> impl Iterator<Item = (&String, &End)> {
        self.order.iter().map(|p| (p, &self.by[p]))
    }
}

/// The API links between `files`: from the code that calls an operation
/// to the code that serves it.
pub fn api_edges(files: &[ContractFile]) -> Vec<Edge> {
    let specs: Vec<&ContractFile> = files
        .iter()
        .filter(|f| f.contract.is_some_and(|c| !c.operations.is_empty()))
        .collect();
    if specs.is_empty() {
        return Vec::new();
    }
    let code: Vec<&ContractFile> = files
        .iter()
        .filter(|f| f.contract.is_none() && (f.names.is_some() || !f.routes.is_empty()))
        .collect();

    let all: Vec<(&ContractFile, Vec<Evidence>)> =
        code.iter().map(|f| (*f, evidence_for(f, &specs))).collect();
    // Contracts whose own repo serves them.
    let served_at_home: HashSet<usize> = all
        .iter()
        .flat_map(|(file, found)| {
            found
                .iter()
                .filter(|e| e.role == Role::Serve && specs[e.spec].repo == file.repo)
                .map(|e| e.spec)
        })
        .collect();

    // Contracts each repo uses for sure: some evidence fits only them.
    let mut affinity: HashMap<&str, HashSet<usize>> = HashMap::new();
    for (file, found) in &all {
        for group in groups(found) {
            let kept = narrow(&group, file, &specs, &served_at_home, None);
            let used: HashSet<usize> = kept.iter().map(|e| e.spec).collect();
            if used.len() != 1 {
                continue;
            }
            affinity.entry(file.repo.as_str()).or_default().extend(used);
        }
    }

    // The callers and servers of each operation, by contract and
    // operation, in the order found.
    struct OpEnds<'a> {
        op: &'a Operation,
        calls: Ends,
        serves: Ends,
    }
    let mut ops: Vec<OpEnds> = Vec::new();
    let mut op_at: HashMap<(usize, &str), usize> = HashMap::new();
    for (file, found) in &all {
        let kept: Vec<Evidence> = groups(found)
            .iter()
            .flat_map(|g| {
                narrow(
                    g,
                    file,
                    &specs,
                    &served_at_home,
                    affinity.get(file.repo.as_str()),
                )
            })
            .collect();
        for e in &kept {
            let key = (e.spec, e.op.name.as_str());
            let i = *op_at.entry(key).or_insert_with(|| {
                ops.push(OpEnds {
                    op: e.op,
                    calls: Ends::default(),
                    serves: Ends::default(),
                });
                ops.len() - 1
            });
            let side = match e.role {
                Role::Call => &mut ops[i].calls,
                Role::Serve => &mut ops[i].serves,
            };
            side.add(&file.path, e);
        }
    }

    let mut edges: Vec<Edge> = Vec::new();
    let mut edge_at: HashMap<(String, String), usize> = HashMap::new();
    for OpEnds { op, calls, serves } in &ops {
        for (from, call) in calls.iter() {
            for (to, serve) in serves.iter() {
                if from == to {
                    continue;
                }
                let i = *edge_at
                    .entry((from.clone(), to.clone()))
                    .or_insert_with(|| {
                        edges.push(Edge {
                            from: from.clone(),
                            to: to.clone(),
                            uses: Vec::new(),
                        });
                        edges.len() - 1
                    });
                let edge = &mut edges[i];
                if !edge.uses.iter().any(|u| u.name == op.name) {
                    edge.uses.push(Use {
                        name: op.name.clone(),
                        changed: op.change.is_some() || serve.changed,
                        confirmed: call.strong && serve.strong,
                        lines: call.lines.iter().copied().collect(),
                        called: true,
                        defined_at: serve.lines.first().copied(),
                        operation: Some(format!("{} {}", op.method, op.path)),
                    });
                }
            }
        }
    }
    edges
}

/// Changed files as contract matching sees them.
pub fn contract_files<'a>(
    files: &'a [std::sync::Arc<FileNode>],
    repo_of: impl Fn(&str) -> String,
) -> Vec<ContractFile<'a>> {
    files
        .iter()
        .map(|f| ContractFile {
            path: f.path().to_string(),
            repo: repo_of(f.path()),
            contract: f.contract.as_ref(),
            names: f.names.as_ref(),
            routes: &f.routes,
        })
        .collect()
}

/// Controllers the diff didn't touch: they can only serve.
pub fn endpoint_files<'a>(
    endpoints: &'a [OutsideEndpoints],
    repo_of: impl Fn(&str) -> String,
) -> Vec<ContractFile<'a>> {
    endpoints
        .iter()
        .map(|e| ContractFile {
            path: e.path.clone(),
            repo: repo_of(&e.path),
            contract: None,
            names: None,
            routes: &e.routes,
        })
        .collect()
}

/// Adds `extra` edges to `edges`, joining the uses of ones between the
/// same files.
pub fn merge_edges(edges: &mut Vec<Edge>, extra: Vec<Edge>) {
    for e in extra {
        match edges.iter_mut().find(|o| o.from == e.from && o.to == e.to) {
            Some(same) => same.uses.extend(e.uses),
            None => edges.push(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{NameAt, Schema};

    fn op(name: &str, method: &str, path: &str, line: u32) -> Operation {
        Operation {
            name: name.into(),
            method: method.into(),
            path: path.into(),
            tags: vec!["Orders".into()],
            start_line: line,
            end_line: line + 3,
            change: None,
        }
    }

    fn contract(operations: Vec<Operation>, base_paths: &[&str], schemas: &[&str]) -> Contract {
        Contract {
            title: None,
            version: None,
            base_paths: base_paths.iter().map(|s| s.to_string()).collect(),
            operations,
            schemas: schemas
                .iter()
                .enumerate()
                .map(|(i, name)| Schema {
                    name: name.to_string(),
                    start_line: 100 + i as u32,
                    end_line: 101 + i as u32,
                    change: None,
                })
                .collect(),
        }
    }

    type Pairs<'a> = &'a [(&'a str, u32)];

    fn names(defines: Pairs, calls: Pairs, types: Pairs) -> CodeNames {
        let at = |list: Pairs| {
            list.iter()
                .map(|(name, line)| NameAt {
                    name: name.to_string(),
                    lines: vec![*line],
                })
                .collect()
        };
        CodeNames {
            defines: at(defines),
            calls: at(calls),
            types: at(types),
            defines_types: Vec::new(),
            call_spans: Vec::new(),
        }
    }

    fn call(method: Option<&str>, path: &str, line: u32, open_prefix: bool) -> Route {
        Route {
            role: RouteRole::Call,
            method: method.map(String::from),
            path: path.into(),
            open_prefix,
            line,
            changed: false,
        }
    }

    fn serves(method: &str, path: &str, line: u32) -> Route {
        Route {
            role: RouteRole::Endpoint,
            ..call(Some(method), path, line, false)
        }
    }

    /// A file as the tests write it: owned parts, borrowed by `files`.
    struct Owned {
        path: &'static str,
        contract: Option<Contract>,
        names: Option<CodeNames>,
        routes: Vec<Route>,
    }

    fn file(path: &'static str) -> Owned {
        Owned {
            path,
            contract: None,
            names: None,
            routes: Vec::new(),
        }
    }

    fn files(owned: &[Owned]) -> Vec<ContractFile<'_>> {
        owned
            .iter()
            .map(|o| ContractFile {
                path: o.path.into(),
                repo: o.path.split('/').next().unwrap_or("").into(),
                contract: o.contract.as_ref(),
                names: o.names.as_ref(),
                routes: &o.routes,
            })
            .collect()
    }

    fn summary(owned: &[Owned]) -> Vec<String> {
        api_edges(&files(owned))
            .iter()
            .map(|e| {
                let uses: Vec<String> = e
                    .uses
                    .iter()
                    .map(|u| format!("{}{}", u.name, if u.confirmed { "" } else { " (weak)" }))
                    .collect();
                format!("{} -> {}: {}", e.from, e.to, uses.join(", "))
            })
            .collect()
    }

    #[test]
    fn routes_fit_operations_with_or_without_a_base_path() {
        let get = op("getOrder", "GET", "/orders/{id}", 5);
        let api = ["/api".to_string()];
        assert!(route_fits(
            &call(Some("GET"), "/api/orders/{}", 1, false),
            &get,
            &api
        ));
        assert!(route_fits(
            &call(Some("GET"), "/orders/{orderId}", 1, false),
            &get,
            &api
        ));
        assert!(route_fits(&call(None, "/orders/{id}", 1, false), &get, &[]));
        let v1 = ["/v1/api".to_string()];
        assert!(route_fits(
            &call(Some("GET"), "/orders/{id}", 1, true),
            &get,
            &v1
        ));
        assert!(!route_fits(
            &call(Some("PUT"), "/orders/{id}", 1, false),
            &get,
            &[]
        ));
        assert!(!route_fits(
            &call(Some("GET"), "/bff/api/orders/{id}", 1, false),
            &get,
            &api
        ));
        assert!(!route_fits(
            &call(Some("GET"), "/items/{id}", 1, false),
            &get,
            &[]
        ));
    }

    /// A frontend, a BFF with its own contract, a contracts repo, and core.
    fn setup() -> Vec<Owned> {
        vec![
            Owned {
                routes: vec![
                    call(Some("GET"), "/orders/{id}", 3, false),
                    call(Some("PUT"), "/orders/{id}/status", 7, false),
                    call(Some("GET"), "/me", 9, false),
                ],
                ..file("frontend/src/orders.ts")
            },
            Owned {
                contract: Some(contract(
                    vec![
                        op("getOrder", "GET", "/orders/{id}", 10),
                        op("setOrderStatus", "PUT", "/orders/{id}/status", 20),
                        op("me", "GET", "/me", 30),
                    ],
                    &["/api"],
                    &[],
                )),
                ..file("bff/api/bff-api.yaml")
            },
            Owned {
                names: Some(names(
                    &[("getOrder", 8), ("setOrderStatus", 12)],
                    &[("getOrder", 9), ("setStatus", 13)],
                    &[("OrdersApi", 3)],
                )),
                ..file("bff/src/OrderController.kt")
            },
            Owned {
                contract: Some(contract(
                    vec![
                        op("getOrder", "GET", "/orders/{id}", 10),
                        op("setStatus", "PUT", "/orders/{id}/status", 20),
                    ],
                    &[],
                    &["OrderStatus"],
                )),
                ..file("contracts/orders/orders.yaml")
            },
            Owned {
                names: Some(names(
                    &[("getOrder", 6), ("setStatus", 9)],
                    &[],
                    &[("OrdersApi", 2), ("OrderStatus", 9)],
                )),
                ..file("core/src/OrderResource.kt")
            },
        ]
    }

    #[test]
    fn a_frontend_a_bff_a_contracts_repo_and_a_core_service_link_up() {
        assert_eq!(
            summary(&setup()),
            [
                // /orders/{id} is in both contracts, but the frontend also
                // calls /me, which only the BFF contract has: so it calls
                // the BFF, which serves its own contract. Nothing serves
                // /me, so it links nowhere.
                "frontend/src/orders.ts -> bff/src/OrderController.kt: getOrder, setOrderStatus",
                // The BFF calls core's contract, not itself, and core
                // serves it.
                "bff/src/OrderController.kt -> core/src/OrderResource.kt: getOrder, setStatus",
            ]
        );
    }

    #[test]
    fn without_anything_to_tell_two_contracts_apart_both_links_are_weak() {
        let mut owned = setup();
        owned[0].routes.retain(|r| r.path != "/me");
        let from_frontend: Vec<String> = summary(&owned)
            .into_iter()
            .filter(|s| s.starts_with("frontend"))
            .collect();
        assert_eq!(
            from_frontend,
            [
                "frontend/src/orders.ts -> bff/src/OrderController.kt: getOrder (weak), setOrderStatus (weak)",
                "frontend/src/orders.ts -> core/src/OrderResource.kt: getOrder (weak), setStatus (weak)",
            ]
        );
    }

    #[test]
    fn a_call_by_name_alone_is_a_weak_link_and_a_definition_by_name_alone_is_none() {
        let owned = vec![
            Owned {
                contract: Some(contract(
                    vec![op("archiveOrder", "POST", "/orders/{id}/archive", 4)],
                    &[],
                    &[],
                )),
                ..file("contracts/a.yaml")
            },
            // A frontend wrapper named like the operation doesn't serve it.
            Owned {
                names: Some(names(&[("archiveOrder", 3)], &[], &[])),
                ..file("web/src/archive.ts")
            },
            Owned {
                names: Some(names(&[], &[("archiveOrder", 7)], &[])),
                ..file("bff/src/Jobs.kt")
            },
            Owned {
                routes: vec![serves("POST", "/orders/{id}/archive", 5)],
                ..file("core/src/Archive.kt")
            },
        ];
        assert_eq!(
            summary(&owned),
            ["bff/src/Jobs.kt -> core/src/Archive.kt: archiveOrder (weak)"]
        );
    }

    #[test]
    fn a_call_links_to_the_endpoint_that_serves_it_with_the_line_it_is_served_on() {
        let owned = vec![
            Owned {
                contract: Some(contract(
                    vec![op("getOrder", "GET", "/orders/{id}", 4)],
                    &["/api"],
                    &[],
                )),
                ..file("contracts/orders.yaml")
            },
            Owned {
                routes: vec![call(Some("GET"), "/api/orders/{}", 3, false)],
                ..file("web/src/orders.ts")
            },
            Owned {
                routes: vec![serves("GET", "/orders/{id}", 12)],
                ..file("core/src/Orders.kt")
            },
        ];
        let edges = api_edges(&files(&owned));
        let edge = &edges[0];
        assert_eq!(edge.from, "web/src/orders.ts");
        assert_eq!(edge.to, "core/src/Orders.kt");
        assert_eq!(edge.uses[0].lines, [3]);
        assert_eq!(edge.uses[0].defined_at, Some(12));
        assert_eq!(edge.uses[0].operation.as_deref(), Some("GET /orders/{id}"));
        assert!(edge.uses[0].confirmed);
    }

    #[test]
    fn without_a_contract_a_call_and_an_endpoint_on_the_same_path_dont_link() {
        let owned = vec![
            Owned {
                routes: vec![call(Some("GET"), "/orders/{id}", 3, false)],
                ..file("web/src/orders.ts")
            },
            Owned {
                routes: vec![serves("GET", "/orders/{id}", 12)],
                ..file("core/src/Orders.kt")
            },
        ];
        assert!(summary(&owned).is_empty());
    }
}
