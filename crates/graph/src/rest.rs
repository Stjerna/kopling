//! Finds REST endpoints and the calls made to them, so links can cross
//! services: a frontend `fetch` to a BFF controller, a BFF client to core.
//!
//! Text patterns, not Tree-sitter: the shapes are few and look the same in
//! every language that uses them. Comments and string contents are masked
//! first, so a pattern never matches inside them.
//!
//! Covered: Micronaut controllers and declarative clients, Micronaut's
//! `HttpRequest` and `retrieve`, and `fetch`, axios and `.get(...)`-style
//! clients in JavaScript and TypeScript.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use git2::Repository;
use kopling_git::Sides;
use kopling_syntax::Language;
use regex::Regex;
use serde::Serialize;

use crate::outside::{self, CacheKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteRole {
    /// The code serves this route.
    Endpoint,
    /// The code calls this route.
    Call,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Route {
    pub role: RouteRole,
    /// Upper case, like `GET`. `None` when the code doesn't say.
    pub method: Option<String>,
    /// Without host or query. Parameters read `{name}`, or `{}` when the
    /// name is unknown. `/` alone for the root.
    pub path: String,
    /// True when an unknown base, like a config value, comes before `path`.
    pub open_prefix: bool,
    /// Line of the route, from 1.
    pub line: u32,
    /// True when the diff touched that line. Set by the graph builder.
    pub changed: bool,
}

/// A file the diff didn't touch that serves endpoints. Changed code in
/// any repo may call them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutsideEndpoints {
    pub path: PathBuf,
    /// Only endpoints, never calls.
    pub routes: Vec<Route>,
}

/// Files read at most per repo when looking for controllers.
const MAX_ENDPOINT_FILES: usize = 20_000;
/// Files bigger than this are not read for controllers.
const MAX_ENDPOINT_BYTES: usize = 1024 * 1024;

/// Files read before, and the endpoints in each. Saves reading thousands
/// of files again on every load and live update.
static ENDPOINT_CACHE: LazyLock<Mutex<HashMap<CacheKey, Vec<Route>>>> =
    LazyLock::new(Default::default);
const MAX_CACHED: usize = 50_000;

/// The controllers in the repo as the range leaves it, except the files in
/// `changed`: their routes are in the graph already.
pub fn find_endpoints(
    repo: &Repository,
    sides: &Sides,
    changed: &HashSet<&Path>,
) -> Vec<OutsideEndpoints> {
    let jvm = |name: &str| name.ends_with(".kt") || name.ends_with(".java");
    let mut candidates = outside::files(repo, sides, changed, jvm);
    candidates.truncate(MAX_ENDPOINT_FILES);
    let mut cache = ENDPOINT_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() > MAX_CACHED {
        cache.clear();
    }
    candidates
        .into_iter()
        .filter_map(|(path, key)| {
            let language = Language::from_path(&path)?;
            let routes = cache
                .entry(key)
                .or_insert_with_key(|key| {
                    let Some(bytes) = outside::read(repo, key) else {
                        return Vec::new();
                    };
                    let controller = |b: &[u8]| b.windows(11).any(|w| w == b"@Controller");
                    if bytes.len() > MAX_ENDPOINT_BYTES || !controller(&bytes) {
                        return Vec::new();
                    }
                    let source = String::from_utf8_lossy(&bytes);
                    routes(language, &source)
                        .into_iter()
                        .filter(|r| r.role == RouteRole::Endpoint)
                        .collect()
                })
                .clone();
            (!routes.is_empty()).then_some(OutsideEndpoints { path, routes })
        })
        .collect()
}

/// The routes in a file, in file order. Empty for languages with no
/// patterns.
pub fn routes(language: Language, source: &str) -> Vec<Route> {
    let mut found = match language {
        Language::Java | Language::Kotlin => {
            let lexed = lex(source, Syntax::Jvm(language == Language::Kotlin));
            let mut found = micronaut_routes(&lexed);
            found.extend(jvm_calls(&lexed));
            found
        }
        Language::JavaScript | Language::TypeScript | Language::Tsx => {
            js_calls(&lex(source, Syntax::Js))
        }
        _ => Vec::new(),
    };
    found.sort_by_key(|f| f.at);
    let lines = LineIndex::new(source);
    let mut routes: Vec<Route> = found
        .into_iter()
        .map(|f| Route {
            role: f.role,
            method: f.method,
            path: f.path.render(),
            open_prefix: f.path.open,
            line: lines.line(f.at),
            changed: false,
        })
        .collect();
    routes.dedup();
    routes
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Syntax {
    /// Java, or Kotlin when true: `"$x"` and `"${x}"` are parameters.
    Jvm(bool),
    /// JavaScript and TypeScript: template strings.
    Js,
}

/// A piece of a string literal: plain text, or an interpolated value.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Text(String),
    /// The value's name, like `id` for `${order.id}`. Empty when unclear.
    Param(String),
}

#[derive(Debug)]
struct Literal {
    /// Byte offset of the opening quote.
    start: usize,
    /// Byte offset just past the closing quote.
    end: usize,
    pieces: Vec<Piece>,
}

struct Lexed {
    /// The source with comments and string contents replaced by spaces.
    /// Quotes stay, so a literal can be found by its opening quote.
    code: String,
    /// In source order.
    literals: Vec<Literal>,
}

impl Lexed {
    /// The literal starting at the first non-space at or after `pos`.
    fn literal_at(&self, pos: usize) -> Option<&Literal> {
        let rest = self.code.get(pos..)?;
        let start = pos + (rest.len() - rest.trim_start().len());
        self.literals
            .binary_search_by_key(&start, |l| l.start)
            .ok()
            .map(|i| &self.literals[i])
    }

    /// The bracket that closes the one at `open`, if any.
    fn closing(&self, open: usize) -> Option<usize> {
        let bytes = self.code.as_bytes();
        let (o, c) = match bytes.get(open)? {
            b'(' => (b'(', b')'),
            b'{' => (b'{', b'}'),
            b'[' => (b'[', b']'),
            _ => return None,
        };
        let mut depth = 0usize;
        for (i, &b) in bytes.iter().enumerate().skip(open) {
            if b == o {
                depth += 1;
            } else if b == c {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
        None
    }

    /// The first `,` in `from..to` outside any brackets.
    fn top_level_comma(&self, from: usize, to: usize) -> Option<usize> {
        let mut depth = 0i32;
        for (i, b) in self.code.bytes().enumerate().take(to).skip(from) {
            match b {
                b'(' | b'{' | b'[' => depth += 1,
                b')' | b'}' | b']' => depth -= 1,
                b',' if depth == 0 => return Some(i),
                _ => {}
            }
        }
        None
    }

    /// The first non-space at or after `pos`, and its offset.
    fn next_char(&self, pos: usize) -> Option<(usize, u8)> {
        let bytes = self.code.as_bytes();
        (pos..bytes.len())
            .find(|&i| !bytes[i].is_ascii_whitespace())
            .map(|i| (i, bytes[i]))
    }
}

fn lex(source: &str, syntax: Syntax) -> Lexed {
    let src = source.as_bytes();
    let mut code = src.to_vec();
    let mut literals = Vec::new();
    // Spaces keep every offset and line where it was.
    let blank = |code: &mut Vec<u8>, from: usize, to: usize| {
        for b in &mut code[from..to.min(src.len())] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
    };
    let find = |from: usize, needle: &[u8]| {
        src.get(from..)
            .and_then(|rest| rest.windows(needle.len()).position(|w| w == needle))
            .map(|p| from + p)
    };

    let mut i = 0;
    while i < src.len() {
        let next = src.get(i + 1).copied();
        match src[i] {
            b'/' if next == Some(b'/') => {
                let end = find(i, b"\n").unwrap_or(src.len());
                blank(&mut code, i, end);
                i = end;
            }
            b'/' if next == Some(b'*') => {
                let end = find(i + 2, b"*/").map_or(src.len(), |e| e + 2);
                blank(&mut code, i, end);
                i = end;
            }
            b'"' if src[i..].starts_with(b"\"\"\"") && matches!(syntax, Syntax::Jvm(_)) => {
                let close = find(i + 3, b"\"\"\"").unwrap_or(src.len());
                let kotlin = syntax == Syntax::Jvm(true);
                let body = &source[i + 3..close];
                literals.push(Literal {
                    start: i,
                    end: (close + 3).min(src.len()),
                    pieces: pieces(body, kotlin, kotlin),
                });
                blank(&mut code, i + 3, close);
                i = close + 3;
            }
            q @ (b'"' | b'\'' | b'`') => {
                if q == b'`' && syntax != Syntax::Js {
                    i += 1;
                    continue;
                }
                let interpolates = match syntax {
                    Syntax::Js => q == b'`',
                    Syntax::Jvm(kotlin) => kotlin && q == b'"',
                };
                let close = string_end(src, i, q, interpolates);
                let body = &source[i + 1..close.min(src.len())];
                literals.push(Literal {
                    start: i,
                    end: (close + 1).min(src.len()),
                    pieces: pieces(body, interpolates, syntax == Syntax::Jvm(true)),
                });
                blank(&mut code, i + 1, close);
                i = close + 1;
            }
            _ => i += 1,
        }
    }
    Lexed {
        // Only ASCII bytes were swapped, and whole characters at that.
        code: String::from_utf8(code).unwrap_or_default(),
        literals,
    }
}

/// Offset of the quote that closes the string opened at `open`.
fn string_end(src: &[u8], open: usize, quote: u8, interpolates: bool) -> usize {
    let mut i = open + 1;
    while i < src.len() {
        match src[i] {
            b'\\' => i += 2,
            b if b == quote => return i,
            // Plain strings end at the line; template strings don't.
            b'\n' if quote != b'`' => return i,
            b'$' if interpolates && src.get(i + 1) == Some(&b'{') => {
                i = brace_end(src, i + 1).map_or(src.len(), |e| e + 1);
            }
            _ => i += 1,
        }
    }
    src.len()
}

/// Offset of the `}` closing the `{` at `open`.
fn brace_end(src: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &b) in src.iter().enumerate().skip(open) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Splits a string's contents into text and `${...}` values, plus Kotlin's
/// `$name` when `dollar_names` is set.
fn pieces(body: &str, interpolates: bool, dollar_names: bool) -> Vec<Piece> {
    let b = body.as_bytes();
    let mut out = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    let flush = |text: &mut String, out: &mut Vec<Piece>| {
        if !text.is_empty() {
            out.push(Piece::Text(std::mem::take(text)));
        }
    };
    while i < b.len() {
        if b[i] == b'\\' {
            // Keep the escaped character: paths rarely have escapes.
            if let Some(c) = body[i + 1..].chars().next() {
                text.push(c);
                i += 1 + c.len_utf8();
            } else {
                i += 1;
            }
            continue;
        }
        if interpolates && b[i] == b'$' && b.get(i + 1) == Some(&b'{') {
            let end = brace_end(b, i + 1).unwrap_or(b.len());
            flush(&mut text, &mut out);
            out.push(Piece::Param(param_name(&body[i + 2..end.min(b.len())])));
            i = end + 1;
            continue;
        }
        if dollar_names
            && b[i] == b'$'
            && b.get(i + 1)
                .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
        {
            let end = (i + 1..b.len())
                .find(|&j| !(b[j].is_ascii_alphanumeric() || b[j] == b'_'))
                .unwrap_or(b.len());
            flush(&mut text, &mut out);
            out.push(Piece::Param(body[i + 1..end].to_string()));
            i = end;
            continue;
        }
        let c = body[i..].chars().next().unwrap_or(' ');
        text.push(c);
        i += c.len_utf8();
    }
    flush(&mut text, &mut out);
    out
}

/// The name an interpolated expression stands for: `id` for `order.id`.
/// Empty for calls and anything else unclear.
fn param_name(expr: &str) -> String {
    expr.trim()
        .rsplit(|c: char| !(c.is_alphanumeric() || c == '_'))
        .next()
        .unwrap_or("")
        .to_string()
}

/// A route path cut into segments. Parameter segments read `{name}`.
#[derive(Debug, Clone, Default, PartialEq)]
struct RoutePath {
    segments: Vec<String>,
    /// An unknown base comes first, like `${baseUrl}` or `${api.prefix}`.
    open: bool,
}

impl RoutePath {
    fn render(&self) -> String {
        format!("/{}", self.segments.join("/"))
    }

    fn join(&self, more: &RoutePath) -> RoutePath {
        RoutePath {
            segments: self
                .segments
                .iter()
                .chain(&more.segments)
                .cloned()
                .collect(),
            open: self.open || more.open,
        }
    }
}

static QUERY_TEMPLATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{[?&][^}]*\}").expect("a valid regex"));
static PARAM_SEGMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\{[+/]?([A-Za-z_][A-Za-z0-9_.]*)?(:[^}]*)?\}$").expect("a valid regex")
});

