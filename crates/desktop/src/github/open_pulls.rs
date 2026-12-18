//! The pull requests the tabs show, told to the server: it asks for no
//! review of one in a notification. Each tab says its own after a load,
//! and takes them back when it closes. The app sends them all whenever
//! they change.

use std::collections::{BTreeSet, HashMap};

use gpui_kit::*;

use crate::repo::model::Model;
use crate::server::Server;

/// Each tab's pull requests, by its model, and what the server heard
/// last.
#[derive(Default)]
struct OpenPulls {
    by_tab: HashMap<EntityId, Vec<String>>,
    sent: Option<BTreeSet<String>>,
}

impl Global for OpenPulls {}

/// A pull request's name for the server: `github.com/owner/repo#7`, in
/// lower case, from its repo's page on the web and its number.
pub fn key_of(web_url: &str, number: u64) -> Option<String> {
    let rest = web_url.split_once("://").map_or(web_url, |(_, r)| r);
    let rest = rest.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    rest.contains('/')
        .then(|| format!("{rest}#{number}").to_lowercase())
}

/// The pull requests on `model`'s canvas.
fn of(model: &Model) -> Vec<String> {
    model
        .repos
        .iter()
        .filter_map(|r| {
            let (_, number) = r.range.as_ref()?.change_request()?;
            let web = r.info.as_ref()?.remote.as_ref()?.web_url.as_deref()?;
            key_of(web, number)
        })
        .collect()
}

/// Tells the server, when they changed.
fn send(server: Server, cx: &mut App) {
    let all: BTreeSet<String> = cx
        .global::<OpenPulls>()
        .by_tab
        .values()
        .flatten()
        .cloned()
        .collect();
    let state = cx.global_mut::<OpenPulls>();
    if state.sent.as_ref() == Some(&all) {
        return;
    }
    state.sent = Some(all.clone());
    cx.background_spawn(async move {
        let body = serde_json::json!({ "pulls": all });
        if let Err(e) = server.post::<serde_json::Value>("/api/desktop/pulls", &body) {
            kopling_log::debug!("couldn't tell the server the open pull requests: {e:#}");
        }
    })
    .detach();
}

/// The tab of `model` says its pull requests now.
pub fn tell(model: &Model, cx: &mut Context<Model>) {
    let id = cx.entity_id();
    let pulls = of(model);
    let server = model.server.clone();
    let state = cx.default_global::<OpenPulls>();
    if state.by_tab.get(&id) == Some(&pulls) {
        return;
    }
    state.by_tab.insert(id, pulls);
    send(server, cx);
}

/// The tab of the model `id` closed: its pull requests go.
pub fn forget(id: EntityId, server: Server, cx: &mut App) {
    let state = cx.default_global::<OpenPulls>();
    if state.by_tab.remove(&id).is_some() {
        send(server, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::key_of;

    #[test]
    fn a_pull_request_is_named_by_its_repo_page() {
        assert_eq!(
            key_of("https://github.com/Me/App", 7).as_deref(),
            Some("github.com/me/app#7")
        );
        assert_eq!(
            key_of("https://gitlab.com/group/sub/proj.git/", 3).as_deref(),
            Some("gitlab.com/group/sub/proj#3")
        );
        assert_eq!(key_of("https://github.com", 7), None);
    }
}
