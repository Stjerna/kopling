//! A small JSON-RPC client for one language server over stdio.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

/// LSP error code for "the document changed while computing"; worth a retry.
const CONTENT_MODIFIED: i64 = -32801;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16,
}

#[derive(Default)]
struct Activity {
    /// Progress tokens that have begun but not ended.
    active: HashSet<String>,
    /// When the server last reported progress or status, or started.
    last_event: Option<Instant>,
    /// rust-analyzer's own "done indexing" signal, when it sends one.
    quiescent: Option<bool>,
}

/// Locks `mutex`, even when a thread panicked while it held it: the
/// data is still there, and one panic shouldn't stop every later call.
fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

type Pending = Arc<Mutex<HashMap<i64, Sender<Result<Value, RpcError>>>>>;

/// The last diagnostics the server pushed, by document URI: the version
/// they are for, when it says, and the raw items.
type Published = HashMap<String, (Option<i64>, Vec<Value>)>;
type Pushed = Arc<(Mutex<Published>, Condvar)>;

#[derive(Debug)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

pub struct Client {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    pending: Pending,
    activity: Arc<(Mutex<Activity>, Condvar)>,
    pushed: Pushed,
    next_id: AtomicI64,
    /// Set when kopling stops the server, so its end isn't logged as a
    /// crash.
    closing: Arc<AtomicBool>,
    pub encoding: Encoding,
    /// The server answers `textDocument/diagnostic`.
    pub pulls_diagnostics: bool,
}

impl Client {
    /// Starts the server and runs the `initialize` handshake, passing
    /// `options` as its `initializationOptions`.
    pub fn start(program: &Path, args: &[&str], root: &Path, options: Value) -> Result<Self> {
        let mut child = Command::new(program)
            .args(args)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("could not start {}", program.display()))?;

        let stdin = Arc::new(Mutex::new(child.stdin.take().expect("piped")));
        let stdout = child.stdout.take().expect("piped");
        let pending: Pending = Arc::default();
        // Count start-up as activity, so a server that has not said
        // anything yet does not look idle.
        let activity = Arc::new((
            Mutex::new(Activity {
                last_event: Some(Instant::now()),
                ..Activity::default()
            }),
            Condvar::new(),
        ));

        let pushed: Pushed = Arc::default();
        let closing = Arc::new(AtomicBool::new(false));
        {
            let (stdin, pending, activity, pushed, closing) = (
                stdin.clone(),
                pending.clone(),
                activity.clone(),
                pushed.clone(),
                closing.clone(),
            );
            let name = program.display().to_string();
            std::thread::spawn(move || {
                read_loop(BufReader::new(stdout), &stdin, &pending, &activity, &pushed);
                if !closing.load(Ordering::Relaxed) {
                    kopling_log::warn!("language server {name} stopped by itself");
                }
            });
        }