/// Turns a literal's pieces into a path: no host, no query, parameters
/// marked. `trailing` adds a parameter at the end, for `"/orders/" + id`.
fn route_path(pieces: &[Piece], trailing: bool) -> RoutePath {
    let mut pieces = pieces;
    let mut open = false;
    if let Some(Piece::Param(_)) = pieces.first() {
        open = true;
        pieces = &pieces[1..];
    }
    let mut text: String = pieces
        .iter()
        .map(|p| match p {
            Piece::Text(t) => t.clone(),
            Piece::Param(name) => format!("{{{name}}}"),
        })
        .collect();
    if trailing {
        text.push_str("{}");
    }
    for scheme in ["http://", "https://"] {
        if let Some(rest) = text.strip_prefix(scheme) {
            text = rest
                .find('/')
                .map_or(String::new(), |i| rest[i..].to_string());
        }
    }
    // A config placeholder, like Micronaut's `${api.prefix}/orders`.
    if text.starts_with("${") {
        open = true;
        text = text
            .find('}')
            .map_or(String::new(), |i| text[i + 1..].to_string());
    }
    let text = QUERY_TEMPLATE.replace_all(&text, "");
    let text = text.split(['?', '#']).next().unwrap_or("");
    let segments = text
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| {
            if let Some(name) = s.strip_prefix(':') {
                format!("{{{name}}}")
            } else if let Some(caps) = PARAM_SEGMENT.captures(s) {
                let name = caps.get(1).map_or("", |m| m.as_str());
                format!("{{{}}}", name.rsplit('.').next().unwrap_or(""))
            } else if s.contains('{') || s.starts_with('*') {
                "{}".to_string()
            } else {
                s.to_string()
            }
        })
        .collect();
    RoutePath { segments, open }
}

