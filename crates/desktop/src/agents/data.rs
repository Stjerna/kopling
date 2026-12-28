//! What `/api/agents` sends, typed, and what the tab decides from it:
//! which agent a comment goes to, and whether it's still answering the
//! last one. No GPUI.

use serde::{Deserialize, Serialize};

/// Where an agent runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Host {
    Rex,
    Herdr,
    Tmux,
    Wezterm,
    Kitty,
}

impl Host {
    pub fn name(self) -> &'static str {
        match self {
            Host::Rex => "Rex",
            Host::Herdr => "Herdr",
            Host::Tmux => "tmux",
            Host::Kitty => "kitty",
            Host::Wezterm => "WezTerm",
        }
    }
}

/// The agents kopling knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    ClaudeCode,
    Codex,
    Opencode,
    Pi,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::ClaudeCode, Kind::Codex, Kind::Opencode, Kind::Pi];

    pub fn name(self) -> &'static str {
        match self {
            Kind::ClaudeCode => "Claude Code",
            Kind::Codex => "Codex",
            Kind::Opencode => "opencode",
            Kind::Pi => "pi",
        }
    }

    /// Whether it can open a session again: kopling knows its command.
    pub fn resumes(self) -> bool {
        self != Kind::Pi
    }
}

/// What an agent says it's doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
    Unknown,
    /// Its terminal can't tell: you know whether it's busy.
    Untold,
}

impl State {
    /// A comment can go to it now.
    pub fn free(self) -> bool {
        matches!(self, State::Idle | State::Done | State::Untold)
    }

    pub fn words(self) -> &'static str {
        match self {
            State::Idle | State::Done | State::Untold => "free",
            State::Working => "working",
            State::Blocked => "waiting for you",
            State::Error => "stopped with an error",
            State::Unknown => "can't tell if it's busy",
        }
    }
}

/// An agent in a pane.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Agent {
    pub host: Host,
    pub pane: String,
    pub kind: Kind,
    pub cwd: String,
    /// Another worktree of the repo, when it runs in one.
    pub worktree: Option<String>,
    /// The folder it works in, when that isn't in the repo.
    #[serde(default)]
    pub elsewhere: Option<String>,
    pub state: State,
    pub session: Option<String>,
    /// What the session is about, from its pane's title.
    #[serde(default)]
    pub title: Option<String>,
}

/// `/api/agents`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Listed {
    /// A terminal kopling knows is on this computer.
    pub available: bool,
    pub hosts: Vec<Host>,
    /// The agents installed here, to open a new session of.
    #[serde(default)]
    pub kinds: Vec<Kind>,
    /// Every agent on this computer, the repo's own first.
    pub agents: Vec<Agent>,
    /// Terminals that run but didn't answer: they may have more.
    #[serde(default)]
    pub unread: Vec<Host>,
}

/// The agent a tab's comments go to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    pub host: Host,
    pub pane: String,
    pub kind: Kind,
    pub session: Option<String>,
    /// It works outside the repo. It can't open again from here: an
    /// agent finds a session only in the folder it began in.
    #[serde(default)]
    pub elsewhere: bool,
}

impl Connection {
    pub fn of(agent: &Agent) -> Connection {
        Connection {
            host: agent.host,
            pane: agent.pane.clone(),
            kind: agent.kind,
            session: agent.session.clone(),
            elsewhere: agent.elsewhere.is_some(),
        }
    }

    /// Where a comment was sent, as the store keeps it.
    pub fn sent(to: &crate::comments::data::SentTo) -> Option<Connection> {
        let word = |s: &str| serde_json::Value::String(s.into());
        Some(Connection {
            host: serde_json::from_value(word(&to.host)).ok()?,
            pane: to.pane.clone(),
            kind: serde_json::from_value(word(&to.kind)).ok()?,
            session: to.session.clone(),
            elsewhere: to.elsewhere,
        })
    }

    /// "Claude Code · Rex".
    pub fn label(&self) -> String {
        let new = if self.is_new() { ", new session" } else { "" };
        format!("{} · {}{new}", self.kind.name(), self.host.name())
    }

    /// A session to open in `host` with the first comment: no pane yet.
    pub fn new_session(host: Host, kind: Kind) -> Connection {
        Connection {
            host,
            pane: String::new(),
            kind,
            session: None,
            elsewhere: false,
        }
    }

    /// It stands for a session that opens with the first comment.
    pub fn is_new(&self) -> bool {
        self.pane.is_empty()
    }

    /// Whether `agent` is this one: the same pane, and the same session
    /// when both are known.
    pub fn is(&self, agent: &Agent) -> bool {
        self.host == agent.host
            && self.pane == agent.pane
            && self.kind == agent.kind
            && match (&self.session, &agent.session) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            }
    }
}

