//! Sessions: each tab or program that talks to the server gets its own
//! token from `POST /api/session`, and sends it with every request. They
//! last until the server stops.

use std::collections::VecDeque;
use std::sync::Mutex;

use anyhow::{Result, bail};

/// Sessions kept at most. The oldest goes first: a tab that still uses it
/// just asks for a new one.
const MAX_SESSIONS: usize = 1000;

#[derive(Default)]
pub(crate) struct Sessions(Mutex<VecDeque<String>>);

impl Sessions {
    /// Starts a session, and returns its token.
    pub(crate) fn start(&self) -> Result<String> {
        let token = new_token()?;
        let mut tokens = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if tokens.len() >= MAX_SESSIONS {
            tokens.pop_front();
        }
        tokens.push_back(token.clone());
        Ok(token)
    }

    pub(crate) fn valid(&self, token: &str) -> bool {
        let tokens = self.0.lock().unwrap_or_else(|e| e.into_inner());
        tokens.iter().any(|t| t == token)
    }
}

/// The cookie that holds a tab's token. Browsers share cookies between
/// every port on a host, so the name says which server it is for.
pub(crate) fn cookie_name(port: u16) -> String {
    format!("canvas-session-{port}")
}

fn new_token() -> Result<String> {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        bail!("could not get random bytes for the session token");
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_session_has_its_own_token() {
        let sessions = Sessions::default();
        let (a, b) = (sessions.start().unwrap(), sessions.start().unwrap());
        assert_ne!(a, b);
        assert!(sessions.valid(&a) && sessions.valid(&b));
        assert!(!sessions.valid("nope"));
    }

    #[test]
    fn the_oldest_session_goes_first() {
        let sessions = Sessions::default();
        let first = sessions.start().unwrap();
        let second = sessions.start().unwrap();
        for _ in 1..MAX_SESSIONS {
            sessions.start().unwrap();
        }
        assert!(!sessions.valid(&first));
        assert!(sessions.valid(&second));
    }
}