/// True for strings that read like a URL path, not just any text.
fn path_like(pieces: &[Piece]) -> bool {
    let starts_path = |t: &str| {
        (t.starts_with('/') && !t.starts_with("//"))
            || t.starts_with("http://")
            || t.starts_with("https://")
    };
    match pieces {
        [Piece::Text(t), ..] => starts_path(t),
        [Piece::Param(_), Piece::Text(t), ..] => t.starts_with('/'),
        _ => false,
    }
}

/// A route found at byte offset `at`.
struct Found {
    role: RouteRole,
    method: Option<String>,
    path: RoutePath,
    at: usize,
}

static CLASS_ANNOTATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"@(Controller|Client)\b").expect("a valid regex"));
static METHOD_ANNOTATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"@(Get|Post|Put|Delete|Patch|Head|Options)\b").expect("a valid regex")
});

/// A class body under `@Controller` or `@Client`, and the path it adds.
struct Scope {
    open: usize,
    close: usize,
    role: RouteRole,
    prefix: RoutePath,
}

/// Arguments of an annotation at `end`, if it has parentheses: the
/// offsets of `(` and `)`.
fn annotation_args(lexed: &Lexed, end: usize) -> Option<(usize, usize)> {
    let (open, c) = lexed.next_char(end)?;
    if c != b'(' {
        return None;
    }
    Some((open, lexed.closing(open)?))
}

