//! The notifications sent, kept in a file so they outlast a restart: the
//! list under the desktop app's bell. The server adds each one as it
//! sends it. The app gets the whole list when it starts to listen, and
//! says what you read and removed.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use kopling_comments::file::JsonFile;
use serde::{Deserialize, Serialize};

use crate::desktop::Pull;
use crate::notify::Notice;

/// The most notifications kept. Older ones go.
const MAX: usize = 100;

/// One notification, as the file and the app have it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Saved {
    /// Never used twice, also not after a restart or a clear: a click on
    /// an old system notification must not find a newer one.
    pub(crate) id: u64,
    pub(crate) title: String,
    pub(crate) body: String,
    /// When it came, in seconds since 1970.
    pub(crate) time: i64,
    #[serde(default)]
    pub(crate) read: bool,
    #[serde(default)]
    pub(crate) repos: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pull: Option<Pull>,
}

/// What the app says about some notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mark {
    Read,
    Unread,
    Remove,
}

/// Newest first.
type List = Vec<Saved>;

fn file() -> Option<JsonFile> {
    Some(JsonFile::new(
        kopling_dirs::state_dir()?.join("notifications.json"),
    ))
}

/// The list, newest first. Empty when it can't be read.
pub(crate) fn read() -> List {
    let Some(file) = file() else {
        return List::new();
    };
    file.read().unwrap_or_else(|e| {
        kopling_log::warn!("couldn't read the notifications: {e:#}");
        List::new()
    })
}

/// Saves `notices`, the oldest first, unread. Failing to save is fine:
/// they still show, but don't outlast a restart.
pub(crate) fn add(notices: Vec<Notice>) -> Vec<Saved> {
    if notices.is_empty() {
        return Vec::new();
    }
    let Some(file) = file() else {
        return put(&mut List::new(), notices, now_ms());
    };
    file.change(|list: &mut List| Ok(put(list, notices.clone(), now_ms())))
        .unwrap_or_else(|e| {
            kopling_log::warn!("couldn't save the notifications: {e:#}");
            put(&mut List::new(), notices, now_ms())
        })
}

/// Marks or removes the ones with `ids`.
pub(crate) fn mark(ids: &[u64], mark: Mark) -> anyhow::Result<()> {
    let Some(file) = file() else {
        return Ok(());
    };
    file.change(|list: &mut List| {
        apply(list, ids, mark);
        Ok(())
    })
}

/// Puts `notices` at the top of `list`, and returns them as saved. Ids
/// are the time in milliseconds, or one more than the newest.
fn put(list: &mut List, notices: Vec<Notice>, now_ms: u64) -> Vec<Saved> {
    let first = list.iter().map(|s| s.id + 1).max().unwrap_or(0).max(now_ms);
    let mut added = Vec::new();
    for (n, notice) in notices.into_iter().enumerate() {
        let saved = Saved {
            id: first + n as u64,
            title: notice.title,
            body: notice.body,
            time: (now_ms / 1000) as i64,
            read: false,
            repos: notice.repos,
            pull: notice.pull,
        };
        list.insert(0, saved.clone());
        added.push(saved);
    }
    list.truncate(MAX);
    added
}

fn apply(list: &mut List, ids: &[u64], mark: Mark) {
    match mark {
        Mark::Remove => list.retain(|s| !ids.contains(&s.id)),
        Mark::Read | Mark::Unread => {
            for saved in list.iter_mut().filter(|s| ids.contains(&s.id)) {
                saved.read = mark == Mark::Read;
            }
        }
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notify::Kind;

    fn notice(title: &str) -> Notice {
        Notice {
            kind: Kind::Ready,
            title: title.into(),
            body: String::new(),
            repos: Vec::new(),
            pull: None,
        }
    }

    fn titles(list: &List) -> Vec<&str> {
        list.iter().map(|s| s.title.as_str()).collect()
    }

    #[test]
    fn the_newest_goes_first_with_an_id_of_its_own() {
        let mut list = List::new();
        put(&mut list, vec![notice("a"), notice("b")], 5000);
        // The same millisecond, or a clock set back: still a new id.
        let added = put(&mut list, vec![notice("c")], 4000);
        assert_eq!(titles(&list), ["c", "b", "a"]);
        let ids: Vec<u64> = list.iter().map(|s| s.id).collect();
        assert_eq!(ids, [5002, 5001, 5000]);
        assert_eq!(added[0], list[0]);
        assert_eq!(list[2].time, 5);
    }

    #[test]
    fn old_ones_go_past_the_max() {
        let mut list = List::new();
        for n in 0..MAX as u64 + 5 {
            put(&mut list, vec![notice(&n.to_string())], n);
        }
        assert_eq!(list.len(), MAX);
        assert_eq!(list[0].title, "104");
    }

    #[test]
    fn marks_only_the_ones_named() {
        let mut list = List::new();
        put(&mut list, vec![notice("a"), notice("b"), notice("c")], 1);
        apply(&mut list, &[1, 2], Mark::Read);
        let read: Vec<bool> = list.iter().map(|s| s.read).collect();
        assert_eq!(read, [false, true, true]);
        apply(&mut list, &[1], Mark::Unread);
        assert!(!list[2].read);
        apply(&mut list, &[2, 99], Mark::Remove);
        assert_eq!(titles(&list), ["c", "a"]);
    }
}