        let mut client = Self {
            child,
            stdin,
            pending,
            activity,
            pushed,
            next_id: AtomicI64::new(1),
            closing,
            encoding: Encoding::Utf16,
            pulls_diagnostics: false,
        };
        client.initialize(root, options)?;
        Ok(client)
    }

    fn initialize(&mut self, root: &Path, options: Value) -> Result<()> {
        let root_uri = path_to_uri(root)?;
        let params = json!({
            "processId": std::process::id(),
            "rootUri": root_uri,
            "workspaceFolders": [{ "uri": root_uri, "name": "root" }],
            "initializationOptions": options,
            "capabilities": {
                "general": { "positionEncodings": ["utf-8", "utf-16"] },
                "window": { "workDoneProgress": true },
                "workspace": { "configuration": true, "workspaceFolders": true },
                "textDocument": {
                    "synchronization": { "didSave": false },
                    "references": {},
                    "definition": { "linkSupport": true },
                    "publishDiagnostics": { "versionSupport": true },
                    "diagnostic": { "dynamicRegistration": false },
                },
                "experimental": { "serverStatusNotification": true },
            },
        });
        let result = self.request("initialize", params, Duration::from_secs(60))?;
        if result["capabilities"]["positionEncoding"] == "utf-8" {
            self.encoding = Encoding::Utf8;
        }
        let pulls = &result["capabilities"]["diagnosticProvider"];
        self.pulls_diagnostics = !pulls.is_null() && *pulls != false;
        if result["capabilities"]["referencesProvider"].is_null()
            || result["capabilities"]["referencesProvider"] == false
        {
            bail!("server does not support finding references");
        }
        self.notify("initialized", json!({}))
    }

    pub fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        self.try_request(method, params, timeout)?
            .map_err(|e| anyhow!("{method} failed: {} ({})", e.message, e.code))
    }

    /// Like `request`, but retries while the server says its content changed.
    pub fn request_retrying(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value> {
        for _ in 0..5 {
            match self.try_request(method, params.clone(), timeout)? {
                Ok(value) => return Ok(value),
                Err(e) if e.code == CONTENT_MODIFIED => {
                    std::thread::sleep(Duration::from_millis(300))
                }
                Err(e) => bail!("{method} failed: {} ({})", e.message, e.code),
            }
        }
        bail!("{method} kept failing because the server was busy")
    }

    fn try_request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Result<Value, RpcError>> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        held(&self.pending).insert(id, tx);
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        match rx.recv_timeout(timeout) {
            Ok(result) => Ok(result),
            Err(_) => {
                held(&self.pending).remove(&id);
                // Shutting down is allowed to be slow.
                if !self.closing.load(Ordering::Relaxed) {
                    kopling_log::warn!("{method} timed out after {}s", timeout.as_secs());
                }
                bail!("{method} timed out after {}s", timeout.as_secs())
            }
        }
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }))
    }

    fn send(&self, message: &Value) -> Result<()> {
        write_message(&mut *held(&self.stdin), message).context("language server stopped")
    }

    /// The diagnostics the server pushed for `uri`, once it has pushed
    /// them for `version` (or without a version), waiting until
    /// `deadline` at most. `None` when none came in time.
    pub fn pushed_diagnostics(
        &self,
        uri: &str,
        version: i64,
        deadline: Instant,
    ) -> Option<Vec<Value>> {
        let (lock, changed) = &*self.pushed;
        let mut state = held(lock);
        loop {
            if let Some((v, items)) = state.get(uri)
                && v.is_none_or(|v| v >= version)
            {
                return Some(items.clone());
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            state = changed
                .wait_timeout(state, deadline - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Waits until the server looks done with indexing, or `timeout` passes.
    /// Returns false on timeout.
    ///
    /// rust-analyzer says so directly. Other servers only report progress,
    /// so "ready" there means no open progress and a short quiet spell.
    pub fn wait_until_ready(&self, timeout: Duration) -> bool {
        const QUIET: Duration = Duration::from_millis(1500);
        let deadline = Instant::now() + timeout;
        let (lock, changed) = &*self.activity;
        let mut state = held(lock);
        loop {
            let now = Instant::now();
            let ready = match state.quiescent {
                Some(quiescent) => quiescent,
                None => {
                    state.active.is_empty()
                        && state
                            .last_event
                            .is_none_or(|t| now.duration_since(t) >= QUIET)
                }
            };
            if ready {
                return true;
            }
            if now >= deadline {
                return false;
            }
            let wait = (deadline - now).min(QUIET);
            state = changed
                .wait_timeout(state, wait)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // Ask nicely, then make sure the process is gone.
        self.closing.store(true, Ordering::Relaxed);
        let _ = self.try_request("shutdown", Value::Null, Duration::from_secs(2));
        let _ = self.notify("exit", Value::Null);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_loop(
    mut reader: impl BufRead,
    stdin: &Mutex<ChildStdin>,
    pending: &Pending,
    activity: &(Mutex<Activity>, Condvar),
    pushed: &(Mutex<Published>, Condvar),
) {
    while let Ok(Some(message)) = read_message(&mut reader) {
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str);
        match (id, method) {
            // A response to one of our requests.
            (Some(id), None) => {
                let Some(id) = id.as_i64() else { continue };
                let Some(tx) = held(pending).remove(&id) else {
                    continue;
                };
                let result = match message.get("error") {
                    Some(err) => Err(RpcError {
                        code: err["code"].as_i64().unwrap_or(0),
                        message: err["message"].as_str().unwrap_or("").to_string(),
                    }),
                    None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                };
                let _ = tx.send(result);
            }
            // A request from the server. Servers wait for these answers, so
            // always reply, with defaults.
            (Some(id), Some(method)) => {
                let result = match method {
                    "workspace/configuration" => {
                        let items = message["params"]["items"].as_array().map_or(0, Vec::len);
                        Value::Array(vec![Value::Null; items])
                    }
                    _ => Value::Null,
                };
                let reply = json!({ "jsonrpc": "2.0", "id": id, "result": result });
                if write_message(&mut *held(stdin), &reply).is_err() {
                    break;
                }
            }
            (None, Some("$/progress")) => {
                let token = message["params"]["token"].to_string();
                let kind = message["params"]["value"]["kind"].as_str();
                let (lock, changed) = activity;
                let mut state = held(lock);
                match kind {
                    Some("begin") => {
                        state.active.insert(token);
                    }
                    Some("end") => {
                        state.active.remove(&token);
                    }
                    _ => {}
                }
                state.last_event = Some(Instant::now());
                changed.notify_all();
            }
            (None, Some("textDocument/publishDiagnostics")) => {
                let params = &message["params"];
                let Some(uri) = params["uri"].as_str() else {
                    continue;
                };
                let items = params["diagnostics"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let (lock, changed) = pushed;
                held(lock).insert(uri.to_string(), (params["version"].as_i64(), items));
                changed.notify_all();
            }
            (None, Some("experimental/serverStatus")) => {
                let (lock, changed) = activity;
                let mut state = held(lock);
                state.quiescent = message["params"]["quiescent"].as_bool();
                state.last_event = Some(Instant::now());
                changed.notify_all();
            }
            _ => {}
        }
    }
    // The server is gone: fail everything still waiting.
    for (_, tx) in held(pending).drain() {
        let _ = tx.send(Err(RpcError {
            code: 0,
            message: "language server stopped".into(),
        }));
    }
}

fn write_message(out: &mut impl Write, message: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(message)?;
    write!(out, "Content-Length: {}\r\n\r\n", body.len())?;
    out.write_all(&body)?;
    out.flush()
}

fn read_message(reader: &mut impl BufRead) -> Result<Option<Value>> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("Content-Length:") {
            length = Some(value.trim().parse::<usize>()?);
        }
    }
    let length = length.context("message without Content-Length")?;
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok(Some(serde_json::from_slice(&body)?))
}

pub fn path_to_uri(path: &Path) -> Result<String> {
    url::Url::from_file_path(path)
        .map(String::from)
        .map_err(|()| anyhow!("not an absolute path: {}", path.display()))
}

pub fn uri_to_path(uri: &str) -> Option<std::path::PathBuf> {
    url::Url::parse(uri).ok()?.to_file_path().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framing_round_trips() {
        let mut buf = Vec::new();
        write_message(&mut buf, &json!({ "a": "é" })).unwrap();
        write_message(&mut buf, &json!([1, 2])).unwrap();
        let mut reader = BufReader::new(&buf[..]);
        assert_eq!(
            read_message(&mut reader).unwrap(),
            Some(json!({ "a": "é" }))
        );
        assert_eq!(read_message(&mut reader).unwrap(), Some(json!([1, 2])));
        assert_eq!(read_message(&mut reader).unwrap(), None);
    }
}