/// The string given for one of `keys` in annotation arguments, or the
/// first argument when it is a string and `positional` is set.
fn annotation_value<'l>(
    lexed: &'l Lexed,
    (open, close): (usize, usize),
    keys: &[&str],
    positional: bool,
) -> Option<&'l Literal> {
    if positional
        && let Some(lit) = lexed.literal_at(open + 1)
        && lit.start < close
    {
        return Some(lit);
    }
    let args = &lexed.code[open + 1..close];
    for key in keys {
        let re = Regex::new(&format!(r"\b{key}\s*=")).ok()?;
        if let Some(m) = re.find(args)
            && let Some(lit) = lexed.literal_at(open + 1 + m.end())
            && lit.start < close
        {
            return Some(lit);
        }
    }
    None
}

/// Micronaut: `@Controller("/orders")` classes serve the routes of their
/// `@Get("/{id}")` methods; `@Client` interfaces call them.
fn micronaut_routes(lexed: &Lexed) -> Vec<Found> {
    let mut scopes = Vec::new();
    for m in CLASS_ANNOTATION.captures_iter(&lexed.code) {
        let whole = m.get(0).expect("group 0 is the whole match");
        let args = annotation_args(lexed, whole.end());
        let (role, prefix) = if &m[1] == "Controller" {
            let value = args.and_then(|a| annotation_value(lexed, a, &["value"], true));
            (
                RouteRole::Endpoint,
                value.map(|l| route_path(&l.pieces, false)),
            )
        } else {
            // `@Client("core")` names a service; only URLs and paths say
            // where the calls go.
            let value = args
                .and_then(|a| annotation_value(lexed, a, &["path"], false))
                .or_else(|| args.and_then(|a| annotation_value(lexed, a, &["value", "id"], true)))
                .filter(|l| {
                    path_like(&l.pieces)
                        || matches!(l.pieces.first(), Some(Piece::Text(t)) if t.starts_with("${"))
                });
            (RouteRole::Call, value.map(|l| route_path(&l.pieces, false)))
        };
        let from = args.map_or(whole.end(), |(_, close)| close + 1);
        let Some(open) = lexed.code[from..].find('{').map(|i| from + i) else {
            continue;
        };
        let Some(close) = lexed.closing(open) else {
            continue;
        };
        scopes.push(Scope {
            open,
            close,
            role,
            prefix: prefix.unwrap_or_default(),
        });
    }

    let mut found = Vec::new();
    for m in METHOD_ANNOTATION.captures_iter(&lexed.code) {
        let whole = m.get(0).expect("group 0 is the whole match");
        let Some(scope) = scopes
            .iter()
            .filter(|s| s.open < whole.start() && whole.start() < s.close)
            .min_by_key(|s| s.close - s.open)
        else {
            continue;
        };
        let value = annotation_args(lexed, whole.end())
            .and_then(|a| annotation_value(lexed, a, &["value", "uri"], true));
        let path = value
            .map(|l| route_path(&l.pieces, false))
            .unwrap_or_default();
        found.push(Found {
            role: scope.role,
            method: Some(m[1].to_uppercase()),
            path: scope.prefix.join(&path),
            at: whole.start(),
        });
    }
    found
}

