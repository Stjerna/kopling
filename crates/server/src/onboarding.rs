//! The first-run setup: whether to show it, and the agent offer for users
//! who update.
//!
//! Kept in files next to the recent repos, like the tour and GitHub
//! prompts.

use std::path::{Path, PathBuf};

use anyhow::Result;

fn seen_file(state_dir: &Path) -> PathBuf {
    state_dir.join("onboarding-seen")
}

fn agents_file(state_dir: &Path) -> PathBuf {
    state_dir.join("agents-offered")
}

/// Whether the flow was seen.
pub fn seen(state_dir: &Path) -> bool {
    seen_file(state_dir).exists()
}

/// The flow was seen. It covers the tour and GitHub, so their own prompts
/// never show.
pub fn mark_seen(state_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(state_dir)?;
    for name in [
        "onboarding-seen",
        "agents-offered",
        "tutorial-asked",
        "github-asked",
    ] {
        std::fs::write(state_dir.join(name), "")?;
    }
    Ok(())
}

/// Whether the agent card was offered.
pub fn agents_offered(state_dir: &Path) -> bool {
    agents_file(state_dir).exists()
}

pub fn mark_agents_offered(state_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(state_dir)?;
    std::fs::write(agents_file(state_dir), "")?;
    Ok(())
}

/// Shows the flow only on a fresh install. Call it when the server starts,
/// before a repo lands in the recent list.
pub fn start(state_dir: &Path) -> Result<()> {
    if state_dir.join("recent.json").exists() && !seen(state_dir) {
        std::fs::create_dir_all(state_dir)?;
        std::fs::write(seen_file(state_dir), "")?;
    }
    Ok(())
}

/// Offer the agent card: the flow was seen, the card has not been offered,
/// and nothing is set up yet.
pub fn offer_agents(state_dir: &Path, any_set_up: bool) -> bool {
    seen(state_dir) && !agents_offered(state_dir) && !any_set_up
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onboarding_does_not_show_on_a_fresh_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!seen(dir.path()));
        start(dir.path()).unwrap();
        assert!(!seen(dir.path()));
    }

    #[test]
    fn onboarding_shows_for_a_user_with_repos_and_offers_the_agents() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("recent.json"), "[]").unwrap();
        start(dir.path()).unwrap();
        assert!(seen(dir.path()));
        assert!(offer_agents(dir.path(), false));
        assert!(!offer_agents(dir.path(), true));
    }

    #[test]
    fn onboarding_seen_answers_the_tour_and_github_prompts() {
        let dir = tempfile::tempdir().unwrap();
        mark_seen(dir.path()).unwrap();
        assert!(seen(dir.path()));
        assert!(!offer_agents(dir.path(), false));
        assert!(dir.path().join("tutorial-asked").exists());
        assert!(dir.path().join("github-asked").exists());
    }

    #[test]
    fn onboarding_agent_card_is_offered_once() {
        let dir = tempfile::tempdir().unwrap();
        mark_agents_offered(dir.path()).unwrap();
        assert!(!offer_agents(dir.path(), false));
    }
}
