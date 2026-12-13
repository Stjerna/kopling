//! The prompts kopling sends to agents, under `/api/agent-prompts`, for
//! Settings › Prompts: each one in use, kopling's own, and saving or
//! going back to kopling's own.

use axum::http::StatusCode;
use axum::response::{Json, Response};
use kopling_comments::prompts::{self, Kind, Prompts};
use serde::{Deserialize, Serialize};

use super::respond;

/// A placeholder a prompt fills in.
#[derive(Serialize)]
pub(super) struct Placeholder {
    name: &'static str,
    about: &'static str,
}

#[derive(Serialize)]
pub(super) struct Prompt {
    /// `summary`, `comment` or `reply`.
    kind: &'static str,
    /// The template in use.
    text: String,
    /// kopling's own.
    builtin: &'static str,
    /// Your file, whether it is there or not.
    path: Option<String>,
    /// Your file is used.
    yours: bool,
    /// What may go wrong with the template.
    warning: Option<String>,
    placeholders: Vec<Placeholder>,
}

fn all(store: &Prompts) -> anyhow::Result<Vec<Prompt>> {
    Kind::ALL
        .into_iter()
        .map(|kind| {
            let used = store.load(kind)?;
            Ok(Prompt {
                kind: kind.name(),
                warning: prompts::warning(kind, &used.text),
                yours: used.from.is_some(),
                text: used.text,
                builtin: kind.builtin(),
                path: store.path(kind).map(|p| p.display().to_string()),
                placeholders: kind
                    .placeholders()
                    .iter()
                    .map(|&(name, about)| Placeholder { name, about })
                    .collect(),
            })
        })
        .collect()
}

/// Each prompt: the one in use, and kopling's own.
pub(super) async fn get() -> Response {
    respond(
        tokio::task::spawn_blocking(|| all(&Prompts::open())).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct SetBody {
    kind: String,
    /// `null`, empty, or kopling's own goes back to kopling's own: the
    /// file is deleted.
    text: Option<String>,
}

/// Saves your prompt, or goes back to kopling's own. Answers with all of
/// them.
pub(super) async fn set(Json(body): Json<SetBody>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let kind = Kind::from_name(&body.kind).ok_or_else(|| {
                anyhow::anyhow!("`{}` is not summary, comment or reply", body.kind)
            })?;
            let store = Prompts::open();
            save(&store, kind, body.text.as_deref())?;
            all(&store)
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

fn save(store: &Prompts, kind: Kind, text: Option<&str>) -> anyhow::Result<()> {
    match text.filter(|t| !t.trim().is_empty() && t.trim() != kind.builtin().trim()) {
        Some(text) => {
            store.save(kind, text)?;
        }
        None => {
            store.reset(kind)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kopling_own_or_nothing_deletes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = Prompts::at(dir.path());
        save(&store, Kind::Reply, Some("{comment}!")).unwrap();
        let listed = all(&store).unwrap();
        let reply = listed.iter().find(|p| p.kind == "reply").unwrap();
        assert!(reply.yours);
        assert_eq!(reply.text, "{comment}!");
        assert_eq!(reply.placeholders.len(), 3);

        save(&store, Kind::Reply, Some(Kind::Reply.builtin())).unwrap();
        assert!(!dir.path().join("reply.md").exists());

        save(&store, Kind::Summary, Some("x")).unwrap();
        save(&store, Kind::Summary, None).unwrap();
        assert!(!dir.path().join("summary.md").exists());
    }

    #[test]
    fn a_warning_comes_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = Prompts::at(dir.path());
        save(&store, Kind::Comment, Some("{place}")).unwrap();
        let listed = all(&store).unwrap();
        let comment = listed.iter().find(|p| p.kind == "comment").unwrap();
        assert!(comment.warning.as_deref().unwrap().contains("{comment}"));
    }
}