static HTTP_REQUEST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\bHttpRequest\s*\.\s*(GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS)\s*(?:<[^()]*>)?\s*\(",
    )
    .expect("a valid regex")
});
static RETRIEVE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\.(?:retrieve|exchange)\s*(?:<[^()]*>)?\s*\(").expect("a valid regex")
});

/// Micronaut's low-level client: `HttpRequest.GET("/orders/$id")` and
/// `client.retrieve("/orders")`.
fn jvm_calls(lexed: &Lexed) -> Vec<Found> {
    let mut found = Vec::new();
    let mut push = |method: &str, call_end: usize| {
        if let Some(lit) = lexed.literal_at(call_end)
            && path_like(&lit.pieces)
        {
            found.push(Found {
                role: RouteRole::Call,
                method: Some(method.to_string()),
                path: route_path(&lit.pieces, concatenated(lexed, lit)),
                at: lit.start,
            });
        }
    };
    for m in HTTP_REQUEST.captures_iter(&lexed.code) {
        push(&m[1], m.get(0).expect("group 0 is the whole match").end());
    }
    for m in RETRIEVE.find_iter(&lexed.code) {
        push("GET", m.end());
    }
    found
}

/// True when the literal is followed by `+`, as in `"/orders/" + id`.
fn concatenated(lexed: &Lexed, lit: &Literal) -> bool {
    let ends_slash = matches!(lit.pieces.last(), Some(Piece::Text(t)) if t.ends_with('/'));
    ends_slash && lexed.next_char(lit.end).is_some_and(|(_, c)| c == b'+')
}

