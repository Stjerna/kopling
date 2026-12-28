//! Runs `rex` and `herdr`, with a time limit, so a stuck one never holds
//! up the server.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

/// What a run printed.
#[derive(Debug)]
pub struct Output {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

/// The command ran, and ended with an error: most often its terminal
/// isn't running. Anything else, like no answer in time, is a real
/// failure.
#[derive(Debug)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// Runs `program` with `args`, writes `input` to it, and waits up to
/// `limit`. Past that it's killed, and it's an error.
pub fn run(program: &Path, args: &[&str], input: Option<&str>, limit: Duration) -> Result<Output> {
    run_in(program, args, None, input, limit)
}

/// [`run`], in the folder `cwd` when given.
pub fn run_in(
    program: &Path,
    args: &[&str],
    cwd: Option<&Path>,
    input: Option<&str>,
    limit: Duration,
) -> Result<Output> {
    let mut command = Command::new(program);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let mut child = command
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("couldn't run {}", program.display()))?;
    if let Some(text) = input {
        let mut stdin = child.stdin.take().expect("piped above");
        let text = text.to_string();
        // On its own thread: a big input fills the pipe before the
        // program reads it.
        std::thread::spawn(move || {
            let _ = stdin.write_all(text.as_bytes());
        });
    }
    let mut out = child.stdout.take().expect("piped above");
    let mut err = child.stderr.take().expect("piped above");
    let reading = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let reading_err = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            kopling_log::warn!(
                "{} took longer than {:?} and was stopped",
                program.file_name().unwrap_or_default().to_string_lossy(),
                limit
            );
            bail!(
                "{} took longer than {:?}",
                program.file_name().unwrap_or_default().to_string_lossy(),
                limit
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    Ok(Output {
        ok: status.success(),
        stdout: reading.join().unwrap_or_default(),
        stderr: reading_err.join().unwrap_or_default(),
    })
}

/// `command` on PATH, as a full path.
pub fn which(command: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(command))
        .find(|p| p.is_file())
}