/// The agent in the pane a tab was opened from, if one runs there, in
/// the repo. One elsewhere is only ever yours to choose.
pub fn in_pane<'a>(agents: &'a [Agent], host: Host, pane: &str) -> Option<&'a Agent> {
    agents
        .iter()
        .find(|a| a.host == host && a.pane == pane && a.elsewhere.is_none())
}

/// Where a send is, as `/api/agents/sends` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Working,
    Blocked,
    Answered,
    NoAnswer,
}

/// What a send is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "about", rename_all = "snake_case")]
pub enum About {
    /// A comment, and its thread's first comment.
    Comment { comment: u64, thread: u64 },
    /// A summary of the change, which the agent writes with `kopling
    /// summary`.
    Summary,
}

/// A comment or an ask for a summary sent to an agent, being answered or
/// not long ended.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Delivery {
    /// The send's own id, to stop waiting on it.
    pub id: u64,
    #[serde(flatten)]
    pub about: About,
    pub host: Host,
    pub pane: String,
    pub kind: Kind,
    pub status: Status,
    pub why: Option<String>,
    pub stopped: bool,
}

impl Delivery {
    /// The tab waits on it: nothing else goes to its agent.
    pub fn waiting(&self) -> bool {
        matches!(self.status, Status::Working | Status::Blocked) && !self.stopped
    }

    /// The first comment of its thread, for a comment.
    pub fn thread(&self) -> Option<u64> {
        match self.about {
            About::Comment { thread, .. } => Some(thread),
            About::Summary => None,
        }
    }

    fn to(&self, c: &Connection) -> bool {
        self.host == c.host && self.pane == c.pane
    }
}

/// The send the agent at `c` is still answering, if one is.
pub fn waiting_on<'a>(sends: &'a [Delivery], c: &Connection) -> Option<&'a Delivery> {
    sends.iter().find(|d| d.to(c) && d.waiting())
}

/// The newest send in the thread that starts with `root`, if it hasn't
/// been answered.
pub fn open_send(sends: &[Delivery], root: u64) -> Option<&Delivery> {
    sends
        .iter()
        .filter(|d| d.thread() == Some(root) && d.status != Status::Answered)
        .max_by_key(|d| d.id)
}

/// The newest ask for a summary, if it hasn't been answered.
pub fn summary_send(sends: &[Delivery]) -> Option<&Delivery> {
    sends
        .iter()
        .filter(|d| d.about == About::Summary && d.status != Status::Answered)
        .max_by_key(|d| d.id)
}