static FETCH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:fetch|axios)\s*\(").expect("a valid regex"));
static METHOD_CALL: LazyLock<Regex> = LazyLock::new(|| {
    // Upper case too, for openapi-fetch: `client.GET("/orders/{id}")`.
    Regex::new(r"\.(get|post|put|delete|patch|head|options|GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS)\s*(?:<[^()]*>)?\s*\(").expect("a valid regex")
});
static METHOD_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bmethod\s*:").expect("a valid regex"));
static URL_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\burl\s*:").expect("a valid regex"));

/// `fetch(url, { method })`, `axios(url)`, `axios({ url, method })`, and
/// `client.get(url)` for axios, Angular and the like.
fn js_calls(lexed: &Lexed) -> Vec<Found> {
    let mut found = Vec::new();
    for m in METHOD_CALL.captures_iter(&lexed.code) {
        let end = m.get(0).expect("group 0 is the whole match").end();
        if let Some(lit) = lexed.literal_at(end)
            && path_like(&lit.pieces)
        {
            found.push(Found {
                role: RouteRole::Call,
                method: Some(m[1].to_uppercase()),
                path: route_path(&lit.pieces, concatenated(lexed, lit)),
                at: lit.start,
            });
        }
    }
    for m in FETCH.find_iter(&lexed.code) {
        let open = m.end() - 1;
        let Some(close) = lexed.closing(open) else {
            continue;
        };
        let in_args = |lit: &&Literal| lit.start < close;
        // `axios({ url, method })`: everything in one object.
        let (lit, options) = match lexed.next_char(open + 1) {
            Some((brace, b'{')) => {
                let url = URL_KEY
                    .find(&lexed.code[brace..close])
                    .and_then(|k| lexed.literal_at(brace + k.end()));
                (url, Some(brace))
            }
            _ => {
                let lit = lexed.literal_at(open + 1);
                let options = lexed
                    .top_level_comma(open + 1, close)
                    .and_then(|comma| lexed.next_char(comma + 1))
                    .map(|(i, c)| if c == b'{' { Some(i) } else { None });
                match options {
                    // A second argument we can't read: the method is unknown.
                    Some(None) => (lit, None),
                    Some(Some(brace)) => (lit, Some(brace)),
                    None => (lit, Some(close)),
                }
            }
        };
        let Some(lit) = lit.filter(in_args).filter(|l| path_like(&l.pieces)) else {
            continue;
        };
        let method = match options {
            None => None,
            Some(from) => match METHOD_KEY.find(&lexed.code[from..close]) {
                Some(k) => lexed
                    .literal_at(from + k.end())
                    .filter(in_args)
                    .and_then(|l| match l.pieces.as_slice() {
                        [Piece::Text(t)] => Some(t.to_uppercase()),
                        _ => None,
                    }),
                // No method given: fetch and axios default to GET.
                None => Some("GET".to_string()),
            },
        };
        found.push(Found {
            role: RouteRole::Call,
            method,
            path: route_path(&lit.pieces, concatenated(lexed, lit)),
            at: lit.start,
        });
    }
    found
}

/// Byte offsets to line numbers.
struct LineIndex(Vec<usize>);

impl LineIndex {
    fn new(source: &str) -> Self {
        let starts = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Self(starts)
    }

    /// From 1.
    fn line(&self, offset: usize) -> u32 {
        self.0.partition_point(|&start| start <= offset) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(language: Language, source: &str) -> Vec<String> {
        routes(language, source)
            .into_iter()
            .map(|r| {
                let role = match r.role {
                    RouteRole::Endpoint => "serves",
                    RouteRole::Call => "calls",
                };
                let method = r.method.as_deref().unwrap_or("?");
                let open = if r.open_prefix { "…" } else { "" };
                format!("{}: {role} {method} {open}{}", r.line, r.path)
            })
            .collect()
    }

    #[test]
    fn micronaut_kotlin_controller() {
        let source = r#"
@Controller("/orders")
class OrderController(private val service: OrderService) {
    @Get("/{id}")
    fun get(id: Long): Order = service.find(id)

    @Post(consumes = [MediaType.APPLICATION_JSON])
    fun create(@Body order: Order) = service.save(order)

    // @Delete("/{id}") is not here yet
    @Put(value = "/{orderId}/status")
    fun status(orderId: Long) {}
}
"#;
        assert_eq!(
            summary(Language::Kotlin, source),
            [
                "4: serves GET /orders/{id}",
                "7: serves POST /orders",
                "11: serves PUT /orders/{orderId}/status",
            ]
        );
    }

    #[test]
    fn micronaut_java_controller_with_config_prefix() {
        let source = r#"
@Controller("${api.prefix}/customers")
public class CustomerController {
    @Get
    public List<Customer> list() { return List.of(); }

    @Get(uri = "/{id:[0-9]+}{?expand}")
    public Customer get(Long id) { return null; }
}
"#;
        assert_eq!(
            summary(Language::Java, source),
            [
                "4: serves GET …/customers",
                "7: serves GET …/customers/{id}",
            ]
        );
    }

    #[test]
    fn micronaut_declarative_client() {
        let source = r#"
@Client(id = "core", path = "/api/orders")
interface CoreOrders {
    @Get("/{id}")
    fun find(id: Long): Order
}

@Client("inventory")
interface Inventory {
    @Get("/stock/{sku}")
    fun stock(sku: String): Int
}
"#;
        assert_eq!(
            summary(Language::Kotlin, source),
            [
                "4: calls GET /api/orders/{id}",
                "10: calls GET /stock/{sku}"
            ]
        );
    }

    #[test]
    fn micronaut_low_level_client() {
        let source = r#"
class Gateway(private val client: HttpClient) {
    fun order(id: Long) = client.toBlocking().retrieve(HttpRequest.GET<Order>("/orders/$id"))
    fun items(id: Long) = client.toBlocking().retrieve("${base}/orders/${id}/items?full=true")
    fun all() = client.retrieve("not a path")
}
"#;
        assert_eq!(
            summary(Language::Kotlin, source),
            [
                "3: calls GET /orders/{id}",
                "4: calls GET …/orders/{id}/items",
            ]
        );
    }

    #[test]
    fn java_concatenation() {
        let source = r#"
class Gateway {
    Order order(long id) {
        return client.toBlocking().retrieve(HttpRequest.DELETE("/orders/" + id));
    }
}
"#;
        assert_eq!(
            summary(Language::Java, source),
            ["4: calls DELETE /orders/{}"]
        );
    }

    #[test]
    fn fetch_and_axios() {
        let source = r#"
// fetch("/commented/out")
export async function load(id: string) {
  const a = await fetch(`${API}/orders/${id}`);
  const b = await fetch("/api/orders", { method: "POST", body: "{}" });
  const c = await fetch("/api/orders/" + id, options);
  const d = await axios.get<Order[]>("/api/orders");
  const e = await api.delete(`/api/orders/${order.id}`);
  const f = await axios({ method: "put", url: `/api/orders/${id}` });
  const g = map.get("key");
  const h = await fetch("https://example.com/v2/items?x=1");
  const i = await client.PUT("/orders/{id}/status", { params: { path: { id } } });
}
"#;
        assert_eq!(
            summary(Language::TypeScript, source),
            [
                "4: calls GET …/orders/{id}",
                "5: calls POST /api/orders",
                "6: calls ? /api/orders/{}",
                "7: calls GET /api/orders",
                "8: calls DELETE /api/orders/{id}",
                "9: calls PUT /api/orders/{id}",
                "11: calls GET /v2/items",
                "12: calls PUT /orders/{id}/status",
            ]
        );
    }

    #[test]
    fn strings_with_comment_markers_stay_strings() {
        let source = "const a = fetch(\"http://host/a/b\"); /* fetch(\"/no\") */ const b = axios.post('/c');\n";
        assert_eq!(
            summary(Language::JavaScript, source),
            ["1: calls GET /a/b", "1: calls POST /c"]
        );
    }

    #[test]
    fn other_languages_have_none() {
        assert!(routes(Language::Rust, "fetch(\"/x\")").is_empty());
    }
}