/// What a tab sends a comment as, for `/api/agents/send`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Writ {
    Line {
        range: crate::graph::DiffRange,
        label: String,
        path: String,
        line: u32,
        side: crate::comments::data::CommentSide,
        body: String,
    },
    Change {
        range: crate::graph::DiffRange,
        label: String,
        body: String,
    },
    Reply {
        to: u64,
        body: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delivery(comment: u64, thread: u64, pane: &str, status: Status) -> Delivery {
        Delivery {
            id: comment,
            about: About::Comment { comment, thread },
            host: Host::Rex,
            pane: pane.into(),
            kind: Kind::ClaudeCode,
            status,
            why: None,
            stopped: false,
        }
    }

    fn conn(pane: &str) -> Connection {
        Connection {
            host: Host::Rex,
            pane: pane.into(),
            kind: Kind::ClaudeCode,
            session: Some("s1".into()),
            elsewhere: false,
        }
    }

    #[test]
    fn reads_the_list_as_the_server_sends_it() {
        let json = r#"{"available":true,"hosts":["rex","herdr"],"agents":[
            {"host":"herdr","pane":"w1:p1","kind":"claude_code","cwd":"/r","worktree":null,
             "state":"idle","session":"60b2"}]}"#;
        let l: Listed = serde_json::from_str(json).unwrap();
        assert!(l.available);
        assert_eq!(l.agents[0].host, Host::Herdr);
        assert!(l.agents[0].state.free());
        let d: Vec<Delivery> = serde_json::from_str(
            r#"[{"id":1,"about":"comment","comment":1,"thread":1,"host":"rex","pane":"block:1",
                 "kind":"claude_code","status":"no_answer","why":"gone","stopped":false},
                {"id":2,"about":"summary","host":"rex","pane":"block:1","kind":"claude_code",
                 "status":"working","why":null,"stopped":false}]"#,
        )
        .unwrap();
        assert_eq!(d[0].status, Status::NoAnswer);
        assert_eq!(d[0].thread(), Some(1));
        assert_eq!(d[1].about, About::Summary);
        assert_eq!(summary_send(&d).map(|d| d.id), Some(2));
    }

    #[test]
    fn the_opener_is_the_agent_in_its_pane() {
        let l: Listed = serde_json::from_str(
            r#"{"available":true,"hosts":["rex","herdr"],"agents":[
            {"host":"rex","pane":"block:1","kind":"codex","cwd":"/r","worktree":null,"state":"idle","session":null},
            {"host":"rex","pane":"block:2","kind":"claude_code","cwd":"/r","worktree":null,"state":"working","session":"s2"},
            {"host":"rex","pane":"block:4","kind":"codex","cwd":"/lib","worktree":null,"elsewhere":"/lib","state":"idle","session":null}]}"#,
        )
        .unwrap();
        let found = in_pane(&l.agents, Host::Rex, "block:2").unwrap();
        assert_eq!(found.kind, Kind::ClaudeCode);
        // A busy agent still connects: the comment waits its turn.
        assert_eq!(Connection::of(found).session.as_deref(), Some("s2"));
        // An agent in another repo doesn't connect by itself.
        assert!(in_pane(&l.agents, Host::Rex, "block:4").is_none());
        assert!(Connection::of(&l.agents[2]).elsewhere);
        // A shell, or another host's pane of that name: none.
        assert!(in_pane(&l.agents, Host::Rex, "block:3").is_none());
        assert!(in_pane(&l.agents, Host::Herdr, "block:2").is_none());
    }

    #[test]
    fn an_agent_still_answering_holds_the_next_comment() {
        let sends = vec![
            delivery(1, 1, "block:1", Status::Answered),
            delivery(2, 2, "block:1", Status::Working),
        ];
        assert_eq!(waiting_on(&sends, &conn("block:1")).map(|d| d.id), Some(2));
        // Another agent is free.
        assert!(waiting_on(&sends, &conn("block:2")).is_none());
        // Stopped waiting: free to send again.
        let mut stopped = sends.clone();
        stopped[1].stopped = true;
        assert!(waiting_on(&stopped, &conn("block:1")).is_none());
        // Blocked still holds it.
        let blocked = vec![delivery(3, 3, "block:1", Status::Blocked)];
        assert!(waiting_on(&blocked, &conn("block:1")).is_some());
    }

    #[test]
    fn a_thread_shows_its_newest_unanswered_send() {
        let sends = vec![
            delivery(1, 1, "block:1", Status::NoAnswer),
            delivery(4, 1, "block:1", Status::Working),
            delivery(5, 5, "block:1", Status::Answered),
        ];
        assert_eq!(open_send(&sends, 1).map(|d| d.id), Some(4));
        assert!(open_send(&sends, 5).is_none());
    }

    #[test]
    fn a_connection_comes_from_where_a_comment_went() {
        let to = crate::comments::data::SentTo {
            host: "herdr".into(),
            pane: "w1:p3".into(),
            kind: "claude_code".into(),
            session: Some("s1".into()),
            elsewhere: false,
            at: String::new(),
            whole: true,
            prompt: String::new(),
        };
        let c = Connection::sent(&to).unwrap();
        assert_eq!(
            (c.host, c.pane.as_str(), c.kind),
            (Host::Herdr, "w1:p3", Kind::ClaudeCode)
        );
        let odd = crate::comments::data::SentTo {
            host: "screen".into(),
            ..to
        };
        assert_eq!(Connection::sent(&odd), None);
    }

    #[test]
    fn a_new_session_has_no_pane_until_it_opens() {
        let c = Connection::new_session(Host::Herdr, Kind::Codex);
        assert!(c.is_new());
        assert_eq!(c.label(), "Codex · Herdr, new session");
        assert!(!conn("block:1").is_new());
    }

    #[test]
    fn a_connection_knows_its_agent() {
        let agent = Agent {
            host: Host::Rex,
            pane: "block:1".into(),
            kind: Kind::ClaudeCode,
            cwd: "/r".into(),
            worktree: None,
            elsewhere: None,
            state: State::Idle,
            session: Some("s1".into()),
            title: None,
        };
        assert!(conn("block:1").is(&agent));
        let other = Agent {
            session: Some("s2".into()),
            ..agent.clone()
        };
        assert!(!conn("block:1").is(&other));
        assert_eq!(conn("block:1").label(), "Claude Code · Rex");
    }

    #[test]
    fn a_writ_goes_out_as_the_server_takes_it() {
        let w = Writ::Reply {
            to: 3,
            body: "and the tests".into(),
        };
        assert_eq!(
            serde_json::to_string(&w).unwrap(),
            r#"{"kind":"reply","to":3,"body":"and the tests"}"#
        );
    }
}
